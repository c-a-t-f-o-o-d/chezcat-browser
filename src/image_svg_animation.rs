//! Animation elements of a drawing: values over time and what they change.
//! https://svgwg.org/specs/animations/ and
//! https://www.w3.org/TR/SMIL3/smil-animation.html
use super::*;
use clock::{Given, Moment, Schedule, Timing};

#[path = "image_svg_animation_clock.rs"]
pub(crate) mod clock;

/// Values of one element, and numbers of one value.
const MAX_VALUES: usize = 4096;
const MAX_NUMBERS: usize = 65_536;

/// Whether an element animates its parent or the element that it names.
pub(crate) fn animates(name: &str) -> bool {
    matches!(name, "animate" | "animateMotion" | "animateTransform" | "set" | "discard")
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Discrete,
    Linear,
    Paced,
    Spline,
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    /// Only equal or different.
    Text(String),
    /// Red, green, blue and alpha up to 255.
    Color([f64; 4]),
    /// Numbers with the text before each of them and after the last.
    Numbers(Vec<f64>, Vec<String>),
}

impl Value {
    fn read(key: &str, text: &str) -> Self {
        let text = text.trim();
        if matches!(key, "fill" | "stroke" | "color" | "stop-color" | "flood-color" | "lighting-color") {
            return match presentation::color(text) {
                Some(ParsedColor::Solid(color)) => Self::Color([color >> 16 & 255, color >> 8 & 255, color & 255, color >> 24].map(f64::from)),
                _ => Self::Text(text.into()),
            };
        }
        let numbers = if key == "d" { Self::path(text) } else { Self::numbers(text) };
        numbers.filter(|(numbers, _)| !numbers.is_empty()).map_or_else(|| Self::Text(text.into()), |(numbers, glue)| Self::Numbers(numbers, glue))
    }

    fn numbers(text: &str) -> Option<(Vec<f64>, Vec<String>)> {
        let bytes = text.as_bytes();
        let (mut numbers, mut glue, mut rest) = (Vec::new(), Vec::new(), 0);
        let mut at = 0;
        let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
        while at < bytes.len() {
            let signed = at + usize::from(matches!(bytes[at], b'+' | b'-'));
            let starts = digit(signed) || bytes.get(signed) == Some(&b'.') && digit(signed + 1);
            if !starts {
                at += 1;
                continue;
            }
            let mut reader = Numbers { text, at };
            let value = reader.finite().ok()??;
            if numbers.len() == MAX_NUMBERS { return None; }
            glue.push(joint(&text[rest..at]));
            numbers.push(value);
            at = reader.at;
            rest = at;
        }
        glue.push(joint(&text[rest..]));
        // Only lists of numbers with units. A name or function is a whole.
        let unit = |text: &str| text.split(' ').all(|word| word == "%" || word.len() <= 4 && word.bytes().all(|b| b.is_ascii_alphabetic()));
        (glue[0].trim().is_empty() && glue.iter().all(|text| unit(text.trim()))).then_some((numbers, glue))
    }

    /// Every segment with its own command, so that equal shapes match.
    fn path(text: &str) -> Option<(Vec<f64>, Vec<String>)> {
        let mut reader = Numbers::new(text);
        let (mut numbers, mut glue, mut open) = (Vec::new(), Vec::new(), String::new());
        let mut command = b' ';
        while reader.more() {
            if text.as_bytes()[reader.at].is_ascii_alphabetic() {
                command = text.as_bytes()[reader.at];
                reader.at += 1;
            }
            let parameters = reader.parameters(command.to_ascii_uppercase()).ok()??;
            let count = match command.to_ascii_uppercase() {
                b'Z' => 0,
                b'H' | b'V' => 1,
                b'S' | b'Q' => 4,
                b'C' => 6,
                b'A' => 7,
                _ => 2,
            };
            open.push(char::from(command));
            if numbers.len() + count > MAX_NUMBERS { return None; }
            for value in &parameters[..count] {
                glue.push(std::mem::take(&mut open));
                numbers.push(*value);
                open.push(' ');
            }
            command = match command { b'M' => b'L', b'm' => b'l', b'Z' | b'z' => b' ', other => other };
        }
        glue.push(open);
        Some((numbers, glue))
    }

    fn write(&self, key: &str) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Color(parts) => {
                let [red, green, blue, alpha] = parts.map(|part| part.round().clamp(0., 255.) as u8);
                format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
            }
            Self::Numbers(numbers, glue) => {
                let mut out = String::new();
                for (at, (value, before)) in numbers.iter().zip(glue).enumerate() {
                    out.push_str(before);
                    // The flags of an arc and the octaves of noise are not fractions.
                    let flag = key == "d" && matches!(glue[at.saturating_sub(3)].trim(), "A" | "a") && at >= 3
                        || key == "d" && at >= 4 && matches!(glue[at - 4].trim(), "A" | "a");
                    let value = if flag { f64::from(u8::from(*value != 0.)) } else if key == "numOctaves" { value.round() } else { (value * 1e6).round() / 1e6 };
                    out.push_str(&value.to_string());
                }
                out.push_str(&glue[numbers.len()]);
                out.trim().to_owned()
            }
        }
    }

    /// Combine two values number by number. None if their forms differ.
    fn zip(&self, other: &Self, f: impl Fn(f64, f64) -> f64) -> Option<Self> {
        match (self, other) {
            (Self::Color(a), Self::Color(b)) => Some(Self::Color(std::array::from_fn(|at| f(a[at], b[at])))),
            (Self::Numbers(a, left), Self::Numbers(b, right)) if a.len() == b.len() => {
                let mut glue = left.clone();
                for (at, (own, other)) in glue.iter_mut().zip(right).enumerate() {
                    if own == other { continue; }
                    // A zero takes the unit of the other value.
                    let zero = |numbers: &[f64]| at > 0 && numbers[at - 1] == 0.;
                    if own.trim().is_empty() && zero(a) { own.clone_from(other); }
                    else if !(other.trim().is_empty() && zero(b)) { return None; }
                }
                Some(Self::Numbers(a.iter().zip(b).map(|(a, b)| f(*a, *b)).collect(), glue))
            }
            _ => None,
        }
    }

    fn toward(&self, other: &Self, part: f64) -> Option<Self> {
        self.zip(other, |a, b| a + (b - a) * part)
    }

    fn plus(&self, other: &Self, times: f64) -> Option<Self> {
        self.zip(other, |a, b| a + b * times)
    }

    fn distance(&self, other: &Self) -> f64 {
        let square = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
        match (self, other) {
            (Self::Color(a), Self::Color(b)) => square(&a[..3], &b[..3]),
            (Self::Numbers(a, _), Self::Numbers(b, _)) => square(a, b),
            _ => 0.,
        }
    }
}

/// Separators of equal meaning look the same. Pixels are the plain unit.
fn joint(text: &str) -> String {
    let words: Vec<&str> = text.split(|c: char| c.is_ascii_whitespace() || c == ',').filter(|word| !word.is_empty()).collect();
    let mut out = words.join(" ");
    if out == "px" { out.clear(); }
    if out.is_empty() || text.ends_with(|c: char| c.is_ascii_whitespace() || c == ',') { out.push(' '); }
    out
}

/// The transform functions of `animateTransform`.
const TRANSFORMS: [&str; 5] = ["translate", "scale", "rotate", "skewX", "skewY"];

fn transform_value(kind: &str, text: &str) -> Option<Value> {
    let given = super::numbers(text).ok()??;
    let numbers = match (kind, given.as_slice()) {
        ("translate", [x]) => vec![*x, 0.],
        ("scale", [x]) => vec![*x, *x],
        ("rotate", [angle]) => vec![*angle, 0., 0.],
        ("translate" | "scale", [_, _]) | ("rotate", [_, _, _]) | ("skewX" | "skewY", [_]) => given,
        _ => return None,
    };
    let glue = std::iter::once(format!("{kind}(")).chain((1..numbers.len()).map(|_| " ".into())).chain([")".into()]).collect();
    Some(Value::Numbers(numbers, glue))
}

fn point_value(text: &str) -> Option<Value> {
    let numbers = super::numbers(text).ok()??;
    (numbers.len() == 2).then(|| Value::Numbers(numbers, vec![String::new(), " ".into(), String::new()]))
}

/// What a `rotate` attribute does to an element on a path.
#[derive(Clone, Copy)]
enum Turn {
    Fixed(f64),
    /// Along the direction of the path, turned by an angle.
    Follow(f64),
}

enum Effect {
    /// A new value for an attribute or property.
    Set(String),
    /// A place on the line through the values, or on a path or shape.
    Motion { turn: Turn, path: Option<PathSource>, points: Option<Vec<f64>> },
}

#[derive(Clone)]
enum PathSource {
    Data(String),
    Element(usize),
}

struct Track {
    target: usize,
    effect: Effect,
    values: Vec<Value>,
    /// The first value is the one that the element has without this track.
    open: bool,
    sum: bool,
    accumulate: bool,
    mode: Mode,
    times: Option<Vec<f64>>,
    splines: Vec<[f64; 4]>,
}

fn list(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = text.split(';').map(str::trim).collect();
    if parts.last().is_some_and(|last| last.is_empty()) { parts.pop(); }
    parts
}

fn fractions(text: &str) -> Option<Vec<f64>> {
    list(text).into_iter().map(|part| presentation::number(part).ok()?.filter(|value| (0. ..=1.).contains(value))).collect()
}

impl Track {
    /// None if the element has an error, and then no effect.
    fn new(node: &Node, target: usize, name: &str, paths: Option<PathSource>) -> Option<Self> {
        let motion = node.name == "animateMotion";
        let transform = node.name == "animateTransform";
        let key = match node.attr("attributeName").map(str::trim) {
            Some("xlink:href") => "href",
            Some(key) if !key.is_empty() => key,
            _ if transform => "transform",
            _ if motion => "",
            _ if node.name == "discard" => "display",
            _ => return None,
        };
        // The attributes of gradients and patterns stand for the same property.
        // https://www.w3.org/TR/css-transforms-1/#svg-animation
        let key = match (key, name) {
            ("transform", "linearGradient" | "radialGradient") => "gradientTransform",
            ("transform", "pattern") => "patternTransform",
            _ => key,
        };
        let transforms = matches!(key, "transform" | "gradientTransform" | "patternTransform");
        if !motion && transform != transforms || matches!(key, "id" | "style" | "class") || key.starts_with("on") {
            return None;
        }
        let kind = node.attr("type").map_or("translate", str::trim);
        if transform && !TRANSFORMS.contains(&kind) { return None; }
        let read = |text: &str| if motion { point_value(text) } else if transform { transform_value(kind, text) } else { Some(Value::read(key, text)) };
        let set = matches!(node.name.as_str(), "set" | "discard");
        let mut mode = match node.attr("calcMode").map(str::trim) {
            _ if set => Mode::Discrete,
            Some("discrete") => Mode::Discrete,
            Some("spline") => Mode::Spline,
            Some("linear") => Mode::Linear,
            Some("paced") => Mode::Paced,
            _ if motion => Mode::Paced,
            _ => Mode::Linear,
        };
        let mut out = Self {
            target,
            effect: if motion { Effect::Motion { turn: Turn::Fixed(0.), path: None, points: None } } else { Effect::Set(key.into()) },
            values: Vec::new(),
            open: false,
            sum: node.attr("additive").map(str::trim) == Some("sum"),
            accumulate: node.attr("accumulate").map(str::trim) == Some("sum"),
            mode,
            times: None,
            splines: Vec::new(),
        };
        if node.name == "discard" {
            out.values = vec![Value::Text("none".into())];
            return Some(out);
        }
        let mut count = None;
        if let Effect::Motion { turn, path, points } = &mut out.effect {
            *turn = match node.attr("rotate").map(str::trim) {
                Some("auto") => Turn::Follow(0.),
                Some("auto-reverse") => Turn::Follow(180.),
                Some(angle) => Turn::Fixed(presentation::number(angle).ok().flatten().unwrap_or(0.)),
                None => Turn::Fixed(0.),
            };
            *path = paths;
            if let Some(text) = node.attr("keyPoints").filter(|_| mode != Mode::Paced) {
                let given = fractions(text)?;
                count = Some(given.len());
                *points = Some(given);
            }
        }
        let has_path = matches!(&out.effect, Effect::Motion { path: Some(_), .. });
        if !has_path {
            if let Some(text) = node.attr("values").filter(|_| !set) {
                let parts = list(text);
                if parts.len() > MAX_VALUES { return None; }
                out.values = parts.into_iter().map(read).collect::<Option<_>>()?;
            } else {
                let given = |key: &str| node.attr(key).map(read);
                let (from, to, by) = (given("from").filter(|_| !set), given("to"), given("by").filter(|_| !set));
                out.values = match (from, to, by) {
                    (Some(from), Some(to), _) => vec![from?, to?],
                    (Some(from), None, Some(by)) => { let from = from?; let end = from.plus(&by?, 1.)?; vec![from, end] }
                    (None, Some(to), _) if set => vec![to?],
                    // Transforms and motion without a start begin at no change.
                    (None, Some(to), _) if motion || transform => {
                        let to = to?;
                        let start = to.zip(&to, |_, _| if kind == "scale" && transform { 1. } else { 0. })?;
                        vec![start, to]
                    }
                    (None, Some(to), _) => { out.open = true; out.sum = false; out.accumulate = false; vec![to?] }
                    (None, None, Some(by)) => { out.sum = true; let by = by?; vec![by.zip(&by, |_, _| 0.)?, by] }
                    _ => return None,
                };
            }
            if out.values.is_empty() { return None; }
            // Values that cannot be mixed replace each other.
            if !out.open && out.values.windows(2).any(|pair| pair[0].toward(&pair[1], 0.5).is_none()) { mode = Mode::Discrete; }
        }
        out.mode = mode;
        let steps = count.or((!has_path).then_some(out.values.len() + usize::from(out.open)));
        if let Some(text) = node.attr("keyTimes").filter(|_| mode != Mode::Paced && !set) {
            let times = fractions(text)?;
            let ordered = times.first() == Some(&0.) && times.windows(2).all(|pair| pair[0] <= pair[1])
                && (mode == Mode::Discrete || times.len() == 1 || times.last() == Some(&1.));
            if !ordered || steps.is_some_and(|steps| steps != times.len()) { return None; }
            out.times = Some(times);
        }
        if mode == Mode::Spline {
            out.splines = list(node.attr("keySplines")?).into_iter().map(|part| {
                let values = <[f64; 4]>::try_from(super::numbers(part).ok()??).ok()?;
                values.iter().all(|value| (0. ..=1.).contains(value)).then_some(values)
            }).collect::<Option<_>>()?;
            if steps.is_some_and(|steps| out.splines.len() + 1 != steps) { return None; }
        }
        Some(out)
    }

    /// The parts of the simple duration when a value replaces the last one.
    /// None is a new value at every moment.
    fn parts(&self) -> Option<Vec<f64>> {
        let count = self.values.len() + usize::from(self.open);
        match &self.times {
            _ if count == 1 && !matches!(self.effect, Effect::Motion { .. }) => Some(vec![0.]),
            _ if self.mode != Mode::Discrete => None,
            Some(times) => Some(times.clone()),
            None if count == 0 => None,
            None => Some((0..count).map(|at| at as f64 / count as f64).collect()),
        }
    }

    /// The value at a moment, without the effect of repetitions.
    fn sample(&self, values: &[Value], times: Option<&[f64]>, phase: f64) -> Option<Value> {
        let last = values.len().checked_sub(1)?;
        if last == 0 { return Some(values[0].clone()); }
        if self.mode == Mode::Discrete {
            let at = times.map_or_else(|| (phase * values.len() as f64) as usize, |times| times.partition_point(|time| *time <= phase).saturating_sub(1));
            return Some(values[at.min(last)].clone());
        }
        let paced: Vec<f64>;
        let times = if self.mode == Mode::Paced {
            let mut total = 0.;
            let sums: Vec<f64> = std::iter::once(0.).chain(values.windows(2).map(|pair| { total += pair[0].distance(&pair[1]); total })).collect();
            if total <= 0. { return Some(values[0].clone()); }
            paced = sums.into_iter().map(|sum| sum / total).collect();
            Some(paced.as_slice())
        } else { times };
        let (at, mut part) = match times {
            Some(times) => {
                let at = times.partition_point(|time| *time <= phase).saturating_sub(1).min(last - 1);
                let length = times[at + 1] - times[at];
                (at, if length > 0. { (phase - times[at]) / length } else { 1. })
            }
            None => {
                let at = ((phase * last as f64) as usize).min(last - 1);
                (at, phase * last as f64 - at as f64)
            }
        };
        if let Some(spline) = self.splines.get(at) { part = eased(*spline, part); }
        values[at].toward(&values[at + 1], part.clamp(0., 1.))
    }

    /// The new text of an attribute from the one below this track.
    fn apply(&self, key: &str, moment: Moment, below: &str) -> Option<String> {
        let transform = key.ends_with("ransform");
        let base = || Value::read(key, below);
        let opened;
        let values = if self.open {
            let base = base();
            let mixed = base.toward(&self.values[0], 0.5).is_some();
            opened = [base, self.values[0].clone()];
            // Without a common form the value changes in the middle.
            if !mixed { return Some(opened[usize::from(moment.phase >= 0.5)].write(key)); }
            &opened[..]
        } else { &self.values };
        let mut value = self.sample(values, self.times.as_deref(), moment.phase)?;
        if self.accumulate && moment.iteration > 0. {
            value = value.plus(values.last()?, moment.iteration).unwrap_or(value);
        }
        if self.sum && transform { return Some(format!("{below} {}", value.write(key))); }
        if self.sum { value = base().plus(&value, 1.).unwrap_or(value); }
        Some(value.write(key))
    }
}

/// The output of a cubic easing curve.
fn eased([x1, y1, x2, y2]: [f64; 4], x: f64) -> f64 {
    let along = |a: f64, b: f64, t: f64| ((1. - 3. * b + 3. * a) * t + 3. * b - 6. * a) * t * t + 3. * a * t;
    let (mut low, mut high) = (0., 1.);
    for _ in 0..40 {
        let middle = (low + high) / 2.;
        if along(x1, x2, middle) < x { low = middle; } else { high = middle; }
    }
    along(y1, y2, (low + high) / 2.)
}

/// The animations of one drawing. It keeps its place between frames.
pub(crate) struct Timeline {
    schedule: Schedule,
    /// Tracks by the position of their clock. Elements with errors have none.
    tracks: Vec<Option<Track>>,
    /// The parts of the simple duration where a track changes.
    parts: Vec<Option<Vec<f64>>>,
    /// For each track, the value that the rules of the document give its
    /// property, and whether an important one does.
    bases: Vec<(Option<String>, bool)>,
    /// Decoded pictures of the document, by element.
    pictures: HashMap<usize, Held>,
    /// The pixels of these pictures.
    held: usize,
    /// When one of the pictures in the last frame changes.
    turn: Option<f64>,
    /// Boxes of foreign elements and the pixels that were laid out for them.
    foreign: Option<(Vec<Slot>, Insets)>,
    /// The style elements in use and the fonts that they carry.
    fonts: Option<(Vec<usize>, Option<crate::fonts::Book>)>,
}

/// A picture that stays decoded between frames.
struct Held {
    /// The address that it came from.
    key: u64,
    source: picture::Cached,
    pixels: usize,
    /// The animations of an embedded document.
    inner: Option<Box<Timeline>>,
}

/// New values of one frame.
#[derive(Default)]
pub(super) struct Frame {
    /// Presentation values, which win over the style sheets.
    pub(super) values: HashMap<usize, Vec<(String, String)>>,
    /// Tracks that move their target, in the order of their effect.
    motions: Vec<(usize, Moment)>,
}

fn reference(node: &Node) -> Option<&str> {
    node.attr("href").or_else(|| node.attr("xlink:href"))
}

impl Timeline {
    /// A drawing without animation elements can still have moving pictures.
    fn new(nodes: &[Node], rules: &[Vec<stylesheet::Block>], given: &[(usize, Given)]) -> Self {
        let elements: Vec<usize> = (0..nodes.len()).filter(|&at| animates(&nodes[at].name)).collect();
        let mut ids: HashMap<&str, usize> = HashMap::new();
        for (at, node) in nodes.iter().enumerate() {
            if let Some(id) = node.attr("id").filter(|id| !id.is_empty()) { ids.entry(id).or_insert(at); }
        }
        let named = |address: &str| crate::svg_reference::fragment(address.trim()).and_then(|id| ids.get(id)).copied();
        let tracks: Vec<Option<Track>> = elements.iter().map(|&at| {
            let node = &nodes[at];
            let target = match reference(node) { Some(address) => named(address), None => node.parent }?;
            let mut path = node.attr("path").map(|text| PathSource::Data(text.into()));
            if let Some(&child) = node.children.iter().find(|&&child| nodes[child].name == "mpath") {
                path = Some(PathSource::Element(reference(&nodes[child]).and_then(named)?));
            }
            Track::new(node, target, &nodes[target].name, path)
        }).collect();
        let find = |id: &str| ids.get(id).and_then(|at| elements.binary_search(at).ok());
        // The page counts elements only, not the text between them.
        let numbers = if given.is_empty() { Vec::new() } else { foreign::numbered(nodes) };
        let schedule = Schedule::new(elements.iter().map(|&at| {
            let extra = numbers.get(at).and_then(|number| given.iter().find(|(element, _)| element == number));
            (Timing::read(|key| nodes[at].attr(key)), extra.map(|(_, given)| given.clone()).unwrap_or_default())
        }), &find);
        let parts = tracks.iter().map(|track| track.as_ref().and_then(Track::parts)).collect();
        let bases = tracks.iter().map(|track| {
            let Some(Track { target, effect: Effect::Set(key), .. }) = track else { return (None, false) };
            let inline = nodes[*target].attr("style").and_then(|text| declarations(text).ok()).unwrap_or_default();
            let blocks = rules.get(*target).into_iter().flatten().flat_map(|block| block.iter());
            let (value, pinned) = priority::winner(blocks.chain(&inline), key);
            (value.filter(|value| !value.contains("var(")).map(str::to_owned), pinned)
        }).collect();
        Self { schedule, tracks, parts, bases, pictures: HashMap::new(), held: 0, turn: None, foreign: None, fonts: None }
    }

    /// Change the attributes to those of a document time.
    fn apply(&mut self, time: f64, nodes: &mut [Node], records: Option<&[Option<&ComputedValues>]>, work: &mut Work<'_>) -> ImageResult<Frame> {
        self.schedule.advance(time, &mut || work.tick(1))?;
        self.turn = None;
        let mut active: Vec<(f64, usize, Moment)> = (0..self.tracks.len()).filter(|&at| self.tracks[at].is_some())
            .filter_map(|at| self.schedule.moment(at).map(|(begin, moment)| (begin, at, moment))).collect();
        // The element that began last has the last word.
        active.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut frame = Frame::default();
        for (_, at, moment) in active {
            let Some(track) = &self.tracks[at] else { continue };
            let Effect::Set(key) = &track.effect else {
                frame.motions.push((at, moment));
                continue;
            };
            let record = records.and_then(|records| records[track.target]);
            if record.map_or(self.bases[at].1, |record| record.is_pinned(key)) { continue; }
            let node = &mut nodes[track.target];
            let list = frame.values.entry(track.target).or_default();
            let below = list.iter().find(|(name, _)| name == key).map(|(_, value)| value.clone())
                .or_else(|| record.map_or_else(|| self.bases[at].0.clone(), |record| record.current(key))
                    // Values of an animation have the form of the attribute.
                    .and_then(|value| if key == "d" { presentation::path_data(&value)?.map(|data| data.to_string()) } else { Some(value) }))
                .or_else(|| node.attr(key).map(str::to_owned)).unwrap_or_else(|| initial(key).to_owned());
            work.tick(below.len() + track.values.len())?;
            let Some(value) = track.apply(key, moment, &below) else { continue };
            work.tick(value.len())?;
            for attributes in [&mut node.attrs, list] {
                match attributes.iter_mut().find(|(name, _)| name == key) {
                    Some((_, old)) => old.clone_from(&value),
                    None => attributes.push((key.clone(), value.clone())),
                }
            }
        }
        Ok(frame)
    }

    /// The document time of the next change. None is a drawing at rest.
    pub(crate) fn next(&self) -> Option<f64> {
        let steps = (0..self.tracks.len()).filter(|&at| self.tracks[at].is_some())
            .filter_map(|at| self.schedule.step(at, self.parts[at].as_deref()));
        self.schedule.upcoming().into_iter().chain(steps).chain(self.turn).min_by(f64::total_cmp)
    }
}

/// The value of an attribute that is not there.
fn initial(key: &str) -> &'static str {
    match key {
        "opacity" | "fill-opacity" | "stroke-opacity" | "stop-opacity" | "flood-opacity" | "stroke-width" => "1",
        "fill" | "color" | "stop-color" | "flood-color" => "black",
        "stroke" => "none",
        "lighting-color" => "white",
        "font-size" => "16",
        "width" | "height" => "100%",
        _ if key.ends_with("ransform") => "",
        _ => "0",
    }
}

impl ComputedValues {
    /// The value that the page gives a property, as attribute text.
    fn current(&self, key: &str) -> Option<String> {
        let values = self.paint.as_ref()?.values.as_deref()?;
        let paint = match key {
            "fill" => &values.fill,
            "stroke" => &values.stroke,
            "color" => return values.color.map(|color| format!("#{:06x}{:02x}", color & 0xffffff, color >> 24)),
            _ => return values.declared().chain(values.inherited()).find(|(name, _)| *name == key).and_then(|(_, value)| value).map(str::to_owned),
        };
        match paint {
            Paint::Color(ParsedColor::Solid(color)) => Some(format!("#{:06x}{:02x}", color & 0xffffff, color >> 24)),
            Paint::None => Some("none".into()),
            _ => None,
        }
    }
}

/// What a drawing shows at a time of its document.
#[derive(Clone, Copy)]
pub(super) struct Playhead<'a> {
    pub(super) timeline: &'a std::cell::RefCell<Option<Timeline>>,
    pub(super) time: f64,
}

impl Playhead<'_> {
    /// Whether no frame of the drawing has been drawn yet.
    pub(super) fn begins(self) -> bool { self.timeline.borrow().is_none() }

    /// Read the animations of a document, whose rules give the first values.
    pub(super) fn begin(self, nodes: &[Node], rules: &[Vec<stylesheet::Block>], given: &[(usize, Given)]) { *self.timeline.borrow_mut() = Some(Timeline::new(nodes, rules, given)); }

    /// The pixels of pictures that wait for the next frame.
    pub(super) fn held(self) -> usize { self.timeline.borrow().as_ref().map_or(0, |timeline| timeline.held) }

    /// A picture that an earlier frame has decoded.
    pub(super) fn picture(self, index: usize, key: u64) -> Option<picture::Cached> {
        self.timeline.borrow().as_ref()?.pictures.get(&index).filter(|held| held.key == key).map(|held| held.source.clone())
    }

    pub(super) fn keep(self, index: usize, key: u64, source: &picture::Cached, pixels: usize) {
        if let Some(timeline) = self.timeline.borrow_mut().as_mut() {
            let old = timeline.pictures.insert(index, Held { key, source: source.clone(), pixels, inner: None });
            timeline.held = timeline.held + pixels - old.map_or(0, |old| old.pixels);
        }
    }

    /// The pixels of foreign elements while their boxes stay the same.
    pub(super) fn foreign(self, slots: &[Slot]) -> Option<Insets> {
        self.timeline.borrow().as_ref()?.foreign.as_ref().filter(|(old, _)| old == slots).map(|(_, insets)| insets.clone())
    }

    /// The fonts of the document while the same style elements apply.
    pub(super) fn fonts(self, sheets: &[usize]) -> Option<Option<crate::fonts::Book>> {
        self.timeline.borrow().as_ref()?.fonts.as_ref().filter(|(old, _)| old == sheets).map(|(_, fonts)| fonts.clone())
    }

    pub(super) fn keep_fonts(self, sheets: Vec<usize>, fonts: Option<crate::fonts::Book>) {
        if let Some(timeline) = self.timeline.borrow_mut().as_mut() { timeline.fonts = Some((sheets, fonts)); }
    }

    pub(super) fn keep_foreign(self, slots: Vec<Slot>, insets: &Insets) {
        if let Some(timeline) = self.timeline.borrow_mut().as_mut() { timeline.foreign = Some((slots, insets.clone())); }
    }

    /// Draw a document inside of this one, at the same time.
    pub(super) fn within<T>(self, index: usize, draw: impl FnOnce(Playhead<'_>) -> T) -> T {
        let inner = self.timeline.borrow_mut().as_mut().and_then(|timeline| timeline.pictures.get_mut(&index)?.inner.take());
        let inner = std::cell::RefCell::new(inner.map(|inner| *inner));
        let out = draw(Playhead { timeline: &inner, time: self.time });
        let inner = inner.into_inner();
        self.wait(inner.as_ref().and_then(Timeline::next));
        if let Some(held) = self.timeline.borrow_mut().as_mut().and_then(|timeline| timeline.pictures.get_mut(&index)) { held.inner = inner.map(Box::new); }
        out
    }

    /// The frame of a picture file at this time.
    pub(super) fn frame(self, animation: &super::super::Animation) -> Arc<Bitmap> {
        // A time that was rounded down still reaches its frame.
        let (at, next) = animation.frame_at((self.time.max(0.) * 1000. + 1e-6) as u128);
        self.wait(next.map(|next| next as f64 / 1000.));
        animation.frames[at].bitmap.clone()
    }

    /// Note when a picture changes next.
    fn wait(self, next: Option<f64>) {
        if let Some(timeline) = self.timeline.borrow_mut().as_mut() {
            timeline.turn = timeline.turn.into_iter().chain(next).min_by(f64::total_cmp);
        }
    }

    pub(super) fn apply(self, nodes: &mut [Node], records: Option<&[Option<&ComputedValues>]>, work: &mut Work<'_>) -> ImageResult<Frame> {
        self.timeline.borrow_mut().as_mut().map_or_else(|| Ok(Frame::default()), |timeline| timeline.apply(self.time, nodes, records, work))
    }
}

impl Renderer<'_> {
    /// Resolve the motions of a frame against the final styles.
    pub(super) fn move_targets(&mut self, playhead: Playhead<'_>, frame: &Frame) -> ImageResult<()> {
        let timeline = playhead.timeline.borrow();
        let Some(timeline) = timeline.as_ref() else { return Ok(()) };
        for &(at, moment) in &frame.motions {
            let Some(track) = &timeline.tracks[at] else { continue };
            let Some(matrix) = self.motion(track, moment)? else { continue };
            let below = self.motions.get(&track.target).copied().filter(|_| track.sum).unwrap_or(Matrix::ID);
            self.motions.insert(track.target, below.multiply(matrix)?);
        }
        Ok(())
    }

    fn motion(&mut self, track: &Track, moment: Moment) -> ImageResult<Option<Matrix>> {
        let Effect::Motion { turn, path, points } = &track.effect else { return Ok(None) };
        let mut vertices = marker::Vertices::default();
        let outline = match path {
            Some(PathSource::Data(text)) => trace_path(text, Matrix::ID, &mut self.work, Some(&mut vertices))?,
            Some(PathSource::Element(at)) if self.nodes[*at].name == "path" => {
                let text = presentation::path_of(&self.nodes[*at], &self.styles[*at]).to_owned();
                trace_path(&text, Matrix::ID, &mut self.work, Some(&mut vertices))?
            }
            Some(PathSource::Element(at)) if matches!(self.nodes[*at].name.as_str(), "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon") => {
                let style = self.styles[*at].clone();
                shape(&self.nodes[*at], &style, Matrix::ID, self.viewport, &mut self.work)?
            }
            Some(PathSource::Element(_)) => return Ok(None),
            None => {
                let points: Vec<Point> = track.values.iter().filter_map(|value| match value {
                    Value::Numbers(numbers, _) => Some((numbers[0], numbers[1])),
                    _ => None,
                }).collect();
                vec![Contour { points, closed: false }]
            }
        };
        let Some(line) = text_path::Line::new(outline, &mut self.work)? else { return Ok(None) };
        let length = line.length();
        // Places on the line, which the timing treats like any other value.
        let stops: Vec<f64> = match points {
            Some(points) => points.iter().map(|part| part * length).collect(),
            None if track.mode == Mode::Paced => vec![0., length],
            None => line.distances(vertices.points()),
        };
        if track.times.as_ref().is_some_and(|times| track.mode != Mode::Paced && times.len() != stops.len()) { return Ok(None); }
        let stops: Vec<Value> = stops.into_iter().map(|stop| Value::Numbers(vec![stop], vec![String::new(); 2])).collect();
        let Some(Value::Numbers(place, _)) = track.sample(&stops, track.times.as_deref(), moment.phase) else { return Ok(None) };
        let (mut point, direction) = line.at(place[0]);
        if track.accumulate {
            let end = line.at(length).0;
            point = (point.0 + end.0 * moment.iteration, point.1 + end.1 * moment.iteration);
        }
        let angle = match turn {
            Turn::Fixed(angle) => angle.to_radians(),
            Turn::Follow(more) => direction.1.atan2(direction.0) + more.to_radians(),
        };
        let (sin, cos) = angle.sin_cos();
        Ok(Some(Matrix([cos, sin, -sin, cos, point.0, point.1])))
    }
}

/// The source of an SVG file, which draws its own frames.
#[derive(Debug)]
pub struct Film {
    source: Vec<u8>,
    /// Whether its elements for animations say how it looks.
    timed: bool,
    moves: bool,
    own: OwnSize,
    drawn: std::sync::Mutex<Vec<Drawn>>,
    course: std::sync::Mutex<Course>,
}

/// How a file moves on a page.
#[derive(Debug, Default)]
struct Course {
    /// The frames that places show, and their times. A file can be in several
    /// places, which began at different times.
    frames: Vec<(std::sync::Weak<Bitmap>, f64)>,
    /// The pixels of a frame that took too long. Larger ones are not tried.
    too_large: Option<usize>,
    /// Frames leave most of the time to the rest of the page.
    rest: Option<std::time::Instant>,
}

/// The file at another size.
#[derive(Debug)]
struct Drawn {
    size: (usize, usize),
    zoom: f64,
    time: f64,
    /// None if it cannot be drawn.
    picture: Option<std::sync::Arc<Bitmap>>,
    /// Whether the last frame showed it.
    seen: bool,
}

/// The sizes of one file that are kept while nothing shows them.
const UNSEEN: usize = 2;

impl Film {
    fn new(data: &[u8], timed: bool) -> ImageResult<Self> {
        let mut source = Vec::new();
        source.try_reserve_exact(data.len()).map_err(|_| "Cannot retain an SVG file.")?;
        source.extend_from_slice(data);
        Ok(Self { source, timed, moves: false, own: OwnSize::default(), drawn: Default::default(), course: Default::default() })
    }

    pub(crate) fn bytes(&self) -> usize { self.source.len() }

    /// Whether the file has another frame after its first one.
    pub(crate) fn moves(&self) -> bool { self.moves }

    /// What the file says about its size.
    pub(crate) fn extent(&self) -> super::super::natural_size::Extent { self.own.extent }

    /// The pixels at a document time in seconds, at the size of the file.
    pub(crate) fn frame(&self, time: f64, timeline: &std::cell::RefCell<Option<Timeline>>, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Bitmap> {
        self.paint(Target { playhead: Some(Playhead { timeline, time }), ..Target::default() }, check)
    }

    fn paint(&self, target: Target<'_>, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Bitmap> {
        match rasterize(&self.source, target, None, check)? {
            SvgRaster::Painted(bitmap) => Ok(bitmap),
            SvgRaster::Empty(..) => Err("SVG image dimensions must be positive.".into()),
        }
    }

    /// A frame in pixels of the page, with this many for a CSS pixel.
    /// https://www.w3.org/TR/css-images-3/#sizing
    pub(crate) fn at_size(&self, size: (usize, usize), zoom: f64, time: f64, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Bitmap> {
        // Without a `viewBox` a file of a certain size is stretched.
        let follows = self.own.view_box || matches!(self.own.extent, super::super::natural_size::Extent::Sides(_));
        let timeline = std::cell::RefCell::new(None);
        let playhead = self.timed.then_some(Playhead { timeline: &timeline, time });
        self.paint(if follows { Target { used: Some(size), zoom: Some(zoom), playhead, ..Target::default() } }
            else { Target { canvas: Some(size), playhead, ..Target::default() } }, check)
    }

    fn course(&self) -> std::sync::MutexGuard<'_, Course> { self.course.lock().unwrap_or_else(std::sync::PoisonError::into_inner) }

    /// A place shows this picture as the frame of a time.
    pub(crate) fn shows(&self, picture: &std::sync::Arc<Bitmap>, time: f64) {
        let frames = &mut self.course().frames;
        frames.retain(|(picture, _)| picture.strong_count() > 0);
        if frames.try_reserve(1).is_ok() { frames.push((std::sync::Arc::downgrade(picture), time)); }
    }

    /// The time of a picture that a place shows. The first frame has none.
    pub(crate) fn time_of(&self, picture: &Bitmap) -> f64 {
        // A place in the list keeps its address from being used again.
        self.course().frames.iter().find(|(frame, _)| std::ptr::eq(frame.as_ptr(), picture)).map_or(0., |&(_, time)| time)
    }

    /// Whether frames of so many pixels are drawn in time.
    pub(crate) fn keeps_up(&self, pixels: usize) -> bool { self.course().too_large.is_none_or(|large| pixels < large) }

    pub(crate) fn too_large(&self, pixels: usize) {
        let large = &mut self.course().too_large;
        *large = Some(large.map_or(pixels, |large| large.min(pixels)));
    }

    /// The next frame waits until then.
    pub(crate) fn rest(&self) -> Option<std::time::Instant> { self.course().rest }

    pub(crate) fn rest_until(&self, rest: std::time::Instant) { self.course().rest = Some(rest); }

    fn pictures(&self) -> std::sync::MutexGuard<'_, Vec<Drawn>> { self.drawn.lock().unwrap_or_else(std::sync::PoisonError::into_inner) }

    /// The kept picture of a size, if it was drawn before.
    pub(crate) fn drawn(&self, size: (usize, usize), zoom: f64, time: f64) -> Option<Option<std::sync::Arc<Bitmap>>> {
        let mut pictures = self.pictures();
        let found = pictures.iter_mut().find(|drawn| drawn.size == size && drawn.zoom == zoom && drawn.time == time)?;
        found.seen = true;
        Some(found.picture.clone())
    }

    /// Keep a picture. Later frames that no place shows any more go.
    pub(crate) fn keep(&self, size: (usize, usize), zoom: f64, time: f64, picture: Option<std::sync::Arc<Bitmap>>) {
        let mut pictures = self.pictures();
        if self.moves {
            let course = self.course();
            pictures.retain(|drawn| drawn.time == 0. || course.frames.iter().any(|(frame, time)| *time == drawn.time && frame.strong_count() > 0));
        }
        if pictures.try_reserve(1).is_ok() { pictures.push(Drawn { size, zoom, time, picture, seen: true }); }
    }

    /// The pixels of all kept pictures.
    pub(crate) fn held(&self) -> usize { self.pictures().iter().filter_map(|drawn| Some(drawn.picture.as_ref()?.pixels.len())).sum() }

    /// After a frame, forget what it did not show, except the newest few.
    pub(crate) fn settle(&self, all: bool) {
        let mut pictures = self.pictures();
        let mut extra = pictures.iter().filter(|drawn| !drawn.seen).count().saturating_sub(if all { 0 } else { UNSEEN });
        pictures.retain(|drawn| {
            let goes = !drawn.seen && extra > 0;
            extra -= usize::from(goes);
            !goes
        });
        for drawn in pictures.iter_mut() { drawn.seen = false; }
    }
}

/// Whether markup can change over time. Most files have no animation, and one
/// look tells.
pub(super) fn moving(data: &[u8]) -> bool {
    let named = |word: &[u8]| data.windows(word.len() + 1).any(|part| matches!(part[0], b'<' | b':') && &part[1..] == word);
    [&b"animate"[..], b"set", b"discard"].iter().any(|word| named(word))
        || [&b"image"[..], b"feImage"].iter().any(|word| named(word)) && data.windows(5).any(|part| part.eq_ignore_ascii_case(b"data:"))
}

/// An SVG file as it is at the begin of its document time, and its source.
pub(in crate::image) fn decode_file(data: &[u8], check: &dyn Fn() -> ImageResult<()>) -> ImageResult<super::super::DecodedImage> {
    let (timeline, own) = (std::cell::RefCell::new(None), std::cell::Cell::new(OwnSize::default()));
    let mut film = Film::new(data, moving(data))?;
    let target = Target { own: Some(&own), ..Target::default() };
    let first = film.timed.then(|| film.paint(Target { playhead: Some(Playhead { timeline: &timeline, time: 0. }), ..target }, check).ok()).flatten();
    film.timed = first.is_some();
    let first = match first { Some(first) => first, None => film.paint(target, check)? };
    film.own = own.get();
    film.moves = timeline.borrow().as_ref().is_some_and(|timeline| film.timed && timeline.next().is_some());
    let mut image = super::super::DecodedImage::still(first);
    let frame = super::super::ImageFrame { bitmap: image.bitmap.clone(), delay_ms: 0 };
    image.animation = Some(std::sync::Arc::new(super::super::Animation { frames: vec![frame], plays: None, film: Some(film) }));
    Ok(image)
}

