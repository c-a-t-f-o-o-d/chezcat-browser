//! What a reader takes for one character.
//! https://www.unicode.org/reports/tr29/tr29-49.html#Grapheme_Cluster_Boundary_Rules
use crate::text_unicode_data::GRAPHEME_CLASSES;
use Class::*;

/// Grapheme_Cluster_Break, together with the parts of Indic_Conjunct_Break
/// and Extended_Pictographic that the rules ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Other, Return, Feed, Control, Joiner, Region, Prepend, Spacing,
    /// Marks inside of a conjunct, and those that end one.
    Extend, ExtendAlone,
    Linker,
    /// Letters that join the next consonant, but no letter before them.
    LinkLetter, Consonant, Picture,
    Lead, Vowel, Tail, LeadVowel, Whole,
}

/// In the order of the generated table.
const CLASSES: [Class; 19] = [Other, Return, Feed, Control, Joiner, Region, Prepend, Spacing, Extend, ExtendAlone, Linker, LinkLetter, Consonant,
    Picture, Lead, Vowel, Tail, LeadVowel, Whole];

fn class(character: char) -> Class {
    let code = character as u32;
    match code {
        0x20..=0x7e => return Other,
        0xac00..=0xd7a3 => return if (code - 0xac00) % 28 == 0 { LeadVowel } else { Whole },
        _ => {}
    }
    let at = GRAPHEME_CLASSES.partition_point(|range| range.1 < code);
    GRAPHEME_CLASSES.get(at).filter(|range| range.0 <= code).map_or(Other, |range| CLASSES[usize::from(range.2)])
}

/// Whether a character is Extended_Pictographic.
pub(crate) fn picture(character: char) -> bool { class(character) == Picture }

/// Whether a character goes on with every letter before it.
pub(crate) fn goes_with(character: char) -> bool { matches!(class(character), Extend | ExtendAlone | Linker | Joiner | Spacing) }

/// Finds the boundaries of a text from its start.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Boundaries {
    last: Option<Class>,
    /// A linker and only marks of conjuncts behind it.
    linked: bool,
    /// A picture and only marks behind it, and then also a joiner.
    picture: bool,
    joined: bool,
    /// An odd number of regional letters.
    region: bool,
}

impl Boundaries {
    /// Whether a new character of the reader starts here.
    pub(crate) fn starts(&mut self, character: char) -> bool {
        let class = class(character);
        let joins = self.last.is_some_and(|last| self.joins(last, class));
        self.linked = matches!(class, Linker | LinkLetter) || self.linked && matches!(class, Extend | Joiner);
        self.joined = self.picture && class == Joiner;
        self.picture = class == Picture || self.picture && matches!(class, Extend | ExtendAlone | Linker);
        self.region = class == Region && !(self.region && self.last == Some(Region));
        self.last = Some(class);
        !joins
    }

    fn joins(&self, last: Class, next: Class) -> bool {
        match (last, next) {
            (Return, Feed) => true,
            (Return | Feed | Control, _) | (_, Return | Feed | Control) => false,
            (Lead, Lead | Vowel | LeadVowel | Whole) | (LeadVowel | Vowel, Vowel | Tail) | (Whole | Tail, Tail) => true,
            (_, Extend | ExtendAlone | Linker | Joiner | Spacing) | (Prepend, _) => true,
            (_, Consonant) => self.linked,
            (_, Picture) => self.joined,
            (Region, Region) => self.region,
            _ => false,
        }
    }
}

/// The places at which a character of the reader starts.
pub(crate) fn starts(text: &[char]) -> impl Iterator<Item = usize> + '_ {
    let mut state = Boundaries::default();
    text.iter().enumerate().filter_map(move |(at, &character)| state.starts(character).then_some(at))
}

/// The nearest edge of a character of the reader, in text whose code points all
/// have the same width.
pub(crate) fn nearest(text: &[char], width: i32, x: i32) -> usize {
    let edge = |at: usize| i32::try_from(at).unwrap_or(i32::MAX).saturating_mul(width);
    let ends = starts(text).skip(1).chain([text.len()]);
    let (mut start, mut found) = (0, 0);
    for end in ends {
        if x < edge(start).saturating_add((edge(end) - edge(start)) / 2) { break; }
        (start, found) = (end, end);
    }
    found
}

/// A place at or before this one where a character of the reader starts
/// whatever stands further in front, so that long texts are not read again.
fn certain(text: &[char], place: usize) -> usize {
    (1..=place.min(text.len())).rev().find(|&at| text.get(at).is_some_and(|&next| class(next) == Other) && class(text[at - 1]) != Prepend).unwrap_or(0)
}

/// The last start before a place.
pub(crate) fn before(text: &[char], place: usize) -> usize {
    let place = place.min(text.len());
    let first = certain(text, place.saturating_sub(1));
    starts(&text[first..place]).last().map_or(first, |at| first + at)
}

/// The first start behind a place, or the end.
pub(crate) fn after(text: &[char], place: usize) -> usize {
    let first = certain(text, place);
    starts(&text[first..]).map(|at| first + at).find(|&at| at > place).unwrap_or(text.len())
}

/// The start of the character of the reader that holds a place.
pub(crate) fn floor(text: &[char], place: usize) -> usize {
    if place < text.len() { before(text, place + 1) } else { text.len() }
}

/// Whether a character goes on with the end of the text before it.
pub(crate) fn goes_on(before: &str, next: char) -> bool {
    let mut end: Vec<char> = Vec::new();
    for character in before.chars().rev() {
        end.push(character);
        if class(character) == Other { break; }
    }
    end.reverse();
    let mut state = Boundaries::default();
    for &character in &end { state.starts(character); }
    !end.is_empty() && !state.starts(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_found_from_the_middle_of_a_text() {
        let text: Vec<char> = "\u{1f1e9}\u{1f1ea}\u{1f1eb}\u{1f1f7}xe\u{301}\u{600}1\u{915}\u{94d}\u{937} \u{1100}\u{1161}\r\n\u{1f469}\u{200d}\u{1f467}".chars().collect();
        let all: Vec<usize> = starts(&text).collect();
        for place in 0..=text.len() {
            assert_eq!(before(&text, place), all.iter().copied().filter(|&at| at < place).last().unwrap_or(0), "before {place}");
            assert_eq!(after(&text, place), all.iter().copied().find(|&at| at > place).unwrap_or(text.len()), "after {place}");
            assert_eq!(floor(&text, place), if place == text.len() { place } else { all.iter().copied().filter(|&at| at <= place).last().unwrap() }, "floor {place}");
            let front: String = text[..place].iter().collect();
            if let Some(&next) = text.get(place).filter(|_| place > 0) { assert_eq!(goes_on(&front, next), !all.contains(&place), "goes on {place}"); }
        }
        assert_eq!((before(&[], 0), after(&[], 0), floor(&[], 3), goes_on("", '\u{301}')), (0, 0, 0, false));
        // Many letters behind a place are not read.
        let long = vec!['x'; 32_768];
        assert_eq!((before(&long, 32_768), after(&long, 32_767), certain(&long, 20_000)), (32_767, 32_768, 20_000));
    }

    #[test]
    fn a_place_in_even_text_goes_to_the_nearest_edge_of_a_whole_character() {
        // A letter, one with an accent, and a flag, with 10 pixels for each
        // code point.
        let text: Vec<char> = "ae\u{301}\u{1f1e9}\u{1f1ea}".chars().collect();
        assert_eq!([-9, 0, 4, 5, 19, 20, 39, 40, 50, i32::MAX].map(|x| nearest(&text, 10, x)), [0, 0, 0, 1, 1, 3, 3, 5, 5, 5]);
        assert_eq!((nearest(&[], 10, 7), nearest(&text, i32::MAX, 9)), (0, 0));
    }

    fn split(text: &str) -> Vec<String> {
        let text: Vec<char> = text.chars().collect();
        let ends: Vec<usize> = starts(&text).chain([text.len()]).collect();
        ends.windows(2).map(|pair| text[pair[0]..pair[1]].iter().collect()).collect()
    }

    fn check(cases: &[&[&str]]) {
        for parts in cases { assert_eq!(split(&parts.concat()), *parts, "{parts:?}"); }
    }

    #[test]
    fn letters_keep_their_marks() {
        check(&[&[], &["a", "b"], &["e\u{301}\u{323}", "x"], &["\u{301}", "a"], &["a\u{200d}", "b"], &["a\u{200c}", "b"],
            // Signs with room of their own, and what stands in front of a number.
            &["\u{b95}\u{bbf}", "\u{b95}"], &["\u{e01}\u{e33}"], &["\u{600}1", "2"], &["\u{1019}", "\u{102c}"]]);
    }

    #[test]
    fn controls_stand_alone() {
        check(&[&["a", "\r\n", "\u{301}"], &["\n", "\r", "a"], &["\u{600}", "\n"], &["\u{200b}", "\u{301}"], &["\t", "\t"]]);
    }

    #[test]
    fn hangul_syllables_stay_whole() {
        check(&[&["\u{1100}\u{1161}\u{11a8}", "\u{1100}"], &["\u{ac00}\u{11a8}", "\u{ac01}"], &["\u{ac01}\u{11a8}"], &["\u{1100}\u{ac00}"], &["\u{ac01}", "\u{1161}"], &["\u{11a8}", "\u{1161}"], &["\u{1100}\u{1100}\u{1161}"]]);
    }

    #[test]
    fn conjuncts_stay_whole() {
        check(&[&["\u{915}\u{94d}\u{937}", "\u{915}"], &["\u{915}\u{94d}\u{200d}\u{937}"], &["\u{915}\u{94d}\u{93c}\u{937}"], &["\u{915}\u{94d}\u{924}\u{94d}\u{930}\u{93f}"],
            // The linker alone counts, whatever stands before it.
            &["a\u{94d}\u{915}"], &["\u{915}\u{94d}", "a"], &["\u{915}\u{94d}\u{200c}", "\u{937}"], &["\u{915}\u{93f}", "\u{937}"],
            &["\u{915}", "\u{1cf5}\u{915}", "\u{915}"], &["\u{1cf5}", "a"]]);
    }

    #[test]
    fn pictures_and_flags_stay_whole() {
        check(&[&["\u{1f469}\u{200d}\u{1f469}\u{200d}\u{1f467}", "\u{1f467}"], &["\u{1f44d}\u{1f3fd}", "a"], &["\u{2764}\u{fe0f}\u{200d}\u{1f525}"],
            &["a\u{200d}", "\u{1f525}"], &["\u{1f525}\u{200d}\u{301}", "\u{1f525}"], &["1\u{fe0f}\u{20e3}"],
            &["\u{1f1e9}\u{1f1ea}", "\u{1f1eb}\u{1f1f7}", "\u{1f1ea}"], &["\u{1f1e9}\u{301}", "\u{1f1ea}\u{1f1eb}"], &["a", "\u{1f1e9}\u{1f1ea}"]]);
    }

    #[test]
    fn the_table_is_in_order() {
        assert!(GRAPHEME_CLASSES.windows(2).all(|pair| pair[0].1 < pair[1].0) && GRAPHEME_CLASSES.iter().all(|range| range.0 <= range.1 && usize::from(range.2) < CLASSES.len()));
    }
}
