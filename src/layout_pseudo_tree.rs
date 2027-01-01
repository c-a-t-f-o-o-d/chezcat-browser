//! Parts of elements that have a box of their own without being elements: the
//! first letters of blocks. A page that has some is laid out with a tree of its
//! own, where each is an element behind all nodes of the document. Everything
//! that leaves the layout names the nodes of the document again.
//! https://www.w3.org/TR/css-pseudo-4/#first-letter-pseudo
use super::*;
use crate::html::{Namespace, Node};
use std::sync::Arc;

/// No parser gives this name to an element.
pub(super) const FIRST_LETTER: &str = "::first-letter";

pub(super) struct PseudoTree {
    pub(super) doc: Document,
    pub(super) styles: Vec<Arc<Style>>,
    pub(super) computed: css::ComputedProperties,
    homes: Homes,
}

/// The text that each added node belongs to, and the element that holds it.
pub(super) struct Homes { nodes: usize, added: Vec<(usize, usize)>, computed: css::ComputedProperties }

impl PseudoTree {
    /// The tree with the boxes, or nothing if the page has none.
    #[inline(never)]
    pub(super) fn new(doc: &Document, styles: &[Arc<Style>], computed: &css::ComputedProperties, meter: Option<&mut css::CssBudget<'_>>) -> Result<Option<Self>, String> {
        let letters = computed.first_letters();
        if letters.is_empty() { return Ok(None); }
        if let Some(meter) = meter {
            meter.work(doc.nodes.len())?;
            meter.copies(doc.nodes.iter().fold(0usize, |sum, node| sum.saturating_add(crate::scripting::layout_node_bytes(node))))?;
        }
        let count = doc.nodes.len();
        let mut nodes: Vec<Node> = Vec::new();
        nodes.try_reserve_exact(count.saturating_add(letters.len().saturating_mul(3))).map_err(|_| "The layout has no room for first letters.")?;
        for (node, style) in doc.nodes.iter().zip(styles) {
            // The sources of scripts and style sheets show nowhere.
            let hidden = style.display == Display::None && matches!(node.kind, NodeKind::Text(_) | NodeKind::Cdata(_));
            nodes.push(if hidden { text_node(String::new()) } else { crate::scripting::copy_layout_node(node)? });
        }
        let mut styles = styles.to_vec();
        let (mut added, mut opacities) = (Vec::new(), Vec::new());
        for letter in letters {
            let (Some(holder), Some(NodeKind::Text(text) | NodeKind::Cdata(text))) = (doc.nodes.parent(letter.text), doc.nodes.get(letter.text).map(|node| &node.kind)) else { continue };
            let Some(place) = nodes[holder].children.iter().position(|&child| child == letter.text) else { continue };
            let end = |at: usize| text.char_indices().nth(at).map_or(text.len(), |(at, _)| at);
            let (from, to) = (end(letter.range.start), end(letter.range.end));
            let mut add = |node: Node, style: Arc<Style>, opacity: Option<f64>| {
                nodes.push(node);
                styles.push(style);
                opacities.push(opacity);
                added.push((letter.text, holder));
                nodes.len() - 1
            };
            // The text stands in the innermost box.
            let inner = &letter.boxes[letter.boxes.len() - 1];
            let plain = if inner.opacity == 1. { inner.clone() } else { Arc::new(Style { opacity: 1., ..Style::clone(inner) }) };
            let mut child = add(text_node(text[from..to].to_string()), plain, None);
            for style in letter.boxes.iter().rev() {
                let kind = NodeKind::Element { tag: FIRST_LETTER.into(), expanded_name: Vec::new(), id: None, href: None, attrs: Vec::new() };
                child = add(Node { kind, children: vec![child], namespace: Namespace::Html }, style.clone(), Some(style.opacity));
            }
            let mut inserted = vec![child];
            if to < text.len() {
                let style = styles[letter.text].clone();
                let mut add = |node: Node| { nodes.push(node); styles.push(style.clone()); opacities.push(None); added.push((letter.text, holder)); nodes.len() - 1 };
                inserted.push(add(text_node(text[to..].to_string())));
            }
            nodes[letter.text] = text_node(text[..from].to_string());
            nodes[holder].children.splice(place + 1..place + 1, inserted);
        }
        if added.is_empty() { return Ok(None); }
        let mut tree = crate::html::parse("");
        (tree.kind, tree.mode, tree.media_environment, tree.scripting_enabled) = (doc.kind, doc.mode, doc.media_environment, doc.scripting_enabled);
        tree.title = doc.title.clone();
        tree.native_hover.set(doc.native_hover.get());
        tree.nodes = nodes.into();
        let homes = Homes { nodes: count, added, computed: computed.clone() };
        Ok(Some(Self { doc: tree, styles, computed: computed.with_boxes(opacities), homes }))
    }

    /// Take the tree apart into what a layout needs.
    pub(super) fn parts(self) -> (Document, Vec<Arc<Style>>, css::ComputedProperties, Homes) { (self.doc, self.styles, self.computed, self.homes) }
}

fn text_node(text: String) -> Node { Node { kind: NodeKind::Text(text.into()), children: Vec::new(), namespace: Namespace::None } }

impl Homes {
    /// Name the nodes of the document in a finished layout.
    #[inline(never)]
    pub(super) fn give_back(&self, page: &mut ViewportLayout) {
        page.computed_properties = self.computed.clone();
        let text = |node: &mut usize| if let Some(home) = node.checked_sub(self.nodes).and_then(|at| self.added.get(at)) { *node = home.0; };
        let element = |node: &mut usize| if let Some(home) = node.checked_sub(self.nodes).and_then(|at| self.added.get(at)) { *node = home.1; };
        for run in &mut page.runs { text(&mut run.node); }
        for item in &mut page.items {
            match item {
                // The text is inside of all that scrolls and clips the box.
                PaintItem::Rect { node, .. } | PaintItem::RoundedRect { node, .. } | PaintItem::Background { node, .. } | PaintItem::Image { node, .. }
                | PaintItem::HitBox { node, .. } => text(node),
                PaintItem::Text(_) | PaintItem::Control(_) => {}
            }
        }
        for hit in page.hits.iter_mut().chain(&mut page.raw_hits) { element(&mut hit.node); }
        for (host, own, _) in &mut page.lent { text(host); text(own); }
        page.lent.retain(|lent| lent.0 != lent.1);
        for background in &mut page.unpainted_backgrounds { element(&mut background.0); }
        page.scroll_parents.truncate(self.nodes);
        page.clip_parents.truncate(self.nodes);
        if let Some(reached) = page.reached_limit.get() {
            let mut node = reached.node;
            element(&mut node);
            page.reached_limit.set(Some(ReachedLimit { node, ..reached }));
        }
        let geometry = Arc::make_mut(&mut page.geometry);
        geometry.keep_nodes(self.nodes);
        for content in page.foreign.values_mut().flatten() { self.give_back(&mut content.page); }
    }
}

impl Engine<'_> {
    /// Whether a node is the box of a first letter.
    pub(super) fn first_letter(&self, node: usize) -> bool {
        matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == FIRST_LETTER)
    }

    /// The block whose lines hold a text. A letter that floats is still a part
    /// of its word.
    pub(super) fn word_container(&self, node: usize) -> usize {
        let mut container = self.line_container(node);
        while self.first_letter(container) && self.parents[container].is_some() { container = self.line_container(container); }
        container
    }
}

#[cfg(test)]
#[path = "layout_pseudo_tree_tests.rs"]
mod tests;
