//! CSS colors: names, hexadecimal numbers and functions, with mixed and
//! relative colors. A color that needs `currentcolor` is resolved later. Nested
//! colors become a list of steps for a stack and never use the native stack.
//! Colors outside of the sRGB range are limited per channel at the end.
//! https://www.w3.org/TR/css-color-4/ and https://www.w3.org/TR/css-color-5/
use super::color_spaces::{HuePath, Space, Wide};
use super::*;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ParsedColor {
    /// Straight sRGB as 0xAARRGGBB.
    Solid(u32),
    CurrentColor,
    /// A mixed or relative color that depends on `currentcolor`.
    Derived(Derived),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Derived(Arc<[Step]>);

impl ParsedColor {
    /// The color where `currentcolor` is `current`.
    pub(crate) fn resolve(&self, current: u32) -> u32 {
        match self {
            Self::Solid(color) => *color,
            Self::CurrentColor => current,
            Self::Derived(Derived(steps)) => evaluate(steps, Wide::of(current)).argb(),
        }
    }

    pub(crate) fn needs_current(&self) -> bool {
        !matches!(self, Self::Solid(_))
    }
}

/// Each step takes the colors that it needs from the stack and leaves one.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Fixed(Wide),
    Current,
    /// The percentages add up to 100 or are all zero.
    Mix { space: Space, path: HuePath, percentages: Vec<f64>, alpha: f64 },
    Relative { form: Form, parts: [Argument; 3], alpha: Option<Argument> },
    /// Another alpha for the same color.
    Alpha(Argument),
    /// Black or white, whichever is easier to read on the color.
    Contrast,
}

/// The components that a function takes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Form {
    space: Space,
    /// Numbers go up to 255.
    byte: bool,
}

#[derive(Clone, Copy)]
enum Field {
    Number(f64),
    Percent(f64),
    /// Degrees.
    Angle(f64),
    None,
}

#[derive(Clone, Debug, PartialEq)]
enum Argument {
    Number(f64),
    Percent(f64),
    Angle(f64),
    None,
    /// A component of the origin color, where the last one is the alpha.
    Channel(usize),
    Math(Calculation),
}

fn argument(text: &str, channels: &[&str]) -> Option<Argument> {
    if text == "none" {
        return Some(Argument::None);
    }
    if let Some(at) = channels.iter().position(|name| *name == text) {
        return Some(Argument::Channel(at));
    }
    if text.contains('(') {
        let math = Calculation::parse_with_names(text, Percentages::Separate, &|_| None, channels)?;
        return matches!(math.kind(), MathKind::NUMBER | MathKind::PERCENT | MathKind::ANGLE).then_some(Argument::Math(math));
    }
    let (value, unit) = syntax::number(text)?;
    Some(match unit {
        "" => Argument::Number(value),
        "%" => Argument::Percent(value),
        // One that is too large is cut to a whole turn.
        "deg" | "grad" | "rad" | "turn" if value.abs() == f64::from(f32::MAX) => Argument::Angle(0.),
        "deg" => Argument::Angle(value),
        "grad" => Argument::Angle(value * 0.9),
        "rad" => Argument::Angle(value.to_degrees()),
        "turn" => Argument::Angle(value * 360.),
        _ => return None,
    })
}

impl Argument {
    fn field(&self, channels: &[Option<f64>; 4]) -> Field {
        match self {
            Self::Number(value) => Field::Number(*value),
            Self::Percent(value) => Field::Percent(*value),
            Self::Angle(value) => Field::Angle(*value),
            Self::None => Field::None,
            Self::Channel(at) => channels[*at].map_or(Field::None, Field::Number),
            Self::Math(math) => {
                // Missing components count as zero in a calculation. The limit
                // keeps later steps finite.
                let value = math.value_with(100., &channels.map(|value| value.unwrap_or(0.))).clamp(-1e30, 1e30);
                match math.kind() {
                    MathKind::PERCENT => Field::Percent(value),
                    MathKind::ANGLE => Field::Angle(value),
                    _ => Field::Number(value),
                }
            }
        }
    }
}

impl Field {
    /// A number, or a percentage of a reference value. The outer None is
    /// invalid and the inner one is missing.
    fn scaled(self, whole: f64) -> Option<Option<f64>> {
        match self {
            Self::Number(value) => Some(Some(value)),
            Self::Percent(value) => Some(Some(value / 100. * whole)),
            Self::None => Some(None),
            Self::Angle(_) => None,
        }
    }

    fn alpha(self) -> Option<Option<f64>> {
        self.scaled(1.).map(|value| value.map(|value| value.clamp(0., 1.)))
    }
}

impl Form {
    /// One component of the color. Relative colors keep values outside of the
    /// range.
    fn part(self, at: usize, field: Field, relative: bool) -> Option<Option<f64>> {
        if self.space.hue() == Some(at) {
            return match field {
                Field::Number(value) | Field::Angle(value) => Some(Some(value.rem_euclid(360.))),
                Field::None => Some(None),
                Field::Percent(_) => None,
            };
        }
        let whole = match self.space {
            Space::Hsl | Space::Hwb => 100.,
            Space::Lab => [100., 125., 125.][at],
            Space::Lch => [100., 150., 0.][at],
            Space::Oklab => [1., 0.4, 0.4][at],
            Space::Oklch => [1., 0.4, 0.][at],
            _ if self.byte => 255.,
            _ => 1.,
        };
        Some(field.scaled(whole)?.map(|value| match (self.space, at) {
            // The saturation and the chroma are never negative.
            (Space::Hsl | Space::Lch | Space::Oklch, 1) => value.max(0.),
            (Space::Lab | Space::Lch | Space::Oklab | Space::Oklch, 0) if !relative => value.clamp(0., whole),
            (Space::Srgb, _) if self.byte => if relative { value / whole } else { (value / whole).clamp(0., 1.) },
            _ => value,
        }))
    }

    fn color(self, parts: &[Argument; 3], alpha: Option<&Argument>, origin: Option<&Wide>) -> Option<Wide> {
        let mut channels = [None; 4];
        if let Some(origin) = origin {
            let color = origin.to(self.space);
            channels[..3].copy_from_slice(&color.parts);
            if self.byte {
                channels[..3].iter_mut().flatten().for_each(|value| *value *= 255.);
            }
            channels[3] = color.alpha;
        }
        let relative = origin.is_some();
        let part = |at: usize| self.part(at, parts[at].field(&channels), relative);
        let parts = [part(0)?, part(1)?, part(2)?];
        let alpha = match (alpha, origin) {
            (Some(alpha), _) => alpha.field(&channels).alpha()?,
            (None, Some(origin)) => origin.alpha,
            (None, None) => Some(1.),
        };
        Some(Wide { space: self.space, parts, alpha })
    }
}

fn evaluate(steps: &[Step], current: Wide) -> Wide {
    let mut stack: Vec<Wide> = Vec::new();
    for step in steps {
        let color = match step {
            Step::Fixed(color) => *color,
            Step::Current => current,
            Step::Mix { space, path, percentages, alpha } => {
                let mut items = stack.split_off(stack.len().saturating_sub(percentages.len())).into_iter().zip(percentages);
                let Some((first, &(mut whole))) = items.next() else { continue };
                let mut color = first.to(*space);
                for (next, percent) in items {
                    whole += percent;
                    let progress = if whole > 0. { percent / whole } else { 0.5 };
                    color = color.mix(&next, *space, *path, progress);
                }
                color.alpha = color.alpha.map(|value| value * alpha);
                color
            }
            Step::Relative { form, parts, alpha } => {
                let origin = stack.pop().unwrap_or(current);
                form.color(parts, alpha.as_ref(), Some(&origin)).unwrap_or(origin)
            }
            Step::Alpha(alpha) => {
                let mut color = stack.pop().unwrap_or(current);
                color.alpha = alpha.field(&[None, None, None, color.alpha]).alpha().flatten();
                color
            }
            Step::Contrast => {
                let light = stack.pop().unwrap_or(current).luminance() + 0.05;
                Wide::of(if 1.05 / light >= light / 0.05 { 0xffffffff } else { 0xff000000 })
            }
        };
        stack.push(color);
    }
    stack.pop().unwrap_or(current)
}

/// Add a step to the steps of its colors, or resolve it at once if none of
/// them needs the current color.
fn applied(mut steps: Vec<Step>, step: Step) -> Vec<Step> {
    let fixed = steps.iter().all(|step| matches!(step, Step::Fixed(_)));
    steps.push(step);
    if fixed { vec![Step::Fixed(evaluate(&steps, Wide::of(0)))] } else { steps }
}

fn identifier(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

/// The end of a function with its brackets, where `open` is the first one.
fn function_end(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, byte) in text.bytes().enumerate().skip(open) {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// A value inside of a color function, a comma or a slash.
#[derive(Debug)]
enum Token<'a> {
    Text(&'a str),
    /// The steps of a color function.
    Color(Vec<Step>),
}

impl Token<'_> {
    fn color(&self) -> Option<Vec<Step>> {
        match self {
            Self::Text(text) => simple(text),
            Self::Color(steps) => Some(steps.clone()),
        }
    }

    fn argument(&self, channels: &[&str]) -> Option<Argument> {
        match self {
            Self::Text(text) => argument(text, channels),
            Self::Color(_) => None,
        }
    }
}

fn is_comma(token: &Token) -> bool {
    matches!(token, Token::Text(","))
}

/// The steps of one color in lower case.
fn steps(text: &str) -> Option<Vec<Step>> {
    let bytes = text.as_bytes();
    let word = |start: usize| start + bytes[start..].iter().take_while(|byte| identifier(**byte)).count();
    // The functions around the current place with their values so far.
    let mut outer: Vec<(&str, Vec<Token>)> = Vec::new();
    let mut tokens: Vec<Token> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at].is_ascii_whitespace() {
            at += 1;
            continue;
        }
        if bytes[at] == b')' {
            let (name, before) = outer.pop()?;
            let color = function(name, &std::mem::replace(&mut tokens, before))?;
            tokens.push(Token::Color(color));
            at += 1;
            continue;
        }
        let end = if matches!(bytes[at], b',' | b'/') {
            at + 1
        } else if let Some(end) = translate::number_end(&text[at..]) {
            let end = at + end;
            let letter = |at: usize| bytes.get(at).is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_');
            if bytes.get(end) == Some(&b'%') {
                end + 1
            } else if letter(end) || bytes.get(end) == Some(&b'-') && (letter(end + 1) || bytes.get(end + 1) == Some(&b'-')) {
                word(end)
            } else {
                end
            }
        } else if bytes[at] == b'#' {
            word(at + 1)
        } else {
            let end = word(at);
            let name = &text[at..end];
            if name.is_empty() {
                return None;
            }
            if bytes.get(end) != Some(&b'(') {
                end
            } else if FUNCTIONS.contains(&name) {
                outer.push((name, std::mem::take(&mut tokens)));
                at = end + 1;
                continue;
            } else {
                function_end(text, end)?
            }
        };
        tokens.push(Token::Text(&text[at..end]));
        at = end;
    }
    match tokens.as_slice() {
        [color] if outer.is_empty() => color.color(),
        _ => None,
    }
}

fn hexadecimal(digits: &str) -> Option<u32> {
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    let digit = |at: u32| (number >> (4 * at) & 15) * 17;
    Some(match digits.len() {
        3 => 0xff00_0000 | digit(2) << 16 | digit(1) << 8 | digit(0),
        4 => digit(0) << 24 | digit(3) << 16 | digit(2) << 8 | digit(1),
        6 => 0xff00_0000 | number,
        8 => number << 24 | number >> 8,
        _ => return None,
    })
}

/// A color without a function.
fn simple(text: &str) -> Option<Vec<Step>> {
    let color = if text == "currentcolor" {
        return Some(vec![Step::Current]);
    } else if text == "transparent" {
        0
    } else if let Some(digits) = text.strip_prefix('#') {
        hexadecimal(digits)?
    } else {
        0xff00_0000 | color_names::named(text)?
    };
    Some(vec![Step::Fixed(Wide::of(color))])
}

const FUNCTIONS: [&str; 15] = [
    "rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch", "color", "color-mix", "light-dark", "contrast-color",
    "alpha", "device-cmyk",
];

fn function(name: &str, tokens: &[Token]) -> Option<Vec<Step>> {
    match name {
        "color-mix" => mix(tokens),
        "light-dark" => {
            // Pages have no dark color scheme.
            let [light, Token::Text(","), dark] = tokens else { return None };
            dark.color()?;
            light.color()
        }
        "contrast-color" => {
            let [color] = tokens else { return None };
            Some(applied(color.color()?, Step::Contrast))
        }
        "alpha" => {
            let [Token::Text("from"), origin, Token::Text("/"), alpha] = tokens else { return None };
            // The names of the other components mean nothing here.
            let alpha = alpha.argument(&["", "", "", "alpha"])?;
            alpha.field(&[None; 4]).alpha()?;
            Some(applied(origin.color()?, Step::Alpha(alpha)))
        }
        "device-cmyk" => Some(vec![Step::Fixed(inks(tokens)?)]),
        _ => components(name, tokens),
    }
}

/// The components and the alpha with a slash between them.
fn modern<'a, 'b>(tokens: &'a [Token<'b>]) -> (&'a [Token<'b>], Option<&'a Token<'b>>) {
    match tokens {
        [parts @ .., Token::Text("/"), alpha] => (parts, Some(alpha)),
        _ => (tokens, None),
    }
}

/// The values between commas.
fn listed<'a, 'b>(tokens: &'a [Token<'b>]) -> Option<Vec<&'a Token<'b>>> {
    tokens.split(is_comma).map(|group| if let [value] = group { Some(value) } else { None }).collect()
}

fn components(name: &str, tokens: &[Token]) -> Option<Vec<Step>> {
    let (origin, tokens) = match tokens {
        [Token::Text("from"), origin, rest @ ..] => (Some(origin.color()?), rest),
        _ => (None, tokens),
    };
    let (space, tokens) = match (name, tokens) {
        ("rgb" | "rgba", _) => (Space::Srgb, tokens),
        ("hsla", _) => (Space::Hsl, tokens),
        ("color", [Token::Text(space), rest @ ..]) => (Space::predefined(space)?, rest),
        ("color", _) => return None,
        _ => (Space::named(name)?, tokens),
    };
    let form = Form { space, byte: matches!(name, "rgb" | "rgba") };
    if tokens.iter().any(is_comma) {
        // The old syntax has no missing components and no mix of units.
        let values = listed(tokens)?.into_iter().map(|token| token.argument(&[])).collect::<Option<Vec<_>>>()?;
        let (parts, alpha) = match values.as_slice() {
            [a, b, c] => ([a, b, c], None),
            [a, b, c, alpha] => ([a, b, c], Some(alpha)),
            _ => return None,
        };
        let fields = parts.map(|part| part.field(&[None; 4]));
        let percent = |field: &Field| matches!(field, Field::Percent(_));
        let valid = match name {
            "rgb" | "rgba" => fields.iter().all(percent) || fields.iter().all(|field| matches!(field, Field::Number(_))),
            "hsl" | "hsla" => !matches!(fields[0], Field::None) && percent(&fields[1]) && percent(&fields[2]),
            _ => false,
        };
        if !valid || origin.is_some() || alpha == Some(&Argument::None) {
            return None;
        }
        return Some(vec![Step::Fixed(form.color(&parts.map(Clone::clone), alpha, None)?)]);
    }
    let names = space.channels();
    let names = if origin.is_some() { &names[..] } else { &[] };
    let (values, alpha) = modern(tokens);
    let [a, b, c] = values else { return None };
    let parts = [a.argument(names)?, b.argument(names)?, c.argument(names)?];
    let alpha = match alpha {
        Some(alpha) => Some(alpha.argument(names)?),
        None => None,
    };
    // Whether the units are valid does not depend on the values.
    let color = form.color(&parts, alpha.as_ref(), None)?;
    Some(match origin {
        Some(origin) => applied(origin, Step::Relative { form, parts, alpha }),
        None => vec![Step::Fixed(color)],
    })
}

/// Inks without a profile.
/// https://www.w3.org/TR/css-color-5/#cmyk-rgb
fn inks(tokens: &[Token]) -> Option<Wide> {
    let legacy = tokens.iter().any(is_comma);
    let (values, alpha) = if legacy {
        (listed(tokens)?, None)
    } else {
        let (values, alpha) = modern(tokens);
        (values.iter().collect(), alpha)
    };
    let [cyan, magenta, yellow, black] = values[..] else { return None };
    let ink = |token: &Token| {
        let field = token.argument(&[])?.field(&[None; 4]);
        if legacy && !matches!(field, Field::Number(_)) {
            return None;
        }
        field.alpha().map(|value| value.unwrap_or(0.))
    };
    let black = ink(black)?;
    let light = |token: &Token| Some(Some(1. - (ink(token)? * (1. - black) + black).min(1.)));
    let parts = [light(cyan)?, light(magenta)?, light(yellow)?];
    let alpha = match alpha {
        Some(alpha) => alpha.argument(&[])?.field(&[None; 4]).alpha()?,
        None => Some(1.),
    };
    Some(Wide { space: Space::Srgb, parts, alpha })
}

/// A percentage of `color-mix()`. The inner None is a value out of range.
fn percentage(token: &Token) -> Option<Option<f64>> {
    match token.argument(&[])? {
        Argument::Percent(value) => Some((0. ..=100.).contains(&value).then_some(value)),
        math @ Argument::Math(_) => match math.field(&[None; 4]) {
            Field::Percent(value) => Some(Some(value.clamp(0., 100.))),
            _ => None,
        },
        _ => None,
    }
}

/// https://www.w3.org/TR/css-color-5/#color-mix
fn mix(tokens: &[Token]) -> Option<Vec<Step>> {
    let mut groups = tokens.split(is_comma).peekable();
    let (mut space, mut path) = (Space::Oklab, HuePath::Shorter);
    if let Some([Token::Text("in"), Token::Text(name), way @ ..]) = groups.peek() {
        space = Space::named(name)?;
        path = match way {
            [] => path,
            [Token::Text(way), Token::Text("hue")] if space.hue().is_some() => match *way {
                "shorter" => HuePath::Shorter,
                "longer" => HuePath::Longer,
                "increasing" => HuePath::Increasing,
                "decreasing" => HuePath::Decreasing,
                _ => return None,
            },
            _ => return None,
        };
        groups.next();
    }
    let mut colors = Vec::new();
    let mut items = Vec::new();
    for group in groups {
        let (color, percent) = match group {
            [color] => (color, None),
            [first, second] => match percentage(first) {
                Some(percent) => (second, Some(percent?)),
                None => (first, Some(percentage(second)??)),
            },
            _ => return None,
        };
        colors.extend(color.color()?);
        items.push(percent);
    }
    // Colors without a percentage share what the others leave.
    let given: f64 = items.iter().flatten().sum();
    let open = items.iter().filter(|percent| percent.is_none()).count();
    let rest = (100. - given).max(0.) / open.max(1) as f64;
    let whole = given + rest * open as f64;
    let scale = if whole > 0. { 100. / whole } else { 0. };
    let percentages: Vec<f64> = items.into_iter().map(|percent| percent.unwrap_or(rest) * scale).collect();
    let alpha = (whole / 100.).min(1.);
    (!percentages.is_empty()).then(|| applied(colors, Step::Mix { space, path, percentages, alpha }))
}

/// Read a color. None is invalid.
pub(crate) fn parse_solid_color(value: &str) -> Option<ParsedColor> {
    let value = super::syntax::plain(value);
    if value.len() > 2048 || !value.is_ascii() {
        return None;
    }
    let mut text = value.to_ascii_lowercase();
    while let Some(start) = text.find("/*") {
        let end = start + 2 + text[start + 2..].find("*/")? + 2;
        text.replace_range(start..end, " ");
    }
    let steps = steps(&text)?;
    Some(match steps.as_slice() {
        [Step::Fixed(color)] => ParsedColor::Solid(color.argb()),
        [Step::Current] => ParsedColor::CurrentColor,
        _ => ParsedColor::Derived(Derived(steps.into())),
    })
}

#[cfg(test)]
#[path = "css_color_functions_tests.rs"]
mod tests;
