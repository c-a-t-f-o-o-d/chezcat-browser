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
    (link || summary() || crate::mathml::action::toggles(document, node) || crate::mathml::action::takes_text(document, node)).then_some(0)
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

/// Decide whether the place of a new focus is to be shown. A field that takes
/// text always shows it. Another element does after a key, and does not when
/// the user points. A script that moves the focus along leaves it as it was.
/// https://www.w3.org/TR/selectors-4/#the-focus-visible-pseudo
pub(crate) fn show(document: &Document, forms: &Forms, node: usize, moved_along: bool) -> bool {
    use crate::forms::Kind;
    let action = &document.user_action;
    let text = forms.controls.get(&node).is_some_and(|control| matches!(control.kind, Kind::Text | Kind::TextArea));
    action.show_focus(text || if moved_along { action.focus_shown() } else { !action.points() })
}

/// Give the focus to an element for the user, or take it away. No event tells
/// of it.
pub(crate) fn place(document: &Document, forms: &Forms, next: Option<usize>) {
    if document.native_focus.get() != next { document.release_key(); }
    if let Some(node) = next { show(document, forms, node, false); }
    document.native_focus.set(next);
}

/// The same for a page without scripts, which has nobody to tell that the
/// user leaves a changed field.
pub(crate) fn move_to(document: &Document, forms: &mut Forms, next: Option<usize>) {
    if let Some(left) = document.native_focus.get().filter(|&node| Some(node) != next) { forms.complete_edit(left); }
    place(document, forms, next);
}

/// The element that a press on a node gives the focus to.
pub(crate) fn nearest(document: &Document, forms: &Forms, node: usize) -> Option<usize> {
    if !document.nodes.connected(node) { return None; }
    document.nodes.ancestors(node).find(|&node| holds(document, forms, node))
}
