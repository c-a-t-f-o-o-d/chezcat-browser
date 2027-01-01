//! Other letters for the picture of a text, as `text-transform` asks for them.
//! The text keeps its own, and every letter knows the place of the one that it
//! stands for.
//! https://www.w3.org/TR/css-text-4/#text-transform-mapping
use crate::css::{Case, TextTransform};
use crate::font_shaping::capitals::{self, Tongue};
use std::ops::Range;

/// Text with one style among the text around it.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub(crate) range: Range<usize>,
    pub(crate) change: TextTransform,
    pub(crate) tongue: Tongue,
    /// Whether the page keeps all of its spaces, which become wide then.
    pub(crate) spaces: bool,
    /// So many digits side by side share the room of one letter.
    pub(crate) digits: u8,
}

/// The letters to show for the parts, in their order, with the places in the
/// text. What stands around the parts decides with them where words begin and
/// end. The case comes first, then the width and the size of kana.
pub(crate) fn changed(text: &[char], parts: &[Part]) -> Vec<(char, usize)> {
    let mut out = Vec::with_capacity(text.len());
    let words = if parts.iter().any(|part| part.change.case == Case::Capitalize) { crate::text_words::words(text) } else { Vec::new() };
    let same = |one: &Part, two: &Part| one.change.case == two.change.case && one.tongue == two.tongue && one.range.end == two.range.start;
    for group in parts.chunk_by(same) {
        let range = group[0].range.start..group[group.len() - 1].range.end;
        let begin = out.len();
        match group[0].change.case {
            Case::Own => out.extend(range.map(|at| (text[at], at))),
            Case::Uppercase => out.extend(capitals::upper_within(text, range, group[0].tongue)),
            Case::Lowercase => capitals::lower_within(text, range, group[0].tongue, &mut out),
            Case::Capitalize => capitalized(text, range, group[0].tongue, &words, &mut out),
        }
        let mut next = begin;
        for part in group {
            let end = next + out[next..].partition_point(|own| own.1 < part.range.end);
            if part.change.wide {
                for letter in &mut out[next..end] {
                    if letter.0 == ' ' && !part.spaces || letter.0.is_ascii_digit() && part.digits > 1 && shares(text, part, letter.1) { continue; }
                    letter.0 = wide(letter.0);
                }
            }
            if part.change.kana { for letter in &mut out[next..end] { letter.0 = full_size(letter.0); } }
            next = end;
        }
    }
    out
}

/// Whether a digit shares its room with others, which are not wide then.
/// https://www.w3.org/TR/css-writing-modes-4/#text-combine-fullwidth
fn shares(text: &[char], part: &Part, at: usize) -> bool {
    let most = usize::from(part.digits);
    let digit = |at: &usize| text[*at].is_ascii_digit();
    let before = (part.range.start..at).rev().take(most).take_while(digit).count();
    let count = before + (at..part.range.end).take(most + 1).take_while(digit).count();
    (2..=most).contains(&count)
}

/// Whether a character is a letter or a number that can begin a word, and not
/// a mark or a sign such as a letter in a circle.
fn begins(character: char) -> bool {
    character.is_alphanumeric() && crate::text_canonical::class(character) == 0 && !crate::bidi::mark(character)
        && !matches!(character, '\u{24b6}'..='\u{24e9}' | '\u{1f130}'..='\u{1f189}')
}

/// Large first letters for the words that begin in a range. Nothing else
/// changes, and a word goes on over the ends of the range.
fn capitalized(text: &[char], range: Range<usize>, tongue: Tongue, words: &[usize], out: &mut Vec<(char, usize)>) {
    let mut next = range.start;
    for index in words.partition_point(|&word| word <= range.start).saturating_sub(1)..words.len() {
        if words[index] >= range.end { break; }
        let end = words.get(index + 1).copied().unwrap_or(text.len());
        let Some(first) = (words[index]..end).find(|&at| begins(text[at])).filter(|first| range.contains(first)) else { continue };
        out.extend((next..first).map(|at| (text[at], at)));
        next = capitals::title_at(text, first..range.end, tongue, out);
    }
    out.extend((next..range.end).map(|at| (text[at], at)));
}

/// The form of a character that is as wide as an ideograph, by the
/// decompositions of Unicode that are marked as wide or narrow.
pub(crate) fn wide(character: char) -> char {
    // From U+FF61 on, without a gap.
    const HALF: &str = "。「」、・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン\u{3099}\u{309a}";
    let shifted = |first: u32, to: u32| char::from_u32(character as u32 - first + to).unwrap_or(character);
    match character {
        ' ' => '\u{3000}',
        '!'..='~' => shifted(0x21, 0xff01),
        '\u{a2}' => '\u{ffe0}', '\u{a3}' => '\u{ffe1}', '\u{ac}' => '\u{ffe2}', '\u{af}' => '\u{ffe3}',
        '\u{a6}' => '\u{ffe4}', '\u{a5}' => '\u{ffe5}', '\u{20a9}' => '\u{ffe6}',
        '\u{2985}' => '\u{ff5f}', '\u{2986}' => '\u{ff60}',
        '\u{ff61}'..='\u{ff9f}' => HALF.chars().nth(character as usize - 0xff61).unwrap_or(character),
        '\u{ffa0}' => '\u{3164}',
        '\u{ffa1}'..='\u{ffbe}' => shifted(0xffa1, 0x3131),
        '\u{ffc2}'..='\u{ffc7}' => shifted(0xffc2, 0x314f),
        '\u{ffca}'..='\u{ffcf}' => shifted(0xffca, 0x3155),
        '\u{ffd2}'..='\u{ffd7}' => shifted(0xffd2, 0x315b),
        '\u{ffda}'..='\u{ffdc}' => shifted(0xffda, 0x3161),
        '\u{ffe8}' => '\u{2502}', '\u{ffe9}'..='\u{ffec}' => shifted(0xffe9, 0x2190), '\u{ffed}' => '\u{25a0}', '\u{ffee}' => '\u{25cb}',
        _ => character,
    }
}

/// The usual kana for a small one.
/// https://www.w3.org/TR/css-text-4/#small-kana
pub(crate) fn full_size(character: char) -> char {
    const SMALL: &str = "ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿｧｨｩｪｫｬｭｮｯ\u{1b132}\u{1b150}\u{1b151}\u{1b152}\u{1b155}\u{1b164}\u{1b165}\u{1b166}\u{1b167}";
    const LARGE: &str = "あいうえおつやゆよわかけアイウエオツヤユヨワカケクシストヌハヒフヘホムラリルレロｱｲｳｴｵﾔﾕﾖﾂこゐゑをコヰヱヲン";
    if !matches!(character, '\u{3041}'..='\u{31ff}' | '\u{ff67}'..='\u{ff6f}' | '\u{1b132}'..='\u{1b167}') { return character; }
    SMALL.chars().zip(LARGE.chars()).find(|pair| pair.0 == character).map_or(character, |pair| pair.1)
}

#[cfg(test)]
#[path = "text_transform_tests.rs"]
mod tests;
