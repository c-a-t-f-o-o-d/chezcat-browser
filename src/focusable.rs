//! Which elements take the focus, and their place in the order of the Tab key.
use crate::forms::{parse_tab_index, Forms};
use crate::html::{Document, Namespace, NodeKind};

/// The tab index of an element that takes the focus and is not a form control.
/// A negative one takes it only by a press or a script.
pub(crate) fn tab_index(document: &Document, node: usize) -> Option<i32> {
    let entry = document.nodes.get(node)?;
    let NodeKind::Element { tag, attrs, .. } = &entry.kind else { return None };
    if let Some(index) = document.attr(node, "tabindex").and_then(parse_tab_index) { return Some(index); }
    let link = tag == "a" && match entry.namespace {
        Namespace::Html => document.attr(node, "href").is_some(),
        Namespace::Svg => document.attr(node, "href").is_some()
            || attrs.iter().any(|attr| attr.name.matches(Some("http://www.w3.org/1999/xlink"), "href")),
        _ => false,
    };
    // Only the summary that opens its details element takes the focus.
    let summary = || document.is_summary(node)
        && matches!(document.disclosure_activation_target(node, || Ok(())), Ok(Some((summary, _))) if summary == node);
    (link || summary()).then_some(0)
}

pub(crate) fn is_inert(document: &Document, node: usize) -> bool {
    document.nodes.ancestors(node).any(|node| document.attr(node, "inert").is_some())
}

/// Whether an element of the page can hold the focus.
pub(crate) fn holds(document: &Document, forms: &Forms, node: usize) -> bool {
    (match forms.controls.get(&node) {
        Some(control) => control.focusable(),
        None => tab_index(document, node).is_some(),
    }) && !is_inert(document, node)
}

/// Whether the address leads to an element of the page. It comes before any
/// element with `autofocus`.
pub(crate) fn has_target(document: &Document, fragment: Option<&str>) -> bool {
    use crate::navigation::{indicated_part, IndicatedPart};
    document.fragment_target.get().is_some()
        || fragment.is_some_and(|fragment| matches!(indicated_part(document, fragment, || Ok(())), Ok(IndicatedPart::Element(_))))
}

/// The element that a press on a node gives the focus to.
pub(crate) fn nearest(document: &Document, forms: &Forms, node: usize) -> Option<usize> {
    if !document.nodes.connected(node) { return None; }
    document.nodes.ancestors(node).find(|&node| holds(document, forms, node))
}
