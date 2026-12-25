//! What scripts learn about the place and the path of SVG elements.
//! https://www.w3.org/TR/SVG2/types.html#InterfaceSVGGraphicsElement
//! https://www.w3.org/TR/SVG2/types.html#InterfaceSVGGeometryElement
use super::super::matrix_api::Matrix;
use super::super::{Fault, Host, Runtime, Value};
use super::ScriptedOperation;
use crate::image::{SvgBoxParts, SvgOutline};
use crate::interface_description::{DefaultValue, Dictionary, Field, Type};
use std::sync::Arc;

pub(crate) static BOX_OPTIONS: Dictionary = Dictionary {
    name: "SVGBoundingBoxOptions",
    parent: None,
    fields: &[part("clipped", false), part("fill", true), part("markers", false), part("stroke", false)],
};

const fn part(name: &'static str, included: bool) -> Field { Field::or(name, Type::Boolean, DefaultValue::Boolean(included)) }

impl ScriptedOperation {
    pub(crate) const ELEMENT_BOX: Self = Self(|runtime, object, args, host| {
        let parts = parts(runtime, args.first().unwrap_or(&Value::Undefined), host)?;
        // An element without geometry has an empty box.
        let area = host.svg_box(object, parts).map_err(Fault::new)?.unwrap_or_default();
        runtime.new_rect_value(area, true)
    });
    pub(crate) const NEAR_MATRIX: Self = Self(|runtime, object, _, host| {
        let place = host.svg_place(object).map_err(Fault::new)?;
        matrix(runtime, place.map(|place| place.near))
    });
    pub(crate) const FAR_MATRIX: Self = Self(|runtime, object, _, host| {
        let place = host.svg_place(object).map_err(Fault::new)?;
        matrix(runtime, place.map(|place| place.far))
    });
    pub(crate) const POINT_IN_FILL: Self = Self(|runtime, object, args, host| {
        let [x, y, ..] = runtime.point_init(args.first().unwrap_or(&Value::Undefined), host)?;
        Ok(Value::Bool(outline(runtime, object, false, host)?.in_fill((x, y))))
    });
    pub(crate) const POINT_IN_STROKE: Self = Self(|runtime, object, args, host| {
        let [x, y, ..] = runtime.point_init(args.first().unwrap_or(&Value::Undefined), host)?;
        Ok(Value::Bool(outline(runtime, object, true, host)?.in_stroke((x, y))))
    });
    pub(crate) const PATH_LENGTH: Self = Self(|runtime, object, _, host| Ok(Value::Number(f64::from(outline(runtime, object, false, host)?.length() as f32))));
    pub(crate) const PATH_POINT: Self = Self(|runtime, object, args, host| {
        let Some((x, y)) = outline(runtime, object, false, host)?.point(args[0].to_number()) else {
            return Err(invalid(runtime, "The path of the element is empty.")?);
        };
        runtime.new_point_value([x, y, 0., 1.], true)
    });
    pub(crate) const NEW_POINT: Self = Self(|runtime, _, _, _| runtime.new_point_value([0., 0., 0., 1.], true));
    pub(crate) const NEW_MATRIX: Self = Self(|runtime, _, _, _| runtime.new_matrix_value(Matrix::IDENTITY));
    pub(crate) const NEW_RECT: Self = Self(|runtime, _, _, _| runtime.new_rect_value([0.; 4], true));
}

fn matrix(runtime: &mut Runtime, values: Option<[f64; 6]>) -> Result<Value, Fault> {
    values.map_or(Ok(Value::Null), |values| runtime.new_matrix_value(Matrix::flat(values)))
}

fn invalid(runtime: &mut Runtime, message: &str) -> Result<Fault, Fault> { Ok(Fault::thrown(runtime.native_dom_exception("InvalidStateError", message)?)) }

fn outline(runtime: &mut Runtime, object: u32, stroke: bool, host: &mut dyn Host) -> Result<Arc<SvgOutline>, Fault> {
    match host.svg_outline(object, stroke).map_err(Fault::new)? {
        Some(outline) => Ok(outline),
        None => Err(invalid(runtime, "The element has no path that can be measured.")?),
    }
}

fn parts(runtime: &mut Runtime, source: &Value, host: &mut dyn Host) -> Result<SvgBoxParts, Fault> {
    let mut parts = SvgBoxParts::FILL;
    if matches!(source, Value::Null | Value::Undefined) { return Ok(parts); }
    if !matches!(source, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
        return Err(Fault::exception("TypeError", "SVGBoundingBoxOptions requires an object dictionary."));
    }
    for field in BOX_OPTIONS.fields {
        let value = runtime.read_property(source, field.name, host)?;
        if matches!(value, Value::Undefined) { continue; }
        let included = value.truthy();
        match field.name { "clipped" => parts.clipped = included, "fill" => parts.fill = included, "markers" => parts.markers = included, _ => parts.stroke = included }
    }
    Ok(parts)
}
