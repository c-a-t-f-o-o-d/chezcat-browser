pub const GLYPH_WIDTH: i32 = 5;
pub const GLYPH_ADVANCE: i32 = 6;
pub const GLYPH_HEIGHT: i32 = 7;

// Limit a single surface to 256 MiB, including on allocation requests from
// unexpected window dimensions. An unavailable surface is represented as empty.
pub(crate) const MAX_CANVAS_PIXELS: usize = 64 * 1024 * 1024;

#[path = "paint_area.rs"]
mod area;
#[path = "paint_radius.rs"]
mod radius;
pub use radius::UniformBorder;
#[path = "paint_opacity.rs"]
mod opacity;
pub(crate) use opacity::{OpacityGroup, OpacityPainter};
#[path = "paint_button.rs"]
mod button;
pub(crate) use button::draw_native_button;

#[cfg(test)]
#[path = "paint_button_tests.rs"]
mod button_tests;

#[cfg(test)]
#[path = "paint_resample_tests.rs"]
mod resample_tests;

#[cfg(test)]
#[path = "paint_background_tests.rs"]
mod background_tests;

#[cfg(test)]
#[path = "paint_tests.rs"]
mod rounded_background_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ClipRect {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x.saturating_add(width.max(0)),
            bottom: y.saturating_add(height.max(0)),
        }
    }

    pub fn intersect(self, other: Self) -> Self {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        Self {
            left,
            top,
            right: self.right.min(other.right).max(left),
            bottom: self.bottom.min(other.bottom).max(top),
        }
    }

    /// The smallest rectangle around both.
    pub(crate) fn join(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn translate_y(self, delta: i32) -> Self {
        if self.top == i32::MIN && self.bottom == i32::MAX {
            return self;
        }
        Self {
            top: self.top.saturating_add(delta),
            bottom: self.bottom.saturating_add(delta),
            ..self
        }
    }
}

/// The place of something that is turned to the right by quarters. It is drawn
/// as if it stood upright, with its upper left corner at the same point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Quarters { pub(crate) area: ClipRect, pub(crate) count: u8 }

impl Quarters {
    pub(crate) fn new(area: ClipRect, count: u8) -> Self { Self { area, count: count % 4 } }

    /// Where a rectangle of the upright drawing is on the screen.
    pub(crate) fn out(self, rect: ClipRect) -> ClipRect { self.place(rect, self.count) }

    /// The way back.
    pub(crate) fn back(self, rect: ClipRect) -> ClipRect { self.place(rect, (4 - self.count) % 4) }

    fn place(self, rect: ClipRect, count: u8) -> ClipRect {
        let area = self.area;
        let (left, right) = (rect.left.saturating_sub(area.left), rect.right.saturating_sub(area.left));
        let (top, bottom) = (rect.top.saturating_sub(area.top), rect.bottom.saturating_sub(area.top));
        // The way back starts from the area on the screen, and the way there
        // ends in it. The sides that count are those that `from` had.
        let screen = (area.right.saturating_sub(area.left), area.bottom.saturating_sub(area.top));
        let (width, height) = if count == self.count { screen } else if count % 2 == 1 { (screen.1, screen.0) } else { screen };
        let [left, top, right, bottom] = match count {
            0 => return rect,
            1 => [width.saturating_sub(bottom), left, width.saturating_sub(top), right],
            2 => [width.saturating_sub(right), height.saturating_sub(bottom), width.saturating_sub(left), height.saturating_sub(top)],
            _ => [top, height.saturating_sub(right), bottom, height.saturating_sub(left)],
        };
        ClipRect {
            left: area.left.saturating_add(left), top: area.top.saturating_add(top),
            right: area.left.saturating_add(right), bottom: area.top.saturating_add(bottom),
        }
    }
}

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    clip: ClipRect,
    // Set only while painting browser-owned surfaces; page styled_text and
    // document FontSpecs keep their independent font selection.
    ui_font: Option<crate::text::FontSpec>,
    /// What is drawn now is turned.
    turned: Option<Quarters>,
}

/// Preserve the existing top/right/bottom/left side precedence. Translucent
/// sides partition the border area so an overlapping corner is blended once.
pub(crate) fn border_segments(
    x: i32, y: i32, width: i32, height: i32, border: [i32; 4], alpha: [u8; 4],
) -> [(i32, i32, i32, i32); 4] {
    if alpha == [255; 4] {
        return [
            (x, y, width, border[0]),
            (x.saturating_add(width).saturating_sub(border[1]), y, border[1], height),
            (x, y.saturating_add(height).saturating_sub(border[2]), width, border[2]),
            (x, y, border[3], height),
        ];
    }
    let width = width.max(0);
    let height = height.max(0);
    let left = border[3].clamp(0, width);
    let right = border[1].clamp(0, width - left);
    let bottom = border[2].clamp(0, height);
    let top = border[0].clamp(0, height - bottom);
    [
        (x.saturating_add(left), y, width - left - right, top),
        (x.saturating_add(width - right), y, right, height - bottom),
        (x.saturating_add(left), y.saturating_add(height - bottom), width - left, bottom),
        (x, y, left, height),
    ]
}

impl Canvas {
    /// Copy a finished document surface before composing native window chrome.
    /// The source surface remains immutable for subsequent repaints. Leave
    /// room for browser rows without changing any page drawing coordinates.
    pub(crate) fn copy_surface(&self, spare_rows: usize) -> Self {
        let mut pixels = Vec::new();
        let count = self.pixels.len();
        let capacity = self.width.checked_mul(spare_rows)
            .and_then(|extra| count.checked_add(extra))
            .filter(|n| *n <= MAX_CANVAS_PIXELS).unwrap_or(count);
        if pixels.try_reserve_exact(capacity).is_err()
            && (capacity == count || pixels.try_reserve_exact(count).is_err())
        {
            return Self::new(0, 0);
        }
        pixels.extend_from_slice(&self.pixels);
        Self { width: self.width, height: self.height, pixels,
            clip: ClipRect::new(0, 0, self.width as i32, self.height as i32), ui_font: None, turned: None }
    }

    /// Move a completed body down in its own buffer. When the body was
    /// drawn without spare capacity, copy it directly into its final rows.
    pub(crate) fn prepend_rows(mut self, rows: usize) -> Option<Self> {
        let height = self.height.checked_add(rows)?;
        let count = self.width.checked_mul(height)?;
        if self.width == 0 || count > MAX_CANVAS_PIXELS
            || self.pixels.len() != self.width * self.height
        {
            return None;
        }
        let body = self.pixels.len();
        let start = count - body;
        if self.pixels.capacity() >= count {
            self.pixels.resize(count, 0);
            self.pixels.copy_within(..body, start);
        } else {
            let mut pixels = Vec::new();
            pixels.try_reserve_exact(count).ok()?;
            pixels.resize(start, 0);
            pixels.extend_from_slice(&self.pixels);
            self.pixels = pixels;
        }
        self.height = height;
        self.set_clip(None);
        Some(self)
    }

    pub fn new(width: usize, height: usize) -> Self {
        let empty = || Self {
            width: 0,
            height: 0,
            pixels: Vec::new(),
            clip: ClipRect::new(0, 0, 0, 0),
            ui_font: None,
            turned: None,
        };
        let Some(count) = width.checked_mul(height) else {
            return empty();
        };
        if count == 0 || count > MAX_CANVAS_PIXELS {
            return empty();
        }

        let mut pixels = Vec::new();
        if pixels.try_reserve_exact(count).is_err() {
            return empty();
        }
        pixels.resize(count, 0);
        Self {
            width,
            height,
            pixels,
            clip: ClipRect::new(0, 0, width as i32, height as i32),
            ui_font: None,
            turned: None,
        }
    }

    pub fn set_clip(&mut self, clip: Option<ClipRect>) {
        let surface = ClipRect::new(0, 0, self.width as i32, self.height as i32);
        self.clip = clip.map_or(surface, |clip| surface.intersect(self.turned.map_or(clip, |turned| turned.out(clip))));
    }

    pub fn clip(&self) -> ClipRect {
        self.turned.map_or(self.clip, |turned| turned.back(self.clip))
    }

    /// Draw something upright inside of a turned drawing. The painter gets the
    /// place of a point of that drawing on the screen.
    pub(crate) fn level(&mut self, (x, y): (i32, i32), draw: impl FnOnce(&mut Self, (i32, i32))) {
        let before = self.turned.take();
        let place = before.map_or((x, y), |turned| { let place = turned.out(ClipRect::new(x, y, 0, 0)); (place.left, place.top) });
        draw(self, place);
        self.turned = before;
    }

    /// Draw something that is turned. Its painter works as if it were not.
    /// Only text and plain rectangles can be drawn so.
    pub(crate) fn turned(&mut self, quarters: Quarters, draw: impl FnOnce(&mut Self)) {
        let before = std::mem::replace(&mut self.turned, Some(quarters).filter(|quarters| quarters.count != 0));
        draw(self);
        self.turned = before;
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        self.fill_rect_wide(
            i64::from(x),
            i64::from(y),
            i64::from(w),
            i64::from(h),
            color,
        );
    }

    /// Source-over an RGB rectangle against the current clipped canvas.
    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32, alpha: u8) {
        if alpha == 0 || w <= 0 || h <= 0 {
            return;
        }
        if alpha == 255 {
            self.fill_rect(x, y, w, h, color);
            return;
        }
        let (x, y, w, h) = self.turned.map_or((x, y, w, h), |turned| {
            let place = turned.out(ClipRect::new(x, y, w, h));
            (place.left, place.top, place.right - place.left, place.bottom - place.top)
        });
        let left = i64::from(x).max(0).max(i64::from(self.clip.left));
        let top = i64::from(y).max(0).max(i64::from(self.clip.top));
        let right = (i64::from(x) + i64::from(w)).min(self.width as i64).min(i64::from(self.clip.right));
        let bottom = (i64::from(y) + i64::from(h)).min(self.height as i64).min(i64::from(self.clip.bottom));
        if left >= right || top >= bottom {
            return;
        }
        let source = color & 0x00ff_ffff;
        let alpha = u32::from(alpha);
        let inverse = 255 - alpha;
        for row in top as usize..bottom as usize {
            let start = row * self.width + left as usize;
            let end = row * self.width + right as usize;
            for pixel in &mut self.pixels[start..end] {
                let channel = |shift: u32| {
                    ((((source >> shift) & 255) * alpha + ((*pixel >> shift) & 255) * inverse + 127) / 255) << shift
                };
                *pixel = channel(16) | channel(8) | channel(0);
            }
        }
    }

    /// Blend one RGB pixel with an eight-bit coverage value. Like the other
    /// painting operations, this observes both the surface bounds and clip.
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: u32, coverage: u8) {
        let (x, y) = self.turned.map_or((x, y), |turned| { let place = turned.out(ClipRect::new(x, y, 1, 1)); (place.left, place.top) });
        if coverage == 0 || !self.clip.contains(x, y) || x < 0 || y < 0 {
            return;
        }
        if x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let Some(index) = (y as usize)
            .checked_mul(self.width)
            .and_then(|row| row.checked_add(x as usize))
        else {
            return;
        };
        let Some(pixel) = self.pixels.get_mut(index) else {
            return;
        };
        let color = color & 0x00ff_ffff;
        if coverage == 255 {
            *pixel = color;
            return;
        }
        let alpha = u32::from(coverage);
        let inverse = 255 - alpha;
        let channel = |shift: u32| -> u32 {
            ((((color >> shift) & 255) * alpha + ((*pixel >> shift) & 255) * inverse + 127) / 255)
                << shift
        };
        *pixel = channel(16) | channel(8) | channel(0);
    }

    fn fill_rect_wide(&mut self, x: i64, y: i64, w: i64, h: i64, color: u32) {
        if w <= 0 || h <= 0 || self.pixels.is_empty() {
            return;
        }
        let (x, y, w, h) = self.turned.map_or((x, y, w, h), |turned| {
            let near = |value: i64| value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let place = turned.out(ClipRect { left: near(x), top: near(y), right: near(x.saturating_add(w)), bottom: near(y.saturating_add(h)) });
            (i64::from(place.left), i64::from(place.top), i64::from(place.right) - i64::from(place.left), i64::from(place.bottom) - i64::from(place.top))
        });
        let width = self.width.min(i64::MAX as usize) as i64;
        let height = self.height.min(i64::MAX as usize) as i64;
        let left = x.clamp(0, width).max(i64::from(self.clip.left));
        let top = y.clamp(0, height).max(i64::from(self.clip.top));
        let right = x
            .saturating_add(w)
            .clamp(0, width)
            .min(i64::from(self.clip.right));
        let bottom = y
            .saturating_add(h)
            .clamp(0, height)
            .min(i64::from(self.clip.bottom));
        if left >= right || top >= bottom {
            return;
        }

        let color = color & 0x00ff_ffff;
        for row in top as usize..bottom as usize {
            let Some(start) = row
                .checked_mul(self.width)
                .and_then(|offset| offset.checked_add(left as usize))
            else {
                return;
            };
            if start >= self.pixels.len() {
                return;
            }
            let end = start
                .saturating_add((right - left) as usize)
                .min(self.pixels.len());
            self.pixels[start..end].fill(color);
        }
    }

    /// Select browser text independently from page text. Returning the old
    /// selection lets a Settings preview restore the committed font afterward.
    pub fn set_ui_font(
        &mut self,
        font: Option<crate::text::FontSpec>,
    ) -> Option<crate::text::FontSpec> {
        std::mem::replace(&mut self.ui_font, font)
    }

    /// The exact browser font used for a control's text, caret and selection.
    pub fn ui_font_spec(&self, scale: i32) -> Option<crate::text::FontSpec> {
        self.ui_font.as_ref().map(|font| font.resized(crate::ui_text::size(scale)))
    }

    /// Measure with the same family and size that `text` paints.
    pub fn text_width(&self, text: &str, scale: i32) -> i32 {
        if scale <= 0 {
            return 0;
        }
        let font = self.ui_font_spec(scale);
        crate::ui_text::measure(text, scale, font.as_ref())
    }

    /// Fit a single-line browser label, including its ellipsis, to real pixels.
    pub fn fit_text(&self, text: &str, pixels: i32, scale: i32) -> String {
        if scale <= 0 || pixels <= 0 {
            return String::new();
        }
        let font = self.ui_font_spec(scale);
        crate::ui_text::fit(text, pixels, scale, font.as_ref())
    }

    /// Draw browser text with the selected local font, or the original pixel
    /// font when no browser font is active. Page fallback uses `styled_text`.
    pub fn text(&mut self, x: i32, y: i32, text: &str, scale: i32, color: u32) {
        if scale <= 0 || self.pixels.is_empty() {
            return;
        }
        if let Some(font) = self.ui_font_spec(scale) {
            crate::ui_text::draw(self, &font, x, y, text, scale, color);
        } else {
            self.styled_text(x, y, text, scale, color, false);
        }
    }

    pub fn styled_text(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        scale: i32,
        color: u32,
        italic: bool,
    ) {
        if scale <= 0 || self.pixels.is_empty() {
            return;
        }

        let scale = i64::from(scale);
        let advance = i64::from(GLYPH_ADVANCE) * scale;
        let glyph_width = i64::from(GLYPH_WIDTH) * scale;
        let glyph_height = i64::from(GLYPH_HEIGHT) * scale;
        let line_height = i64::from(GLYPH_HEIGHT + 2) * scale;
        let surface = ClipRect::new(0, 0, self.width as i32, self.height as i32);
        let surface = self.turned.map_or(surface, |turned| turned.back(surface));
        let origin_x = i64::from(x);
        let mut pen_x = origin_x;
        let mut pen_y = i64::from(y);

        for character in text.chars() {
            match character {
                '\n' => {
                    pen_x = origin_x;
                    pen_y = pen_y.saturating_add(line_height);
                    continue;
                }
                '\r' => continue,
                '\t' => {
                    pen_x = pen_x.saturating_add(advance * 4);
                    continue;
                }
                _ => {}
            }

            if pen_x < i64::from(surface.right)
                && pen_y < i64::from(surface.bottom)
                && pen_x.saturating_add(glyph_width) > i64::from(surface.left)
                && pen_y.saturating_add(glyph_height) > i64::from(surface.top)
            {
                let rows = glyph(character);
                for (row, bits) in rows.iter().enumerate() {
                    for column in 0..GLYPH_WIDTH {
                        if bits & (1 << (GLYPH_WIDTH - 1 - column)) != 0 {
                            self.fill_rect_wide(
                                pen_x.saturating_add(
                                    i64::from(column) * scale
                                        + if italic {
                                            (6 - row as i64) * scale / 3
                                        } else {
                                            0
                                        },
                                ),
                                pen_y.saturating_add(row as i64 * scale),
                                scale,
                                scale,
                                color,
                            );
                        }
                    }
                }
            }
            pen_x = pen_x.saturating_add(advance);
        }
    }

    /// Smooth scaling on our surface. Source pixels remain straight alpha;
    /// interpolation and compositing use premultiplied contributions to avoid
    /// colored fringes from RGB stored underneath transparent pixels.
    pub fn image(&mut self, x: i32, y: i32, w: i32, h: i32, bitmap: &crate::image::Bitmap) {
        self.image_filtered(x, y, w, h, bitmap, crate::css::ImageRendering::Auto);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image_filtered(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        bitmap: &crate::image::Bitmap,
        rendering: crate::css::ImageRendering,
    ) {
        self.image_filtered_with_clip(x, y, w, h, bitmap, rendering, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn image_filtered_with_clip(
        &mut self, x: i32, y: i32, w: i32, h: i32, bitmap: &crate::image::Bitmap,
        rendering: crate::css::ImageRendering, mask: Option<RoundedImageClip>,
    ) {
        if w <= 0 || h <= 0 || bitmap.width == 0 || bitmap.height == 0 || self.pixels.is_empty() {
            return;
        }
        let Some(count) = bitmap.width.checked_mul(bitmap.height) else {
            return;
        };
        if count > bitmap.pixels.len()
            || count > crate::image::MAX_PIXELS
            || bitmap.width > 16_384
            || bitmap.height > 16_384
        {
            return;
        }
        let left = i64::from(x)
            .clamp(0, self.width as i64)
            .max(i64::from(self.clip.left)) as usize;
        let top = i64::from(y)
            .clamp(0, self.height as i64)
            .max(i64::from(self.clip.top)) as usize;
        let right = (i64::from(x) + i64::from(w))
            .clamp(0, self.width as i64)
            .min(i64::from(self.clip.right)) as usize;
        let bottom = (i64::from(y) + i64::from(h))
            .clamp(0, self.height as i64)
            .min(i64::from(self.clip.bottom)) as usize;
        if left >= right || top >= bottom {
            return;
        }
        // Native-size pixels need no sampling coordinates or interpolation.
        // Retain the same source-over rounding as the zero-weight sampler.
        if w as usize == bitmap.width && h as usize == bitmap.height {
            let source_left = (left as i64 - i64::from(x)) as usize;
            for py in top..bottom {
                let source_row = (py as i64 - i64::from(y)) as usize * bitmap.width;
                let source = &bitmap.pixels[source_row + source_left
                    ..source_row + source_left + right - left];
                let destination = &mut self.pixels[py * self.width + left..py * self.width + right];
                if let Some(mask) = mask {
                    let row = mask.row(py, left, right);
                    let start = row.full_left - left;
                    let end = row.full_right - left;
                    for (dst, &pixel) in destination[start..end].iter_mut().zip(&source[start..end]) {
                        *dst = image_source_over(pixel, *dst);
                    }
                    for range in [0..start, end..right - left] {
                        for column in range {
                            let dst = &mut destination[column];
                            *dst = image_mix_coverage([source[column]; 4], 0, 0, *dst,
                                mask.coverage(left + column, py), None);
                        }
                    }
                } else {
                    for (dst, &pixel) in destination.iter_mut().zip(source) {
                        *dst = image_source_over(pixel, *dst);
                    }
                }
            }
            return;
        }
        if matches!(
            rendering,
            crate::css::ImageRendering::Auto
                | crate::css::ImageRendering::Smooth
                | crate::css::ImageRendering::HighQuality
        ) && ((w as usize) < bitmap.width || (h as usize) < bitmap.height)
            && area::image(
                self,
                (x, y),
                (w as usize, h as usize),
                bitmap,
                (left, top, right, bottom),
                mask,
            )
        {
            return;
        }
        // Only visible columns are prepared. No intermediate scaled bitmap is
        // allocated, even for extreme CSS dimensions or image-rendering's
        // virtual integer expansion. At most 16K small column descriptors.
        let mut columns = Vec::new();
        if right - left <= 16_384 && columns.try_reserve_exact(right - left).is_ok() {
            for px in left..right {
                columns.push(image_axis(
                    (px as i64 - i64::from(x)) as u64,
                    w as u64,
                    bitmap.width,
                    rendering,
                ));
            }
        }
        for py in top..bottom {
            let row = mask.map(|mask| mask.row(py, left, right));
            let vertical = image_axis(
                (py as i64 - i64::from(y)) as u64,
                h as u64,
                bitmap.height,
                rendering,
            );
            for px in left..right {
                let horizontal = columns.get(px - left).copied().unwrap_or_else(|| {
                    image_axis(
                        (px as i64 - i64::from(x)) as u64,
                        w as u64,
                        bitmap.width,
                        rendering,
                    )
                });
                let dst = &mut self.pixels[py * self.width + px];
                let samples = [
                    bitmap.pixels[vertical.first * bitmap.width + horizontal.first],
                    bitmap.pixels[vertical.first * bitmap.width + horizontal.second],
                    bitmap.pixels[vertical.second * bitmap.width + horizontal.first],
                    bitmap.pixels[vertical.second * bitmap.width + horizontal.second],
                ];
                *dst = if let Some(row) = &row {
                    image_mix_coverage(samples, horizontal.weight, vertical.weight, *dst, row.coverage(px), None)
                } else { image_mix(samples, horizontal.weight, vertical.weight, *dst) };
            }
        }
    }
}

#[derive(Clone, Copy)]
struct RoundedImageClip {
    rect: ClipRect,
    radius: f64,
}

// A conservative central bar has exactly full coverage. Cache its visible
// interval once per row; curved corners keep the original scalar arithmetic.
#[derive(Clone, Copy)]
struct RoundedImageRow {
    clip: RoundedImageClip,
    y: usize,
    full_left: usize,
    full_right: usize,
}

impl RoundedImageRow {
    fn coverage(&self, x: usize) -> u32 {
        if x >= self.full_left && x < self.full_right { 255 }
        else { self.clip.coverage(x, self.y) }
    }
}

impl RoundedImageClip {
    fn row(self, y: usize, left: usize, right: usize) -> RoundedImageRow {
        let py = (y as i64 - i64::from(self.rect.top)) as f64 + 0.5;
        let width = f64::from(self.rect.right.saturating_sub(self.rect.left));
        let height = f64::from(self.rect.bottom.saturating_sub(self.rect.top));
        let (full_left, full_right) = if py >= 0.0 && py < height {
            let pad = if py >= self.radius && py <= height - self.radius { 0.0 }
                else { self.radius };
            // Centers on either inclusive central-bar boundary are fully
            // covered, including half-integer radii in odd-sized boxes.
            let start = (f64::from(self.rect.left) + pad - 0.5).ceil()
                .clamp(left as f64, right as f64) as usize;
            let end = ((f64::from(self.rect.left) + width - pad - 0.5).floor() + 1.0)
                .clamp(start as f64, right as f64) as usize;
            (start, end)
        } else { (left, left) };
        RoundedImageRow { clip: self, y, full_left, full_right }
    }

    fn coverage(self, x: usize, y: usize) -> u32 {
        radius::rounded_coverage(
            (x as i64 - i64::from(self.rect.left)) as f64 + 0.5,
            (y as i64 - i64::from(self.rect.top)) as f64 + 0.5,
            f64::from(self.rect.right.saturating_sub(self.rect.left)),
            f64::from(self.rect.bottom.saturating_sub(self.rect.top)), self.radius,
        )
    }
}

#[derive(Clone, Copy)]
struct ImageAxis {
    first: usize,
    second: usize,
    weight: u32,
}

fn image_axis(
    offset: u64,
    destination: u64,
    source: usize,
    rendering: crate::css::ImageRendering,
) -> ImageAxis {
    use crate::css::ImageRendering;
    let source = source as u64;
    let denominator = destination * 2;
    if rendering == ImageRendering::CrispEdges {
        let index = (((offset * 2 + 1) * source) / denominator).min(source - 1) as usize;
        return ImageAxis {
            first: index,
            second: index,
            weight: 0,
        };
    }
    // Pixelated first chooses the nearest integer expansion on each axis,
    // then smooths any residual fractional scaling. Mapping its virtual grid
    // back to the original image costs four samples, not a huge temporary.
    let integer = if rendering == ImageRendering::Pixelated {
        ((destination + source / 2) / source).max(1)
    } else {
        1
    };
    let extent = source * integer;
    let numerator = (offset * 2 + 1) * extent;
    // Quotient/remainder avoids multiplying a huge CSS coordinate by 256
    // before division. Each term is bounded by i32 destination dimensions
    // and our existing four-megapixel source limit.
    let fixed = ((numerator / denominator) * 256 + (numerator % denominator) * 256 / denominator)
        as i64
        - 128;
    if fixed <= 0 {
        return ImageAxis {
            first: 0,
            second: 0,
            weight: 0,
        };
    }
    let first = ((fixed as u64) >> 8).min(extent - 1);
    let second = (first + 1).min(extent - 1);
    ImageAxis {
        first: (first / integer) as usize,
        second: (second / integer) as usize,
        weight: (fixed as u32) & 255,
    }
}

fn image_mix(samples: [u32; 4], x: u32, y: u32, background: u32) -> u32 {
    // Identical texels have no interpolation variation. Composite once with
    // the existing exact alpha rounding instead of mixing four equal values.
    if (x == 0 && y == 0)
        || (samples[0] == samples[1] && samples[0] == samples[2] && samples[0] == samples[3])
    {
        return image_source_over(samples[0], background);
    }
    let weights = [(256 - x) * (256 - y), x * (256 - y), (256 - x) * y, x * y];
    if samples.iter().all(|pixel| pixel >> 24 == 255) {
        let mut output = 0;
        for shift in [0, 8, 16] {
            let mixed: u32 = samples
                .iter()
                .zip(weights)
                .map(|(pixel, weight)| ((pixel >> shift) & 255) * weight)
                .sum();
            output |= ((mixed + 32_768) >> 16) << shift;
        }
        return output;
    }
    let alpha: u64 = samples
        .iter()
        .zip(weights)
        .map(|(pixel, weight)| u64::from(pixel >> 24) * u64::from(weight))
        .sum();
    if alpha == 0 {
        return background;
    }
    let denominator = 255u64 * 65_536;
    let remaining = denominator - alpha;
    let mut output = 0;
    for shift in [0, 8, 16] {
        let premultiplied: u64 = samples
            .iter()
            .zip(weights)
            .map(|(pixel, weight)| {
                u64::from((pixel >> shift) & 255) * u64::from(pixel >> 24) * u64::from(weight)
            })
            .sum();
        let channel =
            (premultiplied + u64::from((background >> shift) & 255) * remaining + denominator / 2)
                / denominator;
        output |= (channel as u32) << shift;
    }
    output
}

fn image_source_over(pixel: u32, background: u32) -> u32 {
    let alpha = pixel >> 24;
    if alpha == 0 {
        return background;
    }
    if alpha == 255 {
        return pixel & 0xffffff;
    }
    let mut output = 0;
    for shift in [0, 8, 16] {
        output |= ((((pixel >> shift) & 255) * alpha
            + ((background >> shift) & 255) * (255 - alpha)
            + 127)
            / 255)
            << shift;
    }
    output
}

// Apply geometric coverage to premultiplied samples before the single
// destination composite. Coverage255 retains existing sampling arithmetic.
fn image_mix_coverage(samples: [u32; 4], x: u32, y: u32, background: u32, coverage: u32, backing: Option<u32>) -> u32 {
    if coverage == 255 { return image_mix(samples, x, y, backing.unwrap_or(background)); }
    if coverage == 0 { return background; }
    let weights = [(256-x)*(256-y), x*(256-y), (256-x)*y, x*y];
    let alpha: u64 = samples.iter().zip(weights)
        .map(|(pixel, weight)| u64::from(pixel >> 24) * u64::from(weight)).sum();
    let material_denominator = 255u64 * 65_536;
    let denominator = 255 * material_denominator;
    let covered_alpha = if backing.is_some() { material_denominator } else { alpha } * u64::from(coverage);
    let mut output = 0;
    for shift in [0, 8, 16] {
        let source: u64 = samples.iter().zip(weights).map(|(pixel, weight)|
            u64::from((pixel >> shift) & 255) * u64::from(pixel >> 24) * u64::from(weight))
            .sum::<u64>();
        let material = source + backing.map_or(0, |color|
            u64::from((color >> shift) & 255) * (material_denominator-alpha));
        output |= (((material * u64::from(coverage)
            + u64::from((background >> shift) & 255) * (denominator-covered_alpha)
            + denominator/2) / denominator) as u32) << shift;
    }
    output
}

#[derive(Clone, Debug)]
pub struct BackgroundPresentation {
    pub size: crate::css::BackgroundSize,
    /// Horizontal and vertical repetition of the single background layer.
    pub repeat: [bool; 2],
    /// Alignment fraction of leftover space, followed by zoomed pixel offset.
    pub position: [(f32, f32); 2],
    pub scale: f32,
    pub rendering: crate::css::ImageRendering,
}

impl BackgroundPresentation {
    /// The size of one tile of a picture of these pixels, for the size of the
    /// positioning area.
    pub(crate) fn tile(&self, (ow, oh): (i64, i64), bitmap: (usize, usize)) -> Option<(f64, f64)> {
        let (sw, sh) = (bitmap.0 as f64, bitmap.1 as f64);
        let (dw, dh) = match self.size {
            crate::css::BackgroundSize::Auto => (sw * f64::from(self.scale), sh * f64::from(self.scale)),
            crate::css::BackgroundSize::Contain => {
                let factor = (ow as f64 / sw).min(oh as f64 / sh);
                (sw * factor, sh * factor)
            }
            crate::css::BackgroundSize::Cover => {
                let factor = (ow as f64 / sw).max(oh as f64 / sh);
                (sw * factor, sh * factor)
            }
            crate::css::BackgroundSize::Dimensions(ref dimensions) => {
                let scale = f64::from(self.scale);
                let mut resolved = [None; 2];
                for (axis, reference) in [ow, oh].into_iter().enumerate() {
                    if !matches!(dimensions[axis], crate::css::Length::Auto) {
                        // Lengths are already computed by CSS. Percentages use
                        // the unzoomed positioning area, then zoom exactly once.
                        let Some(value) = dimensions[axis].resolve((reference as f64 / scale) as f32, 0.0, 0.0) else { return None };
                        resolved[axis] = Some(f64::from(value) * scale);
                    }
                }
                match resolved {
                    [Some(width), Some(height)] => (width, height),
                    [Some(width), None] => (width, width * sh / sw),
                    [None, Some(height)] => (height * sw / sh, height),
                    [None, None] => (sw * scale, sh * scale),
                }
            }
        };
        (dw.is_finite() && dh.is_finite() && dw > 0.0 && dh > 0.0
            && dw.round() <= f64::from(i32::MAX) && dh.round() <= f64::from(i32::MAX)).then_some((dw, dh))
    }

    /// The same place for a picture that already has the size of a tile.
    pub(crate) fn at(self, (width, height): (f64, f64)) -> Self {
        let size = crate::css::BackgroundSize::Dimensions([width, height].map(|side| crate::css::Length::Px(side as f32 / self.scale)));
        Self { size, ..self }
    }
}

fn background_axis(pixel: i64, start: i64, extent: u64, repeat: bool) -> Option<u64> {
    let offset = pixel.checked_sub(start)?;
    let extent = i64::try_from(extent).ok().filter(|extent| *extent > 0)?;
    if repeat {
        Some(offset.rem_euclid(extent) as u64)
    } else {
        (offset >= 0 && offset < extent).then_some(offset as u64)
    }
}

impl Canvas {
    /// Paint one rectangular layer, independently positioned within origin.
    /// Work is bounded by visible pixels, without expanded bitmaps or tiles.
    /// Native controls retain this rectangular entry.
    pub fn background_image(
        &mut self,
        rect: ClipRect,
        origin: ClipRect,
        bitmap: &crate::image::Bitmap,
        presentation: BackgroundPresentation,
    ) {
        self.rounded_background_image(rect, origin, bitmap, presentation, 0.0);
    }

    /// Equal circular painting corners. The caller resolves the inner radius
    /// from final outer geometry; zero retains the rectangular fast paths.
    pub(crate) fn rounded_background_image(
        &mut self, rect: ClipRect, origin: ClipRect,
        bitmap: &crate::image::Bitmap, presentation: BackgroundPresentation, radius: f32,
    ) {
        self.background_layer(rect, origin, bitmap, presentation, radius, None);
    }

    /// Flatten the existing opaque color and image material before applying
    /// curved coverage. Missing/invalid image data never hides the color.
    pub(crate) fn colored_background_image(
        &mut self, rect: ClipRect, origin: ClipRect, bitmap: Option<&crate::image::Bitmap>,
        presentation: BackgroundPresentation, radius: f32, color: u32,
    ) {
        if let Some(bitmap) = bitmap {
            self.background_layer(rect, origin, bitmap, presentation, radius, Some(color));
        } else {
            self.fill_rounded_rect_alpha(rect.left, rect.top, rect.right.saturating_sub(rect.left),
                rect.bottom.saturating_sub(rect.top), radius, color, 255);
        }
    }

    fn background_layer(
        &mut self, rect: ClipRect, origin: ClipRect, bitmap: &crate::image::Bitmap,
        presentation: BackgroundPresentation, radius: f32, backing: Option<u32>,
    ) {
        if !radius.is_finite() { return; }
        let authored_radius = radius;
        let radius = f64::from(radius.max(0.0)).min(
            f64::from(rect.right.saturating_sub(rect.left).min(rect.bottom.saturating_sub(rect.top)).max(0)) * 0.5);
        let reject = |canvas: &mut Self| {
            if let Some(color) = backing {
                canvas.fill_rounded_rect_alpha(rect.left, rect.top, rect.right.saturating_sub(rect.left),
                    rect.bottom.saturating_sub(rect.top), radius as f32, color, 255);
            }
        };
        if bitmap.width == 0 || bitmap.height == 0 || self.pixels.is_empty()
            || bitmap.width > 16_384 || bitmap.height > 16_384
            || !presentation.scale.is_finite() || presentation.scale <= 0.0
            || presentation.position.iter().any(|&(fraction, offset)| !fraction.is_finite() || !offset.is_finite())
        {
            return reject(self);
        }
        let Some(count) = bitmap.width.checked_mul(bitmap.height) else { return reject(self); };
        if count > bitmap.pixels.len() || count > crate::image::MAX_PIXELS { return reject(self); }
        let ow = i64::from(origin.right) - i64::from(origin.left);
        let oh = i64::from(origin.bottom) - i64::from(origin.top);
        if ow <= 0 || oh <= 0 { return reject(self); }
        let Some((dw, dh)) = presentation.tile((ow, oh), (bitmap.width, bitmap.height)) else { return reject(self) };
        let (width, height) = (dw.round().max(1.0) as u64, dh.round().max(1.0) as u64);
        let x = (f64::from(origin.left) + (ow as f64 - width as f64) * f64::from(presentation.position[0].0)
            + f64::from(presentation.position[0].1)).round();
        let y = (f64::from(origin.top) + (oh as f64 - height as f64) * f64::from(presentation.position[1].0)
            + f64::from(presentation.position[1].1)).round();
        if !x.is_finite() || !y.is_finite()
            || x < f64::from(i32::MIN) || x > f64::from(i32::MAX)
            || y < f64::from(i32::MIN) || y > f64::from(i32::MAX)
        { return reject(self); }
        let (x, y) = (x as i64, y as i64);
        let mut visible = rect.intersect(self.clip).intersect(ClipRect::new(0, 0, self.width as i32, self.height as i32));
        // A nonrepeating image cannot contribute outside its destination. In
        // particular, a small decorative image must not scan a whole page.
        if backing.is_none() && !presentation.repeat[0] {
            visible.left = i64::from(visible.left).max(x).min(i64::from(visible.right)) as i32;
            visible.right = i64::from(visible.right).min(x + width as i64).max(i64::from(visible.left)) as i32;
        }
        if backing.is_none() && !presentation.repeat[1] {
            visible.top = i64::from(visible.top).max(y).min(i64::from(visible.bottom)) as i32;
            visible.bottom = i64::from(visible.bottom).min(y + height as i64).max(i64::from(visible.top)) as i32;
        }
        if visible.left >= visible.right || visible.top >= visible.bottom { return; }
        // A validated opaque one-texel image is spatially constant. When its
        // tiles cover the complete painting box, use the existing rounded
        // color spans instead of resampling and evaluating every interior
        // pixel. Keep partial coverage, source alpha and invalid data below.
        if radius > 0.0 && bitmap.width == 1 && bitmap.height == 1
            && rect.right.checked_sub(rect.left).is_some()
            && rect.bottom.checked_sub(rect.top).is_some()
            && bitmap.pixels[0] >> 24 == 255
            && (presentation.repeat[0] || (x <= i64::from(rect.left) && x + width as i64 >= i64::from(rect.right)))
            && (presentation.repeat[1] || (y <= i64::from(rect.top) && y + height as i64 >= i64::from(rect.bottom)))
        {
            self.fill_rounded_rect_alpha(rect.left, rect.top, rect.right.saturating_sub(rect.left),
                rect.bottom.saturating_sub(rect.top), authored_radius, bitmap.pixels[0] & 0xffffff, 255);
            return;
        }
        // Exact-size tiles have no interpolation weights. Composite contiguous
        // source spans, wrapping only at tile edges, without a sampling table.
        if backing.is_none() && radius == 0.0 && width as usize == bitmap.width && height as usize == bitmap.height {
            let Some(initial_x) = background_axis(i64::from(visible.left), x, width, presentation.repeat[0]) else { return; };
            for py in visible.top as usize..visible.bottom as usize {
                let Some(source_y) = background_axis(py as i64, y, height, presentation.repeat[1]) else { continue; };
                let Some(start) = py.checked_mul(self.width).and_then(|row| row.checked_add(visible.left as usize)) else { return; };
                let Some(end) = start.checked_add((visible.right - visible.left) as usize) else { return; };
                let Some(destination) = self.pixels.get_mut(start..end) else { return; };
                let source_row = source_y as usize * bitmap.width;
                if bitmap.width == 1 {
                    let pixel = bitmap.pixels[source_row];
                    if pixel >> 24 == 255 {
                        destination.fill(pixel & 0xffffff);
                    } else {
                        for dst in destination {
                            *dst = image_source_over(pixel, *dst);
                        }
                    }
                    continue;
                }
                let mut source_x = initial_x as usize;
                let mut painted = 0;
                while painted < destination.len() {
                    let count = (bitmap.width - source_x).min(destination.len() - painted);
                    let source = &bitmap.pixels[source_row + source_x..source_row + source_x + count];
                    for (dst, &pixel) in destination[painted..painted + count].iter_mut().zip(source) {
                        *dst = image_source_over(pixel, *dst);
                    }
                    painted += count;
                    source_x = 0;
                }
            }
            return;
        }
        // Horizontal sampling is identical on every row. Reuse it, as the
        // replaced-image painter does, instead of repeating integer division
        // for every background pixel. Allocation failure keeps the same output.
        let left = visible.left as usize;
        let right = visible.right as usize;
        let column = |px: usize| background_axis(px as i64, x, width, presentation.repeat[0])
            .map(|offset| image_axis(offset, width, bitmap.width, presentation.rendering));
        let mut columns = Vec::new();
        if right - left <= 16_384 && columns.try_reserve_exact(right - left).is_ok() {
            columns.extend((left..right).map(column));
        }
        for py in visible.top as usize..visible.bottom as usize {
            let vertical = background_axis(py as i64, y, height, presentation.repeat[1])
                .map(|offset| image_axis(offset, height, bitmap.height, presentation.rendering));
            if vertical.is_none() && backing.is_none() { continue; }
            for px in left..right {
                let coverage = if radius == 0.0 { 255 } else {
                    radius::rounded_coverage((px as i64-i64::from(rect.left)) as f64+0.5,
                        (py as i64-i64::from(rect.top)) as f64+0.5,
                        (i64::from(rect.right)-i64::from(rect.left)) as f64,
                        (i64::from(rect.bottom)-i64::from(rect.top)) as f64, radius)
                };
                if coverage == 0 { continue; }
                let horizontal = columns.get(px - left).copied().unwrap_or_else(|| column(px));
                let Some(index) = py.checked_mul(self.width).and_then(|row| row.checked_add(px)) else { return; };
                let Some(dst) = self.pixels.get_mut(index) else { return; };
                // Integer pixelated expansions and nearest-neighbor sampling
                // often select one texel on both axes. Their four weights sum
                // to one, so composite that texel once, including its alpha.
                let (Some(horizontal), Some(vertical)) = (horizontal, vertical) else {
                    if let Some(color) = backing {
                        *dst = image_source_over((coverage << 24) | color, *dst);
                    }
                    continue;
                };
                if coverage == 255 && horizontal.first == horizontal.second && vertical.first == vertical.second {
                    let pixel = bitmap.pixels[vertical.first * bitmap.width + horizontal.first];
                    *dst = image_source_over(pixel, backing.unwrap_or(*dst));
                } else if backing.is_some() || coverage != 255 {
                    let samples = [
                        bitmap.pixels[vertical.first * bitmap.width + horizontal.first],
                        bitmap.pixels[vertical.first * bitmap.width + horizontal.second],
                        bitmap.pixels[vertical.second * bitmap.width + horizontal.first],
                        bitmap.pixels[vertical.second * bitmap.width + horizontal.second],
                    ];
                    *dst = image_mix_coverage(samples, horizontal.weight, vertical.weight, *dst, coverage, backing);
                } else if horizontal.first == horizontal.second && vertical.first == vertical.second {
                    *dst = image_source_over(bitmap.pixels[vertical.first * bitmap.width + horizontal.first], *dst);
                } else {
                    let samples = [
                        bitmap.pixels[vertical.first * bitmap.width + horizontal.first],
                        bitmap.pixels[vertical.first * bitmap.width + horizontal.second],
                        bitmap.pixels[vertical.second * bitmap.width + horizontal.first],
                        bitmap.pixels[vertical.second * bitmap.width + horizontal.second],
                    ];
                    *dst = image_mix(samples, horizontal.weight, vertical.weight, *dst);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ImagePresentation {
    pub fit: crate::css::ObjectFit,
    pub rendering: crate::css::ImageRendering,
    /// Each axis is an alignment fraction of the leftover space plus pixels.
    pub position: [(f32, f32); 2],
    pub natural: (f32, f32),
}

impl ImagePresentation {
    /// The size that a picture of these pixels has in a box.
    pub(crate) fn size(&self, (width, height): (i32, i32), bitmap: (usize, usize)) -> Option<(f64, f64)> {
        use crate::css::ObjectFit;
        let (bw, bh) = (width as f64, height as f64);
        let (sw, sh) = (bitmap.0 as f64, bitmap.1 as f64);
        let contain = (bw / sw).min(bh / sh);
        let (dw, dh) = match self.fit {
            ObjectFit::Contain => (sw * contain, sh * contain),
            ObjectFit::Cover => {
                let scale = (bw / sw).max(bh / sh);
                (sw * scale, sh * scale)
            }
            ObjectFit::None => (
                f64::from(self.natural.0),
                f64::from(self.natural.1),
            ),
            ObjectFit::ScaleDown | ObjectFit::ContainScaleDown | ObjectFit::CoverScaleDown => {
                let (nw, nh) = (
                    f64::from(self.natural.0),
                    f64::from(self.natural.1),
                );
                let scale = if self.fit == ObjectFit::CoverScaleDown {
                    (bw / sw).max(bh / sh)
                } else { contain };
                if nw <= sw * scale && nh <= sh * scale {
                    (nw, nh)
                } else {
                    (sw * scale, sh * scale)
                }
            }
            ObjectFit::Fill => (bw, bh),
        };
        (dw.is_finite() && dh.is_finite() && dw > 0.0 && dh > 0.0).then_some((dw, dh))
    }
}

impl Canvas {
    pub fn fitted_image(
        &mut self,
        rect: ClipRect,
        bitmap: &crate::image::Bitmap,
        presentation: ImagePresentation,
    ) {
        self.rounded_fitted_image(rect, bitmap, presentation, 0.0);
    }

    pub(crate) fn rounded_fitted_image(
        &mut self, rect: ClipRect, bitmap: &crate::image::Bitmap,
        presentation: ImagePresentation, radius: f32,
    ) {
        if !radius.is_finite() { return; }
        let width = rect.right.saturating_sub(rect.left);
        let height = rect.bottom.saturating_sub(rect.top);
        if width <= 0 || height <= 0 || bitmap.width == 0 || bitmap.height == 0 {
            return;
        }
        let (bw, bh) = (width as f64, height as f64);
        let Some((dw, dh)) = presentation.size((width, height), (bitmap.width, bitmap.height)) else { return };
        let dx = (bw - dw) * f64::from(presentation.position[0].0)
            + f64::from(presentation.position[0].1);
        let dy = (bh - dh) * f64::from(presentation.position[1].0)
            + f64::from(presentation.position[1].1);
        let x = (f64::from(rect.left) + dx)
            .round()
            .clamp(-1_000_000_000.0, 1_000_000_000.0) as i32;
        let y = (f64::from(rect.top) + dy)
            .round()
            .clamp(-1_000_000_000.0, 1_000_000_000.0) as i32;
        let clip = self.clip();
        self.set_clip(Some(clip.intersect(rect)));
        let width = dw.round().clamp(1.0, 1_000_000_000.0) as i32;
        let height = dh.round().clamp(1.0, 1_000_000_000.0) as i32;
        let mask = (radius > 0.0).then(|| RoundedImageClip { rect,
            radius: f64::from(radius).min(f64::from(rect.right.saturating_sub(rect.left)
                .min(rect.bottom.saturating_sub(rect.top))) * 0.5),
        });
        self.image_filtered_with_clip(x, y, width, height, bitmap, presentation.rendering, mask);
        self.set_clip(Some(clip));
    }
}

// Each row is five pixels, with the leftmost pixel in bit four. Every letterform
// here was drawn for this browser; no font file, font table, or OS font renderer
// is used. Latin accents are composed below without changing the 5x7 cell.
const MISSING_GLYPH: [u8; 7] = [
    0b11111, 0b10001, 0b10101, 0b10001, 0b10101, 0b10001, 0b11111,
];

fn glyph(character: char) -> [u8; 7] {
    match character {
        // Spaces retain one cell each in this fixed-width font. The end of a
        // line shows its soft hyphen as another character.
        ' ' | '\u{00a0}' | '\u{00ad}' | '\u{2002}' | '\u{2003}' | '\u{2009}' => [0; 7],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        '"' => [0b01010, 0b01010, 0b01010, 0, 0, 0, 0],
        '#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0],
        '$' => [
            0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100,
        ],
        '%' => [
            0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011,
        ],
        '&' => [
            0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101,
        ],
        '\'' => [0b00100, 0b00100, 0b00010, 0, 0, 0, 0],
        '(' => [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
        ')' => [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
        '*' => [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0],
        '+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        ',' => [0, 0, 0, 0, 0b00110, 0b00100, 0b01000],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '.' => [0, 0, 0, 0, 0, 0b00110, 0b00110],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110,
        ],
        '6' => [
            0b00111, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b11100,
        ],
        ':' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0],
        ';' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0b01000],
        '<' => [
            0b00001, 0b00010, 0b00100, 0b01000, 0b00100, 0b00010, 0b00001,
        ],
        '=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        '>' => [
            0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000,
        ],
        '?' => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0, 0b00100],
        '@' => [
            0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110,
        ],
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111,
        ],
        'D' => [
            0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '[' => [
            0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110,
        ],
        '\\' => [
            0b10000, 0b01000, 0b01000, 0b00100, 0b00010, 0b00010, 0b00001,
        ],
        ']' => [
            0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110,
        ],
        '^' => [0b00100, 0b01010, 0b10001, 0, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0b11111],
        '`' => [0b01000, 0b00100, 0, 0, 0, 0, 0],
        'a' => [0, 0, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111],
        'b' => [
            0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b11110,
        ],
        'c' => [0, 0, 0b01111, 0b10000, 0b10000, 0b10000, 0b01111],
        'd' => [
            0b00001, 0b00001, 0b01101, 0b10011, 0b10001, 0b10001, 0b01111,
        ],
        'e' => [0, 0, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110],
        'f' => [
            0b00110, 0b01001, 0b01000, 0b11110, 0b01000, 0b01000, 0b01000,
        ],
        'g' => [0, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
        'h' => [
            0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001,
        ],
        'i' => [0b00100, 0, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
        'j' => [0b00010, 0, 0b00110, 0b00010, 0b00010, 0b10010, 0b01100],
        'k' => [
            0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010,
        ],
        'l' => [
            0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'm' => [0, 0, 0b11010, 0b10101, 0b10101, 0b10101, 0b10101],
        'n' => [0, 0, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001],
        'o' => [0, 0, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
        'p' => [0, 0, 0b11110, 0b10001, 0b11110, 0b10000, 0b10000],
        'q' => [0, 0, 0b01111, 0b10001, 0b01111, 0b00001, 0b00001],
        'r' => [0, 0, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000],
        's' => [0, 0, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110],
        't' => [
            0b01000, 0b01000, 0b11110, 0b01000, 0b01000, 0b01001, 0b00110,
        ],
        'u' => [0, 0, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101],
        'v' => [0, 0, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'w' => [0, 0, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010],
        'x' => [0, 0, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001],
        'y' => [0, 0, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
        'z' => [0, 0, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111],
        '{' => [
            0b00011, 0b00100, 0b00100, 0b01000, 0b00100, 0b00100, 0b00011,
        ],
        '|' => [
            0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        '}' => [
            0b11000, 0b00100, 0b00100, 0b00010, 0b00100, 0b00100, 0b11000,
        ],
        '~' => [0, 0, 0b01001, 0b10110, 0, 0, 0],
        '¡' => [0b00100, 0, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        '¢' => [
            0b00100, 0b01111, 0b10100, 0b10100, 0b10100, 0b01111, 0b00100,
        ],
        '£' => [
            0b00110, 0b01001, 0b01000, 0b11100, 0b01000, 0b01000, 0b11111,
        ],
        '¤' => [0, 0b10001, 0b01110, 0b01010, 0b01110, 0b10001, 0],
        '¥' => [
            0b10001, 0b01010, 0b00100, 0b11111, 0b00100, 0b11111, 0b00100,
        ],
        '¦' => [0b00100, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0b00100],
        '§' => [
            0b01110, 0b10000, 0b01110, 0b10001, 0b01110, 0b00001, 0b01110,
        ],
        '¨' => [0b01010, 0, 0, 0, 0, 0, 0],
        '©' => [
            0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10001, 0b01110,
        ],
        'ª' => [0b01110, 0b00010, 0b01110, 0b01010, 0b01110, 0, 0b01110],
        '«' => [0, 0b00101, 0b01010, 0b10100, 0b01010, 0b00101, 0],
        '¬' => [0, 0, 0b11111, 0b00001, 0b00001, 0, 0],
        '®' => [
            0b01110, 0b10001, 0b11101, 0b11011, 0b11011, 0b10001, 0b01110,
        ],
        '¯' => [0b11111, 0, 0, 0, 0, 0, 0],
        '°' => [0b00110, 0b01001, 0b01001, 0b00110, 0, 0, 0],
        '±' => [0, 0b00100, 0b11111, 0b00100, 0, 0b11111, 0],
        '²' => [0b01100, 0b00010, 0b00100, 0b01110, 0, 0, 0],
        '³' => [0b01100, 0b00010, 0b00100, 0b00010, 0b01100, 0, 0],
        '´' => [0b00010, 0b00100, 0, 0, 0, 0, 0],
        'µ' => [0, 0, 0b10001, 0b10001, 0b10011, 0b11101, 0b10000],
        '¶' => [
            0b01111, 0b10101, 0b10101, 0b01101, 0b00101, 0b00101, 0b00101,
        ],
        '·' => [0, 0, 0, 0b00100, 0, 0, 0],
        '¸' => [0, 0, 0, 0, 0, 0b00100, 0b01000],
        '¹' => [0b00100, 0b01100, 0b00100, 0b01110, 0, 0, 0],
        'º' => [0b01110, 0b10001, 0b10001, 0b01110, 0, 0b11111, 0],
        '»' => [0, 0b10100, 0b01010, 0b00101, 0b01010, 0b10100, 0],
        '¼' => [
            0b01000, 0b11001, 0b01010, 0b00100, 0b01010, 0b10111, 0b00010,
        ],
        '½' => [
            0b01000, 0b11001, 0b01010, 0b00100, 0b01011, 0b10010, 0b00111,
        ],
        '¾' => [
            0b11000, 0b01001, 0b11010, 0b00100, 0b01010, 0b10111, 0b00010,
        ],
        '¿' => [0b00100, 0, 0b00100, 0b01000, 0b10000, 0b10001, 0b01110],
        'Æ' => [
            0b01111, 0b10100, 0b10100, 0b11110, 0b10100, 0b10100, 0b10111,
        ],
        'æ' => [0, 0, 0b11010, 0b00101, 0b11111, 0b10100, 0b11111],
        'Ç' => [
            0b01111, 0b10000, 0b10000, 0b10000, 0b01111, 0b00100, 0b01000,
        ],
        'ç' => [0, 0b01111, 0b10000, 0b10000, 0b01111, 0b00100, 0b01000],
        'Ð' => [
            0b01100, 0b01010, 0b01001, 0b11101, 0b01001, 0b01010, 0b01100,
        ],
        'ð' => [
            0b01010, 0b00100, 0b01010, 0b00001, 0b01111, 0b10001, 0b01110,
        ],
        '×' => [0, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0],
        'Ø' => [
            0b01111, 0b10011, 0b10101, 0b10101, 0b10101, 0b11001, 0b11110,
        ],
        'ø' => [0, 0, 0b01111, 0b10011, 0b10101, 0b11001, 0b11110],
        'Þ' => [
            0b10000, 0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000,
        ],
        'þ' => [
            0b10000, 0b10000, 0b11110, 0b10001, 0b11110, 0b10000, 0b10000,
        ],
        'ß' => [
            0b01100, 0b10010, 0b10010, 0b10100, 0b10010, 0b10010, 0b10100,
        ],
        '÷' => [0, 0b00100, 0, 0b11111, 0, 0b00100, 0],
        '€' => [
            0b00111, 0b01000, 0b11110, 0b01000, 0b11110, 0b01000, 0b00111,
        ],
        '‚' => [0, 0, 0, 0, 0b00100, 0b00100, 0b01000],
        'ƒ' => [
            0b00110, 0b01001, 0b01000, 0b11110, 0b01000, 0b01000, 0b10000,
        ],
        '„' => [0, 0, 0, 0, 0b01010, 0b01010, 0b10100],
        '…' => [0, 0, 0, 0, 0, 0b10101, 0b10101],
        '†' => [
            0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        '‡' => [
            0b00100, 0b11111, 0b00100, 0b00100, 0b00100, 0b11111, 0b00100,
        ],
        'ˆ' => [0b00100, 0b01010, 0, 0, 0, 0, 0],
        '‰' => [
            0b11001, 0b11010, 0b00100, 0b01000, 0b10110, 0b10101, 0b00110,
        ],
        '‹' => [0, 0b00010, 0b00100, 0b01000, 0b00100, 0b00010, 0],
        '›' => [0, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0],
        'Œ' => [
            0b01111, 0b10100, 0b10100, 0b10110, 0b10100, 0b10100, 0b01111,
        ],
        'œ' => [0, 0, 0b01010, 0b10101, 0b10111, 0b10100, 0b01011],
        '‘' => [0b00010, 0b00100, 0b00100, 0, 0, 0, 0],
        '’' => [0b00100, 0b00100, 0b01000, 0, 0, 0, 0],
        '“' => [0b00101, 0b01010, 0b01010, 0, 0, 0, 0],
        '”' => [0b01010, 0b01010, 0b10100, 0, 0, 0, 0],
        '•' => [0, 0, 0b00100, 0b01110, 0b00100, 0, 0],
        '◦' => [0, 0, 0b00100, 0b01010, 0b00100, 0, 0],
        '▪' => [0, 0, 0b01110, 0b01110, 0b01110, 0, 0],
        '–' => [0, 0, 0, 0b01111, 0, 0, 0],
        '—' | '−' => [0, 0, 0, 0b11111, 0, 0, 0],
        '˜' => [0b01001, 0b10110, 0, 0, 0, 0, 0],
        '™' => [0b11101, 0b01011, 0b01001, 0b01001, 0, 0, 0],
        '≠' => [
            0b00001, 0b00010, 0b11111, 0b00100, 0b11111, 0b01000, 0b10000,
        ],
        '≤' => [0b00010, 0b00100, 0b01000, 0b00100, 0b00010, 0, 0b11111],
        '≥' => [0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0, 0b11111],
        '∉' => [
            0b00001, 0b01110, 0b10010, 0b11111, 0b10100, 0b01110, 0b10000,
        ],
        '←' => [0, 0b00100, 0b01000, 0b11111, 0b01000, 0b00100, 0],
        '→' => [0, 0b00100, 0b00010, 0b11111, 0b00010, 0b00100, 0],
        '↑' => [0b00100, 0b01110, 0b10101, 0b00100, 0b00100, 0b00100, 0],
        '↓' => [0, 0b00100, 0b00100, 0b00100, 0b10101, 0b01110, 0b00100],
        '↔' => [0, 0, 0b01010, 0b11111, 0b01010, 0, 0],
        _ => accented_glyph(character).unwrap_or(MISSING_GLYPH),
    }
}

enum Accent {
    Grave,
    Acute,
    Circumflex,
    Tilde,
    Diaeresis,
    Ring,
    Caron,
}

fn accented_glyph(character: char) -> Option<[u8; 7]> {
    use Accent::*;
    let (base, accent) = match character {
        'À' => ('A', Grave),
        'Á' => ('A', Acute),
        'Â' => ('A', Circumflex),
        'Ã' => ('A', Tilde),
        'Ä' => ('A', Diaeresis),
        'Å' => ('A', Ring),
        'È' => ('E', Grave),
        'É' => ('E', Acute),
        'Ê' => ('E', Circumflex),
        'Ë' => ('E', Diaeresis),
        'Ì' => ('I', Grave),
        'Í' => ('I', Acute),
        'Î' => ('I', Circumflex),
        'Ï' => ('I', Diaeresis),
        'Ñ' => ('N', Tilde),
        'Ò' => ('O', Grave),
        'Ó' => ('O', Acute),
        'Ô' => ('O', Circumflex),
        'Õ' => ('O', Tilde),
        'Ö' => ('O', Diaeresis),
        'Ù' => ('U', Grave),
        'Ú' => ('U', Acute),
        'Û' => ('U', Circumflex),
        'Ü' => ('U', Diaeresis),
        'Ý' => ('Y', Acute),
        'Ÿ' => ('Y', Diaeresis),
        'Š' => ('S', Caron),
        'Ž' => ('Z', Caron),
        'à' => ('a', Grave),
        'á' => ('a', Acute),
        'â' => ('a', Circumflex),
        'ã' => ('a', Tilde),
        'ä' => ('a', Diaeresis),
        'å' => ('a', Ring),
        'è' => ('e', Grave),
        'é' => ('e', Acute),
        'ê' => ('e', Circumflex),
        'ë' => ('e', Diaeresis),
        'ì' => ('i', Grave),
        'í' => ('i', Acute),
        'î' => ('i', Circumflex),
        'ï' => ('i', Diaeresis),
        'ñ' => ('n', Tilde),
        'ò' => ('o', Grave),
        'ó' => ('o', Acute),
        'ô' => ('o', Circumflex),
        'õ' => ('o', Tilde),
        'ö' => ('o', Diaeresis),
        'ù' => ('u', Grave),
        'ú' => ('u', Acute),
        'û' => ('u', Circumflex),
        'ü' => ('u', Diaeresis),
        'ý' => ('y', Acute),
        'ÿ' => ('y', Diaeresis),
        'š' => ('s', Caron),
        'ž' => ('z', Caron),
        _ => return None,
    };
    // Lowercase x-height already leaves two top rows. Capitals use intentionally
    // compact five-row outlines so their accent also stays inside this cell.
    let compact = match base {
        'A' => Some([0b01110, 0b10001, 0b11111, 0b10001, 0b10001]),
        'E' => Some([0b11111, 0b10000, 0b11110, 0b10000, 0b11111]),
        'I' => Some([0b01110, 0b00100, 0b00100, 0b00100, 0b01110]),
        'N' => Some([0b10001, 0b11001, 0b10101, 0b10011, 0b10001]),
        'O' => Some([0b01110, 0b10001, 0b10001, 0b10001, 0b01110]),
        'U' => Some([0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
        'Y' => Some([0b10001, 0b01010, 0b00100, 0b00100, 0b00100]),
        'S' => Some([0b01111, 0b10000, 0b01110, 0b00001, 0b11110]),
        'Z' => Some([0b11111, 0b00010, 0b00100, 0b01000, 0b11111]),
        _ => None,
    };
    let mut rows = glyph(base);
    if let Some(compact) = compact {
        rows[2..].copy_from_slice(&compact);
    }
    let mark = match accent {
        Grave => [0b01000, 0b00100],
        Acute => [0b00010, 0b00100],
        Circumflex => [0b00100, 0b01010],
        Tilde => [0b01001, 0b10110],
        Diaeresis => [0b01010, 0],
        Ring => [0b01110, 0b01010],
        Caron => [0b01010, 0b00100],
    };
    rows[..2].copy_from_slice(&mark);
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::{glyph, Canvas, ClipRect, Quarters, GLYPH_ADVANCE, GLYPH_HEIGHT, GLYPH_WIDTH, MISSING_GLYPH};

    #[test]
    fn turned_drawings_are_the_same_picture_turned() {
        let draw = |canvas: &mut Canvas| {
            canvas.fill_rect(3, 5, 4, 2, 0x112233);
            canvas.fill_rect_alpha(4, 6, 5, 2, 0xff0000, 100);
            canvas.styled_text(2, 5, "aF", 1, 0x00ff00, true);
            canvas.blend_pixel(16, 10, 0x0000ff, 200);
            assert_eq!(canvas.clip(), ClipRect { left: 3, top: 5, right: 15, bottom: 11 });
        };
        // The drawing has its corner at 2, 5 and is 16 wide and 7 high.
        let (width, height) = (16, 7);
        let mut upright = Canvas::new(40, 40);
        upright.set_clip(Some(ClipRect { left: 3, top: 5, right: 15, bottom: 11 }));
        draw(&mut upright);
        for count in 0..4u8 {
            let size = if count % 2 == 1 { (height, width) } else { (width, height) };
            let quarters = Quarters::new(ClipRect::new(2, 5, size.0, size.1), count);
            let clip = ClipRect { left: 3, top: 5, right: 15, bottom: 11 };
            assert_eq!(quarters.back(quarters.out(clip)), clip);
            let mut canvas = Canvas::new(40, 40);
            canvas.set_clip(Some(quarters.out(clip)));
            canvas.turned(quarters, draw);
            for y in 0..height { for x in 0..width {
                let (across, down) = match count { 0 => (x, y), 1 => (height - 1 - y, x), 2 => (width - 1 - x, height - 1 - y), _ => (y, width - 1 - x) };
                assert_eq!(canvas.pixels[((5 + down) * 40 + 2 + across) as usize], upright.pixels[((5 + y) * 40 + 2 + x) as usize], "{count}: {x} {y}");
            } }
            assert_eq!(canvas.pixels.iter().filter(|pixel| **pixel != 0).count(), upright.pixels.iter().filter(|pixel| **pixel != 0).count());
            assert_eq!(canvas.clip(), quarters.out(clip));
        }
    }

    #[test]
    fn uniform_bitmap_preserves_wide_clip_rect_geometry() {
        use super::{BackgroundPresentation,ClipRect};
        use crate::css::{BackgroundSize,ImageRendering};
        use crate::image::Bitmap;
        let single=Bitmap{width:1,height:1,pixels:vec![0xff228844]};
        let uniform=Bitmap{width:2,height:2,pixels:vec![0xff228844;4]};
        let presentation=BackgroundPresentation{size:BackgroundSize::Auto,repeat:[true;2],
            position:[(0.0,0.0);2],scale:1.0,rendering:ImageRendering::Auto};
        let origin=ClipRect::new(0,0,40,30);
        for rect in [ClipRect{left:i32::MIN,top:0,right:30,bottom:20},
            ClipRect{left:0,top:i32::MIN,right:30,bottom:20},
            ClipRect{left:i32::MIN,top:i32::MIN,right:30,bottom:20}]
        {
            for radius in [3.0,8.0,1_000_000_000.0] {for backing in [None,Some(0x3366cc)] {
                for clip in [None,Some(ClipRect::new(5,4,15,13))] {
                    let mut image=Canvas::new(40,30);image.pixels.fill(0xbbaadd);image.set_clip(clip);
                    let mut expected=Canvas::new(40,30);expected.pixels.fill(0xbbaadd);expected.set_clip(clip);
                    if let Some(color)=backing {
                        image.colored_background_image(rect,origin,Some(&single),presentation.clone(),radius,color);
                        expected.colored_background_image(rect,origin,Some(&uniform),presentation.clone(),radius,color);
                    } else {
                        image.rounded_background_image(rect,origin,&single,presentation.clone(),radius);
                        expected.rounded_background_image(rect,origin,&uniform,presentation.clone(),radius);
                    }
                    assert_eq!(image.pixels,expected.pixels,"{rect:?}/{radius}/{backing:?}/{clip:?}");
                    if radius==3.0 {assert!(expected.pixels.contains(&0x228844),"nonempty positive control");}
                }
            }}
        }
    }

    #[test]
    fn native_size_images_preserve_clipping_and_every_alpha_value() {
        use super::ClipRect;
        use crate::css::ImageRendering;
        let bitmap = crate::image::Bitmap {
            width: 16,
            height: 16,
            pixels: (0..256).map(|alpha| (alpha << 24) | 0x23ac79).collect(),
        };
        for rendering in [ImageRendering::Auto, ImageRendering::Smooth,
            ImageRendering::HighQuality, ImageRendering::CrispEdges, ImageRendering::Pixelated] {
            for (x, y, clip) in [
                (2, 3, None),
                (-5, -7, None),
                (2, 3, Some(ClipRect::new(4, 5, 11, 9))),
                (30, 30, None),
                (i32::MIN, i32::MAX, None),
            ] {
                let mut canvas = Canvas::new(21, 22);
                canvas.pixels.fill(0x971ad3);
                canvas.set_clip(clip);
                canvas.image_filtered(x, y, 16, 16, &bitmap, rendering);
                for py in 0..22 {
                    for px in 0..21 {
                        let sx = px as i64 - i64::from(x);
                        let sy = py as i64 - i64::from(y);
                        let mut expected = 0x971ad3;
                        if (0..16).contains(&sx) && (0..16).contains(&sy)
                            && clip.is_none_or(|c| c.contains(px as i32, py as i32)) {
                            let alpha = (sy * 16 + sx) as u32;
                            expected = 0;
                            for shift in [0, 8, 16] {
                                let src = (0x23ac79 >> shift) & 255;
                                let dst = (0x971ad3 >> shift) & 255;
                                expected |= ((src * alpha + dst * (255 - alpha) + 127) / 255) << shift;
                            }
                        }
                        assert_eq!(canvas.pixels[py * 21 + px], expected,
                            "{rendering:?} at {x},{y} destination {px},{py}");
                    }
                }
            }
        }
    }

    #[test]
    fn object_fit_positions_and_clips_original_pixels_without_touching_neighbors() {
        use super::{ClipRect, ImagePresentation};
        use crate::css::ObjectFit;
        let bitmap = crate::image::Bitmap {
            width: 4,
            height: 2,
            pixels: vec![
                0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffffff, 0xff000000, 0xffffff00, 0xffff00ff,
                0xff00ffff,
            ],
        };
        let render = |fit, position, natural| {
            let mut canvas = Canvas::new(8, 8);
            canvas.fill_rect(0, 0, 8, 8, 0x123456);
            let clip = ClipRect::new(1, 1, 6, 6);
            canvas.set_clip(Some(clip));
            canvas.fitted_image(
                ClipRect::new(2, 2, 4, 4),
                &bitmap,
                ImagePresentation {
                    fit,
                    rendering: crate::css::ImageRendering::CrispEdges,
                    position,
                    natural,
                },
            );
            assert_eq!(canvas.clip(), clip);
            for y in 0..8 {
                for x in 0..8 {
                    if !(2..6).contains(&x) || !(2..6).contains(&y) {
                        assert_eq!(canvas.pixels[y * 8 + x], 0x123456);
                    }
                }
            }
            canvas
        };
        let center = [(0.5, 0.0); 2];
        let contain = render(ObjectFit::Contain, center, (4.0, 2.0));
        assert_eq!(&contain.pixels[2 * 8 + 2..2 * 8 + 6], &[0x123456; 4]);
        assert_eq!(
            &contain.pixels[3 * 8 + 2..3 * 8 + 6],
            &[0xff0000, 0x00ff00, 0x0000ff, 0xffffff]
        );
        assert_eq!(
            &contain.pixels[4 * 8 + 2..4 * 8 + 6],
            &[0, 0xffff00, 0xff00ff, 0x00ffff]
        );
        let bottom = render(ObjectFit::Contain, [(0.5, 0.0), (1.0, 0.0)], (4.0, 2.0));
        assert_eq!(
            &bottom.pixels[4 * 8 + 2..4 * 8 + 6],
            &[0xff0000, 0x00ff00, 0x0000ff, 0xffffff]
        );
        let cover = render(ObjectFit::Cover, center, (4.0, 2.0));
        assert_eq!(
            &cover.pixels[2 * 8 + 2..2 * 8 + 6],
            &[0x00ff00, 0x00ff00, 0x0000ff, 0x0000ff]
        );
        let left = render(ObjectFit::Cover, [(0.0, 0.0), (0.5, 0.0)], (4.0, 2.0));
        assert_eq!(
            &left.pixels[2 * 8 + 2..2 * 8 + 6],
            &[0xff0000, 0xff0000, 0x00ff00, 0x00ff00]
        );
        assert_eq!(
            render(ObjectFit::None, center, (4.0, 2.0)).pixels,
            contain.pixels
        );
        let small = render(ObjectFit::ScaleDown, center, (2.0, 1.0));
        assert_eq!(
            &small.pixels[4 * 8 + 2..4 * 8 + 6],
            &[0x123456, 0xffff00, 0x00ffff, 0x123456]
        );
        assert_eq!(
            render(ObjectFit::ScaleDown, center, (8.0, 4.0)).pixels,
            contain.pixels
        );
        // Natural density can make the original raster larger or smaller than
        // either fit constraint. Preserve asymmetric crop pixels and clipping.
        for natural in [(2.0, 1.0), (4.0, 2.0), (8.0, 4.0), (16.0, 8.0)] {
            for position in [center, [(0.0, 0.0), (1.0, -1.0)]] {
                assert_eq!(render(ObjectFit::ContainScaleDown, position, natural).pixels,
                    render(ObjectFit::ScaleDown, position, natural).pixels);
                let expected = if natural.0 <= 8.0 { ObjectFit::None } else { ObjectFit::Cover };
                assert_eq!(render(ObjectFit::CoverScaleDown, position, natural).pixels,
                    render(expected, position, natural).pixels);
            }
        }
        let offset = render(ObjectFit::None, [(1.0, -1.0), (0.0, 0.0)], (4.0, 2.0));
        assert_eq!(
            &offset.pixels[2 * 8 + 2..2 * 8 + 6],
            &[0x00ff00, 0x0000ff, 0xffffff, 0x123456]
        );
        assert!(render(ObjectFit::None, center, (0.0, 0.0))
            .pixels
            .iter()
            .all(|p| *p == 0x123456));
        let fill = render(ObjectFit::Fill, [(0.0, 1.0), (0.0, 1.0)], (4.0, 2.0));
        assert_eq!(&fill.pixels[2 * 8 + 2..2 * 8 + 6], &[0x123456; 4]);
        assert_eq!(
            &fill.pixels[3 * 8 + 2..3 * 8 + 6],
            &[0x123456, 0xff0000, 0x00ff00, 0x0000ff]
        );
    }

    #[test]
    fn clipping_applies_to_rectangles_text_and_scaled_images_and_resets() {
        let mut canvas = Canvas::new(30, 24);
        let clip = super::ClipRect::new(7, 5, 9, 10);
        canvas.set_clip(Some(clip));
        canvas.fill_rect(-2, -3, 40, 40, 0x010203);
        canvas.text(0, 0, "XXXXX", 3, 0xff0000);
        let bitmap = crate::image::Bitmap {
            width: 2,
            height: 1,
            pixels: vec![0xff00ff00, 0xff0000ff],
        };
        canvas.image_filtered(
            0,
            0,
            20,
            20,
            &bitmap,
            crate::css::ImageRendering::CrispEdges,
        );
        for y in 0..24 {
            for x in 0..30 {
                assert_eq!(
                    canvas.pixels[y * 30 + x],
                    if clip.contains(x as i32, y as i32) {
                        if x < 10 {
                            0x00ff00
                        } else {
                            0x0000ff
                        }
                    } else {
                        0
                    }
                );
            }
        }
        canvas.set_clip(Some(super::ClipRect::new(
            i32::MAX,
            i32::MIN,
            i32::MAX,
            i32::MAX,
        )));
        let before = canvas.pixels.clone();
        canvas.image(0, 0, 20, 20, &bitmap);
        canvas.fill_rect(0, 0, 30, 24, 0xffffff);
        assert_eq!(canvas.pixels, before);
        canvas.set_clip(None);
        canvas.fill_rect(0, 0, 1, 1, 0xffffff);
        assert_eq!(canvas.pixels[0], 0xffffff);
    }

    #[test]
    fn latin1_and_windows1252_printable_characters_have_original_glyphs() {
        for codepoint in 0x00a0..=0x00ff {
            let character = char::from_u32(codepoint).unwrap();
            assert_ne!(glyph(character), MISSING_GLYPH, "U+{codepoint:04X}");
            assert!(glyph(character).iter().all(|row| *row < (1 << GLYPH_WIDTH)));
        }
        for character in "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ".chars()
        {
            assert_ne!(glyph(character), MISSING_GLYPH, "{character}");
            assert!(glyph(character).iter().any(|row| *row != 0));
        }
        assert_eq!(glyph('\u{00a0}'), [0; 7]);
        assert_eq!(glyph('雪'), MISSING_GLYPH);
    }

    #[test]
    fn accents_preserve_lowercase_shapes_and_the_existing_cell_metrics() {
        assert_eq!((GLYPH_WIDTH, GLYPH_ADVANCE, GLYPH_HEIGHT), (5, 6, 7));
        for (accented, base) in [
            ('á', 'a'),
            ('é', 'e'),
            ('í', 'i'),
            ('ó', 'o'),
            ('ú', 'u'),
            ('ñ', 'n'),
            ('ü', 'u'),
        ] {
            assert_eq!(&glyph(accented)[2..], &glyph(base)[2..]);
            assert_ne!(glyph(accented), glyph(base));
        }
        assert_ne!(glyph('á'), glyph('à'));
        assert_ne!(glyph('å'), glyph('â'));
        let mut canvas = Canvas::new(18, 7);
        canvas.text(0, 0, "á\u{00a0}ú", 1, 0xffffff);
        assert!(canvas
            .pixels
            .chunks(18)
            .all(|row| row[5..12].iter().all(|pixel| *pixel == 0)));
        assert!(canvas
            .pixels
            .chunks(18)
            .any(|row| row[12..17].iter().any(|pixel| *pixel != 0)));
    }

    #[test]
    fn rectangles_clip_without_wrapping_coordinates() {
        let mut canvas = Canvas::new(4, 3);
        canvas.fill_rect(-2, -1, 4, 3, 0xff11_2233);
        assert_eq!(
            canvas.pixels,
            [0x112233, 0x112233, 0, 0, 0x112233, 0x112233, 0, 0, 0, 0, 0, 0]
        );
        canvas.fill_rect(i32::MAX, 0, i32::MAX, 10, 0xffffff);
        canvas.fill_rect(0, i32::MIN, 10, i32::MAX, 0xffffff);
        canvas.fill_rect(0, 0, -1, 10, 0xffffff);
        assert_eq!(canvas.pixels[0], 0x112233);
        assert_eq!(canvas.pixels[11], 0);
    }

    #[test]
    fn missing_characters_are_visible_and_newlines_move_down() {
        let mut canvas = Canvas::new(12, 16);
        canvas.text(0, 0, "\u{2603}\nA", 1, 0xabcdef);
        assert!(canvas.pixels[..7 * 12].iter().any(|pixel| *pixel != 0));
        assert!(canvas.pixels[7 * 12..9 * 12]
            .iter()
            .all(|pixel| *pixel == 0));
        assert!(canvas.pixels[9 * 12..].iter().any(|pixel| *pixel != 0));
    }

    #[test]
    fn rgba_rectangles_use_actual_backdrop_and_obey_clip_and_extreme_coordinates() {
        let mut canvas=Canvas::new(6,4);
        canvas.fill_rect(0,0,6,4,0x64c832);
        canvas.set_clip(Some(super::ClipRect::new(1,1,3,2)));
        canvas.fill_rect_alpha(-2,-2,6,5,0,51);
        for y in 0..4 {for x in 0..6 {
            assert_eq!(canvas.pixels[y*6+x],if (1..4).contains(&x)&&(1..3).contains(&y) {0x50a028}else{0x64c832});
        }}
        let before=canvas.pixels.clone();
        canvas.fill_rect_alpha(0,0,6,4,0xffffff,0);
        canvas.fill_rect_alpha(i32::MAX,0,i32::MAX,4,0xffffff,128);
        canvas.fill_rect_alpha(0,i32::MIN,6,i32::MAX,0xffffff,128);
        canvas.fill_rect_alpha(0,0,-1,4,0xffffff,128);
        assert_eq!(canvas.pixels,before);
        canvas.fill_rect_alpha(2,2,1,1,0xaabbcc,255);
        assert_eq!(canvas.pixels[2*6+2],0xaabbcc);
        let mut empty=Canvas::new(0,2);empty.fill_rect_alpha(0,0,5,5,0xffffff,128);
        assert!(empty.pixels.is_empty());
    }

    #[test]
    fn rgba_border_corners_blend_once_when_sides_overlap_the_whole_box() {
        let mut canvas=Canvas::new(4,4);canvas.fill_rect(0,0,4,4,0x64c832);
        for (x,y,width,height) in super::border_segments(0,0,4,4,[3;4],[51;4]) {
            canvas.fill_rect_alpha(x,y,width,height,0,51);
        }
        assert_eq!(canvas.pixels,[0x50a028;16]);
    }

    #[test]
    fn empty_surfaces_and_extreme_text_coordinates_are_safe() {
        let mut empty = Canvas::new(0, 20);
        empty.fill_rect(0, 0, 10, 10, 0xffffff);
        empty.text(0, 0, "Example", 1, 0xffffff);
        assert!(empty.pixels.is_empty());
        assert!(Canvas::new(usize::MAX, 2).pixels.is_empty());

        let mut canvas = Canvas::new(2, 2);
        canvas.text(i32::MAX, i32::MIN, "Example\nText", i32::MAX, 0xffffff);
        canvas.text(0, 0, "Example", 0, 0xffffff);
        assert_eq!(canvas.pixels, [0; 4]);
    }
}

#[cfg(test)]
#[test]
fn predefined_marker_original_bitmap_symbols_have_distinct_filled_and_hollow_ink() {
    let disc=glyph('\u{2022}');let circle=glyph('\u{25e6}');let square=glyph('\u{25aa}');
    for rows in [disc,circle,square] {assert_ne!(rows,MISSING_GLYPH);assert!(rows.iter().all(|r|*r<(1<<GLYPH_WIDTH)));}
    assert_ne!(disc,circle);assert_ne!(disc,square);assert_ne!(circle,square);
    assert_eq!(circle[3]&0b00100,0,"Hollow center");assert_ne!(disc[3]&0b00100,0);assert_ne!(square[3]&0b00100,0);
    assert_eq!(square[2],square[3]);assert_eq!(square[3],square[4]);assert!(circle[2]!=circle[3]);
}
