//! SVG files whose elements the `use` elements of a page draw. A file is static:
//! its scripts, links to other files and animations never run. Only the
//! referenced elements and what they need enter a drawing.
//! https://www.w3.org/TR/SVG2/struct.html#UseElement
use super::*;
use crate::css::PointerEvents;
use std::collections::{BTreeSet, HashSet};
use stylesheet::SvgDeclaration;

/// Surrounds the number of a file in the identifiers of its elements, so that
/// they never meet those of the page.
const MARK: char = '\u{f8ff}';

/// The media environment of a file, which has no viewport of its own.
const ENVIRONMENT: crate::css::MediaEnvironment =
    crate::css::MediaEnvironment { width: 300., height: 150., hover: crate::css::Hover::None };

pub(crate) struct Sprite {
    nodes: Vec<Node>,
    /// The style sheet and inline declarations of each element, in order.
    declared: Vec<Vec<SvgDeclaration>>,
    ids: HashMap<String, usize>,
    bytes: usize,
}

/// Elements of a file, as markup for the end of a drawing.
#[derive(Debug, Default)]
pub(crate) struct Piece {
    pub(crate) text: String,
    /// The pointer value of each element.
    pub(crate) events: Vec<PointerEvents>,
    /// Custom properties that the content reads.
    pub(crate) variables: BTreeSet<String>,
    /// Whether a value depends on the window.
    pub(crate) window: bool,
}

impl Sprite {
    pub(crate) fn parse(data: &[u8], check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Self> {
        if data.len() > MAX_SOURCE {
            return Err("SVG image source exceeds its limit (8 MiB, or 1 MiB for inline markup).".into());
        }
        let text = std::str::from_utf8(data).map_err(|_| "SVG images must use UTF-8.")?;
        let mut work = Work {
            left: MAX_WORK,
            since_check: 0,
            segments: 0,
            clips: 0,
            layers: 0,
            filtered: 0,
            scissor: Rect::default(),
            damage: Rect::default(),
            parent: None,
            check,
        };
        check()?;
        let mut nodes = parse_xml(text, true, &mut work)?;
        let rules = stylesheet::matched(&nodes, ENVIRONMENT, &mut work)?;
        selector::drop_foreign(&mut nodes);
        let mut ids = HashMap::new();
        let mut declared = Vec::with_capacity(nodes.len());
        for (index, node) in nodes.iter().enumerate() {
            if let Some(id) = node.attr("id").filter(|id| !id.is_empty()) {
                ids.entry(id.to_owned()).or_insert(index);
            }
            let mut own: Vec<SvgDeclaration> = rules[index].iter().flat_map(|block| block.iter()).cloned().collect();
            own.extend(node.attr("style").map(declarations).transpose()?.unwrap_or_default());
            declared.push(own);
        }
        Ok(Self { nodes, declared, ids, bytes: data.len() })
    }

    /// The size of the file.
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    /// The element of a fragment. A reference without one means the document.
    pub(crate) fn find(&self, fragment: &str) -> Option<usize> {
        if fragment.is_empty() { Some(0) } else { self.ids.get(fragment).copied() }
    }

    /// The identifier of an element in a drawing that numbers this file.
    pub(crate) fn name(&self, index: usize, number: usize) -> String {
        let id = self.nodes[index].attr("id").filter(|id| self.ids.get(*id) == Some(&index));
        format!("{MARK}{number}{MARK}{}", id.map_or_else(|| MARK.to_string(), str::to_owned))
    }

    /// The elements with their content, the definitions they refer to, and the
    /// ancestors of both, whose values definitions inherit.
    pub(crate) fn piece(&self, targets: &[usize], number: usize) -> ImageResult<Piece> {
        let mut whole = HashSet::new();
        let mut kept = BTreeSet::new();
        let mut pending = targets.to_vec();
        while let Some(index) = pending.pop() {
            let node = &self.nodes[index];
            if node.name == "#text" {
                let shown = node.parent.is_some_and(|at| matches!(self.nodes[at].name.as_str(), "text" | "tspan" | "textPath" | "a"));
                if shown { kept.insert(index); }
                continue;
            }
            if document::content(&node.name) != Some(true) || !whole.insert(index) {
                continue;
            }
            kept.insert(index);
            kept.extend(std::iter::successors(node.parent, |&at| self.nodes[at].parent));
            pending.extend(&node.children);
            let values = node.attrs.iter().map(|(_, value)| value).chain(self.declared[index].iter().map(|d| &d.value));
            pending.extend(values.flat_map(|value| crate::svg_reference::local_urls(value)).filter_map(|id| self.ids.get(id)));
            let link = node.attr("href").or_else(|| node.attr("xlink:href")).and_then(crate::svg_reference::fragment);
            pending.extend(link.and_then(|id| self.ids.get(id)));
        }
        let mut piece = Piece::default();
        let mut open: Vec<usize> = Vec::new();
        for index in kept {
            while let Some(&last) = open.last().filter(|&&last| self.nodes[index].parent != Some(last)) {
                piece.close(&self.nodes[last].name)?;
                open.pop();
            }
            if self.nodes[index].name == "#text" {
                piece.escaped(&self.nodes[index].text)?;
                continue;
            }
            let inherited = self.events(&open);
            self.element(index, number, inherited, &mut piece)?;
            open.push(index);
        }
        while let Some(last) = open.pop() {
            piece.close(&self.nodes[last].name)?;
        }
        Ok(piece)
    }

    /// The pointer value that a chain of open elements passes on.
    fn events(&self, open: &[usize]) -> PointerEvents {
        open.iter().fold(PointerEvents::Auto, |parent, &index| self.own_events(index, parent))
    }

    fn own_events(&self, index: usize, parent: PointerEvents) -> PointerEvents {
        let mut value = self.nodes[index].attr("pointer-events").and_then(|text| PointerEvents::parse(text.trim(), parent)).unwrap_or(parent);
        for important in [false, true] {
            for d in self.declared[index].iter().filter(|d| d.important == important && d.key == "pointer-events") {
                value = PointerEvents::parse(d.value.trim(), parent).unwrap_or(value);
            }
        }
        value
    }

    fn element(&self, index: usize, number: usize, inherited: PointerEvents, piece: &mut Piece) -> ImageResult<()> {
        let node = &self.nodes[index];
        piece.push("<")?;
        piece.push(&node.name)?;
        if index == 0 || node.attr("id").is_some() {
            piece.attribute("id", &self.name(index, number))?;
        }
        let mut style = String::new();
        for d in &self.declared[index] {
            style.push_str(&d.key);
            style.push(':');
            style.push_str(&localized(&d.value, number));
            style.push_str(if d.important { " !important;" } else { ";" });
        }
        if !style.is_empty() {
            piece.attribute("style", &style)?;
        }
        // The parser reads at most this many per element.
        let mut left = 61usize;
        for (key, value) in &node.attrs {
            let unused = matches!(key.as_str(), "id" | "style" | "class" | "role" | "tabindex" | "href" | "xlink:href")
                || key.starts_with("on") || key.starts_with("data-") || key.starts_with("aria-") || key.starts_with("xmlns")
                || key.contains(':') && key != "xml:space";
            if unused || left == 0 {
                continue;
            }
            left -= 1;
            piece.attribute(key, &localized(value, number))?;
        }
        if let Some(link) = node.attr("href").or_else(|| node.attr("xlink:href")) {
            // Other files are never requested for a file.
            let link = match crate::svg_reference::fragment(link) {
                Some(id) => format!("#{MARK}{number}{MARK}{id}"),
                None if crate::image_data::is_data(link) => link.to_owned(),
                None => String::new(),
            };
            piece.attribute("href", &link)?;
        }
        piece.push(">")?;
        piece.events.push(self.own_events(index, inherited));
        Ok(())
    }
}

impl Piece {
    fn push(&mut self, text: &str) -> ImageResult<()> {
        if self.text.len() + text.len() > MAX_INLINE {
            return Err("SVG image source exceeds its limit (8 MiB, or 1 MiB for inline markup).".into());
        }
        self.text.push_str(text);
        Ok(())
    }

    fn escaped(&mut self, text: &str) -> ImageResult<()> {
        let mut rest = text;
        while let Some(at) = rest.find(['&', '<', '>', '"']) {
            self.push(&rest[..at])?;
            self.push(match rest.as_bytes()[at] {
                b'&' => "&amp;",
                b'<' => "&lt;",
                b'>' => "&gt;",
                _ => "&quot;",
            })?;
            rest = &rest[at + 1..];
        }
        self.push(rest)
    }

    fn attribute(&mut self, key: &str, value: &str) -> ImageResult<()> {
        self.window |= length::uses_window(value);
        for part in value.split("var(").skip(1) {
            let part = part.trim_start();
            let end = part.find(|c: char| c == ',' || c == ')' || c.is_whitespace()).unwrap_or(part.len());
            if part.starts_with("--") {
                self.variables.insert(part[..end].to_owned());
            }
        }
        self.push(" ")?;
        self.push(key)?;
        self.push("=\"")?;
        self.escaped(value)?;
        self.push("\"")
    }

    fn close(&mut self, name: &str) -> ImageResult<()> {
        self.push("</")?;
        self.push(name)?;
        self.push(">")
    }
}

/// A value whose local `url()` references name the elements of a file.
fn localized(value: &str, number: usize) -> std::borrow::Cow<'_, str> {
    if !value.contains("url(") {
        return value.into();
    }
    let mut out = String::with_capacity(value.len() + 16);
    for (at, part) in value.split("url(").enumerate() {
        if at > 0 {
            out.push_str("url(");
            let start = part.len() - part.trim_start().trim_start_matches(['\'', '"']).len();
            if part[start..].starts_with('#') {
                out.push_str(&part[..start]);
                out.push_str(&format!("#{MARK}{number}{MARK}{}", &part[start + 1..]));
                continue;
            }
        }
        out.push_str(part);
    }
    out.into()
}

#[cfg(test)]
#[path = "image_svg_sprite_tests.rs"]
mod tests;
