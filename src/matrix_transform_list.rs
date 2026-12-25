//! The text of a CSS transform as a matrix.
//! https://www.w3.org/TR/geometry-1/#parse-a-string-into-an-abstract-matrix
//! https://www.w3.org/TR/css-transforms-2/#transform-functions
use super::Matrix;
use crate::css::{Calculation, MathKind, Percentages};

/// None is no list of transforms, or one with a length that depends on a page.
pub(super) fn parse(text: &str) -> Option<Matrix> {
    if text.is_empty() { return Some(Matrix::IDENTITY); }
    let text = crate::css::without_comments(text);
    let mut rest = text.trim_matches(space);
    if rest.eq_ignore_ascii_case("none") { return Some(Matrix::IDENTITY); }
    if rest.is_empty() { return None; }
    let mut out = Matrix::IDENTITY;
    while !rest.is_empty() {
        let (name, tail) = rest.split_once('(')?;
        // The end of the text closes its last function.
        let end = closing(tail).unwrap_or(tail.len());
        out = out.times(&function(&name.to_ascii_lowercase(), &pieces(&tail[..end]))?);
        rest = tail[end..].strip_prefix(')').unwrap_or("").trim_start_matches(space);
    }
    Some(out)
}

fn space(c: char) -> bool { matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') }

/// Where the function around a text ends.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    text.bytes().position(|byte| match byte {
        b'(' => { depth += 1; false }
        b')' if depth == 0 => true,
        b')' => { depth -= 1; false }
        _ => false,
    })
}

/// The arguments between commas that are in no brackets.
fn pieces(text: &str) -> Vec<&str> {
    let mut depth = 0usize;
    text.split(|c: char| {
        match c { '(' => depth += 1, ')' => depth = depth.saturating_sub(1), _ => {} }
        c == ',' && depth == 0
    }).map(|part| part.trim_matches(space)).collect()
}

/// The value and the unit of a number token, or the result of a calculation.
enum Token<'a> { Number(f64, &'a str), Math(Calculation) }

fn token(text: &str) -> Option<Token<'_>> {
    if text.contains('(') { return Calculation::parse(text, Percentages::Separate, &pixels).map(Token::Math); }
    let bytes = text.as_bytes();
    let digits = |from: usize| from + bytes[from..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    let start = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let mut end = digits(start);
    if bytes.get(end) == Some(&b'.') && digits(end + 1) > end + 1 { end = digits(end + 1); }
    if end == start { return None; }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let from = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        if from <= bytes.len() && digits(from) > from { end = digits(from); }
    }
    Some(Token::Number(finite(text[..end].parse().ok()?), &text[end..]))
}

/// CSS keeps a number that is too large at the end of the range.
fn finite(value: f64) -> f64 { value.clamp(f64::MIN, f64::MAX) }

/// Pixels of an absolute unit.
fn pixels(unit: &str) -> Option<f64> {
    Some(match unit.to_ascii_lowercase().as_str() {
        "px" => 1., "in" => 96., "cm" => 96. / 2.54, "mm" => 96. / 25.4, "q" => 96. / 101.6, "pt" => 96. / 72., "pc" => 16.,
        _ => return None,
    })
}

fn math(math: &Calculation, kind: MathKind) -> Option<f64> { (math.kind() == kind).then(|| finite(math.value(0.))) }

fn number(text: &str) -> Option<f64> {
    match token(text)? { Token::Number(value, "") => Some(value), Token::Math(value) => math(&value, MathKind::NUMBER), _ => None }
}

/// The factor of a scale, which can be a percentage.
fn ratio(text: &str) -> Option<f64> {
    match token(text)? {
        Token::Number(value, "%") => Some(value / 100.),
        Token::Math(value) => math(&value, MathKind::NUMBER).or_else(|| Some(math(&value, MathKind::PERCENT)? / 100.)),
        _ => number(text),
    }
}

fn length(text: &str) -> Option<f64> {
    match token(text)? {
        Token::Number(value, "") => (value == 0.).then_some(0.),
        Token::Number(value, unit) => Some(finite(value * pixels(unit)?)),
        Token::Math(value) => math(&value, MathKind::LENGTH),
    }
}

/// Degrees.
fn angle(text: &str) -> Option<f64> {
    Some(match token(text)? {
        Token::Number(value, "") => return (value == 0.).then_some(0.),
        Token::Number(value, unit) => finite(match unit.to_ascii_lowercase().as_str() {
            "deg" => value, "grad" => value * 0.9, "rad" => value.to_degrees(), "turn" => value * 360.,
            _ => return None,
        }),
        Token::Math(value) => return math(&value, MathKind::ANGLE),
    })
}

fn function(name: &str, parts: &[&str]) -> Option<Matrix> {
    let numbers = || parts.iter().map(|part| number(part)).collect::<Option<Vec<f64>>>();
    let skew = |x: &str, y: &str| {
        let slope = |text| Some(angle(text)?.to_radians().tan());
        Some(Matrix::flat([1., slope(y)?, slope(x)?, 1., 0., 0.]))
    };
    let mut out = Matrix::IDENTITY;
    let mut deep = false;
    match (name, parts) {
        ("matrix", [_, _, _, _, _, _]) => return Matrix::from_numbers(&numbers()?),
        ("matrix3d", parts) if parts.len() == 16 => return Matrix::from_numbers(&numbers()?),
        ("translate" | "translatex", [x]) => out.translate([length(x)?, 0., 0.]),
        ("translate", [x, y]) => out.translate([length(x)?, length(y)?, 0.]),
        ("translatey", [y]) => out.translate([0., length(y)?, 0.]),
        ("translatez", [z]) => { out.translate([0., 0., length(z)?]); deep = true; }
        ("translate3d", [x, y, z]) => { out.translate([length(x)?, length(y)?, length(z)?]); deep = true; }
        ("scale", [x]) => out.scale([ratio(x)?, ratio(x)?, 1.]),
        ("scale", [x, y]) => out.scale([ratio(x)?, ratio(y)?, 1.]),
        ("scalex", [x]) => out.scale([ratio(x)?, 1., 1.]),
        ("scaley", [y]) => out.scale([1., ratio(y)?, 1.]),
        ("scalez", [z]) => { out.scale([1., 1., ratio(z)?]); deep = true; }
        ("scale3d", [x, y, z]) => { out.scale([ratio(x)?, ratio(y)?, ratio(z)?]); deep = true; }
        ("rotate", [z]) => out.rotate([0., 0., angle(z)?]),
        ("rotatex", [x]) => { out.rotate([angle(x)?, 0., 0.]); deep = true; }
        ("rotatey", [y]) => { out.rotate([0., angle(y)?, 0.]); deep = true; }
        ("rotatez", [z]) => { out.rotate([0., 0., angle(z)?]); deep = true; }
        ("rotate3d", [x, y, z, turned]) => { out = Matrix::rotate_around([number(x)?, number(y)?, number(z)?], angle(turned)?); deep = true; }
        ("skew" | "skewx", [x]) => return skew(x, "0"),
        ("skew", [x, y]) => return skew(x, y),
        ("skewy", [y]) => return skew("0", y),
        ("perspective", [distance]) => {
            deep = true;
            if !distance.eq_ignore_ascii_case("none") {
                let distance = length(distance)?;
                if distance < 0. && !parts[0].contains('(') { return None; }
                // A viewer that is closer than one pixel stands there.
                out.elements[11] = -1. / distance.max(1.);
            }
        }
        _ => return None,
    }
    if deep { out.flat = false; }
    Some(out)
}
