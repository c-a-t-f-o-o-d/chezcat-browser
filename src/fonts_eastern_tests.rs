//! The families for Chinese, Japanese and Korean, on a system that has them.
use super::*;
use crate::font::{Font, Map};
use crate::fonts::on_use::{OnUse, Sleeping, FONTS};
use crate::fonts::{Book, Extent, Installed, Origin, Search};
use crate::text::FontSpec;

pub(crate) fn installed() -> Installed { Installed::load(&Search::new(false), None) }

/// The names and weights of the fonts that have been read.
pub(crate) fn read(own: &Installed) -> Vec<(&'static str, u16)> {
    own.on_use.0.iter().zip(FONTS).filter(|font| font.0.face.get().is_some()).map(|font| (font.1.family, font.1.style.0)).collect()
}

pub(crate) fn book() -> (Book, Arc<Installed>) {
    let own = Arc::new(installed());
    (Book::with(own.clone()), own)
}

pub(crate) fn wanted(weight: u16, language: Option<&str>) -> Wanted { Wanted { language: language.and_then(crate::text_language::system), ..Wanted::new(weight, false) } }

fn family(book: &Book, families: &[&str], wanted: &Wanted, character: char) -> Option<String> {
    let families: Vec<crate::css::FontFamily> = families.iter().map(|name| (*name).into()).collect();
    book.find(&families, wanted, Some(character)).map(|face| face.family.clone())
}

#[test]
fn the_language_of_a_text_chooses_among_the_families() {
    let (book, _) = book();
    let of = |language: Option<&str>, character: char| family(&book, &["Arial"], &wanted(400, language), character).unwrap();
    // One character that all four families have.
    for (language, name) in [("ja", "Yu Gothic"), ("zh", "Microsoft YaHei"), ("zh-CN", "Microsoft YaHei"), ("zh-Hans-HK", "Microsoft YaHei"), ("zh-TW", "Microsoft JhengHei"),
        ("zh-Hant", "Microsoft JhengHei"), ("zh-HK", "Microsoft JhengHei"), ("ko-KR", "Malgun Gothic")] { assert_eq!(of(Some(language), '\u{4e00}'), name, "{language}"); }
    // Another language, or none, leaves the choice to the script.
    for language in [None, Some("en"), Some("de")] {
        for (character, name) in [('\u{4e00}', "Microsoft YaHei"), ('\u{3042}', "Yu Gothic"), ('\u{30a2}', "Yu Gothic"), ('\u{3105}', "Microsoft JhengHei"), ('\u{ac00}', "Malgun Gothic")] {
            assert_eq!(of(language, character), name, "{language:?} {character}");
        }
    }
    // The next family helps where the first one does not have a character.
    assert_eq!([of(Some("ja"), '\u{ac00}'), of(Some("ko"), '\u{4e2a}')], ["Malgun Gothic", "Microsoft YaHei"]);
    // The fonts of the text come first.
    assert_eq!([of(Some("ja"), 'a'), of(Some("ja"), '\u{416}')], ["Arial", "Arial"]);
}

#[test]
fn a_font_is_read_once_a_text_uses_it_and_only_that_one() {
    let (book, own) = book();
    assert!(read(&own).is_empty());
    for character in ['a', '\u{e9}', '\u{416}', '\u{5d0}', '\u{2211}'] { family(&book, &["Arial"], &wanted(400, None), character).unwrap(); }
    // Emoji, signs of the emoji font, and characters that no font has.
    for character in ['\u{1f600}', '\u{260e}', '\u{3297}', '\u{25b3}', '\u{1f1e9}', '\u{e000}', '\u{10ffff}', '\u{323a0}', '\u{13000}'] { family(&book, &["Arial"], &wanted(400, None), character); }
    let font = FontSpec::matching(&book, &["Arial".into()], Wanted::new(400, false), 16.0).unwrap();
    font.shape("\u{1f469}\u{200d}\u{1f467} \u{260e}\u{fe0f} \u{260e}\u{fe0e} 1\u{fe0f}\u{20e3} a\u{301} \u{ad}\u{2060}");
    assert_eq!(read(&own), []);
    family(&book, &["Arial"], &wanted(400, Some("ja")), '\u{65e5}');
    assert_eq!(read(&own), [("Yu Gothic", 400)]);
    family(&book, &["Arial"], &wanted(700, Some("ko")), '\u{d55c}');
    assert_eq!(read(&own), [("Yu Gothic", 400), ("Malgun Gothic", 700)]);
}

#[test]
fn a_page_can_name_the_families() {
    let (book, own) = book();
    for name in ["Yu Gothic", "yu gothic", "\u{6e38}\u{30b4}\u{30b7}\u{30c3}\u{30af}"] {
        let face = book.find(&[name.into()], &wanted(400, None), None).unwrap();
        assert_eq!(face.family, "Yu Gothic");
        assert!(face.supports('a') && face.supports('\u{65e5}'));
        // `src: local()` of a rule finds the same font by its full name, and none by that of the family.
        assert!(Arc::ptr_eq(&book.local("Yu Gothic Regular").unwrap(), &face) && book.local(name).is_none());
    }
    assert_eq!(read(&own), [("Yu Gothic", 400)]);
    // The name also decides about letters that other fonts have.
    assert_eq!(family(&book, &["Malgun Gothic", "Arial"], &wanted(400, Some("ja")), 'a').unwrap(), "Malgun Gothic");
    assert_eq!(family(&book, &["Arial", "Malgun Gothic"], &wanted(400, Some("ja")), '\u{4e00}').unwrap(), "Malgun Gothic");
    for (weight, own) in [(300, 300), (350, 300), (400, 400), (500, 400), (600, 700), (900, 700)] {
        let face = book.find(&["Malgun Gothic".into()], &wanted(weight, None), None).unwrap();
        assert_eq!(face.extent, Extent::new(own, false), "{weight}");
    }
    // Other families of the same files stay unknown.
    for name in ["Yu Gothic UI", "Microsoft YaHei UI", "Yu Mincho", "MS Gothic", "SimSun"] { assert!(book.local(name).is_none(), "{name}"); }
}

#[test]
fn a_family_of_the_page_hides_the_one_with_its_name() {
    let (mut book, own) = book();
    let arial = book.select(&["Arial".into()], 400, false).unwrap().font.clone();
    book.add("Yu Gothic".into(), 400, false, arial.clone()).unwrap();
    let face = book.find(&["Yu Gothic".into()], &wanted(400, None), None).unwrap();
    assert!(face.web && Arc::ptr_eq(&face.font, &arial));
    assert!(read(&own).is_empty());
    assert_eq!(book.find(&["Yu Gothic".into()], &wanted(400, None), Some('\u{3042}')).unwrap().family, "Yu Gothic");
    assert_eq!(read(&own), [("Yu Gothic", 400)]);
}

#[test]
fn the_map_of_a_font_tells_what_the_font_has() {
    for search in [Search::new(false), Search { catalog: None }] {
        let own = OnUse::find(&search, None);
        assert!(own.0.iter().all(|font| font.origin.is_some()));
        for family in FONTS.iter().filter(|font| font.alone.is_empty() && font.style.0 == 400) {
            let map = search.map(family.family, family.style, family.file).unwrap();
            let font = search.font(family.family, family.style, family.file, None, |bytes, index| Font::parse_installed(bytes, index).ok()).unwrap().1;
            for character in ('\0'..='\u{ffff}').step_by(7).chain('\u{20000}'..='\u{2a6df}') {
                assert_eq!(map.has(character), font.glyph_index(character) != 0, "{} {character:?}", family.family);
            }
        }
    }
    // Parts that are missing or too large.
    let file = |bytes: &'static [u8]| move |at: u64, size: usize| bytes.get(at as usize..at as usize + size).map(<[u8]>::to_vec);
    for bytes in [&b""[..], b"ttcf", b"ttcf\0\x01\0\0\0\0\0\x01\xff\xff\xff\xff", b"\0\x01\0\0\0\x01\0\0\0\0\0\0cmap\0\0\0\0\0\0\0\x1c\xff\xff\xff\xff"] {
        assert!(Map::read(&file(bytes), 0).is_none() && Map::read(&file(bytes), 1).is_none());
    }
}

#[test]
fn a_new_generation_keeps_the_fonts_that_were_read() {
    let first = installed();
    let at = FONTS.iter().position(|font| font.family == "Yu Gothic").unwrap();
    first.on_use.face(at).unwrap();
    let same = Installed::load(&Search::new(true), Some(&first));
    assert!(same.same(&first) && Arc::ptr_eq(&same.on_use.face(at).unwrap(), &first.on_use.face(at).unwrap()));
    // A font that was removed or replaced, and one that has come.
    let mut before = installed();
    before.on_use.0[at] = first.on_use.0[at].clone();
    before.on_use.0[at].origin = Some(Origin::Named(1, None));
    before.on_use.0[at + 1] = Sleeping::default();
    assert!(!before.same(&first) && before.on_use.face(at + 1).is_none());
    let next = Installed::load(&Search::new(false), Some(&before));
    assert!(next.same(&first) && read(&next).is_empty());
}

#[test]
fn a_system_without_the_families_shows_what_it_did() {
    let mut own = installed();
    own.on_use = OnUse::default();
    let book = Book::with(Arc::new(own));
    assert_eq!(family(&book, &["Yu Gothic", "Arial"], &wanted(400, Some("ja")), '\u{65e5}'), None);
    assert_eq!(family(&book, &["Yu Gothic", "Arial"], &wanted(400, Some("ja")), 'a').unwrap(), "Arial");
    assert_eq!(family(&Book::empty(), &["Yu Gothic"], &wanted(400, Some("ja")), '\u{65e5}'), None);
}

#[test]
fn a_page_shows_letters_instead_of_boxes() {
    let (book, _) = book();
    let font = |families: &str, language: &str| FontSpec::matching(&book, &[families.into()], wanted(400, Some(language)), 32.0).unwrap();
    for (language, text) in [("ja", "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{6587}\u{5b57}"), ("zh-CN", "\u{4e2d}\u{6587}\u{7f51}\u{9875}"), ("zh-TW", "\u{4e2d}\u{6587}\u{7db2}\u{9801}"), ("ko", "\u{d55c}\u{ad6d}\u{c5b4}")] {
        let font = font("Arial", language);
        let own = |character: char| { let face = book.find(&["Arial".into()], &wanted(400, Some(language)), Some(character)).unwrap(); face.font.advance(face.font.glyph_index(character), 32.0) };
        let width: f32 = text.chars().map(own).sum();
        assert!(width > 25.0 * text.chars().count() as f32 && (font.measure(text) as f32 - width).abs() <= 1.0, "{language} {width} {}", font.measure(text));
    }
}
