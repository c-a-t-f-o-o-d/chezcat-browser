//! Clipped circular color backgrounds. Pixel coverage is composited once;
//! rectangles at radius zero use the unchanged square painting fast path.
use super::*;

#[derive(Clone, Copy, Debug)]
pub struct UniformBorder {
    pub width: i32,
    pub color: u32,
    pub alpha: u8,
}

pub(super) fn rounded_coverage(px: f64, py: f64, width: f64, height: f64, radius: f64) -> u32 {
    if px < 0.0 || py < 0.0 || px >= width || py >= height {
        return 0;
    }
    // The corner distance alone is not a coverage function for square or
    // central interiors. In particular, a zero inner radius must stay square.
    if radius == 0.0 || (px >= radius && px <= width - radius)
        || (py >= radius && py <= height - radius)
    {
        return 255;
    }
    let dx = (radius - px).max(px - (width - radius)).max(0.0);
    let dy = (radius - py).max(py - (height - radius)).max(0.0);
    ((radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0) * 255.0).round() as u32
}

impl Canvas {
    /// Background color clipped to an actual inner box. Circular inner edges
    /// require uniform insets; layout retains its prior fallback otherwise.
    /// The border and clipped color are disjoint materials resolved against
    /// the original destination once, including partially covered boundaries.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fill_color_box(
        &mut self, x: i32, y: i32, width: i32, height: i32, radius: f32,
        background: u32, alpha: u8, insets: [i32; 4], border: Option<UniformBorder>,
    ) {
        // The existing opaque material fast path remains exact. An absent
        // background with a stroke uses the disjoint coverage compositor below.
        if insets == [0; 4] && (alpha != 0 || border.is_none()) {
            if let Some(border) = border {
                self.fill_rounded_border_rect(x, y, width, height, radius, background, border);
            } else {
                self.fill_rounded_rect_alpha(x, y, width, height, radius, background, alpha);
            }
            return;
        }
        if width <= 0 || height <= 0 || !radius.is_finite() { return; }
        let insets = insets.map(|n| n.max(0));
        let inner_width = width.saturating_sub(insets[1]).saturating_sub(insets[3]);
        let inner_height = height.saturating_sub(insets[0]).saturating_sub(insets[2]);
        let radius = f64::from(radius.max(0.0)).min(f64::from(width.min(height)) * 0.5);
        let color_radius = (radius - f64::from(insets[0])).max(0.0);
        let stroke = border.filter(|border| border.width > 0 && border.alpha > 0);
        if stroke.is_none() {
            self.fill_rounded_rect_alpha(x.saturating_add(insets[3]), y.saturating_add(insets[0]),
                inner_width, inner_height, color_radius as f32, background, alpha);
            return;
        }
        let border = stroke.unwrap();
        let edge = f64::from(border.width);
        let border_inner_width = f64::from(width) - 2.0 * edge;
        let border_inner_height = f64::from(height) - 2.0 * edge;
        let border_inner_radius = (radius - edge).max(0.0);
        let bounds = ClipRect::new(x, y, width, height).intersect(self.clip);
        for row in bounds.top..bounds.bottom {
            let py = (i64::from(row) - i64::from(y)) as f64 + 0.5;
            let mut inner_left = bounds.left;
            let mut inner_right = bounds.left;
            if alpha == 0 && border_inner_width > 0.0 && border_inner_height > 0.0
                && py >= edge && py < f64::from(height) - edge {
                // The same central bars as the opaque material have full
                // inner and outer coverage. A transparent backing and zero
                // stroke coverage leave these destination pixels untouched.
                let pad = if py - edge >= border_inner_radius
                    && py - edge <= border_inner_height - border_inner_radius {
                    0.0
                } else { border_inner_radius };
                inner_left = (f64::from(x) + edge + pad - 0.5).ceil()
                    .clamp(f64::from(bounds.left), f64::from(bounds.right)) as i32;
                inner_right = (f64::from(x) + f64::from(width) - edge - pad - 0.5).ceil()
                    .clamp(f64::from(inner_left), f64::from(bounds.right)) as i32;
            }
            for col in (bounds.left..inner_left).chain(inner_right..bounds.right) {
                let px = (i64::from(col) - i64::from(x)) as f64 + 0.5;
                let outer = rounded_coverage(px, py, f64::from(width), f64::from(height), radius);
                if outer == 0 { continue; }
                let inner = if border_inner_width <= 0.0 || border_inner_height <= 0.0 { 0 } else {
                    rounded_coverage(px - edge, py - edge, border_inner_width, border_inner_height,
                        border_inner_radius).min(outer)
                };
                let color = if alpha == 0 || inner_width <= 0 || inner_height <= 0 { 0 } else {
                    rounded_coverage(px - f64::from(insets[3]), py - f64::from(insets[0]),
                        f64::from(inner_width), f64::from(inner_height), color_radius).min(inner)
                };
                let stroke_weight = (outer - inner) * u32::from(border.alpha);
                let color_weight = color * u32::from(alpha);
                if stroke_weight == 0 && color_weight == 0 { continue; }
                let destination_weight = 65_025 - stroke_weight - color_weight;
                let pixel = &mut self.pixels[row as usize * self.width + col as usize];
                let channel = |shift: u32| {
                    ((((*pixel >> shift) & 255) * destination_weight
                        + ((background >> shift) & 255) * color_weight
                        + ((border.color >> shift) & 255) * stroke_weight + 32_512) / 65_025) << shift
                };
                *pixel = channel(16) | channel(8) | channel(0);
            }
        }
    }

    /// An opaque CSS color background continues underneath this uniform solid
    /// border. Resolve both materials against the original destination once,
    /// rather than source-over a partially covered stroke onto an already
    /// partially covered background. No image/native/transparent-bg admission.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fill_rounded_border_rect(
        &mut self, x: i32, y: i32, width: i32, height: i32,
        radius: f32, background: u32, border: UniformBorder,
    ) {
        if width <= 0 || height <= 0 || !radius.is_finite() {
            return;
        }
        if border.width <= 0 || border.alpha == 0 {
            self.fill_rounded_rect_alpha(x, y, width, height, radius, background, 255);
            return;
        }
        let radius = f64::from(radius.max(0.0)).min(f64::from(width.min(height)) * 0.5);
        if radius == 0.0 {
            self.fill_rect(x, y, width, height, background);
            let edge = border.width;
            if i64::from(edge) * 2 >= i64::from(width.min(height)) {
                self.fill_rect_alpha(x, y, width, height, border.color, border.alpha);
            } else {
                for (x, y, w, h) in [
                    (x, y, width, edge),
                    (x, y.saturating_add(height - edge), width, edge),
                    (x, y.saturating_add(edge), edge, height - 2 * edge),
                    (x.saturating_add(width - edge), y.saturating_add(edge), edge, height - 2 * edge),
                ] {
                    self.fill_rect_alpha(x, y, w, h, border.color, border.alpha);
                }
            }
            return;
        }
        let bounds = ClipRect::new(x, y, width, height).intersect(self.clip);
        if bounds.left >= bounds.right || bounds.top >= bounds.bottom {
            return;
        }
        let edge = f64::from(border.width);
        let inner_width = f64::from(width) - 2.0 * edge;
        let inner_height = f64::from(height) - 2.0 * edge;
        let inner_radius = (radius - edge).max(0.0);
        for row in bounds.top..bounds.bottom {
            let py = (i64::from(row) - i64::from(y)) as f64 + 0.5;
            let mut inner_left = bounds.left;
            let mut inner_right = bounds.left;
            if inner_width > 0.0 && inner_height > 0.0 && py >= edge && py < f64::from(height) - edge {
                // Either central bar has full inner and outer coverage. Keep
                // curved corners on the original single-composite path.
                let pad = if py - edge >= inner_radius && py - edge <= inner_height - inner_radius {
                    0.0
                } else { inner_radius };
                inner_left = (f64::from(x) + edge + pad - 0.5).ceil()
                    .clamp(f64::from(bounds.left), f64::from(bounds.right)) as i32;
                inner_right = (f64::from(x) + f64::from(width) - edge - pad - 0.5).ceil()
                    .clamp(f64::from(inner_left), f64::from(bounds.right)) as i32;
                let start = row as usize * self.width;
                self.pixels[start + inner_left as usize..start + inner_right as usize]
                    .fill(background & 0x00ff_ffff);
            }
            for col in (bounds.left..inner_left).chain(inner_right..bounds.right) {
                let px = (i64::from(col) - i64::from(x)) as f64 + 0.5;
                let outer = rounded_coverage(px, py, f64::from(width), f64::from(height), radius);
                if outer == 0 { continue; }
                let inner = if inner_width <= 0.0 || inner_height <= 0.0 { 0 } else {
                    rounded_coverage(px - edge, py - edge, inner_width, inner_height, inner_radius).min(outer)
                };
                let pixel = &mut self.pixels[row as usize * self.width + col as usize];
                if inner == 255 {
                    *pixel = background & 0x00ff_ffff;
                    continue;
                }
                // Coverage is measured in 255ths; border alpha is independent.
                // The three nonnegative material weights sum to 255*255.
                let stroke = (outer - inner) * u32::from(border.alpha);
                let background_weight = outer * 255 - stroke;
                let destination_weight = (255 - outer) * 255;
                let channel = |shift: u32| {
                    ((((*pixel >> shift) & 255) * destination_weight
                        + ((background >> shift) & 255) * background_weight
                        + ((border.color >> shift) & 255) * stroke + 32_512) / 65_025) << shift
                };
                *pixel = channel(16) | channel(8) | channel(0);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_rounded_rect_alpha(
        &mut self, x: i32, y: i32, width: i32, height: i32,
        radius: f32, color: u32, alpha: u8,
    ) {
        if width <= 0 || height <= 0 || alpha == 0 || !radius.is_finite() {
            return;
        }
        // Equal circular corners use the specification's common overlap
        // reduction: min(1, width/(2r), height/(2r)). Re-evaluate at final size.
        let radius = f64::from(radius.max(0.0)).min(f64::from(width.min(height)) * 0.5);
        if radius == 0.0 {
            self.fill_rect_alpha(x, y, width, height, color, alpha);
            return;
        }
        let bounds = ClipRect::new(x, y, width, height).intersect(self.clip);
        let band = radius.ceil() as i64;
        let inner_left = (i64::from(x) + band).clamp(i64::from(bounds.left), i64::from(bounds.right)) as i32;
        let inner_right = (i64::from(x) + i64::from(width) - band)
            .clamp(i64::from(inner_left), i64::from(bounds.right)) as i32;
        for row in bounds.top..bounds.bottom {
            let py = (i64::from(row) - i64::from(y)) as f64 + 0.5;
            if py >= radius && py <= f64::from(height) - radius {
                self.fill_rect_alpha(bounds.left, row, bounds.right - bounds.left, 1, color, alpha);
                continue;
            }
            self.fill_rect_alpha(inner_left, row, inner_right - inner_left, 1, color, alpha);
            for col in (bounds.left..inner_left).chain(inner_right..bounds.right) {
                let px = (i64::from(col) - i64::from(x)) as f64 + 0.5;
                let dx = (radius - px).max(px - (f64::from(width) - radius)).max(0.0);
                let dy = (radius - py).max(py - (f64::from(height) - radius)).max(0.0);
                let coverage = ((radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0) * 255.0).round() as u16;
                let coverage = ((coverage * u16::from(alpha) + 127) / 255) as u8;
                self.blend_pixel(col, row, color, coverage);
            }
        }
    }
}

#[cfg(test)]
#[path = "paint_rounded_border_tests.rs"]
mod border_tests;

#[cfg(test)]
#[path = "paint_background_clip_tests.rs"]
mod background_clip_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_radius_canvas_corners_overlap_and_square_fast_path() {
        let mut canvas = Canvas::new(84, 44);
        canvas.fill_rect(0, 0, 84, 44, 0xffffff);
        canvas.fill_rounded_rect_alpha(2, 2, 80, 40, 8.0, 0x1464dc, 255);
        for (x, y) in [(2, 2), (81, 2), (2, 41), (81, 41)] {
            assert_eq!(canvas.pixels[y * canvas.width + x], 0xffffff);
        }
        assert_eq!(canvas.pixels[22 * canvas.width + 42], 0x1464dc);
        let mut huge = Canvas::new(8, 4);
        let mut reduced = Canvas::new(8, 4);
        huge.fill_rounded_rect_alpha(0, 0, 8, 4, 1000.0, 0x1464dc, 255);
        reduced.fill_rounded_rect_alpha(0, 0, 8, 4, 2.0, 0x1464dc, 255);
        assert_eq!(huge.pixels, reduced.pixels, "Adjacent equal radii shrink together");
        let mut square = Canvas::new(8, 4);
        let mut plain = Canvas::new(8, 4);
        square.fill_rounded_rect_alpha(-2, -1, 7, 4, 0.0, 0x1464dc, 128);
        plain.fill_rect_alpha(-2, -1, 7, 4, 0x1464dc, 128);
        assert_eq!(square.pixels, plain.pixels);
    }

    #[test]
    fn css_radius_canvas_clip_alpha_and_extreme_coordinates_are_bounded() {
        let mut canvas = Canvas::new(12, 12);
        canvas.fill_rect(0, 0, 12, 12, 0xffffff);
        let clip = ClipRect::new(3, 2, 6, 7);
        canvas.set_clip(Some(clip));
        canvas.fill_rounded_rect_alpha(1, 1, 10, 10, 3.0, 0, 128);
        assert_eq!(canvas.clip(), clip);
        assert_eq!(canvas.pixels[5 * 12 + 5], 0x7f7f7f);
        for y in 0..12 { for x in 0..12 {
            let value = canvas.pixels[y * 12 + x];
            if !clip.contains(x as i32, y as i32) { assert_eq!(value, 0xffffff); }
            assert!(value & 255 >= 127, "An edge cannot be composited twice");
        }}
        let before = canvas.pixels.clone();
        for (x, y, w, h, radius, alpha) in [
            (i32::MIN, i32::MIN, 20, 20, 8.0, 255),
            (i32::MAX, i32::MAX, i32::MAX, i32::MAX, 8.0, 255),
            (0, 0, 10, 10, f32::NAN, 255), (0, 0, 10, 10, 8.0, 0),
        ] { canvas.fill_rounded_rect_alpha(x, y, w, h, radius, 0, alpha); }
        assert_eq!(canvas.pixels, before);
    }
}
