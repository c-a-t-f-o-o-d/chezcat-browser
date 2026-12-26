use super::super::tests::{entry, font_with, matrix, number, variation_store, Source};
use super::*;

/// A list for a dictionary, with the difference to the number before.
fn list(values: &[i32], operator: &[u8]) -> Vec<u8> {
    let mut last = 0;
    let mut out: Vec<u8> = values.iter().flat_map(|value| { let step = number(value - last); last = *value; step }).collect();
    out.extend(operator);
    out
}
/// The baseline, small letters and capitals.
fn blues() -> Vec<u8> { list(&[-15, 0, 547, 559, 700, 715], &[6]) }

/// Bars between these heights, 500 units wide.
fn bars(heights: &[[i32; 2]]) -> String {
    let mut at = 0;
    heights.iter().map(|[low, high]| { let bar = format!("0 {} rmoveto 500 hlineto {} vlineto -500 hlineto ", low - at, high - low); at = *high; bar }).collect()
}
/// The same bars as stems.
fn stems(heights: &[[i32; 2]]) -> String {
    let mut at = 0;
    heights.iter().map(|[low, high]| { let stem = format!("{} {} ", low - at, high - low); at = *high; stem }).collect()
}
fn hinted(heights: &[[i32; 2]]) -> String { format!("{}hstem {}endchar", stems(heights), bars(heights)) }
fn source(text: &str, values: Vec<u8>) -> Source { Source { values, ..Source::new(&[text]) } }

fn outline(source: &Source, glyph: u16, weights: &[f64], scale: f64) -> Outline {
    let table = source.build();
    Face::parse(&table, source.two, source.glyphs.len(), 1000).unwrap().fitted(&table, glyph, weights, scale).unwrap()
}
/// The heights of all points in hundredths of a pixel, each one once.
fn sorted(outline: &Outline, scale: f64) -> Vec<f64> {
    let mut all: Vec<f64> = outline.points.iter().filter(|point| point.on).map(|point| (f64::from(point.y) * scale * 100.0).round() / 100.0 + 0.0).collect();
    all.sort_by(f64::total_cmp);
    all.dedup();
    all
}
fn heights(source: &Source, scale: f64) -> Vec<f64> { sorted(&outline(source, 0, &[], scale), scale) }

#[test]
fn letters_share_their_heights() {
    let flat = [[0, 80], [310, 390], [620, 700]];
    let letter = source(&hinted(&flat), blues());
    // At 12 pixels a stem has 0.96 pixels, and capitals have 8.4.
    assert_eq!(heights(&letter, 0.012), [0.0, 1.0, 4.0, 5.0, 7.0, 8.0]);
    // Without stems the shared heights move nothing.
    assert_eq!(heights(&source(&format!("{}endchar", bars(&flat)), blues()), 0.012), [0.0, 0.96, 3.72, 4.68, 7.44, 8.4]);
    // Nothing moves sideways.
    assert!(outline(&letter, 0, &[], 0.012).points.iter().all(|point| point.x == 0.0 || point.x == 500.0));
    // Round letters go beyond the flat ones, but not in small sizes.
    let round = source(&hinted(&[[-15, 65], [635, 715]]), blues());
    assert_eq!(heights(&round, 0.012), [0.0, 1.0, 7.0, 8.0]);
    assert_eq!(heights(&round, 0.039), [0.0, 3.0, 24.0, 27.0]);
    assert_eq!(heights(&round, 0.04), [-0.6, 2.4, 25.6, 28.6]);
    // The font gives the size from which on this is so, here ten pixels.
    let values = |more: &[u8]| [blues(), more.to_vec()].concat();
    assert_eq!(heights(&source(&hinted(&[[-15, 65]]), values(&[30, 0xa0, 0x1f, 12, 9])), 0.012), [-0.18, 0.82]);
    // Small differences show when they reach half a pixel, or the distance that
    // the font gives.
    let near = |scale: f64, more: &[u8]| heights(&source(&hinted(&[[-5, 75]]), values(more)), scale)[0];
    assert_eq!([near(0.05, &[]), near(0.1, &[]), near(0.05, &list(&[5], &[12, 10]))], [0.0, -0.5, -0.25]);
    // Edges a bit outside of a shared height belong to it.
    let loose = |low: i32, more: &[u8]| heights(&source(&hinted(&[[low, low + 80]]), values(more)), 0.035)[0];
    assert_eq!([loose(-16, &[]), loose(-17, &[]), loose(-17, &list(&[2], &[12, 11]))], [0.0, -1.0, 0.0]);
    // Heights below the line, and those of the family while they are less than
    // a pixel away.
    let below = source(&hinted(&[[-210, -130]]), values(&list(&[-210, -200], &[7])));
    assert_eq!(heights(&below, 0.013), [-3.0, -2.0]);
    let family = source(&hinted(&[[620, 700]]), values(&list(&[-15, 0, 640, 655, 740, 750], &[8])));
    assert_eq!([heights(&family, 0.012), heights(&family, 0.03)], [[8.0, 9.0], [19.0, 21.0]]);
    let family = source(&hinted(&[[-210, -130]]), [values(&list(&[-210, -200], &[7])), list(&[-250, -240], &[9])].concat());
    assert_eq!([heights(&family, 0.0128)[0], heights(&below, 0.0116)[0]], [-3.0, -2.0]);
}

#[test]
fn stems_have_the_widths_of_their_font() {
    let width = |width: i32, scale: f64, values: &[Vec<u8>]| { let all = heights(&source(&hinted(&[[0, width]]), [blues(), values.concat()].concat()), scale); all[1] - all[0] };
    // Thin stems keep one pixel, and others get whole ones.
    assert_eq!([width(20, 0.012, &[]), width(80, 0.03, &[]), width(90, 0.03, &[])], [1.0, 2.0, 3.0]);
    // A width less than half a pixel from the most common one is the same.
    let common = [list(&[60, 82], &[12, 12]), list(&[82], &[10])];
    assert_eq!([width(90, 0.03, &common), width(90, 0.1, &common)], [2.0, 9.0]);
    assert_eq!([width(62, 0.024, &common), width(62, 0.024, &common[..1])], [2.0, 1.0]);
    // Other common widths count for those that are close to them.
    assert_eq!([width(48, 0.03, &common[..1]), width(48, 0.03, &[])], [2.0, 1.0]);
}

#[test]
fn single_edges_are_aligned() {
    // A letter with a stem below and an upper edge only, and the opposite.
    let foot = source(&format!("0 80 620 -20 hstem {}endchar", bars(&[[0, 80], [80, 700]])), blues());
    assert_eq!(heights(&foot, 0.012), [0.0, 1.0, 8.0]);
    let flag = source(&format!("21 -21 620 80 hstem {}endchar", bars(&[[0, 620], [620, 700]])), blues());
    assert_eq!(heights(&flag, 0.012), [0.0, 7.0, 8.0]);
    // Edges at no shared height go to the next pixel, and what is above them
    // goes with them.
    let free = source(&format!("121 -21 400 -20 hstem {}endchar", bars(&[[100, 500], [500, 600]])), blues());
    assert_eq!(heights(&free, 0.012), [1.0, 6.0, 7.2]);
    // Other heights below zero have no meaning.
    assert_eq!(heights(&source(&format!("100 -30 hstem {}endchar", bars(&[[70, 100]])), blues()), 0.012), [0.84, 1.2]);
}

#[test]
fn masks_choose_the_stems() {
    // The second stem overlaps the first one, and each has its bar.
    let masked = |second: &str| format!("100 80 -40 80 hstemhm hintmask #80 {}hintmask {second} 0 -40 rmoveto 500 hlineto 80 vlineto -500 hlineto endchar", bars(&[[100, 180]]));
    assert_eq!(heights(&source(&masked("#40"), vec![]), 0.0125), [1.0, 2.0, 3.0]);
    // Without its stem the second bar follows the first one.
    assert_eq!(heights(&source(&masked("#80"), vec![]), 0.0125), [1.0, 1.5, 2.0, 2.5]);
    // Of stems that overlap at the same time the lowest one counts.
    assert_eq!(heights(&source(&hinted(&[[100, 180], [140, 220]]), vec![]), 0.0125), [1.0, 1.5, 2.0, 2.5]);
    // Both stems have the edge at 453. Alone the thin one would be a pixel
    // higher.
    let thin = format!("{}hstem {}endchar", stems(&[[398, 453]]), bars(&[[398, 453]]));
    assert_eq!(heights(&source(&thin, vec![]), 0.012), [5.0, 6.0]);
    let shared = format!("280 173 -55 55 hstemhm hintmask #80 {}hintmask #40 0 -55 rmoveto 500 hlineto 55 vlineto -500 hlineto endchar", bars(&[[280, 453]]));
    assert_eq!(heights(&source(&shared, vec![]), 0.012), [3.0, 4.0, 5.0]);
}

#[test]
fn a_mask_inside_a_contour_leaves_its_last_point() {
    // The point at 140 is in the middle of the first stem, and the lower edge
    // of the second one.
    let text = "100 80 -40 80 hstemhm hintmask #80 0 140 rmoveto 100 hlineto hintmask #40 10 0 10 0 10 80 rrcurveto endchar";
    let outline = outline(&source(text, vec![]), 0, &[], 0.0125);
    let points: Vec<[f64; 2]> = outline.points.iter().map(|point| [f64::from(point.x), f64::from(point.y) * 0.0125]).collect();
    assert_eq!(points[..2], [[0.0, 1.5], [100.0, 1.5]]);
    assert_eq!(points[points.len() - 1], [130.0, 3.0]);
    // The curve leaves from there and has no step.
    assert!(points[2][1] < 1.8 && points.windows(2).all(|pair| pair[1][1] >= pair[0][1]), "{points:?}");
}

#[test]
fn stems_stay_in_order_and_inside_their_glyph() {
    let of = |heights: &[[i32; 2]]| source(&hinted(heights), blues());
    // The second stem would touch the first one, and moves up.
    assert_eq!(heights(&of(&[[0, 80], [110, 190], [620, 700]]), 0.012), [0.0, 1.0, 2.0, 3.0, 7.0, 8.0]);
    // A gap that nobody can see may close.
    assert_eq!(heights(&of(&[[0, 80], [95, 175], [620, 700]]), 0.012), [0.0, 1.0, 2.0, 7.0, 8.0]);
    // Eight stems with gaps have no room in eight pixels. The outer ones hold,
    // and the glyph does not grow.
    let many: Vec<[i32; 2]> = (0..8).map(|at| [at * 94, at * 94 + 42]).collect();
    let all = heights(&of(&many), 0.012);
    assert_eq!([all[0], all[1], all[14], all[15]], [0.0, 1.0, 7.0, 8.0]);
    assert!(all.len() == 16 && all.windows(2).all(|pair| pair[0] < pair[1]), "{all:?}");
    // Without a shared height above them they do not push each other up.
    for count in 3..20 {
        let many: Vec<[i32; 2]> = (0..count).map(|at| [at * 94, at * 94 + 42]).collect();
        let all = heights(&of(&many), 0.012);
        let end = f64::from(count * 94 - 52) * 0.012;
        assert!((all[all.len() - 1] - end).abs() <= 1.5 && all.windows(2).all(|pair| pair[0] < pair[1]), "{end} {all:?}");
    }
}

#[test]
fn equal_counters_have_equal_pixels() {
    let three = [[100, 160], [280, 340], [460, 520]];
    let text = |counters: &str| format!("{}hstemhm {counters} hintmask #e0 {}endchar", stems(&three), bars(&three));
    let at = |counters: &str, scale: f64, values: Vec<u8>| heights(&source(&text(counters), values), scale);
    assert_eq!(at("", 0.0225, vec![]), [2.0, 3.0, 6.0, 7.0, 11.0, 12.0]);
    assert_eq!(at("cntrmask #e0", 0.0225, vec![]), [2.0, 3.0, 6.0, 7.0, 10.0, 11.0]);
    // Two stems have one counter only.
    assert_eq!(at("cntrmask #c0", 0.0225, vec![]), at("", 0.0225, vec![]));
    // The glyph would lose 1.4 of 8.4 pixels, which the font has to allow.
    assert_eq!(at("cntrmask #e0", 0.02, vec![]), [2.0, 3.0, 6.0, 7.0, 9.0, 10.0]);
    assert_eq!(at("cntrmask #e0", 0.02, vec![30, 0xa2, 0xff, 12, 18]), [3.0, 4.0, 6.0, 7.0, 9.0, 10.0]);
}

#[test]
fn accents_and_parts_have_their_own_hints() {
    // The names e and acute are numbers 70 and 125.
    let (letter, accent) = (hinted(&[[0, 80]]), hinted(&[[500, 560]]));
    let whole = Source { values: blues(), charset: Some(vec![0, 0, 70, 0, 125, 1, 0]), ..Source::new(&["endchar", &letter, &accent, "0 10 100 101 194 endchar"]) };
    assert_eq!([1, 2].map(|glyph| sorted(&outline(&whole, glyph, &[], 0.012), 0.012)), [[0.0, 1.0], [6.0, 7.0]]);
    // The accent goes up by 1.2 pixels, which are one.
    assert_eq!(sorted(&outline(&whole, 3, &[], 0.012), 0.012), [0.0, 1.0, 7.0, 8.0]);
    // A part with a size of its own, and a turned one that stays as it is.
    let text = hinted(&[[0, 40], [310, 350]]);
    let mut parts = Source { values: blues(), select: Some(vec![0, 0, 1]), ..Source::new(&[&text, &text]) };
    parts.parts = vec![(matrix(["0.001", "0", "0.0002", "0.002", "0", "0"]), vec![]), (matrix(["0.001", "0.0002", "0", "0.001", "0", "0"]), vec![])];
    assert_eq!(sorted(&outline(&parts, 0, &[], 0.012), 0.012), [0.0, 1.0, 7.0, 8.0]);
    assert_eq!(sorted(&outline(&parts, 1, &[], 0.012), 0.012), [0.0, 0.48, 1.2, 1.68, 3.72, 4.2, 4.92, 5.4]);
}

#[test]
fn variable_fonts_have_values_for_each_instance() {
    let dict = |text: &[i32], weights: &dyn Fn(usize) -> Result<Vec<f64>>| Values::read(&Dict::varied(&text.iter().flat_map(|value| if *value > 9000 { vec![(*value - 9000) as u8] } else { number(*value) }).collect::<Vec<_>>(), Some(weights)).unwrap());
    // Two numbers, two changes for each, then how many there are.
    let blended = dict(&[1, 9022, -15, 15, 0, 0, 2, 4, 2, 9023, 9006], &|part| { assert_eq!(part, 1); Ok(vec![1.0, 0.5]) });
    assert_eq!(blended.zones, [Zone { low: -15.0, high: 4.0, flat: 4.0, top: false }]);
    // Capitals grow by 40 units with the weight, and their upper stem too.
    let mut font = Source::two(&[&format!("0 80 540 40 0 1 blend 80 hstem {}", bars(&[[0, 80], [660, 740]]))]);
    font.store = Some(variation_store());
    font.values = [-15, 15, 700, 15, 0, 0, 0, 0, 40, 0, 0, 0, 4].into_iter().flat_map(number).chain([23, 6]).collect();
    assert_eq!(sorted(&outline(&font, 0, &[0.0, 0.0], 0.012), 0.012), [0.0, 1.0, 7.5, 8.48]);
    assert_eq!(sorted(&outline(&font, 0, &[1.0, 0.0], 0.012), 0.012), [0.0, 1.0, 8.0, 9.0]);
}

#[test]
fn text_uses_the_hints_and_shapes_do_not() {
    let letter = hinted(&[[0, 80], [310, 390], [620, 700]]);
    let texts: Vec<&str> = (0..8).map(|glyph| if glyph == 2 { &*letter } else { "endchar" }).collect();
    let source = Source { values: blues(), ..Source::new(&texts) };
    let gasp = |wish: u8| vec![(*b"gasp", vec![0, 0, 0, 1, 0xff, 0xff, 0, wish])];
    let font = |more| crate::font::Font::parse(&font_with(&source, more)).unwrap();
    // Rows with ink in the middle of the letter.
    let rows = |font: &crate::font::Font| { let image = font.rasterize(2, 12.0).unwrap(); image.coverage.chunks(image.width).map(|row| row[row.len() / 2]).filter(|ink| *ink > 0).collect::<Vec<_>>() };
    assert_eq!(rows(&font(vec![])), [255; 3]);
    assert_eq!(rows(&font(gasp(3))), [255; 3]);
    // A font that wants no fitting at this size has its exact outline.
    let smooth = rows(&font(gasp(2)));
    assert!(smooth.len() > 3 && smooth.iter().any(|ink| *ink < 250), "{smooth:?}");
    // Formulas and drawings use the outline without a size.
    let tops = |font: &crate::font::Font| font.contours(2).unwrap().iter().flatten().map(|point| (point.1 * 1000.0).round()).fold(0.0, f64::max);
    assert_eq!(tops(&font(vec![])), 700.0);
}

#[test]
fn hostile_hints_end() {
    // Masks for many stems, again and again, end with the limit of a glyph,
    // which then has its exact outline or none.
    let many = format!("{}hstemhm", "1 1 ".repeat(200));
    let masks = format!("hintmask {}1 1 rlineto ", "#ff ".repeat(100)).repeat(600);
    let source = source(&format!("{many} {many} {many} {many} 0 0 rmoveto {masks} endchar"), entry(&[7], 10));
    let table = source.build();
    let face = Face::parse(&table, false, 1, 1000).unwrap();
    let start = std::time::Instant::now();
    assert!(face.outline(&table, 0, &[]).is_ok());
    assert!(face.fitted(&table, 0, &[], 0.012).unwrap_err().contains("limit"));
    assert!(start.elapsed().as_secs() < 5);
    // Strange numbers move points, but not out of all bounds.
    let odd = [list(&[5000, -5000, 32000, 31000], &[6]), list(&[-9], &[12, 11]), list(&[-32000], &[12, 9]), list(&[0], &[10])].concat();
    for scale in [0.0001, 0.012, 30.0] {
        for point in outline(&self::source(&hinted(&[[-900, 5000], [5001, 5002], [31000, 32000]]), odd.clone()), 0, &[], scale).points { assert!(point.y.is_finite() && f64::from(point.y).abs() <= 40_000.0 + 2.0 / scale, "{scale} {point:?}"); }
    }
}
