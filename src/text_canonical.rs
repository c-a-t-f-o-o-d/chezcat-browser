//! Characters that have the same meaning as others: a letter with its accent
//! can be one character or two, and fonts need not have both.
//! https://www.unicode.org/reports/tr15/
use crate::text_unicode_data::{CANONICAL_PARTS, COMBINING_CLASSES};
use std::sync::OnceLock;

// https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-3/#G56669
const SYLLABLES: u32 = 0xac00;
const LEADS: u32 = 0x1100;
const VOWELS: u32 = 0x1161;
const TAILS: u32 = 0x11a7;

/// The one or two characters that a character stands for.
fn parts(character: char) -> Option<(char, Option<char>)> {
    let code = character as u32;
    if let Some(place) = code.checked_sub(SYLLABLES).filter(|place| *place < 11_172) {
        return Some(match place % 28 {
            0 => (char::from_u32(LEADS + place / 588)?, char::from_u32(VOWELS + place % 588 / 28)),
            tail => (char::from_u32(code - tail)?, char::from_u32(TAILS + tail)),
        });
    }
    let (_, first, second) = CANONICAL_PARTS[CANONICAL_PARTS.binary_search_by_key(&code, |own| own.0).ok()?];
    Some((char::from_u32(first)?, char::from_u32(second).filter(|_| second != 0)))
}

/// The character that stands for two others.
fn whole(first: char, second: char) -> Option<char> {
    static WHOLES: OnceLock<Vec<(u32, u32, u32)>> = OnceLock::new();
    let (one, two) = (first as u32, second as u32);
    if let Some(lead) = one.checked_sub(LEADS).filter(|lead| *lead < 19) {
        return two.checked_sub(VOWELS).filter(|vowel| *vowel < 21).and_then(|vowel| char::from_u32(SYLLABLES + (lead * 21 + vowel) * 28));
    }
    if one.checked_sub(SYLLABLES).is_some_and(|place| place < 11_172 && place % 28 == 0) {
        return two.checked_sub(TAILS).filter(|tail| (1..28).contains(tail)).and_then(|tail| char::from_u32(one + tail));
    }
    let wholes = WHOLES.get_or_init(|| {
        let mut all: Vec<_> = CANONICAL_PARTS.iter().filter(|own| own.2 != 0).map(|&(code, first, second)| (first, second, code)).collect();
        all.sort_unstable();
        all
    });
    wholes.binary_search_by_key(&(one, two), |own| (own.0, own.1)).ok().and_then(|at| char::from_u32(wholes[at].2))
}

/// The place of a mark among others on the same letter. Letters have zero.
pub(crate) fn class(character: char) -> u8 {
    let code = character as u32;
    COMBINING_CLASSES[..COMBINING_CLASSES.partition_point(|range| range.0 <= code)].last().filter(|range| code <= range.1).map_or(0, |range| range.2)
}

/// Letters of Korean syllables that follow others: vowels and last consonants.
fn vowel(character: char) -> bool { matches!(character as u32, 0x1160..=0x11a7 | 0xd7b0..=0xd7c6) }
fn tail(character: char) -> bool { matches!(character as u32, 0x11a8..=0x11ff | 0xd7cb..=0xd7fb) }

/// Whether a character is a mark on the one before it, or goes on with its
/// Korean syllable.
pub(crate) fn follows(before: char, character: char) -> bool {
    let code = character as u32;
    // Most text has neither.
    if code < 0x300 || matches!(code, 0x3100..=0xa66e | 0xac00..=0xd7a3) { return false; }
    let lead = |character: char| matches!(character as u32, 0x1100..=0x115f | 0xa960..=0xa97c);
    let syllable = |open: bool| (before as u32).checked_sub(SYLLABLES).is_some_and(|place| place < 11_172 && (open == (place % 28 == 0)));
    if vowel(character) { return lead(before) || vowel(before) || syllable(true); }
    if tail(character) { return vowel(before) || tail(before) || syllable(true) || syllable(false); }
    lead(character) && lead(before) || class(character) != 0
}

/// Whether normalization keeps the parts of a character, as fonts for its
/// script do.
/// https://www.unicode.org/reports/tr15/#Primary_Exclusion_List_Table
fn apart(character: char) -> bool { matches!(character as u32, 0x958..=0xfb9 | 0x2adc | 0xfb1d..=0xfb4e | 0x1d15e..=0x1d1c0) }

fn divide(character: char, at: usize, has: &dyn Fn(char) -> bool, out: &mut Vec<(char, usize)>) {
    match parts(character) {
        // A character that is another one is only replaced where it is missing.
        Some((_, None)) if has(character) => out.push((character, at)),
        Some((first, second)) => {
            divide(first, at, has, out);
            if let Some(second) = second { divide(second, at, has, out); }
        }
        None => out.push((character, at)),
    }
}

/// The characters that a font draws for a text, each with the place of the
/// first one that it stands for. Nothing if they are the same ones.
pub(crate) fn fitted(text: &[char], has: &dyn Fn(char) -> bool) -> Option<Vec<(char, usize)>> {
    let plain = |character: char| character < '\u{300}' || class(character) == 0 && !vowel(character) && !tail(character);
    if text.iter().all(|&character| plain(character) && has(character)) { return None; }
    let mut all = Vec::with_capacity(text.len() + 4);
    for (at, &character) in text.iter().enumerate() { divide(character, at, has, &mut all); }
    // Marks of one letter have a fixed order.
    for run in all.chunk_by_mut(|a, b| class(a.0) != 0 && class(b.0) != 0) {
        let places: Vec<usize> = run.iter().map(|own| own.1).collect();
        run.sort_by_key(|own| class(own.0));
        for (own, place) in run.iter_mut().zip(places) { own.1 = place; }
    }
    let mut out: Vec<(char, usize)> = Vec::with_capacity(all.len());
    let mut rest = &all[..];
    while let Some(&(mut now, _)) = rest.first() {
        // Some vowels of the scripts of India have parts that are no marks.
        let mut end = 1;
        while end < rest.len() {
            let whole = whole(now, rest[end].0);
            if whole.is_none() && !follows(rest[end - 1].0, rest[end].0) { break; }
            now = whole.unwrap_or(now);
            end += 1;
        }
        join(&rest[..end], has, &mut out);
        rest = &rest[end..];
    }
    rings(&mut out, has);
    let missing = |characters: &mut dyn Iterator<Item = char>| characters.filter(|&character| !has(character)).count();
    if missing(&mut out.iter().map(|own| own.0)) > missing(&mut text.iter().copied()) { return None; }
    (!out.iter().map(|own| own.0).eq(text.iter().copied())).then_some(out)
}

/// The vowel am of Thai and Lao is a ring above the letter and an aa behind it.
/// With a tone mark on the letter, the ring goes below the mark. Without one,
/// the font can divide the vowel by its own rules.
/// https://learn.microsoft.com/en-us/typography/script-development/lao#analyze-characters
fn rings(text: &mut Vec<(char, usize)>, has: &dyn Fn(char) -> bool) {
    for at in (1..text.len()).rev() {
        let (ring, aa) = match text[at].0 { '\u{e33}' => ('\u{e4d}', '\u{e32}'), '\u{eb3}' => ('\u{ecd}', '\u{eb2}'), _ => continue };
        let tones = text[..at].iter().rev().take_while(|own| matches!(own.0, '\u{e47}'..='\u{e4c}' | '\u{e4e}' | '\u{ec8}'..='\u{ecc}')).count();
        if tones == 0 || !has(ring) || !has(aa) { continue; }
        text[at].0 = aa;
        let place = text[at - tones].1;
        text.insert(at - tones, (ring, place));
    }
}

/// Join a letter with as many of its marks as the font has a character for.
/// The steps in between need not be in the font.
fn join(run: &[(char, usize)], has: &dyn Fn(char) -> bool, out: &mut Vec<(char, usize)>) {
    let (letter, at) = run[0];
    let (mut best, mut taken) = (letter, Vec::new());
    let complete = run.iter().all(|own| has(own.0));
    // Without a character for the first mark, a later one can still join.
    for first in 1..run.len() {
        let mut now = letter;
        let mut used = Vec::new();
        // The class of the last mark that stands between the letter and the next.
        let mut between = (first > 1).then(|| class(run[first - 1].0));
        for (index, &(mark, _)) in run.iter().enumerate().skip(first) {
            let own = class(mark);
            let Some(whole) = whole(now, mark).filter(|_| between.is_none_or(|before| before < own)) else {
                between = Some(own);
                continue;
            };
            now = whole;
            used.push(index);
            if has(whole) && !(complete && apart(whole)) { (best, taken) = (whole, used.clone()); }
        }
        if !taken.is_empty() { break; }
    }
    out.push((best, at));
    out.extend(run.iter().enumerate().skip(1).filter(|(index, _)| !taken.contains(index)).map(|(_, own)| *own));
}

/// The one character that stands for a text, if there is one.
pub(crate) fn single(text: &[char]) -> Option<char> {
    match fitted(text, &|_| true)?.as_slice() { [own] => Some(own.0), _ => None }
}

/// The first of the characters that a character stands for.
pub(crate) fn first(character: char) -> Option<char> {
    let mut first = parts(character)?.0;
    while let Some((next, _)) = parts(first) { first = next; }
    Some(first)
}

/// All the characters that a character stands for.
pub(crate) fn divided(character: char) -> Vec<char> {
    let mut out = Vec::new();
    divide(character, 0, &|_| false, &mut out);
    out.into_iter().map(|part| part.0).collect()
}

/// Whether a font can draw a text, also with other characters for the same.
pub(crate) fn drawn(text: &[char], has: &dyn Fn(char) -> bool) -> bool {
    text.iter().all(|&character| has(character)) || fitted(text, has).is_some_and(|text| text.iter().all(|own| has(own.0)))
}

#[cfg(test)]
#[path = "text_canonical_tests.rs"]
mod tests;
