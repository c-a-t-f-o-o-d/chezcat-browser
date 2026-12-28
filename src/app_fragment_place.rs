//! The place of a fragment on a page without scripts. A page with scripts
//! scrolls to it like a script does.
use crate::html::{Document, Namespace, NodeKind};
use crate::layout::{FragmentScroll, ViewportLayout};
use crate::navigation::IndicatedPart;

/// Where the root scrolls to for this part of the document, with the
/// `scroll-margin` of the element and the `scroll-padding` of the root.
/// https://drafts.csswg.org/css-scroll-snap-1/#scroll-padding
pub(super) fn of(page: &ViewportLayout, doc: &Document, part: IndicatedPart, height: i32, zoom: f32) -> FragmentScroll {
    let place = page.scroll_to_indicated_part(part);
    let (FragmentScroll::Position(y), IndicatedPart::Element(node)) = (place, part) else { return place };
    let style = |node: usize| page.computed_properties.read_presentation(node).ok().flatten();
    let margin = style(node).and_then(|style| style.scroll_margin[0]).unwrap_or(0.0);
    let root = doc.nodes[0].children.iter().copied().find(|&child| doc.nodes[child].namespace == Namespace::Html && matches!(doc.nodes[child].kind, NodeKind::Element { .. }));
    let padding = root.and_then(style).and_then(|style| style.scroll_padding[0]).map_or(0.0, |(pixels, percent)| pixels + percent * height as f32 / zoom / 100.0);
    let above = (margin + padding.max(0.0)) * zoom;
    if above.is_finite() { FragmentScroll::Position((y as f32 - above).round() as i32) } else { place }
}
