//! The order, forms and orientation of the characters of a text element.
//! https://www.w3.org/TR/css-writing-modes-4/
use super::text::Build;
use super::text_style::{Flow, Order, Orientation, TextStyle};
use crate::bidi::{self, control::*};
use crate::text_joining::{join, Form};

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
            self.forms();
        }
        for at in 0..self.characters.len() { self.characters[at].advance = self.advance(at); }
    }

    fn forms(&mut self) {
        let sources: Vec<char> = self.characters.iter().map(|character| character.source).collect();
        let mut lam = None;
        for (at, form) in join(&sources).into_iter().enumerate() {
            if self.characters[at].upright { continue; }
            match form {
                Form::Joined(form @ '\u{fef5}'..='\u{fefc}') => {
                    lam = Some((at, self.show(at, form)));
                    if lam == Some((at, false)) {
                        // The begin or middle form, from the end of its own.
                        self.show(at, if form as u32 % 2 == 1 { '\u{fedf}' } else { '\u{fee0}' });
                    }
                }
                Form::Joined(form) => { self.show(at, form); }
                Form::Merged if lam.is_some_and(|(_, common)| common) => {
                    self.clear(at);
                    self.characters[at].attached = true;
                }
                Form::Merged => {
                    self.show(at, match sources[at] { '\u{622}' => '\u{fe82}', '\u{623}' => '\u{fe84}', '\u{625}' => '\u{fe88}', _ => '\u{fe8e}' });
                }
                Form::Same if self.characters[at].right => { self.show(at, bidi::mirrored(sources[at])); }
                Form::Same => {}
            }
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
        let last = self.characters.get(at + 1).is_none_or(|next| !next.attached || next.right);
        let mut advance = if last && !(character.attached && character.right) { style.text.letter } else { 0. };
        if character.attached && character.right { return advance; }
        if matches!(character.source, ' ' | '\u{a0}') { advance += style.text.word; }
        advance + style.font_size * if character.upright && !character.attached { 1. } else { character.width() }
    }
}
