//! Joined forms of Arabic letters, for fonts that have them as characters.
//! The forms of each letter follow each other in the presentation blocks: on
//! its own, at the end, at the begin and in the middle of a word.
//! https://www.unicode.org/versions/latest/core-spec/chapter-9/

/// What the picture of a character becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    Same,
    Joined(char),
    /// Part of the character before it.
    Merged,
}

/// The first form of a letter and how many it has. Letters with two forms
/// join only to the letter before them.
fn forms(letter: char) -> Option<(u32, u8)> {
    // From U+0621 on, in the order of the block that begins at U+FE80.
    const COUNTS: [u8; 26] = [1, 2, 2, 2, 2, 4, 2, 4, 2, 4, 4, 4, 4, 4, 2, 2, 2, 2, 4, 4, 4, 4, 4, 4, 4, 4];
    const MORE: [u8; 10] = [4, 4, 4, 4, 4, 4, 4, 2, 2, 4];
    let code = letter as u32;
    let count = |list: &[u8], at: u32| (list[..at as usize].iter().map(|count| u32::from(*count)).sum::<u32>(), list[at as usize]);
    Some(match code {
        0x621..=0x63a => { let (before, count) = count(&COUNTS, code - 0x621); (0xfe80 + before, count) }
        0x641..=0x64a => { let (before, count) = count(&MORE, code - 0x641); (0xfed1 + before, count) }
        0x671 => (0xfb50, 2),
        0x67e => (0xfb56, 4),
        0x679 => (0xfb66, 4),
        0x686 => (0xfb7a, 4),
        0x688 => (0xfb88, 2),
        0x698 => (0xfb8a, 2),
        0x691 => (0xfb8c, 2),
        0x6a9 => (0xfb8e, 4),
        0x6af => (0xfb92, 4),
        0x6ba => (0xfb9e, 2),
        0x6be => (0xfbaa, 4),
        0x6d2 => (0xfbae, 2),
        0x6cc => (0xfbfc, 4),
        _ => return None,
    })
}

/// Whether a character joins to the one before it and to the one after it.
fn joins(character: char) -> (bool, bool) {
    match character {
        // The extender and the joiner join on both sides.
        '\u{640}' | '\u{200d}' => (true, true),
        _ => match forms(character) { Some((_, 4)) => (true, true), Some((_, 2)) => (true, false), _ => (false, false) },
    }
}

/// The form of every character in reading order.
pub(crate) fn join(text: &[char]) -> Vec<Form> {
    let mut out = vec![Form::Same; text.len()];
    // Marks do not interrupt a word.
    let letters: Vec<usize> = (0..text.len()).filter(|&at| !crate::bidi::mark(text[at])).collect();
    let mut skip = false;
    for (index, &at) in letters.iter().enumerate() {
        if std::mem::take(&mut skip) { continue; }
        let Some((first, count)) = forms(text[at]) else { continue };
        let before = index.checked_sub(1).is_some_and(|before| joins(text[letters[before]]).1 && !matches!(out[letters[before]], Form::Merged)) && joins(text[at]).0;
        let next = letters.get(index + 1).copied();
        // Lam and alef have a picture in common.
        let pair = next.filter(|_| text[at] == '\u{644}').and_then(|next| Some((next, match text[next] {
            '\u{622}' => 0xfef5, '\u{623}' => 0xfef7, '\u{625}' => 0xfef9, '\u{627}' => 0xfefb, _ => return None,
        })));
        if let Some((next, first)) = pair {
            out[at] = Form::Joined(char::from_u32(first + u32::from(before)).unwrap_or(text[at]));
            out[next] = Form::Merged;
            skip = true;
            continue;
        }
        let after = count == 4 && next.is_some_and(|next| joins(text[next]).0);
        let form = u32::from(before) + 2 * u32::from(after);
        out[at] = Form::Joined(char::from_u32(first + form).unwrap_or(text[at]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(text: &str) -> Vec<u32> {
        join(&text.chars().collect::<Vec<_>>()).into_iter().map(|form| match form { Form::Same => 0, Form::Merged => 1, Form::Joined(c) => c as u32 }).collect()
    }

    #[test]
    fn joining_selects_forms_by_the_neighbors() {
        // Beh on its own, and at the begin, in the middle and at the end.
        assert_eq!(codes("\u{628}"), [0xfe8f]);
        assert_eq!(codes("\u{628}\u{628}\u{628}"), [0xfe91, 0xfe92, 0xfe90]);
        // Alef and dal do not join to what follows.
        assert_eq!(codes("\u{628}\u{627}\u{628}\u{62f}\u{628}"), [0xfe91, 0xfe8e, 0xfe91, 0xfeaa, 0xfe8f]);
        assert_eq!(codes("\u{628} \u{628}a\u{628}\u{621}\u{628}"), [0xfe8f, 0, 0xfe8f, 0, 0xfe8f, 0xfe80, 0xfe8f]);
        // The last letters of both blocks have the expected places.
        assert_eq!(codes("\u{63a}"), [0xfecd]);
        assert_eq!(codes("\u{641}"), [0xfed1]);
        assert_eq!(codes("\u{64a}"), [0xfef1]);
        assert_eq!(codes("\u{633}\u{6cc}\u{628}"), [0xfeb3, 0xfbff, 0xfe90]);
    }

    #[test]
    fn joining_handles_marks_joiners_and_lam_with_alef() {
        assert_eq!(codes("\u{628}\u{64e}\u{628}"), [0xfe91, 0, 0xfe90]);
        assert_eq!(codes("\u{628}\u{200d}"), [0xfe91, 0]);
        assert_eq!(codes("\u{628}\u{200c}\u{628}"), [0xfe8f, 0, 0xfe8f]);
        assert_eq!(codes("\u{640}\u{628}"), [0, 0xfe90]);
        assert_eq!(codes("\u{644}\u{627}"), [0xfefb, 1]);
        assert_eq!(codes("\u{628}\u{644}\u{64e}\u{623}\u{628}"), [0xfe91, 0xfef8, 0, 1, 0xfe8f]);
        assert_eq!(codes("abc"), [0, 0, 0]);
    }
}
