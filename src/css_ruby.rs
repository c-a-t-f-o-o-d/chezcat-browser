//! Annotations of text: the roles of their boxes, and the properties for them.
//! https://www.w3.org/TR/css-ruby-1/
use super::*;

/// The part that an element has in an annotated text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role { Container, Base, Text, BaseContainer, TextContainer }

/// The values of `display` for them. The box is an inline one, and the name
/// stands beside it.
const ROLES: [(&str, Role); 5] = [("ruby", Role::Container), ("ruby-base", Role::Base), ("ruby-text", Role::Text),
    ("ruby-base-container", Role::BaseContainer), ("ruby-text-container", Role::TextContainer)];
/// A block that holds such a text.
pub(super) const BLOCK: &str = "block ruby";

/// The name that stands for a value of `display`.
pub(super) fn named(value: &str) -> Option<&'static str> { ROLES.iter().map(|role| role.0).find(|&name| name == value) }

/// The side of the base on which an annotation stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Position {
    /// The first level over the base, and others on the other side of the one
    /// before. The second part is set if a side was named too.
    #[default]
    Alternate,
    AlternateOver,
    AlternateUnder,
    Over,
    Under,
    /// Behind each base, in a line from top to bottom.
    Between,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Spread { Start, Center, Between, #[default] Around }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Merge { #[default] Separate, Merge, Auto }

/// The values of the four properties.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ruby {
    pub(crate) position: Position,
    pub(crate) spread: Spread,
    pub(crate) merge: Merge,
    /// An annotation does not reach over the text beside its base.
    pub(crate) inside: bool,
}

const SPREAD: [(&str, Spread); 4] = [("start", Spread::Start), ("center", Spread::Center), ("space-between", Spread::Between), ("space-around", Spread::Around)];
const MERGE: [(&str, Merge); 3] = [("separate", Merge::Separate), ("merge", Merge::Merge), ("auto", Merge::Auto)];
const OVERHANG: [(&str, bool); 2] = [("auto", false), ("none", true)];
const POSITION: [(&str, Position); 6] = [("alternate", Position::Alternate), ("alternate over", Position::AlternateOver), ("alternate under", Position::AlternateUnder),
    ("over", Position::Over), ("under", Position::Under), ("inter-character", Position::Between)];

fn value<T: Copy>(list: &[(&str, T)], word: &str) -> Option<T> { list.iter().find(|entry| entry.0 == word).map(|entry| entry.1) }

fn name<T: PartialEq>(list: &[(&'static str, T)], own: T) -> &'static str { list.iter().find(|entry| entry.1 == own).map_or("", |entry| entry.0) }

pub(crate) fn property(name: &str) -> bool { matches!(name, "ruby-position" | "ruby-align" | "ruby-merge" | "ruby-overhang") }

fn position(text: &str) -> Option<Position> {
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    match words[..] {
        [side, "alternate"] if side != "alternate" && side != "inter-character" => value(&POSITION, &format!("alternate {side}")),
        _ => value(&POSITION, &words.join(" ")),
    }
}

impl Ruby {
    /// Read a value in small letters for one of the properties.
    pub(super) fn set(&mut self, name: &str, text: &str) -> bool {
        fn put<T>(own: &mut T, read: Option<T>) -> bool { let known = read.is_some(); if let Some(read) = read { *own = read; } known }
        match name {
            "ruby-position" => put(&mut self.position, position(text)),
            "ruby-align" => put(&mut self.spread, value(&SPREAD, text.trim())),
            "ruby-merge" => put(&mut self.merge, value(&MERGE, text.trim())),
            "ruby-overhang" => put(&mut self.inside, value(&OVERHANG, text.trim())),
            _ => false,
        }
    }

    pub(super) fn take(&mut self, name: &str, other: &Self) {
        match name {
            "ruby-position" => self.position = other.position,
            "ruby-align" => self.spread = other.spread,
            "ruby-merge" => self.merge = other.merge,
            "ruby-overhang" => self.inside = other.inside,
            _ => {}
        }
    }

    pub(super) fn text(&self, property: &str) -> &'static str {
        match property {
            "ruby-position" => name(&POSITION, self.position),
            "ruby-align" => name(&SPREAD, self.spread),
            "ruby-merge" => name(&MERGE, self.merge),
            _ => name(&OVERHANG, self.inside),
        }
    }
}

/// The styles that the elements have by themselves. `inside` says whether an
/// annotation stands in an element for several ones.
/// https://www.w3.org/TR/css-ruby-1/#default-ua-ruby
pub(super) fn defaults(style: &mut Style, tag: &str, inside: bool) {
    let role = match tag {
        "rp" => { style.display = Display::None; return; }
        "ruby" => "ruby",
        "rb" => "ruby-base",
        "rt" => "ruby-text",
        "rbc" => "ruby-base-container",
        "rtc" => "ruby-text-container",
        _ => return,
    };
    (style.display, style.display_alias) = (Display::Inline, Some(role));
    if matches!(tag, "rb" | "rt" | "rtc") { style.white_space = WhiteSpace::NoWrap; }
    if matches!(tag, "rt" | "rtc") {
        style.text_justify = TextJustify::Ruby;
        style.line_height = LineHeight::Factor(1.0);
        font_settings::apply(&mut style.font_settings, None, "font-variant-east-asian", "ruby");
        if !inside { style.font_size *= 0.5; }
    }
}

impl Style {
    /// The part that the element has in an annotated text.
    pub(crate) fn ruby_role(&self) -> Option<Role> {
        let name = self.display_alias.filter(|_| self.display == Display::Inline)?;
        value(&ROLES, name)
    }

    /// Whether the element is a block around an annotated text.
    pub(crate) fn ruby_block(&self) -> bool { self.display == Display::Block && self.display_alias == Some(BLOCK) }
}

#[cfg(test)]
#[path = "css_ruby_tests.rs"]
mod tests;
