//! How a form control places the lines of its text: alignment, justification,
//! indentation, and signs that hang over the edges.
//! https://html.spec.whatwg.org/multipage/rendering.html#form-controls
use super::*;
use crate::css::{line_side, stiff_side, Align, HangingPunctuation, HangingStops, LastAlign, TextJustify};
use crate::layout::{closing_sign, half_rooms, joint, opening_sign, stop_sign, Group};
use crate::text_letter_spacing::{Letters, Side};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ControlLines {
    /// The room for a line of a control that has only one.
    pub(crate) room: i32,
    pub(crate) align: Align,
    /// Whether it is the start or the end of a line, whatever its direction.
    pub(crate) end: Option<bool>,
    pub(crate) last: LastAlign,
    pub(crate) justify: TextJustify,
    pub(crate) korean: bool,
    /// Half of the size of a letter.
    pub(crate) half: i32,
    pub(crate) indent: i32,
    pub(crate) indent_hanging: bool,
    pub(crate) indent_each: bool,
    pub(crate) hanging: HangingPunctuation,
}

/// Where a line stands in its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stand {
    /// It is the first line of all.
    pub(crate) first: bool,
    /// It begins a paragraph, or ends one.
    pub(crate) begins: bool,
    pub(crate) ends: bool,
    /// It is the last line of all.
    pub(crate) closes: bool,
}

impl Stand { pub(crate) const ALONE: Self = Self { first: true, begins: true, ends: true, closes: true }; }

/// Where a line begins, counted from the edge of its direction.
#[derive(Clone, Copy, Debug)]
pub(super) struct Start {
    pub(super) place: i32,
    pub(super) fits: bool,
    /// The edges of the room, from the left side of the line.
    pub(super) edges: [i32; 2],
}

fn blank(character: char) -> bool { character == ' ' }

impl ControlLines {
    fn indent(&self, stand: Stand) -> i32 {
        let first = stand.first || self.indent_each && stand.begins;
        if first != self.indent_hanging { self.indent } else { 0 }
    }

    /// The signs at the start and the end of a line that hang, if the end does
    /// so even where it fits.
    fn signs(&self, text: &[char], stand: Stand) -> [Option<bool>; 2] {
        let solid = text.iter().rposition(|&character| !blank(character)).map_or(0, |last| last + 1);
        let first = text.first().is_some_and(|&sign| stand.first && self.hanging.first && opening_sign(sign));
        // White space that stays at the end is the last thing on its line.
        let end = text[..solid].last().filter(|_| solid > usize::from(first)).and_then(|&sign| {
            let kept = stand.ends && solid < text.len();
            if stand.closes && self.hanging.last && closing_sign(sign) { return Some(!kept); }
            (stop_sign(sign) && self.hanging.stops != HangingStops::None).then_some(self.hanging.stops == HangingStops::Force && !kept)
        });
        [first.then_some(true), end]
    }

    /// How much more a line can hold than its room, which can be less. `width`
    /// tells how wide characters are.
    pub(crate) fn spare(&self, text: &[char], stand: Stand, width: impl Fn(Range<usize>) -> i32) -> i32 {
        let solid = text.iter().rposition(|&character| !blank(character)).map_or(0, |last| last + 1);
        let [first, end] = self.signs(text, stand);
        first.map_or(0, |_| width(0..1)) + end.map_or(0, |_| width(solid - 1..solid)) - self.indent(stand)
    }
}

impl TextLine {
    /// Place the line of a control in this room.
    pub(crate) fn placed(mut self, lines: &ControlLines, text: &[char], stand: Stand, room: i32) -> Self {
        let text = &text[..text.len().min(self.length)];
        let solid = text.iter().rposition(|&character| !blank(character)).map_or(0, |last| last + 1);
        let wide = |line: &Self, range: Range<usize>| line.ranges(range).fold(0i32, |sum, part| sum.saturating_add(part.1));
        // A sign hangs where it stands at the edge that it belongs to.
        let at_edge = |line: &Self, at: usize, left: bool, beyond: i32| line.ranges(at..at + 1).last().is_some_and(|(x, width)| if left { x <= beyond } else { x + width >= line.width - beyond });
        let whole = room;
        let room = room.saturating_sub(lines.indent(stand));
        let trailing = wide(&self, solid..text.len());
        let [first, end] = lines.signs(text, stand);
        let first = first.filter(|_| at_edge(&self, 0, !self.rtl, 0)).map_or(0, |_| wide(&self, 0..1));
        let solid_width = self.width.saturating_sub(trailing).saturating_sub(first);
        let end = end.filter(|_| at_edge(&self, solid - 1, self.rtl, trailing)).map_or(0, |always| {
            let width = wide(&self, solid - 1..solid);
            if always { width } else { width.min(solid_width.saturating_sub(room).max(0)) }
        });
        // Spaces before a line that goes on hang, and others where they do not fit.
        let inner = if stand.ends { solid_width.saturating_add(trailing).min(room).max(solid_width) } else { solid_width }.saturating_sub(end);
        let free = room.saturating_sub(inner);
        let mut side = line_side(lines.align, lines.end, lines.last, !stand.ends, self.rtl);
        let mut share = 0;
        if free > 0 {
            if side == Align::Justify {
                if self.stretch(lines, text, solid, free) { side = if self.rtl { Align::Right } else { Align::Left }; }
                else { side = stiff_side(lines.align, lines.end, lines.last, self.rtl); }
            }
            share = match side { Align::Center => free / 2, Align::Left if self.rtl => free, Align::Right if !self.rtl => free, _ => 0 };
        }
        let place = lines.indent(stand).saturating_add(share).saturating_sub(first);
        let left = if self.rtl { whole.saturating_sub(place).saturating_sub(self.width) } else { place };
        self.start = Some(Start { place, fits: free >= 0, edges: [-left, whole.saturating_sub(left)] });
        self
    }

    /// Give this room to the places where the line can be stretched.
    fn stretch(&mut self, lines: &ControlLines, text: &[char], solid: usize, free: i32) -> bool {
        let mut spots: Vec<(usize, bool, bool)> = Vec::new();
        let (mut letters, mut last, mut visible) = (Letters::default(), None, 0);
        for piece in &self.pieces {
            let whole = piece.shape.joined();
            for at in 0..piece.shape.len() {
                let (place, character) = (piece.first + at, text[piece.first + at]);
                if place >= solid { break; }
                // What stands before a tab keeps its place.
                if character == '\t' { (letters, last, visible) = (Letters::default(), None, 0); spots.clear(); continue; }
                let room = letters.room(character);
                if crate::text::unseen(character) { continue; }
                let advances = piece.shape.advances(at);
                let own = Side::of(character).map(|side| (Group::of(character), side));
                if let (Some(last), Some(own)) = (last, own) {
                    if let Some(first) = joint(lines.justify, lines.korean, last, own).filter(|_| room && advances && whole.get(at) != Some(&true)) { spots.push((place, false, first)); }
                }
                match own {
                    Some((Group::Space, _)) => if advances && matches!(lines.justify, TextJustify::Auto | TextJustify::InterWord) { spots.push((place, true, true)); },
                    _ => visible = spots.len(),
                }
                if !crate::text_graphemes::goes_with(character) { last = own; }
            }
        }
        spots.truncate(visible);
        if spots.is_empty() { return false; }
        let firsts: Vec<bool> = spots.iter().map(|spot| spot.2).collect();
        let mut rooms = vec![[0i32; 2]; self.length];
        for (&(place, after, _), room) in spots.iter().zip(half_rooms(free, &firsts, lines.half)) { rooms[place][usize::from(after)] += room; }
        self.spread(&rooms);
        true
    }

    /// Put room before and after each character.
    pub(super) fn spread(&mut self, rooms: &[[i32; 2]]) {
        self.pieces = std::mem::take(&mut self.pieces).into_iter().map(|mut piece| {
            let own = &rooms[piece.first..piece.first + piece.shape.len()];
            if own.iter().any(|room| *room != [0; 2]) { piece.shape = piece.shape.stretched(own); }
            piece
        }).collect();
        let mut order: Vec<usize> = (0..self.pieces.len()).collect();
        order.sort_by_key(|&at| self.pieces[at].x);
        self.width = 0;
        for at in order {
            self.pieces[at].x = self.width;
            self.width = self.width.saturating_add(self.pieces[at].shape.width());
        }
    }
}

#[cfg(test)]
#[path = "text_control_lines_tests.rs"]
mod tests;
