//! Separable blend modes for static SVG layers in straight-alpha sRGB.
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
}

impl BlendMode {
    pub(super) fn parse(value: &str, parent: Self) -> ImageResult<Self> {
        Ok(match value.trim().to_ascii_lowercase().as_str() {
            "normal" | "initial" | "unset" => Self::Normal,
            "inherit" => parent,
            "multiply" => Self::Multiply,
            "screen" => Self::Screen,
            "darken" => Self::Darken,
            "lighten" => Self::Lighten,
            "overlay" => Self::Overlay,
            "difference" => Self::Difference,
            "exclusion" => Self::Exclusion,
            _ => return Err("Unsupported SVG mix-blend-mode.".into()),
        })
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
        let channel = |shift: u32| {
            let b = ((backdrop >> shift) & 255) as f64 / 255.;
            let s = ((source >> shift) & 255) as f64 / 255.;
            let mixed = match self {
                Self::Normal => s,
                Self::Multiply => b * s,
                Self::Screen => b + s - b * s,
                Self::Darken => b.min(s),
                Self::Lighten => b.max(s),
                Self::Overlay if b <= 0.5 => 2. * b * s,
                Self::Overlay => 1. - 2. * (1. - b) * (1. - s),
                Self::Difference => (b - s).abs(),
                Self::Exclusion => b + s - 2. * b * s,
            };
            let out = sa * ((1. - ba) * s + ba * mixed) + ba * (1. - sa) * b;
            ((out * 255. / alpha).round().clamp(0., 255.) as u32) << shift
        };
        *destination = (((alpha * 255.).round() as u32) << 24) | channel(16) | channel(8) | channel(0);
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
    fn svg_blend_keywords_and_unsupported_modes() {
        for value in ["normal", "INITIAL", " unset "] {
            assert_eq!(BlendMode::parse(value, Overlay).unwrap(), Normal);
        }
        assert_eq!(BlendMode::parse("Inherit", Overlay).unwrap(), Overlay);
        assert!(BlendMode::parse("unknown", Normal).unwrap_err().contains("mix-blend-mode"));
    }
}
