//! MathML layout with a constructed font whose constants are round numbers.
//! At 100 pixels one font unit is a tenth of a pixel.
use super::*;

pub(super) fn book() -> Book {
    let mut book = Book::empty();
    book.add("Test".into(), 400, false, Arc::new(Font::parse_math(&crate::font::tests::math_fixture()).unwrap())).unwrap();
    book
}

pub(super) fn picture_with(attributes: &str, content: &str, zoom: f32) -> Picture {
    let doc = crate::html::parse(&format!("<!doctype html><style>math{{font:100px Test}}</style><math {attributes}>{content}</math>"));
    let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(std::sync::Arc::new).collect();
    let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).expect("a math element");
    layout(&doc, &styles, &book(), zoom, root, &HashMap::new())
}
pub(super) fn picture(content: &str) -> Picture { picture_with("", content, 1.0) }
pub(super) fn block(content: &str) -> Picture { picture_with("display=block", content, 1.0) }

/// Glyphs as number, position and height, and rules as width and height.
pub(super) fn glyphs(picture: &Picture) -> Vec<(u16, f64, f64, f64)> {
    let round = |value: f64| (value * 100.0).round() / 100.0;
    picture.marks.iter().filter_map(|mark| match &mark.ink {
        Ink::Glyph { glyph, size, .. } => Some((*glyph, round(mark.x), round(mark.y), round(size[1]))), _ => None }).collect()
}
pub(super) fn rules(picture: &Picture) -> Vec<[f64; 4]> {
    picture.marks.iter().filter_map(|mark| match &mark.ink {
        Ink::Rule { width, height } => Some([mark.x, mark.y, *width, *height].map(|value| (value * 100.0).round() / 100.0)), _ => None }).collect()
}

#[test]
fn mathml_rows_place_letters_on_one_baseline_with_operator_space() {
    // Infix plus has 4/18 em on both sides. A single mi letter is italic.
    let row = picture("<mi>f</mi><mo>+</mo><mn>1A</mn>");
    let start = 68.0f64 + 10.0 + 400.0 / 18.0;
    assert_eq!(glyphs(&row), [(3, 0.0, 0.0, 100.0), (4, (start * 100.0).round() / 100.0, 0.0, 100.0), (2, 182.44, 0.0, 100.0), (2, 250.44, 0.0, 100.0)]);
    assert_eq!((row.ascent, row.height), (70, 70));
    // At the start of a row the same operator is a sign without space.
    assert_eq!(glyphs(&picture("<mo>+</mo><mn>1</mn>"))[1].1, 60.0);
    assert_eq!(glyphs(&picture("<mtext> </mtext><mo>+</mo><mn>1</mn>"))[1].1, 60.0);
    assert_eq!(glyphs(&picture("<mo form=infix>+</mo><mn>1</mn>"))[1].1, 104.44);
    assert_eq!(glyphs(&picture("<mo lspace=1em rspace=0>+</mo><mn>1</mn>"))[1].1, 160.0);
    // Kerning applies within one token.
    assert_eq!(glyphs(&picture("<mtext>A V</mtext>")).len(), 2);
    assert_eq!(glyphs(&picture("<mtext>AV</mtext>"))[1].1, 60.0);
    // White space around and inside of a token collapses.
    assert_eq!(glyphs(&picture("<mtext>\n A \n\t V  </mtext>"))[1].1, 98.0);
}

#[test]
fn mathml_text_uses_the_glyphs_of_variation_sequences() {
    let mut book = Book::empty();
    book.add("Test".into(), 400, false, Arc::new(Font::parse_math(&crate::font::tests::sequence_fixture(true)).unwrap())).unwrap();
    let doc = crate::html::parse("<!doctype html><style>math{font:100px Test}</style><math><mtext>A\u{fe00}A\u{fe01}V\u{fe0f}</mtext></math>");
    let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(std::sync::Arc::new).collect();
    let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
    let picture = layout(&doc, &styles, &book, 1.0, root, &HashMap::new());
    assert_eq!(glyphs(&picture), [(3, 0.0, 0.0, 100.0), (2, 68.0, 0.0, 100.0), (3, 128.0, 0.0, 100.0)]);
}

#[test]
fn mathml_fractions_use_the_axis_and_the_style_dependent_shifts() {
    let inline = picture("<mfrac><mn>1</mn><mn>AA</mn></mfrac>");
    // Scripts scale by 0.71 and the bar is centered on the axis.
    assert_eq!(rules(&inline), [[1.0, -27.0, 96.56, 4.0]]);
    assert_eq!(glyphs(&inline), [(2, 25.14, -40.0, 71.0), (2, 1.0, 50.0, 71.0), (2, 49.28, 50.0, 71.0)]);
    let display = block("<mfrac><mn>1</mn><mn>A</mn></mfrac>");
    assert_eq!(glyphs(&display), [(2, 1.0, -60.0, 100.0), (2, 1.0, 70.0, 100.0)]);
    // A nested fraction leaves display style before its size shrinks.
    let nested = block("<mfrac><mfrac><mn>1</mn><mn>A</mn></mfrac><mn>A</mn></mfrac>");
    assert_eq!(glyphs(&nested).iter().map(|glyph| glyph.3).collect::<Vec<_>>(), [71.0, 71.0, 100.0]);
    // Without a bar the parts keep the larger distance of a stack.
    let stack = picture("<mfrac linethickness=0><mn>1</mn><mn>A</mn></mfrac>");
    assert!(rules(&stack).is_empty());
    assert_eq!(glyphs(&stack)[1].2 - glyphs(&stack)[0].2, 80.0);
    assert_eq!(rules(&picture("<mfrac linethickness=200%><mn>1</mn><mn>A</mn></mfrac>"))[0][3], 8.0);
    // Three children are not a fraction.
    assert_eq!(glyphs(&picture("<mfrac><mn>1</mn><mn>1</mn><mn>1</mn></mfrac>")).iter().map(|glyph| glyph.2).collect::<Vec<_>>(), [0.0; 3]);
}

#[test]
fn mathml_roots_cover_their_content_and_carry_an_index() {
    let root = picture("<msqrt><mn>1</mn><mn>A</mn></msqrt>");
    // 70 high ink, 6 gap and 4 rule ask for 80. The next form claims 100.
    assert_eq!(glyphs(&root)[0], (7, 0.0, -10.0, 100.0));
    // The bar lies below the extra ascender and joins the sign.
    assert_eq!(rules(&root), [[68.0, -80.0, 138.0, 4.0]]);
    assert_eq!(glyphs(&root)[1..], [(2, 70.0, 0.0, 100.0), (2, 138.0, 0.0, 100.0)]);
    assert_eq!(root.ascent, 85);
    let cube = picture("<mroot><mn>1</mn><mn>A</mn></mroot>");
    // The index starts after the kern of 27, at half the size.
    let index = glyphs(&cube).into_iter().find(|glyph| glyph.3 < 60.0).unwrap();
    assert_eq!((index.1, index.3), (27.0, 50.41));
    assert!(index.2 < -35.0 && index.2 > -60.0, "{index:?}");
    assert_eq!(glyphs(&cube).len(), 3);
}

#[test]
fn mathml_scripts_follow_shifts_gaps_and_slant() {
    assert_eq!(glyphs(&picture("<msup><mn>1</mn><mn>A</mn></msup>")), [(2, 0.0, 0.0, 100.0), (2, 68.0, -40.0, 71.0)]);
    // Below a root superscripts rise less.
    let cramped = picture("<msqrt><msup><mn>1</mn><mn>A</mn></msup></msqrt>");
    assert_eq!(glyphs(&cramped).last().unwrap().2, -32.0);
    // A slanted base moves the superscript right, not the subscript.
    let both = glyphs(&picture("<msubsup><mi>f</mi><mn>1</mn><mn>A</mn></msubsup>"));
    assert_eq!((both[1].1, both[2].1), (68.0, 78.0));
    assert!((both[1].2 - 49.7 - both[2].2 - 16.0).abs() < 0.01, "the scripts keep their gap");
    let pre = glyphs(&picture("<mmultiscripts><mn>A</mn><mn>1</mn><mrow/><mprescripts/><mn>1</mn><mrow/></mmultiscripts>"));
    assert_eq!(pre.iter().map(|glyph| glyph.3).collect::<Vec<_>>(), [71.0, 100.0, 71.0]);
    assert!(pre[0].1 < pre[1].1 && pre[1].1 < pre[2].1 && pre[0].2 == pre[2].2, "{pre:?}");
    // An odd number of scripts makes it a plain row.
    let odd = glyphs(&picture("<mmultiscripts><mn>A</mn><mn>1</mn></mmultiscripts>"));
    assert_eq!(odd[1].2, 0.0);
}

#[test]
fn mathml_limits_move_beside_a_compact_operator() {
    let sum = "<munderover><mo>∑</mo><mn>1</mn><mn>A</mn></munderover>";
    let tall = glyphs(&block(sum));
    assert_eq!(tall[0].0, 3, "display style takes the larger form");
    assert!(tall[1].2 > 40.0 && tall[2].2 < -80.0, "{tall:?}");
    let short = glyphs(&picture(sum));
    assert_eq!(short[0].0, 7);
    assert!(short[1].1 >= 70.0 && short[2].1 >= 70.0, "{short:?}");
    let fixed = glyphs(&picture("<munderover><mo movablelimits=false>∑</mo><mn>1</mn><mn>A</mn></munderover>"));
    assert!(fixed[1].1 < 70.0 && fixed[2].1 < 70.0, "{fixed:?}");
    // An accent keeps the size and follows the accent point of its base.
    let accent = glyphs(&picture("<mover accent=true><mi>f</mi><mn>1</mn></mover>"));
    assert_eq!((accent[1].1 - accent[0].1, accent[1].3), (40.0 - 34.0, 100.0));
    assert_eq!(accent[1].2, -70.0);
    assert_eq!(glyphs(&picture("<mover><mi>f</mi><mn>1</mn></mover>"))[1].3, 71.0);
}

#[test]
fn mathml_operators_stretch_over_their_row() {
    // Glyph 3 grows by its next form, then by an assembly.
    let plain = glyphs(&picture("<mo>(</mo><mn>1</mn><mo>)</mo>"));
    assert_eq!(plain.iter().map(|glyph| glyph.0).collect::<Vec<_>>(), [7, 2, 7]);
    let tall = "<mspace height=100px depth=50px />";
    let grown = picture(&format!("<mo>(</mo>{tall}<mo>)</mo>"));
    let parts: Vec<_> = glyphs(&grown).into_iter().filter(|glyph| glyph.1 == 0.0).collect();
    assert_eq!(parts.iter().map(|glyph| glyph.0).collect::<Vec<_>>(), [3, 4, 3]);
    // The row needs 75 on both sides of the axis. One repeated part gives 90.
    let ink = |picture: &Picture| picture.marks.iter().fold((0.0f64, 0.0f64), |(top, bottom), mark| match &mark.ink {
        Ink::Glyph { font, glyph, size, .. } => { let edges = font.bounds(*glyph).unwrap(); (top.min(mark.y - edges[3] * size[1]), bottom.max(mark.y - edges[1] * size[1])) }
        _ => (top, bottom) });
    let (top, bottom) = ink(&grown);
    assert!((top + 115.0).abs() < 0.1 && (bottom - 65.0).abs() < 0.1, "{top} {bottom}");
    // The same row without stretching, and with a limit.
    assert_eq!(glyphs(&picture(&format!("<mo stretchy=false>(</mo>{tall}"))).len(), 1);
    assert_eq!(glyphs(&picture(&format!("<mo maxsize=80px>(</mo>{tall}"))).len(), 1);
    // Arrows stretch over their label instead.
    let arrow = glyphs(&picture("<mover><mo>→</mo><mspace width=200px /></mover>"));
    assert!(arrow.len() > 2 && arrow.iter().all(|glyph| glyph.0 == 4 && glyph.2 == arrow[0].2), "{arrow:?}");
    // A font without larger forms gives a scaled glyph.
    let doc = crate::html::parse("<!doctype html><style>math{font:100px Plain}</style><math><mo stretchy=true>A</mo><mspace height=200px /></math>");
    let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(std::sync::Arc::new).collect();
    let mut plain = Book::empty();
    plain.add("Plain".into(), 400, false, Arc::new(Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
    let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
    let scaled = layout(&doc, &styles, &plain, 1.0, root, &HashMap::new());
    let [(2, _, _, height)] = glyphs(&scaled)[..] else { panic!("{:?}", glyphs(&scaled)) };
    assert!((height - 200.0 / 0.7).abs() < 0.1, "{height}");
}

#[test]
fn mathml_tables_align_columns_and_center_on_the_axis() {
    let cell = "<mtd style='padding:0'><mspace width=20px height=10px depth=0px /></mtd>";
    let wide = "<mtd style='padding:0;background:#0f0'><mspace width=60px height=30px depth=10px /></mtd>";
    let table = picture(&format!("<mtable><mtr>{cell}{wide}</mtr><mtr>{wide}{cell}</mtr></mtable>"));
    assert_eq!((table.width, table.ascent, table.height), (120, 65, 80));
    assert_eq!(rules(&table), [[60.0, -65.0, 60.0, 40.0], [0.0, -25.0, 60.0, 40.0]]);
    let span = picture(&format!("<mtable><mtr><mtd columnspan=2 style='padding:0;background:#0f0'><mspace width=150px height=5px /></mtd></mtr><mtr>{cell}{wide}</mtr></mtable>"));
    assert_eq!((span.width, rules(&span).iter().map(|rule| rule[2]).fold(0.0, f64::max)), (150, 150.0));
    let tall = picture(&format!("<mtable><mtr><mtd rowspan=2 style='padding:0;background:#0f0'><mspace width=5px height=90px /></mtd>{cell}</mtr><mtr>{cell}</mtr></mtable>"));
    // The tall cell sets the first baseline, so the second row adds its 10.
    assert_eq!((tall.width, tall.height, rules(&tall)[0]), (25, 100, [0.0, -75.0, 5.0, 100.0]));
}

#[test]
fn mathml_boxes_spaces_and_hidden_content() {
    let padded = picture("<mpadded width=100px height=20px depth=10px lspace=5px voffset=3px><mn>1</mn></mpadded>");
    assert_eq!((padded.width, glyphs(&padded)[0]), (100, (2, 5.0, -3.0, 100.0)));
    // An error box has a border and a background behind its content.
    assert_eq!(rules(&picture("<merror><mn>1</mn></merror>")).len(), 5);
    let phantom = picture("<mphantom><mn>1</mn></mphantom><mn>A</mn>");
    assert_eq!(glyphs(&phantom), [(2, 68.0, 0.0, 100.0)]);
    let alternatives = picture("<semantics><mn>1</mn><annotation>AAAA</annotation><annotation-xml><mn>A</mn></annotation-xml></semantics>");
    assert_eq!((alternatives.width, glyphs(&alternatives).len()), (68, 1));
    assert_eq!(glyphs(&picture("<mn>1</mn><mn style='display:none'>1</mn><unknown><mn>A</mn></unknown>")).len(), 2);
    // An unavailable character stays visible as a box.
    assert_eq!(rules(&picture("<mi>ж</mi>")).len(), 4);
    let empty = picture("");
    assert_eq!((empty.width, empty.height), (0, 0));
}

#[test]
fn mathml_right_to_left_mirrors_the_layout() {
    let forward = picture("<msup><mn>1</mn><mn>A</mn></msup><mo>→</mo><mi>o</mi>");
    let backward = picture_with("dir=rtl", "<msup><mn>1</mn><mn>A</mn></msup><mo>→</mo><mi>o</mi>", 1.0);
    assert_eq!(forward.width, backward.width);
    let order = |picture: &Picture| { let mut list = glyphs(picture); list.sort_by(|a, b| a.1.total_cmp(&b.1)); list.iter().map(|glyph| (glyph.0, glyph.3)).collect::<Vec<_>>() };
    let mut reversed = order(&backward);
    reversed.reverse();
    assert_eq!(order(&forward), reversed);
}

#[test]
fn mathml_pictures_scale_paint_and_compare() {
    let formula = "<mfrac><mi>f</mi><mn>1</mn></mfrac>";
    let (one, two) = (picture_with("", formula, 1.0), picture_with("", formula, 2.0));
    assert!((two.width - 2 * one.width).abs() <= 3 && (two.height - 2 * one.height).abs() <= 1);
    let again = |color: u32| Picture { marks: one.marks.iter().cloned().map(|mark| Mark { color, ..mark }).collect(), words: Vec::new(), parts: Vec::new(), pixels: Default::default(), ..one };
    assert_eq!(one, again(one.marks[0].color));
    assert_ne!(one, again(0x123456));
    let image = picture_with("mathcolor=red", formula, 1.0).paint(&|| true).unwrap();
    assert_eq!((image.width as i32, image.height as i32), (one.width, one.height));
    assert!(image.pixels.iter().all(|pixel| pixel >> 24 == 0 || pixel & 0xffffff == 0xff0000));
    // The bar fills whole rows only.
    let column: Vec<u32> = (0..image.height).map(|y| image.pixels[y * image.width + 5] >> 24).collect();
    let bar = one.ascent as usize - 27;
    assert_eq!(column[bar - 1..bar + 5], [0, 255, 255, 255, 255, 0]);
    assert!(one.paint(&|| false).is_err());
}

#[test]
fn mathml_deep_and_large_trees_stay_bounded() {
    for tag in ["mrow", "msqrt", "mfrac"] {
        let deep = picture(&format!("{}<mn>1</mn>{}", format!("<{tag}>").repeat(400), format!("</{tag}>").repeat(400)));
        assert!(deep.width <= MAX_SIDE as i32);
    }
    // Stretchy cores are laid out again for their target at every level.
    for (open, core, close) in [
        ("<mover>", "<mo>→</mo>", "<mspace width=200px /></mover>"),
        ("<munderover>", "<mo>→</mo>", "<mspace width=200px /><mspace width=300px /></munderover>"),
        ("<mrow><mspace height=99px />", "<mo>(</mo>", "</mrow>"),
        ("<mrow>", "<mo>(</mo>", "<mspace height=99px /></mrow>"),
        ("<msup>", "<mo>(</mo>", "<mspace height=99px /></msup>"),
        ("<mover>", "<mo stretchy=true></mo>", "<mspace width=200px /></mover>"),
        ("<mfrac>", "<mo>(</mo>", "<mspace height=99px /></mfrac>"),
        ("<mtable><mtr><mtd>", "<mo>(</mo>", "<mspace height=99px /></mtd></mtr></mtable>"),
    ] {
        let started = std::time::Instant::now();
        let nested = picture(&format!("{}{core}{}", open.repeat(90), close.repeat(90)));
        assert!(nested.width <= MAX_SIDE as i32);
        assert!(started.elapsed().as_secs() < 5, "{open} {:?}", started.elapsed());
    }
    let wide = picture(&"<mn>1</mn>".repeat(5_000));
    assert_eq!(f64::from(wide.width), MAX_SIDE);
    let huge = picture("<mspace width=90000px height=90000px />");
    assert!(huge.width <= MAX_SIDE as i32 && huge.height <= 2 * MAX_SIDE as i32);
    assert!(huge.paint(&|| true).is_err());
    let fence = picture("<mo>(</mo><mspace height=90000px />");
    assert!(fence.marks.len() < 2_000);
}

#[test]
fn mathml_font_data_survives_damage() {
    let intact = crate::font::tests::math_fixture();
    let font = Font::parse_math(&intact).unwrap();
    let start = font.math_data().unwrap().as_ptr() as usize;
    assert!(start > 0);
    let table = font.math_data().unwrap().to_vec();
    let at = intact.windows(table.len()).position(|part| part == table).unwrap();
    for index in (0..table.len()).step_by(2) {
        for value in [0u16, 1, 0x7fff, 0xffff] {
            let mut damaged = intact.clone();
            damaged[at + index..at + index + 2].copy_from_slice(&value.to_be_bytes());
            let Ok(font) = Font::parse_math(&damaged) else { continue };
            let math = MathFont::new(&font);
            for glyph in 0..8 {
                for vertical in [false, true] {
                    if let Some(shape) = math.stretch(glyph, vertical, 20.0) { assert!(shape.parts.len() <= 2_048); }
                }
                let _ = (math.display(glyph), math.italic(glyph), math.accent(glyph));
            }
            assert!(math.constant(Constant::AxisHeight).is_finite());
        }
    }
}

#[test]
fn mathml_operator_dictionary_matches_its_table() {
    use operators::{lookup, stretches_inline, Form};
    let spaces = |text, form| { let entry = lookup(text, form, true); ((entry.lspace * 18.0).round(), (entry.rspace * 18.0).round()) };
    assert_eq!(spaces("=", Form::Infix), (5.0, 5.0));
    assert_eq!(spaces("+", Form::Infix), (4.0, 4.0));
    assert_eq!(spaces("×", Form::Infix), (3.0, 3.0));
    assert_eq!(spaces("−", Form::Prefix), (0.0, 0.0));
    assert_eq!(spaces(",", Form::Infix), (0.0, 3.0));
    assert_eq!(spaces("∂", Form::Prefix), (3.0, 0.0));
    assert_eq!(spaces("|", Form::Infix), (5.0, 5.0));
    assert_eq!(spaces("&&", Form::Infix), (4.0, 4.0));
    assert_eq!(spaces("unknown", Form::Infix), (5.0, 5.0));
    let sum = lookup("∑", Form::Prefix, true);
    assert!(sum.large && sum.movable && sum.symmetric && !sum.stretchy);
    let integral = lookup("∫", Form::Prefix, true);
    assert!(integral.large && !integral.movable);
    let fence = lookup("(", Form::Prefix, true);
    assert!(fence.stretchy && fence.symmetric && lookup("⟧", Form::Postfix, true).stretchy);
    // A lone operator takes the form that the dictionary has.
    assert!(lookup("∑", Form::Infix, false).large && !lookup("∑", Form::Infix, true).large);
    assert!(stretches_inline('→') && stretches_inline('⏞') && !stretches_inline('(') && !stretches_inline('↑'));
}

#[test]
fn mathml_italic_letters_follow_the_table_of_the_standard() {
    let from = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzıȷΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ";
    let to = "𝐴𝐵𝐶𝐷𝐸𝐹𝐺𝐻𝐼𝐽𝐾𝐿𝑀𝑁𝑂𝑃𝑄𝑅𝑆𝑇𝑈𝑉𝑊𝑋𝑌𝑍𝑎𝑏𝑐𝑑𝑒𝑓𝑔ℎ𝑖𝑗𝑘𝑙𝑚𝑛𝑜𝑝𝑞𝑟𝑠𝑡𝑢𝑣𝑤𝑥𝑦𝑧𝚤𝚥𝛢𝛣𝛤𝛥𝛦𝛧𝛨𝛩𝛪𝛫𝛬𝛭𝛮𝛯𝛰𝛱𝛲𝛳𝛴𝛵𝛶𝛷𝛸𝛹𝛺𝛻𝛼𝛽𝛾𝛿𝜀𝜁𝜂𝜃𝜄𝜅𝜆𝜇𝜈𝜉𝜊𝜋𝜌𝜍𝜎𝜏𝜐𝜑𝜒𝜓𝜔𝜕𝜖𝜗𝜘𝜙𝜚𝜛";
    assert_eq!((from.chars().count(), to.chars().count()), (112, 112));
    for (letter, italic) in from.chars().zip(to.chars()) { assert_eq!(italic_letter(letter), Some(italic), "{letter}"); }
    let mapped = (0..=0x10ffffu32).filter_map(char::from_u32).filter(|letter| italic_letter(*letter).is_some()).count();
    assert_eq!(mapped, 112, "no other character changes");
}

#[test]
fn text_and_operators_of_formulas_ask_for_their_fonts() {
    for (content, wanted) in [("<mi>x</mi>", 1), ("<mrow><mo>(</mo><mfrac><mi>a</mi><mi>b</mi></mfrac></mrow>", 1), ("<mtext>12</mtext>", 0), ("<mspace width='1em' /><mfrac><mrow /><mrow /></mfrac>", 0)] {
        let fonts = crate::fonts::tests::unloaded("@font-face{font-family:F;src:url(a);unicode-range:U+28-2F,U+61-7A}");
        let doc = crate::html::parse(&format!("<style>math{{font-family:F}}</style><math>{content}</math>"));
        let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(Arc::new).collect();
        let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
        layout(&doc, &styles, &fonts, 1.0, root, &HashMap::new());
        assert_eq!(fonts.page_fonts.take_wanted().len(), wanted, "{content}");
        assert!(fonts.page_fonts.take_wanted().is_empty());
    }
}

/// A formula in a font with these characters and rules, at 100 pixels.
fn with_rules(attributes: &str, content: &str, more: &[(u32, u32)], rules: Vec<([u8; 4], Vec<u8>)>) -> Picture {
    let mut book = Book::empty();
    book.add("Rules".into(), 400, false, Arc::new(Font::parse(&crate::font::tests::fixture_font_with(more, rules)).unwrap())).unwrap();
    let doc = crate::html::parse(&format!("<!doctype html><style>math{{font:100px Rules}}</style><math {attributes}>{content}</math>"));
    let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(Arc::new).collect();
    let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
    layout(&doc, &styles, &book, 1.0, root, &HashMap::new())
}
/// Its glyphs from left to right, with their places.
fn line(picture: &Picture) -> Vec<(u16, f64, f64)> {
    let mut line: Vec<_> = glyphs(picture).into_iter().map(|(glyph, x, y, _)| (glyph, x, y)).collect();
    line.sort_by(|a, b| a.1.total_cmp(&b.1));
    line
}

#[test]
fn text_of_formulas_has_the_rules_of_its_font() {
    use crate::font::layout::tests::{definitions_of, ligatures, lookup, marks_on, single, table};
    let more = [(0x66, 2), (0x69, 4), (0x301, 5), (0x628, 2)];
    let rules = || vec![
        (*b"GDEF", definitions_of(&[[1, 4, 1], [5, 5, 3], [6, 7, 1]])),
        (*b"GSUB", table(b"DFLT", &[(b"init", &[1]), (b"liga", &[0])], vec![lookup(4, 0, vec![ligatures(&[(2, &[(&[4], 3)])])]), lookup(1, 0, vec![single(&[(2, 3)])])])),
        (*b"GPOS", table(b"DFLT", &[(b"mark", &[0])], vec![lookup(4, 0, vec![marks_on(&[(5, [350, 740])], &[(4, [300, 400])])])])),
    ];
    let of = |content: &str| with_rules("", content, &more, rules());
    // A ligature, and the letter after it.
    let word = of("<mtext>fio</mtext>");
    assert_eq!(line(&word), [(3, 0.0, 0.0), (4, 68.0, 0.0)]);
    assert_eq!(word.width, 128);
    assert_eq!(line(&of("<mtext>fi fi</mtext>")), [(3, 0.0, 0.0), (3, 98.0, 0.0)]);
    assert_eq!(line(&of("<mtext style='font-feature-settings:\"liga\" 0'>fio</mtext>")).len(), 3);
    // Letters of two elements are apart.
    assert_eq!(line(&of("<mi mathvariant=normal>f</mi><mi mathvariant=normal>i</mi>")).len(), 2);
    // The mark has the place that the font gives, and is a part of the ink.
    let (plain, marked) = (of("<mtext>oo</mtext>"), of("<mtext>o\u{301}o</mtext>"));
    assert!(line(&marked).contains(&(5, -5.0, 34.0)) && marked.width == plain.width, "{:?}", line(&marked));
    // The letter at the begin of a word has its own form. It stands on the
    // right, and the two glyphs kern.
    assert_eq!(line(&of("<mtext>\u{628}\u{628}</mtext>")), [(2, 0.0, 0.0), (3, 60.0, 0.0)]);
}

#[test]
fn text_of_formulas_has_the_order_of_a_line() {
    // Hebrew letters as V, A and o, and brackets as A and V.
    let more = [(0x5d0, 3), (0x5d1, 2), (0x5d2, 4), (0x28, 2), (0x29, 3)];
    let of = |attributes: &str, content: &str| line(&with_rules(attributes, content, &more, Vec::new())).into_iter().map(|glyph| glyph.0).collect::<Vec<_>>();
    assert_eq!(of("", "<mtext>\u{5d0}\u{5d1}\u{5d2}</mtext>"), [4, 2, 3]);
    assert_eq!(of("", "<mtext>o\u{5d0}\u{5d1}o</mtext>"), [4, 2, 3, 4]);
    assert_eq!(of("", "<mtext>\u{5d2}\u{5d0} \u{5d1}</mtext>"), [2, 3, 4]);
    // A picture that turns around has its partner.
    assert_eq!(of("", "<mtext>\u{5d2}(\u{5d2}</mtext>"), [4, 3, 4]);
    assert_eq!(of("", "<mtext>o(o</mtext>"), [4, 2, 4]);
    // The direction of the formula decides for signs without one.
    assert_eq!((of("", "<mtext>(o</mtext>"), of("dir=rtl", "<mtext>(o</mtext>")), (vec![2, 4], vec![4, 3]));
    for stretchy in ["true", "false"] {
        assert_eq!(of("dir=rtl", &format!("<mo stretchy={stretchy}>(</mo><mi>\u{5d2}</mi>")), [4, 3], "{stretchy}");
        assert_eq!(of("", &format!("<mo stretchy={stretchy}>(</mo><mi>\u{5d2}</mi>")), [2, 4], "{stretchy}");
    }
}

#[test]
fn text_of_formulas_knows_the_place_of_each_letter() {
    use crate::font::layout::tests::{ligatures, lookup, table};
    let more = [(0x66, 2), (0x69, 4), (0x5d0, 3), (0x5d1, 2)];
    let rules = || vec![(*b"GSUB", table(b"latn", &[(b"liga", &[0])], vec![lookup(4, 0, vec![ligatures(&[(2, &[(&[4], 3)])])])]))];
    let of = |attributes: &str, content: &str| with_rules(attributes, content, &more, rules()).words.into_iter().map(|word| (word.text, word.x, word.places, word.right_to_left)).collect::<Vec<_>>();
    let word = |text: &str, x: i32, places: &[i32], right: bool| (text.to_string(), x, places.to_vec(), right);
    // The letters of a ligature share it, and others have their own width.
    assert_eq!(of("", "<mtext>fio</mtext>"), [word("fio", 0, &[0, 34, 68, 128], false)]);
    assert_eq!(of("", "<mtext>o o</mtext>"), [word("o o", 0, &[0, 60, 90, 150], false)]);
    // Invisible characters take no room.
    assert_eq!(of("", "<mtext>o\u{2063}o</mtext>")[0].2, [0, 60, 60, 120]);
    // Parts of another direction count from their right side. They follow each
    // other in the order of the text.
    let mixed = of("", "<mtext>o\u{5d0}\u{5d1}o</mtext>");
    assert_eq!(mixed, [word("o", 0, &[0, 60], false), word("\u{5d0}\u{5d1}", 60, &[0, 68, 128], true), word("o", 188, &[0, 60], false)]);
    let texts: Vec<_> = of("dir=rtl", "<mtext>\u{5d0}o</mtext>").into_iter().map(|word| (word.0, word.1)).collect();
    assert_eq!(texts, [("\u{5d0}".to_string(), 60), ("o".to_string(), 0)]);
    // A token keeps its letters where the formula puts it.
    assert_eq!(of("", "<mn>A</mn><mtext>fio</mtext>")[1], word("fio", 68, &[0, 34, 68, 128], false));
}

/// The glyphs of a formula in the order in which they are drawn.
fn numbers(picture: &Picture) -> Vec<u16> { glyphs(picture).into_iter().map(|glyph| glyph.0).collect() }

/// Constants of a mathematical font by their place in the table.
fn constants(values: &[(usize, i16)]) -> Vec<u8> {
    let mut data = vec![0; 214];
    for &(at, value) in values { data[at..at + 2].copy_from_slice(&value.to_be_bytes()); }
    data
}

fn math_table(constants: Option<Vec<u8>>, information: Option<Vec<u8>>, variants: Option<Vec<u8>>) -> ([u8; 4], Vec<u8>) {
    use crate::font::layout::tests::{build, Item::*};
    let part = |data: Option<Vec<u8>>| data.map_or(N(0), Part);
    (*b"MATH", build(vec![N(1), N(0), part(constants), part(information), part(variants)]))
}

fn font_with(tables: Vec<([u8; 4], Vec<u8>)>) -> Font { Font::parse(&crate::font::tests::fixture_font_with(&[], tables)).unwrap() }

#[test]
fn scripts_have_the_form_of_their_level() {
    use crate::font::layout::tests::{lookup, multiple, single, table};
    let more = [(0x31, 2), (0x28, 2), (0x221a, 2)];
    let of = |script: &[u8; 4], kind: u16, rule: Vec<u8>, content: &str| with_rules("", content, &more, vec![(*b"GSUB", table(script, &[(b"ssty", &[0])], vec![lookup(kind, 0, vec![rule])]))]);
    let two = |content: &str| of(b"math", 3, multiple(&[(2, &[3, 4])]), content);
    let tower = "<msup><mn>1</mn><msup><mn>1</mn><msup><mn>1</mn><mn>1</mn></msup></msup></msup>";
    assert_eq!(numbers(&two(tower)), [2, 3, 4, 4]);
    assert_eq!(numbers(&two("<mfrac><mn>1</mn><mn>1</mn></mfrac>")), [3, 3]);
    assert_eq!(numbers(&two("<mn>1</mn><mn>11</mn>")), [2, 2, 2]);
    // The glyph has its own width at the size of the level.
    let word = two("<msup><mrow /><msup><mrow /><mn>11</mn></msup></msup>");
    let places = line(&word);
    assert_eq!((places[0].0, places[1].0), (4, 4));
    assert!((places[1].1 - places[0].1 - 60.0 * 0.5041).abs() < 0.02, "{places:?}");
    let letter = two("<msup><mrow /><mrow><mn>1</mn><mn>1</mn></mrow></msup>");
    assert!((line(&letter)[1].1 - 68.0 * 0.71).abs() < 0.02, "{:?}", line(&letter));
    // Operators and roots of scripts, also when they grow with their row.
    assert_eq!(numbers(&two("<msup><mrow /><mo>(</mo></msup>")), [3]);
    assert_eq!(numbers(&two("<msup><mrow /><msqrt><mn>1</mn></msqrt></msup>")), [3, 3]);
    // Fonts with one form use it on every level.
    assert_eq!(numbers(&of(b"math", 3, multiple(&[(2, &[3])]), tower)), [2, 3, 3, 3]);
    assert_eq!(numbers(&of(b"math", 1, single(&[(2, 3)]), tower)), [2, 3, 3, 3]);
    assert_eq!(numbers(&of(b"DFLT", 1, single(&[(2, 3)]), tower)), [2, 3, 3, 3]);
    // The page has the last word.
    let own = |style: &str| numbers(&two(&format!("<msup><mrow /><mrow style='{style}'><mn>1</mn><mn>11</mn></mrow></msup>")));
    assert_eq!(own("font-feature-settings:\"ssty\" 0"), [2, 2, 2]);
    assert_eq!(own("font-feature-settings:\"ssty\" 2"), [4, 4, 4]);
    assert_eq!(own("math-depth:0"), [2, 2, 2]);
}

#[test]
fn letters_below_accents_have_no_dot() {
    use crate::font::layout::tests::{lookup, multiple, single, table};
    let more = [(0x69, 2), (0x5e, 7), (0x1d456, 2)];
    let of = |content: &str| numbers(&with_rules("", content, &more, vec![(*b"GSUB", table(b"math", &[(b"dtls", &[1]), (b"ssty", &[0])], vec![lookup(3, 0, vec![multiple(&[(2, &[4])])]), lookup(1, 0, vec![single(&[(2, 3), (4, 6)])])]))]));
    assert_eq!(of("<mover accent=true><mi>i</mi><mo>^</mo></mover>"), [3, 7]);
    assert_eq!(of("<mover accent=true><mrow><mstyle><mi>i</mi></mstyle></mrow><mo>^</mo></mover>"), [3, 7]);
    assert_eq!(of("<munderover accent=true><mi>i</mi><mrow /><mo>^</mo></munderover>"), [3, 7]);
    // The letter of a script has a form of its own without a dot.
    assert_eq!(of("<msup><mrow /><mover accent=true><mi>i</mi><mo>^</mo></mover></msup>"), [6, 7]);
    // Other letters keep the dot: without an accent, above one, and more
    // than one of them.
    for content in ["<mover><mi>i</mi><mo>^</mo></mover>", "<mover accent=false><mi>i</mi><mo>^</mo></mover>", "<munder accentunder=true><mi>i</mi><mo>^</mo></munder>",
        "<mover accent=true><mi>i</mi><mo>^</mo></mover><mi>i</mi>", "<mover accent=true><mtext>ii</mtext><mo>^</mo></mover>", "<mover accent=true><mrow><mi>i</mi><mi>i</mi></mrow><mo>^</mo></mover>"] {
        assert!(of(content).contains(&2), "{content}");
    }
    assert_eq!(of("<mover accent=true style='font-feature-settings:\"dtls\" 0'><mi>i</mi><mo>^</mo></mover>"), [2, 7]);
}

#[test]
fn accents_above_tall_letters_are_flat() {
    use crate::font::layout::tests::{lookup, single, table};
    let more = [(0x31, 2), (0x5e, 4), (0x2b, 4)];
    let of = |limit: Option<i16>, content: &str| {
        let mut tables = vec![(*b"GSUB", table(b"math", &[(b"flac", &[0])], vec![lookup(1, 0, vec![single(&[(4, 7)])])]))];
        tables.extend(limit.map(|limit| math_table(Some(constants(&[(0, 71), (2, 50), (16, 450), (20, limit)])), None, None)));
        numbers(&with_rules("", content, &more, tables))
    };
    for sign in ["<mo>^</mo>", "<mo stretchy=false>^</mo>", "<mo>+</mo>", "<mrow><mo>+</mo></mrow>"] {
        let above = |limit| of(limit, &format!("<mover accent=true><mn>1</mn>{sign}</mover>"));
        // The letter is 700 units high.
        assert_eq!((above(Some(699)), above(Some(700))), (vec![2, 7], vec![2, 4]), "{sign}");
        // Zero is a limit, but a font without the constant has none.
        assert_eq!((above(Some(0)), above(None)), (vec![2, 7], vec![2, 4]), "{sign}");
    }
    assert_eq!(of(Some(699), "<mover><mn>1</mn><mo>^</mo></mover>"), [2, 4]);
    assert_eq!(of(Some(699), "<munder accentunder=true><mn>1</mn><mo>^</mo></munder>"), [2, 4]);
    // Below 700 units there is the letter o.
    assert_eq!(of(Some(699), "<mover accent=true><mtext>o</mtext><mo>^</mo></mover>"), [4, 4]);
}

#[test]
fn mathematical_kerning_depends_on_corner_and_height() {
    use super::font::Corner;
    use crate::font::layout::tests::{build, cover, Item::*};
    let kern = |heights: &[i16], values: &[i16]| build(std::iter::once(N(heights.len() as u16)).chain(heights.iter().chain(values).flat_map(|&value| [N(value as u16), N(0)])).collect());
    let corners = build(vec![Part(cover(&[2, 4])), N(2), Part(kern(&[-100, 300], &[10, 0, -50])), N(0), Part(kern(&[], &[70])), N(0), N(0), N(0), N(0), N(0)]);
    let information = |corners: Vec<u8>| build(vec![N(0), N(0), Part(cover(&[3])), Part(corners)]);
    let font = font_with(vec![math_table(None, Some(information(corners.clone())), None)]);
    let math = MathFont::new(&font);
    let of = |corner, height| math.kern(2, corner, height).map(|value| (value * 1000.0).round());
    // A height is part of the range that starts with it. Zero is a value.
    assert_eq!([-0.2, -0.1, 0.299, 0.3, 9.0].map(|height| of(Corner::TopRight, height)), [Some(10.0), Some(0.0), Some(0.0), Some(-50.0), Some(-50.0)]);
    assert_eq!((of(Corner::BottomRight, 0.0), of(Corner::TopLeft, 0.0), of(Corner::BottomLeft, 0.0)), (Some(70.0), None, None));
    assert_eq!((math.kern(4, Corner::TopRight, 0.0), math.kern(3, Corner::TopRight, 0.0)), (None, None));
    assert_eq!([2, 3, 4].map(|glyph| math.extended(glyph)), [false, true, false]);
    // No damage reaches outside of the table.
    for at in (0..corners.len()).step_by(2) {
        for value in [0u16, 1, 0x7fff, 0xffff] {
            let mut damaged = corners.clone();
            damaged[at..at + 2].copy_from_slice(&value.to_be_bytes());
            let font = font_with(vec![math_table(None, Some(information(damaged)), None)]);
            let math = MathFont::new(&font);
            for glyph in 0..8 { assert!(math.kern(glyph, Corner::TopRight, 1.0).is_none_or(f64::is_finite) && math.extended(glyph) == (glyph == 3)); }
        }
    }
}

#[test]
fn mathematical_values_are_absent_zero_or_damaged_one_by_one() {
    use crate::font::layout::tests::{build, cover, Item::*};
    let values = |glyph: u16, value: i16| build(vec![Part(cover(&[glyph])), N(1), N(value as u16), N(0)]);
    let information = |italic: i16, accent: i16| build(vec![Part(values(2, italic)), Part(values(2, accent)), N(0), N(0)]);
    let whole = font_with(vec![math_table(Some(constants(&[(0, 65), (2, 45), (12, 250), (212, 55)])), Some(information(90, 0)), None)]);
    let math = MathFont::new(&whole);
    // Zero stays zero, and lengths but not percentages are scaled.
    assert_eq!((math.constant(Constant::AxisHeight), math.constant(Constant::AccentBaseHeight), math.stored(Constant::AccentBaseHeight)), (0.25, 0.0, Some(0.0)));
    assert_eq!((math.script_scales(), math.degree_raise()), (Some([0.65, 0.45]), 0.55));
    assert_eq!((math.italic(2), math.accent(2), math.accent(3)), (0.09, Some(0.0), None));
    // A font without constants has those of the standard, and still its
    // values for glyphs.
    let part = font_with(vec![math_table(None, Some(information(90, 400)), None)]);
    let math = MathFont::new(&part);
    assert_eq!((math.stored(Constant::AxisHeight), math.script_scales(), math.degree_raise()), (None, None, 0.6));
    assert!(math.constant(Constant::AxisHeight) > 0.0 && math.constant(Constant::AxisHeight) == math.x_height() / 2.0);
    assert_eq!((math.italic(2), math.accent(2)), (0.09, Some(0.4)));
    // The same glyph number has other values in another font.
    let other = font_with(vec![math_table(None, Some(information(-20, 100)), None)]);
    assert_eq!((MathFont::new(&other).italic(2), MathFont::new(&other).accent(2), math.italic(2)), (-0.02, Some(0.1), 0.09));
    let plain = font_with(Vec::new());
    assert_eq!((MathFont::new(&plain).italic(2), MathFont::new(&plain).accent(2)), (0.0, None));
    // A list of glyphs without its end leaves the other list.
    let mut broken = information(90, 400);
    let list = broken.len() - 6;
    broken[list + 2..list + 4].copy_from_slice(&9u16.to_be_bytes());
    broken.truncate(list + 4);
    let font = font_with(vec![math_table(Some(constants(&[(12, 250)])), Some(broken), None)]);
    let math = MathFont::new(&font);
    assert_eq!((math.constant(Constant::AxisHeight), math.italic(2), math.accent(2)), (0.25, 0.09, None));
}

#[test]
fn formulas_keep_the_values_of_each_font_apart() {
    use crate::font::layout::tests::{build, cover, Item::*};
    // Both fonts have the letter as glyph 2 with another place for accents.
    let mut book = Book::empty();
    for (family, code, accent) in [("One", 0x31, 100u16), ("Two", 0x32, 500)] {
        let values = build(vec![Part(cover(&[2])), N(1), N(accent), N(0)]);
        let table = math_table(Some(constants(&[(16, 450)])), Some(build(vec![N(0), Part(values), N(0), N(0)])), None);
        book.add(family.into(), 400, false, Arc::new(Font::parse(&crate::font::tests::fixture_font_with(&[(code, 2)], vec![table])).unwrap())).unwrap();
    }
    let place = |families: &str, letter: char| {
        let doc = crate::html::parse(&format!("<!doctype html><style>math{{font:100px {families}}}</style><math><mover accent=true><mn>{letter}</mn><mtext>o</mtext></mover></math>"));
        let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(Arc::new).collect();
        let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
        let own = glyphs(&layout(&doc, &styles, &book, 1.0, root, &HashMap::new()));
        (own[1].1 - own[0].1).round()
    };
    // The letter o is 60 wide, and its middle is above the place.
    assert_eq!((place("One", '1'), place("One, Two", '2'), place("Two, One", '1')), (-20.0, 20.0, -20.0));
}

#[test]
fn an_assembly_without_repeated_parts_keeps_the_others() {
    use crate::font::layout::tests::{build, cover, Item::*};
    let part = |glyph: u16, ends: [u16; 2], advance: u16, repeated: u16| [N(glyph), N(ends[0]), N(ends[1]), N(advance), N(repeated)];
    let of = |parts: Vec<Vec<Item>>| {
        let mut assembly = vec![N(30), N(0), N(parts.len() as u16)];
        assembly.extend(parts.into_iter().flatten());
        let construction = build(vec![Part(build(assembly)), N(1), N(2), N(700)]);
        font_with(vec![math_table(None, None, Some(build(vec![N(50), Part(cover(&[2])), N(0), N(1), N(0), Part(construction)])))])
    };
    use crate::font::layout::tests::Item;
    let parts = |middle: u16| vec![part(3, [0, 100], 700, 0).into(), part(4, [middle, middle], 600, 1).into(), part(3, [100, 0], 700, 0).into()];
    let font = of(parts(100));
    let shape = |font: &Font, target| MathFont::new(font).stretch(2, true, target).unwrap();
    // Two fixed parts reach 1.35 with the smallest overlap.
    let short = shape(&font, 1.32);
    assert_eq!(short.parts.iter().map(|part| part.0).collect::<Vec<_>>(), [3, 3]);
    assert!((short.ascent - 1.32).abs() < 1e-9 && short.italic == 0.03, "{short:?}");
    assert_eq!(shape(&font, 1.4).parts.iter().map(|part| part.0).collect::<Vec<_>>(), [3, 4, 3]);
    // Without ends that join there is no assembly, but the largest form.
    assert_eq!(shape(&of(parts(49)), 1.4).parts, [(2, 0.0)]);
}

/// A formula with this font, 100 pixels large.
fn painted(font: Vec<u8>, content: &str) -> (Picture, Bitmap) {
    let mut book = Book::empty();
    book.add("Test".into(), 400, false, Arc::new(Font::parse(&font).unwrap())).unwrap();
    let doc = crate::html::parse(&format!("<!doctype html><style>math{{font:100px Test;color:blue}}</style><math>{content}</math>"));
    let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(std::sync::Arc::new).collect();
    let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
    let picture = layout(&doc, &styles, &book, 1.0, root, &HashMap::new());
    let image = picture.paint(&|| true).unwrap();
    (picture, image)
}

#[test]
fn mathml_draws_glyphs_in_their_own_colors() {
    let color = |image: &Bitmap, x: i32, y: i32| image.pixels[y as usize * image.width + x as usize];
    // The letter A is a square in the color of the text beside a red one. Each
    // has a quarter of the font size and stands on the baseline.
    let font = || crate::font::tests::fixture_font_with(&[], crate::font::one_document());
    let (picture, image) = painted(font(), "<mtext>AA</mtext>");
    let line = picture.over[0] + picture.ascent;
    let row: Vec<u32> = [2, 24, 26, 49, 51, 70, 94].map(|x| color(&image, picture.over[3] + x, line - 5)).to_vec();
    assert_eq!(row, [0xff0000ff, 0xff0000ff, 0xffff0000, 0xffff0000, 0, 0xff0000ff, 0xffff0000]);
    assert_eq!([line - 26, line].map(|y| if y < image.height as i32 { color(&image, picture.over[3] + 5, y) } else { 0 }), [0, 0]);
    // The same picture of the font, larger, stretched and mirrored.
    let font = Font::parse(&font()).unwrap();
    let place = |size: [f64; 2]| { let image = colored(&font, 2, size, 0x0000ff).unwrap(); (image.left, image.top, image.width, image.height, image.pixels[0], image.pixels[image.width - 1]) };
    let (blue, red) = (0xff0000ff, 0xffff0000);
    assert_eq!(place([100.0; 2]), (0, -25, 50, 25, blue, red));
    assert_eq!(place([1024.0; 2]), (0, -256, 512, 256, blue, red));
    assert_eq!([place([100.0, 300.0]), place([200.0, 100.0])], [(0, -75, 50, 75, blue, red), (0, -25, 100, 25, blue, red)]);
    assert_eq!(place([-100.0, 100.0]), (-50, -25, 50, 25, red, blue));
    assert!(colored(&font, 3, [100.0; 2], 0).is_none() && colored(&font, 2, [1e9; 2], 0).is_none());
}

#[test]
fn mathml_gives_pictures_without_outlines_a_height() {
    // Three by two pixels at size 16, one to the right and three up.
    let (picture, image) = painted(crate::font::pictures_only(true), "<mi>A</mi>");
    assert_eq!((picture.ascent, image.pixels.iter().filter(|pixel| **pixel != 0).count()), (32, 19 * 13));
    assert!(image.pixels.iter().all(|pixel| [0, 0xffff0000].contains(pixel)));
}

#[test]
fn text_of_formulas_has_the_variants_of_its_style() {
    let shown = |style: &str, content: &str| {
        let picture = with_rules("", &format!("<mtext style='{style}'>{content}</mtext>"), &[(0x61, 4)], Vec::new());
        let mut all: Vec<_> = glyphs(&picture).into_iter().map(|(glyph, x, y, size)| (glyph, (x * 10.0).round() as i32, y.round() as i32, size.round() as i32)).collect();
        all.sort_by_key(|own| own.1);
        (all, picture.width)
    };
    assert_eq!(shown("", "aA"), (vec![(4, 0, 0, 100), (2, 600, 0, 100)], 128));
    assert_eq!(shown("font-variant:small-caps", "aA"), (vec![(2, 0, 0, 70), (2, 476, 0, 100)], 116));
    // One letter alone has them too.
    assert_eq!(shown("font-variant:small-caps", "a"), (vec![(2, 0, 0, 70)], 48));
    assert_eq!(shown("font-variant:small-caps;font-synthesis:none", "a"), (vec![(4, 0, 0, 100)], 60));
    // Raised letters are up from the line.
    assert_eq!(shown("font-variant-position:super", "aA"), (vec![(4, 0, -35, 65), (2, 390, -35, 65)], 84));
}
