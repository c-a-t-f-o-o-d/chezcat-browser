//! Marks over, under or beside the characters of emphasized text.
//! https://www.w3.org/TR/css-text-decor-4/#emphasis-marks
use super::*;
use std::sync::Arc;

pub(super) const WHOLE: &str = "text-emphasis";
const STYLE: &str = "text-emphasis-style";
const COLOR: &str = "text-emphasis-color";
const POSITION: &str = "text-emphasis-position";
pub(crate) const PARTS: &[&str] = &[STYLE, COLOR];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Figure { Dot, Circle, DoubleCircle, Triangle, Sesame }
impl Figure {
    /// What stands for a value without a figure.
    fn usual(down: bool) -> Self { if down { Self::Sesame } else { Self::Circle } }
}
/// The name of each, and its characters, filled and open.
const FIGURES: [(&str, Figure, [&str; 2]); 5] = [
    ("dot", Figure::Dot, ["\u{2022}", "\u{25e6}"]),
    ("circle", Figure::Circle, ["\u{25cf}", "\u{25cb}"]),
    ("double-circle", Figure::DoubleCircle, ["\u{25c9}", "\u{25ce}"]),
    ("triangle", Figure::Triangle, ["\u{25b2}", "\u{25b3}"]),
    ("sesame", Figure::Sesame, ["\u{fe45}", "\u{fe46}"]),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Mark {
    #[default]
    None,
    /// Without a figure, the direction of the lines chooses one.
    Figure { open: bool, figure: Option<Figure> },
    Text(Arc<str>),
}

/// What text inherits about its marks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextEmphasis {
    pub(crate) mark: Mark,
    pub(crate) color: ParsedColor,
    /// Below horizontal lines, and on the left side of vertical ones.
    pub(crate) under: bool,
    pub(crate) left: bool,
}

impl TextEmphasis {
    const NONE: Self = Self { mark: Mark::None, color: ParsedColor::CurrentColor, under: false, left: false };

    /// What stands at each character, if anything does.
    pub(crate) fn text(&self, down: bool) -> Option<&str> {
        match &self.mark {
            Mark::None => None,
            Mark::Figure { open, figure } => {
                let figure = figure.unwrap_or(Figure::usual(down));
                FIGURES.iter().find(|entry| entry.1 == figure).map(|entry| entry.2[usize::from(*open)])
            }
            Mark::Text(text) => Some(text).filter(|text| !text.is_empty()).map(|text| &**text),
        }
    }
}

pub(crate) fn property(name: &str) -> bool { matches!(name, WHOLE | STYLE | COLOR | POSITION) }

/// The items of a value. A string and a function stay whole.
pub(super) fn items(text: &str) -> Option<Vec<&str>> {
    let (mut items, mut at) = (Vec::new(), 0);
    while at < text.len() {
        let rest = &text[at..];
        let space = rest.len() - rest.trim_start_matches(|character: char| character.is_ascii_whitespace()).len();
        if space > 0 { at += space; continue; }
        let end = if rest.starts_with(['"', '\'']) { syntax::string_at(text, at)?.1 } else {
            let mut depth = 0usize;
            let end = rest.char_indices().find(|&(_, character)| {
                match character { '(' => depth += 1, ')' => depth = depth.saturating_sub(1), _ => {} }
                depth == 0 && (character.is_ascii_whitespace() || matches!(character, '"' | '\''))
            });
            end.map_or(text.len(), |(end, _)| at + end)
        };
        items.push(&text[at..end]);
        at = end;
    }
    Some(items)
}

/// The mark that the items for it ask for.
fn mark(items: &[&str]) -> Option<Mark> {
    if let [item] = items {
        if item.eq_ignore_ascii_case("none") { return Some(Mark::None); }
        if item.starts_with(['"', '\'']) { return syntax::string_at(item, 0).map(|(text, _)| Mark::Text(text.into())); }
    }
    let (mut open, mut figure) = (None, None);
    for item in items {
        let word = item.to_ascii_lowercase();
        let twice = match word.as_str() {
            "filled" => open.replace(false).is_some(),
            "open" => open.replace(true).is_some(),
            _ => figure.replace(FIGURES.iter().find(|entry| entry.0 == word)?.1).is_some(),
        };
        if twice { return None; }
    }
    (open.is_some() || figure.is_some()).then_some(Mark::Figure { open: open.unwrap_or(false), figure })
}

fn position(items: &[&str]) -> Option<(bool, bool)> {
    let (mut under, mut left) = (None, None);
    for item in items {
        let twice = match item.to_ascii_lowercase().as_str() {
            "over" => under.replace(false).is_some(),
            "under" => under.replace(true).is_some(),
            "right" => left.replace(false).is_some(),
            "left" => left.replace(true).is_some(),
            _ => return None,
        };
        if twice { return None; }
    }
    Some((under?, left.unwrap_or(false)))
}

/// A valid value of a property as it is written. What the shorthand leaves out
/// has its first value.
fn read(name: &str, text: &str) -> Option<TextEmphasis> {
    let items = items(text)?;
    if items.is_empty() { return None; }
    let mut read = TextEmphasis::NONE;
    match name {
        STYLE => read.mark = mark(&items)?,
        COLOR => read.color = parse_solid_color(text.trim())?,
        POSITION => (read.under, read.left) = position(&items)?,
        // The words of the mark stand together, before or behind the color.
        _ => if let Some(own) = mark(&items) { read.mark = own; }
            else if let Some(color) = parse_solid_color(items[0]) {
                read.color = color;
                if items.len() > 1 { read.mark = mark(&items[1..])?; }
            } else {
                let (last, words) = items.split_last()?;
                (read.mark, read.color) = (mark(words)?, parse_solid_color(last)?);
            },
    }
    Some(read)
}

pub(super) fn valid(name: &str, text: &str) -> bool { read(name, text).is_some() }

/// Copy the part of a longhand, or both parts for the shorthand.
pub(super) fn take(to: &mut Option<Arc<TextEmphasis>>, from: Option<&TextEmphasis>, name: &str) {
    let from = from.unwrap_or(&TextEmphasis::NONE);
    let mut own = to.as_deref().cloned().unwrap_or(TextEmphasis::NONE);
    if matches!(name, WHOLE | STYLE) { own.mark = from.mark.clone(); }
    if matches!(name, WHOLE | COLOR) { own.color = from.color.clone(); }
    if name == POSITION { (own.under, own.left) = (from.under, from.left); }
    if to.as_deref() != Some(&own) { *to = (own != TextEmphasis::NONE).then(|| Arc::new(own)); }
}

/// Set a value as it is written. The content of a string keeps its letters.
pub(super) fn literal(style: &mut Style, parent: Option<&Style>, name: &str, text: &str) -> bool {
    let text = text.trim();
    let word = |word: &str| text.eq_ignore_ascii_case(word);
    if word("initial") { take(&mut style.emphasis, None, name); return true; }
    if word("inherit") || word("unset") { take(&mut style.emphasis, parent.and_then(|parent| parent.emphasis.as_deref()), name); return true; }
    let read = read(name, text);
    if let Some(read) = &read { take(&mut style.emphasis, Some(read), name); }
    read.is_some()
}

/// Annotations have no marks of their own.
/// https://www.w3.org/TR/css-ruby-1/#default-ua-ruby
pub(super) fn defaults(style: &mut Style, tag: &str) {
    if matches!(tag, "rt" | "rtc") { take(&mut style.emphasis, None, WHOLE); }
}

/// The side that an attribute for the language gives to marks.
/// https://www.w3.org/TR/css-text-decor-4/#default-stylesheet
pub(super) fn language(style: &mut Style, language: &str) {
    let under = match language.split('-').next().unwrap_or("").trim().to_ascii_lowercase().as_str() { "zh" => true, "ja" | "ko" => false, _ => return };
    take(&mut style.emphasis, Some(&TextEmphasis { under, ..TextEmphasis::NONE }), POSITION);
}

/// A value without a figure gets the one for the direction of the lines.
pub(super) fn computed(style: &mut Style) {
    if !matches!(style.emphasis.as_deref(), Some(TextEmphasis { mark: Mark::Figure { figure: None, .. }, .. })) { return; }
    let chosen = Figure::usual(style.writing.mode.typographic());
    if let Some(Mark::Figure { figure, .. }) = style.emphasis.as_mut().map(|own| &mut Arc::make_mut(own).mark) { *figure = Some(chosen); }
}

/// A string as style sheets have it.
/// https://www.w3.org/TR/cssom-1/#serialize-a-string
pub(super) fn written(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' | '\\' => out.extend(['\\', character]),
            '\u{1}'..='\u{1f}' | '\u{7f}' => out.push_str(&format!("\\{:x} ", u32::from(character))),
            _ => out.push(character),
        }
    }
    out.push('"');
    out
}

/// The value that scripts read.
pub(super) fn text(property: &str, own: Option<&TextEmphasis>, current: u32) -> String {
    let own = own.unwrap_or(&TextEmphasis::NONE);
    let mark = || match &own.mark {
        Mark::None => "none".into(),
        Mark::Figure { open, figure } => {
            let name = FIGURES.iter().find(|entry| Some(entry.1) == *figure).map_or("", |entry| entry.0);
            if *open { format!("open {name}") } else { name.into() }
        }
        Mark::Text(text) => written(text),
    };
    let color = || text_decoration::color_text(own.color.resolve(current | 0xff00_0000));
    match property {
        STYLE => mark(),
        COLOR => color(),
        POSITION => format!("{}{}", if own.under { "under" } else { "over" }, if own.left { " left" } else { "" }),
        _ if own.color == ParsedColor::CurrentColor => mark(),
        // Without a mark, the color alone says all.
        _ if own.mark == Mark::None => color(),
        _ => format!("{} {}", mark(), color()),
    }
}

#[cfg(test)]
#[path = "css_text_emphasis_tests.rs"]
mod tests;
