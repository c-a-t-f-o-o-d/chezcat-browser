use super::*;
use crate::font::layout::tests::{lookup, single, table};
use crate::font::tests::fixture_font_with;
use crate::paint::{ClipRect, Quarters};

/// The Chinese character has the picture of the V and the corner bracket that
/// of the o.
const MORE: [(u32, u32); 4] = [(0x65e5, 3), (0x300c, 4), (0x301, 5), (0x5d0, 2)];

fn font(tables: Vec<([u8; 4], Vec<u8>)>, orientation: TextOrientation) -> FontSpec {
    let mut book = Book::empty();
    book.add("Own".into(), 400, false, Arc::new(crate::font::Font::parse(&fixture_font_with(&MORE, tables)).unwrap())).unwrap();
    FontSpec::new(&book, &["Own".into()], 400, false, 100.0).unwrap().with_orientation(orientation, Combine::None)
}

fn form() -> Vec<([u8; 4], Vec<u8>)> { vec![(*b"GSUB", table(b"DFLT", &[(b"vert", &[0])], vec![lookup(1, 0, vec![single(&[(4, 2)])])]))] }

/// Heights and starts of the glyphs. The third one is 80 high.
fn heights() -> Vec<([u8; 4], Vec<u8>)> {
    let words = |words: &[u16]| words.iter().flat_map(|word| word.to_be_bytes()).collect::<Vec<u8>>();
    let mut header = vec![0u16; 18];
    (header[0], header[17]) = (1, 4);
    vec![(*b"vhea", words(&header)), (*b"vmtx", words(&[1000, 0, 500, 0, 1200, 150, 800, 100, 60, 0, 70, 80]))]
}

fn places(shape: &Shape) -> Vec<i32> { (0..=shape.len()).map(|at| shape.x(at)).collect() }
fn upright(shape: &Shape) -> Vec<(u16, bool)> { shape.glyphs.iter().map(|glyph| (glyph.id, glyph.upright.is_some())).collect() }

#[test]
fn letters_stand_or_lie_as_unicode_and_the_property_say() {
    use TextOrientation::*;
    let level = font(Vec::new(), Sideways).measure("A");
    let mixed = font(Vec::new(), Mixed).shape("A\u{65e5}o");
    assert_eq!(upright(&mixed), [(2, false), (3, true), (4, false)]);
    assert_eq!(places(&mixed), [0, level, level + 100, level + 160]);
    assert_eq!(upright(&font(Vec::new(), Upright).shape("A o")).iter().filter(|glyph| glyph.1).count(), 3);
    assert_eq!(places(&font(Vec::new(), Upright).shape("A o")), [0, 100, 200, 300]);
    assert!(upright(&font(Vec::new(), Sideways).shape("A\u{65e5}o")).iter().all(|glyph| !glyph.1));
    // A bracket stands only with a form for it.
    assert_eq!(upright(&font(Vec::new(), Mixed).shape("\u{300c}")), [(4, false)]);
    assert_eq!(upright(&font(form(), Mixed).shape("\u{300c}")), [(2, true)]);
    // Upright Hebrew goes down too.
    assert_eq!(places(&font(Vec::new(), Upright).with_right_to_left(true).shape("\u{5d0}A")), [0, 100, 200]);
}

#[test]
fn a_letter_takes_the_height_that_its_font_gives() {
    let font = font(heights(), TextOrientation::Upright);
    assert_eq!(places(&font.shape("\u{65e5}A\u{65e5}")), [0, 80, 200, 280]);
    // Marks stay with their letter, and end where it does.
    assert_eq!(places(&font.shape("\u{65e5}\u{301}A")), [0, 80, 80, 200]);
    assert_eq!(places(&font.resized(50.0).shape("\u{65e5}A")), [0, 40, 100]);
}

#[test]
fn every_way_to_measure_gives_the_same_length() {
    for orientation in [TextOrientation::Mixed, TextOrientation::Upright, TextOrientation::Sideways] {
        for tables in [Vec::new(), form(), heights()] {
            let font = font(tables, orientation);
            for text in ["A\u{65e5}\u{65e5} o\u{301}V\u{300c}A", "\u{65e5}\u{ad}A\u{200b}\u{65e5}\u{301}", "oV\u{5d0}\u{65e5}", "\u{416}\u{4e8c}\u{65e5}"] {
                let (mut pen, mut read) = (Pen::default(), String::new());
                for character in text.chars() {
                    read.push(character);
                    let shape = font.shape(&read);
                    assert_eq!((font.advance_pen(&mut pen, character), font.measure(&read)), (shape.width(), shape.width()), "{orientation:?} {read:?}");
                    assert_eq!(shape.len(), read.chars().count());
                }
                let spaced = font.shape(text).with_letter_spacing(10);
                assert!(spaced.width() > font.shape(text).width());
            }
        }
    }
}

/// Upright letters are drawn as they are in ordinary text, in the middle of
/// the line and below the letter before them.
#[test]
fn upright_letters_are_drawn_unturned_in_the_middle_of_the_line() {
    let ink = |canvas: &Canvas| {
        let found: Vec<(i32, i32, u32)> = canvas.pixels.iter().enumerate().filter(|(_, pixel)| **pixel != 0xffffff)
            .map(|(at, pixel)| ((at % canvas.width) as i32, (at / canvas.width) as i32, *pixel)).collect();
        let (left, top) = (found.iter().map(|at| at.0).min().unwrap(), found.iter().map(|at| at.1).min().unwrap());
        let right = found.iter().map(|at| at.0).max().unwrap() + 1;
        (found.into_iter().map(|(x, y, pixel)| (x - left, y - top, pixel)).collect::<Vec<_>>(), [left, top, right])
    };
    let canvas = || { let mut canvas = Canvas::new(400, 400); canvas.pixels.fill(0xffffff); canvas };
    for tables in [Vec::new(), heights()] {
        let own = font(tables, TextOrientation::Upright);
        let shape = own.shape("A\u{65e5}");
        let mut level = canvas();
        FontSpec { stance: Stance::Level, upright: None, all_upright: false, ..own.clone() }.shape("\u{65e5}").draw(&mut level, 50, 50, 0);
        let (expected, _) = ink(&level);
        let mut down = canvas();
        let area = ClipRect::new(100, 20, shape.height(), shape.width());
        down.turned(Quarters::new(area, 1), |canvas| shape.draw_range(canvas, 100, 20, 0, 1, 2));
        let (found, [left, top, right]) = ink(&down);
        assert_eq!(found, expected);
        // The V is as wide on both sides of the middle of the line.
        let middle = 100 + shape.height() - (shape.ascent - shape.central);
        assert!(((left + right) / 2 - middle).abs() <= 1, "{left} {right} {middle}");
        assert!(top >= 20 + shape.x(1) && top < 20 + shape.x(2), "{top}");
        // The bounds for groups with opacity hold the picture.
        let bounds = Quarters::new(ClipRect::new(0, 0, shape.height(), shape.width()), 1).out(shape.paint_bounds());
        assert!(bounds.left <= left - 100 && bounds.right >= right - 100 && bounds.top <= top - 20);
    }
}

#[test]
fn mixed_vertical_text_uses_upright_metrics_and_keeps_marks_with_their_base() {
    let mut tables = heights();
    tables.extend(form());
    let face = font(tables, TextOrientation::Mixed);
    let shape = face.shape("A\u{65e5}\u{301}\u{300c}");
    let first = face.measure("A");
    assert_eq!(places(&shape), [0, first, first + 80, first + 80, first + 200]);
    assert_eq!(upright(&shape), [(2, false), (3, true), (5, true), (2, true)]);
}

#[test]
fn vertical_and_rotated_substitutions_are_exclusive_and_keep_source_offsets() {
    let table = table(b"DFLT", &[(b"vert", &[0]), (b"vrtr", &[1]), (b"vrt2", &[2])], vec![
        lookup(1, 0, vec![single(&[(2, 6), (3, 4)])]),
        lookup(1, 0, vec![single(&[(2, 3), (4, 6)])]),
        lookup(1, 0, vec![single(&[(3, 7), (4, 7)])]),
    ]);
    let shape = font(vec![(*b"GSUB", table)], TextOrientation::Mixed).shape("A\u{65e5}");
    assert_eq!(upright(&shape), [(3, false), (4, true)]);
    let spans: Vec<_> = shape.glyphs.iter().map(|g| (g.first, g.count)).collect();
    assert_eq!(spans, [(0, 1), (1, 1)]);
    assert_eq!(shape.hit(shape.x(1)), 1);
}
