//! The order, forms and orientation of the characters of a text element.
//! https://www.w3.org/TR/css-writing-modes-4/
use super::text::{Build, Character};
use super::text_style::{Flow, Order, Orientation, TextStyle};
use crate::bidi::{self, control::*};
use crate::font::vertical::{self, orientation};
use crate::font_shaping::Stance;
use crate::text::{FontSpec, Run};
use crate::text_graphemes;
use crate::text_letter_spacing::Side;
use crate::text_joining::{joined, places};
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

impl Build {
    /// Choose the visual order and the picture of every character.
    pub(super) fn arrange(&mut self, root: &TextStyle) {
        if self.flow == Flow::Vertical { self.stand(); }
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
        for character in self.characters.iter_mut().filter(|character| character.upright && !character.empty) {
            character.column = character.face.as_ref().and_then(|face| face.font.vertical(character.glyph));
        }
        let rooms = self.rooms();
        for (at, room) in rooms.into_iter().enumerate() { self.characters[at].advance = self.advance(at, room); }
    }

    /// Choose which characters stand upright in vertical text. Those of a
    /// grapheme cluster do it together.
    /// https://www.w3.org/TR/css-writing-modes-4/#text-orientation
    fn stand(&mut self) {
        let sources: Vec<char> = self.characters.iter().map(|character| character.source).collect();
        // Characters that lie on their side unless their font has a form for them.
        let mut asked = vec![false; sources.len()];
        let starts: Vec<usize> = text_graphemes::starts(&sources).chain([sources.len()]).collect();
        for cluster in starts.windows(2).map(|ends| ends[0]..ends[1]) {
            if cluster.is_empty() { continue; }
            let own = orientation(&sources[cluster.clone()]);
            let upright = match self.spans[self.characters[cluster.start].span].style.text.orientation {
                Orientation::Upright => true,
                Orientation::Sideways => false,
                Orientation::Mixed => own != vertical::Orientation::Sideways,
            };
            asked[cluster.start] = upright && own == vertical::Orientation::FormOrSideways;
            for character in &mut self.characters[cluster] { character.upright = upright; }
        }
        let mut start = 0;
        while start < sources.len() {
            let span = self.characters[start].span;
            let end = start + self.characters[start..].iter().take_while(|character| character.span == span && character.upright).count();
            if !asked[start..end].contains(&true) { start = end.max(start + 1); continue; }
            let forms = self.font(span, false, Stance::Upright).map(|font| font.standing(&sources[start..end])).unwrap_or_default();
            let mut lies = false;
            for at in start..end {
                if starts.binary_search(&at).is_ok() { lies = asked[at] && forms.get(at - start) != Some(&true); }
                if lies { self.characters[at].upright = false; }
            }
            start = end;
        }
    }

    /// The font of the characters of an element, for one of its lines.
    fn font(&self, span: usize, right: bool, stance: Stance) -> Option<FontSpec> {
        let text = &self.spans[span].style.text;
        Some(FontSpec::matching(&self.book, &text.families, text.wanted.clone(), 1.)?.with_settings(text.settings.clone()).painted_at(self.spans[span].style.font_size)
            .with_ligatures(text.letter == 0.).with_right_to_left(right).with_stance(stance))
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
        let places = places(&sources);
        let alone = |character: &Character| matches!(character.source, ' ' | '\t' | '\n' | '\r');
        let mut fonts: HashMap<(usize, bool, Stance), Option<FontSpec>> = HashMap::new();
        let mut start = 0;
        while start < count {
            let (span, right, upright) = (self.characters[start].span, self.characters[start].right, self.characters[start].upright);
            let stance = match self.flow { Flow::Vertical if upright => Stance::Upright, Flow::Vertical => Stance::Sideways, _ => Stance::Level };
            let mut end = start + 1;
            if alone(&self.characters[start]) { start = end; continue; }
            while end < count && (!placed[end] || bidi::mark(sources[end])) {
                let next = &self.characters[end];
                if next.span != span || next.right != right || next.upright != upright || alone(next) { break; }
                end += 1;
            }
            let font = fonts.entry((span, right, stance)).or_insert_with(|| self.font(span, right, stance));
            if let Some(font) = font {
                for run in font.runs(&sources[start..end], joined(places[start..end].iter().copied())) {
                    if let Some(face) = &run.face {
                        for at in start + run.first..start + run.end { self.characters[at].mirrored = font.mirrors(face, sources[at]); }
                    }
                    self.word(run, start, &sources);
                }
            }
            start = end;
        }
    }

    /// Put the glyphs of one font on their characters. The text begins at
    /// `start`.
    fn word(&mut self, run: Run, start: usize, sources: &[char]) {
        let Some(word) = run.word else {
            for at in start + run.first..start + run.end {
                if self.characters[at].empty { continue; }
                if let Some(face) = &run.face {
                    let next = sources.get(at + 1).copied();
                    let character = &mut self.characters[at];
                    character.glyph = face.font.glyph_before(sources[at], next);
                    character.face = Some(face.clone());
                }
                if self.characters[at].right { self.show(at, bidi::mirrored(sources[at])); }
            }
            if self.characters[start].upright { self.stack(start + run.first..start + run.end); }
            return;
        };
        for at in start + run.first..start + run.end {
            let character = &mut self.characters[at];
            (character.word, character.empty, character.face) = (start + 1, true, None);
        }
        let begin = start + run.first;
        let (scale, up) = (f64::from(run.made.scale), f64::from(run.made.up));
        let whole = f64::from(word.width()) * scale;
        // A mark belongs to its letter: the first and last character of each
        // group, and its first and last glyph.
        let mut groups: Vec<(usize, usize, Range<usize>)> = Vec::new();
        let mut done = 0;
        for glyphs in word.glyphs.chunk_by(|a, b| a.first == b.first) {
            let (first, last) = (glyphs[0].first, glyphs[0].first + glyphs[0].count.max(1) - 1);
            let mark = self.characters[begin + first].attached;
            done += glyphs.len();
            match groups.last_mut().filter(|_| mark) {
                Some(group) => (group.1, group.2.end) = (last, done),
                None => groups.push((first, last, done - glyphs.len()..done)),
            }
        }
        for (first, last, range) in groups {
            let edge = |at: Option<usize>| at.and_then(|at| word.edges.get(at)).map_or(0., |edge| f64::from(*edge) * scale);
            let (from, to) = (edge(first.checked_sub(1)), edge(Some(last)));
            let left = if self.characters[start].right { whole - to } else { from };
            for character in &mut self.characters[begin + first + 1..=begin + last] { character.attached = true; }
            let down = word.glyphs[range.clone()].iter().map(|glyph| f64::from(glyph.down)).sum();
            let glyphs: Vec<_> = word.glyphs[range].iter().map(|glyph| (glyph.glyph, f64::from(glyph.x) * scale - left, f64::from(glyph.y) * scale + up)).collect();
            let character = &mut self.characters[begin + first];
            (character.glyph, character.empty, character.face) = (glyphs[0].0, false, run.face.clone());
            character.scale = scale;
            character.shaped = Some((glyphs, to - from));
            character.down = down;
        }
    }

    /// Draw the marks of upright letters together with them.
    fn stack(&mut self, range: Range<usize>) {
        let mut letter = range.start;
        for at in range {
            let mark = &self.characters[at];
            if !mark.attached || at == letter { letter = at; continue; }
            if mark.empty { continue; }
            let (glyph, width, face) = (mark.glyph, mark.width(), mark.face.clone());
            let base = &mut self.characters[letter];
            let whole = base.width();
            // Marks without a width of their own reach back over the letter.
            let left = if width == 0. { whole } else {
                let ink = face.as_ref().and_then(|face| face.font.bounds(glyph)).map_or(width / 2., |ink| (ink[0] + ink[2]) / 2.);
                whole / 2. - ink
            };
            let own = base.glyph;
            base.shaped.get_or_insert_with(|| (vec![(own, 0., 0.)], whole)).0.push((glyph, left, 0.));
            self.clear(at);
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

    /// The characters with a place for `letter-spacing` on their right side.
    /// No gap divides the letters of a word in a script that joins them.
    fn rooms(&self) -> Vec<bool> {
        let mut rooms = vec![true; self.characters.len()];
        if self.spans.iter().all(|span| span.style.text.letter == 0.) { return rooms; }
        let mut before: Option<(usize, Option<Side>)> = None;
        for &at in &self.visual {
            let character = &self.characters[at];
            if character.attached || crate::text::unseen(character.source) { continue; }
            let side = Side::of(character.source);
            if let Some((left, Some(last))) = before { rooms[left] = side.is_none_or(|side| last.apart(side)); }
            before = Some((at, side));
        }
        for at in 1..rooms.len() {
            if self.characters[at].attached { rooms[at] = rooms[at - 1]; }
        }
        rooms
    }

    fn advance(&self, at: usize, room: bool) -> f64 {
        let character = &self.characters[at];
        let style = &self.spans[character.span].style;
        if character.empty { return 0.; }
        // Spacing follows the last mark of a letter.
        let last = character.shaped.is_some() || self.characters.get(at + 1).is_none_or(|next| !next.attached || next.right);
        let spaced = room && last && !(character.attached && character.right);
        let mut advance = if spaced { style.text.letter } else { 0. };
        if character.attached && character.right { return advance; }
        if matches!(character.source, ' ' | '\u{a0}') { advance += style.text.word; }
        // Without vertical metrics, an upright letter takes the font size.
        advance + style.font_size * if character.upright { (character.column.map_or(1., |column| column[0]) + character.down).max(0.) } else { character.width() }
    }
}
