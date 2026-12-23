//! Original static SVG image renderer. XML, geometry, curve flattening,
//! scan conversion and compositing are implemented here without an SVG library.
//! SVG images cannot execute scripts, resolve entities, or fetch resources.
//! References: https://www.w3.org/TR/SVG2/ and SVG path implementation notes.
//! Static clipping/masking follows https://www.w3.org/TR/css-masking-1/.

use super::{dimensions, pixel, reserved, Bitmap, ImageResult};
use std::collections::HashMap;
use std::sync::Arc;

#[path="image_svg_dash.rs"]
mod dash;
#[path="image_svg_presentation.rs"]
mod presentation;
#[path="image_svg_pattern.rs"]
mod pattern;
#[path="image_svg_marker.rs"]
mod marker;
#[path="image_svg_text.rs"]
mod text;
#[path="image_svg_text_style.rs"]
mod text_style;
#[path="image_svg_geometry.rs"]
mod geometry;
#[path = "image_svg_blend.rs"]
mod svg_blend;
use svg_blend::BlendMode;
#[path="image_svg_computed_paint.rs"]
mod computed_paint;
pub(crate) use computed_paint::PaintValues;

const MAX_SOURCE: usize = 1024 * 1024;
const MAX_NODES: usize = 4096;
const MAX_DEPTH: usize = 64;
const MAX_SEGMENTS: usize = 32_768;
const MAX_WORK: usize = 64 * 1024 * 1024;
const MAX_LAYERS: usize = 8 * 1024 * 1024; // Pixels shared by opacity, clipping and mask groups.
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
    check: &'a dyn Fn() -> ImageResult<()>,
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
            return Err("SVG path segment limit reached (32768).".into());
        }
        self.tick(1)
    }
}

pub(super) fn looks_like(data: &[u8]) -> bool {
    // A byte limit must not cut a UTF-8 sequence in half. The outer image
    // loader already caps input; the SVG decoder applies its tighter limit.
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    loop {
        if rest.starts_with("<svg") {
            return rest
                .as_bytes()
                .get(4)
                .is_some_and(|c| c.is_ascii_whitespace() || *c == b'>' || *c == b'/');
        }
        let ending = if rest.starts_with("<?xml") {
            "?>"
        } else if rest.starts_with("<!--") {
            "-->"
        } else {
            return rest.starts_with("<!DOCTYPE svg");
        };
        let Some(end) = rest.find(ending) else {
            return false;
        };
        rest = rest[end + ending.len()..].trim_start();
    }
}

fn xml_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b':' | b'.')
}

fn entity_text(text: &str) -> ImageResult<String> {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        output.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let end = rest
            .find(';')
            .filter(|&n| n <= 16)
            .ok_or("Invalid SVG XML character reference.")?;
        let name = &rest[..end];
        let scalar = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = if let Some(value) = name.strip_prefix("#x") {
                    u32::from_str_radix(value, 16).ok()
                } else if let Some(value) = name.strip_prefix('#') {
                    value.parse::<u32>().ok()
                } else {
                    None
                };
                number
                    .and_then(char::from_u32)
                    .filter(|&c| c != '\0' && (!c.is_control() || matches!(c, '\n' | '\r' | '\t')))
                    .ok_or("SVG only supports built-in XML and Unicode character references.")?
            }
        };
        output.push(scalar);
        rest = &rest[end + 1..];
    }
    output.push_str(rest);
    Ok(output)
}

/// Character data keeps its place among the children of text content. Other
/// elements only need their combined text.
fn append_text(nodes: &mut Vec<Node>, stack: &[usize], parent: usize, text: &str) -> ImageResult<()> {
    let content = matches!(nodes[parent].name.as_str(), "text" | "tspan" | "textPath" | "a")
        && stack.iter().any(|&index| nodes[index].name == "text");
    if !content {
        nodes[parent].text.push_str(text);
        return Ok(());
    }
    if let Some(&last) = nodes[parent].children.last().filter(|&&last| nodes[last].name == "#text") {
        nodes[last].text.push_str(text);
        return Ok(());
    }
    if nodes.len() >= MAX_NODES {
        return Err("SVG element or nesting limit reached.".into());
    }
    let index = nodes.len();
    nodes.push(Node { name: "#text".into(), attrs: Attributes::new(), children: Vec::new(), parent: Some(parent), text: text.into() });
    nodes[parent].children.push(index);
    Ok(())
}

fn parse_xml(text: &str, work: &mut Work<'_>) -> ImageResult<Vec<Node>> {
    let text = text.trim_start_matches('\u{feff}');
    let bytes = text.as_bytes();
    let mut nodes = Vec::<Node>::new();
    let mut stack = Vec::<usize>::new();
    let mut at = 0usize;
    let mut declared = false;
    while at < bytes.len() {
        work.tick(1)?;
        if bytes[at] != b'<' {
            let end = at + text[at..].find('<').unwrap_or(bytes.len() - at);
            if let Some(&parent) = stack.last() {
                append_text(&mut nodes, &stack, parent, &entity_text(&text[at..end])?)?;
            } else if !text[at..end].trim().is_empty() {
                return Err("SVG text occurs outside the root element.".into());
            }
            at = end;
            continue;
        }
        if text[at..].starts_with("<!--") {
            let end = text[at + 4..]
                .find("-->")
                .ok_or("Unterminated SVG XML comment.")?;
            if text[at + 4..at + 4 + end].contains("--") {
                return Err("Invalid SVG XML comment.".into());
            }
            at += 4 + end + 3;
            continue;
        }
        if text[at..].starts_with("<![CDATA[") {
            let end = text[at + 9..]
                .find("]]>")
                .ok_or("Unterminated SVG CDATA.")?;
            let parent = *stack
                .last()
                .ok_or("SVG CDATA needs a containing element.")?;
            append_text(&mut nodes, &stack, parent, &text[at + 9..at + 9 + end])?;
            at += 9 + end + 3;
            continue;
        }
        if text[at..].starts_with("<?") {
            if !nodes.is_empty()
                || declared
                || !text[at..].starts_with("<?xml")
                || !bytes.get(at + 5).is_some_and(u8::is_ascii_whitespace)
            {
                return Err("SVG processing instructions are not supported.".into());
            }
            declared = true;
            let end = text[at + 2..]
                .find("?>")
                .ok_or("Unterminated SVG XML declaration.")?;
            let declaration = &text[at + 2..at + 2 + end];
            if declaration.contains("encoding")
                && !declaration.to_ascii_lowercase().contains("utf-8")
            {
                return Err("SVG XML must use UTF-8.".into());
            }
            at += 2 + end + 2;
            continue;
        }
        if text[at..].starts_with("<!") {
            return Err("SVG document types and entity declarations are not supported.".into());
        }
        at += 1;
        let closing = bytes.get(at) == Some(&b'/');
        if closing {
            at += 1;
        }
        let start = at;
        while bytes.get(at).is_some_and(|&b| xml_name(b)) {
            at += 1;
        }
        if start == at || !bytes[start].is_ascii_alphabetic() {
            return Err("Invalid SVG XML element name.".into());
        }
        let name = &text[start..at];
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            let separated = bytes.get(at).is_some_and(u8::is_ascii_whitespace);
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            match bytes.get(at) {
                Some(b'>') => {
                    at += 1;
                    break;
                }
                Some(b'/') if !closing && bytes.get(at + 1) == Some(&b'>') => {
                    at += 2;
                    self_closing = true;
                    break;
                }
                None => return Err("Truncated SVG XML tag.".into()),
                _ if closing => return Err("Invalid SVG closing tag.".into()),
                _ => {}
            }
            if !separated {
                return Err("SVG XML attributes require whitespace separation.".into());
            }
            if attrs.len() >= 64 {
                return Err("SVG attribute limit reached (64 per element).".into());
            }
            let start = at;
            while bytes.get(at).is_some_and(|&b| xml_name(b)) {
                at += 1;
            }
            if start == at {
                return Err("Invalid SVG XML attribute name.".into());
            }
            let key = &text[start..at];
            if attrs.iter().any(|(old, _)| old == key) {
                return Err("Duplicate SVG XML attribute.".into());
            }
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            if bytes.get(at) != Some(&b'=') {
                return Err("SVG XML attributes require values.".into());
            }
            at += 1;
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            let quote = *bytes
                .get(at)
                .filter(|&&b| matches!(b, b'\'' | b'"'))
                .ok_or("SVG attribute values must be quoted.")?;
            at += 1;
            let start = at;
            while bytes.get(at).is_some_and(|&b| b != quote) {
                if bytes[at] == b'<' {
                    return Err("Invalid '<' in SVG attribute.".into());
                }
                at += 1;
            }
            if at == bytes.len() {
                return Err("Truncated SVG attribute value.".into());
            }
            attrs.push((key.to_owned(), entity_text(&text[start..at])?));
            at += 1;
        }
        if closing {
            let index = stack.pop().ok_or("Unexpected SVG closing tag.")?;
            if nodes[index].name != name {
                return Err("Mismatched SVG XML closing tag.".into());
            }
        } else {
            if nodes.len() >= MAX_NODES || stack.len() >= MAX_DEPTH {
                return Err("SVG XML node or nesting limit reached.".into());
            }
            if stack.is_empty() && !nodes.is_empty() {
                return Err("SVG needs exactly one root element.".into());
            }
            let index = nodes.len();
            nodes.push(Node {
                name: name.into(),
                attrs,
                children: Vec::new(),
                parent: stack.last().copied(),
                text: String::new(),
            });
            if let Some(&parent) = stack.last() {
                nodes[parent].children.push(index);
            }
            if !self_closing {
                stack.push(index);
            }
        }
    }
    if !stack.is_empty() || nodes.first().is_none_or(|n| n.name != "svg") {
        return Err("SVG root element is missing or unclosed.".into());
    }
    if nodes[0]
        .attr("xmlns")
        .is_some_and(|value| value != "http://www.w3.org/2000/svg")
    {
        return Err("Unsupported SVG namespace.".into());
    }
    Ok(nodes)
}

#[derive(Clone, Copy)]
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
        let value=self.raw_number()?;
        if !value.is_finite()||value.abs()>1e7{return Err("SVG coordinate exceeds its finite 10-million-unit limit.".into());}
        Ok(value)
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
            self.at += 1;
            if b.get(self.at).is_some_and(|v| matches!(*v, b'+' | b'-')) {
                self.at += 1;
            }
            let exponent = self.at;
            while b.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
            }
            if exponent == self.at {
                return Err("Invalid SVG numeric exponent.".into());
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
    fn pair(&mut self) -> ImageResult<Point> {
        Ok((self.number()?, self.number()?))
    }
}

fn numbers(text: &str) -> ImageResult<Vec<f64>> {
    let mut reader = Numbers::new(text);
    let mut out = Vec::new();
    while reader.more() {
        if out.len() >= 16 {
            return Err("Too many SVG numeric parameters.".into());
        }
        out.push(reader.number()?);
    }
    Ok(out)
}

fn transform(text: Option<&str>) -> ImageResult<Matrix> {
    let Some(text) = text else {
        return Ok(Matrix::ID);
    };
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
            return Err("Invalid SVG transform.".into());
        }
        reader.at += 1;
        let end = reader.at
            + text[reader.at..]
                .find(')')
                .ok_or("Unclosed SVG transform.")?;
        let values = numbers(&text[reader.at..end])?;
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
            _ => return Err("Unsupported SVG transform or parameter count.".into()),
        };
        matrix = matrix.multiply(next)?;
    }
    Ok(matrix)
}

fn length(text: &str, reference: f64) -> ImageResult<f64> {
    let mut reader = Numbers::new(text);
    let value = reader.number()?;
    let unit = text[reader.at..].trim();
    let factor = match unit {
        "" | "px" => 1.,
        "%" => reference / 100.,
        "pt" => 96. / 72.,
        "pc" => 16.,
        "in" => 96.,
        "cm" => 96. / 2.54,
        "mm" => 96. / 25.4,
        "Q" | "q" => 96. / 101.6,
        _ => return Err("Unsupported SVG length unit.".into()),
    };
    let result = value * factor;
    if !result.is_finite() || result.abs() > 1e7 {
        return Err("SVG length exceeds its coordinate limit.".into());
    }
    Ok(result)
}

fn number_attr(node: &Node, key: &str, default: f64, reference: f64) -> ImageResult<f64> {
    node.attr(key).map_or(Ok(default), |v| length(v, reference))
}

/// Paint used when a server reference cannot be resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fallback {
    None,
    Current,
    Solid(u32),
}

#[derive(Clone, Debug, PartialEq)]
enum Paint {
    None,
    Unavailable,
    Solid(u32),
    Current,
    Server(Arc<str>, Fallback),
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
    unknown: u16,
    paint:Option<PaintContext>,
    vector_effect: Option<bool>,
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
    pub(crate) fn new(font: f64, root_font: f64) -> Self { Self { geometry:None,font,root_font,unknown:0,paint:None,vector_effect:Some(false) } }
    pub(crate) fn property(name: &str) -> bool {
        name == "vector-effect" || geometry::property(name).is_some()
    }
    fn computed_tag(key:&str)->&'static str { if matches!(key,"cx"|"cy"|"r") {"circle"} else {"rect"} }
    pub(crate) fn valid(_tag:&str,key:&str,text:&str,_outer:bool)->ImageResult<bool> {
        if key == "vector-effect" {
            return vector_effect(text, Some(false)).map(|_| true).ok_or_else(unsupported_effect);
        }
        geometry::valid(Self::computed_tag(key),key,text,false)
    }
    pub(crate) fn apply(&mut self,parent:Option<&Self>,tag:&str,key:&str,text:&str,css:bool,outer:bool)->ImageResult<()> {
        if key == "vector-effect" {
            self.vector_effect = vector_effect(text, parent.map_or(Some(false), |p| p.vector_effect));
            return Ok(());
        }
        let mut style=Style { geometry:self.geometry.take(),font_size:self.font,root_font_size:self.root_font,..Style::default() };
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
    pub(crate) fn backing_records(&self)->[Option<(usize,usize)>;4] {
        let mut records=[None;4];
        if let Some(g)=&self.geometry {records[0]=Some((Arc::as_ptr(g) as usize,std::mem::size_of::<geometry::Geometry>()+2*std::mem::size_of::<usize>()));}
        if let Some(p)=self.paint.as_ref().and_then(|p|p.values.as_ref()) {
            records[1]=Some((Arc::as_ptr(p) as usize,std::mem::size_of::<PaintValues>()+2*std::mem::size_of::<usize>()+p.declared_bytes()));
            for (at,value) in [&p.fill,&p.stroke].into_iter().enumerate() {if let Paint::Server(id,_)=value {records[at+2]=Some((Arc::as_ptr(id) as *const u8 as usize,(id.len()+3*std::mem::size_of::<usize>()-1)&!(std::mem::size_of::<usize>()-1)));}}
        }
        records
    }
    /// Local targets named by computed paint, clipping and masking.
    pub(crate) fn local_targets(&self)->impl Iterator<Item=&str> {
        self.paint.as_ref().and_then(|p|p.values.as_deref()).into_iter().flat_map(|p| {
            let servers=[&p.fill,&p.stroke].into_iter().filter_map(|paint|match paint {
                Paint::Server(id,_)=>Some(id.as_ref()),_=>None,
            });
            servers.chain(p.declared().filter(|(key,_)|matches!(*key,"clip-path"|"mask"|"mask-image"))
                .filter_map(|(_,value)|value.and_then(|value|crate::svg_reference::effect(value).ok().flatten())))
        })
    }
    pub(crate) fn mark_unknown(&mut self, key: &str) {
        if key == "vector-effect" { self.vector_effect = None; }
        if let Some(n) = geometry::property(key) { self.unknown |= 1 << n; }
    }
    pub(crate) fn resolve(&self,key:&str,reference:f64)->ImageResult<Option<f64>> {
        if geometry::property(key).is_some_and(|n|self.unknown&(1<<n)!=0) {return Err("SVG computed geometry is unavailable.".into());}
        geometry::resolve(&Style {geometry:self.geometry.clone(),..Style::default()},key,reference)
    }
}

// Unlike stroke-width, vector-effect does not inherit by default.
// Preserve an unavailable winner until the cascade can replace it.
fn vector_effect(value: &str, parent: Option<bool>) -> Option<bool> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("non-scaling-stroke") {
        Some(true)
    } else if value.eq_ignore_ascii_case("inherit") {
        parent
    } else if ["none", "initial", "unset"].iter().any(|word| value.eq_ignore_ascii_case(word)) {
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
    text: Arc<text_style::TextStyle>,
    even_odd: bool,
    clip_even_odd: bool,
    clip: Option<Arc<str>>,
    mask: Option<Arc<str>>,
    mask_alpha: bool,
    mask_mode: Option<bool>,
    cap: Cap,
    join: Join,
    miter: f64,
    dash: Option<Arc<[f64]>>,
    dash_offset: f64,
    paint_order: [presentation::Layer; 3],
    markers: [Option<Arc<str>>; 3],
    visible: bool,
    display: bool,
    overflow_visible: bool,
    stop_color: u32,
    stop_current: bool,
    stop_alpha: f64,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            color: 0xff000000,
            color_known:true,
            fill: Paint::Solid(0xff000000),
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
            text: Arc::default(),
            even_odd: false,
            clip_even_odd: false,
            clip: None,
            mask: None,
            mask_alpha: false,
            mask_mode: None,
            cap: Cap::Butt,
            join: Join::Miter,
            miter: 4.,
            dash: None,
            dash_offset: 0.,
            paint_order: presentation::NORMAL_ORDER,
            markers: [None, None, None],
            visible: true,
            display: true,
            overflow_visible: false,
            stop_color: 0xff000000,
            stop_current: false,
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
            "mask" => {
                self.mask = from.mask.clone();
                self.mask_mode = from.mask_mode;
            }
            "mask-image" => self.mask = from.mask.clone(),
            "mask-type" => self.mask_alpha = from.mask_alpha,
            "mask-mode" => self.mask_mode = from.mask_mode,
            "stroke-linecap" => self.cap = from.cap,
            "stroke-linejoin" => self.join = from.join,
            "stroke-miterlimit" => self.miter = from.miter,
            "display" => self.display = from.display,
            "overflow" => self.overflow_visible = from.overflow_visible,
            "visibility" => self.visible = from.visible,
            "stop-color" => {
                self.stop_color = from.stop_color;
                self.stop_current = from.stop_current;
            }
            "stop-opacity" => self.stop_alpha = from.stop_alpha,
            _ => {}
        }
    }

    // currentColor stays symbolic for inheritance, so an unavailable color only
    // refuses the paint that finally depends on it.
    fn available<'a>(&self, paint: &'a Paint) -> &'a Paint {
        if !self.color_known && matches!(paint, Paint::Current | Paint::Server(_, Fallback::Current)) { &Paint::Unavailable } else { paint }
    }
}

fn color(text: &str) -> ImageResult<u32> {
    if let Some(crate::css::ParsedColor::Solid(argb)) = crate::css::parse_solid_color(text.trim()) {
        return Ok(argb);
    }
    // Keep the image decoder's older RGB forms as a fallback. Standard
    // colors must use the same clamping and rounding as the document.
    let value = text.trim().to_ascii_lowercase();
    if value.starts_with("rgb(") || value.starts_with("rgba(") {
        let start = value.find('(').unwrap() + 1;
        let body = value[start..]
            .strip_suffix(')')
            .ok_or("Invalid SVG RGB color.")?;
        let parts: Vec<&str> = body
            .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
            .filter(|v| !v.is_empty())
            .collect();
        if !(3..=4).contains(&parts.len()) {
            return Err("Invalid SVG RGB component count.".into());
        }
        let mut rgba = [0, 0, 0, 255];
        for (i, part) in parts.iter().enumerate() {
            let n = if i == 3 {
                length(part, 1.)? * 255.
            } else {
                length(part, 255.)?
            };
            rgba[i] = n.clamp(0., 255.).round() as u8;
        }
        return Ok(pixel(rgba[0], rgba[1], rgba[2], rgba[3]));
    }
    Err(format!("Unsupported SVG color {text:?}. Use hexadecimal or RGB colors."))
}

fn local_effect(text: &str) -> ImageResult<Option<Arc<str>>> {
    crate::svg_reference::effect(text).map(|id|id.map(Into::into)).map_err(Into::into)
}

#[derive(Clone)]
struct SvgDeclaration {key:String,value:String,important:bool}
fn declarations(text:&str)->ImageResult<Vec<SvgDeclaration>> {
    let mut out=Vec::new();
    for declaration in text.split(';') {
        let declaration=declaration.trim();if declaration.is_empty(){continue;}
        let (key,value)=declaration.split_once(':').ok_or("Invalid SVG style declaration.")?;
        if out.len()>=64{return Err("SVG style declaration limit reached.".into());}
        let key=key.trim().to_ascii_lowercase();
        if matches!(key.as_str(),"transform"|"transform-origin"|"transform-box"|"d"){return Err(format!("SVG CSS geometry property {key:?} is not implemented."));}
        let (value,important)=if let Some((value,priority))=value.rsplit_once('!') {
            if !priority.trim().eq_ignore_ascii_case("important"){return Err("Invalid SVG declaration priority.".into());}(value.trim(),true)
        }else{(value.trim(),false)};
        out.push(SvgDeclaration{key,value:value.into(),important});
    }
    Ok(out)
}

/// Apply one declaration. False reports an invalid value, which changes nothing.
fn style_property(
    style: &mut Style,
    parent: &Style,
    key: &str,
    value: &str,
    viewport: Point,
) -> ImageResult<bool> {
    if key == "vector-effect" {
        style.non_scaling_stroke = vector_effect(value, Some(parent.non_scaling_stroke))
            .ok_or_else(unsupported_effect)?;
        return Ok(true);
    }
    if key == "isolation" {
        style.isolate = match value.trim().to_ascii_lowercase().as_str() {
            "isolate" => true,
            "auto" | "initial" | "unset" => false,
            "inherit" => parent.isolate,
            _ => return Err("Unsupported SVG isolation.".into()),
        };
        return Ok(true);
    }
    if key == "mix-blend-mode" {
        style.blend_mode = BlendMode::parse(value, parent.blend_mode)?;
        return Ok(true);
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
    let fonts = (style.font_size, style.root_font_size);
    let measure = |text: &str| presentation::length(text, diagonal, fonts);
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
            if value.eq_ignore_ascii_case("currentcolor") {
                style.color = parent.color;
                style.color_known = parent.color_known;
            } else {
                assign!(style.color, presentation::color(value)?);
                style.color_known = true;
            }
        }
        "fill" => assign!(style.fill, presentation::paint(value)?),
        "stroke" => assign!(style.stroke, presentation::paint(value)?),
        "opacity" => assign!(style.opacity, presentation::alpha(value)?),
        "fill-opacity" => assign!(style.fill_alpha, presentation::alpha(value)?),
        "stroke-opacity" => assign!(style.stroke_alpha, presentation::alpha(value)?),
        "stop-opacity" => assign!(style.stop_alpha, presentation::alpha(value)?),
        "stroke-width" => assign!(style.width, measure(value)?.filter(|width| *width >= 0.)),
        "stroke-dasharray" => assign!(style.dash, dash::parse(value, &measure)?),
        "stroke-dashoffset" => assign!(style.dash_offset, measure(value)?),
        "fill-rule" | "clip-rule" => {
            let rule = match value {
                "nonzero" => Some(false),
                "evenodd" => Some(true),
                _ => None,
            };
            if key == "fill-rule" { assign!(style.even_odd, rule) } else { assign!(style.clip_even_odd, rule) }
        }
        "clip-path" => style.clip = local_effect(value)?,
        "mask" | "mask-image" => {
            style.mask = local_effect(value)?;
            if key == "mask" {
                style.mask_mode = None;
            }
        }
        "mask-type" => assign!(style.mask_alpha, match value {
            "alpha" => Some(true),
            "luminance" => Some(false),
            _ => None,
        }),
        "mask-mode" => assign!(style.mask_mode, match value {
            "match-source" => Some(None),
            "alpha" => Some(Some(true)),
            "luminance" => Some(Some(false)),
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
        "stroke-miterlimit" => assign!(style.miter, presentation::number(value)?.filter(|limit| *limit >= 0.)),
        "paint-order" => assign!(style.paint_order, presentation::paint_order(value)),
        "marker" | "marker-start" | "marker-mid" | "marker-end" => {
            let Some(target) = marker::reference(value)? else {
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
        "stop-color" => {
            if value.eq_ignore_ascii_case("currentcolor") {
                style.stop_current = true;
            } else {
                assign!(style.stop_color, presentation::color(value)?);
                style.stop_current = false;
            }
        }
        "filter" if value == "none" => {}
        "color-interpolation" if matches!(value, "sRGB" | "srgb") => {}
        "filter"
        | "mask-composite"
        | "mask-position"
        | "mask-size"
        | "mask-repeat"
        | "mask-origin"
        | "mask-clip"
        | "color-interpolation" => return Err(format!("SVG property {key:?} is not implemented.")),
        _ => {}
    }
    Ok(true)
}

struct Rule {
    selector: String,
    specificity: (usize, usize, usize),
    properties: Vec<SvgDeclaration>,
}
fn selector_match(selector: &str, node: &Node) -> bool {
    let mut at = 0;
    let bytes = selector.as_bytes();
    if bytes.first().is_some_and(|b| *b != b'.' && *b != b'#') {
        while at < bytes.len() && !matches!(bytes[at], b'.' | b'#') {
            at += 1;
        }
        if &selector[..at] != "*" && selector[..at] != node.name {
            return false;
        }
    }
    while at < bytes.len() {
        let kind = bytes[at];
        at += 1;
        let start = at;
        while at < bytes.len() && !matches!(bytes[at], b'.' | b'#') {
            at += 1;
        }
        let name = &selector[start..at];
        let matches = if kind == b'#' {
            node.attr("id") == Some(name)
        } else {
            node.attr("class")
                .is_some_and(|v| v.split_ascii_whitespace().any(|v| v == name))
        };
        if !matches {
            return false;
        }
    }
    true
}

fn rules(nodes: &[Node]) -> ImageResult<Vec<Rule>> {
    let mut out = Vec::new();
    let mut bytes = 0usize;
    for node in nodes.iter().filter(|n| n.name == "style") {
        let mut text = node.text.as_str();
        while !text.trim().is_empty() {
            text = text.trim_start();
            if text.starts_with("/*") {
                let end = text[2..].find("*/").ok_or("Unclosed SVG CSS comment.")?;
                text = &text[end + 4..];
                continue;
            }
            let (open, body) = text.split_once('{').ok_or("Invalid SVG stylesheet.")?;
            let (close, rest) = body
                .split_once('}')
                .ok_or("Unclosed SVG stylesheet rule.")?;
            let properties = declarations(close)?;
            for selector in open.split(',') {
                let selector = selector.trim();
                if selector.is_empty()
                    || selector.bytes().any(|c| {
                        !(c.is_ascii_alphanumeric()
                            || matches!(c, b'-' | b'_' | b'.' | b'#' | b'*'))
                    })
                {
                    return Err(
                        "SVG stylesheets support simple element, class and id selectors only."
                            .into(),
                    );
                }
                if out.len() >= 512 {
                    return Err("SVG stylesheet rule limit reached.".into());
                }
                let specificity = (
                    selector.matches('#').count(),
                    selector.matches('.').count(),
                    usize::from(!selector.starts_with(['.', '#', '*'])),
                );
                bytes += selector.len()
                    + properties
                        .iter()
                        .map(|d| d.key.len() + d.value.len())
                        .sum::<usize>();
                if bytes > 4 * MAX_SOURCE {
                    return Err("SVG expanded stylesheet limit reached (4 MiB).".into());
                }
                out.push(Rule {
                    selector: selector.into(),
                    specificity,
                    properties: properties.clone(),
                });
            }
            text = rest;
        }
    }
    out.sort_by_key(|r| r.specificity);
    Ok(out)
}

/// Apply a value the page cascade already checked. None is unavailable.
fn declared(style:&mut Style,parent:&Style,key:&str,value:Option<&str>,viewport:Point)->ImageResult<()> {
    style_property(style,parent,key,value.ok_or("SVG computed paint is unavailable.")?,viewport).map(|_|())
}

fn computed(node:&Node,parent:&Style,rules:&[Rule],viewport:Point,outer:bool,context:Option<&ComputedValues>,origin:Option<&ComputedValues>)->ImageResult<Style> {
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
    let parent=match typed.filter(|values|cascade.is_some_and(|paint|paint.root(source))&&values.inherits()) {
        Some(values)=>{
            let mut base=parent.clone();
            if let Some(c)=context{base.font_size=c.font;base.root_font_size=c.root_font;}
            for (key,value) in values.inherited(){declared(&mut base,parent,key,value,viewport)?;}
            ancestors=base;&ancestors
        }
        None=>parent,
    };
    let mut style=parent.clone();style.opacity=1.;style.display=true;style.clip=None;style.mask=None;style.mask_alpha=false;style.mask_mode=None;style.stop_color=0xff000000;style.stop_current=false;style.stop_alpha=1.;style.geometry=None;style.geometry_unknown=0;
    style.non_scaling_stroke = false;
    style.blend_mode = BlendMode::Normal;
    style.isolate = false;
    style.overflow_visible = false;
    style.text = text_style::TextStyle::child(&style.text);
    let inline=node.attr("style").map(declarations).transpose()?.unwrap_or_default();
    fn paint(style:&mut Style,parent:&Style,key:&str,value:&str,viewport:Point,css:bool)->ImageResult<()> {
        if geometry::property(key).is_some(){return Ok(());}
        if key=="font-size"{return geometry::font_size(style,parent,value,css);}
        style_property(style,parent,key,value,viewport).map(|_|())
    }
    if node.attrs.iter().any(|(key, _)| key.starts_with("on")) {
        return Err("SVG event handlers are not executed in image documents.".into());
    }
    if let Some(context)=context {style.font_size=context.font;style.root_font_size=context.root_font;}
    // Font-relative lengths need this element's final font size.
    for fonts in [true, false] {
        for (key, value) in node.attrs.iter().filter(|(key, _)| matches!(key.as_str(), "font-size" | "font") == fonts) {
            if !supplied(key) {
                paint(&mut style, parent, key, value, viewport, false)?;
            }
        }
        for important in [false, true] {
            let matched = rules.iter().filter(|r| selector_match(&r.selector, node))
                .flat_map(|r| &r.properties);
            for d in matched.chain(&inline) {
                if d.important != important || matches!(d.key.as_str(), "font-size" | "font") != fonts || supplied(&d.key) {
                    continue;
                }
                if cascade.is_some() && presentation::index(&d.key).is_some() {
                    // The typed cascade owns this value. Only keep refusing
                    // inline effects that are valid but not implemented.
                    if !d.value.to_ascii_lowercase().contains("var(") {
                        paint(&mut style.clone(), parent, &d.key, &d.value, viewport, true)?;
                    }
                } else {
                    paint(&mut style, parent, &d.key, &d.value, viewport, true)?;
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
                    declared(&mut style,parent,key,value,viewport)?;
                }
            }
        }
        return Ok(style);
    }
    for (key,value) in &node.attrs {geometry::apply(&mut style,parent,&node.name,key,value,false,outer)?;}
    for important in [false,true] {
        for rule in rules {if selector_match(&rule.selector,node){for d in &rule.properties {if d.important==important{geometry::apply(&mut style,parent,&node.name,&d.key,&d.value,true,outer)?;}}}}
        for d in &inline {if d.important==important{geometry::apply(&mut style,parent,&node.name,&d.key,&d.value,true,outer)?;}}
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
        let relative = command.is_ascii_lowercase();
        let offset = if relative { current } else { (0., 0.) };
        let point = |p: Point| (p.0 + offset.0, p.1 + offset.1);
        if upper == b'M' {
            let p = point(reader.pair()?);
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
                current = point(reader.pair()?);
                add(contour, current, work)?;
            }
            b'H' => {
                current.0 = reader.number()? + offset.0;
                add(contour, current, work)?;
            }
            b'V' => {
                current.1 = reader.number()? + offset.1;
                add(contour, current, work)?;
            }
            b'C' => {
                let a = point(reader.pair()?);
                let b = point(reader.pair()?);
                let end = point(reader.pair()?);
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
                let b = point(reader.pair()?);
                let end = point(reader.pair()?);
                cubic(contour, [current, a, b, end], matrix, work)?;
                if let Some(vertices) = &mut vertices {
                    vertices.cubic([current, a, b, end]);
                }
                cubic_control = b;
                current = end;
            }
            b'Q' | b'T' => {
                let q = if upper == b'Q' {
                    point(reader.pair()?)
                } else if matches!(previous, b'Q' | b'T') {
                    (
                        2. * current.0 - quadratic_control.0,
                        2. * current.1 - quadratic_control.1,
                    )
                } else {
                    current
                };
                let end = point(reader.pair()?);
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
                let radii = reader.pair()?;
                let angle = reader.number()?;
                let large = reader.flag()?;
                let sweep = reader.flag()?;
                let end = point(reader.pair()?);
                let directions = arc(
                    contour, current, end, radii, angle, large, sweep, matrix, work,
                )?;
                if let Some(vertices) = &mut vertices {
                    vertices.arc(end, directions);
                }
                current = end;
            }
            _ => return Err("Unsupported SVG path command or missing parameters.".into()),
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
    let value=|key,default,reference|if geometry::property(key).is_some(){geometry::resolve(style,key,reference).map(|v|v.unwrap_or(default))}else{number_attr(node,key,default,reference)};
    let x=|key,default|value(key,default,viewport.0);
    let y=|key,default|value(key,default,viewport.1);
    let mut contour = Contour {
        points: Vec::new(),
        closed: false,
    };
    match node.name.as_str() {
        "path" => return parse_path(node.attr("d").unwrap_or(""), matrix, work),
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
                add(&mut contour, values.pair()?, work)?;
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

// A clip is a union of child silhouettes, intersected with any referenced clip.
// Combining scanline intervals BEFORE antialiasing is important: painting white
// shapes into an alpha image would give incorrect coverage along shared edges.
enum Clip {
    Empty,
    Shape {
        edges: Vec<(Point, Point)>,
        top: f64,
        bottom: f64,
        even_odd: bool,
    },
    Union(Vec<Clip>),
    Intersection(Box<Clip>, Box<Clip>),
}

impl Clip {
    fn geometry(
        path: &Path,
        matrix: Matrix,
        even_odd: bool,
        work: &mut Work<'_>,
    ) -> ImageResult<Self> {
        let mut edges = Vec::new();
        let mut top = f64::INFINITY;
        let mut bottom = f64::NEG_INFINITY;
        for contour in path {
            if contour.points.len() < 3 {
                continue;
            }
            work.tick(contour.points.len())?;
            for i in 0..contour.points.len() {
                let a = matrix.point(contour.points[i]);
                let b = matrix.point(contour.points[(i + 1) % contour.points.len()]);
                if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
                    return Err("Nonfinite transformed SVG clip path.".into());
                }
                if a.1 != b.1 {
                    top = top.min(a.1.min(b.1));
                    bottom = bottom.max(a.1.max(b.1));
                    edges.push((a, b));
                }
            }
        }
        Ok(Self::Shape {
            edges,
            top,
            bottom,
            even_odd,
        })
    }

    fn intersect(self, other: Self) -> Self {
        Self::Intersection(Box::new(self), Box::new(other))
    }

    fn intervals(&self, y: f64, work: &mut Work<'_>) -> ImageResult<Vec<(f64, f64)>> {
        work.tick(1)?;
        match self {
            Self::Empty => Ok(Vec::new()),
            Self::Shape {
                edges,
                top,
                bottom,
                even_odd,
            } => {
                if y < *top || y >= *bottom {
                    return Ok(Vec::new());
                }
                work.tick(edges.len())?;
                let mut crosses = Vec::new();
                for &(a, b) in edges {
                    if y >= a.1.min(b.1) && y < a.1.max(b.1) {
                        crosses.push((
                            a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1),
                            if b.1 > a.1 { 1 } else { -1 },
                        ));
                    }
                }
                work.tick(crosses.len() * (crosses.len().max(1).ilog2() as usize + 1))?;
                crosses.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut out = Vec::new();
                let (mut winding, mut previous) = (0i32, 0.);
                for (x, delta) in crosses {
                    if (if *even_odd {
                        winding & 1 != 0
                    } else {
                        winding != 0
                    }) && x > previous
                    {
                        out.push((previous, x));
                    }
                    winding += if *even_odd { 1 } else { delta };
                    previous = x;
                }
                Ok(out)
            }
            Self::Union(children) => {
                let mut intervals = Vec::new();
                for child in children {
                    intervals.extend(child.intervals(y, work)?);
                }
                work.tick(intervals.len() * (intervals.len().max(1).ilog2() as usize + 1))?;
                intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut out = Vec::<(f64, f64)>::new();
                for (left, right) in intervals {
                    if let Some(last) = out.last_mut().filter(|last| last.1 >= left) {
                        last.1 = last.1.max(right);
                    } else {
                        out.push((left, right));
                    }
                }
                Ok(out)
            }
            Self::Intersection(left, right) => {
                let a = left.intervals(y, work)?;
                let b = right.intervals(y, work)?;
                work.tick(a.len() + b.len())?;
                let (mut i, mut j) = (0, 0);
                let mut out = Vec::new();
                while i < a.len() && j < b.len() {
                    let start = a[i].0.max(b[j].0);
                    let end = a[i].1.min(b[j].1);
                    if end > start {
                        out.push((start, end));
                    }
                    if a[i].1 < b[j].1 {
                        i += 1;
                    } else {
                        j += 1;
                    }
                }
                Ok(out)
            }
        }
    }
}

fn multiply_alpha(color: &mut u32, factor: f64) {
    let alpha = ((*color >> 24) as f64 * factor).round().clamp(0., 255.) as u32;
    *color = if alpha == 0 {
        0
    } else {
        (*color & 0x00ff_ffff) | (alpha << 24)
    };
}

fn clip_pixels(
    clip: &Clip,
    width: usize,
    height: usize,
    pixels: &mut [u32],
    work: &mut Work<'_>,
) -> ImageResult<()> {
    clip_rows(clip, width, height, work, |y, coverage| {
        for (color, amount) in pixels[y * width..(y + 1) * width].iter_mut().zip(coverage) {
            multiply_alpha(color, amount.clamp(0., 1.));
        }
    })
}

/// Keep painted pixels inside the clip and the original backdrop outside it.
fn restore_outside(
    clip: &Clip,
    width: usize,
    height: usize,
    backdrop: &[u32],
    pixels: &mut [u32],
    work: &mut Work<'_>,
) -> ImageResult<()> {
    clip_rows(clip, width, height, work, |y, coverage| {
        let row = y * width..(y + 1) * width;
        for ((painted, original), amount) in pixels[row.clone()].iter_mut().zip(&backdrop[row]).zip(coverage) {
            if painted != original && *amount < 1. {
                *painted = mix(*original, *painted, amount.clamp(0., 1.));
            }
        }
    })
}

// Interpolate in premultiplied space so transparent colors carry no weight.
fn mix(from: u32, to: u32, amount: f64) -> u32 {
    let weight = |color: u32, amount: f64| (color >> 24) as f64 * amount;
    let (a, b) = (weight(from, 1. - amount), weight(to, amount));
    let alpha = a + b;
    if alpha.round() == 0. {
        return 0;
    }
    let channel = |shift: u32| {
        let value = (((from >> shift) & 255) as f64 * a + ((to >> shift) & 255) as f64 * b) / alpha;
        (value.round().clamp(0., 255.) as u32) << shift
    };
    ((alpha.round().clamp(0., 255.) as u32) << 24) | channel(16) | channel(8) | channel(0)
}

fn clip_rows(
    clip: &Clip,
    width: usize,
    height: usize,
    work: &mut Work<'_>,
    mut row: impl FnMut(usize, &[f64]),
) -> ImageResult<()> {
    let mut coverage = vec![0f64; width];
    for y in 0..height {
        coverage.fill(0.);
        work.tick(width)?;
        for sample in 0..SAMPLES {
            let line = y as f64 + (sample as f64 + 0.5) / SAMPLES as f64;
            for (left, right) in clip.intervals(line, work)? {
                let start = left.max(0.);
                let end = right.min(width as f64);
                if start < end {
                    let first = start.floor() as usize;
                    let last = end.ceil() as usize;
                    work.tick(last - first)?;
                    for (x, amount) in coverage.iter_mut().enumerate().take(last).skip(first) {
                        *amount +=
                            (end.min(x as f64 + 1.) - start.max(x as f64)).max(0.) / SAMPLES as f64;
                    }
                }
            }
        }
        work.tick(width)?;
        row(y, &coverage);
    }
    Ok(())
}

// Keep the raster inputs explicit; no hidden global canvas or paint state.
#[allow(clippy::too_many_arguments)]
fn fill(
    path: &Path,
    matrix: Matrix,
    even_odd: bool,
    paint: &Brush,
    alpha: f64,
    width: usize,
    height: usize,
    pixels: &mut [u32],
    work: &mut Work<'_>,
) -> ImageResult<()> {
    let mut edges = Vec::new();
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for contour in path {
        if contour.points.len() < 3 {
            continue;
        }
        for i in 0..contour.points.len() {
            let a = matrix.point(contour.points[i]);
            let b = matrix.point(contour.points[(i + 1) % contour.points.len()]);
            if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
                return Err("Nonfinite transformed SVG path.".into());
            }
            if a.1 == b.1 {
                continue;
            }
            min_y = min_y.min(a.1.min(b.1));
            max_y = max_y.max(a.1.max(b.1));
            edges.push((a, b));
        }
    }
    if edges.is_empty() || alpha == 0. {
        return Ok(());
    }
    let first = min_y.floor().clamp(0., height as f64) as usize;
    let last = max_y.ceil().clamp(0., height as f64) as usize;
    let mut intersections = Vec::<(f64, i32)>::with_capacity(edges.len());
    let mut coverage = vec![0f64; width];
    for y in first..last {
        coverage.fill(0.);
        work.tick(width)?;
        for sample in 0..SAMPLES {
            let line = y as f64 + (sample as f64 + 0.5) / SAMPLES as f64;
            intersections.clear();
            work.tick(edges.len())?;
            for &(a, b) in &edges {
                if line >= a.1.min(b.1) && line < a.1.max(b.1) {
                    intersections.push((
                        a.0 + (line - a.1) * (b.0 - a.0) / (b.1 - a.1),
                        if b.1 > a.1 { 1 } else { -1 },
                    ));
                }
            }
            work.tick(intersections.len() * (intersections.len().max(1).ilog2() as usize + 1))?;
            intersections.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0i32;
            let mut prior = 0.;
            for &(x, delta) in &intersections {
                if if even_odd {
                    winding & 1 != 0
                } else {
                    winding != 0
                } {
                    let start: f64 = f64::max(prior, 0.);
                    let end: f64 = f64::min(x, width as f64);
                    if start < end {
                        let left = start.floor() as usize;
                        let right = end.ceil() as usize;
                        work.tick(right - left)?;
                        for (column, value) in
                            coverage.iter_mut().enumerate().take(right).skip(left)
                        {
                            *value += (end.min(column as f64 + 1.) - start.max(column as f64))
                                .max(0.)
                                / SAMPLES as f64;
                        }
                    }
                }
                winding += if even_odd { 1 } else { delta };
                prior = x;
            }
        }
        for (x, &amount) in coverage.iter().enumerate() {
            if amount > 0. {
                blend(
                    &mut pixels[y * width + x],
                    paint.color((x as f64 + 0.5, y as f64 + 0.5)),
                    amount.min(1.) * alpha,
                );
            }
        }
    }
    Ok(())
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
    if a.abs() < 1e-12 {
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
}

impl Brush {
    fn color(&self, point: Point) -> u32 {
        let gradient = match self {
            Self::Solid(value) => return *value,
            Self::Pattern(tile) => return tile.color(point),
            Self::Gradient(gradient) => gradient,
        };
        let point = gradient.inverse.point(point);
        let mut position = match gradient.kind {
            GradientKind::Linear(a, b) => {
                let dx = b.0 - a.0;
                let dy = b.1 - a.1;
                let length = dx * dx + dy * dy;
                if length == 0. {
                    1.
                } else {
                    ((point.0 - a.0) * dx + (point.1 - a.1) * dy) / length
                }
            }
            GradientKind::Radial {
                center,
                focus,
                radius,
                inner,
            } => {
                if inner > 0. {
                    match between_circles(point, center, focus, radius, inner) {
                        Some(position) => position,
                        None => return 0,
                    }
                } else if radius == 0. {
                    1.
                } else {
                    let d = (point.0 - focus.0, point.1 - focus.1);
                    let c = (focus.0 - center.0, focus.1 - center.1);
                    let a = d.0 * d.0 + d.1 * d.1;
                    if a < 1e-20 {
                        0.
                    } else {
                        let b = 2. * (d.0 * c.0 + d.1 * c.1);
                        let c = c.0 * c.0 + c.1 * c.1 - radius * radius;
                        let lambda = (-b + (b * b - 4. * a * c).max(0.).sqrt()) / (2. * a);
                        if lambda > 0. {
                            1. / lambda
                        } else {
                            1.
                        }
                    }
                }
            }
        };
        position = match gradient.spread {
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
        interpolate(a, b, (position - left) / (right - left))
    }
}

fn interpolate(a: u32, b: u32, t: f64) -> u32 {
    // SVG gradients interpolate straight RGB and alpha independently (unlike
    // CSS gradients). A transparent-black stop therefore darkens a fade.
    let channel = |shift: u32| {
        let left = ((a >> shift) & 255) as f64;
        let right = ((b >> shift) & 255) as f64;
        ((left + (right - left) * t).round().clamp(0., 255.) as u32) << shift
    };
    channel(24) | channel(16) | channel(8) | channel(0)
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

struct Renderer<'a> {
    nodes: Vec<Node>,
    geometry:Option<&'a [ComputedValues]>,
    rules: Vec<Rule>,
    ids: HashMap<String, usize>,
    styles: Vec<Style>,
    rule_cost: usize,
    width: usize,
    height: usize,
    viewport: Point,
    active: Vec<usize>,
    work: Work<'a>,
}

impl Renderer<'_> {
    fn layer(&mut self) -> ImageResult<Vec<u32>> {
        let count = self.width * self.height;
        self.work.layers = self
            .work
            .layers
            .checked_add(count)
            .filter(|&n| n <= MAX_LAYERS)
            .ok_or("SVG temporary-layer pixel budget reached (opacity, clips and masks).")?;
        self.work.tick(count)?;
        let mut layer = reserved(count)?;
        layer.resize(count, 0);
        Ok(layer)
    }

    /// SVG 2 5.6: an unresolved reference renders nothing. External resources
    /// stay an explicit refusal because this decoder never fetches.
    fn local_use(&self, index: usize, style: &Style) -> ImageResult<Option<Instance>> {
        let node = &self.nodes[index];
        let Some(href) = node.attr("href").or_else(|| node.attr("xlink:href")) else {
            return Ok(None);
        };
        let id = crate::svg_reference::fragment(href)
            .ok_or("SVG use cannot fetch external resources.")?;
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
        let style = self.style(index, parent)?;
        if !style.display && self.nodes[index].name != "symbol" {
            return Ok(None);
        }
        let matrix = matrix.multiply(transform(self.nodes[index].attr("transform"))?)?;
        visited.push(index);
        let result = self.bounds_body(index, &style, matrix, device, visited, size)?;
        visited.pop();
        Ok(result)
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
                for contour in &mut path {
                    self.work.tick(contour.points.len())?;
                    for point in &mut contour.points {
                        *point = matrix.point(*point);
                    }
                }
                Ok(bounds(&path))
            }
            "text" => {
                let mut cells = self.text(index, style, device.multiply(matrix)?)?.cells;
                for contour in &mut cells {
                    self.work.tick(contour.points.len())?;
                    for point in &mut contour.points {
                        *point = matrix.point(*point);
                    }
                }
                Ok(bounds(&cells))
            }
            _ => Ok(None),
        }
    }

    fn enter_clip(&mut self, index: usize) -> ImageResult<()> {
        self.work.tick(1)?;
        self.work.clips += 1;
        if self.work.clips > MAX_NODES {
            return Err("SVG expanded clip-node limit reached (4096).".into());
        }
        if self.active.len() >= MAX_DEPTH || self.active.contains(&index) {
            return Err("SVG clipping/reference nesting limit or cycle reached.".into());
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
        // CSS Masking 1: an unresolved/wrong-kind clip reference means no clip.
        let Some(index) = self
            .ids
            .get(id)
            .copied()
            .filter(|&i| self.nodes[i].name == "clipPath")
        else {
            return Ok(None);
        };
        let object = match self.nodes[index]
            .attr("clipPathUnits")
            .unwrap_or("userSpaceOnUse")
        {
            "userSpaceOnUse" => false,
            "objectBoundingBox" => true,
            _ => return Err("Unsupported SVG clipPathUnits.".into()),
        };
        let units = if object {
            let Some(units) = target_bounds.and_then(Bounds::units) else {
                return Ok(Some(Clip::Empty));
            };
            units
        } else {
            Matrix::ID
        };
        let matrix = matrix
            .multiply(units)?
            .multiply(transform(self.nodes[index].attr("transform"))?)?;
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
        if let Some(id) = &style.clip {
            let bounds = self.object_bounds(index, &style, matrix, None)?;
            if let Some(other) = self.clip_reference(id, bounds, matrix)? {
                clip = clip.intersect(other);
            }
        }
        self.viewport = old_viewport;
        self.active.pop();
        Ok(Some(clip))
    }

    fn clip_child(&mut self, index: usize, parent: &Style, matrix: Matrix) -> ImageResult<Clip> {
        let name = self.nodes[index].name.clone();
        if matches!(name.as_str(), "title" | "desc" | "metadata") {
            return Ok(Clip::Empty);
        }
        self.enter_clip(index)?;
        let style = self.style(index, parent)?;
        if !style.display {
            self.active.pop();
            return Ok(Clip::Empty);
        }
        let matrix = matrix.multiply(transform(self.nodes[index].attr("transform"))?)?;
        let mut clip = match name.as_str() {
            "use" => {
                if let Some(instance) = self.local_use(index, &style)? {
                    if !matches!(self.nodes[instance.target].name.as_str(), "rect" | "circle" | "ellipse"
                        | "line" | "polygon" | "polyline" | "path" | "text") {
                        return Err("SVG clipPath use must directly reference a supported basic shape, path or text.".into());
                    }
                    self.clip_child(instance.target, &style, matrix.multiply(instance.translation)?)?
                } else { Clip::Empty }
            }
            "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline" | "path" => {
                if style.visible {
                    let path = shape(&self.nodes[index], &style, matrix, self.viewport, &mut self.work)?;
                    Clip::geometry(&path, matrix, style.clip_even_odd, &mut self.work)?
                } else { Clip::Empty }
            }
            "text" => {
                let pieces = self.text(index, &style, matrix)?.pieces;
                Clip::Union(pieces.iter().map(|(_, path)| Clip::geometry(path, matrix, false, &mut self.work)).collect::<ImageResult<_>>()?)
            }
            _ => return Err(format!("SVG clipPath child {name:?} is not implemented; use shapes, paths or direct shape references.")),
        };
        // Fill/stroke/opacity do not affect clipping silhouettes. Only the
        // inherited clip-rule and explicit descendant clipping apply.
        if let Some(id) = &style.clip {
            let bounds = self.object_bounds(index, &style, matrix, None)?;
            if let Some(other) = self.clip_reference(id, bounds, matrix)? {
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
        if style.clip.is_none() && style.mask.is_none() {
            return Ok(());
        }
        let bounds = self.object_bounds(index, style, matrix, size)?;
        if let Some(id) = &style.clip {
            if let Some(clip) = self.clip_reference(id, bounds, matrix)? {
                clip_pixels(&clip, self.width, self.height, pixels, &mut self.work)?;
            }
        }
        if let Some(id) = &style.mask {
            self.apply_mask(id, style.mask_mode, bounds, matrix, pixels)?;
        }
        Ok(())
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
            .filter(|&i| self.nodes[i].name == "mask")
        else {
            self.work.tick(pixels.len())?;
            pixels.fill(0); // Invalid mask images are transparent black.
            return Ok(());
        };
        if self.active.len() >= MAX_DEPTH || self.active.contains(&index) {
            return Err("SVG masking/reference nesting limit or cycle reached.".into());
        }
        let node = self.nodes[index].clone();
        let object_region = match node.attr("maskUnits").unwrap_or("objectBoundingBox") {
            "userSpaceOnUse" => false,
            "objectBoundingBox" => true,
            _ => return Err("Unsupported SVG maskUnits.".into()),
        };
        let object_content = match node.attr("maskContentUnits").unwrap_or("userSpaceOnUse") {
            "userSpaceOnUse" => false,
            "objectBoundingBox" => true,
            _ => return Err("Unsupported SVG maskContentUnits.".into()),
        };
        let has_region = ["x", "y", "width", "height"]
            .iter()
            .any(|name| node.attr(name).is_some());
        let units = target_bounds.and_then(Bounds::units);
        if units.is_none() && (object_content || (has_region && object_region)) {
            self.work.tick(pixels.len())?;
            pixels.fill(0);
            return Ok(());
        }
        let region = if has_region {
            let reference = if object_region {
                (1., 1.)
            } else {
                self.viewport
            };
            let x = length(node.attr("x").unwrap_or("-10%"), reference.0)?;
            let y = length(node.attr("y").unwrap_or("-10%"), reference.1)?;
            let w = length(node.attr("width").unwrap_or("120%"), reference.0)?;
            let h = length(node.attr("height").unwrap_or("120%"), reference.1)?;
            if w <= 0. || h <= 0. {
                self.work.tick(pixels.len())?;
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
        let mut layer = self.layer()?;
        // A mask uses styles inherited from its original tree; the mask root's
        // display and opacity do not suppress or attenuate the mask contents.
        for child in node.children {
            self.element(child, &style, mask_matrix, &mut layer, None)?;
        }
        self.effects(index, &style, mask_matrix, &mut layer, None)?;
        self.viewport = old_viewport;
        self.active.pop();
        if let Some(region) = region {
            clip_pixels(&region, self.width, self.height, &mut layer, &mut self.work)?;
        }
        let alpha = mode.unwrap_or(style.mask_alpha);
        for (destinations, masks) in pixels.chunks_mut(4096).zip(layer.chunks(4096)) {
            self.work.tick(destinations.len())?;
            for (destination, mask) in destinations.iter_mut().zip(masks) {
                let luminance = if alpha {
                    1.
                } else {
                    // CSS Masking 1 / Filter Effects luminanceToAlpha, sRGB. Linear
                    // RGB remains an explicit unsupported color-interpolation mode.
                    (0.2126 * ((mask >> 16) & 255) as f64
                        + 0.7152 * ((mask >> 8) & 255) as f64
                        + 0.0722 * (mask & 255) as f64)
                        / 255.
                };
                multiply_alpha(destination, (mask >> 24) as f64 / 255. * luminance);
            }
        }
        self.work.layers -= layer.len();
        Ok(())
    }

    fn style(&mut self, index: usize, parent: &Style) -> ImageResult<Style> {
        let cost = self.nodes[index]
            .attrs
            .iter()
            .map(|(a,b)|a.len()+b.len())
            .sum::<usize>()
            + self.rule_cost
            + 1;
        self.work.tick(cost.checked_mul(4).ok_or("SVG style work overflow.")?)?;
        let origin=self.nodes[index].parent;
        computed(&self.nodes[index], parent, &self.rules, self.viewport,index==0,self.geometry.map(|values|&values[index]),
            origin.and_then(|parent|self.geometry.map(|values|&values[parent])))
    }

    fn brush(
        &mut self,
        paint: &Paint,
        current: u32,
        matrix: Matrix,
        bounds: Bounds,
    ) -> ImageResult<Option<Brush>> {
        let id = match paint {
            Paint::None => return Ok(None),
            Paint::Unavailable => return Err("SVG computed paint is unavailable.".into()),
            Paint::Solid(color) => return Ok(Some(Brush::Solid(*color))),
            Paint::Current => return Ok(Some(Brush::Solid(current))),
            Paint::Server(id, fallback) => {
                let target = self.ids.get(id.as_ref()).copied().filter(|&at| {
                    matches!(self.nodes[at].name.as_str(), "linearGradient" | "radialGradient" | "pattern")
                });
                match (target, fallback) {
                    (Some(target), _) => target,
                    (None, Fallback::None) => return Ok(None),
                    (None, Fallback::Current) => return Ok(Some(Brush::Solid(current))),
                    (None, Fallback::Solid(color)) => return Ok(Some(Brush::Solid(*color))),
                }
            }
        };
        let mut index = id;
        let host = index;
        let kind = self.nodes[index].name.clone();
        if kind == "pattern" {
            return self.pattern(index, matrix, bounds);
        }
        if !matches!(kind.as_str(), "linearGradient" | "radialGradient") {
            return Err("SVG paint servers must be gradients or patterns.".into());
        }
        let mut attrs = Attributes::new();
        let mut stops = None;
        let mut visited = Vec::new();
        loop {
            if visited.len() >= 16 || visited.contains(&index) {
                return Err("SVG gradient reference cycle or depth limit reached.".into());
            }
            visited.push(index);
            let node = &self.nodes[index];
            if !matches!(node.name.as_str(), "linearGradient" | "radialGradient") {
                return Err("SVG gradient references must target gradients.".into());
            }
            for (key, value) in &node.attrs {
                if !attrs.iter().any(|(old, _)| old == key) {
                    attrs.push((key.clone(), value.clone()));
                }
            }
            if stops.is_none() {
                let children: Vec<usize> = node
                    .children
                    .iter()
                    .copied()
                    .filter(|&i| self.nodes[i].name == "stop")
                    .collect();
                if !children.is_empty() {
                    stops = Some(children);
                }
            }
            if let Some(href) = node.attr("href").or_else(|| node.attr("xlink:href")) {
                let id = crate::svg_reference::fragment(href)
                    .ok_or("SVG gradients cannot fetch external references.")?;
                index = *self
                    .ids
                    .get(id)
                    .ok_or("SVG gradient reference was not found.")?;
            } else {
                break;
            }
        }
        let attr = |name: &str| {
            attrs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        let object_units = match attr("gradientUnits").unwrap_or("objectBoundingBox") {
            "objectBoundingBox" => true,
            "userSpaceOnUse" => false,
            _ => return Err("Unsupported SVG gradient units.".into()),
        };
        let unit_matrix = if object_units {
            let w = bounds.right - bounds.left;
            let h = bounds.bottom - bounds.top;
            if w <= 0. || h <= 0. {
                return Ok(None);
            }
            Matrix([w, 0., 0., h, bounds.left, bounds.top])
        } else {
            Matrix::ID
        };
        let gradient_matrix = matrix
            .multiply(unit_matrix)?
            .multiply(transform(attr("gradientTransform"))?)?;
        let Some(inverse) = gradient_matrix.inverse() else {
            return Ok(None);
        };
        let viewport = if object_units {
            (1., 1.)
        } else {
            self.viewport
        };
        let x = |key, default| length(attr(key).unwrap_or(default), viewport.0);
        let y = |key, default| length(attr(key).unwrap_or(default), viewport.1);
        let kind = if kind == "linearGradient" {
            GradientKind::Linear(
                (x("x1", "0%")?, y("y1", "0%")?),
                (x("x2", "100%")?, y("y2", "0%")?),
            )
        } else {
            let center = (x("cx", "50%")?, y("cy", "50%")?);
            let radius = length(
                attr("r").unwrap_or("50%"),
                viewport.0.hypot(viewport.1) / 2f64.sqrt(),
            )?;
            if radius < 0. {
                return Err("SVG gradient radius cannot be negative.".into());
            }
            let inner = length(
                attr("fr").unwrap_or("0"),
                viewport.0.hypot(viewport.1) / 2f64.sqrt(),
            )?
            .max(0.);
            let mut focus = (
                attr("fx").map_or(Ok(center.0), |v| length(v, viewport.0))?,
                attr("fy").map_or(Ok(center.1), |v| length(v, viewport.1))?,
            );
            let d = (focus.0 - center.0).hypot(focus.1 - center.1);
            if inner == 0. && radius > 0. && d >= radius {
                let scale = radius * (1. - 1e-9) / d;
                focus = (
                    center.0 + (focus.0 - center.0) * scale,
                    center.1 + (focus.1 - center.1) * scale,
                );
            }
            GradientKind::Radial {
                center,
                focus,
                radius,
                inner,
            }
        };
        let spread = match attr("spreadMethod").unwrap_or("pad") {
            "pad" => Spread::Pad,
            "repeat" => Spread::Repeat,
            "reflect" => Spread::Reflect,
            _ => return Err("Unsupported SVG gradient spread method.".into()),
        };
        let mut colors = Vec::new();
        let mut last = 0f64;
        for stop in stops.unwrap_or_default() {
            if colors.len() >= 256 {
                return Err("SVG gradient stop limit reached (256).".into());
            }
            self.work.tick(1)?;
            let node = &self.nodes[stop];
            let offset = length(node.attr("offset").unwrap_or("0"), 1.)?
                .clamp(0., 1.)
                .max(last);
            last = offset;
            let parent_style = self.styles[host].clone();
            let style = self.style(stop, &parent_style)?;
            if style.stop_current&&!style.color_known {return Err("SVG computed color is unavailable.".into());}
            let color = if style.stop_current {
                style.color
            } else {
                style.stop_color
            };
            let alpha = ((color >> 24) as f64 * style.stop_alpha).round() as u32;
            colors.push((offset, (color & 0x00ff_ffff) | (alpha << 24)));
        }
        Ok(Some(Brush::Gradient(Gradient {
            inverse,
            kind,
            spread,
            stops: colors,
        })))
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
            Some(length) => dash::length(path, &mut self.work)? / length,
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
                self.markers(index, style, matrix, pixels)?;
            } else if layer == presentation::Layer::Fill {
                if let Some(brush) = self.brush(style.available(&style.fill), style.color, matrix, bounds)? {
                    fill(path, matrix, even_odd, &brush, style.fill_alpha,
                        self.width, self.height, pixels, &mut self.work)?;
                }
            } else if style.width > 0. {
                let Some(brush) = self.brush(style.available(&style.stroke), style.color, matrix, bounds)? else {
                    continue;
                };
                if let Some((outline, matrix)) = self.outline(index, path, style, matrix)? {
                    fill(&outline, matrix, false, &brush, style.stroke_alpha,
                        self.width, self.height, pixels, &mut self.work)?;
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
            // real backdrop, then restore it outside the viewport.
            let backdrop = if inner.clip.is_some() {
                let mut copy = self.layer()?;
                copy.copy_from_slice(pixels);
                Some(copy)
            } else {
                None
            };
            let outer = std::mem::replace(&mut self.viewport, inner.size);
            for child in self.nodes[index].children.clone() {
                self.element(child, style, inner.matrix, pixels, None)?;
            }
            self.viewport = outer;
            if let Some((clip, backdrop)) = inner.clip.zip(backdrop) {
                restore_outside(&clip, self.width, self.height, &backdrop, pixels, &mut self.work)?;
                self.work.layers -= backdrop.len();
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
                    self.element(instance.target, style, matrix.multiply(instance.translation)?, pixels, Some(instance.size))?;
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
            "script" => return Err("SVG scripts are not executed in image documents.".into()),
            "image" => {
                return Err(
                    "Nested images and external resource fetches in SVG are not implemented."
                        .into(),
                )
            }
            "text" => {
                let layout = self.text(index, style, matrix)?;
                // Paint servers use the box of the complete text element.
                if let Some(bounds) = bounds(&layout.cells) {
                    for (style, path) in &layout.pieces {
                        self.paint(index, path, style, matrix, bounds, false, pixels)?;
                    }
                }
            }
            // Text content elements only render inside text.
            "tspan" | "textPath" => {}
            _ => return Err(format!("SVG element {name:?} is not implemented.")),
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
        if self.active.len() >= MAX_DEPTH || self.active.contains(&index) {
            return Err("SVG rendering/reference nesting limit or cycle reached.".into());
        }
        self.work.tick(1)?;
        let style = self.style(index, parent)?;
        // A directly referenced symbol always renders, whatever its display.
        let instance = size.is_some() && self.nodes[index].name == "symbol";
        if !(style.display || instance) || style.opacity == 0. {
            return Ok(());
        }
        let matrix = if index == 0 {
            matrix
        } else {
            matrix.multiply(transform(self.nodes[index].attr("transform"))?)?
        };
        self.active.push(index);
        if style.opacity < 1. || style.clip.is_some() || style.mask.is_some()
            || style.isolate || style.blend_mode != BlendMode::Normal
        {
            let mut layer = self.layer()?;
            self.body(index, &style, matrix, &mut layer, size)?;
            self.effects(index, &style, matrix, &mut layer, size)?;
            let count = layer.len();
            for (destinations, colors) in pixels.chunks_mut(4096).zip(layer.chunks(4096)) {
                self.work.tick(destinations.len())?;
                for (destination, color) in destinations.iter_mut().zip(colors) {
                    style.blend_mode.composite(destination, *color, style.opacity);
                }
            }
            self.work.layers -= count;
        } else {
            self.body(index, &style, matrix, pixels, size)?;
        }
        self.active.pop();
        Ok(())
    }
}

/// Negative dimensions invalidate the attribute. Zero disables rendering
/// but supplies neither intrinsic dimensions nor an aspect ratio.
fn parse_view_box(node: &Node) -> ImageResult<Option<[f64; 4]>> {
    let Some(value) = node.attr("viewBox") else {
        return Ok(None);
    };
    let values: [f64; 4] = numbers(value)?
        .try_into()
        .map_err(|_| "Invalid SVG viewBox dimensions.")?;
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
    let policy = node.attr("preserveAspectRatio").unwrap_or("xMidYMid meet");
    let mut parts = policy.split_ascii_whitespace();
    let mut align = parts.next().unwrap_or("xMidYMid");
    if align == "defer" {
        align = parts.next().unwrap_or("xMidYMid");
    }
    let mode = parts.next().unwrap_or("meet");
    if parts.next().is_some() {
        return Err("Invalid SVG preserveAspectRatio.".into());
    }
    if align == "none" {
        return Ok((
            Matrix([
                width / w,
                0.,
                0.,
                height / h,
                -x * width / w,
                -y * height / h,
            ]),
            (w, h),
        ));
    }
    let scale = match mode {
        "meet" => (width / w).min(height / h),
        "slice" => (width / w).max(height / h),
        _ => return Err("Unsupported SVG aspect-ratio fitting mode.".into()),
    };
    let (horizontal, vertical) = match align {
        "xMinYMin" => (0., 0.),
        "xMidYMin" => (0.5, 0.),
        "xMaxYMin" => (1., 0.),
        "xMinYMid" => (0., 0.5),
        "xMidYMid" => (0.5, 0.5),
        "xMaxYMid" => (1., 0.5),
        "xMinYMax" => (0., 1.),
        "xMidYMax" => (0.5, 1.),
        "xMaxYMax" => (1., 1.),
        _ => return Err("Unsupported SVG aspect-ratio alignment.".into()),
    };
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
    rasterize(data, None, Some(geometry), check)
}

pub(super) fn decode_context(data:&[u8],used:Option<(usize,usize)>,geometry:Option<&[ComputedValues]>,check:&dyn Fn()->ImageResult<()>)->ImageResult<Bitmap> {
    match rasterize(data, used, geometry, check)? {
        SvgRaster::Painted(bitmap) => Ok(bitmap),
        SvgRaster::Empty(..) => Err("SVG image dimensions must be positive.".into()),
    }
}

fn rasterize(
    data: &[u8],
    used: Option<(usize, usize)>,
    geometry: Option<&[ComputedValues]>,
    check: &dyn Fn() -> ImageResult<()>,
) -> ImageResult<SvgRaster> {
    if data.len() > MAX_SOURCE {
        return Err("SVG image source exceeds 1 MiB.".into());
    }
    let text = std::str::from_utf8(data).map_err(|_| "SVG images must use UTF-8.")?;
    let mut work = Work {
        left: MAX_WORK,
        since_check: 0,
        segments: 0,
        clips: 0,
        layers: 0,
        check,
    };
    check()?;
    let nodes = parse_xml(text, &mut work)?;
    if let Some(values)=geometry {
        if values.len()!=nodes.len() {return Err("SVG computed geometry context does not match the source tree.".into());}
        work.tick(values.len().checked_mul(std::mem::size_of::<ComputedValues>()).ok_or("SVG computed geometry work overflow.")?)?;
    }
    for node in &nodes {
        if matches!(
            node.name.as_str(),
            "script"
                | "foreignObject"
                | "animate"
                | "animateMotion"
                | "animateTransform"
                | "set"
                | "discard"
        ) {
            return Err(format!(
                "SVG element {:?} is not implemented in static image documents.",
                node.name
            ));
        }
    }
    let root = &nodes[0];
    let view_box = parse_view_box(root)?;
    let scalable_view_box = view_box.filter(|[_, _, width, height]| *width > 0. && *height > 0.);
    let fallback = scalable_view_box.map_or((300., 150.), |[_, _, width, height]| (width, height));
    let rules=rules(&nodes)?;
    let root_style=computed(root,&Style::default(),&rules,fallback,true,geometry.and_then(|values|values.first()),None)?;
    let explicit_width=geometry::resolve(&root_style,"width",fallback.0)?;
    let explicit_height=geometry::resolve(&root_style,"height",fallback.1)?;
    let mut width=explicit_width.unwrap_or(fallback.0);let mut height=explicit_height.unwrap_or(fallback.1);
    if scalable_view_box.is_some(){
        if explicit_width.is_some()&&explicit_height.is_none(){height=width*fallback.1/fallback.0;}
        else if explicit_height.is_some()&&explicit_width.is_none(){width=height*fallback.0/fallback.1;}
    }
    if let Some((used_width,used_height))=used {width=used_width as f64;height=used_height as f64;}
    if !width.is_finite() || !height.is_finite() || width < 0. || height < 0. {
        return Err("SVG image dimensions must be positive.".into());
    }
    let (width, height) = (width.ceil() as usize, height.ceil() as usize);
    if width == 0 || height == 0 {
        // Retain the per-axis image limit even when no pixels are allocated.
        dimensions(width.max(1), height.max(1))?;
        check()?;
        return Ok(SvgRaster::Empty(width, height));
    }
    let count = dimensions(width, height)?;
    if view_box.is_some() && scalable_view_box.is_none() {
        let mut pixels = reserved(count)?;
        pixels.resize(count, 0);
        check()?;
        return Ok(SvgRaster::Painted(Bitmap { width, height, pixels }));
    }
    let (view, viewport) = viewbox(root, scalable_view_box, width as f64, height as f64)?;
    let matrix = transform(root.attr("transform"))?.multiply(view)?;
    let rule_cost = rules
        .iter()
        .map(|rule| {
            rule.selector.len()
                + rule
                    .properties
                    .iter()
                    .map(|d| d.key.len() + d.value.len())
                    .sum::<usize>()
        })
        .sum();
    let mut ids = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(id) = node.attr("id") {
            ids.entry(id.to_owned()).or_insert(index);
        }
    }
    let mut renderer = Renderer {
        styles: vec![Style::default(); nodes.len()],
        nodes,
        geometry,
        rules,
        ids,
        rule_cost,
        width,
        height,
        viewport,
        active: Vec::new(),
        work,
    };
    let mut stack = vec![(0usize, Style::default())];
    while let Some((index, parent)) = stack.pop() {
        let style = renderer.style(index, &parent)?;
        renderer.styles[index] = style.clone();
        for &child in renderer.nodes[index].children.iter().rev() {
            stack.push((child, style.clone()));
        }
    }
    let mut pixels = reserved(count)?;
    pixels.resize(count, 0);
    renderer.element(0, &Style::default(), matrix, &mut pixels, None)?;
    check()?;
    Ok(SvgRaster::Painted(Bitmap {
        width,
        height,
        pixels,
    }))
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
        reject(r#"<path d="M0 0 A5 5 0 2 0 20 20"/>"#, "flags");
        reject(r#"<path d="L10 10"/>"#, "moveto");
        reject(r#"<path d="M0 0C10 10 20"/>"#, "number");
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
        reject(r#"<g style="mix-blend-mode:unknown"/>"#, "mix-blend-mode");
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
        reject(r#"<path d="M0 0 H1" vector-effect="fixed-position"/>"#, "vector-effect");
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
        reject(
            r#"<use href="https://example.invalid/logo.svg#x"/>"#,
            "external",
        );
        reject(
            r#"<style>g rect {fill:red}</style><rect width="30" height="30"/>"#,
            "selectors",
        );
        reject(
            r#"<rect width="30" height="30" style="transform:scale(2)"/>"#,
            "geometry",
        );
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
        reject(
            r##"<defs><linearGradient id="a" href="#a"/></defs><rect width="10" height="10" fill="url(#a)"/>"##,
            "cycle",
        );
    }

    #[test]
    fn svg_xml_utf8_and_unsupported_features_are_explicit() {
        let source=format!("\u{feff}<?xml version='1.0' encoding='UTF-8'?><!-- {} --><svg width='2' height='2'><title>Cat &amp; &#x1f431;</title><rect width='2' height='2'/></svg>", "a".repeat(4080)+"猫");
        assert!(looks_like(source.as_bytes()));
        assert_eq!(
            super::super::decode(source.as_bytes()).unwrap().pixels,
            vec![0xff000000; 4]
        );
        for body in [
            "<script>throw 1</script>",
            "<defs><script/></defs>",
            "<rect><animate attributeName='x'/></rect>",
            "<foreignObject/>",
        ] {
            reject(body, "static");
        }
        reject("<rect onclick='x()'/>", "handlers");
        reject("<image href='https://example.invalid/x'/>", "external");
        reject("<text><textPath href='#x'>word</textPath></text>", "textPath");
        reject("<rect filter='url(#x)'/>", "not implemented");
        reject("<rect width='3'height='4'/>", "whitespace");
        reject("<rect width='3' width='4'/>", "Duplicate");
        reject("<title>&unknown;</title>", "character references");
        // An invalid color keeps the inherited fill.
        assert_eq!(at(&svg("<rect width='4' height='4' fill='#ééé'/>"), 1, 1), 0xff000000);
        assert!(
            super::super::decode(b"<!DOCTYPE svg [<!ENTITY e 'x'>]><svg/>")
                .unwrap_err()
                .contains("document types")
        );
        assert!(
            super::super::decode(b"<?xml-stylesheet href='https://example.invalid/x'?><svg/>")
                .unwrap_err()
                .contains("processing")
        );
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
        reject(
            r##"<clipPath id="c" clip-path="url(#c)"><rect width="32" height="32"/></clipPath><rect width="32" height="32" clip-path="url(#c)"/>"##,
            "cycle",
        );
        reject(
            r##"<mask id="m"><rect width="32" height="32" fill="white" mask="url(#m)"/></mask><rect width="32" height="32" mask="url(#m)"/>"##,
            "cycle",
        );
        reject(
            r##"<clipPath id="c"><g><rect width="32" height="32"/></g></clipPath><rect width="32" height="32" clip-path="url(#c)"/>"##,
            "clipPath child",
        );
        reject(
            r##"<path id="p" d="M0 0H20V20H0Z"/><use id="u" href="#p"/><clipPath id="c"><use href="#u"/></clipPath><rect width="32" height="32" clip-path="url(#c)"/>"##,
            "directly reference",
        );
        reject(
            r#"<rect width="32" height="32" clip-path="url(https://example.invalid/clip.svg#c)"/>"#,
            "external",
        );
        reject(
            r#"<rect width="32" height="32" mask="url(data:image/svg+xml,x)"/>"#,
            "external",
        );
        reject(
            r##"<rect width="32" height="32" clip-path="url('#c)"/>"##,
            "quoted",
        );
        reject(
            r##"<rect width="32" height="32" mask="url(#a),url(#b)"/>"##,
            "external",
        );
        reject(
            r#"<mask color-interpolation="linearRGB"/>"#,
            "not implemented",
        );
        reject(
            r##"<clipPath id="c" clipPathUnits="bad"/><rect width="32" height="32" clip-path="url(#c)"/>"##,
            "clipPathUnits",
        );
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
        for i in 1..14 {
            definitions.push_str(&format!(r##"<clipPath id="c{i}"><rect width="32" height="32" clip-path="url(#c{})"/><rect width="32" height="32" clip-path="url(#c{})"/></clipPath>"##,i-1,i-1));
        }
        let source = format!(
            r##"<svg width="32" height="32">{definitions}<rect width="32" height="32" clip-path="url(#c13)"/></svg>"##
        );
        let error = decode(source.as_bytes(), &|| Ok(())).unwrap_err();
        assert!(error.contains("expanded clip-node limit"), "{error}");
        let source = br##"<svg width="256" height="256"><mask id="m"><rect width="256" height="256" fill="white"/></mask><rect width="256" height="256" fill="red" mask="url(#m)"/></svg>"##;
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
            check: &|| Ok(()),
        };
        assert!(parse_xml(std::str::from_utf8(source).unwrap(), &mut work)
            .err()
            .unwrap()
            .contains("work limit"));
    }
}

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
#[path="image_svg_text_tests.rs"]
mod text_tests;
#[cfg(test)]
#[path="image_svg_servers_tests.rs"]
mod servers_tests;
