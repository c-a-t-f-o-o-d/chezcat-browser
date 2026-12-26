//! The emoji font of Windows as the last choice, and signs in their text form.
use super::*;

/// Glyph 4 has a red layer with the outline of glyph 2.
fn colored() -> Vec<([u8; 4], Vec<u8>)> {
    let bytes = |values: &[u16]| values.iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<u8>>();
    vec![
        (*b"CPAL", [bytes(&[0, 1, 1, 1, 0, 14, 0]), vec![0, 0, 255, 255]].concat()),
        (*b"COLR", bytes(&[0, 1, 0, 14, 0, 20, 1, 4, 0, 1, 2, 0])),
    ]
}

/// How many pixels are red, and how many have the color of the text.
fn inks(font: &FontSpec, text: &str) -> [usize; 2] {
    let mut canvas = canvas();
    font.shape(text).draw(&mut canvas, 10, 10, 0x0000ff);
    [0xff0000, 0x0000ff].map(|ink| canvas.pixels.iter().filter(|&&pixel| pixel & 0xffffff == ink).count())
}

#[test]
fn a_sign_before_fe0e_has_its_text_form() {
    let map = [&MORE[..], &[(0x2764, 4), (0x41c, 4)]].concat();
    // One font has rules for words, and the other places each character alone.
    for rules in [rules(), Vec::new()] {
        let font = font_of(&[("Colors", fixture_font_with(&map, [rules, colored()].concat()))]);
        let [red, blue] = inks(&font, "\u{2764}");
        assert!(red > 100 && blue == 0);
        assert_eq!(inks(&font, "\u{2764}\u{fe0f}"), [red, 0]);
        let [none, text] = inks(&font, "\u{2764}\u{fe0e}");
        assert!(none == 0 && text > 100);
        assert_eq!(font.measure("\u{2764}\u{fe0e}"), font.measure("\u{2764}"));
        // Only the sign right before it changes, and only one that has both
        // forms: a letter of the same glyph keeps its colors.
        assert_eq!(inks(&font, "\u{2764}\u{2764}\u{fe0e}"), [red, text]);
        assert_eq!(inks(&font, "\u{2764}\u{fe0e}\u{2764}"), [red, text]);
        assert_eq!(inks(&font, "\u{41c}\u{fe0e}"), [red, 0]);
        // The caret finds the same places with and without the pictures.
        let mut pen = Pen::default();
        let end = "\u{2764}\u{fe0e}A\u{2764}".chars().map(|character| font.advance_pen(&mut pen, character)).last();
        assert_eq!(end, Some(font.measure("\u{2764}\u{fe0e}A\u{2764}")));
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    const EMOJI: &str = "Segoe UI Emoji";

    fn spec(book: &Book, families: &[&str]) -> FontSpec {
        FontSpec::new(book, &families.iter().map(|family| (*family).to_owned()).collect::<Vec<_>>(), 400, false, 20.0).unwrap()
    }
    fn family(font: &FontSpec, character: char) -> Option<String> { font.face(character).map(|face| face.family.clone()) }

    #[test]
    fn the_emoji_font_comes_after_all_others() {
        let book = Book::system();
        for families in [&["Segoe UI"][..], &["Times New Roman", "serif"], &["monospace"], &["math"], &["Unknown"], &[EMOJI]] {
            let font = spec(&book, families);
            for character in ['\u{1f600}', '\u{1f680}', '\u{1f9d1}', '\u{2b50}'] { assert_eq!(family(&font, character).as_deref(), Some(EMOJI), "{families:?}"); }
            // It has these too, but another font comes first. No name leads to it.
            for character in ['1', '#', ' ', '\u{a9}', '\u{2122}', '\u{263a}', '\u{2194}'] {
                assert!(family(&font, character).is_some_and(|name| name != EMOJI), "{families:?} {character:?}");
            }
            // A character that it does not have either.
            assert_eq!(family(&font, '\u{e123}'), None);
        }
        let wanted = Wanted::new(400, false);
        for name in [EMOJI, "SegoeUIEmoji", "Segoe UI Emoji Regular", "emoji"] { assert!(book.local(name, &wanted).is_none(), "{name}"); }
        // A font of the page that has the character comes before it, wherever
        // the text names it. Without the installed fonts there is none.
        let mut page = Book::system();
        page.add("Own".into(), 400, false, Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
        let font = spec(&page, &["Arial", "Own"]);
        assert_eq!(family(&font, '\u{1f600}').as_deref(), Some("Own"));
        assert_eq!(family(&font, '\u{1f680}').as_deref(), Some(EMOJI));
        assert!(Book::empty().find(&["Own".into()], &wanted, Some('\u{1f600}')).is_none());
    }

    #[test]
    fn sequences_of_emoji_have_the_width_of_one() {
        let font = spec(&Book::system(), &["Segoe UI"]);
        let colored = |text: &str| {
            let mut canvas = canvas();
            font.shape(text).draw(&mut canvas, 10, 10, 0);
            let sides = |pixel: u32| [pixel >> 16 & 255, pixel >> 8 & 255, pixel & 255];
            canvas.pixels.iter().filter(|&&pixel| sides(pixel).iter().max().unwrap() - sides(pixel).iter().min().unwrap() > 15).count()
        };
        for text in ["\u{1f44b}\u{1f3fb}", "\u{1f44b}\u{1f3ff}", "\u{1f469}\u{200d}\u{1f4bb}", "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}", "\u{2764}\u{fe0f}\u{200d}\u{1f525}", "\u{1f9d1}\u{1f3fd}\u{200d}\u{1f680}"] {
            let shape = font.shape(text);
            let shown: Vec<_> = shape.glyphs.iter().filter(|glyph| !unseen(glyph.character)).collect();
            // The font makes a family from a picture for each person.
            assert_eq!(shown.len(), if text.contains('\u{1f467}') { 4 } else { 1 }, "{text}");
            assert!(shown.iter().all(|glyph| glyph.face.as_ref().unwrap().family == EMOJI));
            assert!((shape.width() - font.measure("\u{1f44b}")).abs() <= 2, "{text}");
            assert!(colored(text) > 40, "{text}");
        }
        // The color of the skin changes the picture, and U+FE0E takes the colors away.
        assert_ne!(font.shape("\u{1f44b}\u{1f3fb}").glyph_ids().collect::<Vec<_>>(), font.shape("\u{1f44b}\u{1f3ff}").glyph_ids().collect::<Vec<_>>());
        assert!(colored("\u{2764}\u{fe0f}") > 40);
        assert_eq!(colored("\u{2764}\u{fe0e}"), 0);
    }
}
