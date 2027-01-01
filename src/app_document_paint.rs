//! Rasterization of one document viewport. All realm and form observations are
//! borrowed from the same document owner for the duration of a paint.
use super::*;
use crate::paint::ClipRect;
use crate::layout::line_ends::{Fade, SeenEnds, SeenMark};
use std::sync::Arc;
use super::svg_animation::Layer;

#[path = "app_sharp_drawings.rs"]
pub(super) mod sharp;
#[cfg(test)]
static PAINT_OFFSCREEN_BACKGROUNDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
static PAINT_OFFSCREEN_HORIZONTAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
static PAINT_OFFSCREEN_HORIZONTAL_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
static PAINT_OFFSCREEN_CLIP_SETUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
static PAINT_OFFSCREEN_CHUNK_SKIP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
static PAINT_OFFSCREEN_HORIZONTAL_TEXT_CLIP_SETUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) struct DocumentPainter<'a> {
    pub(super) document: &'a Document,
    pub(super) forms: &'a Forms,
    pub(super) scripting: Option<&'a crate::scripting::Page>,
    pub(super) page: &'a layout::ViewportLayout,
    pub(super) images: &'a HashMap<usize, Arc<Bitmap>>,
    pub(super) backgrounds: &'a HashMap<usize, Arc<Bitmap>>,
    /// Draws picture files at the size of their place.
    pub(super) sharp: Option<&'a sharp::Sharp<'a>>,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) top: i32,
    pub(super) bottom: i32,
    pub(super) scroll: i32,
    pub(super) focus: Focus,
    pub(super) view: View,
    pub(super) selection: Option<Selection>,
    pub(super) matches: &'a [Selection],
    pub(super) match_index: usize,
    pub(super) video_retired: bool,
    /// The color of the empty page.
    pub(super) backdrop: u32,
    pub(super) background_color: &'a dyn Fn(u32) -> u32,
    pub(super) text_color: &'a dyn Fn(Option<usize>, u32) -> u32,
    /// The only part of the canvas that is wanted.
    pub(super) area: Option<ClipRect>,
}

/// Texts that cast their shadows together.
struct ShadowGroup<'a> {
    casts: crate::text::shadow::Casts,
    link: Option<usize>,
    /// Each text with its left upper corner in the page.
    runs: Vec<(&'a layout::TextRun, [i32; 2])>,
    clip: ClipRect,
}

/// What was below an item whose end gets transparent.
struct Faded { fades: Vec<Fade>, area: ClipRect, before: Vec<u32> }

impl Faded {
    fn keep(canvas: &Canvas, fades: &[Fade], dy: i32) -> Option<Self> {
        let fades: Vec<Fade> = fades.iter().map(|fade| Fade { area: fade.area.translate_y(dy), ..*fade }).collect();
        let all = ClipRect::new(0, 0, canvas.width as i32, canvas.height as i32);
        let area = fades.iter().map(|fade| fade.area).reduce(ClipRect::join)?.intersect(canvas.clip()).intersect(all);
        if area.right <= area.left || area.bottom <= area.top { return None; }
        let before = (area.top..area.bottom).flat_map(|y| {
            let start = y as usize * canvas.width;
            canvas.pixels[start + area.left as usize..start + area.right as usize].iter().copied()
        }).collect();
        Some(Self { fades, area, before })
    }

    /// Give back as much of it as the item has lost.
    fn give_back(self, canvas: &mut Canvas) {
        let mut before = self.before.iter();
        for y in self.area.top..self.area.bottom {
            for x in self.area.left..self.area.right {
                let Some(&old) = before.next() else { return };
                let pixel = &mut canvas.pixels[y as usize * canvas.width + x as usize];
                if *pixel == old { continue; }
                let left = self.fades.iter().filter(|fade| fade.area.contains(x, y)).map(|fade| fade.left(x, y)).fold(1.0f32, f32::min);
                if left < 1.0 {
                    let mix = |shift: u32| {
                        let part = |color: u32| (color >> shift & 255) as f32;
                        ((part(old) + (part(*pixel) - part(old)) * left).round() as u32) << shift
                    };
                    *pixel = *pixel & 0xff00_0000 | mix(16) | mix(8) | mix(0);
                }
            }
        }
    }
}

impl DocumentPainter<'_> {
    fn paint_button_icon(&self, canvas: &mut Canvas, rect: &layout::ControlBox, y: i32) {
        let Some(icon) = self.page.button_icons.get(&rect.node) else { return };
        let Some(bitmap) = self.images.get(&icon.node) else { return };
        let [top, right, bottom, left] = rect.padding;
        let width = rect.width - left - right;
        let height = rect.height - top - bottom;
        let x = rect.x + left + (width - icon.width) / 2;
        let icon_y = y + top + (height - icon.height) / 2;
        // Preserve the native one-pixel frame and two-pixel focus underline.
        let lower_edge = if self.focus == Focus::Control(rect.node) { 2 } else { 1 };
        let clip = canvas.clip();
        let frame = ClipRect::new(
            rect.x + 1, y + 1, (rect.width - 2).max(0), (rect.height - 1 - lower_edge).max(0),
        );
        let content = ClipRect::new(rect.x + left, y + top, width, height);
        canvas.set_clip(Some(clip.intersect(frame).intersect(content)));
        canvas.fitted_image(ClipRect::new(x, icon_y, icon.width, icon.height), bitmap, icon.presentation);
        canvas.set_clip(Some(clip));
    }

    /// A picture for a box, drawn for it if its file is a drawing.
    fn fitted(&self, node: usize, bitmap: &Arc<Bitmap>, width: i32, height: i32, presentation: &crate::paint::ImagePresentation) -> Arc<Bitmap> {
        let layer = Layer::of_image(node);
        self.sharp.filter(|sharp| sharp.has(node, layer)).and_then(|sharp| {
            let size = presentation.size((width, height), (bitmap.width, bitmap.height))?;
            sharp.picture(node, layer, bitmap, size)
        }).unwrap_or_else(|| bitmap.clone())
    }

    #[inline]
    fn needs_paint_clip(&self, item: &PaintItem) -> bool {
        #[cfg(test)]
        if PAINT_OFFSCREEN_CLIP_SETUP.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        let dy = self.top - self.scroll;
        let (top, bottom) = self.area.map_or((self.top, self.bottom), |area| (area.top.max(self.top), area.bottom.min(self.bottom)));
        match *item {
            PaintItem::HitBox { .. } => false,
            PaintItem::Control(index) => {
                let rect = &self.page.controls[index];
                let y = rect.y + dy;
                self.view == View::Page && y < bottom && y.saturating_add(rect.height) > top
            }
            PaintItem::Rect { y, height, .. }
            | PaintItem::RoundedRect { y, height, .. }
            | PaintItem::Image { y, height, .. } => {
                let y = y + dy;
                y < bottom && y.saturating_add(height) > top
            }
            PaintItem::Background { y, height, .. } => {
                #[cfg(test)]
                if PAINT_OFFSCREEN_BACKGROUNDS.load(std::sync::atomic::Ordering::Relaxed) {
                    return true;
                }
                let y = y + dy;
                self.view == View::Page && y < bottom && y.saturating_add(height) > top
            }
            PaintItem::Text(index) => {
                let run = &self.page.runs[index];
                let y = run.y + dy;
                let [above, below] = run.reach();
                let vertical = y.saturating_add(run.height()).saturating_add(below) > top && y.saturating_sub(above) < bottom;
                #[cfg(test)]
                if PAINT_OFFSCREEN_HORIZONTAL_TEXT_CLIP_SETUP.load(std::sync::atomic::Ordering::Relaxed) {
                    return vertical;
                }
                vertical && self.fallback_text_horizontally_visible(run)
            }
        }
    }

    /// Draw a text with its lines and marks, in its own colors or all in one.
    fn draw_letters(&self, canvas: &mut Canvas, run: &layout::TextRun, at: [i32; 2], only: Option<u32>) {
        let color = only.unwrap_or_else(|| (self.text_color)(run.link, run.color));
        let line_color = |line: &crate::text::decoration::TextLine| line.color & 0xff00_0000 | only.unwrap_or_else(|| (self.text_color)(line.link, line.color & 0xff_ffff));
        let lines = run.lines.as_deref().unwrap_or_default();
        let draw_lines = |canvas: &mut Canvas, above: bool| crate::text::decoration::draw(lines, run.shaped.as_ref(), canvas, at, above, None, line_color);
        draw_lines(canvas, false);
        if let Some(shape) = &run.shaped {
            shape.draw(canvas, at[0], at[1], color);
        } else {
            let text = run.text.replace('\u{a0}', " ");
            canvas.styled_text(at[0], at[1], &text, run.scale, color, run.italic);
            if run.bold { canvas.styled_text(at[0] + 1, at[1], &text, run.scale, color, run.italic); }
        }
        if let Some(marks) = &run.marks {
            let own = only.unwrap_or_else(|| if marks.linked { (self.text_color)(run.link, marks.color & 0xff_ffff) } else { marks.color & 0xff_ffff });
            marks.draw(canvas, at, marks.color & 0xff00_0000 | own);
        }
        draw_lines(canvas, true);
    }

    /// The texts from an item up to the next one that is none, or that is in
    /// another group or clip. Neighbors with the same shadows cast them
    /// together. Only texts whose shadows can be seen count.
    #[inline(never)]
    fn shadow_groups(&self, first: usize, clip: ClipRect, ends: &SeenEnds) -> (usize, Vec<ShadowGroup<'_>>) {
        let own = (self.page.paint_clip(first), ends.clip(first));
        let edges = &self.page.opacity_groups;
        let mut groups: Vec<ShadowGroup> = Vec::new();
        let mut end = first;
        while let Some(item) = self.page.items.get(end) {
            if (self.page.paint_clip(end), ends.clip(end)) != own || !ends.fades(end).is_empty() && end > first || end > first && edges.iter().any(|group| group.start == end || group.end == end) { break; }
            let PaintItem::Text(index) = *item else { if matches!(item, PaintItem::HitBox { .. }) { end += 1; continue } else { break } };
            end += 1;
            let run = &self.page.runs[index];
            let Some(casts) = &run.shadows else { continue };
            if !self.needs_paint_clip(item) { continue; }
            // The color of a link can differ from that of the text beside it.
            let link = run.link.filter(|_| casts.iter().any(|cast| cast.linked));
            match groups.last_mut().filter(|group| std::sync::Arc::ptr_eq(&group.casts, casts) && group.link == link) {
                Some(group) => group.runs.push((run, [run.x, run.y])),
                None => groups.push(ShadowGroup { casts: casts.clone(), link, runs: vec![(run, [run.x, run.y])], clip }),
            }
        }
        (end, groups)
    }

    #[inline(never)]
    fn paint_shadows(&self, canvas: &mut Canvas, groups: &[ShadowGroup], inset: bool, interrupt: Option<&crate::javascript::ExecutionInterrupt>) {
        let dy = self.top - self.scroll;
        let before = canvas.clip();
        for group in groups.iter().filter(|group| group.casts.iter().any(|cast| cast.inset == inset)) {
            let runs = || group.runs.iter().copied();
            let place = |(run, at): (&layout::TextRun, [i32; 2])| {
                let ink = run.ink_bounds();
                ClipRect { left: at[0].saturating_add(ink.left), top: at[1].saturating_add(dy).saturating_add(ink.top), right: at[0].saturating_add(ink.right), bottom: at[1].saturating_add(dy).saturating_add(ink.bottom) }
            };
            let Some(ink) = runs().map(place).reduce(ClipRect::join) else { continue };
            let source = crate::text::shadow::Source {
                ink, origin: [0, dy], colored: runs().any(|(run, _)| run.shaped.as_ref().is_some_and(crate::text::Shape::colored)),
                draw: &|canvas, [left, top], color| for (run, at) in runs() {
                    // A tall shadow is made of strips, and few texts are in each.
                    let (own, part) = (place((run, at)), ClipRect::new(left, top, canvas.width as i32, canvas.height as i32));
                    if own.right <= part.left || own.left >= part.right || own.bottom <= part.top || own.top >= part.bottom { continue; }
                    let (x, y) = (at[0].saturating_sub(left), at[1].saturating_add(dy).saturating_sub(top));
                    let quarters = crate::paint::Quarters::new(ClipRect::new(x, y, run.width(), run.height()), run.quarters);
                    canvas.turned(quarters, |canvas| self.draw_letters(canvas, run, [x, y], Some(color)));
                },
                stop: &|| interrupt.is_some_and(|signal| signal.is_cancelled()),
            };
            canvas.set_clip(Some(group.clip));
            for cast in group.casts.iter().rev().filter(|cast| cast.inset == inset) {
                let color = if cast.linked { cast.color & 0xff00_0000 | (self.text_color)(group.link, cast.color & 0xff_ffff) } else { cast.color };
                if crate::text::shadow::draw(canvas, cast, color, &source).is_none() && (source.stop)() { break; }
            }
        }
        canvas.set_clip(Some(before));
    }

    /// Draw what stands for the hidden end of a line.
    #[inline(never)]
    fn paint_line_mark(&self, canvas: &mut Canvas, mark: &SeenMark, viewport: ClipRect, interrupt: Option<&crate::javascript::ExecutionInterrupt>) {
        let dy = self.top - self.scroll;
        let clip = self.page.paint_clip(mark.after).map_or(viewport, |clip| viewport.intersect(clip.translate_y(dy)));
        let (run, [x, y]) = (mark.run, [mark.at[0], mark.at[1].saturating_add(dy)]);
        canvas.set_clip(Some(clip));
        let group = run.shadows.as_ref().map(|casts| [ShadowGroup { casts: casts.clone(), link: run.link, runs: vec![(run, mark.at)], clip }]);
        if let Some(group) = &group { self.paint_shadows(canvas, group, false, interrupt); }
        // It looks selected together with all that it stands for.
        let selected = !mark.hides.is_empty() && self.selection.is_some_and(|selection| mark.hides.iter().all(|&(index, [from, to])|
            selection.slice(index, self.page.runs[index].text.chars().count()).is_some_and(|(start, end)| start <= from && to <= end)));
        let quarters = crate::paint::Quarters::new(ClipRect::new(x, y, run.width(), run.height()), run.quarters);
        canvas.turned(quarters, |canvas| {
            if selected { canvas.fill_rect(x, y - 1, run.length(), run.thickness(), 0xb4d8fa); }
            self.draw_letters(canvas, run, [x, y], None);
        });
        if let Some(group) = &group { self.paint_shadows(canvas, group, true, interrupt); }
        canvas.set_clip(Some(clip));
    }

    #[inline]
    fn fallback_text_horizontally_visible(&self, run: &layout::TextRun) -> bool {
        #[cfg(test)]
        if PAINT_OFFSCREEN_HORIZONTAL_TEXT.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        // Shaped glyphs can overhang their logical run bounds. The fallback
        // pixel font starts at run.x and extends only to the right.
        run.shaped.is_some() || run.shadows.is_some() || run.x < self.width
    }

    #[inline]
    fn horizontal_paint_visible(&self, x: i32, width: i32) -> bool {
        #[cfg(test)]
        if PAINT_OFFSCREEN_HORIZONTAL.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        x < self.width && x.saturating_add(width) > 0
    }

    pub(super) fn paint(
        &self,
        draw_video_controls: impl Fn(&mut Canvas, usize, ClipRect),
        interrupt: Option<&crate::javascript::ExecutionInterrupt>,
    ) -> Option<DocumentPaint> {
        if interrupt.is_some_and(|signal| signal.is_cancelled()) { return None; }
        let mut canvas = Canvas::new(self.width as usize, self.height as usize);
        let top = self.top;
        let bottom = self.bottom;
        let viewport = crate::paint::ClipRect::new(0, top, self.width, bottom - top);
        let viewport = self.area.map_or(viewport, |area| viewport.intersect(area));
        // Refuse document paint atomically before any authored pixels, while
        // preserving the independently allocated browser/inspector surface.
        // Marks and transparent ends of lines that go over their block.
        let ends = self.page.seen_line_ends([viewport.top, viewport.bottom].map(|y| y.saturating_sub(top - self.scroll)), self.selection.is_some());
        let preflight = if self.page.opacity_unavailable { Err(()) }
        else if self.page.opacity_groups.is_empty() { Ok(None) }
        else {
            self.opacity_paint_bounds(viewport, &ends).ok_or(()).and_then(|(regions, work)| {
                crate::paint::OpacityPainter::new(
                    &canvas, &self.page.opacity_groups, &regions, viewport, self.page.items.len(), work,
                ).map(Some).ok_or(())
            })
        };
        let paint_refused = preflight.is_err();
        self.page.opacity_draw_refused.set(paint_refused);
        let mut opacity = preflight.unwrap_or(None);
        canvas.set_clip(self.area);
        canvas.fill_rect(
            0,
            0,
            self.width,
            self.height,
            self.backdrop,
        );
        // Opacity transitions require every item; ordinary pages can skip whole offscreen chunks.
        let skip_chunks = opacity.is_none();
        #[cfg(test)]
        let skip_chunks = skip_chunks
            && !PAINT_OFFSCREEN_CLIP_SETUP.load(std::sync::atomic::Ordering::Relaxed)
            && !PAINT_OFFSCREEN_BACKGROUNDS.load(std::sync::atomic::Ordering::Relaxed)
            && !PAINT_OFFSCREEN_HORIZONTAL.load(std::sync::atomic::Ordering::Relaxed)
            && !PAINT_OFFSCREEN_HORIZONTAL_TEXT.load(std::sync::atomic::Ordering::Relaxed)
            && !PAINT_OFFSCREEN_HORIZONTAL_TEXT_CLIP_SETUP.load(std::sync::atomic::Ordering::Relaxed)
            && !PAINT_OFFSCREEN_CHUNK_SKIP.load(std::sync::atomic::Ordering::Relaxed);
        let mut next_index = 0;
        // Shadows of texts that follow each other are drawn before all of
        // them, and those in their letters after them.
        let mut shadowed = (0, Vec::new());
        let mut marks = ends.marks.iter().peekable();
        let mut faded: Option<Faded> = None;
        while next_index < self.page.items.len() {
            if let Some(faded) = faded.take() { faded.give_back(&mut canvas); }
            while let Some(mark) = marks.next_if(|mark| mark.after < next_index) {
                if !opacity.as_ref().is_some_and(|painter| painter.hidden()) { self.paint_line_mark(&mut canvas, mark, viewport, interrupt); }
            }
            if next_index >= shadowed.0 && !shadowed.1.is_empty() { self.paint_shadows(&mut canvas, &std::mem::take(&mut shadowed.1), true, interrupt); }
            if next_index % layout::PAINT_CHUNK_SIZE == 0 {
                if interrupt.is_some_and(|signal| signal.is_cancelled()) {
                    return None;
                }
                if paint_refused { break; }
                if skip_chunks && self.page.paint_chunk_offscreen(
                    next_index / layout::PAINT_CHUNK_SIZE, self.scroll, bottom - top,
                ) {
                    next_index = (next_index + layout::PAINT_CHUNK_SIZE).min(self.page.items.len());
                    continue;
                }
            }
            let item_index = next_index;
            next_index += 1;
            let item = &self.page.items[item_index];
            if let Some(painter) = &mut opacity {
                painter.advance(&mut canvas, item_index);
                if painter.hidden() { continue; }
            }
            // Group transitions must advance in paint order, but items already
            // rejected by their draw arms need no clip lookup or canvas update.
            if !self.needs_paint_clip(item) { continue; }
            let clip = self.page.paint_clip(item_index).map_or(viewport, |clip| {
                viewport.intersect(clip.translate_y(top - self.scroll))
            });
            let clip = ends.clip(item_index).map_or(clip, |left| clip.intersect(left.translate_y(top - self.scroll)));
            if self.area.is_some() && (clip.right <= clip.left || clip.bottom <= clip.top) { continue; }
            canvas.set_clip(Some(clip));
            if !ends.fades(item_index).is_empty() { faded = Faded::keep(&canvas, ends.fades(item_index), top - self.scroll); }
            match *item {
                PaintItem::HitBox { .. } => {}
                PaintItem::Control(index) => {
                    if self.view != View::Page {
                        continue;
                    }
                    let rect = &self.page.controls[index];
                    let y = rect.y + top - self.scroll;
                    if y >= bottom || y.saturating_add(rect.height) <= top
                        || !self.horizontal_paint_visible(rect.x, rect.width) {
                        continue;
                    }
                    if let Some(control) = self.forms.controls.get(&rect.node) {
                        let picture = self.images.get(&rect.node).map(|bitmap| match &rect.image {
                            Some(image) => self.fitted(rect.node, bitmap, image.width, image.height, &image.presentation),
                            None => bitmap.clone(),
                        });
                        draw_control(
                            &mut canvas,
                            rect,
                            y,
                            control,
                            self.document.attr(rect.node, "placeholder").unwrap_or(""),
                            self.focus == Focus::Control(rect.node),
                            picture.as_deref(),
                            self.backgrounds.get(&rect.node).map(|bitmap| bitmap.as_ref()),
                        );
                        if control.caption.is_empty() && !self.page.button_icons.is_empty() {
                            self.paint_button_icon(&mut canvas, rect, y);
                        }
                    }
                }
                PaintItem::Rect {
                    x,
                    y,
                    width,
                    height,
                    color,
                    alpha, .. } => {
                    let y = y + top - self.scroll;
                    if y < bottom && y.saturating_add(height) > top
                        && self.horizontal_paint_visible(x, width) {
                        canvas.fill_rect_alpha(x, y, width, height, (self.background_color)(color), alpha);
                    }
                }
                PaintItem::RoundedRect { x, y, width, height, color, alpha, radius, border, background_insets,.. } => {
                    let y = y + top - self.scroll;
                    if y < bottom && y.saturating_add(height) > top
                        && self.horizontal_paint_visible(x, width) {
                        canvas.fill_color_box(x, y, width, height, radius,
                            (self.background_color)(color), alpha, background_insets,
                            border.map(|border| crate::paint::UniformBorder {
                                    color: (self.background_color)(border.color), ..border
                            }));
                    }
                }
                PaintItem::Background { node, x, y, width, height, origin_insets, clip_insets, ref presentation, radius, backing_color, .. } => {
                    let y = y + top - self.scroll;
                    let visible = x < self.width && x.saturating_add(width) > 0
                        && y < bottom && y.saturating_add(height) > top;
                    #[cfg(test)]
                    let visible = visible || PAINT_OFFSCREEN_BACKGROUNDS.load(std::sync::atomic::Ordering::Relaxed);
                    if self.view == View::Page && visible {
                        {
                            let mut presentation = presentation.clone();
                            if let Some(sharp) = self.sharp { presentation.size = sharp.background_size(node, presentation.size); }
                            let mut bitmap = self.backgrounds.get(&node).cloned();
                            let rect = crate::paint::ClipRect::new(x, y, width, height);
                            let origin = crate::paint::ClipRect::new(rect.left.saturating_add(origin_insets[3]),
                                rect.top.saturating_add(origin_insets[0]), width.saturating_sub(origin_insets[1]).saturating_sub(origin_insets[3]),
                                height.saturating_sub(origin_insets[0]).saturating_sub(origin_insets[2]));
                            // Painting and positioning boxes remain independent;
                            // the selected origin controls size, position and tile phase.
                            let painting = crate::paint::ClipRect::new(rect.left.saturating_add(clip_insets[3]),
                                rect.top.saturating_add(clip_insets[0]), width.saturating_sub(clip_insets[1]).saturating_sub(clip_insets[3]),
                                height.saturating_sub(clip_insets[0]).saturating_sub(clip_insets[2]));
                            let radius = (radius.min(width.min(height).max(0) as f32 * 0.5)
                                - clip_insets[0].max(0) as f32).max(0.0);
                            let sharp = self.sharp.filter(|sharp| sharp.has(node, Layer::Background)).zip(bitmap.as_ref()).and_then(|(sharp, bitmap)| {
                                let area = (i64::from(origin.right) - i64::from(origin.left), i64::from(origin.bottom) - i64::from(origin.top));
                                let tile = presentation.tile(area, (bitmap.width, bitmap.height)).filter(|_| area.0 > 0 && area.1 > 0)?;
                                Some((tile, sharp.picture(node, Layer::Background, bitmap, tile)?))
                            });
                            if let Some((tile, picture)) = sharp {
                                presentation = presentation.at(tile);
                                bitmap = Some(picture);
                            }
                            let bitmap = bitmap.as_deref();
                            if let Some(color) = backing_color {
                                canvas.colored_background_image(painting, origin, bitmap, presentation,
                                    radius, (self.background_color)(color));
                            } else if let Some(bitmap) = bitmap {
                                canvas.rounded_background_image(painting, origin, bitmap, presentation, radius);
                            }
                        }
                    }
                }
                PaintItem::Image {
                    node,
                    x,
                    y,
                    width,
                    height,
                    presentation,
                    radius,
                } => {
                    // Moved parts of a formula can lie outside of its box.
                    let over = if self.view == View::Page { self.page.formulas.get(&node).map_or([0; 4], |formula| formula.over) } else { [0; 4] };
                    let radius = if over == [0; 4] { radius } else { 0.0 };
                    let (x, width) = (x.saturating_sub(over[3]), width.saturating_add(over[1] + over[3]));
                    let (y, height) = (y.saturating_sub(over[0]), height.saturating_add(over[0] + over[2]));
                    let y = y + top - self.scroll;
                    if y >= bottom || y.saturating_add(height) <= top
                        || !self.horizontal_paint_visible(x, width) {
                        continue;
                    }
                    if crate::html_canvas::element(self.document, node) {
                        if self.view == View::Page {
                            if let Some(bitmap) = self.scripting.as_ref().and_then(|page| page.canvas_bitmap(node)) {
                                canvas.fitted_image(crate::paint::ClipRect::new(x, y, width, height), bitmap, presentation);
                            }
                        }
                        continue;
                    }
                    if self.view == View::Page {
                        let video=self.document.nodes.get(node).is_some_and(|n|n.namespace==crate::html::Namespace::Html&&matches!(&n.kind,crate::html::NodeKind::Element {tag,..} if tag=="video"));
                        if video {
                            let rect=crate::paint::ClipRect::new(x,y,width,height);canvas.fill_rect(x,y,width,height,0xff000000);
                            if !self.video_retired{if let Some(bitmap)=self.images.get(&node){canvas.fitted_image(rect,bitmap,presentation);}}
                            draw_video_controls(&mut canvas, node, rect);
                            continue;
                        }
                        // A picture of a style sheet has no stand-in.
                        let shown = crate::css::generated_content::shown(node);
                        let bitmap = if shown { self.backgrounds.get(&node) } else { self.images.get(&node) };
                        if shown && bitmap.is_none() { continue; }
                        if let Some(bitmap) = bitmap {
                            canvas.rounded_fitted_image(
                                crate::paint::ClipRect::new(x, y, width, height),
                                &self.fitted(node, bitmap, width, height, &presentation),
                                presentation,
                                radius,
                            );
                            continue;
                        }
                        // Parts of a formula can be formulas of their own.
                        if let Some(formula) = self.page.formulas.get(&node) {
                            if let Some(bitmap) = formula.pixels(&|| !interrupt.is_some_and(|signal| signal.is_cancelled())) {
                                canvas.fitted_image(crate::paint::ClipRect::new(x, y, width, height), &bitmap, presentation);
                            }
                            continue;
                        }
                    }
                    canvas.fill_rect(x, y, width, height, 0xe9edf1);
                    canvas.fill_rect(x, y, width, 1, 0x8a98a6);
                    canvas.fill_rect(x, y, 1, height, 0x8a98a6);
                    canvas.fill_rect(x, y + height - 1, width, 1, 0x8a98a6);
                    canvas.fill_rect(x + width - 1, y, 1, height, 0x8a98a6);
                    if width >= 12 && height >= 14 {
                        let alt = self
                            .document
                            .attr(node, "alt")
                            .unwrap_or("Image unavailable");
                        canvas.text(
                            x + 5,
                            y + 5,
                            &fit_text(alt, ((width - 10) / 6).max(0) as usize),
                            1,
                            0x5d6770,
                        );
                    }
                }
                PaintItem::Text(index) => {
                    let run = &self.page.runs[index];
                    if run.shadows.is_some() && item_index >= shadowed.0 {
                        let (end, groups) = self.shadow_groups(item_index, clip, &ends);
                        self.paint_shadows(&mut canvas, &groups, false, interrupt);
                        shadowed = (end, groups);
                    }
                    let y = run.y + top - self.scroll;
                    let [above, below] = run.reach();
                    if y.saturating_add(run.height()).saturating_add(below) <= top || y.saturating_sub(above) >= bottom {
                        continue;
                    }
                    let h = run.thickness();
                    if !self.fallback_text_horizontally_visible(run) {
                        continue;
                    }
                    canvas.turned(run.quarters_at(y), |canvas| {
                    let length = run.text.chars().count();
                    let first_match = self.matches.partition_point(|found| found.end.run < index);
                    for (i, found) in self
                        .matches
                        .iter()
                        .enumerate()
                        .skip(first_match)
                        .take_while(|(_, found)| found.start.run <= index)
                    {
                        if let Some((a, b)) = found.slice(index, length) {
                            let (x, width) = run.part(a, b);
                            canvas.fill_rect(
                                x,
                                y - 1,
                                width,
                                h,
                                if i == self.match_index {
                                    0xffb95c
                                } else {
                                    0xffed96
                                },
                            );
                        }
                    }
                    if let Some((a, b)) = self.selection.and_then(|s| s.slice(index, length)) {
                        let (x, width) = run.part(a, b);
                        canvas.fill_rect(
                            x,
                            y - 1,
                            width,
                            h,
                            0xb4d8fa,
                        );
                    }
                    self.draw_letters(canvas, run, [run.x, y], None);
                    // Keep search/selection readable on dark pages with light text.
                    for found in self
                        .matches
                        .iter()
                        .skip(first_match)
                        .take_while(|found| found.start.run <= index)
                    {
                        if let Some((a, b)) = found.slice(index, length) {
                            highlight_text(canvas, run, y, a, b);
                        }
                    }
                    if let Some((a, b)) = self.selection.and_then(|s| s.slice(index, length)) {
                        highlight_text(canvas, run, y, a, b);
                    }
                    });
                }
            }
        }
        self.paint_shadows(&mut canvas, &shadowed.1, true, interrupt);
        if let Some(faded) = faded { faded.give_back(&mut canvas); }
        for mark in marks {
            if !paint_refused && !opacity.as_ref().is_some_and(|painter| painter.hidden()) { self.paint_line_mark(&mut canvas, mark, viewport, interrupt); }
        }
        if let Some(painter) = &mut opacity { painter.finish(&mut canvas); }
        canvas.set_clip(None);
        Some(DocumentPaint { canvas, refused: paint_refused })
    }
}

#[cfg(test)]
fn measure_horizontal_text_clip_setup(app: &App, expected_checksum: u64) {
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    let mut checksums = Vec::new();
    for batch in 0..6 {
        let modes = if batch % 2 == 0 {
            [("clip-baseline", true), ("clip-culled", false)]
        } else {
            [("clip-culled", false), ("clip-baseline", true)]
        };
        for (mode, old_path) in modes {
            PAINT_OFFSCREEN_HORIZONTAL_TEXT_CLIP_SETUP.store(old_path, Ordering::Relaxed);
            let _ = app.paint_document();
            let start = Instant::now();
            let mut checksum = 0u64;
            for _ in 0..30 {
                let canvas = app.paint_document().canvas;
                checksum = canvas.pixels.iter().fold(0u64, |sum, pixel| {
                    sum.wrapping_mul(1_000_003).wrapping_add(u64::from(*pixel))
                });
                std::hint::black_box(checksum);
            }
            checksums.push(checksum);
            eprintln!("wide text paint mode={mode} batch={batch} ns_per_paint={}", start.elapsed().as_nanos() / 30);
        }
    }
    PAINT_OFFSCREEN_HORIZONTAL_TEXT_CLIP_SETUP.store(false, Ordering::Relaxed);
    assert!(checksums.iter().all(|value| *value == expected_checksum));
}

#[cfg(all(test, chezcat_probes))]
mod offscreen_bench_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    #[test]
    fn long_page_scrolled_paint_measurement() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "chezcat-long-paint-{}-{}.html",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut html = String::from("<!doctype html><style>body{margin:0}p{margin:0;height:24px;color:#123456}</style>");
        for i in 0..2_000 {
            html.push_str(&format!("<p>Readable line {i} for scrolling paint</p>"));
        }
        std::fs::write(&path, html).unwrap();
        let mut app = App::new();
        app.resize(320, 240);
        app.open(&path);
        app.wait_for_load();
        let _ = std::fs::remove_file(&path);
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert!(app.page.runs.len() >= 1_000, "fixture needs many text runs");
        app.scroll_by(24_000);
        assert!(app.scroll >= 10_000);
        let total_chunks = app.page.items.len().div_ceil(layout::PAINT_CHUNK_SIZE);
        let offscreen_chunks = (0..total_chunks)
            .filter(|&index| app.page.paint_chunk_offscreen(index, app.scroll, app.viewport_height()))
            .count();
        assert!(offscreen_chunks >= 100, "fixture needs offscreen chunks: {offscreen_chunks}");
        eprintln!("paint chunks={total_chunks} offscreen_chunks={offscreen_chunks}");
        let mut checksums = Vec::new();
        for batch in 0..6 {
            let modes = if batch % 2 == 0 {
                [("baseline", true), ("culled", false)]
            } else {
                [("culled", false), ("baseline", true)]
            };
            for (mode, old_path) in modes {
                PAINT_OFFSCREEN_CLIP_SETUP.store(old_path, Ordering::Relaxed);
                let _ = app.paint_document();
                let start = Instant::now();
                let mut checksum = 0u64;
                for _ in 0..30 {
                    let canvas = app.paint_document().canvas;
                    checksum = canvas.pixels.iter().fold(0u64, |sum, pixel| {
                        sum.wrapping_mul(1_000_003).wrapping_add(u64::from(*pixel))
                    });
                    std::hint::black_box(checksum);
                }
                checksums.push(checksum);
                eprintln!("paint mode={mode} batch={batch} ns_per_paint={}", start.elapsed().as_nanos() / 30);
            }
        }
        PAINT_OFFSCREEN_CLIP_SETUP.store(false, Ordering::Relaxed);
        assert!(checksums.iter().all(|value| *value == checksums[0]));
        eprintln!("paint checksum={} runs={}", checksums[0], app.page.runs.len());
    }
}

#[cfg(all(test, chezcat_probes))]
mod paint_chunk_bench_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    #[test]
    fn long_page_chunk_skip_measurement() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "chezcat-paint-chunks-{}-{}.html",
            std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut html = String::from("<!doctype html><style>body{margin:0}p{margin:0;height:24px;color:#123456}</style>");
        for i in 0..2_000 {
            html.push_str(&format!("<p>Readable line {i} for scrolling paint</p>"));
        }
        std::fs::write(&path, html).unwrap();
        let mut app = App::new();
        app.resize(320, 240);
        app.open(&path);
        app.wait_for_load();
        let _ = std::fs::remove_file(&path);
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        app.scroll_by(24_000);
        assert!(app.page.runs.len() >= 1_000 && app.scroll >= 10_000);
        let chunks = app.page.items.len().div_ceil(layout::PAINT_CHUNK_SIZE);
        let skipped = (0..chunks)
            .filter(|&index| app.page.paint_chunk_offscreen(index, app.scroll, app.viewport_height()))
            .count();
        assert!(skipped >= 100);
        let mut checksums = Vec::new();
        for batch in 0..6 {
            let modes = if batch % 2 == 0 {
                [("linear", true), ("chunks", false)]
            } else {
                [("chunks", false), ("linear", true)]
            };
            for (mode, old_path) in modes {
                PAINT_OFFSCREEN_CHUNK_SKIP.store(old_path, Ordering::Relaxed);
                let _ = app.paint_document();
                let start = Instant::now();
                let mut checksum = 0u64;
                for _ in 0..30 {
                    let canvas = app.paint_document().canvas;
                    checksum = canvas.pixels.iter().fold(0u64, |sum, pixel| {
                        sum.wrapping_mul(1_000_003).wrapping_add(u64::from(*pixel))
                    });
                    std::hint::black_box(checksum);
                }
                checksums.push(checksum);
                eprintln!("chunk paint mode={mode} batch={batch} ns_per_paint={}",
                    start.elapsed().as_nanos() / 30);
            }
        }
        PAINT_OFFSCREEN_CHUNK_SKIP.store(false, Ordering::Relaxed);
        assert!(checksums.iter().all(|value| *value == checksums[0]));
        eprintln!("chunk paint checksum={} chunks={} skipped={} runs={}",
            checksums[0], chunks, skipped, app.page.runs.len());
    }
}

#[cfg(all(test, chezcat_probes))]
mod offscreen_background_bench_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    #[test]
    fn long_page_background_paint_measurement() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "chezcat-long-background-{}-{}",
            std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("tile.ppm"), b"P6\n2 2\n255\n\x10\x70\xc0\x10\x70\xc0\x10\x70\xc0\x10\x70\xc0").unwrap();
        let path = dir.join("page.html");
        let mut html = String::from("<!doctype html><style>body{margin:0}.tile{height:24px;background-image:url(tile.ppm)}</style>");
        for _ in 0..500 { html.push_str("<div class=tile></div>"); }
        std::fs::write(&path, html).unwrap();
        let mut app = App::new();
        app.resize(320, 240);
        app.open(&path);
        app.wait_for_load();
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert!(app.backgrounds.len() >= 400, "fixture needs decoded CSS backgrounds: {}", app.backgrounds.len());
        app.scroll_by(6_000);
        assert!(app.scroll >= 5_000);
        let mut checksums = Vec::new();
        for batch in 0..6 {
            let modes = if batch % 2 == 0 {
                [("baseline", true), ("culled", false)]
            } else {
                [("culled", false), ("baseline", true)]
            };
            for (mode, old_path) in modes {
                PAINT_OFFSCREEN_BACKGROUNDS.store(old_path, Ordering::Relaxed);
                let _ = app.paint_document();
                let start = Instant::now();
                let mut checksum = 0u64;
                for _ in 0..30 {
                    let canvas = app.paint_document().canvas;
                    checksum = canvas.pixels.iter().fold(0u64, |sum, pixel| {
                        sum.wrapping_mul(1_000_003).wrapping_add(u64::from(*pixel))
                    });
                    std::hint::black_box(checksum);
                }
                checksums.push(checksum);
                eprintln!("background paint mode={mode} batch={batch} ns_per_paint={}", start.elapsed().as_nanos() / 30);
            }
        }
        PAINT_OFFSCREEN_BACKGROUNDS.store(false, Ordering::Relaxed);
        assert!(checksums.iter().all(|value| *value == checksums[0]));
        eprintln!("background paint checksum={} items={}", checksums[0], app.page.items.len());
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(dir.join("tile.ppm"));
        let _ = std::fs::remove_dir(dir);
    }
}

#[cfg(all(test, chezcat_probes))]
mod horizontal_paint_bench_tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    #[test]
    fn wide_page_horizontal_paint_measurement() {
        let dir = std::env::temp_dir().join(format!("chezcat-wide-paint-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("tile.ppm"), b"P6\n2 2\n255\n\x10\x70\xc0\x10\x70\xc0\x10\x70\xc0\x10\x70\xc0").unwrap();
        let path = dir.join("page.html");
        let mut html = String::from("<!doctype html><style>body{margin:0}.row{display:flex;width:60000px}.far{flex:0 0 120px;height:36px;border-radius:6px;background:#4378ab}.far img{width:48px;height:24px}</style><p>Visible page header</p><div style=height:6000px></div><div class=row>");
        for _ in 0..400 {
            html.push_str("<div class=far><img src=tile.ppm alt=tile><input value=go></div>");
        }
        html.push_str("</div><div style=height:1000px></div>");
        std::fs::write(&path, html).unwrap();
        let mut app = App::new();
        app.resize(320, 240);
        app.open(&path);
        app.wait_for_load();
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        let image_count = app.page.items.iter().filter(|item| matches!(item, PaintItem::Image { .. })).count();
        let rounded_count = app.page.items.iter().filter(|item| matches!(item, PaintItem::RoundedRect { .. })).count();
        let offscreen_images = app.page.items.iter().filter(|item| matches!(item, PaintItem::Image { x, .. } if *x >= 320)).count();
        let offscreen_rounded = app.page.items.iter().filter(|item| matches!(item, PaintItem::RoundedRect { x, .. } if *x >= 320)).count();
        let offscreen_controls = app.page.items.iter().filter(|item| matches!(item, PaintItem::Control(index) if app.page.controls[*index].x >= 320)).count();
        assert!(image_count >= 300, "fixture images: {image_count}");
        assert!(rounded_count >= 300, "fixture rounded boxes: {rounded_count}");
        assert!(offscreen_images >= 300 && offscreen_rounded >= 300 && offscreen_controls >= 300,
            "fixture must exercise horizontal culling: images={offscreen_images} rounded={offscreen_rounded} controls={offscreen_controls}");
        app.scroll_by(6_000);
        assert!(app.scroll >= 5_000);
        let mut checksums = Vec::new();
        for batch in 0..6 {
            let modes = if batch % 2 == 0 {
                [("baseline", true), ("culled", false)]
            } else {
                [("culled", false), ("baseline", true)]
            };
            for (mode, old_path) in modes {
                PAINT_OFFSCREEN_HORIZONTAL.store(old_path, Ordering::Relaxed);
                let _ = app.paint_document();
                let start = Instant::now();
                let mut checksum = 0u64;
                for _ in 0..30 {
                    let canvas = app.paint_document().canvas;
                    checksum = canvas.pixels.iter().fold(0u64, |sum, pixel| {
                        sum.wrapping_mul(1_000_003).wrapping_add(u64::from(*pixel))
                    });
                    std::hint::black_box(checksum);
                }
                checksums.push(checksum);
                eprintln!("wide paint mode={mode} batch={batch} ns_per_paint={}", start.elapsed().as_nanos() / 30);
            }
        }
        PAINT_OFFSCREEN_HORIZONTAL.store(false, Ordering::Relaxed);
        assert!(checksums.iter().all(|value| *value == checksums[0]));
        eprintln!("wide paint checksum={} items={} images={} rounded={} offscreen_images={} offscreen_rounded={} offscreen_controls={}",
            checksums[0], app.page.items.len(), image_count, rounded_count, offscreen_images, offscreen_rounded, offscreen_controls);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(dir.join("tile.ppm"));
        let _ = std::fs::remove_dir(dir);
    }
}

#[cfg(all(test, chezcat_probes))]
mod horizontal_text_bench_tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    #[test]
    fn wide_page_horizontal_text_paint_measurement() {
        let path = std::env::temp_dir().join(format!("chezcat-wide-text-{}.html", std::process::id()));
        let mut html = String::from("<!doctype html><style>body{margin:0}.row{display:flex;width:60000px}.card{flex:0 0 120px;height:36px}</style><p>Visible heading</p><div style=height:6000px></div><div class=row>");
        for i in 0..400 {
            html.push_str(&format!("<div class=card>Readable item {i}</div>"));
        }
        html.push_str("</div><div style=height:1000px></div>");
        std::fs::write(&path, html).unwrap();
        let mut app = App::new();
        app.resize(320, 240);
        app.open(&path);
        app.wait_for_load();
        let _ = std::fs::remove_file(&path);
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        let offscreen_runs = app.page.runs.iter().filter(|run| run.x >= 320).count();
        let offscreen_fallback_runs = app.page.runs.iter().filter(|run| run.shaped.is_none() && run.x >= 320).count();
        assert!(offscreen_runs >= 300, "fixture must contain horizontally offscreen text: {offscreen_runs}");
        assert!(offscreen_fallback_runs >= 300, "fixture must exercise fallback text culling: {offscreen_fallback_runs}");
        app.scroll_by(6_000);
        assert!(app.scroll >= 5_000);
        let mut checksums = Vec::new();
        for batch in 0..6 {
            let modes = if batch % 2 == 0 {
                [("baseline", true), ("culled", false)]
            } else {
                [("culled", false), ("baseline", true)]
            };
            for (mode, old_path) in modes {
                PAINT_OFFSCREEN_HORIZONTAL_TEXT.store(old_path, Ordering::Relaxed);
                let _ = app.paint_document();
                let start = Instant::now();
                let mut checksum = 0u64;
                for _ in 0..30 {
                    let canvas = app.paint_document().canvas;
                    checksum = canvas.pixels.iter().fold(0u64, |sum, pixel| {
                        sum.wrapping_mul(1_000_003).wrapping_add(u64::from(*pixel))
                    });
                    std::hint::black_box(checksum);
                }
                checksums.push(checksum);
                eprintln!("wide text paint mode={mode} batch={batch} ns_per_paint={}", start.elapsed().as_nanos() / 30);
            }
        }
        PAINT_OFFSCREEN_HORIZONTAL_TEXT.store(false, Ordering::Relaxed);
        assert!(checksums.iter().all(|value| *value == checksums[0]));
        measure_horizontal_text_clip_setup(&app, checksums[0]);
        eprintln!("wide text paint checksum={} runs={} offscreen_runs={} offscreen_fallback_runs={}",
            checksums[0], app.page.runs.len(), offscreen_runs, offscreen_fallback_runs);
    }
}

#[cfg(test)]
mod button_icon_tests {
    use super::*;

    const ICON: &str = r##"<svg id="icon" width="24" height="24" viewBox="0 0 24 24">
        <path fill="#1976b2" d="M2 2H16V16H2Z M16 16H22V22H16Z"/>
    </svg>"##;

    fn button(inner: &str, css: &str) -> App {
        let mut app = App::new();
        app.document = crate::html::parse(&format!(r#"<!doctype html><html><head><style>
            body{{margin:0;background:white}}
            button{{width:48px;height:40px;padding:0;background:white}}
            {css}</style></head><body><form>
            <button type="submit" aria-label="Search">{inner}</button>
            </form></body></html>"#));
        app.forms = Forms::new(&app.document);
        app.reflow();
        app
    }

    #[test]
    fn native_button_icon_pixels_keep_the_submit_hit_target() {
        for inner in [ICON.to_owned(), format!(" <span><search-icon><div>{ICON}</div></search-icon></span> ")] {
            let mut app = button(&inner, "");
            let svg = (0..app.document.nodes.len())
                .find(|&i| app.document.attr(i, "id") == Some("icon")).unwrap();
            assert!(app.images.contains_key(&svg), "{}", app.status);
            assert_eq!(app.page.controls.len(), 1);
            let rect = &app.page.controls[0];
            let (cx, cy) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
            assert_eq!(app.page.control_at(cx, cy), Some(rect.node));
            let top = app.content_top() - app.scroll;
            let canvas = app.draw();
            let pixel = |dx: i32, dy: i32| canvas.pixels[
                (top + cy + dy) as usize * canvas.width + (cx + dx) as usize
            ] & 0xffffff;
            assert_eq!(pixel(-3, -3), 0x1976b2, "icon body");
            assert_eq!(pixel(7, 7), 0x1976b2, "icon handle");
            assert_eq!(pixel(-7, 7), 0xffffff, "transparent area");
        }
    }

    #[test]
    fn native_button_icon_obeys_wrappers_and_keeps_mixed_captions() {
        for inner in [
            format!("Search {ICON}"),
            format!("{ICON}{ICON}"),
            format!("<span style='display:none'>{ICON}</span>"),
            format!("<div style='visibility:hidden'>{ICON}</div>"),
            format!("<span style='opacity:0'>{ICON}</span>"),
            format!("<template>{ICON}</template>"),
            // The values cost more than an element may spend, so the picture is refused.
            format!("<svg><rect width='9' height='9' style='{}fill:var(--large)'/></svg>", crate::css::overflowing_map()),
        ] {
            let mut app = button(&inner, "");
            assert!(app.page.button_icons.is_empty(), "{}", &inner[..inner.len().min(200)]);
            let control = &app.page.controls[0];
            if inner.starts_with("Search") {
                assert_eq!(app.forms.controls[&control.node].caption, "Search");
            }
            let top = app.content_top() - app.scroll + control.y;
            let (x, w, h) = (control.x, control.width, control.height);
            let canvas = app.draw();
            for y in top..top + h {
                let start = y as usize * canvas.width + x as usize;
                assert!(canvas.pixels[start..start + w as usize].iter()
                    .all(|p| *p & 0xffffff != 0x1976b2), "{inner}");
            }
        }
    }

    #[test]
    fn native_button_icon_uses_content_size_and_preserves_focus_frame() {
        let mut app = button(
            &format!("<span>{ICON}</span>"),
            "button{box-sizing:border-box;padding:0 0 0 8px} span{width:12px;height:12px}
             svg{width:100%;height:100%}",
        );
        let rect = &app.page.controls[0];
        let icon = &app.page.button_icons[&rect.node];
        assert_eq!((icon.width, icon.height), (12, 12));
        let cx = rect.x + (rect.width + 8) / 2;
        let cy = app.content_top() - app.scroll + rect.y + rect.height / 2;
        let canvas = app.draw();
        assert_eq!(canvas.pixels[(cy - 2) as usize * canvas.width + (cx - 2) as usize] & 0xffffff, 0x1976b2);
        assert_eq!(canvas.pixels[(cy - 2) as usize * canvas.width + (cx - 8) as usize] & 0xffffff, 0xffffff);

        let mut app = button(ICON, "button{width:14px;height:14px} svg{width:64px;height:64px}");
        let rect = &app.page.controls[0];
        let (x, y) = (rect.x + rect.width / 2, app.content_top() - app.scroll + rect.y);
        let height = rect.height;
        app.focus = Focus::Control(rect.node);
        let canvas = app.draw();
        let pixel = |row: i32| canvas.pixels[row as usize * canvas.width + x as usize] & 0xffffff;
        assert_eq!(pixel(y), 0x178b78);
        assert_eq!(pixel(y + height / 2), 0x1976b2);
        assert_eq!(pixel(y + height - 2), 0x178b78);
        assert_eq!(pixel(y + height - 1), 0x178b78);
    }

    #[test]
    fn native_button_icon_reflows_at_the_used_svg_viewport() {
        for view_box in [true, false] {
            let mut svg = ICON.replace("<svg ", "<svg style='width:24px;height:24px' ");
            if !view_box {
                svg = svg.replace(" viewBox=\"0 0 24 24\"", "");
            }
            let mut app = button(&svg, "button{width:60px}");
            let node = app.page.button_icons[&app.page.controls[0].node].node;
            let bitmap = &app.images[&node];
            assert_eq!((bitmap.width, bitmap.height), (24, 24));
            let crate::html::NodeKind::Element { attrs, .. } = &mut app.document.nodes[node].kind
                else { unreachable!() };
            attrs.iter_mut().find(|a| a.name.qualified == "style").unwrap().value =
                "width:48px;height:24px".into();
            app.reflow();
            let bitmap = &app.images[&node];
            assert_eq!((bitmap.width, bitmap.height), (48, 24));
            let rect = &app.page.controls[0];
            let x = rect.x + rect.width / 2 - 24;
            let y = app.content_top() - app.scroll + rect.y + rect.height / 2 - 3;
            let canvas = app.draw();
            let pixel = |dx: usize| canvas.pixels[y as usize * canvas.width + x as usize + dx] & 0xffffff;
            if view_box {
                // The square viewBox is centered with twelve pixels of margin.
                assert_eq!(pixel(9), 0xffffff);
                assert_eq!(pixel(21), 0x1976b2);
            } else {
                // Without a viewBox the original x coordinates are absolute.
                assert_eq!(pixel(9), 0x1976b2);
                assert_eq!(pixel(21), 0xffffff);
            }
        }
    }
}
