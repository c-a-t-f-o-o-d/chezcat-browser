//! CSS transforms of SVG elements with their origin and reference box.
//! https://www.w3.org/TR/css-transforms-1/
use super::*;

#[derive(Clone, Default)]
pub(super) struct Transform {
    /// The computed property. None leaves the presentation attribute in place.
    list: Option<Arc<str>>,
    origin: Option<Arc<str>>,
    area: Area,
}

/// The box of an element that its transform refers to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Area {
    #[default]
    View,
    Fill,
    Stroke,
}

use length::Units;

pub(super) fn angle(text: &str, units: Units) -> Option<f64> {
    let factor = |unit: &str| Some(match unit {
        "deg" => 1f64.to_radians(),
        "grad" => 0.9f64.to_radians(),
        "rad" => 1.,
        "turn" => std::f64::consts::TAU,
        _ => return None,
    });
    if text.contains('(') {
        let math = length::calculation(text, crate::css::Percentages::Invalid, Some(units)).ok()??;
        return (math.kind() == crate::css::MathKind::ANGLE).then(|| length::finite(&math).to_radians());
    }
    let number = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let value = presentation::number(number).ok()??;
    match text[number.len()..].to_ascii_lowercase().as_str() {
        "" => (value == 0.).then_some(0.),
        "deg" => Some(value.to_radians()),
        unit => factor(unit).map(|factor| value * factor),
    }
}

/// A CSS length. Only zero may omit its unit.
pub(super) fn distance(text: &str, reference: f64, units: Units) -> ImageResult<Option<f64>> {
    length::parse(text, true, units)?.map(|value| value.resolve(reference)).transpose()
}

fn css_list(text: &str, (width, height): Point, units: Units) -> ImageResult<Option<Matrix>> {
    if text.eq_ignore_ascii_case("none") {
        return Ok(Some(Matrix::ID));
    }
    let mut rest = text.trim();
    let mut out = Matrix::ID;
    let mut count = 0;
    while !rest.is_empty() {
        count += 1;
        if count > 64 {
            return Err("SVG transform-list limit reached.".into());
        }
        let Some((name, tail)) = rest.split_once('(') else {
            return Ok(None);
        };
        // The end of the value closes its last function.
        let end = length::closing(tail).unwrap_or(tail.len());
        let body = &tail[..end];
        rest = tail[end..].strip_prefix(')').unwrap_or("").trim_start();
        let name = name.to_ascii_lowercase();
        let parts: Vec<&str> = length::pieces(body, |c| c == ',').map(str::trim).collect();
        let numbers = || -> Option<Vec<f64>> { parts.iter().map(|part| presentation::number_with(part, Some(units)).ok()?).collect() };
        let ratios = || -> Option<Vec<f64>> {
            parts.iter().map(|part| presentation::ratio(part, Some(units)).ok()?).collect()
        };
        let angles = || -> Option<Vec<f64>> { parts.iter().map(|part| angle(part, units)).collect() };
        let scale = |x: f64, y: f64| Some(Matrix([x, 0., 0., y, 0., 0.]));
        let shift = |x: Option<f64>, y: Option<f64>| Some(Matrix([1., 0., 0., 1., x?, y?]));
        let skew = |x: f64, y: f64| Some(Matrix([1., y.tan(), x.tan(), 1., 0., 0.]));
        let x = |part: &str| distance(part, width, units);
        let y = |part: &str| distance(part, height, units);
        // Depth has no effect without perspective, so flat 3D forms apply.
        let next = match (name.as_str(), parts.as_slice()) {
            ("matrix", _) => numbers().and_then(|v| <[f64; 6]>::try_from(v).ok()).map(Matrix),
            ("translate" | "translatex", [a]) => shift(x(a)?, Some(0.)),
            ("translatey", [a]) => shift(Some(0.), y(a)?),
            ("translate", [a, b]) => shift(x(a)?, y(b)?),
            ("translate3d", [a, b, c]) => distance(c, 0., units)?.and_then(|_| shift(x(a).ok()?, y(b).ok()?)),
            ("translatez", [a]) => distance(a, 0., units)?.map(|_| Matrix::ID),
            ("scale" | "scalex" | "scaley" | "scalez" | "scale3d", _) => match (name.as_str(), ratios().as_deref()) {
                ("scale", Some([a])) => scale(*a, *a),
                ("scale", Some([a, b])) | ("scale3d", Some([a, b, _])) => scale(*a, *b),
                ("scalex", Some([a])) => scale(*a, 1.),
                ("scaley", Some([a])) => scale(1., *a),
                ("scalez", Some([_])) => Some(Matrix::ID),
                _ => None,
            },
            ("rotate" | "rotatez" | "skew" | "skewx" | "skewy", _) => match (name.as_str(), angles().as_deref()) {
                ("rotate" | "rotatez", Some([a])) => {
                    let (s, c) = a.sin_cos();
                    Some(Matrix([c, s, -s, c, 0., 0.]))
                }
                ("skew" | "skewx", Some([a])) => skew(*a, 0.),
                ("skew", Some([a, b])) => skew(*a, *b),
                ("skewy", Some([a])) => skew(0., *a),
                _ => None,
            },
            ("rotatex" | "rotatey" | "rotate3d" | "matrix3d" | "perspective", _) => {
                return Err("SVG three-dimensional transforms are not implemented.".into());
            }
            _ => None,
        };
        let Some(next) = next else {
            return Ok(None);
        };
        out = out.multiply(next)?;
    }
    Ok((count > 0).then_some(out))
}

/// The origin relative to a reference box of the given size.
fn origin(text: &str, (width, height): Point, units: Units) -> ImageResult<Option<Point>> {
    let parts: Vec<&str> = length::pieces(text, |c| c.is_ascii_whitespace()).filter(|part| !part.is_empty()).collect();
    let (mut x, mut y) = match parts.as_slice() {
        [a] if matches!(a.to_ascii_lowercase().as_str(), "top" | "bottom") => ("center", *a),
        [a] => (*a, "center"),
        [a, b] => (*a, *b),
        [a, b, z] if presentation::length(z, 0., units)?.is_some() => (*a, *b),
        _ => return Ok(None),
    };
    let vertical = |text: &str| matches!(text.to_ascii_lowercase().as_str(), "top" | "bottom");
    let horizontal = |text: &str| matches!(text.to_ascii_lowercase().as_str(), "left" | "right");
    if vertical(x) || horizontal(y) {
        std::mem::swap(&mut x, &mut y);
    }
    if vertical(x) || horizontal(y) {
        return Ok(None);
    }
    let axis = |text: &str, size: f64| match text.to_ascii_lowercase().as_str() {
        "left" | "top" => Ok(Some(0.)),
        "center" => Ok(Some(size / 2.)),
        "right" | "bottom" => Ok(Some(size)),
        _ => presentation::length(text, size, units),
    };
    Ok(axis(x, width)?.zip(axis(y, height)?))
}

impl Transform {
    pub(super) fn copy(&mut self, from: &Self, key: &str) {
        match key {
            "transform" => self.list = Some(from.list.clone().unwrap_or_else(|| "none".into())),
            "transform-origin" => self.origin = from.origin.clone(),
            _ => self.area = from.area,
        }
    }

    /// Apply one CSS declaration. None is another property.
    pub(super) fn apply(&mut self, key: &str, value: &str, units: Units) -> Option<ImageResult<bool>> {
        let keep = |target: &mut Option<Arc<str>>, valid: ImageResult<bool>| {
            if matches!(valid, Ok(true)) {
                *target = Some(value.into());
            }
            valid
        };
        // Percentages are resolved with the element's reference box.
        Some(match key {
            "transform" => keep(&mut self.list, css_list(value, (0., 0.), units).map(|list| list.is_some())),
            "transform-origin" => keep(&mut self.origin, origin(value, (0., 0.), units).map(|point| point.is_some())),
            "transform-box" => match value.to_ascii_lowercase().as_str() {
                "view-box" => { self.area = Area::View; Ok(true) }
                "fill-box" | "content-box" => { self.area = Area::Fill; Ok(true) }
                "stroke-box" | "border-box" => { self.area = Area::Stroke; Ok(true) }
                _ => Ok(false),
            },
            _ => return None,
        })
    }

    /// The matrix for a reference box. `default` is the initial origin.
    pub(super) fn matrix(&self, attribute: Option<&str>, corner: Point, size: Point, default: &str, units: Units) -> ImageResult<Matrix> {
        let list = match &self.list {
            Some(list) => css_list(list, size, units)?.unwrap_or(Matrix::ID),
            None => transform(attribute)?,
        };
        let (x, y) = origin(self.origin.as_deref().unwrap_or(default), size, units)?.unwrap_or((0., 0.));
        let (x, y) = (corner.0 + x, corner.1 + y);
        if x == 0. && y == 0. {
            return Ok(list);
        }
        Matrix([1., 0., 0., 1., x, y]).multiply(list)?.multiply(Matrix([1., 0., 0., 1., -x, -y]))
    }
}

impl Renderer<'_> {
    /// The transform that places an element in its parent. `visited` lists the
    /// elements whose boxes are already being measured.
    pub(super) fn placement(&mut self, index: usize, style: &Style, device: Matrix, visited: &mut Vec<usize>, size: Option<UseSize>) -> ImageResult<Matrix> {
        let own = self.own_placement(index, style, device, visited, size)?;
        // Motion applies on top of the element's own transform.
        self.motions.get(&index).map_or(Ok(own), |motion| motion.multiply(own))
    }

    /// Whether a gradient or pattern has a transform of its own, as a property
    /// or by its attribute.
    pub(super) fn has_transform(&self, index: usize, attribute: &str) -> bool {
        self.styles[index].transform.list.is_some() || self.nodes[index].attr(attribute).is_some()
    }

    /// The transform of a gradient or pattern, which can come from a template.
    /// The size is that of the box that its units refer to.
    /// https://www.w3.org/TR/css-transforms-1/#transform-box
    pub(super) fn server_transform(&self, index: Option<usize>, attribute: &str, size: Point) -> ImageResult<Matrix> {
        let Some(index) = index else { return Ok(Matrix::ID) };
        let style = &self.styles[index];
        style.transform.matrix(self.nodes[index].attr(attribute), (0., 0.), size, "0 0", style.units())
    }

    fn own_placement(&mut self, index: usize, style: &Style, device: Matrix, visited: &mut Vec<usize>, size: Option<UseSize>) -> ImageResult<Matrix> {
        let attribute = self.nodes[index].attr("transform");
        if style.transform.list.is_none() && (style.transform.origin.is_none() || attribute.is_none()) {
            return transform(attribute);
        }
        let mut corner = (0., 0.);
        let mut reference = self.viewport;
        if style.transform.area != Area::View {
            reference = (0., 0.);
            visited.push(index);
            let bounds = if style.transform.area == Area::Stroke {
                self.stroke_bounds(index, style, device, visited, size)?
            } else {
                // The caller may be measuring other parts.
                let parts = self.boxes.take();
                let bounds = self.bounds_body(index, style, Matrix::ID, device, visited, size);
                self.boxes = parts;
                bounds?
            };
            visited.pop();
            if let Some(bounds) = bounds {
                corner = (bounds.left, bounds.top);
                reference = (bounds.right - bounds.left, bounds.bottom - bounds.top);
            }
        }
        style.transform.matrix(self.nodes[index].attr("transform"), corner, reference, "0 0", style.units())
    }
}
