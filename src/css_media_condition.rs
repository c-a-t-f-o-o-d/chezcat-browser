//! The grammar of media queries, their three truth values, and their text.
//! https://www.w3.org/TR/mediaqueries-4/#mq-syntax
use super::{Hover, MediaEnvironment};
use std::{borrow::Cow, fmt};

/// Groups inside of each other beyond this number count as unknown.
const DEPTH: usize = 64;

/// The logic of Kleene: `and` is the least of the values and `or` the greatest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Truth { No, Unknown, Yes }

impl Truth {
    const ALL: [Self; 3] = [Self::No, Self::Unknown, Self::Yes];
    fn of(value: bool) -> Self { if value { Self::Yes } else { Self::No } }
    fn not(self) -> Self { match self { Self::No => Self::Yes, Self::Unknown => Self::Unknown, Self::Yes => Self::No } }
    fn bit(self) -> u8 { 1 << self as u8 }
}

/// What a condition says now, and all that it can say in other windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Value { now: Truth, ever: u8 }

impl Value {
    const UNKNOWN: Self = Self { now: Truth::Unknown, ever: 2 };
    fn fixed(now: bool) -> Self { let now = Truth::of(now); Self { now, ever: now.bit() } }
    /// A feature that the browser knows. Without a window its value is open,
    /// unless it is the same for every window.
    fn known(name: &str, now: Option<bool>) -> Self {
        let settled = measured(name, None).is_some_and(|feature| feature.1.is_some()) || chosen(name, None).is_some_and(|feature| feature.1.is_some());
        match now {
            Some(now) if settled => Self::fixed(now),
            now => Self { now: now.map_or(Truth::Unknown, Truth::of), ever: Truth::No.bit() | Truth::Yes.bit() },
        }
    }
    fn map(self, other: Self, join: impl Fn(Truth, Truth) -> Truth) -> Self {
        let mut ever = 0;
        for a in Truth::ALL { for b in Truth::ALL { if self.ever & a.bit() != 0 && other.ever & b.bit() != 0 { ever |= join(a, b).bit(); } } }
        Self { now: join(self.now, other.now), ever }
    }
    fn not(self) -> Self { self.map(self, |a, _| a.not()) }
    fn and(self, other: Self) -> Self { self.map(other, Ord::min) }
    fn or(self, other: Self) -> Self { self.map(other, Ord::max) }
    /// Nothing but unknown parts decides, so that no window can match.
    fn hopeless(self) -> bool { self.ever & Truth::Unknown.bit() != 0 && self.ever & Truth::Yes.bit() == 0 }
}

#[derive(Clone, Debug, PartialEq)]
enum Kind<'a> {
    Space, Word(Cow<'a, str>), Function, Number(f64, &'a str), Symbol(u8),
    /// The opening of a block with the place of its end.
    Open(u8), Close(u8), Other, Bad,
}

#[derive(Clone, Debug)]
struct Token<'a> { kind: Kind<'a>, start: usize, end: usize, /** The closing token of a block. */ close: usize }

/// The tokens of CSS Syntax as far as a query can tell them apart.
fn tokens(source: &str) -> Vec<Token<'_>> {
    let bytes = source.as_bytes();
    let mut out: Vec<Token> = Vec::with_capacity(source.len() / 3 + 4);
    let mut open = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if super::super::selector_comments::skip(bytes, &mut at) { continue; }
        let start = at;
        let kind = match bytes[at] {
            byte if super::space(byte) => { while bytes.get(at).is_some_and(|&byte| super::space(byte)) { at += 1; } Kind::Space }
            quote @ (b'"' | b'\'') => string(bytes, &mut at, quote),
            _ if number_starts(&bytes[at..]) => {
                let value = number(source, &mut at);
                let unit = at;
                if bytes.get(at) == Some(&b'%') { at += 1; } else if name_starts(&bytes[at..]) { name(source, &mut at); }
                Kind::Number(value, &source[unit..at])
            }
            _ if name_starts(&bytes[at..]) => {
                let word = name(source, &mut at);
                if bytes.get(at) == Some(&b'(') { at += 1; Kind::Function } else { Kind::Word(word) }
            }
            byte @ (b'(' | b'[' | b'{') => { at += 1; Kind::Open(byte) }
            byte @ (b')' | b']' | b'}') => { at += 1; Kind::Close(byte) }
            byte if byte.is_ascii() => { at += 1; Kind::Symbol(byte) }
            _ => { at += source[at..].chars().next().map_or(1, char::len_utf8); Kind::Other }
        };
        let place = out.len();
        let mut token = Token { kind, start, end: at, close: place };
        match token.kind {
            Kind::Open(byte) => open.push((place, match byte { b'(' => b')', b'[' => b']', _ => b'}' })),
            Kind::Function => open.push((place, b')')),
            Kind::Close(byte) => match open.last() {
                Some(&(block, end)) if end == byte => { out[block].close = place; open.pop(); }
                _ => token.kind = Kind::Bad,
            },
            _ => {}
        }
        out.push(token);
    }
    // The end of the text closes what is open.
    for (block, byte) in open.into_iter().rev() {
        let place = out.len();
        out[block].close = place;
        out.push(Token { kind: Kind::Close(byte), start: source.len(), end: source.len(), close: place });
    }
    out
}

fn string(bytes: &[u8], at: &mut usize, quote: u8) -> Kind<'static> {
    *at += 1;
    while let Some(&byte) = bytes.get(*at) {
        match byte {
            b'\n' | b'\r' | 0x0c => return Kind::Bad,
            b'\\' => *at = (*at + 2).min(bytes.len()),
            _ => { *at += 1; if byte == quote { break; } }
        }
    }
    Kind::Other
}

fn number_starts(bytes: &[u8]) -> bool {
    let bytes = if matches!(bytes.first(), Some(b'+' | b'-')) { &bytes[1..] } else { bytes };
    let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    digit(0) || bytes.first() == Some(&b'.') && digit(1)
}

fn number(source: &str, at: &mut usize) -> f64 {
    let (bytes, start) = (source.as_bytes(), *at);
    let digits = |at: &mut usize| while bytes.get(*at).is_some_and(u8::is_ascii_digit) { *at += 1; };
    if matches!(bytes[*at], b'+' | b'-') { *at += 1; }
    digits(at);
    if bytes.get(*at) == Some(&b'.') && bytes.get(*at + 1).is_some_and(u8::is_ascii_digit) { *at += 1; digits(at); }
    if matches!(bytes.get(*at), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(*at + 1), Some(b'+' | b'-')));
        if bytes.get(*at + 1 + sign).is_some_and(u8::is_ascii_digit) { *at += 1 + sign; digits(at); }
    }
    let limit = f64::from(f32::MAX);
    source[start..*at].parse().map_or(f64::NAN, |value: f64| value.clamp(-limit, limit))
}

fn name_byte(byte: u8) -> bool { byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') || !byte.is_ascii() }
fn escape(bytes: &[u8]) -> bool { bytes.first() == Some(&b'\\') && bytes.get(1).is_some_and(|byte| !matches!(byte, b'\n' | b'\r' | 0x0c)) }
fn name_starts(bytes: &[u8]) -> bool {
    let rest = if bytes.first() == Some(&b'-') { &bytes[1..] } else { bytes };
    escape(rest) || rest.first().is_some_and(|&byte| name_byte(byte) && !byte.is_ascii_digit() && (byte != b'-' || rest.len() < bytes.len()))
}

fn name<'a>(source: &'a str, at: &mut usize) -> Cow<'a, str> {
    let (bytes, start) = (source.as_bytes(), *at);
    while bytes.get(*at).is_some_and(|&byte| name_byte(byte)) { *at += 1; }
    if !escape(&bytes[*at..]) { return Cow::Borrowed(&source[start..*at]); }
    let mut out = source[start..*at].to_owned();
    loop {
        if escape(&bytes[*at..]) {
            *at += 1;
            let digits = bytes[*at..].iter().take(6).take_while(|byte| byte.is_ascii_hexdigit()).count();
            if digits == 0 {
                let character = source[*at..].chars().next().unwrap_or('\u{fffd}');
                *at += character.len_utf8();
                out.push(character);
            } else {
                let code = u32::from_str_radix(&source[*at..*at + digits], 16).unwrap_or(0);
                out.push(char::from_u32(code).filter(|&character| character != '\0').unwrap_or('\u{fffd}'));
                *at += digits;
                if bytes[*at..].starts_with(b"\r\n") { *at += 2; } else if bytes.get(*at).is_some_and(|&byte| super::space(byte)) { *at += 1; }
            }
        } else if let Some(character) = source[*at..].chars().next().filter(|&character| !character.is_ascii() || name_byte(character as u8)) {
            *at += character.len_utf8();
            out.push(character);
        } else { return Cow::Owned(out); }
    }
}

/// Visit the queries of a list: what each says now, or nothing for one that is
/// `not all`, whether it can be true in some window, and its text if `write`
/// asks for it.
pub(super) fn queries(source: &str, environment: Option<MediaEnvironment>, write: bool, visit: impl FnMut(Option<bool>, bool, &str)) {
    queries_at(source, environment, None, write, visit);
}

/// The same with a number of device pixels for each pixel of CSS. Only with it
/// the resolution is a feature.
pub(super) fn queries_at(source: &str, environment: Option<MediaEnvironment>, density: Option<f64>, write: bool, mut visit: impl FnMut(Option<bool>, bool, &str)) {
    let tokens = tokens(source);
    if tokens.iter().all(|token| token.kind == Kind::Space) { return; }
    let (mut start, mut at) = (0, 0);
    while at <= tokens.len() {
        if at == tokens.len() || tokens[at].kind == Kind::Symbol(b',') {
            let mut reader = Reader { source, tokens: &tokens[..at], at: start, environment, density, text: write.then(String::new) };
            let value = reader.query().filter(|value| !value.hopeless());
            visit(value.map(|value| value.now == Truth::Yes), value.is_some_and(|value| value.ever & Truth::Yes.bit() != 0), if value.is_some() { reader.text.as_deref().unwrap_or_default() } else { "not all" });
            start = at + 1;
        }
        at = tokens.get(at).map_or(at, |token| token.close.max(at)) + 1;
    }
}

/// What one condition without a type says, or nothing if it has mistakes or
/// only unknown parts.
pub(super) fn condition(source: &str, environment: MediaEnvironment, density: f64) -> Option<bool> {
    let tokens = tokens(source);
    let mut reader = Reader { source, tokens: &tokens, at: 0, environment: Some(environment), density: Some(density), text: None };
    let value = reader.condition(true, 0, tokens.len()).filter(|value| !value.hopeless())?;
    Some(value.now == Truth::Yes)
}

struct Reader<'a, 'b> { source: &'a str, tokens: &'b [Token<'a>], at: usize, environment: Option<MediaEnvironment>, density: Option<f64>, text: Option<String> }

impl<'a> Reader<'a, '_> {
    fn put(&mut self, part: fmt::Arguments<'_>) { if let Some(text) = &mut self.text { let _ = fmt::Write::write_fmt(text, part); } }

    fn spaces(&mut self) { while self.tokens.get(self.at).is_some_and(|token| token.kind == Kind::Space) { self.at += 1; } }

    /// The next word if it is one of these.
    fn keyword(&mut self, words: &[&'static str]) -> Option<&'static str> {
        self.spaces();
        let Kind::Word(word) = &self.tokens.get(self.at)?.kind else { return None };
        let word = words.iter().find(|other| word.eq_ignore_ascii_case(other))?;
        self.at += 1;
        Some(word)
    }

    fn query(&mut self) -> Option<Value> {
        self.spaces();
        let start = self.at;
        let prefix = self.keyword(&["not", "only"]);
        self.spaces();
        let Some(Kind::Word(kind)) = self.tokens.get(self.at).map(|token| &token.kind) else {
            self.at = start;
            return self.condition(true, 0, self.tokens.len());
        };
        if ["not", "only", "and", "or", "layer"].iter().any(|word| kind.eq_ignore_ascii_case(word)) { return None; }
        let kind = lower(kind);
        let own = &self.tokens[self.at];
        let own = lower(&self.source[own.start..own.end]);
        let mut value = Value::fixed(matches!(&*kind, "all" | "screen"));
        self.at += 1;
        self.spaces();
        let more = self.at < self.tokens.len();
        let named = !more || kind != "all" || prefix.is_some();
        if let Some(prefix) = prefix { self.put(format_args!("{prefix} ")); }
        if named { self.put(format_args!("{own}")); }
        if more {
            self.keyword(&["and"])?;
            if named { self.put(format_args!(" and ")); }
            value = value.and(self.condition(false, 0, self.tokens.len())?);
        }
        Some(if prefix == Some("not") { value.not() } else { value })
    }

    /// The conditions up to `end`, joined by one kind of word.
    fn condition(&mut self, or: bool, depth: usize, end: usize) -> Option<Value> {
        if self.keyword(&["not"]).is_some() {
            self.put(format_args!("not "));
            let value = self.group(depth)?.not();
            self.spaces();
            return (self.at == end).then_some(value);
        }
        let mut value = self.group(depth)?;
        let mut joined = None;
        loop {
            self.spaces();
            if self.at == end { return Some(value); }
            let word = self.keyword(if or { &["and", "or"] } else { &["and"] })?;
            if *joined.get_or_insert(word) != word { return None; }
            self.put(format_args!(" {word} "));
            let next = self.group(depth)?;
            value = if word == "and" { value.and(next) } else { value.or(next) };
        }
    }

    /// What stands in parentheses: a condition, a feature, or something of the
    /// future.
    fn group(&mut self, depth: usize) -> Option<Value> {
        self.spaces();
        let (start, block) = (self.at, self.tokens.get(self.at)?);
        let end = block.close;
        if !matches!(block.kind, Kind::Open(b'(') | Kind::Function) || self.tokens[start..end].iter().any(|token| token.kind == Kind::Bad) { return None; }
        let text = self.text.as_ref().map(String::len);
        if block.kind == Kind::Open(b'(') {
            self.put(format_args!("("));
            self.at = start + 1;
            self.spaces();
            let nested = match self.tokens[self.at].kind {
                Kind::Open(b'(') | Kind::Function => true,
                Kind::Word(ref word) => word.eq_ignore_ascii_case("not"),
                _ => false,
            };
            let value = if nested { (depth < DEPTH).then(|| self.condition(true, depth + 1, end)).flatten() } else { self.feature(start + 1, end) };
            if let Some(value) = value {
                self.put(format_args!(")"));
                self.at = end + 1;
                return Some(value);
            }
            if let (Some(own), Some(length)) = (&mut self.text, text) { own.truncate(length); }
        }
        let (own, open) = (&self.source[block.start..self.tokens[end].end], self.tokens[end].start == self.tokens[end].end);
        self.put(format_args!("{own}{}", if open { ")" } else { "" }));
        self.at = end + 1;
        Some(Value::UNKNOWN)
    }
}

/// A text in lower case, which it usually is.
fn lower(text: &str) -> Cow<'_, str> {
    if text.bytes().any(|byte| byte.is_ascii_uppercase()) { Cow::Owned(text.to_ascii_lowercase()) } else { Cow::Borrowed(text) }
}

/// The one word of a part.
fn word<'t>(part: &[&'t Token<'_>]) -> Option<Cow<'t, str>> { match part { [Token { kind: Kind::Word(word), .. }] => Some(lower(word)), _ => None } }

/// How a value is written.
enum Shown<'a> { Number(f64), Length(f64, Cow<'a, str>), Ratio(f64, f64), Math(String) }

impl fmt::Display for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(value) => write!(f, "{value}"),
            Self::Length(value, unit) => write!(f, "{value}{unit}"),
            Self::Ratio(a, b) => write!(f, "{a} / {b}"),
            Self::Math(text) => f.write_str(text),
        }
    }
}

/// A number, a length in pixels, a ratio, or dots for each pixel.
#[derive(Clone, Copy, PartialEq)]
enum Type { Length, Integer, Ratio, Resolution }

/// What the browser knows about the device behind a page, for features that
/// have an order.
fn measured(name: &str, window: Option<MediaEnvironment>) -> Option<(Type, Option<f64>)> {
    Some(match name {
        "width" => (Type::Length, window.map(|window| window.width)),
        "height" => (Type::Length, window.map(|window| window.height)),
        "aspect-ratio" => (Type::Ratio, window.map(|window| window.width / window.height)),
        // The picture of a page has 8 bits for each of its three colors.
        "color" => (Type::Integer, Some(8.0)),
        "color-index" | "monochrome" => (Type::Integer, Some(0.0)),
        _ => return None,
    })
}

/// The words of a feature, the one that is true, and whether that one is false
/// for the feature alone.
type Choice = (&'static [&'static str], Option<&'static str>, bool);

fn chosen(name: &str, window: Option<MediaEnvironment>) -> Option<Choice> {
    let hover = window.map(|window| window.hover);
    let mouse = |yes, no| hover.and_then(|hover| match hover { Hover::Hover => Some(yes), Hover::None => Some(no), Hover::Unknown => None });
    // Preferences that this browser has no setting for are the usual ones.
    const REDUCED: &[&str] = &["no-preference", "reduce"];
    Some(match name {
        "orientation" => (&["portrait", "landscape"], window.map(|window| if window.height >= window.width { "portrait" } else { "landscape" }), false),
        "hover" | "any-hover" => (&["none", "hover"], mouse("hover", "none"), hover == Some(Hover::None)),
        "pointer" | "any-pointer" => (&["none", "coarse", "fine"], mouse("fine", "none"), hover == Some(Hover::None)),
        "prefers-color-scheme" => (&["light", "dark"], Some("light"), false),
        // The renderer keeps the colors of authors.
        "forced-colors" => (&["none", "active"], Some("none"), true),
        "prefers-reduced-motion" | "prefers-reduced-transparency" | "prefers-reduced-data" => (REDUCED, Some("no-preference"), true),
        "prefers-contrast" => (&["no-preference", "less", "more", "custom"], Some("no-preference"), true),
        "inverted-colors" => (&["none", "inverted"], Some("none"), true),
        "update" => (&["none", "slow", "fast"], Some("fast"), false),
        "scan" => (&["interlace", "progressive"], Some("progressive"), false),
        "overflow-block" => (&["none", "scroll", "paged"], Some("scroll"), false),
        "overflow-inline" => (&["none", "scroll"], Some("scroll"), false),
        "color-gamut" => (&["srgb", "p3", "rec2020"], Some("srgb"), false),
        "dynamic-range" | "video-dynamic-range" => (&["standard", "high"], Some("standard"), false),
        "grid" => (&["0", "1"], Some("0"), true),
        _ => return None,
    })
}

fn compare(a: f64, sign: &str, b: f64) -> bool {
    match sign { "<" => a < b, "<=" => a <= b, ">" => a > b, ">=" => a >= b, _ => a == b }
}

impl<'a> Reader<'a, '_> {
    fn measured(&self, name: &str) -> Option<(Type, Option<f64>)> {
        if name == "resolution" { self.density.map(|density| (Type::Resolution, Some(density))) } else { measured(name, self.environment) }
    }

    /// A feature alone, with a value, or with one or two comparisons. The words
    /// that nobody knows, and values that do not fit, are nothing here.
    fn feature(&mut self, start: usize, end: usize) -> Option<Value> {
        let parts: Vec<&Token<'a>> = self.tokens[start..end].iter().filter(|token| token.kind != Kind::Space).collect();
        if let Some(name) = word(&parts) {
            let value = if let Some((_, value)) = self.measured(&name) { value.map(|value| value != 0.0 && !value.is_nan()) }
                else { let (_, now, off) = chosen(&name, self.environment)?; now.map(|_| !off) };
            self.put(format_args!("{name}"));
            return Some(Value::known(&name, value));
        }
        if parts.get(1).is_some_and(|token| token.kind == Kind::Symbol(b':')) {
            let name = word(&parts[..1])?;
            let value = &parts[2..];
            let (sign, plain) = if let Some(name) = name.strip_prefix("min-") { (">=", name) } else if let Some(name) = name.strip_prefix("max-") { ("<=", name) } else { ("=", &*name) };
            if let Some((kind, now)) = self.measured(plain) {
                let (amount, text) = self.amount(value, kind)?;
                self.put(format_args!("{name}: {text}"));
                return Some(Value::known(plain, now.filter(|_| !amount.is_nan()).map(|now| compare(now, sign, amount))));
            }
            let (words, now, _) = chosen(&name, self.environment)?;
            let value = match value { [Token { kind: Kind::Number(value, ""), start, end, .. }] if value.fract() == 0.0 && !self.source[*start..*end].contains('.') => Cow::Borrowed(match value + 0.0 { 0.0 => "0", 1.0 => "1", _ => return None }), value => word(value)? };
            if !words.contains(&&*value) { return None; }
            self.put(format_args!("{name}: {value}"));
            return Some(Value::known(&name, now.map(|now| now == value)));
        }
        // The signs outside of functions, `<=` and `>=` without a space.
        let mut signs = Vec::new();
        let mut at = 0;
        while at < parts.len() {
            if let Kind::Symbol(byte @ (b'<' | b'>' | b'=')) = parts[at].kind {
                let equal = byte != b'=' && parts.get(at + 1).is_some_and(|next| next.kind == Kind::Symbol(b'=') && next.start == parts[at].end);
                let sign = match (byte, equal) { (b'<', false) => "<", (b'<', true) => "<=", (b'>', false) => ">", (b'>', true) => ">=", _ => "=" };
                signs.push((at, at + 1 + usize::from(equal), sign));
                at += usize::from(equal);
            }
            at += 1;
        }
        let turned = |sign| match sign { "<" => ">", "<=" => ">=", ">" => "<", ">=" => "<=", sign => sign };
        let check = |name: &str, tests: &[(&'static str, &[&Token<'a>])]| -> Option<(Value, [Shown<'a>; 2])> {
            let (kind, now) = self.measured(name)?;
            let (mut result, mut texts) = (Some(true), [Shown::Number(0.0), Shown::Number(0.0)]);
            for ((sign, value), shown) in tests.iter().zip(&mut texts) {
                let (amount, text) = self.amount(value, kind)?;
                let part = now.filter(|_| !amount.is_nan()).map(|now| compare(now, sign, amount));
                result = result.zip(part).map(|(a, b)| a && b);
                *shown = text;
            }
            Some((Value::known(name, result), texts))
        };
        Some(match signs[..] {
            [(at, next, sign)] => {
                let (left, right) = (&parts[..at], &parts[next..]);
                if let Some(name) = word(left).filter(|name| self.measured(name).is_some()) {
                    let (value, texts) = check(&name, &[(sign, right)])?;
                    self.put(format_args!("{name} {sign} {}", texts[0]));
                    value
                } else {
                    let name = word(right)?;
                    let (value, texts) = check(&name, &[(turned(sign), left)])?;
                    self.put(format_args!("{} {sign} {name}", texts[0]));
                    value
                }
            }
            [(at, next, first), (at2, next2, second)] if first != "=" && second != "=" && first.as_bytes()[0] == second.as_bytes()[0] => {
                let name = word(&parts[next..at2])?;
                let (value, texts) = check(&name, &[(turned(first), &parts[..at]), (second, &parts[next2..])])?;
                self.put(format_args!("{} {first} {name} {second} {}", texts[0], texts[1]));
                value
            }
            _ => return None,
        })
    }

    /// A value and its text. A length that needs a window is not a number
    /// without one.
    fn amount(&self, parts: &[&Token<'a>], kind: Type) -> Option<(f64, Shown<'a>)> {
        const FONT: f64 = super::super::INITIAL_FONT_SIZE as f64;
        let number = |token: &Token<'a>| match token.kind { Kind::Number(value, "") if value.is_finite() => Some(value + 0.0), _ => None };
        match (kind, parts) {
            (Type::Ratio, [a]) => { let a = number(a).filter(|a| *a >= 0.0)?; Some((a, Shown::Ratio(a, 1.0))) }
            (Type::Ratio, [a, sign, b]) if sign.kind == Kind::Symbol(b'/') => {
                let [a, b] = [a, b].map(|part| number(part).filter(|value| *value >= 0.0));
                let (a, b) = (a?, b?);
                Some((a / b, Shown::Ratio(a, b)))
            }
            (Type::Integer, [token]) => {
                let value = number(token).filter(|value| value.fract() == 0.0 && !self.source[token.start..token.end].contains(['.', 'e', 'E']))?;
                Some((value, Shown::Number(value)))
            }
            (Type::Resolution, [Token { kind: Kind::Number(value, unit), .. }]) => {
                let unit = lower(unit);
                let dots = match &*unit { "dppx" | "x" => *value, "dpi" => value / 96.0, "dpcm" => value * 2.54 / 96.0, _ => return None };
                dots.is_finite().then(|| (dots, Shown::Length(value + 0.0, unit)))
            }
            (Type::Length, [token @ Token { kind: Kind::Number(value, unit), .. }]) => {
                if unit.is_empty() { return number(token).filter(|value| *value == 0.0).map(|_| (0.0, Shown::Length(0.0, "px".into()))); }
                let unit = lower(unit);
                let side = |share: fn(MediaEnvironment) -> f64| self.environment.map_or(f64::NAN, |window| share(window) / 100.0);
                // Relative lengths have the first font size, which no style of
                // the page changes.
                let scale = match &*unit {
                    "px" => 1.0,
                    "em" | "rem" => FONT,
                    "ex" | "ch" | "rex" | "rch" => FONT / 2.0,
                    "in" => 96.0,
                    "cm" => 96.0 / 2.54,
                    "mm" => 96.0 / 25.4,
                    "q" => 96.0 / 101.6,
                    "pt" => 4.0 / 3.0,
                    "pc" => 16.0,
                    "vw" | "svw" | "lvw" | "dvw" | "vi" | "svi" | "lvi" | "dvi" => side(|window| window.width),
                    "vh" | "svh" | "lvh" | "dvh" | "vb" | "svb" | "lvb" | "dvb" => side(|window| window.height),
                    "vmin" | "svmin" | "lvmin" | "dvmin" => side(|window| window.width.min(window.height)),
                    "vmax" | "svmax" | "lvmax" | "dvmax" => side(|window| window.width.max(window.height)),
                    _ => return None,
                };
                let value = value + 0.0;
                (value.is_finite() && !(value * scale).is_infinite()).then(|| (value * scale, Shown::Length(value, unit)))
            }
            (Type::Length, [first @ Token { kind: Kind::Function, .. }, ..]) => {
                let last = &self.tokens[first.close];
                if parts.last()?.start != last.start { return None; }
                let mut text = super::super::without_comments(&self.source[first.start..last.end]).to_ascii_lowercase();
                if last.start == last.end { text.push(')'); }
                let length = super::super::sizing_math::length(&text, true).filter(|length| !length.has_percentage())?;
                let value = super::super::sizing_math::resolve_viewport(length, self.environment).resolve(0.0, FONT as f32, FONT as f32);
                Some((value.map_or(f64::NAN, f64::from), Shown::Math(text)))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "css_media_condition_tests.rs"]
mod tests;
