//! How lines are aligned and what a justified line stretches.
//! https://www.w3.org/TR/css-text-4/#justification
use super::*;

pub(super) const PARTS: &[&str] = &["text-align-all", "text-align-last"];

/// `text-align-last`. The start and the end follow the direction of the line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LastAlign { #[default] Auto, Start, End, Left, Right, Center, Justify }

/// `text-justify`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TextJustify { #[default] Auto, None, InterWord, InterCharacter, Ruby }

const LAST: [(&str, LastAlign); 7] = [("auto", LastAlign::Auto), ("start", LastAlign::Start), ("end", LastAlign::End),
    ("left", LastAlign::Left), ("right", LastAlign::Right), ("center", LastAlign::Center), ("justify", LastAlign::Justify)];
// The last one is an old name of the one before it.
const JUSTIFY: [(&str, TextJustify); 6] = [("auto", TextJustify::Auto), ("none", TextJustify::None), ("inter-word", TextJustify::InterWord),
    ("inter-character", TextJustify::InterCharacter), ("distribute", TextJustify::InterCharacter), ("ruby", TextJustify::Ruby)];

fn named<T: Copy>(list: &[(&str, T)], word: &str) -> Option<T> { list.iter().find(|entry| entry.0 == word).map(|entry| entry.1) }

/// How a line is aligned: a `soft` one goes on, and others can have their own
/// way. `end` stands for a side that follows the direction of the line.
pub(crate) fn line_side(align: Align, end: Option<bool>, last: LastAlign, soft: bool, rtl: bool) -> Align {
    let side = |end: bool| if end == rtl { Align::Left } else { Align::Right };
    let all = end.map_or(align, side);
    match last {
        _ if soft => all,
        LastAlign::Auto => if all == Align::Justify { side(false) } else { all },
        LastAlign::Start => side(false),
        LastAlign::End => side(true),
        LastAlign::Left => Align::Left,
        LastAlign::Right => Align::Right,
        LastAlign::Center => Align::Center,
        LastAlign::Justify => Align::Justify,
    }
}

/// The same for a line that cannot be stretched.
pub(crate) fn stiff_side(align: Align, end: Option<bool>, last: LastAlign, rtl: bool) -> Align {
    match line_side(align, end, last, false, rtl) { Align::Justify => Align::Center, align => align }
}

type All = (Align, Option<bool>);
const START: All = (Align::Left, Some(false));

fn all(word: &str) -> Option<All> {
    Some(match word {
        "start" => START, "end" => (Align::Right, Some(true)), "left" => (Align::Left, None), "right" => (Align::Right, None),
        "center" => (Align::Center, None), "justify" => (Align::Justify, None),
        _ => return None,
    })
}

pub(crate) fn property(name: &str) -> bool { matches!(name, "text-align" | "text-align-all" | "text-align-last" | "text-justify") }

/// Whether a value in small letters is one of this property.
pub(super) fn valid(name: &str, value: &str) -> bool {
    match name {
        "text-justify" => named(&JUSTIFY, value).is_some(),
        "text-align-last" => value == "match-parent" || named(&LAST, value).is_some(),
        _ => value == "match-parent" || all(value).is_some() || name == "text-align" && value == "justify-all",
    }
}

/// The value of the parent, whose own direction says where its lines start.
fn of_parent(parent: Option<&Style>) -> (All, LastAlign) {
    let Some(parent) = parent else { return (START, LastAlign::Start) };
    let side = |end: bool| end != parent.spacing_rtl;
    (match parent.align_end {
        Some(end) => (if side(end) { Align::Right } else { Align::Left }, None),
        None => (parent.align, None),
    }, match parent.align_last {
        LastAlign::Start | LastAlign::End => if side(parent.align_last == LastAlign::End) { LastAlign::Right } else { LastAlign::Left },
        last => last,
    })
}

pub(super) fn reset(style: &mut Style, parent: Option<&Style>, name: &str) {
    if name == "text-justify" { style.text_justify = parent.map_or(TextJustify::Auto, |parent| parent.text_justify); return; }
    if name != "text-align-last" {
        (style.align, style.align_end) = parent.map_or(START, |parent| (parent.align, parent.align_end));
        style.legacy_align = parent.and_then(|parent| parent.legacy_align);
    }
    if name != "text-align-all" { style.align_last = parent.map_or(LastAlign::Auto, |parent| parent.align_last); }
}

pub(super) fn literal(style: &mut Style, parent: Option<&Style>, name: &str, value: &str) -> bool {
    if !valid(name, value) { return false; }
    if name == "text-justify" { style.text_justify = named(&JUSTIFY, value).unwrap_or_default(); return true; }
    let (inherited, last) = of_parent(parent);
    if name != "text-align-last" {
        let value = if value == "justify-all" { "justify" } else { value };
        (style.align, style.align_end) = all(value).unwrap_or(inherited);
        style.legacy_align = None;
    }
    if name != "text-align-all" {
        style.align_last = match value {
            "match-parent" => last,
            "justify-all" => LastAlign::Justify,
            _ if name == "text-align" => LastAlign::Auto,
            _ => named(&LAST, value).unwrap_or_default(),
        };
    }
    true
}

/// The computed value. The shorthand has none for two parts that no value of
/// it gives.
pub(super) fn text(name: &str, (align, end): All, last: LastAlign, justify: TextJustify) -> &'static str {
    let whole = match (end, align) {
        (Some(false), _) => "start",
        (Some(true), _) => "end",
        (None, Align::Left) => "left",
        (None, Align::Center) => "center",
        (None, Align::Right) => "right",
        (None, Align::Justify) => "justify",
    };
    match name {
        "text-justify" => JUSTIFY.iter().find(|entry| entry.1 == justify).map_or("auto", |entry| entry.0),
        "text-align-last" => LAST.iter().find(|entry| entry.1 == last).map_or("auto", |entry| entry.0),
        "text-align-all" => whole,
        _ => match last { LastAlign::Auto => whole, LastAlign::Justify if whole == "justify" => "justify-all", _ => "" },
    }
}
