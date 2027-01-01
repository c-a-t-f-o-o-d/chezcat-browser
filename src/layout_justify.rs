//! Justified lines: the room that is left goes to the places where a text can
//! be stretched, until the line is full.
//! https://www.w3.org/TR/css-text-4/#justify-algos
use super::*;
use crate::css::{LastAlign, TextJustify};
use crate::text_letter_spacing::{Letters, Side};

/// How a character takes part.
/// https://www.w3.org/TR/css-text-4/#script-groups
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    /// It divides words.
    Space,
    /// Of a script whose letters are written without spaces, or as wide as one.
    Block,
    /// Of a script that has no spaces between words, but would rather
    /// stretch the spaces that it has.
    Clustered,
    /// Lines and dots of two letters that belong together.
    Stroke,
    Bopomofo,
    Other,
}

impl Group {
    pub(crate) fn of(character: char) -> Self {
        if crate::text::is_word_separator(character) { return Self::Space; }
        if matches!(character, '\u{2014}' | '\u{2015}' | '\u{2025}' | '\u{2026}') { return Self::Stroke; }
        if character < '\u{e00}' { return Self::Other; }
        match crate::font_shaping::script(character).as_ref() {
            Some(b"hani" | b"hira" | b"kana" | b"hang" | b"yiii") => Self::Block,
            Some(b"bopo") => Self::Bopomofo,
            Some(b"thai" | b"laoo" | b"khmr" | b"mymr" | b"tale" | b"talu" | b"lana" | b"tavt") => Self::Clustered,
            _ if crate::text_breaks::wide(character) => Self::Block,
            _ => Self::Other,
        }
    }
}

/// A character of the line, for the place between it and the next one.
#[derive(Clone, Copy)]
struct Letter { group: Group, side: Side, node: usize }

/// A place that can be stretched: before a box of the line, or before or after
/// a character in it.
struct Spot { atom: usize, place: Option<(usize, bool)>, first: bool }

/// Whether there is a place between two letters, and if it is one of the first
/// to be stretched.
pub(crate) fn joint(method: TextJustify, korean: bool, one: (Group, Side), other: (Group, Side)) -> Option<bool> {
    if !one.1.apart(other.1) || [one.0, other.0] == [Group::Stroke; 2] { return None; }
    let has = |group: Group| one.0 == group || other.0 == group;
    match method {
        TextJustify::InterCharacter => Some(true),
        TextJustify::Auto | TextJustify::Ruby if has(Group::Space) => None,
        TextJustify::Ruby if [one.0, other.0] == [Group::Bopomofo; 2] => None,
        // Korean has spaces between its words.
        TextJustify::Auto | TextJustify::Ruby if has(Group::Block) || has(Group::Bopomofo) => Some(!korean),
        TextJustify::Auto | TextJustify::Ruby if has(Group::Clustered) => Some(false),
        _ => None,
    }
}

/// What each place gets of a room. The first ones take half a letter each
/// before the others help.
pub(crate) fn half_rooms(room: i32, firsts: &[bool], half: i32) -> Vec<i32> {
    let first = firsts.iter().filter(|first| **first).count();
    let own = if first > 0 && first < firsts.len() { room.min(half.saturating_mul(first.min(MAX_HEIGHT as usize) as i32)) } else { 0 };
    let mut counted = 0;
    firsts.iter().enumerate().map(|(at, &is_first)| {
        let mut width = part(room - own, firsts.len(), at);
        if is_first { width += part(own, first, counted); counted += 1; }
        width
    }).collect()
}

/// The part of a room for one of several places.
fn part(room: i32, places: usize, at: usize) -> i32 {
    let upto = |at: usize| i64::from(room) * at as i64 / places.max(1) as i64;
    (upto(at + 1) - upto(at)) as i32
}

impl Flow {
    /// How a line is aligned. The last one, and those before a forced break,
    /// can have their own way.
    pub(super) fn line_align(&self, soft: bool, rtl: bool) -> Align {
        css::line_side(self.align, self.own_direction, self.align_last, soft, rtl)
    }

    /// The same for a line that cannot be stretched.
    pub(super) fn stiff_align(&self, rtl: bool) -> Align {
        css::stiff_side(self.align, self.own_direction, self.align_last, rtl)
    }
}

impl Engine<'_> {
    /// A collapsed space of the line begins here.
    pub(super) fn note_gap(&mut self) {
        if self.flow.align == Align::Justify || self.flow.align_last == LastAlign::Justify { self.flow.gaps.push((self.flow.atoms.len(), self.current_node)); }
    }

    /// The method between two texts is that of the nearest element around both.
    pub(super) fn method(&self, one: usize, other: usize) -> TextJustify {
        if !self.justifies { return TextJustify::Auto; }
        if one == other { return self.styles[one].text_justify; }
        let up = |node: usize| std::iter::successors(self.parents[node], |&parent| self.parents[parent]);
        let (mut long, mut short) = (up(one), up(other));
        let [first, second] = [one, other].map(|node| up(node).count());
        for _ in second..first { long.next(); }
        for _ in first..second { short.next(); }
        long.zip(short).find(|(one, other)| one == other).map_or(TextJustify::Auto, |both| self.styles[both.0].text_justify)
    }

    /// Whether there is a place between two letters, and if it is one of the
    /// first to be stretched.
    fn between(&self, one: Letter, other: Letter) -> Option<bool> {
        joint(self.method(one.node, other.node), self.styles[other.node].language == Some(*b"KOR "), (one.group, one.side), (other.group, other.side))
    }

    fn stretchable(&self, atoms: &[usize]) -> Vec<Spot> {
        let mut spots: Vec<Spot> = Vec::new();
        // What stands behind the last visible character does not count.
        let (mut visible, mut content) = (0, false);
        let mut last: Option<Letter> = None;
        let mut gaps = self.flow.gaps.iter().peekable();
        for (atom, &index) in atoms.iter().enumerate() {
            let mut gap = None;
            while let Some(&&(at, node)) = gaps.peek().filter(|gap| gap.0 <= atom) { if at == atom { gap = Some(node); } gaps.next(); }
            if let Some(node) = gap.filter(|&node| content && !self.ruby.stiff(node, node)) {
                let space = Letter { group: Group::Space, side: Side::Other, node };
                match self.styles[node].text_justify {
                    TextJustify::None | TextJustify::Ruby => {}
                    // The space is a character like the others.
                    TextJustify::InterCharacter => for _ in 0..2 { spots.push(Spot { atom, place: None, first: true }); },
                    _ => spots.push(Spot { atom, place: None, first: true }),
                }
                last = Some(space);
            }
            if self.ruby.holds(index) { continue; }
            let AtomKind::Text(run) = self.atoms[index].kind else {
                (visible, content, last) = (spots.len(), true, None);
                continue;
            };
            let run = &self.leaves.runs[run];
            if run.text == "\t" {
                // What stands before a tab keeps its place.
                spots.clear();
                (visible, content, last) = (0, true, None);
                continue;
            }
            let whole = run.shaped.as_ref().map(crate::text::Shape::joined).unwrap_or_default();
            let mut letters = Letters::default();
            let mut inside = false;
            for (at, character) in run.text.chars().enumerate() {
                let room = letters.room(character);
                if crate::text::unseen(character) { continue; }
                let mark = crate::text_graphemes::goes_with(character);
                let advances = run.shaped.as_ref().is_none_or(|shape| shape.advances(at));
                let letter = Side::of(character).map(|side| Letter { group: Group::of(character), side, node: run.node });
                if let (Some(last), Some(letter)) = (last, letter) {
                    // Letters that share the room of one are not apart.
                    let apart = if inside { room && advances && whole.get(at) != Some(&true) } else { !mark };
                    // The space before a box counts already.
                    let counted = !inside && gap.is_some();
                    if let Some(first) = self.between(last, letter).filter(|_| apart && !counted && !self.ruby.stiff(last.node, letter.node)) {
                        spots.push(Spot { atom, place: inside.then_some((at, false)), first });
                    }
                }
                inside = true;
                match letter {
                    Some(letter) if letter.group == Group::Space => {
                        if advances && !self.ruby.stiff(run.node, run.node) && matches!(self.styles[run.node].text_justify, TextJustify::Auto | TextJustify::InterWord) {
                            spots.push(Spot { atom, place: Some((at, true)), first: true });
                        }
                    }
                    _ => (visible, content) = (spots.len(), true),
                }
                if !mark { last = letter; }
            }
        }
        spots.truncate(visible);
        spots
    }

    /// Stretch the line by so much. False if it has no place for that.
    pub(super) fn fill_line(&mut self, room: i32) -> bool {
        let atoms = std::mem::take(&mut self.flow.atoms);
        let spots = self.stretchable(&atoms);
        let half = (self.styles[self.current_node].font_size * self.zoom / 2.0).max(0.0) as i32;
        let rooms = half_rooms(room, &spots.iter().map(|spot| spot.first).collect::<Vec<_>>(), half);
        let mut moved = 0i32;
        let mut steps = Vec::new();
        let mut spot = 0;
        for (at, &index) in atoms.iter().enumerate() {
            if spots.is_empty() { break; }
            let mut inside: Vec<(usize, bool, i32)> = Vec::new();
            while let Some(own_spot) = spots.get(spot).filter(|spot| spot.atom == at) {
                let width = rooms[spot];
                match own_spot.place { None => moved = moved.saturating_add(width), Some((at, after)) => inside.push((at, after, width)) }
                spot += 1;
            }
            let atom = &mut self.atoms[index];
            let x = atom.x;
            atom.x = x.saturating_add(moved);
            steps.push((x, moved));
            match atom.kind {
                AtomKind::Text(run) if !inside.is_empty() => {
                    let run = &mut self.leaves.runs[run];
                    let mut rooms = vec![[0i32; 2]; run.text.chars().count()];
                    let mut grown = 0i32;
                    for (at, after, width) in inside {
                        rooms[at][usize::from(after)] += width;
                        grown = grown.saturating_add(width);
                    }
                    let shape = run.shaped.take().unwrap_or_else(|| crate::text::Shape::bitmap_word_spaced(&run.text, run.scale, 0, run.bold, run.italic));
                    run.shaped = Some(shape.stretched(&rooms));
                    run.pixel_width = run.pixel_width.saturating_add(grown);
                    atom.width = atom.width.saturating_add(grown);
                    moved = moved.saturating_add(grown);
                    steps.push((x.saturating_add(1), moved));
                }
                AtomKind::Image { content: Some(span), .. } | AtomKind::InlineBlock(span) => self.move_span(span, moved, 0),
                _ => {}
            }
        }
        self.boxes.stretch_places(self.inline_context, &steps);
        self.flow.x = self.flow.x.saturating_add(moved);
        self.flow.atoms = atoms;
        moved > 0
    }
}
