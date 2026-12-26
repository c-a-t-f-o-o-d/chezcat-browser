//! Mathematical layout data of one font: the OpenType MATH constants, italic
//! corrections, accent positions, larger glyph variants and glyph assemblies.
//! All results are in em units. Fonts without the table use the fallback
//! constants of MathML Core.
use crate::font::Font;

/// Constants, numbered by their offset in the MathConstants table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Constant {
    AxisHeight = 12,
    AccentBaseHeight = 16,
    FlattenedAccentBaseHeight = 20,
    SubscriptShiftDown = 24,
    SubscriptTopMax = 28,
    SubscriptBaselineDropMin = 32,
    SuperscriptShiftUp = 36,
    SuperscriptShiftUpCramped = 40,
    SuperscriptBottomMin = 44,
    SuperscriptBaselineDropMax = 48,
    SubSuperscriptGapMin = 52,
    SuperscriptBottomMaxWithSubscript = 56,
    SpaceAfterScript = 60,
    UpperLimitGapMin = 64,
    UpperLimitBaselineRiseMin = 68,
    LowerLimitGapMin = 72,
    LowerLimitBaselineDropMin = 76,
    StackTopShiftUp = 80,
    StackTopDisplayStyleShiftUp = 84,
    StackBottomShiftDown = 88,
    StackBottomDisplayStyleShiftDown = 92,
    StackGapMin = 96,
    StackDisplayStyleGapMin = 100,
    StretchStackTopShiftUp = 104,
    StretchStackBottomShiftDown = 108,
    StretchStackGapAboveMin = 112,
    StretchStackGapBelowMin = 116,
    FractionNumeratorShiftUp = 120,
    FractionNumeratorDisplayStyleShiftUp = 124,
    FractionDenominatorShiftDown = 128,
    FractionDenominatorDisplayStyleShiftDown = 132,
    FractionNumeratorGapMin = 136,
    FractionNumDisplayStyleGapMin = 140,
    FractionRuleThickness = 144,
    FractionDenominatorGapMin = 148,
    FractionDenomDisplayStyleGapMin = 152,
    OverbarVerticalGap = 164,
    OverbarExtraAscender = 172,
    UnderbarVerticalGap = 176,
    UnderbarExtraDescender = 184,
    RadicalVerticalGap = 188,
    RadicalDisplayStyleVerticalGap = 192,
    RadicalRuleThickness = 196,
    RadicalExtraAscender = 200,
    RadicalKernBeforeDegree = 204,
    RadicalKernAfterDegree = 208,
}

/// Glyphs that replace one character, with their pen positions along the
/// stretch axis and the box they fill around the baseline.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shape {
    pub(crate) parts: Vec<(u16, f64)>,
    pub(crate) width: f64,
    pub(crate) ascent: f64,
    pub(crate) descent: f64,
    pub(crate) italic: f64,
}

/// A corner of a glyph where a script can stand, numbered by its slot in a
/// record of the kerning table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Corner { TopRight = 0, TopLeft = 2, BottomRight = 4, BottomLeft = 6 }

impl Shape {
    /// The size along the stretch axis.
    pub(crate) fn extent(&self, vertical: bool) -> f64 { if vertical { self.ascent + self.descent } else { self.width } }
}

const MAX_PARTS: usize = 1024;

pub(crate) struct MathFont<'a> {
    font: &'a Font,
    data: Option<&'a [u8]>,
}

struct Part { glyph: u16, start: f64, end: f64, advance: f64, extender: bool }

impl<'a> MathFont<'a> {
    pub(crate) fn new(font: &'a Font) -> Self {
        // Only version 1 is defined. Each lookup checks its own bounds, so a
        // damaged part leaves the others in use.
        let data = font.math_data().filter(|data| number(data, 0) == Some(1));
        Self { font, data }
    }

    fn em(&self, value: i16) -> f64 { f64::from(value) / self.font.units() }

    pub(crate) fn x_height(&self) -> f64 {
        self.font.os2(86).filter(|value| *value > 0.0)
            .or_else(|| self.font.bounds(self.font.glyph_index('x')).map(|edges| edges[3]))
            .unwrap_or(0.45)
    }

    pub(crate) fn constant(&self, constant: Constant) -> f64 {
        self.stored(constant).unwrap_or_else(|| self.fallback(constant))
    }

    /// The constant that the font itself has. Zero is a value like others.
    pub(crate) fn stored(&self, constant: Constant) -> Option<f64> {
        self.data.and_then(|data| signed(data, offset(data, 0, 4)? + constant as usize)).map(|value| self.em(value))
    }

    fn fallback(&self, constant: Constant) -> f64 {
        fallback(constant, self.x_height(), self.font.underline_thickness().unwrap_or(0.04).max(0.0),
            [self.font.os2(16).unwrap_or(0.0), self.font.os2(24).unwrap_or(0.0)])
    }

    /// Text size at script levels one and two or more, relative to level zero.
    pub(crate) fn script_scales(&self) -> Option<[f32; 2]> {
        let data = self.data?;
        let table = offset(data, 0, 4)?;
        let percent = |at: usize, missing: f32| signed(data, table + at).filter(|value| *value > 0).map_or(missing, |value| f32::from(value) / 100.0);
        Some([percent(0, 0.71), percent(2, 0.5041)])
    }

    pub(crate) fn degree_raise(&self) -> f64 {
        self.data.and_then(|data| signed(data, offset(data, 0, 4)? + 212)).map_or(0.6, |value| f64::from(value) / 100.0)
    }

    fn display_minimum(&self) -> f64 {
        self.data.and_then(|data| number(data, offset(data, 0, 4)? + 6)).map_or(0.0, |value| f64::from(value) / self.font.units())
    }

    fn glyph_value(&self, slot: usize, glyph: u16) -> Option<f64> {
        let data = self.data?;
        let info = offset(data, 0, 6)?;
        let table = offset(data, info, slot)?;
        let index = coverage(data, offset(data, table, 0)?, glyph)?;
        (index < usize::from(number(data, table + 2)?)).then_some(())?;
        signed(data, table + 4 + 4 * index).map(|value| self.em(value))
    }

    pub(crate) fn italic(&self, glyph: u16) -> f64 { self.glyph_value(0, glyph).unwrap_or(0.0) }
    pub(crate) fn accent(&self, glyph: u16) -> Option<f64> { self.glyph_value(2, glyph) }

    /// How far a script moves at a corner of the glyph, by the height above the
    /// baseline where the two meet. The layout of MathML Core has no place for
    /// it, nor for the glyphs that count as tall shapes.
    /// https://learn.microsoft.com/en-us/typography/opentype/spec/math#mathkerninfo-table
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn kern(&self, glyph: u16, corner: Corner, height: f64) -> Option<f64> {
        let data = self.data?;
        let table = offset(data, offset(data, 0, 6)?, 6)?;
        let index = coverage(data, offset(data, table, 0)?, glyph)?;
        (index < usize::from(number(data, table + 2)?)).then_some(())?;
        let kern = offset(data, table, 4 + 8 * index + corner as usize)?;
        let count = usize::from(number(data, kern)?);
        let value = |at: usize| signed(data, kern + 2 + 4 * at).map(|value| self.em(value));
        let mut at = 0;
        while at < count && height >= value(at)? { at += 1; }
        value(count + at)
    }

    /// Whether the glyph is a tall shape, whose scripts follow its ink.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn extended(&self, glyph: u16) -> bool {
        self.data.and_then(|data| coverage(data, offset(data, offset(data, 0, 6)?, 4)?, glyph)).is_some()
    }

    fn advance(&self, glyph: u16) -> f64 { f64::from(self.font.advance(glyph, 1.0)) }

    pub(crate) fn single(&self, glyph: u16) -> Shape {
        let edges = self.font.bounds(glyph).unwrap_or_default();
        Shape { parts: vec![(glyph, 0.0)], width: self.advance(glyph), ascent: edges[3], descent: -edges[1], italic: self.italic(glyph) }
    }

    /// The table of larger forms for one glyph and axis.
    fn construction(&self, glyph: u16, vertical: bool) -> Option<usize> {
        let data = self.data?;
        let table = offset(data, 0, 8)?;
        let index = coverage(data, offset(data, table, if vertical { 2 } else { 4 })?, glyph)?;
        let counts = [usize::from(number(data, table + 6)?), usize::from(number(data, table + 8)?)];
        (index < counts[usize::from(!vertical)]).then_some(())?;
        offset(data, table, 10 + 2 * (index + if vertical { 0 } else { counts[0] }))
    }

    fn variants(&self, construction: usize) -> impl Iterator<Item = (u16, f64)> + '_ {
        let data = self.data.unwrap_or_default();
        let count = number(data, construction + 2).unwrap_or(0);
        (0..usize::from(count)).map_while(move |index| {
            let at = construction + 4 + 4 * index;
            Some((number(data, at)?, f64::from(number(data, at + 2)?) / self.font.units()))
        })
    }

    /// The form of a large operator in display style.
    pub(crate) fn display(&self, glyph: u16) -> Option<Shape> {
        let construction = self.construction(glyph, true)?;
        let minimum = self.display_minimum();
        let mut last = None;
        for (variant, size) in self.variants(construction) {
            if variant != glyph { last = Some(variant); }
            if size >= minimum && variant != glyph { break; }
        }
        last.map(|variant| self.single(variant))
    }

    /// The smallest form that covers the target size, or else the largest.
    pub(crate) fn stretch(&self, glyph: u16, vertical: bool, target: f64) -> Option<Shape> {
        let construction = self.construction(glyph, vertical)?;
        let base = self.single(glyph);
        if base.extent(vertical) >= target { return Some(base); }
        let mut last = glyph;
        for (variant, size) in self.variants(construction) {
            last = variant;
            if size >= target { return Some(self.single(variant)); }
        }
        Some(self.assembly(construction, vertical, target).unwrap_or_else(|| self.single(last)))
    }

    fn assembly(&self, construction: usize, vertical: bool, target: f64) -> Option<Shape> {
        let data = self.data?;
        let table = offset(data, construction, 0)?;
        let units = self.font.units();
        let overlap = f64::from(number(data, offset(data, 0, 8)?)?) / units;
        let mut parts = Vec::new();
        for index in 0..usize::from(number(data, table + 4)?).min(64) {
            let at = table + 6 + 10 * index;
            let length = |slot| Some(f64::from(number(data, at + slot)?) / units);
            parts.push(Part { glyph: number(data, at)?, start: length(2)?, end: length(4)?, advance: length(6)?,
                extender: number(data, at + 8)? & 1 != 0 });
        }
        let count = |extender| parts.iter().filter(|part| part.extender == extender).count() as f64;
        let sum = |extender| parts.iter().filter(|part| part.extender == extender).map(|part| part.advance).sum::<f64>();
        let (extenders, fixed) = (count(true), count(false));
        let growth = sum(true) - overlap * extenders;
        // The outer ends of the first and last fixed parts join nothing.
        let last = parts.len().saturating_sub(1);
        let joins = |(index, part): (usize, &Part)| (index == 0 && !part.extender || part.start >= overlap)
            && (index == last && !part.extender || part.end >= overlap);
        if extenders == 0.0 || growth <= 0.0 || !parts.iter().enumerate().all(joins) { return None; }
        // An exact fit must not take one more part because of rounding.
        let repeats = ((target - sum(false) + overlap * (fixed - 1.0)) / growth - 1e-9).ceil().max(0.0)
            .min((MAX_PARTS as f64 / extenders).floor());
        let joints = fixed + repeats * extenders - 1.0;
        let full = sum(false) + repeats * sum(true);
        let mut shared = if joints > 0.0 { ((full - target) / joints).max(overlap) } else { 0.0 };
        for (index, part) in parts.iter().enumerate() {
            if part.extender || index + 1 < parts.len() { shared = shared.min(part.end); }
            if part.extender || index > 0 { shared = shared.min(part.start); }
        }
        let length = full - shared * joints.max(0.0);
        let mut placed = Vec::new();
        let (mut pen, mut across) = (0.0, [0.0f64; 3]);
        for part in &parts {
            let edges = self.font.bounds(part.glyph).unwrap_or_default();
            across = [across[0].max(self.advance(part.glyph)), across[1].max(edges[3]), across[2].max(-edges[1])];
            for _ in 0..if part.extender { repeats as usize } else { 1 } {
                // A vertical part starts with its ink, not its baseline.
                placed.push((part.glyph, if vertical { pen - edges[1] } else { pen }));
                pen += part.advance - shared;
            }
        }
        let italic = signed(data, table).map_or(0.0, |value| self.em(value));
        Some(if vertical { Shape { parts: placed, width: across[0], ascent: length, descent: 0.0, italic } }
            else { Shape { parts: placed, width: length, ascent: across[1], descent: across[2], italic } })
    }
}

/// Constants of MathML Core for a font without the table, from its x-height,
/// its rule thickness and its subscript and superscript offsets.
pub(crate) fn fallback(constant: Constant, x_height: f64, rule: f64, script: [f64; 2]) -> f64 {
    use Constant::*;
    match constant {
        AxisHeight => x_height / 2.0,
        AccentBaseHeight => x_height,
        SubscriptShiftDown => script[0],
        SuperscriptShiftUp => script[1],
        SubscriptTopMax | SuperscriptBottomMaxWithSubscript => x_height * 0.8,
        SuperscriptBottomMin => x_height / 4.0,
        SubSuperscriptGapMin => 4.0 * rule,
        SpaceAfterScript => 1.0 / 24.0,
        StackGapMin | FractionNumDisplayStyleGapMin | FractionDenomDisplayStyleGapMin
            | OverbarVerticalGap | UnderbarVerticalGap => 3.0 * rule,
        StackDisplayStyleGapMin => 7.0 * rule,
        FractionNumeratorGapMin | FractionRuleThickness | FractionDenominatorGapMin | OverbarExtraAscender
            | UnderbarExtraDescender | RadicalRuleThickness | RadicalExtraAscender => rule,
        RadicalVerticalGap => 1.25 * rule,
        RadicalDisplayStyleVerticalGap => rule + x_height / 4.0,
        RadicalKernBeforeDegree => 5.0 / 18.0,
        RadicalKernAfterDegree => -10.0 / 18.0,
        _ => 0.0,
    }
}

fn number(data: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    data.get(at..end).map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
}
fn signed(data: &[u8], at: usize) -> Option<i16> { number(data, at).map(|value| value as i16) }

/// Follow an offset stored `slot` bytes into the table at `base`. Zero is null.
fn offset(data: &[u8], base: usize, slot: usize) -> Option<usize> {
    let value = usize::from(number(data, base + slot)?);
    (value != 0 && base + value < data.len()).then_some(base + value)
}

fn coverage(data: &[u8], table: usize, glyph: u16) -> Option<usize> {
    let count = usize::from(number(data, table + 2)?);
    let (step, format) = match number(data, table)? { 1 => (2, 1), 2 => (6, 2), _ => return None };
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = (low + high) / 2;
        let at = table + 4 + step * middle;
        let (start, end) = (number(data, at)?, number(data, if format == 1 { at } else { at + 2 })?);
        if glyph < start { high = middle; } else if glyph > end { low = middle + 1; } else {
            return Some(if format == 1 { middle } else { usize::from(number(data, at + 4)?) + usize::from(glyph - start) });
        }
    }
    None
}
