//! Between which characters of a text `letter-spacing` has a place.
//! https://www.w3.org/TR/css-text-3/#letter-spacing-property
use crate::text::unseen;
use crate::text_graphemes::{self, Boundaries};

/// What stands beside the room between two characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    /// A letter of a script whose letters join. A gap would break the line
    /// that they are written with, so that none is between any two of them.
    /// https://www.w3.org/TR/css-text-3/#cursive-tracking
    Joining,
    Other,
}

impl Side {
    pub(crate) fn of(character: char) -> Option<Self> {
        if character.is_control() { return None; }
        let joining = character >= '\u{600}' && character.is_alphabetic()
            && (crate::text_joining::is_letter(character) || crate::font_shaping::script(character).is_some_and(|script| crate::text_joining::script_joins(&script)));
        Some(if joining { Self::Joining } else { Self::Other })
    }

    /// Whether room can be between this one and the next.
    pub(crate) fn apart(self, next: Self) -> bool { [self, next] != [Self::Joining; 2] }
}

/// The room that an element asks for at the first or last character of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Edge { pub(crate) side: Side, pub(crate) room: i32 }

impl Edge {
    /// The edge of a space.
    pub(crate) fn space(room: i32) -> Self { Self { side: Side::Other, room } }

    /// Each of two characters gives one half.
    pub(crate) fn between(before: Option<Self>, after: Option<Self>) -> i32 {
        match (before, after) {
            (Some(before), Some(after)) if before.side.apart(after.side) => ((f64::from(before.room) + f64::from(after.room)) / 2.0).round() as i32,
            _ => 0,
        }
    }
}

/// Reads a text from its start.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Letters {
    whole: Boundaries,
    last: Option<Side>,
    /// Whether the sign before puts the next consonant below or into its own,
    /// in scripts whose stacks are several characters for the usual rules.
    links: bool,
    /// Whether it does so with a joiner behind it.
    sign: bool,
}

impl Letters {
    /// Whether room goes before this character. Characters that nobody sees
    /// have none, and letters on both sides of them are next to each other.
    pub(crate) fn room(&mut self, character: char) -> bool {
        let starts = self.whole.starts(character);
        let linked = self.links;
        self.links = match character {
            '\u{200d}' => linked || self.sign,
            _ if unseen(character) => linked,
            _ => crate::text_clusters::stacks(character),
        };
        if !unseen(character) { self.sign = crate::text_indic::links(character); }
        if unseen(character) || self.last.is_some() && (linked || !starts) { return false; }
        let next = Side::of(character);
        let room = matches!((self.last, next), (Some(last), Some(next)) if last.apart(next));
        self.last = next;
        room
    }
}

/// What a text begins with. A mark is a part of the letter before the text.
pub(crate) fn first(mut text: impl Iterator<Item = char>) -> Option<Side> {
    text.find(|&character| !unseen(character)).filter(|&character| !text_graphemes::goes_with(character)).and_then(Side::of)
}

/// What a text ends with. A mark is a part of the letter before it.
pub(crate) fn last(text: impl DoubleEndedIterator<Item = char>) -> Option<Side> {
    let mut mark = None;
    for character in text.rev().take(64).filter(|&character| !unseen(character)) {
        if !text_graphemes::goes_with(character) { return Side::of(character); }
        mark = Some(Side::Other);
    }
    mark
}

#[cfg(test)]
#[path = "text_letter_spacing_tests.rs"]
mod tests;
