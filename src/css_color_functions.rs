//! Color functions beyond the RGB forms, converted to straight sRGB.
//! Colors outside the sRGB range are limited per channel.
//! https://www.w3.org/TR/css-color-4/
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ColorFunction {
    /// Straight sRGB as 0xAARRGGBB.
    Solid(u32),
    /// Syntax that may be valid but is not evaluated here.
    Unsupported,
}

#[derive(Clone, Copy)]
enum Field {
    Number(f64),
    Percent(f64),
    /// Degrees.
    Angle(f64),
    None,
}

fn field(text: &str) -> Option<Field> {
    if text == "none" {
        return Some(Field::None);
    }
    let end = translate::number_end(text)?;
    let value = text[..end].parse::<f64>().ok().filter(|value| value.is_finite())?;
    Some(match &text[end..] {
        "" => Field::Number(value),
        "%" => Field::Percent(value),
        "deg" => Field::Angle(value),
        "grad" => Field::Angle(value * 0.9),
        "rad" => Field::Angle(value.to_degrees()),
        "turn" => Field::Angle(value * 360.),
        _ => return None,
    })
}

impl Field {
    /// A number, or a percentage of a reference value.
    fn scaled(self, whole: f64) -> Option<f64> {
        match self {
            Self::Number(value) => Some(value),
            Self::Percent(value) => Some(value / 100. * whole),
            Self::None => Some(0.),
            Self::Angle(_) => None,
        }
    }
    fn hue(self) -> Option<f64> {
        match self {
            Self::Number(value) | Self::Angle(value) => Some(value.rem_euclid(360.)),
            Self::None => Some(0.),
            Self::Percent(_) => None,
        }
    }
    /// A share in which 100 is the whole, with or without a percent sign.
    fn share(self) -> Option<f64> {
        self.scaled(100.).map(|value| (value / 100.).clamp(0., 1.))
    }
}

type Triple = [f64; 3];
type Transform = [Triple; 3];

fn multiply(matrix: &Transform, [x, y, z]: Triple) -> Triple {
    matrix.map(|[a, b, c]| a * x + b * y + c * z)
}

const D50_TO_D65: Transform = [
    [0.955473421488075, -0.02309845494876471, 0.06325924320057072],
    [-0.0283697093338637, 1.0099953980813041, 0.021041441191917323],
    [0.012314014864481998, -0.020507649298898964, 1.330365926242124],
];
const D65_TO_SRGB: Transform = [
    [12831. / 3959., -329. / 214., -1974. / 3959.],
    [-851781. / 878810., 1648619. / 878810., 36519. / 878810.],
    [705. / 12673., -2585. / 12673., 705. / 667.],
];
const P3_TO_D65: Transform = [
    [608311. / 1250200., 189793. / 714400., 198249. / 1000160.],
    [35783. / 156275., 247089. / 357200., 198249. / 2500400.],
    [0., 32229. / 714400., 5220557. / 5000800.],
];
const A98_TO_D65: Transform = [
    [573536. / 994567., 263643. / 1420810., 187206. / 994567.],
    [591459. / 1989134., 6239551. / 9945670., 374412. / 4972835.],
    [53769. / 1989134., 351524. / 4972835., 4929758. / 4972835.],
];
const PROPHOTO_TO_D50: Transform = [
    [0.7977666449006423, 0.13518129740053308, 0.0313477341283922],
    [0.2880748288194013, 0.711835234241873, 0.00008993693872564],
    [0., 0., 0.8251046025104602],
];
const REC2020_TO_D65: Transform = [
    [63426534. / 99577255., 20160776. / 139408157., 47086771. / 278816314.],
    [26158966. / 99577255., 472592308. / 697040785., 8267143. / 139408157.],
    [0., 19567812. / 697040785., 295819943. / 278816314.],
];

/// Undo an odd-symmetric transfer function.
fn signed(value: f64, decode: impl Fn(f64) -> f64) -> f64 {
    decode(value.abs()).copysign(value)
}

fn decoded(value: f64) -> f64 {
    signed(value, |value| if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) })
}

fn encoded(value: f64) -> f64 {
    if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1. / 2.4) - 0.055 }
}

fn lab(lightness: f64, a: f64, b: f64) -> Triple {
    const EPSILON: f64 = 216. / 24389.;
    const KAPPA: f64 = 24389. / 27.;
    let y = (lightness + 16.) / 116.;
    let (x, z) = (a / 500. + y, y - b / 200.);
    let cube = |value: f64| if value.powi(3) > EPSILON { value.powi(3) } else { (116. * value - 16.) / KAPPA };
    let luminance = if lightness > KAPPA * EPSILON { y.powi(3) } else { lightness / KAPPA };
    let white = [0.3457 / 0.3585, 1., (1. - 0.3457 - 0.3585) / 0.3585];
    let xyz = [cube(x) * white[0], luminance * white[1], cube(z) * white[2]];
    multiply(&D65_TO_SRGB, multiply(&D50_TO_D65, xyz))
}

fn oklab(lightness: f64, a: f64, b: f64) -> Triple {
    let cone = [
        lightness + 0.3963377773761749 * a + 0.2158037573099136 * b,
        lightness - 0.1055613458156586 * a - 0.0638541728258133 * b,
        lightness - 0.0894841775298119 * a - 1.2914855480194092 * b,
    ].map(|value| value * value * value);
    multiply(&[
        [4.0767416360759583, -3.3077115392580629, 0.2309699031821043],
        [-1.2684379732850315, 2.6097573492876882, -0.341319376002657],
        [-0.0041960761386756, -0.7034186179359362, 1.7076146940746117],
    ], cone)
}

fn polar(chroma: f64, hue: f64) -> (f64, f64) {
    let (sin, cos) = hue.to_radians().sin_cos();
    (chroma * cos, chroma * sin)
}

/// Linear sRGB of a color in a predefined space.
fn predefined(space: &str, value: Triple) -> Option<Triple> {
    Some(match space {
        "srgb" => value.map(decoded),
        "srgb-linear" => value,
        "display-p3" => multiply(&D65_TO_SRGB, multiply(&P3_TO_D65, value.map(decoded))),
        "display-p3-linear" => multiply(&D65_TO_SRGB, multiply(&P3_TO_D65, value)),
        "a98-rgb" => {
            let linear = value.map(|value| signed(value, |value| value.powf(563. / 256.)));
            multiply(&D65_TO_SRGB, multiply(&A98_TO_D65, linear))
        }
        "prophoto-rgb" => {
            let linear = value.map(|value| signed(value, |value| if value <= 16. / 512. { value / 16. } else { value.powf(1.8) }));
            multiply(&D65_TO_SRGB, multiply(&D50_TO_D65, multiply(&PROPHOTO_TO_D50, linear)))
        }
        "rec2020" => {
            const ALPHA: f64 = 1.09929682680944;
            const BETA: f64 = 0.018053968510807;
            let linear = value.map(|value| signed(value, |value| {
                if value < BETA * 4.5 { value / 4.5 } else { ((value + ALPHA - 1.) / ALPHA).powf(1. / 0.45) }
            }));
            multiply(&D65_TO_SRGB, multiply(&REC2020_TO_D65, linear))
        }
        "xyz" | "xyz-d65" => multiply(&D65_TO_SRGB, value),
        "xyz-d50" => multiply(&D65_TO_SRGB, multiply(&D50_TO_D65, value)),
        _ => return None,
    })
}

/// sRGB of a hue at full saturation and half lightness.
fn pure(hue: f64) -> Triple {
    [0., 8., 4.].map(|offset: f64| {
        let k = (offset + hue / 30.).rem_euclid(12.);
        0.5 - 0.5 * (k - 3.).min(9. - k).clamp(-1., 1.)
    })
}

/// Encoded sRGB channels of the function with its three arguments.
fn channels(name: &str, space: &str, fields: [Field; 3], legacy: bool) -> Option<Triple> {
    let [a, b, c] = fields;
    if legacy {
        let percent = |field: &Field| matches!(field, Field::Percent(_));
        let number = |field: &Field| matches!(field, Field::Number(_));
        let valid = match name {
            "rgb" => fields.iter().all(percent) || fields.iter().all(number),
            "hsl" => !matches!(a, Field::None) && percent(&b) && percent(&c),
            _ => false,
        };
        if !valid {
            return None;
        }
    }
    Some(match name {
        "rgb" => [a.scaled(255.)? / 255., b.scaled(255.)? / 255., c.scaled(255.)? / 255.],
        "hsl" => {
            let (hue, saturation, lightness) = (a.hue()?, b.share()?, c.share()?);
            let chroma = saturation * (1. - (2. * lightness - 1.).abs());
            pure(hue).map(|value| lightness + chroma * (value - 0.5))
        }
        "hwb" => {
            let (hue, white, black) = (a.hue()?, b.share()?, c.share()?);
            if white + black >= 1. {
                [white / (white + black); 3]
            } else {
                pure(hue).map(|value| value * (1. - white - black) + white)
            }
        }
        "lab" | "lch" => {
            let lightness = a.scaled(100.)?.clamp(0., 100.);
            let (a, b) = if name == "lab" { (b.scaled(125.)?, c.scaled(125.)?) } else { polar(b.scaled(150.)?.max(0.), c.hue()?) };
            lab(lightness, a, b).map(encoded)
        }
        "oklab" | "oklch" => {
            let lightness = a.scaled(1.)?.clamp(0., 1.);
            let (a, b) = if name == "oklab" { (b.scaled(0.4)?, c.scaled(0.4)?) } else { polar(b.scaled(0.4)?.max(0.), c.hue()?) };
            oklab(lightness, a, b).map(encoded)
        }
        "color" => {
            let value = [a.scaled(1.)?, b.scaled(1.)?, c.scaled(1.)?];
            if space == "srgb" { value } else { predefined(space, value)?.map(encoded) }
        }
        _ => return None,
    })
}

/// Read one color function. None is invalid or no color function.
pub(crate) fn color_function(text: &str) -> Option<ColorFunction> {
    if text.len() > 2048 || !text.is_ascii() || text.contains('\x0b') {
        return None;
    }
    let text = text.trim_ascii().to_ascii_lowercase();
    let (name, body) = text.strip_suffix(')')?.split_once('(')?;
    let name = match name {
        "rgba" => "rgb",
        "hsla" => "hsl",
        "rgb" | "hsl" | "hwb" | "lab" | "lch" | "oklab" | "oklch" | "color" => name,
        "color-mix" | "light-dark" | "contrast-color" | "device-cmyk" => return Some(ColorFunction::Unsupported),
        _ => return None,
    };
    if body.contains('(') || body.split_ascii_whitespace().next() == Some("from") {
        let mut depth = 0i32;
        let balanced = body.bytes().all(|byte| {
            depth += i32::from(byte == b'(') - i32::from(byte == b')');
            depth >= 0
        });
        return (balanced && depth == 0).then_some(ColorFunction::Unsupported);
    }
    let legacy = body.contains(',');
    let mut space = "";
    let (values, alpha): (Vec<&str>, _) = if legacy {
        let mut parts: Vec<&str> = body.split(',').map(str::trim_ascii).collect();
        let alpha = if parts.len() == 4 { parts.pop() } else { None };
        (parts, alpha)
    } else {
        let (values, alpha) = body.split_once('/').map_or((body, None), |(values, alpha)| (values, Some(alpha.trim_ascii())));
        let mut values = values.split_ascii_whitespace();
        if name == "color" {
            space = values.next()?;
        }
        (values.take(4).collect(), alpha)
    };
    let values = <[&str; 3]>::try_from(values).ok()?;
    let fields = [field(values[0])?, field(values[1])?, field(values[2])?];
    let alpha = match alpha.map(field) {
        None => 1.,
        Some(Some(Field::None)) if legacy => return None,
        Some(alpha) => alpha?.scaled(1.)?.clamp(0., 1.),
    };
    let byte = |value: f64| (value.clamp(0., 1.) * 255.).round() as u32;
    let [red, green, blue] = channels(name, space, fields, legacy)?.map(byte);
    Some(ColorFunction::Solid(byte(alpha) << 24 | red << 16 | green << 8 | blue))
}

#[cfg(test)]
#[path = "css_color_functions_tests.rs"]
mod tests;
