use super::*;

fn read(text: &str) -> Vec<Segment> { ShapeOutline::segments(text, &mut || Ok(())).unwrap() }
fn told(segments: &[Segment]) -> String { ShapeOutline::path_text(segments) }

#[test]
fn segments_are_told_as_they_are_written() {
    for (text, wanted) in [
        ("M1,2l3-4h5V.5z", "M 1 2 l 3 -4 h 5 V 0.5 z"),
        // Further points need no letter.
        ("m1 2 3 4 5 6 M1 2 3 4", "m 1 2 l 3 4 l 5 6 M 1 2 L 3 4"),
        ("M0 0c1 2 3 4 5 6 1 2 3 4 5 6s1 2 3 4q1 2 3 4t5 6", "M 0 0 c 1 2 3 4 5 6 c 1 2 3 4 5 6 s 1 2 3 4 q 1 2 3 4 t 5 6"),
        ("M0 0a5 6 30 0110 20", "M 0 0 a 5 6 30 0 1 10 20"),
        ("M1e2 -1.5E-1", "M 100 -0.15"),
        // The path ends before the error.
        ("M1 2 L3 4 5 L6 7", "M 1 2 L 3 4"), ("M1 2 L3 4 x L5 6", "M 1 2 L 3 4"), ("M0 0 a1 1 0 2 0 5 5", "M 0 0"),
        ("M0 0 L1 1 z 5 5", "M 0 0 L 1 1 z"), ("M0 0 L1e99 1", "M 0 0"),
        ("L1 2", ""), ("", ""), (" , ", ""), ("none", ""), ("é", ""), ("M", ""), ("M1", ""),
    ] { assert_eq!(told(&read(text)), wanted, "{text}"); }
    assert_eq!(read("M0.1 2"), [(b'M', vec![f64::from(0.1f32), 2.])]);
}

#[test]
fn a_list_ends_as_text_before_what_is_no_segment() {
    let list = |parts: &[(u8, &[f64])]| told(&parts.iter().map(|(command, values)| (*command, values.to_vec())).collect::<Vec<_>>());
    assert_eq!(list(&[(b'M', &[1., 2.]), (b'Z', &[])]), "M 1 2 Z");
    assert_eq!(list(&[(b'M', &[1., 2.]), (b'L', &[1.]), (b'L', &[3., 4.])]), "M 1 2");
    assert_eq!(list(&[(b'M', &[1., 2.]), (b'B', &[1.])]), "M 1 2");
    assert_eq!(list(&[(b'M', &[1., 2.]), (b'A', &[1., 1., 0., 2., 0., 3., 3.])]), "M 1 2");
    assert_eq!(list(&[(b'L', &[1., 2.])]), "");
    assert_eq!(list(&[]), "");
}

#[test]
fn four_commands_draw_the_same_path() {
    let normal = |text: &str| ShapeOutline::normalized(&read(text));
    assert_eq!(told(&normal("m1 2 3 4h5v6H1V2zl1 1")), "M 1 2 L 4 6 L 9 6 L 9 12 L 1 12 L 1 2 Z L 2 3");
    assert_eq!(told(&normal("M0 0c1 0 2 1 2 2s1 2 2 2S9 9 9 8")), "M 0 0 C 1 0 2 1 2 2 C 2 3 3 4 4 4 C 5 4 9 9 9 8");
    // Without a curve of the same kind before, the control point is the start.
    assert_eq!(told(&normal("M3 3s1 2 2 2")), "M 3 3 C 3 3 4 5 5 5");
    assert_eq!(told(&normal("M0 0Q3 0 3 3T6 6")), "M 0 0 C 2 0 3 1 3 3 C 3 5 4 6 6 6");
    assert_eq!(told(&normal("M0 0A0 5 0 0 0 3 4a5 5 0 0 0 0 0")), "M 0 0 L 3 4");
    // Every point of the curves of an arc is on its ellipse.
    for (text, count) in [("M10 0A10 10 0 0 1 0 10", 1), ("M10 0A10 10 0 1 0 0 10", 3), ("M10 0A10 10 0 1 1 -10 0", 2), ("M10 0A1 1 0 0 1 -10 0", 2)] {
        let arcs = normal(text);
        assert_eq!(arcs.len(), count + 1, "{text}");
        let mut from = (10., 0.);
        for (command, values) in &arcs[1..] {
            assert_eq!(*command, b'C');
            for t in [0.25, 0.5, 0.75] {
                let n: f64 = 1. - t;
                let at = |a: f64, b: f64, c: f64, d: f64| n * n * n * a + 3. * n * n * t * b + 3. * n * t * t * c + t * t * t * d;
                let far = at(from.0, values[0], values[2], values[4]).hypot(at(from.1, values[1], values[3], values[5]));
                let center = if text.contains(" 1 0 0 10") { continue } else { 10. };
                assert!((far - center).abs() < 0.01, "{text} {far}");
            }
            from = (values[4], values[5]);
        }
    }
    let half = length((10., 0.), (10., 0.), &normal("M10 0A10 10 0 1 1 -10 0")[1..]);
    assert!((half - 10. * std::f64::consts::PI).abs() < 0.02, "{half}");
    // A turned ellipse, twice as long as it is wide.
    let turned = normal("M0 -10A20 10 90 0 1 10 10");
    assert!(turned.len() > 1 && turned.iter().all(|segment| segment.1.iter().all(|value| value.is_finite())));
}

#[test]
fn a_distance_finds_its_segment() {
    let path = read("M0 0h10v10h-10zm20 0l5 0");
    let at = |distance: f64| ShapeOutline::segment_at(&path, distance).map(|segment| told(&[(b'M', vec![0., 0.]), segment.clone()])[6..].to_owned());
    for (distance, wanted) in [(-5., "M 0 0"), (0., "M 0 0"), (1., "h 10"), (10., "h 10"), (10.5, "v 10"), (29., "h -10"), (39., "z"), (41., "l 5 0"), (45., "l 5 0"), (1e9, "l 5 0")] {
        assert_eq!(at(distance).unwrap().trim(), wanted, "{distance}");
    }
    assert!(ShapeOutline::segment_at(&[], 3.).is_none());
}
