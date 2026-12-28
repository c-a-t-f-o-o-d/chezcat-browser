//! The sheets that a document names, and which of them count: links, style
//! elements, and instructions before the root element of an XML document.
//! https://www.w3.org/TR/cssom-1/#css-style-sheet-collections
use crate::html::{self, Document, NodeKind};
use crate::navigation::Location;
use crate::html::xml::{legal, name_part, name_start};
use std::borrow::Cow;
use std::collections::HashSet;

/// What a script has chosen among the sheets.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Choice {
    /// Links whose `disabled` attribute is gone. They count as if they were no
    /// alternate ones.
    /// https://html.spec.whatwg.org/multipage/semantics.html#explicitly-enabled
    pub(crate) enabled: HashSet<usize>,
    /// The preferred set. The first sheet with a title names it, and the name
    /// stays without that sheet.
    /// https://www.w3.org/TR/cssom-1/#preferred-css-style-sheet-set-name
    pub(crate) preferred: String,
}

/// The set that this node names when it comes into the document, and whether
/// it does so after another one has.
pub(crate) fn named(doc: &Document, node: usize) -> Option<(Cow<'_, str>, bool)> {
    let entry = doc.nodes.get(node)?;
    match &entry.kind {
        NodeKind::ProcessingInstruction { .. } => {}
        NodeKind::Element { .. } => match html::resource_name(entry) {
            "meta" => return default_style(doc, node).map(|name| (name.into(), true)),
            "style" | "link" if !doc.withheld_inline_styles.contains(&node) => {}
            _ => return None,
        },
        _ => return None,
    }
    let owner = owner(doc, node).filter(|owner| owner.asks && !owner.alternate && !owner.title.is_empty())?;
    Some((owner.title, false))
}

impl Document {
    /// The nodes of the markup that can name the preferred set.
    pub(crate) fn sheet_set_names(&self) -> Vec<usize> { (0..self.nodes.len()).filter(|&node| named(self, node).is_some()).collect() }
}

fn default_style(doc: &Document, node: usize) -> Option<&str> {
    let named = doc.attr(node, "http-equiv").is_some_and(|name| name.trim().eq_ignore_ascii_case("default-style"));
    doc.attr(node, "content").filter(|name| named && !name.is_empty())
}

/// A sheet in a file of its own.
pub(crate) struct Link<'a> {
    pub(crate) href: Cow<'a, str>,
    pub(crate) media: Cow<'a, str>,
    /// The encoding of a sheet that names none.
    pub(crate) charset: Option<Cow<'a, str>>,
    title: Cow<'a, str>,
    alternate: bool,
}

/// The sheet that a link or an instruction asks for now. A disabled link asks
/// for none, and one that nobody can choose is not wanted.
/// https://html.spec.whatwg.org/multipage/links.html#link-type-stylesheet
/// https://www.w3.org/TR/cssom-1/#requirements-on-user-agents-implementing-the-xml-stylesheet-processing-instruction
pub(crate) fn link(doc: &Document, node: usize) -> Option<Link<'_>> {
    let entry = doc.nodes.get(node)?;
    let (link, kind) = if html::html_name(entry) == "link" {
        let rel = doc.attr(node, "rel")?;
        let has = |word: &str| rel.split_ascii_whitespace().any(|own| own.eq_ignore_ascii_case(word));
        if !has("stylesheet") || doc.attr(node, "disabled").is_some() { return None; }
        let own = |name| doc.attr(node, name).map(Cow::Borrowed);
        (Link {
            href: own("href")?, media: own("media").unwrap_or_default(), charset: own("charset"), title: own("title").unwrap_or_default(),
            alternate: has("alternate") && !doc.sheet_choice.enabled.contains(&node),
        }, own("type"))
    } else {
        let mut attributes = instruction(doc, node)?;
        let mut own = |name: &str| attributes.iter().position(|(own, _)| own == name).map(|at| Cow::Owned(attributes.swap_remove(at).1));
        (Link {
            href: own("href")?, media: own("media").unwrap_or_default(), charset: own("charset"), title: own("title").unwrap_or_default(),
            alternate: own("alternate").is_some_and(|value| value == "yes"),
        }, own("type"))
    };
    let styles = kind.is_none_or(|kind| kind.trim().is_empty() || kind.trim().eq_ignore_ascii_case("text/css"));
    (styles && !(link.alternate && link.title.is_empty())).then_some(link)
}

/// The address that a sheet or a script of the markup starts from. A `base` element counts
/// only for what comes after it. The parser numbers the nodes in their order.
/// https://html.spec.whatwg.org/multipage/urls-and-fetching.html#document-base-url
pub(crate) fn base<'a>(doc: &Document, node: usize, page: &'a Location, base: &'a Location) -> &'a Location {
    let before = doc.first_base().is_none_or(|first| first < node);
    if before || page.url.is_none() && page.path.is_none() { base } else { page }
}

/// Whether the rules of a sheet that is on its way would count, so that the
/// page waits for it.
pub(crate) fn awaited(doc: &Document, node: usize) -> bool {
    let (media, alternate) = link(doc, node).map_or((Cow::Borrowed(doc.attr(node, "media").unwrap_or("")), false), |link| (link.media, link.alternate));
    !alternate && super::media_query_list_matches(&media, doc.media_environment)
}

/// The attributes of a sheet instruction. It has to stand before the root
/// element.
fn instruction(doc: &Document, node: usize) -> Option<Vec<(String, String)>> {
    let NodeKind::ProcessingInstruction { target, data } = &doc.nodes[node].kind else { return None };
    if target != "xml-stylesheet" { return None; }
    let prolog = doc.nodes.first()?.children.iter().take_while(|&&child| !matches!(doc.nodes[child].kind, NodeKind::Element { .. }));
    if !prolog.into_iter().any(|&child| child == node) { return None; }
    attributes(data.scalar().ok()?)
}

/// https://www.w3.org/TR/xml-stylesheet/#NT-StyleSheetPI. Text with an error
/// has no attributes at all.
fn attributes(text: &str) -> Option<Vec<(String, String)>> {
    let space = |character: char| matches!(character, ' ' | '\t' | '\r' | '\n');
    let mut found: Vec<(String, String)> = Vec::new();
    let mut rest = text.trim_start_matches(space);
    while !rest.is_empty() {
        let end = rest.find(|character: char| character == ':' || !name_part(character)).unwrap_or(rest.len());
        let (name, behind) = rest.split_at(end);
        let behind = behind.trim_start_matches(space).strip_prefix('=')?.trim_start_matches(space);
        let quote = behind.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
        let (value, behind) = behind[1..].split_once(quote)?;
        let ends = behind.is_empty() || behind.starts_with(space);
        if !name.starts_with(name_start) || !ends || value.contains('<') || found.iter().any(|(own, _)| own == name) { return None; }
        found.push((name.to_owned(), unescaped(value)?));
        rest = behind.trim_start_matches(space);
    }
    Some(found)
}

fn unescaped(value: &str) -> Option<String> {
    let mut parts = value.split('&');
    let mut out = parts.next()?.to_owned();
    for part in parts {
        let (name, behind) = part.split_once(';')?;
        let number = |digits: &str, base| if digits.bytes().all(|byte| byte.is_ascii_hexdigit()) { char::from_u32(u32::from_str_radix(digits, base).ok()?).filter(|&own| legal(own)) } else { None };
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => match name.strip_prefix("#x") { Some(digits) => number(digits, 16)?, None => number(name.strip_prefix('#')?, 10)? },
        });
        out.push_str(behind);
    }
    Some(out)
}

/// What decides whether the rules of a sheet that is there count.
pub(super) struct Owner<'a> {
    pub(super) media: Cow<'a, str>,
    title: Cow<'a, str>,
    alternate: bool,
    /// The element asks for the sheet now.
    asks: bool,
    /// The preferred set of the document, once it has a name.
    preferred: &'a str,
}

/// The owner of a sheet, if the node can be one.
pub(super) fn owner(doc: &Document, node: usize) -> Option<Owner<'_>> {
    let asked = link(doc, node);
    let preferred = doc.sheet_choice.preferred.as_str();
    let entry = &doc.nodes[node];
    if matches!(entry.kind, NodeKind::ProcessingInstruction { .. }) {
        return asked.map(|link| Owner { media: link.media, title: link.title, alternate: link.alternate, asks: true, preferred });
    }
    let own = |name| Cow::Borrowed(doc.attr(node, name).unwrap_or(""));
    let link = html::html_name(entry) == "link";
    let alternate = link && !doc.sheet_choice.enabled.contains(&node)
        && own("rel").split_ascii_whitespace().any(|word| word.eq_ignore_ascii_case("alternate"));
    let owner = Owner { media: own("media"), title: own("title"), alternate, asks: !link || asked.is_some(), preferred };
    (!alternate || !owner.title.is_empty()).then_some(owner)
}

/// Sheets with the same title are a set, and one set counts: that of a
/// `default-style` element, or else the one that the document has chosen, or
/// that of the first sheet with a title.
#[derive(Default)]
pub(super) struct Sets<'a> {
    preferred: Cow<'a, str>,
    /// Sheets that count only in the chosen set, by their place in the list.
    members: Vec<(usize, Cow<'a, str>)>,
}

impl<'a> Sets<'a> {
    pub(super) fn meta(&mut self, doc: &'a Document, node: usize) {
        if let Some(name) = default_style(doc, node) { self.preferred = name.into(); }
    }

    /// The next sheet of the document, also one for other media.
    pub(super) fn sheet(&mut self, owner: &Owner<'a>) {
        if !self.preferred.is_empty() { return; }
        if !owner.preferred.is_empty() { self.preferred = owner.preferred.into(); }
        else if owner.asks && !owner.alternate { self.preferred = owner.title.clone(); }
    }

    /// The sheet of this owner gets this place in the list.
    pub(super) fn member(&mut self, owner: Owner<'a>, place: usize) {
        if owner.asks && !owner.title.is_empty() { self.members.push((place, owner.title)); }
    }

    /// Take the sheets of the other sets out of the list.
    pub(super) fn choose<T>(self, list: &mut Vec<T>) {
        let mut out = self.members.iter().filter(|(_, title)| *title != self.preferred).map(|&(place, _)| place).peekable();
        if out.peek().is_none() { return; }
        let mut place = 0;
        list.retain(|_| {
            place += 1;
            out.next_if_eq(&(place - 1)).is_none()
        });
    }
}

/// Whether the rules of a sheet depend on the chosen set.
pub(super) fn in_a_set(doc: &Document, node: usize) -> bool { owner(doc, node).is_none_or(|owner| !owner.title.is_empty()) }

#[cfg(test)]
#[path = "css_links_tests.rs"]
mod tests;
