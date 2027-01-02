//! Tables and enclosures of older documents, with the constructed font. A
//! letter is 68 wide and 70 high, its em is 100, and its axis is 25 high. A
//! cell has 40 of space on its sides and 23 above and below.
use super::tests::{block, glyphs, picture, picture_with, rules};
use super::*;

fn places(content: &str) -> Vec<[f64; 2]> { glyphs(&picture(content)).into_iter().map(|glyph| [glyph.1, glyph.2]).collect() }
fn across(content: &str) -> Vec<f64> { places(content).into_iter().map(|place| place[0]).collect() }
fn down(content: &str) -> Vec<f64> { places(content).into_iter().map(|place| place[1]).collect() }
fn size(content: &str) -> [i32; 2] { let picture = picture(content); [picture.width, picture.height] }
/// The points of every line with its thickness.
fn strokes(picture: &Picture) -> Vec<(Vec<[f64; 2]>, f64)> {
    picture.marks.iter().filter_map(|mark| match &mark.ink {
        Ink::Stroke { points, line } => Some((points.iter().map(|point| [point[0] + mark.x, point[1] + mark.y].map(|value| (value * 100.0).round() / 100.0)).collect(), *line)),
        _ => None,
    }).collect()
}
fn row(cells: &[&str]) -> String { format!("<mtr>{}</mtr>", cells.iter().map(|cell| format!("<mtd><mn>{cell}</mn></mtd>")).collect::<String>()) }

#[test]
fn older_tables_align_each_column() {
    let table = |attributes: &str| across(&format!("<mtable {attributes}>{}{}</mtable>", row(&["1", "1", "1"]), row(&["11", "11", "11"])))[..3].to_vec();
    assert_eq!(table(""), [74.0, 290.0, 506.0]);
    // The last word repeats.
    assert_eq!(table("columnalign='left right'"), [40.0, 324.0, 540.0]);
    assert_eq!(table("columnalign='left center right'"), [40.0, 290.0, 540.0]);
    // An unknown word is the usual value, and the others keep their places.
    assert_eq!(table("columnalign='left wide right'"), [40.0, 290.0, 540.0]);
    assert_eq!(table("columnalign=''"), [74.0, 290.0, 506.0]);
    // The nearest element with a list wins.
    let near = format!("<mtable columnalign=right><mtr columnalign='left center'><mtd><mn>1</mn></mtd><mtd><mn>1</mn></mtd><mtd columnalign=left><mn>1</mn></mtd></mtr>{}<mtr><mtd><mn>1</mn></mtd></mtr></mtable>", row(&["11", "11", "11"]));
    let near = across(&near);
    assert_eq!((near[..3].to_vec(), near[9]), (vec![40.0, 290.0, 472.0], 108.0));
}

#[test]
fn cells_are_centered_whatever_the_page_around_them_asks() {
    let content = format!("<math><mtable>{}{}</mtable></math>", row(&["1"]), row(&["11"]));
    for around in ["", "text-align:start", "text-align:end", "text-align:right", "direction:rtl"] {
        let doc = crate::html::parse(&format!("<!doctype html><style>div{{{around}}}math{{font:100px Test}}</style><div>{content}</div>"));
        let styles: Vec<_> = crate::css::compute(&doc, &HashMap::new()).into_iter().map(std::sync::Arc::new).collect();
        let root = (0..doc.nodes.len()).find(|&node| is_root(&doc, node)).unwrap();
        let picture = layout(&doc, &styles, &super::tests::book(), 1.0, root, &HashMap::new());
        assert_eq!(glyphs(&picture)[0].1, 74.0, "{around}");
    }
    // A rule for the cell itself still decides.
    let cell = across("<mtable><mtr><mtd style='text-align:end'><mn>1</mn></mtd></mtr><mtr><mtd><mn>11</mn></mtd></mtr></mtable>");
    assert_eq!(cell[0], 108.0);
}

#[test]
fn older_tables_align_each_row() {
    // The fraction line of the tall cell is 96 wide and the cell 236 high.
    let tall = "<mtd><mspace height=150 depth=50></mspace></mtd>".replace("150", "150px").replace("50>", "50px>");
    let at = |attributes: &str| {
        let content = format!("<mtable {attributes}><mtr>{tall}<mtd><mn>1</mn></mtd></mtr></mtable>");
        let picture = picture(&content);
        (glyphs(&picture)[0].2, picture.ascent, picture.height)
    };
    // 246 high around the axis: the top is at -148.
    assert_eq!(at(""), (25.0, 148, 246));
    assert_eq!(at("rowalign=baseline"), (25.0, 148, 246));
    assert_eq!(at("rowalign=top"), (-55.0, 148, 246));
    assert_eq!(at("rowalign=bottom"), (75.0, 148, 246));
    assert_eq!(at("rowalign=center"), (10.0, 148, 246));
    // Letters of one size have one axis, and an unknown word changes nothing.
    assert_eq!(at("rowalign=axis"), (25.0, 148, 246));
    assert_eq!(at("rowalign=middle"), (25.0, 148, 246));
    // A letter of twice the size has its axis 25 higher, so it goes down.
    let axis = |word: &str| down(&format!("<mtable><mtr rowalign={word}><mtd><mn>1</mn></mtd><mtd><mn mathsize=200%>1</mn></mtd></mtr></mtable>"));
    assert_eq!(axis("baseline")[0], axis("baseline")[1]);
    let cells = down("<mtable><mtr><mtd rowalign=axis><mn>1</mn></mtd><mtd rowalign=axis style='font-size:200%'><mn>1</mn></mtd></mtr></mtable>");
    assert_eq!(cells[1] - cells[0], 25.0);
    // The list of a table goes row by row, and the last word repeats.
    let rows = |attributes: &str| down(&format!("<mtable {attributes}>{}</mtable>", format!("<mtr>{tall}<mtd><mn>1</mn></mtd></mtr>").repeat(3)));
    let (usual, listed) = (rows(""), rows("rowalign='top bottom'"));
    assert_eq!([0, 1, 2].map(|row| listed[row] - usual[row]), [-80.0, 50.0, 50.0]);
    // The nearest element wins here too.
    let near = down(&format!("<mtable rowalign=bottom><mtr rowalign=top>{tall}<mtd><mn>1</mn></mtd><mtd rowalign=baseline><mn>1</mn></mtd></mtr></mtable>"));
    // The cell on the baseline is alone there, so its row begins with it.
    assert_eq!(near, [-55.0, -55.0]);
    // A cell over two rows uses the height of both.
    let spanning = |word: &str| down(&format!("<mtable><mtr><mtd rowspan=2 rowalign={word}><mn>1</mn></mtd><mtd><mn>1</mn></mtd></mtr>{}</mtable>", row(&["1"])));
    assert_eq!(["top", "center", "bottom"].map(|word| spanning(word)[0] - spanning(word)[1]), [0.0, 58.0, 116.0]);
}

#[test]
fn labels_of_rows_stand_beside_the_table() {
    let label = "<mlabeledtr><mtd><mn>1</mn></mtd><mtd><mn>11</mn></mtd></mlabeledtr>";
    let table = |attributes: &str| format!("<mtable {attributes}>{}{label}{}</mtable>", row(&["11"]), row(&["11"]));
    // The table alone is 216 wide. The space of 80 and the label follow it.
    let right = places(&table(""));
    assert_eq!(size(&table("")), [216 + 80 + 68, 348]);
    assert_eq!(right.iter().map(|place| place[0]).collect::<Vec<_>>(), [40.0, 108.0, 296.0, 40.0, 108.0, 40.0, 108.0]);
    assert_eq!(right[2][1], right[3][1]);
    // On the left with a larger distance the columns move.
    let left = across(&table("side=left minlabelspacing=2em"));
    assert_eq!(left, [308.0, 376.0, 0.0, 308.0, 376.0, 308.0, 376.0]);
    assert_eq!(size(&table("side=left minlabelspacing=2em"))[0], 216 + 200 + 68);
    for (side, same) in [("leftoverlap", "left"), ("rightoverlap", "right"), ("top", "right")] {
        assert_eq!(across(&table(&format!("side={side}"))), across(&table(&format!("side={same}"))), "{side}");
    }
    assert_eq!(size(&table("minlabelspacing=thickmathspace"))[0], (216.0f64 + 500.0 / 18.0 + 68.0).ceil() as i32);
    assert_eq!(size(&table("minlabelspacing=wide"))[0], 364);
    // The widest label counts, and the others are centered or as they ask.
    let widths = |cell: &str| across(&format!("<mtable><mlabeledtr><mtd {cell}><mn>1</mn></mtd><mtd><mn>1</mn></mtd></mlabeledtr><mlabeledtr><mtd><mn>11</mn></mtd><mtd><mn>1</mn></mtd></mlabeledtr></mtable>"))[0];
    assert_eq!([widths(""), widths("columnalign=left"), widths("columnalign=right")], [262.0, 228.0, 296.0]);
    // A tall label makes its row higher, and a label alone is no column.
    let tall = "<mtable><mlabeledtr><mtd><mspace height=200px></mspace></mtd><mtd><mn>1</mn></mtd></mlabeledtr></mtable>";
    assert_eq!(size(tall), [148 + 80, 246]);
    assert_eq!(size("<mtable><mlabeledtr><mtd><mn>1</mn></mtd></mlabeledtr></mtable>")[0], 148);
    // The sides keep their names when the columns run from right to left.
    let turned = |side: &str| glyphs(&picture_with("dir=rtl", &format!("<mtable {side}>{label}</mtable>"), 1.0)).into_iter().map(|glyph| glyph.1).collect::<Vec<_>>();
    assert_eq!(turned(""), [296.0, 40.0, 108.0]);
    assert_eq!(turned("side=left"), [0.0, 188.0, 256.0]);
}

#[test]
fn older_tables_have_the_space_that_they_name() {
    let table = |attributes: &str| size(&format!("<mtable {attributes}>{}{}{}</mtable>", row(&["1", "1", "1"]), row(&["1", "1", "1"]), row(&["1", "1", "1"])));
    assert_eq!(table(""), [444, 348]);
    // Two gaps in each direction, and the outer sides stay.
    assert_eq!(table("columnspacing=2em"), [444 + 240, 348]);
    assert_eq!(table("columnspacing='0 1em'"), [444 - 80 + 20, 348]);
    assert_eq!(table("rowspacing='10px 0'"), [444, 348 - 36 - 46]);
    assert_eq!(table("rowspacing='wide 0'"), [444, 348 - 46]);
    assert_eq!(table("columnspacing=-1em"), [444 - 160, 348]);
    // The space to a frame needs the frame, which takes its own room.
    assert_eq!(table("framespacing='1em 2em'"), [444, 348]);
    assert_eq!(table("frame=solid"), [444 + 8, 348 + 8]);
    assert_eq!(table("frame=solid framespacing='1em 2em'"), [444 + 8 + 120, 348 + 8 + 354]);
    assert_eq!(table("frame=dashed framespacing=0"), [444 + 8 - 80, 348 + 8 - 46]);
    assert_eq!(table("frame=double"), [444, 348]);
    // Style rules for a cell are stronger than the attributes.
    let styled = |attributes: &str| size(&format!("<mtable {attributes}><mtr><mtd style='padding:0 7px'><mn>1</mn></mtd><mtd><mn>1</mn></mtd></mtr></mtable>"))[0];
    assert_eq!(styled("columnspacing=2em") - styled(""), 60);
}

#[test]
fn lines_of_older_tables_stop_at_wide_and_high_cells() {
    let table = |attributes: &str, rows: &str| rules(&picture(&format!("<mtable {attributes}>{rows}</mtable>")));
    let plain = row(&["1", "1", "1"]).repeat(3);
    // The table is 444 wide from -199 to 149, and a line is 4 thick.
    assert_eq!(table("", &plain), Vec::<[f64; 4]>::new());
    assert_eq!(table("rowlines=solid", &plain), [[0.0, -85.0, 444.0, 4.0], [0.0, 31.0, 444.0, 4.0]]);
    assert_eq!(table("rowlines='none solid'", &plain), [[0.0, 31.0, 444.0, 4.0]]);
    assert_eq!(table("columnlines='solid none'", &plain), [[146.0, -199.0, 4.0, 348.0]]);
    assert_eq!(table("columnlines=double rowlines=dotted frame=groove", &plain), Vec::<[f64; 4]>::new());
    assert_eq!(table("frame=solid", &plain), [[0.0, -203.0, 452.0, 4.0], [0.0, 149.0, 452.0, 4.0], [0.0, -203.0, 4.0, 356.0], [448.0, -203.0, 4.0, 356.0]]);
    // Dashes begin and end with the line and have even gaps.
    let dashes = table("rowlines='dashed none'", &plain);
    assert!(dashes.len() == 19 && dashes[0] == [0.0, -85.0, 12.0, 4.0] && dashes[18] == [432.0, -85.0, 12.0, 4.0], "{dashes:?}");
    // The first row has a cell over two columns, the last column one over two rows.
    let spans = format!("<mtr><mtd columnspan=2><mn>1</mn></mtd><mtd rowspan=2><mn>1</mn></mtd></mtr>{}{}", row(&["1", "1"]), row(&["1", "1", "1"]));
    assert_eq!(table("rowlines=solid", &spans), [[0.0, -85.0, 296.0, 4.0], [0.0, 31.0, 444.0, 4.0]]);
    assert_eq!(table("columnlines=solid", &spans), [[146.0, -83.0, 4.0, 232.0], [294.0, -199.0, 4.0, 348.0]]);
    // They have the color of the table.
    let colored = picture(&format!("<mtable mathcolor=red rowlines=solid>{plain}</mtable>"));
    assert!(colored.marks.iter().filter(|mark| matches!(mark.ink, Ink::Rule { .. })).all(|mark| mark.color == 0xff0000));
    // From right to left the first gap is the right one.
    let turned = picture_with("dir=rtl", &format!("<mtable columnlines='solid none'>{plain}</mtable>"), 1.0);
    assert_eq!(rules(&turned), [[294.0, -199.0, 4.0, 348.0]]);
    // A table of many lines stays within the limit for a formula.
    let many = picture(&format!("<mtable frame=dashed rowlines=dashed columnlines=dashed>{}</mtable>", row(&["1"; 40]).repeat(100)));
    assert!(many.marks.len() <= 2 * MAX_MARKS);
}

#[test]
fn menclose_draws_lines_beside_its_content() {
    // Two letters are 136 wide and 70 high. The space is 40 at the sides and
    // half the height of an x above and below.
    let space = |notation: &str| { let it = picture(&format!("<menclose notation='{notation}'><mn>11</mn></menclose>")); (it.width, it.ascent, it.height, rules(&it)) };
    let (width, ascent, height, lines) = space("box");
    let gap = f64::from(ascent) - 74.0;
    assert!(gap > 10.0 && width == 136 + 88 && f64::from(height) == 70.0 + 2.0 * (gap + 4.0), "{width} {ascent} {height}");
    let (top, high) = (-74.0 - gap, 78.0 + 2.0 * gap);
    assert_eq!(lines, [[0.0, top, 224.0, 4.0], [220.0, top, 4.0, high], [0.0, gap, 224.0, 4.0], [0.0, top, 4.0, high]]);
    // The two sides of an actuarial sign and of a factorial meet.
    assert_eq!(space("actuarial"), space("top right"));
    assert_eq!(space("actuarial").3, [[0.0, top, 180.0, 4.0], [176.0, top, 4.0, 74.0 + gap]]);
    assert_eq!(space("madruwb").3, [[176.0, -70.0, 4.0, 74.0 + gap], [0.0, gap, 180.0, 4.0]]);
    assert_eq!(space("left").3, [[0.0, -70.0, 4.0, 70.0]]);
    // Each is drawn as if it were alone, whatever the case of its letters.
    assert_eq!(space("LEFT  left\n").3.len(), 1);
    assert_eq!(space("box left").0, 224);
    // The baseline is the one of the content.
    let beside = glyphs(&picture("<mn>1</mn><menclose notation=box><mn>1</mn></menclose>"));
    assert_eq!(beside[0].2, beside[1].2);
}

#[test]
fn an_operator_in_menclose_is_no_operator_of_the_row_around_it() {
    // The space of the sign stays within the box. A row of its own gives its
    // only sign the usual space of 4/18 em on both sides.
    let it = picture("<mn>1</mn><menclose notation=box><mo>+</mo></menclose><mn>1</mn>");
    let (sign, lines) = (glyphs(&it)[1].1, rules(&it));
    assert_eq!(((sign - lines[0][0]) * 10.0).round() / 10.0, 66.2);
    assert_eq!(lines[0][0], 68.0);
}

#[test]
fn menclose_without_a_known_notation_draws_nothing() {
    let plain = picture("<mrow><mn>11</mn></mrow>");
    for content in ["<menclose><mn>11</mn></menclose>", "<menclose notation=''><mn>11</mn></menclose>", "<menclose notation='cloud text'><mn>11</mn></menclose>"] {
        let it = picture(content);
        assert!(it.marks.iter().all(|mark| !matches!(mark.ink, Ink::Rule { .. } | Ink::Stroke { .. })), "{content}");
        assert_eq!((it.width, it.ascent, it.height), (plain.width, plain.ascent, plain.height), "{content}");
    }
    // An unknown word does not hide a known one.
    assert_eq!(rules(&picture("<menclose notation='cloud left'><mn>11</mn></menclose>")).len(), 1);
}

#[test]
fn menclose_draws_curves_strikes_and_arrows() {
    let drawn = |notation: &str| { let it = picture(&format!("<menclose notation='{notation}'><mn>11</mn></menclose>")); ([it.width, it.ascent, it.height], strokes(&it)) };
    // Strikes take no room.
    let plain = [136, 70, 70];
    for (notation, from, to) in [("updiagonalstrike", [2.0, -2.0], [134.0, -68.0]), ("downdiagonalstrike", [2.0, -68.0], [134.0, -2.0])] {
        assert_eq!(drawn(notation), (plain, vec![(vec![from, to], 4.0)]), "{notation}");
    }
    for (notation, line) in [("verticalstrike", [66.0, -70.0, 4.0, 70.0]), ("horizontalstrike", [0.0, -37.0, 136.0, 4.0])] {
        let it = picture(&format!("<menclose notation={notation}><mn>11</mn></menclose>"));
        assert_eq!((it.width, rules(&it)), (136, vec![line]), "{notation}");
    }
    // An arrow has its tip at the end, and a head of two barbs.
    for (notation, tips) in [("uparrow", vec![[68.0, -68.0]]), ("downarrow", vec![[68.0, -2.0]]), ("leftarrow", vec![[2.0, -35.0]]), ("rightarrow", vec![[134.0, -35.0]]),
        ("northeastarrow", vec![[134.0, -68.0]]), ("northwestarrow", vec![[2.0, -68.0]]), ("southeastarrow", vec![[134.0, -2.0]]), ("southwestarrow", vec![[2.0, -2.0]]),
        ("updiagonalarrow", vec![[134.0, -68.0]]), ("updownarrow", vec![[68.0, -2.0], [68.0, -68.0]]), ("leftrightarrow", vec![[2.0, -35.0], [134.0, -35.0]]),
        ("northwestsoutheastarrow", vec![[2.0, -68.0], [134.0, -2.0]]), ("northeastsouthwestarrow", vec![[2.0, -2.0], [134.0, -68.0]])] {
        let lines = drawn(notation).1;
        assert_eq!(lines.len(), tips.len() + 1, "{notation}");
        assert_eq!(lines[1..].iter().map(|line| line.0[1]).collect::<Vec<_>>(), tips, "{notation}");
        // The barbs lie behind the tip, on both sides of the line.
        let (from, to) = (lines[0].0[0], lines[0].0[1]);
        for (head, _) in &lines[1..] {
            let side = |point: [f64; 2]| (to[0] - from[0]) * (point[1] - from[1]) - (to[1] - from[1]) * (point[0] - from[0]);
            assert!(side(head[0]) * side(head[2]) < 0.0, "{notation}");
        }
    }
    // Circles and rounded boxes lie around the content.
    for notation in ["circle", "roundedbox"] {
        let (size, lines) = drawn(notation);
        let points = &lines[0].0;
        let edge = |index: usize, least: bool| points.iter().map(|point| point[index]).fold(if least { f64::INFINITY } else { f64::NEG_INFINITY }, if least { f64::min } else { f64::max });
        assert!(points.len() > 16 && points[0] == points[points.len() - 1], "{notation}");
        assert!((edge(0, true) - 2.0).abs() < 0.5 && (edge(0, false) + 2.0 - f64::from(size[0])).abs() < 1.5, "{notation}");
        assert!(edge(1, true) < -70.0 && edge(1, false) > 0.0, "{notation}");
    }
    // The circle is the same beside a box, in its place around the content.
    let (alone, both) = (drawn("circle").1, drawn("circle box").1);
    let step = both[0].0[0][0] - alone[0].0[0][0];
    assert_eq!(both.len(), 1);
    assert!(alone[0].0.iter().zip(&both[0].0).all(|(a, b)| (a[0] + step - b[0]).abs() < 0.03 && a[1] == b[1]));
    // A root, a division and a phase angle begin before the content.
    for notation in ["radical", "longdiv", "phasorangle"] {
        let (size, lines) = drawn(notation);
        let end = lines[0].0.last().unwrap()[0] + 2.0;
        assert!(size[0] > 150 && lines.len() == 1 && (0.0..1.0).contains(&(f64::from(size[0]) - end)), "{notation}: {size:?} {lines:?}");
    }
}

#[test]
fn menclose_follows_the_direction_and_the_color() {
    let drawn = |attributes: &str, notation: &str| picture_with(attributes, &format!("<menclose notation={notation} mathcolor=red><mn>11</mn></menclose>"), 1.0);
    for notation in ["phasorangle", "radical"] {
        let (plain, turned) = (drawn("", notation), drawn("dir=rtl", notation));
        let (left, right) = (strokes(&plain).remove(0).0, strokes(&turned).remove(0).0);
        let width = left.last().unwrap()[0] + 2.0;
        for (a, b) in left.iter().zip(&right) { assert!((width - a[0] - b[0]).abs() < 0.02 && a[1] == b[1], "{notation}: {left:?} {right:?}"); }
        assert!(glyphs(&turned)[0].1 == 0.0 && glyphs(&plain)[0].1 > 20.0, "{notation}");
        assert!(plain.marks.iter().filter(|mark| matches!(mark.ink, Ink::Stroke { .. })).all(|mark| mark.color == 0xff0000));
    }
    // The other notations stay as they are.
    for notation in ["updiagonalstrike", "longdiv", "northeastarrow", "circle"] {
        assert_eq!(strokes(&drawn("", notation)), strokes(&drawn("dir=rtl", notation)), "{notation}");
    }
}

#[test]
fn strokes_cover_each_pixel_once() {
    // A level line of two pixels covers two rows and nothing else.
    let mut grid = vec![0.0; 20 * 10];
    enclose::stroke(&[[3.0, 5.0], [16.0, 5.0]], 2.0, [0.0, 0.0], [20, 10], |x, y, cover| { assert_eq!(grid[y * 20 + x], 0.0); grid[y * 20 + x] = cover; });
    assert!((6..14).all(|x| grid[4 * 20 + x] == 1.0 && grid[5 * 20 + x] == 1.0 && grid[3 * 20 + x] == 0.0 && grid[6 * 20 + x] == 0.0));
    // Two lines through one point do not paint it twice, and a part outside
    // of the picture is left out.
    let mut seen = std::collections::HashSet::new();
    enclose::stroke(&[[-50.0, -50.0], [10.0, 5.0], [60.0, -40.0], [10.0, 5.0]], 3.0, [0.0, 0.0], [20, 10], |x, y, cover| {
        assert!(x < 20 && y < 10 && cover > 0.0 && cover <= 1.0 && seen.insert((x, y)));
    });
    assert!(seen.contains(&(10, 5)));
    enclose::stroke(&[[f64::NAN, 0.0], [1.0, f64::INFINITY]], 1.0, [0.0, 0.0], [20, 10], |_, _, _| panic!("no such line"));
    let picture = block("<menclose notation='circle updiagonalstrike'><mn>1</mn></menclose>");
    let bitmap = picture.paint(&|| true).unwrap();
    assert!(bitmap.pixels.iter().any(|pixel| pixel >> 24 == 255));
}
