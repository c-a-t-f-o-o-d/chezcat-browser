//! Bounded translation functions and matrices from the real author cascade.
//! https://www.w3.org/TR/css-transforms-1/#transform-property
use super::*;

pub(crate) const MAX_TRANSFORM_BYTES: usize = 2048;
const MAX_FUNCTIONS: usize = 32;

fn trim(source: &str) -> &str {
    source.trim_matches(|ch| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{000c}'))
}

pub(crate) fn source_cost(bytes: usize) -> (usize, usize) {
    // Prepay the typed arithmetic stacks and scan before parsing or allocating.
    // Across a list, total coordinate bytes are bounded by declaration bytes.
    let (math_work, math_copies) = sizing_math::cost_bytes(bytes);
    (
        bytes.max(1).div_ceil(64).saturating_mul(512).saturating_add(math_work),
        bytes.saturating_mul(64).saturating_add(math_copies),
    )
}

pub(super) fn preflight(meter: &mut CssBudget<'_>, bytes: usize) -> Result<(), String> {
    let (work, copies) = source_cost(bytes);
    meter.work(work)?;
    meter.copies(copies)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Transform {
    None,
    Translate { x: Length, y: Length },
    // Keep percentages until the actual reference box is measured. Translation
    // matrices compose by adding offsets; no affine operation is admitted here.
    TranslateSum { pixels: [f64; 2], percentages: [f64; 2] },
}

impl Transform {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub fn establishes_containing_block(&self) -> bool {
        !self.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TransformSyntax {
    Invalid,
    Unsupported,
}

#[derive(Clone, Copy)]
enum Function {
    Translate(bool),
    X,
    Y,
    Z,
    Three,
    Matrix(bool),
    Individual,
}

#[derive(Clone)]
struct Translation {
    function: Function,
    x: Length,
    y: Length,
}

enum Value {
    Translation(Translation),
    Translations(Vec<Translation>),
    None,
    Initial,
    Inherit,
    Revert,
    RevertLayer,
    Unsupported,
}

// A CSS number, not Rust's wider floating-point spelling grammar. The suffix
// remains separate, so an exponent cannot consume the 'e' in an em unit.
pub(super) fn number_end(source: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut end = usize::from(matches!(bytes.first(), Some(b'+') | Some(b'-')));
    let start = end;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    let integral = end != start;
    if bytes.get(end) == Some(&b'.') {
        end += 1;
        let start = end;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        if end == start {
            return None;
        }
    } else if !integral {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e') | Some(b'E')) {
        let mut exponent = end + 1;
        if matches!(bytes.get(exponent), Some(b'+') | Some(b'-')) {
            exponent += 1;
        }
        let start = exponent;
        while bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
            exponent += 1;
        }
        if exponent != start {
            end = exponent;
        }
    }
    Some(end)
}

pub(super) fn length(source: &str, percentage: bool) -> Result<Length, TransformSyntax> {
    let source = trim(source);
    if source.contains('(') {
        math_value(source)?;
        // X/Y have length-percentage consumers. Math in the third coordinate
        // stays refused, preserving the exact zero-z capability boundary.
        if percentage {
            if let Some(value) = sizing_math::transform_length(source) { return Ok(value); }
        }
        return Err(unsupported(source, math::is_length(source)));
    }
    if !source.is_ascii() || source.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return Err(TransformSyntax::Invalid);
    }
    let end = number_end(source).ok_or(TransformSyntax::Invalid)?;
    let number = source[..end]
        .parse::<f32>()
        .map_err(|_| TransformSyntax::Unsupported)?;
    if !number.is_finite() || number.abs() > 10_000.0 {
        return Err(TransformSyntax::Unsupported);
    }
    let unit = &source[end..];
    if unit == "%" {
        return if percentage {
            Ok(Length::Percent(number))
        } else {
            Err(TransformSyntax::Invalid)
        };
    }
    if unit.is_empty() {
        return if number == 0.0 {
            Ok(Length::Px(0.0))
        } else {
            Err(TransformSyntax::Invalid)
        };
    }
    if ["px", "em", "rem", "pt", "pc"]
        .iter()
        .any(|name| unit.eq_ignore_ascii_case(name))
    {
        return parse_length(source, false, true).ok_or(TransformSyntax::Invalid);
    }
    if let Some(factor) = sizing_math::physical_factor(unit) {
        // Keep the existing admitted coordinate range after conversion too,
        // so canonical px serialization remains valid on native readback.
        let pixels = number * factor as f32;
        return if pixels.is_finite() && pixels.abs() <= 10_000.0 {
            Ok(Length::Px(pixels))
        } else { Err(TransformSyntax::Unsupported) };
    }
    if percentage && math::page_unit(&unit.to_ascii_lowercase()) {
        return sizing_math::viewport_literal(source, true).ok_or(TransformSyntax::Unsupported);
    }
    // Known CSS lengths outside the existing finite length consumer are a
    // capability boundary, rather than successful identity translations.
    if [
        "ex", "ch", "cap", "ic", "lh", "rlh", "rex", "rch", "rcap", "ric",
        "vw", "vh", "vi", "vb", "vmin", "vmax",
        "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
    ]
    .iter()
    .any(|name| unit.eq_ignore_ascii_case(name))
    {
        return Err(TransformSyntax::Unsupported);
    }
    Err(TransformSyntax::Invalid)
}

// The admitted plane requires mathematical zero, not a nonzero significand
// rounded to zero by float underflow. Validate the original length first so
// grammar errors retain their existing precedence over capability refusals.
fn zero_z(source: &str) -> Result<Length, TransformSyntax> {
    let source = trim(source);
    let length = length(source, false)?;
    let end = number_end(source).ok_or(TransformSyntax::Invalid)?;
    if source[..end].split(['e', 'E']).next().unwrap_or("")
        .bytes().any(|byte| matches!(byte, b'1'..=b'9')) {
        return Err(TransformSyntax::Unsupported);
    }
    Ok(length)
}

fn function(source: &str) -> Result<(&str, &str, &str), TransformSyntax> {
    let open = source.find('(').ok_or(TransformSyntax::Invalid)?;
    let name = &source[..open];
    if name.is_empty()
        || !name.bytes().all(|byte| byte.is_ascii_alphanumeric())
        || !name.as_bytes()[0].is_ascii_alphabetic()
    {
        return Err(TransformSyntax::Invalid);
    }
    let mut depth = 1usize;
    for (index, byte) in source.as_bytes().iter().copied().enumerate().skip(open + 1) {
        match byte {
            b'(' => {
                depth += 1;
                if depth > 32 {
                    return Err(TransformSyntax::Unsupported);
                }
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Ok((name, &source[open + 1..index], &source[index + 1..]));
                }
            }
            b'\'' | b'"' | b'\\' | b'[' | b']' | b'{' | b'}' => {
                return Err(TransformSyntax::Invalid)
            }
            _ => {}
        }
    }
    Err(TransformSyntax::Invalid)
}

fn combine<T, U>(
    first: Result<T, TransformSyntax>,
    second: Result<U, TransformSyntax>,
) -> Result<(T, U), TransformSyntax> {
    match (first, second) {
        (Err(TransformSyntax::Invalid), _) | (_, Err(TransformSyntax::Invalid)) => {
            Err(TransformSyntax::Invalid)
        }
        (Err(error), _) | (_, Err(error)) => Err(error),
        (Ok(first), Ok(second)) => Ok((first, second)),
    }
}

struct Arguments<'a> {
    values: [Option<&'a str>; 16],
    count: usize,
}
impl<'a> Arguments<'a> {
    fn push(&mut self, value: &'a str) -> Result<(), TransformSyntax> {
        let value = trim(value);
        if value.is_empty() || self.count == self.values.len() {
            return Err(TransformSyntax::Invalid);
        }
        self.values[self.count] = Some(value);
        self.count += 1;
        Ok(())
    }
    fn get(&self, index: usize) -> &'a str {
        self.values[index].expect("arity checked before argument access")
    }
}

fn arguments(source: &str) -> Result<Arguments<'_>, TransformSyntax> {
    let mut result = Arguments {
        values: [None; 16],
        count: 0,
    };
    if trim(source).is_empty() {
        return Ok(result);
    }
    let mut start = 0;
    let mut depth = 0usize;
    for (index, byte) in source.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.checked_sub(1).ok_or(TransformSyntax::Invalid)?,
            b',' if depth == 0 => {
                result.push(&source[start..index])?;
                start = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(TransformSyntax::Invalid);
    }
    result.push(&source[start..])?;
    Ok(result)
}

// Admit only a balanced known math function boundary. The typed X/Y length
// consumer evaluates calc; other consumers retain their capability refusal.
pub(super) fn math_value(source: &str) -> Result<(), TransformSyntax> {
    let (name, body, rest) = function(source)?;
    if !trim(rest).is_empty()
        || trim(body).is_empty()
        || ![
            "calc", "min", "max", "clamp", "round", "mod", "rem", "sin", "cos", "tan", "asin",
            "acos", "atan", "atan2", "pow", "sqrt", "hypot", "log", "exp", "abs", "sign",
        ]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
    {
        return Err(TransformSyntax::Invalid);
    }
    Ok(())
}

/// A calculation that gives another type is not valid. The value of env() is
/// not known here.
fn unsupported(source: &str, fits: bool) -> TransformSyntax {
    if fits || source.to_ascii_lowercase().contains("env(") { TransformSyntax::Unsupported } else { TransformSyntax::Invalid }
}

fn numeric(source: &str, percentage: bool) -> Result<f64, TransformSyntax> {
    let source = trim(source);
    if source.contains('(') {
        math_value(source)?;
        return Err(unsupported(source, math::is(source, math::Kind::NUMBER) || percentage && math::is(source, math::Kind::PERCENT)));
    }
    let end = number_end(source).ok_or(TransformSyntax::Invalid)?;
    if end != source.len() && !(percentage && &source[end..] == "%") {
        return Err(TransformSyntax::Invalid);
    }
    let value = source[..end]
        .parse::<f64>()
        .map_err(|_| TransformSyntax::Unsupported)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(TransformSyntax::Unsupported)
    }
}

fn angle(source: &str) -> Result<(), TransformSyntax> {
    let source = trim(source);
    if source.contains('(') {
        math_value(source)?;
        return Err(unsupported(source, math::is(source, math::Kind::ANGLE)));
    }
    let end = number_end(source).ok_or(TransformSyntax::Invalid)?;
    let value = numeric(&source[..end], false)?;
    let unit = &source[end..];
    if unit.is_empty() && value == 0.0
        || ["deg", "grad", "rad", "turn"]
            .iter()
            .any(|known| unit.eq_ignore_ascii_case(known))
    {
        Ok(())
    } else {
        Err(TransformSyntax::Invalid)
    }
}

fn unsupported_function(name: &str, arguments: &Arguments<'_>) -> Result<(), TransformSyntax> {
    let (minimum, maximum) = if name.eq_ignore_ascii_case("matrix") {
        (6, 6)
    } else if name.eq_ignore_ascii_case("matrix3d") {
        (16, 16)
    } else if name.eq_ignore_ascii_case("scale3d") {
        (3, 3)
    } else if name.eq_ignore_ascii_case("rotate3d") {
        (4, 4)
    } else if name.eq_ignore_ascii_case("scale") || name.eq_ignore_ascii_case("skew") {
        (1, 2)
    } else {
        (1, 1)
    };
    if !(minimum..=maximum).contains(&arguments.count) {
        return Err(TransformSyntax::Invalid);
    }
    for index in 0..arguments.count {
        let source = arguments.get(index);
        let result = if name.eq_ignore_ascii_case("translateZ") {
            length(source, false).map(|_| ())
        } else if name.eq_ignore_ascii_case("perspective") {
            if source.eq_ignore_ascii_case("none") {
                Ok(())
            } else {
                if let Some(end) = number_end(source) {
                    if numeric(&source[..end], false).is_ok_and(|value| value < 0.0) {
                        return Err(TransformSyntax::Invalid);
                    }
                }
                length(source, false).map(|_| ())
            }
        } else if name
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("skew"))
            || name
                .get(..6)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("rotate"))
                && (!name.eq_ignore_ascii_case("rotate3d") || index == 3)
        {
            angle(source)
        } else {
            numeric(
                source,
                name.get(..5)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("scale")),
            )
            .map(|_| ())
        };
        if matches!(result, Err(TransformSyntax::Invalid)) {
            return result;
        }
    }
    Ok(())
}

fn translation_matrix(name: &str, arguments: &Arguments<'_>) -> Result<Translation, TransformSyntax> {
    // Validate every argument first, including invalid tokens after an otherwise
    // unsupported number. Keep the original arity and invalid-tail precedence.
    unsupported_function(name, arguments)?;
    let three = name.eq_ignore_ascii_case("matrix3d");
    let mut values = [0.0f64; 16];
    for (index, value) in values.iter_mut().enumerate().take(arguments.count) {
        *value = numeric(arguments.get(index), false)?;
    }
    // Classify before narrowing to the existing f32 length representation. A
    // nearly-identity affine matrix must not silently become a translation.
    let (x, y) = if three {
        for (index, value) in values.iter().copied().enumerate() {
            if matches!(index, 12 | 13) { continue; }
            let expected = if matches!(index, 0 | 5 | 10 | 15) { 1.0 } else { 0.0 };
            if value != expected { return Err(TransformSyntax::Unsupported); }
        }
        (values[12], values[13])
    } else {
        if values[..4] != [1.0, 0.0, 0.0, 1.0] {
            return Err(TransformSyntax::Unsupported);
        }
        (values[4], values[5])
    };
    // Matrix translation coordinates are CSS pixels. Preserve the same finite
    // admitted coordinate range as the original translation function parser.
    if x.abs() > 10_000.0 || y.abs() > 10_000.0 {
        return Err(TransformSyntax::Unsupported);
    }
    Ok(Translation { function: Function::Matrix(three), x: Length::Px(x as f32), y: Length::Px(y as f32) })
}

fn translation(name: &str, arguments: &str) -> Result<Translation, TransformSyntax> {
    let arguments = self::arguments(arguments)?;
    if name.eq_ignore_ascii_case("matrix") || name.eq_ignore_ascii_case("matrix3d") {
        return translation_matrix(name, &arguments);
    }
    let function = if name.eq_ignore_ascii_case("translate") {
        Function::Translate(false)
    } else if name.eq_ignore_ascii_case("translateX") {
        Function::X
    } else if name.eq_ignore_ascii_case("translateY") {
        Function::Y
    } else if name.eq_ignore_ascii_case("translateZ") {
        Function::Z
    } else if name.eq_ignore_ascii_case("translate3d") {
        Function::Three
    } else if [
        "scale",
        "scaleX",
        "scaleY",
        "scaleZ",
        "scale3d",
        "rotate",
        "rotateX",
        "rotateY",
        "rotateZ",
        "rotate3d",
        "skew",
        "skewX",
        "skewY",
        "perspective",
    ]
    .iter()
    .any(|known| name.eq_ignore_ascii_case(known))
    {
        unsupported_function(name, &arguments)?;
        return Err(TransformSyntax::Unsupported);
    } else {
        return Err(TransformSyntax::Invalid);
    };
    if arguments.count == 0 {
        return Err(TransformSyntax::Invalid);
    }
    let first = arguments.get(0);
    let second = (arguments.count > 1).then(|| arguments.get(1));
    let third = (arguments.count > 2).then(|| arguments.get(2));
    if arguments.count > 3 {
        return Err(TransformSyntax::Invalid);
    }
    let zero = Length::Px(0.0);
    match (function, second, third) {
        (Function::Translate(_), second, None) => {
            let (x, y) = combine(
                length(first, true),
                second.map_or(Ok(zero), |source| length(source, true)),
            )?;
            Ok(Translation {
                function: Function::Translate(second.is_some()),
                x,
                y,
            })
        }
        (Function::X, None, None) => Ok(Translation {
            function,
            x: length(first, true)?,
            y: zero,
        }),
        (Function::Y, None, None) => Ok(Translation {
            function,
            x: zero,
            y: length(first, true)?,
        }),
        (Function::Z, None, None) => {
            zero_z(first)?;
            Ok(Translation { function, x: zero.clone(), y: zero })
        }
        (Function::Three, Some(second), Some(third)) => {
            let ((x, y), z) = combine(
                combine(length(first, true), length(second, true)),
                zero_z(third),
            )?;
            if z.resolve(0.0, 1.0, 1.0) != Some(0.0) {
                return Err(TransformSyntax::Unsupported);
            }
            Ok(Translation { function, x, y })
        }
        _ => Err(TransformSyntax::Invalid),
    }
}

fn value(source: &str) -> Result<Value, TransformSyntax> { value_for(source, false) }

fn value_for(source: &str, individual: bool) -> Result<Value, TransformSyntax> {
    let source = trim(source);
    if source.len() > MAX_TRANSFORM_BYTES {
        return Err(TransformSyntax::Unsupported);
    }
    for (keyword, value) in [
        ("none", Value::None),
        ("initial", Value::Initial),
        ("unset", Value::Initial),
        ("inherit", Value::Inherit),
        ("revert", Value::Revert),
        ("revert-layer", Value::RevertLayer),
    ] {
        if source.eq_ignore_ascii_case(keyword) {
            return Ok(value);
        }
    }
    if individual { return individual_value(source); }
    let mut remaining = source;
    let mut count = 0;
    let mut first: Option<Translation> = None;
    let mut translations = Vec::new();
    let mut unsupported = false;
    while !remaining.is_empty() {
        if count == MAX_FUNCTIONS {
            return Ok(Value::Unsupported);
        }
        let (name, arguments, rest) = function(remaining)?;
        match translation(name, arguments) {
            Ok(parsed) => {
                if let Some(first) = &first {
                    // Allocate only for a real list. The existing bounded CSS
                    // source preflight covers these at most 32 parsed terms.
                    if count == 1 {
                        translations.try_reserve(2).map_err(|_| TransformSyntax::Unsupported)?;
                        translations.push(first.clone());
                    }
                    translations.try_reserve(1).map_err(|_| TransformSyntax::Unsupported)?;
                    translations.push(parsed);
                } else {
                    first = Some(parsed);
                }
            },
            Err(TransformSyntax::Unsupported) => unsupported = true,
            Err(error) => return Err(error),
        }
        count += 1;
        remaining = trim(rest);
    }
    match (count, unsupported, first) {
        (1, false, Some(parsed)) => Ok(Value::Translation(parsed)),
        (0, _, _) => Err(TransformSyntax::Invalid),
        (_, false, Some(_)) => Ok(Value::Translations(translations)),
        _ => Ok(Value::Unsupported),
    }
}

pub(super) fn valid_declaration(source: &str) -> bool {
    !matches!(value(source), Err(TransformSyntax::Invalid)) || custom_properties::has_var(source)
}

fn length_text(length: Length) -> String {
    let (number, unit) = match length {
        Length::Px(number) => (number, "px"),
        Length::Percent(number) => (number, "%"),
        Length::Em(number) => (number, "em"),
        Length::Rem(number) => (number, "rem"),
        Length::Auto => unreachable!("transform grammar never admits auto"),
        Length::Calc(value)=>return value.transform_text(),
        Length::Math(value) => return value.text(),
    };
    format!("{}{unit}", if number == 0.0 { 0.0 } else { number })
}

fn translation_text(parsed: Translation) -> String {
    match parsed.function {
        Function::Matrix(three) => {
            let coordinate = |length| {
                let Length::Px(value) = length else { unreachable!("matrix coordinates are pixels") };
                if value == 0.0 { 0.0 } else { value }
            };
            let (x, y) = (coordinate(parsed.x), coordinate(parsed.y));
            if three {
                format!("matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, {x}, {y}, 0, 1)")
            } else {
                format!("matrix(1, 0, 0, 1, {x}, {y})")
            }
        }
        Function::Individual => individual_text(parsed.x, parsed.y),
        function => {
            let x = length_text(parsed.x);
            let y = length_text(parsed.y);
            match function {
                Function::Translate(false) => format!("translate({x})"),
                Function::Translate(true) => format!("translate({x}, {y})"),
                Function::X => format!("translateX({x})"),
                Function::Y => format!("translateY({y})"),
                Function::Z => "translateZ(0px)".to_owned(),
                Function::Three => format!("translate3d({x}, {y}, 0px)"),
                Function::Matrix(_) | Function::Individual => unreachable!("property serialization handled above"),
            }
        }
    }
}

fn single_value(source: &str) -> bool {
    let mut quote = '\0';
    let mut escaped = false;
    let mut depth = 0usize;
    for ch in source.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if quote != '\0' {
            if ch == '\\' {
                escaped = true;
            } else if ch == quote {
                quote = '\0';
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = ch,
            '(' | '[' => depth += 1,
            '{' if depth == 0 => return false,
            '{' => depth += 1,
            ')' | ']' | '}' => {
                let Some(next) = depth.checked_sub(1) else {
                    return false;
                };
                depth = next;
            }
            ';' | '!' if depth == 0 => return false,
            _ => {}
        }
    }
    quote == '\0' && depth == 0 && !escaped
}

/// Specified declaration normalization for the style bridge. Before calling,
/// charge the existing bounded CSS source preflight for at most 2048 bytes;
/// it covers all temporary strings and the one returned string. Custom names
/// and var() token spelling remain case-sensitive and unchanged.
pub(crate) fn normalize_transform(source: &str) -> Result<String, TransformSyntax> { normalize_property(source, false) }

pub(crate) fn normalize_individual_translate(source: &str) -> Result<String, TransformSyntax> { normalize_property(source, true) }

fn normalize_property(source: &str, individual: bool) -> Result<String, TransformSyntax> {
    if source.len() > MAX_TRANSFORM_BYTES {
        return Err(TransformSyntax::Unsupported);
    }
    let raw = trim(source);
    if raw.is_empty() {
        return Ok(String::new());
    }
    let cleaned = without_comments(raw);
    if !single_value(&cleaned) {
        return Err(TransformSyntax::Invalid);
    }
    if custom_properties::has_var(&cleaned) {
        return Ok(raw.to_owned());
    }
    let parsed = value_for(&cleaned, individual)?;
    Ok(match parsed {
        Value::Translation(parsed) => translation_text(parsed),
        Value::Translations(list) => {
            let mut text = String::new();
            text.try_reserve(cleaned.len()).map_err(|_| TransformSyntax::Unsupported)?;
            for parsed in list {
                if !text.is_empty() { text.push(' '); }
                text.push_str(&translation_text(parsed));
            }
            text
        }
        Value::None => "none".into(),
        Value::Initial => if trim(&cleaned).eq_ignore_ascii_case("unset") {
            "unset"
        } else {
            "initial"
        }
        .into(),
        Value::Inherit => "inherit".into(),
        Value::Revert => "revert".into(),
        Value::RevertLayer => "revert-layer".into(),
        Value::Unsupported => return Err(TransformSyntax::Unsupported),
    })
}

fn computed(parsed: Translation, font: f32, root: f32, environment: Option<MediaEnvironment>) -> Option<Transform> {
    let resolve = |length| match length {
        Length::Percent(_) => Some(length),
        Length::Px(value) => {
            (value.is_finite() && value.abs() <= 100_000.0).then_some(Length::Px(value))
        }
        Length::Em(value) | Length::Rem(value) => {
            let basis = if matches!(length, Length::Em(_)) {
                font
            } else {
                root
            };
            let pixels = value * basis;
            (pixels.is_finite() && pixels.abs() <= 100_000.0).then_some(Length::Px(pixels))
        }
        Length::Calc(value) => value.transform_computed(font, root, environment),
        Length::Math(_) => match sizing_math::resolve_viewport(length, environment) {
            Length::Math(value) => Some(value.fixed(font, root, None)).filter(|length| length.resolve(0.0, 0.0, 0.0).is_some()),
            length => Some(length),
        },
        Length::Auto => None,
    };
    Some(Transform::Translate {
        x: resolve(parsed.x)?,
        y: resolve(parsed.y)?,
    })
}

fn computed_list(list: Vec<Translation>, font: f32, root: f32, environment: Option<MediaEnvironment>) -> Option<Transform> {
    let (mut pixels, mut percentages) = ([0.0f64; 2], [0.0f64; 2]);
    let mut whole = [const { Length::Px(0.0) }; 2];
    for parsed in list {
        // Resolve every original term under the existing finite length guards
        // before adding. Cancellation must not conceal an unsupported term.
        let Transform::Translate { x, y } = computed(parsed, font, root, environment)? else { return None; };
        for (axis, length) in [x, y].into_iter().enumerate() {
            whole[axis] = sizing_math::sum(&whole[axis], &length)?;
            match length {
                Length::Px(value) => pixels[axis] += f64::from(value),
                Length::Percent(value) => percentages[axis] += f64::from(value),
                Length::Calc(value) => {
                    pixels[axis] += f64::from(value.coefficients[0]);
                    percentages[axis] += f64::from(value.coefficients[1]);
                }
                Length::Math(_) => {}
                _ => return None,
            }
        }
    }
    if !pixels.iter().chain(&percentages).all(|value| value.is_finite()) { return None; }
    if whole.iter().any(|length| matches!(length, Length::Math(_))) {
        let [x, y] = whole;
        return Some(Transform::Translate { x, y });
    }
    // An explicit identity still establishes a containing block and context.
    Some(Transform::TranslateSum { pixels, percentages })
}

/// Highest-priority-first traversal of the existing selector cascade. Invalid
/// literals are excluded at parse time; unsupported winners remain unknown.
#[cfg(test)]
pub(super) fn cascade<'a>(
    parent: Transform, parent_known: bool, font: f32, root: f32,
    declarations: impl Iterator<Item = (&'a Declaration, bool)>,
    variables: &custom_properties::Variables, budget: &mut custom_properties::Budget,
) -> (Transform, bool) {
    cascade_property(parent, parent_known, font, root, declarations, variables, budget, false, None)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cascade_property<'a>(
    parent: Transform,
    parent_known: bool,
    font: f32,
    root: f32,
    declarations: impl Iterator<Item = (&'a Declaration, bool)>,
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
    individual: bool,
    environment: Option<MediaEnvironment>,
) -> (Transform, bool) {
    let mut skip_inline = false;
    for (declaration, is_inline) in declarations {
        if skip_inline && is_inline {
            continue;
        }
        let substituted = custom_properties::has_var(&declaration.value);
        let parsed = if substituted {
            match variables.substitute(&declaration.value, budget) {
                Ok(Some(text)) => {
                    if math::contained(&text) {
                        let (work, copies) = sizing_math::cost(&text);
                        if budget.work(work).and_then(|()| budget.copy(copies)).is_err() {
                            return (Transform::None, false);
                        }
                    }
                    value_for(&text, individual)
                },
                Ok(None) => return (Transform::None, true),
                Err(()) => return (Transform::None, false),
            }
        } else {
            if math::contained(&declaration.value) {
                let (work, copies) = sizing_math::cost(&declaration.value);
                if budget.work(work).and_then(|()| budget.copy(copies)).is_err() {
                    return (Transform::None, false);
                }
            }
            value_for(&declaration.value, individual)
        };
        match parsed {
            Ok(Value::Translation(parsed)) => {
                return computed(parsed, font, root, environment)
                    .map_or((Transform::None, false), |value| (value, true));
            }
            Ok(Value::Translations(list)) => {
                return computed_list(list, font, root, environment)
                    .map_or((Transform::None, false), |value| (value, true));
            }
            Ok(Value::None | Value::Initial | Value::Revert) => return (Transform::None, true),
            Ok(Value::Inherit) => return (parent, parent_known),
            Ok(Value::RevertLayer) if is_inline => skip_inline = true,
            Ok(Value::RevertLayer) => return (Transform::None, true),
            Ok(Value::Unsupported) | Err(TransformSyntax::Unsupported) => {
                return (Transform::None, false)
            }
            Err(TransformSyntax::Invalid) if substituted => return (Transform::None, true),
            Err(TransformSyntax::Invalid) => {}
        }
    }
    (Transform::None, true)
}


pub(super) fn valid_individual_declaration(source: &str) -> bool {
    !matches!(value_for(source, true), Err(TransformSyntax::Invalid)) || custom_properties::has_var(source)
}

// Split only at CSS whitespace outside a balanced function. Commas never
// separate individual translate coordinates. Parse every component before
// returning an unsupported result so invalid tails cannot mask a fallback.
fn individual_value(source: &str) -> Result<Value, TransformSyntax> {
    let mut parts = Arguments { values: [None; 16], count: 0 };
    let (mut start, mut depth) = (0, 0usize);
    for (i, byte) in source.bytes().enumerate() {
        match byte {
            b'(' => { depth += 1; if depth > 32 { return Err(TransformSyntax::Unsupported); } }
            b')' => depth = depth.checked_sub(1).ok_or(TransformSyntax::Invalid)?,
            b',' if depth == 0 => return Err(TransformSyntax::Invalid),
            b' ' | b'\t' | b'\n' | b'\r' | 12 if depth == 0 => {
                if start < i { parts.push(&source[start..i])?; }
                start = i + 1;
            }
            _ => {}
        }
    }
    if depth != 0 { return Err(TransformSyntax::Invalid); }
    if start < source.len() { parts.push(&source[start..])?; }
    if !(1..=3).contains(&parts.count) { return Err(TransformSyntax::Invalid); }
    let x = length(parts.get(0), true);
    let y = if parts.count > 1 { length(parts.get(1), true) } else { Ok(Length::Px(0.0)) };
    let z = if parts.count > 2 { zero_z(parts.get(2)) } else { Ok(Length::Px(0.0)) };
    let ((x, y), z) = combine(combine(x, y), z)?;
    if z.resolve(0.0, 1.0, 1.0) != Some(0.0) { return Err(TransformSyntax::Unsupported); }
    Ok(Value::Translation(Translation { function: Function::Individual, x, y }))
}

pub(crate) fn individual_text(x: Length, y: Length) -> String {
    let x = length_text(x);
    if matches!(y, Length::Px(0.0)) { x } else { format!("{x} {}", length_text(y)) }
}
