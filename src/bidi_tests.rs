use super::*;

/// Capital letters stand for Hebrew letters, `%` digits for Arabic ones.
fn text(source: &str) -> Vec<char> {
    let mut out = Vec::new();
    let mut arabic = false;
    for c in source.chars() {
        out.push(match c {
            '~' => { arabic = true; continue }
            'A'..='Z' if arabic => char::from_u32(0x627 + (c as u32 - 'A' as u32)).unwrap(),
            'A'..='Z' => char::from_u32(0x5d0 + (c as u32 - 'A' as u32)).unwrap(),
            c => c,
        });
        arabic = false;
    }
    out
}

/// The visual line, written with the same letters.
fn line(source: &str, base: Option<bool>) -> String {
    let chars = text(source);
    let shown: Vec<char> = source.chars().filter(|c| *c != '~').collect();
    let levels = levels(&chars, base);
    assert_eq!(levels.len(), chars.len());
    order(&levels).into_iter().filter(|&at| !ignorable(chars[at])).map(|at| shown[at]).collect()
}

#[test]
fn bidi_orders_words_numbers_and_punctuation() {
    for (source, left, right) in [
        ("abc def", "abc def", "abc def"),
        ("ABC DEF", "FED CBA", "FED CBA"),
        ("abc DEF ghi", "abc FED ghi", "ghi FED abc"),
        ("ABC def GHI", "CBA def IHG", "IHG def CBA"),
        // A neutral between equal directions follows them, and others the line.
        ("ABC, DEF.", "FED ,CBA.", ".FED ,CBA"),
        ("abc DEF!", "abc FED!", "!FED abc"),
        // Digits keep their order inside right-to-left text.
        ("ABC 123 DEF", "FED 123 CBA", "FED 123 CBA"),
        ("ABC 1,234.5 D", "D 1,234.5 CBA", "D 1,234.5 CBA"),
        ("A 12 34 B", "B 34 12 A", "B 34 12 A"),
        // Digits follow left-to-right letters.
        ("abc 12 DEF", "abc 12 FED", "FED abc 12"),
        ("A $5 B", "B $5 A", "B $5 A"),
        ("A 5% B", "B 5% A", "B 5% A"),
        ("A -5 B", "B 5- A", "B 5- A"),
        ("A 1-2 B", "B 1-2 A", "B 1-2 A"),
        // After an Arabic letter the digits are Arabic, and signs separate.
        ("~A 1-2 B", "B 2-1 A", "B 2-1 A"),
        ("~A 1,2 B", "B 1,2 A", "B 1,2 A"),
    ] {
        assert_eq!(line(source, Some(false)), left, "{source} in a left-to-right line");
        assert_eq!(line(source, Some(true)), right, "{source} in a right-to-left line");
    }
}

#[test]
fn bidi_base_follows_the_first_strong_character() {
    assert_eq!(line("ABC def.", None), ".def CBA");
    assert_eq!(line("abc DEF.", None), "abc FED.");
    assert_eq!(line("12 - ABC def", None), "def CBA - 12");
    assert_eq!(line("\u{2067}ABC\u{2069} def GHI.", None), "CBA def IHG.");
    assert_eq!((levels(&text("..."), None), levels(&[], None)), (vec![0; 3], Vec::new()));
}

#[test]
fn bidi_brackets_follow_their_content_and_surroundings() {
    assert_eq!(line("A (b) C", Some(true)), "C (b) A".replace('(', "\u{1}").replace(')', "(").replace('\u{1}', ")"));
    assert_eq!(line("ab (CD) ef", Some(false)), "ab (DC) ef");
    assert_eq!(line("AB (cd) ef", Some(true)), "ef )cd( BA");
    // The content differs from the line, and so does the text before.
    assert_eq!(line("AB (CD) ef", Some(false)), ")DC( BA ef");
    assert_eq!(line("ab [CD ef] G", Some(false)), "ab [DC ef] G");
    // Without a pair the character is an ordinary neutral.
    assert_eq!(line("ab CD) EF", Some(false)), "ab FE )DC");
    assert_eq!(line("ab CD)", Some(false)), "ab DC)");
    assert_eq!((mirrored('('), mirrored(']'), mirrored('<'), mirrored('a')), (')', '[', '>', 'a'));
}

#[test]
fn bidi_formatting_characters_embed_override_and_isolate() {
    assert_eq!(line("ab \u{202b}CD ef\u{202c} gh", Some(false)), "ab ef DC gh");
    assert_eq!(line("ab \u{202e}cd ef\u{202c} gh", Some(false)), "ab fe dc gh");
    assert_eq!(line("AB \u{202d}CD\u{202c} EF", Some(true)), "FE CD BA");
    // An isolate is one neutral for its surroundings.
    assert_eq!(line("ab CD, 12", Some(false)), "ab 12 ,DC");
    assert_eq!(line("ab \u{2067}CD\u{2069}, 12", Some(false)), "ab DC, 12");
    assert_eq!(line("ab \u{2068}CD ef\u{2069} gh", Some(false)), "ab ef DC gh");
    assert_eq!(line("ab \u{2068}cd EF\u{2069} gh", Some(false)), "ab cd FE gh");
    assert_eq!(line("A \u{2066}b C\u{2069} D", Some(true)), "D b C A");
    // Ends without a begin and begins without an end do no harm.
    assert_eq!(line("ab\u{202c}\u{2069} CD", Some(false)), "ab DC");
    assert_eq!(line("ab \u{2067}CD ef", Some(false)), "ab ef DC");
}

#[test]
fn bidi_marks_stay_with_their_letter_and_ends_with_the_line() {
    // The mark follows its letter from the right.
    let chars = ['\u{5d0}', '\u{5b8}', '\u{5d1}', 'x', '\u{301}'];
    assert_eq!(levels(&chars, Some(false)), [1, 1, 1, 0, 0]);
    assert_eq!(levels(&['a', '\u{5d0}', ' ', ' '], Some(false)), [0, 1, 0, 0]);
    assert_eq!(levels(&['\u{5d0}', 'a', ' '], Some(true)), [1, 2, 1]);
    assert_eq!(levels(&['a', '\t', '\u{5d0}'], Some(true)), [2, 1, 1]);
    assert!(mark('\u{5b8}') && !mark('a') && ignorable('\u{200d}') && !ignorable(' '));
    assert!(needed(&['\u{5d0}']) && needed(&[control::RLO]) && !needed(&['a', '\u{4e2d}', '(', '1']));
}

#[test]
fn bidi_depth_and_length_are_bounded() {
    let deep: Vec<char> = std::iter::repeat_n(control::RLE, 100).chain(std::iter::repeat_n(control::LRI, 100)).chain(['a', '\u{5d0}']).chain(std::iter::repeat_n(control::PDI, 200)).collect();
    assert!(levels(&deep, None).iter().all(|level| *level <= MAX_LEVEL + 1));
    let begun = std::time::Instant::now();
    let brackets: Vec<char> = (0..40_000).map(|at| ['(', '\u{5d0}', ')', 'b', '['][at % 5]).collect();
    let line = order(&levels(&brackets, Some(true)));
    assert_eq!(line.len(), 40_000);
    let nested: Vec<char> = (0..40_000).map(|at| if at % 2 == 0 { control::LRE } else { 'a' }).collect();
    assert_eq!(order(&levels(&nested, None)).len(), 40_000);
    let isolates: Vec<char> = std::iter::repeat_n(control::FSI, 40_000).chain(['a', '\u{5d0}']).collect();
    assert_eq!(order(&levels(&isolates, None)).len(), 40_002);
    assert!(begun.elapsed().as_secs() < 10);
}

#[test]
fn bidi_classes_are_those_of_unicode() {
    for (character, expected) in [
        ('a', L), ('\u{e4}', L), ('\u{915}', L), ('\u{4e00}', L), ('\u{2488}', EN), ('5', EN), ('\u{6f5}', EN), ('\u{665}', AN), ('\u{600}', AN),
        ('+', ES), ('$', ET), ('\u{20b9}', ET), (',', CS), ('\u{a0}', CS), ('\u{301}', NSM), ('\u{5b8}', NSM), ('\u{94d}', NSM),
        ('\u{ad}', BN), ('\u{200d}', BN), ('\n', B), ('\u{2029}', B), ('\t', S), (' ', WS), ('\u{2028}', WS), ('!', ON), ('(', ON), ('\u{2190}', ON),
        ('\u{5d0}', R), ('\u{200f}', R), ('\u{7ca}', R), ('\u{1e900}', R), ('\u{627}', AL), ('\u{710}', AL), ('\u{fef5}', AL),
        // The word separator among the letters of Phoenician is neutral.
        ('\u{10900}', R), ('\u{1091f}', ON),
        // Characters that no one has assigned follow their block.
        ('\u{5ff}', R), ('\u{1efff}', R), ('\u{1eeff}', AL), ('\u{20cf}', ET), ('\u{378}', L), ('\u{fffe}', BN),
        (control::LRE, LRE), (control::RLO, RLO), (control::PDF, PDF), (control::FSI, FSI), (control::PDI, PDI),
    ] {
        assert_eq!(class(character), expected, "U+{:04X}", character as u32);
    }
    assert!(BIDI_CLASSES.windows(2).all(|pair| pair[0].1 < pair[1].0) && BIDI_CLASSES.iter().all(|range| range.0 <= range.1 && usize::from(range.2) < CLASSES.len()));
    // Mirrored characters belong to each other in both directions.
    for &(from, to) in MIRRORED.iter().filter(|pair| BRACKETS.iter().any(|bracket| bracket.0 == pair.0)) {
        assert!(MIRRORED.contains(&(to, from)), "{from:x}");
    }
    assert_eq!([bracket('\u{2329}'), bracket('\u{3009}'), bracket('<')], [Some((0x3008, true)), Some((0x3008, false)), None]);
}

#[test]
fn bidi_ends_match_their_begins_beyond_the_last_level() {
    // 63 begins reach the last level. The others only wait for their ends.
    for (begin, end) in [(control::RLE, control::PDF), (control::RLI, control::PDI)] {
        let begins = std::iter::repeat_n(begin, 100);
        let ends = |count| std::iter::repeat_n(end, count);
        let chars: Vec<char> = begins.chain(['\u{5d0}']).chain(ends(37)).chain(['\u{5d0}']).chain(ends(1)).chain(['\u{5d0}']).chain(ends(62)).chain(['a']).collect();
        let levels = levels(&chars, Some(false));
        let letters: Vec<u8> = chars.iter().zip(&levels).filter(|(character, _)| **character == '\u{5d0}' || **character == 'a').map(|(_, level)| *level).collect();
        assert_eq!(letters, [125, 125, 123, 0]);
    }
    // The end of an isolate also ends the embeddings in it.
    let chars = [control::RLI, control::LRE, control::RLE, 'a', control::PDI, 'b', control::PDF, 'c'];
    let levels = levels(&chars, Some(false));
    assert_eq!([levels[3], levels[5], levels[7]], [4, 0, 0]);
}

#[test]
fn bidi_characters_without_a_class_go_with_the_one_before_them() {
    let of = |text: &str, base: bool| levels(&text.chars().collect::<Vec<_>>(), Some(base));
    // A soft hyphen does not take a word apart.
    assert_eq!(of("\u{5d0} in\u{ad}ter \u{5d1}", true), [1, 1, 2, 2, 2, 2, 2, 2, 1, 1]);
    assert_eq!(of("a \u{5d0}\u{ad}\u{5d1} b", false), [0, 0, 1, 1, 1, 0, 0]);
    assert_eq!(of("\u{5d0}1\u{200d}\u{ad}2", true), [1, 2, 2, 2, 2]);
    // At the end of a paragraph it has the level of the paragraph.
    assert_eq!(of("\u{5d0} in\u{ad} ", true), [1, 1, 2, 2, 1, 1]);
    assert_eq!(of("\u{ad}in", true), [1, 2, 2]);
}
