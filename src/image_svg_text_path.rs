//! Text along a path or basic shape.
//! https://www.w3.org/TR/SVG2/text.html#TextPathElement
use super::text::{Character, Span};
use super::text_style::Anchor;
use super::*;
use std::ops::Range;

/// The characters of one textPath element and the line that they follow.
pub(super) struct Track {
    pub(super) range: Range<usize>,
    /// Vertices with their distance from the start. A new subpath repeats it.
    points: Vec<(Point, f64)>,
    length: f64,
    offset: f64,
    /// A single closed subpath continues past its start.
    closed: bool,
}

impl Track {
    /// Where text after the element continues.
    pub(super) fn end(&self) -> Point {
        self.points.last().map_or((0., 0.), |last| last.0)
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

    /// Move characters from a straight line onto the path. Their horizontal
    /// position is the distance and their vertical one leads away from it.
    pub(super) fn follow(&self, spans: &[Span], characters: &mut [Character]) {
        for character in &mut characters[self.range.clone()] {
            let middle = character.x + character.advance / 2.;
            let mut distance = self.offset + middle;
            let shown = if self.closed {
                let half = self.length / 2.;
                let allowed = match spans[character.span].style.text.anchor {
                    Anchor::Start => 0. ..=self.length,
                    Anchor::Middle => -half..=half,
                    Anchor::End => -self.length..=0.,
                };
                distance = distance.rem_euclid(self.length);
                allowed.contains(&middle)
            } else {
                (0. ..=self.length).contains(&distance)
            };
            let Some((point, (cos, sin))) = Some(distance).filter(|_| shown).and_then(|distance| self.locate(distance)) else {
                character.hidden = true;
                continue;
            };
            let (back, away) = (character.advance / 2., character.y);
            character.x = point.0 - cos * back - sin * away;
            character.y = point.1 - sin * back + cos * away;
            character.rotate += sin.atan2(cos).to_degrees();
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
        let mut length = 0.;
        let mut points: Vec<(Point, f64)> = Vec::new();
        self.work.tick(lines.iter().map(Vec::len).sum::<usize>())?;
        for line in lines {
            for (at, point) in line.into_iter().enumerate() {
                if let Some((last, _)) = points.last().filter(|_| at > 0) {
                    length += (point.0 - last.0).hypot(point.1 - last.1);
                }
                points.push((point, length));
            }
        }
        if length <= 0. {
            return Ok(None);
        }
        let start = node.attr("startOffset").unwrap_or("0").trim();
        let offset = presentation::length(start, length, (style.font_size, style.root_font_size))?.unwrap_or(0.);
        // The author's own length only scales offsets that are lengths.
        let offset = offset * scale.filter(|_| !start.ends_with('%')).map_or(1., |scale| length / scale);
        Ok(Some(Track { range: 0..0, points, length, offset, closed }))
    }
}
