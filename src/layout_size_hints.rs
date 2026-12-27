//! The `width` and `height` attributes of pictures.
//!
//! They are rules of the page that every style sheet can override, so they go
//! into the style of an element where no sheet gives the property.
//! https://html.spec.whatwg.org/multipage/rendering.html#dimRendering
use super::*;

/// The size that an attribute gives.
fn hint(doc: &Document, node: usize, name: &str, drawing: bool) -> Option<Length> {
    let value = doc.attr(node, name)?;
    // A drawing has a length of CSS there. Other forms give its natural size.
    let size = if drawing { css::drawing_size(value) } else { css::html_dimension(value) }?;
    Some(match size {
        Length::Px(size) => Length::Px(size.min(MAX_WIDTH as f32)),
        size => size,
    })
}

/// Whether the attributes of this element give its size, and whether it is a
/// drawing.
fn sized(doc: &Document, node: usize) -> Option<bool> {
    let NodeKind::Element { tag, .. } = &doc.nodes[node].kind else { return None };
    match doc.nodes[node].namespace {
        crate::html::Namespace::Html => (matches!(tag.as_str(), "img" | "video")
            || tag == "input" && forms::kind(doc, node) == Some(Kind::Image)).then_some(false),
        crate::html::Namespace::Svg => (tag == "svg").then_some(true),
        _ => None,
    }
}

/// Elements whose attributes stand for those of an image in a picture.
pub(super) type Sources = HashMap<usize, usize>;

/// Fill in the sizes. The result names the chosen source of each image that
/// takes its size from one.
/// https://html.spec.whatwg.org/multipage/images.html#concept-img-dimension-attribute-source
pub(super) fn apply(
    doc: &Document, styles: &mut [std::sync::Arc<Style>], parents: &[Option<usize>], environment: impl Fn() -> crate::image_selection::Environment,
) -> Sources {
    let mut sources = Sources::new();
    let mut selector = None;
    for node in 0..doc.nodes.len().min(styles.len()) {
        let Some(drawing) = sized(doc, node) else { continue };
        let inside = |name: &str| parents[node].is_some_and(|parent| crate::html::html_name(&doc.nodes[parent]) == name);
        // Drawings inside of drawings place themselves.
        if drawing && parents[node].is_some_and(|parent| doc.nodes[parent].namespace == crate::html::Namespace::Svg) { continue; }
        let mut source = node;
        if !drawing && inside("picture") {
            source = selector.get_or_insert_with(|| crate::image_selection::Selector::new(doc, environment())).dimension_source(node);
            if source != node { sources.insert(node, source); }
        }
        let style = &styles[node];
        let width = if style.sized[0] { None } else { hint(doc, source, "width", drawing) };
        let height = if style.sized[1] { None } else { hint(doc, source, "height", drawing) };
        if width.is_none() && height.is_none() { continue; }
        let style = std::sync::Arc::make_mut(&mut styles[node]);
        if let Some(width) = width { style.width = width; }
        if let Some(height) = height { style.height = height; }
    }
    sources
}

impl Engine<'_> {
    /// The shape that the attributes give to a picture without a size of its
    /// own yet, so that the page does not move when the file arrives.
    /// https://html.spec.whatwg.org/multipage/rendering.html#map-to-the-aspect-ratio-property-(using-dimension-rules)
    pub(super) fn given_shape(&self, node: usize) -> Option<(f32, f32)> {
        if sized(self.doc, node) != Some(false) { return None; }
        let source = self.leaves.dimension_sources.get(&node).copied().unwrap_or(node);
        let side = |name| match hint(self.doc, source, name, false) {
            Some(Length::Px(side)) if side > 0.0 => Some(side),
            _ => None,
        };
        side("width").zip(side("height"))
    }
}

#[cfg(test)]
#[path = "layout_size_hints_tests.rs"]
mod tests;
