//! The `width` and `height` attributes of pictures.
//!
//! They are rules of the page that every style sheet can override, so they go
//! into the style of an element where no sheet gives the property.
//! https://html.spec.whatwg.org/multipage/rendering.html#dimRendering
use super::*;
use crate::image::natural_size::Extent;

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
        let inside = |name: &str| doc.nodes.parent(node).is_some_and(|parent| crate::html::html_name(&doc.nodes[parent]) == name);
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

/// The size of its own that a picture has.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum DrawingSize {
    /// The size of the picture counts.
    Other,
    /// Two sides, and so a shape.
    Whole(f32, f32),
    /// Only a shape.
    Shape(f32, f32),
    /// Sides that do not depend on each other.
    Sides(f32, f32),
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

    /// The natural size of a picture with pixels, and what its file has of it.
    pub(super) fn natural_size(&self, node: usize) -> Option<((usize, usize), Extent)> {
        self.image_sizes.get(&node).map(|&size| crate::image::natural_size::natural(size))
    }

    /// What a drawing says about its own size. The attributes of one in the
    /// page can be newer than its picture.
    /// https://www.w3.org/TR/SVG2/coords.html#SizingSVGInCSS
    pub(super) fn drawing_size(&self, node: usize) -> DrawingSize {
        if !self.inline_svg(node) {
            return match self.natural_size(node) {
                Some((_, Extent::Shape(ratio))) if !self.sized_alone(node) =>
                    DrawingSize::Shape(MAX_WIDTH as f32 * ratio.min(1.0), MAX_WIDTH as f32 / ratio.max(1.0)),
                Some(((w, h), Extent::Sides(_))) if !self.sized_alone(node) => DrawingSize::Sides(w as f32, h as f32),
                _ => DrawingSize::Other,
            };
        }
        // A drawing that is the page itself fills the window.
        if self.parents[node] == Some(0) { return DrawingSize::Other; }
        let style = &self.styles[node];
        let side = |name| hint(self.doc, node, name, true).filter(|size| !size.has_percentage())
            .and_then(|size| size.resolve(0.0, style.font_size, style.root_font_size)).filter(|size| size.is_finite() && *size >= 0.0);
        let shape = self.doc.svg_attr(node, "viewBox").and_then(crate::image::view_box_shape);
        let shape = shape.map(|(w, h)| ((w / w.max(h)) as f32 * MAX_WIDTH as f32, (h / w.max(h)) as f32 * MAX_WIDTH as f32));
        match (side("width"), side("height"), shape) {
            (Some(w), Some(h), _) => DrawingSize::Whole(w, h),
            // A side that counts gives the other one. A side that a style
            // sheet replaces is still the usual size.
            (Some(width), None, Some((w, h))) if style.sized[0] => DrawingSize::Whole(width, width * h / w),
            (None, Some(height), Some((w, h))) if style.sized[1] => DrawingSize::Whole(height * w / h, height),
            (_, _, Some((w, h))) => DrawingSize::Shape(w, h),
            (width, height, None) => DrawingSize::Sides(width.unwrap_or(300.0), height.unwrap_or(150.0)),
        }
    }
}

#[cfg(test)]
#[path = "layout_size_hints_tests.rs"]
mod tests;
