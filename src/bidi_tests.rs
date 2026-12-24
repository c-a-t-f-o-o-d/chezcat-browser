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
