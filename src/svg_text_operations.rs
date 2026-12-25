//! What scripts learn about the characters of SVG text.
//! https://www.w3.org/TR/SVG2/text.html#InterfaceSVGTextContentElement
use super::super::{Fault, Host, Runtime, Value};
use super::ScriptedOperation;
use crate::image::PlacedText;
use crate::interface_description::Type;
use std::ops::Range;
use std::sync::Arc;

impl ScriptedOperation {
    pub(crate) const TEXT_CHARACTERS: Self = Self(|_, object, _, host| Ok(Value::Number(text(object, host)?.count() as f64)));
    pub(crate) const TEXT_LENGTH: Self = Self(|_, object, _, host| {
        let text = text(object, host)?;
        Ok(float(text.length(0, f64::INFINITY)))
    });
    pub(crate) const TEXT_PART_LENGTH: Self = Self(|runtime, object, args, host| {
        let text = text(object, host)?;
        let first = text.index(runtime, &args[0])?;
        Ok(float(text.length(first, whole(&args[1]))))
    });
    pub(crate) const TEXT_START: Self = Self(|runtime, object, args, host| position(runtime, object, args, host, PlacedText::start));
    pub(crate) const TEXT_END: Self = Self(|runtime, object, args, host| position(runtime, object, args, host, PlacedText::end));
    pub(crate) const TEXT_EXTENT: Self = Self(|runtime, object, args, host| {
        let area = character(runtime, object, args, host, PlacedText::extent)?;
        runtime.new_rect_value(area, true)
    });
    pub(crate) const TEXT_ANGLE: Self = Self(|runtime, object, args, host| Ok(float(character(runtime, object, args, host, PlacedText::angle)?)));
    pub(crate) const TEXT_AT: Self = Self(|runtime, object, args, host| {
        let [x, y, ..] = runtime.point_init(args.first().unwrap_or(&Value::Undefined), host)?;
        let text = text(object, host)?;
        let found = text.placed.and_then(|(placed, range)| Some(placed.at(range.clone(), (x, y))? - range.start));
        Ok(Value::Number(found.map_or(-1., |at| at as f64)))
    });
}

/// The characters inside one element. An element that is not rendered has none.
struct Text { placed: Option<(Arc<PlacedText>, Range<usize>)> }

impl Text {
    fn count(&self) -> usize { self.placed.as_ref().map_or(0, |(_, range)| range.len()) }

    /// The length of a part, which ends with the text at the latest.
    fn length(&self, first: usize, count: f64) -> f64 {
        self.placed.as_ref().map_or(0., |(placed, range)| {
            let end = (first as f64 + count).min(range.len() as f64) as usize;
            placed.length(range.start + first..range.start + end)
        })
    }

    fn index(&self, runtime: &mut Runtime, value: &Value) -> Result<usize, Fault> {
        let index = whole(value);
        if index < self.count() as f64 { return Ok(index as usize); }
        Err(outside(runtime)?)
    }
}

fn outside(runtime: &mut Runtime) -> Result<Fault, Fault> {
    Ok(Fault::thrown(runtime.native_dom_exception("IndexSizeError", "The text has no character with this index.")?))
}

fn text(object: u32, host: &mut dyn Host) -> Result<Text, Fault> { Ok(Text { placed: host.svg_text(object).map_err(Fault::new)? }) }

/// An unsigned long, whose value is a primitive by now.
fn whole(value: &Value) -> f64 { Type::UNSIGNED_LONG.integer(value.to_number()).unwrap_or(0.) }

fn float(value: f64) -> Value { Value::Number(f64::from(value as f32)) }

fn character<T>(runtime: &mut Runtime, object: u32, args: &[Value], host: &mut dyn Host, read: fn(&PlacedText, usize) -> Option<T>) -> Result<T, Fault> {
    let text = text(object, host)?;
    let index = text.index(runtime, &args[0])?;
    match text.placed.and_then(|(placed, range)| read(&placed, range.start + index)) {
        Some(value) => Ok(value),
        None => Err(outside(runtime)?),
    }
}

fn position(runtime: &mut Runtime, object: u32, args: &[Value], host: &mut dyn Host, read: fn(&PlacedText, usize) -> Option<(f64, f64)>) -> Result<Value, Fault> {
    let (x, y) = character(runtime, object, args, host, read)?;
    runtime.new_point_value([x, y, 0., 1.], true)
}
