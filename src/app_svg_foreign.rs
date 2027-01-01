//! Pixels of the HTML inside `foreignObject` elements. The document painter
//! draws the content; the drawing around it places the result among its shapes.
use super::super::document_paint::DocumentPainter;
use super::*;
use crate::image::{Inset, Insets};

#[path = "app_svg_foreign_file.rs"]
mod file;
pub(crate) use file::file_insets;

/// Pixels of all foreign content of one drawing.
const MAX_PIXELS: usize = 8_000_000;

/// What the content is painted with, besides its layout.
#[derive(Clone, Copy)]
pub(in crate::app) struct Surroundings<'a> {
    pub(in crate::app) document: &'a Document,
    pub(in crate::app) forms: &'a Forms,
    pub(in crate::app) scripting: Option<&'a crate::scripting::Page>,
    pub(in crate::app) backgrounds: &'a Images,
    pub(in crate::app) fonts: &'a crate::fonts::Book,
}

/// Whether an element shows HTML inside a drawing.
pub(super) fn holds(document: &Document, node: usize) -> bool {
    let node = &document.nodes[node];
    node.namespace == Namespace::Svg && matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "foreignObject")
}

/// The elements directly inside the foreign elements of one drawing.
pub(super) fn contents(document: &Document, content: &DrawnSource, root: usize) -> Vec<usize> {
    let mut found = Vec::new();
    if !content.elements.iter().any(|element| holds(document, element.node)) { return found; }
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let children = document.nodes[node].children.iter().copied();
        if holds(document, node) { found.extend(children); }
        else { stack.extend(children.filter(|&child| document.nodes[child].namespace == Namespace::Svg)); }
    }
    found
}

/// Paint the foreign content of one drawing, which knows the place of each
/// element in its source. Drawings inside come first.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint(contents: &mut [layout::ForeignContent], place: &dyn Fn(usize) -> Option<usize>, around: Surroundings<'_>, images: &mut Images,
    sources: &mut HashMap<usize, Source>, status: &mut String, started: std::time::Instant,
    interrupt: Option<&crate::javascript::ExecutionInterrupt>) -> (Insets, bool) {
    let mut insets = Insets::new();
    let mut success = true;
    let mut left = MAX_PIXELS;
    for content in contents {
        let (width, height) = (content.area.right - content.area.left, content.area.bottom - content.area.top);
        if width <= 0 || height <= 0 { continue; }
        let Some(element) = place(content.node) else { continue };
        success &= refresh_viewports(&mut content.page, around, images, sources, status, started, interrupt);
        let rest = left.checked_sub(width as usize * height as usize);
        let bitmap = rest.and_then(|_| pixels(content, around, images, interrupt));
        let Some(bitmap) = bitmap else {
            success = false;
            *status = "Inline SVG foreign content was not painted: rendering work or memory limit.".into();
            continue;
        };
        left = rest.unwrap_or(0);
        let corner = (content.corner.0 - content.area.left, content.corner.1 - content.area.top);
        insets.insert(element, Inset { bitmap: std::sync::Arc::new(bitmap), scale: content.scale, corner });
    }
    (insets, success)
}

/// The painter works on an opaque page. Black and white backdrops show how
/// much of the backdrop each pixel leaves.
fn pixels(content: &layout::ForeignContent, around: Surroundings<'_>, images: &Images, interrupt: Option<&crate::javascript::ExecutionInterrupt>) -> Option<Bitmap> {
    let area = content.area;
    let height = area.bottom - area.top;
    let on = |backdrop: u32| {
        let painter = DocumentPainter {
            document: around.document,
            forms: around.forms,
            scripting: around.scripting,
            page: &content.page,
            images,
            backgrounds: around.backgrounds,
            sharp: None,
            width: area.right,
            height,
            top: 0,
            bottom: height,
            scroll: area.top,
            focus: around.document.native_focus.get().map_or(Focus::Page, Focus::Control),
            view: View::Page,
            selection: None,
            matches: &[],
            match_index: 0,
            video_retired: false,
            backdrop,
            background_color: &|color| color,
            text_color: &|_, color| color,
            area: None,
        };
        painter.paint(|_, _, _| {}, interrupt).filter(|paint| !paint.refused).map(|paint| paint.canvas)
    };
    let (white, black) = (on(0xffffff)?, on(0)?);
    let columns = (area.right - area.left) as usize;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(columns * height as usize).ok()?;
    for (white, black) in white.pixels.chunks_exact(white.width).zip(black.pixels.chunks_exact(black.width)) {
        let left = area.left as usize;
        pixels.extend(white[left..].iter().zip(&black[left..]).map(|(&white, &black)| straight(white, black)));
    }
    Some(Bitmap { width: columns, height: height as usize, pixels })
}

/// The color and alpha of a pixel seen on white and on black.
fn straight(white: u32, black: u32) -> u32 {
    let channels = |color: u32| [16, 8, 0].map(|shift| (color >> shift & 255) as i32);
    let (white, black) = (channels(white), channels(black));
    let seen: i32 = (0..3).map(|at| (white[at] - black[at]).clamp(0, 255)).sum();
    let alpha = 255 - (seen + 1) / 3;
    if alpha <= 0 { return 0; }
    black.iter().fold(alpha as u32, |color, &channel| color << 8 | ((channel * 255 + alpha / 2) / alpha).min(255) as u32)
}

#[cfg(test)]
#[path = "app_svg_foreign_tests.rs"]
mod tests;
