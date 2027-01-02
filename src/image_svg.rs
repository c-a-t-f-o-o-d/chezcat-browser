//! Original static SVG image renderer. XML, geometry, curve flattening,
//! scan conversion and compositing are implemented here without an SVG library.
//! SVG images cannot execute scripts, resolve entities, or fetch resources.
//! References: https://www.w3.org/TR/SVG2/ and SVG path implementation notes.
//! Static clipping/masking follows https://www.w3.org/TR/css-masking-1/.

use super::{dimensions, pixel, reserved, Bitmap, ImageResult};
use crate::css::ParsedColor;
use std::collections::HashMap;
use std::sync::Arc;

#[path="image_svg_dash.rs"]
mod dash;
#[path="image_svg_length.rs"]
mod length;
#[path="image_svg_presentation.rs"]
mod presentation;
#[path="image_svg_xml.rs"]
mod xml;
use xml::{parse_xml, read_xml, SVG_NAMESPACE, XLINK_NAMESPACE};
pub(super) use xml::looks_like;
#[path="image_svg_selector.rs"]
mod selector;
#[path="image_svg_stylesheet.rs"]
mod stylesheet;
#[path="image_svg_supports.rs"]
mod supports;
pub(crate) use supports::declaration as follows;
use stylesheet::declarations;
#[path="image_svg_transform.rs"]
mod transforms;
#[path = "image_svg_clip_shape.rs"]
mod clip_shape;
use clip_shape::ClipPath;
#[path = "image_svg_mask.rs"]
mod masks;
#[path="image_svg_filter.rs"]
mod filter;
#[path="image_svg_coverage.rs"]
mod coverage;
use coverage::{clip_pixels, copied, fill, linear_light, mask_pixels, restore_outside, Clip, Rect};
#[path="image_svg_picture.rs"]
mod picture;
#[path="image_svg_foreign.rs"]
mod foreign;
pub(crate) use foreign::{decode as decode_with_insets, slots, Inset, Insets, Place, Placed, Slot};
#[path="image_svg_document.rs"]
mod document;
pub(crate) use document::content;
#[path="image_svg_pattern.rs"]
mod pattern;
#[path="image_svg_marker.rs"]
mod marker;
#[path = "image_svg_text_color.rs"]
mod text_color;
#[path="image_svg_text.rs"]
mod text;
#[path = "image_svg_text_flow.rs"]
mod text_flow;
#[path="image_svg_text_style.rs"]
mod text_style;
#[path = "image_svg_priority.rs"]
mod priority;
#[path = "image_svg_animation.rs"]
mod animation;
pub(crate) use animation::{animates, clock as timing, Film, Timeline};
pub(super) use animation::decode_file;
#[path = "image_svg_text_path.rs"]
mod text_path;
#[path = "image_svg_text_measure.rs"]
mod text_measure;
pub(crate) use text_measure::{placed_text, PlacedText};
#[path = "image_svg_measure.rs"]
mod measure;
pub(crate) use measure::{element_box, element_shape, own_shape, placed_elements, BoxParts, PlacedElement, ShapeOutline, SHAPE_ATTRIBUTES};
#[path="image_svg_geometry.rs"]
mod geometry;
#[path = "image_svg_blend.rs"]
mod svg_blend;
pub(crate) use svg_blend::BlendMode;
#[path="image_svg_computed_paint.rs"]
mod computed_paint;
pub(crate) use computed_paint::PaintValues;
#[path="image_svg_hit.rs"]
mod hit;
pub(crate) use hit::{Drawing, DrawnElement, DrawnSource, View};
#[path = "image_svg_glyph.rs"]
mod glyph;
pub(crate) use glyph::{GlyphDocument, GlyphView};
#[path = "image_svg_sprite.rs"]
mod sprite;
pub(crate) use sprite::Sprite;
pub(crate) use picture::{data_moves, LoadedPicture};

const MAX_SOURCE: usize = 8 * 1024 * 1024; // Embedded pictures take most of a large document.
const MAX_INLINE: usize = 1024 * 1024;
const MAX_EXPANDED: usize = 1024 * 1024;
const MAX_NODES: usize = 32_768;
const MAX_DEPTH: usize = 64;
const MAX_SEGMENTS: usize = 1024 * 1024;
const MAX_WORK: usize = 64 * 1024 * 1024;
const MAX_LAYERS: usize = 8 * 1024 * 1024; // Pixels shared by opacity, clipping and mask groups.
const MAX_FILTERED: usize = 12 * 1024 * 1024; // Pixels of 8 bytes held by filter results at one time.
const SAMPLES: usize = 4;

type Point = (f64, f64);
type Attributes = Vec<(String, String)>;

#[derive(Clone)]
struct Node {
    name: String,
    attrs: Attributes,
    children: Vec<usize>,
    parent: Option<usize>,
    text: String,
}

impl Node {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

struct Work<'a> {
    left: usize,
    since_check: usize,
    segments: usize,
    clips: usize,
    layers: usize,
    filtered: usize,
    /// The part of the current canvas that painting can change, and the part
    /// that it did change.
    scissor: Rect,
    damage: Rect,
    /// The remaining work of the document that embeds this one.
    parent: Option<&'a std::cell::Cell<usize>>,
    check: &'a dyn Fn() -> ImageResult<()>,
}

impl Drop for Work<'_> {
    fn drop(&mut self) {
        if let Some(parent) = self.parent {
            parent.set(self.left);
        }
    }
}

impl Work<'_> {
    fn tick(&mut self, count: usize) -> ImageResult<()> {
        self.left = self
            .left
            .checked_sub(count)
            .ok_or("SVG rendering work limit reached.")?;
        self.since_check += count;
        if self.since_check >= 8192 {
            (self.check)()?;
            self.since_check = 0;
        }
        Ok(())
    }
    fn segment(&mut self) -> ImageResult<()> {
        self.segments += 1;
        if self.segments > MAX_SEGMENTS {
            return Err("SVG path segment limit reached (1048576).".into());
        }
        self.tick(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Matrix([f64; 6]);
impl Matrix {
    const ID: Self = Self([1., 0., 0., 1., 0., 0.]);
    fn point(self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        (a * p.0 + c * p.1 + e, b * p.0 + d * p.1 + f)
    }
    fn multiply(self, other: Self) -> ImageResult<Self> {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = other.0;
        let value = Self([
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        ]);
        if value.0.iter().any(|v| !v.is_finite() || v.abs() > 1e12) {
            return Err("SVG transform exceeds its finite-coordinate limit.".into());
        }
        Ok(value)
    }
    fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if !det.is_finite() || det.abs() < 1e-16 {
            return None;
        }
        Some(Self([
            d / det,
            -b / det,
            -c / det,
            a / det,
            (c * f - d * e) / det,
            (b * e - a * f) / det,
        ]))
    }
}

struct Numbers<'a> {
    text: &'a str,
    at: usize,
}
impl<'a> Numbers<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }
    fn spaces(&mut self) {
        while self
            .text
            .as_bytes()
            .get(self.at)
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b',')
        {
            self.at += 1;
        }
    }
    fn more(&mut self) -> bool {
        self.spaces();
        self.at < self.text.len()
    }
    fn number(&mut self)->ImageResult<f64> {
        self.finite()?.ok_or_else(|| "SVG expected a finite number.".into())
    }
    /// A number, None for a syntax error, or an error beyond the limit.
    fn finite(&mut self) -> ImageResult<Option<f64>> {
        let Ok(value) = self.raw_number() else {
            return Ok(None);
        };
        if !value.is_finite()||value.abs()>1e7{return Err("SVG coordinate exceeds its finite 10-million-unit limit.".into());}
        Ok(Some(value))
    }
    /// All parameters of one path segment. None is a syntax error.
    fn parameters(&mut self, command: u8) -> ImageResult<Option<[f64; 7]>> {
        let count = match command {
            b'Z' => 0,
            b'H' | b'V' => 1,
            b'M' | b'L' | b'T' => 2,
            b'S' | b'Q' => 4,
            b'C' => 6,
            b'A' => 7,
            _ => return Ok(None),
        };
        let mut out = [0.; 7];
        for (at, value) in out.iter_mut().enumerate().take(count) {
            let next = if command == b'A' && matches!(at, 3 | 4) {
                self.flag().ok().map(f64::from)
            } else {
                self.finite()?
            };
            let Some(next) = next else {
                return Ok(None);
            };
            *value = next;
        }
        Ok(Some(out))
    }
    fn raw_number(&mut self)->ImageResult<f64> {
        self.spaces();
        let start = self.at;
        let b = self.text.as_bytes();
        if b.get(self.at).is_some_and(|v| matches!(*v, b'+' | b'-')) {
            self.at += 1;
        }
        let mut digits = 0;
        while b.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
            digits += 1;
        }
        if b.get(self.at) == Some(&b'.') {
            self.at += 1;
            while b.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return Err("SVG expected a finite number.".into());
        }
        if b.get(self.at).is_some_and(|v| matches!(*v, b'e' | b'E')) {
            let mut end = self.at + 1;
            if b.get(end).is_some_and(|v| matches!(*v, b'+' | b'-')) {
                end += 1;
            }
            // Without digits the letter starts a unit such as em.
            while b.get(end).is_some_and(u8::is_ascii_digit) {
                end += 1;
                self.at = end;
            }
        }
        let value = self.text[start..self.at]
            .parse::<f64>()
            .map_err(|_| "Invalid SVG number.")?;
        Ok(value)
    }
    fn flag(&mut self) -> ImageResult<bool> {
        self.spaces();
        let value = self.text.as_bytes().get(self.at).copied();
        self.at += 1;
        match value {
            Some(b'0') => Ok(false),
            Some(b'1') => Ok(true),
            _ => Err("SVG arc flags must be 0 or 1.".into()),
        }
    }
}

/// A short list of numbers. None is a syntax error.
fn numbers(text: &str) -> ImageResult<Option<Vec<f64>>> {
    let mut reader = Numbers::new(text);
    let mut out = Vec::new();
    while reader.more() {
        let Some(value) = reader.finite()?.filter(|_| out.len() < 16) else {
            return Ok(None);
        };
        out.push(value);
    }
    Ok(Some(out))
}

/// An invalid transform list has no effect.
fn transform(text: Option<&str>) -> ImageResult<Matrix> {
    Ok(text.map_or(Ok(None), transform_list)?.unwrap_or(Matrix::ID))
}

fn transform_list(text: &str) -> ImageResult<Option<Matrix>> {
    let mut reader = Numbers::new(text);
    let mut matrix = Matrix::ID;
    let mut count = 0;
    while reader.more() {
        count += 1;
        if count > 64 {
            return Err("SVG transform-list limit reached.".into());
        }
        let start = reader.at;
        while reader
            .text
            .as_bytes()
            .get(reader.at)
            .is_some_and(u8::is_ascii_alphabetic)
        {
            reader.at += 1;
        }
        let name = &text[start..reader.at];
        reader.spaces();
        if text.as_bytes().get(reader.at) != Some(&b'(') {
            return Ok(None);
        }
        reader.at += 1;
        let Some(end) = text[reader.at..].find(')').map(|end| reader.at + end) else {
            return Ok(None);
        };
        let Some(values) = numbers(&text[reader.at..end])? else {
            return Ok(None);
        };
        reader.at = end + 1;
        let next = match (name, values.as_slice()) {
            ("matrix", [a, b, c, d, e, f]) => Matrix([*a, *b, *c, *d, *e, *f]),
            ("translate", [x]) => Matrix([1., 0., 0., 1., *x, 0.]),
            ("translate", [x, y]) => Matrix([1., 0., 0., 1., *x, *y]),
            ("scale", [x]) => Matrix([*x, 0., 0., *x, 0., 0.]),
            ("scale", [x, y]) => Matrix([*x, 0., 0., *y, 0., 0.]),
            ("rotate", [angle]) | ("rotate", [angle, _, _]) => {
                let angle = angle.to_radians();
                let (s, c) = angle.sin_cos();
                let (cx, cy) = if values.len() == 3 {
                    (values[1], values[2])
                } else {
                    (0., 0.)
                };
                Matrix([c, s, -s, c, cx - c * cx + s * cy, cy - s * cx - c * cy])
            }
            ("skewX", [angle]) => Matrix([1., 0., angle.to_radians().tan(), 1., 0., 0.]),
            ("skewY", [angle]) => Matrix([1., angle.to_radians().tan(), 0., 1., 0., 0.]),
            _ => return Ok(None),
        };
        matrix = matrix.multiply(next)?;
    }
    Ok(Some(matrix))
}

/// Read a length attribute. Invalid values use the default.
fn number_attr(node: &Node, key: &str, default: f64, reference: f64, units: length::Units) -> ImageResult<f64> {
    let value = node.attr(key).map_or(Ok(None), |text| length::parse(text, false, units))?;
    value.map_or(Ok(default), |value| value.resolve(reference))
}

/// Read a size attribute. A negative size is an error and uses the default.
fn size_attr(node: &Node, key: &str, default: f64, reference: f64, units: length::Units) -> ImageResult<f64> {
    let value = node.attr(key).map_or(Ok(None), |text| length::parse(text, false, units))?;
    value.and_then(length::Length::nonnegative).map_or(Ok(default), |value| value.resolve(reference))
}

/// Paint used when a server reference cannot be resolved.
#[derive(Clone, Debug, PartialEq)]
enum Paint {
    None,
    Unavailable,
    Color(ParsedColor),
    /// A gradient or pattern, and the color if there is none.
    Server(Arc<str>, Option<ParsedColor>),
    /// The fill, or the stroke, of the element that instantiates this one.
    Context(bool),
}
fn gradient(node: &Node) -> bool {
    matches!(node.name.as_str(), "linearGradient" | "radialGradient")
}

#[derive(Clone, Copy)]
enum Cap {
    Butt,
    Round,
    Square,
}
#[derive(Clone, Copy)]
enum Join {
    Miter,
    Round,
    Bevel,
}

/// Typed geometry and paint from the document cascade, separate from author DOM.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ComputedValues {
    geometry: Option<Arc<geometry::Geometry>>,
    font: f64,
    root_font: f64,
    window: Option<Point>,
    letters: length::Letters,
    unknown: u16,
    paint:Option<PaintContext>,
    vector_effect: Option<bool>,
    /// Inherited page text values, shared by the complete inline image.
    text: Option<Arc<text_style::TextStyle>>,
    /// Custom properties for content from another file.
    variables: Option<stylesheet::Variables>,
    /// An element from another file, which brings its own declarations.
    foreign: bool,
    /// The picture file that the element names.
    picture: Option<Arc<LoadedPicture>>,
    /// The properties that important rules set, which no animation changes.
    pinned: priority::Pinned,
}
#[derive(Clone, Debug, PartialEq)]
struct PaintContext { values:Option<Arc<PaintValues>>,known:bool,color:u32,detached:bool }
impl PaintContext {
    /// No ancestor in this image carries the page cascade.
    fn root(&self,origin:Option<&Self>)->bool {self.detached||origin.is_none()}
    fn own_record(&self,origin:Option<&Self>)->bool {
        match (&self.values,origin.filter(|_|!self.detached).and_then(|origin|origin.values.as_ref())) {
            (Some(own),Some(parent))=>!Arc::ptr_eq(own,parent),
            (own,_)=>own.is_some(),
        }
    }
    /// Which of color, fill and stroke this element's own declarations set.
    /// Elements without paint declarations share their DOM parent's record.
    fn specified(&self,origin:Option<&Self>)->[bool;3] {
        if self.detached||origin.is_none() {return [true;3];}
        self.values.as_ref().filter(|_|self.own_record(origin)).map_or([false;3],|own|own.specified)
    }
}
impl ComputedValues {
    pub(crate) fn new(font: f64, root_font: f64) -> Self { Self { geometry:None,font,root_font,window:None,letters:[None;10],unknown:0,paint:None,vector_effect:Some(false),text:None,variables:None,foreign:false,picture:None,pinned:priority::Pinned::default() } }
    pub(crate) fn set_window(&mut self, window: Option<Point>) { self.window = window; }
    /// The sizes of letters and lines in the fonts of the element and the root.
    pub(crate) fn add_letters(&mut self, letters: [Option<f64>; 10]) {
        for (own, size) in self.letters.iter_mut().zip(letters) { *own = own.or(size); }
    }
    pub(crate) fn letters_in(text: &str) -> u16 { length::letters_in(text) }
    /// The units of letters and lines in the paint values of this element.
    pub(crate) fn letters_in_paint(&self) -> u16 {
        let values = self.paint.as_ref().and_then(|paint| paint.values.as_deref());
        values.map_or(0, |values| values.declared().chain(values.inherited()).filter_map(|(_, value)| value).fold(0, |found, value| found | length::letters_in(value)))
    }
    /// The record of an element from another file.
    pub(crate) fn foreign() -> Self { Self { foreign: true, ..Self::new(16., 16.) } }
    /// Pass custom properties and the window of an element to the content of
    /// another file that it draws.
    pub(crate) fn share(&mut self, variables: HashMap<String, String>, window: Option<&Self>) {
        if let Some(value) = window { (self.window, self.letters) = (value.window, value.letters); }
        if !variables.is_empty() { self.variables = Some(Arc::new(variables)); }
    }
    pub(crate) fn set_picture(&mut self, picture: Arc<LoadedPicture>) { self.picture = Some(picture); }
    /// Forget the window unless a value needs it, so that drawings without
    /// its units stay the same when the window changes.
    pub(crate) fn keep_window<'a>(&mut self, mut attributes: impl Iterator<Item = &'a str>) {
        let used = self.paint.as_ref().and_then(|paint| paint.values.as_deref())
            .is_some_and(|values| values.declared().chain(values.inherited()).filter_map(|(_, value)| value).any(length::uses_window));
        if !used && !attributes.any(length::uses_window) {
            self.window = None;
        }
    }
    pub(crate) fn property(name: &str) -> bool {
        name == "vector-effect" || geometry::property(name).is_some()
    }
    fn computed_tag(key:&str)->&'static str { if matches!(key,"cx"|"cy"|"r") {"circle"} else {"rect"} }
    pub(crate) fn valid(_tag:&str,key:&str,text:&str,_outer:bool)->ImageResult<bool> {
        if key == "vector-effect" {
            return Ok(vector_effect(text, Some(false)).is_some());
        }
        geometry::valid(Self::computed_tag(key),key,text,false)
    }
    pub(crate) fn apply(&mut self,parent:Option<&Self>,tag:&str,key:&str,text:&str,css:bool,outer:bool)->ImageResult<()> {
        if key == "vector-effect" {
            let value = vector_effect(text, parent.map_or(Some(false), |p| p.vector_effect));
            if value.is_some() || text.trim().eq_ignore_ascii_case("inherit") {
                self.vector_effect = value;
            }
            return Ok(());
        }
        let mut style=Style { geometry:self.geometry.take(),font_size:self.font,root_font_size:self.root_font,window:self.window,letters:self.letters,..Style::default() };
        let inherited_unknown=parent.map_or(0,|p|p.unknown);
        let parent=Style { geometry:parent.and_then(|p|p.geometry.clone()),..Style::default() };
        let result=geometry::apply(&mut style,&parent,if css {Self::computed_tag(key)}else{tag},key,text,css,outer);
        self.geometry=style.geometry;
        let bit=geometry::property(key).map_or(0,|n|1<<n);
        if result.is_err() || text.trim().eq_ignore_ascii_case("inherit") && inherited_unknown&bit!=0 {self.unknown|=bit;} else {self.unknown&=!bit;}
        Ok(())
    }
    pub(crate) fn set_paint(&mut self,values:Option<Arc<PaintValues>>,known:bool,color:u32){self.paint=Some(PaintContext{values,known,color,detached:false});}
    /// Stand in for the missing ancestors of a copied definition. All of its
    /// computed paint applies, including values it only inherited.
    pub(crate) fn detach(&mut self){if let Some(paint)=&mut self.paint {paint.detached=true;}}
    pub(crate) fn backing_records(&self)->[Option<(usize,usize)>;5] {
        let mut records=[None;5];
        records[4]=self.text_record();
        if let Some(g)=&self.geometry {records[0]=Some((Arc::as_ptr(g) as usize,std::mem::size_of::<geometry::Geometry>()+2*std::mem::size_of::<usize>()));}
        if let Some(p)=self.paint.as_ref().and_then(|p|p.values.as_ref()) {
            records[1]=Some((Arc::as_ptr(p) as usize,std::mem::size_of::<PaintValues>()+2*std::mem::size_of::<usize>()+p.declared_bytes()));
            for (at,value) in [&p.fill,&p.stroke].into_iter().enumerate() {if let Paint::Server(id,_)=value {records[at+2]=Some((Arc::as_ptr(id) as *const u8 as usize,(id.len()+3*std::mem::size_of::<usize>()-1)&!(std::mem::size_of::<usize>()-1)));}}
        }
        records
    }
    /// Local targets named by computed paint and presentation values.
    pub(crate) fn local_targets(&self)->impl Iterator<Item=&str> {
        self.paint.as_ref().and_then(|p|p.values.as_deref()).into_iter().flat_map(|p| {
            let servers=[&p.fill,&p.stroke].into_iter().filter_map(|paint|match paint {
                Paint::Server(id,_)=>Some(id.as_ref()),_=>None,
            });
            servers.chain(p.targets())
        })
    }
    pub(crate) fn mark_unknown(&mut self, key: &str) {
        if key == "vector-effect" { self.vector_effect = None; }
        if let Some(n) = geometry::property(key) { self.unknown |= 1 << n; }
    }
    /// The computed value of a geometry property as CSS writes it.
    pub(crate) fn geometry_text(own:Option<&Self>,key:&str)->ImageResult<String> {
        if own.is_some_and(|own|geometry::property(key).is_some_and(|n|own.unknown&(1<<n)!=0)) {return Err("SVG computed geometry is unavailable.".into());}
        geometry::text(own.and_then(|own|own.geometry.as_deref()),key)
    }
    pub(crate) fn resolve(&self,key:&str,reference:f64)->ImageResult<Option<f64>> {
        if geometry::property(key).is_some_and(|n|self.unknown&(1<<n)!=0) {return Err("SVG computed geometry is unavailable.".into());}
        geometry::resolve(&Style {geometry:self.geometry.clone(),..Style::default()},key,reference)
    }
}

// Unlike stroke-width, vector-effect does not inherit by default.
// Preserve an unavailable winner until the cascade can replace it. None is
// invalid unless the parent's own value is unavailable.
fn vector_effect(value: &str, parent: Option<bool>) -> Option<bool> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("non-scaling-stroke") {
        Some(true)
    } else if value.eq_ignore_ascii_case("inherit") {
        parent
    } else if ["none", "initial", "unset", "revert"].iter().any(|word| value.eq_ignore_ascii_case(word)) {
        Some(false)
    } else {
        None
    }
}

fn unsupported_effect() -> String {
    "Unsupported SVG vector-effect.".into()
}

#[derive(Clone)]
struct Style {
    color: u32,
    color_known:bool,
    fill: Paint,
    stroke: Paint,
    fill_alpha: f64,
    stroke_alpha: f64,
    opacity: f64,
    width: f64,
    non_scaling_stroke: bool,
    blend_mode: BlendMode,
    isolate: bool,
    geometry:Option<Arc<geometry::Geometry>>,
    geometry_unknown:u16,
    font_size:f64,
    root_font_size:f64,
    /// The size of the window. None is unavailable.
    window: Option<Point>,
    letters: length::Letters,
    text: Arc<text_style::TextStyle>,
    even_odd: bool,
    clip_even_odd: bool,
    clip: Option<ClipPath>,
    masks: masks::Masks,
    mask_alpha: bool,
    cap: Cap,
    join: Join,
    miter: f64,
    dash: Option<Arc<[f64]>>,
    dash_offset: f64,
    paint_order: [presentation::Layer; 3],
    markers: [Option<Arc<str>>; 3],
    transform: transforms::Transform,
    /// The `d` property. The outer None leaves the attribute in place.
    path: Option<Option<Arc<str>>>,
    filter: Option<Arc<[filter::Step]>>,
    effects: filter::Properties,
    /// color-interpolation. True mixes gradient colors and mask luminance in
    /// linear light.
    linear_light: bool,
    /// image-rendering. False keeps the samples of a picture visible.
    smooth: bool,
    variables: stylesheet::Variables,
    visible: bool,
    display: bool,
    overflow_visible: bool,
    stop_color: ParsedColor,
    stop_alpha: f64,
}
impl Style {
    fn units(&self) -> length::Units {
        length::Units { font: self.font_size, root: self.root_font_size, window: self.window, letters: self.letters }
    }
}
impl Default for Style {
    fn default() -> Self {
        Self {
            color: 0xff000000,
            color_known:true,
            fill: Paint::Color(ParsedColor::Solid(0xff000000)),
            stroke: Paint::None,
            fill_alpha: 1.,
            stroke_alpha: 1.,
            opacity: 1.,
            width: 1.,
            non_scaling_stroke: false,
            blend_mode: BlendMode::Normal,
            isolate: false,
            geometry:None,
            geometry_unknown:0,
            font_size:16.,
            root_font_size:16.,
            window: Some((0., 0.)),
            letters: [None; 10],
            text: Arc::default(),
            even_odd: false,
            clip_even_odd: false,
            clip: None,
            masks: masks::Masks::default(),
            mask_alpha: false,
            cap: Cap::Butt,
            join: Join::Miter,
            miter: 4.,
            dash: None,
            dash_offset: 0.,
            paint_order: presentation::NORMAL_ORDER,
            markers: [None, None, None],
            transform: transforms::Transform::default(),
            path: None,
            filter: None,
            effects: filter::Properties::default(),
            linear_light: false,
            smooth: true,
            variables: stylesheet::Variables::default(),
            visible: true,
            display: true,
            overflow_visible: false,
            stop_color: ParsedColor::Solid(0xff000000),
            stop_alpha: 1.,
        }
    }
}

impl Style {
    fn copy(&mut self, from: &Self, key: &str) {
        match key {
            "color" => {
                self.color = from.color;
                self.color_known = from.color_known;
            }
            "fill" => self.fill = from.fill.clone(),
            "stroke" => self.stroke = from.stroke.clone(),
            "opacity" => self.opacity = from.opacity,
            "fill-opacity" => self.fill_alpha = from.fill_alpha,
            "stroke-opacity" => self.stroke_alpha = from.stroke_alpha,
            "stroke-width" => self.width = from.width,
            "stroke-dasharray" => self.dash = from.dash.clone(),
            "stroke-dashoffset" => self.dash_offset = from.dash_offset,
            "paint-order" => self.paint_order = from.paint_order,
            "marker" => self.markers = from.markers.clone(),
            "marker-start" => self.markers[0] = from.markers[0].clone(),
            "marker-mid" => self.markers[1] = from.markers[1].clone(),
            "marker-end" => self.markers[2] = from.markers[2].clone(),
            "fill-rule" => self.even_odd = from.even_odd,
            "clip-rule" => self.clip_even_odd = from.clip_even_odd,
            "clip-path" => self.clip = from.clip.clone(),
            "mask-type" => self.mask_alpha = from.mask_alpha,
            "mask" | "mask-image" | "mask-mode" | "mask-composite" => self.masks.copy(&from.masks, key),
            "stroke-linecap" => self.cap = from.cap,
            "stroke-linejoin" => self.join = from.join,
            "stroke-miterlimit" => self.miter = from.miter,
            "display" => self.display = from.display,
            "overflow" => self.overflow_visible = from.overflow_visible,
            "visibility" => self.visible = from.visible,
            "stop-color" => {
                self.stop_color = from.stop_color.clone();
            }
            "stop-opacity" => self.stop_alpha = from.stop_alpha,
            "transform" | "transform-origin" | "transform-box" => self.transform.copy(&from.transform, key),
            "d" => self.path = Some(from.path.clone().flatten()),
            "filter" => self.filter = from.filter.clone(),
            "color-interpolation" => self.linear_light = from.linear_light,
            "image-rendering" => self.smooth = from.smooth,
            "color-interpolation-filters" | "flood-color" | "flood-opacity" | "lighting-color" => self.effects.copy(&from.effects, key),
            _ => {}
        }
    }

    // currentColor stays symbolic for inheritance, so an unavailable color only
    // refuses the paint that finally depends on it.
    fn available<'a>(&self, paint: &'a Paint) -> &'a Paint {
        let needs_current = matches!(paint, Paint::Color(color) | Paint::Server(_, Some(color)) if color.needs_current());
        if !self.color_known && needs_current { &Paint::Unavailable } else { paint }
    }
}

/// Apply one declaration. False reports an invalid value, which changes nothing.
fn style_property(
    style: &mut Style,
    parent: &Style,
    key: &str,
    value: &str,
    viewport: Point,
) -> ImageResult<bool> {
    // Words have no case. Strings, addresses and names of fonts keep theirs.
    if value.bytes().any(|byte| byte.is_ascii_uppercase()) && !key.starts_with("font") && !value.contains(['"', '\'']) {
        let lower = value.to_ascii_lowercase();
        if !lower.contains("url(") { return style_property(style, parent, key, &lower, viewport); }
    }
    if key == "vector-effect" {
        let Some(value) = vector_effect(value, Some(parent.non_scaling_stroke)) else { return Ok(false) };
        style.non_scaling_stroke = value;
        return Ok(true);
    }
    if key == "isolation" {
        style.isolate = match value.trim().to_ascii_lowercase().as_str() {
            "isolate" => true,
            "auto" | "initial" | "unset" | "revert" => false,
            "inherit" => parent.isolate,
            _ => return Ok(false),
        };
        return Ok(true);
    }
    if key == "mix-blend-mode" {
        let Some(mode) = BlendMode::parse(value, parent.blend_mode) else { return Ok(false) };
        style.blend_mode = mode;
        return Ok(true);
    }
    let wide = ["inherit", "initial", "unset", "revert"].iter().any(|word| value.trim().eq_ignore_ascii_case(word));
    if !wide {
        if let Some(result) = style.transform.apply(key, value.trim(), style.units()) {
            return result;
        }
        if let Some(result) = style.effects.apply(key, value.trim()) {
            return result;
        }
    }
    if let Some(result) = text_style::apply(style, parent, key, value) {
        return result;
    }
    match value.trim().to_ascii_lowercase().as_str() {
        // Resolve explicit inheritance against the parent, not an earlier
        // declaration on this same element. Opacity/display do not otherwise inherit.
        "inherit" => {
            style.copy(parent, key);
            return Ok(true);
        }
        "unset" | "revert" if presentation::inherited(key) => {
            style.copy(parent, key);
            return Ok(true);
        }
        "initial" | "unset" | "revert" => {
            style.copy(&Style { overflow_visible: true, ..Style::default() }, key);
            return Ok(true);
        }
        _ => {}
    }
    let value = value.trim();
    let diagonal = viewport.0.hypot(viewport.1) / 2f64.sqrt();
    let units = style.units();
    let measure = |text: &str| presentation::length(text, diagonal, units);
    let size = |text: &str| presentation::size(text, diagonal, units);
    // Each property leaves the previous value in place when its own is invalid.
    macro_rules! assign {
        ($target:expr, $value:expr) => {
            match $value {
                Some(value) => $target = value,
                None => return Ok(false),
            }
        };
    }
    match key {
        "color" => {
            // The current color of this property is the one of the parent.
            let Some(color) = presentation::color(value) else { return Ok(false) };
            style.color = color.resolve(parent.color);
            style.color_known = parent.color_known || !color.needs_current();
        }
        "fill" => assign!(style.fill, presentation::paint(value)),
        "stroke" => assign!(style.stroke, presentation::paint(value)),
        "d" => assign!(style.path, presentation::path_data(value).map(Some)),
        "opacity" => assign!(style.opacity, presentation::alpha(value, Some(units))?),
        "fill-opacity" => assign!(style.fill_alpha, presentation::alpha(value, Some(units))?),
        "stroke-opacity" => assign!(style.stroke_alpha, presentation::alpha(value, Some(units))?),
        "stop-opacity" => assign!(style.stop_alpha, presentation::alpha(value, Some(units))?),
        "stroke-width" => assign!(style.width, size(value)?),
        "stroke-dasharray" => assign!(style.dash, dash::parse(value, &size)?),
        "stroke-dashoffset" => assign!(style.dash_offset, measure(value)?),
        "fill-rule" | "clip-rule" => {
            let rule = match value {
                "nonzero" => Some(false),
                "evenodd" => Some(true),
                _ => None,
            };
            if key == "fill-rule" { assign!(style.even_odd, rule) } else { assign!(style.clip_even_odd, rule) }
        }
        "clip-path" if value.eq_ignore_ascii_case("none") => style.clip = None,
        "clip-path" => assign!(style.clip, clip_shape::parse(value, units)?.map(Some)),
        "mask-type" => assign!(style.mask_alpha, match value {
            "alpha" => Some(true),
            "luminance" => Some(false),
            _ => None,
        }),
        "stroke-linecap" => assign!(style.cap, match value {
            "butt" => Some(Cap::Butt),
            "round" => Some(Cap::Round),
            "square" => Some(Cap::Square),
            _ => None,
        }),
        "stroke-linejoin" => assign!(style.join, match value {
            "miter" => Some(Join::Miter),
            "round" => Some(Join::Round),
            "bevel" => Some(Join::Bevel),
            _ => None,
        }),
        "stroke-miterlimit" => assign!(style.miter, presentation::number_with(value, Some(units))?.filter(|limit| *limit >= 0.)),
        "paint-order" => assign!(style.paint_order, presentation::paint_order(value)),
        "marker" | "marker-start" | "marker-mid" | "marker-end" => {
            let Some(target) = marker::reference(value) else {
                return Ok(false);
            };
            match key {
                "marker-start" => style.markers[0] = target,
                "marker-mid" => style.markers[1] = target,
                "marker-end" => style.markers[2] = target,
                _ => style.markers = [target.clone(), target.clone(), target],
            }
        }
        "display" => style.display = value != "none",
        // Nested viewports are hidden by the user agent style. Without a
        // scrolling mechanism auto shows the content and scroll clips it.
        "overflow" => assign!(style.overflow_visible, presentation::overflow_visible(value)),
        "visibility" => assign!(style.visible, match value {
            "visible" => Some(true),
            "hidden" | "collapse" => Some(false),
            _ => None,
        }),
        "stop-color" => assign!(style.stop_color, presentation::color(value)),
        "image-rendering" => assign!(style.smooth, match value.to_ascii_lowercase().as_str() {
            "auto" | "smooth" | "high-quality" | "optimizequality" => Some(true),
            "pixelated" | "crisp-edges" | "optimizespeed" => Some(false),
            _ => None,
        }),
        "filter" => assign!(style.filter, filter::parse(value, units)?),
        "color-interpolation" => assign!(style.linear_light, match value.to_ascii_lowercase().as_str() {
            "auto" | "srgb" => Some(false),
            "linearrgb" => Some(true),
            _ => None,
        }),
        "mask" | "mask-image" | "mask-mode" | "mask-composite" | "mask-position" | "mask-size" | "mask-repeat"
        | "mask-origin" | "mask-clip" => return style.masks.apply(key, value, units),
        _ => {}
    }
    Ok(true)
}

/// Apply a value the page cascade already checked. None is unavailable.
fn declared(style:&mut Style,parent:&Style,key:&str,value:Option<&str>,viewport:Point)->ImageResult<()> {
    style_property(style,parent,key,value.ok_or("SVG computed paint is unavailable.")?,viewport).map(|_|())
}

/// The place of an element of a file among its siblings.
fn place(nodes: &[Node], index: usize) -> crate::css::tree_counting::Place {
    let siblings = nodes.get(index).and_then(|node| node.parent).map_or(&[][..], |parent| &nodes[parent].children);
    let at = siblings.iter().position(|&one| one == index).unwrap_or(0);
    let number = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    crate::css::tree_counting::Place { index: number(at + 1), count: number(siblings.len().max(1)) }
}

fn computed(place:&dyn Fn()->crate::css::tree_counting::Place,node:&Node,parent:&Style,rules:&[stylesheet::Block],viewport:Point,outer:bool,context:Option<&ComputedValues>,origin:Option<&ComputedValues>)->ImageResult<Style> {
    // The inline document's typed cascade has already applied hints, matched
    // rules, variables and priority. Do not replay lower-priority raw values.
    let supplied = |key: &str| context.is_some_and(|c| {
        matches!(key, "font-size" | "vector-effect")
            || c.paint.is_some() && PaintValues::property(key)
    });
    // Other presentation attributes stay hints below the typed declarations,
    // which already include the inline style and its priority.
    let cascade=context.and_then(|c|c.paint.as_ref()).filter(|paint|paint.known);
    let typed=cascade.and_then(|paint|paint.values.as_deref());
    let source=origin.and_then(|value|value.paint.as_ref());
    // Values from ancestors outside this image sit below its own attributes.
    let ancestors;
    let outside=context.filter(|c|c.paint.as_ref().map_or(origin.is_none(),|paint|paint.root(source)));
    let parent=match outside.filter(|c|c.text.is_some()||typed.is_some_and(PaintValues::inherits)) {
        Some(c)=>{
            let mut base=parent.clone();
            base.font_size=c.font;base.root_font_size=c.root_font;base.window=c.window;base.letters=c.letters;
            if let Some(text)=&c.text{base.text=text.clone();}
            if let Some(values)=typed {
                for (key,value) in values.inherited(){declared(&mut base,parent,key,value,viewport)?;base.font_size=c.font;}
            }
            ancestors=base;&ancestors
        }
        None=>parent,
    };
    let mut style=parent.clone();style.opacity=1.;style.display=true;style.clip=None;style.masks=masks::Masks::default();style.mask_alpha=false;style.stop_color=ParsedColor::Solid(0xff000000);style.stop_alpha=1.;style.geometry=None;style.geometry_unknown=0;
    style.non_scaling_stroke = false;
    style.blend_mode = BlendMode::Normal;
    style.isolate = false;
    style.overflow_visible = false;
    style.transform = transforms::Transform::default();
    style.path = None;
    style.filter = None;
    style.effects = style.effects.child();
    style.text = text_style::TextStyle::child(&style.text);
    let inline=node.attr("style").map(declarations).transpose()?.unwrap_or_default();
    fn paint(style:&mut Style,parent:&Style,key:&str,value:&str,viewport:Point,css:bool)->ImageResult<()> {
        if geometry::property(key).is_some(){return Ok(());}
        if key=="font-size"{return geometry::font_size(style,parent,value,css);}
        style_property(style,parent,key,value,viewport).map(|_|())
    }
    let declared_here = rules.iter().flat_map(|block| block.iter()).chain(&inline);
    // The page cascade has already substituted custom properties for inline markup.
    if context.is_none() {
        style.variables = stylesheet::variables(&parent.variables, declared_here.clone());
    }
    else if let Some(values) = context.and_then(|c| c.variables.as_ref()) {
        style.variables = values.clone();
    }
    let variables = style.variables.clone();
    let used = |value: &'_ str| -> String {
        if context.is_some() { return value.to_owned(); }
        let value = stylesheet::substituted(value, &variables);
        if !crate::css::tree_counting::contains(&value) { return value.into_owned(); }
        crate::css::tree_counting::counted(&value, place()).unwrap_or_else(|| value.into_owned())
    };
    if let Some(context)=context {style.font_size=context.font;style.root_font_size=context.root_font;style.window=context.window;style.letters=context.letters;}
    // Font-relative lengths need this element's final font size.
    for fonts in [true, false] {
        for (key, value) in node.attrs.iter().filter(|(key, _)| matches!(key.as_str(), "font-size" | "font") == fonts) {
            if !supplied(key) {
                // These attributes have their own syntax and stay hints.
                if !matches!(key.as_str(), "transform" | "d") {
                    match paint(&mut style, parent, key, &used(value), viewport, false) {
                        // A page ignores the hints that it does not support.
                        Err(_) if context.is_some() => {}
                        applied => applied?,
                    }
                }
            }
        }
        for important in [false, true] {
            for d in declared_here.clone() {
                if d.important != important || matches!(d.key.as_str(), "font-size" | "font") != fonts || supplied(&d.key) {
                    continue;
                }
                if cascade.is_some() && presentation::index(&d.key).is_some() {
                    // The typed cascade owns this value. Only keep refusing
                    // inline effects that are valid but not implemented.
                    if !crate::css::syntax::substituted(&d.value) {
                        paint(&mut style.clone(), parent, &d.key, &d.value, viewport, true)?;
                    }
                } else {
                    paint(&mut style, parent, &d.key, &used(&d.value), viewport, true)?;
                }
            }
        }
        if let Some(context)=context {style.font_size=context.font;} else if fonts && outer {style.root_font_size=style.font_size;}
    }
    if outer{style.root_font_size=style.font_size;}
    if let Some(context)=context {
        style.non_scaling_stroke = context.vector_effect.ok_or_else(unsupported_effect)?;
        style.geometry=context.geometry.clone();style.geometry_unknown=context.unknown;
        style.font_size=context.font;style.root_font_size=context.root_font;
        if let Some(paint)=&context.paint {
            if !paint.known {return Err("SVG computed paint is unavailable.".into());}
            let initial=PaintValues::new(paint.color);
            let values=paint.values.as_deref().unwrap_or(&initial);
            // A use instance inherits from its host, not from the ancestors of
            // the definition. Keep the rendering parent's values unless this
            // element's own cascade supplied them.
            let own=paint.specified(source);
            if own[0]{style.color=values.color.unwrap_or(0);style.color_known=values.color.is_some();}
            if own[1]{style.fill=values.fill.clone();}
            if own[2]{style.stroke=values.stroke.clone();}
            if paint.own_record(source) {
                for (key,value) in values.declared() {
                    // The page places the box of the outermost element.
                    if outer&&key.starts_with("transform"){continue;}
                    declared(&mut style,parent,key,value,viewport)?;
                    // The font shorthand's size is already computed.
                    style.font_size=context.font;
                }
            }
        }
        return Ok(style);
    }
    for (key, value) in node.attrs.iter().filter(|(key, _)| geometry::property(key).is_some()) {
        geometry::apply(&mut style, parent, &node.name, key, &used(value), false, outer)?;
    }
    for important in [false, true] {
        for d in declared_here.clone().filter(|d| d.important == important && geometry::property(&d.key).is_some()) {
            geometry::apply(&mut style, parent, &node.name, &d.key, &used(&d.value), true, outer)?;
        }
    }
    Ok(style)
}

#[derive(Clone)]
struct Contour {
    points: Vec<Point>,
    closed: bool,
}
type Path = Vec<Contour>;

fn check_point(point: Point) -> ImageResult<()> {
    if !point.0.is_finite() || !point.1.is_finite() || point.0.abs() > 1e9 || point.1.abs() > 1e9 {
        return Err("SVG path exceeds its finite-coordinate limit.".into());
    }
    Ok(())
}

fn add(contour: &mut Contour, point: Point, work: &mut Work<'_>) -> ImageResult<()> {
    check_point(point)?;
    work.segment()?;
    contour.points.push(point);
    Ok(())
}
fn mid(a: Point, b: Point) -> Point {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}
fn distance_to_line(p: Point, a: Point, b: Point) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let length = dx.hypot(dy);
    if length < 1e-12 {
        (p.0 - a.0).hypot(p.1 - a.1)
    } else {
        ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / length
    }
}

fn cubic(
    contour: &mut Contour,
    points: [Point; 4],
    matrix: Matrix,
    work: &mut Work<'_>,
) -> ImageResult<()> {
    let mut stack = vec![(points, 0usize)];
    while let Some((p, depth)) = stack.pop() {
        work.tick(1)?;
        let q = p.map(|v| matrix.point(v));
        let chord = (q[3].0 - q[0].0).hypot(q[3].1 - q[0].1);
        let polygon = q
            .windows(2)
            .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
            .sum::<f64>();
        if distance_to_line(q[1], q[0], q[3]).max(distance_to_line(q[2], q[0], q[3])) <= 0.15
            && polygon <= chord + 0.3
        {
            add(contour, p[3], work)?;
            continue;
        }
        if depth >= 16 {
            return Err("SVG curve subdivision limit reached.".into());
        }
        let a = mid(p[0], p[1]);
        let b = mid(p[1], p[2]);
        let c = mid(p[2], p[3]);
        let d = mid(a, b);
        let e = mid(b, c);
        let f = mid(d, e);
        stack.push(([f, e, c, p[3]], depth + 1));
        stack.push(([p[0], a, d, f], depth + 1));
    }
    Ok(())
}

fn arc_steps(radius: f64, angle: f64, matrix: Matrix) -> ImageResult<usize> {
    let scale =
        (matrix.0[0].powi(2) + matrix.0[1].powi(2) + matrix.0[2].powi(2) + matrix.0[3].powi(2))
            .sqrt();
    let radius = radius * scale;
    let step = if radius <= 0.15 {
        std::f64::consts::PI / 2.
    } else {
        2. * (1. - 0.15 / radius).clamp(-1., 1.).acos()
    };
    let count = (angle.abs() / step).ceil().max(1.);
    if !count.is_finite() || count > 8192. {
        return Err("SVG arc subdivision limit reached.".into());
    }
    Ok(count as usize)
}

// Parameters follow the SVG endpoint-arc representation. Returns the travel
// directions at both ends.
#[allow(clippy::too_many_arguments)]
fn arc(
    contour: &mut Contour,
    from: Point,
    to: Point,
    radii: Point,
    rotation: f64,
    large: bool,
    sweep: bool,
    matrix: Matrix,
    work: &mut Work<'_>,
) -> ImageResult<(Point, Point)> {
    let (mut rx, mut ry) = (radii.0.abs(), radii.1.abs());
    if from == to {
        return Ok(((0., 0.), (0., 0.)));
    }
    if rx == 0. || ry == 0. {
        add(contour, to, work)?;
        let chord = (to.0 - from.0, to.1 - from.1);
        return Ok((chord, chord));
    }
    let phi = rotation.to_radians();
    let (s, c) = phi.sin_cos();
    let dx = (from.0 - to.0) * 0.5;
    let dy = (from.1 - to.1) * 0.5;
    let xp = c * dx + s * dy;
    let yp = -s * dx + c * dy;
    let lambda = (xp / rx).powi(2) + (yp / ry).powi(2);
    if lambda > 1. {
        let factor = lambda.sqrt();
        rx *= factor;
        ry *= factor;
    }
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let denominator = rx2 * yp * yp + ry2 * xp * xp;
    let factor = if denominator == 0. {
        0.
    } else {
        ((rx2 * ry2 - denominator) / denominator).max(0.).sqrt()
            * if large == sweep { -1. } else { 1. }
    };
    let cxp = factor * rx * yp / ry;
    let cyp = -factor * ry * xp / rx;
    let center = (
        c * cxp - s * cyp + (from.0 + to.0) * 0.5,
        s * cxp + c * cyp + (from.1 + to.1) * 0.5,
    );
    let u = ((xp - cxp) / rx, (yp - cyp) / ry);
    let v = ((-xp - cxp) / rx, (-yp - cyp) / ry);
    let begin = u.1.atan2(u.0);
    let mut delta = (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1);
    if sweep && delta < 0. {
        delta += std::f64::consts::TAU;
    } else if !sweep && delta > 0. {
        delta -= std::f64::consts::TAU;
    }
    let count = arc_steps(rx.max(ry), delta, matrix)?;
    for i in 1..=count {
        let angle = begin + delta * i as f64 / count as f64;
        let (sa, ca) = angle.sin_cos();
        let point = if i == count {
            to
        } else {
            (
                center.0 + c * rx * ca - s * ry * sa,
                center.1 + s * rx * ca + c * ry * sa,
            )
        };
        add(contour, point, work)?;
    }
    let tangent = |angle: f64| {
        let (sa, ca) = angle.sin_cos();
        let turn = delta.signum();
        (turn * (-c * rx * sa - s * ry * ca), turn * (-s * rx * sa + c * ry * ca))
    };
    Ok((tangent(begin), tangent(begin + delta)))
}

fn parse_path(text: &str, matrix: Matrix, work: &mut Work<'_>) -> ImageResult<Path> {
    trace_path(text, matrix, work, None)
}

/// Whether path data has no error.
fn whole_path(text: &str) -> bool {
    let mut reader = Numbers::new(text);
    let (mut command, mut first) = (b' ', true);
    while reader.more() {
        if text.as_bytes()[reader.at].is_ascii_alphabetic() {
            command = text.as_bytes()[reader.at];
            reader.at += 1;
        }
        let upper = command.to_ascii_uppercase();
        if first && upper != b'M' || !matches!(reader.parameters(upper), Ok(Some(_))) {
            return false;
        }
        first = false;
        // Further points of a moveto are lines, and closepath has none.
        command = match command { b'M' => b'L', b'm' => b'l', b'Z' | b'z' => b' ', other => other };
    }
    true
}

/// Flatten a path and optionally record its vertices for markers.
fn trace_path(
    text: &str,
    matrix: Matrix,
    work: &mut Work<'_>,
    mut vertices: Option<&mut marker::Vertices>,
) -> ImageResult<Path> {
    let mut reader = Numbers::new(text);
    let mut path = Path::new();
    let mut current = (0., 0.);
    let mut command = b' ';
    let mut previous = b' ';
    let (mut cubic_control, mut quadratic_control) = ((0., 0.), (0., 0.));
    while reader.more() {
        work.tick(1)?;
        if text.as_bytes()[reader.at].is_ascii_alphabetic() {
            command = text.as_bytes()[reader.at];
            reader.at += 1;
        }
        let upper = command.to_ascii_uppercase();
        // A path renders up to the segment with an error.
        // https://www.w3.org/TR/SVG2/paths.html#PathDataErrorHandling
        let Some(p) = reader.parameters(upper)?.filter(|_| upper == b'M' || !path.is_empty()) else {
            break;
        };
        let relative = command.is_ascii_lowercase();
        let offset = if relative { current } else { (0., 0.) };
        let point = |p: Point| (p.0 + offset.0, p.1 + offset.1);
        if upper == b'M' {
            let p = point((p[0], p[1]));
            let mut contour = Contour {
                points: Vec::new(),
                closed: false,
            };
            add(&mut contour, p, work)?;
            path.push(contour);
            if let Some(vertices) = &mut vertices {
                vertices.start(p);
            }
            current = p;
            previous = b'M';
            command = if relative { b'l' } else { b'L' };
            continue;
        }
        if previous == b'Z' && upper != b'Z' {
            let mut contour = Contour {
                points: Vec::new(),
                closed: false,
            };
            add(&mut contour, current, work)?;
            path.push(contour);
        }
        let contour = path.last_mut().ok_or("SVG path must begin with moveto.")?;
        let from = current;
        match upper {
            b'Z' => {
                contour.closed = true;
                current = contour.points[0];
                command = b' ';
                if let Some(vertices) = &mut vertices {
                    vertices.close();
                }
            }
            b'L' => {
                current = point((p[0], p[1]));
                add(contour, current, work)?;
            }
            b'H' => {
                current.0 = p[0] + offset.0;
                add(contour, current, work)?;
            }
            b'V' => {
                current.1 = p[0] + offset.1;
                add(contour, current, work)?;
            }
            b'C' => {
                let a = point((p[0], p[1]));
                let b = point((p[2], p[3]));
                let end = point((p[4], p[5]));
                cubic(contour, [current, a, b, end], matrix, work)?;
                if let Some(vertices) = &mut vertices {
                    vertices.cubic([current, a, b, end]);
                }
                cubic_control = b;
                current = end;
            }
            b'S' => {
                let a = if matches!(previous, b'C' | b'S') {
                    (
                        2. * current.0 - cubic_control.0,
                        2. * current.1 - cubic_control.1,
                    )
                } else {
                    current
                };
                let b = point((p[0], p[1]));
                let end = point((p[2], p[3]));
                cubic(contour, [current, a, b, end], matrix, work)?;
                if let Some(vertices) = &mut vertices {
                    vertices.cubic([current, a, b, end]);
                }
                cubic_control = b;
                current = end;
            }
            b'Q' | b'T' => {
                let (q, end) = if upper == b'Q' { ((p[0], p[1]), (p[2], p[3])) } else { ((0., 0.), (p[0], p[1])) };
                let end = point(end);
                let q = if upper == b'Q' {
                    point(q)
                } else if matches!(previous, b'Q' | b'T') {
                    (
                        2. * current.0 - quadratic_control.0,
                        2. * current.1 - quadratic_control.1,
                    )
                } else {
                    current
                };
                let a = (
                    current.0 + (q.0 - current.0) * 2. / 3.,
                    current.1 + (q.1 - current.1) * 2. / 3.,
                );
                let b = (
                    end.0 + (q.0 - end.0) * 2. / 3.,
                    end.1 + (q.1 - end.1) * 2. / 3.,
                );
                cubic(contour, [current, a, b, end], matrix, work)?;
                if let Some(vertices) = &mut vertices {
                    vertices.cubic([current, a, b, end]);
                }
                quadratic_control = q;
                current = end;
            }
            b'A' => {
                let (radii, angle) = ((p[0], p[1]), p[2]);
                let (large, sweep) = (p[3] != 0., p[4] != 0.);
                let end = point((p[5], p[6]));
                let directions = arc(
                    contour, current, end, radii, angle, large, sweep, matrix, work,
                )?;
                if let Some(vertices) = &mut vertices {
                    vertices.arc(end, directions);
                }
                current = end;
            }
            _ => break,
        }
        if let Some(vertices) = vertices.as_deref_mut().filter(|_| matches!(upper, b'L' | b'H' | b'V')) {
            vertices.line(from, current);
        }
        previous = upper;
    }
    Ok(path)
}

fn ellipse(
    center: Point,
    radii: Point,
    matrix: Matrix,
    work: &mut Work<'_>,
) -> ImageResult<Contour> {
    let count = arc_steps(radii.0.max(radii.1), std::f64::consts::TAU, matrix)?.max(8);
    let mut contour = Contour {
        points: Vec::new(),
        closed: true,
    };
    for i in 0..count {
        let a = std::f64::consts::TAU * i as f64 / count as f64;
        add(
            &mut contour,
            (center.0 + radii.0 * a.cos(), center.1 + radii.1 * a.sin()),
            work,
        )?;
    }
    Ok(contour)
}

fn shape(node: &Node, style:&Style, matrix: Matrix, viewport: Point, work: &mut Work<'_>) -> ImageResult<Path> {
    let value=|key,default,reference|if geometry::property(key).is_some(){geometry::resolve(style,key,reference).map(|v|v.unwrap_or(default))}else{number_attr(node,key,default,reference,style.units())};
    let x=|key,default|value(key,default,viewport.0);
    let y=|key,default|value(key,default,viewport.1);
    let mut contour = Contour {
        points: Vec::new(),
        closed: false,
    };
    match node.name.as_str() {
        "path" => return parse_path(presentation::path_of(node, style), matrix, work),
        "rect" => {
            let (x, y, w, h) = (x("x", 0.)?, y("y", 0.)?, x("width", 0.)?, y("height", 0.)?);
            if w < 0. || h < 0. {
                return Err("SVG rectangle dimensions cannot be negative.".into());
            }
            if w == 0. || h == 0. {
                return Ok(Vec::new());
            }
            let rx=geometry::resolve(style,"rx",viewport.0)?;
            let ry=geometry::resolve(style,"ry",viewport.1)?;
            let (rx, ry) = (
                rx.or(ry).unwrap_or(0.).min(w / 2.),
                ry.or(rx).unwrap_or(0.).min(h / 2.),
            );
            if rx < 0. || ry < 0. {
                return Err("SVG rectangle radii cannot be negative.".into());
            }
            if rx == 0. || ry == 0. {
                for p in [(x, y), (x + w, y), (x + w, y + h), (x, y + h)] {
                    add(&mut contour, p, work)?;
                }
            } else {
                add(&mut contour, (x + rx, y), work)?;
                for (a, b) in [
                    ((x + w - rx, y), (x + w, y + ry)),
                    ((x + w, y + h - ry), (x + w - rx, y + h)),
                    ((x + rx, y + h), (x, y + h - ry)),
                    ((x, y + ry), (x + rx, y)),
                ] {
                    add(&mut contour, a, work)?;
                    arc(&mut contour, a, b, (rx, ry), 0., false, true, matrix, work)?;
                }
            }
            contour.closed = true;
        }
        "circle" | "ellipse" => {
            let center = (x("cx", 0.)?, y("cy", 0.)?);
            let radii = if node.name == "circle" {
                let r=geometry::resolve(style,"r",viewport.0.hypot(viewport.1)/2f64.sqrt())?.unwrap_or(0.);
                (r, r)
            } else {
                let rx=geometry::resolve(style,"rx",viewport.0)?;let ry=geometry::resolve(style,"ry",viewport.1)?;
                (rx.or(ry).unwrap_or(0.),ry.or(rx).unwrap_or(0.))
            };
            if radii.0 < 0. || radii.1 < 0. {
                return Err("SVG radii cannot be negative.".into());
            }
            if radii.0 == 0. || radii.1 == 0. {
                return Ok(Vec::new());
            }
            contour = ellipse(center, radii, matrix, work)?;
        }
        "line" => {
            add(&mut contour, (x("x1", 0.)?, y("y1", 0.)?), work)?;
            add(&mut contour, (x("x2", 0.)?, y("y2", 0.)?), work)?;
        }
        "polyline" | "polygon" => {
            let mut values = Numbers::new(node.attr("points").unwrap_or(""));
            while values.more() {
                // The list ends at its first error, as path data does.
                let Some([x, y, ..]) = values.parameters(b'L')? else {
                    break;
                };
                add(&mut contour, (x, y), work)?;
            }
            contour.closed = node.name == "polygon";
        }
        _ => return Err(format!("SVG element {:?} is not implemented.", node.name)),
    }
    Ok(vec![contour])
}

fn polygon(points: Vec<Point>, path: &mut Path, work: &mut Work<'_>) -> ImageResult<()> {
    let mut points = points;
    let mut area = 0.;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        area += a.0 * b.1 - a.1 * b.0;
    }
    if area < 0. {
        points.reverse();
    }
    let mut contour = Contour {
        points: Vec::new(),
        closed: true,
    };
    for p in points {
        add(&mut contour, p, work)?;
    }
    path.push(contour);
    Ok(())
}

fn stroke(path: &Path, style: &Style, matrix: Matrix, work: &mut Work<'_>) -> ImageResult<Path> {
    let mut output = Vec::new();
    let radius = style.width / 2.;
    if radius == 0. {
        return Ok(output);
    }
    for contour in path {
        if contour.points.len() == 1 && !contour.closed {
            continue;
        }
        let mut points = Vec::new();
        for &point in &contour.points {
            if points.last() != Some(&point) {
                points.push(point);
            }
        }
        if contour.closed && points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.len() == 1 {
            if matches!(style.cap, Cap::Round) {
                output.push(ellipse(points[0], (radius, radius), matrix, work)?);
            } else if matches!(style.cap, Cap::Square) {
                let (x, y) = points[0];
                polygon(
                    vec![
                        (x - radius, y - radius),
                        (x + radius, y - radius),
                        (x + radius, y + radius),
                        (x - radius, y + radius),
                    ],
                    &mut output,
                    work,
                )?;
            }
            continue;
        }
        if points.len() < 2 {
            continue;
        }
        let count = if contour.closed {
            points.len()
        } else {
            points.len() - 1
        };
        let mut normals = Vec::new();
        let mut tangents = Vec::new();
        for i in 0..count {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let length = dx.hypot(dy);
            let t = (dx / length, dy / length);
            let n = (-t.1 * radius, t.0 * radius);
            normals.push(n);
            tangents.push(t);
            let extension_a = if i == 0 && !contour.closed && matches!(style.cap, Cap::Square) {
                (-t.0 * radius, -t.1 * radius)
            } else {
                (0., 0.)
            };
            let extension_b =
                if i + 1 == count && !contour.closed && matches!(style.cap, Cap::Square) {
                    (t.0 * radius, t.1 * radius)
                } else {
                    (0., 0.)
                };
            polygon(
                vec![
                    (a.0 + n.0 + extension_a.0, a.1 + n.1 + extension_a.1),
                    (a.0 - n.0 + extension_a.0, a.1 - n.1 + extension_a.1),
                    (b.0 - n.0 + extension_b.0, b.1 - n.1 + extension_b.1),
                    (b.0 + n.0 + extension_b.0, b.1 + n.1 + extension_b.1),
                ],
                &mut output,
                work,
            )?;
        }
        let joins = if contour.closed {
            points.len()
        } else {
            points.len() - 2
        };
        for j in 0..joins {
            let i = if contour.closed { j } else { j + 1 };
            let before = (i + count - 1) % count;
            let after = i % count;
            let p = points[i];
            let a = tangents[before];
            let b = tangents[after];
            let cross = a.0 * b.1 - a.1 * b.0;
            if matches!(style.join, Join::Round) {
                output.push(ellipse(p, (radius, radius), matrix, work)?);
                continue;
            }
            if cross.abs() < 1e-12 {
                continue;
            }
            let sign = if cross > 0. { -1. } else { 1. };
            let n = (normals[before].0 * sign, normals[before].1 * sign);
            let m = (normals[after].0 * sign, normals[after].1 * sign);
            let first = (p.0 + n.0, p.1 + n.1);
            let last = (p.0 + m.0, p.1 + m.1);
            let mut join = vec![p, first];
            if matches!(style.join, Join::Miter) {
                let difference = (m.0 - n.0, m.1 - n.1);
                let t = (difference.0 * b.1 - difference.1 * b.0) / cross;
                let tip = (first.0 + a.0 * t, first.1 + a.1 * t);
                if (tip.0 - p.0).hypot(tip.1 - p.1) <= radius * style.miter {
                    join.push(tip);
                }
            }
            join.push(last);
            polygon(join, &mut output, work)?;
        }
        if !contour.closed && matches!(style.cap, Cap::Round) {
            output.push(ellipse(points[0], (radius, radius), matrix, work)?);
            output.push(ellipse(
                *points.last().unwrap(),
                (radius, radius),
                matrix,
                work,
            )?);
        }
    }
    Ok(output)
}

fn blend(destination: &mut u32, color: u32, coverage: f64) {
    let alpha = (((color >> 24) as f64) * coverage).round().clamp(0., 255.) as u32;
    if alpha == 0 {
        return;
    }
    if alpha == 255 {
        *destination = color;
        return;
    }
    let old_alpha = *destination >> 24;
    let remain = (old_alpha * (255 - alpha) + 127) / 255;
    let total = alpha + remain;
    let channel = |shift: u32| {
        let src = (color >> shift) & 255;
        let dst = (*destination >> shift) & 255;
        ((src * alpha + dst * remain + total / 2) / total) << shift
    };
    *destination = (total << 24) | channel(16) | channel(8) | channel(0);
}

#[derive(Clone, Copy)]
struct Bounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}
fn bounds(path: &Path) -> Option<Bounds> {
    let mut out: Option<Bounds> = None;
    for point in path.iter().flat_map(|c| &c.points) {
        if let Some(b) = &mut out {
            b.left = b.left.min(point.0);
            b.right = b.right.max(point.0);
            b.top = b.top.min(point.1);
            b.bottom = b.bottom.max(point.1);
        } else {
            out = Some(Bounds {
                left: point.0,
                right: point.0,
                top: point.1,
                bottom: point.1,
            });
        }
    }
    out
}

impl Bounds {
    fn include(&mut self, other: Self) {
        self.left = self.left.min(other.left);
        self.top = self.top.min(other.top);
        self.right = self.right.max(other.right);
        self.bottom = self.bottom.max(other.bottom);
    }
    fn units(self) -> Option<Matrix> {
        let (w, h) = (self.right - self.left, self.bottom - self.top);
        (w > 0. && h > 0.).then_some(Matrix([w, 0., 0., h, self.left, self.top]))
    }
}

enum GradientKind {
    Linear(Point, Point),
    Radial {
        center: Point,
        focus: Point,
        radius: f64,
        /// Radius of the focal circle at the start of the gradient.
        inner: f64,
    },
}
enum Spread {
    Pad,
    Repeat,
    Reflect,
}
struct Gradient {
    inverse: Matrix,
    kind: GradientKind,
    spread: Spread,
    stops: Vec<(f64, u32)>,
    /// Mix colors in linear light.
    linear: bool,
    /// The mean color of one period of a repeating gradient.
    average: Option<u32>,
}

/// The mean color between offsets zero and one.
fn average(stops: &[(f64, u32)], linear: bool) -> u32 {
    let mut sums = [0.; 4];
    let mut add = |color: u32, share: f64| {
        for (sum, value) in sums.iter_mut().zip(channels(color, linear)) {
            *sum += value * share;
        }
    };
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return 0 };
    add(first.1, first.0);
    add(last.1, 1. - last.0);
    for pair in stops.windows(2) {
        let share = (pair[1].0 - pair[0].0) / 2.;
        add(pair[0].1, share);
        add(pair[1].1, share);
    }
    joined(sums, linear)
}

/// Alpha, red, green and blue in the color space of a gradient.
fn channels(color: u32, linear: bool) -> [f64; 4] {
    let mut out = [24, 16, 8, 0].map(|shift| f64::from(color >> shift & 255) / 255.);
    if linear {
        for value in &mut out[1..] {
            *value = linear_light(*value);
        }
    }
    out
}

fn joined(mut channels: [f64; 4], linear: bool) -> u32 {
    if linear {
        for value in &mut channels[1..] {
            *value = if *value <= 0.0031308 { *value * 12.92 } else { 1.055 * value.powf(1. / 2.4) - 0.055 };
        }
    }
    channels.into_iter().fold(0, |color, value| color << 8 | (value * 255.).round().clamp(0., 255.) as u32)
}

impl Gradient {
    /// The unlimited position of a point. None is beside the gradient.
    fn position(&self, point: Point) -> Option<f64> {
        match self.kind {
            GradientKind::Linear(a, b) => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                Some(((point.0 - a.0) * dx + (point.1 - a.1) * dy) / (dx * dx + dy * dy))
            }
            GradientKind::Radial { center, focus, radius, inner } => between_circles(point, center, focus, radius, inner),
        }
    }
}

/// The largest position whose interpolated circle passes through a point.
/// https://www.w3.org/TR/SVG2/pservers.html#RadialGradientNotes
fn between_circles(point: Point, center: Point, focus: Point, radius: f64, inner: f64) -> Option<f64> {
    let q = (point.0 - focus.0, point.1 - focus.1);
    let d = (center.0 - focus.0, center.1 - focus.1);
    let grow = radius - inner;
    let a = d.0 * d.0 + d.1 * d.1 - grow * grow;
    let b = q.0 * d.0 + q.1 * d.1 + inner * grow;
    let c = q.0 * q.0 + q.1 * q.1 - inner * inner;
    let valid = |t: &f64| t.is_finite() && inner + t * grow >= 0.;
    if a.abs() <= 1e-9 * (d.0 * d.0 + d.1 * d.1 + grow * grow) {
        return Some(c / (2. * b)).filter(valid);
    }
    let root = b * b - a * c;
    if root < 0. {
        return None;
    }
    let root = root.sqrt();
    let (one, two) = ((b + root) / a, (b - root) / a);
    [one.max(two), one.min(two)].into_iter().find(valid)
}

enum Brush {
    Solid(u32),
    Gradient(Gradient),
    Pattern(pattern::Tile),
    Picture(picture::Picture),
}

impl Brush {
    fn color(&self, point: Point) -> u32 {
        let gradient = match self {
            Self::Solid(value) => return *value,
            Self::Pattern(tile) => return tile.color(point),
            Self::Picture(picture) => return picture.color(point),
            Self::Gradient(gradient) => gradient,
        };
        let point = gradient.inverse.point(point);
        let Some(position) = gradient.position(point) else {
            return 0;
        };
        if let Some(average) = gradient.average {
            // Where a pixel covers a complete period, as at the edge of a cone,
            // single samples would only show noise.
            let [a, b, c, d, _, _] = gradient.inverse.0;
            let dense = |step: Point| gradient.position((point.0 + step.0, point.1 + step.1))
                .is_some_and(|next| (next - position).abs() >= 1.);
            if dense((a, b)) || dense((c, d)) {
                return average;
            }
        }
        let position = match gradient.spread {
            Spread::Pad => position.clamp(0., 1.),
            Spread::Repeat => position.rem_euclid(1.),
            Spread::Reflect => {
                let n = position.rem_euclid(2.);
                if n > 1. {
                    2. - n
                } else {
                    n
                }
            }
        };
        let Some(&(first_at, first)) = gradient.stops.first() else {
            return 0;
        };
        if position < first_at {
            return first;
        }
        // Duplicate offsets form hard stops. Binary search bounds per-pixel
        // gradient cost, even for the maximum 256 stops.
        let index = gradient.stops.partition_point(|&(at, _)| at <= position);
        if index == gradient.stops.len() {
            return gradient.stops[index - 1].1;
        }
        let (left, a) = gradient.stops[index - 1];
        let (right, b) = gradient.stops[index];
        interpolate(a, b, (position - left) / (right - left), gradient.linear)
    }
}

fn interpolate(a: u32, b: u32, t: f64, linear: bool) -> u32 {
    // SVG gradients interpolate straight RGB and alpha independently (unlike
    // CSS gradients). A transparent-black stop therefore darkens a fade.
    if !linear {
        let channel = |shift: u32| {
            let left = ((a >> shift) & 255) as f64;
            let right = ((b >> shift) & 255) as f64;
            ((left + (right - left) * t).round().clamp(0., 255.) as u32) << shift
        };
        return channel(24) | channel(16) | channel(8) | channel(0);
    }
    let (from, to) = (channels(a, linear), channels(b, linear));
    joined(std::array::from_fn(|at| from[at] + (to[at] - from[at]) * t), linear)
}

/// Used size supplied by a use element. An absent axis keeps the target's own.
#[derive(Clone, Copy, Default)]
struct UseSize {
    width: Option<f64>,
    height: Option<f64>,
}

struct Instance {
    target: usize,
    translation: Matrix,
    size: UseSize,
}

struct Viewport {
    matrix: Matrix,
    size: Point,
    clip: Option<Clip>,
}

/// A paint of another element with everything that it depends on.
#[derive(Clone)]
struct ContextPaint {
    paint: Paint,
    color: u32,
    /// User space to the first canvas.
    matrix: Matrix,
    bounds: Bounds,
}

struct Renderer<'a> {
    nodes: Vec<Node>,
    /// The page's values of each element. An element from another file has none.
    geometry: Option<Vec<Option<&'a ComputedValues>>>,
    /// Matching style sheet blocks for each element.
    rules: Vec<Vec<stylesheet::Block>>,
    ids: HashMap<String, usize>,
    styles: Vec<Style>,
    width: usize,
    height: usize,
    viewport: Point,
    /// Page pixels to the canvas, and the page size of the document.
    root: (Matrix, Point),
    active: Vec<usize>,
    /// The first canvas to the current one.
    origin: Matrix,
    /// Whether any element refers to the paint of its context.
    contextual: bool,
    /// Fill and stroke of each marker host and reused element.
    contexts: Vec<[Option<ContextPaint>; 2]>,
    /// Decoded pictures by element, and their total pixels.
    pictures: HashMap<usize, picture::Cached>,
    cached: usize,
    /// The fonts of the page or file, if it has its own.
    fonts: Option<std::borrow::Cow<'a, crate::fonts::Book>>,
    /// How many documents embed this one.
    depth: usize,
    /// Transparent layers that can be used again.
    spare: Vec<Vec<u32>>,
    work: Work<'a>,
    /// The document time, if the drawing moves.
    playhead: Option<animation::Playhead<'a>>,
    /// Where moving elements are.
    motions: HashMap<usize, Matrix>,
    /// What the animation elements change.
    frame: animation::Frame,
    /// The content of foreign elements, and the element of each node.
    insets: Option<(std::borrow::Cow<'a, Insets>, Vec<usize>)>,
    /// What object boxes contain while a script asks for more than the fill.
    boxes: Option<measure::Boxes>,
}

impl Renderer<'_> {
    /// SVG 2 5.6: an unresolved reference renders nothing. External resources
    /// render nothing either because this decoder never fetches.
    fn local_use(&self, index: usize, style: &Style) -> ImageResult<Option<Instance>> {
        let node = &self.nodes[index];
        let Some(href) = node.attr("href").or_else(|| node.attr("xlink:href")) else {
            return Ok(None);
        };
        let Some(id) = crate::svg_reference::fragment(href) else {
            // An image document never requests the resource and renders nothing.
            return Ok(None);
        };
        let Some(&target) = self.ids.get(id) else {
            return Ok(None);
        };
        let (width, height) = self.viewport;
        Ok(Some(Instance {
            target,
            translation: Matrix([
                1.,
                0.,
                0.,
                1.,
                geometry::resolve(style, "x", width)?.unwrap_or(0.),
                geometry::resolve(style, "y", height)?.unwrap_or(0.),
            ]),
            size: UseSize {
                width: geometry::resolve(style, "width", width)?,
                height: geometry::resolve(style, "height", height)?,
            },
        }))
    }

    fn viewport_element(&self, index: usize, size: Option<UseSize>) -> bool {
        index != 0 && match self.nodes[index].name.as_str() {
            "svg" => true,
            "symbol" => size.is_some(),
            _ => false,
        }
    }

    /// Establish the viewport of a nested svg or an instantiated symbol. The
    /// clip is absent for visible overflow and when it covers every pixel.
    fn nested_viewport(
        &mut self,
        index: usize,
        style: &Style,
        matrix: Matrix,
        size: UseSize,
    ) -> ImageResult<Option<Viewport>> {
        let outer = self.viewport;
        let x = geometry::resolve(style, "x", outer.0)?.unwrap_or(0.);
        let y = geometry::resolve(style, "y", outer.1)?.unwrap_or(0.);
        let axis = |used: Option<f64>, key, reference| -> ImageResult<f64> {
            Ok(match used {
                Some(value) => value,
                None => geometry::resolve(style, key, reference)?.unwrap_or(reference),
            })
        };
        let width = axis(size.width, "width", outer.0)?;
        let height = axis(size.height, "height", outer.1)?;
        let node = &self.nodes[index];
        let view_box = parse_view_box(node)?;
        if width <= 0. || height <= 0. || view_box.is_some_and(|[_, _, w, h]| w == 0. || h == 0.) {
            return Ok(None);
        }
        let (fit, viewport) = viewbox(node, view_box, width, height)?;
        let origin = matrix.multiply(Matrix([1., 0., 0., 1., x, y]))?;
        let clip = if style.overflow_visible {
            None
        } else {
            let corners = [(0., 0.), (width, 0.), (width, height), (0., height)];
            let [a, _, c, _] = corners.map(|point| origin.point(point));
            let aligned = (origin.0[1] == 0. && origin.0[2] == 0.) || (origin.0[0] == 0. && origin.0[3] == 0.);
            let covers = |a: f64, b: f64, size: usize| a.min(b) <= 1e-6 && a.max(b) >= size as f64 - 1e-6;
            if aligned && covers(a.0, c.0, self.width) && covers(a.1, c.1, self.height) {
                None
            } else {
                for _ in corners {
                    self.work.segment()?;
                }
                let path = vec![Contour { points: corners.to_vec(), closed: true }];
                Some(Clip::geometry(&path, origin, false, &mut self.work)?)
            }
        };
        Ok(Some(Viewport { matrix: origin.multiply(fit)?, size: viewport, clip }))
    }

    // Object bounding boxes exclude strokes and effects, but include geometry
    // hidden by visibility, transparent paint or opacity. Non-rendered
    // definitions and display:none descendants never enlarge an object's box.
    fn object_bounds(
        &mut self,
        index: usize,
        style: &Style,
        device: Matrix,
        size: Option<UseSize>,
    ) -> ImageResult<Option<Bounds>> {
        self.bounds_body(index, style, Matrix::ID, device, &mut vec![index], size)
    }

    fn bounds_node(
        &mut self,
        index: usize,
        parent: &Style,
        matrix: Matrix,
        device: Matrix,
        visited: &mut Vec<usize>,
        size: Option<UseSize>,
    ) -> ImageResult<Option<Bounds>> {
        self.work.tick(1)?;
        if visited.contains(&index) {
            // A circular use contributes no geometry, as in rendering.
            return Ok(None);
        }
        if visited.len() >= MAX_DEPTH {
            return Err("SVG geometry/reference nesting limit reached.".into());
        }
        if matches!(
            self.nodes[index].name.as_str(),
            "defs"
                | "style"
                | "title"
                | "desc"
                | "metadata"
                | "linearGradient"
                | "radialGradient"
                | "stop"
                | "clipPath"
                | "mask"
                | "filter"
                | "pattern"
                | "marker"
        ) || (size.is_none() && self.nodes[index].name == "symbol")
        {
            return Ok(None);
        }
        if !document::admitted(&self.nodes[index]) {
            return Ok(None);
        }
        let style = self.style(index, parent)?;
        if !style.display && self.nodes[index].name != "symbol" {
            return Ok(None);
        }
        let placement = self.placement(index, &style, device.multiply(matrix)?, visited, size)?;
        let matrix = matrix.multiply(placement)?;
        visited.push(index);
        let result = self.bounds_body(index, &style, matrix, device, visited, size)?;
        visited.pop();
        self.clipped_bounds(index, &style, matrix, device, size, result)
    }

    fn bounds_children(
        &mut self,
        index: usize,
        style: &Style,
        matrix: Matrix,
        device: Matrix,
        visited: &mut Vec<usize>,
    ) -> ImageResult<Option<Bounds>> {
        let children = self.nodes[index].children.clone();
        let mut out: Option<Bounds> = None;
        for child in children {
            if let Some(next) = self.bounds_node(child, style, matrix, device, visited, None)? {
                if let Some(previous) = &mut out {
                    previous.include(next);
                } else {
                    out = Some(next);
                }
            }
        }
        Ok(out)
    }

    fn bounds_body(
        &mut self,
        index: usize,
        style: &Style,
        matrix: Matrix,
        device: Matrix,
        visited: &mut Vec<usize>,
        size: Option<UseSize>,
    ) -> ImageResult<Option<Bounds>> {
        if self.viewport_element(index, size) {
            // Object boxes ignore the viewport's own overflow clip.
            let Some(inner) = self.nested_viewport(index, style, matrix, size.unwrap_or_default())? else {
                return Ok(None);
            };
            let outer = std::mem::replace(&mut self.viewport, inner.size);
            let result = self.bounds_children(index, style, inner.matrix, device, visited);
            self.viewport = outer;
            return result;
        }
        match self.nodes[index].name.as_str() {
            "svg" | "g" | "a" | "clipPath" | "mask" => {
                self.bounds_children(index, style, matrix, device, visited)
            }
            "switch" => match self.selected(index) {
                Some(child) => self.bounds_node(child, style, matrix, device, visited, None),
                None => Ok(None),
            },
            "use" => {
                let Some(instance) = self.local_use(index, style)? else {
                    return Ok(None);
                };
                self.bounds_node(
                    instance.target,
                    style,
                    matrix.multiply(instance.translation)?,
                    device,
                    visited,
                    Some(instance.size),
                )
            }
            "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "path" => {
                // Bound in local coordinates, but flatten at device precision:
                // otherwise a tiny cubic enlarged by scale() gets a coarse box.
                let mut path = shape(
                    &self.nodes[index],
                    &style,
                    device.multiply(matrix)?,
                    self.viewport,
                    &mut self.work,
                )?;
                if self.boxes.is_some() {
                    return self.painted_bounds(index, style, path, matrix, device);
                }
                for contour in &mut path {
                    self.work.tick(contour.points.len())?;
                    for point in &mut contour.points {
                        *point = matrix.point(*point);
                    }
                }
                Ok(bounds(&path))
            }
            "text" => {
                let mut cells = self.text(index, style, device.multiply(matrix)?, false)?.cells;
                for contour in &mut cells {
                    self.work.tick(contour.points.len())?;
                    for point in &mut contour.points {
                        *point = matrix.point(*point);
                    }
                }
                Ok(bounds(&cells))
            }
            "image" => {
                let Some([x, y, w, h]) = self.picture_area(index, style)? else { return Ok(None) };
                let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|point| matrix.point(point));
                Ok(bounds(&vec![Contour { points: corners.to_vec(), closed: true }]))
            }
            "foreignObject" => {
                let [x, y, w, h] = self.foreign_area(style)?;
                let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|point| matrix.point(point));
                Ok(bounds(&vec![Contour { points: corners.to_vec(), closed: true }]))
            }
            _ => Ok(None),
        }
    }

    fn enter_clip(&mut self, index: usize) -> ImageResult<()> {
        self.work.tick(1)?;
        self.work.clips += 1;
        if self.work.clips > MAX_NODES {
            return Err("SVG expanded clip-node limit reached (32768).".into());
        }
        if self.active.len() >= MAX_DEPTH || self.active.contains(&index) {
            return Err("SVG clipping/reference nesting limit reached.".into());
        }
        self.active.push(index);
        Ok(())
    }

    fn clip_reference(
        &mut self,
        id: &str,
        target_bounds: Option<Bounds>,
        matrix: Matrix,
    ) -> ImageResult<Option<Clip>> {
        // CSS Masking 1: an unresolved, circular or wrong-kind clip reference
        // means no clip.
        let Some(index) = self
            .ids
            .get(id)
            .copied()
            .filter(|&i| self.nodes[i].name == "clipPath" && !self.active.contains(&i))
        else {
            return Ok(None);
        };
        let object = self.nodes[index].attr("clipPathUnits") == Some("objectBoundingBox");
        let units = if object {
            let Some(units) = target_bounds.and_then(Bounds::units) else {
                return Ok(Some(Clip::Empty));
            };
            units
        } else {
            Matrix::ID
        };
        let style = self.styles[index].clone();
        let placement = self.placement(index, &style, matrix, &mut Vec::new(), None)?;
        let matrix = matrix
            .multiply(units)?
            .multiply(placement)?;
        self.enter_clip(index)?;
        let old_viewport = self.viewport;
        if object {
            self.viewport = (1., 1.);
        }
        let style = self.styles[index].clone();
        let children = self.nodes[index].children.clone();
        let mut silhouettes = Vec::new();
        for child in children {
            silhouettes.push(self.clip_child(child, &style, matrix)?);
        }
        let mut clip = Clip::Union(silhouettes);
        if style.clip.is_some() {
            let bounds = self.object_bounds(index, &style, matrix, None)?;
            if let Some(other) = self.clip_of(index, &style, bounds, matrix, None)? {
                clip = clip.intersect(other);
            }
        }
        self.viewport = old_viewport;
        self.active.pop();
        Ok(Some(clip))
    }

    fn clip_child(&mut self, index: usize, parent: &Style, matrix: Matrix) -> ImageResult<Clip> {
        let name = self.nodes[index].name.clone();
        if document::inert(&name) || !document::admitted(&self.nodes[index]) {
            return Ok(Clip::Empty);
        }
        self.enter_clip(index)?;
        let style = self.style(index, parent)?;
        if !style.display {
            self.active.pop();
            return Ok(Clip::Empty);
        }
        let matrix = matrix.multiply(self.placement(index, &style, matrix, &mut Vec::new(), None)?)?;
        let mut clip = match name.as_str() {
            "use" => {
                if let Some(instance) = self.local_use(index, &style)? {
                    // Only a direct reference to a shape, path or text clips.
                    if matches!(self.nodes[instance.target].name.as_str(), "rect" | "circle" | "ellipse"
                        | "line" | "polygon" | "polyline" | "path" | "text") {
                        self.clip_child(instance.target, &style, matrix.multiply(instance.translation)?)?
                    } else { Clip::Empty }
                } else { Clip::Empty }
            }
            "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "path" => {
                if style.visible {
                    let path = shape(&self.nodes[index], &style, matrix, self.viewport, &mut self.work)?;
                    Clip::geometry(&path, matrix, style.clip_even_odd, &mut self.work)?
                } else { Clip::Empty }
            }
            "text" => {
                // Pictures of letters have no silhouette. Their outlines do.
                let pieces = self.text(index, &style, matrix, false)?.pieces;
                Clip::Union(pieces.iter().filter_map(|(_, piece)| match piece {
                    text::Piece::Path(path) => Some(Clip::geometry(path, matrix, false, &mut self.work)),
                    text::Piece::Letters(_) => None,
                }).collect::<ImageResult<_>>()?)
            }
            // Groups and other content are not allowed here and add nothing.
            _ => Clip::Empty,
        };
        // Fill/stroke/opacity do not affect clipping silhouettes. Only the
        // inherited clip-rule and explicit descendant clipping apply.
        if style.clip.is_some() {
            let bounds = self.object_bounds(index, &style, matrix, None)?;
            if let Some(other) = self.clip_of(index, &style, bounds, matrix, None)? {
                clip = clip.intersect(other);
            }
        }
        self.active.pop();
        Ok(clip)
    }

    fn effects(
        &mut self,
        index: usize,
        style: &Style,
        matrix: Matrix,
        pixels: &mut [u32],
        size: Option<UseSize>,
    ) -> ImageResult<()> {
        if style.clip.is_none() && !style.masks.used() {
            return Ok(());
        }
        let bounds = self.object_bounds(index, style, matrix, size)?;
        if let Some(mut clip) = self.clip_of(index, style, bounds, matrix, size)? {
            clip_pixels(&mut clip, self.work.damage, self.width, pixels, &mut self.work)?;
        }
        self.apply_masks(&style.masks, bounds, matrix, pixels)
    }

    fn apply_mask(
        &mut self,
        id: &str,
        mode: Option<bool>,
        target_bounds: Option<Bounds>,
        matrix: Matrix,
        pixels: &mut [u32],
    ) -> ImageResult<()> {
        let Some(index) = self
            .ids
            .get(id)
            .copied()
            .filter(|&i| self.nodes[i].name == "mask" && !self.active.contains(&i))
        else {
            // Another element of a file is a picture of that file, which is not
            // supported as a mask. Its absence keeps the content visible.
            if crate::svg_reference::is_outside(id) && self.ids.contains_key(id) {
                return Ok(());
            }
            self.work.tick(pixels.len() / 8)?;
            pixels.fill(0); // Invalid mask images are transparent black.
            return Ok(());
        };
        if self.active.len() >= MAX_DEPTH {
            return Err("SVG masking/reference nesting limit reached.".into());
        }
        let node = self.nodes[index].clone();
        let object_region = node.attr("maskUnits") != Some("userSpaceOnUse");
        let object_content = node.attr("maskContentUnits") == Some("objectBoundingBox");
        let has_region = ["x", "y", "width", "height"]
            .iter()
            .any(|name| node.attr(name).is_some());
        let lengths = self.styles[index].units();
        let units = target_bounds.and_then(Bounds::units);
        if units.is_none() && (object_content || (has_region && object_region)) {
            self.work.tick(pixels.len() / 8)?;
            pixels.fill(0);
            return Ok(());
        }
        let region = if has_region {
            let reference = if object_region {
                (1., 1.)
            } else {
                self.viewport
            };
            let x = number_attr(&node, "x", -0.1 * reference.0, reference.0, lengths)?;
            let y = number_attr(&node, "y", -0.1 * reference.1, reference.1, lengths)?;
            let w = number_attr(&node, "width", 1.2 * reference.0, reference.0, lengths)?;
            let h = number_attr(&node, "height", 1.2 * reference.1, reference.1, lengths)?;
            if w <= 0. || h <= 0. {
                self.work.tick(pixels.len() / 8)?;
                pixels.fill(0);
                return Ok(());
            }
            for _ in 0..4 {
                self.work.segment()?;
            }
            let path = vec![Contour {
                points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
                closed: true,
            }];
            let transform = matrix.multiply(if object_region {
                units.unwrap()
            } else {
                Matrix::ID
            })?;
            Some(Clip::geometry(&path, transform, false, &mut self.work)?)
        } else {
            None
        };
        let mask_matrix = matrix
            .multiply(if object_content {
                units.unwrap()
            } else {
                Matrix::ID
            })?
            .multiply(transform(node.attr("transform"))?)?;
        self.active.push(index);
        let old_viewport = self.viewport;
        if object_content {
            self.viewport = (1., 1.);
        }
        let style = self.styles[index].clone();
        // Only pixels that the target painted need the mask.
        let target = self.work.damage;
        let outer = self.enter(self.width, self.height, Matrix::ID)?;
        self.work.scissor = target;
        let mut layer = self.layer()?;
        // A mask uses styles inherited from its original tree; the mask root's
        // display and opacity do not suppress or attenuate the mask contents.
        for child in node.children {
            self.element(child, &style, mask_matrix, &mut layer, None)?;
        }
        self.effects(index, &style, mask_matrix, &mut layer, None)?;
        self.viewport = old_viewport;
        self.active.pop();
        if let Some(mut region) = region {
            clip_pixels(&mut region, self.work.damage, self.width, &mut layer, &mut self.work)?;
        }
        let painted = self.leave(outer);
        let alpha = mode.unwrap_or(style.mask_alpha);
        mask_pixels(&layer, alpha, style.linear_light, target, self.width, pixels, &mut self.work)?;
        self.retire(layer, self.width, painted)
    }

    fn style(&mut self, index: usize, parent: &Style) -> ImageResult<Style> {
        let cost = self.nodes[index]
            .attrs
            .iter()
            // Styles never read path data or an embedded resource.
            .map(|(a,b)|a.len()+if a.ends_with("href") || matches!(a.as_str(), "d" | "points") {0} else {b.len()})
            .sum::<usize>()
            + self.rules[index].iter().flat_map(|block| block.iter()).map(|d| d.key.len() + d.value.len()).sum::<usize>()
            + 1;
        self.work.tick(cost.checked_mul(4).ok_or("SVG style work overflow.")?)?;
        let origin=self.nodes[index].parent;
        let mut style = computed(&||place(&self.nodes,index),&self.nodes[index], parent, &self.rules[index], self.viewport,index==0,self.geometry.as_ref().and_then(|values|values[index]),
            origin.and_then(|parent|self.geometry.as_ref().and_then(|values|values[parent])))?;
        for (key, value) in self.frame.values.get(&index).into_iter().flatten() {
            // A value with an error leaves the property as it is.
            let _ = if geometry::property(key).is_some() {
                geometry::apply(&mut style, parent, &self.nodes[index].name, key, value, false, index == 0)
            } else if key == "font-size" {
                geometry::font_size(&mut style, parent, value, false)
            } else if key == "d" {
                style.path = Some(Some(value.as_str().into()));
                Ok(())
            } else if key != "transform" {
                style_property(&mut style, parent, key, value, self.viewport).map(|_| ())
            } else { Ok(()) };
        }
        Ok(style)
    }

    /// Make the paints of an element available to what it instantiates.
    fn enter_context(&mut self, style: &Style, matrix: Matrix, bounds: Bounds) -> ImageResult<()> {
        let inverse = self.origin.inverse();
        let resolve = |paint: &Paint| -> ImageResult<Option<ContextPaint>> {
            Ok(match (paint, inverse) {
                (Paint::Context(stroke), _) => self.contexts.last().and_then(|context| context[usize::from(*stroke)].clone()),
                (paint, Some(inverse)) => Some(ContextPaint { paint: paint.clone(), color: style.color, matrix: inverse.multiply(matrix)?, bounds }),
                _ => None,
            })
        };
        let context = [resolve(style.available(&style.fill))?, resolve(style.available(&style.stroke))?];
        self.contexts.push(context);
        Ok(())
    }

    fn brush(
        &mut self,
        paint: &Paint,
        current: u32,
        matrix: Matrix,
        bounds: Bounds,
    ) -> ImageResult<Option<Brush>> {
        let (target, fallback) = match paint {
            Paint::None => return Ok(None),
            Paint::Unavailable => return Err("SVG computed paint is unavailable.".into()),
            Paint::Color(color) => return Ok(Some(Brush::Solid(color.resolve(current)))),
            Paint::Context(stroke) => {
                let Some(context) = self.contexts.last().and_then(|context| context[usize::from(*stroke)].clone()) else {
                    return Ok(None);
                };
                let matrix = self.origin.multiply(context.matrix)?;
                return self.brush(&context.paint, context.color, matrix, context.bounds);
            }
            Paint::Server(id, fallback) => (self.ids.get(id.as_ref()).copied(), fallback),
        };
        let server = match target {
            Some(at) if self.nodes[at].name == "pattern" => self.pattern(at, matrix, bounds)?,
            Some(at) if gradient(&self.nodes[at]) => self.gradient(at, matrix, bounds)?,
            _ => None,
        };
        Ok(match (server, fallback) {
            (Some(brush), _) => brush,
            (None, fallback) => fallback.as_ref().map(|color| Brush::Solid(color.resolve(current))),
        })
    }

    /// A gradient for a shape. The outer None leaves the fallback of the paint
    /// and the inner one paints nothing.
    fn gradient(&mut self, host: usize, matrix: Matrix, bounds: Bounds) -> ImageResult<Option<Option<Brush>>> {
        let mut attrs = Attributes::new();
        let mut stops = None;
        let mut placed = None;
        let mut visited = std::collections::HashSet::new();
        // Attributes and stops come from the first template that has them. A
        // reference that is missing, circular or of another kind ends the chain.
        let mut next = Some(host);
        while let Some(index) = next.filter(|&at| gradient(&self.nodes[at]) && !visited.contains(&at)) {
            visited.insert(index);
            let node = &self.nodes[index];
            self.work.tick(node.attrs.len() + node.children.len() + 1)?;
            for (key, value) in &node.attrs {
                if !attrs.iter().any(|(old, _)| old == key) {
                    attrs.push((key.clone(), value.clone()));
                }
            }
            if stops.is_none() {
                let children: Vec<usize> = node.children.iter().copied().filter(|&i| self.nodes[i].name == "stop").collect();
                if !children.is_empty() {
                    stops = Some(children);
                }
            }
            if placed.is_none() && self.has_transform(index, "gradientTransform") {
                placed = Some(index);
            }
            next = self.template(index);
        }
        let radial = self.nodes[host].name == "radialGradient";
        let merged = Node { name: String::new(), attrs, children: Vec::new(), parent: None, text: String::new() };
        let object_units = merged.attr("gradientUnits") != Some("userSpaceOnUse");
        let unit_matrix = if object_units {
            // Without a box in both directions the paint has no effect.
            let Some(units) = bounds.units() else {
                return Ok(None);
            };
            units
        } else {
            Matrix::ID
        };
        let viewport = if object_units { (1., 1.) } else { self.viewport };
        let gradient_matrix = matrix
            .multiply(unit_matrix)?
            .multiply(self.server_transform(placed, "gradientTransform", viewport)?)?;
        let Some(inverse) = gradient_matrix.inverse() else {
            return Ok(Some(None));
        };
        let diagonal = viewport.0.hypot(viewport.1) / 2f64.sqrt();
        let units = self.styles[host].units();
        let x = |key, share: f64| number_attr(&merged, key, viewport.0 * share, viewport.0, units);
        let y = |key, share: f64| number_attr(&merged, key, viewport.1 * share, viewport.1, units);
        // A negative radius is an error and leaves the initial one.
        let radius = |key, initial: f64| size_attr(&merged, key, initial, diagonal, units);
        let kind = if radial {
            let center = (x("cx", 0.5)?, y("cy", 0.5)?);
            let focus = (number_attr(&merged, "fx", center.0, viewport.0, units)?, number_attr(&merged, "fy", center.1, viewport.1, units)?);
            GradientKind::Radial { center, focus, radius: radius("r", diagonal / 2.)?, inner: radius("fr", 0.)? }
        } else {
            GradientKind::Linear((x("x1", 0.)?, y("y1", 0.)?), (x("x2", 1.)?, y("y2", 0.)?))
        };
        let spread = match merged.attr("spreadMethod") {
            Some("repeat") => Spread::Repeat,
            Some("reflect") => Spread::Reflect,
            _ => Spread::Pad,
        };
        let mut colors: Vec<(f64, u32)> = Vec::new();
        let mut last = 0f64;
        for stop in stops.unwrap_or_default() {
            if colors.len() >= 256 {
                return Err("SVG gradient stop limit reached (256).".into());
            }
            self.work.tick(1)?;
            let offset = self.nodes[stop].attr("offset").map_or(Ok(None), |text| presentation::alpha(text.trim(), None))?.unwrap_or(0.).max(last);
            last = offset;
            // Stops of a template inherit as if they were in the gradient itself.
            let parent_style = self.styles[host].clone();
            let style = self.style(stop, &parent_style)?;
            if style.stop_color.needs_current() && !style.color_known {
                return Err("SVG computed color is unavailable.".into());
            }
            let color = style.stop_color.resolve(style.color);
            let alpha = ((color >> 24) as f64 * style.stop_alpha).round() as u32;
            colors.push((offset, (color & 0x00ff_ffff) | (alpha << 24)));
        }
        let Some(&(_, end)) = colors.last() else {
            return Ok(Some(None));
        };
        let degenerate = match kind {
            GradientKind::Linear(a, b) => a == b,
            GradientKind::Radial { radius, .. } => radius == 0.,
        };
        if degenerate || colors.len() == 1 {
            return Ok(Some(Some(Brush::Solid(end))));
        }
        // The direct reference selects the color space, not its templates.
        let linear = self.styles[host].linear_light;
        let average = if matches!(spread, Spread::Pad) { None } else { Some(average(&colors, linear)) };
        Ok(Some(Some(Brush::Gradient(Gradient { inverse, kind, spread, stops: colors, linear, average }))))
    }

    /// The element whose attributes and content complete a paint server.
    fn template(&self, index: usize) -> Option<usize> {
        let node = &self.nodes[index];
        // Resources of other documents are never requested.
        let href = node.attr("href").or_else(|| node.attr("xlink:href"))?;
        self.ids.get(crate::svg_reference::fragment(href.trim())?).copied()
    }

    /// The stroke outline of a shape and the matrix that places it.
    fn outline(&mut self, index: usize, path: &Path, style: &Style, matrix: Matrix) -> ImageResult<Option<(Path, Matrix)>> {
        // SVG 2 VectorEffects. Compute the outline (including dashes, caps
        // and joins) in viewport coordinates. The fill and brush still use
        // the original user space and object bounds.
        let mut placed = None;
        if style.non_scaling_stroke {
            if matrix.inverse().is_none() {
                return Ok(None);
            }
            let mut copy = path.clone();
            for point in copy.iter_mut().flat_map(|contour| &mut contour.points) {
                self.work.tick(1)?;
                *point = matrix.point(*point);
                check_point(*point)?;
            }
            placed = Some(copy);
        }
        let matrix = if placed.is_some() { Matrix::ID } else { matrix };
        let path = placed.as_ref().unwrap_or(path);
        let Some(pattern) = &style.dash else {
            return Ok(Some((stroke(path, style, matrix, &mut self.work)?, matrix)));
        };
        let author = self.nodes[index].attr("pathLength").and_then(|text| presentation::number(text.trim()).ok().flatten());
        let scale = match author.filter(|length| *length >= 0.) {
            Some(length) => dash::path_length(path, &mut self.work)? / length,
            None => 1.,
        };
        // A zero path length makes every dash longer than the path.
        if !scale.is_finite() {
            return Ok(Some((stroke(path, style, matrix, &mut self.work)?, matrix)));
        }
        let pattern: Vec<f64> = pattern.iter().map(|value| value * scale).collect();
        if pattern.iter().sum::<f64>() <= 0. {
            return Ok(Some((stroke(path, style, matrix, &mut self.work)?, matrix)));
        }
        let dot = (!matches!(style.cap, Cap::Butt)).then_some(style.width * 5e-4);
        let dashes = dash::split(path, &pattern, style.dash_offset * scale, dot, &mut self.work)?;
        Ok(Some((stroke(&dashes, style, matrix, &mut self.work)?, matrix)))
    }

    /// Fill, stroke and mark one path in the element's paint order.
    #[allow(clippy::too_many_arguments)]
    fn paint(
        &mut self,
        index: usize,
        path: &Path,
        style: &Style,
        matrix: Matrix,
        bounds: Bounds,
        even_odd: bool,
        pixels: &mut [u32],
    ) -> ImageResult<()> {
        for layer in style.paint_order {
            if layer == presentation::Layer::Markers {
                self.markers(index, style, matrix, bounds, pixels)?;
            } else if layer == presentation::Layer::Fill {
                if let Some(brush) = self.brush(style.available(&style.fill), style.color, matrix, bounds)? {
                    fill(path, matrix, even_odd, &brush, style.fill_alpha,
                        self.width, pixels, &mut self.work)?;
                }
            } else if style.width > 0. {
                let Some(brush) = self.brush(style.available(&style.stroke), style.color, matrix, bounds)? else {
                    continue;
                };
                if let Some((outline, matrix)) = self.outline(index, path, style, matrix)? {
                    fill(&outline, matrix, false, &brush, style.stroke_alpha,
                        self.width, pixels, &mut self.work)?;
                }
            }
        }
        Ok(())
    }

    fn body(
        &mut self,
        index: usize,
        style: &Style,
        matrix: Matrix,
        pixels: &mut [u32],
        size: Option<UseSize>,
    ) -> ImageResult<()> {
        if self.viewport_element(index, size) {
            let Some(inner) = self.nested_viewport(index, style, matrix, size.unwrap_or_default())? else {
                return Ok(());
            };
            // Overflow clipping does not isolate the content. Paint over the
            // real backdrop, then restore partly covered pixels at the edges.
            let outer = (self.viewport, self.work.scissor);
            let mut clip = inner.clip;
            if let Some(clip) = &clip {
                self.work.scissor = clip.bounds().map_or(Rect::default(), |bounds| outer.1.touched(bounds));
            }
            let area = self.work.scissor;
            if area.is_empty() {
                self.work.scissor = outer.1;
                return Ok(());
            }
            clip = clip.filter(|clip| !clip.aligned());
            let backdrop = if clip.is_some() { copied(pixels, area, self.width)? } else { Vec::new() };
            self.work.tick(backdrop.len() / 8)?;
            self.viewport = inner.size;
            for child in self.nodes[index].children.clone() {
                self.element(child, style, inner.matrix, pixels, None)?;
            }
            (self.viewport, self.work.scissor) = outer;
            if let Some(clip) = &mut clip {
                restore_outside(clip, area, self.width, &backdrop, pixels, &mut self.work)?;
            }
            return Ok(());
        }
        let name = self.nodes[index].name.clone();
        match name.as_str() {
            "svg" | "g" | "a" => {
                let children = self.nodes[index].children.clone();
                for child in children {
                    self.element(child, style, matrix, pixels, None)?;
                }
            }
            "defs" | "style" | "title" | "desc" | "metadata" | "linearGradient"
            | "radialGradient" | "stop" | "clipPath" | "mask" | "filter" | "pattern" | "marker"
            | "symbol" => {}
            "use" => {
                if let Some(instance) = self.local_use(index, style)?.filter(|i| !self.active.contains(&i.target)) {
                    // Only paint servers need the box of the reused content.
                    let server = [&style.fill, &style.stroke].iter().any(|paint| matches!(paint, Paint::Server(..)));
                    let bounds = if self.contextual && server { self.object_bounds(index, style, matrix, size)? } else { None };
                    self.enter_context(style, matrix, bounds.unwrap_or(Bounds { left: 0., top: 0., right: 0., bottom: 0. }))?;
                    self.element(instance.target, style, matrix.multiply(instance.translation)?, pixels, Some(instance.size))?;
                    self.contexts.pop();
                }
            }
            "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "path" => {
                if !style.visible {
                    return Ok(());
                }
                let path = shape(&self.nodes[index], &style, matrix, self.viewport, &mut self.work)?;
                let Some(bounds) = bounds(&path) else {
                    return Ok(());
                };
                self.paint(index, &path, style, matrix, bounds, style.even_odd, pixels)?;
            }
            "switch" => {
                if let Some(child) = self.selected(index) {
                    self.element(child, style, matrix, pixels, None)?;
                }
            }
            "image" => {
                self.picture(index, style, matrix, pixels)?;
            }
            "foreignObject" => self.foreign(index, style, matrix, pixels)?,
            "text" => {
                let layout = self.text(index, style, matrix, true)?;
                // Paint servers use the box of the complete text element.
                if let Some(bounds) = bounds(&layout.cells) {
                    for (style, piece) in &layout.pieces {
                        match piece {
                            text::Piece::Path(path) => self.paint(index, path, style, matrix, bounds, false, pixels)?,
                            text::Piece::Letters(letters) => for letter in letters { self.letter(letter, style, matrix, pixels)?; },
                        }
                    }
                }
            }
            // Text content elements only render inside text.
            "tspan" | "textPath" => {}
            // Unknown elements never render.
            _ => {}
        }
        Ok(())
    }

    fn element(
        &mut self,
        index: usize,
        parent: &Style,
        matrix: Matrix,
        pixels: &mut [u32],
        size: Option<UseSize>,
    ) -> ImageResult<()> {
        if self.active.contains(&index) {
            // A circular reference has no effect.
            return Ok(());
        }
        if self.active.len() >= MAX_DEPTH {
            return Err("SVG rendering/reference nesting limit reached.".into());
        }
        self.work.tick(1)?;
        if index != 0 && (document::inert(&self.nodes[index].name) || !document::admitted(&self.nodes[index])) {
            return Ok(());
        }
        let style = self.style(index, parent)?;
        // A directly referenced symbol always renders, whatever its display.
        let instance = size.is_some() && self.nodes[index].name == "symbol";
        if !(style.display || instance) || style.opacity == 0. {
            return Ok(());
        }
        let matrix = if index == 0 {
            matrix
        } else {
            matrix.multiply(self.placement(index, &style, matrix, &mut Vec::new(), size)?)?
        };
        self.active.push(index);
        if self.filtered(index, &style, matrix, pixels, size)? {
            self.active.pop();
            return Ok(());
        }
        if style.opacity < 1. || style.clip.is_some() || style.masks.used()
            || style.isolate || style.blend_mode != BlendMode::Normal
        {
            self.grouped(index, &style, matrix, pixels, size)?;
        } else {
            self.body(index, &style, matrix, pixels, size)?;
        }
        self.active.pop();
        Ok(())
    }
}

/// Invalid numbers and negative dimensions invalidate the attribute. Zero disables rendering
/// but supplies neither intrinsic dimensions nor an aspect ratio.
fn parse_view_box(node: &Node) -> ImageResult<Option<[f64; 4]>> {
    node.attr("viewBox").map_or(Ok(None), view_box)
}

/// The shape that a `viewBox` attribute gives to its drawing.
pub(crate) fn view_box_shape(value: &str) -> Option<(f64, f64)> {
    view_box(value).ok().flatten().map(|[_, _, width, height]| (width, height)).filter(|&(width, height)| width > 0. && height > 0.)
}

fn view_box(value: &str) -> ImageResult<Option<[f64; 4]>> {
    let Some(values) = numbers(value)?.and_then(|values| <[f64; 4]>::try_from(values).ok()) else {
        return Ok(None);
    };
    Ok((values[2] >= 0. && values[3] >= 0.).then_some(values))
}

fn viewbox(
    node: &Node,
    view_box: Option<[f64; 4]>,
    width: f64,
    height: f64,
) -> ImageResult<(Matrix, Point)> {
    let Some([x, y, w, h]) = view_box else {
        return Ok((Matrix::ID, (width, height)));
    };
    let (align, slice) = aspect_ratio(node.attr("preserveAspectRatio").unwrap_or("")).unwrap_or((Some((0.5, 0.5)), false));
    let Some((horizontal, vertical)) = align else {
        return Ok((Matrix([width / w, 0., 0., height / h, -x * width / w, -y * height / h]), (w, h)));
    };
    let scale = if slice { (width / w).max(height / h) } else { (width / w).min(height / h) };
    Ok((
        Matrix([
            scale,
            0.,
            0.,
            scale,
            (width - w * scale) * horizontal - x * scale,
            (height - h * scale) * vertical - y * scale,
        ]),
        (w, h),
    ))
}

/// Alignment and whether the content covers the viewport. An alignment of
/// None stretches, and an invalid value returns None.
fn aspect_ratio(text: &str) -> Option<(Option<Point>, bool)> {
    let mut parts = text.split_ascii_whitespace().peekable();
    parts.next_if_eq(&"defer");
    let align = match parts.next()? {
        "none" => None,
        word => {
            let position = |word: &str| match word {
                "Min" => Some(0.),
                "Mid" => Some(0.5),
                "Max" => Some(1.),
                _ => None,
            };
            let word = word.strip_prefix('x').filter(|word| word.is_ascii() && word.len() == 7)?;
            Some((position(&word[..3])?, position(word[3..].strip_prefix('Y')?)?))
        }
    };
    let slice = match parts.next() {
        None | Some("meet") => false,
        Some("slice") => true,
        _ => return None,
    };
    parts.next().is_none().then_some((align, slice))
}

pub(super) fn decode(data:&[u8],check:&dyn Fn()->ImageResult<()>)->ImageResult<Bitmap> {
    decode_context(data,None,None,check)
}

/// Inline definition containers can have an empty viewport. Keep their
/// dimensions for layout without admitting empty bitmaps to image consumers.
pub(crate) enum SvgRaster {
    Empty(usize, usize),
    Painted(Bitmap),
}

pub(crate) fn inline_svg_intrinsic(
    data: &[u8],
    geometry: &[ComputedValues],
    check: &dyn Fn() -> ImageResult<()>,
) -> ImageResult<SvgRaster> {
    rasterize(data, Target::default(), Some(geometry), check)
}

pub(super) fn decode_context(data:&[u8],used:Option<(usize,usize)>,geometry:Option<&[ComputedValues]>,check:&dyn Fn()->ImageResult<()>)->ImageResult<Bitmap> {
    match rasterize(data, Target { used, ..Target::default() }, geometry, check)? {
        SvgRaster::Painted(bitmap) => Ok(bitmap),
        SvgRaster::Empty(..) => Err("SVG image dimensions must be positive.".into()),
    }
}

/// How a document is drawn.
#[derive(Clone, Copy, Default)]
struct Target<'a> {
    /// The size that layout gave the document.
    used: Option<(usize, usize)>,
    /// Pixels of that size for one CSS pixel. The default is one.
    zoom: Option<f64>,
    fonts: Option<&'a crate::fonts::Book>,
    /// Device pixels to stretch the document over. The default is its size.
    canvas: Option<(usize, usize)>,
    /// How many documents embed this one.
    depth: usize,
    /// Return the size only.
    measure: bool,
    /// Embedded documents share the work of the document around them.
    work: Option<&'a std::cell::Cell<usize>>,
    /// The time to show. Without one, animation elements have no effect.
    playhead: Option<animation::Playhead<'a>>,
    /// Begins and ends that the page gave to animation elements.
    given: &'a [(usize, timing::Given)],
    /// When the document time was zero, in milliseconds since 1970.
    begun: Option<f64>,
    /// The content of foreign elements.
    insets: Option<&'a Insets>,
    /// Where to say what the document has of a size.
    own: Option<&'a std::cell::Cell<OwnSize>>,
    /// A glyph of a font in place of a file.
    glyph: Option<&'a glyph::Glyph>,
}

impl Target<'_> {
    /// What the root inherits.
    fn initial(&self, window: Point) -> Style {
        let mut style = Style { window: Some(window), ..Style::default() };
        if let Some(glyph) = self.glyph { (style.color, style.variables) = (glyph.color, glyph.variables.clone()); }
        style
    }
}

fn rasterize(
    data: &[u8],
    target: Target<'_>,
    geometry: Option<&[ComputedValues]>,
    check: &dyn Fn() -> ImageResult<()>,
) -> ImageResult<SvgRaster> {
    let (mut renderer, matrix) = match prepare(data, target, geometry, check)? {
        Prepared::Done(raster) => return Ok(raster),
        Prepared::Ready(renderer, matrix) => (*renderer, matrix),
    };
    let (width, height) = (renderer.width, renderer.height);
    let count = dimensions(width, height)?;
    let mut pixels = reserved(count)?;
    pixels.resize(count, 0);
    renderer.work.scissor = Rect::sized(width, height);
    let initial = target.initial(renderer.root.1);
    if geometry.is_none() && target.glyph.is_none() { renderer.lay_out_file(data, target.used, &initial, matrix)?; }
    renderer.element(0, &initial, matrix, &mut pixels, None)?;
    check()?;
    Ok(SvgRaster::Painted(Bitmap {
        width,
        height,
        pixels,
    }))
}

/// A document that only has a size or no content, or one that is ready to
/// draw with the matrix from its user space to the canvas.
enum Prepared<'a> {
    Done(SvgRaster),
    Ready(Box<Renderer<'a>>, Matrix),
}

/// What a document says about its size.
#[derive(Clone, Copy, Debug, Default)]
struct OwnSize { extent: super::natural_size::Extent, view_box: bool }

/// Percentages depend on the place of the document, so they are no size.
/// https://www.w3.org/TR/SVG2/coords.html#SizingSVGInCSS
fn own_size(root: &Node, style: &Style) -> ImageResult<OwnSize> {
    use super::natural_size::Extent;
    let given = |key| Ok::<_, String>(match (geometry::resolve(style, key, 0.)?, geometry::resolve(style, key, 1000.)?) {
        (Some(one), Some(other)) => one == other,
        _ => false,
    });
    let shape = parse_view_box(root)?.filter(|[_, _, width, height]| *width > 0. && *height > 0.).map(|[_, _, width, height]| (width / height) as f32);
    let extent = match (given("width")?, given("height")?, shape) {
        (true, true, _) => Extent::Whole,
        (false, false, Some(ratio)) => Extent::Shape(ratio),
        (_, _, Some(_)) => Extent::Whole,
        (width, height, None) => Extent::Sides([width, height]),
    };
    Ok(OwnSize { extent, view_box: shape.is_some() })
}

/// The size of a document in CSS pixels. Layout may have decided it.
fn measured(root: &Node, style: &Style, used: Option<(f64, f64)>) -> ImageResult<(f64, f64)> {
    if let Some(size) = used { return Ok(size); }
    let scale = parse_view_box(root)?.filter(|[_, _, width, height]| *width > 0. && *height > 0.).map(|[_, _, width, height]| (width, height));
    let fallback = scale.unwrap_or((300., 150.));
    let explicit = (geometry::resolve(style, "width", fallback.0)?, geometry::resolve(style, "height", fallback.1)?);
    Ok(match explicit {
        (Some(width), None) if scale.is_some() => (width, width * fallback.1 / fallback.0),
        (None, Some(height)) if scale.is_some() => (height * fallback.0 / fallback.1, height),
        (width, height) => (width.unwrap_or(fallback.0), height.unwrap_or(fallback.1)),
    })
}

/// Media queries see the size that the image has without its style sheets.
fn surroundings(root: &Node, used: Option<(f64, f64)>, context: Option<&ComputedValues>) -> ImageResult<crate::css::MediaEnvironment> {
    let fallback = parse_view_box(root)?.filter(|[_, _, width, height]| *width > 0. && *height > 0.).map_or((300., 150.), |[_, _, width, height]| (width, height));
    let plain = computed(&||place(&[],0),root, &Style { window: Some(fallback), ..Style::default() }, &[], fallback, true, context, None)?;
    let (width, height) = measured(root, &plain, used)?;
    Ok(crate::css::MediaEnvironment { width, height, hover: crate::css::Hover::None })
}

/// The fonts that a file carries for its own text.
fn file_fonts(nodes: &[Node], environment: crate::css::MediaEnvironment, playhead: Option<animation::Playhead<'_>>, work: &mut Work<'_>) -> ImageResult<Option<crate::fonts::Book>> {
    if !nodes.iter().any(|node| matches!(node.name.as_str(), "text" | "foreignObject")) { return Ok(None); }
    let sheets: Vec<usize> = stylesheet::sheets(nodes, environment).filter(|&index| nodes[index].text.contains('@')).collect();
    if sheets.is_empty() { return Ok(None); }
    if let Some(fonts) = playhead.and_then(|playhead| playhead.fonts(&sheets)) { return Ok(fonts); }
    for &index in &sheets { work.tick(nodes[index].text.len())?; }
    let fonts = crate::font_embedded::book(sheets.iter().map(|&index| nodes[index].text.as_str()), work.check)?;
    if let Some(playhead) = playhead { playhead.keep_fonts(sheets, fonts.clone()); }
    Ok(fonts)
}

fn work<'a>(parent: Option<&'a std::cell::Cell<usize>>, check: &'a dyn Fn() -> ImageResult<()>) -> Work<'a> {
    Work {
        left: parent.map_or(MAX_WORK, std::cell::Cell::get),
        since_check: 0,
        segments: 0,
        clips: 0,
        layers: 0,
        filtered: 0,
        scissor: Rect::default(),
        damage: Rect::default(),
        parent,
        check,
    }
}

fn prepare<'a>(
    data: &[u8],
    target: Target<'a>,
    geometry: Option<&'a [ComputedValues]>,
    check: &'a dyn Fn() -> ImageResult<()>,
) -> ImageResult<Prepared<'a>> {
    if data.len() > if geometry.is_some() { MAX_INLINE } else { MAX_SOURCE } {
        return Err("SVG image source exceeds its limit (8 MiB, or 1 MiB for inline markup).".into());
    }
    let text = std::str::from_utf8(data).map_err(|_| "SVG images must use UTF-8.")?;
    let zoom = target.zoom.unwrap_or(1.);
    let used = target.used.map(|(width, height)| (width as f64 / zoom, height as f64 / zoom));
    let mut work = work(target.work, check);
    check()?;
    let mut nodes = match target.glyph {
        Some(glyph) => { work.tick(glyph.nodes.len())?; glyph.nodes.clone() }
        None => parse_xml(text, geometry.is_none(), &mut work)?,
    };
    // Inline markup supplies one record per element. Characters use the values
    // of the element that contains them.
    let geometry = match geometry {
        Some(values) => {
            work.tick(values.len().checked_mul(std::mem::size_of::<ComputedValues>()).ok_or("SVG computed geometry work overflow.")?)?;
            let mut left = values.iter();
            let mut records: Vec<&ComputedValues> = Vec::with_capacity(nodes.len());
            for node in &nodes {
                let record = if node.name == "#text" { node.parent.map(|parent| records[parent]) } else { left.next() };
                records.push(record.ok_or("SVG computed geometry context does not match the source tree.")?);
            }
            if left.next().is_some() {return Err("SVG computed geometry context does not match the source tree.".into());}
            Some(records.into_iter().map(|record| (!record.foreign).then_some(record)).collect::<Vec<_>>())
        }
        None => None,
    };
    let frame = match target.playhead {
        Some(playhead) => {
            if playhead.begins() {
                // Animations start from the values of the document's own rules.
                let rules = if geometry.is_none() && nodes.iter().any(|node| node.name == "style") {
                    stylesheet::matched(&nodes, surroundings(&nodes[0], used, None)?, &mut work)?
                } else { Vec::new() };
                playhead.begin(&nodes, &rules, target.given, target.begun);
            }
            playhead.apply(&mut nodes, geometry.as_deref(), &mut work)?
        }
        None => animation::Frame::default(),
    };
    let root = &nodes[0];
    let view_box = parse_view_box(root)?;
    let scalable_view_box = view_box.filter(|[_, _, width, height]| *width > 0. && *height > 0.);
    let fallback = match target.glyph {
        Some(glyph) => (glyph.units, glyph.units),
        None => scalable_view_box.map_or((300., 150.), |[_, _, width, height]| (width, height)),
    };
    let context = geometry.as_ref().and_then(|values| values[0]);
    let rules = stylesheet::matched(&nodes, surroundings(root, used, context)?, &mut work)?;
    selector::drop_foreign(&mut nodes);
    let root = &nodes[0];
    let root_style = computed(&||place(&nodes,0),root, &target.initial(fallback), &rules[0], fallback, true, context, None)?;
    if let Some(own) = target.own { own.set(own_size(root, &root_style)?); }
    let (width, height) = match target.glyph {
        // The square of the font size is the window of a glyph.
        Some(_) => (geometry::resolve(&root_style, "width", fallback.0)?.unwrap_or(fallback.0), geometry::resolve(&root_style, "height", fallback.1)?.unwrap_or(fallback.1)),
        None => measured(root, &root_style, used)?,
    };
    if !width.is_finite() || !height.is_finite() || width < 0. || height < 0. {
        return Err("SVG image dimensions must be positive.".into());
    }
    let size = if used.is_some() || target.glyph.is_some() { (width, height) } else { (width.ceil(), height.ceil()) };
    let (width, height) = match target.glyph {
        Some(glyph) => if width > 0. && height > 0. { glyph.canvas } else { (0, 0) },
        None => target.used.unwrap_or((size.0 as usize, size.1 as usize)),
    };
    if width == 0 || height == 0 {
        // Retain the per-axis image limit even when no pixels are allocated.
        dimensions(width.max(1), height.max(1))?;
        check()?;
        return Ok(Prepared::Done(SvgRaster::Empty(width, height)));
    }
    dimensions(width, height)?;
    if target.measure {
        return Ok(Prepared::Done(SvgRaster::Empty(width, height)));
    }
    // The canvas can differ from the size that the document lays out in.
    let (width, height) = target.canvas.unwrap_or((width, height));
    let count = dimensions(width, height)?;
    if view_box.is_some() && scalable_view_box.is_none() {
        let mut pixels = reserved(count)?;
        pixels.resize(count, 0);
        check()?;
        return Ok(Prepared::Done(SvgRaster::Painted(Bitmap { width, height, pixels })));
    }
    let (view, viewport) = viewbox(root, scalable_view_box, size.0, size.1)?;
    // The outermost element is a CSS box, which transforms about its center.
    let outer = root_style.transform.matrix(root.attr("transform"), (0., 0.), size, "50% 50%", root_style.units())?;
    let canvas = target.glyph.map_or(Matrix([width as f64 / size.0, 0., 0., height as f64 / size.1, 0., 0.]), |glyph| glyph.matrix);
    let outer = canvas.multiply(outer)?;
    let matrix = outer.multiply(view)?;
    let mut ids = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(id) = node.attr("id").filter(|id| !id.is_empty()) {
            ids.entry(id.to_owned()).or_insert(index);
        }
    }
    // Definitions that only lead from the name of an outside element to it.
    for node in nodes.iter().filter(|node| node.name == "defs") {
        let Some(id) = node.attr("id").filter(|id| crate::svg_reference::is_outside(id)) else { continue };
        if let Some(&at) = node.attr("href").and_then(crate::svg_reference::fragment).and_then(|target| ids.get(target)) {
            ids.insert(id.to_owned(), at);
        }
    }
    let fonts = match target.fonts {
        Some(fonts) => Some(std::borrow::Cow::Borrowed(fonts)),
        None if geometry.is_none() => file_fonts(&nodes, surroundings(&nodes[0], used, None)?, target.playhead, &mut work)?.map(std::borrow::Cow::Owned),
        None => None,
    };
    let mut renderer = Renderer {
        insets: target.insets.filter(|insets| !insets.is_empty()).map(|insets| (std::borrow::Cow::Borrowed(insets), foreign::numbered(&nodes))),
        styles: vec![Style::default(); nodes.len()],
        nodes,
        geometry,
        rules,
        ids,
        width,
        height,
        viewport,
        root: (outer, size),
        active: Vec::new(),
        origin: Matrix::ID,
        contextual: false,
        contexts: Vec::new(),
        pictures: HashMap::new(),
        cached: target.playhead.map_or(0, |playhead| playhead.held()),
        playhead: target.playhead,
        fonts,
        boxes: None,
        depth: target.depth,
        spare: Vec::new(),
        motions: HashMap::new(),
        frame,
        work,
    };
    let mut stack = vec![(0usize, target.initial(size))];
    while let Some((index, parent)) = stack.pop() {
        let style = if index != 0 && (document::inert(&renderer.nodes[index].name) || renderer.nodes[index].name == "#text") {
            parent.clone()
        } else {
            renderer.style(index, &parent)?
        };
        renderer.contextual |= [&style.fill, &style.stroke].iter().any(|paint| matches!(paint, Paint::Context(_)));
        renderer.styles[index] = style.clone();
        for &child in renderer.nodes[index].children.iter().rev() {
            stack.push((child, style.clone()));
        }
    }
    if let Some(playhead) = target.playhead {
        let frame = std::mem::take(&mut renderer.frame);
        renderer.move_targets(playhead, &frame)?;
        renderer.frame = frame;
    }
    Ok(Prepared::Ready(Box::new(renderer), matrix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn svg(body: &str) -> Bitmap {
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32">{body}</svg>"#
        );
        super::super::decode(source.as_bytes()).unwrap()
    }
    fn at(bitmap: &Bitmap, x: usize, y: usize) -> u32 {
        bitmap.pixels[y * bitmap.width + x]
    }
    fn reject(body: &str, message: &str) {
        let source = format!(r#"<svg width="32" height="32">{body}</svg>"#);
        let error = super::super::decode(source.as_bytes()).unwrap_err();
        assert!(
            error.contains(message),
            "{error:?} did not contain {message:?}"
        );
    }

    #[test]
    fn svg_shapes_transforms_viewbox_and_units() {
        let source = br##"<svg width="48" viewBox="10 20 24 16"><g transform="translate(10 20)"><rect width="24" height="16" fill="#123456"/><rect x="4" y="4" width="8" height="8" fill="blue"/></g></svg>"##;
        let bitmap = super::super::decode(source).unwrap();
        assert_eq!((bitmap.width, bitmap.height), (48, 32));
        assert_eq!(at(&bitmap, 0, 0), 0xff123456);
        assert_eq!(at(&bitmap, 10, 10), 0xff0000ff);
        assert_eq!(at(&bitmap, 30, 25), 0xff123456);
        let tiny = super::super::decode(br#"<svg width=".25in" height="12pt"><rect width="100%" height="100%" fill="red"/></svg>"#).unwrap();
        assert_eq!((tiny.width, tiny.height), (24, 16));
        assert!(tiny.pixels.iter().all(|p| *p == 0xffff0000));
        let circle = svg(
            r##"<circle cx="16" cy="16" r="12" fill="#14a"/><ellipse cx="16" cy="16" rx="5" ry="8" fill="#f90"/>"##,
        );
        assert_eq!(at(&circle, 0, 0), 0);
        assert_eq!(at(&circle, 16, 16), 0xffff9900);
        assert_eq!(at(&circle, 8, 16), 0xff1144aa);
    }

    #[test]
    fn svg_path_curves_arcs_and_fill_rules() {
        let square =
            svg(r#"<path d="m2 2h28v28h-28zm8 8h12v12h-12z" fill="red" fill-rule="evenodd"/>"#);
        assert_eq!(at(&square, 4, 4), 0xffff0000);
        assert_eq!(at(&square, 16, 16), 0);
        let nonzero = svg(r#"<path d="M2 2h28v28h-28zM10 10v12h12v-12z" fill="blue"/>"#);
        assert_eq!(at(&nonzero, 16, 16), 0);
        let disc = svg(r#"<path d="M4 16A12 12 0 0 1 28 16a12 12 0 0 1-24 0Z" fill="green"/>"#);
        assert_eq!(at(&disc, 16, 16), 0xff008000);
        assert_eq!(at(&disc, 0, 0), 0);
        let curves = svg(
            r#"<path d="M2 16C2 2 16 2 16 16S30 30 30 16L30 31Q16 16 2 31T2 16Z" fill="purple"/>"#,
        );
        assert!(curves.pixels.iter().filter(|p| **p >> 24 > 0).count() > 180);
        // Errors end the path and keep the segments before them.
        for empty in ["M0 0 A5 5 0 2 0 20 20", "L10 10V20H0Z", "M0 0C10 10 20"] {
            assert!(svg(&format!(r#"<path d="{empty}"/>"#)).pixels.iter().all(|&p| p == 0), "{empty}");
        }
        let partial = svg(r#"<path d="M0 0H20V20H0 A5 5 0 2 0 32 32" fill="red"/>"#);
        assert_eq!((at(&partial, 19, 19), at(&partial, 21, 21)), (0xffff0000, 0));
    }

    #[test]
    fn svg_group_opacity_and_stroke_are_composited_once() {
        let bitmap = svg(
            r#"<g opacity=".5" fill="red"><rect x="2" y="2" width="20" height="20"/><rect x="10" y="10" width="20" height="20"/></g>"#,
        );
        assert_eq!(at(&bitmap, 4, 4), 0x80ff0000);
        assert_eq!(at(&bitmap, 15, 15), 0x80ff0000); // Group overlap is not darkened.
        let filled = svg(
            r#"<rect x="5" y="5" width="20" height="20" fill="blue" stroke="red" stroke-width="6" opacity=".5"/>"#,
        );
        assert_eq!(at(&filled, 16, 16), 0x800000ff);
        assert_eq!(at(&filled, 6, 16), 0x80ff0000);
        let inherited =
            svg(r#"<g opacity=".5"><rect width="32" height="32" opacity="inherit"/></g>"#);
        assert_eq!(at(&inherited, 16, 16) >> 24, 64);
    }

    #[test]
    fn svg_blend_isolation_limits_the_backdrop_and_css_colors_round_consistently() {
        let image = svg(r#"<rect width="32" height="32" fill="red"/>
            <g style="isolation:isolate">
              <rect width="16" height="32" style="mix-blend-mode:multiply" fill="blue"/>
            </g>
            <rect x="16" width="8" height="32" style="mix-blend-mode:multiply" fill="blue"/>
            <rect x="24" width="8" height="32" fill="rgb(50% 0% 0%)"/>"#);
        assert_eq!(at(&image, 8, 8), 0xff0000ff);
        assert_eq!(at(&image, 18, 8), 0xff000000);
        assert_eq!(at(&image, 28, 8), 0xff800000);
    }

    #[test]
    fn svg_blend_applies_once_to_the_group_and_keeps_opaque_siblings_normal() {
        let image = svg(r##"<rect width="32" height="32" fill="#40c080"/>
            <g style="mix-blend-mode:multiply">
              <rect width="20" height="32" fill="black"/>
              <rect width="16" height="32" fill="#808040"/>
            </g>
            <rect x="24" width="8" height="32" fill="red"/>"##);
        assert_eq!(at(&image, 8, 8), 0xff206020);
        assert_eq!(at(&image, 18, 8), 0xff000000);
        assert_eq!(at(&image, 22, 8), 0xff40c080);
        assert_eq!(at(&image, 28, 8), 0xffff0000);
        let unknown = svg(r#"<rect width="32" height="32" fill="red" style="mix-blend-mode:unknown"/>"#);
        assert_eq!(at(&unknown, 5, 5), 0xffff0000);
    }

    #[test]
    fn svg_non_scaling_stroke_outlines_in_viewport_coordinates() {
        let image = svg(r#"<g transform="translate(4 0) scale(2 4)" stroke="steelblue" stroke-width="2">
            <path d="M1 2 H11" vector-effect="non-scaling-stroke"/>
            <path d="M1 6 H11"/>
            <path d="M6 3 V5" style="vector-effect:non-scaling-stroke"/>
        </g>"#);
        for y in 0..32 {
            let expected = (7..9).contains(&y) || (20..28).contains(&y);
            assert_eq!(at(&image, 8, y), if expected { 0xff4682b4 } else { 0 }, "y={y}");
        }
        for x in 0..32 {
            assert_eq!(at(&image, x, 16) != 0, (15..17).contains(&x), "x={x}");
        }
        let collapsed = svg(r#"<path d="M1 2 H11" transform="translate(0 6) scale(1 0)"
            stroke="red" stroke-width="4" vector-effect="non-scaling-stroke"/>"#);
        assert!(collapsed.pixels.iter().all(|&p| p == 0));
        let unknown = svg(r#"<path d="M0 16H32" stroke="red" stroke-width="8" vector-effect="fixed-position"/>"#);
        assert_eq!(at(&unknown, 5, 16), 0xffff0000);
    }

    #[test]
    fn svg_non_scaling_stroke_keeps_original_gradient_space() {
        let image = svg(r##"<defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" x2="8">
            <stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/>
            </linearGradient></defs>
            <path d="M0 4 H8" transform="scale(4)" stroke="url(#g)" stroke-width="2"
              vector-effect="non-scaling-stroke"/>"##);
        assert_eq!(at(&image, 8, 14), 0);
        assert!(at(&image, 4, 16) >> 16 & 255 > 180);
        assert!(at(&image, 28, 16) & 255 > 180);
    }

    #[test]
    fn svg_stroke_caps_zero_length_and_move_only_paths() {
        let bitmap = svg(
            r#"<path d="M6 6" stroke="red" stroke-width="8" stroke-linecap="round"/><path d="M16 16L16 16" stroke="blue" stroke-width="8" stroke-linecap="square"/><path d="M8 26H24" stroke="green" stroke-width="4" stroke-linecap="round"/>"#,
        );
        assert_eq!(at(&bitmap, 6, 6), 0); // A lone moveto is not a drawable zero-length segment.
        assert_eq!(at(&bitmap, 12, 12), 0xff0000ff); // SVG 2 requires a full square.
        assert_eq!(at(&bitmap, 19, 19), 0xff0000ff);
        assert_eq!(at(&bitmap, 20, 20), 0);
        assert_eq!(at(&bitmap, 7, 26), 0xff008000);
        let transformed = svg(
            r#"<g transform="scale(2 1)"><line x1="3" y1="16" x2="13" y2="16" stroke="red" stroke-width="4" stroke-linecap="square"/></g>"#,
        );
        assert_eq!(at(&transformed, 2, 16), 0xffff0000);
        assert_eq!(at(&transformed, 29, 16), 0xffff0000);
        assert_eq!(at(&transformed, 30, 16), 0);
    }

    #[test]
    fn svg_css_cascade_local_references_and_current_color() {
        let bitmap = svg(
            r##"<style>rect{fill:red}.tile{fill:blue}#a{fill:#123456}</style><defs><rect id="template" width="8" height="8" style="fill:inherit"/></defs><rect id="a" class="tile" width="16" height="16"/><rect class="tile" x="16" width="16" height="16" style="fill:green"/><g fill="currentColor" color="orange"><use href="#template" x="2" y="20"/></g>"##,
        );
        assert_eq!(at(&bitmap, 3, 3), 0xff123456);
        assert_eq!(at(&bitmap, 20, 3), 0xff008000);
        assert_eq!(at(&bitmap, 3, 23), 0xffffa500);
        let external = svg(r#"<use href="https://example.invalid/logo.svg#x"/><rect width="4" height="4" fill="red"/>"#);
        assert_eq!((at(&external, 1, 1), at(&external, 9, 9)), (0xffff0000, 0));
        let dropped = svg(r#"<style>g:has(rect) {fill:red}</style><rect width="30" height="30"/>"#);
        assert_eq!(at(&dropped, 3, 3), 0xff000000);
        // The path of another element than `path` has no effect.
        let other = svg(r#"<rect width="30" height="30" style="d:path('M0 0')"/>"#);
        assert_eq!((at(&other, 3, 3), at(&other, 29, 29)), (0xff000000, 0xff000000));
    }

    #[test]
    fn svg_gradients_interpolate_straight_color_and_resolve_templates() {
        let bitmap = svg(
            r##"<defs><linearGradient id="g"><stop stop-color="red"/><stop offset="1" stop-color="transparent"/></linearGradient></defs><rect width="32" height="32" fill="url(#g)"/>"##,
        );
        let middle = at(&bitmap, 15, 15);
        assert_eq!((middle >> 16) & 255, 131);
        assert_eq!(middle >> 24, 131);
        assert_eq!(middle & 65535, 0);
        let template = svg(
            r##"<defs><linearGradient id="a"><stop stop-color="currentColor"/><stop offset="1" stop-color="currentColor"/></linearGradient><linearGradient id="b" href="#a" color="blue"/></defs><rect width="32" height="32" fill="url(#b)"/>"##,
        );
        assert!(template.pixels.iter().all(|p| *p == 0xff0000ff));
        let late_color = svg(
            r##"<defs><linearGradient id="g"><stop style="stop-color:currentColor;color:red"/></linearGradient></defs><rect width="32" height="32" fill="url(#g)"/>"##,
        );
        assert!(late_color.pixels.iter().all(|p| *p == 0xffff0000));
        let hard = svg(
            r##"<defs><linearGradient id="g"><stop stop-color="red"/><stop stop-color="blue"/><stop offset="1" stop-color="blue"/></linearGradient></defs><rect width="32" height="32" fill="url(#g)"/>"##,
        );
        assert!(hard.pixels.iter().all(|p| *p == 0xff0000ff));
    }

    #[test]
    fn svg_radial_gradients_and_spread_modes() {
        let bitmap = svg(
            r##"<defs><radialGradient id="g"><stop stop-color="white"/><stop offset="1" stop-color="black"/></radialGradient></defs><rect width="32" height="32" fill="url(#g)"/>"##,
        );
        assert!((at(&bitmap, 16, 16) & 255) > 235);
        assert_eq!(at(&bitmap, 0, 0), 0xff000000);
        let spread = svg(
            r##"<defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" x2="8" spreadMethod="repeat"><stop stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs><rect width="32" height="32" fill="url(#g)"/>"##,
        );
        assert_eq!(at(&spread, 2, 10), at(&spread, 10, 10));
        let looped = svg(r##"<defs><linearGradient id="a" href="#a"/></defs><rect width="10" height="10" fill="url(#a)"/>"##);
        assert!(looped.pixels.iter().all(|&p| p == 0));
    }

    #[test]
    fn svg_xml_utf8_and_unsupported_features_are_explicit() {
        let source=format!("\u{feff}<?xml version='1.0' encoding='UTF-8'?><!-- {} --><svg width='2' height='2'><title>Cat &amp; &#x1f431;</title><rect width='2' height='2'/></svg>", "a".repeat(4080)+"猫");
        assert!(looks_like(source.as_bytes()));
        assert_eq!(
            super::super::decode(source.as_bytes()).unwrap().pixels,
            vec![0xff000000; 4]
        );
        reject("<rect width='3'height='4'/>", "whitespace");
        reject("<rect width='3' width='4'/>", "Duplicate");
        reject("<title>&unknown;</title>", "character references");
        // An invalid color keeps the inherited fill.
        assert_eq!(at(&svg("<rect width='4' height='4' fill='#ééé'/>"), 1, 1), 0xff000000);
    }

    #[test]
    fn svg_clip_silhouettes_union_before_antialiasing_and_inherit_rules() {
        let union = svg(
            r##"<defs><clipPath id="c"><path d="M2 2H22V26H2Z"/><path d="M10 10V30H30V10Z"/></clipPath></defs><rect width="32" height="32" fill="red" clip-path="url(#c)"/>"##,
        );
        assert_eq!(at(&union, 16, 16), 0xffff0000); // Opposite winding does not cancel separate children.
        assert_eq!(at(&union, 1, 1), 0);
        assert_eq!(at(&union, 28, 28), 0xffff0000);
        let joined = svg(
            r##"<defs><clipPath id="c"><path d="M2 2H30V30Z"/><path d="M2 2V30H30Z"/></clipPath></defs><rect width="32" height="32" fill="blue" clip-path="url(#c)"/>"##,
        );
        for position in 3..29 {
            assert_eq!(at(&joined, position, position), 0xff0000ff);
        }
        let hole = svg(
            r##"<defs clip-rule="evenodd"><clipPath id="c" display="none" opacity="0"><path fill="none" stroke="red" stroke-width="9" d="M2 2H30V30H2Z M10 10H22V22H10Z" opacity="0"/></clipPath></defs><rect width="32" height="32" clip-rule="nonzero" fill="green" clip-path="url('#c')"/>"##,
        );
        assert_eq!(at(&hole, 4, 4), 0xff008000);
        assert_eq!(at(&hole, 16, 16), 0);
        let empty =
            svg(r##"<clipPath id="c"/><rect width="32" height="32" clip-path="url(#c)"/>"##);
        assert!(empty.pixels.iter().all(|&p| p == 0));
        let missing =
            svg(r##"<rect width="32" height="32" fill="red" clip-path="url(#missing)"/>"##);
        assert!(missing.pixels.iter().all(|&p| p == 0xffff0000));
    }

    #[test]
    fn svg_clip_object_boxes_use_geometry_and_intersections() {
        let boxed = svg(
            r##"<defs><clipPath id="c" clipPathUnits="objectBoundingBox"><rect x=".5" width=".5" height="1"/></clipPath></defs><rect x="8" y="8" width="16" height="16" fill="blue" stroke="red" stroke-width="8" clip-path="url(#c)"/>"##,
        );
        assert_eq!(at(&boxed, 12, 16), 0);
        assert_eq!(at(&boxed, 17, 16), 0xff0000ff);
        assert_eq!(at(&boxed, 22, 16), 0xffff0000);
        assert_eq!(at(&boxed, 26, 16), 0); // Stroke cannot enlarge the clip's object box.
        let nested = svg(
            r##"<defs><clipPath id="a"><rect x="4" y="4" width="16" height="24"/></clipPath><clipPath id="b" clip-path="url(#a)"><rect x="12" y="2" width="18" height="28"/></clipPath><clipPath id="c"><rect x="2" y="12" width="28" height="8" clip-path="url(#b)"/><rect width="4" height="4"/></clipPath></defs><g clip-path="url(#c)"><rect width="32" height="32" fill="blue"/></g>"##,
        );
        assert_eq!(at(&nested, 16, 16), 0xff0000ff);
        assert_eq!(at(&nested, 2, 2), 0xff0000ff);
        for (x, y) in [(8, 16), (24, 16), (16, 8), (16, 24)] {
            assert_eq!(at(&nested, x, y), 0);
        }
        let line = svg(
            r##"<clipPath id="c" clipPathUnits="objectBoundingBox"><rect width="1" height="1"/></clipPath><line x1="2" y1="16" x2="30" y2="16" stroke="red" stroke-width="8" clip-path="url(#c)"/>"##,
        );
        assert!(line.pixels.iter().all(|&p| p == 0));
        let scaled = svg(
            r##"<clipPath id="c" clipPathUnits="objectBoundingBox"><rect y=".5" width="1" height=".5"/></clipPath><path d="M0 0C0 1 1 0 1 0Z" transform="scale(100)" fill="blue" clip-path="url(#c)"/>"##,
        );
        // The cubic has maximum y=4/9; the lower-half clip starts at 22.222...
        // device pixels, even though the path's local coordinates are tiny.
        assert_eq!(at(&scaled, 20, 21), 0);
        assert_eq!(at(&scaled, 20, 23), 0xff0000ff);
    }

    #[test]
    fn svg_masks_luminance_alpha_and_group_opacity() {
        let luminance = svg(
            r##"<mask id="m"><rect width="8" height="32" fill="red"/><rect x="8" width="8" height="32" fill="lime"/><rect x="16" width="8" height="32" fill="blue"/><rect x="24" width="8" height="32" fill="white" opacity=".5"/></mask><rect width="32" height="32" fill="#123456" mask="url(#m)"/>"##,
        );
        for (x, alpha) in [(4, 54), (12, 182), (20, 18), (28, 128)] {
            assert_eq!(at(&luminance, x, 16), (alpha << 24) | 0x123456);
        }
        let alpha = svg(
            r##"<mask id="m" mask-type="alpha"><g opacity=".5"><rect x="2" y="2" width="20" height="20" fill="black"/><rect x="10" y="10" width="20" height="20" fill="red"/></g></mask><g mask="url(#m)" opacity=".5"><rect width="24" height="32" fill="blue"/><rect x="8" width="24" height="32" fill="green"/></g>"##,
        );
        assert_eq!(at(&alpha, 4, 4), 0x400000ff);
        assert_eq!(at(&alpha, 16, 16), 0x40008000);
        assert_eq!(at(&alpha, 28, 28), 0x40008000);
        assert_eq!(at(&alpha, 0, 0), 0);
        let override_mode = svg(
            r##"<mask id="m"><rect width="32" height="32" fill="black"/></mask><rect width="32" height="32" fill="red" style="mask-image:url(#m);mask-mode:alpha"/>"##,
        );
        assert!(override_mode.pixels.iter().all(|&p| p == 0xffff0000));
        let inherited = svg(
            r##"<mask id="m"><rect width="32" height="32" fill="black"/></mask><g style="mask-image:url(#m);mask-mode:alpha"><rect width="32" height="32" fill="blue" style="mask:inherit"/></g>"##,
        );
        assert!(inherited.pixels.iter().all(|&p| p == 0xff0000ff));
    }

    #[test]
    fn svg_mask_regions_content_units_and_original_styles() {
        let mask = svg(
            r##"<defs fill="white"><mask id="m" maskContentUnits="objectBoundingBox" x="0" y="0" width="1" height="1" display="none" opacity="0"><rect x=".5" width=".5" height="1"/></mask></defs><rect x="4" y="8" width="24" height="16" fill="blue" mask="url(#m)"/>"##,
        );
        assert_eq!(at(&mask, 8, 16), 0);
        assert_eq!(at(&mask, 20, 16), 0xff0000ff);
        let source = r##"<mask id="m" REGION><rect width="32" height="32" fill="white"/></mask><rect x="12" y="12" width="8" height="8" fill="blue" stroke="blue" stroke-width="12" mask="url(#m)"/>"##;
        // CSS Masking 1 §9.1 only installs a region when at least one region
        // attribute is present. A missing width/height then defaults to 120%.
        assert_eq!(at(&svg(&source.replace("REGION", "")), 7, 16), 0xff0000ff);
        let limited = svg(&source.replace("REGION", "x='-10%'"));
        assert_eq!(at(&limited, 7, 16), 0);
        assert_eq!(at(&limited, 16, 16), 0xff0000ff);
        for region in ["width='0'", "width='-1'", "height='0'"] {
            assert!(svg(&source.replace("REGION", region))
                .pixels
                .iter()
                .all(|&p| p == 0));
        }
        for reference in ["missing", "wrong"] {
            let bitmap = svg(&format!(
                r##"<g id="wrong"/><rect width="32" height="32" fill="red" mask="url(#{reference})"/>"##
            ));
            assert!(bitmap.pixels.iter().all(|&p| p == 0));
        }
    }

    #[test]
    fn svg_effect_cycles_unsupported_inputs_and_shared_layer_limit() {
        // Broken and circular clip references clip nothing. For a mask they are
        // a transparent layer.
        const PAINTED: u32 = 0xff0000ff;
        for (definitions, attribute, expected) in [
            (r##"<clipPath id="c" clip-path="url(#c)"><rect width="32" height="32"/></clipPath>"##, r##"clip-path="url(#c)""##, PAINTED),
            (r##"<mask id="m"><rect width="32" height="32" fill="white" mask="url(#m)"/></mask>"##, r##"mask="url(#m)""##, 0),
            // Only shapes, text and direct references to them clip.
            (r##"<clipPath id="c"><g><rect width="32" height="32"/></g></clipPath>"##, r##"clip-path="url(#c)""##, 0),
            (r##"<path id="p" d="M0 0H20V20H0Z"/><use id="u" href="#p"/><clipPath id="c"><use href="#u"/></clipPath>"##, r##"clip-path="url(#c)""##, 0),
            ("", r#"clip-path="url(https://example.invalid/clip.svg#c)""#, PAINTED),
            ("", r#"mask="url(data:image/svg+xml,x)""#, 0),
            ("", r##"clip-path="url('#c)""##, PAINTED),
            (r##"<clipPath id="c" clipPathUnits="bad"/>"##, r##"clip-path="url(#c)""##, 0),
        ] {
            let bitmap = svg(&format!(r##"<defs>{definitions}</defs><rect width="32" height="32" fill="blue" {attribute}/>"##));
            assert_eq!(at(&bitmap, 5, 5), expected, "{definitions} {attribute}");
        }
        // Valid syntax that is not implemented stays explicit.
        reject(r##"<rect width="32" height="32" mask="linear-gradient(red,blue)"/>"##, "not implemented");
        reject(r#"<rect width="32" height="32" clip-path="circle(4lh)"/>"#, "not implemented");
        let definitions = (0..10)
            .map(|i| format!(r##"<mask id="m{i}" mask="url(#m{})"/>"##, i + 1))
            .collect::<String>();
        let source = format!(
            r##"<svg width="1024" height="1024">{definitions}<rect width="1024" height="1024" mask="url(#m0)"/></svg>"##
        );
        assert!(decode(source.as_bytes(), &|| Ok(()))
            .unwrap_err()
            .contains("temporary-layer"));
    }

    #[test]
    fn svg_effect_expansion_and_compositing_remain_cancelable() {
        // A tiny source can otherwise expand exponentially through child clips.
        let mut definitions = String::from(r#"<clipPath id="c0"/>"#);
        for i in 1..16 {
            definitions.push_str(&format!(r##"<clipPath id="c{i}"><rect width="32" height="32" clip-path="url(#c{})"/><rect width="32" height="32" clip-path="url(#c{})"/></clipPath>"##,i-1,i-1));
        }
        let source = format!(
            r##"<svg width="32" height="32">{definitions}<rect width="32" height="32" clip-path="url(#c15)"/></svg>"##
        );
        let error = decode(source.as_bytes(), &|| Ok(())).unwrap_err();
        assert!(error.contains("expanded clip-node limit"), "{error}");
        let source = br##"<svg width="640" height="640"><mask id="m"><rect width="640" height="640" fill="white"/></mask><rect width="640" height="640" fill="red" mask="url(#m)"/></svg>"##;
        let calls = Cell::new(0);
        let expected = decode(source, &|| {
            calls.set(calls.get() + 1);
            Ok(())
        })
        .unwrap();
        assert!(expected.pixels.iter().all(|&p| p == 0xffff0000));
        // Cancel on every observed rendering checkpoint, including mask
        // generation/compositing and the final decode callback.
        let total = calls.get();
        assert!(total > 20);
        for stop in 2..=total {
            calls.set(0);
            assert_eq!(
                decode(source, &|| {
                    calls.set(calls.get() + 1);
                    if calls.get() == stop {
                        Err("cancelled SVG effects".into())
                    } else {
                        Ok(())
                    }
                })
                .unwrap_err(),
                "cancelled SVG effects"
            );
        }
    }

    #[test]
    fn svg_input_geometry_work_and_cancel_limits_are_enforced() {
        let overlong = format!("<svg>{}</svg>", " ".repeat(MAX_SOURCE));
        assert!(decode(overlong.as_bytes(), &|| Ok(()))
            .unwrap_err()
            .contains("1 MiB"));
        reject(&"<g/>".repeat(MAX_NODES), "node");
        reject(
            &format!("<path d='M0 0{}'/>", "l1 0".repeat(MAX_SEGMENTS)),
            "segment",
        );
        // Invalid negative radius takes the SVG2 initial value0; it is not
        // a resource refusal. Keep the actual coordinate guard separately.
        assert!(svg("<circle r='-1'/>").pixels.iter().all(|pixel|*pixel==0));
        reject("<circle r='100000000'/>","coordinate");
        reject(
            "<rect transform='scale(10000000) scale(10000000)'/>",
            "transform",
        );
        let source = br#"<svg width="512" height="512"><rect width="512" height="512"/></svg>"#;
        let calls = Cell::new(0);
        let error = decode(source, &|| {
            calls.set(calls.get() + 1);
            if calls.get() >= 3 {
                Err("cancelled in SVG raster".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(error, "cancelled in SVG raster");
        let source=br#"<svg width="32" height="32"><g opacity=".5"><g opacity=".5"><rect width="32" height="32"/></g></g></svg>"#;
        // The decode path above checks the shared opacity pixel budget; here a tiny
        // work budget exercises exhaustion without a slow allocation stress test.
        let mut work = Work {
            left: 5,
            since_check: 0,
            segments: 0,
            clips: 0,
            layers: 0,
            filtered: 0,
            scissor: Rect::default(),
            damage: Rect::default(),
            parent: None,
            check: &|| Ok(()),
        };
        assert!(parse_xml(std::str::from_utf8(source).unwrap(), true, &mut work)
            .err()
            .unwrap()
            .contains("work limit"));
    }
}

#[cfg(test)]
#[path="image_svg_names_tests.rs"]
mod names_tests;
#[cfg(test)]
#[path="image_svg_geometry_tests.rs"]
mod geometry_tests;
#[cfg(test)]
#[path="image_svg_viewport_tests.rs"]
mod viewport_tests;
#[cfg(test)]
#[path="image_svg_presentation_tests.rs"]
mod presentation_tests;
#[cfg(test)]
#[path = "image_svg_clip_shape_tests.rs"]
mod clip_shape_tests;
#[cfg(test)]
#[path="image_svg_text_tests.rs"]
mod text_tests;
#[cfg(test)]
pub(crate) use text_tests::{with_font as with_text_font, LETTERS as TEXT_LETTERS};
#[cfg(test)]
#[path="image_svg_servers_tests.rs"]
mod servers_tests;
#[cfg(test)]
#[path="image_svg_length_tests.rs"]
mod length_tests;
#[cfg(test)]
#[path="image_svg_paint_recovery_tests.rs"]
mod paint_recovery_tests;
#[cfg(test)]
#[path="image_svg_animation_tests.rs"]
mod animation_tests;
#[cfg(test)]
#[path="image_svg_document_tests.rs"]
mod document_tests;
#[cfg(test)]
#[path="image_svg_stylesheet_tests.rs"]
mod stylesheet_tests;
#[cfg(test)]
#[path="image_svg_filter_tests.rs"]
mod filter_tests;
#[cfg(test)]
#[path="image_svg_picture_tests.rs"]
mod picture_tests;
#[cfg(test)]
#[path="image_svg_coverage_tests.rs"]
mod coverage_tests;
