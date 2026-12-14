//! ChezCat's original browser chrome graphics. The small geometric glyphs are
//! authored here rather than loaded from an icon font, image pack, or toolkit.

use crate::paint::Canvas;
use std::f32::consts::PI;

pub const NAVY: u32 = 0x0b1220;
pub const NAVY_LIGHT: u32 = 0x1d2a3b;
pub const CREAM: u32 = 0xfff3dc;
pub const TEAL: u32 = 0x42c7bc;
pub const TEAL_DARK: u32 = 0x167d78;
pub const SURFACE: u32 = 0xeef2f3;
pub const CARD: u32 = 0xffffff;
pub const BORDER: u32 = 0xd7e1e3;
pub const INK: u32 = 0x182647;
pub const MUTED: u32 = 0x5e7184;
pub const ERROR: u32 = 0xa63f48;
pub const SELECTED: u32 = 0xdcefe9;
pub const DISABLED: u32 = 0x60718b;

/// Keep the recognizable cream/mint cat on dark surfaces and an ink/teal
/// counterpart on light ones, independent of a theme's decorative accent.
pub fn cat_colors(surface: u32) -> (u32, u32) {
    let light = (((surface >> 16) & 255) * 299 + ((surface >> 8) & 255) * 587
        + (surface & 255) * 114) / 1000 >= 150;
    if light { (INK, TEAL_DARK) } else { (CREAM, TEAL) }
}

/// Static bulbs in the reserved strip above the tab targets. The wire, soft
/// halos, sockets and highlights never cover tab labels or window controls.
pub const STRING_LIGHTS_HEIGHT: i32 = 16;

pub fn string_lights(canvas: &mut Canvas, width: i32, colors: &[u32]) {
    if colors.is_empty() { return; }
    let previous = canvas.clip();
    canvas.set_clip(Some(previous.intersect(crate::paint::ClipRect::new(0, 0, width, STRING_LIGHTS_HEIGHT))));
    for x in 0..width.max(0) {
        let y = 1 + ((x as f32 / 150.0).sin().abs() * 2.0) as i32;
        canvas.blend_pixel(x, y, 0x131f19, 230);
        if x % 80 != 40 { continue; }
        let color = colors[(x as usize / 80) % colors.len()];
        for dy in -5i32..=5 { for dx in -6i32..=6 {
            let distance = (dx * dx + dy * dy) as f32;
            let alpha = (48.0 * (1.0 - distance / 42.0).max(0.0)) as u8;
            canvas.blend_pixel(x + dx, y + 7 + dy, color, alpha);
        }}
        rounded_rect(canvas, (x - 3, y + 3, 6, 9), 3.0, color);
        canvas.fill_rect(x - 2, y + 2, 4, 3, 0x172820);
        canvas.blend_pixel(x - 1, y + 6, 0xffffff, 205);
        canvas.blend_pixel(x - 1, y + 7, 0xffffff, 125);
    }
    canvas.set_clip(Some(previous));
}

/// A softly shaded tab with rounded shoulders and a straight toolbar edge.
/// The same surface is used by the live strip and native theme previews.
pub fn smoked_tab(canvas: &mut Canvas, rect: (i32, i32, i32, i32), radius: f32,
    color: u32, border: u32, active: bool) {
    let (x, y, w, h) = rect;
    if w <= 0 || h <= 0 { return; }
    let previous = canvas.clip();
    let clip = previous.intersect(crate::paint::ClipRect::new(x, y, w, h));
    let extended = (x, y, w, h.saturating_add(radius.ceil() as i32));
    for row in clip.top..clip.bottom {
        let percent = if active { (h - (row - y)) * 12 / h } else { 0 } as u32;
        let channel = |shift: u32| {
            let c = (color >> shift) & 255u32;
            (c + (255 - c) * percent / 100) << shift
        };
        let shaded = channel(16) | channel(8) | channel(0);
        canvas.set_clip(Some(clip.intersect(crate::paint::ClipRect::new(x, row, w, 1))));
        rounded_rect(canvas, extended, radius, shaded);
    }
    canvas.set_clip(Some(clip));
    rounded_border(canvas, extended, radius, 1.0, border);
    if !active { canvas.fill_rect(x, y + h - 1, w, 1, border); }
    canvas.set_clip(Some(previous));
}

/// Browser-owned color roles. Keep new chrome colors here so theme choices can
/// share the same controls without changing their layout or webpage colors.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub background: u32,
    pub panel: u32,
    pub panel_alt: u32,
    pub foreground: u32,
    pub muted: u32,
    pub border: u32,
    pub accent: u32,
    pub selected: u32,
    pub error: u32,
    pub chrome: u32,
    pub chrome_text: u32,
    pub chrome_muted: u32,
    pub chrome_hover: u32,
    pub chrome_pressed: u32,
    pub chrome_border: u32,
    pub chrome_accent: u32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                background: 0x0e1520,
                panel: 0x162130,
                panel_alt: 0x202e40,
                foreground: 0xe4ebf5,
                muted: 0x9cacc4,
                border: 0x354761,
                accent: 0x67d8c6,
                selected: 0x24483f,
                error: 0xffa0a4,
                chrome: NAVY,
                chrome_text: CREAM,
                chrome_muted: 0xa2b2c7,
                chrome_hover: NAVY_LIGHT,
                chrome_pressed: 0x20504c,
                chrome_border: 0x2b3b50,
                chrome_accent: TEAL,
            }
        } else {
            Self {
                background: SURFACE,
                panel: CARD,
                panel_alt: 0xeaf0f2,
                foreground: INK,
                muted: MUTED,
                border: BORDER,
                accent: TEAL_DARK,
                selected: SELECTED,
                error: ERROR,
                chrome: NAVY,
                chrome_text: CREAM,
                chrome_muted: 0xa2b2c7,
                chrome_hover: NAVY_LIGHT,
                chrome_pressed: 0x20504c,
                chrome_border: 0x2b3b50,
                chrome_accent: TEAL,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Back,
    Forward,
    Home,
    Refresh,
    Stop,
    Menu,
    Search,
    Close,
    Bookmark,
    Bookmarked,
    CatBookmark,
    CatBookmarked,
    Bookmarks,
    History,
    Key,
    Info,
    Settings,
    Plus,
    Minus,
    Reset,
    File,
    Code,
    Activity,
    Check,
    Up,
    Down,
    Folder,
    Download,
    Trash,
}

fn coverage(distance: f32) -> u8 {
    ((0.5 - distance).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn surface_bounds(canvas: &Canvas, rect: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = rect;
    let right = i64::from(x) + i64::from(w.max(0));
    let bottom = i64::from(y) + i64::from(h.max(0));
    (
        x.max(0).min(canvas.width as i32),
        y.max(0).min(canvas.height as i32),
        right.clamp(0, canvas.width as i64) as i32,
        bottom.clamp(0, canvas.height as i64) as i32,
    )
}

fn rounded_distance(px: f32, py: f32, width: f32, height: f32, radius: f32) -> f32 {
    let qx = (px - width * 0.5).abs() - (width * 0.5 - radius);
    let qy = (py - height * 0.5).abs() - (height * 0.5 - radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

fn polygon_distance(px: f32, py: f32, points: &[(f32, f32)]) -> f32 {
    let mut inside = false;
    let mut distance = f32::MAX;
    for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            ((px - a.0) * dx + (py - a.1) * dy) / length
        } else {
            0.0
        }.clamp(0.0, 1.0);
        distance = distance.min((px - a.0 - t * dx).hypot(py - a.1 - t * dy));
        if (a.1 > py) != (b.1 > py) && px < a.0 + (py - a.1) * dx / dy {
            inside = !inside;
        }
    }
    if inside { -distance } else { distance }
}

/// Fill a rounded rectangle with a one-pixel antialiased edge. Only its corner
/// bands need per-pixel geometry; the flat interior uses Canvas's row fills.
pub fn rounded_rect(canvas: &mut Canvas, rect: (i32, i32, i32, i32), radius: f32, color: u32) {
    let (x, y, w, h) = rect;
    if w <= 0 || h <= 0 || !radius.is_finite() {
        return;
    }
    let radius = radius.max(0.0).min(w.min(h) as f32 * 0.5);
    if radius == 0.0 {
        canvas.fill_rect(x, y, w, h, color);
        return;
    }
    let (left, top, right, bottom) = surface_bounds(canvas, rect);
    let band = radius.ceil() as i64;
    let inner_left =
        (i64::from(x) + band).clamp(i64::from(left), i64::from(right.max(left))) as i32;
    let inner_right = (i64::from(x) + i64::from(w) - band)
        .clamp(i64::from(inner_left), i64::from(right.max(inner_left)))
        as i32;
    for row in top..bottom {
        let py = (i64::from(row) - i64::from(y)) as f32 + 0.5;
        if py >= radius && py <= h as f32 - radius {
            canvas.fill_rect(left, row, right - left, 1, color);
            continue;
        }
        canvas.fill_rect(inner_left, row, inner_right - inner_left, 1, color);
        for col in (left..inner_left).chain(inner_right..right) {
            let px = (i64::from(col) - i64::from(x)) as f32 + 0.5;
            let alpha = coverage(rounded_distance(px, py, w as f32, h as f32, radius));
            canvas.blend_pixel(col, row, color, alpha);
        }
    }
}

/// Paint an inset rounded outline. The untouched center stays transparent.
pub fn rounded_border(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    radius: f32,
    width: f32,
    color: u32,
) {
    let (x, y, w, h) = rect;
    if w <= 0 || h <= 0 || !radius.is_finite() || !width.is_finite() || width <= 0.0 {
        return;
    }
    let radius = radius.max(0.0).min(w.min(h) as f32 * 0.5);
    let width = width.min(w.min(h) as f32 * 0.5);
    let (left, top, right, bottom) = surface_bounds(canvas, rect);
    let band = (radius.max(width) + 1.0).ceil() as i64;
    let inner_left =
        (i64::from(x) + band).clamp(i64::from(left), i64::from(right.max(left))) as i32;
    let inner_right = (i64::from(x) + i64::from(w) - band)
        .clamp(i64::from(inner_left), i64::from(right.max(inner_left)))
        as i32;
    let has_hole = w as f32 > width * 2.0 && h as f32 > width * 2.0;
    for row in top..bottom {
        let py = (i64::from(row) - i64::from(y)) as f32 + 0.5;
        let scan_full = py <= band as f32 || py >= h as f32 - band as f32;
        let spans = if scan_full {
            [(left, right), (right, right)]
        } else {
            [(left, inner_left), (inner_right, right)]
        };
        for (start, end) in spans {
            for col in start..end {
                let px = (i64::from(col) - i64::from(x)) as f32 + 0.5;
                let outer = coverage(rounded_distance(px, py, w as f32, h as f32, radius));
                let inner = if has_hole {
                    coverage(rounded_distance(
                        px - width,
                        py - width,
                        w as f32 - 2.0 * width,
                        h as f32 - 2.0 * width,
                        (radius - width).max(0.0),
                    ))
                } else {
                    0
                };
                canvas.blend_pixel(col, row, color, outer.saturating_sub(inner));
            }
        }
    }
}

// Union coverage before painting: connected strokes do not gain dark seams
// from repeatedly alpha-blending their shared pixels. Two fixed stack masks
// cover every normal chrome size without allocation or a mutable icon cache.
const MAX_ICON_SIZE: usize = 64;
struct Glyph {
    size: usize,
    scale: f32,
    layers: [[u8; MAX_ICON_SIZE * MAX_ICON_SIZE]; 2],
}

impl Glyph {
    fn new(size: usize) -> Self {
        Self {
            size,
            scale: size as f32 / 24.0,
            layers: [[0; MAX_ICON_SIZE * MAX_ICON_SIZE]; 2],
        }
    }

    fn mask(
        &mut self,
        layer: usize,
        bounds: (f32, f32, f32, f32),
        distance: impl Fn(f32, f32) -> f32,
    ) {
        let (x0, y0, x1, y1) = bounds;
        let left = (x0 * self.scale - 1.0).floor().max(0.0) as usize;
        let top = (y0 * self.scale - 1.0).floor().max(0.0) as usize;
        let right = ((x1 * self.scale + 1.0).ceil() as usize).min(self.size);
        let bottom = ((y1 * self.scale + 1.0).ceil() as usize).min(self.size);
        for y in top..bottom {
            for x in left..right {
                let alpha = coverage(
                    distance((x as f32 + 0.5) / self.scale, (y as f32 + 0.5) / self.scale)
                        * self.scale,
                );
                let pixel = &mut self.layers[layer][y * self.size + x];
                *pixel = (*pixel).max(alpha);
            }
        }
    }

    fn line(&mut self, layer: usize, a: (f32, f32), b: (f32, f32), width: f32) {
        let radius = width * 0.5;
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let length_squared = dx * dx + dy * dy;
        self.mask(
            layer,
            (
                a.0.min(b.0) - radius,
                a.1.min(b.1) - radius,
                a.0.max(b.0) + radius,
                a.1.max(b.1) + radius,
            ),
            |x, y| {
                let t = if length_squared > 0.0 {
                    ((x - a.0) * dx + (y - a.1) * dy) / length_squared
                } else {
                    0.0
                }
                .clamp(0.0, 1.0);
                (x - a.0 - t * dx).hypot(y - a.1 - t * dy) - radius
            },
        );
    }

    fn path(&mut self, layer: usize, points: &[(f32, f32)]) {
        for edge in points.windows(2) {
            self.line(layer, edge[0], edge[1], 1.85);
        }
    }

    fn circle(&mut self, layer: usize, cx: f32, cy: f32, radius: f32, width: f32) {
        let extent = radius + width * 0.5;
        self.mask(
            layer,
            (cx - extent, cy - extent, cx + extent, cy + extent),
            |x, y| ((x - cx).hypot(y - cy) - radius).abs() - width * 0.5,
        );
    }

    fn arc(&mut self, layer: usize, center: (f32, f32), radius: f32, start: f32, end: f32) {
        let steps = ((end - start).abs() / 12.0).ceil() as usize;
        let point = |angle: f32| {
            (
                center.0 + angle.to_radians().cos() * radius,
                center.1 + angle.to_radians().sin() * radius,
            )
        };
        for step in 0..steps {
            self.line(
                layer,
                point(start + (end - start) * step as f32 / steps as f32),
                point(start + (end - start) * (step + 1) as f32 / steps as f32),
                1.85,
            );
        }
    }
}

/// Draw an original 24-unit glyph at 1–64 pixels. The accent is a second color,
/// so disabled or monochrome glyphs simply pass the same color for both.
pub fn icon(
    canvas: &mut Canvas,
    kind: Icon,
    x: i32,
    y: i32,
    size: i32,
    foreground: u32,
    accent: u32,
) {
    if size <= 0 || size > MAX_ICON_SIZE as i32 {
        return;
    }
    let mut g = Glyph::new(size as usize);
    match kind {
        Icon::Back => g.path(0, &[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)]),
        Icon::Forward => g.path(0, &[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]),
        Icon::Up => g.path(0, &[(5.0, 15.0), (12.0, 8.0), (19.0, 15.0)]),
        Icon::Down => g.path(0, &[(5.0, 9.0), (12.0, 16.0), (19.0, 9.0)]),
        Icon::Home => {
            g.path(0, &[(3.3, 11.0), (12.0, 3.5), (20.7, 11.0)]);
            g.path(0, &[(5.8, 9.4), (5.8, 20.0), (18.2, 20.0), (18.2, 9.4)]);
            g.path(1, &[(10.0, 19.7), (10.0, 14.3), (14.0, 14.3), (14.0, 19.7)]);
        }
        Icon::Refresh => {
            g.arc(0, (12.0, 12.0), 7.5, 43.0, 315.0);
            g.path(1, &[(18.9, 3.6), (18.9, 8.5), (14.0, 8.5)]);
        }
        Icon::Stop => {
            g.mask(0, (6.5, 6.5, 17.5, 17.5), |x, y| {
                rounded_distance(x - 6.5, y - 6.5, 11.0, 11.0, 1.6)
            });
        }
        Icon::Menu => {
            g.path(0, &[(5.0, 6.0), (19.0, 6.0)]);
            g.path(0, &[(5.0, 12.0), (19.0, 12.0)]);
            g.path(1, &[(5.0, 18.0), (19.0, 18.0)]);
        }
        Icon::Search => {
            g.circle(0, 10.4, 10.4, 6.3, 1.85);
            g.path(1, &[(15.0, 15.0), (20.0, 20.0)]);
        }
        Icon::Close => {
            g.path(0, &[(6.0, 6.0), (18.0, 18.0)]);
            g.path(0, &[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icon::Bookmark => {
            g.path(
                0,
                &[
                    (6.3, 4.0),
                    (17.7, 4.0),
                    (17.7, 20.5),
                    (12.0, 16.5),
                    (6.3, 20.5),
                    (6.3, 4.0),
                ],
            );
        }
        Icon::Bookmarked => {
            g.mask(0, (6.3, 4.0, 17.7, 20.5), |x, y| {
                let body = (x - 12.0).abs() - 5.7;
                let top = 4.0 - y;
                let notch = y - (16.5 + (x - 12.0).abs() * 4.0 / 5.7);
                body.max(top).max(notch)
            });
        }
        Icon::CatBookmark | Icon::CatBookmarked => {
            // Give the cat the full glyph: its ears and whiskers must remain
            // recognizable in the 17-pixel menu as well as the address bar.
            let head = [
                (5.0, 3.0), (9.0, 6.5), (15.0, 6.5), (19.0, 3.0),
                (19.8, 10.8), (19.0, 14.8), (16.5, 18.0), (12.0, 19.8),
                (7.5, 18.0), (5.0, 14.8), (4.2, 10.8), (5.0, 3.0),
            ];
            let saved = kind == Icon::CatBookmarked;
            if saved {
                g.mask(0, (4.2, 3.0, 19.8, 19.8), |x, y| polygon_distance(x, y, &head));
            } else {
                g.path(0, &head);
            }
            g.mask(1, (7.75, 9.75, 16.25, 12.25), |x, y| {
                ((x - 9.0).hypot(y - 11.0) - 1.25)
                    .min((x - 15.0).hypot(y - 11.0) - 1.25)
            });
            g.line(1, (10.8, 14.0), (12.0, 15.0), 1.45);
            g.line(1, (12.0, 15.0), (13.2, 14.0), 1.45);
            g.line(1, (12.0, 15.0), (12.0, 16.3), 1.2);
            if saved {
                // Cut the face out of the filled head rather than painting a
                // background color, preserving contrast on every surface.
                for pixel in 0..g.size * g.size {
                    g.layers[0][pixel] = g.layers[0][pixel].saturating_sub(g.layers[1][pixel]);
                    g.layers[1][pixel] = 0;
                }
            }
            // Mint whiskers and ear insets retain the brand's two colors in
            // both states. The filled saved face keeps its transparent eyes.
            for (from, to) in [
                ((6.5, 12.9), (1.8, 11.9)),
                ((6.4, 15.0), (2.2, 16.2)),
                ((17.5, 12.9), (22.2, 11.9)),
                ((17.6, 15.0), (21.8, 16.2)),
            ] { g.line(1, from, to, 1.55); }
            g.line(1, (6.4, 5.6), (8.0, 7.0), 1.35);
            g.line(1, (17.6, 5.6), (16.0, 7.0), 1.35);
        }
        Icon::Bookmarks => {
            g.path(1, &[(9.5, 3.0), (20.0, 3.0), (20.0, 17.0)]);
            g.path(
                0,
                &[
                    (4.0, 6.0),
                    (15.5, 6.0),
                    (15.5, 21.0),
                    (9.75, 17.3),
                    (4.0, 21.0),
                    (4.0, 6.0),
                ],
            );
        }
        Icon::History => {
            g.arc(0, (12.5, 12.0), 7.6, -130.0, 153.0);
            g.path(1, &[(3.5, 4.5), (3.5, 9.2), (8.2, 9.2)]);
            g.path(0, &[(12.5, 7.5), (12.5, 12.0), (16.0, 14.0)]);
        }
        Icon::Key => {
            g.circle(0, 8.0, 8.0, 4.5, 1.85);
            g.path(0, &[(11.3, 11.3), (20.0, 20.0)]);
            g.path(1, &[(15.1, 15.1), (17.5, 12.7)]);
            g.path(1, &[(18.0, 18.0), (20.4, 15.6)]);
        }
        Icon::Info => {
            g.circle(0, 12.0, 12.0, 8.5, 1.85);
            g.line(1, (12.0, 6.7), (12.0, 7.0), 2.1);
            g.path(0, &[(10.0, 10.7), (12.0, 10.7), (12.0, 17.0)]);
            g.path(0, &[(9.5, 17.0), (14.5, 17.0)]);
        }
        Icon::Settings => {
            g.circle(0, 12.0, 12.0, 6.7, 1.85);
            g.circle(1, 12.0, 12.0, 2.5, 1.75);
            for tooth in 0..8 {
                let a = tooth as f32 * PI / 4.0;
                g.line(
                    0,
                    (12.0 + 6.4 * a.cos(), 12.0 + 6.4 * a.sin()),
                    (12.0 + 9.2 * a.cos(), 12.0 + 9.2 * a.sin()),
                    2.9,
                );
            }
        }
        Icon::Plus => {
            g.path(0, &[(5.0, 12.0), (19.0, 12.0)]);
            g.path(0, &[(12.0, 5.0), (12.0, 19.0)]);
        }
        Icon::Minus => g.path(0, &[(5.0, 12.0), (19.0, 12.0)]),
        Icon::Reset => {
            g.arc(0, (12.0, 12.0), 7.3, -133.0, 152.0);
            g.path(1, &[(3.5, 4.0), (3.5, 9.0), (8.5, 9.0)]);
            g.path(0, &[(9.0, 12.0), (15.0, 12.0)]);
        }
        Icon::File => {
            g.path(
                0,
                &[
                    (13.5, 3.5),
                    (5.8, 3.5),
                    (5.8, 20.5),
                    (18.2, 20.5),
                    (18.2, 8.5),
                    (13.5, 3.5),
                ],
            );
            g.path(1, &[(13.0, 4.0), (13.0, 9.0), (17.7, 9.0)]);
            g.path(0, &[(9.0, 13.0), (15.0, 13.0)]);
            g.path(0, &[(9.0, 16.5), (14.0, 16.5)]);
        }
        Icon::Code => {
            g.path(0, &[(7.0, 7.0), (2.5, 12.0), (7.0, 17.0)]);
            g.path(0, &[(17.0, 7.0), (21.5, 12.0), (17.0, 17.0)]);
            g.path(1, &[(14.0, 4.5), (10.0, 19.5)]);
        }
        Icon::Activity => {
            g.path(
                0,
                &[
                    (2.5, 12.0),
                    (6.5, 12.0),
                    (9.5, 5.5),
                    (14.0, 19.0),
                    (17.0, 12.0),
                    (21.5, 12.0),
                ],
            );
        }
        Icon::Check => g.path(0, &[(5.0, 12.0), (10.0, 17.0), (19.0, 7.0)]),
        Icon::Folder => {
            g.path(
                0,
                &[
                    (3.0, 7.0),
                    (3.0, 19.0),
                    (21.0, 19.0),
                    (21.0, 7.0),
                    (12.0, 7.0),
                    (9.0, 4.5),
                    (3.0, 4.5),
                    (3.0, 7.0),
                ],
            );
            g.path(1, &[(3.5, 9.5), (20.5, 9.5)]);
        }
        Icon::Download => {
            g.path(0, &[(12.0, 3.0), (12.0, 15.0)]);
            g.path(0, &[(6.5, 10.5), (12.0, 16.0), (17.5, 10.5)]);
            g.path(1, &[(4.0, 16.0), (4.0, 21.0), (20.0, 21.0), (20.0, 16.0)]);
        }
        Icon::Trash => {
            g.path(0, &[(6.0, 7.0), (7.0, 21.0), (17.0, 21.0), (18.0, 7.0)]);
            g.path(1, &[(4.0, 6.0), (20.0, 6.0)]);
            g.path(0, &[(9.0, 6.0), (9.0, 3.0), (15.0, 3.0), (15.0, 6.0)]);
            g.path(0, &[(10.0, 10.0), (10.0, 17.5)]);
            g.path(0, &[(14.0, 10.0), (14.0, 17.5)]);
        }
    }
    for (layer, color) in [foreground, accent].into_iter().enumerate() {
        for row in 0..g.size {
            for col in 0..g.size {
                let alpha = g.layers[layer][row * g.size + col];
                if alpha > 0 {
                    canvas.blend_pixel(
                        x.saturating_add(col as i32),
                        y.saturating_add(row as i32),
                        color,
                        alpha,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::ClipRect;

    #[test]
    fn chrome_edges_respect_clip_and_keep_outline_center_clear() {
        let mut canvas = Canvas::new(32, 32);
        canvas.fill_rect(0, 0, 32, 32, NAVY);
        canvas.set_clip(Some(ClipRect::new(8, 8, 16, 16)));
        rounded_rect(&mut canvas, (2, 2, 28, 28), 7.0, CREAM);
        rounded_border(&mut canvas, (0, 0, 32, 32), 8.0, 2.0, TEAL);
        icon(&mut canvas, Icon::Home, 4, 4, 24, INK, TEAL_DARK);
        for y in 0..32 {
            for x in 0..32 {
                if !(8..24).contains(&x) || !(8..24).contains(&y) {
                    assert_eq!(canvas.pixels[y * 32 + x], NAVY);
                }
            }
        }
        let mut outline = Canvas::new(32, 32);
        outline.fill_rect(0, 0, 32, 32, CREAM);
        rounded_border(&mut outline, (2, 2, 28, 28), 8.0, 1.5, INK);
        assert_eq!(outline.pixels[16 * 32 + 16], CREAM);
        assert_eq!(outline.pixels[2 * 32 + 16], INK);
        assert_eq!(outline.pixels[2 * 32 + 2], CREAM);
    }

    #[test]
    fn glyphs_have_coverage_and_round_edges_without_touching_adjacent_pixels() {
        for kind in [Icon::Home, Icon::Refresh, Icon::Settings, Icon::History,
            Icon::CatBookmark, Icon::CatBookmarked] {
            let mut canvas = Canvas::new(32, 32);
            icon(&mut canvas, kind, 4, 4, 24, 0xffffff, 0xffffff);
            assert!(canvas.pixels.contains(&0xffffff));
            assert!(canvas
                .pixels
                .iter()
                .any(|&pixel| pixel != 0 && pixel != 0xffffff));
            assert!(canvas.pixels[0..32 * 4].iter().all(|&pixel| pixel == 0));
            assert!(canvas.pixels[32 * 28..].iter().all(|&pixel| pixel == 0));
        }
    }

    #[test]
    fn cat_bookmarks_keep_transparent_faces_and_distinct_states_at_ui_sizes() {
        for size in [17usize, 24] {
            for (background, foreground) in [(CARD, INK), (NAVY, CREAM)] {
                let side = size + 8;
                let draw = |kind| {
                    let mut canvas = Canvas::new(side, side);
                    canvas.fill_rect(0, 0, side as i32, side as i32, background);
                    icon(&mut canvas, kind, 4, 4, size as i32, foreground, foreground);
                    canvas
                };
                let outline = draw(Icon::CatBookmark);
                let saved = draw(Icon::CatBookmarked);
                let at = |x, y| (4 + y * size / 24) * side + 4 + x * size / 24;
                // Filled-state features expose the actual surface, including
                // in monochrome, rather than assuming a light background.
                for eye in [at(9, 11), at(15, 11)] {
                    assert_eq!(saved.pixels[eye], background);
                    assert_eq!(outline.pixels[eye], foreground);
                }
                assert_eq!(saved.pixels[at(12, 9)], foreground);
                assert_eq!(outline.pixels[at(12, 9)], background);
                for y in 0..side {
                    for x in 0..side {
                        if !(4..4 + size).contains(&x) || !(4..4 + size).contains(&y) {
                            assert_eq!(saved.pixels[y * side + x], background);
                            assert_eq!(outline.pixels[y * side + x], background);
                        }
                    }
                }
            }
        }
    }
}
