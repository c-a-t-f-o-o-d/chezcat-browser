use super::*;

/// The characters for a font that has only some of them, with their places.
fn shown(text: &str, font: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    match fitted(&characters, &|character| font.contains(character)) {
        Some(out) => {
            assert!(out.is_sorted_by_key(|own| own.1) && out.iter().all(|own| own.1 < characters.len()), "{out:?}");
            out.into_iter().map(|own| own.0).collect()
        }
        None => text.into(),
    }
}

#[test]
fn a_font_with_either_form_draws_an_accent() {
    let (whole, two) = ("\u{e9}", "e\u{301}");
    for (text, font, wanted) in [
        (whole, "\u{e9}", whole), (two, "e\u{e9}", whole), (two, "e\u{301}", two), (whole, "e\u{301}", two),
        // One with both keeps to the single glyph.
        (two, "e\u{301}\u{e9}", whole), (whole, "e\u{301}\u{e9}", whole),
        // Without any of them the text stays.
        (whole, "", whole), (two, "", two), ("a", "", "a"),
        // The part of a letter that is there helps.
        ("\u{1ec7}", "\u{1eb9}\u{302}", "\u{1eb9}\u{302}"), ("\u{1ec7}", "e\u{323}\u{302}", "e\u{323}\u{302}"), ("e\u{302}\u{323}", "\u{1ec7}", "\u{1ec7}"),
        // Another character for the same one.
        ("\u{212b}", "\u{212b}\u{c5}", "\u{212b}"), ("\u{212b}", "\u{c5}", "\u{c5}"), ("\u{f900}", "\u{8c48}", "\u{8c48}"),
    ] { assert_eq!(shown(text, font), wanted, "{text:?} in {font:?}"); }
}

#[test]
fn marks_have_one_order_and_block_each_other() {
    let font = "aq\u{301}\u{308}\u{323}\u{e1}\u{1ea1}";
    // The mark below comes first, and the one above still joins its letter.
    assert_eq!(shown("q\u{301}\u{323}", font), "q\u{323}\u{301}");
    assert_eq!(shown("a\u{301}\u{323}", "a\u{301}\u{323}\u{e1}"), "\u{e1}\u{323}");
    // Two marks above do not change places, and the first one is in the way.
    assert_eq!(shown("a\u{308}\u{301}", font), "a\u{308}\u{301}");
    // Marks without a letter stay, and a joiner ends the letter.
    assert_eq!(shown("\u{301}a", font), "\u{301}a");
    assert_eq!(shown("a\u{34f}\u{301}", "a\u{34f}\u{301}\u{e1}"), "a\u{34f}\u{301}");
}

#[test]
fn korean_syllables_and_their_letters_are_the_same() {
    let (syllables, letters) = ("\u{ac00}\u{ac01}\u{d7a3}", "\u{1100}\u{1161}\u{1100}\u{1161}\u{11a8}\u{1112}\u{1175}\u{11c2}");
    assert_eq!((shown(letters, syllables), shown(syllables, letters)), (syllables.into(), letters.into()));
    assert_eq!(shown(letters, &format!("{letters}{syllables}")), syllables);
    assert_eq!(shown(syllables, syllables), syllables);
}

#[test]
fn letters_that_go_on_with_a_syllable_follow_it() {
    for (before, own, wanted) in [('\u{1100}', '\u{1161}', true), ('\u{1100}', '\u{1100}', true), ('\u{ac00}', '\u{11a8}', true), ('\u{ac01}', '\u{11a8}', true), ('\u{ac01}', '\u{1161}', false),
        ('\u{1161}', '\u{1100}', false), ('a', '\u{1161}', false), ('\u{ac00}', '\u{ac00}', false), ('e', '\u{301}', true), ('e', 'e', false), ('\u{4e00}', '\u{4e00}', false), ('\u{304b}', '\u{3099}', true)] {
        assert_eq!(follows(before, own), wanted, "{before:?} {own:?}");
    }
    // The shortcut leaves out no mark.
    assert!((0x3100..=0xa66e).chain(0xac00..=0xd7a3).filter_map(char::from_u32).all(|character| class(character) == 0 && !vowel(character) && !tail(character)));
}

#[test]
fn characters_that_normalization_divides_need_a_reason() {
    let (letter, dot, both) = ("\u{5e9}", "\u{5c1}", "\u{fb2a}");
    let text = format!("{letter}{dot}");
    assert_eq!(shown(&text, &format!("{text}{both}")), text);
    assert_eq!((shown(&text, both), shown(both, &text)), (both.into(), text));
    assert_eq!((single(&['e', '\u{301}']), single(&['q', '\u{301}']), first('\u{1ec7}'), first('e')), (Some('\u{e9}'), None, Some('e'), None));
}

#[test]
fn the_ring_of_am_goes_below_a_tone_mark() {
    let thai = "\u{e01}\u{e48}\u{e33}\u{e4d}\u{e32}";
    assert_eq!(shown("\u{e01}\u{e48}\u{e33}\u{e01}", thai), "\u{e01}\u{e4d}\u{e48}\u{e32}\u{e01}");
    assert_eq!(shown("\u{e81}\u{ec9}\u{eb3}", "\u{e81}\u{ec9}\u{eb3}\u{ecd}\u{eb2}"), "\u{e81}\u{ecd}\u{ec9}\u{eb2}");
    // Without a tone mark or the parts, the vowel stays.
    assert_eq!((shown("\u{e01}\u{e33}", thai), shown("\u{e01}\u{e48}\u{e33}", "\u{e01}\u{e48}\u{e33}")), ("\u{e01}\u{e33}".into(), "\u{e01}\u{e48}\u{e33}".into()));
}

#[test]
fn every_character_with_parts_comes_back() {
    for &(code, _, second) in CANONICAL_PARTS {
        let character = char::from_u32(code).unwrap();
        let mut parts = Vec::new();
        divide(character, 0, &|_| false, &mut parts);
        let parts: Vec<char> = parts.into_iter().map(|own| own.0).collect();
        assert!(parts.iter().all(|&part| self::parts(part).is_none()), "{character:?}");
        assert!(drawn(&[character], &|own| parts.contains(&own)), "{character:?}");
        if second != 0 { assert_eq!(fitted(&parts, &|own| own == character), Some(vec![(character, 0)]), "{character:?}"); }
    }
    assert!(CANONICAL_PARTS.is_sorted() && COMBINING_CLASSES.windows(2).all(|pair| pair[0].1 < pair[1].0));
}
