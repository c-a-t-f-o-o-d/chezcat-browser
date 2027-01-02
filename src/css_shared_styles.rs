//! Elements that repeat a combination of inputs share one finished style.
//! The first element with a combination is computed from its declarations.
//! Every later one takes that result, including all of its recorded facts.
use super::*;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// A rule that applies: its order, and the specificity with which it matches
/// the element.
pub(super) type Match = (usize, (u16, u16, u16));

/// Everything that decides the style of an ordinary HTML element, apart from
/// values that are the same for the whole document.
#[derive(Clone, Copy, PartialEq, Hash)]
pub(super) struct Inputs<'a> {
    /// The first element with the result of the parent.
    parent: Option<usize>,
    tag: &'a str,
    link: bool,
    /// The `cellpadding` attribute of the table around a cell.
    padding: Option<&'a str>,
    /// Whether SVG content inside the element needs its paint values.
    painted: bool,
    /// The place among the siblings, where the page has values that use it.
    place: Option<tree_counting::Place>,
}

struct Entry<'a> {
    inputs: Inputs<'a>,
    matched: Box<[Match]>,
    node: usize,
}

pub(super) struct Shared<'a> {
    entries: HashMap<u64, Vec<Entry<'a>>>,
    /// For each node, the first one with the same result.
    pub(super) origins: Vec<usize>,
    /// Styles of texts and of nodes without a box, by the origin of the parent.
    leaves: HashMap<(Option<usize>, bool), Arc<Style>>,
}

impl<'a> Shared<'a> {
    pub(super) fn new(nodes: usize) -> Self {
        Self { entries: HashMap::new(), origins: (0..nodes).collect(), leaves: HashMap::new() }
    }

    /// The children of this node inherit from a first line, like those of no
    /// other one.
    pub(super) fn set_apart(&mut self, node: usize, line: usize) { self.origins[node] = self.origins.len() + line; }

    fn origin(&self, node: Option<usize>) -> Option<usize> {
        node.map(|node| self.origins[node])
    }

    /// The style of a text, or of a node that has no box.
    pub(super) fn leaf(&mut self, parent: Option<usize>, inherited: &Arc<Style>, hidden: bool) -> Arc<Style> {
        if !hidden && inherited.transform.is_none() && inherited.translate.is_none() && inherited.opacity == 1.0 {
            return inherited.clone();
        }
        self.leaves.entry((self.origins.get(parent.unwrap_or(usize::MAX)).copied(), hidden)).or_insert_with(|| {
            let mut style = if hidden { Style::inherited(inherited) } else { Style::clone(inherited) };
            if hidden {
                style.display = Display::None;
            } else {
                (style.transform, style.translate, style.opacity) = (Transform::None, Transform::None, 1.0);
            }
            Arc::new(style)
        }).clone()
    }

    /// The inputs of an element, or None if it can depend on anything else.
    pub(super) fn inputs(&self, doc: &'a Document, parents: &[Option<usize>], node: usize, painted: bool, place: Option<tree_counting::Place>) -> Option<Inputs<'a>> {
        #[cfg(test)]
        if tests::off() { return None; }
        let NodeKind::Element { tag, attrs, .. } = &doc.nodes[node].kind else { return None };
        if doc.nodes[node].namespace != crate::html::Namespace::Html
            // The root sets the size of rem units. The others read their own state.
            || matches!(tag.as_str(), "html" | "bdi" | "font" | "table" | "canvas" | "button" | "input" | "select" | "textarea" | "summary")
            || doc.pending_scroll_styles.contains_key(&node)
            || !attrs.iter().all(|attr| neutral(attr))
        {
            return None;
        }
        let mut padding = None;
        if matches!(tag.as_str(), "td" | "th") {
            let table = std::iter::successors(parents[node], |&at| parents[at])
                .find(|&at| matches!(&doc.nodes[at].kind, NodeKind::Element { tag, .. } if tag == "table"));
            padding = table.and_then(|table| doc.attr(table, "cellpadding"));
        }
        Some(Inputs { parent: self.origin(parents[node]), tag, link: doc.attr(node, "href").is_some(), padding, painted, place })
    }

    fn key(inputs: &Inputs<'_>, matched: &[Match]) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (inputs, matched).hash(&mut hasher);
        hasher.finish()
    }

    /// An element that already has the result of these inputs.
    pub(super) fn find(&self, inputs: &Inputs<'_>, matched: &[Match]) -> Option<usize> {
        self.entries.get(&Self::key(inputs, matched))?.iter()
            .find(|entry| entry.inputs == *inputs && *entry.matched == *matched).map(|entry| entry.node)
    }

    /// Offer the result of an element to later ones.
    pub(super) fn offer(&mut self, inputs: Inputs<'a>, matched: &[Match], node: usize) {
        if self.entries.try_reserve(1).is_ok() {
            self.entries.entry(Self::key(&inputs, matched)).or_default().push(Entry { inputs, matched: matched.into(), node });
        }
    }
}

/// Attributes that affect a style only through the rules that they match.
fn neutral(attr: &crate::html::Attribute) -> bool {
    let name = attr.name.qualified.as_str();
    matches!(name, "class" | "id" | "href" | "title" | "role" | "name" | "alt" | "src" | "srcset" | "sizes" | "rel"
        | "target" | "tabindex" | "for" | "datetime" | "itemprop" | "itemscope" | "itemtype" | "loading" | "decoding")
        || name.starts_with("data-") || name.starts_with("aria-") || name.starts_with("on")
}

#[cfg(test)]
#[path = "css_shared_style_tests.rs"]
mod tests;
