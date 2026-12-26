//! Syllables of Korean text that are written with their letters. Modern ones
//! have a character of their own. The old ones get their form from the font.
//! https://learn.microsoft.com/en-us/typography/script-development/hangul
use crate::font::layout::{Feature, Hidden, Slot, Tag};
use Kind::*;

pub(crate) const SCRIPT: Tag = *b"hang";
/// Fillers for a syllable without a first consonant or without a vowel.
const FILLERS: [char; 2] = ['\u{115f}', '\u{1160}'];
/// The features for the first consonants, the vowels and the last consonants.
const FORMS: [(&Tag, u32); 3] = [(b"ljmo", 4), (b"vjmo", 8), (b"tjmo", 16)];
/// The first stage that works across syllables.
const RUN: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind { Lead, Vowel, Tail, Syllable, Tone, Other }

fn kind(character: char) -> Kind {
    match character as u32 {
        0x1100..=0x115f | 0xa960..=0xa97c => Lead,
        0x1160..=0x11a7 | 0xd7b0..=0xd7c6 => Vowel,
        0x11a8..=0x11ff | 0xd7cb..=0xd7fb => Tail,
        0xac00..=0xd7a3 => Syllable,
        0x302e | 0x302f => Tone,
        _ => Other,
    }
}

/// Whether the characters of a cluster are one syllable, which has no places
/// for the caret inside.
pub(crate) fn whole(text: &[char]) -> bool { text.first().is_some_and(|&character| kind(character) != Other) }

/// Whether a text has marks that can stand in front of their syllable.
pub(crate) fn toned(text: &[char]) -> bool { text.iter().any(|&character| kind(character) == Tone) }

/// The features in their stages. Those of all scripts come after the forms.
pub(crate) fn stages(always: u32, ligatures: u32) -> Vec<Vec<Feature>> {
    let mut stages = vec![vec![(*b"rvrn", always)], vec![(*b"locl", always), (*b"ccmp", always)]];
    stages.extend(FORMS.map(|(tag, bit)| vec![(*tag, bit)]));
    stages.push(vec![(*b"rlig", always), (*b"calt", always), (*b"rclt", always), (*b"liga", ligatures), (*b"clig", ligatures)]);
    stages
}

/// The stages with the forms of letters.
pub(crate) fn forms() -> std::ops::Range<usize> { RUN - FORMS.len()..RUN }

/// Divide a run into its syllables. Each glyph has its character in `text`, by
/// the number of its cluster. `ruled` tells whether the font has forms for the
/// letters, and `advance` how much room a glyph takes.
pub(crate) fn arrange(run: &mut Vec<Slot>, text: &[char], ruled: bool, glyph: &dyn Fn(char) -> u16, advance: &dyn Fn(u16) -> f32) {
    let kinds: Vec<Kind> = run.iter().map(|slot| kind(text[slot.cluster])).collect();
    let mut slots = std::mem::take(run).into_iter();
    let (mut start, mut number) = (0, 0);
    while start < kinds.len() {
        let composed = kinds[start] == Syllable;
        let mut end = start + usize::from(composed);
        let mut take = |wanted: Kind| {
            let first = end;
            while kinds.get(end) == Some(&wanted) { end += 1; }
            end - first
        };
        let leads = if composed { 0 } else { take(Lead) };
        let vowels = take(Vowel);
        let tails = take(Tail);
        let tones = take(Tone);
        if end == start {
            run.extend(slots.next());
            start += 1;
            continue;
        }
        let mut own: Vec<Slot> = slots.by_ref().take(end - start).collect();
        let marks = own.split_off(own.len() - tones);
        number += 1;
        if own.is_empty() {
            // A mark without a syllable stands on a circle.
            let circle = glyph('\u{25cc}');
            if circle != 0 { own.push(like(&marks[0], circle)); }
        } else if ruled {
            form(&mut own, text, [leads, vowels, tails], composed, glyph);
        }
        let (front, behind): (Vec<Slot>, Vec<Slot>) = marks.into_iter().partition(|mark| advance(mark.glyph) > 0.0);
        let first = run.len();
        run.extend(front.into_iter().chain(own).chain(behind));
        let cluster = run[first..].iter().map(|slot| slot.cluster).min().unwrap_or(0);
        for slot in &mut run[first..] { (slot.cluster, slot.part.syllable) = (cluster, number); }
        start = end;
    }
}

/// A glyph for the same characters as another one.
fn like(slot: &Slot, glyph: u16) -> Slot {
    let mut own = slot.clone();
    (own.glyph, own.hidden, own.mark) = (glyph, Hidden::No, false);
    own
}

/// Prepare the letters of an old syllable for the features of the font.
fn form(own: &mut Vec<Slot>, text: &[char], mut counts: [usize; 3], composed: bool, glyph: &dyn Fn(char) -> u16) {
    if composed {
        // A modern syllable stays one glyph. With old letters behind it, it
        // is divided again.
        if own.len() == 1 { return; }
        let place = text[own[0].cluster] as u32 - 0xac00;
        let letters = [0x1100 + place / 588, 0x1161 + place % 588 / 28, 0x11a7 + place % 28].map(|code| char::from_u32(code).map_or(0, glyph));
        let parts = if place % 28 == 0 { &letters[..2] } else { &letters[..] };
        if parts.contains(&0) || parts.len() == 3 && counts[1] > 0 { return; }
        let slots: Vec<Slot> = parts.iter().map(|&letter| like(&own[0], letter)).collect();
        own.splice(..1, slots);
        counts = [1, counts[1] + 1, counts[2] + parts.len() - 2];
    }
    for (at, filler) in FILLERS.into_iter().enumerate() {
        let filler = glyph(filler);
        if counts[at] == 0 && filler != 0 {
            let slot = like(&own[0], filler);
            own.insert(if at == 0 { 0 } else { counts[0] }, slot);
            counts[at] = 1;
        }
    }
    let bits = counts.into_iter().zip(FORMS).flat_map(|(count, form)| std::iter::repeat_n(form.1, count));
    for (slot, bit) in own.iter_mut().zip(bits) {
        slot.features |= bit;
        // Fillers in the text take part too.
        slot.hidden = Hidden::No;
    }
}

/// What happens ahead of each stage. The last rules work across syllables.
pub(crate) fn between(stage: usize, run: &mut [Slot]) {
    if stage == RUN { for slot in run { slot.part.syllable = 0; } }
}

#[cfg(test)]
#[path = "text_hangul_tests.rs"]
mod tests;
