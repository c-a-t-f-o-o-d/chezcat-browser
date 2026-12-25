//! DOMPoint and DOMPointReadOnly. Their coordinates are native numbers in the
//! same slots as those of rectangles.
//! https://drafts.fxtf.org/geometry/#DOMPoint
use super::engine_interface_tables::{Objects, Run};
use super::rect_api::Shape;
use super::{Declaration, Fault, Host, Ordinary, Runtime, Value};
use crate::interface_description::{Argument, DefaultValue, Dictionary, Exposure, Field, Interface, LiveProperties, Member, Parent, Signature, Type};

const COORDINATE: Type = Type::UNRESTRICTED_DOUBLE;
const NAMES: [&str; 4] = ["x", "y", "z", "w"];
const ORIGIN: [f64; 4] = [0., 0., 0., 1.];

pub(crate) static POINT_INIT: Dictionary = Dictionary {
    name: "DOMPointInit",
    parent: None,
    fields: &[field("w", 1.), field("x", 0.), field("y", 0.), field("z", 0.)],
};

const fn field(name: &'static str, value: f64) -> Field { Field::or(name, COORDINATE, DefaultValue::Number(value)) }

const fn number(index: usize) -> Argument { Argument::or(NAMES[index], COORDINATE, DefaultValue::Number(ORIGIN[index])).converts_itself() }

const NEW: &[Signature] = &[Signature::new(&[number(0), number(1), number(2), number(3)], Type::Undefined)];

const fn from_point(result: &'static [Signature], mutable: bool) -> Member<Objects> {
    Member::operation("fromPoint", result, if mutable { Run::Static(|runtime, args, host| copy(runtime, args, true, host)) }
        else { Run::Static(|runtime, args, host| copy(runtime, args, false, host)) }).at(crate::interface_description::Place::Constructor)
}

const fn described(name: &'static str) -> Argument { Argument::or(name, Type::Dictionary(&POINT_INIT), DefaultValue::EmptyDictionary).converts_itself() }

const OTHER: Argument = described("other");
/// The argument of a method of another object that takes a point.
pub(crate) const GIVEN: Argument = described("point");

const fn coordinate(index: usize) -> Run {
    match index {
        0 => Run::Member(|runtime, id, _, _| runtime.point_coordinate(id, 0)),
        1 => Run::Member(|runtime, id, _, _| runtime.point_coordinate(id, 1)),
        2 => Run::Member(|runtime, id, _, _| runtime.point_coordinate(id, 2)),
        _ => Run::Member(|runtime, id, _, _| runtime.point_coordinate(id, 3)),
    }
}

const fn assignment(index: usize) -> Run {
    match index {
        0 => Run::Member(|runtime, id, args, _| runtime.set_point_coordinate(id, 0, &args)),
        1 => Run::Member(|runtime, id, args, _| runtime.set_point_coordinate(id, 1, &args)),
        2 => Run::Member(|runtime, id, args, _| runtime.set_point_coordinate(id, 2, &args)),
        _ => Run::Member(|runtime, id, args, _| runtime.set_point_coordinate(id, 3, &args)),
    }
}

const fn read(index: usize) -> Member<Objects> { Member::read_only(NAMES[index], COORDINATE, coordinate(index)) }
const fn change(index: usize) -> Member<Objects> { Member::attribute(NAMES[index], COORDINATE, coordinate(index), assignment(index)) }

pub(super) static READ_ONLY: Interface<Objects> = Interface {
    name: "DOMPointReadOnly",
    parent: Parent::None,
    exposed: Exposure::EVERYWHERE,
    secure_context: false,
    is: |runtime, id| runtime.objects[id].rect.is_some_and(|data| data.shape() == Shape::Point),
    constructor: Some((NEW, Run::Constructor(|runtime, args, _, host| runtime.construct_point(args, false, host)))),
    mixins: &[],
    members: &[
        from_point(&[Signature::new(&[OTHER], Type::Interface("DOMPointReadOnly"))], false),
        read(0), read(1), read(2), read(3),
        Member::operation("matrixTransform",
            &[Signature::new(&[Argument::or("matrix", Type::Dictionary(&super::matrix_api::MATRIX_INIT), DefaultValue::EmptyDictionary).converts_itself()], Type::Interface("DOMPoint"))],
            Run::Member(|runtime, id, args, host| {
                let matrix = runtime.matrix_init(args.first().unwrap_or(&Value::Undefined), host)?;
                let (point, _) = runtime.objects[id].rect.unwrap().snapshot();
                runtime.new_point_value(matrix.point(point), true)
            })),
        Member::operation("toJSON", &[Signature::new(&[], Type::Object)], Run::Member(|runtime, id, _, _| {
            let ([x, y, z, w], _) = runtime.objects[id].rect.unwrap().snapshot();
            let json = runtime.new_object(None)?;
            for (name, value) in NAMES.into_iter().zip([x, y, z, w]) { runtime.set_property(json, name.into(), Value::Number(value))?; }
            Ok(Value::Object(json))
        })),
    ],
    live: LiveProperties::NONE,
};

pub(super) static POINT: Interface<Objects> = Interface {
    name: "DOMPoint",
    parent: Parent::Described(&READ_ONLY),
    exposed: Exposure::EVERYWHERE,
    secure_context: false,
    is: |runtime, id| runtime.objects[id].rect.is_some_and(|data| data.shape() == Shape::Point && data.snapshot().1),
    constructor: Some((NEW, Run::Constructor(|runtime, args, _, host| runtime.construct_point(args, true, host)))),
    mixins: &[],
    members: &[from_point(&[Signature::new(&[OTHER], Type::Interface("DOMPoint"))], true), change(0), change(1), change(2), change(3)],
    live: LiveProperties::NONE,
};

fn copy(runtime: &mut Runtime, args: &[Value], mutable: bool, host: &mut dyn Host) -> Result<Value, Fault> {
    let values = runtime.point_init(args.first().unwrap_or(&Value::Undefined), host)?;
    runtime.new_point_value(values, mutable)
}

impl Runtime {
    /// The prototypes of read-only and of changeable points.
    pub(super) fn initialize_point_api(&mut self) -> Result<[usize; 2], Fault> {
        let read_only = self.new_object(None)?;
        let general = self.install_described_interface("DOMPointReadOnly", read_only)?;
        let point = self.new_object(None)?;
        self.objects[point].prototype = Some(Ordinary::Object(read_only));
        let constructor = self.install_described_interface("DOMPoint", point)?;
        self.objects[self.function_properties[constructor]].prototype = Some(Ordinary::Function(general));
        // [LegacyWindowAlias]
        self.put_binding(self.global_environment, "SVGPoint".into(), Some(Value::Function(constructor)), Declaration::Var, false)?;
        Ok([read_only, point])
    }

    pub(super) fn new_point_value(&mut self, values: [f64; 4], mutable: bool) -> Result<Value, Fault> { self.new_shape_value(values, mutable, Shape::Point) }

    fn construct_point(&mut self, args: &[Value], mutable: bool, host: &mut dyn Host) -> Result<Value, Fault> {
        let mut values = ORIGIN;
        for (value, argument) in values.iter_mut().zip(args) {
            if !matches!(argument, Value::Undefined) { *value = self.coordinate(argument, host)?; }
        }
        self.new_point_value(values, mutable)
    }

    /// The coordinates of a DOMPointInit dictionary.
    pub(super) fn point_init(&mut self, source: &Value, host: &mut dyn Host) -> Result<[f64; 4], Fault> {
        let mut values = ORIGIN;
        if matches!(source, Value::Null | Value::Undefined) { return Ok(values); }
        if !matches!(source, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "DOMPointInit requires an object dictionary."));
        }
        for field in POINT_INIT.fields {
            let index = NAMES.iter().position(|name| *name == field.name).expect("a point has this coordinate");
            let value = self.geometry_call(|runtime| runtime.read_property(source, field.name, host))?;
            if !matches!(value, Value::Undefined) { values[index] = self.coordinate(&value, host)?; }
        }
        Ok(values)
    }

    fn point_coordinate(&self, id: usize, index: usize) -> Result<Value, Fault> { Ok(Value::Number(self.objects[id].rect.unwrap().snapshot().0[index])) }

    fn set_point_coordinate(&mut self, id: usize, index: usize, args: &[Value]) -> Result<Value, Fault> {
        self.objects[id].rect.as_mut().unwrap().set(index, args[0].to_number());
        Ok(Value::Undefined)
    }
}

#[cfg(test)]
#[path = "point_api_tests.rs"]
mod tests;
