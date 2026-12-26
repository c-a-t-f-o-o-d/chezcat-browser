use super::super::fitting::tests::{data, glyph};
use super::super::variations::tests::{long, words};
use super::*;

const RED: u32 = 0xffff0000;

fn svg(content: &str) -> Vec<u8> { format!("<svg xmlns='http://www.w3.org/2000/svg'>{content}</svg>").into_bytes() }
fn square(number: u16, color: &str) -> String { format!("<rect id='glyph{number}' y='-100' width='100' height='100' fill='{color}'/>") }

/// The table with ranges of glyphs, each with the number of its document.
fn table(ranges: &[[i32; 3]], documents: &[Vec<u8>]) -> Vec<u8> {
    let mut out = [words(&[0]), long(10), long(0), words(&[ranges.len() as i32])].concat();
    let start = |number: usize| 2 + 12 * ranges.len() + documents[..number].iter().map(Vec::len).sum::<usize>();
    for [first, last, number] in ranges {
        out.extend(words(&[*first, *last]));
        out.extend([long(start(*number as usize) as u32), long(documents[*number as usize].len() as u32)].concat());
    }
    out.extend(documents.concat());
    out
}

/// Glyph 2 has an outline of 400 units, and all others are empty.
fn font_of(more: &[(&[u8; 4], Vec<u8>)]) -> Font {
    Font::parse(&data(&[glyph(&[&[(0, 0), (0, 400), (400, 400), (400, 0)]], &[])], more)).unwrap()
}

/// The table for glyph 2, with a square in the color of the text and a red one.
pub(crate) fn one_document() -> Vec<([u8; 4], Vec<u8>)> {
    let content = "<g id='glyph2'><rect y='-250' width='250' height='250' fill='currentColor'/><rect y='-250' x='250' width='250' height='250' fill='red'/></g>";
    vec![(*b"SVG ", table(&[[2, 2, 0]], &[svg(content)]))]
}

fn color(font: &Font, glyph: u16) -> Option<u32> {
    font.color_glyph(glyph, 100.0, 0x112233).map(|image| {
        if image.pixels.is_empty() { return 0; }
        assert_eq!((image.left, image.top, image.width, image.height), (0, -10, 10, 10));
        image.pixels[55]
    })
}

/// Stored blocks, which every reader of the format has to know.
fn zipped(data: &[u8]) -> Vec<u8> {
    let count = data.len() as u16;
    [&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255, 1][..], &count.to_le_bytes(), &(!count).to_le_bytes(), data, &crate::compression::crc32(data).to_le_bytes(), &(data.len() as u32).to_le_bytes()].concat()
}

#[test]
fn the_list_leads_to_documents() {
    let shared = svg(&[square(2, "red"), square(3, "#0f0"), square(6, "blue")].concat());
    let font = font_of(&[(b"SVG ", table(&[[2, 3, 0], [4, 4, 1], [6, 7, 0]], &[shared, zipped(&svg(&square(4, "currentColor")))]))]);
    assert!(font.has_colors());
    assert_eq!([2, 3, 4, 5, 6, 7].map(|glyph| color(&font, glyph)), [Some(RED), Some(0xff00ff00), Some(0xff112233), None, Some(0xff0000ff), None]);
    assert!(font.color_glyph(4, 100.0, 0).unwrap().foreground && !font.color_glyph(2, 100.0, 0).unwrap().foreground);
    // Glyphs keep their outline and width for all other uses.
    assert_eq!(font.advance(2, 100.0), font_of(&[]).advance(2, 100.0));
    assert!(!font.rasterize(2, 100.0).unwrap().coverage.is_empty());
}

#[test]
fn other_forms_come_first() {
    let palette = [words(&[0, 1, 1, 1]), long(14), words(&[0]), vec![255, 0, 0, 255]].concat();
    let layers = [words(&[0, 1]), long(14), long(20), words(&[1, 3, 0, 1, 2, 0])].concat();
    let documents = table(&[[2, 3, 0]], &[svg(&[square(2, "var(--color0, red)"), square(3, "red")].concat())]);
    let both = font_of(&[(b"SVG ", documents.clone()), (b"CPAL", palette.clone()), (b"COLR", layers)]);
    // Glyph 3 has the outline of glyph 2 as its only layer, in blue.
    assert_eq!(both.color_glyph(3, 100.0, 0).map(|image| (image.width, image.pixels[0])), Some((40, 0xff0000ff)));
    assert_eq!(color(&both, 2), Some(0xff0000ff));
    // Documents know the palette without layers, and their own colors without
    // a palette.
    assert_eq!(color(&font_of(&[(b"SVG ", documents.clone()), (b"CPAL", palette)]), 2), Some(0xff0000ff));
    assert_eq!(color(&font_of(&[(b"SVG ", documents)]), 2), Some(RED));
}

#[test]
fn wrong_tables_leave_outlines() {
    let right = table(&[[2, 2, 0], [5, 5, 1]], &[svg(&square(2, "red")), svg("<g id='glyph5'/>")]);
    let font = font_of(&[(b"SVG ", right.clone())]);
    // An empty glyph is one.
    assert_eq!([color(&font, 2), color(&font, 5)], [Some(RED), Some(0)]);
    let mut version = right.clone();
    version[1] = 1;
    let none = [words(&[0]), long(10), long(0), words(&[0])].concat();
    for wrong in [version, none, right[..9].to_vec(), Vec::new()] { assert!(!font_of(&[(b"SVG ", wrong)]).has_colors()); }
    // Damage in one document leaves the others.
    let damaged = [svg("<g id='glyph2'>"), svg(&square(3, "red")), zipped(&svg(&square(4, "red")))[..40].to_vec(), svg(&square(9, "red"))];
    let font = font_of(&[(b"SVG ", table(&[[2, 2, 0], [3, 3, 1], [4, 4, 2], [5, 5, 3]], &damaged))]);
    assert_eq!([2, 3, 4, 5].map(|glyph| color(&font, glyph)), [None, Some(RED), None, None]);
    assert!(!font.rasterize(2, 100.0).unwrap().coverage.is_empty());
    for index in 0..34 { for value in [0, 1, 0x7f, 0xff] { let mut wrong = right.clone(); wrong[index] = value; let _ = [2, 5].map(|glyph| font_of(&[(b"SVG ", wrong.clone())]).color_glyph(glyph, 20.0, 0)); } }
    for end in 0..right.len() { let _ = font_of(&[(b"SVG ", right[..end].to_vec())]).color_glyph(2, 20.0, 0); }
}
