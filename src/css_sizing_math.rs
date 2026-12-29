//! Finite typed length-percentage arithmetic, evaluated without recursive parsing.
//! https://drafts.csswg.org/css-values-4/#calc-syntax
use super::*;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalculatedLength {
    pub(crate) coefficients: [f32; 6], // px, percentage, em, rem, vw, vh
    pub(crate) nonnegative: bool,
    pub(crate) percentage: bool,
    // Preserve present zero units for calculated-value serialization.
    units: u8,
    // A literal viewport dimension must not acquire a specified calc wrapper.
    literal: bool,
}
impl CalculatedLength {
    pub(crate) fn resolve(self, reference: f32, font: f32, root: f32) -> Option<f64> {
        let c = self.coefficients;
        if c[4] != 0.0 || c[5] != 0.0 {
            return None;
        }
        let value = c[0] as f64
            + c[1] as f64 * reference as f64 / 100.0
            + c[2] as f64 * font as f64
            + c[3] as f64 * root as f64;
        Some(if self.nonnegative {
            value.max(0.0)
        } else {
            value
        })
    }
    pub(crate) fn text(self) -> String {
        let c = self.coefficients;
        format!(
            "calc({}px + {}% + {}em + {}rem + {}vw + {}vh)",
            c[0], c[1], c[2], c[3], c[4], c[5]
        )
    }
    // Transform computed values resolve font lengths, but keep percentages
    // (including an explicit zero percent) until the real reference box exists.
    pub(crate) fn transform_computed(mut self, font: f32, root: f32, environment: Option<MediaEnvironment>) -> Option<Length> {
        self = self.viewport(environment);
        let pixels = self.resolve(0.0, font, root)?;
        if !pixels.is_finite() || pixels.abs() > 100_000.0 { return None; }
        if self.units & !2 != 0 { self.units = (self.units & 2) | 1; }
        self.coefficients = [pixels as f32, self.coefficients[1], 0.0, 0.0, 0.0, 0.0];
        Some(match self.units {
            1 => Length::Px(self.coefficients[0]),
            2 => Length::Percent(self.coefficients[1]),
            _ => Length::Calc(self),
        })
    }
    pub(crate) fn transform_text(self) -> String {
        if self.literal {
            for (slot, unit) in [(4, "vw"), (5, "vh")] {
                if self.units == 1 << slot {
                    let value = self.coefficients[slot];
                    return format!("{}{unit}", if value == 0.0 { 0.0 } else { value });
                }
            }
        }
        let mut text = String::from("calc(");
        let mut first = true;
        // Percentage first, then dimension units in ASCII order.
        for (slot, unit) in [(1, "%"), (2, "em"), (0, "px"), (3, "rem"), (5, "vh"), (4, "vw")] {
            if self.units & (1 << slot) == 0 { continue; }
            if !first { text.push_str(" + "); }
            first = false;
            let value = self.coefficients[slot];
            text.push_str(&format!("{}{unit}", if value == 0.0 { 0.0 } else { value }));
        }
        text.push(')');
        text
    }
    pub(super) fn viewport(mut self, environment: Option<MediaEnvironment>) -> Self {
        if self.coefficients[4] == 0.0 && self.coefficients[5] == 0.0 {
            return self;
        }
        if let Some(env) = environment.filter(|env| {
            env.width.is_finite() && env.height.is_finite() && env.width >= 0.0 && env.height >= 0.0
        }) {
            let c = &mut self.coefficients;
            let pixels =
                c[0] as f64 + c[4] as f64 * env.width / 100.0 + c[5] as f64 * env.height / 100.0;
            if pixels.is_finite() && pixels.abs() <= f32::MAX as f64 {
                c[0] = pixels as f32;
                c[4] = 0.0;
                c[5] = 0.0;
                self.units = (self.units & 15) | 1;
            }
        }
        self
    }
    // Leading percentages use the defining font, unlike element-relative
    // translation percentages. Preserve unavailable viewport terms while
    // freezing every other term before inheritance, without allocating.
    pub(super) fn leading_computed(mut self, font: f32, root: f32,
        environment: Option<MediaEnvironment>) -> Self {
        self = self.viewport(environment);
        if self.coefficients[4] == 0.0 && self.coefficients[5] == 0.0 {
            return self;
        }
        let c = &mut self.coefficients;
        c[0] = (c[0] as f64 + c[1] as f64 * font as f64 / 100.0
            + c[2] as f64 * font as f64 + c[3] as f64 * root as f64)
            .clamp(-(f32::MAX as f64), f32::MAX as f64) as f32;
        c[1] = 0.0;
        c[2] = 0.0;
        c[3] = 0.0;
        self.units = (self.units & 48) | 1;
        self.percentage = false;
        self
    }
    pub(super) fn inherited(mut self, parent: &Style) -> Self {
        let c = &mut self.coefficients;
        c[0] = (c[0] as f64
            + c[2] as f64 * parent.font_size as f64
            + c[3] as f64 * parent.root_font_size as f64)
            .clamp(-(f32::MAX as f64), f32::MAX as f64) as f32;
        c[2] = 0.0;
        c[3] = 0.0;
        if self.units & 12 != 0 { self.units = (self.units & !12) | 1; }
        self
    }
    /// One number of pixels where nothing else is a part of the length.
    pub(super) fn shortest(self) -> Length {
        if self.percentage || self.coefficients[1..].iter().any(|part| *part != 0.0) { return Length::Calc(self); }
        let pixels = self.coefficients[0].clamp(-100_000.0, 100_000.0);
        Length::Px(if self.nonnegative { pixels.max(0.0) } else { pixels })
    }
}
/// A length that is more than a sum of units, such as the least of some.
#[derive(Clone, Debug, PartialEq)]
pub struct MathLength {
    math: math::Calculation,
    negative: bool,
    /// Written without a function around it, as in `1vmin`.
    literal: bool,
}

impl MathLength {
    /// The shortest form of a calculated length.
    fn length(math: math::Calculation, negative: bool) -> Length {
        let limit = |value: f64| if negative { value } else { value.max(0.0) }.clamp(-100_000.0, 100_000.0) as f32;
        if math.unknown() == 0 {
            match (math.has_percent(), math.linear()) {
                (false, _) => return Length::Px(limit(math.value(0.0))),
                (true, Some((pixels, percent))) if pixels == 0.0 && percent.is_finite() => return Length::Percent(limit(percent)),
                (true, Some((pixels, percent))) if pixels.is_finite() && percent.is_finite() => return Length::Calc(CalculatedLength {
                    coefficients: [pixels as f32, percent as f32, 0.0, 0.0, 0.0, 0.0],
                    nonnegative: !negative,
                    percentage: true,
                    units: 3,
                    literal: false,
                }),
                _ => {}
            }
        }
        Length::Math(Arc::new(Self { math, negative, literal: false }))
    }
    pub(crate) fn has_percentage(&self) -> bool { self.math.has_percent() }
    /// Whether the window or the letters of a font have to be known first.
    fn waits(&self) -> bool { self.math.unknown() & (1 << math::WIDTH | 1 << math::HEIGHT | math::LETTERS) != 0 }
    /// Whether the fonts of the element and of the root are a part of it.
    pub(super) fn fonts(&self) -> [bool; 2] {
        [1 << math::FONT | math::LETTERS & !math::ROOT_LETTERS, 1 << math::ROOT | math::ROOT_LETTERS].map(|sizes| self.math.unknown() & sizes != 0)
    }
    pub(crate) fn resolve(&self, reference: f32, font: f32, root: f32) -> Option<f64> {
        if self.waits() { return None; }
        let value = self.math.with(Self::sizes(font, root), None).value(reference.into());
        Some(if self.negative { value } else { value.max(0.0) })
    }
    fn viewport(&self, units: super::glyph_units::Units<'_>) -> Option<Length> {
        let sizes = Some(self.waits()).filter(|waits| *waits).map(|_| units.sizes(self.math.unknown()))?;
        sizes.iter().any(Option::is_some).then(|| Self::length(self.math.with(sizes, None), self.negative))
    }
    fn sizes(font: f32, root: f32) -> math::Sizes {
        let mut sizes = [None; math::SIZES];
        (sizes[usize::from(math::FONT)], sizes[usize::from(math::ROOT)]) = (Some(font.into()), Some(root.into()));
        sizes
    }
    /// Put in the fonts, and the size that percentages refer to.
    pub(super) fn fixed(&self, font: f32, root: f32, reference: Option<f32>) -> Length {
        Self::length(self.math.with(Self::sizes(font, root), reference.map(f64::from)), self.negative)
    }
    pub(crate) fn text(&self) -> String {
        let text = self.math.text();
        text.strip_prefix("calc(").and_then(|text| text.strip_suffix(')')).filter(|_| self.literal).map_or_else(|| text.clone(), str::to_owned)
    }
    pub(super) fn negated(&self) -> Length { Self::length(self.math.negated(), true) }
}

/// The sum of two lengths whose fonts are known.
pub(super) fn sum(first: &Length, second: &Length) -> Option<Length> {
    let math = |length: &Length| Some(match length {
        Length::Px(value) => math::Calculation::sum(f64::from(*value), 0.0),
        Length::Percent(value) => math::Calculation::sum(0.0, f64::from(*value)),
        Length::Calc(value) if value.coefficients[2..].iter().all(|part| *part == 0.0) =>
            math::Calculation::sum(f64::from(value.coefficients[0]), f64::from(value.coefficients[1])),
        Length::Math(value) => value.math.clone(),
        _ => return None,
    });
    Some(MathLength::length(math(first)?.plus(&math(second)?), true))
}

fn general(source: &str, percentages: Percentages) -> Option<math::Calculation> {
    if source.len() > MAX_GROUPED_BOX_BYTES || !source.is_ascii() || source.bytes().any(|byte| byte == 0x0b) { return None; }
    math::Calculation::parse_with_units(source, percentages)
}

#[derive(Clone, Copy)]
enum Value {
    Number(f64),
    Length([f64; 6], u8),
}
impl Value {
    fn scale(self, factor: f64) -> Option<Self> {
        let value = match self {
            Self::Number(value) => Self::Number(value * factor),
            Self::Length(c, p) => Self::Length(c.map(|v| v * factor), p),
        };
        match value {
            Self::Number(v) if v.is_finite() => Some(value),
            Self::Length(c, _) if c.iter().all(|v| v.is_finite()) => Some(value),
            _ => None,
        }
    }
    fn combine(self, other: Self, op: u8) -> Option<Self> {
        match (self, other, op) {
            (Self::Number(a), Self::Number(b), b'+') => Self::Number(a + b).scale(1.0),
            (Self::Number(a), Self::Number(b), b'-') => Self::Number(a - b).scale(1.0),
            (Self::Length(a, pa), Self::Length(b, pb), b'+' | b'-') => {
                let sign = if op == b'+' { 1.0 } else { -1.0 };
                Self::Length(std::array::from_fn(|i| a[i] + sign * b[i]), pa | pb).scale(1.0)
            }
            (value, Self::Number(factor), b'*') | (Self::Number(factor), value, b'*') => {
                value.scale(factor)
            }
            (value, Self::Number(divisor), b'/') if divisor != 0.0 => value.scale(1.0 / divisor),
            _ => None,
        }
    }
}
fn reduce(values: &mut Vec<Value>, op: u8) -> Option<()> {
    let right = values.pop()?;
    let left = values.pop()?;
    values.push(left.combine(right, op)?);
    Some(())
}
fn precedence(op: u8) -> u8 {
    if matches!(op, b'*' | b'/') {
        2
    } else {
        1
    }
}
// Fixed CSS absolute-unit ratios, shared by literal translations and the
// existing physical-length calculation consumer. No environment is required.
pub(super) fn physical_factor(unit: &str) -> Option<f64> {
    for (name, factor) in [("in", 96.0), ("cm", 96.0 / 2.54),
        ("mm", 96.0 / 25.4), ("q", 96.0 / 101.6)] {
        if unit.eq_ignore_ascii_case(name) { return Some(factor); }
    }
    None
}

/// The slot and the factor of each unit that style sheets of a page support.
fn page_unit(unit: &str, physical_units: bool) -> Option<(usize, f64)> {
    Some(match unit {
        "px" => (0, 1.0),
        "pt" => (0, 4.0 / 3.0),
        "pc" => (0, 16.0),
        "in" | "cm" | "mm" | "q" if physical_units => (0, physical_factor(unit)?),
        "%" => (1, 1.0),
        "em" => (2, 1.0),
        "rem" => (3, 1.0),
        "vw" => (4, 1.0),
        "vh" => (5, 1.0),
        _ => return None,
    })
}

fn expression(source: &str, page: &dyn Fn(&str) -> Option<(usize, f64)>) -> Option<Value> {
    let bytes = source.as_bytes();
    let mut index = 0;
    let mut operand = true;
    let mut values = Vec::new();
    let mut operators = Vec::new();
    // Existing declaration bytes bound the maximum token/stack storage.
    values.try_reserve_exact(source.len() / 3 + 2).ok()?;
    operators.try_reserve_exact(source.len()).ok()?;
    while index < bytes.len() {
        if bytes[index].is_ascii_whitespace() {
            index += 1;
            continue;
        }
        if operand {
            if bytes[index] == b'(' {
                operators.push(b'(');
                index += 1;
                continue;
            }
            if source[index..].starts_with("calc(") {
                operators.push(b'(');
                index += 5;
                continue;
            }
            let (number, rest) = syntax::number(&source[index..])?;
            index = source.len() - rest.len();
            let start = index;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphabetic() || bytes[index] == b'%')
            {
                index += 1;
            }
            let unit = &source[start..index];
            let value = if unit.is_empty() {
                Value::Number(number)
            } else {
                let (slot, factor) = page(unit)?;
                let mut c = [0.0; 6];
                c[slot] = number * factor;
                Value::Length(c, 1 << slot)
            };
            values.push(value);
            operand = false;
        } else if bytes[index] == b')' {
            while operators.last().is_some_and(|&op| op != b'(') {
                reduce(&mut values, operators.pop()?)?;
            }
            if operators.pop() != Some(b'(') {
                return None;
            }
            index += 1;
        } else {
            let op = bytes[index];
            if !matches!(op, b'+' | b'-' | b'*' | b'/') {
                return None;
            }
            if matches!(op, b'+' | b'-')
                && (!index
                    .checked_sub(1)
                    .and_then(|i| bytes.get(i))
                    .is_some_and(u8::is_ascii_whitespace)
                    || !bytes.get(index + 1).is_some_and(u8::is_ascii_whitespace))
            {
                return None;
            }
            while operators
                .last()
                .is_some_and(|&prior| prior != b'(' && precedence(prior) >= precedence(op))
            {
                reduce(&mut values, operators.pop()?)?;
            }
            operators.push(op);
            index += 1;
            operand = true;
        }
    }
    if operand {
        return None;
    }
    while let Some(op) = operators.pop() {
        if op == b'(' {
            return None;
        }
        reduce(&mut values, op)?;
    }
    (values.len() == 1).then(|| values[0])
}
pub(super) fn cost(source: &str) -> (usize, usize) {
    cost_bytes(source.len())
}
pub(super) fn cost_bytes(bytes: usize) -> (usize, usize) {
    let values = (bytes / 3 + 2).saturating_mul(std::mem::size_of::<Value>());
    (
        bytes.saturating_mul(16),
        values.saturating_add(bytes).saturating_mul(2),
    )
}
pub(super) fn viewport_literal(source: &str, negative: bool) -> Option<Length> {
    let source = source.trim_ascii();
    if !source.is_ascii() || source.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let source = source.to_ascii_lowercase();
    let slot = if source.ends_with("vw") { 4 } else { 5 };
    let Some(number) = source.strip_suffix("vw").or_else(|| source.strip_suffix("vh"))
        .filter(|number| number.ends_with(|end: char| end.is_ascii_digit())) else {
        let (number, unit) = syntax::number(&source).filter(|(value, unit)| math::waits(unit) && (negative || *value >= 0.0))?;
        return math::Calculation::single(number.clamp(-10_000.0, 10_000.0), unit)
            .map(|math| Length::Math(Arc::new(MathLength { math, negative, literal: true })));
    };
    let number = syntax::whole_number(number).filter(|value| negative || *value >= 0.0)? as f32;
    let mut c = [0.0; 6];
    c[slot] = number.clamp(-10_000.0, 10_000.0);
    Some(Length::Calc(CalculatedLength {
        coefficients: c,
        nonnegative: !negative,
        percentage: false,
        units: 1 << slot,
        literal: true,
    }))
}
/// Put in the window, and the letters and lines of the fonts.
pub(super) fn resolve_viewport<'a>(value: Length, units: impl Into<super::glyph_units::Units<'a>>) -> Length {
    let units = units.into();
    match value {
        Length::Calc(value) => Length::Calc(value.viewport(units.window())),
        Length::Math(ref math) => math.viewport(units).unwrap_or(value),
        value => value,
    }
}

fn calculation(source: &str, physical_units: bool) -> Option<Value> {
    calculation_with(source, &|unit| page_unit(unit, physical_units))
}

fn calculation_with(source: &str, unit: &dyn Fn(&str) -> Option<(usize, f64)>) -> Option<Value> {
    let source = source.trim_ascii();
    if source.len() > MAX_GROUPED_BOX_BYTES || !source.is_ascii() { return None; }
    let source = source.to_ascii_lowercase();
    let body = source.strip_prefix("calc(")?.strip_suffix(')')?;
    expression(body, unit)
}

// Opacity accepts either a number or a percentage, never a length-percentage.
// Retain the percentage type through arithmetic and specified serialization;
// conversion to the unit interval belongs to the opacity computed-value stage.
pub(super) fn opacity(source: &str) -> Option<(f64, bool)> {
    let math = general(source, Percentages::Separate)?;
    let value = math.value(0.0).clamp(-f64::from(f32::MAX), f64::from(f32::MAX));
    match math.kind() {
        MathKind::NUMBER => Some((value, false)),
        MathKind::PERCENT => Some((value, true)),
        _ => None,
    }
}

pub(super) fn length(source: &str, negative: bool) -> Option<Length> {
    if let Some(Value::Length(c, units)) = calculation(source, true) { return length_value(c, units, negative); }
    let math = general(source, Percentages::Length).filter(|math| math.kind() == MathKind::LENGTH)?;
    Some(MathLength::length(math, negative))
}

// Leading preserves a unitless inherited factor or a computed length.
// Viewport terms compute later against the cascade's actual environment;
// unavailable dimensions remain unresolved before inheritance.
pub(super) fn line_height(source: &str) -> Option<LineHeight> {
    if source.as_bytes().contains(&0x0b) { return None; }
    number(source).map(LineHeight::Factor).or_else(|| length(source, false).map(LineHeight::Length))
}

// A tab interval preserves the evaluator's number/length type. Parse once;
// callers retain the same declared arithmetic work and storage charge.
pub(super) fn tab_size(source: &str) -> Option<TabSize> {
    number(source).map(TabSize::Spaces)
        .or_else(|| length(source, false).filter(|length| !length.has_percentage()).map(TabSize::Length))
}

/// A calculated number. Infinity ends at the largest number.
pub(super) fn any_number(source: &str) -> Option<f64> {
    let math = general(source, Percentages::Invalid).filter(|math| math.kind() == MathKind::NUMBER)?;
    Some(math.value(0.0).clamp(-f64::from(f32::MAX), f64::from(f32::MAX)))
}

/// A calculated number as a whole one. A half goes up.
/// https://www.w3.org/TR/css-values-4/#calc-integer
pub(super) fn integer(source: &str) -> Option<i32> {
    // The conversion ends at the limits of its type.
    any_number(source).map(|value| (value + 0.5).floor() as i32)
}

/// How a calculated number is written in a declaration.
pub(super) fn number_text(source: &str) -> Option<String> {
    general(source, Percentages::Invalid).filter(|math| math.kind() == MathKind::NUMBER).map(|math| math.text())
}

/// A calculated number that is not below zero.
fn number(source: &str) -> Option<f32> {
    any_number(source).map(|value| value.max(0.0) as f32)
}

fn length_value(c: [f64; 6], units: u8, negative: bool) -> Option<Length> {
    let percentage = units & 2 != 0;
    if c.iter().any(|v| v.is_nan()) { return None; }
    let c = c.map(|v| v.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)));
    let nonzero = c.iter().filter(|&&v| v != 0.0).count();
    if nonzero <= 1 {
        let slot = c
            .iter()
            .position(|&v| v != 0.0)
            .unwrap_or(if percentage { 1 } else { 0 });
        if slot < 4 && (!percentage || slot == 1) {
            let value = if negative { c[slot] } else { c[slot].max(0.0) };
            return length_with_unit(
                value.clamp(-10_000.0, 10_000.0) as f32,
                ["px", "%", "em", "rem"][slot],
            );
        }
    }
    Some(Length::Calc(CalculatedLength {
        coefficients: c.map(|v| v as f32),
        nonnegative: !negative,
        percentage,
        units,
        literal: false,
    }))
}


// Keep the transform coefficient bound instead of clamping it. Its computed
// consumer resolves viewport terms from the actual supplied CSS environment.
// The outer transform grammar checks source size/depth before this evaluator.
pub(super) fn transform_length(source: &str) -> Option<Length> {
    if source.as_bytes().contains(&0x0b) { return None; }
    if let Some(Value::Length(c, units)) = calculation(source, true) {
        if !c.iter().all(|v| v.is_finite() && v.abs() <= 10_000.0) { return None; }
        return Some(Length::Calc(CalculatedLength {
            coefficients: c.map(|v| v as f32),
            nonnegative: false,
            percentage: units & 2 != 0,
            units,
            literal: false,
        }));
    }
    let math = general(source, Percentages::Length).filter(|math| math.kind() == MathKind::LENGTH)?;
    // The text of the declaration keeps the function, also around one number
    // and around infinity. Computing the value brings it into its range.
    Some(match math.linear().filter(|_| math.unknown() == 0) {
        Some((pixels, percent)) if pixels.is_finite() && percent.is_finite() => Length::Calc(CalculatedLength {
            coefficients: [pixels as f32, percent as f32, 0.0, 0.0, 0.0, 0.0],
            nonnegative: false,
            percentage: math.has_percent(),
            units: 1 | u8::from(math.has_percent()) << 1,
            literal: false,
        }),
        _ => Length::Math(Arc::new(MathLength { math, negative: true, literal: false })),
    })
}
