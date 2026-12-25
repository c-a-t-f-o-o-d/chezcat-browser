//! The clusters of Myanmar text and the order of their glyphs. This model
//! changes the order before the font forms anything.
//! https://learn.microsoft.com/en-us/typography/script-development/myanmar
use crate::font::layout::{Feature, Hidden, Slot, Tag};
use Class::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Consonants and vowels with a letter of their own.
    Letter,
    /// Digits and general characters that can carry signs.
    Carrier,
    Selector, Halant, Asat,
    MedialYa, MedialRa, MedialWa, MedialHa,
    VowelFront, VowelAbove, VowelBelow, VowelAfter,
    Anusvara, DotBelow, Tone, Visarga,
    Joiner, Other,
}

/// The first stage of rules that work across clusters.
const RUN: usize = 7;
const MAX_CLUSTER: usize = 31;

fn class(character: char) -> Class {
    match character as u32 {
        0x1000..=0x102a | 0x103f | 0x104e | 0x1050..=0x1055 | 0x105a..=0x105d | 0x1061 | 0x1065 | 0x1066 | 0x106e..=0x1070 | 0x1075..=0x1081 | 0x108e
            | 0xaa60..=0xaa6f | 0xaa71..=0xaa76 | 0xaa7a => Letter,
        0x1041..=0x1049 | 0x1090..=0x1099 | 0xa0 | 0xd7 | 0x2012..=0x2015 | 0x2022 | 0x25cc | 0x25fb..=0x25fe => Carrier,
        0xfe00..=0xfe0f => Selector,
        0x1039 => Halant,
        0x103a => Asat,
        0x103b | 0x105e | 0x105f => MedialYa,
        0x103c => MedialRa,
        0x103d | 0x1082 => MedialWa,
        0x103e | 0x1060 => MedialHa,
        0x1031 | 0x1084 => VowelFront,
        0x102d | 0x102e | 0x1033..=0x1035 | 0x1071..=0x1074 | 0x1085 | 0x1086 | 0x109d => VowelAbove,
        0x102f | 0x1030 | 0x1058 | 0x1059 => VowelBelow,
        0x102b | 0x102c | 0x1056 | 0x1057 | 0x1062 | 0x1067 | 0x1068 | 0x1083 => VowelAfter,
        0x1032 | 0x1036 => Anusvara,
        0x1037 => DotBelow,
        0x1063 | 0x1064 | 0x1069..=0x106d | 0xaa7b => Tone,
        0x1038 | 0x1087..=0x108d | 0x108f | 0x109a..=0x109c => Visarga,
        0x200c | 0x200d => Joiner,
        _ => Other,
    }
}

/// Whether the text begins with a nga, ra or mon nga that stands above the
/// letter after it.
fn kinzi(text: &[char]) -> bool { matches!(text, ['\u{1004}' | '\u{101b}' | '\u{105a}', '\u{103a}', '\u{1039}', ..]) }

struct Reader<'a> { text: &'a [char], at: usize }

impl Reader<'_> {
    fn take(&mut self, wanted: Class) -> bool {
        let found = self.at < MAX_CLUSTER && self.text.get(self.at).is_some_and(|&character| class(character) == wanted);
        self.at += usize::from(found);
        found
    }
    fn all(&mut self, wanted: Class) { while self.take(wanted) {} }
    fn dot(&mut self) { if self.take(DotBelow) { self.take(Asat); } }

    fn signs(&mut self) {
        self.all(Asat);
        if self.take(MedialYa) { self.take(Asat); }
        self.take(MedialRa);
        let wa = self.take(MedialWa);
        let asat = wa && self.take(Asat);
        if !asat && self.take(MedialHa) { self.take(Asat); }
        for class in [VowelFront, VowelAbove, VowelBelow, Anusvara] { self.all(class); }
        self.dot();
        while self.take(VowelAfter) {
            self.take(MedialHa);
            for class in [Asat, VowelAbove, Anusvara] { self.all(class); }
            self.dot();
        }
        while self.take(Tone) {
            if self.take(Asat) { self.take(Anusvara); } else { self.take(Anusvara); self.dot(); self.take(Asat); }
        }
        self.all(Visarga);
        self.take(Joiner);
    }
}

/// The end of the cluster at the start of a text, and the place where a circle
/// stands for its letter if there is none.
fn cluster(text: &[char]) -> (usize, Option<usize>) {
    let first = if kinzi(text) { 3 } else { 0 };
    let mut read = Reader { text, at: first };
    if !read.take(Letter) && !read.take(Carrier) {
        return match text.first().map(|&character| class(character)) {
            _ if first > 0 => (first, Some(first)),
            None => (0, None),
            Some(Joiner | Selector | Other) => (1, None),
            Some(_) => (1, Some(0)),
        };
    }
    read.take(Selector);
    while read.take(Halant) {
        // Without a letter behind it, the halant ends the cluster.
        if !read.take(Letter) { return (read.at, None); }
        read.take(Selector);
    }
    read.signs();
    (read.at, None)
}

/// The features in their stages. `ligatures` are the bits of the glyphs that
/// can become one for looks.
pub(crate) fn stages(always: u32, ligatures: u32) -> Vec<Vec<Feature>> {
    let every = |tags: &[&Tag]| tags.iter().map(|tag| (**tag, always)).collect::<Vec<_>>();
    vec![
        every(&[b"rvrn"]), every(&[b"locl"]), every(&[b"ccmp"]), every(&[b"rphf"]), every(&[b"pref"]), every(&[b"blwf"]), every(&[b"pstf"]),
        every(&[b"pres", b"abvs", b"blws", b"psts", b"calt", b"rclt", b"rlig"]).into_iter().chain([(*b"liga", ligatures), (*b"clig", ligatures)]).collect(),
    ]
}

/// Divide a run into its clusters and put their glyphs in order. Each glyph
/// has its character in `text`, by the number of its cluster.
pub(crate) fn arrange(run: &mut Vec<Slot>, text: &[char], glyph: &dyn Fn(char) -> u16) {
    let shown: Vec<char> = run.iter().map(|slot| text[slot.cluster]).collect();
    let circle = glyph('\u{25cc}');
    let mut slots = std::mem::take(run).into_iter();
    let (mut start, mut number) = (0, 0);
    while start < shown.len() {
        let own = &shown[start..];
        let (length, broken) = cluster(own);
        let mut letters: Vec<(Slot, Class)> = slots.by_ref().take(length).zip(own.iter().map(|&character| class(character))).collect();
        for (slot, _) in letters.iter_mut().filter(|letter| letter.1 == Joiner) { slot.hidden = Hidden::Barrier; }
        if let Some(at) = broken.filter(|_| circle != 0) {
            let mut slot = letters[0].0.clone();
            (slot.glyph, slot.hidden, slot.mark) = (circle, Hidden::No, false);
            letters.insert(at, (slot, Carrier));
        }
        if kinzi(own) && letters.len() > 3 {
            // It stands above the letter after it, and behind it in the order.
            let end = 4 + usize::from(letters.get(4).is_some_and(|letter| letter.1 == Selector));
            letters[..end].rotate_left(3);
        }
        for at in 1..letters.len() {
            if letters[at].1 != Anusvara { continue; }
            let before = letters[..at].iter().rev().take_while(|letter| letter.1 == VowelBelow).count();
            letters[at - before..=at].rotate_right(1);
        }
        // The vowels in front come first, then the medial ra.
        letters.sort_by_key(|letter| match letter.1 { VowelFront => 0, MedialRa => 1, _ => 2 });
        number += 1;
        let cluster = letters.iter().map(|letter| letter.0.cluster).min().unwrap_or(0);
        run.extend(letters.into_iter().map(|(mut slot, _)| {
            (slot.cluster, slot.part.syllable) = (cluster, number);
            slot
        }));
        start += length;
    }
}

/// What happens ahead of each stage. The last rules work across clusters.
pub(crate) fn between(stage: usize, run: &mut [Slot]) {
    if stage == RUN { for slot in run { slot.part.syllable = 0; } }
}

#[cfg(test)]
#[path = "text_myanmar_tests.rs"]
mod tests;
