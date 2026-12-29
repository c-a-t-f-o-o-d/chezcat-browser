//! Which face of a family a text gets: the width decides first, then the
//! slant and then the weight.
//! https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-style-matching
use crate::css::font_families::Generic;

/// A slant in tenths of a degree, clockwise as in CSS. Upright is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slant { Italic, Oblique(i16) }

/// The slant that "oblique" without an angle stands for.
pub(crate) const USUAL_ANGLE: i16 = 140;
/// Angles from here on are nearer to an italic face than to an upright one.
const ITALIC_ANGLE: i16 = 110;

impl Slant {
    pub(crate) const UPRIGHT: Self = Self::Oblique(0);
    pub(crate) fn of(italic: bool) -> Self { if italic { Self::Italic } else { Self::UPRIGHT } }
}

/// What the style of a text asks for. Widths are tenths of a percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub weight: u16,
    pub width: u16,
    pub slant: Slant,
    pub synthesis: Synthesis,
    /// The language of the text. It chooses among the installed fonts for
    /// characters that no font of the text has.
    pub language: Option<crate::text_language::Tag>,
}

/// Whether a missing bold or slanted face may be made from another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Synthesis { pub weight: bool, pub style: SlantSynthesis }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlantSynthesis { Auto, None, ObliqueOnly }

impl Default for Synthesis {
    fn default() -> Self { Self { weight: true, style: SlantSynthesis::Auto } }
}

impl Wanted {
    pub fn new(weight: u16, italic: bool) -> Self {
        Self { weight, width: 1000, slant: Slant::of(italic), synthesis: Synthesis::default(), language: None }
    }

    /// The slant that the painter gives an upright face, as the change of x for
    /// each step up.
    pub(crate) fn shear(&self, face: Slant) -> f32 {
        let angle = match (self.slant, self.synthesis.style, face) {
            (_, SlantSynthesis::None, _) | (Slant::Oblique(0), ..) | (Slant::Italic, SlantSynthesis::ObliqueOnly, _) | (.., Slant::Italic) => return 0.0,
            (.., Slant::Oblique(angle)) if angle != 0 => return 0.0,
            // An italic text gets the slant that browsers have used for long.
            (Slant::Italic, ..) => return 0.2,
            (Slant::Oblique(angle), ..) => angle,
        };
        // Steeper letters could not be told apart.
        (f32::from(angle) / 10.0).clamp(-45.0, 45.0).to_radians().tan()
    }

    /// Whether the painter makes the text of a lighter face bold.
    pub(crate) fn embolden(&self, face: u16) -> bool { self.synthesis.weight && self.weight >= 600 && face < 600 }
}

/// The widths, slants and weights of a face, each with its lowest and highest
/// value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub weights: (u16, u16),
    pub widths: (u16, u16),
    pub slants: Slants,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slants { Italic, Oblique(i16, i16) }

/// One place in all three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place { pub(crate) weight: u16, pub(crate) width: u16, pub(crate) slant: Slant }

pub(super) type Rank = (u8, u16);

impl Extent {
    pub fn new(weight: u16, italic: bool) -> Self {
        Self { weights: (weight, weight), widths: (1000, 1000), slants: if italic { Slants::Italic } else { Slants::Oblique(0, 0) } }
    }

    pub(crate) fn valid(&self) -> bool {
        self.weights.0 >= 1 && self.weights.0 <= self.weights.1 && self.weights.1 <= 1000 && self.widths.0 <= self.widths.1
            && !matches!(self.slants, Slants::Oblique(low, high) if low > high || low < -900 || high > 900)
    }

    /// A text for which the most usual place of these is the right one.
    pub(crate) fn usual(&self) -> Wanted {
        let usual = Wanted::new(400, false);
        let place = self.nearest(&usual);
        Wanted { weight: place.weight, width: place.width, slant: place.slant, ..usual }
    }

    /// The place that is the nearest one to what is wanted.
    pub(crate) fn nearest(&self, wanted: &Wanted) -> Place {
        let slant = match (self.slants, wanted.slant) {
            (Slants::Italic, _) => Slant::Italic,
            (Slants::Oblique(low, high), Slant::Oblique(angle)) => Slant::Oblique(angle.clamp(low, high)),
            (Slants::Oblique(low, high), Slant::Italic) => Slant::Oblique(if high >= ITALIC_ANGLE { low.max(ITALIC_ANGLE) } else { high.max(low) }),
        };
        Place { weight: wanted.weight.clamp(self.weights.0, self.weights.1), width: wanted.width.clamp(self.widths.0, self.widths.1), slant }
    }

    /// Lower ranks are better. Faces with the same nearest value on one scale
    /// have the same rank there, so that the next scale decides.
    pub(crate) fn rank(&self, wanted: &Wanted) -> [Rank; 3] {
        [width_rank(wanted.width, self.widths), slant_rank(wanted.slant, self.slants), weight_rank(wanted.weight, self.weights)]
    }
}

fn width_rank(wanted: u16, (low, high): (u16, u16)) -> Rank {
    if (low..=high).contains(&wanted) { return (0, 0); }
    let narrower = high < wanted;
    // Up to the usual width a narrower face is the better one.
    (if narrower == (wanted <= 1000) { 1 } else { 2 }, if narrower { wanted - high } else { low - wanted })
}

fn weight_rank(wanted: u16, (low, high): (u16, u16)) -> Rank {
    if (low..=high).contains(&wanted) { return (0, 0); }
    let nearest = if high < wanted { high } else { low };
    let away = nearest.abs_diff(wanted);
    match wanted {
        400..=500 if nearest > wanted && nearest <= 500 => (0, away),
        400..=500 => (if nearest < wanted { 1 } else { 2 }, away),
        _ => (if (nearest < wanted) == (wanted < 400) { 0 } else { 1 }, away),
    }
}

fn slant_rank(wanted: Slant, face: Slants) -> Rank {
    let gap = |a: i16, b: i16| a.abs_diff(b);
    match (wanted, face) {
        (Slant::Italic, Slants::Italic) => (0, 0),
        (Slant::Italic, Slants::Oblique(low, high)) => {
            if high >= ITALIC_ANGLE { (1, gap(low.max(ITALIC_ANGLE), ITALIC_ANGLE)) } else if high > 0 { (2, gap(high, ITALIC_ANGLE)) } else { (3, gap(high, 0)) }
        }
        // To the other side everything is the same with the signs changed. An
        // italic face leans clockwise, so that it comes last there.
        (Slant::Oblique(angle), Slants::Oblique(low, high)) if angle < 0 => slant_rank(Slant::Oblique(-angle), Slants::Oblique(-high, -low)),
        (Slant::Oblique(angle), Slants::Italic) => (match angle { ..0 => 5, 0 => 2, _ => 3 }, 0),
        (Slant::Oblique(angle), Slants::Oblique(low, high)) => {
            if (low..=high).contains(&angle) { (0, 0) }
            else if low > angle { (if angle == 0 || angle >= ITALIC_ANGLE { 1 } else { 2 }, gap(low, angle)) }
            else if high > 0 { (if angle >= ITALIC_ANGLE { 2 } else { 1 }, gap(angle, high)) }
            else { (4, gap(high, 0)) }
        }
    }
}

/// A family that is read from the fonts of the operating system. Its files stay
/// where they are: no font data is part of this program.
pub(crate) struct SystemFamily {
    pub(crate) name: &'static str,
    /// The kinds of fonts that it stands for.
    generics: &'static [Generic],
    /// Other names that pages use for it.
    pub(crate) aliases: &'static [&'static str],
    /// Regular, bold, italic and bold italic files. Some families lack one.
    pub(crate) files: [&'static str; 4],
}

impl SystemFamily {
    pub(super) fn named(&self, name: &str) -> bool { std::iter::once(&self.name).chain(self.aliases).any(|own| crate::font::same_name(own, name)) }
}

const fn family(name: &'static str, generics: &'static [Generic], aliases: &'static [&'static str], files: [&'static str; 4]) -> SystemFamily { SystemFamily { name, generics, aliases, files } }

/// The family that a keyword stands for. No installed family is for one script
/// alone, and none has rounded letters.
pub(super) fn generic(generic: Generic) -> Option<&'static str> { SYSTEM.iter().find(|family| family.generics.contains(&generic)).map(|family| family.name) }

/// All system fonts that text can use, apart from the one for formulas. The
/// first family is the one of last resort.
#[cfg(windows)]
pub(crate) const SYSTEM: &[SystemFamily] = &[
    family("Arial", &[Generic::SansSerif, Generic::UiSansSerif], &["Helvetica"], ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"]),
    family("Times New Roman", &[Generic::Serif, Generic::UiSerif], &["Times"], ["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"]),
    family("Courier New", &[Generic::Monospace, Generic::UiMonospace], &["Courier"], ["cour.ttf", "courbd.ttf", "couri.ttf", "courbi.ttf"]),
    family("Segoe UI", &[Generic::SystemUi], &["-apple-system", "BlinkMacSystemFont"], ["segoeui.ttf", "segoeuib.ttf", "segoeuii.ttf", "segoeuiz.ttf"]),
    family("Verdana", &[], &[], ["verdana.ttf", "verdanab.ttf", "verdanai.ttf", "verdanaz.ttf"]),
    family("Georgia", &[], &[], ["georgia.ttf", "georgiab.ttf", "georgiai.ttf", "georgiaz.ttf"]),
    family("Tahoma", &[], &[], ["tahoma.ttf", "tahomabd.ttf", "", ""]),
    family("Consolas", &[], &[], ["consola.ttf", "consolab.ttf", "consolai.ttf", "consolaz.ttf"]),
    family("Trebuchet MS", &[], &[], ["trebuc.ttf", "trebucbd.ttf", "trebucit.ttf", "trebucbi.ttf"]),
    family("Comic Sans MS", &[Generic::Cursive, Generic::Fantasy], &[], ["comic.ttf", "comicbd.ttf", "comici.ttf", "comicz.ttf"]),
];
#[cfg(not(windows))]
pub(crate) const SYSTEM: &[SystemFamily] = &[
    family("DejaVu Sans", &[Generic::SansSerif, Generic::UiSansSerif, Generic::SystemUi], &[], ["DejaVuSans.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Oblique.ttf", "DejaVuSans-BoldOblique.ttf"]),
    family("DejaVu Serif", &[Generic::Serif, Generic::UiSerif, Generic::Cursive, Generic::Fantasy], &[], ["DejaVuSerif.ttf", "DejaVuSerif-Bold.ttf", "DejaVuSerif-Italic.ttf", "DejaVuSerif-BoldItalic.ttf"]),
    family("DejaVu Sans Mono", &[Generic::Monospace, Generic::UiMonospace], &[], ["DejaVuSansMono.ttf", "DejaVuSansMono-Bold.ttf", "DejaVuSansMono-Oblique.ttf", "DejaVuSansMono-BoldOblique.ttf"]),
];

#[cfg(test)]
#[path = "font_matching_tests.rs"]
mod tests;
