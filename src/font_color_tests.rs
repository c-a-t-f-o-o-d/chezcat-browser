//! Fonts with colors that are written here, byte by byte. A unit is a tenth of
//! a pixel at the size of 100 pixels.
use super::super::fitting::tests::{data, glyph};
use super::super::variations::tests::{fvar, long, store, words, WEIGHT};
use super::*;

const RED: u32 = 0xffff0000;
const GREEN: u32 = 0xff00ff00;
const BLUE: u32 = 0xff0000ff;
const TEXT: u32 = 0x112233;

/// Red, green, blue and a half transparent white.
fn cpal() -> Vec<u8> { palettes(&[[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255], [255, 255, 255, 128]], 4, &[0]) }

fn palettes(colors: &[[u8; 4]], entries: i32, firsts: &[i32]) -> Vec<u8> {
    [words(&[0, entries, firsts.len() as i32, colors.len() as i32]), long(12 + 2 * firsts.len() as u32), words(firsts), colors.concat()].concat()
}

fn square(left: i32, bottom: i32, size: i32) -> Vec<u8> {
    glyph(&[&[(left, bottom), (left, bottom + size), (left + size, bottom + size), (left + size, bottom)]], &[])
}

/// Glyph 2 has 400 units from (100, 0), glyph 3 has 200 from (300, 200), and
/// glyph 4 has 100 at the origin.
fn squares() -> Vec<Vec<u8>> { vec![square(100, 0, 400), square(300, 200, 200), square(0, 0, 100)] }

fn font_of(colr: Vec<u8>, more: &[(&[u8; 4], Vec<u8>)]) -> Font {
    let mut all = vec![(b"CPAL", cpal()), (b"COLR", colr)];
    all.extend(more.iter().cloned());
    Font::parse(&data(&squares(), &all)).unwrap()
}

/// Version 0 for glyphs with a range of layers.
fn layered(glyphs: &[[i32; 3]], layers: &[[i32; 2]]) -> Vec<u8> {
    [words(&[0, glyphs.len() as i32]), long(14), long(14 + 6 * glyphs.len() as u32), words(&[layers.len() as i32]), words(glyphs.as_flattened()), words(layers.as_flattened())].concat()
}

/// Version 1. The other parts are the clips, the index map and the store.
fn graphs(glyphs: &[(i32, Vec<u8>)], layers: &[Vec<u8>], [clips, map, store]: [Vec<u8>; 3]) -> Vec<u8> {
    let mut list = long(glyphs.len() as u32);
    let mut at = 4 + 6 * glyphs.len();
    for (glyph, paint) in glyphs { list.extend(words(&[*glyph])); list.extend(long(at as u32)); at += paint.len(); }
    glyphs.iter().for_each(|glyph| list.extend(&glyph.1));
    let mut slices = long(layers.len() as u32);
    let mut at = 4 + 4 * layers.len();
    for paint in layers { slices.extend(long(at as u32)); at += paint.len(); }
    slices.extend(layers.concat());
    let (mut out, mut at) = ([words(&[1, 0]), long(0), long(0), words(&[0])].concat(), 34);
    for part in [&list, &slices, &clips, &map, &store] {
        out.extend(long(if part.is_empty() { 0 } else { at }));
        at += part.len() as u32;
    }
    [out, list, slices, clips, map, store].concat()
}

fn graph_of(paint: Vec<u8>) -> Font { font_of(graphs(&[(5, paint)], &[], Default::default()), &[]) }

fn part(value: f64) -> i32 { (value * 16384.0).round() as i32 }
fn solid(entry: i32, alpha: f64) -> Vec<u8> { [vec![2], words(&[entry, part(alpha)])].concat() }
/// A table whose child follows it.
fn over(format: u8, rest: &[i32], child: Vec<u8>) -> Vec<u8> { [vec![format, 0, 0, 4 + 2 * rest.len() as u8], words(rest), child].concat() }
fn shape(glyph: i32, child: Vec<u8>) -> Vec<u8> { over(10, &[glyph], child) }
fn layers(count: u8, first: u32) -> Vec<u8> { [vec![1, count], long(first)].concat() }
fn composite(mode: u8, source: Vec<u8>, backdrop: Vec<u8>) -> Vec<u8> {
    [vec![32, 0, 0, 8, mode, 0, 0, 8 + source.len() as u8], source, backdrop].concat()
}

/// The color of a pixel, with its row counted up from the baseline.
fn at(image: &ColorBitmap, x: i32, up: i32) -> u32 {
    let (column, row) = (x - image.left, -1 - up - image.top);
    if column < 0 || row < 0 || column >= image.width as i32 || row >= image.height as i32 { return 0; }
    image.pixels[row as usize * image.width + column as usize]
}

fn draw(font: &Font, glyph: u16) -> Option<ColorBitmap> { font.color_glyph(glyph, 100.0, TEXT) }

/// Left, bottom, right and top edge of what is not transparent.
fn edges(image: &ColorBitmap) -> Option<[i32; 4]> {
    let mut all: Option<[i32; 4]> = None;
    for (index, _) in image.pixels.iter().enumerate().filter(|pixel| pixel.1 >> 24 >= 128) {
        let (x, up) = (image.left + (index % image.width) as i32, -1 - image.top - (index / image.width) as i32);
        all = Some(all.map_or([x, up, x + 1, up + 1], |[a, b, c, d]| [a.min(x), b.min(up), c.max(x + 1), d.max(up + 1)]));
    }
    all
}

#[test]
fn layers_lie_on_each_other_in_their_order() {
    let font = font_of(layered(&[[2, 0, 2], [5, 1, 3], [6, 0, 0]], &[[2, 0], [3, 1], [4, 0xffff], [3, 3]]), &[]);
    let image = draw(&font, 2).unwrap();
    assert_eq!((image.left, image.top, image.width, image.height, image.foreground), (10, -40, 40, 40, false));
    assert_eq!([(10, 0), (29, 39), (30, 20), (49, 39), (50, 0)].map(|(x, up)| at(&image, x, up)), [RED, RED, GREEN, GREEN, 0]);
    // The special entry is the color of the text. White over green is mixed in
    // linear light, and nothing is below the first layer.
    let image = draw(&font, 5).unwrap();
    assert!(image.foreground);
    assert_eq!([(0, 0), (9, 9), (10, 10), (30, 20)].map(|(x, up)| at(&image, x, up)), [0xff00_0000 | TEXT, 0xff00_0000 | TEXT, 0, 0xffbcffbc]);
    // Without layers there is nothing to see, and that is no reason to draw
    // the outline. Glyphs that the table does not name have no such picture.
    assert_eq!(draw(&font, 6).unwrap().pixels.len(), 0);
    assert!(draw(&font, 3).is_none() && draw(&font, 9999).is_none());
    assert!([0.0, 600.0, f32::NAN].iter().all(|size| font.color_glyph(2, *size, 0).is_none()));
    // A layer with an unknown color or glyph is left out. Layers past the end
    // of the list leave the outline.
    let font = font_of(layered(&[[2, 0, 3], [5, 2, 2]], &[[2, 7], [77, 0], [3, 1]]), &[]);
    let image = draw(&font, 2).unwrap();
    assert_eq!((at(&image, 10, 0), at(&image, 30, 20)), (0, GREEN));
    assert!(draw(&font, 5).is_none() && font.rasterize(5, 100.0).is_ok());
}

#[test]
fn colors_come_from_the_first_palette() {
    let colr = layered(&[[2, 0, 1]], &[[2, 1]]);
    let build = |cpal: Vec<u8>| Font::parse(&data(&squares(), &[(b"COLR", colr.clone()), (b"CPAL", cpal)])).unwrap();
    let colors = [[1, 2, 3, 255], [4, 5, 6, 255], [7, 8, 9, 64]];
    // Palettes may share their colors.
    let shown = |firsts: &[i32]| draw(&build(palettes(&colors, 2, firsts)), 2).map(|image| at(&image, 10, 0));
    assert_eq!((shown(&[0, 1]), shown(&[1, 0])), (Some(0xff060504), Some(0x40090807)));
    // One that ends after the last color, none at all, and a table that ends
    // early leave a font without colors, but with outlines.
    let mut short = palettes(&colors, 2, &[1]);
    short.truncate(short.len() - 1);
    for wrong in [palettes(&colors, 2, &[2]), palettes(&colors, 2, &[]), palettes(&colors, 0, &[0]), short, Vec::new()] {
        let font = build(wrong);
        assert!(!font.has_colors() && draw(&font, 2).is_none() && font.rasterize(2, 100.0).is_ok());
    }
    let alone = Font::parse(&data(&squares(), &[(b"COLR", colr.clone())])).unwrap();
    assert!(!alone.has_colors());
    let mut unknown = colr.clone();
    unknown[1] = 2;
    assert!(!font_of(unknown, &[]).has_colors() && !font_of(colr[..13].to_vec(), &[]).has_colors());
}

#[test]
fn graphs_have_shapes_layers_and_other_glyphs() {
    let parts = [shape(2, solid(0, 1.0)), shape(3, solid(1, 0.5)), shape(2, shape(3, solid(2, 1.0)))];
    let colr = graphs(&[(2, layers(2, 0)), (5, vec![11, 0, 2]), (6, layers(1, 2)), (7, layers(2, 2))], &parts, Default::default());
    let font = font_of(colr.clone(), &[]);
    let image = draw(&font, 2).unwrap();
    assert_eq!((at(&image, 10, 0), at(&image, 30, 20)), (RED, 0xffbcbc00));
    // Another glyph can be a part. Two shapes leave what both have.
    assert_eq!(draw(&font, 5).unwrap().pixels, image.pixels);
    let image = draw(&font, 6).unwrap();
    assert_eq!((edges(&image), at(&image, 30, 20)), (Some([30, 20, 50, 40]), BLUE));
    // A slice past the end of the list has no layer at all.
    assert_eq!(draw(&font, 7).unwrap().pixels.len(), 0);
    // The graph counts before the layers of version 0 for the same glyph, and
    // those count for all others.
    let old = layered(&[[2, 0, 1], [3, 0, 1]], &[[4, 2]]);
    let mut both = colr;
    let start = both.len() as u32;
    both.extend(&old[14..]);
    both[2..14].copy_from_slice(&[words(&[2]), long(start), long(start + 12), words(&[1])].concat());
    let font = font_of(both, &[]);
    assert_eq!((at(&draw(&font, 2).unwrap(), 10, 0), edges(&draw(&font, 3).unwrap())), (RED, Some([0, 0, 10, 10])));
}

#[test]
fn damaged_parts_leave_the_others() {
    let good = shape(4, solid(0, 1.0));
    // An unknown paint, one without a child, an unknown color, a glyph without
    // an outline, one that is not a color glyph, and offsets out of the table.
    for wrong in [vec![33, 0, 0, 0], vec![0], vec![10, 0, 0, 0, 0, 2], shape(2, solid(9, 1.0)), shape(99, solid(0, 1.0)), vec![11, 0, 3], vec![10, 0xff, 0xff, 0xff, 0, 2]] {
        let colr = graphs(&[(5, layers(2, 0))], &[wrong.clone(), good.clone()], Default::default());
        assert_eq!(draw(&font_of(colr, &[]), 5).and_then(|image| edges(&image)), Some([0, 0, 10, 10]), "{wrong:?}");
    }
    // Paints that contain themselves, at once or through another one.
    let colr = graphs(&[(5, layers(3, 0)), (6, vec![11, 0, 5])], &[vec![11, 0, 5], good.clone(), vec![11, 0, 6]], Default::default());
    let font = font_of(colr, &[]);
    assert_eq!([5, 6].map(|glyph| edges(&draw(&font, glyph).unwrap())), [Some([0, 0, 10, 10]); 2]);
    // The root itself can be the damaged part. Then the glyph is empty.
    assert_eq!(draw(&graph_of(vec![40]), 5).unwrap().pixels.len(), 0);
    // Any byte of a table can be wrong.
    let colr = graphs(&[(5, layers(2, 0))], &[composite(3, good, shape(3, solid(3, 1.0))), over(24, &[part(0.1)], shape(2, solid(1, 1.0)))], [clip(5, 1, [0, 0, 600, 600]), Vec::new(), Vec::new()]);
    for index in 0..colr.len() {
        for value in [0, 1, 0x7f, 0xff] {
            let mut wrong = colr.clone();
            wrong[index] = value;
            let _ = draw(&font_of(wrong, &[]), 5);
        }
        let _ = draw(&font_of(colr[..index].to_vec(), &[]), 5);
    }
    // A composite that ends before its mode.
    let short = graphs(&[(5, vec![32, 0, 0, 1])], &[], Default::default());
    assert_eq!(draw(&font_of(short[..short.len() - 4].to_vec(), &[]), 5).unwrap().pixels.len(), 0);
}

fn clip(glyph: i32, format: u8, edges: [i32; 4]) -> Vec<u8> {
    [vec![1], long(1), words(&[glyph, glyph]), vec![0, 0, 12, format], words(&edges)].concat()
}

#[test]
fn graphs_without_an_end_need_a_clip() {
    let everywhere = solid(0, 1.0);
    assert!(draw(&graph_of(everywhere.clone()), 5).is_none());
    // A clip that is for another glyph does not count.
    let build = |paint: Vec<u8>, clip| font_of(graphs(&[(5, paint)], &[], [clip, Vec::new(), Vec::new()]), &[]);
    assert!(draw(&build(everywhere.clone(), clip(6, 1, [0, 0, 100, 100])), 5).is_none());
    let image = draw(&build(everywhere, clip(5, 1, [100, -50, 305, 200])), 5).unwrap();
    assert_eq!((image.left, image.top, image.width, image.height), (10, -20, 21, 25));
    assert_eq!((at(&image, 10, -5), at(&image, 29, 19), at(&image, 30, 0) >> 24), (RED, RED, 128));
    // It also cuts what has an end.
    assert_eq!(edges(&draw(&build(shape(2, solid(1, 1.0)), clip(5, 1, [0, 100, 300, 900])), 5).unwrap()), Some([10, 10, 30, 40]));
    // Some ways to put two pictures together have an end by one side alone.
    let ends = |mode| draw(&graph_of(composite(mode, solid(0, 1.0), shape(2, solid(1, 1.0)))), 5).map(|image| edges(&image));
    let all = Some([10, 0, 50, 40]);
    assert_eq!([0, 1, 2, 3, 5, 6, 7, 8, 9, 23].map(ends), [Some(None), None, Some(all), None, Some(all), Some(all), None, Some(None), None, None]);
}

#[test]
fn graphs_have_a_limit() {
    // Each layer has the next one twice, which makes more paints than anyone
    // can draw.
    let many: Vec<_> = (0..40).map(|index| layers(2, index / 2 * 2 + 2)).chain([shape(4, solid(0, 1.0)), shape(4, solid(0, 1.0))]).collect();
    let font = font_of(graphs(&[(5, layers(2, 0))], &many, Default::default()), &[]);
    assert!(draw(&font, 5).is_none() && font.rasterize(5, 100.0).is_ok());
    // A chain as long as it may be fits on a small stack, and a longer one
    // leaves the outline.
    let chain = |count: usize| {
        let mut paint = shape(4, solid(0, 1.0));
        for _ in 0..count { paint = composite(3, over(14, &[0, 0], vec![0]), over(14, &[1, 0], paint)); }
        graph_of(paint)
    };
    let small = |count| std::thread::Builder::new().stack_size(1 << 20).spawn(move || draw(&chain(count), 5).is_some()).unwrap().join().unwrap();
    assert_eq!([10, 63, 64].map(small), [true, true, false]);
    // Layers in layers, each one small. A page can have many such glyphs, so
    // that small ones have less work than large ones.
    let leaf = shape(2, solid(3, 0.5));
    let lists: Vec<_> = (0..200).map(|_| layers(200, 200)).chain((0..200).map(|_| leaf.clone())).collect();
    let font = font_of(graphs(&[(5, layers(200, 0)), (6, layers(200, 200))], &lists, Default::default()), &[]);
    assert_eq!([5, 6].map(|glyph| font.color_glyph(glyph, 24.0, 0).is_some()), [false, true]);
    // A glyph that would fill more than a picture may have.
    assert!(draw(&graph_of(over(16, &[part(1.9), part(1.9)], over(16, &[part(1.9); 2], over(16, &[part(1.9); 2], over(16, &[part(1.9); 2], shape(2, solid(0, 1.0))))))), 5).is_some());
    let mut paint = shape(2, solid(0, 1.0));
    for _ in 0..9 { paint = over(16, &[part(1.9); 2], paint); }
    assert!(draw(&graph_of(paint), 5).is_none());
}

#[test]
fn long_lines_and_large_shapes_count_as_work() {
    // The same long line of colors for each of many layers.
    let line = line(0, &vec![(0.5, 0, 1.0); 65535]);
    let gradient = [vec![4, 0, 0, 16], words(&[100, 0, 500, 0, 100, 100])].concat();
    let paint = shape(2, [gradient, line].concat());
    // Every slice has the same paint, so that the layers have the same offset.
    let build = |count: usize| {
        let mut colr = graphs(&[(5, layers(count as u8, 0))], std::slice::from_ref(&paint), Default::default());
        let list = u32_at(&colr, 18).unwrap() as usize;
        colr.truncate(list);
        colr.extend(long(count as u32));
        for _ in 0..count { colr.extend(long(4 + 4 * count as u32)); }
        colr.extend(&paint);
        font_of(colr, &[])
    };
    assert!(draw(&build(4), 5).is_some());
    assert!(draw(&build(255), 5).is_none());
}

#[test]
fn transforms_move_scale_turn_and_lean() {
    let small = || shape(4, solid(0, 1.0));
    let edges = |paint| edges(&draw(&graph_of(paint), 5).unwrap()).unwrap();
    let whole = |values: [f64; 6]| [vec![12, 0, 0, 31, 0, 0, 7], values.map(|value| ((value * 65536.0) as i32).to_be_bytes()).concat(), small()].concat();
    // x' = 300 - 2y and y' = 1.5x + 200.
    assert_eq!(edges(whole([0.0, 1.5, -2.0, 0.0, 300.0, 200.0])), [10, 20, 30, 35]);
    assert_eq!(edges(over(14, &[300, -200], small())), [30, -20, 40, -10]);
    assert_eq!(edges(over(16, &[part(1.5), part(0.5)], small())), [0, 0, 15, 5]);
    assert_eq!(edges(over(18, &[part(-1.0), part(0.5), 100, 100], small())), [10, 5, 20, 10]);
    assert_eq!(edges(over(20, &[part(1.5)], small())), [0, 0, 15, 15]);
    assert_eq!(edges(over(22, &[part(0.5), 0, 100], small())), [0, 5, 5, 10]);
    // Half a turn is 1, against the clock.
    assert_eq!(edges(over(24, &[part(0.5)], small())), [-10, 0, 0, 10]);
    assert_eq!(edges(over(26, &[part(0.5), 100, 0], small())), [0, -10, 10, 0]);
    // An angle against the clock leans the upper side to the left.
    let image = draw(&graph_of(over(28, &[part(0.25), 0], small())), 5).unwrap();
    assert_eq!([(1, 0), (8, 0), (-8, 9), (1, 9)].map(|(x, up)| at(&image, x, up) != 0), [true, true, true, false]);
    let image = draw(&graph_of(over(30, &[0, part(0.25), 100, 0], small())), 5).unwrap();
    assert_eq!([(9, 1), (0, -9), (0, 1)].map(|(x, up)| at(&image, x, up) != 0), [true, true, false]);
    // The outer one comes last.
    assert_eq!(edges(over(14, &[100, 0], over(24, &[part(0.5)], small()))), [0, 0, 10, 10]);
    assert_eq!(edges(over(24, &[part(0.5)], over(14, &[100, 0], small()))), [-10, 10, 0, 20]);
    // Without any size left there is nothing to see.
    assert_eq!(draw(&graph_of(over(16, &[0, part(1.0)], small())), 5).unwrap().pixels.iter().filter(|pixel| **pixel != 0).count(), 0);
}

/// Extend, and offset, entry and alpha of each stop.
fn line(extend: u8, stops: &[(f64, i32, f64)]) -> Vec<u8> {
    [vec![extend], words(&[stops.len() as i32]), stops.iter().flat_map(|stop| words(&[part(stop.0), stop.1, part(stop.2)])).collect()].concat()
}

#[test]
fn gradients_fill_shapes() {
    let ends = || line(0, &[(0.0, 0, 1.0), (1.0, 2, 1.0)]);
    let image = |paint| draw(&graph_of(shape(2, paint)), 5).unwrap();
    // From the left to the right side. Red and blue are mixed as light, so the
    // middle is lighter than half of each value.
    let linear = image(over(4, &[100, 0, 500, 0, 100, 100], ends()));
    assert_eq!([10, 30, 49].map(|x| at(&linear, x, 5)), [0xfffe001d, 0xffb900be, 0xff1d00fe]);
    assert_eq!(at(&linear, 30, 39), at(&linear, 30, 0));
    // The third point leans the lines of equal color.
    let leaning = image(over(4, &[100, 0, 500, 0, 200, 100], ends()));
    assert_eq!(at(&leaning, 15, 0), at(&leaning, 35, 20));
    // Around the point (300, 200), to a circle of 200 units.
    let radial = image(over(6, &[300, 200, 0, 300, 200, 200], ends()));
    assert_eq!((at(&radial, 30, 20) >> 16 & 255 > 250, at(&radial, 10, 0)), (true, BLUE));
    assert_eq!(at(&radial, 20, 20), at(&radial, 39, 19));
    // From the right side around against the clock.
    let sweep = image(over(8, &[300, 200, part(-1.0), part(1.0)], ends()));
    let [first, second, third] = [(45, 20), (15, 20), (45, 19)].map(|(x, up)| at(&sweep, x, up));
    assert!(first >> 16 & 255 > 250 && second >> 16 & 255 > 180 && second & 255 > 180 && third & 255 > 250, "{first:x} {second:x} {third:x}");
    // One stop is one color. None at all is transparent, and so is a line of
    // equal points.
    assert_eq!(at(&image(over(4, &[100, 0, 500, 0, 100, 100], line(0, &[(0.5, 1, 1.0)]))), 12, 3), GREEN);
    assert_eq!(at(&image(over(4, &[100, 0, 500, 0, 100, 100], line(0, &[]))), 12, 3), 0);
    assert_eq!(at(&image(over(4, &[100, 0, 100, 0, 100, 100], ends())), 12, 3), 0);
    // A gradient turns together with its shape.
    let turned = draw(&graph_of(over(24, &[part(0.5)], shape(2, over(4, &[100, 0, 500, 0, 100, 100], ends())))), 5).unwrap();
    assert_eq!([(-5, 10), (-5, 30), (-5, 49)].map(|(x, up)| at(&turned, x, up)), [0xfffe001d, 0xffb900be, 0xff1d00fe]);
}

#[test]
fn pictures_are_put_together_before_they_are_laid_down() {
    // The source is blue in the upper right corner of a red backdrop.
    let both = |mode| composite(mode, shape(3, solid(2, 1.0)), shape(2, solid(0, 1.0)));
    let colors = |mode| { let image = draw(&graph_of(both(mode)), 5).unwrap(); [(10, 0), (30, 20)].map(|(x, up)| at(&image, x, up)) };
    assert_eq!([0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 23, 99].map(colors), [[0, 0], [0, BLUE], [RED, RED], [RED, BLUE], [RED, RED], [0, BLUE], [0, RED], [0, 0], [RED, 0],
        [0, RED], [RED, 0], [RED, 0xffff00ff], [RED, 0xffff00ff], [RED, 0xff000000], [0, 0]]);
    // What lies below the two pictures takes no part. The shape around them
    // cuts the result, not each side.
    let colr = graphs(&[(5, layers(2, 0))], &[shape(2, solid(1, 1.0)), both(8)], Default::default());
    let image = draw(&font_of(colr, &[]), 5).unwrap();
    assert_eq!([(10, 0), (30, 20)].map(|(x, up)| at(&image, x, up)), [RED, GREEN]);
    let image = draw(&graph_of(shape(4, over(14, &[-100, 0], both(3)))), 5).unwrap();
    assert_eq!((edges(&image), at(&image, 0, 0)), (Some([0, 0, 10, 10]), RED));
}

#[test]
fn instances_change_paints() {
    // At the highest weight the items add 100, 16384 / 2 and -8192.
    let store = store(&[&[[0.0, 1.0, 1.0]]], &[&[100], &[8192], &[-8192]]);
    // Index 0 is the first item, 1 the second one, and all others the third.
    let maps = [vec![0, 0x01, 0, 3, 0, 1, 2], vec![1, 0x11, 0, 0, 0, 3, 0, 0, 0, 1, 0, 2]];
    let build = |paint: Vec<u8>, clips: Vec<u8>, map: Vec<u8>, store: Vec<u8>| {
        Font::parse(&data(&squares(), &[(b"fvar", fvar(&[WEIGHT])), (b"CPAL", cpal()), (b"COLR", graphs(&[(5, paint)], &[], [clips, map, store]))])).unwrap()
    };
    let at_weight = |font: &Font, weight: f64| draw(&font.instance(&[(*b"wght", weight)]).unwrap(), 5).unwrap();
    let varied = |format: u8, values: &[i32], first: u32, child: Vec<u8>| [vec![format, 0, 0, 8 + 2 * values.len() as u8], words(values), long(first), child].concat();
    let small = || shape(4, solid(0, 1.0));
    for map in maps.clone() {
        let font = build(varied(15, &[0, 0], 0, small()), Vec::new(), map.clone(), store.clone());
        assert_eq!([400.0, 900.0].map(|weight| edges(&at_weight(&font, weight))), [Some([0, 0, 10, 10]), Some([10, 819, 20, 829])]);
        assert_eq!(edges(&draw(&font, 5).unwrap()), Some([0, 0, 10, 10]));
        // The scale grows by one half. Indexes past the end use the last entry.
        let font = build(varied(21, &[part(1.0)], 1, small()), Vec::new(), map.clone(), store.clone());
        assert_eq!(edges(&at_weight(&font, 900.0)), Some([0, 0, 15, 15]));
        for (first, right) in [(2, 5), (77, 5), (u32::MAX - 1, 5), (u32::MAX, 10)] {
            let font = build(varied(21, &[part(1.0)], first, small()), Vec::new(), map.clone(), store.clone());
            assert_eq!(edges(&at_weight(&font, 900.0)), Some([0, 0, right, right]), "{first}");
        }
    }
    // Without a map the index names the item itself. An item that does not
    // exist and a missing store change nothing.
    for (first, store, right) in [(1, store.clone(), 15), (3, store.clone(), 10), (1 << 16, store.clone(), 10), (1, Vec::new(), 10)] {
        let font = build(varied(21, &[part(1.0)], first, small()), Vec::new(), Vec::new(), store);
        assert_eq!(edges(&at_weight(&font, 900.0)), Some([0, 0, right, right]), "{first}");
    }
    // The alpha of a color, which cannot be more than 1.
    let faded = |alpha: f64, first: u32| shape(4, [vec![3], words(&[0, part(alpha)]), long(first)].concat());
    let alpha = |paint| at(&at_weight(&build(paint, Vec::new(), Vec::new(), store.clone()), 900.0), 3, 3) >> 24;
    assert_eq!([faded(0.25, 1), faded(0.75, 1), faded(1.0, 2), faded(0.25, 2)].map(alpha), [191, 255, 128, 0]);
    // Stops can change their order. The second one moves by a half to the left.
    let stops = [vec![0], words(&[2, part(0.5), 0, part(1.0)]), long(u32::MAX), words(&[part(0.75), 2, part(1.0)]), long(2)].concat();
    let font = build(shape(2, varied(5, &[100, 0, 500, 0, 100, 100], u32::MAX, stops)), Vec::new(), Vec::new(), store.clone());
    let both = |image: &ColorBitmap| [11, 48].map(|x| at(image, x, 5));
    assert_eq!([400.0, 900.0].map(|weight| both(&at_weight(&font, weight))), [[RED, BLUE], [BLUE, RED]]);
    // Edges of a clip grow to whole units, here from 100 to 100 + 50.
    let clips = [clip(5, 2, [0, 0, 100, 100]), long(0)].concat();
    let font = build(solid(0, 1.0), clips, vec![0, 0x01, 0, 4, 2, 2, 0, 0], store.clone());
    let image = at_weight(&font, 650.0);
    assert_eq!((image.left, image.width as i32 + image.left, -image.top), (-410, 15, 15));
    // The radii have no sign in the file, but the change of an instance has.
    let circles = |radius: i32| shape(2, varied(7, &[300, 200, 0, 300, 200, radius], u32::MAX, [vec![0], words(&[2, 0, 0, part(1.0)]), long(u32::MAX), words(&[part(1.0), 2, part(1.0)]), long(u32::MAX)].concat()));
    assert_eq!(at(&draw(&build(circles(60000), Vec::new(), Vec::new(), store), 5).unwrap(), 30, 20), RED);
}

#[test]
fn layers_follow_varying_and_compact_outlines() {
    // CFF outlines are shapes like all others.
    let table = |tag: &[u8; 4], data: Vec<u8>| (*tag, data);
    let more = vec![table(b"CPAL", cpal()), table(b"COLR", layered(&[[2, 0, 1]], &[[2, 1]]))];
    let font = Font::parse(&super::super::cff::tests::letter_font_with(false, more)).unwrap();
    let (color, plain) = (font.color_glyph(2, 40.0, 0).unwrap(), font.coverage(2, [40.0; 2], [0.0; 2]).unwrap());
    let sum = |values: Vec<u32>| values.iter().sum::<u32>();
    assert_eq!(sum(color.pixels.iter().map(|pixel| pixel >> 24).collect()), sum(plain.coverage.iter().map(|cover| u32::from(*cover)).collect()));
    assert!(color.pixels.iter().all(|pixel| *pixel == 0 || pixel & 0xffffff == 0x00ff00));
}
