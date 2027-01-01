use super::*;

const PLAIN: TextTransform = TextTransform::NONE;
const CAPITALIZE: TextTransform = TextTransform { case: Case::Capitalize, ..PLAIN };
const UPPER: TextTransform = TextTransform { case: Case::Uppercase, ..PLAIN };
const LOWER: TextTransform = TextTransform { case: Case::Lowercase, ..PLAIN };
const WIDE: TextTransform = TextTransform { wide: true, ..PLAIN };
const KANA: TextTransform = TextTransform { kana: true, ..PLAIN };

/// Texts side by side, each with its own style.
fn together(texts: &[(&str, TextTransform, Tongue)]) -> Vec<String> {
    let (mut text, mut parts) = (Vec::new(), Vec::new());
    for &(own, change, tongue) in texts {
        let start = text.len();
        text.extend(own.chars());
        parts.push(Part { range: start..text.len(), change, tongue, spaces: false, digits: 0 });
    }
    let letters = changed(&text, &parts);
    assert!(letters.windows(2).all(|pair| pair[0].1 <= pair[1].1), "{texts:?}");
    parts.iter().map(|part| letters.iter().filter(|letter| part.range.contains(&letter.1)).map(|letter| letter.0).collect()).collect()
}

fn one(text: &str, change: TextTransform, tongue: Tongue) -> String { together(&[(text, change, tongue)]).concat() }

#[test]
fn case_follows_the_full_rules_of_unicode() {
    for (text, upper, lower) in [
        ("Stra\u{df}e 3", "STRASSE 3", "stra\u{df}e 3"),
        ("\u{fb01}x", "FIX", "\u{fb01}x"),
        ("\u{1f80}", "\u{1f08}\u{399}", "\u{1f80}"),
        ("\u{130}I", "\u{130}I", "i\u{307}i"),
        // A sigma ends its word, also before a sign that words leave out.
        ("\u{39f}\u{394}\u{39f}\u{3a3} \u{3a3}", "\u{39f}\u{394}\u{39f}\u{3a3} \u{3a3}", "\u{3bf}\u{3b4}\u{3bf}\u{3c2} \u{3c3}"),
        ("A\u{3a3}. A\u{3a3}.B A\u{ad}\u{3a3}", "A\u{3a3}. A\u{3a3}.B A\u{ad}\u{3a3}", "a\u{3c2}. a\u{3c3}.b a\u{ad}\u{3c2}"),
        ("\u{10d0}", "\u{1c90}", "\u{10d0}"),
    ] {
        assert_eq!([one(text, UPPER, Tongue::Usual), one(text, LOWER, Tongue::Usual)], [upper, lower], "{text}");
    }
}

#[test]
fn case_follows_a_known_language() {
    for (tongue, change, text, shown) in [
        (Tongue::Turkic, UPPER, "i\u{131}", "\u{130}I"), (Tongue::Turkic, LOWER, "I\u{130}I\u{307}I\u{323}\u{307}", "\u{131}iii\u{323}"), (Tongue::Turkic, CAPITALIZE, "istanbul \u{131}r", "\u{130}stanbul Ir"),
        (Tongue::Usual, UPPER, "i\u{131}", "II"), (Tongue::Usual, LOWER, "I", "i"), (Tongue::Usual, CAPITALIZE, "istanbul", "Istanbul"),
        (Tongue::Lithuanian, UPPER, "i\u{307}\u{301}", "I\u{301}"), (Tongue::Lithuanian, CAPITALIZE, "i\u{307}\u{301}i\u{307}", "I\u{301}i\u{307}"),
        (Tongue::Lithuanian, LOWER, "\u{cc}J\u{301}I", "i\u{307}\u{300}j\u{307}\u{301}i"), (Tongue::Usual, LOWER, "\u{cc}J\u{301}", "\u{ec}j\u{301}"),
        (Tongue::Greek, UPPER, "\u{3ac}\u{3b9}", "\u{391}\u{3aa}"), (Tongue::Greek, CAPITALIZE, "\u{3ac}\u{3b1}", "\u{386}\u{3b1}"),
        (Tongue::Dutch, CAPITALIZE, "ijsland bij i\u{301}j\u{301}s", "IJsland Bij I\u{301}J\u{301}s"), (Tongue::Usual, CAPITALIZE, "ijsland", "Ijsland"),
    ] { assert_eq!(one(text, change, tongue), shown, "{tongue:?} {change:?} {text}"); }
}

#[test]
fn capitalize_changes_the_first_letter_of_a_word_alone() {
    for (text, shown) in [
        ("hello WORLD", "Hello WORLD"), ("can't (stop) \u{2018}now\u{2019}", "Can't (Stop) \u{2018}Now\u{2019}"), ("well-known a/b", "Well-Known A/B"),
        // A number begins its word, and a sign does not.
        ("3rd _foo \u{24d0}b", "3rd _Foo \u{24d0}B"), ("so\u{ad}ft e\u{301}te\u{301}", "So\u{ad}ft E\u{301}te\u{301}"),
        // Two letters in one have a form of their own here.
        ("\u{1c6}ep \u{1c4}ep \u{1f3}a", "\u{1c5}ep \u{1c4}ep \u{1f2}a"), ("\u{df}a \u{fb03}n \u{149}a", "Ssa Ffin \u{2bc}Na"),
        ("\u{1f80}a \u{1fb7}", "\u{1f88}a \u{391}\u{342}\u{345}"), ("\u{10d0}\u{10d1}", "\u{10d0}\u{10d1}"), ("\u{2171}", "\u{2161}"),
    ] { assert_eq!(one(text, CAPITALIZE, Tongue::Usual), shown, "{text}"); }
}

#[test]
fn words_go_on_over_the_borders_of_elements() {
    let plain = Tongue::Usual;
    assert_eq!(together(&[("he", CAPITALIZE, plain), ("llo wo", CAPITALIZE, plain), ("rld", CAPITALIZE, plain)]), ["He", "llo Wo", "rld"]);
    // Only the element that asks for it changes the letter.
    assert_eq!(together(&[("a", PLAIN, plain), ("b c", CAPITALIZE, plain), ("d e", PLAIN, plain)]), ["a", "b C", "d e"]);
    assert_eq!(together(&[("(", PLAIN, plain), ("b", CAPITALIZE, plain)]), ["(", "B"]);
    // So does the end of a word for the sigma, and the Greek word for "or".
    assert_eq!(together(&[("A\u{3a3}", LOWER, plain), ("b", PLAIN, plain)]), ["a\u{3c3}", "b"]);
    assert_eq!(together(&[("A", PLAIN, plain), ("\u{3a3}", LOWER, plain)]), ["A", "\u{3c2}"]);
    assert_eq!(together(&[("\u{3b1}", PLAIN, plain), ("\u{3ae}", UPPER, Tongue::Greek)]), ["\u{3b1}", "\u{397}"]);
    assert_eq!(together(&[(" ", PLAIN, plain), ("\u{3ae}", UPPER, Tongue::Greek)]), [" ", "\u{389}"]);
    // Text that nobody changes between two parts ends the first of them.
    assert_eq!(together(&[("x", UPPER, plain), ("y", PLAIN, plain), ("z", UPPER, plain)]), ["X", "y", "Z"]);
}

#[test]
fn wide_letters_are_those_that_unicode_marks() {
    for character in '!'..='~' { assert_eq!(wide(character) as u32, character as u32 + 0xfee0); }
    let of = |text: &str| text.chars().map(wide).collect::<String>();
    assert_eq!(of(" \u{a2}\u{a3}\u{ac}\u{af}\u{a6}\u{a5}\u{20a9}\u{2985}\u{2986}"), "\u{3000}\u{ffe0}\u{ffe1}\u{ffe2}\u{ffe3}\u{ffe4}\u{ffe5}\u{ffe6}\u{ff5f}\u{ff60}");
    assert_eq!(of("\u{ff61}\u{ff66}\u{ff67}\u{ff70}\u{ff71}\u{ff9d}\u{ff9e}\u{ff9f}"), "\u{3002}\u{30f2}\u{30a1}\u{30fc}\u{30a2}\u{30f3}\u{3099}\u{309a}");
    assert_eq!(of("\u{ffa0}\u{ffa1}\u{ffbe}\u{ffc2}\u{ffca}\u{ffd2}\u{ffdc}"), "\u{3164}\u{3131}\u{314e}\u{314f}\u{3155}\u{315b}\u{3163}");
    assert_eq!(of("\u{ffe8}\u{ffe9}\u{ffec}\u{ffed}\u{ffee}"), "\u{2502}\u{2190}\u{2193}\u{25a0}\u{25cb}");
    for other in "\u{a0}\u{e9}\u{3042}\u{ff21}\u{ffc1}\n\t".chars() { assert_eq!(wide(other), other); }
}

#[test]
fn small_kana_become_their_usual_ones() {
    let of = |text: &str| text.chars().map(full_size).collect::<String>();
    assert_eq!(of("\u{3058}\u{3085}\u{3046}"), "\u{3058}\u{3086}\u{3046}");
    assert_eq!(of("\u{3041}\u{3063}\u{3095}\u{3096}\u{30f5}\u{30f6}\u{31f0}\u{31ff}"), "\u{3042}\u{3064}\u{304b}\u{3051}\u{30ab}\u{30b1}\u{30af}\u{30ed}");
    assert_eq!(of("\u{1b132}\u{1b150}\u{1b155}\u{1b167}\u{ff67}\u{ff6f}"), "\u{3053}\u{3090}\u{30b3}\u{30f3}\u{ff71}\u{ff82}");
    for other in "\u{3042}\u{30fc}a\u{ff70}\u{31ef}\u{1b151}".chars().take(5) { assert_eq!(full_size(other), other); }
}

#[test]
fn several_changes_work_one_after_the_other() {
    // Case, then width, then the size of kana. Half-width kana need both.
    assert_eq!(one("\u{df}a \u{ff67}", TextTransform { case: Case::Uppercase, wide: true, kana: true }, Tongue::Usual), "\u{ff33}\u{ff33}\u{ff21} \u{30a2}");
    assert_eq!(one("\u{ff67}", WIDE, Tongue::Usual), "\u{30a1}");
    assert_eq!(one("\u{ff67}a", KANA, Tongue::Usual), "\u{ff71}a");
    assert_eq!(one("ab cd", TextTransform { wide: true, ..CAPITALIZE }, Tongue::Usual), "\u{ff21}\u{ff42} \u{ff23}\u{ff44}");
}

#[test]
fn kept_spaces_become_wide_and_digits_in_one_room_do_not() {
    let of = |text: &str, spaces, digits| {
        let text: Vec<char> = text.chars().collect();
        changed(&text, &[Part { range: 0..text.len(), change: WIDE, tongue: Tongue::Usual, spaces, digits }]).into_iter().map(|own| own.0).collect::<String>()
    };
    assert_eq!([of("a b\n", false, 0), of("a b\n", true, 0)], ["\u{ff41} \u{ff42}\n", "\u{ff41}\u{3000}\u{ff42}\n"]);
    // The example of the standard: the year is too long, and one digit is alone.
    assert_eq!(of("2010\u{5e74}2\u{6708}23\u{65e5}", false, 2), "\u{ff12}\u{ff10}\u{ff11}\u{ff10}\u{5e74}\u{ff12}\u{6708}23\u{65e5}");
    assert_eq!(of("2010", false, 4), "2010");
}

#[test]
fn every_letter_knows_the_one_that_it_stands_for() {
    let text: Vec<char> = "a\u{df} i\u{307}\u{301}".chars().collect();
    let places: Vec<usize> = changed(&text, &[Part { range: 0..text.len(), change: UPPER, tongue: Tongue::Lithuanian, spaces: false, digits: 0 }]).into_iter().map(|own| own.1).collect();
    assert_eq!(places, [0, 1, 1, 2, 3, 5]);
}
