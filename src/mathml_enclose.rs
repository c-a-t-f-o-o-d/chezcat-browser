//! menclose: lines, strikes and arrows around a row, after MathML 4.
//! https://w3c.github.io/mathml/#presm_menclose
use super::font::Constant;
use super::{Formula, Frame, Ink, Mark, Stretch};

/// Top, right, bottom and left.
type Sides = [f64; 4];

/// The sizes that all notations of one element use.
struct Pen { line: f64, across: f64, down: f64, em: f64, color: Option<u32>, rtl: bool }

/// What one notation draws around content of a size. Places count from the
/// left end of the baseline of the content.
struct Content { width: f64, ascent: f64, descent: f64 }

#[derive(Default)]
struct Drawn { room: Sides, rules: Vec<[f64; 4]>, strokes: Vec<Vec<[f64; 2]>> }

/// The ends of an arrow in the box, each as a place from left to right and
/// from top to bottom, and whether it has a head.
fn arrow(word: &str) -> Option<[([f64; 2], bool); 2]> {
    let (from, to, both) = match word {
        "uparrow" => ([0.5, 1.0], [0.5, 0.0], false),
        "downarrow" => ([0.5, 0.0], [0.5, 1.0], false),
        "rightarrow" => ([0.0, 0.5], [1.0, 0.5], false),
        "leftarrow" => ([1.0, 0.5], [0.0, 0.5], false),
        // The second name is the one of MathML 3.
        "northeastarrow" | "updiagonalarrow" => ([0.0, 1.0], [1.0, 0.0], false),
        "northwestarrow" => ([1.0, 1.0], [0.0, 0.0], false),
        "southeastarrow" => ([0.0, 0.0], [1.0, 1.0], false),
        "southwestarrow" => ([1.0, 0.0], [0.0, 1.0], false),
        "updownarrow" => ([0.5, 1.0], [0.5, 0.0], true),
        "leftrightarrow" => ([0.0, 0.5], [1.0, 0.5], true),
        "northwestsoutheastarrow" => ([0.0, 0.0], [1.0, 1.0], true),
        "northeastsouthwestarrow" => ([0.0, 1.0], [1.0, 0.0], true),
        _ => return None,
    };
    Some([(from, both), (to, true)])
}

/// Points of an ellipse around a place, clockwise from one angle to another.
fn arc([x, y]: [f64; 2], [a, b]: [f64; 2], from: f64, to: f64) -> impl Iterator<Item = [f64; 2]> {
    let steps = ((a.max(b).sqrt() * (to - from).abs()).ceil().clamp(4.0, 96.0)) as usize;
    (0..=steps).map(move |step| {
        let angle = from + (to - from) * step as f64 / steps as f64;
        [x + a * angle.cos(), y + b * angle.sin()]
    })
}

impl Content {
    fn height(&self) -> f64 { self.ascent + self.descent }

    /// Lines on some sides, which meet at the corners.
    fn sides(&self, pen: &Pen, sides: [bool; 4]) -> Drawn {
        let room: Sides = std::array::from_fn(|side| if sides[side] { pen.line + if side % 2 == 0 { pen.down } else { pen.across } } else { 0.0 });
        let (left, top) = (-room[3], -self.ascent - room[0]);
        let (width, height) = (self.width + room[1] + room[3], self.height() + room[0] + room[2]);
        let lines = [[left, top, width, pen.line], [left + width - pen.line, top, pen.line, height],
            [left, top + height - pen.line, width, pen.line], [left, top, pen.line, height]];
        Drawn { room, rules: lines.into_iter().zip(sides).filter_map(|(line, drawn)| drawn.then_some(line)).collect(), ..Drawn::default() }
    }

    fn rounded(&self, pen: &Pen) -> Drawn {
        use std::f64::consts::FRAC_PI_2;
        let half = pen.line / 2.0;
        let [across, down] = [pen.across + half, pen.down + half];
        let (left, right, top, bottom) = (-across, self.width + across, -self.ascent - down, self.descent + down);
        let radius = (pen.em * 0.4).min((right - left) / 2.0).min((bottom - top) / 2.0);
        let corners = [(right - radius, top + radius, -1.0), (right - radius, bottom - radius, 0.0), (left + radius, bottom - radius, 1.0), (left + radius, top + radius, 2.0)];
        let mut line: Vec<[f64; 2]> = corners.into_iter().flat_map(|(x, y, turn)| arc([x, y], [radius; 2], turn * FRAC_PI_2, (turn + 1.0) * FRAC_PI_2)).collect();
        line.push(line[0]);
        Drawn { room: [down + half, across + half, down + half, across + half], strokes: vec![line], ..Drawn::default() }
    }

    /// The ellipse through the corners of the content.
    fn circle(&self, pen: &Pen) -> Drawn {
        let half = pen.line / 2.0;
        let (a, b) = (self.width / 2.0f64.sqrt() + half, self.height() / 2.0f64.sqrt() + half);
        let middle = [self.width / 2.0, (self.descent - self.ascent) / 2.0];
        let (across, down) = (a + half - self.width / 2.0, b + half - self.height() / 2.0);
        Drawn { room: [down, across, down, across], strokes: vec![arc(middle, [a, b], 0.0, std::f64::consts::TAU).collect()], ..Drawn::default() }
    }

    /// An angle whose lower side runs under the content.
    fn phasor(&self, pen: &Pen) -> Drawn {
        let half = pen.line / 2.0;
        let bottom = self.descent + pen.down + half;
        let run = (bottom + self.ascent) / 2.0;
        let strokes = vec![vec![[0.0, -self.ascent], [-run, bottom], [self.width - half, bottom]]];
        Drawn { room: [0.0, 0.0, pen.down + pen.line, run + half], strokes, ..Drawn::default() }.turned(self, pen.rtl)
    }

    fn radical(&self, pen: &Pen) -> Drawn {
        let half = pen.line / 2.0;
        let (top, bottom) = (-self.ascent - pen.down - half, self.descent);
        let (sign, high) = (pen.em * 0.7, bottom - top);
        let sign = vec![[-sign, bottom - high * 0.45], [-sign * 0.8, bottom - high * 0.5], [-sign * 0.5, bottom], [-pen.em * 0.1, top], [self.width - half, top]];
        Drawn { room: [pen.down + pen.line, 0.0, half, pen.em * 0.7 + half], strokes: vec![sign], ..Drawn::default() }.turned(self, pen.rtl)
    }

    fn division(&self, pen: &Pen) -> Drawn {
        use std::f64::consts::FRAC_PI_2;
        let half = pen.line / 2.0;
        let (top, bottom) = (-self.ascent - pen.down - half, self.descent);
        let bow = pen.em * 0.25;
        let start = -(pen.across + bow);
        let mut line: Vec<[f64; 2]> = arc([start, (top + bottom) / 2.0], [bow, (bottom - top) / 2.0], FRAC_PI_2, -FRAC_PI_2).collect();
        line.push([self.width - half, top]);
        Drawn { room: [pen.down + pen.line, 0.0, half, -start + half], strokes: vec![line], ..Drawn::default() }
    }

    /// A line over the content, which takes no room, with heads at its ends.
    fn across(&self, pen: &Pen, ends: [([f64; 2], bool); 2]) -> Drawn {
        let half = pen.line / 2.0;
        // The thickness of the line stays within the content.
        let within = |part: f64, size: f64| if size <= pen.line { size / 2.0 } else { half + part * (size - pen.line) };
        let at = |[x, y]: [f64; 2]| [within(x, self.width), within(y, self.height()) - self.ascent];
        let [(from, first), (to, second)] = ends;
        let (from, to) = (at(from), at(to));
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = dx.hypot(dy);
        // A level or upright line without a head is as sharp as other rules.
        if !(first || second) && (dx == 0.0 || dy == 0.0) {
            let rule = if dx == 0.0 { [from[0] - half, -self.ascent, pen.line, self.height()] } else { [0.0, from[1] - half, self.width, pen.line] };
            return Drawn { rules: vec![rule], ..Drawn::default() };
        }
        let mut strokes = vec![vec![from, to]];
        let head = (pen.em * 0.3).min(length / 2.0);
        if length > 0.0 {
            for (tip, way) in [(first.then_some(from), 1.0), (second.then_some(to), -1.0)] {
                let Some([x, y]) = tip else { continue };
                // Both barbs leave the line at 30 degrees.
                let barb = |turn: f64| {
                    let (sin, cos) = (std::f64::consts::FRAC_PI_6 * turn).sin_cos();
                    let (ux, uy) = (dx / length * way, dy / length * way);
                    [x + head * (ux * cos - uy * sin), y + head * (ux * sin + uy * cos)]
                };
                strokes.push(vec![barb(1.0), [x, y], barb(-1.0)]);
            }
        }
        Drawn { strokes, ..Drawn::default() }
    }
}

impl Drawn {
    /// The mirror image, for formulas that run from right to left.
    fn turned(mut self, content: &Content, turn: bool) -> Self {
        if turn {
            self.room.swap(1, 3);
            for point in self.strokes.iter_mut().flatten() { point[0] = content.width - point[0]; }
        }
        self
    }
}

impl Formula<'_> {
    pub(super) fn enclosed(&mut self, node: usize) -> Frame {
        let children = self.children(node);
        let mut frame = self.row(node, &children, Stretch::None);
        let Some(words) = self.doc.attr(node, "notation") else { return frame };
        let style = self.style(node);
        let metrics = self.metrics(style);
        let pen = Pen { line: metrics.px(Constant::FractionRuleThickness).max(self.zoom), across: 0.4 * metrics.size, down: 0.5 * metrics.x_height(),
            em: metrics.size, color: self.color(style), rtl: self.rtl(node) };
        let content = Content { width: frame.width, ascent: frame.ascent, descent: frame.descent };
        // Each word is drawn as if it were alone, and once.
        let mut seen: Vec<String> = Vec::new();
        let (mut sides, mut drawn) = ([false; 4], Vec::new());
        for word in words.split_ascii_whitespace().filter(|word| word.len() <= 32) {
            let word = word.to_ascii_lowercase();
            if seen.contains(&word) { continue; }
            drawn.push(match word.as_str() {
                "top" => { sides[0] = true; continue; }
                "right" => { sides[1] = true; continue; }
                "bottom" => { sides[2] = true; continue; }
                "left" => { sides[3] = true; continue; }
                "box" => content.sides(&pen, [true; 4]),
                "actuarial" => content.sides(&pen, [true, true, false, false]),
                "madruwb" => content.sides(&pen, [false, true, true, false]),
                "roundedbox" => content.rounded(&pen),
                "circle" => content.circle(&pen),
                "phasorangle" => content.phasor(&pen),
                "radical" => content.radical(&pen),
                "longdiv" => content.division(&pen),
                "updiagonalstrike" => content.across(&pen, [([0.0, 1.0], false), ([1.0, 0.0], false)]),
                "downdiagonalstrike" => content.across(&pen, [([0.0, 0.0], false), ([1.0, 1.0], false)]),
                "verticalstrike" => content.across(&pen, [([0.5, 0.0], false), ([0.5, 1.0], false)]),
                "horizontalstrike" => content.across(&pen, [([0.0, 0.5], false), ([1.0, 0.5], false)]),
                word => match arrow(word) { Some(ends) => content.across(&pen, ends), None => continue },
            });
            seen.push(word);
        }
        if sides.contains(&true) { drawn.push(content.sides(&pen, sides)); }
        if drawn.is_empty() { return frame; }
        let room: Sides = std::array::from_fn(|side| drawn.iter().map(|drawn| drawn.room[side]).fold(0.0, f64::max));
        let [mut above, mut below] = frame.ink.unwrap_or([f64::NEG_INFINITY; 2]);
        if let Some(color) = pen.color {
            let half = pen.line / 2.0;
            for drawn in drawn {
                self.marks += drawn.rules.len() + drawn.strokes.len();
                for [x, y, width, height] in drawn.rules {
                    (above, below) = (above.max(-y), below.max(y + height));
                    frame.marks.push(Mark { ink: Ink::Rule { width, height }, x, y, color });
                }
                for points in drawn.strokes {
                    for point in &points { (above, below) = (above.max(half - point[1]), below.max(point[1] + half)); }
                    frame.marks.push(Mark { ink: Ink::Stroke { points, line: pen.line }, x: 0.0, y: 0.0, color });
                }
            }
        }
        for mark in &mut frame.marks { mark.x += room[3]; }
        Frame { width: frame.width + room[1] + room[3], ascent: frame.ascent + room[0], descent: frame.descent + room[2],
            ink: (above > f64::NEG_INFINITY).then_some([above, below]), marks: frame.marks, ..Frame::default() }
    }
}

/// How much of each pixel a line with round ends covers. Each pixel is
/// reported once, whatever number of its parts meet there.
pub(super) fn stroke(points: &[[f64; 2]], line: f64, [x, y]: [f64; 2], [width, height]: [usize; 2], mut pixel: impl FnMut(usize, usize, f64)) {
    let reach = line / 2.0 + 0.5;
    let place = |at: usize| [points[at][0] + x, points[at][1] + y];
    let (top, bottom) = points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(top, bottom), point| (top.min(point[1] + y), bottom.max(point[1] + y)));
    if !(top.is_finite() && bottom.is_finite()) { return; }
    let mut row = vec![0.0f64; width];
    let mut touched: Vec<[usize; 2]> = Vec::new();
    for at in (top - reach).floor().max(0.0) as usize..((bottom + reach).ceil().max(0.0) as usize).min(height) {
        let middle = at as f64 + 0.5;
        for index in 1..points.len() {
            let (a, b) = (place(index - 1), place(index));
            let (low, high) = (a[1].min(b[1]), a[1].max(b[1]));
            if middle + reach < low || middle - reach > high { continue; }
            // Only the part of the line near this row can reach its pixels.
            let along = |y: f64| if high - low < 1e-9 { [a[0], b[0]] } else { [a[0] + (b[0] - a[0]) * ((y - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0); 2] };
            let ([p, q], [r, s]) = (along(middle - reach), along(middle + reach));
            let (from, to) = (p.min(q).min(r).min(s) - reach, p.max(q).max(r).max(s) + reach);
            let span = [from.floor().clamp(0.0, width as f64) as usize, to.ceil().clamp(0.0, width as f64) as usize];
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let square = dx * dx + dy * dy;
            for column in span[0]..span[1] {
                let (px, py) = (column as f64 + 0.5 - a[0], middle - a[1]);
                let share = if square > 0.0 { ((px * dx + py * dy) / square).clamp(0.0, 1.0) } else { 0.0 };
                let away = (px - share * dx).hypot(py - share * dy);
                row[column] = row[column].max((reach - away).clamp(0.0, 1.0));
            }
            touched.push(span);
        }
        for [from, to] in touched.drain(..) {
            for column in from..to {
                let cover = std::mem::take(&mut row[column]);
                if cover > 0.0 { pixel(column, at, cover); }
            }
        }
    }
}
