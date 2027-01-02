//! `maction`: which child it shows, and what it does for a click or the
//! pointer. MathML 4 leaves the actions to the browser; these are the ones
//! that MathML 3 defines.
//! https://www.w3.org/TR/MathML3/chapter3.html#presm.maction
use crate::html::{Attribute, Document, Namespace, NodeKind};

/// The characters of a message that a tip or the status line shows.
const MESSAGE_LENGTH: usize = 1_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action { Toggle, Tip, Status }

fn is_action(doc: &Document, node: usize) -> bool { crate::mathml::element(doc, node) == Some("maction") }

fn action(doc: &Document, node: usize) -> Option<Action> {
    if !is_action(doc, node) { return None; }
    match doc.attr(node, "actiontype")?.trim() {
        "toggle" => Some(Action::Toggle),
        "tooltip" => Some(Action::Tip),
        "statusline" => Some(Action::Status),
        _ => None,
    }
}

fn elements(doc: &Document, node: usize) -> impl Iterator<Item = usize> + '_ {
    doc.nodes[node].children.iter().copied().filter(|&child| matches!(doc.nodes[child].kind, NodeKind::Element { .. }))
}

/// The number of the shown child, counted from zero. A selection that names
/// no child counts as the first one. Tips and messages always belong to the
/// first child.
pub(crate) fn selected(doc: &Document, node: usize) -> usize {
    if matches!(action(doc, node), Some(Action::Tip | Action::Status)) || doc.attr(node, "actiontype").is_some_and(|kind| kind.trim() == "input") { return 0; }
    let Some(value) = doc.attr(node, "selection").map(str::trim) else { return 0 };
    let digits = value.strip_prefix('+').unwrap_or(value);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) { return 0; }
    let Some(index) = digits.parse::<usize>().ok().and_then(|number| number.checked_sub(1)) else { return 0 };
    if elements(doc, node).nth(index).is_some() { index } else { 0 }
}

/// Whether a click on the element shows another child.
pub(crate) fn toggles(doc: &Document, node: usize) -> bool {
    action(doc, node) == Some(Action::Toggle) && elements(doc, node).nth(1).is_some()
}

/// The toggle that a click on a node works on. A link, a control or a summary
/// inside of it keeps the click for itself.
pub(crate) fn toggle_at(doc: &Document, node: usize) -> Option<usize> {
    for node in doc.nodes.ancestors(node) {
        if toggles(doc, node) { return Some(node); }
        let NodeKind::Element { tag, .. } = &doc.nodes[node].kind else { continue };
        let keeps = match doc.nodes[node].namespace {
            Namespace::Html => matches!(tag.as_str(), "button" | "input" | "select" | "textarea" | "label" | "summary" | "iframe" | "audio" | "video")
                || tag == "a" && doc.attr(node, "href").is_some(),
            Namespace::Svg => tag == "a",
            _ => false,
        };
        if keeps { return None; }
    }
    None
}

/// Whether the person can type into the element.
pub(crate) fn takes_text(doc: &Document, node: usize) -> bool {
    is_action(doc, node) && doc.attr(node, "actiontype").is_some_and(|kind| kind.trim() == "input")
}

/// Where the text of such an element stands: in its first child, if that is
/// one sign, name or number, and otherwise in the element itself.
pub(crate) fn text_place(doc: &Document, node: usize) -> usize {
    elements(doc, node).next().filter(|&child| elements(doc, child).next().is_none()
        && matches!(crate::mathml::element(doc, child), Some("mi" | "mn" | "mo" | "mtext" | "ms"))).unwrap_or(node)
}

/// A key that changes the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit { Insert(char), Back, Clear }

/// The place and its text after a key. At first everything counts as chosen,
/// so that the first key replaces it. None means that nothing changes.
pub(crate) fn edited(doc: &Document, node: usize, edit: Edit, first: bool) -> Option<(usize, String)> {
    let place = text_place(doc, node);
    // What is more than one sign can only be replaced.
    let all = first || place == node && elements(doc, node).next().is_some();
    let old = written(doc, place);
    let mut text = if all { String::new() } else { old.clone() };
    match edit {
        Edit::Insert(letter) => {
            if text.chars().count() >= MESSAGE_LENGTH { return None; }
            text.push(letter);
        }
        Edit::Back => {
            let letters: Vec<char> = text.chars().collect();
            let last = crate::text_graphemes::starts(&letters).last().unwrap_or(0);
            text = letters[..last].iter().collect();
        }
        Edit::Clear => text.clear(),
    }
    (text != old).then_some((place, text))
}

/// The text inside of an element as it stands in the document.
fn written(doc: &Document, node: usize) -> String {
    let (mut text, mut stack) = (String::new(), vec![node]);
    while let Some(node) = stack.pop() {
        if let NodeKind::Text(data) | NodeKind::Cdata(data) = &doc.nodes[node].kind { text.push_str(data.render_projection()); }
        stack.extend(doc.nodes[node].children.iter().rev());
    }
    text
}

/// Write a text in a page without scripts.
pub(crate) fn write(doc: &mut Document, place: usize, text: String) -> Result<(), String> {
    if let [only] = doc.nodes[place].children[..] {
        if matches!(doc.nodes[only].kind, NodeKind::Text(_)) { doc.nodes.set_text(only, text.into()); return Ok(()); }
    }
    let node = doc.nodes.create(NodeKind::Text(text.into()), Namespace::None)?;
    doc.nodes.replace_children(place, vec![node]);
    Ok(())
}

/// The value of `selection` after a click: the next child, or the first one
/// after the last.
pub(crate) fn following(doc: &Document, node: usize) -> String {
    let next = selected(doc, node) + 1;
    if elements(doc, node).nth(next).is_some() { next + 1 } else { 1 }.to_string()
}

/// Show the next child in a page without scripts.
pub(crate) fn step(doc: &mut Document, node: usize) {
    let value = following(doc, node);
    let NodeKind::Element { attrs, .. } = &doc.nodes[node].kind else { return };
    let slot = attrs.iter().position(|attribute| attribute.name.html_is("selection"));
    doc.nodes.set_attribute(node, slot, Attribute::unqualified("selection".into(), value));
}

/// The texts that the elements of a page show while the pointer is on them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Hints {
    /// Sorted by element.
    pub(crate) places: Vec<Hint>,
    pub(crate) texts: Vec<String>,
}

/// An element with the numbers of its texts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hint { pub(crate) node: usize, pub(crate) tip: Option<usize>, pub(crate) status: Option<usize> }

impl Hints {
    /// The innermost element of each kind gives the text.
    pub(crate) fn collect(doc: &Document) -> Self {
        let mut hints = Self::default();
        if !(0..doc.nodes.len()).any(|node| matches!(action(doc, node), Some(Action::Tip | Action::Status))) { return hints; }
        let mut stack = vec![Hint { node: 0, tip: None, status: None }];
        while let Some(mut hint) = stack.pop() {
            let kind = action(doc, hint.node);
            if let Some(kind @ (Action::Tip | Action::Status)) = kind {
                if let Some(text) = elements(doc, hint.node).nth(1).map(|message| message_text(doc, message)).filter(|text| !text.is_empty()) {
                    *(if kind == Action::Tip { &mut hint.tip } else { &mut hint.status }) = Some(hints.texts.len());
                    hints.texts.push(text);
                }
            }
            if hint.tip.or(hint.status).is_some() { hints.places.push(hint); }
            stack.extend(doc.nodes[hint.node].children.iter().map(|&node| Hint { node, ..hint }));
        }
        hints.places.sort_unstable_by_key(|hint| hint.node);
        hints
    }

    /// The tip and the text for the status line at an element.
    pub(crate) fn of(&self, node: usize) -> (Option<&str>, Option<&str>) {
        let Ok(index) = self.places.binary_search_by_key(&node, |hint| hint.node) else { return (None, None) };
        let text = |index: Option<usize>| index.and_then(|index| self.texts.get(index)).map(String::as_str);
        (text(self.places[index].tip), text(self.places[index].status))
    }
}

/// The text of a message on one line.
pub(super) fn message_text(doc: &Document, node: usize) -> String {
    let (mut text, mut length, mut space) = (String::new(), 0, false);
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if let NodeKind::Text(data) | NodeKind::Cdata(data) = &doc.nodes[node].kind {
            for letter in data.render_projection().chars() {
                if letter.is_whitespace() || letter.is_control() { space = true; continue; }
                if length + 2 > MESSAGE_LENGTH { text.push('\u{2026}'); return text; }
                if std::mem::take(&mut space) && !text.is_empty() { text.push(' '); length += 1; }
                text.push(letter);
                length += 1;
            }
        }
        stack.extend(doc.nodes[node].children.iter().rev());
    }
    text
}

#[cfg(test)]
#[path = "mathml_action_tests.rs"]
mod tests;
