//! Small capitals and the other variants of letters, by the rules of a font
//! and made from its usual letters.
use super::*;

/// Capitals: A, S, the Turkish dotted I, and the Cyrillic one share a glyph;
/// V and I share another.
const LETTERS: [(u32, u32); 10] = [(0x61, 4), (0x69, 4), (0x76, 6), (0x62, 6), (0xdf, 6), (0x53, 2), (0x49, 3), (0x130, 2), (0x436, 4), (0x416, 2)];

fn replacing(script: &[u8; 4], features: &[(&[u8; 4], &[(u16, u16)])]) -> Vec<([u8; 4], Vec<u8>)> {
    let names: Vec<(&[u8; 4], [u16; 1])> = features.iter().enumerate().map(|(at, own)| (own.0, [at as u16])).collect();
    let names: Vec<(&[u8; 4], &[u16])> = names.iter().map(|(tag, at)| (*tag, &at[..])).collect();
    vec![(*b"GSUB", table(script, &names, features.iter().map(|own| lookup(1, 0, vec![single(own.1)])).collect()))]
}

/// A font whose small forms are glyph 7 for the first capital, 5 for v, and 3
/// for the small letter a itself.
fn small() -> Vec<([u8; 4], Vec<u8>)> { replacing(b"latn", &[(b"c2sc", &[(2, 7)]), (b"smcp", &[(4, 3), (6, 5)])]) }

fn text_of(tables: Vec<([u8; 4], Vec<u8>)>, own: &str) -> FontSpec {
    let mut settings = crate::css::FontSettings::default();
    for part in own.split(';').filter(|part| !part.is_empty()) {
        let (name, value) = part.split_once(':').unwrap();
        assert!(settings.read(name, value), "{part}");
    }
    font_of(&[("F", fixture_font_with(&LETTERS, tables))]).with_settings(settings.shared())
}

/// The glyphs with their size in percent.
fn drawn(font: &FontSpec, text: &str) -> Vec<(u16, i32)> {
    let shape = font.shape(text);
    // Each beginning of the text measures as its shape does.
    let mut pen = Pen::default();
    for (at, character) in text.chars().enumerate() {
        let part: String = text.chars().take(at + 1).collect();
        assert_eq!(font.advance_pen(&mut pen, character), font.shape(&part).width(), "{part}");
    }
    assert_eq!((shape.len(), shape.width()), (text.chars().count(), font.measure(text)));
    assert!(shape.units.iter().map(|unit| unit.character).eq(text.chars()));
    shape.glyphs.iter().map(|glyph| (glyph.id, (glyph.scale * 100.0).round() as i32)).collect()
}
fn whole(ids: &[u16]) -> Vec<(u16, i32)> { ids.iter().map(|&id| (id, 100)).collect() }

#[test]
fn a_font_with_small_capitals_draws_them_itself() {
    let shown = |caps: &str, more: &str, text: &str| drawn(&text_of(small(), &format!("font-variant-caps:{caps}{more}")), text);
    // The small form of the capital comes first. The capital V has none, so
    // that the font replaces the small letter.
    assert_eq!(shown("small-caps", "", "aAvV"), whole(&[7, 2, 5, 3]));
    assert_eq!(shown("all-small-caps", "", "aAvV"), whole(&[7, 7, 5, 5]));
    assert_eq!(shown("normal", "", "aAvV"), whole(&[4, 2, 6, 3]));
    // The sharp s has two capitals and stays one character.
    assert_eq!(shown("small-caps", "", "\u{df}a"), whole(&[7, 7, 7]));
    let shape = text_of(small(), "font-variant-caps:small-caps").shape("\u{df}a");
    assert_eq!((places(&shape), shape.glyphs.iter().map(|glyph| (glyph.first, glyph.count)).collect::<Vec<_>>()), (vec![0, 140, 210], vec![(0, 1), (0, 1), (1, 1)]));
    assert_eq!((shape.hit(10), shape.hit(130), shape.hit(205)), (0, 1, 2));
    // Features by name have the last word, and nothing is made in their place.
    assert_eq!(shown("small-caps", ";font-feature-settings:'smcp' 0", "aAv"), whole(&[4, 2, 6]));
    assert_eq!(shown("small-caps", ";font-feature-settings:'c2sc' 0", "aAv"), whole(&[3, 2, 5]));
    assert_eq!(shown("small-caps", ";font-feature-settings:'c2sc'", "aA"), whole(&[7, 7]));
    assert_eq!(shown("normal", ";font-feature-settings:'smcp'", "aA"), whole(&[3, 2]));
}

#[test]
fn other_capitals_fall_back_to_small_ones() {
    let petite = || replacing(b"latn", &[(b"c2pc", &[(2, 5)]), (b"c2sc", &[(2, 7)]), (b"pcap", &[(6, 7)])]);
    let shown = |tables, caps: &str| drawn(&text_of(tables, &format!("font-variant-caps:{caps}")), "aAvV");
    assert_eq!([shown(petite(), "petite-caps"), shown(petite(), "all-petite-caps")], [whole(&[5, 2, 7, 3]), whole(&[5, 5, 7, 7])]);
    // Without petite capitals the text has small ones.
    assert_eq!([shown(small(), "petite-caps"), shown(small(), "all-petite-caps")], [whole(&[7, 2, 5, 3]), whole(&[7, 7, 5, 5])]);
    // Small capitals for capitals alone, by the own form or that of the letter.
    assert_eq!(shown(replacing(b"latn", &[(b"unic", &[(3, 5), (4, 7)])]), "unicase"), whole(&[7, 2, 6, 5]));
    assert_eq!(shown(small(), "unicase"), whole(&[4, 7, 6, 5]));
    assert_eq!(shown(replacing(b"latn", &[(b"titl", &[(2, 7)])]), "titling-caps"), whole(&[4, 7, 6, 3]));
    assert_eq!(shown(Vec::new(), "titling-caps"), whole(&[4, 2, 6, 3]));
}

#[test]
fn a_font_without_small_capitals_gets_made_ones() {
    let shown = |caps: &str, text: &str| drawn(&text_of(Vec::new(), &format!("font-variant-caps:{caps}")), text);
    assert_eq!(shown("small-caps", "aAvV"), [(2, 70), (2, 100), (3, 70), (3, 100)]);
    assert_eq!([shown("all-small-caps", "aA"), shown("petite-caps", "aA"), shown("all-petite-caps", "aA"), shown("unicase", "aA")],
        [[(2, 70), (2, 70)], [(2, 70), (2, 100)], [(2, 70), (2, 70)], [(4, 100), (2, 70)]]);
    // Letters whose capital the font does not have stay, and so do signs.
    assert_eq!(shown("small-caps", "ba"), [(6, 100), (2, 70)]);
    assert_eq!(shown("small-caps", "\u{df}"), [(2, 70), (2, 70)]);
    let font = text_of(Vec::new(), "font-variant-caps:small-caps");
    assert_eq!(places(&font.shape("a\u{df}A")), [0, 48, 143, 211]);
    // The capitals are kerned like those of their size.
    let plain = text_of(Vec::new(), "");
    assert_eq!((plain.measure("AV"), font.measure("av")), (128, 90));
    assert_eq!(text_of(Vec::new(), "font-variant-caps:small-caps;font-kerning:none").measure("av"), 95);
    // They stand on the line and are lower than the usual capitals.
    let rows = |font: &FontSpec, text: &str| {
        let mut canvas = canvas();
        let shape = font.shape(text);
        shape.draw(&mut canvas, 10, 5, 0);
        let bounds = shape.paint_bounds();
        assert!(bounds.top <= bounds.bottom);
        let ink: Vec<usize> = canvas.pixels.iter().enumerate().filter(|pixel| *pixel.1 != 0xffffff).map(|pixel| pixel.0 / 420).collect();
        (ink[0], ink[ink.len() - 1])
    };
    let [capital, made] = [rows(&plain, "A"), rows(&font, "a")];
    assert!(capital.1 == made.1 && (10 * (made.1 - made.0)).abs_diff(7 * (capital.1 - capital.0)) < 10, "{capital:?} {made:?}");
    // The page can refuse them.
    assert_eq!(drawn(&font.clone().with_synthesis(false, true), "aA"), whole(&[4, 2]));
    assert_eq!(drawn(&font.with_synthesis(true, false), "aA"), [(2, 70), (2, 100)]);
}

#[test]
fn each_script_of_a_font_has_its_own_capitals() {
    let font = text_of(replacing(b"cyrl", &[(b"smcp", &[(4, 7)])]), "font-variant-caps:small-caps");
    assert_eq!(drawn(&font, "a \u{436}"), [(2, 70), (1, 100), (7, 100)]);
    // The font decides for a script, not for a single letter.
    let font = text_of(replacing(b"latn", &[(b"smcp", &[(4, 7)])]), "font-variant-caps:small-caps");
    assert_eq!(drawn(&font, "av"), whole(&[7, 6]));
}

#[test]
fn capitals_follow_the_language() {
    for (tables, usual, turkish) in [(small(), (3, 100), (7, 100)), (Vec::new(), (3, 70), (2, 70))] {
        let font = text_of(tables, "font-variant-caps:small-caps");
        let of = |language: &[u8; 4]| drawn(&font.clone().with_language(Some(*language)), "i");
        assert_eq!([of(b"DEU "), of(b"TRK "), of(b"AZE "), of(b"DEU ")], [[usual], [turkish], [turkish], [usual]]);
    }
}

#[test]
fn raised_and_lowered_letters_are_all_of_one_kind() {
    let shown = |position: &str, text: &str| {
        let font = text_of(replacing(b"latn", &[(b"sups", &[(2, 5), (4, 7)])]), &format!("font-variant-position:{position}"));
        assert_eq!(font.height(), text_of(Vec::new(), "").height());
        (drawn(&font, text), font.shape(text).glyphs.iter().map(|glyph| glyph.y.round() as i32).collect::<Vec<_>>())
    };
    assert_eq!(shown("super", "aA"), (whole(&[7, 5]), vec![0, 0]));
    // Without a glyph for one of them, none is that of the font.
    assert_eq!(shown("super", "av"), (vec![(4, 65), (6, 65)], vec![35, 35]));
    assert_eq!(shown("sub", "aA"), (vec![(4, 65), (2, 65)], vec![-15, -15]));
    assert_eq!(shown("normal", "av"), (whole(&[4, 6]), vec![0, 0]));
    let font = text_of(Vec::new(), "font-variant-position:super");
    assert_eq!(drawn(&font.clone().with_synthesis(true, false), "a"), whole(&[4]));
    // Small text needs larger ones.
    assert_eq!(drawn(&font.resized(12.0), "a"), [(4, 80)]);
    assert_eq!(drawn(&text_of(Vec::new(), "font-variant:small-caps super"), "aA"), [(2, 46), (2, 65)]);
    assert_eq!(drawn(&text_of(replacing(b"latn", &[(b"sups", &[(4, 7)])]), "font-variant-position:super;font-feature-settings:'sups' 0"), "a"), whole(&[4]));
}

#[test]
fn the_other_variants_are_features_of_the_font() {
    for (value, tag) in [("discretionary-ligatures", b"dlig"), ("historical-ligatures", b"hlig"), ("historical-forms", b"hist"), ("lining-nums", b"lnum"), ("oldstyle-nums", b"onum"),
        ("proportional-nums", b"pnum"), ("tabular-nums", b"tnum"), ("diagonal-fractions", b"frac"), ("stacked-fractions", b"afrc"), ("ordinal", b"ordn"), ("slashed-zero", b"zero"),
        ("jis78", b"jp78"), ("jis83", b"jp83"), ("jis90", b"jp90"), ("jis04", b"jp04"), ("simplified", b"smpl"), ("traditional", b"trad"), ("full-width", b"fwid"), ("proportional-width", b"pwid"), ("ruby", b"ruby")] {
        let shown = |own: &str| drawn(&text_of(replacing(b"latn", &[(tag, &[(4, 7)])]), own), "a");
        let name = std::str::from_utf8(tag).unwrap();
        assert_eq!([shown(""), shown(&format!("font-variant:{value}"))], [whole(&[4]), whole(&[7])], "{value}");
        assert_eq!(shown(&format!("font-variant:{value};font-feature-settings:'{name}' 0")), whole(&[4]), "{value}");
    }
    // Features that are on unless the page says otherwise.
    for (value, tag) in [("no-common-ligatures", b"liga"), ("no-common-ligatures", b"clig"), ("no-contextual", b"calt"), ("none", b"calt"), ("none", b"liga")] {
        let shown = |own: &str| drawn(&text_of(replacing(b"latn", &[(tag, &[(4, 7)])]), own), "a");
        assert_eq!([shown(""), shown(&format!("font-variant-ligatures:{value}"))], [whole(&[7]), whole(&[4])], "{value}");
    }
    // Spaced letters lose ligatures, also those that the variants ask for.
    let font = text_of(replacing(b"latn", &[(b"dlig", &[(4, 7)])]), "font-variant-ligatures:discretionary-ligatures");
    assert_eq!([drawn(&font, "a"), drawn(&font.with_ligatures(false), "a")], [whole(&[7]), whole(&[4])]);
    // The variants of the text count before the features of the face.
    let face = |own: &[(&str, &str)]| numbers(&chosen(replacing(b"latn", &[(b"onum", &[(4, 7)])]), "font-feature-settings:'onum' 0", own).shape("o"));
    assert_eq!([face(&[]), face(&[("font-variant-numeric", "oldstyle-nums")])], [[4], [7]]);
}

#[test]
fn kerning_has_a_property_of_its_own() {
    let width = |tables, own: &str| text_of(tables, own).measure("oV");
    for (value, expected) in [("auto", 118), ("normal", 118), ("none", 128)] { assert_eq!(width(rules(), &format!("font-kerning:{value}")), expected, "{value}"); }
    assert_eq!(width(rules(), "font-kerning:none;font-feature-settings:'kern'"), 118);
    let older = |own: &str| text_of(Vec::new(), own).measure("AV");
    assert_eq!([older("font-kerning:normal"), older("font-kerning:none"), older("font-kerning:none;font-feature-settings:'kern'")], [128, 136, 128]);
}
