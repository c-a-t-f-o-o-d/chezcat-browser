//! The order, forms and orientation of the characters of a text element.
//! https://www.w3.org/TR/css-writing-modes-4/
use super::text::{Build, Character};
use super::text_style::{Flow, Order, Orientation, TextStyle};
use crate::bidi::{self, control::*};
use crate::text::{FontSpec, Run};
use crate::text_joining::{places, Place};
use std::collections::HashMap;
use std::ops::Range;

/// The formatting characters that stand for the begin and end of an element.
pub(super) fn controls(order: Order, right: bool) -> (&'static [char], &'static [char]) {
    match (order, right) {
        (Order::Normal, _) => (&[], &[]),
        (Order::Embed, false) => (&[LRE], &[PDF]),
        (Order::Embed, true) => (&[RLE], &[PDF]),
        (Order::Override, false) => (&[LRO], &[PDF]),
        (Order::Override, true) => (&[RLO], &[PDF]),
        (Order::Isolate, false) => (&[LRI], &[PDI]),
        (Order::Isolate, true) => (&[RLI], &[PDI]),
        (Order::IsolateOverride, false) => (&[FSI, LRO], &[PDF, PDI]),
        (Order::IsolateOverride, true) => (&[FSI, RLO], &[PDF, PDI]),
        (Order::Plaintext, _) => (&[FSI], &[PDI]),
    }
}

/// Characters that stand upright in vertical text. Brackets and dashes turn,
/// since fonts keep their vertical pictures elsewhere.
fn stands(character: char) -> bool {
    match character as u32 {
        0x3008..=0x3011 | 0x3014..=0x301b | 0x301c | 0x3030 | 0x30a0 | 0x30fc | 0xfe59..=0xfe5e | 0xff08 | 0xff09 | 0xff0d
        | 0xff1a..=0xff1e | 0xff3b | 0xff3d | 0xff3f | 0xff5b..=0xff60 | 0xff62 | 0xff63 | 0xffe3 => false,
        0xa7 | 0xa9 | 0xae | 0xb1 | 0xbc..=0xbe | 0xd7 | 0xf7 | 0x1100..=0x11ff | 0x1401..=0x167f | 0x18b0..=0x18ff | 0x2016 | 0x2020 | 0x2021
        | 0x203b | 0x203c | 0x2042 | 0x2047..=0x2049 | 0x2051 | 0x20dd..=0x20e0 | 0x20e2..=0x20e4 | 0x2100..=0x218f | 0x221e | 0x2234
        | 0x2235 | 0x2300..=0x2307 | 0x230c..=0x231f | 0x2324..=0x2328 | 0x232b | 0x237d..=0x239a | 0x23be..=0x23cd | 0x23cf
        | 0x23d1..=0x23db | 0x23e2..=0x2422 | 0x2424..=0x24ff | 0x25a0..=0x2619 | 0x2620..=0x2767 | 0x2776..=0x2793 | 0x2b12..=0x2b2f
        | 0x2b50..=0x2b59 | 0x2bb8..=0x2bff | 0x2e80..=0xa4cf | 0xa960..=0xa97f | 0xac00..=0xd7ff | 0xe000..=0xfaff | 0xfe10..=0xfe1f
        | 0xfe30..=0xfe48 | 0xfe50..=0xfe58 | 0xfe5f..=0xfe62 | 0xfe67..=0xfe6f | 0xff01..=0xff60 | 0xffe0..=0xffe7 | 0x13000..=0x1343f
        | 0x14400..=0x1467f | 0x16fe0..=0x18aff | 0x1b000..=0x1b2ff | 0x1d000..=0x1d1ff | 0x1d300..=0x1d37f | 0x1f000..=0x1f7ff
        | 0x1f900..=0x1faff | 0x20000..=0x3fffd => true,
        _ => false,
    }
}

impl Build {
    /// Choose the visual order and the picture of every character.
    pub(super) fn arrange(&mut self, root: &TextStyle) {
        for character in &mut self.characters {
            let orientation = self.spans[character.span].style.text.orientation;
            character.upright = self.flow == Flow::Vertical && match orientation {
                Orientation::Upright => true,
                Orientation::Sideways => false,
                Orientation::Mixed => stands(character.source),
            };
        }
        let mut first = true;
        for at in 0..self.characters.len() {
            let source = self.characters[at].source;
            if bidi::ignorable(source) { self.clear(at); }
            self.characters[at].attached = !first && bidi::mark(source);
            first = false;
        }
        self.visual = (0..self.characters.len()).collect();
        // The formatting characters of elements stand between the others.
        let mut text = Vec::with_capacity(self.characters.len() + self.controls.len());
        let mut own = Vec::with_capacity(self.characters.len());
        let mut controls = self.controls.iter().peekable();
        for (at, character) in self.characters.iter().enumerate() {
            while let Some((_, control)) = controls.next_if(|(before, _)| *before <= at) { text.push(*control); }
            own.push(text.len());
            // Upright letters of every script run downward.
            text.push(if character.upright { 'a' } else { character.source });
        }
        text.extend(controls.map(|(_, control)| *control));
        if root.rtl || root.order == Order::Plaintext || bidi::needed(&text) {
            let levels = bidi::levels(&text, (root.order != Order::Plaintext).then_some(root.rtl));
            let levels: Vec<u8> = own.iter().map(|&at| levels[at]).collect();
            self.visual = bidi::order(&levels);
            for (character, level) in self.characters.iter_mut().zip(&levels) { character.right = level % 2 == 1; }
        }
        self.words();
        for at in 0..self.characters.len() { self.characters[at].advance = self.advance(at); }
    }

    /// Give words the glyphs that the rules of their font make. Characters of
    /// other elements or after a position of their own have no part in a
    /// ligature, but letters still join over them.
    /// https://www.w3.org/TR/SVG2/text.html#LigaturesAndTextChunks
    fn words(&mut self) {
        let count = self.characters.len();
        // Characters without a picture do not come between letters.
        let sources: Vec<char> = self.characters.iter().map(|character| {
            if bidi::ignorable(character.source) && !crate::text::unseen(character.source) { '\u{2060}' } else { character.source }
        }).collect();
        let mut placed = vec![false; count];
        for list in &self.lists {
            for at in list.range.clone().take(list.x.len().max(list.y.len())) { placed[at] = true; }
        }
        let joined = places(&sources);
        let alone = |character: &Character| character.upright || matches!(character.source, ' ' | '\t' | '\n' | '\r');
        let mut fonts: HashMap<(usize, bool), Option<FontSpec>> = HashMap::new();
        let mut start = 0;
        while start < count {
            let (span, right) = (self.characters[start].span, self.characters[start].right);
            let mut end = start + 1;
            if alone(&self.characters[start]) { start = end; continue; }
            while end < count && (!placed[end] || bidi::mark(sources[end])) {
                let next = &self.characters[end];
                if next.span != span || next.right != right || alone(next) { break; }
                end += 1;
            }
            let font = fonts.entry((span, right)).or_insert_with(|| {
                let text = &self.spans[span].style.text;
                Some(FontSpec::matching(&self.book, &text.families, text.wanted.clone(), 1.)?.with_settings(text.settings.clone()).with_ligatures(text.letter == 0.).with_right_to_left(right))
            });
            if let Some(font) = font {
                let letters = || joined[start..end].iter().filter(|place| **place != Place::None);
                let before = letters().next().is_some_and(|place| matches!(place, Place::Middle | Place::Last));
                let after = letters().next_back().is_some_and(|place| matches!(place, Place::First | Place::Middle));
                let word: Vec<char> = before.then_some('\u{200d}').into_iter().chain(sources[start..end].iter().copied()).chain(after.then_some('\u{200d}')).collect();
                for run in font.runs(&word) { self.word(run, start, usize::from(before), &sources); }
            }
            start = end;
        }
    }

    /// Put the glyphs of one font on their characters. The text begins at
    /// `start`, after some characters that only stand for their neighbors.
    fn word(&mut self, run: Run, start: usize, before: usize, sources: &[char]) {
        let end = self.characters.len();
        let own = |at: usize| (at >= before).then(|| start + at - before).filter(|&at| at < end);
        let Some(word) = run.word else {
            for at in (run.first..run.end).filter_map(own) {
                if self.characters[at].empty { continue; }
                if let Some(face) = &run.face {
                    let next = sources.get(at + 1).copied();
                    let character = &mut self.characters[at];
                    character.glyph = face.font.glyph_before(sources[at], next);
                    character.face = Some(face.clone());
                }
                if self.characters[at].right { self.show(at, bidi::mirrored(sources[at])); }
            }
            return;
        };
        for at in (run.first..run.end).filter_map(own) {
            let character = &mut self.characters[at];
            (character.word, character.empty, character.face) = (start + 1, true, None);
        }
        let whole = f64::from(word.width());
        // A mark belongs to its letter: the first and last character of each
        // group, and its first and last glyph.
        let mut groups: Vec<(usize, usize, Range<usize>)> = Vec::new();
        let mut done = 0;
        for glyphs in word.glyphs.chunk_by(|a, b| a.first == b.first) {
            let (first, last) = (glyphs[0].first, glyphs[0].first + glyphs[0].count.max(1) - 1);
            let mark = own(run.first + first).is_some_and(|at| self.characters[at].attached);
            done += glyphs.len();
            match groups.last_mut().filter(|_| mark) {
                Some(group) => (group.1, group.2.end) = (last, done),
                None => groups.push((first, last, done - glyphs.len()..done)),
            }
        }
        for (first, last, range) in groups {
            let edge = |at: Option<usize>| at.and_then(|at| word.edges.get(at)).map_or(0., |edge| f64::from(*edge));
            let (from, to) = (edge(first.checked_sub(1)), edge(Some(last)));
            let left = if self.characters[start].right { whole - to } else { from };
            let mut characters = (run.first + first..=run.first + last).filter_map(own);
            let Some(head) = characters.next() else { continue };
            for at in characters { self.characters[at].attached = true; }
            let glyphs: Vec<_> = word.glyphs[range].iter().map(|glyph| (glyph.glyph, f64::from(glyph.x) - left, f64::from(glyph.y))).collect();
            let character = &mut self.characters[head];
            (character.glyph, character.empty, character.face) = (glyphs[0].0, false, run.face.clone());
            character.shaped = Some((glyphs, to - from));
        }
    }

    /// Without a picture and a width.
    fn clear(&mut self, at: usize) { (self.characters[at].face, self.characters[at].empty) = (None, true); }

    /// Use the picture of another character, if the font has it.
    fn show(&mut self, at: usize, picture: char) -> bool {
        let character = &mut self.characters[at];
        let glyph = character.face.as_ref().filter(|face| face.supports(picture)).map(|face| face.font.glyph_index(picture));
        if let Some(glyph) = glyph { character.glyph = glyph; }
        glyph.is_some()
    }

    fn advance(&self, at: usize) -> f64 {
        let character = &self.characters[at];
        let style = &self.spans[character.span].style;
        if character.empty { return 0.; }
        // Spacing follows the last mark of a letter.
        let last = character.shaped.is_some() || self.characters.get(at + 1).is_none_or(|next| !next.attached || next.right);
        let mut advance = if last && !(character.attached && character.right) { style.text.letter } else { 0. };
        if character.attached && character.right { return advance; }
        if matches!(character.source, ' ' | '\u{a0}') { advance += style.text.word; }
        advance + style.font_size * if character.upright && !character.attached { 1. } else { character.width() }
    }
}
