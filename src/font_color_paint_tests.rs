use super::*;

const OPAQUE: [[f64; 4]; 3] = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];

/// Red, green and blue at these places. Each color tells its place.
fn line(places: [f64; 3], extend: Extend) -> Line { Line::new(places.into_iter().zip(OPAQUE).collect(), extend) }

fn near(a: Option<[f64; 4]>, b: Option<[f64; 4]>) -> bool {
    match (a, b) { (Some(a), Some(b)) => a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9), (a, b) => a.is_none() && b.is_none() }
}

#[test]
fn lines_of_colors_go_on_as_they_say() {
    // Red at 0.25, green at 0.5 and blue at 1.25.
    let [pad, repeat, reflect] = [Extend::Pad, Extend::Repeat, Extend::Reflect].map(|extend| line([0.25, 0.5, 1.25], extend));
    for inside in [0.25, 0.375, 0.5, 1.0, 1.25] {
        assert!(near(repeat.at(inside), pad.at(inside)) && near(reflect.at(inside), pad.at(inside)), "{inside}");
    }
    assert!(near(pad.at(0.875), Some([0.0, 0.5, 0.5, 1.0])) && near(pad.at(-9.0), Some(OPAQUE[0])) && near(pad.at(f64::INFINITY), Some(OPAQUE[2])));
    // The next pieces go from 1.25 to 2.25 and from -0.75 to 0.25. The end that is
    // nearer to the line belongs to the piece before.
    for (place, same, turned) in [(1.375, 0.375, 1.125), (2.125, 1.125, 0.375), (2.25, 1.25, 0.25), (2.5, 0.5, 0.5), (3.0, 1.0, 1.0), (0.125, 1.125, 0.375), (-0.5, 0.5, 1.0), (-0.75, 0.25, 1.25), (-0.875, 1.125, 1.125)] {
        assert!(near(repeat.at(place), pad.at(same)), "{place} {:?}", repeat.at(place));
        assert!(near(reflect.at(place), pad.at(turned)), "{place} {:?}", reflect.at(place));
    }
}

#[test]
fn stops_have_an_order() {
    // They come in any order. Of several at one place the first counts below
    // it, and the last one from it on.
    let stops = |list: &[(f64, usize)], extend| Line::new(list.iter().map(|stop| (stop.0, OPAQUE[stop.1])).collect(), extend);
    let mixed = stops(&[(1.0, 0), (0.0, 1), (1.0, 2), (1.0, 1), (2.0, 2)], Extend::Pad);
    assert!(near(mixed.at(0.5), Some([0.5, 0.5, 0.0, 1.0])) && near(mixed.at(1.0), Some(OPAQUE[1])) && near(mixed.at(1.5), Some([0.0, 0.5, 0.5, 1.0])));
    // All at one place are two colors, or nothing to repeat.
    let one = |extend| stops(&[(0.5, 0), (0.5, 1), (0.5, 2)], extend);
    assert!(near(one(Extend::Pad).at(0.49), Some(OPAQUE[0])) && near(one(Extend::Pad).at(0.5), Some(OPAQUE[2])));
    assert!(one(Extend::Repeat).at(0.5).is_none() && one(Extend::Reflect).at(7.0).is_none());
    assert!(stops(&[], Extend::Pad).at(0.0).is_none() && near(stops(&[(0.5, 1)], Extend::Repeat).at(9.0), Some(OPAQUE[1])));
    // A transparent stop does not bring its color along.
    let fading = Line::new(vec![(0.0, [1.0, 0.0, 0.0, 1.0]), (1.0, [0.0, 1.0, 0.0, 0.0])], Extend::Pad);
    assert!(near(fading.at(0.75), Some([0.25, 0.0, 0.0, 0.25])));
}

fn place(gradient: Gradient, point: [f64; 2]) -> Option<f64> { gradient.places().and_then(|places| places(point)).map(|place| (place * 1e6).round() / 1e6) }

#[test]
fn points_have_a_place_in_a_gradient() {
    let linear = |points| move |point| place(Gradient::Linear(points), point);
    assert_eq!([[10.0, 0.0], [30.0, 50.0], [0.0, 7.0]].map(linear([[10.0, 0.0], [20.0, 0.0], [10.0, 5.0]])), [Some(0.0), Some(2.0), Some(-1.0)]);
    // Neither the length nor the sense of the third point matters.
    for turn in [[13.0, 3.0], [7.0, -3.0]] { assert_eq!(place(Gradient::Linear([[10.0, 0.0], [20.0, 0.0], turn]), [15.0, 5.0]), Some(0.0)); }
    for none in [[[1.0, 1.0], [1.0, 1.0], [2.0, 5.0]], [[1.0, 1.0], [2.0, 5.0], [1.0, 1.0]], [[0.0, 0.0], [2.0, 2.0], [-3.0, -3.0]]] { assert_eq!(place(Gradient::Linear(none), [0.0; 2]), None); }

    let radial = |circles, point| place(Gradient::Radial(circles), point);
    // One circle inside of the other one fills everything.
    let inside = [[0.0, 0.0, 10.0], [0.0, 0.0, 20.0]];
    assert_eq!([[0.0, 0.0], [10.0, 0.0], [0.0, -15.0], [30.0, 40.0]].map(|point| radial(inside, point)), [None, Some(0.0), Some(0.5), Some(4.0)]);
    // Equal circles make a strip, with the later circle on top.
    let strip = [[0.0, 0.0, 10.0], [40.0, 0.0, 10.0]];
    assert_eq!([[10.0, 0.0], [0.0, 10.0], [0.0, 11.0]].map(|point| radial(strip, point)), [Some(0.5), Some(0.0), None]);
    // A cone has only one side of its tip, here at -10.
    let cone = [[0.0, 0.0, 5.0], [20.0, 0.0, 15.0]];
    assert_eq!([[5.0, 0.0], [-20.0, 0.0], [0.0, 30.0]].map(|point| radial(cone, point).is_some()), [true, false, false]);
    // Circles that touch from inside fill half of everything.
    let touching = [[0.0, 0.0, 10.0], [10.0, 0.0, 20.0]];
    assert_eq!([[30.0, 0.0], [-9.0, 0.0], [-11.0, 0.0]].map(|point| radial(touching, point).is_some()), [true, true, false]);
    // No difference, no size, and one size below zero.
    for none in [[[1.0, 2.0, 3.0]; 2], [[0.0; 3], [9.0, 0.0, 0.0]], [[0.0, 0.0, -5.0], [9.0, 0.0, -5.0]]] { assert_eq!(radial(none, [1.0, 1.0]), None); }
    // Sizes that fall from below zero are above it on the other side.
    assert_eq!(radial([[0.0, 0.0, -1.0], [0.0, 0.0, -2.0]], [3.0, 0.0]), Some(-4.0));

    let sweep = |angles: [f64; 2]| [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]].map(|point| place(Gradient::Sweep([0.0; 2], angles), point));
    assert_eq!(sweep([0.0, 360.0]), [Some(0.0), Some(0.25), Some(0.5), Some(0.75)]);
    assert_eq!(sweep([180.0, 90.0]), [Some(2.0), Some(1.0), Some(0.0), Some(-1.0)]);
    // Angles are read from 0 up to 360, whatever the ends are.
    assert_eq!(sweep([360.0, 450.0]), [Some(-4.0), Some(-3.0), Some(-2.0), Some(-1.0)]);
    assert_eq!(sweep([90.0, 90.0]).map(|place| place.map(f64::is_sign_positive)), [false, true, true, true].map(Some));
}

#[test]
fn modes_put_two_pictures_together() {
    // A half transparent red over a quarter of green, both with their alpha.
    let (source, backdrop) = ([0.5, 0.0, 0.0, 0.5], [0.0, 0.25, 0.0, 0.25]);
    let expected = [
        [0.0; 4], source, backdrop, [0.5, 0.125, 0.0, 0.625], [0.375, 0.25, 0.0, 0.625], [0.125, 0.0, 0.0, 0.125], [0.0, 0.125, 0.0, 0.125],
        [0.375, 0.0, 0.0, 0.375], [0.0, 0.125, 0.0, 0.125], [0.125, 0.125, 0.0, 0.25], [0.375, 0.125, 0.0, 0.5], [0.375, 0.125, 0.0, 0.5], [0.5, 0.25, 0.0, 0.75],
    ];
    for (number, expected) in expected.into_iter().enumerate() { assert!(near(Some(Mode::numbered(number as u8).mixed(source, backdrop)), Some(expected)), "{number}"); }
    assert!(near(Some(Mode::numbered(12).mixed([1.0; 4], [1.0; 4])), Some([1.0; 4])));
    // The colors of both sides count only where both are.
    assert!(near(Some(Mode::numbered(23).mixed(source, backdrop)), Some([0.375, 0.125, 0.0, 0.625])));
    assert!(near(Some(Mode::numbered(13).mixed(source, backdrop)), Some([0.5, 0.25, 0.0, 0.625])));
    assert!(near(Some(Mode::numbered(17).mixed([0.0; 4], backdrop)), Some(backdrop)));
    use BlendMode::*;
    for (number, blend) in [(13, Screen), (14, Overlay), (15, Darken), (16, Lighten), (17, ColorDodge), (18, ColorBurn), (19, HardLight), (20, SoftLight), (21, Difference), (22, Exclusion),
        (23, Multiply), (24, Hue), (25, Saturation), (26, Color), (27, Luminosity)] { assert_eq!(Mode::numbered(number), Mode::Blend(blend)); }
    assert_eq!([28, 255].map(Mode::numbered), [Mode::Cover(0); 2]);
}

#[test]
fn colors_pass_through_linear_light_unchanged() {
    let mut surface = Surface::new(&Mask::full(Window([0, 0, 256, 1])));
    for value in 0..256u32 { *surface.pixel(value as i32, 0) = weighted(linear(0xc000_0000 | value << 16 | (255 - value) << 8 | value)).map(|channel| channel as f32); }
    for (value, pixel) in surface.encoded().into_iter().enumerate() { assert_eq!(pixel, 0xc000_0000 | (value as u32) << 16 | (255 - value as u32) << 8 | value as u32); }
}
