//! Sizes, boxes, tables and glyph construction after MathML Core, with the
//! constructed font. Its letters are 70 high and 68 wide at 100 pixels.
use super::tests::{block, book, glyphs, picture, picture_with, rules};
use super::*;

fn measure(picture: &Picture) -> (i32, i32, i32) { (picture.width, picture.ascent, picture.height) }

#[test]
fn mathml_letters_count_with_their_ink_and_wrapping_text_with_its_line() {
    assert_eq!(measure(&picture("<mn>1</mn>")), (68, 70, 70));
    // Text with a place to wrap is a block with the height of a text line.
    assert_eq!(measure(&picture("<mtext>1 1</mtext>")).1, 90);
    assert_eq!(measure(&picture("<mtext>1 1</mtext>")).2, 110);
    assert_eq!(measure(&picture("<mn></mn>")), (0, 0, 0));
    // The place of the text for selection keeps the height of the line.
    let word = &picture("<mn>1</mn>").words[0];
    assert_eq!((word.y, word.ascent, word.descent), (-20, 90, 20));
    // Rows of a matrix are as high as their letters and the cell padding.
    let row = |count: usize| picture(&format!("<mtable>{}</mtable>", "<mtr><mtd style=padding:5px><mn>1</mn></mtd></mtr>".repeat(count))).height;
    assert_eq!((row(1), row(3)), (80, 240));
}

#[test]
fn mathml_borders_are_ink_but_padding_and_backgrounds_are_not() {
    let parts = |style: &str| glyphs(&picture(&format!("<mo>(</mo><mrow style='{style}'><mn>1</mn></mrow>"))).len();
    assert_eq!(parts(""), 2);
    assert_eq!(parts("padding:90px 0;background:#0f0"), 2);
    assert!(parts("border-top:1px solid;padding:90px 0") > 2);
    let plain = picture("<mfrac><mrow style='padding-bottom:30px'><mn>1</mn></mrow><mn>1</mn></mfrac>");
    assert_eq!(glyphs(&plain)[0].2, -40.0, "padding does not raise the numerator");
}

#[test]
fn mathml_parts_take_the_sizes_of_style_rules() {
    let second = |first: &str| glyphs(&picture(&format!("{first}<mn>A</mn>"))).last().unwrap().1;
    for (style, at) in [("width:200px", 200.0), ("width:2em", 200.0), ("min-width:150px", 150.0), ("max-width:30px", 30.0), ("width:50%", 68.0),
        ("width:200px;padding:0 10px", 220.0), ("width:200px;padding:0 10px;box-sizing:border-box", 200.0), ("width:auto", 68.0), ("width:calc(1em + 7px)", 107.0)] {
        assert_eq!(second(&format!("<mrow style='{style}'><mn>1</mn></mrow>")), at, "{style}");
        assert_eq!(second(&format!("<mn style='{style}'>1</mn>")), at, "{style}");
    }
    assert_eq!(measure(&picture("<mrow style='height:150px'><mn>1</mn></mrow>")), (68, 70, 150));
    assert_eq!(measure(&picture("<mrow style='min-height:100px;max-width:5px'><mspace width=9px height=20px /></mrow>")).2, 100);
    // Content starts at the start of the box, from the right in Arabic formulas.
    let rtl = picture_with("dir=rtl", "<mrow style='width:200px'><mn>1</mn></mrow>", 1.0);
    assert_eq!(glyphs(&rtl)[0].1, 132.0);
    // Fractions and limits stay in the middle, and the bar fills the box.
    let fraction = picture("<mfrac style='width:200px'><mn>1</mn><mn>A</mn></mfrac>");
    assert_eq!(rules(&fraction)[0], [1.0, -27.0, 200.0, 4.0]);
    assert_eq!(glyphs(&fraction)[0].1, 1.0 + (200.0 - 48.28) / 2.0);
    let limit = picture("<munder style='width:200px'><mn>1</mn><mn>A</mn></munder>");
    assert_eq!(glyphs(&limit)[0].1, 66.0);
    // At twice the size every length doubles.
    assert_eq!(picture_with("", "<mrow style='width:200px;height:90px'><mn>1</mn></mrow>", 2.0).width, 400);
}

#[test]
fn mathml_spaces_and_padded_boxes_prefer_style_rules_over_attributes() {
    assert_eq!(measure(&picture("<mspace width=10px height=20px depth=5px />")), (10, 20, 25));
    assert_eq!(measure(&picture("<mspace width=10px height=20px depth=5px style='width:50px;height:60px' />")), (50, 20, 60));
    assert_eq!(measure(&picture("<mspace style='width:50px;height:60px' />")), (50, 0, 60));
    assert_eq!(measure(&picture("<mspace width=10% height=-5px />")), (0, 0, 0));
    let padded = picture("<mpadded width=100px lspace=5px style='width:300px'><mn>1</mn></mpadded>");
    assert_eq!((padded.width, glyphs(&padded)[0].1), (300, 5.0));
    let rtl = picture_with("dir=rtl", "<mpadded lspace=5px style='width:300px'><mn>1</mn></mpadded>", 1.0);
    assert_eq!(glyphs(&rtl)[0].1, 300.0 - 5.0 - 68.0);
}

#[test]
fn mathml_length_attributes_calculate_and_follow_the_window() {
    let width = |value: &str| picture(&format!("<mspace width='{value}' />")).width;
    for (value, pixels) in [("calc(1em + 10px)", 110), ("CALC(2 * 15px)", 30), ("1e2px", 100), (" 5px ", 5), ("+5px", 5), (".5em", 50), ("1in", 96),
        ("calc(1em + 10%)", 0), ("5", 0), ("0", 0), ("5 px", 0), ("wide", 0), ("auto", 0), ("10vw", 0)] {
        assert_eq!(width(value), pixels, "{value}");
    }
    // The space of an operator can mix its default with a length.
    let plus = |space: &str| glyphs(&picture(&format!("<mn>1</mn><mo lspace='{space}'>+</mo><mn>1</mn>")))[1].1;
    let usual = 400.0 / 18.0;
    for (space, wide) in [("200%", 2.0 * usual), ("calc(50% + 10px)", usual / 2.0 + 10.0), ("none", usual), ("-5px", -5.0)] {
        assert!((plus(space) - 68.0 - wide).abs() < 0.01, "{space} {}", plus(space));
    }
    let mut doc = crate::html::parse("<!doctype html><math><mspace width=10vw height='calc(5vh + 1px)' /></math>");
    doc.media_environment = Some(crate::css::MediaEnvironment::desktop_viewport(800, 600, 1.0));
    let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(Arc::new).collect();
    let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
    assert_eq!(measure(&layout(&doc, &styles, &book(), 1.0, root, &HashMap::new())), (80, 31, 31));
}

/// A glyph with its position and height.
type Placed = (u16, f64, f64, f64);
const BOX: &str = "<mspace width=20px height=10px />";
fn cell(attributes: &str, style: &str) -> String { format!("<mtd {attributes} style='padding:0;{style}'>{BOX}</mtd>") }
fn table(style: &str, rows: &[String]) -> Picture {
    picture(&format!("<mtable style='{style}'>{}</mtable>", rows.iter().map(|row| format!("<mtr>{row}</mtr>")).collect::<String>()))
}

#[test]
fn mathml_table_spans_are_read_like_html_spans() {
    let one = cell("", "");
    // The height of the marked cell shows how many of the three rows it spans.
    for (span, rows) in [("rowspan=0", 3), ("rowspan=2", 2), ("rowspan=2x", 2), ("rowspan=' +3'", 3), ("rowspan=-2", 1), ("rowspan=x", 1),
        ("rowspan=70000", 3), ("rowspan=99999999999999999999999", 3), ("", 1)] {
        let table = table("", &[format!("{}{one}", cell(span, "background:#0f0")), one.clone(), one.clone()]);
        assert_eq!(rules(&table)[0][3], 10.0 * f64::from(rows), "{span}");
    }
    for (span, columns) in [("columnspan=2", 2), ("columnspan=0", 1), ("colspan=2", 2), ("columnspan=2.9", 2), ("columnspan=''", 1), ("columnspan=3 colspan=1", 3)] {
        let table = table("", &[format!("{one}{one}{one}"), cell(span, "background:#0f0")]);
        assert_eq!(rules(&table)[0][2], 20.0 * f64::from(columns), "{span}");
    }
}

#[test]
fn mathml_tables_take_sizes_and_spacing() {
    let (one, green) = (cell("", ""), cell("", "background:#0f0"));
    let grid = |table: &str, first: &str| self::table(table, &[format!("{first}{one}"), format!("{one}{one}")]);
    // The rows are centered on the axis at 25. The box reaches the baseline.
    assert_eq!(measure(&grid("", &one)), (40, 35, 35));
    assert_eq!(measure(&grid("border-spacing:4px 6px", &one)), (52, 44, 44));
    assert_eq!(rules(&grid("border-spacing:4px 6px", &green))[0], [4.0, -38.0, 20.0, 10.0]);
    assert_eq!(rules(&grid("", &cell("", "background:#0f0;width:70px;height:30px")))[0], [0.0, -45.0, 70.0, 30.0]);
    // A rule cannot make a cell smaller than its content.
    assert_eq!(measure(&grid("width:5px;height:5px", &cell("", "width:5px;height:5px"))), (40, 35, 35));
    // Extra size of the table goes to its columns and rows.
    let large = grid("width:100px;height:60px", &green);
    assert_eq!((measure(&large), rules(&large)[0]), ((100, 55, 60), [0.0, -55.0, 50.0, 30.0]));
    let tall = picture(&format!("<mtable><mtr style='height:50px;background:#0f0'>{one}</mtr></mtable>"));
    assert_eq!((tall.height, rules(&tall)[0][3]), (50, 50.0));
    // The spacing of a table around the formula stays outside of it.
    let doc = "<table style='border-spacing:9px'><tr><td><math id=m><mtable><mtr><mtd style=padding:0><mspace width=20px height=10px /></mtd></mtr></mtable></math></table>";
    let doc = crate::html::parse(doc);
    let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(Arc::new).collect();
    let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
    assert_eq!(layout(&doc, &styles, &book(), 1.0, root, &HashMap::new()).width, 20);
}

#[test]
fn mathml_glyph_assemblies_repeat_and_overlap_within_their_limits() {
    let font = Font::parse_math(&crate::font::tests::math_fixture()).unwrap();
    let math = MathFont::new(&font);
    let shape = |glyph, vertical, target| { let shape = math.stretch(glyph, vertical, target).unwrap();
        (shape.parts.len(), ((if vertical { shape.ascent + shape.descent } else { shape.width }) * 1000.0).round()) };
    // The glyph itself, then its next form, then two ends with a middle part
    // that is left out, drawn once and drawn three times.
    for (target, parts, size) in [(0.5, 1, 700.0), (0.9, 1, 700.0), (1.1, 2, 1300.0), (1.5, 3, 1800.0), (3.0, 5, 3000.0)] {
        assert_eq!(shape(3, true, target), (parts, size), "{target}");
    }
    for (target, parts, size) in [(0.5, 1, 600.0), (2.0, 4, 2100.0)] { assert_eq!(shape(4, false, target), (parts, size), "{target}"); }
    // No joint shares more than the connectors allow or less than the minimum.
    for step in 11..200 {
        let target = f64::from(step) / 10.0;
        for (glyph, vertical, advances) in [(3, true, [0.7, 0.6]), (4, false, [0.6, 0.6])] {
            let shape = math.stretch(glyph, vertical, target).unwrap();
            let length = if vertical { shape.ascent } else { shape.width };
            assert!(length >= target - 1e-9, "{glyph} {target} {length}");
            for (index, pair) in shape.parts.windows(2).enumerate() {
                // A part stands on its ink, which can start below its baseline.
                let start = |part: (u16, f64)| part.1 + if vertical { font.bounds(part.0).unwrap()[1] } else { 0.0 };
                let shared = advances[usize::from(index > 0)] - (start(pair[1]) - start(pair[0]));
                assert!((0.05 - 1e-9..=0.1 + 1e-9).contains(&shared), "{glyph} {target} {shared}");
            }
        }
    }
    assert!(math.stretch(2, true, 2.0).is_none() && math.stretch(4, true, 2.0).is_none() && math.stretch(3, false, 2.0).is_none());
    assert_eq!(math.script_scales(), Some([0.7, 0.5]));
}

#[test]
fn mathml_fonts_without_math_data_use_the_fallback_metrics() {
    let font = Font::parse(&crate::font::tests::fixture_font()).unwrap();
    let math = MathFont::new(&font);
    let (x, rule) = (math.x_height(), font.underline_thickness().unwrap_or(0.04));
    use Constant::*;
    for (constant, value) in [(AxisHeight, x / 2.0), (AccentBaseHeight, x), (SubscriptTopMax, 0.8 * x), (SuperscriptBottomMin, x / 4.0),
        (SubSuperscriptGapMin, 4.0 * rule), (SpaceAfterScript, 1.0 / 24.0), (StackGapMin, 3.0 * rule), (StackDisplayStyleGapMin, 7.0 * rule),
        (FractionRuleThickness, rule), (FractionNumDisplayStyleGapMin, 3.0 * rule), (RadicalVerticalGap, 1.25 * rule),
        (RadicalDisplayStyleVerticalGap, rule + x / 4.0), (RadicalKernBeforeDegree, 5.0 / 18.0), (RadicalKernAfterDegree, -10.0 / 18.0),
        (FractionNumeratorShiftUp, 0.0), (UpperLimitGapMin, 0.0)] {
        assert!((math.constant(constant) - value).abs() < 1e-9, "{constant:?}");
    }
    assert_eq!((math.degree_raise(), math.italic(2), math.accent(2), math.script_scales()), (0.6, 0.0, None, None));
}

#[test]
fn mathml_rows_of_large_operators_keep_their_space_and_center() {
    // The display form of the sum is centered on nothing but its own baseline,
    // and its limits stand above and below it.
    let sum = glyphs(&block("<munderover><mo>∑</mo><mn>1</mn><mn>A</mn></munderover><mn>1</mn>"));
    assert_eq!((sum[0].0, sum[0].3), (3, 100.0));
    assert!(sum[1].2 > 0.0 && sum[2].2 < -70.0 && sum[3].2 == 0.0, "{sum:?}");
    assert!(sum[3].1 > sum[0].1 + 60.0, "{sum:?}");
}

#[test]
fn mathml_invalid_children_stay_visible_as_a_row() {
    let one = "<mn>1</mn>";
    for (name, content, count) in [("mfrac", one.repeat(1), 1), ("mfrac", one.repeat(3), 3), ("mroot", one.repeat(1), 1), ("mroot", one.repeat(3), 3),
        ("msub", one.repeat(1), 1), ("msup", one.repeat(3), 3), ("msubsup", one.repeat(2), 2), ("munder", one.repeat(3), 3), ("mover", one.repeat(1), 1),
        ("munderover", one.repeat(4), 4), ("mmultiscripts", format!("<mprescripts/>{one}{one}"), 2), ("mmultiscripts", one.repeat(4), 4),
        ("mmultiscripts", format!("{one}<mprescripts/>{one}{one}<mprescripts/>{one}{one}"), 5), ("mtable", one.repeat(2), 2), ("unknown", one.repeat(2), 2)] {
        let row = glyphs(&picture(&format!("<{name}>{content}</{name}>")));
        assert_eq!(row.len(), count, "{name} {count}");
        if name != "mtable" { assert!(row.iter().all(|glyph| glyph.2 == 0.0), "{name} {row:?}"); }
        assert!(row.windows(2).all(|pair| pair[0].1 < pair[1].1 || pair[0].2 < pair[1].2), "{name} {row:?}");
        assert!(rules(&picture(&format!("<{name}>{content}</{name}>"))).is_empty(), "{name}");
    }
    // Empty parts are valid. An empty fraction keeps the space of 1 around it.
    let root = picture("<msqrt></msqrt>").width;
    assert_eq!(picture("<mfrac></mfrac><msqrt></msqrt><mtable></mtable>").width, root + 2);
}

#[test]
fn mathml_scripts_on_both_sides_share_their_baselines() {
    let all = glyphs(&picture("<mmultiscripts><mn>1</mn><mn>1</mn><mn>1</mn><none/><mn>1</mn><mprescripts/><mn>1</mn><none/><mn>1</mn><mn>1</mn></mmultiscripts>"));
    // Two pairs before the base and two after it. Empty places draw nothing.
    assert_eq!(all.len(), 7);
    let base = all.iter().find(|glyph| glyph.3 == 100.0).unwrap();
    let (low, high): (Vec<&Placed>, Vec<&Placed>) = all.iter().filter(|glyph| glyph.3 == 71.0).partition(|glyph| glyph.2 > 0.0);
    assert_eq!((low.len(), high.len()), (3, 3));
    assert!(low.iter().all(|glyph| glyph.2 == low[0].2) && high.iter().all(|glyph| glyph.2 == high[0].2), "{all:?}");
    // Every pair takes its wider script and the space of 5 on its outer side.
    let wide = 68.0 * 0.71;
    let place = |list: &[&Placed]| { let mut at: Vec<f64> = list.iter().map(|glyph| glyph.1).collect(); at.sort_by(f64::total_cmp); at };
    let near = |found: Vec<f64>, wanted: [f64; 3]| assert!(found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.02), "{found:?} {wanted:?}");
    let start = 2.0 * (5.0 + wide);
    assert!((base.1 - start).abs() < 0.02, "{base:?}");
    near(place(&low), [5.0, 10.0 + wide, start + 68.0]);
    near(place(&high), [10.0 + wide, start + 68.0, start + 68.0 + wide + 5.0]);
}

#[test]
fn mathml_ink_can_leave_the_advance_and_the_box() {
    // The box of a padded part can be smaller than its letter. The letter is
    // drawn completely, and the next part starts at the end of the box.
    let small = picture("<mpadded width=10px height=10px depth=0><mn>1</mn></mpadded><mn>A</mn>");
    assert_eq!(glyphs(&small)[1].1, 10.0);
    assert_eq!((small.width, small.ascent), (78, 70));
    // A negative space lets letters overlap.
    let close = picture("<mn>1</mn><mpadded width=0><mn>1</mn></mpadded><mn>1</mn>");
    assert_eq!(glyphs(&close).iter().map(|glyph| glyph.1).collect::<Vec<_>>(), [0.0, 68.0, 68.0]);
}

#[test]
fn mathml_elements_have_boxes_in_their_order() {
    let parts = |picture: &Picture| picture.parts.iter().map(|part| [part.x, part.y, part.width, part.height].map(|value| (value * 100.0).round() / 100.0)).collect::<Vec<_>>();
    // The row, its padded letter and the letter after it.
    let row = picture("<mrow><mn style='margin-left:10px;padding:5px;border:1px solid'>1</mn><mn>1</mn></mrow>");
    assert_eq!(parts(&row), [[0.0, 0.0, 158.0, 82.0], [10.0, 0.0, 80.0, 82.0], [90.0, 6.0, 68.0, 70.0]]);
    assert_eq!((row.parts[1].border, row.parts[1].padding), ([1.0; 4], [5.0; 4]));
    assert_eq!((row.hit(5, 40), row.hit(50, 40), row.hit(100, 40), row.hit(100, 2), row.hit(158, 40), row.hit(-1, 0)),
        (Some(row.parts[0].node), Some(row.parts[1].node), Some(row.parts[2].node), Some(row.parts[0].node), None, None));
    // Mirrored formulas mirror the boxes.
    let rtl = picture_with("dir=rtl", "<mspace width=20px height=10px /><mspace width=30px height=10px />", 1.0);
    assert_eq!(parts(&rtl), [[30.0, 0.0, 20.0, 10.0], [0.0, 0.0, 30.0, 10.0]]);
    // A stretched operator has one box with its final size.
    let fence = picture("<mo>(</mo><mspace height=100px depth=50px />");
    assert_eq!((fence.parts.len(), fence.parts[0].height), (2, 180.0));
    // Boxes do not change what is painted.
    assert_eq!(glyphs(&picture("<mrow><mrow><mn>1</mn></mrow></mrow>")), glyphs(&picture("<mn>1</mn>")));
}
