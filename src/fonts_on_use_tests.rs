//! The other weights of the installed families, on a system that has them.
use super::*;
use crate::fonts::eastern::tests::{book, read, wanted};
use crate::fonts::Slant;

fn italic(weight: u16) -> Wanted { Wanted { slant: Slant::Italic, ..wanted(weight, None) } }

/// The weight of the font for a text, and whether the painter makes it bold.
fn weight(book: &crate::fonts::Book, name: &str, wanted: &Wanted) -> (u16, bool) {
    let face = book.find(&[name.to_owned()], wanted, None).unwrap();
    (face.extent.weights.0, face.embolden(wanted))
}

#[test]
fn a_text_gets_the_nearest_weight_that_its_family_has() {
    let (book, own) = book();
    // Regular and bold text reads no other font.
    for name in ["Segoe UI", "Arial", "system-ui", "sans-serif", "Verdana"] { for bold in [400, 700] { assert_eq!(weight(&book, name, &wanted(bold, None)), (bold, false), "{name}"); } }
    assert_eq!(weight(&book, "Segoe UI", &wanted(450, None)), (400, false));
    assert!(read(&own).is_empty());
    let all = |name: &str| [100, 200, 300, 350, 400, 500, 600, 700, 800, 900].map(|own| weight(&book, name, &wanted(own, None)).0);
    // Below 400 the next lighter font comes first, and above 500 the next
    // heavier one. 500 uses 400 before any other.
    let segoe = [300, 300, 300, 350, 400, 400, 600, 700, 900, 900];
    assert_eq!([all("Segoe UI"), all("system-ui")], [segoe; 2]);
    assert_eq!([all("Arial"), all("sans-serif")], [[400, 400, 400, 400, 400, 400, 700, 700, 900, 900]; 2]);
    assert_eq!(all("Yu Gothic"), [300, 300, 300, 300, 400, 500, 700, 700, 700, 700]);
    for name in ["Microsoft YaHei", "Microsoft JhengHei"] { assert_eq!(all(name), [290, 290, 290, 290, 400, 400, 700, 700, 700, 700], "{name}"); }
    assert_eq!(all("Verdana"), [400, 400, 400, 400, 400, 400, 700, 700, 700, 700]);
}

#[test]
fn the_slant_decides_before_the_weight() {
    let (book, _) = book();
    for own in [300, 350, 400, 600, 700, 900] {
        let face = book.find(&["Segoe UI".into()], &italic(own), None).unwrap();
        assert_eq!((face.extent, face.shear(&italic(own))), (Extent::new(own, true), 0.0));
    }
    // This family has no slanted black font.
    let face = book.find(&["Arial".into()], &italic(900), None).unwrap();
    assert_eq!(face.extent, Extent::new(700, true));
}

#[test]
fn a_single_weight_has_a_name_of_its_own() {
    let (book, own) = book();
    for (name, own) in [("Segoe UI Light", 300), ("Segoe UI Semilight", 350), ("segoe ui semibold", 600), ("Segoe UI Black", 900), ("Arial Black", 900), ("Yu Gothic Light", 300),
        ("Yu Gothic Medium", 500), ("Microsoft YaHei Light", 290), ("Microsoft JhengHei Light", 290), ("Malgun Gothic Semilight", 300)] {
        for style in [100, 400, 500, 700, 900] {
            let bold = style >= 600 && own < 600;
            assert_eq!(weight(&book, name, &wanted(style, None)), (own, bold), "{name} {style}");
        }
        // Each of these fonts is one that `local()` names.
        assert_eq!(book.local(name).unwrap().extent, Extent::new(own, false), "{name}");
    }
    assert_eq!(book.find(&["Segoe UI Semibold".into()], &italic(400), None).unwrap().extent, Extent::new(600, true));
    // Both names lead to one font.
    let [a, b] = [("Segoe UI", 600), ("Segoe UI Semibold", 400)].map(|(name, own)| book.find(&[name.into()], &wanted(own, None), None).unwrap());
    assert!(Arc::ptr_eq(&a, &b) && read(&own).len() == FONTS.iter().filter(|font| !font.alone.is_empty()).count() - 3);
    for name in ["Segoe UI Variable", "Arial Narrow", "Arial Rounded MT Bold", ""] { assert!(book.local(name).is_none(), "{name}"); }
}

#[test]
fn a_letter_that_a_weight_lacks_comes_from_another_font_of_the_family() {
    let (book, own) = book();
    // The black font has no Hebrew letters.
    let face = |character: char| book.find(&["Segoe UI".into(), "Arial".into()], &wanted(900, None), Some(character)).unwrap();
    assert_eq!([face('a').extent, face('\u{5d0}').extent], [Extent::new(900, false), Extent::new(700, false)]);
    assert_eq!([face('a'), face('\u{5d0}')].map(|face| face.family.clone()), ["Segoe UI"; 2]);
    assert_eq!(read(&own), [("Segoe UI", 900)]);
}

#[test]
fn a_family_of_the_page_hides_all_weights() {
    let (mut book, own) = book();
    let font = book.find(&["Verdana".into()], &wanted(400, None), None).unwrap().font.clone();
    book.add("Segoe UI".into(), 400, false, font.clone()).unwrap();
    for own in [300, 600, 900] { assert!(Arc::ptr_eq(&book.find(&["Segoe UI".into()], &wanted(own, None), None).unwrap().font, &font)); }
    assert!(read(&own).is_empty());
    // `local()` still names the installed one.
    assert_eq!(book.local("Segoe UI Semibold").unwrap().extent, Extent::new(600, false));
}

#[test]
fn the_list_names_fonts_of_families_in_use() {
    let families: Vec<&str> = matching::SYSTEM.iter().map(|family| family.name).chain(eastern::FAMILIES.iter().map(|family| family.name)).collect();
    for (at, font) in FONTS.iter().enumerate() {
        assert!(families.contains(&font.family) && !families.contains(&font.alone), "{}", font.family);
        assert!(FONTS[..at].iter().all(|other| (other.family, other.style) != (font.family, font.style) && other.file != font.file));
        // Each file has this font, by the names of the catalog and of the file.
        let [listed, named] = [Search::new(false), Search { catalog: None }].map(|search| {
            search.font(font.family, font.style, font.file, None, |bytes, index| Font::parse_installed(bytes, index).ok()).unwrap()
        });
        let widths = |font: &Font| ['a', 'W', '1'].map(|character| font.advance(font.glyph_index(character), 1000.0));
        assert!(matches!((&listed.0, &named.0), (Origin::Listed(_), Origin::Named(..))) && widths(&listed.1) == widths(&named.1), "{}", font.file);
    }
}
