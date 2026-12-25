//! First-party browser appearance presets.
//!
//! IDs are persistent profile values. Keep existing IDs stable when changing a
//! preset; unknown IDs resolve to the default without indexing untrusted input.

use crate::ui::Palette;

/// The default preset for new profiles and unknown saved theme IDs.
pub const DEFAULT_ID: u16 = 79;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabStyle {
    RoundedInset,
    RoundedSmoked,
    RoundedFloating,
    RoundedOutlined,
    SquaredEditorial,
    SquareKeyline,
}

impl TabStyle {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RoundedInset => "rounded-inset",
            Self::RoundedSmoked => "rounded-smoked",
            Self::RoundedFloating => "rounded-floating",
            Self::RoundedOutlined => "rounded-outlined",
            Self::SquaredEditorial => "squared-editorial",
            Self::SquareKeyline => "square-keyline",
        }
    }

    /// Preferred corner radius in logical pixels; painters clamp to the bounds.
    pub const fn radius(self) -> f32 {
        match self {
            Self::RoundedInset => 7.0,
            Self::RoundedSmoked => 10.0,
            Self::RoundedFloating => 12.0,
            Self::RoundedOutlined => 9.0,
            Self::SquaredEditorial => 3.0,
            Self::SquareKeyline => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundKind {
    Solid,
    SoftGradient,
    AbstractArc,
    AbstractLight,
    SubtleMaterial,
    Material,
    Scenic,
    Celestial,
    Geometric,
    Seasonal,
    Companion,
}

impl BackgroundKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::SoftGradient => "soft-gradient",
            Self::AbstractArc => "abstract-arc",
            Self::AbstractLight => "abstract-light",
            Self::SubtleMaterial => "subtle-material",
            Self::Material => "material",
            Self::Scenic => "scenic",
            Self::Celestial => "celestial",
            Self::Geometric => "geometric",
            Self::Seasonal => "seasonal",
            Self::Companion => "companion",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightStyle {
    None,
    Warm,
    Multicolor,
    Frosted,
}

impl LightStyle {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Warm => "warm",
            Self::Multicolor => "multicolor",
            Self::Frosted => "frosted",
        }
    }

    /// Small repeating bulb palettes for static first-party decorations.
    pub const fn colors(self) -> &'static [u32] {
        match self {
            Self::None => &[],
            Self::Warm => &[0xffe1a2, 0xffd17a, 0xfff0cb],
            Self::Multicolor => &[0xef6a62, 0x74c68a, 0x6fafee, 0xf1c365],
            Self::Frosted => &[0xf8fbff, 0xb9ddeb, 0xd9daef],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionKind {
    None,
    Tabby,
    Tuxedo,
    Ginger,
    Silver,
    Calico,
    Black,
}

impl CompanionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Tabby => "tabby",
            Self::Tuxedo => "tuxedo",
            Self::Ginger => "ginger",
            Self::Silver => "silver",
            Self::Calico => "calico",
            Self::Black => "black",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeasonalDecoration {
    None,
    Pine,
    Snow,
    Ribbon,
    Candle,
    Aurora,
    AutumnLeaves,
    Pumpkin,
    Blossom,
    Sunshine,
    Rain,
    Fireflies,
    Lanterns,
    Confetti,
}

impl SeasonalDecoration {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pine => "pine",
            Self::Snow => "snow",
            Self::Ribbon => "ribbon",
            Self::Candle => "candle",
            Self::Aurora => "aurora",
            Self::AutumnLeaves => "autumn-leaves",
            Self::Pumpkin => "pumpkin",
            Self::Blossom => "blossom",
            Self::Sunshine => "sunshine",
            Self::Rain => "rain",
            Self::Fireflies => "fireflies",
            Self::Lanterns => "lanterns",
            Self::Confetti => "confetti",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decoration {
    pub lights: LightStyle,
    pub companion: CompanionKind,
    pub seasonal: SeasonalDecoration,
}

impl Decoration {
    pub const fn is_none(self) -> bool {
        matches!(self.lights, LightStyle::None)
            && matches!(self.companion, CompanionKind::None)
            && matches!(self.seasonal, SeasonalDecoration::None)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub id: u16,
    pub name: &'static str,
    pub family: &'static str,
    pub dark: bool,
    pub palette: Palette,
    pub page_text: u32,
    pub field_text: u32,
    pub accent_text: u32,
    pub tab_style: TabStyle,
    pub background: BackgroundKind,
    pub background_description: &'static str,
    pub decoration_description: &'static str,
    pub decoration: Decoration,
}

include!("themes_data.rs");

/// The dimmer for a theme's string lights, in percent. The standard level
/// leaves room to brighten as well as to dim.
pub const LIGHT_LEVEL_DEFAULT: u8 = 60;
pub const LIGHT_LEVEL_MAX: u8 = 100;
pub const LIGHT_LEVEL_STEP: u8 = 20;

/// Find a persistent theme ID. Zero and IDs outside the catalog are invalid.
pub fn find(id: u16) -> Option<&'static Theme> {
    ALL.get(usize::from(id.checked_sub(1)?))
        .filter(|theme| theme.id == id)
}

/// Resolve a saved or requested ID, falling back to Midnight String Lights.
pub fn get(id: u16) -> &'static Theme {
    find(id).unwrap_or(&ALL[usize::from(DEFAULT_ID - 1)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn luminance(color: u32) -> f64 {
        let channel = |shift: u32| {
            let value = f64::from((color >> shift) & 255) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn assert_readable(theme: &Theme, label: &str, foreground: u32, surfaces: &[u32], minimum: f64) {
        for &background in surfaces {
            assert!(
                contrast(foreground, background) >= minimum,
                "theme {} {}: {label} #{foreground:06x} on #{background:06x}",
                theme.id,
                theme.name,
            );
        }
    }

    #[test]
    fn theme_ids_are_unique_sequential_and_stable() {
        assert_eq!(ALL.len(), 100);
        let mut names = HashSet::new();
        for (index, theme) in ALL.iter().enumerate() {
            assert_eq!(usize::from(theme.id), index + 1);
            assert!(!theme.name.trim().is_empty());
            assert!(!theme.family.trim().is_empty());
            assert!(names.insert(theme.name.to_ascii_lowercase()));
            assert_eq!(find(theme.id).map(|found| found.name), Some(theme.name));
        }
        assert_eq!(get(1).name, "Midnight Atelier");
        assert_eq!(get(16).name, "Smoked Chrome");
        assert_eq!(get(29).name, "Lunar Horizon");
        assert_eq!(get(44).name, "Lunar Atmosphere");
        assert_eq!(get(100).name, "ChezCat Companion");
    }

    #[test]
    fn midnight_string_lights_is_the_default_and_unknown_id_fallback() {
        assert_eq!(DEFAULT_ID, 79);
        let default = get(DEFAULT_ID);
        assert_eq!(default.name, "Midnight String Lights");
        assert!(default.dark);
        assert_eq!(default.tab_style, TabStyle::RoundedSmoked);
        assert_eq!(default.decoration.lights, LightStyle::Multicolor);
        assert_eq!(default.decoration.companion, CompanionKind::Tuxedo);
        for id in [0, 101, 255, 4096, u16::MAX] {
            assert!(find(id).is_none());
            assert_eq!(get(id).id, DEFAULT_ID);
        }
    }

    #[test]
    fn generated_colors_are_rgb_and_readable_across_native_states() {
        for theme in ALL {
            let p = theme.palette;
            for color in [
                p.background, p.panel, p.panel_alt, p.foreground, p.muted, p.border,
                p.accent, p.selected, p.error, p.chrome, p.chrome_text, p.chrome_muted,
                p.chrome_hover, p.chrome_pressed, p.chrome_border, p.chrome_accent,
                theme.page_text, theme.field_text, theme.accent_text,
            ] {
                assert!(color <= 0x00ff_ffff, "theme {} has a non-RGB color", theme.id);
            }
            let content = [p.background, p.panel, p.panel_alt, p.selected];
            let chrome = [p.chrome, p.chrome_hover, p.chrome_pressed];
            assert_readable(theme, "body", p.foreground, &content, 4.5);
            assert_readable(theme, "muted body", p.muted, &content, 4.5);
            assert_readable(theme, "accent", p.accent, &content, 4.5);
            assert_readable(theme, "error", p.error, &content, 4.5);
            assert_readable(theme, "page", theme.page_text, &[p.background], 4.5);
            assert_readable(theme, "field", theme.field_text, &[p.panel, p.panel_alt], 4.5);
            assert_readable(theme, "accent fill", theme.accent_text, &[p.accent], 4.5);
            assert_readable(theme, "chrome", p.chrome_text, &chrome, 4.5);
            assert_readable(theme, "muted chrome", p.chrome_muted, &chrome, 4.5);
            assert_readable(theme, "chrome accent", p.chrome_accent, &chrome, 4.5);
            assert_readable(theme, "border", p.border, &content[..3], 3.0);
            assert_readable(theme, "chrome border", p.chrome_border, &chrome, 3.0);
        }
    }

    #[test]
    fn decorative_presets_use_bounded_static_metadata() {
        for theme in ALL {
            assert!(theme.tab_style.radius().is_finite());
            assert!((0.0..=12.0).contains(&theme.tab_style.radius()));
            assert!(!theme.background.as_str().is_empty());
            assert!(theme.decoration.lights.colors().len() <= 4);
            for &color in theme.decoration.lights.colors() {
                assert!(color <= 0x00ff_ffff);
            }
        }
        for id in [77, 79, 80, 99] {
            let decoration = get(id).decoration;
            assert!(!decoration.is_none());
            assert_ne!(decoration.lights, LightStyle::None);
            assert_ne!(decoration.companion, CompanionKind::None);
        }
    }
}
