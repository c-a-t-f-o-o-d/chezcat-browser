//! Calculations of CSS values with their types and special numbers.
//! https://www.w3.org/TR/css-values-4/#math
//!
//! A value becomes a list of steps for a stack, so that nested functions never
//! use the native stack.
use super::*;
use std::sync::Arc;

/// The power of each base type in a value: length, angle, time, frequency,
/// resolution and percentage. All zeros is a number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kind([i8; 6]);

impl Kind {
    pub(crate) const NUMBER: Self = Self([0; 6]);
    pub(crate) const LENGTH: Self = Self([1, 0, 0, 0, 0, 0]);
    pub(crate) const ANGLE: Self = Self([0, 1, 0, 0, 0, 0]);
    pub(crate) const PERCENT: Self = Self([0, 0, 0, 0, 0, 1]);

    /// The unit that numbers of this type have here.
    fn unit(self) -> &'static str {
        self.0.iter().position(|power| *power != 0).map_or("", |at| ["px", "deg", "s", "hz", "dppx", "%"][at])
    }

    fn combine(self, other: Self, power: fn(i8, i8) -> Option<i8>) -> Option<Self> {
        let mut out = self;
        for (value, other) in out.0.iter_mut().zip(other.0) {
            *value = power(*value, other)?;
        }
        Some(out)
    }
}

/// What a percentage stands for in a property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Percentages {
    Invalid,
    /// A value of its own, which mixes with nothing else.
    Separate,
    /// A part of a length that is known later.
    Length,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strategy {
    Nearest,
    Up,
    Down,
    ToZero,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Function {
    Min,
    Max,
    Clamp,
    Round(Strategy),
    Mod,
    Rem,
    /// The flag is set for an angle in degrees. A number is in radians.
    Sin(bool),
    Cos(bool),
    Tan(bool),
    Asin,
    Acos,
    Atan,
    Atan2,
    Pow,
    Sqrt,
    Hypot,
    Log,
    Exp,
    Abs,
    Sign,
}

impl Function {
    fn name(self) -> (&'static str, Option<&'static str>) {
        let name = match self {
            Self::Min => "min",
            Self::Max => "max",
            Self::Clamp => "clamp",
            Self::Round(strategy) => return ("round", match strategy {
                Strategy::Nearest => None,
                Strategy::Up => Some("up"),
                Strategy::Down => Some("down"),
                Strategy::ToZero => Some("to-zero"),
            }),
            Self::Mod => "mod",
            Self::Rem => "rem",
            Self::Sin(_) => "sin",
            Self::Cos(_) => "cos",
            Self::Tan(_) => "tan",
            Self::Asin => "asin",
            Self::Acos => "acos",
            Self::Atan => "atan",
            Self::Atan2 => "atan2",
            Self::Pow => "pow",
            Self::Sqrt => "sqrt",
            Self::Hypot => "hypot",
            Self::Log => "log",
            Self::Exp => "exp",
            Self::Abs => "abs",
            Self::Sign => "sign",
        };
        (name, None)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// A number and the unit it is written with.
    Value(f64, &'static str),
    /// A part of the reference size.
    Percent(f64),
    /// A number that is known later, by its place in the list of names.
    Name(usize),
    /// A number of a unit whose size is known later.
    Unit(f64, &'static str),
    Binary(u8),
    Call(Function, usize),
}

/// The one number that a step gives for numbers, where a unit can say what it is.
fn known(step: Step, parts: &[Step]) -> Option<Step> {
    let part = |step: &Step| match *step { Step::Value(value, unit) => Some((value, unit)), Step::Percent(value) => Some((value, "of")), _ => None };
    let numbers: Vec<(f64, &'static str)> = parts.iter().map(part).collect::<Option<_>>()?;
    let (value, unit) = match step {
        Step::Binary(operator) => {
            let [(left, unit), (right, other)] = numbers[..] else { return None };
            let unit = match operator {
                b'+' | b'-' if unit == other => unit,
                b'*' if unit.is_empty() => other,
                b'*' | b'/' if other.is_empty() => unit,
                b'/' if unit == other => "",
                _ => return None,
            };
            (binary(operator, left, right), unit)
        }
        // Which of two percentages is less depends on the sign of their size.
        Step::Call(..) if numbers.iter().any(|(_, unit)| *unit == "of") => return None,
        Step::Call(function, _) => {
            let unit = match function {
                Function::Min | Function::Max | Function::Clamp | Function::Round(_) | Function::Mod | Function::Rem | Function::Hypot | Function::Abs =>
                    numbers.iter().map(|number| number.1).find(|unit| *unit != "none")?,
                Function::Asin | Function::Acos | Function::Atan | Function::Atan2 => "deg",
                _ => "",
            };
            (call(function, &numbers.iter().map(|number| number.0).collect::<Vec<_>>()), unit)
        }
        _ => return None,
    };
    Some(if unit == "of" { Step::Percent(value) } else { Step::Value(value, unit) })
}

/// How long a unit of length is: in pixels, or a part of a size that is known
/// later. These sizes are the fonts of the element and of the root, the width
/// and the height of the window, and letters and lines in both fonts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Pixels(f64),
    Part(u8, f64),
    /// A part of the smaller or of the larger side of the window.
    Side(bool),
}

pub(super) const FONT: u8 = 0;
pub(super) const ROOT: u8 = 1;
pub(super) const WIDTH: u8 = 2;
pub(super) const HEIGHT: u8 = 3;
pub(super) const EX: u8 = 4;
pub(super) const CH: u8 = 5;
pub(super) const CAP: u8 = 6;
pub(super) const IC: u8 = 7;
pub(super) const LH: u8 = 8;
/// How far behind one of these the same of the root stands.
pub(super) const OF_ROOT: u8 = 5;
pub(super) const SIZES: usize = 14;
pub(super) type Sizes = [Option<f64>; SIZES];

/// The sizes that a style can have only when its font is chosen.
pub(super) const LETTERS: u16 = 0x3ff << EX;
/// Of these the ones of the root.
pub(super) const ROOT_LETTERS: u16 = 0x1f << (EX + OF_ROOT);

/// The units of length that a page knows. The window has one size: no bar of
/// the browser covers a part of it, and its lines run from left to right.
/// https://www.w3.org/TR/css-values-4/#lengths
const UNITS: &[(&str, Size)] = &[
    ("px", Size::Pixels(1.)), ("pt", Size::Pixels(4. / 3.)), ("pc", Size::Pixels(16.)), ("in", Size::Pixels(96.)),
    ("cm", Size::Pixels(96. / 2.54)), ("mm", Size::Pixels(96. / 25.4)), ("q", Size::Pixels(96. / 101.6)),
    ("em", Size::Part(FONT, 1.)), ("rem", Size::Part(ROOT, 1.)),
    ("vw", Size::Part(WIDTH, 0.01)), ("vh", Size::Part(HEIGHT, 0.01)), ("vmin", Size::Side(false)), ("vmax", Size::Side(true)),
    ("vi", Size::Part(WIDTH, 0.01)), ("vb", Size::Part(HEIGHT, 0.01)),
    ("svw", Size::Part(WIDTH, 0.01)), ("svh", Size::Part(HEIGHT, 0.01)), ("svmin", Size::Side(false)), ("svmax", Size::Side(true)),
    ("svi", Size::Part(WIDTH, 0.01)), ("svb", Size::Part(HEIGHT, 0.01)),
    ("lvw", Size::Part(WIDTH, 0.01)), ("lvh", Size::Part(HEIGHT, 0.01)), ("lvmin", Size::Side(false)), ("lvmax", Size::Side(true)),
    ("lvi", Size::Part(WIDTH, 0.01)), ("lvb", Size::Part(HEIGHT, 0.01)),
    ("dvw", Size::Part(WIDTH, 0.01)), ("dvh", Size::Part(HEIGHT, 0.01)), ("dvmin", Size::Side(false)), ("dvmax", Size::Side(true)),
    ("dvi", Size::Part(WIDTH, 0.01)), ("dvb", Size::Part(HEIGHT, 0.01)),
    ("ex", Size::Part(EX, 1.)), ("ch", Size::Part(CH, 1.)), ("cap", Size::Part(CAP, 1.)), ("ic", Size::Part(IC, 1.)), ("lh", Size::Part(LH, 1.)),
    ("rex", Size::Part(EX + OF_ROOT, 1.)), ("rch", Size::Part(CH + OF_ROOT, 1.)), ("rcap", Size::Part(CAP + OF_ROOT, 1.)),
    ("ric", Size::Part(IC + OF_ROOT, 1.)), ("rlh", Size::Part(LH + OF_ROOT, 1.)),
];

fn unit(name: &str) -> Option<&'static (&'static str, Size)> { UNITS.iter().find(|(known, _)| *known == name) }

/// Whether lengths of a page can have this unit. It is in lower case.
pub(super) fn page_unit(name: &str) -> bool { unit(name).is_some() }

/// Whether a unit refers to the window, or to letters or lines of a font.
pub(super) fn waits(name: &str) -> bool {
    unit(name).is_some_and(|(_, size)| match size { Size::Pixels(_) => false, Size::Part(at, _) => *at >= WIDTH, Size::Side(_) => true })
}

/// The step for a number of a unit.
fn page_step(name: &str, number: f64) -> Option<Step> {
    unit(name).map(|&(name, size)| match size {
        Size::Pixels(factor) => Step::Value(number * factor, "px"),
        _ => Step::Unit(number, name),
    })
}

enum Waiting {
    Binary(u8),
    /// An open bracket, its function, and the arguments before the current one.
    Open(Option<Function>, usize),
}

/// A valid calculation. Angles are in degrees, times in seconds, frequencies in
/// hertz and resolutions in dots per pixel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Calculation {
    kind: Kind,
    steps: Arc<[Step]>,
}

/// The type of a calculation, whatever the size of each unit of length is.
fn type_of(text: &str, percentages: Percentages) -> Option<Kind> {
    let relative = |unit: &str| matches!(unit, "em" | "rem" | "ex" | "rex" | "ch" | "rch" | "cap" | "rcap" | "ic" | "ric" | "lh" | "rlh"
        | "cqw" | "cqh" | "cqi" | "cqb" | "cqmin" | "cqmax")
        || matches!(unit.strip_prefix(['s', 'l', 'd']).unwrap_or(unit), "vw" | "vh" | "vi" | "vb" | "vmin" | "vmax");
    let length = |unit: &str| (matches!(unit, "px" | "pt" | "pc" | "in" | "cm" | "mm" | "q") || relative(unit)).then_some(1.0);
    Calculation::parse(text, percentages, &length).map(|found| found.kind())
}

/// Whether a calculation gives a length or a percentage of one.
pub(super) fn is_length(text: &str) -> bool { type_of(text, Percentages::Length) == Some(Kind::LENGTH) }

/// Whether a calculation gives this type, where percentages stay alone.
pub(super) fn is(text: &str, kind: Kind) -> bool { type_of(text, Percentages::Separate) == Some(kind) }

/// Whether a value starts like a calculation.
pub(super) fn starts(value: &str) -> bool {
    let value = value.trim_ascii_start();
    value.split_once('(').is_some_and(|(name, _)| is_function(name))
}

/// Whether a value has a calculation in it.
pub(super) fn contained(value: &str) -> bool {
    value.match_indices('(').any(|(at, _)| {
        let start = value[..at].bytes().rposition(|byte| !byte.is_ascii_alphanumeric()).map_or(0, |before| before + 1);
        value.is_char_boundary(start) && is_function(&value[start..at])
    })
}

/// Whether this is the name of a calculation.
pub(super) fn is_function(name: &str) -> bool { name.len() <= 5 && function(&name.to_ascii_lowercase()).is_some() }
fn function(name: &str) -> Option<Option<Function>> {
    Some(Some(match name {
        "calc" => return Some(None),
        "min" => Function::Min,
        "max" => Function::Max,
        "clamp" => Function::Clamp,
        "round" => Function::Round(Strategy::Nearest),
        "mod" => Function::Mod,
        "rem" => Function::Rem,
        "sin" => Function::Sin(false),
        "cos" => Function::Cos(false),
        "tan" => Function::Tan(false),
        "asin" => Function::Asin,
        "acos" => Function::Acos,
        "atan" => Function::Atan,
        "atan2" => Function::Atan2,
        "pow" => Function::Pow,
        "sqrt" => Function::Sqrt,
        "hypot" => Function::Hypot,
        "log" => Function::Log,
        "exp" => Function::Exp,
        "abs" => Function::Abs,
        "sign" => Function::Sign,
        _ => return None,
    }))
}

/// Units that need no context.
fn fixed_unit(unit: &str) -> Option<(Kind, f64)> {
    let one = |at: usize| {
        let mut kind = Kind::NUMBER;
        kind.0[at] = 1;
        kind
    };
    Some(match unit {
        "deg" => (one(1), 1.),
        "grad" => (one(1), 0.9),
        "rad" => (one(1), 1f64.to_degrees()),
        "turn" => (one(1), 360.),
        "s" => (one(2), 1.),
        "ms" => (one(2), 0.001),
        "hz" => (one(3), 1.),
        "khz" => (one(3), 1000.),
        "dppx" | "x" => (one(4), 1.),
        "dpi" => (one(4), 1. / 96.),
        "dpcm" => (one(4), 2.54 / 96.),
        _ => return None,
    })
}

fn precedence(operator: u8) -> u8 {
    if matches!(operator, b'*' | b'/') { 2 } else { 1 }
}

/// The type of a function's result, and the function for its argument types.
/// None in the list is the keyword `none` of clamp().
fn typed(function: Function, kinds: &[Option<Kind>]) -> Option<(Function, Kind)> {
    let number = |at: usize| kinds.get(at).copied().flatten() == Some(Kind::NUMBER);
    if function == Function::Clamp {
        let [first, value, last] = kinds else { return None };
        let value = (*value)?;
        return [first, last].iter().all(|kind| kind.is_none_or(|kind| kind == value)).then_some((function, value));
    }
    let first = kinds.first().copied().flatten()?;
    let same = kinds.iter().all(|kind| *kind == Some(first));
    let angle = |build: fn(bool) -> Function| match kinds {
        [Some(Kind::NUMBER)] => Some((build(false), Kind::NUMBER)),
        [Some(Kind::ANGLE)] => Some((build(true), Kind::NUMBER)),
        _ => None,
    };
    let count = kinds.len();
    let kind = match function {
        Function::Min | Function::Max | Function::Hypot => same.then_some(first),
        Function::Round(_) => (same && count == 2 || count == 1 && number(0)).then_some(first),
        Function::Mod | Function::Rem => (same && count == 2).then_some(first),
        Function::Sin(_) => return angle(Function::Sin),
        Function::Cos(_) => return angle(Function::Cos),
        Function::Tan(_) => return angle(Function::Tan),
        Function::Asin | Function::Acos | Function::Atan => (count == 1 && number(0)).then_some(Kind::ANGLE),
        Function::Atan2 => (same && count == 2).then_some(Kind::ANGLE),
        Function::Pow => (count == 2 && number(0) && number(1)).then_some(first),
        Function::Log => (count == 1 && number(0) || count == 2 && number(0) && number(1)).then_some(first),
        Function::Sqrt | Function::Exp => (count == 1 && number(0)).then_some(first),
        Function::Abs => (count == 1).then_some(first),
        Function::Sign => (count == 1).then_some(Kind::NUMBER),
        Function::Clamp => None,
    }?;
    Some((function, kind))
}

struct Parser {
    steps: Vec<Step>,
    kinds: Vec<Option<Kind>>,
    waiting: Vec<Waiting>,
}

impl Parser {
    fn binary(&mut self, operator: u8) -> Option<()> {
        let right = self.kinds.pop()??;
        let left = self.kinds.pop()??;
        let kind = match operator {
            b'*' => left.combine(right, i8::checked_add)?,
            b'/' => left.combine(right, i8::checked_sub)?,
            _ => (left == right).then_some(left)?,
        };
        self.kinds.push(Some(kind));
        self.steps.push(Step::Binary(operator));
        Some(())
    }

    /// Finish the operators down to one that binds weaker, or to a bracket.
    fn reduce(&mut self, least: u8) -> Option<()> {
        while let Some(Waiting::Binary(operator)) = self.waiting.last() {
            let operator = *operator;
            if precedence(operator) < least {
                break;
            }
            self.waiting.pop();
            self.binary(operator)?;
        }
        Some(())
    }

    fn close(&mut self) -> Option<()> {
        self.reduce(0)?;
        let Some(Waiting::Open(function, before)) = self.waiting.pop() else { return None };
        let Some(function) = function else { return (before == 0).then_some(()) };
        let count = before + 1;
        let start = self.kinds.len().checked_sub(count)?;
        let (function, kind) = typed(function, &self.kinds[start..])?;
        self.kinds.truncate(start);
        self.kinds.push(Some(kind));
        self.steps.push(Step::Call(function, count));
        Some(())
    }

    fn value(&mut self, value: f64, kind: Option<Kind>) {
        self.steps.push(Step::Value(value, kind.map_or("none", Kind::unit)));
        self.kinds.push(kind);
    }
}

/// White space and comments from `at` on, and whether any of it is a space.
fn blank(text: &str, mut at: usize) -> Option<(usize, bool)> {
    let bytes = text.as_bytes();
    let mut space = false;
    while at < bytes.len() {
        if bytes[at].is_ascii_whitespace() {
            space = true;
            at += 1;
        } else if text[at..].starts_with("/*") {
            at += 2 + text[at + 2..].find("*/")? + 2;
        } else {
            break;
        }
    }
    Some((at, space))
}

impl Calculation {
    /// Read a value that is one math function. `length` gives the pixels of a
    /// length unit in lower case. The end of the text closes open functions.
    pub(crate) fn parse(text: &str, percentages: Percentages, length: &dyn Fn(&str) -> Option<f64>) -> Option<Self> {
        Self::parse_with_names(text, percentages, length, &[])
    }

    /// As `parse`, with the units of a page. Fonts and the window are known
    /// when the result is asked for.
    pub(super) fn parse_with_units(text: &str, percentages: Percentages) -> Option<Self> {
        Self::read(text, percentages, &page_step, &[]).map(|math| math.reduced())
    }

    /// One size without a function around it.
    pub(super) fn single(number: f64, unit: &str) -> Option<Self> {
        Some(Self { kind: Kind::LENGTH, steps: [page_step(unit, number)?].into() })
    }

    /// A fixed length and a percentage of one.
    pub(super) fn sum(pixels: f64, percent: f64) -> Self {
        Self { kind: Kind::LENGTH, steps: [Step::Value(pixels, "px"), Step::Percent(percent), Step::Binary(b'+')].into() }
    }

    pub(super) fn plus(&self, other: &Self) -> Self {
        Self { kind: self.kind, steps: self.steps.iter().chain(other.steps.iter()).copied().chain([Step::Binary(b'+')]).collect() }
    }

    pub(super) fn negated(&self) -> Self {
        Self { kind: self.kind, steps: self.steps.iter().copied().chain([Step::Value(-1., ""), Step::Binary(b'*')]).collect() }
    }

    /// Whether a part of the result depends on the reference size.
    pub(super) fn has_percent(&self) -> bool { self.steps.iter().any(|step| matches!(step, Step::Percent(_))) }

    /// The sizes that are still unknown, one bit for each.
    pub(super) fn unknown(&self) -> u16 {
        self.steps.iter().fold(0, |all, step| match step {
            Step::Unit(_, name) => match unit(name) {
                Some((_, Size::Part(at, _))) => all | 1 << at,
                _ => all | 1 << WIDTH | 1 << HEIGHT,
            },
            _ => all,
        })
    }

    /// Put in the sizes that are known now, and the reference if it is.
    pub(super) fn with(&self, sizes: Sizes, reference: Option<f64>) -> Self {
        let size = |name: &str| match unit(name)?.1 {
            Size::Pixels(factor) => Some(factor),
            Size::Part(at, factor) => sizes[usize::from(at)].map(|size| size * factor),
            Size::Side(larger) => {
                let (width, height) = sizes[usize::from(WIDTH)].zip(sizes[usize::from(HEIGHT)])?;
                Some(if larger { width.max(height) } else { width.min(height) } * 0.01)
            }
        };
        let steps = self.steps.iter().map(|&step| match step {
            Step::Unit(number, name) => size(name).map_or(step, |size| Step::Value(number * size, "px")),
            Step::Percent(number) => reference.map_or(step, |size| Step::Value(number * size / 100., "px")),
            step => step,
        });
        Self { kind: self.kind, steps: steps.collect() }.reduced()
    }

    /// As `parse`, where each of the names stands for a number that is known
    /// when the result is asked for.
    pub(crate) fn parse_with_names(text: &str, percentages: Percentages, length: &dyn Fn(&str) -> Option<f64>, names: &[&str]) -> Option<Self> {
        Self::read(text, percentages, &|unit, number| length(unit).map(|factor| Step::Value(number * factor, "px")), names)
    }

    fn read(text: &str, percentages: Percentages, length: &dyn Fn(&str, f64) -> Option<Step>, names: &[&str]) -> Option<Self> {
        let text = text.trim_ascii().to_ascii_lowercase();
        let bytes = text.as_bytes();
        let mut parser = Parser { steps: Vec::new(), kinds: Vec::new(), waiting: Vec::new() };
        let mut at = 0;
        let mut operand = true;
        loop {
            let (next, space) = blank(&text, at)?;
            at = next;
            if at >= bytes.len() {
                break;
            }
            // Only one function may stand at the top.
            if parser.waiting.is_empty() && !parser.steps.is_empty() {
                return None;
            }
            if !operand {
                match bytes[at] {
                    b')' => parser.close()?,
                    b',' => {
                        parser.reduce(0)?;
                        let Some(Waiting::Open(Some(_), count)) = parser.waiting.last_mut() else { return None };
                        *count += 1;
                        operand = true;
                    }
                    operator @ (b'+' | b'-' | b'*' | b'/') => {
                        if matches!(operator, b'+' | b'-') && !(space && bytes.get(at + 1).is_some_and(u8::is_ascii_whitespace)) {
                            return None;
                        }
                        parser.reduce(precedence(operator))?;
                        parser.waiting.push(Waiting::Binary(operator));
                        operand = true;
                    }
                    _ => return None,
                }
                at += 1;
                continue;
            }
            if bytes[at] == b'(' {
                // A bracket alone is no math function.
                parser.waiting.last()?;
                parser.waiting.push(Waiting::Open(None, 0));
                at += 1;
                continue;
            }
            let word = |start: usize| start + bytes[start..].iter().take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'-').count();
            if bytes[at].is_ascii_alphabetic() || text[at..].starts_with("-infinity") {
                let end = word(at);
                let name = &text[at..end];
                at = end;
                if bytes.get(at) == Some(&b'(') {
                    let mut function = function(name)?;
                    at += 1;
                    if let Some(Function::Round(strategy)) = &mut function {
                        let (start, _) = blank(&text, at)?;
                        let end = word(start);
                        let known = match &text[start..end] {
                            "nearest" => Some(Strategy::Nearest),
                            "up" => Some(Strategy::Up),
                            "down" => Some(Strategy::Down),
                            "to-zero" => Some(Strategy::ToZero),
                            _ => None,
                        };
                        if let Some(known) = known {
                            *strategy = known;
                            let (comma, _) = blank(&text, end)?;
                            if bytes.get(comma) != Some(&b',') {
                                return None;
                            }
                            at = comma + 1;
                        }
                    }
                    parser.waiting.push(Waiting::Open(function, 0));
                    continue;
                }
                if let Some(at) = names.iter().position(|known| *known == name) {
                    parser.steps.push(Step::Name(at));
                    parser.kinds.push(Some(Kind::NUMBER));
                } else if name == "none" {
                    let limit = match parser.waiting.last() {
                        Some(Waiting::Open(Some(Function::Clamp), 0)) => f64::NEG_INFINITY,
                        Some(Waiting::Open(Some(Function::Clamp), 2)) => f64::INFINITY,
                        _ => return None,
                    };
                    parser.value(limit, None);
                } else {
                    let value = match name {
                        "pi" => std::f64::consts::PI,
                        "e" => std::f64::consts::E,
                        "infinity" => f64::INFINITY,
                        "-infinity" => f64::NEG_INFINITY,
                        "nan" => f64::NAN,
                        _ => return None,
                    };
                    parser.value(value, Some(Kind::NUMBER));
                }
            } else {
                let end = at + translate::number_end(&text[at..])?;
                let number = text[at..end].parse::<f64>().ok()?;
                at = end;
                if bytes.get(at) == Some(&b'%') {
                    at += 1;
                    match percentages {
                        Percentages::Invalid => return None,
                        Percentages::Separate => parser.value(number, Some(Kind::PERCENT)),
                        Percentages::Length => {
                            parser.steps.push(Step::Percent(number));
                            parser.kinds.push(Some(Kind::LENGTH));
                        }
                    }
                } else {
                    let end = word(at);
                    let unit = &text[at..end];
                    at = end;
                    if unit.is_empty() {
                        parser.value(number, Some(Kind::NUMBER));
                    } else if let Some((kind, factor)) = fixed_unit(unit) {
                        parser.value(number * factor, Some(kind));
                    } else {
                        parser.steps.push(length(unit, number)?);
                        parser.kinds.push(Some(Kind::LENGTH));
                    }
                }
            }
            // A number needs a function around it.
            parser.waiting.last()?;
            operand = false;
        }
        if operand {
            return None;
        }
        while !parser.waiting.is_empty() {
            parser.close()?;
        }
        let [Some(kind)] = parser.kinds[..] else { return None };
        Some(Self { kind, steps: parser.steps.into() })
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }

    /// The result, where percentages refer to `reference`. It can be infinite.
    pub(crate) fn value(&self, reference: f64) -> f64 {
        self.value_with(reference, &[])
    }

    /// As `value`, with the numbers of the names.
    pub(crate) fn value_with(&self, reference: f64, names: &[f64]) -> f64 {
        let mut stack: Vec<f64> = Vec::new();
        for step in self.steps.iter() {
            let value = match *step {
                Step::Value(value, _) => value,
                Step::Percent(value) => value * reference / 100.,
                Step::Name(at) => names.get(at).copied().unwrap_or(0.),
                // Who asks puts the sizes in before.
                Step::Unit(..) => f64::NAN,
                Step::Binary(operator) => {
                    let (right, left) = (stack.pop().unwrap_or(f64::NAN), stack.pop().unwrap_or(f64::NAN));
                    binary(operator, left, right)
                }
                Step::Call(function, count) => {
                    let start = stack.len().saturating_sub(count);
                    let value = call(function, &stack[start..]);
                    stack.truncate(start);
                    value
                }
            };
            stack.push(value);
        }
        // A result that is no number counts as zero.
        stack.pop().filter(|value| !value.is_nan()).unwrap_or(0.)
    }

    /// The same calculation with one number for each part that is known.
    /// https://www.w3.org/TR/css-values-4/#calc-simplification
    fn reduced(self) -> Self {
        let mut steps: Vec<Step> = Vec::with_capacity(self.steps.len());
        // Where the steps of each part begin.
        let mut parts: Vec<usize> = Vec::new();
        for &step in self.steps.iter() {
            let count = match step { Step::Binary(_) => 2, Step::Call(_, count) => count, _ => 0 };
            let first = parts.len().saturating_sub(count);
            let start = parts.get(first).copied().filter(|_| count != 0).unwrap_or(steps.len());
            parts.truncate(first);
            parts.push(start);
            match if steps.len() - start == count && count != 0 { known(step, &steps[start..]) } else { None } {
                Some(number) => { steps.truncate(start); steps.push(number); }
                None => steps.push(step),
            }
        }
        Self { kind: self.kind, steps: steps.into() }
    }

    /// The calculation as text, with a function around it.
    /// https://www.w3.org/TR/css-values-4/#serialize-a-math-function
    pub(super) fn text(&self) -> String {
        let number = |value: f64, unit: &str| match value {
            _ if unit == "none" => unit.to_owned(),
            value if value.is_finite() => format!("{}{unit}", if value == 0. { 0. } else { value }),
            value => format!("{}{}", if value.is_nan() { "NaN" } else if value > 0. { "infinity" } else { "-infinity" },
                if unit.is_empty() { String::new() } else { format!(" * 1{unit}") }),
        };
        // Each part with how strongly its last operator binds.
        let mut stack: Vec<(String, u8)> = Vec::new();
        for step in self.steps.iter() {
            let part = match *step {
                Step::Value(value, unit) => (number(value, unit), if value.is_finite() || unit.len() != 2 { 3 } else { 2 }),
                Step::Percent(value) => (number(value, "%"), 3),
                Step::Unit(value, unit) => (number(value, unit), 3),
                Step::Name(_) => (String::new(), 3),
                Step::Binary(operator) => {
                    let (right, left) = (stack.pop().unwrap_or_default(), stack.pop().unwrap_or_default());
                    let least = precedence(operator);
                    let around = |(text, binds): (String, u8), bracket: bool| if bracket && binds != 0 { format!("({text})") } else { text };
                    let (left_bracket, right_bracket) = (left.1 < least, right.1 <= least);
                    (format!("{} {} {}", around(left, left_bracket), char::from(operator), around(right, right_bracket)), least)
                }
                Step::Call(function, count) => {
                    let parts = stack.split_off(stack.len().saturating_sub(count));
                    let (name, strategy) = function.name();
                    let parts: Vec<String> = strategy.map(str::to_owned).into_iter().chain(parts.into_iter().map(|part| part.0)).collect();
                    (format!("{name}({})", parts.join(", ")), 4)
                }
            };
            stack.push(part);
        }
        match stack.pop().unwrap_or_default() {
            (text, 4) => text,
            (text, _) => format!("calc({text})"),
        }
    }

    /// The result as a fixed part and a percentage, if it has this form.
    pub(crate) fn linear(&self) -> Option<(f64, f64)> {
        let mut stack: Vec<(f64, f64)> = Vec::new();
        for step in self.steps.iter() {
            let value = match *step {
                Step::Value(value, _) => (value, 0.),
                Step::Percent(value) => (0., value),
                Step::Name(_) | Step::Unit(..) => return None,
                Step::Binary(operator) => {
                    let (right, left) = (stack.pop()?, stack.pop()?);
                    let scaled = |(a, b): (f64, f64), by: f64| (binary(operator, a, by), if b == 0. { 0. } else { binary(operator, b, by) });
                    match operator {
                        b'*' if right.1 == 0. => scaled(left, right.0),
                        b'*' if left.1 == 0. => scaled(right, left.0),
                        b'/' if right.1 == 0. => scaled(left, right.0),
                        b'*' | b'/' => return None,
                        _ => (binary(operator, left.0, right.0), binary(operator, left.1, right.1)),
                    }
                }
                Step::Call(function, count) => {
                    let start = stack.len().checked_sub(count)?;
                    let fixed: Option<Vec<f64>> = stack[start..].iter().map(|&(a, b)| (b == 0.).then_some(a)).collect();
                    let value = (call(function, &fixed?), 0.);
                    stack.truncate(start);
                    value
                }
            };
            stack.push(value);
        }
        let (fixed, percent) = stack.pop()?;
        Some(if fixed.is_nan() || percent.is_nan() { (0., 0.) } else { (fixed, percent) })
    }
}

fn binary(operator: u8, left: f64, right: f64) -> f64 {
    match operator {
        b'+' => left + right,
        b'-' => left - right,
        b'*' => left * right,
        _ => left / right,
    }
}

/// The smaller of two values. A value that is no number wins, and -0 is less
/// than 0.
fn least(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b || a == b && a.is_sign_negative() {
        a
    } else {
        b
    }
}

fn greatest(a: f64, b: f64) -> f64 {
    -least(-a, -b)
}

/// The sine of an angle in degrees, exact at right angles.
fn sine(degrees: f64) -> f64 {
    let turn = degrees % 360.;
    match turn.abs() {
        0. | 180. => 0f64.copysign(degrees),
        90. => 1f64.copysign(turn),
        270. => -1f64.copysign(turn),
        30. | 150. => 0.5f64.copysign(turn),
        210. | 330. => -0.5f64.copysign(turn),
        _ => turn.to_radians().sin(),
    }
}

fn cosine(degrees: f64) -> f64 {
    match (degrees % 360.).abs() {
        0. => 1.,
        90. | 270. => 0.,
        180. => -1.,
        60. | 300. => 0.5,
        120. | 240. => -0.5,
        turn => turn.to_radians().cos(),
    }
}

fn tangent(degrees: f64) -> f64 {
    match degrees % 360. {
        90. | -270. => f64::INFINITY,
        -90. | 270. => f64::NEG_INFINITY,
        turn if turn % 180. == 0. => 0f64.copysign(degrees),
        45. | 225. | -135. | -315. => 1.,
        -45. | -225. | 135. | 315. => -1.,
        turn => turn.to_radians().tan(),
    }
}

fn round(strategy: Strategy, value: f64, step: f64) -> f64 {
    let step = step.abs();
    if value.is_nan() || step.is_nan() || step == 0. || value.is_infinite() && step.is_infinite() {
        return f64::NAN;
    }
    if value.is_infinite() {
        return value;
    }
    if step.is_infinite() {
        return match strategy {
            Strategy::Up if value > 0. => f64::INFINITY,
            Strategy::Down if value < 0. => f64::NEG_INFINITY,
            _ => 0f64.copysign(value),
        };
    }
    if value % step == 0. {
        return value;
    }
    // Zero has the sign of the side it is reached from.
    let lower = (value / step).floor() * step;
    let lower = if lower == 0. { 0. } else { lower };
    let upper = (value / step).ceil() * step;
    let upper = if upper == 0. { -0. } else { upper };
    match strategy {
        Strategy::Up => upper,
        Strategy::Down => lower,
        Strategy::Nearest => if value - lower < upper - value { lower } else { upper },
        Strategy::ToZero => if lower.abs() < upper.abs() { lower } else { upper },
    }
}

/// The remainder with the sign of the value, or for `floored` of the step.
fn remainder(value: f64, step: f64, floored: bool) -> f64 {
    if value.is_nan() || step.is_nan() || value.is_infinite() || step == 0. {
        return f64::NAN;
    }
    let opposite = value.is_sign_negative() != step.is_sign_negative();
    if step.is_infinite() {
        return if floored && opposite { f64::NAN } else { value };
    }
    let rest = value % step;
    if !floored {
        rest
    } else if rest == 0. {
        0f64.copysign(step)
    } else if opposite {
        rest + step
    } else {
        rest
    }
}

fn call(function: Function, values: &[f64]) -> f64 {
    let first = values.first().copied().unwrap_or(f64::NAN);
    let second = values.get(1).copied();
    match function {
        Function::Min => values.iter().copied().fold(f64::INFINITY, least),
        Function::Max => values.iter().copied().fold(f64::NEG_INFINITY, greatest),
        Function::Clamp => match values {
            &[low, value, high] => greatest(low, least(value, high)),
            _ => f64::NAN,
        },
        Function::Round(strategy) => round(strategy, first, second.unwrap_or(1.)),
        Function::Mod => remainder(first, second.unwrap_or(f64::NAN), true),
        Function::Rem => remainder(first, second.unwrap_or(f64::NAN), false),
        Function::Sin(degrees) => if degrees { sine(first) } else { first.sin() },
        Function::Cos(degrees) => if degrees { cosine(first) } else { first.cos() },
        Function::Tan(degrees) => if degrees { tangent(first) } else { first.tan() },
        Function::Asin => first.asin().to_degrees(),
        Function::Acos => first.acos().to_degrees(),
        Function::Atan => first.atan().to_degrees(),
        Function::Atan2 => first.atan2(second.unwrap_or(f64::NAN)).to_degrees(),
        Function::Pow => first.powf(second.unwrap_or(f64::NAN)),
        Function::Sqrt => first.sqrt(),
        Function::Hypot => match values {
            [value] => value.abs(),
            _ => values.iter().copied().fold(0., f64::hypot),
        },
        Function::Log => match second {
            None => first.ln(),
            Some(base) if base == 2. => first.log2(),
            Some(base) if base == 10. => first.log10(),
            Some(base) => first.ln() / base.ln(),
        },
        Function::Exp => first.exp(),
        Function::Abs => first.abs(),
        Function::Sign => if first == 0. || first.is_nan() { first } else { first.signum() },
    }
}

#[cfg(test)]
#[path = "css_math_tests.rs"]
mod tests;
