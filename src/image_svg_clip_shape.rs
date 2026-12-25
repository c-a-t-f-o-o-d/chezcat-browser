//! The shapes and boxes of clip-path.
//! https://www.w3.org/TR/css-shapes-1/#basic-shape-functions
//! https://www.w3.org/TR/css-masking-1/#the-clip-path
use super::length::{Length, Units};
use super::transforms::Area;
use super::*;

/// The value of clip-path.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ClipPath {
    /// The identifier of a `clipPath` element. It is empty for a resource of
    /// another document.
    Element(Arc<str>),
    Shape(Arc<Cut>),
}

/// A shape inside of a reference box. Without a shape the box clips.
#[derive(Debug, PartialEq)]
pub(super) struct Cut {
    shape: Option<Basic>,
    area: Area,
}

#[derive(Debug, PartialEq)]
enum Basic {
    Rect { edges: Edges, radii: Option<[[Length; 4]; 2]> },
    Ellipse { circle: bool, radii: [Radius; 2], center: Place },
    Polygon { even_odd: bool, round: Length, points: Vec<[Length; 2]> },
    Path { even_odd: bool, data: String },
    Commands { even_odd: bool, start: Place, commands: Vec<Command> },
}

/// The sides of a rectangle, in the order of the function.
#[derive(Debug, PartialEq)]
enum Edges {
    Inset([Length; 4]),
    /// Without a length, a side lies on the side of the reference box.
    Rect([Option<Length>; 4]),
    Size([Length; 4]),
}

#[derive(Clone, Debug, PartialEq)]
enum Radius {
    Length(Length),
    /// Up to a side or corner of the box.
    Extent { far: bool, corner: bool },
}

/// A coordinate that starts at a part of the box and goes in a direction.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Offset {
    part: f64,
    back: bool,
    length: Length,
}

pub(super) type Place = [Offset; 2];

#[derive(Debug, PartialEq)]
struct End {
    by: bool,
    place: Place,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    Start,
    End,
    Box,
}

#[derive(Debug, PartialEq)]
struct Control {
    origin: Origin,
    place: Place,
}

#[derive(Debug, PartialEq)]
enum Command {
    Move(End),
    Line(End),
    /// A line along one axis, the horizontal one first.
    Along { axis: usize, by: bool, offset: Offset },
    Curve(End, Control, Option<Control>),
    Smooth(End, Option<Control>),
    Arc { end: End, radii: [Length; 2], one: bool, clockwise: bool, large: bool, degrees: f64 },
    Close,
}

/// The words of one part of a function.
pub(super) struct Words<'a> {
    list: std::iter::Peekable<std::vec::IntoIter<&'a str>>,
    units: Units,
    /// A valid value that cannot be computed here.
    failure: &'a mut Option<String>,
}

impl<'a> Words<'a> {
    pub(super) fn new(text: &'a str, units: Units, failure: &'a mut Option<String>) -> Option<Self> {
        Some(Self { list: filter::words(text)?.into_iter().peekable(), units, failure })
    }

    pub(super) fn peek(&mut self) -> Option<&'a str> {
        self.list.peek().copied()
    }

    pub(super) fn skip(&mut self) {
        self.list.next();
    }

    /// How many words follow.
    pub(super) fn left(&self) -> usize {
        self.list.len()
    }

    /// Report a valid value that cannot be used here.
    pub(super) fn fail(&mut self, error: &str) {
        self.failure.get_or_insert_with(|| error.into());
    }

    /// The place of the next word in a list of keywords.
    pub(super) fn keyword(&mut self, names: &[&str]) -> Option<usize> {
        let at = names.iter().position(|name| self.list.peek().is_some_and(|word| word.eq_ignore_ascii_case(name)))?;
        self.list.next();
        Some(at)
    }

    pub(super) fn length(&mut self) -> Option<Length> {
        match length::parse(self.list.peek()?, true, self.units) {
            Ok(value) => {
                let value = value?;
                self.list.next();
                Some(value)
            }
            Err(error) => {
                self.failure.get_or_insert(error);
                None
            }
        }
    }

    fn pair(&mut self) -> Option<[Length; 2]> {
        Some([self.length()?, self.length()?])
    }

    fn even_odd(&mut self) -> bool {
        self.keyword(&["nonzero", "evenodd"]) == Some(1)
    }

    pub(super) fn done(&mut self) -> Option<()> {
        self.peek().is_none().then_some(())
    }

    /// A position, and whether it consists of two lengths.
    /// https://www.w3.org/TR/css-values-4/#typedef-position
    pub(super) fn position(&mut self) -> Option<(Place, bool)> {
        enum Part {
            Side(usize, f64),
            Center,
            Length(Length),
        }
        const SIDES: [&str; 8] = ["left", "right", "x-start", "x-end", "top", "bottom", "y-start", "y-end"];
        let mut parts = Vec::new();
        while parts.len() < 4 {
            parts.push(if let Some(side) = self.keyword(&SIDES) {
                Part::Side(side / 4, (side % 2) as f64)
            } else if self.keyword(&["center"]).is_some() {
                Part::Center
            } else if let Some(length) = self.length() {
                Part::Length(length)
            } else {
                break;
            });
        }
        let center = || Offset { part: 0.5, ..Offset::default() };
        let along = |axis: usize, part: Part| match part {
            Part::Side(side, part) => (side == axis).then_some(Offset { part, ..Offset::default() }),
            Part::Center => Some(center()),
            Part::Length(length) => Some(Offset { length, ..Offset::default() }),
        };
        let count = parts.len();
        let mut parts = parts.into_iter();
        let mut next = || parts.next();
        match count {
            1 => match next()? {
                Part::Side(1, part) => Some(([center(), Offset { part, ..Offset::default() }], false)),
                part => Some(([along(0, part)?, center()], false)),
            },
            2 => {
                let (first, second) = (next()?, next()?);
                let plain = matches!((&first, &second), (Part::Length(_), Part::Length(_)));
                // Two keywords can have any order.
                let swapped = matches!((&first, &second), (Part::Side(1, _), Part::Side(..) | Part::Center) | (Part::Center, Part::Side(0, _)));
                let (first, second) = if swapped { (second, first) } else { (first, second) };
                Some(([along(0, first)?, along(1, second)?], plain))
            }
            4 => {
                let mut side = || match (next()?, next()?) {
                    (Part::Side(axis, part), Part::Length(length)) => Some((axis, Offset { part, back: part == 1., length })),
                    _ => None,
                };
                match (side()?, side()?) {
                    ((0, x), (1, y)) | ((1, y), (0, x)) => Some(([x, y], false)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn end(&mut self) -> Option<End> {
        match self.keyword(&["to", "by"])? {
            0 => Some(End { by: false, place: self.position()?.0 }),
            _ => Some(End { by: true, place: plain(self.pair()?) }),
        }
    }

    fn control(&mut self, by: bool) -> Option<Control> {
        let (place, two) = if by { (plain(self.pair()?), true) } else { self.position()? };
        let origin = if two && self.keyword(&["from"]).is_some() {
            [Origin::Start, Origin::End, Origin::Box][self.keyword(&["start", "end", "origin"])?]
        } else if by {
            Origin::Start
        } else {
            Origin::Box
        };
        Some(Control { origin, place })
    }

    fn command(&mut self) -> Option<Command> {
        let command = match self.keyword(&["move", "line", "hline", "vline", "curve", "smooth", "arc", "close"])? {
            0 => Command::Move(self.end()?),
            1 => Command::Line(self.end()?),
            axis @ (2 | 3) => {
                let axis = axis - 2;
                let by = self.keyword(&["to", "by"])? == 1;
                let names = [["left", "center", "right", "x-start", "x-end"], ["top", "center", "bottom", "y-start", "y-end"]][axis];
                let offset = match (!by).then(|| self.keyword(&names)).flatten() {
                    Some(at) => Offset { part: [0., 0.5, 1., 0., 1.][at], ..Offset::default() },
                    None => Offset { length: self.length()?, ..Offset::default() },
                };
                Command::Along { axis, by, offset }
            }
            4 => {
                let end = self.end()?;
                self.keyword(&["with"])?;
                let first = self.control(end.by)?;
                let second = if self.keyword(&["/"]).is_some() { Some(self.control(end.by)?) } else { None };
                Command::Curve(end, first, second)
            }
            5 => {
                let end = self.end()?;
                let control = if self.keyword(&["with"]).is_some() { Some(self.control(end.by)?) } else { None };
                Command::Smooth(end, control)
            }
            6 => self.arc()?,
            _ => Command::Close,
        };
        self.done()?;
        Some(command)
    }

    /// The options of an arc can have any order.
    fn arc(&mut self) -> Option<Command> {
        let end = self.end()?;
        let (mut radii, mut clockwise, mut large, mut degrees) = (None, None, None, None);
        while self.list.peek().is_some() {
            if self.keyword(&["of"]).is_some() && radii.is_none() {
                let first = self.length()?;
                let second = self.length();
                radii = Some((second.is_none(), [first.clone(), second.unwrap_or(first)]));
            } else if let Some(at) = self.keyword(&["ccw", "cw"]).filter(|_| clockwise.is_none()) {
                clockwise = Some(at == 1);
            } else if let Some(at) = self.keyword(&["small", "large"]).filter(|_| large.is_none()) {
                large = Some(at == 1);
            } else if self.keyword(&["rotate"]).is_some() && degrees.is_none() {
                degrees = Some(transforms::angle(self.list.next()?, self.units)?.to_degrees());
            } else {
                return None;
            }
        }
        let (one, radii) = radii?;
        Some(Command::Arc { end, radii, one, clockwise: clockwise == Some(true), large: large == Some(true), degrees: degrees.unwrap_or(0.) })
    }

    fn radius(&mut self) -> Option<Radius> {
        if let Some(at) = self.keyword(&["closest-side", "farthest-side", "closest-corner", "farthest-corner"]) {
            return Some(Radius::Extent { far: at % 2 == 1, corner: at > 1 });
        }
        self.length()?.nonnegative().map(Radius::Length)
    }

    /// `round` and the values of border-radius, first for the horizontal and
    /// then for the vertical radii.
    fn rounding(&mut self) -> Option<Option<[[Length; 4]; 2]>> {
        if self.done().is_some() {
            return Some(None);
        }
        self.keyword(&["round"])?;
        let mut side = |words: &mut Self| {
            let mut list = Vec::new();
            while list.len() < 4 && words.list.peek().is_some_and(|&word| word != "/") {
                list.push(words.length()?.nonnegative()?);
            }
            around(list)
        };
        let horizontal = side(self)?;
        let vertical = if self.keyword(&["/"]).is_some() { side(self)? } else { horizontal.clone() };
        self.done()?;
        Some(Some([horizontal, vertical]))
    }
}

/// One to four values for the four sides or corners.
fn around(list: Vec<Length>) -> Option<[Length; 4]> {
    let first = list.first()?.clone();
    let second = list.get(1).unwrap_or(&first).clone();
    let third = list.get(2).unwrap_or(&first).clone();
    let fourth = list.get(3).unwrap_or(&second).clone();
    Some([first, second, third, fourth])
}

/// Set a slash outside of functions apart, as it needs no space around it.
pub(super) fn slashes(text: &str) -> String {
    let mut depth = 0usize;
    let mut out = String::with_capacity(text.len() + 2);
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '/' if depth == 0 => {
                out.push_str(" / ");
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

fn plain(pair: [Length; 2]) -> Place {
    pair.map(|length| Offset { length, ..Offset::default() })
}

fn function(name: &str, body: &str, units: Units, failure: &mut Option<String>) -> Option<Basic> {
    if name == "path" {
        // The first comma follows the rule, as a string starts with a quote.
        let (even_odd, text) = match body.trim_start().starts_with(['"', '\'']) {
            true => (false, body),
            false => {
                let (rule, text) = body.split_once(',')?;
                (Words::new(rule, units, failure).and_then(|mut words| words.keyword(&["nonzero", "evenodd"]).filter(|_| words.done().is_some()))? == 1, text)
            }
        };
        let data = crate::css::css_string(text.trim())?;
        // A path that is empty or has an error is invalid as a whole.
        return (!data.trim().is_empty() && whole_path(&data)).then_some(Basic::Path { even_odd, data });
    }
    let body = slashes(body);
    let mut parts = length::pieces(&body, |c| c == ',');
    let mut words = Words::new(parts.next()?, units, failure)?;
    let shape = match name {
        "inset" => {
            let mut list = Vec::new();
            while list.len() < 4 {
                let Some(length) = words.length() else { break };
                list.push(length);
            }
            Basic::Rect { edges: Edges::Inset(around(list)?), radii: words.rounding()? }
        }
        "rect" => {
            let mut sides = [None, None, None, None];
            for side in &mut sides {
                if words.keyword(&["auto"]).is_none() {
                    *side = Some(words.length()?);
                }
            }
            Basic::Rect { edges: Edges::Rect(sides), radii: words.rounding()? }
        }
        "xywh" => {
            let ([x, y], [width, height]) = (words.pair()?, words.pair()?);
            Basic::Rect { edges: Edges::Size([x, y, width.nonnegative()?, height.nonnegative()?]), radii: words.rounding()? }
        }
        "circle" | "ellipse" => {
            let circle = name == "circle";
            let given = |words: &mut Words| words.list.peek().is_some_and(|word| !word.eq_ignore_ascii_case("at"));
            let first = if given(&mut words) { words.radius()? } else { Radius::Extent { far: false, corner: false } };
            let second = if given(&mut words) {
                // Two radii have no common corner.
                let corner = |radius: &Radius| matches!(radius, Radius::Extent { corner: true, .. });
                Some(words.radius()?).filter(|second| !circle && !corner(&first) && !corner(second))?
            } else {
                // A single length is the radius of a circle, which has no
                // percentage outside of circle().
                if matches!(&first, Radius::Length(length) if !circle && length.percent != 0.) {
                    return None;
                }
                first.clone()
            };
            let center = match words.keyword(&["at"]) {
                Some(_) => words.position()?.0,
                None => [0.5, 0.5].map(|part| Offset { part, ..Offset::default() }),
            };
            Basic::Ellipse { circle, radii: [first, second], center }
        }
        "polygon" => {
            let mut points = Vec::new();
            let header = words.list.peek().is_some_and(|word| ["nonzero", "evenodd", "round"].iter().any(|name| word.eq_ignore_ascii_case(name)));
            let (mut even_odd, mut round) = (false, Length::default());
            if header {
                even_odd = words.even_odd();
                if words.keyword(&["round"]).is_some() {
                    round = words.length()?.nonnegative().filter(|length| length.percent == 0.)?;
                }
            } else {
                points.push(words.pair()?);
            }
            words.done()?;
            for part in parts.by_ref() {
                let mut words = Words::new(part, units, words.failure)?;
                points.push(words.pair()?);
                words.done()?;
            }
            if points.is_empty() {
                return None;
            }
            Basic::Polygon { even_odd, round, points }
        }
        "shape" => {
            let even_odd = words.even_odd();
            words.keyword(&["from"])?;
            let start = words.position()?.0;
            words.done()?;
            let mut commands = Vec::new();
            for part in parts.by_ref() {
                commands.push(Words::new(part, units, words.failure)?.command()?);
            }
            if commands.is_empty() {
                return None;
            }
            Basic::Commands { even_odd, start, commands }
        }
        _ => return None,
    };
    words.done()?;
    parts.next().is_none().then_some(shape)
}

/// Read a value other than `none`. The inner None is invalid.
pub(super) fn parse(text: &str, units: Units) -> ImageResult<Option<ClipPath>> {
    if let Some((id, "")) = crate::svg_reference::leading_url(text) {
        return Ok(Some(ClipPath::Element(id.into())));
    }
    let mut failure = None;
    let found = cut(text, units, &mut failure);
    match failure {
        Some(error) => Err(error),
        None => Ok(found.map(|cut| ClipPath::Shape(Arc::new(cut)))),
    }
}

/// A shape and a box in any order, or one of them.
fn cut(text: &str, units: Units, failure: &mut Option<String>) -> Option<Cut> {
    let mut text = if text.contains("/*") { crate::css::without_comments(text) } else { text.to_owned() };
    // The end of the value closes its functions.
    let (opened, closed) = (text.matches('(').count(), text.matches(')').count());
    text.extend(std::iter::repeat_n(')', opened.saturating_sub(closed)));
    let (mut shape, mut area) = (None, None);
    let mut rest = text.trim();
    while !rest.is_empty() {
        let end = rest.find(|c: char| c.is_ascii_whitespace() || c == '(').unwrap_or(rest.len());
        let name = rest[..end].to_ascii_lowercase();
        if let Some(tail) = rest[end..].strip_prefix('(') {
            let end = length::closing(tail)?;
            if shape.replace(function(&name, &tail[..end], units, failure)?).is_some() {
                return None;
            }
            rest = &tail[end + 1..];
        } else {
            let next = match name.as_str() {
                "fill-box" | "content-box" | "padding-box" => Area::Fill,
                "stroke-box" | "border-box" | "margin-box" => Area::Stroke,
                "view-box" => Area::View,
                _ => return None,
            };
            if area.replace(next).is_some() {
                return None;
            }
            rest = &rest[end..];
        }
        rest = rest.trim_start();
    }
    (shape.is_some() || area.is_some()).then_some(Cut { shape, area: area.unwrap_or(Area::Stroke) })
}

impl Offset {
    fn resolve(&self, size: f64) -> ImageResult<f64> {
        let length = self.length.resolve(size)?;
        Ok(self.part * size + if self.back { -length } else { length })
    }
}

fn resolve(place: &Place, (width, height): Point) -> ImageResult<Point> {
    Ok((place[0].resolve(width)?, place[1].resolve(height)?))
}

/// Path data with absolute commands.
struct Trace(String);

impl Trace {
    fn add(&mut self, command: char, values: &[f64]) {
        self.0.push(command);
        for value in values {
            // Path data has no larger numbers.
            self.0.push_str(&format!("{} ", value.clamp(-1e7, 1e7)));
        }
    }

    fn arc(&mut self, radii: Point, end: Point) {
        self.add('A', &[radii.0, radii.1, 0., 0., 1., end.0, end.1]);
    }
}

impl Basic {
    fn even_odd(&self) -> bool {
        matches!(self, Self::Polygon { even_odd: true, .. } | Self::Path { even_odd: true, .. } | Self::Commands { even_odd: true, .. })
    }

    /// The outline as path data, from the corner of a box of the given size.
    fn outline(&self, size: Point) -> ImageResult<std::borrow::Cow<'_, str>> {
        let mut out = Trace(String::new());
        match self {
            Self::Path { data, .. } => return Ok(data.into()),
            Self::Rect { edges, radii } => rectangle(edges.place(size)?, radii.as_ref(), size, &mut out)?,
            Self::Ellipse { circle, radii, center } => {
                let center = resolve(center, size)?;
                let (rx, ry) = extent(*circle, radii, center, size)?;
                out.add('M', &[center.0 - rx, center.1]);
                out.arc((rx, ry), (center.0 + rx, center.1));
                out.arc((rx, ry), (center.0 - rx, center.1));
                out.add('Z', &[]);
            }
            Self::Polygon { round, points, .. } => {
                let points: Vec<Point> = points.iter().map(|[x, y]| Ok((x.resolve(size.0)?, y.resolve(size.1)?))).collect::<ImageResult<_>>()?;
                polygon(&points, round.resolve(0.)?, &mut out);
            }
            Self::Commands { start, commands, .. } => trace(resolve(start, size)?, commands, size, &mut out)?,
        }
        Ok(out.0.into())
    }
}

impl Edges {
    /// The left, top, right and bottom sides.
    fn place(&self, (width, height): Point) -> ImageResult<[f64; 4]> {
        Ok(match self {
            Self::Inset([top, right, bottom, left]) => {
                // Sides that would pass each other meet in the same proportion.
                let meet = |a: f64, b: f64, size: f64| if a + b > size && a + b > 0. { (a * size / (a + b), b * size / (a + b)) } else { (a, b) };
                let (top, bottom) = meet(top.resolve(height)?, bottom.resolve(height)?, height);
                let (left, right) = meet(left.resolve(width)?, right.resolve(width)?, width);
                [left, top, width - right, height - bottom]
            }
            Self::Rect([top, right, bottom, left]) => {
                let side = |side: &Option<Length>, size: f64, auto: f64| side.as_ref().map_or(Ok(auto), |side| side.resolve(size));
                let (top, left) = (side(top, height, 0.)?, side(left, width, 0.)?);
                [left, top, side(right, width, width)?.max(left), side(bottom, height, height)?.max(top)]
            }
            Self::Size([x, y, w, h]) => {
                let (x, y) = (x.resolve(width)?, y.resolve(height)?);
                [x, y, x + w.resolve(width)?, y + h.resolve(height)?]
            }
        })
    }
}

fn rectangle([left, top, right, bottom]: [f64; 4], radii: Option<&[[Length; 4]; 2]>, size: Point, out: &mut Trace) -> ImageResult<()> {
    let mut corners = [(0., 0.); 4];
    if let Some([horizontal, vertical]) = radii {
        for (corner, (h, v)) in corners.iter_mut().zip(horizontal.iter().zip(vertical)) {
            *corner = (h.resolve(size.0)?, v.resolve(size.1)?);
        }
    }
    // Curves that would overlap shrink together.
    // https://www.w3.org/TR/css-backgrounds-3/#corner-overlap
    let [a, b, c, d] = corners;
    let (width, height) = (right - left, bottom - top);
    let fit = |sum: f64, side: f64| if sum > side { side / sum } else { 1. };
    let factor = fit(a.0 + b.0, width).min(fit(d.0 + c.0, width)).min(fit(a.1 + d.1, height)).min(fit(b.1 + c.1, height));
    let [a, b, c, d] = corners.map(|(h, v)| (h * factor, v * factor));
    out.add('M', &[left + a.0, top]);
    out.add('L', &[right - b.0, top]);
    out.arc(b, (right, top + b.1));
    out.add('L', &[right, bottom - c.1]);
    out.arc(c, (right - c.0, bottom));
    out.add('L', &[left + d.0, bottom]);
    out.arc(d, (left, bottom - d.1));
    out.add('L', &[left, top + a.1]);
    out.arc(a, (left + a.0, top));
    out.add('Z', &[]);
    Ok(())
}

/// The radii around a center.
/// https://www.w3.org/TR/css-images-3/#radial-size
fn extent(circle: bool, radii: &[Radius; 2], (x, y): Point, (width, height): Point) -> ImageResult<Point> {
    // Distances to the sides, which have no ends.
    let sides = |far: bool| {
        let pick = |at: f64, size: f64| {
            let (a, b) = (at.abs(), (size - at).abs());
            if far { a.max(b) } else { a.min(b) }
        };
        (pick(x, width), pick(y, height))
    };
    let one = |radius: &Radius, side: fn(Point) -> f64, reference: f64| match radius {
        Radius::Length(length) => length.resolve(reference),
        Radius::Extent { far, corner } => {
            let (dx, dy) = sides(*far);
            Ok(match (circle, corner) {
                (true, true) => dx.hypot(dy),
                (true, false) => if *far { dx.max(dy) } else { dx.min(dy) },
                // The corner is as far as both sides, so that an ellipse with
                // the proportions of the sides reaches it at this factor.
                (false, true) => side((dx, dy)) * 2f64.sqrt(),
                (false, false) => side((dx, dy)),
            })
        }
    };
    if circle {
        let radius = one(&radii[0], |sides| sides.0, diagonal((width, height)))?;
        return Ok((radius, radius));
    }
    Ok((one(&radii[0], |sides| sides.0, width)?, one(&radii[1], |sides| sides.1, height)?))
}

/// The size of a box without a direction.
fn diagonal((width, height): Point) -> f64 {
    width.hypot(height) / 2f64.sqrt()
}

fn polygon(points: &[Point], radius: f64, out: &mut Trace) {
    let count = points.len();
    for (at, &(x, y)) in points.iter().enumerate() {
        let start = if at == 0 { 'M' } else { 'L' };
        let away = |other: Point| {
            let (dx, dy) = (other.0 - x, other.1 - y);
            let length = dx.hypot(dy);
            (dx / length, dy / length, length)
        };
        let (before, after) = (away(points[(at + count - 1) % count]), away(points[(at + 1) % count]));
        let (cross, dot) = (before.0 * after.1 - before.1 * after.0, before.0 * after.0 + before.1 * after.1);
        // Half of the angle between both sides.
        let slope = (cross.abs().atan2(dot) / 2.).tan();
        // The curve takes no more than half of a side.
        let reach = (radius / slope).min(before.2 / 2.).min(after.2 / 2.);
        if radius == 0. || !(reach > 0. && slope > 0. && slope.is_finite()) {
            out.add(start, &[x, y]);
            continue;
        }
        let radius = reach * slope;
        out.add(start, &[x + before.0 * reach, y + before.1 * reach]);
        out.add('A', &[radius, radius, 0., 0., if cross < 0. { 1. } else { 0. }, x + after.0 * reach, y + after.1 * reach]);
    }
    out.add('Z', &[]);
}

/// https://www.w3.org/TR/css-shapes-1/#shape-function
fn trace(start: Point, commands: &[Command], size: Point, out: &mut Trace) -> ImageResult<()> {
    let (mut first, mut at) = (start, start);
    out.add('M', &[at.0, at.1]);
    for command in commands {
        let end = |end: &End| -> ImageResult<Point> {
            let place = resolve(&end.place, size)?;
            Ok(if end.by { (at.0 + place.0, at.1 + place.1) } else { place })
        };
        let control = |control: &Control, end: Point| -> ImageResult<Point> {
            let place = resolve(&control.place, size)?;
            let origin = match control.origin {
                Origin::Start => at,
                Origin::End => end,
                Origin::Box => (0., 0.),
            };
            Ok((origin.0 + place.0, origin.1 + place.1))
        };
        at = match command {
            Command::Move(to) => {
                first = end(to)?;
                out.add('M', &[first.0, first.1]);
                first
            }
            Command::Line(to) => {
                let to = end(to)?;
                out.add('L', &[to.0, to.1]);
                to
            }
            Command::Along { axis, by, offset } => {
                let offset = offset.resolve([size.0, size.1][*axis])?;
                let mut to = [at.0, at.1];
                to[*axis] = if *by { to[*axis] + offset } else { offset };
                out.add('L', &to);
                (to[0], to[1])
            }
            Command::Curve(to, one, other) => {
                let to = end(to)?;
                let one = control(one, to)?;
                match other {
                    Some(other) => {
                        let other = control(other, to)?;
                        out.add('C', &[one.0, one.1, other.0, other.1, to.0, to.1]);
                    }
                    None => out.add('Q', &[one.0, one.1, to.0, to.1]),
                }
                to
            }
            Command::Smooth(to, other) => {
                let to = end(to)?;
                match other {
                    Some(other) => {
                        let other = control(other, to)?;
                        out.add('S', &[other.0, other.1, to.0, to.1]);
                    }
                    None => out.add('T', &[to.0, to.1]),
                }
                to
            }
            Command::Arc { end: to, radii, one, clockwise, large, degrees } => {
                let to = end(to)?;
                let reference = if *one { (diagonal(size), diagonal(size)) } else { size };
                let (rx, ry) = (radii[0].resolve(reference.0)?, radii[1].resolve(reference.1)?);
                out.add('A', &[rx, ry, *degrees, f64::from(u8::from(*large)), f64::from(u8::from(*clockwise)), to.0, to.1]);
                to
            }
            Command::Close => {
                out.add('Z', &[]);
                first
            }
        };
    }
    out.add('Z', &[]);
    Ok(())
}

impl Renderer<'_> {
    /// The box of an element with its stroke.
    pub(super) fn stroke_bounds(&mut self, index: usize, style: &Style, device: Matrix, visited: &mut Vec<usize>, size: Option<UseSize>) -> ImageResult<Option<Bounds>> {
        // The caller may be measuring other parts.
        let parts = self.boxes.replace(measure::Boxes::stroke());
        let bounds = self.bounds_body(index, style, Matrix::ID, device, visited, size);
        self.boxes = parts;
        bounds
    }

    /// The clip of an element, whose object bounding box is `bounds`.
    pub(super) fn clip_of(&mut self, index: usize, style: &Style, bounds: Option<Bounds>, matrix: Matrix, size: Option<UseSize>) -> ImageResult<Option<Clip>> {
        let cut = match &style.clip {
            None => return Ok(None),
            Some(ClipPath::Element(id)) => return self.clip_reference(id, bounds, matrix),
            Some(ClipPath::Shape(cut)) => cut,
        };
        // The outermost element is a CSS box, whose pixels have the size of
        // those around the drawing.
        let (corner, size, matrix) = if index == 0 {
            ((0., 0.), self.root.1, self.origin.multiply(self.root.0)?)
        } else if cut.area == Area::View {
            ((0., 0.), self.viewport, matrix)
        } else {
            let bounds = if cut.area == Area::Stroke { self.stroke_bounds(index, style, matrix, &mut vec![index], size)? } else { bounds };
            let Some(bounds) = bounds else { return Ok(Some(Clip::Empty)) };
            ((bounds.left, bounds.top), (bounds.right - bounds.left, bounds.bottom - bounds.top), matrix)
        };
        let matrix = matrix.multiply(Matrix([1., 0., 0., 1., corner.0, corner.1]))?;
        let (data, even_odd) = match &cut.shape {
            Some(shape) => (shape.outline(size)?, shape.even_odd()),
            None => (format!("M0 0H{}V{}H0Z", size.0, size.1).into(), false),
        };
        let path = parse_path(&data, matrix, &mut self.work)?;
        Ok(Some(Clip::geometry(&path, matrix, even_odd, &mut self.work)?))
    }
}
