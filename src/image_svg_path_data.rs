//! Path data as a list of segments, for scripts that read or change it.
//! https://svgwg.org/specs/paths/#InterfaceSVGPathData
use super::super::{Numbers, Point};
use super::ShapeOutline;

/// The letter of a command of path data, and its numbers.
type Segment = (u8, Vec<f64>);

/// How many numbers a command has, or None for a letter that is no command.
fn count(command: u8) -> Option<usize> {
    Some(match command.to_ascii_uppercase() {
        b'Z' => 0,
        b'H' | b'V' => 1,
        b'M' | b'L' | b'T' => 2,
        b'S' | b'Q' => 4,
        b'C' => 6,
        b'A' => 7,
        _ => return None,
    })
}

/// Whether a number of a command is a flag.
fn flag(command: u8, at: usize) -> bool { command.eq_ignore_ascii_case(&b'A') && matches!(at, 3 | 4) }

/// Curves are measured along this many chords.
const CHORDS: usize = 64;

impl ShapeOutline {
    /// The segments of path data, up to the one with an error, as the path is
    /// drawn. https://www.w3.org/TR/SVG2/paths.html#PathDataErrorHandling
    pub(crate) fn segments(text: &str, check: &mut dyn FnMut() -> Result<(), String>) -> Result<Vec<Segment>, String> {
        let mut reader = Numbers::new(text);
        let (mut segments, mut command) = (Vec::new(), b' ');
        while reader.more() {
            check()?;
            if text.as_bytes()[reader.at].is_ascii_alphabetic() {
                command = text.as_bytes()[reader.at];
                reader.at += 1;
            }
            let Some(count) = count(command).filter(|_| !segments.is_empty() || command.eq_ignore_ascii_case(&b'M')) else { break };
            let mut values = Vec::with_capacity(count);
            for at in 0..count {
                let value = if flag(command, at) { reader.flag().ok().map(f64::from) } else { reader.raw_number().ok() };
                // Scripts get numbers of single precision.
                match value.map(|value| f64::from(value as f32)) {
                    Some(value) if value.is_finite() => values.push(value),
                    _ => return Ok(segments),
                }
            }
            segments.push((command, values));
            // Further points of a moveto are lines, and closepath has none.
            command = match command { b'M' => b'L', b'm' => b'l', b'Z' | b'z' => b' ', other => other };
        }
        Ok(segments)
    }

    /// The same path in absolute M, L, C and Z.
    pub(crate) fn normalized(segments: &[Segment]) -> Vec<Segment> {
        let mut pen = Pen::default();
        segments.iter().flat_map(|segment| pen.pieces(segment)).collect()
    }

    /// The segment at a distance from the start. Where two meet, it is the
    /// first, and the end of the path belongs to the last.
    pub(crate) fn segment_at(segments: &[Segment], distance: f64) -> Option<&Segment> {
        if distance <= 0. { return segments.first(); }
        let (mut pen, mut passed) = (Pen::default(), 0.);
        segments.iter().find(|segment| {
            let from = pen.at;
            passed += length(from, pen.start, &pen.pieces(segment));
            passed >= distance
        }).or(segments.last())
    }

    /// The text of a list of segments, up to the first that is none.
    pub(crate) fn path_text(segments: &[Segment]) -> String {
        let mut text = String::new();
        for (index, (command, values)) in segments.iter().enumerate() {
            let known = count(*command) == Some(values.len()) && (index > 0 || command.eq_ignore_ascii_case(&b'M'))
                && values.iter().enumerate().all(|(at, value)| value.is_finite() && (!flag(*command, at) || matches!(*value, 0. | 1.)));
            if !known { break; }
            if index > 0 { text.push(' '); }
            text.push(char::from(*command));
            for value in values {
                // The shortest text that gives the same single precision.
                text.push_str(&format!(" {}", *value as f32));
            }
        }
        text
    }
}

/// Where a path has come to.
#[derive(Default)]
struct Pen {
    at: Point,
    start: Point,
    /// The last control point, and whether it is that of a cubic curve.
    control: Option<(Point, bool)>,
}

impl Pen {
    /// The absolute M, L, C and Z that draw one segment.
    fn pieces(&mut self, segment: &Segment) -> Vec<Segment> {
        let (command, v) = segment;
        let from = self.at;
        let offset = if command.is_ascii_lowercase() { from } else { (0., 0.) };
        let point = |at: usize| (v[at] + offset.0, v[at + 1] + offset.1);
        let mirrored = |control: Option<(Point, bool)>, cubic: bool| match control {
            Some((control, kind)) if kind == cubic => (2. * from.0 - control.0, 2. * from.1 - control.1),
            _ => from,
        };
        let control = self.control.take();
        let made = |command: u8, points: &[Point]| (command, points.iter().flat_map(|point| [point.0, point.1]).collect());
        match command.to_ascii_uppercase() {
            b'M' => { self.at = point(0); self.start = self.at; vec![made(b'M', &[self.at])] }
            b'Z' => { self.at = self.start; vec![made(b'Z', &[])] }
            b'L' => { self.at = point(0); vec![made(b'L', &[self.at])] }
            b'H' => { self.at.0 = v[0] + offset.0; vec![made(b'L', &[self.at])] }
            b'V' => { self.at.1 = v[0] + offset.1; vec![made(b'L', &[self.at])] }
            letter @ (b'C' | b'S') => {
                let first = if letter == b'C' { point(0) } else { mirrored(control, true) };
                let second = point(v.len() - 4);
                self.at = point(v.len() - 2);
                self.control = Some((second, true));
                vec![made(b'C', &[first, second, self.at])]
            }
            letter @ (b'Q' | b'T') => {
                let middle = if letter == b'Q' { point(0) } else { mirrored(control, false) };
                self.at = point(v.len() - 2);
                self.control = Some((middle, false));
                let toward = |end: Point| (end.0 + (middle.0 - end.0) * 2. / 3., end.1 + (middle.1 - end.1) * 2. / 3.);
                vec![made(b'C', &[toward(from), toward(self.at), self.at])]
            }
            _ => {
                self.at = point(5);
                arc(from, self.at, (v[0].abs(), v[1].abs()), v[2], v[3] != 0., v[4] != 0.).iter()
                    .map(|points| made(if points.len() == 1 { b'L' } else { b'C' }, points)).collect()
            }
        }
    }
}

/// An elliptical arc as curves of a quarter turn at most. An arc without a
/// radius is a line, and one without a distance is nothing.
/// https://www.w3.org/TR/SVG2/implnote.html#ArcConversionEndpointToCenter
fn arc(from: Point, to: Point, (mut rx, mut ry): Point, rotation: f64, large: bool, sweep: bool) -> Vec<Vec<Point>> {
    if from == to { return Vec::new(); }
    if rx == 0. || ry == 0. { return vec![vec![to]]; }
    let (sin, cos) = rotation.to_radians().sin_cos();
    // Half of the chord in the axes of the ellipse, which grows to reach it.
    let half = ((from.0 - to.0) / 2., (from.1 - to.1) / 2.);
    let half = (cos * half.0 + sin * half.1, cos * half.1 - sin * half.0);
    let reach = (half.0 / rx).hypot(half.1 / ry);
    if reach > 1. { rx *= reach; ry *= reach; }
    // On the unit circle the chord has its middle here, and the center is at a
    // right angle to it.
    let unit = (half.0 / rx, half.1 / ry);
    let chord = unit.0 * unit.0 + unit.1 * unit.1;
    let away = ((1. - chord).max(0.) / chord).sqrt() * if large == sweep { -1. } else { 1. };
    let center = (away * unit.1, -away * unit.0);
    let begin = (unit.1 - center.1).atan2(unit.0 - center.0);
    let end = (-unit.1 - center.1).atan2(-unit.0 - center.0);
    let turn = std::f64::consts::TAU;
    let angle = if sweep { (end - begin).rem_euclid(turn) } else { -(begin - end).rem_euclid(turn) };
    let middle = ((from.0 + to.0) / 2., (from.1 + to.1) / 2.);
    let place = |(x, y): Point| {
        let (x, y) = ((x + center.0) * rx, (y + center.1) * ry);
        (cos * x - sin * y + middle.0, sin * x + cos * y + middle.1)
    };
    let parts = (angle.abs() / std::f64::consts::FRAC_PI_2 - 1e-9).ceil().max(1.);
    let step = angle / parts;
    let handle = 4. / 3. * (step / 4.).tan();
    (0..parts as usize).map(|part| {
        let (a, b) = (begin + step * part as f64, begin + step * (part + 1) as f64);
        let (first, last) = ((a.cos(), a.sin()), (b.cos(), b.sin()));
        vec![place((first.0 - handle * first.1, first.1 + handle * first.0)), place((last.0 + handle * last.1, last.1 - handle * last.0)),
            if part + 1 == parts as usize { to } else { place(last) }]
    }).collect()
}

/// The length of the pieces of one segment.
fn length(mut from: Point, start: Point, pieces: &[Segment]) -> f64 {
    let mut length = 0.;
    for (command, values) in pieces {
        let to = match values[..] { [.., x, y] => (x, y), _ => start };
        match command {
            b'M' => {}
            b'C' => {
                let mut last = from;
                for at in 1..=CHORDS {
                    let t = at as f64 / CHORDS as f64;
                    let near = 1. - t;
                    let parts = [near * near * near, 3. * near * near * t, 3. * near * t * t, t * t * t];
                    let along = |a: f64, b: f64, c: f64, d: f64| parts[0] * a + parts[1] * b + parts[2] * c + parts[3] * d;
                    let next = (along(from.0, values[0], values[2], to.0), along(from.1, values[1], values[3], to.1));
                    length += (next.0 - last.0).hypot(next.1 - last.1);
                    last = next;
                }
            }
            _ => length += (to.0 - from.0).hypot(to.1 - from.1),
        }
        from = to;
    }
    length
}

#[cfg(test)]
#[path = "image_svg_path_data_tests.rs"]
mod tests;
