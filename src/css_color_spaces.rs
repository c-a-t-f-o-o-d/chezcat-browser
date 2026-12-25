//! Colors with their color space, and the change from one space to another.
//! Values outside of the range of a space are kept.
//! https://www.w3.org/TR/css-color-4/

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Space {
    Srgb,
    SrgbLinear,
    DisplayP3,
    DisplayP3Linear,
    A98,
    ProPhoto,
    Rec2020,
    XyzD65,
    XyzD50,
    Lab,
    Oklab,
    /// Saturation and lightness are percentages, as are whiteness and
    /// blackness. Every hue is in degrees.
    Hsl,
    Hwb,
    Lch,
    Oklch,
}

/// The way from one hue to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HuePath {
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

/// What a component stands for. Components of the same meaning stay missing
/// when a color changes its space.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Meaning {
    Red,
    Green,
    Blue,
    Lightness,
    Colorfulness,
    Hue,
    OpponentA,
    OpponentB,
    Other,
}

type Triple = [f64; 3];
type Matrix = [Triple; 3];

/// A color. A component without a value is missing, which is not the same as
/// zero when colors are mixed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wide {
    pub(super) space: Space,
    pub(super) parts: [Option<f64>; 3],
    pub(super) alpha: Option<f64>,
}

const fn multiply(matrix: &Matrix, [x, y, z]: Triple) -> Triple {
    let [a, b, c] = *matrix;
    [a[0] * x + a[1] * y + a[2] * z, b[0] * x + b[1] * y + b[2] * z, c[0] * x + c[1] * y + c[2] * z]
}

const fn inverse(m: &Matrix) -> Matrix {
    /// The part of the matrix without one row and one column.
    const fn minor(m: &Matrix, row: usize, column: usize) -> f64 {
        let (r, s) = ((row + 1) % 3, (row + 2) % 3);
        let (c, d) = ((column + 1) % 3, (column + 2) % 3);
        m[r][c] * m[s][d] - m[r][d] * m[s][c]
    }
    let whole = m[0][0] * minor(m, 0, 0) + m[0][1] * minor(m, 0, 1) + m[0][2] * minor(m, 0, 2);
    let mut out = [[0.; 3]; 3];
    let mut row = 0;
    while row < 3 {
        let mut column = 0;
        while column < 3 {
            out[row][column] = minor(m, column, row) / whole;
            column += 1;
        }
        row += 1;
    }
    out
}

const D50_TO_D65: Matrix = [
    [0.955473421488075, -0.02309845494876471, 0.06325924320057072],
    [-0.0283697093338637, 1.0099953980813041, 0.021041441191917323],
    [0.012314014864481998, -0.020507649298898964, 1.330365926242124],
];
const D65_TO_SRGB: Matrix = [
    [12831. / 3959., -329. / 214., -1974. / 3959.],
    [-851781. / 878810., 1648619. / 878810., 36519. / 878810.],
    [705. / 12673., -2585. / 12673., 705. / 667.],
];
const P3_TO_D65: Matrix = [
    [608311. / 1250200., 189793. / 714400., 198249. / 1000160.],
    [35783. / 156275., 247089. / 357200., 198249. / 2500400.],
    [0., 32229. / 714400., 5220557. / 5000800.],
];
const A98_TO_D65: Matrix = [
    [573536. / 994567., 263643. / 1420810., 187206. / 994567.],
    [591459. / 1989134., 6239551. / 9945670., 374412. / 4972835.],
    [53769. / 1989134., 351524. / 4972835., 4929758. / 4972835.],
];
const PROPHOTO_TO_D50: Matrix = [
    [0.7977666449006423, 0.13518129740053308, 0.0313477341283922],
    [0.2880748288194013, 0.711835234241873, 0.00008993693872564],
    [0., 0., 0.8251046025104602],
];
const REC2020_TO_D65: Matrix = [
    [63426534. / 99577255., 20160776. / 139408157., 47086771. / 278816314.],
    [26158966. / 99577255., 472592308. / 697040785., 8267143. / 139408157.],
    [0., 19567812. / 697040785., 295819943. / 278816314.],
];
/// The responses of the cones, as cube roots, from Oklab.
const OKLAB_TO_CONES: Matrix = [
    [1., 0.3963377773761749, 0.2158037573099136],
    [1., -0.1055613458156586, -0.0638541728258133],
    [1., -0.0894841775298119, -1.2914855480194092],
];
const CONES_TO_SRGB: Matrix = [
    [4.0767416360759583, -3.3077115392580629, 0.2309699031821043],
    [-1.2684379732850315, 2.6097573492876882, -0.341319376002657],
    [-0.0041960761386756, -0.7034186179359362, 1.7076146940746117],
];
const D65_TO_D50: Matrix = inverse(&D50_TO_D65);
const SRGB_TO_D65: Matrix = inverse(&D65_TO_SRGB);
const D65_TO_P3: Matrix = inverse(&P3_TO_D65);
const D65_TO_A98: Matrix = inverse(&A98_TO_D65);
const D50_TO_PROPHOTO: Matrix = inverse(&PROPHOTO_TO_D50);
const D65_TO_REC2020: Matrix = inverse(&REC2020_TO_D65);
const CONES_TO_OKLAB: Matrix = inverse(&OKLAB_TO_CONES);
const SRGB_TO_CONES: Matrix = inverse(&CONES_TO_SRGB);
/// The white of D50.
const WHITE: Triple = [0.3457 / 0.3585, 1., (1. - 0.3457 - 0.3585) / 0.3585];
const EPSILON: f64 = 216. / 24389.;
const KAPPA: f64 = 24389. / 27.;

/// Apply a curve that is the same on both sides of zero.
fn signed(value: Triple, curve: impl Fn(f64) -> f64) -> Triple {
    value.map(|value| curve(value.abs()).copysign(value))
}

fn decoded(value: Triple) -> Triple {
    signed(value, |value| if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) })
}

fn encoded(value: Triple) -> Triple {
    signed(value, |value| if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1. / 2.4) - 0.055 })
}

fn from_polar([lightness, chroma, hue]: Triple) -> Triple {
    let (sin, cos) = hue.to_radians().sin_cos();
    [lightness, chroma * cos, chroma * sin]
}

fn to_polar([lightness, a, b]: Triple) -> Triple {
    [lightness, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.)]
}

/// sRGB of a hue at full saturation and half lightness.
fn pure(hue: f64) -> Triple {
    [0., 8., 4.].map(|offset: f64| {
        let k = (offset + hue / 30.).rem_euclid(12.);
        0.5 - 0.5 * (k - 3.).min(9. - k).clamp(-1., 1.)
    })
}

/// Hue, saturation and lightness of an sRGB color. A color outside of the
/// range can have a saturation above 100.
fn to_hsl(color: Triple) -> Triple {
    let [red, green, blue] = color;
    let (high, low) = (red.max(green).max(blue), red.min(green).min(blue));
    let (range, lightness) = (high - low, (high + low) / 2.);
    if range == 0. {
        return [0., 0., lightness * 100.];
    }
    let hue = 60. * if high == red {
        (green - blue) / range
    } else if high == green {
        (blue - red) / range + 2.
    } else {
        (red - green) / range + 4.
    };
    let room = lightness.min(1. - lightness);
    let saturation = if room == 0. { 0. } else { (high - lightness) / room };
    // A negative saturation is the opposite hue.
    let hue = if saturation < 0. { hue + 180. } else { hue };
    [hue.rem_euclid(360.), saturation.abs() * 100., lightness * 100.]
}

/// The color in sRGB with its curve, for the spaces that are a form of it.
fn to_srgb(space: Space, value: Triple) -> Option<Triple> {
    let [hue, second, third] = value;
    Some(match space {
        Space::Srgb => value,
        Space::Hsl => {
            let (saturation, lightness) = (second / 100., third / 100.);
            let chroma = 2. * saturation * lightness.min(1. - lightness);
            pure(hue).map(|value| lightness + chroma * (value - 0.5))
        }
        Space::Hwb => {
            let (white, black) = (second / 100., third / 100.);
            if white + black >= 1. {
                [white / (white + black); 3]
            } else {
                pure(hue).map(|value| value * (1. - white - black) + white)
            }
        }
        _ => return None,
    })
}

fn from_srgb(space: Space, value: Triple) -> Option<Triple> {
    Some(match space {
        Space::Srgb => value,
        Space::Hsl => to_hsl(value),
        Space::Hwb => {
            let [red, green, blue] = value;
            [to_hsl(value)[0], red.min(green).min(blue) * 100., (1. - red.max(green).max(blue)) * 100.]
        }
        _ => return None,
    })
}

/// Linear sRGB of a color.
fn to_linear(space: Space, value: Triple) -> Triple {
    let d65 = |value: Triple| multiply(&D65_TO_SRGB, value);
    let d50 = |value: Triple| d65(multiply(&D50_TO_D65, value));
    match space {
        Space::Srgb | Space::Hsl | Space::Hwb => decoded(to_srgb(space, value).unwrap_or(value)),
        Space::SrgbLinear => value,
        Space::DisplayP3 => d65(multiply(&P3_TO_D65, decoded(value))),
        Space::DisplayP3Linear => d65(multiply(&P3_TO_D65, value)),
        Space::A98 => d65(multiply(&A98_TO_D65, signed(value, |value| value.powf(563. / 256.)))),
        Space::ProPhoto => {
            let linear = signed(value, |value| if value <= 16. / 512. { value / 16. } else { value.powf(1.8) });
            d50(multiply(&PROPHOTO_TO_D50, linear))
        }
        Space::Rec2020 => d65(multiply(&REC2020_TO_D65, signed(value, |value| value.powf(2.4)))),
        Space::XyzD65 => d65(value),
        Space::XyzD50 => d50(value),
        Space::Lab => {
            let [lightness, a, b] = value;
            let y = (lightness + 16.) / 116.;
            let cube = |value: f64| if value.powi(3) > EPSILON { value.powi(3) } else { (116. * value - 16.) / KAPPA };
            let luminance = if lightness > KAPPA * EPSILON { y.powi(3) } else { lightness / KAPPA };
            d50([cube(a / 500. + y) * WHITE[0], luminance * WHITE[1], cube(y - b / 200.) * WHITE[2]])
        }
        Space::Oklab => multiply(&CONES_TO_SRGB, multiply(&OKLAB_TO_CONES, value).map(|value| value * value * value)),
        Space::Lch => to_linear(Space::Lab, from_polar(value)),
        Space::Oklch => to_linear(Space::Oklab, from_polar(value)),
    }
}

fn from_linear(space: Space, value: Triple) -> Triple {
    let d65 = || multiply(&SRGB_TO_D65, value);
    let d50 = || multiply(&D65_TO_D50, d65());
    match space {
        Space::Srgb | Space::Hsl | Space::Hwb => {
            let value = encoded(value);
            from_srgb(space, value).unwrap_or(value)
        }
        Space::SrgbLinear => value,
        Space::DisplayP3 => encoded(multiply(&D65_TO_P3, d65())),
        Space::DisplayP3Linear => multiply(&D65_TO_P3, d65()),
        Space::A98 => signed(multiply(&D65_TO_A98, d65()), |value| value.powf(256. / 563.)),
        Space::ProPhoto => {
            signed(multiply(&D50_TO_PROPHOTO, d50()), |value| if value >= 1. / 512. { value.powf(1. / 1.8) } else { value * 16. })
        }
        Space::Rec2020 => signed(multiply(&D65_TO_REC2020, d65()), |value| value.powf(1. / 2.4)),
        Space::XyzD65 => d65(),
        Space::XyzD50 => d50(),
        Space::Lab => {
            let [x, y, z] = d50();
            let root = |value: f64| if value > EPSILON { value.cbrt() } else { (KAPPA * value + 16.) / 116. };
            let (x, y, z) = (root(x / WHITE[0]), root(y / WHITE[1]), root(z / WHITE[2]));
            [116. * y - 16., 500. * (x - y), 200. * (y - z)]
        }
        Space::Oklab => multiply(&CONES_TO_OKLAB, multiply(&SRGB_TO_CONES, value).map(f64::cbrt)),
        Space::Lch => to_polar(from_linear(Space::Lab, value)),
        Space::Oklch => to_polar(from_linear(Space::Oklab, value)),
    }
}

fn converted(from: Space, to: Space, value: Triple) -> Triple {
    match (from, to) {
        _ if from == to => value,
        (Space::Lch, Space::Lab) | (Space::Oklch, Space::Oklab) => from_polar(value),
        (Space::Lab, Space::Lch) | (Space::Oklab, Space::Oklch) => to_polar(value),
        _ => to_srgb(from, value).and_then(|value| from_srgb(to, value)).unwrap_or_else(|| from_linear(to, to_linear(from, value))),
    }
}

impl Space {
    pub(super) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "lab" => Self::Lab,
            "oklab" => Self::Oklab,
            "hsl" => Self::Hsl,
            "hwb" => Self::Hwb,
            "lch" => Self::Lch,
            "oklch" => Self::Oklch,
            _ => return Self::predefined(name),
        })
    }

    /// The spaces of the function `color()`.
    pub(super) fn predefined(name: &str) -> Option<Self> {
        Some(match name {
            "srgb" => Self::Srgb,
            "srgb-linear" => Self::SrgbLinear,
            "display-p3" => Self::DisplayP3,
            "display-p3-linear" => Self::DisplayP3Linear,
            "a98-rgb" => Self::A98,
            "prophoto-rgb" => Self::ProPhoto,
            "rec2020" => Self::Rec2020,
            "xyz" | "xyz-d65" => Self::XyzD65,
            "xyz-d50" => Self::XyzD50,
            _ => return None,
        })
    }

    fn meanings(self) -> [Meaning; 3] {
        use Meaning::*;
        match self {
            Self::Lab | Self::Oklab => [Lightness, OpponentA, OpponentB],
            Self::Hsl => [Hue, Colorfulness, Lightness],
            Self::Hwb => [Hue, Other, Other],
            Self::Lch | Self::Oklch => [Lightness, Colorfulness, Hue],
            _ => [Red, Green, Blue],
        }
    }

    /// The names of the components, for relative colors.
    pub(super) fn channels(self) -> [&'static str; 4] {
        match self {
            Self::Lab | Self::Oklab => ["l", "a", "b", "alpha"],
            Self::Hsl => ["h", "s", "l", "alpha"],
            Self::Hwb => ["h", "w", "b", "alpha"],
            Self::Lch | Self::Oklch => ["l", "c", "h", "alpha"],
            Self::XyzD65 | Self::XyzD50 => ["x", "y", "z", "alpha"],
            _ => ["r", "g", "b", "alpha"],
        }
    }

    /// The place of the hue among the components.
    pub(super) fn hue(self) -> Option<usize> {
        self.meanings().iter().position(|meaning| *meaning == Meaning::Hue)
    }
}

impl Wide {
    pub(super) fn of(argb: u32) -> Self {
        let part = |shift: u32| Some(f64::from(argb >> shift & 255) / 255.);
        Self { space: Space::Srgb, parts: [part(16), part(8), part(0)], alpha: part(24) }
    }

    fn values(&self) -> Triple {
        self.parts.map(|part| part.unwrap_or(0.))
    }

    /// Straight sRGB as 0xAARRGGBB, limited per channel.
    pub(super) fn argb(&self) -> u32 {
        let byte = |value: f64| (value.clamp(0., 1.) * 255.).round() as u32;
        let [red, green, blue] = converted(self.space, Space::Srgb, self.values()).map(byte);
        byte(self.alpha.unwrap_or(0.)) << 24 | red << 16 | green << 8 | blue
    }

    /// The share of white light, from 0 for black to 1 for white.
    pub(super) fn luminance(&self) -> f64 {
        let linear = to_linear(self.space, self.values()).map(|value| value.clamp(0., 1.));
        multiply(&SRGB_TO_D65, linear)[1]
    }

    /// The same color in another space. Missing components stay missing where
    /// the new space has a component of the same meaning.
    /// https://www.w3.org/TR/css-color-4/#interpolation-missing
    pub(super) fn to(&self, space: Space) -> Self {
        if self.space == space {
            return *self;
        }
        let (old, new) = (self.space.meanings(), space.meanings());
        let shared = |meaning: &Meaning| *meaning != Meaning::Other && old.contains(meaning) && new.contains(meaning);
        // The components without a counterpart are missing together or not at all.
        let mut rest = old.iter().zip(&self.parts).filter(|(meaning, _)| !shared(meaning)).peekable();
        let rest = rest.peek().is_some() && rest.all(|(_, part)| part.is_none());
        let mut values = converted(self.space, space, self.values());
        let mut missing = [false; 3];
        for (missing, meaning) in missing.iter_mut().zip(&new) {
            *missing = if shared(meaning) {
                old.iter().zip(&self.parts).any(|(old, part)| old == meaning && part.is_none())
            } else {
                rest
            };
        }
        // The hue of a gray is the result of rounding.
        // https://www.w3.org/TR/css-color-4/#powerless
        let gray = |chroma: &mut f64, limit: f64| {
            let gray = *chroma <= limit;
            if gray {
                *chroma = 0.;
            }
            gray
        };
        match space {
            Space::Hsl => missing[0] |= gray(&mut values[1], 0.001),
            Space::Lch => missing[2] |= gray(&mut values[1], 0.0015),
            Space::Oklch => missing[2] |= gray(&mut values[1], 0.000004),
            Space::Hwb => missing[0] |= values[1] + values[2] >= 99.999,
            _ => {}
        }
        let mut parts = values.map(Some);
        for (part, missing) in parts.iter_mut().zip(missing) {
            if missing {
                *part = None;
            }
        }
        Self { space, parts, alpha: self.alpha }
    }

    /// A color between two others, where `progress` 0 is this color.
    /// https://www.w3.org/TR/css-color-4/#interpolation
    pub(super) fn mix(&self, other: &Self, space: Space, path: HuePath, progress: f64) -> Self {
        let (mut from, mut to) = (self.to(space), other.to(space));
        let share = |from: &mut Option<f64>, to: &mut Option<f64>| {
            if from.is_none() {
                *from = *to;
            }
            if to.is_none() {
                *to = *from;
            }
        };
        for (from, to) in from.parts.iter_mut().zip(&mut to.parts) {
            share(from, to);
        }
        share(&mut from.alpha, &mut to.alpha);
        let between = |from: f64, to: f64| from * (1. - progress) + to * progress;
        let alpha = from.alpha.zip(to.alpha).map(|(from, to)| between(from, to));
        // Colors without any alpha are mixed as they are.
        let (from_alpha, to_alpha) = (from.alpha.unwrap_or(1.), to.alpha.unwrap_or(1.));
        let whole = between(from_alpha, to_alpha);
        let mut parts = [None; 3];
        for (at, part) in parts.iter_mut().enumerate() {
            let Some((mut start, mut end)) = from.parts[at].zip(to.parts[at]) else { continue };
            if space.hue() == Some(at) {
                let turn = end - start;
                match path {
                    HuePath::Shorter if turn > 180. => start += 360.,
                    HuePath::Shorter if turn < -180. => end += 360.,
                    HuePath::Longer if 0. < turn && turn < 180. => start += 360.,
                    HuePath::Longer if -180. < turn && turn <= 0. => end += 360.,
                    HuePath::Increasing if turn < 0. => end += 360.,
                    HuePath::Decreasing if turn > 0. => start += 360.,
                    _ => {}
                }
                *part = Some(between(start, end).rem_euclid(360.));
            } else {
                let value = between(start * from_alpha, end * to_alpha);
                *part = Some(if whole == 0. { value } else { value / whole });
            }
        }
        Self { space, parts, alpha }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACES: [Space; 15] = [
        Space::Srgb, Space::SrgbLinear, Space::DisplayP3, Space::DisplayP3Linear, Space::A98, Space::ProPhoto, Space::Rec2020,
        Space::XyzD65, Space::XyzD50, Space::Lab, Space::Oklab, Space::Hsl, Space::Hwb, Space::Lch, Space::Oklch,
    ];

    #[test]
    fn color_spaces_lead_back_to_the_same_color() {
        for argb in [0xffff0000, 0xff123456, 0xfffedcba, 0xff808080, 0xff000000, 0xffffffff, 0x8000ff80, 0xff010203] {
            for first in SPACES {
                for second in SPACES {
                    let color = Wide::of(argb).to(first).to(second);
                    assert_eq!(color.argb(), argb, "{argb:08x} {first:?} {second:?}");
                }
            }
        }
        // A color outside of sRGB keeps its values.
        let green = Wide { space: Space::DisplayP3, parts: [Some(0.), Some(1.), Some(0.)], alpha: Some(1.) };
        for space in SPACES {
            let back = green.to(space).to(Space::DisplayP3);
            for (part, expected) in back.parts.iter().zip([0., 1., 0.]) {
                assert!((part.unwrap_or(0.) - expected).abs() < 1e-6, "{space:?} {back:?}");
            }
        }
    }

    #[test]
    fn color_spaces_keep_missing_components_of_the_same_meaning() {
        let color = |space, parts| Wide { space, parts, alpha: Some(1.) };
        let missing = |from: Wide, to: Space| from.to(to).parts.map(|part| part.is_none());
        // Both colors are examples of the standard.
        assert_eq!(missing(color(Space::Lab, [Some(50.), None, None]), Space::Lch), [false, true, true]);
        assert_eq!(missing(color(Space::Srgb, [None; 3]), Space::Oklab), [true; 3]);
        assert_eq!(missing(color(Space::Lch, [Some(50.), Some(0.02), None]), Space::Oklch), [false, false, true]);
        assert_eq!(missing(color(Space::DisplayP3, [Some(0.7), Some(0.5), None]), Space::Oklch), [false; 3]);
        assert_eq!(missing(color(Space::Srgb, [None, Some(0.5), None]), Space::XyzD65), [true, false, true]);
        assert_eq!(missing(color(Space::Hwb, [None, Some(20.), Some(20.)]), Space::Hsl), [true, false, false]);
        assert_eq!(missing(color(Space::Hwb, [Some(20.), None, None]), Space::Hsl), [false, true, true]);
        // Gray has no hue in any space.
        for (space, at) in [(Space::Hsl, 0), (Space::Hwb, 0), (Space::Lch, 2), (Space::Oklch, 2)] {
            let mut expected = [false; 3];
            expected[at] = true;
            assert_eq!(missing(Wide::of(0xff777777), space), expected, "{space:?}");
            assert_eq!(missing(Wide::of(0xff776677), space), [false; 3], "{space:?}");
        }
    }
}
