//! Capital letters of a text for the picture alone. The text keeps its own
//! letters, and each capital knows the place of the one that it stands for.
//! https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-5/#G21180
use crate::text_canonical;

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
pub(crate) enum Tongue { #[default] Usual, Turkic, Lithuanian, Greek }

impl Tongue {
    pub(crate) fn of(language: Option<crate::text_language::Tag>) -> Self {
        match language.as_ref() {
            Some(b"TRK " | b"AZE " | b"CRT " | b"GAG ") => Self::Turkic,
            Some(b"LTH ") => Self::Lithuanian,
            Some(b"ELL ") => Self::Greek,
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
pub(crate) fn upper(text: &[char], tongue: Tongue) -> Vec<(char, usize)> {
    if tongue == Tongue::Greek { return greek(text); }
    let mut out = Vec::with_capacity(text.len());
    // A letter with a dot that no mark above it has replaced yet.
    let mut dotted = false;
    for (at, &character) in text.iter().enumerate() {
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
fn greek(text: &[char]) -> Vec<(char, usize)> {
    let letter = |at: Option<usize>| at.and_then(|at| text.get(at)).is_some_and(|character| character.is_alphabetic() || text_canonical::class(*character) != 0);
    let mut out: Vec<(char, usize)> = Vec::with_capacity(text.len());
    let mut accented = false;
    let mut at = 0;
    while at < text.len() {
        let mut end = at + 1;
        while end < text.len() && text_canonical::class(text[end]) != 0 { end += 1; }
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

#[cfg(test)]
#[path = "text_capitals_tests.rs"]
mod tests;
