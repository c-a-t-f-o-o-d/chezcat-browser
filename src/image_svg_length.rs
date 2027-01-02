//! Lengths of SVG attributes and properties.
//! https://www.w3.org/TR/css-values-4/#lengths
use super::*;
use crate::css::{Calculation, MathKind, Percentages};

/// Calculated lengths end here, where a plain length is refused.
const LIMIT: f64 = 1e7;

/// What relative units refer to. The window of an image file is its own
/// viewport. None means that the page did not supply one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Units {
    pub(super) font: f64,
    pub(super) root: f64,
    pub(super) window: Option<Point>,
    pub(super) letters: Letters,
}

/// The sizes of ex, ch, cap, ic and lh, and then of the root, as far as a page
/// gives them.
pub(super) type Letters = [Option<f64>; 10];

/// The units of letters and lines.
const LETTERS: [&str; 10] = ["ex", "ch", "cap", "ic", "lh", "rex", "rch", "rcap", "ric", "rlh"];

impl Units {
    /// The size of a unit in pixels. None is not a unit.
    fn factor(self, unit: &str) -> ImageResult<Option<f64>> {
        let window = |side: fn(Point) -> f64| match self.window {
            Some(window) => Ok(Some(side(window) / 100.)),
            None => Err("The window size for an SVG length is unavailable.".into()),
        };
        // The small, large and dynamic window are the same without moving bars.
        let axis = unit.strip_prefix(['s', 'l', 'd']).filter(|axis| axis.starts_with('v')).unwrap_or(unit);
        match axis {
            "vw" | "vi" => return window(|(width, _)| width),
            "vh" | "vb" => return window(|(_, height)| height),
            "vmin" => return window(|(width, height)| width.min(height)),
            "vmax" => return window(|(width, height)| width.max(height)),
            _ => {}
        }
        if let Some(size) = absolute(unit) {
            return Ok(Some(size));
        }
        if let Some(size) = LETTERS.iter().position(|name| *name == unit).and_then(|at| self.letters[at]) {
            return Ok(Some(size));
        }
        Ok(Some(match unit {
            "em" | "ic" => self.font,
            "rem" | "ric" => self.root,
            // The size that the specification assumes without font metrics.
            "ex" | "ch" => self.font / 2.,
            "rex" | "rch" => self.root / 2.,
            "cap" | "rcap" | "lh" | "rlh" => return Err("SVG length unit is not implemented.".into()),
            _ => return Ok(None),
        }))
    }
}

/// Units with a fixed size in pixels.
fn absolute(unit: &str) -> Option<f64> {
    Some(match unit {
        "px" => 1.,
        "pt" => 96. / 72.,
        "pc" => 16.,
        "in" => 96.,
        "cm" => 96. / 2.54,
        "mm" => 96. / 25.4,
        "q" => 96. / 101.6,
        _ => return None,
    })
}

/// A length whose percentage still waits for its reference size.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Length {
    pub(super) pixels: f64,
    pub(super) percent: f64,
    /// Whether a plain value was a percentage, which zero does not tell.
    relative: bool,
    /// An expression that is no sum of a length and a percentage.
    math: Option<Arc<Calculation>>,
    /// The result of an expression, which is moved into the valid range
    /// where a plain value outside of it would be invalid.
    pub(super) calculated: bool,
    /// Negative results become zero.
    pub(super) floor: bool,
}

impl Length {
    pub(super) fn resolve(&self, reference: f64) -> ImageResult<f64> {
        let value = match &self.math {
            Some(math) => math.value(reference),
            None => self.pixels + self.percent * reference / 100.,
        };
        let value = if self.calculated { if value.is_nan() { 0. } else { value.clamp(-LIMIT, LIMIT) } } else { value };
        if !value.is_finite() || value.abs() > LIMIT {
            return Err("SVG length exceeds its coordinate limit.".into());
        }
        Ok(if self.floor { value.max(0.) } else { value })
    }

    /// The computed value as CSS writes it. Numbers have the precision of all
    /// lengths of a page.
    /// https://www.w3.org/TR/css-values-4/#serialize-a-math-function
    pub(super) fn text(&self) -> ImageResult<String> {
        if let Some(math) = &self.math { return Ok(math.text()); }
        // The bounds of a calculation are at the ends of the numbers.
        let bounded = |value: f64| if self.floor { value.max(0.) } else { value };
        if !self.relative && self.percent == 0. { return Ok(format!("{}px", self.resolve(0.)? as f32 + 0.)); }
        if self.pixels == 0. { return Ok(format!("{}%", bounded(self.percent) as f32 + 0.)); }
        let sign = if self.pixels < 0. { '-' } else { '+' };
        Ok(format!("calc({}% {sign} {}px)", self.percent as f32 + 0., self.pixels.abs() as f32))
    }

    /// The value for a property without negative lengths.
    pub(super) fn nonnegative(self) -> Option<Self> {
        (self.calculated || self.pixels >= 0. && self.percent >= 0.).then_some(Self { floor: self.calculated, ..self })
    }
}

/// Functions that are valid but have no implementation here.
fn open(text: &str) -> bool {
    const FUNCTIONS: [&str; 6] = ["env", "attr", "var", "calc-size", "progress", "random"];
    text.split('(').any(|part| {
        let start = part.rfind(|c: char| !c.is_ascii_alphanumeric() && c != '-').map_or(0, |at| at + 1);
        FUNCTIONS.iter().any(|name| name.eq_ignore_ascii_case(&part[start..]))
    })
}

/// Read a math function. A result without a length can use lengths inside, and
/// without `units` only those of a fixed size.
pub(super) fn calculation(text: &str, percentages: Percentages, units: Option<Units>) -> ImageResult<Option<Calculation>> {
    if open(text) {
        return Err("SVG math function is not implemented.".into());
    }
    let failure = std::cell::RefCell::new(None);
    let value = Calculation::parse(text, percentages, &|unit| match units.map_or_else(|| fixed(unit), |units| units.factor(unit)) {
        Ok(factor) => factor,
        Err(error) => {
            *failure.borrow_mut() = Some(error);
            None
        }
    });
    match failure.into_inner() {
        Some(error) => Err(error),
        None => Ok(value),
    }
}

fn fixed(unit: &str) -> ImageResult<Option<f64>> {
    if absolute(unit).is_none() && (Units { font: 0., root: 0., window: Some((0., 0.)), letters: [Some(0.); 10] }).factor(unit)?.is_some() {
        return Err("The font size for an SVG number is unavailable.".into());
    }
    Ok(absolute(unit))
}

/// The result of a math function without percentages, as a finite number.
pub(super) fn finite(value: &Calculation) -> f64 {
    value.value(0.).clamp(-1e30, 1e30)
}

/// Read a length. Only attributes and some properties accept a plain number.
/// `Ok(None)` is an invalid value.
pub(super) fn parse(text: &str, css: bool, units: Units) -> ImageResult<Option<Length>> {
    let text = text.trim();
    if text.contains('(') {
        let Some(math) = calculation(text, Percentages::Length, Some(units))? else { return Ok(None) };
        let calculated = Length { calculated: true, ..Length::default() };
        // An attribute accepts a number of user units.
        let valid = math.kind() == MathKind::LENGTH || !css && math.kind() == MathKind::NUMBER;
        return Ok(valid.then(|| match math.linear() {
            Some((pixels, percent)) => Length { pixels, percent, ..calculated },
            None => Length { math: Some(Arc::new(math)), ..calculated },
        }));
    }
    let numeric = text.strip_suffix('%').unwrap_or_else(|| text.trim_end_matches(|c: char| c.is_ascii_alphabetic()));
    let unit = text[numeric.len()..].to_ascii_lowercase();
    // The shared number reader skips separators that are invalid here.
    if numeric.starts_with(',') || numeric.ends_with(char::is_whitespace) {
        return Ok(None);
    }
    let mut reader = Numbers::new(numeric);
    let Ok(number) = reader.raw_number() else {
        return Ok(None);
    };
    if !numeric[reader.at..].trim().is_empty() {
        return Ok(None);
    }
    let factor = match unit.as_str() {
        "" if css && number != 0. => return Ok(None),
        "" | "%" => 1.,
        name => match units.factor(name)? {
            Some(factor) => factor,
            None => return Ok(None),
        },
    };
    if !number.is_finite() || number.abs() > 1e7 {
        return Err("SVG coordinate exceeds its finite 10-million-unit limit.".into());
    }
    let value = number * factor;
    Ok(Some(if unit == "%" { Length { percent: value, relative: true, ..Length::default() } } else { Length { pixels: value, ..Length::default() } }))
}

/// Split a value at separators outside of functions.
pub(super) fn pieces(text: &str, separator: fn(char) -> bool) -> impl Iterator<Item = &str> {
    let mut depth = 0usize;
    text.split(move |c: char| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => return depth == 0 && separator(c),
        }
        false
    })
}

/// The end of the arguments of a function whose opening bracket was read.
pub(super) fn closing(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    text.bytes().position(|byte| {
        match byte {
            b'(' => depth += 1,
            b')' if depth == 0 => return true,
            b')' => depth -= 1,
            _ => {}
        }
        false
    })
}

/// The units of letters and lines that a value may contain, one bit for each.
pub(super) fn letters_in(text: &str) -> u16 {
    let number = |c: char| c.is_ascii_digit() || c == '.';
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '.').fold(0, |found, word| {
        let unit = word.trim_start_matches(number);
        let at = LETTERS.iter().position(|name| unit.len() < word.len() && name.eq_ignore_ascii_case(unit));
        found | at.map_or(0, |at| 1 << at)
    })
}

/// Whether a value may contain a unit of the window.
pub(super) fn uses_window(text: &str) -> bool {
    let bytes = text.as_bytes();
    let number = |at: usize| at.checked_sub(1).is_some_and(|at| bytes[at].is_ascii_digit() || bytes[at] == b'.');
    bytes.windows(2).enumerate().any(|(at, pair)| {
        pair[0].eq_ignore_ascii_case(&b'v')
            && matches!(pair[1].to_ascii_lowercase(), b'w' | b'h' | b'i' | b'b' | b'm')
            && (number(at) || at > 0 && matches!(bytes[at - 1].to_ascii_lowercase(), b's' | b'l' | b'd') && number(at - 1))
    })
}
