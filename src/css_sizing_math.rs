//! Finite typed length-percentage arithmetic, evaluated without recursive parsing.
//! https://drafts.csswg.org/css-values-4/#calc-syntax
use super::*;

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

/// The result of an expression with units from the caller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Calculated {
    Number(f64),
    Length { pixels: f64, percent: f64 },
}

/// Evaluate calc() where `unit` gives the size of each unit. Its slot is 0 for
/// pixels and 1 for percentages.
pub(crate) fn calculate(source: &str, unit: &dyn Fn(&str) -> Option<(usize, f64)>) -> Option<Calculated> {
    Some(match calculation_with(source, unit)? {
        Value::Number(value) => Calculated::Number(value),
        Value::Length(c, _) => Calculated::Length { pixels: c[0], percent: c[1] },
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
            let end = index + translate::number_end(&source[index..])?;
            let number = source[index..end]
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())?;
            index = end;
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
    let (number, slot) = if let Some(number) = source.strip_suffix("vw") {
        (number, 4)
    } else if let Some(number) = source.strip_suffix("vh") {
        (number, 5)
    } else {
        return None;
    };
    if translate::number_end(number)? != number.len() {
        return None;
    }
    let number = number
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite() && (negative || *value >= 0.0))?;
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
pub(super) fn resolve_viewport(value: Length, environment: Option<MediaEnvironment>) -> Length {
    if let Length::Calc(value) = value {
        Length::Calc(value.viewport(environment))
    } else {
        value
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
    if source.as_bytes().contains(&0x0b)
        || !source.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("calc("))
    { return None; }
    match calculation(source, true)? {
        Value::Number(value) => Some((value, false)),
        Value::Length(c, units) if units == 2 => Some((c[1], true)),
        _ => None,
    }
}

pub(super) fn length(source: &str, negative: bool) -> Option<Length> {
    let Value::Length(c, units) = calculation(source, true)? else { return None; };
    length_value(c, units, negative)
}

// Leading preserves a unitless inherited factor or a computed length.
// Viewport terms compute later against the cascade's actual environment;
// unavailable dimensions remain unresolved before inheritance.
pub(super) fn line_height(source: &str) -> Option<LineHeight> {
    if source.as_bytes().contains(&0x0b) { return None; }
    match calculation(source, true)? {
        Value::Number(value) => (value.is_finite() && value.abs() <= f32::MAX as f64)
            .then(|| LineHeight::Factor(value.max(0.0) as f32)),
        Value::Length(c, units) =>
            length_value(c, units, false).map(LineHeight::Length),
    }
}

// A tab interval preserves the evaluator's number/length type. Parse once;
// callers retain the same declared arithmetic work and storage charge.
pub(super) fn tab_size(source: &str) -> Option<TabSize> {
    match calculation(source, true)? {
        Value::Number(value) => (value.is_finite() && value.abs() <= f32::MAX as f64)
            .then(|| TabSize::Spaces(value.max(0.0) as f32)),
        Value::Length(c, units) => {
            let length = length_value(c, units, false)?;
            (!length.has_percentage()).then_some(TabSize::Length(length))
        }
    }
}

fn length_value(c: [f64; 6], units: u8, negative: bool) -> Option<Length> {
    let percentage = units & 2 != 0;
    if !c
        .iter()
        .all(|v| v.is_finite() && v.abs() <= f32::MAX as f64)
    {
        return None;
    }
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
    let Value::Length(c, units) = calculation(source, true)? else { return None; };
    if !c.iter().all(|v| v.is_finite() && v.abs() <= 10_000.0)
    { return None; }
    Some(Length::Calc(CalculatedLength {
        coefficients: c.map(|v| v as f32),
        nonnegative: false,
        percentage: units & 2 != 0,
        units,
        literal: false,
    }))
}
