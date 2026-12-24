//! Procedural noise and lighting for filter primitives.
//! https://www.w3.org/TR/filter-effects-1/#feTurbulenceElement
use super::pixels::Color;

const LATTICE: usize = 256;
const ORIGIN: f64 = 4096.;

/// Gradient noise with the lattice and random sequence of the specification.
pub(super) struct Noise {
    lattice: Vec<usize>,
    gradients: [Vec<(f64, f64)>; 4],
}

/// Lattice periods and wrap limits that make tile edges meet.
#[derive(Clone, Copy)]
struct Stitch {
    width: i64,
    height: i64,
    wrap_x: i64,
    wrap_y: i64,
}

pub(super) struct Turbulence {
    pub(super) frequency: (f64, f64),
    pub(super) octaves: u32,
    pub(super) seed: f64,
    pub(super) fractal: bool,
    /// Left, top, width and height of the tile in user space.
    pub(super) stitch: Option<[f64; 4]>,
}

impl Noise {
    pub(super) fn new(seed: f64) -> Self {
        const MODULUS: i64 = 2_147_483_647;
        let mut seed = seed.trunc().clamp(-1e15, 1e15) as i64;
        if seed <= 0 {
            seed = -(seed % (MODULUS - 1)) + 1;
        }
        let mut seed = seed.min(MODULUS - 1);
        // The minimal standard generator with multiplier 7^5.
        let mut random = || {
            seed = seed * 16_807 % MODULUS;
            seed as usize
        };
        let mut gradients: [Vec<(f64, f64)>; 4] = std::array::from_fn(|_| {
            (0..LATTICE)
                .map(|_| {
                    let mut part = || (random() % (2 * LATTICE)) as f64 / LATTICE as f64 - 1.;
                    let (x, y) = (part(), part());
                    let length = x.hypot(y);
                    if length > 0. { (x / length, y / length) } else { (0., 0.) }
                })
                .collect()
        });
        let mut lattice: Vec<usize> = (0..LATTICE).collect();
        for at in (1..LATTICE).rev() {
            lattice.swap(at, random() % LATTICE);
        }
        // Sums of two indexes stay inside the doubled tables.
        lattice.extend_from_within(..);
        lattice.extend_from_within(..2);
        for list in &mut gradients {
            list.extend_from_within(..);
            list.extend_from_within(..2);
        }
        Self { lattice, gradients }
    }

    fn sample(&self, channel: usize, x: f64, y: f64, stitch: Option<Stitch>) -> f64 {
        let (x, y) = (x + ORIGIN, y + ORIGIN);
        let (mut x0, mut y0) = (x.floor() as i64, y.floor() as i64);
        let (mut x1, mut y1) = (x0 + 1, y0 + 1);
        let (rx, ry) = (x - x.floor(), y - y.floor());
        if let Some(stitch) = stitch {
            for value in [&mut x0, &mut x1] {
                if *value >= stitch.wrap_x {
                    *value -= stitch.width;
                }
            }
            for value in [&mut y0, &mut y1] {
                if *value >= stitch.wrap_y {
                    *value -= stitch.height;
                }
            }
        }
        let cell = |value: i64| value.rem_euclid(LATTICE as i64) as usize;
        let (x0, x1, y0, y1) = (cell(x0), cell(x1), cell(y0), cell(y1));
        let (i, j) = (self.lattice[x0], self.lattice[x1]);
        let dot = |at: usize, x: f64, y: f64| {
            let (gx, gy) = self.gradients[channel][at];
            x * gx + y * gy
        };
        let ease = |t: f64| t * t * (3. - 2. * t);
        let mix = |t: f64, a: f64, b: f64| a + t * (b - a);
        let (sx, sy) = (ease(rx), ease(ry));
        let top = mix(sx, dot(self.lattice[i + y0], rx, ry), dot(self.lattice[j + y0], rx - 1., ry));
        let bottom = mix(sx, dot(self.lattice[i + y1], rx, ry - 1.), dot(self.lattice[j + y1], rx - 1., ry - 1.));
        mix(sy, top, bottom)
    }
}

impl Turbulence {
    /// Frequencies that repeat within the tile, with the lattice wrap.
    fn stitched(&self) -> ((f64, f64), Option<Stitch>) {
        let Some([left, top, width, height]) = self.stitch else {
            return (self.frequency, None);
        };
        let fit = |frequency: f64, size: f64| {
            if frequency == 0. {
                return 0.;
            }
            let (low, high) = ((size * frequency).floor() / size, (size * frequency).ceil() / size);
            if low > 0. && frequency / low < high / frequency { low } else { high }
        };
        let (fx, fy) = (fit(self.frequency.0, width), fit(self.frequency.1, height));
        let period = |size: f64, frequency: f64| (size * frequency + 0.5) as i64;
        let (columns, rows) = (period(width, fx), period(height, fy));
        let stitch = Stitch {
            width: columns,
            height: rows,
            wrap_x: (left * fx + ORIGIN) as i64 + columns,
            wrap_y: (top * fy + ORIGIN) as i64 + rows,
        };
        ((fx, fy), Some(stitch))
    }

    /// A function from user space to straight color channels.
    pub(super) fn sampler(&self) -> impl Fn(f64, f64) -> Color + '_ {
        let noise = Noise::new(self.seed);
        let (frequency, stitch) = self.stitched();
        move |x, y| {
            std::array::from_fn(|channel| {
                let (mut x, mut y) = (x * frequency.0, y * frequency.1);
                let mut stitch = stitch;
                let (mut sum, mut ratio) = (0., 1.);
                for _ in 0..self.octaves {
                    let value = noise.sample(channel, x, y, stitch);
                    let value = if self.fractal { value } else { value.abs() };
                    sum += value / ratio;
                    (x, y, ratio) = (x * 2., y * 2., ratio * 2.);
                    if let Some(stitch) = &mut stitch {
                        stitch.width *= 2;
                        stitch.height *= 2;
                        stitch.wrap_x = 2 * stitch.wrap_x - ORIGIN as i64;
                        stitch.wrap_y = 2 * stitch.wrap_y - ORIGIN as i64;
                    }
                }
                (if self.fractal { (sum + 1.) / 2. } else { sum }).clamp(0., 1.) as f32
            })
        }
    }
}

type Vector = [f64; 3];

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn normalized(v: Vector) -> Vector {
    let length = dot(v, v).sqrt();
    if length > 0. { v.map(|part| part / length) } else { v }
}

pub(super) enum Source {
    /// The unit vector toward the light.
    Distant(Vector),
    Point(Vector),
    Spot { at: Vector, axis: Vector, exponent: f64, cone: Option<f64> },
}

pub(super) struct Lighting {
    pub(super) source: Source,
    /// Height in canvas pixels of a fully opaque pixel.
    pub(super) height: f64,
    pub(super) constant: f64,
    /// The exponent of specular lighting. None is diffuse.
    pub(super) shine: Option<f64>,
    pub(super) color: Color,
}

/// The surface normal at a pixel from the alpha values around it. Edges use
/// the neighbors that exist, as the specification defines.
pub(super) fn normal(alpha: impl Fn(i64, i64) -> f64, x: i64, y: i64, area: [i64; 4], height: f64) -> Vector {
    let [left, top, right, bottom] = area;
    let slope = |along: (i64, i64), across: (i64, i64), before: bool, after: bool, side: [bool; 2]| {
        let mut total = 0.;
        let mut weights = 0.;
        for (offset, weight, present) in [(-1, 1., side[0]), (0, 2., true), (1, 1., side[1])] {
            if !present {
                continue;
            }
            let at = |step: i64| alpha(x + along.0 * step + across.0 * offset, y + along.1 * step + across.1 * offset);
            let high = at(i64::from(after));
            let low = at(-i64::from(before));
            total += weight * (high - low);
            weights += weight;
        }
        let span = f64::from(u8::from(before) + u8::from(after));
        if span == 0. { 0. } else { 2. * total / (weights * span) }
    };
    let (west, east, north, south) = (x > left, x + 1 < right, y > top, y + 1 < bottom);
    normalized([
        -height * slope((1, 0), (0, 1), west, east, [north, south]),
        -height * slope((0, 1), (1, 0), north, south, [west, east]),
        1.,
    ])
}

impl Lighting {
    /// The premultiplied light that a pixel reflects.
    pub(super) fn shade(&self, normal: Vector, x: f64, y: f64, alpha: f64) -> Color {
        let z = alpha * self.height;
        let toward = |at: Vector| normalized([at[0] - x, at[1] - y, at[2] - z]);
        let (light, strength) = match &self.source {
            Source::Distant(light) => (*light, 1.),
            Source::Point(at) => (toward(*at), 1.),
            Source::Spot { at, axis, exponent, cone } => {
                let light = toward(*at);
                let facing = -dot(light, *axis);
                let lit = facing > 0. && cone.is_none_or(|cosine| facing >= cosine);
                (light, if lit { facing.powf(*exponent) } else { 0. })
            }
        };
        let amount = match self.shine {
            None => self.constant * dot(normal, light),
            Some(exponent) => {
                let half = normalized([light[0], light[1], light[2] + 1.]);
                self.constant * dot(normal, half).max(0.).powf(exponent)
            }
        };
        let amount = (amount.max(0.) * strength) as f32;
        let [r, g, b, _] = self.color.map(|channel| (channel * amount).min(1.));
        [r, g, b, if self.shine.is_some() { r.max(g).max(b) } else { 1. }]
    }
}
