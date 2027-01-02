//! `sibling-index()` and `sibling-count()`, whose numbers belong to the element
//! that uses a value and not to the one that declares it.
//! https://www.w3.org/TR/css-values-5/#tree-counting
use super::*;

const NAMES: [&str; 2] = ["sibling-index", "sibling-count"];

/// The place of an element among the element children of its parent, from 1,
/// and how many there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Place { pub(crate) index: u32, pub(crate) count: u32 }

/// The first use of a function in a value. The words of strings and of
/// addresses are no uses.
fn first(text: &str, at: usize) -> Option<(usize, usize, usize)> {
    let bytes = text.as_bytes();
    let may = text[at..].match_indices('(').any(|(open, _)| {
        let end = at + open;
        end >= 13 && bytes[end - 13..end].eq_ignore_ascii_case(b"sibling-index") || end >= 13 && bytes[end - 13..end].eq_ignore_ascii_case(b"sibling-count")
    }) || text.contains('\\') && text[at..].contains('(');
    if may { syntax::one_function(text, at, &NAMES) } else { None }
}

/// Whether a value uses one of the functions.
pub(crate) fn contains(text: &str) -> bool { first(text, 0).is_some() }

/// Whether all uses in a value are complete, and there is one.
pub(crate) fn counts(text: &str) -> bool { contains(text) && counted(text, Place { index: 1, count: 1 }).is_some() }

/// The value with numbers in the place of the functions. They take no
/// arguments, so a use with one is no value.
pub(crate) fn counted(text: &str, place: Place) -> Option<String> {
    let (mut out, mut start) = (String::with_capacity(text.len()), 0);
    while let Some((which, begin, open)) = first(text, start) {
        let (end, behind) = syntax::block(text, open);
        if !syntax::trim(&without_comments(&text[open + 1..end])).is_empty() { return None; }
        out.push_str(&text[start..begin]);
        // Like any calculation the number is moved into the range of a property.
        out.push_str(&format!("calc({})", if which == 0 { place.index } else { place.count }));
        start = behind;
    }
    out.push_str(&text[start..]);
    Some(out)
}

/// Whether a declaration with one of the functions would be valid with a
/// number there. What `var()` and `env()` bring is not known yet.
pub(super) fn valid(name: &str, value: &str) -> bool {
    syntax::replaced(value) || counted(value, Place { index: 1, count: 1 }).is_some_and(|value| supports::declaration(name, &value))
}

/// The places of a page where something asks for them.
pub(super) struct Places {
    places: Vec<Place>,
    /// The rules that ask by themselves.
    rules: Vec<bool>,
    /// Whether a custom property has a function, so that any element can.
    everywhere: bool,
}

impl Places {
    pub(super) fn new(doc: &Document, rules: &[Rule]) -> Option<Self> {
        let asks: Vec<bool> = rules.iter().map(|rule| rule.declarations.iter().any(|declaration| contains(&declaration.value))).collect();
        // Attributes of drawings have values of properties too.
        let attribute = |node: &crate::html::Node| match &node.kind {
            NodeKind::Element { attrs, .. } => attrs.iter().any(|attr| (attr.name.qualified == "style" || node.namespace == crate::html::Namespace::Svg) && contains(&attr.value)),
            _ => false,
        };
        let attributes = doc.nodes.iter().any(attribute);
        if !attributes && !asks.contains(&true) { return None; }
        let everywhere = attributes || rules.iter().any(|rule| rule.declarations.iter().any(|declaration| custom_properties::custom_name(&declaration.name) && contains(&declaration.value)));
        let mut places = vec![Place { index: 1, count: 1 }; doc.nodes.len()];
        for node in &doc.nodes {
            let elements = || node.children.iter().filter(|&&child| matches!(doc.nodes[child].kind, NodeKind::Element { .. }));
            let count = u32::try_from(elements().count()).unwrap_or(u32::MAX);
            for (index, &child) in (1..).zip(elements()) { places[child] = Place { index, count }; }
        }
        Some(Self { places, rules: asks, everywhere })
    }

    pub(super) fn of(&self, node: usize) -> Place { self.places[node] }

    /// The place of an element if its own style can depend on it.
    pub(super) fn used(&self, node: usize, matched: &[shared_styles::Match]) -> Option<Place> {
        (self.everywhere || matched.iter().any(|&(rule, _)| self.rules[rule])).then(|| self.places[node])
    }
}

#[cfg(test)]
#[path = "css_tree_counting_tests.rs"]
mod tests;
