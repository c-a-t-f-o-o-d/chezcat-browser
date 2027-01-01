//! The blur and the spread beside slow ones that follow their definitions, and
//! shadows of rectangles whose pixels can be worked out.
use super::*;

const NEVER: &dyn Fn() -> bool = &|| false;

struct Dice(u32);
impl Dice { fn next(&mut self, most: u32) -> u32 { self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345); (self.0 >> 16) % most } }

fn field(width: usize, height: usize, values: Vec<u16>) -> Field { Field { left: 0, top: 0, cell: 1, width, height, values } }
fn cast(offset: [i32; 2], blur: f32, spread: f32) -> Cast { Cast { offset, deviation: blur / 2.0, spread, color: 0xffff_0000, linked: false, inset: false } }

/// A page with the shadow of some rectangles, and the color behind it.
fn shadow(cast: &Cast, rects: &[[i32; 4]], clip: Option<ClipRect>) -> Canvas {
    let mut canvas = Canvas::new(120, 100);
    canvas.set_clip(clip);
    let ink = rects.iter().map(|&[x, y, width, height]| ClipRect::new(x, y, width, height)).reduce(ClipRect::join).unwrap();
    let paint = |canvas: &mut Canvas, [left, top]: [i32; 2], color: u32| for &[x, y, width, height] in rects { canvas.fill_rect(x - left, y - top, width, height, color); };
    draw(&mut canvas, cast, cast.color, &Source { ink, origin: [0; 2], colored: false, draw: &paint, stop: NEVER }).unwrap();
    canvas
}
fn red(canvas: &Canvas, x: i32, y: i32) -> i32 { (canvas.pixels[(y * 120 + x) as usize] >> 16) as i32 }

#[test]
fn a_blur_comes_close_to_its_curve() {
    for deviation in [0.5f32, 1.0, 1.5, 2.0, 2.5, 3.0, 4.5, 7.0, 15.0] {
        // One side of the line is covered. The sum of the weights up to a
        // place is the curve.
        let mut line: Vec<u16> = (0..400).map(|at| if at < 200 { 0 } else { FULL as u16 }).collect();
        let first = line.clone();
        Soft::new(deviation).blur(&mut line, 0, &mut Vec::new());
        let weight = |far: f64| (-far * far / (2.0 * f64::from(deviation).powi(2))).exp();
        let all: f64 = (-150..=150).map(|far| weight(f64::from(far))).sum();
        for at in 60..340usize {
            let exact: f64 = (-150i32..=150).map(|far| weight(f64::from(far)) * f64::from(*first.get((at as i32 + far) as usize).unwrap_or(&0))).sum::<f64>() / all / f64::from(FULL);
            let own = f64::from(line[at]) / f64::from(FULL);
            // The standard allows 5 percent.
            if at < 250 { assert!((own - exact).abs() < 0.03, "{deviation} {at}: {own} {exact}"); }
        }
        assert!(line.windows(2).take(300).all(|pair| pair[0] <= pair[1]), "{deviation}");
    }
}

#[test]
fn a_blur_keeps_what_is_even_and_loses_nothing() {
    for deviation in [0.3f32, 1.9, 2.0, 2.7, 6.0] {
        let mut full = field(9, 7, vec![FULL as u16; 63]);
        full.blur(deviation, FULL as u16);
        assert!(full.values.iter().all(|&value| value == FULL as u16), "{deviation}");
        let mut values = vec![0; 61 * 61];
        values[30 * 61 + 30] = FULL as u16;
        let mut point = field(61, 61, values);
        point.blur(deviation, 0);
        let sum: u32 = point.values.iter().map(|&value| u32::from(value)).sum();
        assert!(sum.abs_diff(FULL) < FULL / 10, "{deviation} {sum}");
        // It is the same to all sides.
        for (at, &value) in point.values.iter().enumerate() {
            let (row, column) = (at / 61, at % 61);
            for other in [row * 61 + 60 - column, (60 - row) * 61 + column, column * 61 + row] { assert!(point.values[other].abs_diff(value) <= 2, "{deviation}"); }
        }
    }
}

#[test]
fn a_spread_widens_by_the_distance_to_the_next_part() {
    let mut dice = Dice(3);
    for _ in 0..200 {
        let (width, height) = (1 + dice.next(20) as usize, 1 + dice.next(20) as usize);
        let values: Vec<u16> = (0..width * height).map(|_| if dice.next(12) == 0 { FULL as u16 } else { 0 }).collect();
        let by = dice.next(70) as f32 / 10.0;
        let mut own = field(width, height, values.clone());
        own.widen(by);
        for (at, &value) in own.values.iter().enumerate() {
            let near = values.iter().enumerate().filter(|(_, value)| **value != 0).map(|(other, _)| {
                ((at % width).abs_diff(other % width) as f32).hypot((at / width).abs_diff(other / width) as f32)
            }).fold(f32::INFINITY, f32::min);
            let exact = if by == 0.0 { if near == 0.0 { 1.0 } else { 0.0 } } else { (by + 1.0 - near).clamp(0.0, 1.0) };
            assert!((f32::from(value) / FULL as f32 - exact).abs() < 0.001, "{width} {height} {by}: {at} {value} {exact}");
        }
    }
}

#[test]
fn a_sharp_shadow_is_the_picture_in_another_place() {
    let canvas = shadow(&cast([7, -3], 0.0, 0.0), &[[20, 30, 10, 5], [40, 30, 4, 4]], None);
    for y in 0..100 { for x in 0..120 {
        let inside = (27..37).contains(&x) && (27..32).contains(&y) || (47..51).contains(&x) && (27..31).contains(&y);
        assert_eq!(red(&canvas, x, y), if inside { 255 } else { 0 }, "{x} {y}");
    } }
    // Two pixels more at each side, without the corners.
    let canvas = shadow(&cast([0, 0], 0.0, 2.0), &[[20, 30, 10, 5]], None);
    assert_eq!([red(&canvas, 18, 32), red(&canvas, 31, 32), red(&canvas, 25, 28), red(&canvas, 25, 36)], [255; 4]);
    assert_eq!([red(&canvas, 17, 32), red(&canvas, 32, 32), red(&canvas, 25, 27), red(&canvas, 25, 37)], [0; 4]);
    assert!(red(&canvas, 18, 28) < 60 && red(&canvas, 19, 28) > 100);
}

#[test]
fn a_soft_shadow_is_half_as_strong_at_the_edge() {
    for blur in [2.0, 6.0, 15.0, 20.0, 34.0] {
        let canvas = shadow(&cast([0, 0], blur, 0.0), &[[60, -200, 400, 600]], None);
        let (outer, inner) = (red(&canvas, 59, 50), red(&canvas, 60, 50));
        assert!(outer < 130 && inner > 125 && (outer + inner - 255).abs() < 12, "{blur}: {outer} {inner}");
        assert!(red(&canvas, 60 - blur as i32 - 2, 50) < 12 && red(&canvas, 60 + blur as i32 + 2, 50) > 243, "{blur}");
    }
}

#[test]
fn a_shadow_inside_leaves_what_is_around_alone() {
    let own = Cast { inset: true, ..cast([3, 2], 0.0, 0.0) };
    let canvas = shadow(&own, &[[20, 30, 20, 10]], None);
    for y in 0..100 { for x in 0..120 {
        let inside = (20..40).contains(&x) && (30..40).contains(&y);
        let free = x >= 23 && y >= 32;
        assert_eq!(red(&canvas, x, y), if inside && !free { 255 } else { 0 }, "{x} {y}");
    } }
    let wide = shadow(&Cast { inset: true, ..cast([0, 0], 0.0, 2.0) }, &[[20, 30, 20, 10]], None);
    assert_eq!([red(&wide, 21, 35), red(&wide, 22, 35), red(&wide, 37, 35), red(&wide, 38, 35), red(&wide, 30, 31), red(&wide, 30, 32), red(&wide, 19, 35)], [255, 0, 0, 255, 255, 0, 0]);
}

#[test]
fn a_part_of_the_page_looks_like_the_same_part_of_all() {
    let mut dice = Dice(9);
    let mut seen = 0;
    for round in 0..400 {
        let mut number = |most: u32| dice.next(most) as i32;
        let own = Cast { offset: [number(60) - 30, number(60) - 30], deviation: [0.0, 1.0, 2.5, 9.0, 20.0, 41.0][number(6) as usize], spread: [0.0, 0.0, 1.5, 6.0][number(4) as usize], color: [0xffff_0000, 0x80ff_0000][number(2) as usize], linked: false, inset: number(4) == 0 };
        let rects: Vec<[i32; 4]> = (0..3).map(|_| [number(110) - 20, number(90) - 20, 1 + number(40), 1 + number(30)]).collect();
        let part = ClipRect::new(number(110), number(90), 1 + number(50), 1 + number(50));
        let (all, some) = (shadow(&own, &rects, None), shadow(&own, &rects, Some(part)));
        for y in 0..100 { for x in 0..120 {
            let wanted = if part.contains(x, y) { red(&all, x, y) } else { 0 };
            assert!((red(&some, x, y) - wanted).abs() <= 1, "{round} {own:?} {rects:?} {part:?}: {x} {y}");
            seen += usize::from(wanted != 0);
        } }
        // Nothing stands outside of the reach.
        let ink = rects.iter().map(|&[x, y, width, height]| ClipRect::new(x, y, width, height)).reduce(ClipRect::join).unwrap();
        let [left, top, right, bottom] = if own.inset { [0; 4] } else { reach(std::slice::from_ref(&own)) };
        for y in 0..100 { for x in 0..120 {
            if x < ink.left - left || x >= ink.right + right || y < ink.top - top || y >= ink.bottom + bottom { assert_eq!(red(&all, x, y), 0, "{round} {own:?}: {x} {y}"); }
        } }
    }
    assert!(seen > 50_000, "{seen}");
}

#[test]
fn colors_of_letters_do_not_change_their_shadow() {
    let paint = |canvas: &mut Canvas, [left, top]: [i32; 2], color: u32| {
        canvas.fill_rect(10 - left, 10 - top, 5, 5, color);
        // These two have colors of their own, and the second lets half through.
        canvas.fill_rect(20 - left, 10 - top, 5, 5, 0);
        canvas.fill_rect_alpha(30 - left, 10 - top, 5, 5, 0x12_80ff, 128);
    };
    let mut canvas = Canvas::new(120, 100);
    let own = cast([0, 20], 0.0, 0.0);
    draw(&mut canvas, &own, own.color, &Source { ink: ClipRect::new(10, 10, 25, 5), origin: [0; 2], colored: true, draw: &paint, stop: NEVER }).unwrap();
    assert_eq!([red(&canvas, 12, 32), red(&canvas, 22, 32), red(&canvas, 17, 32)], [255, 255, 0]);
    assert!((red(&canvas, 32, 32) - 128).abs() <= 1);
}

#[test]
fn extreme_shadows_end() {
    for own in [cast([0, 0], 10_000.0, 10_000.0), cast([10_000, -10_000], 10_000.0, 0.0), cast([-10_000, 0], 0.0, 10_000.0), Cast { inset: true, ..cast([10_000, 10_000], 10_000.0, 10_000.0) }, cast([0, 0], 0.01, 0.01)] {
        for rect in [[10, 10, 30, 20], [-2_000, -2_000, 4_000, 4_000], [i32::MAX - 5, i32::MIN + 5, 3, 3]] { shadow(&own, &[rect], None); }
    }
    let mut canvas = Canvas::new(10, 10);
    let source = Source { ink: ClipRect::new(0, 0, 10, 10), origin: [0; 2], colored: false, draw: &|_, _, _| {}, stop: &|| true };
    assert!(draw(&mut canvas, &cast([1, 1], 3.0, 0.0), 0xffff_0000, &source).is_none());
}
