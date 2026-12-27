//! Faces whose measures a page changes. At 100 pixels, the font advances 68 for
//! A, V and o, and its lines have an ascent of 90, a descent of 20 and a gap of 10.
use super::*;
use crate::font::tests::{fixture_font, math_fixture};
use crate::text::FontSpec;

fn rule(text: &str) -> crate::css::FontFace {
    let mut faces = crate::css::font_faces(&format!("@font-face{{font-family:F;src:url(a.ttf);{text}}}"));
    assert!(faces.len() == 1 && faces[0].error.is_none(), "{text}");
    faces.remove(0)
}

fn book(text: &str) -> Book {
    let mut book = Book::empty();
    book.add_page_font(&rule(text), &Arc::new(Font::parse(&fixture_font()).unwrap())).unwrap();
    book
}

fn at(book: &Book, size: f32) -> FontSpec { FontSpec::new(book, &["F".into()], 400, false, size).unwrap() }

/// Ascent and descent of a line, its height, and the width of a letter.
fn lines(text: &str, size: f32) -> (i32, i32, i32, i32) {
    let font = at(&book(text), size);
    let shape = font.shape("A");
    assert_eq!((shape.ascent, shape.descent), font.metrics(), "{text}");
    (shape.ascent, shape.descent, font.line_height(), font.measure("A"))
}

#[test]
fn rules_replace_the_lines_of_a_font() {
    assert_eq!(lines("", 100.0), (90, 20, 120, 68));
    assert_eq!(lines("ascent-override:normal;descent-override:NORMAL;line-gap-override:normal;size-adjust:100%", 100.0), (90, 20, 120, 68));
    assert_eq!(lines("ascent-override:50%", 100.0), (50, 20, 80, 68));
    assert_eq!(lines("descent-override:35%", 100.0), (90, 35, 135, 68));
    assert_eq!(lines("line-gap-override:0%", 100.0), (90, 20, 110, 68));
    assert_eq!(lines("ascent-override:125%;descent-override:25%;line-gap-override:40%", 100.0), (125, 25, 190, 68));
    assert_eq!(lines("ascent-override:0%;descent-override:0%;line-gap-override:0%", 100.0), (0, 0, 0, 68));
    // Each text has its own size.
    let font = book("ascent-override:50%");
    assert_eq!((at(&font, 20.0).metrics().0, at(&font, 30.0).metrics().0), (10, 15));
    // The largest values still have an end.
    let [ascent, descent] = <[i32; 2]>::from(at(&book("ascent-override:1e30%;descent-override:1e30%;size-adjust:1e30%"), 512.0).metrics());
    assert_eq!((ascent, descent), (1_000_000, 1_000_000));
    let shape = at(&book("size-adjust:1e300%"), 512.0).shape("AV A");
    assert!((0..=4).map(|at| shape.x(at)).collect::<Vec<_>>().is_sorted() && shape.width() > 0);
}

#[test]
fn a_multiplier_changes_glyphs_and_all_measures() {
    assert_eq!(lines("size-adjust:125%", 100.0), (113, 25, 151, 85));
    assert_eq!(lines("size-adjust:50%", 100.0), (45, 10, 60, 34));
    // It counts for the lines of the rule too: 80% of 20 pixels, and a quarter more.
    assert_eq!(lines("ascent-override:80%;size-adjust:125%", 20.0).0, 20);
    let [usual, large] = ["", "size-adjust:200%"].map(|text| book(text).select(&["F".into()], 400, false).unwrap());
    let glyph = usual.font.glyph_index('A');
    let [small, double, twice] = [usual.glyph(glyph, 20.0), usual.glyph(glyph, 40.0), large.glyph(glyph, 20.0)].map(Result::unwrap);
    assert!(small.width < double.width);
    assert_eq!((twice.left, twice.top, twice.width, twice.height), (double.left, double.top, double.width, double.height));
    assert!(twice.coverage == double.coverage);
    // Kerning grows with the letters.
    let kerned = |text: &str| { let font = at(&book(text), 100.0); 2 * font.measure("A") - font.measure("AV") };
    assert!(kerned("") != 0 && kerned("size-adjust:200%") == 2 * kerned(""), "{} {}", kerned(""), kerned("size-adjust:200%"));
}

#[test]
fn text_without_size_has_neither_width_nor_ink() {
    assert_eq!(lines("size-adjust:0%", 100.0), (0, 0, 0, 0));
    let font = at(&book("size-adjust:0%"), 100.0);
    let shape = font.shape("AV A");
    assert_eq!((shape.width(), shape.len(), shape.x(3)), (0, 4, 0));
    let mut canvas = crate::paint::Canvas::new(60, 60);
    let blank = canvas.pixels.clone();
    shape.draw(&mut canvas, 20, 20, 0x12_3456);
    assert!(canvas.pixels == blank);
    let face = book("size-adjust:0%").select(&["F".into()], 400, false).unwrap();
    assert_eq!((face.font.bounds(face.font.glyph_index('A')), face.font.kerning(1, 2, 50.0)), (None, 0.0));
}

#[test]
fn a_new_rule_does_not_keep_the_old_measures() {
    let mut book = Book::empty();
    let font = Arc::new(Font::parse(&fixture_font()).unwrap());
    let rules = |text: &str| vec![FaceRule { owner: 1, inline: true, layer: usize::MAX, face: Arc::new(rule(text)), base: None }];
    let load = |book: &mut Book| {
        at_page(book);
        for order in book.page_fonts.take_wanted() { book.settle(&order, font.clone()).unwrap(); }
    };
    fn at_page(book: &Book) { book.want(&["F".into()], &Wanted::new(400, false), "A"); }
    assert!(book.replan(rules("")));
    load(&mut book);
    assert_eq!(at(&book, 100.0).measure("AAAA"), 272);
    assert!(book.replan(rules("size-adjust:125%")));
    load(&mut book);
    assert_eq!((at(&book, 100.0).measure("AAAA"), at(&book, 100.0).metrics()), (340, (113, 25)));
    // A script changes the face itself, which starts from the file again.
    let id = book.page_fonts.states().next().unwrap().id;
    let mut plan = book.page_fonts.clone();
    plan.describe(id, rule("size-adjust:50%;ascent-override:100%"));
    assert!(book.adopt(&plan));
    assert_eq!((at(&book, 100.0).measure("AAAA"), at(&book, 100.0).metrics()), (136, (50, 10)));
}

#[test]
fn mathematical_lines_follow_the_rule() {
    let line = |text: &str| {
        let mut book = Book::empty();
        book.add_page_font(&rule(text), &Arc::new(Font::parse(&math_fixture()).unwrap())).unwrap();
        book.select(&["F".into()], 400, false).unwrap().math_line().unwrap().map(|value| (value * 1000.0).round())
    };
    assert_eq!(line(""), [900.0, 200.0]);
    assert_eq!(line("ascent-override:50%"), [500.0, 200.0]);
    assert_eq!(line("descent-override:10%;size-adjust:200%"), [1800.0, 200.0]);
}
