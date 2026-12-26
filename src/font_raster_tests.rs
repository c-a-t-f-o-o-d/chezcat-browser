use super::*;

fn outline(contours: &[&[(f32, f32)]]) -> Outline {
    let mut outline = Outline::default();
    for contour in contours {
        outline.points.extend(contour.iter().map(|&(x, y)| Point { x, y, on: true }));
        outline.ends.push(outline.points.len() - 1);
    }
    outline
}

fn drawn(contours: &[&[(f32, f32)]], ink: Ink) -> GlyphBitmap { draw(outline(contours), [1.0; 2], [0.0; 2], 0.0, ink).unwrap() }

/// The pixels of a plain picture by their column and their height.
fn plain(contours: &[&[(f32, f32)]], rule: Option<Dropouts>) -> Vec<(i32, i32)> {
    let bitmap = drawn(contours, Ink::Plain(rule));
    assert!(bitmap.coverage.iter().all(|&cover| cover == 0 || cover == 255));
    let mut found: Vec<_> = bitmap.coverage.iter().enumerate().filter(|(_, cover)| **cover != 0)
        .map(|(at, _)| (bitmap.left + (at % bitmap.width) as i32, -1 - bitmap.top - (at / bitmap.width) as i32)).collect();
    found.sort_unstable();
    found
}

const LEFT: Dropouts = Dropouts { middle: false, stubs: true };

#[test]
fn shades_follow_the_four_lines_of_each_pixel() {
    // A quarter, a whole and an eighth of a pixel from left to right.
    let bitmap = drawn(&[&[(0.75, 0.0), (0.75, 1.0), (2.125, 1.0), (2.125, 0.0)]], Ink::Gray);
    let row = |bitmap: &GlyphBitmap, y: i32| -> Vec<u8> {
        let row = (-1 - y - bitmap.top) as usize;
        bitmap.coverage[row * bitmap.width..][..bitmap.width].iter().copied().filter(|&cover| cover != 0).collect()
    };
    let shade = |sum: u32| ((sum * 255 + 512) / 1024) as u8;
    assert_eq!(row(&bitmap, 0), [shade(4 * 64), 255, shade(4 * 32)]);
    // The centers are at 1/8, 3/8, 5/8 and 7/8: a bar up to 0.4 has two of them.
    for (height, lines) in [(0.1, 0), (0.13, 1), (0.4, 2), (0.63, 3), (0.874, 3), (0.876, 4)] {
        let bitmap = drawn(&[&[(0.0, 0.0), (0.0, height), (1.0, height), (1.0, 0.0)]], Ink::Gray);
        assert_eq!(bitmap.coverage.iter().copied().max().unwrap(), shade(lines * 256), "{height}");
    }
    // Half of a 256th rounds up in every line: 1/512 of a pixel counts as 1/256.
    let thin = drawn(&[&[(0.0, 0.0), (0.0, 1.0), (1.0 / 512.0, 1.0), (1.0 / 512.0, 0.0)]], Ink::Gray);
    assert_eq!(thin.coverage.iter().copied().max().unwrap(), shade(4));
    // Contours that lie on each other in one direction count once, and two
    // parts of a pixel add up to no more than all of it.
    let square: &[(f32, f32)] = &[(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)];
    assert_eq!(drawn(&[square, square], Ink::Gray).coverage, drawn(&[square], Ink::Gray).coverage);
}

#[test]
fn curves_stay_within_a_tenth_of_a_pixel() {
    // A circle of eight curves as in fonts, 100 pixels wide.
    let (r, k) = (50.0f32, 50.0 * (std::f32::consts::PI / 8.0).tan());
    let d = r * std::f32::consts::FRAC_1_SQRT_2;
    let on = |x, y| Point { x, y, on: true };
    let off = |x, y| Point { x, y, on: false };
    let points = vec![on(r, 0.0), off(r, k), on(d, d), off(k, r), on(0.0, r), off(-k, r), on(-d, d), off(-r, k), on(-r, 0.0), off(-r, -k), on(-d, -d), off(-k, -r), on(0.0, -r), off(k, -r), on(d, -d), off(r, -k)];
    let edges = lines(&Outline { ends: vec![points.len() - 1], points }).unwrap();
    assert!((24..200).contains(&edges.len()), "{}", edges.len());
    for edge in edges {
        for part in [0.0, 0.25, 0.5, 0.75] {
            let (x, y) = (edge.x0 + part * (edge.x1 - edge.x0), edge.y0 + part * (edge.y1 - edge.y0));
            // The curves themselves leave the circle by less than a hundredth
            // of their size.
            assert!((x.hypot(y) - r).abs() < 0.1 + 0.15, "{x} {y}");
        }
    }
}

#[test]
fn whole_pixels_have_their_center_inside_or_on_a_contour() {
    // From 0.6 to 2.5: the center of the first pixel is outside, and that of
    // the third is on the contour. So it is with the upper and lower sides.
    let square: &[(f32, f32)] = &[(0.6, 0.5), (0.6, 2.4), (2.5, 2.4), (2.5, 0.5)];
    assert_eq!(plain(&[square], None), [(1, 0), (1, 1), (2, 0), (2, 1)]);
    let square: &[(f32, f32)] = &[(0.5, 0.6), (0.5, 1.5), (1.4, 1.5), (1.4, 0.6)];
    assert_eq!(plain(&[square], None), [(0, 1)]);
    // The tip of a triangle on a center.
    assert_eq!(plain(&[&[(0.0, 0.0), (0.5, 1.5), (1.0, 0.0)]], None), [(0, 0), (0, 1)]);
    // Holes, whose contour goes the other way, keep the rule.
    let outer: &[(f32, f32)] = &[(0.0, 0.0), (0.0, 3.0), (3.0, 3.0), (3.0, 0.0)];
    let hole: &[(f32, f32)] = &[(0.9, 0.9), (2.1, 0.9), (2.1, 2.1), (0.9, 2.1)];
    let found = plain(&[outer, hole], None);
    assert_eq!(found.len(), 8);
    assert!(!found.contains(&(1, 1)));
}

#[test]
fn thin_strokes_get_their_pixels_back() {
    // An upright stroke between the centers of two columns, over five lines.
    let stroke: &[(f32, f32)] = &[(1.8, 0.0), (1.8, 5.0), (2.1, 5.0), (2.1, 0.0)];
    assert_eq!(plain(&[stroke], None), []);
    let column = |x: i32, rows: std::ops::Range<i32>| rows.map(|y| (x, y)).collect::<Vec<_>>();
    assert_eq!(plain(&[stroke], Some(LEFT)), column(1, 0..5));
    // Its middle is at 1.95, nearer to 1.5 than to 2.5. Another one is not.
    assert_eq!(plain(&[stroke], Some(Dropouts { middle: true, ..LEFT })), column(1, 0..5));
    let right: &[(f32, f32)] = &[(1.9, 0.0), (1.9, 5.0), (2.3, 5.0), (2.3, 0.0)];
    assert_eq!(plain(&[right], Some(LEFT)), column(1, 0..5));
    assert_eq!(plain(&[right], Some(Dropouts { middle: true, ..LEFT })), column(2, 0..5));
    // Its ends do not go on in both directions.
    assert_eq!(plain(&[stroke], Some(Dropouts { stubs: false, ..LEFT })), column(1, 1..4));
    // A level stroke takes the lower pixel, or the nearer one.
    let level: &[(f32, f32)] = &[(0.0, 1.9), (0.0, 2.3), (4.0, 2.3), (4.0, 1.9)];
    let row = |y: i32| (0..4).map(|x| (x, y)).collect::<Vec<_>>();
    assert_eq!(plain(&[level], Some(LEFT)), row(1));
    assert_eq!(plain(&[level], Some(Dropouts { middle: true, ..LEFT })), row(2));
    // A stroke next to a pixel that is there already adds nothing.
    let wide: &[(f32, f32)] = &[(0.0, 0.0), (0.0, 5.0), (1.6, 5.0), (1.6, 0.0)];
    assert_eq!(plain(&[wide, stroke], Some(LEFT)), [column(0, 0..5), column(1, 0..5)].concat());
}

#[test]
fn the_operands_of_scanctrl_and_scantype_choose_the_rule() {
    let rule = |control, kind, ppem| Dropouts::new([control, kind], ppem);
    assert_eq!(rule(0, 1, 12), None);
    // Always, and only up to 16 pixels.
    for ppem in [9, 500] { assert_eq!(rule(0x1ff, 0, ppem), Some(LEFT)); }
    assert_eq!([16, 17].map(|ppem| rule(0x110, 0, ppem)), [Some(LEFT), None]);
    // Glyphs here are not turned or stretched: bits 9 and 10 do not turn the
    // rule on, and bits 12 and 13 turn it off. Bit 11 blocks large sizes.
    assert_eq!(rule(0x0a10, 0, 9), None);
    assert_eq!(rule(0x04ff, 0, 9), None);
    for control in [0x11ff, 0x21ff] { assert_eq!(rule(control, 0, 9), None); }
    assert_eq!([9, 17].map(|ppem| rule(0x0910, 0, ppem)), [Some(LEFT), None]);
    let kinds: Vec<_> = (0..9).map(|kind| rule(0x1ff, kind, 9).map(|rule| (rule.middle, rule.stubs))).collect();
    assert_eq!(kinds, [Some((false, true)), Some((false, false)), None, None, Some((true, true)), Some((true, false)), None, None, None]);
}
