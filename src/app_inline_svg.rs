//! Connected passive SVG uses the original, non-networking SVG decoder.
//! Snapshots are rebuilt from current DOM data on reflow, never from a loaded
//! resource or a detached node. Failed replacements discard the previous paint.
use super::svg_sprites::{Resource, Wanted};
use super::*;
use crate::css;
use crate::html::{Namespace, NodeKind};
use crate::html::svg_time::Clock;
use crate::image::{Drawing, DrawnElement, DrawnSource};

#[path = "app_svg_foreign.rs"]
mod foreign;
pub(super) use foreign::Surroundings;
pub(crate) use foreign::file_insets;

pub(super) struct Source {
    content: std::sync::Arc<DrawnSource>,
    /// Pointer targets of the content at the size of the viewport.
    drawing: Option<std::sync::Arc<Drawing>>,
    /// The pixels of HTML inside it.
    insets: std::sync::Arc<crate::image::Insets>,
    intrinsic: Option<(usize, usize)>,
    /// What the pixels were painted for.
    viewport: Option<crate::image::DrawingView>,
    /// Layout draws a MathML root. Its pixels stay valid for the same picture.
    formula: Option<std::sync::Arc<crate::mathml::Picture>>,
    /// The document time, which outlives changes of the content.
    clock: Clock,
    /// What the pixels leave out until its font is there or the time is over.
    unseen: Vec<crate::fonts::Wait>,
}

// Count each admitted source once per traversal. Previously every SVG root
// walked all older roots again, including their full computed geometry.
#[derive(Default)]
struct SourceBudget {
    used: usize,
    seen: std::collections::HashSet<usize>,
    pending: std::collections::HashSet<usize>,
}

impl SourceBudget {
    fn admit(&mut self, content: &DrawnSource, limit: usize) -> Option<usize> {
        let DrawnSource { text, geometry, elements, links, moves: _, given, begun: _ } = content;
        let mut bytes = text.capacity().checked_add(std::mem::size_of::<Source>())?
            .checked_add(elements.capacity().checked_mul(std::mem::size_of::<DrawnElement>())?)?
            .checked_add(links.iter().try_fold(0usize, |sum, (_, address)| sum.checked_add(address.capacity())?.checked_add(32))?)?
            .checked_add(geometry.capacity().checked_mul(std::mem::size_of::<crate::image::SvgStyle>())?)?
            .checked_add(given.iter().try_fold(0usize, |sum, (_, given)| sum.checked_add((given.begins.capacity() + given.ends.capacity()).checked_mul(8)?)?.checked_add(64))?)?;
        self.pending.clear();
        for value in geometry {
            for (identity, size) in value.backing_records().into_iter().flatten() {
                if !self.seen.contains(&identity) && !self.pending.contains(&identity) {
                    self.pending.try_reserve(1).ok()?;
                    self.pending.insert(identity);
                    bytes = bytes.checked_add(size)?;
                }
            }
        }
        // A refused root must not credit shared storage to a later one.
        let total = self.used.checked_add(bytes).filter(|n| *n <= limit)?;
        self.seen.try_reserve(self.pending.len()).ok()?;
        self.seen.extend(self.pending.drain());
        self.used = total;
        Some(bytes)
    }
}

/// The natural sizes of the pictures of a page. Files that are drawings also
/// say what they have of a size.
pub(super) fn page_sizes(
    images: &HashMap<usize, std::sync::Arc<Bitmap>>,
    densities: &HashMap<usize, f64>,
    sources: &HashMap<usize, Source>,
    files: &HashMap<usize, super::animation::Playback>,
) -> HashMap<usize, (usize, usize)> {
    let mut sizes = natural_sizes(images, densities, sources);
    for (node, file) in files {
        if let Some(size) = sizes.get_mut(node).filter(|_| !sources.contains_key(node)) { *size = file.animation().natural(*size); }
    }
    sizes
}

pub(super) fn natural_sizes(
    images: &HashMap<usize, std::sync::Arc<Bitmap>>,
    densities: &HashMap<usize, f64>,
    sources: &HashMap<usize, Source>,
) -> HashMap<usize, (usize, usize)> {
    let mut sizes = super::natural_image_sizes(images, densities);
    for (&id, source) in sources {
        if let Some(size) = source.intrinsic {
            sizes.insert(id, size);
        }
    }
    sizes
}

fn append(out: &mut String, text: &str) -> Result<(), String> {
    if out
        .len()
        .checked_add(text.len())
        .is_none_or(|n| n > crate::image::MAX_INPUT_BYTES)
    {
        return Err("Inline SVG exceeds the image source allowance.".into());
    }
    out.try_reserve(text.len())
        .map_err(|_| "Inline SVG source reservation failed.")?;
    out.push_str(text);
    Ok(())
}
fn escaped(out: &mut String, text: &str) -> Result<(), String> {
    for c in text.chars() {
        let mut bytes = [0; 4];
        append(
            out,
            match c {
                '&' => "&amp;",
                '<' => "&lt;",
                '>' => "&gt;",
                '"' => "&quot;",
                _ => c.encode_utf8(&mut bytes),
            },
        )?;
    }
    Ok(())
}

/// The name under which the renderer reads an attribute. None leaves it out,
/// as handlers, unknown namespaces and page metadata never affect the pixels.
/// Paint values come from the page cascade and are not repeated.
fn render_attribute(attr: &crate::html::Attribute) -> Option<&str> {
    if attr.name.matches(Some("http://www.w3.org/XML/1998/namespace"), "space") {
        return Some("xml:space");
    }
    // The writer resolves references.
    if attr.name.matches(Some("http://www.w3.org/1999/xlink"), "href") || attr.name.html_is("href") {
        return None;
    }
    let key = attr.name.qualified.as_str();
    let plain = attr.name.namespace.is_empty() && key.len() <= 48
        && key.starts_with(|c: char| c.is_ascii_alphabetic()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let unused = key.starts_with("on") || key.starts_with("data-") || key.starts_with("aria-")
        || matches!(key, "class" | "style" | "role" | "tabindex" | "xmlns" | "version" | "enable-background")
        || crate::image::SvgPaint::property(key);
    (plain && !unused).then_some(key)
}

/// Elements a local reference in any connected island may target. The first
/// element in tree order owns an identifier, whatever its namespace.
#[derive(Default)]
struct Targets<'a>(Option<HashMap<&'a str, Target>>);

#[derive(Clone, Copy)]
struct Target { node: usize, parent: Option<usize> }

impl<'a> Targets<'a> {
    fn find(&mut self, doc: &'a Document, id: &str) -> Result<Option<Target>, String> {
        if self.0.is_none() {
            let failed = |_| "Inline SVG reference index reservation failed.".to_string();
            let mut found = HashMap::new();
            let mut stack = Vec::new();
            stack.try_reserve(1).map_err(failed)?;
            stack.push((0usize, None));
            let mut visited = 0usize;
            while let Some((at, parent)) = stack.pop() {
                visited += 1;
                if visited > doc.nodes.len() {
                    return Err("Inline SVG document topology is cyclic or duplicated.".into());
                }
                let Some(node) = doc.nodes.get(at) else { continue };
                if let NodeKind::Element { .. } = &node.kind {
                    if let Some(name) = doc.attr(at, "id") {
                        found.try_reserve(1).map_err(failed)?;
                        found.entry(name).or_insert(Target { node: at, parent });
                    }
                    // Template contents belong to a separate inert document.
                    if doc.parked_template(at) { continue; }
                }
                stack.try_reserve(node.children.len()).map_err(failed)?;
                stack.extend(node.children.iter().rev().map(|&child| (child, Some(at))));
            }
            self.0 = Some(found);
        }
        Ok(self.0.as_ref().and_then(|found| found.get(id)).copied()
            .filter(|target| doc.nodes[target.node].namespace == Namespace::Svg))
    }
}

/// The reference of an element other than a link. The attribute without a
/// namespace wins, even if its value is not usable.
fn address<'a>(tag: &str, attrs: &'a [crate::html::Attribute]) -> Option<&'a str> {
    let find = |plain: bool| attrs.iter().find(|a| if plain { a.name.html_is("href") }
        else { a.name.matches(Some("http://www.w3.org/1999/xlink"), "href") });
    find(true).or_else(|| find(false)).filter(|_| tag != "a").map(|a| a.value.as_str())
}

/// Collect local fragment targets from attributes, inline declarations and the
/// computed values.
fn references(tag: &str, attrs: &[crate::html::Attribute], style: &crate::image::SvgStyle, out: &mut Vec<String>) -> Result<(), String> {
    let mut push = |id: &str| -> Result<(), String> {
        if !id.is_empty() {
            out.try_reserve(1).map_err(|_| "Inline SVG reference reservation failed.")?;
            out.push(id.to_owned());
        }
        Ok(())
    };
    if let Some(id) = address(tag, attrs).and_then(crate::svg_reference::fragment) {
        push(id)?;
    }
    for attr in attrs.iter().filter(|a| a.name.namespace.is_empty() && a.value.contains('(')) {
        for id in crate::svg_reference::local_urls(&crate::svg_reference::named(&attr.value, None)) { push(id)?; }
    }
    for id in style.local_targets() { push(id)?; }
    Ok(())
}

/// Elements that an animation needs in the drawing: a path, or what one of
/// its values names.
fn animated_references(attrs: &[crate::html::Attribute], out: &mut Vec<String>) -> Result<(), String> {
    let mut push = |id: &str| -> Result<(), String> {
        out.try_reserve(1).map_err(|_| "Inline SVG reference reservation failed.")?;
        out.push(id.to_owned());
        Ok(())
    };
    let link = |name: &crate::html::AttributeName| name.html_is("href") || name.matches(Some("http://www.w3.org/1999/xlink"), "href");
    let links = attrs.iter().any(|a| a.name.html_is("attributeName") && a.value.trim().ends_with("href"));
    for attr in attrs {
        for id in crate::svg_reference::local_urls(&attr.value) { push(id)?; }
        let value = matches!(attr.name.qualified.as_str(), "values" | "from" | "to");
        if link(&attr.name) || links && value {
            for id in attr.value.split(';').filter_map(|part| crate::svg_reference::fragment(part.trim())).filter(|id| !id.is_empty()) { push(id)?; }
        }
    }
    Ok(())
}

fn source<'a>(doc: &'a Document, root: usize, computed:&css::ComputedProperties, targets: &mut Targets<'a>, files: &mut Files, interrupt: Option<&crate::javascript::ExecutionInterrupt>) -> Result<DrawnSource, String> {
    let mut writer = Writer { doc, computed, interrupt, files, foreign: Vec::new(), out: String::new(), geometry: Vec::new(), elements: Vec::new(), links: Vec::new(), moves: false, geometry_bytes: 0,
        backing_seen: Default::default(), defined: Default::default(), wanted: Vec::new() };
    writer.subtree(root)?;
    // Copy only the definitions this island needs, after its own content, so
    // its own identifiers stay first. A definitions element keeps them unpainted
    // and carries the original parent's values for definition inheritance.
    let mut next = 0usize;
    let mut reopened = false;
    // The names of outside elements, and the identifiers they have here.
    let mut aliases = Vec::new();
    while next < writer.wanted.len() {
        let id = std::mem::take(&mut writer.wanted[next]);
        next += 1;
        if writer.defined.contains(&id) { continue; }
        if let Some((sheet, address)) = crate::svg_reference::outside(&id) {
            if let Some(target) = writer.outside(sheet, &address, root)? { aliases.push((id.clone(), target)); }
            writer.define(&id)?;
            continue;
        }
        let Some(target) = targets.find(doc, &id)? else {
            // Remember the miss. The renderer applies unresolved behavior.
            writer.define(&id)?;
            continue;
        };
        if !reopened {
            // Reopen the root element to append inside it.
            let content = writer.out.strip_suffix("</svg>").ok_or("Inline SVG root is unavailable.")?.len();
            writer.out.truncate(content);
            reopened = true;
        }
        let parent = parent_style(doc, computed, target.parent)?;
        writer.record(&parent, target.parent.unwrap_or(target.node), None)?;
        append(&mut writer.out, "<defs>")?;
        writer.subtree(target.node)?;
        append(&mut writer.out, "</defs>")?;
    }
    if (!writer.foreign.is_empty() || !aliases.is_empty()) && !reopened {
        let content = writer.out.strip_suffix("</svg>").ok_or("Inline SVG root is unavailable.")?.len();
        writer.out.truncate(content);
        reopened = true;
    }
    for (number, foreign) in std::mem::take(&mut writer.foreign).into_iter().enumerate() {
        writer.foreign(number, foreign)?;
    }
    for (name, target) in aliases {
        writer.push(crate::image::SvgStyle::foreign(), root, Default::default(), None)?;
        append(&mut writer.out, "<defs id=\"")?;
        escaped(&mut writer.out, &name)?;
        append(&mut writer.out, "\" href=\"#")?;
        escaped(&mut writer.out, &target)?;
        append(&mut writer.out, "\"></defs>")?;
    }
    if reopened { append(&mut writer.out, "</svg>")?; }
    let given = if !writer.moves || !doc.nodes.animated() { Vec::new() } else {
        writer.elements.iter().enumerate().filter(|(_, element)| doc.is_animation(element.node))
            .map(|(at, element)| (at, doc.svg_times.given(element.node))).filter(|(_, given)| *given != Default::default()).collect()
    };
    let begun = (writer.moves && doc.nodes.animated()).then(|| doc.svg_times.clock(root).begun());
    Ok(DrawnSource { given, begun, text: writer.out, geometry: writer.geometry, elements: writer.elements, links: writer.links, moves: writer.moves })
}

/// The content of one drawing as the painter would read it, for scripts that
/// measure it. It asks for no files.
pub(crate) fn drawn_source(doc: &Document, root: usize, computed: &css::ComputedProperties, interrupt: Option<&crate::javascript::ExecutionInterrupt>) -> Result<DrawnSource, String> {
    source(doc, root, computed, &mut Targets(None), &mut Files::default(), interrupt)
}

#[cfg(test)]
pub(super) fn drawn_values(doc: &Document, computed: &css::ComputedProperties, root: usize) -> Vec<crate::image::SvgStyle> {
    source(doc, root, computed, &mut Targets(None), &mut Files::default(), None).unwrap().geometry
}

fn parent_style(doc: &Document, computed: &css::ComputedProperties, parent: Option<usize>) -> Result<crate::image::SvgStyle, String> {
    let parent = parent.filter(|&at| doc.nodes[at].namespace == Namespace::Svg);
    let mut style = match parent {
        Some(at) => computed.read_svg_geometry(at).map_err(|_| "Inline SVG computed geometry is unavailable.")?.cloned(),
        None => None,
    }.unwrap_or_else(|| crate::image::SvgStyle::new(16., 16.));
    style.detach();
    Ok(style)
}

/// Elements of one file that a drawing needs.
struct Foreign {
    sprite: std::sync::Arc<crate::image::SvgSprite>,
    elements: Vec<usize>,
    /// The first element of the page that needs the file.
    node: usize,
    /// The `use` elements that name them, with their records.
    hosts: Vec<(usize, usize)>,
}

struct Writer<'a> {
    doc: &'a Document,
    computed: &'a css::ComputedProperties,
    interrupt: Option<&'a crate::javascript::ExecutionInterrupt>,
    files: &'a mut Files,
    foreign: Vec<Foreign>,
    out: String,
    geometry: Vec<crate::image::SvgStyle>,
    elements: Vec<DrawnElement>,
    links: Vec<(usize, String)>,
    moves: bool,
    geometry_bytes: usize,
    backing_seen: std::collections::HashSet<usize>,
    defined: std::collections::HashSet<String>,
    wanted: Vec<String>,
}

impl Writer<'_> {
    fn define(&mut self, id: &str) -> Result<(), String> {
        self.defined.try_reserve(1).map_err(|_| "Inline SVG identifier reservation failed.")?;
        self.defined.insert(id.to_owned());
        Ok(())
    }

    /// The reference that the renderer follows. An empty one names nothing.
    fn reference(&mut self, tag: &str, address: &str, node: usize) -> Result<String, String> {
        if crate::svg_reference::fragment(address).is_some() || crate::image_data::is_data(address) {
            self.moves |= matches!(tag, "image" | "feImage") && crate::image::svg_data_moves(address);
            return Ok(address.to_owned());
        }
        let (file, fragment) = address.split_once('#').unwrap_or((address, ""));
        if matches!(tag, "image" | "feImage") && !address.trim().is_empty() {
            let wanted = Wanted::Picture { address: address.to_owned(), cors: crate::http::CorsSettingsMode::from_attribute(self.doc.attr(node, "crossorigin")) };
            if let Some(Resource::Picture(picture)) = self.files.available.get(&wanted) {
                let record = self.geometry.last_mut().ok_or("Inline SVG computed geometry is absent.")?;
                record.set_picture(picture.clone());
                self.moves |= picture.moves();
            }
            self.files.want(wanted)?;
            return Ok(String::new());
        }
        if !matches!(tag, "use" | "linearGradient" | "radialGradient" | "pattern" | "textPath") || file.trim().is_empty() {
            return Ok(String::new());
        }
        let host = (tag == "use").then(|| self.geometry.len() - 1);
        Ok(self.element(file, None, fragment, node, host)?.map_or_else(String::new, |id| format!("#{id}")))
    }

    /// The identifier in this drawing of an element that a value names.
    fn outside(&mut self, sheet: Option<usize>, address: &str, node: usize) -> Result<Option<String>, String> {
        let Some((file, fragment)) = address.split_once('#') else { return Ok(None) };
        self.element(file, sheet, fragment, node, None)
    }

    /// Ask for a file. If it is there, add its element to the drawing and
    /// return the identifier. A host is the record of a `use` element.
    fn element(&mut self, file: &str, sheet: Option<usize>, fragment: &str, node: usize, host: Option<usize>) -> Result<Option<String>, String> {
        let wanted = Wanted::Elements { address: file.to_owned(), sheet };
        self.files.want(wanted.clone())?;
        let failed = |_| "Inline SVG reference reservation failed.".to_string();
        let sprite = match self.files.available.get(&wanted) {
            Some(Resource::Document) => {
                self.wanted.try_reserve(1).map_err(failed)?;
                self.wanted.push(fragment.to_owned());
                return Ok(Some(fragment.to_owned()));
            }
            Some(Resource::File(file)) => match file.elements() { Some(sprite) => sprite.clone(), None => return Ok(None) },
            _ => return Ok(None),
        };
        let Some(element) = sprite.find(fragment) else { return Ok(None) };
        let number = match self.foreign.iter().position(|foreign| std::sync::Arc::ptr_eq(&foreign.sprite, &sprite)) {
            Some(number) => number,
            None => {
                self.foreign.try_reserve(1).map_err(failed)?;
                self.foreign.push(Foreign { sprite, elements: Vec::new(), node, hosts: Vec::new() });
                self.foreign.len() - 1
            }
        };
        let foreign = &mut self.foreign[number];
        if let Some(record) = host {
            foreign.hosts.try_reserve(1).map_err(failed)?;
            foreign.hosts.push((node, record));
        }
        if !foreign.elements.contains(&element) {
            foreign.elements.try_reserve(1).map_err(failed)?;
            foreign.elements.push(element);
        }
        Ok(Some(foreign.sprite.name(element, number)))
    }

    /// Append elements of a file. They are definitions, and take the values
    /// of the page only where a `use` element draws them.
    fn foreign(&mut self, number: usize, foreign: Foreign) -> Result<(), String> {
        let piece = foreign.sprite.piece(&foreign.elements, number)?;
        let node = foreign.node;
        let window = |writer: &Self, node| writer.computed.read_svg_geometry(node).ok().flatten().filter(|_| piece.window);
        let mut outside = crate::image::SvgStyle::new(16., 16.);
        outside.share(HashMap::new(), window(self, node));
        self.push(outside, node, Default::default(), None)?;
        append(&mut self.out, "<defs>")?;
        append(&mut self.out, &piece.text)?;
        append(&mut self.out, "</defs>")?;
        for &events in &piece.events {
            self.push(crate::image::SvgStyle::foreign(), node, events, None)?;
        }
        for (node, record) in foreign.hosts {
            let mut variables = HashMap::new();
            for name in &piece.variables {
                if let Some(value) = self.computed.read(node, name).map_err(|_| "Inline SVG computed variables are unavailable.")? {
                    variables.insert(name.clone(), value.to_owned());
                }
            }
            let window = window(self, node);
            self.geometry[record].share(variables, window);
        }
        Ok(())
    }

    fn record(&mut self, value: &crate::image::SvgStyle, node: usize, link: Option<usize>) -> Result<(), String> {
        let events = self.computed.read_presentation(node).ok().flatten().map_or_else(Default::default, |style| style.pointer_events);
        let mut value = value.clone();
        if let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind {
            value.keep_window(attrs.iter().map(|attr| attr.value.as_str()));
        }
        self.push(value, node, events, link)
    }

    fn push(&mut self, value: crate::image::SvgStyle, node: usize, events: css::PointerEvents, link: Option<usize>) -> Result<(), String> {
        self.elements.try_reserve(1).map_err(|_| "Inline SVG element reservation failed.")?;
        self.elements.push(DrawnElement { node, events, link });
        let Self { geometry, geometry_bytes, backing_seen, out, .. } = self;
        geometry.try_reserve(1).map_err(|_|"Inline SVG computed geometry reservation failed.")?;
        for (identity,bytes) in value.backing_records().into_iter().flatten(){if !backing_seen.contains(&identity){backing_seen.try_reserve(1).map_err(|_|"Inline SVG backing identity reservation failed.")?;backing_seen.insert(identity);*geometry_bytes=geometry_bytes.checked_add(bytes).ok_or("Inline SVG computed style backing overflow.")?;}}
        geometry.push(value);
        if geometry.capacity().checked_mul(std::mem::size_of::<crate::image::SvgStyle>()).and_then(|n|n.checked_add(*geometry_bytes)).and_then(|n|n.checked_add(out.capacity())).is_none_or(|bytes|bytes>crate::image::MAX_INPUT_BYTES) {return Err("Inline SVG computed geometry exceeds source cache allowance.".into());}
        Ok(())
    }

    fn subtree(&mut self, root: usize) -> Result<(), String> {
        let (doc, computed, interrupt) = (self.doc, self.computed, self.interrupt);
        let mut stack = Vec::new();
        stack
            .try_reserve(1)
            .map_err(|_| "Inline SVG traversal reservation failed.")?;
        stack.push((root, false));
        // Whether each open element is, or belongs to, a text element.
        let mut texts = Vec::new();
        // The innermost link of each open element.
        let mut links: Vec<Option<usize>> = Vec::new();
        let mut visited = 0usize;
        while let Some((id, end)) = stack.pop() {
            if interrupt.is_some_and(|signal| signal.is_cancelled()) { return Err("Inline SVG rendering cancelled.".into()); }
            let node = doc
                .nodes
                .get(id)
                .ok_or("Inline SVG child is unavailable.")?;
            if end {
                let NodeKind::Element { tag, .. } = &node.kind else {
                    unreachable!()
                };
                texts.pop();
                links.pop();
                append(&mut self.out, "</")?;
                append(&mut self.out, tag)?;
                append(&mut self.out, ">")?;
                continue;
            }
            visited = visited
                .checked_add(1)
                .filter(|&n| n <= doc.nodes.len())
                .ok_or("Inline SVG topology is cyclic or duplicated.")?;
            match &node.kind {
                NodeKind::Element { tag, attrs, .. } => {
                    let content = if node.namespace == Namespace::Svg { crate::image::svg_content(tag) } else { None };
                    // Unknown elements and HTML never render, with all they contain.
                    let Some(drawn) = content else { continue };
                    let value=computed.read_svg_geometry(id).map_err(|_|"Inline SVG computed geometry is unavailable.")?.ok_or("Inline SVG computed geometry is absent.")?;
                    let mut link = links.last().copied().flatten();
                    if let Some(address) = super::anchor::address(doc, id).filter(|_| tag == "a") {
                        self.links.try_reserve(1).map_err(|_| "Inline SVG link reservation failed.")?;
                        self.links.push((id, address.to_owned()));
                        link = Some(self.links.len() - 1);
                    }
                    self.record(value, id, link)?;
                    // Animation elements are read for their attributes.
                    let moves = crate::image::svg_animates(tag);
                    self.moves |= moves;
                    if drawn { references(tag, attrs, value, &mut self.wanted)?; }
                    else if moves || tag == "mpath" { animated_references(attrs, &mut self.wanted)?; }
                    if let Some(id) = doc.attr(id, "id") { self.define(id)?; }
                    append(&mut self.out, "<")?;
                    append(&mut self.out, tag)?;
                    let mut kept = 0usize;
                    if let Some(address) = address(tag, attrs).filter(|_| drawn || moves || tag == "mpath") {
                        // Other files are never requested for an animation.
                        let address = if drawn { self.reference(tag, address, id)? }
                            else { crate::svg_reference::fragment(address).map_or("", |_| address).to_owned() };
                        append(&mut self.out, " href=\"")?;
                        escaped(&mut self.out, &address)?;
                        append(&mut self.out, "\"")?;
                        kept = 1;
                    }
                    for attr in attrs {
                        // Their fill attribute is not a paint.
                        let key = if moves && attr.name.html_is("fill") { Some("fill") } else { render_attribute(attr) };
                        let Some(key) = key.filter(|key| drawn || moves || *key == "id") else { continue };
                        // The renderer reads at most this many per element.
                        kept += 1;
                        if kept > 64 { break; }
                        append(&mut self.out, " ")?;
                        append(&mut self.out, key)?;
                        append(&mut self.out, "=\"")?;
                        escaped(&mut self.out, &crate::svg_reference::named(&attr.value, None))?;
                        append(&mut self.out, "\"")?;
                    }
                    append(&mut self.out, ">")?;
                    if !drawn && tag != "animateMotion" || foreign::holds(doc, id) {
                        // Preserve IDs and matching geometry indices in the image tree.
                        // Descriptions, styles, scripts and HTML stay in the DOM.
                        append(&mut self.out, "</")?;
                        append(&mut self.out, tag)?;
                        append(&mut self.out, ">")?;
                        continue;
                    }
                    stack
                        .try_reserve(node.children.len().saturating_add(1))
                        .map_err(|_| "Inline SVG traversal reservation failed.")?;
                    texts.try_reserve(1).map_err(|_| "Inline SVG traversal reservation failed.")?;
                    links.try_reserve(1).map_err(|_| "Inline SVG traversal reservation failed.")?;
                    links.push(link);
                    texts.push(tag == "text" || texts.last() == Some(&true));
                    stack.push((id, true));
                    stack.extend(node.children.iter().rev().map(|&child| (child, false)));
                }
                // Only text content elements show their characters.
                NodeKind::Text(text) | NodeKind::Cdata(text) if texts.last() == Some(&true) => escaped(&mut self.out, text)?,
                _ => {}
            }
        }
        Ok(())
    }
}

type Images = HashMap<usize, std::sync::Arc<Bitmap>>;

/// The files that drawings name, as written in the page.
#[derive(Default)]
pub(super) struct Files {
    pub(super) available: super::svg_sprites::Available,
    pub(super) wanted: Vec<Wanted>,
}

impl Files {
    fn want(&mut self, file: Wanted) -> Result<(), String> {
        if !self.wanted.contains(&file) {
            self.wanted.try_reserve(1).map_err(|_| "Inline SVG reference reservation failed.")?;
            self.wanted.push(file);
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct WorkerSvg {
    sources: HashMap<usize, Source>,
    pixels: Images,
    source_scan_complete: bool,
    /// The state of the clocks and given times at the last scan.
    times: u64,
    files: Files,
    #[cfg(test)]
    source_scans: usize,
}

pub(super) struct SvgTurn {
    pub(super) cascade: Option<css::CascadeOutput>,
    pub(super) images: Images,
    pub(super) sizes: HashMap<usize, (usize, usize)>,
    pub(super) notice: String,
    started: std::time::Instant,
}

impl WorkerSvg {
    /// Supply the files that have arrived. Drawings change with them.
    pub(super) fn supply(&mut self, available: &super::svg_sprites::Available) {
        if !super::svg_sprites::same(&self.files.available, available) {
            self.files.available = available.clone();
            self.source_scan_complete = false;
        }
    }

    pub(super) fn wanted_files(&self) -> Vec<Wanted> { self.files.wanted.clone() }

    pub(super) fn prepare(&mut self, document: &Document, controls: &dyn css::control_states::Controls, styles: &HashMap<usize, String>,
        cache: &mut Option<css::StylesheetCache>, fonts: &crate::fonts::Book,
        images: &Images, sizes: &HashMap<usize, (usize, usize)>, old_inline: &std::collections::HashSet<usize>,
        cascade: Option<css::CascadeOutput>, reuse_sources: bool,
        interrupt: &crate::javascript::ExecutionInterrupt) -> Option<SvgTurn> {
        if self.sources.is_empty() && old_inline.is_empty() && !(0..document.nodes.len())
            .any(|n| document.nodes[n].namespace == Namespace::Svg || crate::mathml::is_root(document, n)) {
            self.files.wanted.clear();
            return None;
        }
        let mut images = images.clone();
        let mut sizes = sizes.clone();
        for id in old_inline { images.remove(id); sizes.remove(id); }
        // Previously rendered pixels may now compete with newly loaded
        // resources. Re-admit on the ordinary path if the union no longer fits.
        let bytes = images.values().chain(self.pixels.values()).try_fold(0usize, |sum, image|
            sum.checked_add(image.pixels.capacity().checked_mul(std::mem::size_of::<u32>())?));
        if bytes.is_some_and(|n| n <= loader::MAX_DECODED_IMAGE_BYTES) {
            images.extend(self.pixels.drain());
        } else {
            self.pixels.clear();
        }
        let started = std::time::Instant::now();
        let mut notice = String::new();
        let mut cascade = cascade;
        // The viewport cascade cache pins the DOM generation, style inputs,
        // media environment and affected form state. An earlier complete scan
        // therefore supplies the same SVG source and intrinsic geometry.
        // Resource pixels still pass the union limit above and the viewport
        // raster checks in finish below on every projection.
        let times = document.svg_times.changes();
        if !(reuse_sources && self.source_scan_complete && self.times == times) {
            self.times = times;
            #[cfg(test)]
            { self.source_scans += 1; }
            self.source_scan_complete = refresh_sources(document, controls, styles, cache, fonts, &mut images, &mut self.sources, &mut self.files,
                &mut notice, started, Some(interrupt), Some(&mut cascade));
        }
        sizes.extend(self.sources.iter().filter_map(|(&id, source)| source.intrinsic.map(|size| (id, size))));
        Some(SvgTurn { images, sizes, notice, started, cascade })
    }

    #[cfg(test)]
    pub(super) fn source_scans_for_test(&self) -> usize { self.source_scans }

    pub(super) fn finish(&mut self, turn: &mut SvgTurn, viewport: &mut layout::ViewportLayout, around: Surroundings<'_>,
        interrupt: &crate::javascript::ExecutionInterrupt) -> Images {
        refresh_viewports(viewport, around, &mut turn.images, &mut self.sources, &mut turn.notice, turn.started, Some(interrupt));
        self.pixels = self.sources.keys().filter_map(|&id| turn.images.get(&id).cloned().map(|image| (id, image))).collect();
        self.pixels.clone()
    }
}

impl App {
    pub(super) fn sync_inline_svg_viewports(&mut self, started: std::time::Instant) -> bool {
        let around = Surroundings { document: &self.document, forms: &self.forms, scripting: self.scripting.as_ref(), backgrounds: &self.backgrounds, fonts: &self.fonts };
        refresh_viewports(&mut self.page, around, &mut self.images, &mut self.inline_svg_sources, &mut self.status, started, None)
    }
    pub(super) fn sync_inline_svg(&mut self, started: std::time::Instant) -> bool {
        let mut files = Files { available: self.svg_sprites.available(), wanted: Vec::new() };
        let complete = refresh_sources(&self.document, &super::live_controls(&self.document, &self.forms, self.scripting.as_ref()), &self.styles, &mut self.stylesheet_cache, &self.fonts,
            &mut self.images, &mut self.inline_svg_sources, &mut files, &mut self.status, started, None, None);
        if !self.sync_svg_resources(std::mem::take(&mut files.wanted)) { return complete; }
        // A file that is already here can be drawn at once.
        files.available = self.svg_sprites.available();
        refresh_sources(&self.document, &super::live_controls(&self.document, &self.forms, self.scripting.as_ref()), &self.styles, &mut self.stylesheet_cache, &self.fonts,
            &mut self.images, &mut self.inline_svg_sources, &mut files, &mut self.status, started, None, None)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn refresh_viewports(page: &mut layout::ViewportLayout, around: Surroundings<'_>, images: &mut Images, sources: &mut HashMap<usize, Source>,
    status: &mut String, started: std::time::Instant, interrupt: Option<&crate::javascript::ExecutionInterrupt>) -> bool {
        let mut success=true;
        let mut drawings = HashMap::new();
        let (zoom, fonts) = (page.zoom, around.fonts.of_page());
        for item in &page.items {
            let (node, width, height) = match *item {
                layout::PaintItem::Image { node, width, height, .. } => (node, width, height),
                // The button owns the paint item. Its SVG still needs a real
                // viewport for viewBox fitting and absolute user coordinates.
                layout::PaintItem::Control(index) if !page.button_icons.is_empty() => {
                    let Some(icon) = page.button_icons.get(&page.controls[index].node) else {
                        continue;
                    };
                    (icon.node, icon.width, icon.height)
                }
                _ => continue,
            };
            if width <= 0 || height <= 0 {
                continue;
            }
            let target = crate::image::DrawingView { size: (width as usize, height as usize), zoom, fonts: fonts.clone() };
            let Some(content) = sources.get(&node).map(|source| source.content.clone()) else {
                continue;
            };
            let insets = page.foreign.get_mut(&node).map_or_else(Default::default, |contents| {
                let (insets, painted) = foreign::paint(contents, &|node| content.elements.iter().position(|element| element.node == node), around, images, sources, status, started, interrupt);
                success &= painted;
                insets
            });
            let Some(source) = sources.get_mut(&node) else {
                continue;
            };
            if insets != *source.insets {
                source.insets = std::sync::Arc::new(insets);
                source.viewport = None;
                images.remove(&node);
            }
            if source.unseen.iter().any(|wait| !wait.hides()) {
                source.unseen.clear();
                (source.viewport, source.formula) = (None, None);
                source.drawing = source.drawing.as_ref().map(Drawing::turned);
                images.remove(&node);
            }
            let formula = page.formulas.get(&node);
            // The button is the target of its icon, which only moves.
            if formula.is_none() && (matches!(item, layout::PaintItem::Image { .. }) || source.content.moves) {
                if source.drawing.as_ref().is_none_or(|drawing| !drawing.matches(&source.content, &target, source.clock, &source.insets)) {
                    source.drawing = Some(std::sync::Arc::new(Drawing::new(source.content.clone(), target.clone(), source.clock, source.insets.clone())));
                }
                drawings.extend(source.drawing.clone().map(|drawing| (node, drawing)));
            }
            if formula.is_some() && formula == source.formula.as_ref() && images.contains_key(&node) { continue; }
            if formula.is_none() && source.viewport.as_ref() == Some(&target) && images.contains_key(&node) {
                continue;
            }
            if formula.is_none() && target.plain() && images
                .get(&node)
                .is_some_and(|image| (image.width, image.height) == target.size)
            {
                source.viewport = Some(target);
                continue;
            }
            source.viewport = None;
            images.remove(&node);
            source.formula = None;
            around.fonts.page_fonts.take_unseen();
            source.unseen = formula.map(|formula| formula.unseen()).unwrap_or_default();
            let bitmap = if let Some(formula) = formula {
                formula.paint(&|| !interrupt.is_some_and(|signal| signal.is_cancelled())
                    && started.elapsed() <= std::time::Duration::from_secs(45))
            } else { crate::image::decode_with_insets(
                source.content.text.as_bytes(),
                &target,
                &source.content.geometry,
                &source.insets,
                &|| {
                    if interrupt.is_some_and(|signal| signal.is_cancelled()) || started.elapsed() > std::time::Duration::from_secs(45) {
                        Err("Inline SVG image work budget exhausted.".into())
                    } else {
                        Ok(())
                    }
                },
            ) };
            if formula.is_none() { source.unseen = around.fonts.page_fonts.take_unseen(); }
            match bitmap {
                Ok(bitmap) => {
                    let used = images.values().try_fold(0usize, |n, image| {
                        image
                            .pixels
                            .capacity()
                            .checked_mul(std::mem::size_of::<u32>())
                            .and_then(|b| n.checked_add(b))
                    });
                    let bytes = bitmap
                        .pixels
                        .capacity()
                        .checked_mul(std::mem::size_of::<u32>());
                    if used
                        .zip(bytes)
                        .and_then(|(a, b)| a.checked_add(b))
                        .is_some_and(|n| n <= loader::MAX_DECODED_IMAGE_BYTES)
                        && images.try_reserve(1).is_ok()
                    {
                        images.insert(node, std::sync::Arc::new(bitmap));
                        source.viewport = Some(target);
                        source.formula = formula.cloned();
                    } else {
                        success=false;
                        *status =
                            "Inline SVG used viewport exceeds decoded image allowance.".into();
                    }
                }
                Err(error) => {success=false;*status = format!("Inline SVG was not painted: {error}");},
            }
        }
        // A drawing that was not painted is hit as a plain box.
        drawings.retain(|node, _| images.contains_key(node));
        page.drawings = drawings;
        success
    }

#[allow(clippy::too_many_arguments)]
pub(super) fn refresh_sources(document: &Document, controls: &dyn css::control_states::Controls, styles: &HashMap<usize, String>, cache: &mut Option<css::StylesheetCache>, fonts: &crate::fonts::Book,
    images: &mut Images, sources: &mut HashMap<usize, Source>, files: &mut Files, status: &mut String, started: std::time::Instant,
    interrupt: Option<&crate::javascript::ExecutionInterrupt>, layout: Option<&mut Option<css::CascadeOutput>>) -> bool {
    refresh_sources_in(vec![0], document, controls, styles, cache, fonts, images, sources, files, status, started, interrupt, layout)
}

/// Read the drawings in parts of a document.
#[allow(clippy::too_many_arguments)]
fn refresh_sources_in(mut stack: Vec<usize>, document: &Document, controls: &dyn css::control_states::Controls, styles: &HashMap<usize, String>, cache: &mut Option<css::StylesheetCache>, fonts: &crate::fonts::Book,
    images: &mut Images, sources: &mut HashMap<usize, Source>, files: &mut Files, status: &mut String, started: std::time::Instant,
    interrupt: Option<&crate::javascript::ExecutionInterrupt>, mut layout: Option<&mut Option<css::CascadeOutput>>) -> bool {
        let mut success=true;
        let mut previous = std::mem::take(sources);
        files.wanted.clear();
        let mut source_budget = SourceBudget::default();
        let mut targets = Targets::default();
        let mut computed = layout.as_deref().and_then(Option::as_ref)
            .map(|cascade| Ok(cascade.computed_properties.clone()));
        let mut visited = 0usize;
        while let Some(id) = stack.pop() {
            if interrupt.is_some_and(|signal| signal.is_cancelled()) { return false; }
            visited += 1;
            if visited > document.nodes.len() {
                success=false;*status="Inline SVG document topology is cyclic or duplicated.".into();
                break;
            }
            let Some(node) = document.nodes.get(id) else {
                success=false;*status="Inline SVG document node is unavailable.".into();
                break;
            };
            if node.namespace == Namespace::Svg
                && matches!(&node.kind, NodeKind::Element { tag, .. } if tag=="svg")
            {
                if computed.is_none() {
                    let mut work=usize::MAX;let mut copies=usize::MAX;
                    let mut budget=css::CssBudget::new(&mut work,&mut copies).with_deadline(Some(started+std::time::Duration::from_secs(45))).with_interrupt(interrupt.cloned());
                    let cascade=css::compute_with_environment_and_properties_budgeted_cached(document,styles,Some(controls),css::glyph_units::Surroundings{window:document.media_environment,fonts:Some(fonts)},&mut budget,cache.as_ref());
                    computed = Some(cascade.map(|output| {
                        *cache = output.stylesheet_cache.clone();
                        // HTML layout and inline SVG use the same cascade.
                        // Keep SVG traversal and raster admission on its own deadline.
                        if let Some(slot) = layout.take() {
                            let properties = output.computed_properties.clone();
                            *slot = Some(output);
                            properties
                        } else {
                            output.computed_properties
                        }
                    }));
                }
                let candidate = if interrupt.is_some_and(|signal| signal.is_cancelled()) || started.elapsed()>std::time::Duration::from_secs(45) {Err("Inline SVG image work budget exhausted.".into())} else {match computed.as_ref().unwrap() {Ok(values)=>source(document,id,values,&mut targets,files,interrupt),Err(error)=>Err(error.clone())}};
                let old = previous.remove(&id);
                match candidate {
                    Ok(content) => {
                        // Drawings can have pages with drawings inside.
                        stack.extend(foreign::contents(document, &content, id));
                        if sources.try_reserve(1).is_err()
                            || source_budget.admit(&content, crate::image::MAX_INPUT_BYTES).is_none()
                        {
                            images.remove(&id);
                            success=false;
                            *status =
                                "Inline SVG source cache allowance or reservation exhausted."
                                    .into();
                            continue;
                        }
                        let unchanged = old.as_ref().is_some_and(|s| {
                            s.content.text == content.text && s.content.geometry == content.geometry
                                && (images.contains_key(&id) || matches!(s.intrinsic, Some((0, _) | (_, 0))))
                        });
                        // Pixels can stay valid when only the targets have changed.
                        let content = match &old {
                            Some(old) if *old.content == content => old.content.clone(),
                            _ => std::sync::Arc::new(content),
                        };
                        let mut intrinsic = old.as_ref().and_then(|s| s.intrinsic);
                        let mut viewport = old.as_ref().and_then(|s| s.viewport.clone());
                        if !unchanged {
                            intrinsic = None;
                            viewport = None;
                            images.remove(&id);
                            let bitmap = crate::image::inline_svg_intrinsic(content.text.as_bytes(), &content.geometry, &|| {
                                if interrupt.is_some_and(|signal| signal.is_cancelled()) || started.elapsed() > std::time::Duration::from_secs(45) {
                                    Err("Inline SVG image work budget exhausted.".into())
                                } else {
                                    Ok(())
                                }
                            });
                            match bitmap {
                                Ok(crate::image::SvgRaster::Empty(width, height)) => {
                                    intrinsic = Some((width, height));
                                }
                                Ok(crate::image::SvgRaster::Painted(bitmap)) => {
                                    intrinsic = Some((bitmap.width, bitmap.height));
                                    let used = images.values().try_fold(0usize, |n, image| {
                                        image
                                            .pixels
                                            .capacity()
                                            .checked_mul(std::mem::size_of::<u32>())
                                            .and_then(|bytes| n.checked_add(bytes))
                                    });
                                    let bytes = bitmap
                                        .pixels
                                        .capacity()
                                        .checked_mul(std::mem::size_of::<u32>());
                                    if used
                                        .zip(bytes)
                                        .and_then(|(used, bytes)| used.checked_add(bytes))
                                        .is_some_and(|total| {
                                            total <= loader::MAX_DECODED_IMAGE_BYTES
                                        })
                                        && images.try_reserve(1).is_ok()
                                    {
                                        images.insert(id, std::sync::Arc::new(bitmap));
                                    } else {
                                        success=false;
                                        *status = "Inline SVG decoded image allowance or reservation exhausted.".into();
                                    }
                                }
                                Err(error) => {
                                    success=false;
                                    *status = format!("Inline SVG was not painted: {error}");
                                }
                            }
                        }
                        sources.insert(
                            id,
                            Source {
                                insets: if unchanged { old.as_ref().map(|old| old.insets.clone()).unwrap_or_default() } else { Default::default() },
                                unseen: if unchanged { old.as_ref().map(|old| old.unseen.clone()).unwrap_or_default() } else { Vec::new() },
                                drawing: old.and_then(|old| old.drawing),
                                content,
                                intrinsic,
                                viewport,
                                formula: None,
                                clock: document.svg_times.clock(id),
                            },
                        );
                    }
                    Err(error) => {
                        success=false;
                        images.remove(&id);
                        *status = format!("Inline SVG was not painted: {error}");
                    }
                }
                continue;
            }
            if crate::mathml::is_root(document, id) {
                // Layout supplies the picture. This entry only owns its pixels.
                let source = previous.remove(&id).filter(|source| source.formula.is_some()).unwrap_or_else(|| {
                    images.remove(&id);
                    Source { content: Default::default(), drawing: None, insets: Default::default(), intrinsic: None, viewport: None, formula: None, clock: Clock::new(started), unseen: Vec::new() }
                });
                if sources.try_reserve(1).is_err() {
                    images.remove(&id);
                    success=false;*status="Inline SVG source cache reservation failed.".into();
                    continue;
                }
                sources.insert(id, source);
                // Text of a formula can hold drawings.
                if stack.try_reserve(node.children.len()).is_err() {
                    success=false;*status="Inline SVG traversal reservation failed.".into();
                    break;
                }
                stack.extend(node.children.iter().rev().copied());
                continue;
            }
            // Template descendants have their own inert tree, never a viewport.
            if crate::html::html_name(node) == "template" {
                continue;
            }
            if stack.try_reserve(node.children.len()).is_err() {
                success=false;*status="Inline SVG traversal reservation failed.".into();
                break;
            }
            stack.extend(node.children.iter().rev().copied());
        }
        for id in previous.keys() {
            images.remove(id);
        }
        success
    }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_inside_formula_text_is_painted() {
        let mut app = App::new();
        app.resize(400, 300);
        app.document = crate::html::parse("<!DOCTYPE html><body style='margin:0'><math><mtext>\
            <svg width=40 height=30><rect width=40 height=30 fill='#008080' /></svg></mtext></math>");
        app.forms = Forms::new(&app.document);
        app.reflow();
        let teal = app.draw().pixels.iter().filter(|&&pixel| pixel & 0xffffff == 0x008080).count();
        assert_eq!(teal, 1200);
    }

    #[test]
    fn inline_svg_title_keeps_search_icon_and_native_hit_without_a_caption() {
        for (container, metadata) in [
            ("div", ""),
            ("div", "<title id='label'>Search &amp; find</title>"),
            ("search", "<title id='label'>Search &amp; find</title>"),
        ] {
            let mut app = App::new();
            let source = format!(r##"<!doctype html><html><head><style>
                body{{margin:0;background:white}}
                button{{width:48px;height:40px;padding:0;background:white}}
                </style></head><body><{container}><form>
                <button aria-label="Search" type="submit"><span><search-icon>
                <svg width="24" height="24" viewBox="0 0 24 24">{metadata}
                  <path fill="#1976b2" d="M2 2H16V16H2Z M16 16H22V22H16Z"/>
                </svg></search-icon></span></button></form></{container}></body></html>"##);
            app.document = crate::html::parse_loaded_document_with_scripting(&source, true, &|| Ok(())).unwrap();
            app.forms = Forms::new(&app.document);
            app.reflow();
            let rect = &app.page.controls[0];
            let (x, y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
            assert_eq!(app.page.control_at(x, y), Some(rect.node));
            let caption = app.forms.controls[&rect.node].caption.clone();
            let title = app.document.title.clone();
            let top = app.content_top() - app.scroll;
            let canvas = app.draw();
            let pixel = |dx: i32, dy: i32| canvas.pixels[
                (top + y + dy) as usize * canvas.width + (x + dx) as usize
            ] & 0xffffff;
            assert_eq!(title, "", "{container}");
            assert_eq!(caption, "", "{container}");
            assert_eq!(pixel(-3, -3), 0x1976b2, "{container} icon");
            assert_eq!(pixel(7, 7), 0x1976b2, "{container} handle");
            assert_eq!(pixel(-7, 7), 0xffffff, "{container} background");
        }
    }

    #[test]
    fn inline_svg_title_does_not_consume_the_visible_button_label() {
        let mut app = App::new();
        app.document = crate::html::parse(&format!(
            "<form><button><svg width='24' height='24'><title>{}</title>\
             <rect width='20' height='20'/></svg> Find next</button></form>", "x".repeat(300)
        ));
        app.forms = Forms::new(&app.document);
        app.reflow();
        let button = app.page.controls[0].node;
        assert_eq!(app.forms.controls[&button].caption, "Find next");
        assert!(app.page.button_icons.is_empty());
    }

    #[test]
    fn inline_svg_search_form_paints_the_same_icon_as_a_div() {
        for container in ["div", "form"] {
            let mut app = App::new();
            app.document = crate::html::parse(&format!(r##"<!doctype html><html><head><style>
                html,body{{margin:0;background:white}}
                #icon{{position:absolute;left:10px;top:10px;width:24px;height:24px}}
                input{{position:absolute;left:42px;top:10px}}
                </style></head><body><{container}>
                <div><svg id="icon" width="24" height="24" viewBox="0 0 24 24">
                  <path d="M2 2H16V16H2Z M16 16H22V22H16Z" fill="#1976b2"/>
                </svg></div><input name="q" type="search">
                </{container}></body></html>"##));
            app.forms = Forms::new(&app.document);
            app.reflow();
            let y = (app.content_top() + 10 - app.scroll) as usize;
            let canvas = app.draw();
            let pixel = |x: usize, dy: usize| canvas.pixels[(y + dy) * canvas.width + 10 + x] & 0xffffff;
            assert_eq!(pixel(9, 9), 0x1976b2, "{container} body");
            assert_eq!(pixel(19, 19), 0x1976b2, "{container} handle");
            assert_eq!(pixel(5, 19), 0xffffff, "{container} background");
        }
    }

    #[test]
    fn inline_svg_zero_viewports_skip_paint_and_recover_after_resize() {
        let mut app = App::new();
        app.document = crate::html::parse(r#"<html><head><style>
            html,body{margin:0;background:white}
            #icon{position:absolute;left:10px;top:10px}
            #flat{height:0px}
            </style></head><body>
            <svg id="defs" width="0%" height="0"><symbol id="s"><path d="M1 2H3"/></symbol></svg>
            <svg id="flat" width="20" height="16"><rect width="20" height="16"/></svg>
            <svg id="icon" width="0px" height="16"><rect width="20" height="16" fill="red"/></svg>
            </body></html>"#);
        app.forms = Forms::new(&app.document);
        app.reflow();
        let id = |name: &str| (0..app.document.nodes.len())
            .find(|&i| app.document.attr(i, "id") == Some(name)).unwrap();
        let (defs, flat, icon) = (id("defs"), id("flat"), id("icon"));
        let check_empty = |app: &App| {
            assert!(!app.status.starts_with("Inline SVG"), "{}", app.status);
            for (id, size) in [(defs, (0, 0)), (flat, (20, 0)), (icon, (0, 16))] {
                assert_eq!(app.inline_svg_sources[&id].intrinsic, Some(size));
                assert!(!app.images.contains_key(&id));
                assert!(!app.page.items.iter().any(|item| matches!(
                    item, layout::PaintItem::Image { node, .. } if *node == id
                )));
            }
        };
        check_empty(&app);
        let resize = |app: &mut App, width: &str| {
            let NodeKind::Element { attrs, .. } = &mut app.document.nodes[icon].kind else { unreachable!() };
            attrs.iter_mut().find(|a| a.name.qualified == "width").unwrap().value = width.into();
            app.reflow();
        };
        for _ in 0..2 {
            resize(&mut app, "20");
            let bitmap = &app.images[&icon];
            assert_eq!((bitmap.width, bitmap.height), (20, 16));
            assert_eq!(bitmap.pixels[8 * bitmap.width + 10], 0xffff0000);
            let y = (app.content_top() + 18 - app.scroll) as usize;
            let canvas = app.draw();
            assert_eq!(canvas.pixels[y * canvas.width + 20] & 0xffffff, 0xff0000);
            resize(&mut app, "0px");
            check_empty(&app);
            let canvas = app.draw();
            assert_ne!(canvas.pixels[y * canvas.width + 20] & 0xffffff, 0xff0000);
        }
    }

    #[test]
    fn inline_svg_zero_preserves_passive_checks_and_external_bitmap_limits() {
        let mut app = App::new();
        app.document = crate::html::parse("<body><svg width='0' height='0' onclick='run()'></svg></body>");
        app.forms = Forms::new(&app.document);
        app.reflow();
        assert!(!app.status.starts_with("Inline SVG"), "{}", app.status);
        assert!(app.inline_svg_sources.values().all(|source| !source.content.text.contains("run()")) && app.images.is_empty());
        let external = b"<svg width='0' height='16'><rect width='20' height='16'/></svg>";
        assert!(crate::image::decode(external).unwrap_err().contains("dimensions must be positive"));
        app.status.clear();
        app.document = crate::html::parse("<body><svg width='0' height='16385'></svg></body>");
        app.forms = Forms::new(&app.document);
        app.reflow();
        assert!(app.status.contains("dimension limit"), "{}", app.status);
    }

    #[test]
    fn inline_svg_app_paints_versioned_rgb_stroke_and_spaced_colors() {
        let mut app = App::new();
        app.document = crate::html::parse(r##"<!doctype html><html><head><style>
            html,body{margin:0;background:#fff}
            #icon{position:absolute;left:10px;top:10px;width:80px;height:20px}
            </style></head><body>
            <svg id="icon" version="1.1" width="80" height="20" viewBox="0 0 80 20">
              <rect id="shape" width="20" height="20" fill=" rgb(20, 30, 40) "/>
              <rect x="22" y="2" width="16" height="16" fill=" #faf "
                    stroke="RGBA(100% 0% 0% / 100%)" stroke-width="4"/>
              <rect x="40" width="20" height="20" color="#2167ac" fill=" currentColor "/>
              <defs><rect id="tile" width="20" height="20" fill="rgba(0,0,255,0.5)"/></defs>
              <use href="#tile" x="60"/>
            </svg></body></html>"##);
        app.forms = Forms::new(&app.document);
        app.reflow();
        assert!(!app.status.starts_with("Inline SVG"), "{}", app.status);
        let id = |name: &str| (0..app.document.nodes.len())
            .find(|&i| app.document.attr(i, "id") == Some(name)).unwrap();
        let icon = id("icon");
        // SVG 1.1 root metadata is transferable. Paint-only values stay local.
        assert!(crate::html::svg_dom_transfer(&app.document.nodes[icon]));
        let other = crate::html::parse("<svg id='other' version='2.0'></svg>");
        let root = (0..other.nodes.len())
            .find(|&i| other.attr(i, "id") == Some("other")).unwrap();
        assert!(!crate::html::svg_dom_transfer(&other.nodes[root]));
        assert!(!crate::html::svg_dom_transfer(&app.document.nodes[id("shape")]));
        let image = &app.images[&icon];
        assert_eq!(image.pixels[10 * image.width + 70], 0x800000ff);
        let y = (app.content_top() + 20 - app.scroll) as usize;
        let canvas = app.draw();
        let pixel = |x: usize| canvas.pixels[y * canvas.width + x] & 0xffffff;
        assert_eq!(pixel(20), 0x141e28);
        assert_eq!(pixel(32), 0xff0000);
        assert_eq!(pixel(40), 0xffaaff);
        assert_eq!(pixel(60), 0x2167ac);
    }

    #[test]
    fn inline_svg_legacy_container_hints_keep_shape_pixels_and_transfer_boundaries() {
        let mut app = App::new();
        app.document = crate::html::parse(r##"<!doctype html><html><head><style>
            html,body{margin:0;background:white}
            #icon{position:absolute;left:10px;top:10px;width:40px;height:20px}
            </style></head><body>
            <svg id="icon" width="40" height="20" viewBox="0 0 40 20"
                 enable-background="new 0 0 40 20" xml:space="preserve">
              <g enable-background="accumulate"><path d="M0 0H20V20H0Z" fill="#1976b2"/></g>
              <g enable-background="new"><rect x="20" width="20" height="20" fill="#258942"/></g>
            </svg></body></html>"##);
        app.forms = Forms::new(&app.document);
        app.reflow();
        assert!(!app.status.starts_with("Inline SVG"), "{}", app.status);
        let icon = (0..app.document.nodes.len())
            .find(|&i| app.document.attr(i, "id") == Some("icon")).unwrap();
        assert!(crate::html::svg_dom_transfer(&app.document.nodes[icon]));
        assert_eq!(app.document.attr(icon, "xml:space"), None);
        let crate::html::NodeKind::Element { attrs, .. } = &app.document.nodes[icon].kind else { unreachable!() };
        let space = attrs.iter().find(|attr| attr.name.qualified == "xml:space").unwrap();
        assert_eq!(space.value.as_str(), "preserve");
        assert_eq!(space.name.namespace_uri().unwrap().scalar(), Ok("http://www.w3.org/XML/1998/namespace"));
        let y = (app.content_top() + 20 - app.scroll) as usize;
        let canvas = app.draw();
        assert_eq!(canvas.pixels[y * canvas.width + 20] & 0xffffff, 0x1976b2);
        assert_eq!(canvas.pixels[y * canvas.width + 40] & 0xffffff, 0x258942);

        // The retired hint has no effect, whatever its value.
        for attr in [
            "enable-background='new 0 0 40 20 url(#outside)'",
            "enable-background='new 0 0 NaN 20'",
            "other:enable-background='new'",
            "xml:space='other'",
            "xml:base='https://unrequested.invalid/'",
            "enable-background='new' filter='url(#background)'",
        ] {
            app.document = crate::html::parse(&format!(
                "<body><svg width='40' height='20' {attr}><rect width='40' height='20'/></svg></body>"
            ));
            app.forms = Forms::new(&app.document);
            app.reflow();
            assert!(app.images.values().any(|image| image.pixels.iter().all(|&p| p == 0xff000000)), "{attr}: {}", app.status);
        }
    }

    #[test]
    fn inline_svg_app_keeps_untrusted_attributes_and_references_out_of_paint() {
        let mut app = App::new();
        let oversized = format!("fill='rgb({}0 0 0)'", " ".repeat(2048));
        const BLACK: u32 = 0xff000000;
        for (attribute, expected) in [
            ("fill='url(https://unrequested.invalid/p)'", 0),
            ("fill='rgb(0 0 0) url(#local)'", BLACK),
            ("stroke='rgb(20, 30%, 40)'", BLACK),
            ("stroke='rgb(20 30 40);fill:red'", BLACK),
            ("href='https://unrequested.invalid/p'", BLACK),
            ("xlink:href='#unexpected'", BLACK),
            ("onclick='run()'", BLACK),
            ("unknown='1'", BLACK),
            ("xmlns='urn:other'", BLACK),
            ("other:fill='rgb(20 30 40)'", BLACK),
            ("version='1.1'", BLACK),
            (&oversized, BLACK),
        ] {
            app.document = crate::html::parse(&format!(
                "<body><svg version='2.0' width='20' height='20'><rect width='20' height='20' {attribute}/></svg></body>"
            ));
            app.forms = Forms::new(&app.document);
            app.reflow();
            assert_eq!(app.images.len(), 1, "{attribute}: {}", app.status);
            assert!(app.images.values().all(|image| image.pixels[10 * 20 + 10] == expected), "{attribute}");
            // Unused values never enter the snapshot.
            for source in app.inline_svg_sources.values() {
                assert!(!["invalid", "run()", "urn:other"].iter().any(|word| source.content.text.contains(word)), "{}", source.content.text);
            }
        }
    }

    #[test]
    fn a_formula_that_keeps_its_size_shows_its_new_color() {
        let mut app = App::new();
        app.resize(400, 300);
        app.document = html::parse("<!DOCTYPE html><style>mspace{background:#00f}.on mspace{background:#f00}</style><math id=sum class=off><mspace width=20px height=20px /></math>");
        app.forms = Forms::new(&app.document);
        app.reflow();
        let sum = (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some("sum")).unwrap();
        let shows = |app: &App, color: u32| app.images[&sum].pixels.iter().any(|pixel| *pixel & 0xffffff == color);
        assert!(shows(&app, 0x0000ff) && !shows(&app, 0xff0000));
        for (class, color) in [("on", 0xff0000), ("off", 0x0000ff)] {
            if let crate::html::NodeKind::Element { attrs, .. } = &mut app.document.nodes[sum].kind {
                attrs.iter_mut().find(|attr| attr.name.html_is("class")).unwrap().value = String::from(class).into();
            }
            app.reflow();
            assert!(shows(&app, color), "{class}");
        }
    }

    #[test]
    fn svg_shared_paint_cache_charges_shared_backings_once_across_roots() {
        let paint=std::sync::Arc::new(crate::image::SvgPaint::new(0xff203040));
        let mut value=crate::image::SvgStyle::new(16.,16.);value.set_paint(Some(paint),true,0xff203040);
        let content=DrawnSource{text:"<svg/>".into(),geometry:vec![value.clone(),value],..Default::default()};
        let mut budget = SourceBudget::default();
        assert!(budget.admit(&content, 1).is_none());
        assert_eq!(budget.used, 0);
        assert!(budget.seen.is_empty());
        let first=budget.admit(&content,usize::MAX).unwrap();assert_eq!(budget.seen.len(),1);
        let second=budget.admit(&content,usize::MAX).unwrap();assert_eq!(budget.seen.len(),1);assert!(first>second,"a shared allocation is admitted only once across root caches");
        assert!(budget.admit(&content, first + 2 * second - 1).is_none());
        assert_eq!(budget.used, first + second);
        assert_eq!(budget.admit(&content, first + 2 * second), Some(second));
        assert_eq!(first-second,std::mem::size_of::<crate::image::SvgPaint>()+2*std::mem::size_of::<usize>());
    }
}

#[cfg(test)]
#[path = "app_svg_symbol_tests.rs"]
mod symbol_tests;

#[cfg(test)]
#[path = "app_svg_presentation_tests.rs"]
mod presentation_tests;

#[cfg(test)]
#[path = "app_svg_content_tests.rs"]
mod content_tests;

#[cfg(test)]
#[path = "app_svg_hit_tests.rs"]
mod hit_tests;

#[cfg(test)]
#[path = "app_mathml_tests.rs"]
mod mathml_tests;
