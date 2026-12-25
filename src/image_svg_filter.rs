//! Filter effects: property values, regions and primitive graphs.
//! https://www.w3.org/TR/filter-effects-1/
use super::*;
#[path = "image_svg_filter_light.rs"]
mod light;
#[path = "image_svg_filter_pixels.rs"]
mod pixels;
use light::{Lighting, Source, Turbulence};
use pixels::{Area, Canvas, Color, Edge, Image, Kernel, Operator, Transfer};

const MAX_PRIMITIVES: usize = 256;
const MAX_TABLE: usize = 256;
const MAX_KERNEL: usize = 1024;

/// One entry of the filter property.
pub(super) enum Step {
    Reference(Arc<str>),
    /// A deviation in user units.
    Blur(f64),
    /// Offset, deviation and color. None is the current color.
    Shadow { offset: Point, deviation: f64, color: Option<u32> },
    /// A color matrix or one transfer function for all color channels.
    Matrix([f32; 20]),
    Color(Transfer),
    Opacity(f32),
}

/// Filter properties that belong to primitives.
#[derive(Clone)]
pub(super) struct Properties {
    /// color-interpolation-filters. True is linearRGB.
    linear: bool,
    /// None is the current color.
    flood: Option<u32>,
    flood_alpha: f64,
    light: Option<u32>,
}
impl Default for Properties {
    fn default() -> Self {
        Self { linear: true, flood: Some(0xff00_0000), flood_alpha: 1., light: Some(0xffff_ffff) }
    }
}
impl Properties {
    pub(super) fn child(&self) -> Self {
        Self { linear: self.linear, ..Self::default() }
    }
    pub(super) fn copy(&mut self, from: &Self, key: &str) {
        match key {
            "color-interpolation-filters" => self.linear = from.linear,
            "flood-color" => self.flood = from.flood,
            "flood-opacity" => self.flood_alpha = from.flood_alpha,
            _ => self.light = from.light,
        }
    }
    /// Apply one declaration. None is another property.
    pub(super) fn apply(&mut self, key: &str, value: &str) -> Option<ImageResult<bool>> {
        fn set<T>(target: &mut T, value: ImageResult<Option<T>>) -> ImageResult<bool> {
            Ok(value?.map(|value| *target = value).is_some())
        }
        let color = || {
            if value.eq_ignore_ascii_case("currentcolor") { Ok(Some(None)) } else { presentation::color(value).map(|color| color.map(Some)) }
        };
        Some(match key {
            "color-interpolation-filters" => set(&mut self.linear, Ok(match value.to_ascii_lowercase().as_str() {
                "linearrgb" | "auto" => Some(true),
                "srgb" => Some(false),
                _ => None,
            })),
            "flood-color" => set(&mut self.flood, color()),
            "flood-opacity" => set(&mut self.flood_alpha, presentation::alpha(value, None)),
            "lighting-color" => set(&mut self.light, color()),
            _ => return None,
        })
    }
}

fn saturate(s: f32) -> [f32; 20] {
    [
        0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s, 0., 0.,
        0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s, 0., 0.,
        0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s, 0., 0.,
        0., 0., 0., 1., 0.,
    ]
}
fn hue_rotate(angle: f64) -> [f32; 20] {
    let (s, c) = angle.sin_cos();
    let (s, c) = (s as f32, c as f32);
    [
        0.213 + c * 0.787 - s * 0.213, 0.715 - c * 0.715 - s * 0.715, 0.072 - c * 0.072 + s * 0.928, 0., 0.,
        0.213 - c * 0.213 + s * 0.143, 0.715 + c * 0.285 + s * 0.140, 0.072 - c * 0.072 - s * 0.283, 0., 0.,
        0.213 - c * 0.213 - s * 0.787, 0.715 - c * 0.715 + s * 0.715, 0.072 + c * 0.928 + s * 0.072, 0., 0.,
        0., 0., 0., 1., 0.,
    ]
}
fn sepia(amount: f32) -> [f32; 20] {
    let rest = 1. - amount;
    [
        0.393 + 0.607 * rest, 0.769 - 0.769 * rest, 0.189 - 0.189 * rest, 0., 0.,
        0.349 - 0.349 * rest, 0.686 + 0.314 * rest, 0.168 - 0.168 * rest, 0., 0.,
        0.272 - 0.272 * rest, 0.534 - 0.534 * rest, 0.131 + 0.869 * rest, 0., 0.,
        0., 0., 0., 1., 0.,
    ]
}

/// Split at spaces outside parentheses.
fn words(text: &str) -> Option<Vec<&str>> {
    let mut out = Vec::new();
    let (mut start, mut depth) = (None, 0usize);
    for (at, c) in text.char_indices() {
        if c.is_whitespace() && depth == 0 {
            if let Some(start) = start.take() {
                out.push(&text[start..at]);
            }
            continue;
        }
        start.get_or_insert(at);
        match c {
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                // Functions may follow each other without a space.
                if depth == 0 {
                    out.push(&text[start.take()?..=at]);
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    if let Some(start) = start {
        out.push(&text[start..]);
    }
    Some(out)
}

/// Read the filter property. The inner None is the keyword none.
pub(super) fn parse(text: &str, units: length::Units) -> ImageResult<Option<Option<Arc<[Step]>>>> {
    if text.eq_ignore_ascii_case("none") {
        return Ok(Some(None));
    }
    let Some(items) = words(text) else {
        return Ok(None);
    };
    let mut steps = Vec::new();
    for item in items {
        let Some((name, body)) = item.strip_suffix(')').and_then(|item| item.split_once('(')) else {
            return Ok(None);
        };
        let (name, body) = (name.to_ascii_lowercase(), body.trim());
        if name == "url" {
            // A filter of another document is never requested. Like a missing
            // one it disables the list.
            let reference = format!("url({body})");
            let Some((id, "")) = crate::svg_reference::leading_url(&reference) else { return Ok(None) };
            steps.push(Step::Reference(id.into()));
            continue;
        }
        let amount = |limit: bool| -> ImageResult<Option<f32>> {
            let value = if body.is_empty() { Some(1.) } else { presentation::ratio(body, Some(units))? };
            // An expression is moved into the valid range.
            let value = value.map(|value| if body.contains('(') { value.max(0.) } else { value });
            Ok(value.filter(|value| *value >= 0.).map(|value| if limit { value.min(1.) } else { value } as f32))
        };
        let read = |text: &str| -> ImageResult<Option<length::Length>> {
            Ok(if text.contains('%') { None } else { length::parse(text, true, units)? })
        };
        let deviation = |value: length::Length| value.nonnegative().map(|value| value.resolve(0.)).transpose();
        let step = match name.as_str() {
            "blur" if body.is_empty() => Some(Step::Blur(0.)),
            "blur" => read(body)?.map_or(Ok(None), deviation)?.map(Step::Blur),
            "brightness" => amount(false)?.map(|value| Step::Color(Transfer::Linear(value, 0.))),
            "contrast" => amount(false)?.map(|value| Step::Color(Transfer::Linear(value, 0.5 - 0.5 * value))),
            "invert" => amount(true)?.map(|value| Step::Color(Transfer::Table(vec![value, 1. - value]))),
            "opacity" => amount(true)?.map(Step::Opacity),
            "grayscale" => amount(true)?.map(|value| Step::Matrix(saturate(1. - value))),
            "saturate" => amount(false)?.map(|value| Step::Matrix(saturate(value))),
            "sepia" => amount(true)?.map(|value| Step::Matrix(sepia(value))),
            "hue-rotate" if body.is_empty() => Some(Step::Matrix(hue_rotate(0.))),
            "hue-rotate" => transforms::angle(body, units).map(|angle| Step::Matrix(hue_rotate(angle))),
            "drop-shadow" => {
                let Some(parts) = words(body) else { return Ok(None) };
                let (mut lengths, mut color) = (Vec::new(), None);
                for part in parts {
                    if let Some(value) = read(part).ok().flatten() {
                        lengths.push(value);
                    } else if color.is_some() {
                        return Ok(None);
                    } else if part.eq_ignore_ascii_case("currentcolor") {
                        color = Some(None);
                    } else {
                        let Some(value) = presentation::color(part)? else { return Ok(None) };
                        color = Some(Some(value));
                    }
                }
                let ([x, y] | [x, y, _]) = lengths.as_slice() else { return Ok(None) };
                deviation(lengths.get(2).cloned().unwrap_or_default())?.map(|deviation| -> ImageResult<Step> {
                    Ok(Step::Shadow { offset: (x.resolve(0.)?, y.resolve(0.)?), deviation, color: color.flatten() })
                }).transpose()?
            }
            _ => None,
        };
        let Some(step) = step else { return Ok(None) };
        steps.push(step);
    }
    Ok((!steps.is_empty() && steps.len() <= 32).then(|| Some(steps.into())))
}

#[derive(Clone, Copy)]
enum Input {
    Source,
    Alpha,
    Empty,
    Result(usize),
}

enum Kind {
    Empty,
    Merge,
    Flood(Color),
    Offset(f64, f64),
    Blur(f64, f64, Edge),
    Matrix([f32; 20]),
    Transfer([Transfer; 4]),
    Composite(Operator),
    Blend(BlendMode),
    /// Radii, or None for an effect that is switched off.
    Morphology(Option<(usize, usize)>, bool),
    Tile,
    Turbulence(Turbulence),
    Displace((f64, f64), (usize, usize)),
    Convolve(Kernel),
    Light(Lighting),
    Shadow { offset: Point, deviation: Point, color: Color },
    /// An element that draws a primitive's picture, and its area.
    Picture(usize, Region),
    Layer(Vec<u32>),
}

struct Primitive {
    kind: Kind,
    inputs: Vec<Input>,
    area: Area,
    linear: bool,
}

/// A rectangle as left, top, width and height in user space.
type Region = [f64; 4];

/// How far a primitive can move color, in canvas pixels. None is unlimited.
fn reach(kind: &Kind) -> Option<f64> {
    Some(match kind {
        Kind::Offset(x, y) => x.abs().max(y.abs()) + 1.,
        Kind::Blur(x, y, _) => x.max(*y) * 3. + 3.,
        Kind::Shadow { offset, deviation, .. } => offset.0.abs().max(offset.1.abs()) + deviation.0.max(deviation.1) * 3. + 4.,
        Kind::Morphology(Some((x, y)), _) => *x.max(y) as f64,
        Kind::Displace((x, y), _) => x.abs().max(y.abs()) / 2. + 1.,
        Kind::Convolve(kernel) => kernel.columns.max(kernel.rows) as f64,
        Kind::Light(_) => 1.,
        Kind::Tile => return None,
        _ => 0.,
    })
}

/// The mapping from user space to the filter canvas before it is cropped.
#[derive(Clone, Copy)]
struct Space {
    matrix: Matrix,
    bounds: Option<Bounds>,
}

impl Space {
    fn area(&self, [x, y, width, height]: Region) -> Area {
        let (a, b) = (self.matrix.point((x, y)), self.matrix.point((x + width, y + height)));
        let edge = |value: f64| value.round().clamp(-1e9, 1e9) as i64;
        [edge(a.0.min(b.0)), edge(a.1.min(b.1)), edge(a.0.max(b.0)), edge(a.1.max(b.1))]
    }
    /// Read a rectangle whose units may be fractions of the object box.
    fn region(&self, node: &Node, object: bool, viewport: Point, default: Region, units: length::Units) -> ImageResult<Option<Region>> {
        let (origin, size, reference) = if object {
            let Some(Matrix([w, _, _, h, x, y])) = self.bounds.and_then(Bounds::units) else {
                return Ok(None);
            };
            ((x, y), (w, h), (1., 1.))
        } else {
            ((0., 0.), (1., 1.), viewport)
        };
        let read = |key: &str, reference: f64, map: &dyn Fn(f64) -> f64, default: f64| -> ImageResult<f64> {
            Ok(match node.attr(key) {
                Some(_) => number_attr(node, key, f64::NAN, reference, units).map(|value| if value.is_nan() { default } else { map(value) })?,
                None => default,
            })
        };
        Ok(Some([
            read("x", reference.0, &|x| origin.0 + x * size.0, default[0])?,
            read("y", reference.1, &|y| origin.1 + y * size.1, default[1])?,
            read("width", reference.0, &|w| w * size.0, default[2])?,
            read("height", reference.1, &|h| h * size.1, default[3])?,
        ]))
    }
}

fn numeric(node: &Node, key: &str, default: f64) -> ImageResult<f64> {
    Ok(match node.attr(key) {
        Some(text) => presentation::number(text.trim())?.unwrap_or(default),
        None => default,
    })
}
/// One or two numbers. The second defaults to the first.
fn pair(node: &Node, key: &str, default: f64) -> ImageResult<Point> {
    let values = node.attr(key).map_or(Ok(None), numbers)?;
    Ok(match values.as_deref() {
        Some([a]) => (*a, *a),
        Some([a, b]) => (*a, *b),
        _ => (default, default),
    })
}
/// A longer list of numbers. None is missing, invalid or too long.
fn list(text: Option<&str>, limit: usize) -> ImageResult<Option<Vec<f32>>> {
    let Some(text) = text else { return Ok(None) };
    let mut reader = Numbers::new(text);
    let mut out = Vec::new();
    while reader.more() {
        let Some(value) = reader.finite()? else { return Ok(None) };
        if out.len() >= limit {
            return Err("SVG filter list limit reached.".into());
        }
        out.push(value as f32);
    }
    Ok(Some(out))
}

fn edge_mode(node: &Node, default: Edge) -> Edge {
    match node.attr("edgeMode") {
        Some("none") => Edge::None,
        Some("duplicate") => Edge::Duplicate,
        Some("wrap") => Edge::Wrap,
        _ => default,
    }
}

impl Renderer<'_> {
    /// Paint an element through its filter. False leaves it to normal painting.
    pub(super) fn filtered(&mut self, index: usize, style: &Style, matrix: Matrix, pixels: &mut [u32], size: Option<UseSize>) -> ImageResult<bool> {
        let Some(steps) = style.filter.clone() else { return Ok(false) };
        let mut filters = Vec::new();
        for step in steps.iter() {
            if let Step::Reference(id) = step {
                match self.ids.get(id.as_ref()).copied().filter(|&at| self.nodes[at].name == "filter") {
                    Some(at) => filters.push(at),
                    // One missing filter disables the complete list.
                    None => return Ok(false),
                }
            }
        }
        // The outermost element is a CSS box. Its filter works in page pixels
        // on the whole viewport and not in the units of its content.
        let content = matrix;
        let (matrix, bounds) = if index == 0 {
            let (left, top, right, bottom) = (0., 0., self.root.1.0, self.root.1.1);
            (self.root.0, Some(Bounds { left, top, right, bottom }))
        } else {
            (matrix, self.object_bounds(index, style, matrix, size)?)
        };
        let [a, b, c, d, ..] = matrix.0;
        let Some(inverse) = matrix.inverse() else { return Ok(true) };
        // Primitives work along the axes of user space. Rotated and skewed
        // content is filtered upright and placed afterwards.
        let upright = b.abs() < 1e-9 && c.abs() < 1e-9;
        let space = Space { matrix: if upright { matrix } else { Matrix([a.hypot(b), 0., 0., c.hypot(d), 0., 0.]) }, bounds };
        let to_canvas = if upright { Matrix::ID } else { space.matrix.multiply(inverse)? };
        let shown = self.work.scissor;
        if shown.is_empty() {
            return Ok(true);
        }
        let (left, top, right, bottom) = (shown.left as f64, shown.top as f64, shown.right as f64, shown.bottom as f64);
        let corners = [(left, top), (right, top), (right, bottom), (left, bottom)];
        let visible = bounds_of(corners.map(|point| to_canvas.point(point)));
        // Build every graph first. Their reach decides how much to render.
        let mut graphs = Vec::new();
        let mut region: Option<Area> = None;
        let mut margin = Some(0.);
        let mut references = filters.into_iter();
        for (at, step) in steps.iter().enumerate() {
            let graph = if let Step::Reference(_) = step {
                let Some(filter) = references.next() else { break };
                let Some((area, graph)) = self.graph(filter, &space)? else {
                    // A filter without an area or a box shows nothing.
                    return Ok(true);
                };
                if at == 0 {
                    region = Some(area);
                }
                graph
            } else {
                vec![function(step, style, &space)]
            };
            for primitive in &graph {
                margin = margin.zip(reach(&primitive.kind)).map(|(total, reach)| total + reach);
            }
            graphs.push(graph);
        }
        let mut area = match margin {
            Some(margin) => {
                let edge = |value: f64| value.clamp(-1e9, 1e9) as i64;
                [
                    edge((visible.left - margin).floor()), edge((visible.top - margin).floor()),
                    edge((visible.right + margin).ceil()), edge((visible.bottom + margin).ceil()),
                ]
            }
            None => region.unwrap_or([0, 0, self.width as i64, self.height as i64]),
        };
        if let Some(region) = region {
            area = intersection(area, region);
        }
        if area[0] >= area[2] || area[1] >= area[3] {
            return Ok(true);
        }
        let (width, height) = ((area[2] - area[0]) as usize, (area[3] - area[1]) as usize);
        if width.checked_mul(height).is_none_or(|count| count > MAX_LAYERS / 2) {
            return Err("SVG filter area limit reached (4 million pixels).".into());
        }
        let shift = Matrix([1., 0., 0., 1., -(area[0] as f64), -(area[1] as f64)]);
        let placed = shift.multiply(space.matrix)?;
        let content = if index == 0 { shift.multiply(to_canvas)?.multiply(content)? } else { placed };
        let outer = self.enter(width, height, shift.multiply(to_canvas)?)?;
        let mut layer = self.layer()?;
        self.body(index, style, content, &mut layer, size)?;
        for primitive in graphs.iter_mut().flatten() {
            if let Kind::Picture(at, region) = primitive.kind {
                let mut picture = self.layer()?;
                self.reference(at, region, placed, &mut picture)?;
                primitive.kind = Kind::Layer(picture);
            }
        }
        let mut canvas = Canvas { width, height, work: &mut self.work };
        let mut image = canvas.from_layer(&layer)?;
        for graph in graphs {
            image = evaluate(&mut canvas, graph, image, (area[0], area[1]), &placed)?;
        }
        canvas.to_layer(image, &mut layer)?;
        self.work.damage = Rect::sized(width, height);
        self.effects(index, style, content, &mut layer, size)?;
        self.leave(outer);
        self.place(&layer, area, (!upright).then_some(to_canvas), style, pixels)?;
        self.work.layers -= layer.len();
        Ok(true)
    }

    /// Draw what an feImage element refers to.
    fn reference(&mut self, index: usize, region: Region, matrix: Matrix, pixels: &mut [u32]) -> ImageResult<()> {
        let node = &self.nodes[index];
        let href = node.attr("href").or_else(|| node.attr("xlink:href")).unwrap_or("");
        let style = self.styles[index].clone();
        let Some(id) = crate::svg_reference::fragment(href) else {
            return self.place_picture(index, &style, region, matrix, pixels);
        };
        // Elements are drawn as a use element without a position does it.
        let target = self.ids.get(id).copied().filter(|at| !self.active.contains(at) && !self.active.contains(&index));
        let Some(target) = target else { return Ok(()) };
        self.active.push(index);
        self.element(target, &style, matrix, pixels, Some(UseSize::default()))?;
        self.active.pop();
        Ok(())
    }

    /// Composite the filtered canvas onto the destination.
    fn place(&mut self, layer: &[u32], area: Area, to_canvas: Option<Matrix>, style: &Style, pixels: &mut [u32]) -> ImageResult<()> {
        let width = (area[2] - area[0]) as usize;
        let height = layer.len() / width;
        let mut shown = self.work.scissor;
        if to_canvas.is_none() {
            let edge = |value: i64| value.max(0) as usize;
            shown = shown.intersect(Rect { left: edge(area[0]), top: edge(area[1]), right: edge(area[2]), bottom: edge(area[3]) });
        }
        if shown.is_empty() {
            return Ok(());
        }
        self.work.damage.include(shown);
        for (y, row) in pixels.chunks_mut(self.width).enumerate().take(shown.bottom).skip(shown.top) {
            let row = &mut row[..shown.right];
            let at = y as i64 - area[1];
            let direct = to_canvas.is_none();
            if direct && !(0..height as i64).contains(&at) {
                continue;
            }
            self.work.tick(row.len())?;
            for (x, target) in row.iter_mut().enumerate().skip(shown.left) {
                let color = if let Some(matrix) = to_canvas {
                    let point = matrix.point((x as f64 + 0.5, y as f64 + 0.5));
                    sample(layer, (width, height), (point.0 - area[0] as f64 - 0.5, point.1 - area[1] as f64 - 0.5))
                } else {
                    let from = x as i64 - area[0];
                    if !(0..width as i64).contains(&from) {
                        continue;
                    }
                    layer[at as usize * width + from as usize]
                };
                if color >> 24 != 0 {
                    style.blend_mode.composite(target, color, style.opacity);
                }
            }
        }
        Ok(())
    }

    /// Read a filter element. None disables rendering of its target.
    fn graph(&mut self, filter: usize, space: &Space) -> ImageResult<Option<(Area, Vec<Primitive>)>> {
        let node = &self.nodes[filter];
        let object = |key: &str, default: bool| match node.attr(key) {
            Some("objectBoundingBox") => true,
            Some("userSpaceOnUse") => false,
            _ => default,
        };
        let region_units = object("filterUnits", true);
        let default = if region_units {
            let Some(Matrix([w, _, _, h, x, y])) = space.bounds.and_then(Bounds::units) else { return Ok(None) };
            [x - 0.1 * w, y - 0.1 * h, 1.2 * w, 1.2 * h]
        } else {
            let (w, h) = self.viewport;
            [-0.1 * w, -0.1 * h, 1.2 * w, 1.2 * h]
        };
        let Some(region) = space.region(node, region_units, self.viewport, default, self.styles[filter].units())? else { return Ok(None) };
        if region[2] <= 0. || region[3] <= 0. {
            return Ok(None);
        }
        let units = object("primitiveUnits", false);
        // Lengths of primitives in canvas pixels.
        let unit = match space.bounds.and_then(Bounds::units) {
            Some(Matrix([w, _, _, h, _, _])) if units => (w, h),
            None if units => return Ok(None),
            _ => (1., 1.),
        };
        let scale = (space.matrix.0[0] * unit.0, space.matrix.0[3] * unit.1);
        let mut out = Vec::<Primitive>::new();
        let mut regions = Vec::<Region>::new();
        let mut names = HashMap::<&str, usize>::new();
        for &child in &node.children {
            let node = &self.nodes[child];
            if !node.name.starts_with("fe") {
                continue;
            }
            if out.len() >= MAX_PRIMITIVES {
                return Err("SVG filter primitive limit reached (256).".into());
            }
            self.work.tick(node.attrs.len() + node.children.len() + 1)?;
            let previous = out.len().checked_sub(1).map_or(Input::Source, Input::Result);
            let input = |node: &Node, key: &str| match node.attr(key).map(str::trim) {
                Some("SourceGraphic") => Input::Source,
                Some("SourceAlpha") => Input::Alpha,
                Some("BackgroundImage" | "BackgroundAlpha") => Input::Empty,
                // An unknown name behaves like a missing attribute.
                Some(name) => names.get(name).map_or(previous, |&at| Input::Result(at)),
                None => previous,
            };
            let style = &self.styles[child];
            let props = &style.effects;
            let color = |value: Option<u32>, alpha: f64| pixels::color(value.unwrap_or(style.color), alpha, props.linear);
            let deviation = |default: f64| -> ImageResult<Point> {
                let (x, y) = pair(node, "stdDeviation", default)?;
                Ok(if x < 0. || y < 0. { (0., 0.) } else { (x * scale.0.abs(), y * scale.1.abs()) })
            };
            let mut inputs = vec![input(node, "in")];
            let kind = match node.name.as_str() {
                "feFlood" => {
                    inputs.clear();
                    Kind::Flood(pixels::premultiplied(color(props.flood, props.flood_alpha)))
                }
                "feOffset" => Kind::Offset(numeric(node, "dx", 0.)? * scale.0, numeric(node, "dy", 0.)? * scale.1),
                "feGaussianBlur" => {
                    let (x, y) = deviation(0.)?;
                    Kind::Blur(x, y, edge_mode(node, Edge::None))
                }
                "feDropShadow" => Kind::Shadow {
                    offset: (numeric(node, "dx", 2.)? * scale.0, numeric(node, "dy", 2.)? * scale.1),
                    deviation: deviation(2.)?,
                    color: color(props.flood, props.flood_alpha),
                },
                "feColorMatrix" => {
                    let values = list(node.attr("values"), 20)?;
                    let first = values.as_ref().and_then(|values| values.first()).copied();
                    match node.attr("type").unwrap_or("matrix") {
                        "saturate" => Kind::Matrix(saturate(first.unwrap_or(1.).max(0.))),
                        "hueRotate" => Kind::Matrix(hue_rotate(f64::from(first.unwrap_or(0.)).to_radians())),
                        "luminanceToAlpha" => {
                            let mut matrix = [0.; 20];
                            matrix[15..18].copy_from_slice(&[0.2126, 0.7152, 0.0722]);
                            Kind::Matrix(matrix)
                        }
                        _ => values.and_then(|values| values.try_into().ok()).map_or(Kind::Merge, Kind::Matrix),
                    }
                }
                "feComponentTransfer" => {
                    let mut functions = std::array::from_fn(|_| Transfer::Identity);
                    for &at in &node.children {
                        let node = &self.nodes[at];
                        if let Some(channel) = ["feFuncR", "feFuncG", "feFuncB", "feFuncA"].iter().position(|name| *name == node.name) {
                            functions[channel] = transfer(node)?;
                        }
                    }
                    Kind::Transfer(functions)
                }
                "feComposite" => {
                    inputs.push(input(node, "in2"));
                    Kind::Composite(match node.attr("operator").unwrap_or("over") {
                        "in" => Operator::In,
                        "out" => Operator::Out,
                        "atop" => Operator::Atop,
                        "xor" => Operator::Xor,
                        "lighter" => Operator::Lighter,
                        "arithmetic" => {
                            let mut k = [0.; 4];
                            for (k, key) in k.iter_mut().zip(["k1", "k2", "k3", "k4"]) {
                                *k = numeric(node, key, 0.)? as f32;
                            }
                            Operator::Arithmetic(k)
                        }
                        _ => Operator::Over,
                    })
                }
                "feBlend" => {
                    inputs.push(input(node, "in2"));
                    Kind::Blend(node.attr("mode").and_then(|mode| BlendMode::named(mode.trim())).unwrap_or(BlendMode::Normal))
                }
                "feMerge" => {
                    let children = node.children.iter().map(|&at| &self.nodes[at]).filter(|node| node.name == "feMergeNode");
                    inputs = children.take(MAX_PRIMITIVES).map(|node| input(node, "in")).collect();
                    if inputs.is_empty() { Kind::Empty } else { Kind::Merge }
                }
                "feMorphology" => {
                    let (x, y) = pair(node, "radius", 0.)?;
                    let radius = |value: f64, scale: f64| (value * scale.abs()).round().min(1e6) as usize;
                    let valid = x >= 0. && y >= 0. && (x > 0. || y > 0.);
                    Kind::Morphology(valid.then(|| (radius(x, scale.0), radius(y, scale.1))), node.attr("operator") == Some("dilate"))
                }
                "feTile" => Kind::Tile,
                "feTurbulence" => {
                    inputs.clear();
                    let frequency = pair(node, "baseFrequency", 0.)?;
                    let valid = frequency.0 >= 0. && frequency.1 >= 0.;
                    let octaves = numeric(node, "numOctaves", 1.)?;
                    Kind::Turbulence(Turbulence {
                        frequency: if valid { (frequency.0 / unit.0, frequency.1 / unit.1) } else { (0., 0.) },
                        // Finer octaves are below one color step.
                        octaves: octaves.clamp(0., 12.) as u32,
                        seed: numeric(node, "seed", 0.)?,
                        fractal: node.attr("type") == Some("fractalNoise"),
                        stitch: (node.attr("stitchTiles") == Some("stitch")).then_some([0.; 4]),
                    })
                }
                "feDisplacementMap" => {
                    inputs.push(input(node, "in2"));
                    let amount = numeric(node, "scale", 0.)?;
                    let channel = |key: &str| match node.attr(key) {
                        Some("R") => 0,
                        Some("G") => 1,
                        Some("B") => 2,
                        _ => 3,
                    };
                    Kind::Displace((amount * scale.0, amount * scale.1), (channel("xChannelSelector"), channel("yChannelSelector")))
                }
                "feConvolveMatrix" => kernel(node)?.map_or(Kind::Empty, Kind::Convolve),
                "feDiffuseLighting" | "feSpecularLighting" => {
                    let source = node.children.iter().map(|&at| &self.nodes[at]).find_map(|node| light_source(node, space).transpose()).transpose()?;
                    let specular = node.name == "feSpecularLighting";
                    let constant = numeric(node, if specular { "specularConstant" } else { "diffuseConstant" }, 1.)?.max(0.);
                    match source {
                        Some(source) => Kind::Light(Lighting {
                            source,
                            height: numeric(node, "surfaceScale", 1.)? * depth(space),
                            constant,
                            shine: if specular { Some(numeric(node, "specularExponent", 1.)?.clamp(1., 128.)) } else { None },
                            color: color(props.light, 1.),
                        }),
                        None => Kind::Empty,
                    }
                }
                "feImage" => {
                    inputs.clear();
                    Kind::Picture(child, [0.; 4])
                }
                // Unknown primitives behave like a missing image.
                _ => Kind::Empty,
            };
            // The default subregion joins those of the referenced results.
            let mut joined: Option<Bounds> = None;
            let mut standard = inputs.is_empty() || matches!(kind, Kind::Tile);
            for input in &inputs {
                match input {
                    Input::Result(at) => {
                        let [x, y, w, h] = regions[*at];
                        let next = Bounds { left: x, top: y, right: x + w, bottom: y + h };
                        match &mut joined {
                            Some(joined) => joined.include(next),
                            None => joined = Some(next),
                        }
                    }
                    _ => standard = true,
                }
            }
            let default = joined.filter(|_| !standard).map_or(region, |b| [b.left, b.top, b.right - b.left, b.bottom - b.top]);
            let mut own = space.region(node, units, self.viewport, default, self.styles[child].units())?.unwrap_or(default);
            (own[2], own[3]) = (own[2].max(0.), own[3].max(0.));
            let mut kind = kind;
            if let Kind::Turbulence(Turbulence { stitch: Some(tile), .. }) = &mut kind {
                *tile = own;
            }
            if let Kind::Picture(_, area) = &mut kind {
                *area = own;
            }
            if let Some(name) = node.attr("result") {
                names.insert(name.trim(), out.len());
            }
            regions.push(own);
            out.push(Primitive { kind, inputs, area: intersection(space.area(own), space.area(region)), linear: props.linear });
        }
        Ok(Some((space.area(region), out)))
    }
}

fn bounds_of(points: [Point; 4]) -> Bounds {
    let mut out = Bounds { left: points[0].0, top: points[0].1, right: points[0].0, bottom: points[0].1 };
    for (x, y) in points {
        out.include(Bounds { left: x, top: y, right: x, bottom: y });
    }
    out
}
fn intersection(a: Area, b: Area) -> Area {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

/// Bilinear color outside of which the layer is transparent.
fn sample(layer: &[u32], (width, height): (usize, usize), (x, y): Point) -> u32 {
    let snap = |value: f64| if (value - value.round()).abs() < 1e-6 { value.round() } else { value };
    let (x, y) = (snap(x), snap(y));
    if !(x > -1. && y > -1. && x < width as f64 && y < height as f64) {
        return 0;
    }
    let (low_x, low_y) = (x.floor(), y.floor());
    let (fx, fy) = (x - low_x, y - low_y);
    let mut sum = [0f64; 4];
    for (dx, dy, weight) in [(0., 0., (1. - fx) * (1. - fy)), (1., 0., fx * (1. - fy)), (0., 1., (1. - fx) * fy), (1., 1., fx * fy)] {
        let (x, y) = (low_x + dx, low_y + dy);
        if weight == 0. || x < 0. || y < 0. || x >= width as f64 || y >= height as f64 {
            continue;
        }
        let color = layer[y as usize * width + x as usize];
        let alpha = f64::from(color >> 24) * weight;
        sum[3] += alpha;
        for (sum, shift) in sum.iter_mut().zip([16, 8, 0]) {
            *sum += alpha * f64::from(color >> shift & 255);
        }
    }
    if sum[3] <= 0. {
        return 0;
    }
    let channel = |value: f64| value.round().clamp(0., 255.) as u8;
    super::pixel(channel(sum[0] / sum[3]), channel(sum[1] / sum[3]), channel(sum[2] / sum[3]), channel(sum[3]))
}

/// A CSS filter function as one primitive on the complete canvas in sRGB.
fn function(step: &Step, style: &Style, space: &Space) -> Primitive {
    let scale = (space.matrix.0[0], space.matrix.0[3]);
    let deviation = |value: f64| (value * scale.0.abs(), value * scale.1.abs());
    let kind = match step {
        Step::Reference(_) => Kind::Merge,
        Step::Blur(value) => {
            let (x, y) = deviation(*value);
            Kind::Blur(x, y, Edge::None)
        }
        Step::Shadow { offset, deviation: blur, color } => Kind::Shadow {
            offset: (offset.0 * scale.0, offset.1 * scale.1),
            deviation: deviation(*blur),
            color: pixels::color(color.unwrap_or(style.color), 1., false),
        },
        Step::Matrix(values) => Kind::Matrix(*values),
        Step::Color(function) => Kind::Transfer([function.clone(), function.clone(), function.clone(), Transfer::Identity]),
        Step::Opacity(alpha) => Kind::Transfer([Transfer::Identity, Transfer::Identity, Transfer::Identity, Transfer::Linear(*alpha, 0.)]),
    };
    Primitive { kind, inputs: vec![Input::Source], area: [i64::MIN / 4, i64::MIN / 4, i64::MAX / 4, i64::MAX / 4], linear: false }
}

fn transfer(node: &Node) -> ImageResult<Transfer> {
    let table = || Ok::<_, String>(list(node.attr("tableValues"), MAX_TABLE)?.filter(|values| !values.is_empty()));
    let number = |key: &str, default: f64| numeric(node, key, default).map(|value| value as f32);
    Ok(match node.attr("type").unwrap_or("identity") {
        "table" => table()?.map_or(Transfer::Identity, Transfer::Table),
        "discrete" => table()?.map_or(Transfer::Identity, Transfer::Discrete),
        "linear" => Transfer::Linear(number("slope", 1.)?, number("intercept", 0.)?),
        "gamma" => Transfer::Gamma(number("amplitude", 1.)?, number("exponent", 1.)?, number("offset", 0.)?),
        _ => Transfer::Identity,
    })
}

fn kernel(node: &Node) -> ImageResult<Option<Kernel>> {
    let (columns, rows) = pair(node, "order", 3.)?;
    if columns < 1. || rows < 1. || columns.fract() != 0. || rows.fract() != 0. {
        return Ok(None);
    }
    if columns * rows > MAX_KERNEL as f64 {
        return Err("SVG filter kernel limit reached (1024).".into());
    }
    let (columns, rows) = (columns as usize, rows as usize);
    let Some(values) = list(node.attr("kernelMatrix"), MAX_KERNEL)?.filter(|values| values.len() == columns * rows) else {
        return Ok(None);
    };
    let sum: f32 = values.iter().sum();
    let divisor = numeric(node, "divisor", 0.)? as f32;
    let divisor = [divisor, sum, 1.].into_iter().find(|value| *value != 0.).unwrap_or(1.);
    let axis = |key: &str, size: usize| -> ImageResult<Option<usize>> {
        let value = numeric(node, key, (size / 2) as f64)?;
        Ok((value >= 0. && value < size as f64).then_some(value as usize))
    };
    let Some(target) = axis("targetX", columns)?.zip(axis("targetY", rows)?) else {
        return Ok(None);
    };
    Ok(Some(Kernel {
        columns, rows, values, divisor, target,
        bias: numeric(node, "bias", 0.)? as f32,
        edge: edge_mode(node, Edge::Duplicate),
        preserve_alpha: node.attr("preserveAlpha") == Some("true"),
    }))
}

/// Canvas pixels for one unit along the axis toward the viewer.
fn depth(space: &Space) -> f64 {
    let [a, _, _, d, ..] = space.matrix.0;
    ((a * a + d * d) / 2.).sqrt()
}

fn light_source(node: &Node, space: &Space) -> ImageResult<Option<Source>> {
    let place = |x: f64, y: f64, z: f64| {
        let (x, y) = space.matrix.point((x, y));
        [x, y, z * depth(space)]
    };
    Ok(Some(match node.name.as_str() {
        "feDistantLight" => {
            let (azimuth, elevation) = (numeric(node, "azimuth", 0.)?.to_radians(), numeric(node, "elevation", 0.)?.to_radians());
            // Mirrored axes also mirror the direction.
            let [a, _, _, d, ..] = space.matrix.0;
            Source::Distant([
                azimuth.cos() * elevation.cos() * a.signum(),
                azimuth.sin() * elevation.cos() * d.signum(),
                elevation.sin(),
            ])
        }
        "fePointLight" => Source::Point(place(numeric(node, "x", 0.)?, numeric(node, "y", 0.)?, numeric(node, "z", 0.)?)),
        "feSpotLight" => {
            let at = place(numeric(node, "x", 0.)?, numeric(node, "y", 0.)?, numeric(node, "z", 0.)?);
            let to = place(numeric(node, "pointsAtX", 0.)?, numeric(node, "pointsAtY", 0.)?, numeric(node, "pointsAtZ", 0.)?);
            let axis = [to[0] - at[0], to[1] - at[1], to[2] - at[2]];
            let length = axis.iter().map(|part| part * part).sum::<f64>().sqrt();
            Source::Spot {
                at,
                axis: if length > 0. { axis.map(|part| part / length) } else { axis },
                exponent: numeric(node, "specularExponent", 1.)?.clamp(1., 128.),
                cone: match node.attr("limitingConeAngle") {
                    Some(_) => Some(numeric(node, "limitingConeAngle", 90.)?.abs().min(90.).to_radians().cos()),
                    None => None,
                },
            }
        }
        _ => return Ok(None),
    }))
}

/// Run a graph on the canvas. `origin` is the canvas corner in the space of
/// the primitive areas, and `placed` maps user space to the canvas.
fn evaluate(canvas: &mut Canvas<'_, '_>, graph: Vec<Primitive>, source: Image, origin: (i64, i64), placed: &Matrix) -> ImageResult<Image> {
    // A filter without primitives shows nothing.
    if graph.is_empty() {
        let whole = canvas.whole();
        canvas.release(source);
        return canvas.blank(whole, false);
    }
    // Free each result after its last use.
    let mut last = vec![0; graph.len()];
    let mut source_last = None;
    for (at, primitive) in graph.iter().enumerate() {
        for input in &primitive.inputs {
            match input {
                Input::Result(from) => last[*from] = at,
                Input::Source | Input::Alpha => source_last = Some(at),
                Input::Empty => {}
            }
        }
    }
    let count = graph.len();
    let mut source = Some(source);
    if source_last.is_none() {
        source.take().into_iter().for_each(|image| canvas.release(image));
    }
    let mut results: Vec<Option<Image>> = Vec::with_capacity(count);
    for (at, primitive) in graph.into_iter().enumerate() {
        let linear = primitive.linear;
        let shifted = |[l, t, r, b]: Area| [l.saturating_sub(origin.0), t.saturating_sub(origin.1), r.saturating_sub(origin.0), b.saturating_sub(origin.1)];
        let area = shifted(primitive.area);
        // The last reader of an image takes it. Others need a copy.
        let single = primitive.inputs.len() == 1;
        let mut fetch = |canvas: &mut Canvas<'_, '_>, input: Input| -> ImageResult<Image> {
            let (slot, done) = match input {
                Input::Source | Input::Alpha => (Some(&mut source), source_last == Some(at)),
                Input::Result(from) => (Some(&mut results[from]), last[from] == at),
                Input::Empty => (None, false),
            };
            let taken = if done && single { slot.and_then(Option::take).map(Ok) } else { slot.and_then(|slot| slot.as_ref()).map(|image| canvas.copy(image)) };
            let mut image = match taken {
                Some(image) => image?,
                None => {
                    let whole = canvas.whole();
                    canvas.blank(whole, linear)?
                }
            };
            if matches!(input, Input::Alpha) {
                canvas.map(&mut image, |[_, _, _, a]| [0., 0., 0., a])?;
            }
            canvas.convert(&mut image, linear)?;
            Ok(image)
        };
        let first = primitive.inputs.first().copied().unwrap_or(Input::Empty);
        let mut out = match primitive.kind {
            Kind::Empty | Kind::Picture(..) => canvas.blank(area, linear)?,
            Kind::Layer(layer) => {
                let mut image = canvas.from_layer(&layer)?;
                canvas.work.layers -= layer.len();
                canvas.convert(&mut image, linear)?;
                image
            }
            Kind::Flood(color) => {
                let mut out = canvas.blank(area, linear)?;
                canvas.generate(&mut out, 1, |_, _| color)?;
                out
            }
            Kind::Merge => {
                let mut out = fetch(canvas, first)?;
                for &input in primitive.inputs.iter().skip(1) {
                    let mut above = fetch(canvas, input)?;
                    canvas.combine(&mut above, &out, |a, b| pixels::composite(Operator::Over, a, b))?;
                    canvas.release(std::mem::replace(&mut out, above));
                }
                out
            }
            Kind::Offset(dx, dy) => {
                let image = fetch(canvas, first)?;
                let out = canvas.offset(&image, dx, dy)?;
                canvas.release(image);
                out
            }
            Kind::Blur(x, y, edge) => {
                let mut out = fetch(canvas, first)?;
                canvas.blur(&mut out, (x, y), edge)?;
                out
            }
            Kind::Matrix(values) => {
                let mut out = fetch(canvas, first)?;
                canvas.map(&mut out, |color| pixels::matrix(&values, color))?;
                out
            }
            Kind::Transfer(functions) => {
                let mut out = fetch(canvas, first)?;
                canvas.map(&mut out, |color| {
                    let color = pixels::straight(color);
                    pixels::premultiplied(std::array::from_fn(|at| functions[at].apply(color[at])))
                })?;
                out
            }
            Kind::Composite(_) | Kind::Blend(_) | Kind::Displace(..) => {
                let mut out = fetch(canvas, first)?;
                let below = fetch(canvas, primitive.inputs[1])?;
                match &primitive.kind {
                    Kind::Composite(operator) => canvas.combine(&mut out, &below, |a, b| pixels::composite(*operator, a, b))?,
                    Kind::Blend(mode) => canvas.combine(&mut out, &below, |a, b| {
                        let mixed = mode.mix(pixels::straight(b).map(f64::from), pixels::straight(a).map(f64::from));
                        let overlap = a[3] * b[3];
                        std::array::from_fn(|at| {
                            if at == 3 { a[3] + b[3] - overlap } else { (1. - b[3]) * a[at] + (1. - a[3]) * b[at] + overlap * mixed[at] as f32 }
                        })
                    })?,
                    Kind::Displace(scale, channels) => {
                        let moved = canvas.displace(&out, &below, *scale, *channels)?;
                        canvas.release(std::mem::replace(&mut out, moved));
                    }
                    _ => {}
                }
                canvas.release(below);
                out
            }
            Kind::Morphology(radii, dilate) => {
                let mut out = fetch(canvas, first)?;
                if let Some(radii) = radii {
                    canvas.morphology(&mut out, radii, dilate)?;
                }
                out
            }
            Kind::Tile => {
                let image = fetch(canvas, first)?;
                let out = canvas.tile(&image, area)?;
                canvas.release(image);
                out
            }
            Kind::Turbulence(turbulence) => {
                let mut out = canvas.blank(area, linear)?;
                if let Some(inverse) = placed.inverse() {
                    let sampler = turbulence.sampler();
                    canvas.generate(&mut out, 4 * turbulence.octaves as usize + 1, |x, y| {
                        let point = inverse.point((x as f64 + 0.5, y as f64 + 0.5));
                        pixels::premultiplied(sampler(point.0, point.1))
                    })?;
                }
                out
            }
            Kind::Convolve(kernel) => {
                let image = fetch(canvas, first)?;
                let out = canvas.convolve(&image, &kernel)?;
                canvas.release(image);
                out
            }
            Kind::Light(lighting) => {
                let image = fetch(canvas, first)?;
                let mut out = canvas.blank(area, linear)?;
                let (width, whole) = (canvas.width, canvas.whole());
                let edges = intersection(image.area, whole);
                let alpha = |x: i64, y: i64| {
                    let inside = x >= 0 && y >= 0 && x < whole[2] && y < whole[3];
                    if inside { f64::from(image.pixels[y as usize * width + x as usize][3]) / 65535. } else { 0. }
                };
                canvas.generate(&mut out, 8, |x, y| {
                    let (column, row) = (x as i64, y as i64);
                    let normal = light::normal(alpha, column, row, edges, lighting.height);
                    let (x, y) = (column + origin.0, row + origin.1);
                    lighting.shade(normal, x as f64 + 0.5, y as f64 + 0.5, alpha(column, row))
                })?;
                canvas.release(image);
                out
            }
            Kind::Shadow { offset, deviation, color } => {
                let mut image = fetch(canvas, first)?;
                let mut shadow = canvas.copy(&image)?;
                canvas.map(&mut shadow, |[_, _, _, a]| pixels::premultiplied([color[0], color[1], color[2], color[3] * a]))?;
                canvas.blur(&mut shadow, deviation, Edge::None)?;
                let moved = canvas.offset(&shadow, offset.0, offset.1)?;
                canvas.release(shadow);
                canvas.combine(&mut image, &moved, |a, b| pixels::composite(Operator::Over, a, b))?;
                canvas.release(moved);
                image
            }
        };
        out.linear = linear;
        canvas.clip(&mut out, area)?;
        results.push(Some(out));
        for from in 0..at {
            if last[from] <= at {
                if let Some(image) = results[from].take() {
                    canvas.release(image);
                }
            }
        }
        if source_last == Some(at) {
            source.take().into_iter().for_each(|image| canvas.release(image));
        }
    }
    let result = results.pop().flatten().ok_or("SVG filter result is missing.")?;
    for image in results.into_iter().flatten().chain(source) {
        canvas.release(image);
    }
    Ok(result)
}
