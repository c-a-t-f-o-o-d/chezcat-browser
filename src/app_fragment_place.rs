//! The place of a fragment on a page without scripts. A page with scripts
//! scrolls to it like a script does.
use crate::html::{Document, Namespace, NodeKind};
use crate::layout::{FragmentScroll, ViewportLayout};
use crate::navigation::IndicatedPart;
use std::collections::HashMap;

/// How far the boxes inside of a page have scrolled, down and sideways.
#[derive(Clone, Default)]
pub(crate) struct Boxes { down: HashMap<usize, i32>, sideways: HashMap<usize, i32> }

impl Boxes {
    pub(super) fn of(page: &ViewportLayout) -> Self { Self { down: page.nested_scrolls().clone(), sideways: page.nested_scrolls_x().clone() } }

    pub(super) fn tell(&self, realm: &mut crate::scripting::Page, doc: &Document) {
        // A box at its beginning has no entry.
        for (node, _) in realm.nested_scrolls() { if !self.down.contains_key(&node) { realm.sync_nested_scroll(doc, node, 0); } }
        for (node, _) in realm.nested_scrolls_x() { if !self.sideways.contains_key(&node) { realm.sync_nested_scroll_x(doc, node, 0); } }
        for (&node, &offset) in &self.down { realm.sync_nested_scroll(doc, node, offset); }
        for (&node, &offset) in &self.sideways { realm.sync_nested_scroll_x(doc, node, offset); }
    }

    /// A new layout starts with every box at its beginning.
    pub(super) fn restore(&self, page: &mut ViewportLayout, doc: &Document) {
        for (&node, &offset) in &self.down { let _ = page.set_nested_scroll(doc, node, offset); }
        for (&node, &offset) in &self.sideways { let _ = page.set_nested_scroll_x(doc, node, offset); }
    }
}

/// Scroll the boxes around this part of the document to it, and say where the
/// root scrolls to. That follows the `scroll-margin` of the element and the
/// `scroll-padding` of each box.
/// https://drafts.csswg.org/cssom-view/#scroll-a-target-into-view
/// https://drafts.csswg.org/css-scroll-snap-1/#scroll-padding
pub(super) fn show(page: &mut ViewportLayout, doc: &Document, part: IndicatedPart, height: i32, zoom: f32) -> FragmentScroll {
    if let IndicatedPart::Element(node) = part { scroll_boxes(page, doc, node, zoom); }
    let place = page.scroll_to_indicated_part(part);
    let (FragmentScroll::Position(y), IndicatedPart::Element(node)) = (place, part) else { return place };
    let above = margin(page, node)[0] * zoom + root(doc).map_or(0.0, |root| padding(page, root, [0, height], zoom)[0]);
    if above.is_finite() { FragmentScroll::Position((y as f32 - above).round() as i32) } else { place }
}

fn root(doc: &Document) -> Option<usize> {
    doc.nodes[0].children.iter().copied().find(|&child| doc.nodes[child].namespace == Namespace::Html && matches!(doc.nodes[child].kind, NodeKind::Element { .. }))
}

/// Above, on the right, below and on the left, in pixels of CSS.
fn margin(page: &ViewportLayout, node: usize) -> [f32; 4] {
    page.computed_properties.read_presentation(node).ok().flatten().map_or([0.0; 4], |style| style.scroll_margin.map(|side| side.unwrap_or(0.0)))
}

/// The same sides, in pixels of the layout, for a box of this width and height.
fn padding(page: &ViewportLayout, node: usize, [width, height]: [i32; 2], zoom: f32) -> [f32; 4] {
    let Some(style) = page.computed_properties.read_presentation(node).ok().flatten() else { return [0.0; 4] };
    let mut side = 0;
    style.scroll_padding.map(|value| {
        let whole = if side % 2 == 0 { height } else { width };
        side += 1;
        value.map_or(0.0, |(pixels, percent)| (pixels * zoom + percent * whole as f32 / 100.0).max(0.0))
    })
}

/// Each box shows the part at its upper edge, and moves sideways only as far
/// as it has to.
fn scroll_boxes(page: &mut ViewportLayout, doc: &Document, node: usize, zoom: f32) {
    let margin = margin(page, node).map(|side| f64::from(side * zoom));
    let parents = doc.nodes.parents();
    let mut ancestor = parents.get(node).copied().flatten();
    while let Some(panel) = ancestor.filter(|&panel| panel != 0 && Some(panel) != root(doc)) {
        ancestor = parents.get(panel).copied().flatten();
        let Some(overflow) = page.used_overflow(&page.computed_properties, panel).ok().flatten() else { continue };
        let client = page.client_boxes.get(panel).copied().flatten().filter(|client| client.width > 0 && client.height > 0);
        let (Some(client), Some(target), Some(outside)) = (client, seen(page, node), seen(page, panel)) else { continue };
        let [above, right, below, left] = padding(page, panel, [client.width, client.height], zoom).map(f64::from);
        if overflow.y.scrollable() && above + below < f64::from(client.height) {
            let ahead = target[1] - margin[0] - (outside[1] + f64::from(client.top) + above);
            let before = page.nested_scrolls().get(&panel).copied().unwrap_or(0);
            let _ = page.set_nested_scroll(doc, panel, before.saturating_add(ahead.round() as i32));
        }
        if overflow.x.scrollable() && left + right < f64::from(client.width) {
            let start = target[0] - margin[3] - (outside[0] + f64::from(client.left) + left);
            let end = start + target[2] + margin[1] + margin[3] - (f64::from(client.width) - left - right);
            // The nearest edge, unless the part is seen or fills the box.
            let ahead = if (start >= 0.0) == (end <= 0.0) { 0.0 } else if start.abs() < end.abs() { start } else { end };
            let before = page.nested_scrolls_x().get(&panel).copied().unwrap_or(0);
            let _ = page.set_nested_scroll_x(doc, panel, before.saturating_add(ahead.round() as i32));
        }
    }
}

/// Left, top and width of an element that moves with the page.
fn seen(page: &ViewportLayout, node: usize) -> Option<[f64; 3]> {
    let raw = page.border_rects.get(node).copied().flatten();
    page.visual_border_rects.get(node).copied().flatten().map(|rect| ([rect.x, rect.y, rect.width], rect.fixed))
        .or_else(|| raw.map(|rect| ([f64::from(rect.x), f64::from(rect.y), f64::from(rect.width)], rect.fixed)))
        .filter(|(_, fixed)| !fixed).map(|(rect, _)| rect)
}
