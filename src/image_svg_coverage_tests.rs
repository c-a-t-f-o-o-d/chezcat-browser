//! Coverage, clipping and layers of large and detailed SVG images.
//! A direct computation for each pixel gives the expected coverage.
use super::*;

fn decode(size: (usize, usize), body: &str) -> ImageResult<Bitmap> {
    super::decode(format!("<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='{}'>{body}</svg>", size.0, size.1).as_bytes(), &|| Ok(()))
}
fn image(size: (usize, usize), body: &str) -> Bitmap {
    decode(size, body).unwrap_or_else(|error| panic!("{error}: {}", &body[..body.len().min(300)]))
}
/// A small repeatable sequence of numbers below a limit.
struct Sequence(u64);
impl Sequence {
    fn next(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % limit
    }
}

/// The part of a pixel inside a polygon: four lines with exact spans.
fn covered(points: &[(f64, f64)], even_odd: bool, x: usize, y: usize) -> f64 {
    let mut total = 0.;
    for sample in 0..4 {
        let line = y as f64 + (f64::from(sample) + 0.5) / 4.;
        let mut crosses = Vec::new();
        for (at, &a) in points.iter().enumerate() {
            let b = points[(at + 1) % points.len()];
            if (a.1 <= line) != (b.1 <= line) {
                crosses.push((a.0 + (line - a.1) * (b.0 - a.0) / (b.1 - a.1), if b.1 > a.1 { 1 } else { -1 }));
            }
        }
        crosses.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0;
        for pair in crosses.windows(2) {
            winding += pair[0].1;
            let inside = if even_odd { crosses.iter().filter(|cross| cross.0 <= pair[0].0).count() % 2 == 1 } else { winding != 0 };
            if inside {
                total += (pair[1].0.min(x as f64 + 1.) - pair[0].0.max(x as f64)).max(0.) / 4.;
            }
        }
    }
    total
}

#[test]
fn svg_coverage_matches_a_direct_computation() {
    let mut sequence = Sequence(7);
    for round in 0..60 {
        let count = 3 + sequence.next(12) as usize;
        // Points reach outside of the canvas on every side.
        let points: Vec<(f64, f64)> = (0..count).map(|_| (sequence.next(600) as f64 / 10. - 10., sequence.next(500) as f64 / 10. - 10.)).collect();
        let list: String = points.iter().map(|(x, y)| format!("{x},{y} ")).collect();
        let even_odd = round % 2 == 1;
        let rule = if even_odd { "evenodd" } else { "nonzero" };
        let filled = image((40, 30), &format!("<polygon points='{list}' fill-rule='{rule}'/>"));
        let clipped = image((40, 30), &format!("<clipPath id='c'><polygon points='{list}' clip-rule='{rule}'/></clipPath><rect width='40' height='30' clip-path='url(#c)'/>"));
        for y in 0..30 {
            for x in 0..40 {
                let expected = 255. * covered(&points, even_odd, x, y).min(1.);
                for (name, image) in [("fill", &filled), ("clip", &clipped)] {
                    let found = f64::from(image.pixels[y * 40 + x] >> 24);
                    assert!((found - expected).abs() < 0.5001, "{name} {round} ({x}, {y}): {found} is not {expected}");
                }
            }
        }
    }
}

#[test]
fn svg_coverage_draws_long_paths_and_many_shapes() {
    // Rings with four thousand points across a page-wide canvas.
    let ring = |center: (f64, f64), radius: f64| -> String {
        (0..4000)
            .map(|at| {
                let turn = f64::from(at) / 4000. * std::f64::consts::TAU;
                let radius = radius + if at % 2 == 0 { 2. } else { 0. };
                format!("{}{:.1} {:.1}", if at == 0 { "M" } else { "L" }, center.0 + radius * turn.cos(), center.1 + radius * turn.sin())
            })
            .collect()
    };
    let rings: String = (0..30).map(|at| format!("<path fill='#{:02x}4060' d='{}Z'/>", at * 8, ring((600., 400.), 390. - f64::from(at) * 10.))).collect();
    let img = image((1200, 800), &rings);
    assert_eq!(img.pixels[400 * 1200 + 600], 0xffe8_4060);
    assert_eq!(img.pixels[400 * 1200 + 100], 0);
    // More elements than a small icon needs.
    let cells: String = (0..12_000).map(|at| format!("<rect x='{}' y='{}' width='9' height='9' fill='#{:06x}'/>", at % 120 * 10, at / 120 * 8, at + 1)).collect();
    let img = image((1200, 800), &cells);
    assert_eq!(img.pixels[4 * 1200 + 4], 0xff00_0001);
    assert_eq!(img.pixels[797 * 1200 + 1194], 0xff00_0000 | 12_000);
}

#[test]
fn svg_coverage_layers_cost_the_area_they_paint() {
    let size = (1200, 800);
    let at = |img: &Bitmap, x: usize, y: usize| img.pixels[y * 1200 + x];
    // Large opaque shapes.
    let img = image(size, &"<rect width='1200' height='800' fill='#123456'/>".repeat(40));
    assert_eq!(at(&img, 1199, 799), 0xff12_3456);
    // Small transparent groups, clips and masks on a large canvas.
    let mut body = String::from("<clipPath id='c'><circle cx='5' cy='5' r='5'/></clipPath><mask id='m'><rect width='5' height='10' fill='white'/></mask>");
    for index in 0..900 {
        let place = format!("transform='translate({} {})'", index % 60 * 20, index / 60 * 20);
        body += &format!("<g {place} opacity='.5'><g {}><rect width='10' height='10' fill='red'/></g></g>", ["clip-path='url(#c)'", "mask='url(#m)'", "style='isolation:isolate'"][index % 3]);
    }
    let img = image(size, &body);
    for x in [0, 20, 40] {
        // The center shows in all three. The corner is only in the last two.
        assert_eq!(at(&img, x + 4, 285), 0x80ff_0000, "{x}");
    }
    assert_eq!([at(&img, 0, 280), at(&img, 20, 280), at(&img, 40, 280)], [0, 0x80ff_0000, 0x80ff_0000]);
    assert_eq!([at(&img, 27, 285), at(&img, 47, 285)], [0, 0x80ff_0000]);
    // Symbols with their own viewports.
    let mut body = String::from("<symbol id='s' viewBox='0 0 10 10'><path d='M0 0h20v20H0z' fill='lime'/></symbol>");
    for index in 0..1500 {
        body += &format!("<use href='#s' x='{}' y='{}' width='12' height='12'/>", index % 60 * 20, index / 60 * 20);
    }
    let img = image(size, &body);
    assert_eq!([at(&img, 1180, 480), at(&img, 1191, 491), at(&img, 1192, 491), at(&img, 1191, 492)], [0xff00_ff00, 0xff00_ff00, 0, 0]);
}

#[test]
fn svg_coverage_nests_clipped_groups_on_a_large_canvas() {
    // Each level clips the next one, as exported artboards do.
    let mut body = String::from("<rect x='100' y='100' width='300' height='300' fill='blue'/>");
    let mut clips = String::new();
    for level in 0..14 {
        clips += &format!("<clipPath id='c{level}'><rect x='{0}' y='{0}' width='200' height='200'/></clipPath>", 90 + level * 5);
        body = format!("<g clip-path='url(#c{level})'>{body}</g>");
    }
    let img = image((1600, 900), &format!("{clips}{body}"));
    let at = |x: usize, y: usize| img.pixels[y * 1600 + x];
    assert_eq!([at(154, 200), at(155, 155), at(289, 289), at(290, 200)], [0, 0xff00_00ff, 0xff00_00ff, 0]);
}

#[test]
fn svg_coverage_effects_agree_on_shifted_canvases() {
    // The same picture through an identity clip, an aligned viewport and a
    // group must not change where its canvas starts.
    let art = "<g opacity='.7'><circle cx='31.3' cy='22.6' r='12.4' fill='#804020'/><path d='M20 30L60 12.5L44 41z' fill='#2050a0' style='mix-blend-mode:multiply'/></g>";
    let plain = image((80, 50), art);
    for wrapped in [
        format!("<clipPath id='c'><path d='M10 5H70V45H10z'/></clipPath><g clip-path='url(#c)'>{art}</g>"),
        format!("<svg x='10' y='5' width='60' height='40' viewBox='10 5 60 40'>{art}</svg>"),
        format!("<mask id='m' maskUnits='userSpaceOnUse' x='0' y='0' width='80' height='50'><rect width='80' height='50' fill='white'/></mask><g mask='url(#m)'>{art}</g>"),
    ] {
        let img = image((80, 50), &wrapped);
        for (index, (a, b)) in plain.pixels.iter().zip(&img.pixels).enumerate() {
            let close = [0, 8, 16, 24].iter().all(|shift| (a >> shift & 255).abs_diff(b >> shift & 255) <= 2) || a >> 24 < 4;
            assert!(close, "({}, {}): {a:08x} {b:08x} {}", index % 80, index / 80, &wrapped[..40]);
        }
    }
}

#[test]
fn svg_coverage_work_stays_bounded() {
    // Repeated references multiply the work and stop at the budget.
    let mut body = String::from("<g id='g0'><rect width='1200' height='800' fill-opacity='.5'/></g>");
    for level in 1..12 {
        body += &format!("<g id='g{level}'>{}</g>", format!("<use href='#g{}'/>", level - 1).repeat(8));
    }
    assert!(decode((1200, 800), &body).is_err_and(|error| error.contains("work limit")));
}
