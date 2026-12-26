//! Where words begin.
//! https://www.unicode.org/reports/tr29/tr29-49.html#Word_Boundaries
use crate::text_graphemes::picture;
use crate::text_unicode_data::WORD_CLASSES;

/// Word_Break, in the order of the generated table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word { Other, Return, Feed, Newline, Extend, Joiner, Format, Region, Katakana, Hebrew, Letter, Single, Double, MidNumLet, MidLetter, MidNum, Numeric, ExtendNumLet, Space }

const WORDS: [Word; 19] = {
    use Word::*;
    [Other, Return, Feed, Newline, Extend, Joiner, Format, Region, Katakana, Hebrew, Letter, Single, Double, MidNumLet, MidLetter, MidNum, Numeric, ExtendNumLet, Space]
};

fn find(table: &[(u32, u32, u8)], character: char) -> usize {
    let code = character as u32;
    let at = table.partition_point(|range| range.1 < code);
    table.get(at).filter(|range| range.0 <= code).map_or(0, |range| usize::from(range.2))
}

impl Word {
    fn of(character: char) -> Self { WORDS[find(WORD_CLASSES, character)] }
    fn ignored(self) -> bool { matches!(self, Self::Extend | Self::Format | Self::Joiner) }
    fn line(self) -> bool { matches!(self, Self::Return | Self::Feed | Self::Newline) }
    fn letter(self) -> bool { matches!(self, Self::Letter | Self::Hebrew) }
    fn quote(self) -> bool { matches!(self, Self::MidNumLet | Self::Single) }
}

/// The places at which the parts begin into which the rules for words divide a
/// text. Spaces and signs are parts too.
pub(crate) fn words(text: &[char]) -> Vec<usize> {
    use Word::*;
    let mut starts = Vec::new();
    // The last two characters that count, and whether an odd number of regional
    // letters ends there.
    let (mut before, mut last, mut region) = (None, None, false);
    let mut raw: Option<Word> = None;
    for (at, &character) in text.iter().enumerate() {
        let class = Word::of(character);
        let joins = match raw {
            None => false,
            Some(Return) if class == Feed => true,
            Some(raw) if raw.line() || class.line() => false,
            Some(Joiner) if picture(character) => true,
            Some(Space) if class == Space => true,
            Some(_) if class.ignored() => { raw = Some(class); continue; }
            Some(_) => {
                let next = || text[at + 1..].iter().map(|&next| Word::of(next)).find(|next| !next.ignored()).unwrap_or(Other);
                let (last, before) = (last.unwrap_or(Other), before.unwrap_or(Other));
                last.letter() && (class.letter() || class == Numeric || (class == MidLetter || class.quote()) && next().letter())
                    || (last == MidLetter || last.quote()) && before.letter() && class.letter()
                    || last == Hebrew && (class == Single || class == Double && next() == Hebrew)
                    || last == Double && before == Hebrew && class == Hebrew
                    || last == Numeric && (class == Numeric || class.letter() || (class == MidNum || class.quote()) && next() == Numeric)
                    || (last == MidNum || last.quote()) && before == Numeric && class == Numeric
                    || last == Katakana && class == Katakana
                    || class == ExtendNumLet && (last.letter() || matches!(last, Numeric | Katakana | ExtendNumLet))
                    || last == ExtendNumLet && (class.letter() || matches!(class, Numeric | Katakana))
                    || class == Region && last == Region && region
            }
        };
        if !joins { starts.push(at); }
        region = class == Region && !(region && last == Some(Region));
        (before, last, raw) = (last, Some(class), Some(class));
    }
    starts
}

/// The places at which moving by words stops: before words and signs, at the
/// ends of lines, but not before the spaces between them.
fn stops(text: &[char]) -> impl DoubleEndedIterator<Item = usize> + '_ {
    whole(text).into_iter().filter(|&at| Word::of(text[at]).line() || !text[at].is_whitespace())
}

/// The parts of a text without boundaries inside of a character of the reader,
/// as between a letter of Thai and a vowel sign that has a place of its own.
fn whole(text: &[char]) -> Vec<usize> {
    let mut characters = crate::text_graphemes::starts(text).peekable();
    let mut parts = words(text);
    parts.retain(|&part| {
        while characters.next_if(|&start| start < part).is_some() {}
        characters.peek() == Some(&part)
    });
    parts
}

/// The last stop before a place, or the start of the text.
pub(crate) fn before(text: &[char], place: usize) -> usize { stops(text).rev().find(|&at| at < place).unwrap_or(0) }

/// The first stop behind a place, or the end of the text.
pub(crate) fn after(text: &[char], place: usize) -> usize { stops(text).find(|&at| at > place).unwrap_or(text.len()) }

/// The word, the sign or the spaces at a place. The end of a line belongs to
/// what stands before it.
pub(crate) fn around(text: &[char], place: usize) -> std::ops::Range<usize> {
    let (starts, place) = (whole(text), place.min(text.len()));
    let line = |at: usize| text.get(at).is_none_or(|&character| Word::of(character).line());
    let place = if line(place) && place > 0 && !line(place - 1) { place - 1 } else { place };
    if line(place) { return place..place; }
    let next = starts.partition_point(|&start| start <= place);
    starts[next - 1]..starts.get(next).copied().unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(find: fn(&[char]) -> Vec<usize>, cases: &[&[&str]]) {
        for parts in cases {
            let text: Vec<char> = parts.concat().chars().collect();
            let ends: Vec<usize> = find(&text).into_iter().chain([text.len()]).collect();
            let found: Vec<String> = ends.windows(2).map(|pair| text[pair[0]..pair[1]].iter().collect()).collect();
            assert_eq!(found, *parts, "{parts:?}");
        }
    }

    #[test]
    fn words_keep_letters_and_numbers_with_their_signs() {
        check(words, &[&[], &["can't", " ", "stop"], &["e.g", "."], &["example.com"], &["'", "a", "'"], &["a", ".", ".", "b"], &["a:b", " ", "c", ":"],
            &["3,456.789"], &["3", ",", "x"], &["A3a"], &["a_1", " ", "_"], &["3", ",", ",", "4"], &["a", ",", "b"], &["out", "-", "of"], &["a", "  \u{2003}", "b"],
            &["\u{5d0}'"], &["\u{5d0}\"\u{5d1}"], &["\u{5d0}", "\"", "a"], &["a", "'"], &["\u{30ab}\u{30bf}"], &["\u{65e5}", "\u{6708}"], &["\u{3042}", "\u{3044}"]]);
    }

    #[test]
    fn words_pass_over_marks_and_formats() {
        check(words, &[&["a\u{301}\u{ad}b"], &["a\u{ad}.\u{301}b"], &["\u{301}", "a"], &["\n", "\u{301}", "a"], &["\r\n", "\n", "\r", "\u{2028}"], &["a\u{200d}"],
            &["\u{1f469}\u{200d}\u{1f467}", "\u{1f467}"], &["\u{1f1e9}\u{1f1ea}", "\u{1f1eb}\u{1f1f7}", "\u{1f1ea}"], &["\u{1f1e9}\u{301}\u{1f1ea}", "\u{1f1eb}"],
            &[" \u{301}", " "], &["3\u{301},\u{301}4"], &["a\u{200d}\u{1f525}"]]);
    }

    #[test]
    fn moving_and_choosing_go_by_words() {
        let text: Vec<char> = "He can't,  go\nnow".chars().collect();
        let mut places = vec![0];
        while places[places.len() - 1] < text.len() { places.push(after(&text, places[places.len() - 1])); }
        assert_eq!(places, [0, 3, 8, 11, 13, 14, 17]);
        let mut back = vec![text.len()];
        while back[back.len() - 1] > 0 { back.push(before(&text, back[back.len() - 1])); }
        back.reverse();
        assert_eq!(back, places);
        assert_eq!((before(&text, 5), after(&text, 5)), (3, 8));
        // Inside of a word, on a sign, in spaces, at the ends of lines and of the text.
        for (place, range) in [(4, 3..8), (8, 8..9), (9, 9..11), (13, 11..13), (14, 14..17), (17, 14..17), (99, 14..17)] { assert_eq!(around(&text, place), range, "{place}"); }
        assert_eq!((around(&[], 0), around(&['\n', '\n'], 1), before(&[], 0), after(&[], 0)), (0..0, 1..1, 0, 0));
        assert_eq!(around(&['a', '\r', '\n', 'b'], 2), 2..2);
        // A vowel sign of Thai stays with its letter.
        let thai = ['\u{e19}', '\u{e33}', '\u{e19}'];
        assert_eq!((words(&thai), after(&thai, 0), before(&thai, 2), around(&thai, 1)), (vec![0, 1, 2], 2, 0, 0..2));
    }

    #[test]
    fn the_table_is_in_order() {
        assert!(WORD_CLASSES.windows(2).all(|pair| pair[0].1 < pair[1].0) && WORD_CLASSES.iter().all(|range| range.0 <= range.1 && usize::from(range.2) < WORDS.len()));
    }
}
