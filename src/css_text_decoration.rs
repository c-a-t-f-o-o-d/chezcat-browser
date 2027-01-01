//! The lines under, over and through text.
//! https://www.w3.org/TR/css-text-decor-4/#line-decoration
use super::*;
use std::sync::Arc;

const LINE: &str = "text-decoration-line";
const STYLE: &str = "text-decoration-style";
const COLOR: &str = "text-decoration-color";
const THICKNESS: &str = "text-decoration-thickness";
const POSITION: &str = "text-underline-position";
const OFFSET: &str = "text-underline-offset";
const INK: &str = "text-decoration-skip-ink";

pub(crate) const UNDER: u8 = 1;
pub(crate) const OVER: u8 = 2;
pub(crate) const THROUGH: u8 = 4;
const BLINK: u8 = 8;
pub(crate) const SPELLING: u8 = 16;
pub(crate) const GRAMMAR: u8 = 32;
const LINES: [(&str, u8); 6] = [("underline", UNDER), ("overline", OVER), ("line-through", THROUGH), ("blink", BLINK), ("spelling-error", SPELLING), ("grammar-error", GRAMMAR)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Pattern { #[default] Solid, Double, Dotted, Dashed, Wavy }
const PATTERNS: [(&str, Pattern); 5] = [("solid", Pattern::Solid), ("double", Pattern::Double), ("dotted", Pattern::Dotted), ("dashed", Pattern::Dashed), ("wavy", Pattern::Wavy)];

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Thickness { #[default] Auto, FromFont, Length(Length) }

/// The lines that an element asks for. They go through what is in it, but
/// nothing inherits them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextDecoration {
    pub(crate) lines: u8,
    pub(crate) pattern: Pattern,
    pub(crate) color: ParsedColor,
    pub(crate) thickness: Thickness,
}

impl TextDecoration { const NONE: Self = Self { lines: 0, pattern: Pattern::Solid, color: ParsedColor::CurrentColor, thickness: Thickness::Auto }; }

/// Where an underline has its place, before the offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Near { #[default] Auto, FromFont, Under }
const NEAR: [(&str, Near); 3] = [("auto", Near::Auto), ("from-font", Near::FromFont), ("under", Near::Under)];

/// The side of vertical text that the underline has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side { Left, Right }

/// Whether lines leave letters free that they would cross.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SkipInk { #[default] Auto, None, All }
const SKIP: [(&str, SkipInk); 3] = [("auto", SkipInk::Auto), ("none", SkipInk::None), ("all", SkipInk::All)];

/// What elements inherit about such lines. An element uses the place for its
/// own lines, and letters decide themselves whether lines leave them free.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Underlining {
    pub(crate) near: Near,
    pub(crate) side: Option<Side>,
    pub(crate) offset: Option<Length>,
    pub(crate) ink: SkipInk,
}

fn value<T: Copy>(list: &[(&str, T)], word: &str) -> Option<T> { list.iter().find(|entry| entry.0 == word).map(|entry| entry.1) }
fn name<T: PartialEq>(list: &[(&'static str, T)], own: T) -> &'static str { list.iter().find(|entry| entry.1 == own).map_or("", |entry| entry.0) }

/// The properties of the lines themselves, with their shorthand.
fn of_lines(name: &str) -> bool { matches!(name, "text-decoration" | LINE | STYLE | COLOR | THICKNESS) }
pub(crate) fn property(name: &str) -> bool { of_lines(name) || matches!(name, POSITION | OFFSET | INK) }

/// The lines that a list of words names, in any order, each once. Some words
/// stand alone.
fn lines(words: &[&str]) -> Option<u8> {
    if words == ["none"] { return Some(0); }
    let mut lines = 0;
    for word in words {
        let line = value(&LINES, word)?;
        if lines & line != 0 || lines != 0 && (lines | line) & (SPELLING | GRAMMAR) != 0 { return None; }
        lines |= line;
    }
    (lines != 0).then_some(lines)
}

fn thickness(word: &str) -> Option<Thickness> {
    match word {
        "auto" => Some(Thickness::Auto),
        "from-font" => Some(Thickness::FromFont),
        _ => box_spacing::length(word, true).map(Thickness::Length),
    }
}

/// A valid value of the shorthand or of one of its parts, in lower case. What
/// it leaves out has its first value.
/// https://www.w3.org/TR/css-text-decor-4/#text-decoration-property
pub(super) fn read(name: &str, text: &str) -> Option<TextDecoration> {
    let mut read = TextDecoration::NONE;
    match name {
        LINE => read.lines = lines(&text.split_ascii_whitespace().collect::<Vec<_>>())?,
        STYLE => read.pattern = value(&PATTERNS, text.trim())?,
        COLOR => read.color = parse_solid_color(text.trim())?,
        THICKNESS => read.thickness = thickness(text.trim())?,
        _ => {
            let items = shorthand_names::items(text)?;
            let (mut words, mut pattern, mut color, mut thick, mut closed) = (Vec::new(), None, None, None, false);
            for item in items {
                if item == "none" || value(&LINES, item).is_some() {
                    // The words of one part stand together.
                    if closed { return None; }
                    words.push(item);
                    continue;
                }
                closed = !words.is_empty();
                let twice = if let Some(own) = value(&PATTERNS, item) { pattern.replace(own).is_some() }
                    else if let Some(own) = parse_solid_color(item) { color.replace(own).is_some() }
                    else { thick.replace(thickness(item)?).is_some() };
                if twice { return None; }
            }
            if !words.is_empty() { read.lines = lines(&words)?; }
            (read.pattern, read.color, read.thickness) = (pattern.unwrap_or_default(), color.unwrap_or(ParsedColor::CurrentColor), thick.unwrap_or_default());
        }
    }
    Some(read)
}

fn position(text: &str) -> Option<(Near, Option<Side>)> {
    let (mut near, mut side) = (None, None);
    for word in text.split_ascii_whitespace() {
        let twice = match word {
            "left" => side.replace(Side::Left).is_some(),
            "right" => side.replace(Side::Right).is_some(),
            _ => near.replace(value(&NEAR, word)?).is_some(),
        };
        // `auto` stands alone.
        if twice || near == Some(Near::Auto) && side.is_some() { return None; }
    }
    (near.is_some() || side.is_some()).then_some((near.unwrap_or_default(), side))
}

impl Underlining {
    fn set(&mut self, name: &str, text: &str) -> bool {
        let text = text.trim();
        match name {
            POSITION => position(text).map(|(near, side)| (self.near, self.side) = (near, side)).is_some(),
            OFFSET if text == "auto" => { self.offset = None; true }
            OFFSET => box_spacing::length(text, true).map(|length| self.offset = Some(length)).is_some(),
            INK => value(&SKIP, text).map(|ink| self.ink = ink).is_some(),
            _ => false,
        }
    }

    pub(super) fn take(&mut self, name: &str, other: &Self) {
        match name {
            POSITION => (self.near, self.side) = (other.near, other.side),
            OFFSET => self.offset = other.offset.clone(),
            INK => self.ink = other.ink,
            _ => {}
        }
    }
}

pub(super) fn valid(name: &str, text: &str) -> bool {
    if of_lines(name) { read(name, text).is_some() } else { Underlining::default().set(name, text) }
}

/// Copy the part of a longhand, or all parts for the shorthand.
pub(super) fn take(to: &mut Option<Arc<TextDecoration>>, from: Option<&TextDecoration>, name: &str) {
    let from = from.unwrap_or(&TextDecoration::NONE);
    let mut own = to.as_deref().cloned().unwrap_or(TextDecoration::NONE);
    match name {
        LINE => own.lines = from.lines,
        STYLE => own.pattern = from.pattern,
        COLOR => own.color = from.color.clone(),
        THICKNESS => own.thickness = from.thickness.clone(),
        _ => own = from.clone(),
    }
    *to = (own != TextDecoration::NONE).then(|| Arc::new(own));
}

/// Set a literal value.
pub(super) fn literal(style: &mut Style, name: &str, text: &str) -> bool {
    if !of_lines(name) { return style.underlining.set(name, text); }
    let read = read(name, text);
    if let Some(read) = &read { take(&mut style.decoration, Some(read), name); }
    read.is_some()
}

/// Give a property its first value, or that of the parent. Only what elements
/// inherit follows the parent without a word for it.
pub(super) fn reset(style: &mut Style, parent: Option<&Style>, name: &str, inherit: bool) {
    if of_lines(name) { return take(&mut style.decoration, parent.filter(|_| inherit).and_then(|parent| parent.decoration.as_deref()), name); }
    style.underlining.take(name, parent.map_or(&Underlining::default(), |parent| &parent.underlining));
}

/// The lines that elements have by themselves.
/// https://html.spec.whatwg.org/multipage/rendering.html#phrasing-content-3
pub(super) fn defaults(style: &mut Style, tag: &str, link: bool, title: bool) {
    let (lines, pattern) = match tag {
        "u" | "ins" => (UNDER, Pattern::Solid),
        "a" if link => (UNDER, Pattern::Solid),
        "s" | "strike" | "del" => (THROUGH, Pattern::Solid),
        "abbr" | "acronym" if title => (UNDER, Pattern::Dotted),
        _ => return,
    };
    style.decoration = Some(Arc::new(TextDecoration { lines, pattern, ..TextDecoration::NONE }));
}

/// The side that an attribute for the language gives to the underline of
/// vertical text.
/// https://www.w3.org/TR/css-text-decor-4/#default-stylesheet
pub(super) fn language(style: &mut Style, language: &str) {
    style.underlining.side = match language.split('-').next().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "ja" | "mn" | "ko" => Some(Side::Right),
        "zh" => Some(Side::Left),
        _ => return,
    };
    style.underlining.near = Near::Auto;
}

/// Lengths of a font and of the window become pixels. Percentages follow the
/// size of the text that uses them.
pub(super) fn computed<'a>(style: &mut Style, units: impl Into<glyph_units::Units<'a>> + Copy) {
    let open = |length: &Length| !matches!(length, Length::Px(_) | Length::Percent(_));
    let pixels = |length: &Length, style: &Style| custom_properties::inherited_layout_length(sizing_math::resolve_viewport(length.clone(), units), style);
    if let Some(Thickness::Length(length)) = style.decoration.as_deref().map(|own| &own.thickness).filter(|thick| matches!(thick, Thickness::Length(own) if open(own))) {
        let length = pixels(length, style);
        if let Some(own) = &mut style.decoration { Arc::make_mut(own).thickness = Thickness::Length(length); }
    }
    if let Some(length) = style.underlining.offset.as_ref().filter(|length| open(length)) { style.underlining.offset = Some(pixels(length, style)); }
}

pub(super) fn color_text(argb: u32) -> String {
    let [alpha, red, green, blue] = argb.to_be_bytes();
    if alpha == 255 { return format!("rgb({red}, {green}, {blue})"); }
    let short = (f32::from(alpha) / 2.55).round() / 100.;
    let alpha = if (short * 255.).round() as u8 == alpha { short } else { (f32::from(alpha) / 0.255).round() / 1000. };
    format!("rgba({red}, {green}, {blue}, {alpha})")
}

/// The value that scripts read. Nothing, if a length is not known.
pub(super) fn text(property: &str, (own, under): (Option<&TextDecoration>, &Underlining), current: u32) -> Option<String> {
    let own = own.unwrap_or(&TextDecoration::NONE);
    let lines = || {
        let words: Vec<&str> = LINES.iter().filter(|(_, line)| own.lines & line != 0).map(|(word, _)| *word).collect();
        if words.is_empty() { "none".into() } else { words.join(" ") }
    };
    let thick = || Some(match &own.thickness { Thickness::Auto => "auto".into(), Thickness::FromFont => "from-font".into(), Thickness::Length(length) => vertical_align::length_text(length)? });
    let color = || color_text(own.color.resolve(current | 0xff00_0000));
    Some(match property {
        LINE => lines(),
        STYLE => name(&PATTERNS, own.pattern).into(),
        COLOR => color(),
        THICKNESS => thick()?,
        POSITION => {
            let side = under.side.map(|side| match side { Side::Left => "left", Side::Right => "right" });
            match (under.near, side) { (Near::Auto, Some(side)) => side.into(), (near, None) => name(&NEAR, near).into(), (near, Some(side)) => format!("{} {side}", name(&NEAR, near)) }
        }
        OFFSET => match &under.offset { None => "auto".into(), Some(length) => vertical_align::length_text(length)? },
        INK => name(&SKIP, under.ink).into(),
        // The shorthand leaves out what is at its first value.
        _ => {
            let mut parts = Vec::new();
            if own.lines != 0 { parts.push(lines()); }
            if own.thickness != Thickness::Auto { parts.push(thick()?); }
            if own.pattern != Pattern::Solid { parts.push(name(&PATTERNS, own.pattern).into()); }
            if own.color != ParsedColor::CurrentColor { parts.push(color()); }
            if parts.is_empty() { "none".into() } else { parts.join(" ") }
        }
    })
}

#[cfg(test)]
#[path = "css_text_decoration_tests.rs"]
mod tests;
