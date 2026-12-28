//! Default margins at the edges of the page and of table cells, which pages
//! in quirks mode do not have.
//! https://html.spec.whatwg.org/multipage/rendering.html#margin-collapsing-quirks
use super::*;

/// The first and the last node of each parent that count as its content.
#[derive(Default)]
pub(super) struct Edges(HashMap<usize, [Option<usize>; 2]>);

fn substantial(doc: &Document, node: usize) -> bool {
    match &doc.nodes[node].kind {
        NodeKind::Element { .. } => true,
        NodeKind::Text(text) | NodeKind::Cdata(text) => !text.as_str().bytes().all(|byte| byte.is_ascii_whitespace()),
        _ => false,
    }
}

impl Edges {
    /// Whether the upper and the lower default margin of this element are
    /// zero. Call it in quirks mode only.
    pub(super) fn without_margins(&mut self, doc: &Document, parent: Option<usize>, node: usize, tag: &str) -> [bool; 2] {
        if !matches!(tag, "blockquote" | "dir" | "dl" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "listing" | "menu" | "ol" | "p" | "plaintext" | "pre" | "ul" | "xmp") {
            return [false; 2];
        }
        let html = |node: usize| doc.nodes[node].namespace == crate::html::Namespace::Html;
        let Some(parent) = parent.filter(|&parent| html(parent) && html(node)) else { return [false; 2] };
        let cell = match &doc.nodes[parent].kind {
            NodeKind::Element { tag, .. } if tag == "body" => false,
            NodeKind::Element { tag, .. } if tag == "td" || tag == "th" => true,
            _ => return [false; 2],
        };
        let [first, last] = *self.0.entry(parent).or_insert_with(|| {
            let children = &doc.nodes[parent].children;
            [children.iter().copied().find(|&child| substantial(doc, child)), children.iter().copied().rfind(|&child| substantial(doc, child))]
        });
        let (first, last) = (first == Some(node), cell && last == Some(node));
        let blank = (first || last) && !doc.nodes[node].children.iter().any(|&child| substantial(doc, child));
        [first || last && blank, first && blank || last && tag == "p"]
    }
}
