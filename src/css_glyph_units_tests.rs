use super::super::*;
use super::Surroundings;
use crate::font::{tests::{fixture_font, fixture_font_with}, Font};
use crate::fonts::{Book, Wanted};
use std::sync::Arc;

const UNITS: [&str; 10] = ["ex", "ch", "cap", "ic", "lh", "rex", "rch", "rcap", "ric", "rlh"];

/// A font whose heights are in its tables. The letter 0 is as wide as this glyph.
fn font(zero: u32, heights: Option<[u16; 2]>) -> Arc<Font> {
    let mut table = vec![0u8; 96];
    table[1] = 4;
    if let Some([small, capital]) = heights {
        table[86..88].copy_from_slice(&small.to_be_bytes());
        table[88..90].copy_from_slice(&capital.to_be_bytes());
    }
    Arc::new(Font::parse(&fixture_font_with(&[(0x30, zero), (0x78, 3)], vec![(*b"OS/2", table)])).unwrap())
}

fn book() -> Book {
    let mut book = Book::empty();
    book.add("Own".into(), 400, false, font(2, Some([480, 720]))).unwrap();
    book.add("Own".into(), 700, false, font(4, Some([510, 760]))).unwrap();
    book.add("Bare".into(), 400, false, font(2, None)).unwrap();
    book.add("Letters".into(), 400, false, Arc::new(Font::parse(&fixture_font()).unwrap())).unwrap();
    book
}

fn styles_in(book: Option<&Book>, source: &str) -> (Document, Vec<Style>) {
    let doc = crate::html::parse(source);
    let around = Surroundings { window: Some(MediaEnvironment { width: 800.0, height: 600.0, hover: Hover::Hover }), fonts: book };
    let styles = compute_with_environment(&doc, &HashMap::new(), None, around);
    (doc, styles)
}

fn find(doc: &Document, id: &str) -> usize { (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap() }

/// The style of the element with the id a.
fn style(root: &str, outer: &str, own: &str) -> Style {
    let (doc, styles) = styles_in(Some(&book()), &format!("<html style='{root}'><body><div style='{outer}'><p id=a style='{own}'>A</p></div></body></html>"));
    styles[find(&doc, "a")].clone()
}

#[track_caller]
fn same(value: &Length, expected: f32) {
    let Length::Px(pixels) = value else { panic!("{value:?}") };
    assert!((pixels - expected).abs() < 0.01, "{pixels} and {expected}");
}

fn width_of(own: &str, value: &str) -> Length { style("", "", &format!("font:20px Own;{own};width:{value}")).width }

#[test]
fn letters_have_the_size_that_the_first_font_gives() {
    let advance = |glyph: u16| font(2, None).advance(glyph, 20.0);
    for (value, expected) in [("10ex", 96.0), ("10cap", 144.0), ("10ch", 10.0 * advance(2)), ("10ic", 200.0), ("10EX", 96.0), ("1.5e1Ch", 15.0 * advance(2)), ("0ch", 0.0)] {
        same(&width_of("", value), expected);
    }
    // Another weight is another font.
    same(&width_of("font-weight:700", "10ex"), 102.0);
    same(&width_of("font-weight:700", "10ch"), 10.0 * advance(4));
    // A font without these heights has its letter x, and its ascent.
    let bare = font(2, None);
    same(&width_of("font-family:Bare", "10ex"), 200.0 * bare.bounds(3).unwrap()[3] as f32);
    same(&width_of("font-family:Bare", "10cap"), 10.0 * bare.metrics(20.0).ascent);
    // A font without the letters x and 0 has half of its size.
    same(&width_of("font-family:Letters", "10ex"), 100.0);
    same(&width_of("font-family:Letters", "10ch"), 100.0);
    // The letter 0 has the size of the font that draws it, the others that of the first.
    same(&width_of("font-family:Letters,Own", "10ch"), 10.0 * advance(2));
    same(&width_of("font-family:Letters,Own", "10ex"), 100.0);
}

#[test]
fn a_line_is_as_high_as_the_element_has_it() {
    let usual = crate::text::FontSpec::matching(&book(), &style("", "", "font:20px Own").font_families, Wanted::new(400, false), 20.0).unwrap().line_height();
    for (own, expected) in [("line-height:normal", usual as f32), ("line-height:1.5", 30.0), ("line-height:32px", 32.0), ("line-height:150%", 30.0), ("line-height:2em", 40.0)] {
        same(&width_of(own, "10lh"), 10.0 * expected);
    }
    // The line of the parent counts in the height of a line, and own letters do.
    let line = |outer: &str, own: &str| {
        let style = style("", outer, own);
        match style.line_height { LineHeight::Length(length) => length.resolve(0.0, style.font_size, 16.0).unwrap(), other => panic!("{other:?}") }
    };
    assert_eq!(line("font:20px/30px Own", "font-size:40px;line-height:2lh"), 60.0);
    assert_eq!(line("font:20px/1.5 Own", "font-size:40px;line-height:calc(1lh + 2px)"), 32.0);
    assert!((line("font:20px/30px Own", "font-size:40px;line-height:2ex") - 38.4).abs() < 0.01);
    assert_eq!(line("font:20px/30px Own", "line-height:normal;line-height:2rlh").fract(), 0.0);
}

#[test]
fn the_size_of_a_font_refers_to_the_font_of_the_parent() {
    let size = |outer: &str, own: &str| style("", outer, own).font_size;
    assert!((size("font:20px/30px Own", "font-size:5ex") - 48.0).abs() < 0.01);
    assert!((size("font:20px/30px Own", "font:5ex Bare") - 48.0).abs() < 0.01);
    assert_eq!(size("font:20px/30px Own", "line-height:50px;font-size:1lh"), 30.0);
    assert!((size("font:20px/30px Own", "--s:5cap;font-size:var(--s)") - 72.0).abs() < 0.01);
    // Children take the result and not the unit.
    let child = style("", "font:20px Own;letter-spacing:1ex;text-indent:2ex;line-height:2ex", "font-size:40px;width:1em");
    for (value, expected) in [(&child.letter_spacing, 9.6), (&child.text_indent.length, 19.2), (&child.width, 40.0)] {
        assert!((value.resolve(0.0, child.font_size, 16.0).unwrap() - expected).abs() < 0.01, "{value:?}");
    }
    assert!(matches!(child.line_height, LineHeight::Length(ref length) if (length.resolve(0.0, 40.0, 16.0).unwrap() - 19.2).abs() < 0.01));
}

#[test]
fn units_of_the_root_have_its_font_everywhere() {
    let root = "font:30px/45px Own";
    for (value, expected) in [("10rex", 144.0), ("10rcap", 216.0), ("10ric", 300.0), ("10rlh", 450.0), ("10rch", 10.0 * font(2, None).advance(2, 30.0)), ("10rem", 300.0)] {
        let found = style(root, "font:700 20px Bare", &format!("width:{value}")).width;
        same(&found.resolve(0.0, 20.0, 30.0).map(Length::Px).unwrap(), expected);
    }
    // At the root itself they are its own, and those of the first font in its font.
    let (doc, styles) = styles_in(Some(&book()), "<html id=a style='font:30px/45px Own;width:10rex;height:2rlh'><body></body></html>");
    same(&styles[find(&doc, "a")].width, 144.0);
    same(&styles[find(&doc, "a")].height, 90.0);
    let (doc, styles) = styles_in(Some(&book()), "<html id=a style='font-family:Own;font-size:3ric'><body></body></html>");
    assert_eq!(styles[find(&doc, "a")].font_size, 48.0);
}

#[test]
fn every_property_with_lengths_takes_them_alone_and_in_calculations() {
    let own = "font:20px/30px Own;position:absolute;border:1ex solid;margin:1ex 2cap;padding:1lh;min-width:1ex;max-width:calc(100ex - 4px);height:max(1lh, 1cap);
        inset:1ex auto auto 1lh;border-radius:1ex;word-spacing:1ex;gap:1ex 1lh;grid-template-columns:10ex minmax(1lh, 1fr);object-position:1ex 1lh;scroll-margin:1ex;
        transform:translate(1ex, 1lh);translate:calc(1ex + 50%);flex-basis:3lh;tab-size:2ex;border-spacing:1ex;background-size:1ex 1lh";
    let found = style("", "", &own.replace('\n', " "));
    for (value, expected) in [
        (&found.border_width[0], 9.6), (&found.margin[0], 9.6), (&found.margin[1], 28.8), (&found.padding[3], 30.0), (&found.min_width, 9.6), (found.max_width.as_ref().unwrap(), 956.0),
        (&found.height, 30.0), (&found.inset[0], 9.6), (&found.inset[3], 30.0), (&found.gap[0], 9.6), (&found.gap[1], 30.0), (&found.scroll_margin[2], 9.6), (&found.flex_basis, 90.0),
        (&found.border_spacing[0], 9.6), (&found.object_position[0].offset, 9.6), (&found.object_position[1].offset, 30.0), (found.border_radius[0].as_ref().unwrap(), 9.6),
    ] { same(value, expected); }
    assert!(matches!(&found.transform, Transform::Translate { x: Length::Px(x), y: Length::Px(y) } if (x - 9.6).abs() < 0.01 && *y == 30.0), "{:?}", found.transform);
    assert!(!matches!(found.translate, Transform::None));
    // Units of the font, the window and percentages in one value.
    let mixed = width_of("line-height:30px", "calc(10ex + 1lh + 1vw + 10%)");
    assert!((mixed.resolve(200.0, 20.0, 16.0).unwrap() - (96.0 + 30.0 + 8.0 + 20.0)).abs() < 0.01, "{mixed:?}");
    same(&width_of("line-height:30px", "clamp(1ex, 5lh, 10cap)"), 144.0);
    for unit in UNITS {
        for name in ["width", "margin-left", "font-size", "line-height", "text-indent", "border-top-width", "translate", "gap"] {
            assert!(supports::declaration(name, &format!("2{unit}")), "{name}: 2{unit}");
            assert!(supports::declaration(name, &format!("calc(1px + 2{unit})")), "{name}: calc of {unit}");
        }
        assert!(!supports::declaration("width", &format!("-1{unit}")) && !supports::declaration("width", &format!("1{unit}s")) && !supports::declaration("width", &format!("1 {unit}")));
    }
}

#[test]
fn letters_of_the_browser_count_where_no_font_is() {
    let (doc, styles) = styles_in(None, "<html><body><p id=a style='font-size:16px;width:10ch;height:1lh;margin:1ex 1cap 1ic'>A</p></body></html>");
    let page = crate::layout::layout(&doc, 400);
    let found = &styles[find(&doc, "a")];
    same(&found.width, 120.0);
    // Two lines of the element are as high as two lines of text.
    same(&found.height, 20.0);
    for (value, expected) in found.margin.iter().zip([10.0, 14.0, 16.0, 14.0]) { same(value, expected); }
    assert!(page.height > 0);
}

#[test]
fn equal_elements_and_their_children_have_equal_sizes() {
    let items: String = (0..40).map(|_| "<li><b>A</b></li>").collect();
    let (doc, styles) = styles_in(Some(&book()), &format!("<html><head><style>li{{font:20px/30px Own;width:10ex}}b{{height:2lh;font-size:2ex}}</style></head><body><ul>{items}</ul></body></html>"));
    let mut seen = 0;
    for (node, style) in styles.iter().enumerate() {
        match &doc.nodes[node].kind {
            NodeKind::Element { tag, .. } if tag == "li" => same(&style.width, 96.0),
            NodeKind::Element { tag, .. } if tag == "b" => { seen += 1; same(&style.height, 60.0); assert!((style.font_size - 19.2).abs() < 0.01); }
            _ => {}
        }
    }
    assert_eq!(seen, 40);
}

#[test]
fn styles_know_whether_a_font_gave_them_a_size() {
    let sized = |width: &str| {
        let doc = crate::html::parse(&format!("<html><body><p style='width:{width}'>A</p></body></html>"));
        compute_with_environment_and_properties(&doc, &HashMap::new(), None, Surroundings { window: None, fonts: Some(&book()) }).computed_properties.sized_by_fonts()
    };
    for (value, expected) in [("10px", false), ("10em", false), ("10vw", false), ("10ch", true), ("calc(1px + 1rlh)", true)] { assert_eq!(sized(value), expected, "{value}"); }
}

#[test]
fn drawings_have_the_units_of_the_page() {
    let size = |outer: &str, shape: &str, key: &str| {
        let doc = crate::html::parse(&format!("<html style='font:30px/45px Own'><body><p style='font:20px/30px Own;--w:3ex'><svg style='{outer}'><rect id=a {shape}></rect></svg></p></body></html>"));
        let around = Surroundings { window: None, fonts: Some(&book()) };
        let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, around);
        output.computed_properties.read_svg_geometry(find(&doc, "a")).unwrap().unwrap().resolve(key, 0.0).unwrap().unwrap()
    };
    for (outer, shape, expected) in [
        ("", "width='10ex'", 96.0), ("", "style='width:10cap'", 144.0), ("", "style='width:calc(1lh + 1px)'", 31.0), ("", "width='1rlh'", 45.0),
        ("", "style='width:var(--w)'", 28.8), ("", "style='width:Calc(.5EX + 1px)'", 5.8), ("font-size:40px", "width='10ex'", 192.0), ("", "width='10ic'", 200.0),
    ] {
        let found = size(outer, shape, "width");
        assert!((found - expected).abs() < 0.01, "{outer} {shape}: {found}");
    }
}

#[test]
fn formulas_have_the_units_of_the_page() {
    let (doc, styles) = styles_in(Some(&book()), "<html id=r style='font:30px/45px Own'><body><math id=m style='font:20px/30px Own'><mspace id=s width='10ex'></mspace></math></body></html>");
    let (own, root) = (&styles[find(&doc, "s")], &styles[find(&doc, "r")]);
    for (value, expected) in [("10ex", 96.0), ("10cap", 144.0), ("2lh", 60.0), ("-1ex", -9.6), ("10rex", 144.0), ("calc(1ex + 1rlh)", 54.6)] {
        let width = math_attribute_length(value, None, &book(), own, Some(root)).unwrap();
        let found = width.resolve(0.0, own.font_size, 30.0).unwrap();
        assert!((found - expected).abs() < 0.01, "{value}: {found}");
    }
}
