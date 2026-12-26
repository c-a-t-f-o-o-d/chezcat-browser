//! Surfaces, clips and gradients for the pictures of color glyphs. Colors are
//! mixed in linear light, as `COLR` asks.
use super::color::{moved, Matrix};
use super::*;
use crate::image::BlendMode;

/// The channels of a color in linear light, from 0 to 1, with the alpha last.
pub(super) fn linear(color: u32) -> [f64; 4] {
    let channel = |shift: u32| f64::from(color >> shift & 255) / 255.0;
    let light = |value: f64| if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
    [light(channel(16)), light(channel(8)), light(channel(0)), channel(24)]
}

fn shown(value: f64) -> f64 { if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 } }

/// The color with its alpha in all channels.
fn weighted([red, green, blue, alpha]: [f64; 4]) -> [f64; 4] { [red * alpha, green * alpha, blue * alpha, alpha] }

fn between(a: [f64; 4], b: [f64; 4], part: f64) -> [f64; 4] { std::array::from_fn(|at| a[at] + (b[at] - a[at]) * part) }

/// How a line of colors goes on at both of its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Extend { Pad, Repeat, Reflect }

/// Colors at places on a line.
#[derive(Clone, Debug)]
pub(super) struct Line {
    /// In the order of their places, with the alpha in all channels.
    stops: Vec<(f64, [f64; 4])>,
    extend: Extend,
}

impl Line {
    /// Stops at the same place keep the order of the font.
    pub fn new(mut stops: Vec<(f64, [f64; 4])>, extend: Extend) -> Self {
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        for stop in &mut stops { stop.1 = weighted(stop.1); }
        Self { stops, extend }
    }

    /// The color at a place. A line that has nothing to repeat has none.
    pub fn at(&self, mut place: f64) -> Option<[f64; 4]> {
        let (Some(first), Some(last)) = (self.stops.first(), self.stops.last()) else { return None };
        if self.stops.len() == 1 { return Some(first.1); }
        let length = last.0 - first.0;
        if self.extend != Extend::Pad {
            if length <= 0.0 { return None; }
            // Each further piece has the end that is nearer to the line.
            let above = place > last.0;
            if above || place < first.0 {
                let (piece, rest) = if above { let away = (place - last.0) / length; (away.ceil(), away.ceil() - away) }
                    else { let away = (first.0 - place) / length; (away.ceil(), away.ceil() - away) };
                // The rest is the way to the far end of the piece.
                let turned = self.extend == Extend::Reflect && piece % 2.0 == 1.0;
                place = if above != turned { last.0 - rest * length } else { first.0 + rest * length };
            }
        }
        // Below a place its first stop counts, and from it on the last one.
        let next = self.stops.partition_point(|stop| stop.0 <= place);
        if next == 0 { return Some(first.1); }
        let Some((end, to)) = self.stops.get(next) else { return Some(last.1) };
        let (start, from) = self.stops[next - 1];
        Some(between(from, *to, (place - start) / (end - start)))
    }
}

/// The places of a gradient in design units, and the angles in degrees.
#[derive(Clone, Copy, Debug)]
pub(super) enum Gradient {
    /// Start, end and the point that gives the direction of equal colors.
    Linear([[f64; 2]; 3]),
    /// Center and radius of two circles.
    Radial([[f64; 3]; 2]),
    Sweep([f64; 2], [f64; 2]),
}

/// Directions with less than this part of a right angle between them count as
/// the same.
const NEARLY: f64 = 1e-6;

impl Gradient {
    /// The place on the line of colors for each point, if there is any color.
    fn places(self) -> Option<Box<dyn Fn([f64; 2]) -> Option<f64>>> {
        match self {
            Self::Linear([start, end, turn]) => {
                let way = |to: [f64; 2]| [to[0] - start[0], to[1] - start[1]];
                let ([x, y], [a, b]) = (way(end), way(turn));
                // Equal colors lie along the second direction.
                let across = x * b - y * a;
                if across.abs() <= NEARLY * x.hypot(y) * a.hypot(b) { return None; }
                Some(Box::new(move |point| Some(((point[0] - start[0]) * b - (point[1] - start[1]) * a) / across)))
            }
            Self::Radial([[x0, y0, r0], [x1, y1, r1]]) => {
                let [dx, dy, dr] = [x1 - x0, y1 - y0, r1 - r0];
                if [dx, dy, dr] == [0.0; 3] { return None; }
                let square = dx * dx + dy * dy - dr * dr;
                // The last circle through the point that has a radius is on top.
                Some(Box::new(move |point| {
                    let [x, y] = [point[0] - x0, point[1] - y0];
                    let half = x * dx + y * dy + r0 * dr;
                    let rest = x * x + y * y - r0 * r0;
                    let round = |place: &f64| r0 + place * dr > 0.0;
                    if square.abs() <= f64::EPSILON * (dx * dx + dy * dy + dr * dr) {
                        return Some(rest / (2.0 * half)).filter(|place| place.is_finite()).filter(round);
                    }
                    let root = (half * half - square * rest).max(-1.0).sqrt();
                    if root.is_nan() { return None; }
                    let ends = [(half + root) / square, (half - root) / square];
                    [ends[0].max(ends[1]), ends[0].min(ends[1])].into_iter().find(round)
                }))
            }
            Self::Sweep([x, y], [start, end]) => Some(Box::new(move |point| {
                let angle = (point[1] - y).atan2(point[0] - x).to_degrees();
                let angle = if angle < 0.0 { angle + 360.0 } else { angle };
                // Without a way between the angles there are only the two ends.
                Some(if start == end { if angle < start { f64::NEG_INFINITY } else { f64::INFINITY } } else { (angle - start) / (end - start) })
            })),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Fill {
    Solid([f64; 4]),
    Gradient(Gradient, Line),
}

/// Left, top, right and bottom of a part of the picture, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Window(pub [i32; 4]);

impl Window {
    pub fn width(&self) -> usize { (self.0[2] - self.0[0]).max(0) as usize }
    pub fn height(&self) -> usize { (self.0[3] - self.0[1]).max(0) as usize }
}

/// What paints can reach, as edges in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Area {
    Nothing,
    Box([f64; 4]),
    All,
}

impl Area {
    pub fn of(outline: &Outline, matrix: Matrix) -> Self {
        let points = outline.points.iter().map(|point| moved(matrix, [f64::from(point.x), f64::from(point.y)]));
        points.fold(Self::Nothing, |all, [x, y]| all.with(Self::Box([x, y, x, y])))
    }

    pub fn with(self, other: Self) -> Self {
        match (self, other) {
            (Self::Nothing, area) | (area, Self::Nothing) => area,
            (Self::Box(a), Self::Box(b)) => Self::Box([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
            _ => Self::All,
        }
    }

    pub fn within(self, other: Self) -> Self {
        match (self, other) {
            (Self::All, area) | (area, Self::All) => area,
            (Self::Box(a), Self::Box(b)) => {
                let edges = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
                if edges[0] < edges[2] && edges[1] < edges[3] { Self::Box(edges) } else { Self::Nothing }
            }
            _ => Self::Nothing,
        }
    }

    /// All pixels of the area. None of them is the inner `None`, and an area
    /// that no picture can have is the outer one.
    pub fn pixels(self) -> Option<Option<Mask>> {
        let Self::Box(edges) = self else { return if self == Self::All { None } else { Some(None) } };
        if edges.iter().any(|edge| !edge.is_finite() || edge.abs() > 1e6) { return None; }
        let window = Window([edges[0].floor() as i32, edges[1].floor() as i32, edges[2].ceil() as i32, edges[3].ceil() as i32]);
        if window.width() > 2048 || window.height() > 2048 || window.width() * window.height() > MAX_PIXELS { return None; }
        Some((window.width() > 0 && window.height() > 0).then(|| Mask::full(window)))
    }
}

/// How much of each pixel a paint may fill.
#[derive(Clone, Debug)]
pub(super) struct Mask {
    pub window: Window,
    /// Empty when all pixels count whole.
    coverage: Vec<u8>,
}

impl Mask {
    fn full(window: Window) -> Self { Self { window, coverage: Vec::new() } }
    pub fn pixels(&self) -> usize { self.window.width() * self.window.height() }
    /// The same pixels, and all of them whole.
    pub fn whole(&self) -> Self { Self::full(self.window) }

    /// The part that is inside of an outline too.
    pub fn inside(&self, outline: &Outline, matrix: Matrix) -> Option<Self> {
        let [left, top, right, bottom] = self.window.0;
        let Area::Box(edges) = Area::of(outline, matrix).within(Area::Box([left, top, right, bottom].map(f64::from))) else { return None };
        let window = Window([edges[0].floor() as i32, edges[1].floor() as i32, edges[2].ceil() as i32, edges[3].ceil() as i32]);
        let mut outline = outline.clone();
        for point in &mut outline.points {
            let [x, y] = moved(matrix, [f64::from(point.x), f64::from(point.y)]);
            (point.x, point.y) = (x as f32, y as f32);
        }
        let mut coverage = raster::part(&outline, window.0[0], window.0[1], window.width(), window.height()).ok()?;
        if !self.coverage.is_empty() {
            for (index, cover) in coverage.iter_mut().enumerate() {
                let (x, y) = (index % window.width(), index / window.width());
                let other = self.cover(window.0[0] + x as i32, window.0[1] + y as i32);
                *cover = ((u32::from(*cover) * u32::from(other) + 127) / 255) as u8;
            }
        }
        Some(Self { window, coverage })
    }

    /// The pixel has to be in the window.
    fn cover(&self, x: i32, y: i32) -> u8 {
        if self.coverage.is_empty() { return 255; }
        self.coverage[(y - self.window.0[1]) as usize * self.window.width() + (x - self.window.0[0]) as usize]
    }

    /// The pixels that count, and how much.
    fn each(&self) -> impl Iterator<Item = (i32, i32, f64)> + '_ {
        let [left, top, right, bottom] = self.window.0;
        (top..bottom).flat_map(move |y| (left..right).map(move |x| (x, y, f64::from(self.cover(x, y)) / 255.0))).filter(|pixel| pixel.2 > 0.0)
    }
}

/// How two pictures become one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mode {
    /// How much of the source and of the backdrop stays, by the number of the
    /// mode from 0 to 12.
    Cover(u8),
    Blend(BlendMode),
}

impl Mode {
    /// Unknown modes leave nothing.
    pub fn numbered(number: u8) -> Self {
        use BlendMode::*;
        const BLENDS: [BlendMode; 15] = [Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn, HardLight, SoftLight, Difference, Exclusion, Multiply,
            Hue, Saturation, Color, Luminosity];
        match number {
            0..=12 => Self::Cover(number),
            _ => BLENDS.get(usize::from(number) - 13).map_or(Self::Cover(0), |blend| Self::Blend(*blend)),
        }
    }

    pub fn area(self, source: Area, backdrop: Area) -> Area {
        match self {
            Self::Cover(0) => Area::Nothing,
            Self::Cover(1 | 7) => source,
            Self::Cover(2 | 8) => backdrop,
            Self::Cover(5 | 6) => source.within(backdrop),
            _ => source.with(backdrop),
        }
    }

    /// Both colors and the result have the alpha in all channels.
    fn mixed(self, source: [f64; 4], backdrop: [f64; 4]) -> [f64; 4] {
        let (above, below) = (source[3], backdrop[3]);
        match self {
            Self::Cover(number) => {
                let [a, b] = match number {
                    0 => [0.0, 0.0],
                    1 => [1.0, 0.0],
                    2 => [0.0, 1.0],
                    3 => [1.0, 1.0 - above],
                    4 => [1.0 - below, 1.0],
                    5 => [below, 0.0],
                    6 => [0.0, above],
                    7 => [1.0 - below, 0.0],
                    8 => [0.0, 1.0 - above],
                    9 => [below, 1.0 - above],
                    10 => [1.0 - below, above],
                    11 => [1.0 - below, 1.0 - above],
                    _ => [1.0, 1.0],
                };
                std::array::from_fn(|at| (source[at] * a + backdrop[at] * b).min(1.0))
            }
            Self::Blend(blend) => {
                let plain = |color: [f64; 4]| if color[3] > 0.0 { std::array::from_fn(|at| (color[at] / color[3]).min(1.0)) } else { [0.0; 4] };
                let both = blend.mix(plain(backdrop), plain(source));
                std::array::from_fn(|at| source[at] * (1.0 - below) + backdrop[at] * (1.0 - above) + above * below * both.get(at).copied().unwrap_or(1.0))
            }
        }
    }
}

/// A picture at another size. Each new pixel has its share of all pixels that
/// it covers, or lies between the two nearest ones. Light is mixed, and edges
/// stay as they are.
pub(super) fn resized(pixels: &[u32], [width, height]: [usize; 2], [columns, rows]: [usize; 2]) -> Vec<u32> {
    if width * height == 0 || columns * rows == 0 { return vec![0; columns * rows]; }
    // For every new place the first old one and the share of each.
    let shares = |old: usize, new: usize| -> Vec<(usize, Vec<f32>)> {
        let step = old as f64 / new as f64;
        let reach = step.max(1.0);
        (0..new).map(|at| {
            let middle = (at as f64 + 0.5) * step - 0.5;
            let (first, last) = ((middle - reach).ceil().max(0.0) as usize, ((middle + reach).floor() as usize).min(old - 1));
            let share: Vec<f64> = (first..=last).map(|place| (1.0 - (place as f64 - middle).abs() / reach).max(0.0)).collect();
            let all: f64 = share.iter().sum();
            (first, share.into_iter().map(|share| (share / all) as f32).collect())
        }).collect()
    };
    let light: Vec<[f64; 4]> = (0..256u32).map(|value| linear(value << 24 | value)).collect();
    let mut lines = Vec::with_capacity(columns * height);
    let across = shares(width, columns);
    for line in pixels.chunks_exact(width) {
        let line: Vec<[f32; 4]> = line.iter().map(|pixel| {
            let channel = |shift: u32| light[(pixel >> shift & 255) as usize];
            weighted([channel(16)[2], channel(8)[2], channel(0)[2], channel(24)[3]]).map(|channel| channel as f32)
        }).collect();
        lines.extend(across.iter().map(|(first, share)| mixture(share, line[*first..].iter())));
    }
    let pixels = shares(height, rows).iter().flat_map(|(first, share)| {
        let lines = &lines[first * columns..];
        (0..columns).map(move |column| mixture(share, lines[column..].iter().step_by(columns)))
    }).collect();
    Surface { window: Window([0; 4]), pixels }.encoded()
}

fn mixture<'a>(shares: &[f32], colors: impl Iterator<Item = &'a [f32; 4]>) -> [f32; 4] {
    shares.iter().zip(colors).fold([0.0; 4], |all, (share, color)| std::array::from_fn(|at| all[at] + share * color[at]))
}

/// A picture in linear light, with the alpha in all channels.
pub(super) struct Surface {
    pub window: Window,
    pixels: Vec<[f32; 4]>,
}

impl Surface {
    /// An empty picture of the pixels of a mask.
    pub fn new(mask: &Mask) -> Self { Self { window: mask.window, pixels: vec![[0.0; 4]; mask.pixels()] } }

    fn pixel(&mut self, x: i32, y: i32) -> &mut [f32; 4] {
        let width = self.window.width();
        &mut self.pixels[(y - self.window.0[1]) as usize * width + (x - self.window.0[0]) as usize]
    }

    /// Lay a color over a pixel.
    fn over(&mut self, x: i32, y: i32, color: [f64; 4], cover: f64) {
        let pixel = self.pixel(x, y);
        let rest = 1.0 - color[3] * cover;
        *pixel = std::array::from_fn(|at| (color[at] * cover + f64::from(pixel[at]) * rest) as f32);
    }

    pub fn fill(&mut self, fill: &Fill, matrix: Matrix, clip: &Mask) {
        match fill {
            Fill::Solid(color) => {
                let color = weighted(*color);
                for (x, y, cover) in clip.each() { self.over(x, y, color, cover); }
            }
            Fill::Gradient(gradient, line) => {
                let (Some(back), Some(places)) = (inverse(matrix), gradient.places()) else { return };
                for (x, y, cover) in clip.each() {
                    let point = moved(back, [f64::from(x) + 0.5, f64::from(y) + 0.5]);
                    if let Some(color) = places(point).and_then(|place| line.at(place)) { self.over(x, y, color, cover); }
                }
            }
        }
    }

    /// Put a picture of the same window on this one, which is the backdrop.
    pub fn join(&mut self, source: &Self, mode: Mode) {
        for (backdrop, source) in self.pixels.iter_mut().zip(&source.pixels) {
            *backdrop = mode.mixed(source.map(f64::from), backdrop.map(f64::from)).map(|channel| channel as f32);
        }
    }

    pub fn lay(&mut self, above: &Self, clip: &Mask) {
        let [left, top, ..] = above.window.0;
        for (x, y, cover) in clip.each() {
            let color = above.pixels[(y - top) as usize * above.window.width() + (x - left) as usize];
            self.over(x, y, color.map(f64::from), cover);
        }
    }

    /// The pixels as the display takes them.
    pub fn encoded(self) -> Vec<u32> {
        self.pixels.iter().map(|pixel| {
            let [red, green, blue, alpha] = pixel.map(f64::from);
            if alpha <= 0.0 { return 0; }
            let whole = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
            whole(alpha) << 24 | whole(shown((red / alpha).min(1.0))) << 16 | whole(shown((green / alpha).min(1.0))) << 8 | whole(shown((blue / alpha).min(1.0)))
        }).collect()
    }
}

/// The way back, unless everything falls onto a line.
fn inverse([a, b, c, d, e, f]: Matrix) -> Option<Matrix> {
    let size = a * d - b * c;
    if !size.is_finite() || size.abs() <= NEARLY * a.hypot(b) * c.hypot(d) { return None; }
    let [a, b, c, d] = [d / size, -b / size, -c / size, a / size];
    Some([a, b, c, d, -(a * e + c * f), -(b * e + d * f)])
}

#[cfg(test)]
#[path = "font_color_paint_tests.rs"]
mod tests;
