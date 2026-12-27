use super::*;

fn shown(text: &str, tongue: Tongue) -> String { upper(&text.chars().collect::<Vec<_>>(), tongue).into_iter().map(|own| own.0).collect() }

#[test]
fn each_capital_knows_the_letter_that_it_stands_for() {
    let of = |text: &str| upper(&text.chars().collect::<Vec<_>>(), Tongue::Usual);
    assert_eq!(of("a\u{df}b"), [('A', 0), ('S', 1), ('S', 1), ('B', 2)]);
    assert_eq!(of("\u{fb03}n"), [('F', 0), ('F', 0), ('I', 0), ('N', 1)]);
    assert_eq!(of("\u{149}"), [('\u{2bc}', 0), ('N', 0)]);
    assert_eq!(of("\u{390}"), [('\u{399}', 0), ('\u{308}', 0), ('\u{301}', 0)]);
    assert_eq!(of("\u{3b1}\u{345}"), [('\u{391}', 0), ('\u{399}', 1)]);
    // Signs, digits and other scripts have no capitals.
    assert_eq!(shown("1-\u{5d0}\u{4e00}\u{aa}", Tongue::Usual), "1-\u{5d0}\u{4e00}\u{aa}");
    assert_eq!(shown("\u{436}\u{561}\u{10428}", Tongue::Usual), "\u{416}\u{531}\u{10400}");
}

#[test]
fn languages_have_capitals_of_their_own() {
    assert_eq!([Tongue::Usual, Tongue::Turkic].map(|tongue| shown("i\u{131}I", tongue)), ["III", "\u{130}II"]);
    // The dot of an i goes away below another mark, but not that of others.
    assert_eq!([Tongue::Usual, Tongue::Lithuanian].map(|tongue| shown("i\u{307}\u{301}", tongue)), ["I\u{307}\u{301}", "I\u{301}"]);
    assert_eq!(shown("i\u{328}\u{307}\u{303}e\u{307}\u{12f}\u{307}\u{301}", Tongue::Lithuanian), "I\u{328}\u{303}E\u{307}\u{12e}\u{301}");
    for (text, usual, greek) in [
        ("\u{3ac}\u{3bd}", "\u{386}\u{39d}", "\u{391}\u{39d}"),
        ("\u{3bc}\u{3ac}\u{3b9}\u{3bf}\u{3c2}", "\u{39c}\u{386}\u{399}\u{39f}\u{3a3}", "\u{39c}\u{391}\u{3aa}\u{39f}\u{3a3}"),
        ("\u{390}", "\u{399}\u{308}\u{301}", "\u{3aa}"),
        ("\u{3b1}\u{301}\u{3c5}", "\u{391}\u{301}\u{3a5}", "\u{391}\u{3ab}"),
        ("\u{3ae}", "\u{389}", "\u{389}"), ("\u{3bc}\u{3ae}", "\u{39c}\u{389}", "\u{39c}\u{397}"),
        ("\u{1f04}", "\u{1f0c}", "\u{391}"),
    ] { assert_eq!([Tongue::Usual, Tongue::Greek].map(|tongue| shown(text, tongue)), [usual, greek], "{text}"); }
}

#[test]
fn languages_and_small_letters_are_known() {
    assert_eq!([Some(*b"TRK "), Some(*b"AZE "), Some(*b"LTH "), Some(*b"ELL "), Some(*b"DEU "), None].map(Tongue::of),
        [Tongue::Turkic, Tongue::Turkic, Tongue::Lithuanian, Tongue::Greek, Tongue::Usual, Tongue::Usual]);
    assert_eq!(['A', '\u{130}', '\u{1e9e}', 'a', '1', '\u{1c5}'].map(small), [Some('a'), Some('i'), Some('\u{df}'), None, None, Some('\u{1c6}')]);
    assert_eq!(['A', 'a', '1', '\u{1c5}', '\u{2160}'].map(capital), [true, false, false, false, true]);
}
