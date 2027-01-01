//! Capital letters of a text for the picture alone. The text keeps its own
//! letters, and each capital knows the place of the one that it stands for.
//! https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-5/#G21180
use crate::text_canonical;
use std::ops::Range;

/// How `font-variant-caps` writes capitals and small letters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Caps {
    #[default]
    Usual,
    Small,
    AllSmall,
    Petite,
    AllPetite,
    Unicase,
    Titling,
    /// Small capitals for the capitals alone, for fonts without the forms of
    /// "unicase".
    Lowered,
}

/// How a font gets the capitals that a text asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Means {
    /// By its own rules, or not at all.
    Own(Caps),
    /// With its usual capitals in a smaller size, in the place of small
    /// letters and of capitals.
    Made { small: bool, large: bool },
}

/// The languages with capitals of their own.
/// https://www.w3.org/TR/css-text-3/#text-transform-mapping
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tongue { #[default] Usual, Turkic, Lithuanian, Greek, Dutch }

impl Tongue {
    pub(crate) fn of(language: Option<crate::text_language::Tag>) -> Self {
        match language.as_ref() {
            Some(b"TRK " | b"AZE " | b"CRT " | b"GAG ") => Self::Turkic,
            Some(b"LTH ") => Self::Lithuanian,
            Some(b"ELL ") => Self::Greek,
            Some(b"NLD ") => Self::Dutch,
            _ => Self::Usual,
        }
    }
}

/// Whether a letter is a capital, with a small letter of its own.
pub(crate) fn capital(character: char) -> bool { character.is_uppercase() && small(character).is_some() }

/// The small letter of a capital, if it is a single one.
pub(crate) fn small(character: char) -> Option<char> {
    let mut all = character.to_lowercase();
    let first = all.next()?;
    // The dot of the Turkish capital does not go away.
    (first != character && (all.next().is_none() || character == '\u{130}')).then_some(if character == '\u{130}' { 'i' } else { first })
}

/// The whole text in capitals, each with the place of its source. A letter can
/// become several, and a mark can go away.
pub(crate) fn upper(text: &[char], tongue: Tongue) -> Vec<(char, usize)> { upper_within(text, 0..text.len(), tongue) }

/// The same for a part of a text. The letters around it count as neighbours.
pub(crate) fn upper_within(text: &[char], range: Range<usize>, tongue: Tongue) -> Vec<(char, usize)> {
    if tongue == Tongue::Greek { return greek(text, range); }
    let mut out = Vec::with_capacity(range.len());
    // A letter with a dot that no mark above it has replaced yet.
    let mut dotted = false;
    for at in range {
        let character = text[at];
        if tongue == Tongue::Lithuanian {
            if character == '\u{307}' && dotted { continue; }
            let class = text_canonical::class(character);
            if class == 0 || class == 230 { dotted = crate::javascript::regexp::soft_dotted(character); }
        }
        match character {
            'i' if tongue == Tongue::Turkic => out.push(('\u{130}', at)),
            _ => out.extend(character.to_uppercase().map(|letter| (letter, at))),
        }
    }
    out
}

/// Capitals of modern Greek have no accents. The two dots stay, and show after
/// a vowel that lost its accent that both are spoken apart. The word for "or"
/// is the only one that keeps its accent.
fn greek(text: &[char], range: Range<usize>) -> Vec<(char, usize)> {
    let letter = |at: Option<usize>| at.and_then(|at| text.get(at)).is_some_and(|character| character.is_alphabetic() || text_canonical::class(*character) != 0);
    let mut out: Vec<(char, usize)> = Vec::with_capacity(range.len());
    let mut accented = false;
    let mut at = range.start;
    while at < range.end {
        let mut end = at + 1;
        while end < range.end && text_canonical::class(text[end]) != 0 { end += 1; }
        let mut parts: Vec<(char, usize)> = (at..end).flat_map(|at| text_canonical::divided(text[at]).into_iter().map(move |part| (part, at))).collect();
        let vowel = matches!(parts[0].0, 'α' | 'ε' | 'η' | 'ι' | 'ο' | 'υ' | 'ω' | 'Α' | 'Ε' | 'Η' | 'Ι' | 'Ο' | 'Υ' | 'Ω');
        if !vowel {
            out.extend((at..end).flat_map(|at| text[at].to_uppercase().map(move |letter| (letter, at))));
            (accented, at) = (false, end);
            continue;
        }
        let accent = |part: char| matches!(part, '\u{300}' | '\u{301}' | '\u{342}');
        let alone = matches!(parts[..], [('η', _), ('\u{301}', _)]) && !letter(at.checked_sub(1)) && !letter(Some(end));
        let had = parts.iter().any(|part| accent(part.0));
        let apart = parts.iter().any(|part| part.0 == '\u{308}');
        // Breathings and the signs of length go away with the accents.
        if !alone { parts.retain(|part| !accent(part.0) && !matches!(part.0, '\u{304}' | '\u{306}' | '\u{313}' | '\u{314}')); }
        if accented && !apart && matches!(parts[0].0, 'ι' | 'υ' | 'Ι' | 'Υ') { parts.insert(1, ('\u{308}', at)); }
        let capitals: Vec<(char, usize)> = parts.into_iter().flat_map(|(part, at)| part.to_uppercase().map(move |letter| (letter, at))).collect();
        match capitals[..] {
            [(first, at), (second, _), ref rest @ ..] if text_canonical::single(&[first, second]).is_some() => {
                out.extend(text_canonical::single(&[first, second]).map(|whole| (whole, at)));
                out.extend(rest);
            }
            _ => out.extend(capitals),
        }
        (accented, at) = (had && !alone && !apart, end);
    }
    out
}

/// Small letters for a part of a text. A sigma at the end of a word has a form
/// of its own, and the dot of an i follows the language.
pub(crate) fn lower_within(text: &[char], range: Range<usize>, tongue: Tongue, out: &mut Vec<(char, usize)>) {
    let kinds = crate::javascript::regexp::CaseProperties::get();
    let cased = |mut all: &mut dyn Iterator<Item = &char>| kinds.is_some_and(|kinds| (&mut all).find(|&&character| !kinds.ignorable(character)).is_some_and(|&character| kinds.cased(character)));
    // The marks on a letter, up to the first one that stands right above it.
    let marks = |at: usize| text[at + 1..].iter().copied().take_while(|&mark| text_canonical::class(mark) != 0);
    let dot = |at: usize| marks(at).find(|&mark| text_canonical::class(mark) == 230 || mark == '\u{307}') == Some('\u{307}');
    let mut dotted = false;
    for at in range {
        let character = text[at];
        // The dot belongs to the letter before it now.
        if character == '\u{307}' && std::mem::take(&mut dotted) { continue; }
        if text_canonical::class(character) == 0 { dotted = false; }
        let accent = || marks(at).any(|mark| text_canonical::class(mark) == 230);
        match (tongue, character) {
            (_, '\u{3a3}') => out.push((if cased(&mut text[..at].iter().rev()) && !cased(&mut text[at + 1..].iter()) { '\u{3c2}' } else { '\u{3c3}' }, at)),
            (Tongue::Turkic, '\u{130}') => out.push(('i', at)),
            (Tongue::Turkic, 'I') => { dotted = dot(at); out.push((if dotted { 'i' } else { '\u{131}' }, at)); }
            // The dot stays below another mark.
            (Tongue::Lithuanian, 'I' | 'J' | '\u{12e}') if accent() => out.extend(character.to_lowercase().chain(['\u{307}']).map(|letter| (letter, at))),
            (Tongue::Lithuanian, '\u{cc}' | '\u{cd}' | '\u{128}') => {
                let mark = match character { '\u{cc}' => '\u{300}', '\u{cd}' => '\u{301}', _ => '\u{303}' };
                out.extend(['i', '\u{307}', mark].map(|letter| (letter, at)));
            }
            _ => out.extend(character.to_lowercase().map(|letter| (letter, at))),
        }
    }
}

/// Write a letter as the first one of a word, and give the place behind what
/// it takes up. Only small letters change.
pub(crate) fn title_at(text: &[char], range: Range<usize>, tongue: Tongue, out: &mut Vec<(char, usize)>) -> usize {
    let (at, character) = (range.start, text[range.start]);
    let class = |at: usize| text_canonical::class(text[at]);
    if !character.is_lowercase() { out.push((character, at)); return at + 1; }
    if tongue == Tongue::Turkic && character == 'i' { out.push(('\u{130}', at)); return at + 1; }
    out.extend(title(character).into_iter().map(|letter| (letter, at)));
    let mut end = at + 1;
    if tongue == Tongue::Lithuanian && crate::javascript::regexp::soft_dotted(character) {
        while end < range.end && !matches!(class(end), 0 | 230) { out.push((text[end], end)); end += 1; }
        if end < range.end && text[end] == '\u{307}' { end += 1; }
    }
    // The two letters of ij are one in Dutch, with their accents.
    if tongue == Tongue::Dutch && matches!(character, 'i' | '\u{ed}') {
        let next = (end..range.end).find(|&at| class(at) == 0).unwrap_or(range.end);
        if next < range.end && text[next] == 'j' {
            out.extend((end..next).map(|at| (text[at], at)).chain([('J', next)]));
            end = next + 1;
        }
    }
    end
}

/// The form of a small letter at the start of a word. Only the first of several
/// letters is large, and the iota below a Greek vowel stays there.
fn title(character: char) -> Vec<char> {
    match character {
        '\u{1c6}' => return vec!['\u{1c5}'],
        '\u{1c9}' => return vec!['\u{1c8}'],
        '\u{1cc}' => return vec!['\u{1cb}'],
        '\u{1f3}' => return vec!['\u{1f2}'],
        // Georgian has no large letters at the start of a word.
        '\u{10d0}'..='\u{10ff}' => return vec![character],
        _ => {}
    }
    const IOTA: char = '\u{345}';
    let mut letters: Vec<char> = character.to_uppercase().collect();
    if letters.len() == 1 || !letters[0].is_uppercase() { return letters; }
    if text_canonical::divided(character).contains(&IOTA) {
        letters.pop();
        letters.push(IOTA);
        return text_canonical::single(&letters).map_or(letters, |whole| vec![whole]);
    }
    letters[..1].iter().copied().chain(letters[1..].iter().flat_map(|letter| letter.to_lowercase())).collect()
}

#[cfg(test)]
#[path = "text_capitals_tests.rs"]
mod tests;
