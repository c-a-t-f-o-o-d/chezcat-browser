//! Text along a path or basic shape.
//! https://www.w3.org/TR/SVG2/text.html#TextPathElement
use super::text::{Character, Span};
use super::text_style::Anchor;
use super::*;
use std::ops::Range;

/// A flattened path that is measured from its start.
pub(super) struct Line {
    /// Vertices with their distance from the start. A new subpath repeats it.
    points: Vec<(Point, f64)>,
    length: f64,
}

/// The characters of one textPath element and the line that they follow.
pub(super) struct Track {
    pub(super) range: Range<usize>,
    line: Line,
    offset: f64,
    /// A single closed subpath continues past its start.
    closed: bool,
}

impl Line {
    /// None if the path has no points.
    pub(super) fn new(path: Path, work: &mut Work<'_>) -> ImageResult<Option<Self>> {
        let lines = path.into_iter().map(|contour| {
            let mut points = contour.points;
            if contour.closed {
                points.extend(points.first().copied());
            }
            points
        }).collect();
        let line = Self::measured(lines, work)?;
        Ok((!line.points.is_empty()).then_some(line))
    }

    fn measured(lines: Vec<Vec<Point>>, work: &mut Work<'_>) -> ImageResult<Self> {
        let mut length = 0.;
        let mut points: Vec<(Point, f64)> = Vec::new();
        work.tick(lines.iter().map(Vec::len).sum::<usize>())?;
        for line in lines {
            for (at, point) in line.into_iter().enumerate() {
                if let Some((last, _)) = points.last().filter(|_| at > 0) {
                    length += (point.0 - last.0).hypot(point.1 - last.1);
                }
                points.push((point, length));
            }
        }
        Ok(Self { points, length })
    }

    pub(super) fn length(&self) -> f64 { self.length }

    /// The point and direction at a distance, also for a path without length.
    pub(super) fn at(&self, distance: f64) -> (Point, Point) {
        if self.length > 0. {
            if let Some(found) = self.locate(distance) { return found; }
        }
        (self.points[0].0, (1., 0.))
    }

    /// The distances of points in the order of the path. Without points, all
    /// vertices count.
    pub(super) fn distances(&self, points: impl Iterator<Item = Point>) -> Vec<f64> {
        let mut from = 0;
        let found: Vec<f64> = points.filter_map(|point| {
            let at = from + self.points[from..].iter().position(|(vertex, _)| *vertex == point)?;
            // A zero-length segment ends at the same vertex.
            from = at;
            Some(self.points[at].1)
        }).collect();
        if found.is_empty() { self.points.iter().map(|(_, distance)| *distance).collect() } else { found }
    }

    /// The point and direction at a distance from the start.
    fn locate(&self, distance: f64) -> Option<(Point, Point)> {
        let after = self.points.partition_point(|(_, at)| *at < distance).clamp(1, self.points.len() - 1);
        // Skip segments without a length, which have no direction.
        let next = (after..self.points.len()).find(|&at| self.points[at].1 > self.points[at - 1].1)
            .or_else(|| (1..after).rev().find(|&at| self.points[at].1 > self.points[at - 1].1))?;
        let ((from, start), (to, end)) = (self.points[next - 1], self.points[next]);
        let step = end - start;
        let direction = ((to.0 - from.0) / step, (to.1 - from.1) / step);
        let along = distance - start;
        Some(((from.0 + direction.0 * along, from.1 + direction.1 * along), direction))
    }
}

impl Track {
    /// Where text after the element continues.
    pub(super) fn end(&self) -> Point {
        self.line.points.last().map_or((0., 0.), |last| last.0)
    }

    /// Move characters from a straight line onto the path. Their horizontal
    /// position is the distance and their vertical one leads away from it.
    pub(super) fn follow(&self, spans: &[Span], characters: &mut [Character]) {
        for character in &mut characters[self.range.clone()] {
            let middle = character.x + character.advance / 2.;
            let mut distance = self.offset + middle;
            let length = self.line.length;
            let shown = if self.closed {
                let half = length / 2.;
                let allowed = match spans[character.span].style.text.anchor {
                    Anchor::Start => 0. ..=length,
                    Anchor::Middle => -half..=half,
                    Anchor::End => -length..=0.,
                };
                distance = distance.rem_euclid(length);
                allowed.contains(&middle)
            } else {
                (0. ..=length).contains(&distance)
            };
            let Some((point, (cos, sin))) = Some(distance).filter(|_| shown).and_then(|distance| self.line.locate(distance)) else {
                character.hidden = true;
                continue;
            };
            let (back, away) = (character.advance / 2., character.y);
            character.x = point.0 - cos * back - sin * away;
            character.y = point.1 - sin * back + cos * away;
            character.rotate += sin.atan2(cos).to_degrees();
        }
        // The rest of a ligature goes with its first character.
        let mut last = false;
        for character in &mut characters[self.range.clone()] {
            if character.attached && character.empty { character.hidden = last; }
            last = character.hidden;
        }
    }
}

impl Renderer<'_> {
    /// The line of a textPath element. None does not render the element.
    pub(super) fn track(&mut self, index: usize, style: &Style, matrix: Matrix) -> ImageResult<Option<Track>> {
        let node = &self.nodes[index];
        let mut scale = None;
        let path = match node.attr("path").filter(|path| !path.trim().is_empty()) {
            Some(path) => parse_path(path, matrix, &mut self.work)?,
            None => {
                let href = node.attr("href").or_else(|| node.attr("xlink:href")).unwrap_or("");
                let target = crate::svg_reference::fragment(href).and_then(|id| self.ids.get(id)).copied();
                let Some(target) = target.filter(|&at| {
                    matches!(self.nodes[at].name.as_str(), "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon")
                }) else {
                    return Ok(None);
                };
                let shape_style = self.styles[target].clone();
                let place = self.placement(target, &shape_style, matrix, &mut Vec::new(), None)?;
                let mut path = shape(&self.nodes[target], &shape_style, matrix.multiply(place)?, self.viewport, &mut self.work)?;
                for point in path.iter_mut().flat_map(|contour| &mut contour.points) {
                    *point = place.point(*point);
                }
                scale = self.nodes[target].attr("pathLength").and_then(|text| presentation::number(text.trim()).ok()?).filter(|length| *length > 0.);
                path
            }
        };
        let node = &self.nodes[index];
        let right = node.attr("side").is_some_and(|side| side.trim() == "right");
        let closed = path.len() == 1 && path[0].closed;
        let mut lines: Vec<Vec<Point>> = path.into_iter().map(|contour| {
            let mut points = contour.points;
            if contour.closed {
                points.extend(points.first().copied());
            }
            points
        }).collect();
        if right {
            lines.reverse();
            lines.iter_mut().for_each(|line| line.reverse());
        }
        let line = Line::measured(lines, &mut self.work)?;
        let length = line.length;
        if length <= 0. {
            return Ok(None);
        }
        let start = node.attr("startOffset").unwrap_or("0").trim();
        let offset = presentation::length(start, length, style.units())?.unwrap_or(0.);
        // The author's own length only scales offsets that are lengths.
        let offset = offset * scale.filter(|_| !start.ends_with('%')).map_or(1., |scale| length / scale);
        Ok(Some(Track { range: 0..0, line, offset, closed }))
    }
}
