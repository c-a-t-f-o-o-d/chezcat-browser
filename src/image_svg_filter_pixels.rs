//! Pixel operations of filter primitives on premultiplied 16-bit channels.
//! https://www.w3.org/TR/filter-effects-1/
use super::*;
use std::sync::OnceLock;

type Pixel = [u16; 4];
/// Red, green, blue and alpha between zero and one.
pub(super) type Color = [f32; 4];
/// Left, top, right and bottom in canvas pixels.
pub(super) type Area = [i64; 4];

const FULL: f32 = 65535.;
const TABLE: usize = 4096;

pub(super) struct Image {
    pub(super) pixels: Vec<Pixel>,
    pub(super) area: Area,
    pub(super) linear: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Edge {
    None,
    Duplicate,
    Wrap,
}

#[derive(Clone)]
pub(in super::super) enum Transfer {
    Identity,
    Table(Vec<f32>),
    Discrete(Vec<f32>),
    Linear(f32, f32),
    Gamma(f32, f32, f32),
}

#[derive(Clone, Copy)]
pub(super) enum Operator {
    Over,
    In,
    Out,
    Atop,
    Xor,
    Lighter,
    Arithmetic([f32; 4]),
}

pub(super) struct Kernel {
    pub(super) columns: usize,
    pub(super) rows: usize,
    pub(super) values: Vec<f32>,
    pub(super) divisor: f32,
    pub(super) bias: f32,
    pub(super) target: (usize, usize),
    pub(super) edge: Edge,
    pub(super) preserve_alpha: bool,
}

pub(super) fn unpack(pixel: Pixel) -> Color {
    pixel.map(|channel| f32::from(channel) / FULL)
}
/// Colors never exceed their alpha in premultiplied form.
pub(super) fn pack([r, g, b, a]: Color) -> Pixel {
    let a = a.clamp(0., 1.);
    [r, g, b, a].map(|channel| (channel.clamp(0., a) * FULL).round() as u16)
}
pub(super) fn straight([r, g, b, a]: Color) -> Color {
    if a <= 0. { [0.; 4] } else { [(r / a).min(1.), (g / a).min(1.), (b / a).min(1.), a] }
}
pub(super) fn premultiplied([r, g, b, a]: Color) -> Color {
    let a = a.clamp(0., 1.);
    [r.clamp(0., 1.) * a, g.clamp(0., 1.) * a, b.clamp(0., 1.) * a, a]
}

/// Convert a straight channel between sRGB and linear light.
pub(super) fn transfer(value: f32, linear: bool) -> f32 {
    if linear {
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    } else if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1. / 2.4) - 0.055
    }
}

/// A straight sRGB color in the wanted color space.
pub(super) fn color(argb: u32, alpha: f64, linear: bool) -> Color {
    let channel = |shift: u32| {
        let value = (argb >> shift & 255) as f32 / 255.;
        if linear { transfer(value, true) } else { value }
    };
    [channel(16), channel(8), channel(0), (argb >> 24) as f32 / 255. * alpha as f32]
}

fn table(linear: bool) -> &'static [f32] {
    static TABLES: [OnceLock<Vec<f32>>; 2] = [OnceLock::new(), OnceLock::new()];
    TABLES[usize::from(linear)].get_or_init(|| {
        (0..=TABLE + 1).map(|at| transfer((at as f32 / TABLE as f32).min(1.), linear)).collect()
    })
}

/// The working canvas of one filter with the shared work budget.
pub(super) struct Canvas<'w, 'c> {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) work: &'w mut Work<'c>,
}

impl Canvas<'_, '_> {
    fn count(&self) -> usize {
        self.width * self.height
    }
    /// Charge one simple pass over the canvas. It costs much less for each
    /// pixel than path coverage does.
    fn sweep(&mut self) -> ImageResult<()> {
        self.work.tick(self.count() / 8 + 1)
    }
    pub(super) fn whole(&self) -> Area {
        [0, 0, self.width as i64, self.height as i64]
    }
    fn inside(&self, area: Area) -> [usize; 4] {
        let [left, top, right, bottom] = area;
        let x = |value: i64| value.clamp(0, self.width as i64) as usize;
        let y = |value: i64| value.clamp(0, self.height as i64) as usize;
        [x(left), y(top), x(right), y(bottom)]
    }

    pub(super) fn blank(&mut self, area: Area, linear: bool) -> ImageResult<Image> {
        let count = self.count();
        self.work.filtered = self
            .work
            .filtered
            .checked_add(count)
            .filter(|&total| total <= MAX_FILTERED)
            .ok_or("SVG filter pixel budget reached (12 million).")?;
        self.sweep()?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).map_err(|_| "SVG filter memory is unavailable.")?;
        pixels.resize(count, [0; 4]);
        Ok(Image { pixels, area, linear })
    }
    pub(super) fn release(&mut self, image: Image) {
        self.work.filtered -= image.pixels.len();
    }
    pub(super) fn copy(&mut self, image: &Image) -> ImageResult<Image> {
        let mut out = self.blank(image.area, image.linear)?;
        out.pixels.copy_from_slice(&image.pixels);
        Ok(out)
    }

    pub(super) fn from_layer(&mut self, layer: &[u32]) -> ImageResult<Image> {
        let whole = self.whole();
        let mut out = self.blank(whole, false)?;
        for (target, &source) in out.pixels.iter_mut().zip(layer) {
            if source >> 24 != 0 {
                *target = pack(premultiplied(color(source, 1., false)));
            }
        }
        Ok(out)
    }
    pub(super) fn to_layer(&mut self, mut image: Image, layer: &mut [u32]) -> ImageResult<()> {
        self.convert(&mut image, false)?;
        for (target, &source) in layer.iter_mut().zip(&image.pixels) {
            let [r, g, b, a] = straight(unpack(source)).map(|channel| (channel * 255.).round() as u8);
            *target = if a == 0 { 0 } else { super::super::pixel(r, g, b, a) };
        }
        self.release(image);
        Ok(())
    }

    /// Change the color space of the stored pixels.
    pub(super) fn convert(&mut self, image: &mut Image, linear: bool) -> ImageResult<()> {
        if image.linear == linear {
            return Ok(());
        }
        let table = table(linear);
        self.sweep()?;
        for pixel in &mut image.pixels {
            if pixel[3] == 0 {
                continue;
            }
            let value = straight(unpack(*pixel));
            let map = |value: f32| {
                let at = value * TABLE as f32;
                let low = at as usize;
                table[low] + (table[low + 1] - table[low]) * (at - low as f32)
            };
            *pixel = pack(premultiplied([map(value[0]), map(value[1]), map(value[2]), value[3]]));
        }
        image.linear = linear;
        Ok(())
    }

    /// Clear everything outside a primitive's subregion.
    pub(super) fn clip(&mut self, image: &mut Image, area: Area) -> ImageResult<()> {
        let [left, top, right, bottom] = self.inside(area);
        self.sweep()?;
        for (y, row) in image.pixels.chunks_mut(self.width).enumerate() {
            if y < top || y >= bottom || left >= right {
                row.fill([0; 4]);
            } else {
                row[..left].fill([0; 4]);
                row[right..].fill([0; 4]);
            }
        }
        image.area = area;
        Ok(())
    }

    /// Change every pixel of an area on its own.
    pub(super) fn map(&mut self, image: &mut Image, change: impl Fn(Color) -> Color) -> ImageResult<()> {
        self.sweep()?;
        for pixel in &mut image.pixels {
            *pixel = pack(change(unpack(*pixel)));
        }
        Ok(())
    }
    pub(super) fn combine(&mut self, image: &mut Image, below: &Image, change: impl Fn(Color, Color) -> Color) -> ImageResult<()> {
        self.sweep()?;
        for (pixel, &other) in image.pixels.iter_mut().zip(&below.pixels) {
            *pixel = pack(change(unpack(*pixel), unpack(other)));
        }
        Ok(())
    }
    pub(super) fn generate(&mut self, image: &mut Image, cost: usize, mut value: impl FnMut(usize, usize) -> Color) -> ImageResult<()> {
        let [left, top, right, bottom] = self.inside(image.area);
        for y in top..bottom {
            self.work.tick((right.saturating_sub(left)).saturating_mul(cost))?;
            for x in left..right {
                image.pixels[y * self.width + x] = pack(value(x, y));
            }
        }
        Ok(())
    }

    pub(super) fn offset(&mut self, image: &Image, dx: f64, dy: f64) -> ImageResult<Image> {
        let whole = self.whole();
        let mut out = self.blank(whole, image.linear)?;
        let part = |value: f64| {
            let near = value.round();
            let value = if (value - near).abs() < 1e-3 { near } else { value };
            let value = value.clamp(-1e6, 1e6);
            (value.floor() as i64, (value - value.floor()) as f32)
        };
        let ((shift_x, fx), (shift_y, fy)) = (part(dx), part(dy));
        let (width, height) = (self.width as i64, self.height as i64);
        let at = |x: i64, y: i64| {
            if (0..width).contains(&x) && (0..height).contains(&y) { image.pixels[(y * width + x) as usize] } else { [0; 4] }
        };
        self.sweep()?;
        for (index, target) in out.pixels.iter_mut().enumerate() {
            let (x, y) = (index as i64 % width - shift_x, index as i64 / width - shift_y);
            if fx == 0. && fy == 0. {
                *target = at(x, y);
                continue;
            }
            let mut sum = [0.; 4];
            for (pixel, weight) in [
                (at(x, y), (1. - fx) * (1. - fy)),
                (at(x - 1, y), fx * (1. - fy)),
                (at(x, y - 1), (1. - fx) * fy),
                (at(x - 1, y - 1), fx * fy),
            ] {
                for (sum, value) in sum.iter_mut().zip(unpack(pixel)) {
                    *sum += value * weight;
                }
            }
            *target = pack(sum);
        }
        Ok(out)
    }

    pub(super) fn blur(&mut self, image: &mut Image, sigma: (f64, f64), edge: Edge) -> ImageResult<()> {
        let [left, top, right, bottom] = self.inside(if edge == Edge::None { self.whole() } else { image.area });
        if left >= right || top >= bottom {
            return Ok(());
        }
        let limit = 4. * (self.width + self.height) as f64;
        for (vertical, sigma) in [(false, sigma.0.min(limit)), (true, sigma.1.min(limit))] {
            if !(sigma > 0.) {
                continue;
            }
            let (lines, length) = if vertical { (left..right, bottom - top) } else { (top..bottom, right - left) };
            let mut line = vec![[0f32; 4]; length];
            let mut scratch = line.clone();
            for at in lines {
                self.work.tick(length)?;
                let position = |step: usize| if vertical { (top + step) * self.width + at } else { at * self.width + left + step };
                let mut empty = true;
                for (step, value) in line.iter_mut().enumerate() {
                    let pixel = image.pixels[position(step)];
                    empty &= pixel == [0; 4];
                    *value = unpack(pixel);
                }
                if empty {
                    continue;
                }
                blur_line(&mut line, &mut scratch, sigma, edge, self.work)?;
                for (step, value) in line.iter().enumerate() {
                    image.pixels[position(step)] = pack(*value);
                }
            }
        }
        Ok(())
    }

    /// The largest or smallest channel values within a rectangle.
    pub(super) fn morphology(&mut self, image: &mut Image, (rx, ry): (usize, usize), dilate: bool) -> ImageResult<()> {
        for (vertical, radius) in [(false, rx), (true, ry)] {
            if radius == 0 {
                continue;
            }
            let (lines, length) = if vertical { (self.width, self.height) } else { (self.height, self.width) };
            let radius = radius.min(length);
            // Transparent pixels surround the canvas.
            let mut line = vec![0u16; length + 2 * radius];
            let mut queue = std::collections::VecDeque::<usize>::new();
            for at in 0..lines {
                self.work.tick(length * 4)?;
                let position = |step: usize| if vertical { step * self.width + at } else { at * self.width + step };
                for channel in 0..4 {
                    for step in 0..length {
                        line[radius + step] = image.pixels[position(step)][channel];
                    }
                    queue.clear();
                    for end in 0..line.len() {
                        while queue.back().is_some_and(|&last| if dilate { line[last] <= line[end] } else { line[last] >= line[end] }) {
                            queue.pop_back();
                        }
                        queue.push_back(end);
                        if queue.front().is_some_and(|&first| first + 2 * radius < end) {
                            queue.pop_front();
                        }
                        if end >= 2 * radius {
                            image.pixels[position(end - 2 * radius)][channel] = line[queue[0]];
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn tile(&mut self, image: &Image, area: Area) -> ImageResult<Image> {
        let mut out = self.blank(area, image.linear)?;
        let [left, top, right, bottom] = image.area;
        let (width, height) = (right - left, bottom - top);
        if width <= 0 || height <= 0 {
            return Ok(out);
        }
        let [x0, y0, x1, y1] = self.inside(area);
        self.sweep()?;
        for y in y0..y1 {
            let from = top + (y as i64 - top).rem_euclid(height);
            for x in x0..x1 {
                let at = left + (x as i64 - left).rem_euclid(width);
                if (0..self.width as i64).contains(&at) && (0..self.height as i64).contains(&from) {
                    out.pixels[y * self.width + x] = image.pixels[from as usize * self.width + at as usize];
                }
            }
        }
        Ok(out)
    }

    pub(super) fn convolve(&mut self, image: &Image, kernel: &Kernel) -> ImageResult<Image> {
        let whole = self.whole();
        let mut out = self.blank(whole, image.linear)?;
        let [left, top, right, bottom] = self.inside(image.area).map(|value| value as i64);
        if left >= right || top >= bottom {
            return Ok(out);
        }
        let fetch = |x: i64, y: i64| {
            let (x, y) = match kernel.edge {
                Edge::None if !(left..right).contains(&x) || !(top..bottom).contains(&y) => return [0.; 4],
                Edge::None => (x, y),
                Edge::Duplicate => (x.clamp(left, right - 1), y.clamp(top, bottom - 1)),
                Edge::Wrap => (left + (x - left).rem_euclid(right - left), top + (y - top).rem_euclid(bottom - top)),
            };
            let value = unpack(image.pixels[y as usize * self.width + x as usize]);
            if kernel.preserve_alpha { straight(value) } else { value }
        };
        for (index, target) in out.pixels.iter_mut().enumerate() {
            if index % self.width == 0 {
                self.work.tick(self.width.saturating_mul(kernel.values.len()))?;
            }
            let (x, y) = ((index % self.width) as i64, (index / self.width) as i64);
            let mut sum = [0f32; 4];
            for row in 0..kernel.rows {
                for column in 0..kernel.columns {
                    // The kernel is applied rotated by half a turn.
                    let weight = kernel.values[(kernel.rows - 1 - row) * kernel.columns + kernel.columns - 1 - column];
                    let value = fetch(x - kernel.target.0 as i64 + column as i64, y - kernel.target.1 as i64 + row as i64);
                    for (sum, value) in sum.iter_mut().zip(value) {
                        *sum += value * weight;
                    }
                }
            }
            let alpha = f32::from(image.pixels[index][3]) / FULL;
            let bias = kernel.bias * if kernel.preserve_alpha { 1. } else { alpha };
            let value = sum.map(|sum| sum / kernel.divisor + bias);
            *target = pack(if kernel.preserve_alpha { premultiplied([value[0], value[1], value[2], alpha]) } else { value });
        }
        Ok(out)
    }

    pub(super) fn displace(&mut self, image: &Image, map: &Image, scale: (f64, f64), channels: (usize, usize)) -> ImageResult<Image> {
        let whole = self.whole();
        let mut out = self.blank(whole, image.linear)?;
        self.sweep()?;
        for (index, target) in out.pixels.iter_mut().enumerate() {
            let shift = straight(unpack(map.pixels[index]));
            let x = (index % self.width) as f64 + 0.5 + scale.0 * (f64::from(shift[channels.0]) - 0.5);
            let y = (index / self.width) as f64 + 0.5 + scale.1 * (f64::from(shift[channels.1]) - 0.5);
            if x >= 0. && y >= 0. && x < self.width as f64 && y < self.height as f64 {
                *target = image.pixels[y as usize * self.width + x as usize];
            }
        }
        Ok(out)
    }
}

fn blur_line(line: &mut Vec<Color>, scratch: &mut Vec<Color>, sigma: f64, edge: Edge, work: &mut Work<'_>) -> ImageResult<()> {
    let length = line.len() as i64;
    let read = |line: &[Color], at: i64| match edge {
        _ if (0..length).contains(&at) => line[at as usize],
        Edge::None => [0.; 4],
        Edge::Duplicate => line[at.clamp(0, length - 1) as usize],
        Edge::Wrap => line[at.rem_euclid(length) as usize],
    };
    if sigma < 2. {
        // Small deviations use sampled Gaussian weights.
        let radius = (sigma * 3.).ceil() as i64;
        let weights: Vec<f64> = (0..=radius).map(|step| (-((step * step) as f64) / (2. * sigma * sigma)).exp()).collect();
        let total = weights[0] + 2. * weights[1..].iter().sum::<f64>();
        work.tick(line.len() * weights.len())?;
        for (at, target) in scratch.iter_mut().enumerate() {
            let mut sum = [0f64; 4];
            for step in -radius..=radius {
                let weight = weights[step.unsigned_abs() as usize];
                for (sum, value) in sum.iter_mut().zip(read(line, at as i64 + step)) {
                    *sum += f64::from(value) * weight;
                }
            }
            *target = sum.map(|sum| (sum / total) as f32);
        }
        std::mem::swap(line, scratch);
        return Ok(());
    }
    // Three box blurs approximate larger ones, as the specification defines.
    let size = (sigma * 3. * std::f64::consts::TAU.sqrt() / 4. + 0.5).floor() as i64;
    let half = size / 2;
    let boxes = if size % 2 == 1 { [(half, half); 3] } else { [(half, half - 1), (half - 1, half), (half, half)] };
    for (before, after) in boxes {
        work.tick(line.len() / 4 + if edge == Edge::None { 0 } else { (before + after) as usize })?;
        let width = (before + after + 1) as f64;
        let mut sum = [0f64; 4];
        let first = if edge == Edge::None { 0..=after.min(length - 1) } else { -before..=after };
        for at in first {
            for (sum, value) in sum.iter_mut().zip(read(line, at)) {
                *sum += f64::from(value);
            }
        }
        for (at, target) in scratch.iter_mut().enumerate() {
            *target = sum.map(|sum| (sum / width) as f32);
            let next = read(line, at as i64 + after + 1);
            let last = read(line, at as i64 - before);
            for ((sum, next), last) in sum.iter_mut().zip(next).zip(last) {
                *sum += f64::from(next) - f64::from(last);
            }
        }
        std::mem::swap(line, scratch);
    }
    Ok(())
}

pub(super) fn composite(operator: Operator, source: Color, below: Color) -> Color {
    let (sa, ba) = (source[3], below[3]);
    let (fs, fb) = match operator {
        Operator::Over => (1., 1. - sa),
        Operator::In => (ba, 0.),
        Operator::Out => (1. - ba, 0.),
        Operator::Atop => (ba, 1. - sa),
        Operator::Xor => (1. - ba, 1. - sa),
        Operator::Lighter => (1., 1.),
        Operator::Arithmetic([k1, k2, k3, k4]) => {
            return std::array::from_fn(|at| (k1 * source[at] * below[at] + k2 * source[at] + k3 * below[at] + k4).clamp(0., 1.));
        }
    };
    std::array::from_fn(|at| (source[at] * fs + below[at] * fb).min(1.))
}

/// Apply a 5 by 4 matrix in row order to a premultiplied color.
pub(super) fn matrix(values: &[f32; 20], color: Color) -> Color {
    let color = straight(color);
    premultiplied(std::array::from_fn(|row| {
        let row = &values[row * 5..row * 5 + 5];
        row[0] * color[0] + row[1] * color[1] + row[2] * color[2] + row[3] * color[3] + row[4]
    }))
}

impl Transfer {
    pub(super) fn apply(&self, value: f32) -> f32 {
        let value = match self {
            Self::Identity => value,
            Self::Linear(slope, intercept) => slope * value + intercept,
            Self::Gamma(amplitude, exponent, offset) => amplitude * value.powf(*exponent) + offset,
            Self::Table(list) if list.len() == 1 => list[0],
            Self::Table(list) => {
                let at = value * (list.len() - 1) as f32;
                let low = (at as usize).min(list.len() - 2);
                list[low] + (at - low as f32) * (list[low + 1] - list[low])
            }
            Self::Discrete(list) => list[((value * list.len() as f32) as usize).min(list.len() - 1)],
        };
        if value.is_nan() { 0. } else { value.clamp(0., 1.) }
    }
}
