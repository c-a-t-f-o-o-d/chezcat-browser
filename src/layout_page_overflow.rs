//! The window takes its overflow from an element of the page.
//! https://www.w3.org/TR/css-overflow-3/#overflow-propagation
use super::*;
use css::{Overflow, OverflowValue};

/// The element whose overflow the window has, and its value there. The element
/// itself is used as if its overflow were visible.
pub(crate) type PageOverflow = Option<(usize, Overflow)>;

/// The root has the value, or the `body` if that of the root is visible.
pub(super) fn take(doc: &Document, styles: &mut [std::sync::Arc<Style>]) -> PageOverflow {
    let [root, body] = scrolling::page_elements(doc, styles);
    let root = root?;
    let html = matches!(&doc.nodes[root].kind, NodeKind::Element { tag, .. } if tag == "html");
    // A part of HTML without its root element is no page.
    if !html && doc.kind == crate::html::DocumentKind::Html { return None; }
    let seen = |node: usize| styles[node].overflow == Overflow::default();
    let node = body.filter(|_| html && seen(root)).unwrap_or(root);
    if seen(node) { return None; }
    let own = std::mem::take(&mut std::sync::Arc::make_mut(&mut styles[node]).overflow);
    let window = |value| match value {
        OverflowValue::Visible => OverflowValue::Auto,
        OverflowValue::Clip => OverflowValue::Hidden,
        value => value,
    };
    Some((node, Overflow { x: window(own.x), y: window(own.y) }))
}

impl NodeGeometry {
    /// The overflow that an element is used with.
    pub(crate) fn used_overflow(&self, computed: &css::ComputedProperties, node: usize) -> Result<Option<Overflow>, css::ComputedStyleUnavailable> {
        let value = computed.read_overflow(node)?;
        Ok(if self.page_overflow.is_some_and(|(from, _)| from == node) { value.map(|_| Overflow::default()) } else { value })
    }

    /// Whether the user cannot scroll the page sideways, and up and down.
    /// Scripts can, and so can the browser to show what has the focus.
    pub(crate) fn page_held(&self) -> [bool; 2] {
        self.page_overflow.map_or([false; 2], |(_, own)| [own.x, own.y].map(|value| value == OverflowValue::Hidden))
    }
}

#[cfg(test)]
#[path = "layout_page_overflow_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "layout_ink_overflow_tests.rs"]
mod ink_tests;
