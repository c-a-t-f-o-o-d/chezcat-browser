//! Letters in lines that run down. Those of mixed text lie on their side or
//! stand upright, as Unicode and their font say. A line is shaped along its
//! direction, so an upright letter takes its height there.
//! https://www.w3.org/TR/css-writing-modes-4/#text-orientation
use super::*;
use crate::css::{Combine, TextOrientation};
use crate::font::vertical::{orientation, Orientation};

/// How far an upright picture is to the right of the middle of the line, and
/// how far its baseline is below the start of its letter.
pub(super) type Upright = [f32; 2];

/// The upright letters of a run, along the line. Lengths are in pixels.
pub(super) struct Column {
    /// The glyph, its first character and their number, and its place.
    pub(super) glyphs: Vec<(u16, usize, usize, f32, Upright)>,
    /// Where each character ends. Marks end where their letter does.
    pub(super) edges: Vec<f32>,
}

impl FontSpec {
    /// Shape text for lines that run down.
    pub(crate) fn with_orientation(self, orientation: TextOrientation, combine: Combine) -> Self {
        let level = (combine != Combine::None).then(|| Arc::new(self.clone()));
        let mut own = self.with_stance(Stance::Sideways);
        own.split = true;
        own.upright = (orientation != TextOrientation::Sideways).then(|| Arc::new(own.clone().with_stance(Stance::Upright)));
        own.all_upright = orientation == TextOrientation::Upright;
        (own.combine, own.level) = (combine, level);
        own
    }

    /// How far the middle of the letters is above their baseline, if lines
    /// meet there.
    pub(crate) fn central(&self) -> i32 {
        if self.upright.is_none() { return 0; }
        let (ascent, descent) = self.metrics();
        (ascent - descent) / 2
    }

    /// Whether a character can stand upright here.
    pub(super) fn may_stand(&self, character: char) -> bool {
        self.upright.is_some() && !unseen(character) && (self.all_upright || !character.is_ascii() && orientation(&[character]) != Orientation::Sideways)
    }

    /// Which characters of a word stand upright. Those of one character of the
    /// reader do it together.
    fn upright_ones(&self, word: &[char], sister: &FontSpec) -> Vec<bool> {
        if self.all_upright { return vec![true; word.len()]; }
        let mut out = vec![false; word.len()];
        let starts: Vec<usize> = crate::text_graphemes::starts(word).chain([word.len()]).collect();
        for cluster in starts.windows(2).map(|ends| ends[0]..ends[1]) {
            let stands = match orientation(&word[cluster.clone()]) {
                Orientation::Sideways => false,
                Orientation::Upright | Orientation::FormOrUpright => true,
                Orientation::FormOrSideways => sister.standing(&word[cluster.clone()]).first() == Some(&true),
            };
            out[cluster].fill(stands);
        }
        out
    }

    /// The parts of a word that lie, stand or share the room of a letter, each
    /// with its runs.
    pub(super) fn runs_down(&self, word: &[char], joined: [bool; 2]) -> Vec<Run> {
        let combined = self.combine.parts(word);
        if combined.is_empty() { return self.runs_apart(word, joined); }
        let (mut runs, mut first) = (Vec::new(), 0);
        for part in combined.into_iter().chain([word.len()..word.len()]) {
            if first < part.start {
                let own = self.runs_apart(&word[first..part.start], [joined[0] && first == 0, joined[1] && part.start == word.len()]);
                runs.extend(own.into_iter().map(|run| Run { first: run.first + first, end: run.end + first, ..run }));
            }
            if !part.is_empty() { runs.push(Run { face: None, script: None, first: part.start, end: part.end, word: None, made: Made::NOT, upright: true, combined: true }); }
            first = part.end;
        }
        runs
    }

    fn runs_apart(&self, word: &[char], joined: [bool; 2]) -> Vec<Run> {
        let Some(sister) = &self.upright else { return self.runs_along(word, joined) };
        if !self.all_upright && word.iter().all(char::is_ascii) { return self.runs_along(word, joined); }
        let stands = self.upright_ones(word, sister);
        let mut runs = Vec::new();
        let mut first = 0;
        while first < word.len() {
            let upright = stands[first];
            let end = first + stands[first..].iter().take_while(|&&stands| stands == upright).count();
            let part = &word[first..end];
            let own = if upright { sister.runs_along(part, [false; 2]) } else { self.runs_along(part, [joined[0] && first == 0, joined[1] && end == word.len()]) };
            runs.extend(own.into_iter().map(|run| Run { first: run.first + first, end: run.end + first, upright, ..run }));
            first = end;
        }
        runs
    }

    /// Put the upright letters of a run below each other.
    pub(super) fn column(&self, run: &Run, word: &[char]) -> Column {
        let letters = &word[run.first..run.end];
        let size = self.size * run.made.scale;
        let wide = |glyph: u16| run.face.as_ref().map_or((GLYPH_ADVANCE * self.scale) as f32 / size, |face| face.font.advance(glyph, 1.0));
        // Glyphs that stand for themselves are side by side here too.
        let plain = || {
            let (mut glyphs, mut edges, mut x) = (Vec::new(), Vec::new(), 0.0f32);
            let mut letter = [0.0f32; 2];
            for (at, &character) in letters.iter().enumerate() {
                if !unseen(character) {
                    let glyph = run.face.as_ref().map_or(0, |face| self.plain_glyph(face, character, letters.get(at + 1).copied()));
                    let own = wide(glyph);
                    let mark = at > 0 && attached(character);
                    // A mark without a width reaches back over its letter.
                    let place = if !mark { x } else if own == 0.0 { letter[1] } else { (letter[0] + letter[1] - own) / 2.0 };
                    if !mark { letter = [x, x + own]; x += own; }
                    glyphs.push(crate::font_shaping::Placed { glyph, x: place, y: 0.0, down: 0.0, first: at, count: 1 });
                }
                edges.push(x);
            }
            Word { glyphs, free: edges.clone(), edges }
        };
        let made;
        let shaped: &Word = match &run.word { Some(word) => word, None => { made = plain(); &made } };
        // A mark belongs to its letter.
        let mut groups: Vec<std::ops::Range<usize>> = Vec::new();
        let mut done = 0;
        for glyphs in shaped.glyphs.chunk_by(|one, other| one.first == other.first) {
            let from = done;
            done += glyphs.len();
            match groups.last_mut().filter(|_| attached(letters[glyphs[0].first])) {
                Some(group) => group.end = done,
                None => groups.push(from..done),
            }
        }
        let mut column = Column { glyphs: Vec::with_capacity(shaped.glyphs.len()), edges: vec![0.0; letters.len()] };
        let (mut along, mut filled) = (0.0f32, 0);
        for group in groups {
            let glyphs = &shaped.glyphs[group];
            let first = glyphs[0].first;
            let end = glyphs.iter().map(|glyph| glyph.first + glyph.count.max(1)).max().unwrap_or(first + 1).min(letters.len());
            let edge = |at: Option<usize>| at.map_or(0.0, |at| shaped.edges[at]);
            let (left, right) = (edge(first.checked_sub(1)), edge(Some(end - 1)));
            let metrics = run.face.as_ref().and_then(|face| face.font.vertical(glyphs[0].glyph)).map(|metrics| metrics.map(|value| value as f32));
            // Without vertical metrics a letter takes the size of the font, and
            // its ascent and descent share that.
            let start = metrics.map_or_else(|| {
                let (ascent, descent) = run.face.as_ref().map_or((0.8, 0.2), |face| { let own = face.metrics(1.0); (own.ascent, own.descent) });
                ascent / (ascent + descent).max(0.01)
            }, |metrics| metrics[1]);
            let down: f32 = glyphs.iter().map(|glyph| glyph.down).sum();
            for glyph in glyphs {
                let place = [(glyph.x - (left + right) / 2.0) * size, (start - glyph.y) * size - run.made.up * self.size];
                column.glyphs.push((glyph.glyph, glyph.first, glyph.count, along, place));
            }
            column.edges[filled..first.max(filled)].fill(along);
            along += ((metrics.map_or(1.0, |metrics| metrics[0]) + down).max(0.0) * size).min(8192.0);
            column.edges[first.min(end)..end].fill(along);
            filled = end;
        }
        column.edges[filled.min(letters.len())..].fill(along);
        column
    }
}

#[cfg(test)]
#[path = "text_vertical_tests.rs"]
mod tests;
