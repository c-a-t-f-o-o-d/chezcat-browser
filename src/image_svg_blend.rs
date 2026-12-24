//! Blend modes for static SVG layers and filters in straight alpha.
//! https://www.w3.org/TR/compositing-1/#blending
use super::ImageResult;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Darken,
    Lighten,
    Overlay,
    Difference,
    Exclusion,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

type Rgb = [f64; 3];

fn luminosity([r, g, b]: Rgb) -> f64 {
    0.3 * r + 0.59 * g + 0.11 * b
}
/// The color with another luminosity, moved back into range.
fn with_luminosity(color: Rgb, wanted: f64) -> Rgb {
    let shift = wanted - luminosity(color);
    let color = color.map(|channel| channel + shift);
    let light = luminosity(color);
    let low = color.into_iter().fold(f64::INFINITY, f64::min);
    let high = color.into_iter().fold(f64::NEG_INFINITY, f64::max);
    color.map(|mut channel| {
        if low < 0. {
            channel = light + (channel - light) * light / (light - low);
        }
        if high > 1. {
            channel = light + (channel - light) * (1. - light) / (high - light);
        }
        channel
    })
}
fn saturation(color: Rgb) -> f64 {
    color.into_iter().fold(0., f64::max) - color.into_iter().fold(1., f64::min)
}
fn with_saturation(color: Rgb, wanted: f64) -> Rgb {
    let low = color.into_iter().fold(1., f64::min);
    let range = saturation(color);
    color.map(|channel| if range > 0. { (channel - low) * wanted / range } else { 0. })
}

impl BlendMode {
    pub(super) fn named(value: &str) -> Option<Self> {
        Some(match value {
            "normal" => Self::Normal,
            "multiply" => Self::Multiply,
            "screen" => Self::Screen,
            "darken" => Self::Darken,
            "lighten" => Self::Lighten,
            "overlay" => Self::Overlay,
            "difference" => Self::Difference,
            "exclusion" => Self::Exclusion,
            "color-dodge" => Self::ColorDodge,
            "color-burn" => Self::ColorBurn,
            "hard-light" => Self::HardLight,
            "soft-light" => Self::SoftLight,
            "hue" => Self::Hue,
            "saturation" => Self::Saturation,
            "color" => Self::Color,
            "luminosity" => Self::Luminosity,
            _ => return None,
        })
    }

    /// Mix a source color with its backdrop where both are opaque. The alpha
    /// channels take no part.
    pub(super) fn mix(self, backdrop: [f64; 4], source: [f64; 4]) -> Rgb {
        let ([b0, b1, b2, _], [s0, s1, s2, _]) = (backdrop, source);
        let (below, above) = ([b0, b1, b2], [s0, s1, s2]);
        match self {
            Self::Hue => return with_luminosity(with_saturation(above, saturation(below)), luminosity(below)),
            Self::Saturation => return with_luminosity(with_saturation(below, saturation(above)), luminosity(below)),
            Self::Color => return with_luminosity(above, luminosity(below)),
            Self::Luminosity => return with_luminosity(below, luminosity(above)),
            _ => {}
        }
        std::array::from_fn(|at| {
            let (b, s) = (below[at], above[at]);
            let hard = |b: f64, s: f64| if s <= 0.5 { 2. * b * s } else { 1. - 2. * (1. - b) * (1. - s) };
            match self {
                Self::Multiply => b * s,
                Self::Screen => b + s - b * s,
                Self::Darken => b.min(s),
                Self::Lighten => b.max(s),
                Self::Overlay => hard(s, b),
                Self::HardLight => hard(b, s),
                Self::Difference => (b - s).abs(),
                Self::Exclusion => b + s - 2. * b * s,
                Self::ColorDodge if b <= 0. => 0.,
                Self::ColorDodge if s >= 1. => 1.,
                Self::ColorDodge => (b / (1. - s)).min(1.),
                Self::ColorBurn if b >= 1. => 1.,
                Self::ColorBurn if s <= 0. => 0.,
                Self::ColorBurn => 1. - ((1. - b) / s).min(1.),
                Self::SoftLight if s <= 0.5 => b - (1. - 2. * s) * b * (1. - b),
                Self::SoftLight => {
                    let curve = if b <= 0.25 { ((16. * b - 12.) * b + 4.) * b } else { b.sqrt() };
                    b + (2. * s - 1.) * (curve - b)
                }
                _ => s,
            }
        })
    }

    pub(super) fn parse(value: &str, parent: Self) -> ImageResult<Self> {
        let value = value.trim().to_ascii_lowercase();
        match value.as_str() {
            "initial" | "unset" => Ok(Self::Normal),
            "inherit" => Ok(parent),
            value => Self::named(value).ok_or_else(|| "Unsupported SVG mix-blend-mode.".into()),
        }
    }

    pub(super) fn composite(self, destination: &mut u32, source: u32, opacity: f64) {
        let backdrop = *destination;
        if self == Self::Normal || backdrop >> 24 == 0 {
            return super::blend(destination, source, opacity);
        }
        let sa = (source >> 24) as f64 / 255. * opacity.clamp(0., 1.);
        if sa == 0. {
            return;
        }
        let ba = (backdrop >> 24) as f64 / 255.;
        let alpha = sa + ba * (1. - sa);
        // Only the overlap blends. Keep both non-overlap contributions and
        // convert back to straight channels once, after source-over.
        let straight = |color: u32| [16, 8, 0, 24].map(|shift| f64::from(color >> shift & 255) / 255.);
        let (below, above) = (straight(backdrop), straight(source));
        let mixed = self.mix(below, above);
        let channel = |at: usize| {
            let (b, s) = (below[at], above[at]);
            let out = sa * ((1. - ba) * s + ba * mixed[at]) + ba * (1. - sa) * b;
            ((out * 255. / alpha).round().clamp(0., 255.) as u32) << (16 - 8 * at)
        };
        *destination = (((alpha * 255.).round() as u32) << 24) | channel(0) | channel(1) | channel(2);
    }
}

#[cfg(test)]
mod tests {
    use super::BlendMode::{self, *};

    #[test]
    fn svg_blend_modes_use_backdrop_for_overlay_and_apply_layer_opacity_once() {
        for (name, opaque, translucent) in [
            ("Multiply", 0xff206020, 0xbd479050),
            ("screen", 0xffa0e0a0, 0xbd70b979),
            ("darken", 0xff408040, 0xbd519a5a),
            ("lighten", 0xff80c080, 0xbd66af6f),
            ("overlay", 0xff40c041, 0xbd51af5b),
            ("difference", 0xff404040, 0xbd51865a),
            ("exclusion", 0xff807f80, 0xbd669a6f),
        ] {
            let mode = BlendMode::parse(name, Normal).unwrap();
            let mut pixel = 0xff40c080;
            mode.composite(&mut pixel, 0xff808040, 1.);
            assert_eq!(pixel, opaque, "{name}");
            pixel = 0x8a40c080;
            mode.composite(&mut pixel, 0xde808040, 0.5);
            assert_eq!(pixel, translucent, "{name}");
            pixel = 0x00ff00ff;
            mode.composite(&mut pixel, 0x80ff0000, 0.5);
            assert_eq!(pixel, 0x40ff0000, "{name}");
            mode.composite(&mut pixel, 0x00ffffff, 1.);
            mode.composite(&mut pixel, 0xffffffff, 0.);
            assert_eq!(pixel, 0x40ff0000, "{name}");
        }
    }

    #[test]
    fn svg_blend_remaining_modes_follow_their_formulas() {
        // Backdrop 0.2, 0.4 and 0.8 below source 0.8, 0.4 and 0.2.
        for (name, expected) in [
            ("color-dodge", [1., 0.4 / 0.6, 1.]),
            ("color-burn", [0., 0., 0.]),
            ("hard-light", [0.68, 0.32, 0.32]),
            ("soft-light", [0.2 + 0.6 * (((16. * 0.2 - 12.) * 0.2 + 4.) * 0.2 - 0.2), 0.4 - 0.2 * 0.24, 0.8 - 0.6 * 0.16]),
            // The source hue with the backdrop's saturation and luminosity.
            ("hue", [0.686, 0.286, 0.086]),
            ("saturation", [0.2, 0.4, 0.8]),
            ("color", [0.686, 0.286, 0.086]),
            ("luminosity", [0.314, 0.514, 0.914]),
        ] {
            let mode = BlendMode::parse(name, Normal).unwrap();
            let mixed = mode.mix([0.2, 0.4, 0.8, 1.], [0.8, 0.4, 0.2, 1.]);
            for (mixed, expected) in mixed.into_iter().zip(expected) {
                assert!((mixed - expected).abs() < 1e-9, "{name}: {mixed} is not {expected}");
            }
        }
        // Colors pushed out of range keep their luminosity.
        let light = Luminosity.mix([0., 0., 1., 1.], [1., 1., 1., 1.]);
        assert!(light.iter().all(|channel| (channel - 1.).abs() < 1e-9), "{light:?}");
        let gray = Saturation.mix([0.5, 0.5, 0.5, 1.], [1., 0., 0., 1.]);
        assert!(gray.iter().all(|channel| (channel - 0.5).abs() < 1e-9), "{gray:?}");
    }

    #[test]
    fn svg_blend_keywords_and_unsupported_modes() {
        for value in ["normal", "INITIAL", " unset "] {
            assert_eq!(BlendMode::parse(value, Overlay).unwrap(), Normal);
        }
        assert_eq!(BlendMode::parse("Inherit", Overlay).unwrap(), Overlay);
        assert!(BlendMode::parse("unknown", Normal).unwrap_err().contains("mix-blend-mode"));
    }
}
