//! One line of text that is placed as a whole, such as the value of a field or
//! the label of a button. Its parts can go in both directions, and every
//! place in it is counted in characters of the source.
//! https://www.unicode.org/reports/tr9/
use crate::bidi;
use crate::editor::Editor;
use crate::paint::Canvas;
use crate::text_breaks::SOFT_HYPHEN;
use crate::text::{FontSpec, Shape, MAX_SHAPED_CHARACTERS};
use std::ops::Range;

#[path = "text_control_lines.rs"]
mod control;
pub(crate) use control::{ControlLines, Stand};

/// Characters of one direction, and where they stand in the line.
struct Piece { first: usize, shape: Shape, x: i32 }

pub(crate) struct TextLine {
    /// In the order of the source.
    pieces: Vec<Piece>,
    width: i32,
    length: usize,
    /// Whether the line begins on its right side.
    pub(crate) rtl: bool,
    /// Where a control begins it, if its style asks for a place.
    start: Option<control::Start>,
}

/// The parts of a line that have one level each. White space at the end of a
/// line has the level of the paragraph.
pub(crate) fn parts(characters: &[char], levels: &[u8], rtl: bool) -> Vec<(Range<usize>, u8)> {
    let end = characters.iter().rposition(|character| !character.is_whitespace() && !bidi::ignorable(*character)).map_or(0, |last| last + 1);
    // A soft hyphen that divides a word belongs to its letters.
    let end = if end > 0 && characters.get(end) == Some(&SOFT_HYPHEN) { end + 1 } else { end };
    let mut parts: Vec<(Range<usize>, u8)> = Vec::new();
    for at in 0..characters.len() {
        let level = if at < end { levels[at] } else { u8::from(rtl) };
        match parts.last_mut() {
            Some((range, known)) if *known == level => range.end = at + 1,
            _ => parts.push((at..at + 1, level)),
        }
    }
    parts
}

impl FontSpec {
    /// A line in a given direction, or in that of its first letter. The only
    /// line of a control has its place.
    pub(crate) fn line(&self, text: &str, rtl: Option<bool>) -> TextLine {
        let line = self.loose_line(text, rtl);
        let Some(lines) = self.control_lines() else { return line };
        let characters: Vec<char> = text.chars().take(line.len()).collect();
        line.placed(lines, &characters, Stand::ALONE, lines.room)
    }

    /// The same without a place.
    pub(crate) fn loose_line(&self, text: &str, rtl: Option<bool>) -> TextLine {
        if text.is_ascii() && rtl != Some(true) { return self.plain(text); }
        let characters: Vec<char> = text.chars().take(MAX_SHAPED_CHARACTERS).collect();
        let rtl = rtl.unwrap_or_else(|| bidi::begins_right_to_left(&characters));
        if !rtl && !bidi::needed(&characters) { return self.plain(text); }
        self.leveled_line(&characters, &bidi::levels(&characters, Some(rtl)), rtl)
    }

    fn plain(&self, text: &str) -> TextLine {
        let shape = self.shape(text);
        TextLine { width: shape.width(), length: shape.len(), pieces: vec![Piece { first: 0, shape, x: 0 }], rtl: false, start: None }
    }

    /// A part of a paragraph whose levels are known.
    pub(crate) fn leveled_line(&self, characters: &[char], levels: &[u8], rtl: bool) -> TextLine {
        self.part_line(characters, 0..characters.len(), levels, rtl)
    }

    /// One line of a longer text. The text around it decides with it which
    /// letters it shows, such as at the start of a word.
    pub(crate) fn part_line(&self, all: &[char], own: Range<usize>, levels: &[u8], rtl: bool) -> TextLine {
        let shown = self.transforms().then(|| self.transformed(all));
        let (characters, levels) = (&all[own.clone()], &levels[own.clone()]);
        let mut parts = parts(characters, levels, rtl);
        if parts.is_empty() { parts.push((0..0, u8::from(rtl))); }
        let pieces: Vec<Piece> = parts.iter().map(|(range, level)| {
            let font = self.clone().with_right_to_left(level % 2 == 1);
            let shape = match &shown {
                Some(shown) => font.shape_part(all, own.start + range.start..own.start + range.end, shown),
                None => font.shape(&characters[range.clone()].iter().collect::<String>()),
            };
            Piece { first: range.start, shape, x: 0 }
        }).collect();
        let mut pieces = self.space_pieces(characters, pieces);
        let levels: Vec<u8> = parts.iter().map(|part| part.1).collect();
        let mut width = 0i32;
        for at in bidi::order(&levels) {
            pieces[at].x = width;
            width = width.saturating_add(pieces[at].shape.width());
        }
        TextLine { pieces, width, length: characters.len(), rtl, start: None }
    }

    /// Letters have their room between the parts of a line too.
    fn space_pieces(&self, characters: &[char], pieces: Vec<Piece>) -> Vec<Piece> {
        let [room, _] = self.spacing();
        if room == 0 || pieces.len() < 2 { return pieces; }
        let mut letters = crate::text_letter_spacing::Letters::default();
        let apart: Vec<bool> = characters.iter().map(|&character| letters.room(character)).collect();
        pieces.into_iter().map(|mut piece| {
            if piece.first > 0 && apart.get(piece.first) == Some(&true) { piece.shape = piece.shape.stretched(&[[room, 0]]); }
            piece
        }).collect()
    }
}

impl TextLine {
    /// Show the soft hyphen that the line ends with.
    pub(crate) fn hyphenated(mut self, font: &FontSpec) -> Self {
        let Some(mut last) = self.pieces.pop() else { return self };
        let before = last.shape.width();
        last.shape = last.shape.with_hyphen(|rtl| font.clone().with_right_to_left(rtl).hyphen(), 0);
        let more = last.shape.width() - before;
        for piece in self.pieces.iter_mut().filter(|piece| piece.x > last.x) { piece.x = piece.x.saturating_add(more); }
        self.width = self.width.saturating_add(more);
        self.pieces.push(last);
        self
    }

    pub(crate) fn width(&self) -> i32 { self.width }
    pub(crate) fn len(&self) -> usize { self.length }
    pub(crate) fn height(&self) -> i32 { self.pieces.iter().map(|piece| piece.shape.height()).max().unwrap_or(0) }

    /// Where the caret before a character stands, from the left.
    pub(crate) fn x(&self, index: usize) -> i32 {
        let index = index.min(self.length);
        // The caret at the end belongs to the last character.
        let own = if index == self.length { index.saturating_sub(1) } else { index };
        let piece = &self.pieces[self.pieces.iter().rposition(|piece| piece.first <= own).unwrap_or(0)];
        let x = piece.x.saturating_add(piece.shape.x(index - piece.first));
        // The caret beside a sign that hangs waits at the edge of its room.
        match self.start { Some(start) if start.fits => x.clamp(start.edges[0], start.edges[1].max(start.edges[0])), _ => x }
    }

    /// How much room the characters before this one take.
    pub(crate) fn along(&self, index: usize) -> i32 {
        let index = index.min(self.length);
        self.pieces.iter().take_while(|piece| piece.first < index)
            .fold(0i32, |sum, piece| sum.saturating_add(piece.shape.along(index - piece.first)))
    }

    /// The same for every character and the end.
    pub(crate) fn advances(&self) -> Vec<i32> {
        let (mut all, mut before) = (Vec::with_capacity(self.length + 1), 0i32);
        for piece in &self.pieces {
            all.extend((0..piece.shape.len()).map(|at| before.saturating_add(piece.shape.along(at))));
            before = before.saturating_add(piece.shape.width());
        }
        all.push(before);
        all
    }

    /// The character whose beginning is next to a place.
    pub(crate) fn hit(&self, x: i32) -> usize {
        let away = |piece: &&Piece| (i64::from(piece.x) - i64::from(x)).max(i64::from(x) - i64::from(piece.x) - i64::from(piece.shape.width()) + 1).max(0);
        let piece = self.pieces.iter().filter(|piece| piece.shape.width() > 0).min_by_key(away).unwrap_or(&self.pieces[0]);
        piece.first + piece.shape.hit(x.saturating_sub(piece.x))
    }

    /// The character that is drawn at a place, or the nearest one.
    pub(crate) fn under(&self, x: i32) -> usize {
        let at = self.hit(x);
        // The nearest edge can be the one behind the character.
        let mut first = at;
        while first > 0 {
            first -= 1;
            let Some((left, width)) = self.ranges(first..at).max_by_key(|part| part.1).filter(|part| part.1 > 0) else { continue; };
            return if (left..left.saturating_add(width)).contains(&x) { first } else { at };
        }
        at
    }

    /// The places and widths of characters, one for each part of the line.
    pub(crate) fn ranges(&self, range: Range<usize>) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.pieces.iter().filter_map(move |piece| {
            let from = range.start.max(piece.first) - piece.first;
            let to = range.end.min(piece.first + piece.shape.len()).checked_sub(piece.first)?;
            if from >= to { return None; }
            let (one, two) = (piece.shape.x(from), piece.shape.x(to));
            Some((piece.x.saturating_add(one.min(two)), (two - one).abs()))
        })
    }

    pub(crate) fn draw(&self, canvas: &mut Canvas, x: i32, y: i32, color: u32) { self.draw_range(canvas, x, y, color, 0..self.length); }

    pub(crate) fn draw_range(&self, canvas: &mut Canvas, x: i32, y: i32, color: u32, range: Range<usize>) {
        for piece in &self.pieces {
            if range.start < piece.first + piece.shape.len() && range.end > piece.first {
                piece.shape.draw_range(canvas, x.saturating_add(piece.x), y, color, range.start.saturating_sub(piece.first), range.end - piece.first);
            }
        }
    }

    /// The left side of the line in a field that is scrolled past some
    /// characters. The line begins at the left or right side of the field.
    pub(crate) fn origin(&self, room: i32, offset: usize) -> i32 {
        let past = self.along(offset).saturating_sub(self.lead(offset));
        if self.rtl { room.saturating_sub(self.width).saturating_add(past) } else { -past }
    }

    /// The way from the edge to the line, which a scrolled one has behind it.
    fn lead(&self, offset: usize) -> i32 { self.start.filter(|_| offset == 0).map_or(0, |start| start.place) }

    /// Where the line of a control begins whose style asks for a place.
    pub(crate) fn place(&self, room: i32) -> Option<i32> { self.start.map(|_| self.origin(room, 0)) }

    /// The nearest scroll position that shows the caret.
    pub(crate) fn scrolled(&self, offset: usize, cursor: usize, room: i32) -> usize {
        if self.start.is_some_and(|start| start.fits) { return 0; }
        let mut offset = offset.min(self.length);
        let caret = if self.rtl { self.width.saturating_sub(self.x(cursor)) } else { self.x(cursor) };
        while offset > 0 && self.along(offset) > caret { offset -= 1; }
        while offset < self.length && caret - self.along(offset) + self.lead(offset) > room { offset += 1; }
        offset
    }
}

/// Work on a word with the keys that do so together with Ctrl. The arrows
/// follow the direction of the paragraph.
pub(crate) fn word_key(editor: &mut Editor, rtl: Option<bool>, key: u32, extend: bool, hidden: bool) -> bool {
    let from_right = matches!(key, 0x25 | 0x27) && rtl.unwrap_or_else(|| {
        let cursor = editor.cursor.min(editor.chars.len());
        let first = editor.chars[..cursor].iter().rposition(|&character| character == '\n').map_or(0, |at| at + 1);
        let end = editor.chars[cursor..].iter().position(|&character| character == '\n').map_or(editor.chars.len(), |at| cursor + at);
        bidi::begins_right_to_left(&editor.chars[first..end])
    });
    editor.word_key(match key { 0x25 if from_right => 0x27, 0x27 if from_right => 0x25, key => key }, extend, hidden)
}

/// Move the caret to the next place on the left or right side. In text of both
/// directions this is not always the next character of the source.
pub(crate) fn arrow(editor: &mut Editor, rtl: Option<bool>, right: bool, extend: bool) {
    let cursor = editor.cursor.min(editor.chars.len());
    let first = editor.chars[..cursor].iter().rposition(|&character| character == '\n').map_or(0, |at| at + 1);
    let end = editor.chars[cursor..].iter().position(|&character| character == '\n').map_or(editor.chars.len(), |at| cursor + at);
    let characters = &editor.chars[first..end];
    let rtl = rtl.unwrap_or_else(|| bidi::begins_right_to_left(characters));
    let range = editor.range();
    let collapse = !extend && !range.is_empty();
    // The ends of a selection in more than one paragraph are in their order.
    if !rtl && !bidi::needed(characters) || collapse && (range.start < first || range.end > end) {
        if right != rtl { editor.right(extend) } else { editor.left(extend) }
        return;
    }
    let parts = parts(characters, &bidi::levels(characters, Some(rtl)), rtl);
    let levels: Vec<u8> = parts.iter().map(|part| part.1).collect();
    let starts: Vec<usize> = crate::text_graphemes::starts(characters).collect();
    let mut places = Vec::with_capacity(characters.len() + 1);
    for at in bidi::order(&levels) {
        let (range, level) = &parts[at];
        // There is no place inside of a character of the reader.
        let mut own: Vec<usize> = range.clone().filter(|at| *at == cursor - first || starts.binary_search(at).is_ok()).collect();
        if range.end == characters.len() { own.push(range.end); }
        if level % 2 == 1 { own.reverse(); }
        places.extend(own);
    }
    let place = |index: usize| places.iter().position(|&at| at == index - first);
    let next = if collapse {
        let ends = [range.start, range.end];
        let ordered = place(ends[0]) <= place(ends[1]);
        ends[usize::from(ordered == right)]
    } else {
        let next = place(cursor).and_then(|at| if right { places.get(at + 1) } else { places.get(at.checked_sub(1)?) });
        match next {
            Some(&at) => first + at,
            None if right != rtl => end + 1,
            None => first.saturating_sub(1),
        }
    };
    editor.move_to(next, extend);
}

#[cfg(test)]
#[path = "text_line_tests.rs"]
mod tests;
