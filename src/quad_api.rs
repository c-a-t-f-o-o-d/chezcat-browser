//! DOMQuad. Its points are ordinary DOMPoint objects that a page can change.
//! https://www.w3.org/TR/geometry-1/#DOMQuad
use super::engine_interface_tables::{Objects, Run};
use super::matrix_api::Geometry;
use super::point_api::POINT_INIT;
use super::{Fault, Host, Runtime, Value};
use crate::interface_description::{Argument, DefaultValue, Dictionary, Exposure, Field, Interface, LiveProperties, Member, Parent, Place, Signature, Type};

const NAMES: [&str; 4] = ["p1", "p2", "p3", "p4"];
const POINT: Type = Type::Dictionary(&POINT_INIT);

static QUAD_INIT: Dictionary = Dictionary {
    name: "DOMQuadInit",
    parent: None,
    fields: &[Field::new("p1", POINT), Field::new("p2", POINT), Field::new("p3", POINT), Field::new("p4", POINT)],
};

const fn given(index: usize) -> Argument { Argument::or(NAMES[index], POINT, DefaultValue::EmptyDictionary).converts_itself() }

const fn from(name: &'static str, result: &'static [Signature], run: Run) -> Member<Objects> { Member::operation(name, result, run).at(Place::Constructor) }

const QUAD: Type = Type::Interface("DOMQuad");

fn point<const INDEX: usize>(runtime: &mut Runtime, id: usize, _: Vec<Value>, _: &mut dyn Host) -> Result<Value, Fault> {
    Ok(Value::Object(runtime.quad_points(id)[INDEX]))
}

const fn read<const INDEX: usize>() -> Member<Objects> { Member::read_only(NAMES[INDEX], Type::Interface("DOMPoint"), Run::Member(point::<INDEX>)) }

pub(super) static INTERFACE: Interface<Objects> = Interface {
    name: "DOMQuad",
    parent: Parent::None,
    exposed: Exposure::EVERYWHERE,
    secure_context: false,
    is: |runtime, id| matches!(runtime.objects[id].geometry.as_deref(), Some(Geometry::Quad(_))),
    constructor: Some((&[Signature::new(&[given(0), given(1), given(2), given(3)], Type::Undefined)], Run::Constructor(|runtime, args, _, host| {
        let mut points = [[0.; 4]; 4];
        for (index, point) in points.iter_mut().enumerate() { *point = runtime.point_init(args.get(index).unwrap_or(&Value::Undefined), host)?; }
        runtime.new_quad_value(points)
    }))),
    mixins: &[],
    members: &[
        from("fromRect", &[Signature::new(&[Argument::or("other", Type::Dictionary(&super::rect_api::RECT_INIT), DefaultValue::EmptyDictionary).converts_itself()], QUAD)],
            Run::Static(|runtime, args, host| {
                let [x, y, width, height] = runtime.rect_init(args.first().unwrap_or(&Value::Undefined), host)?;
                runtime.new_quad_value([[x, y, 0., 1.], [x + width, y, 0., 1.], [x + width, y + height, 0., 1.], [x, y + height, 0., 1.]])
            })),
        from("fromQuad", &[Signature::new(&[Argument::or("other", Type::Dictionary(&QUAD_INIT), DefaultValue::EmptyDictionary).converts_itself()], QUAD)],
            Run::Static(|runtime, args, host| {
                let source = args.first().unwrap_or(&Value::Undefined);
                let mut points = [[0., 0., 0., 1.]; 4];
                if matches!(source, Value::Null | Value::Undefined) { return runtime.new_quad_value(points); }
                if !matches!(source, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
                    return Err(Fault::exception("TypeError", "DOMQuadInit requires an object dictionary."));
                }
                for (point, field) in points.iter_mut().zip(QUAD_INIT.fields) {
                    *point = runtime.geometry_call(|runtime| {
                        let value = runtime.read_property(source, field.name, host)?;
                        runtime.point_init(&value, host)
                    })?;
                }
                runtime.new_quad_value(points)
            })),
        read::<0>(), read::<1>(), read::<2>(), read::<3>(),
        Member::operation("getBounds", &[Signature::new(&[], Type::Interface("DOMRect"))], Run::Member(|runtime, id, _, _| {
            let points = runtime.quad_points(id).map(|point| runtime.objects[point].rect.expect("a point of a quadrilateral").snapshot().0);
            // One coordinate that is no number makes the result none.
            let span = |axis: usize| {
                let values = points.map(|point| point[axis]);
                let end = |pick: fn(f64, f64) -> f64| if values.iter().any(|value| value.is_nan()) { f64::NAN } else { values.into_iter().reduce(pick).unwrap() };
                (end(f64::min), end(f64::max))
            };
            let ((left, right), (top, bottom)) = (span(0), span(1));
            runtime.new_rect_value([left, top, right - left, bottom - top], true)
        })),
        Member::operation("toJSON", &[Signature::new(&[], Type::Object)], Run::Member(|runtime, id, _, _| {
            let points = runtime.quad_points(id);
            let json = runtime.new_object(None)?;
            for (name, point) in NAMES.into_iter().zip(points) { runtime.set_property(json, name.into(), Value::Object(point))?; }
            Ok(Value::Object(json))
        })),
    ],
    live: LiveProperties::NONE,
};

impl Runtime {
    pub(super) fn initialize_quad_api(&mut self) -> Result<usize, Fault> {
        let prototype = self.new_object(None)?;
        self.install_described_interface("DOMQuad", prototype)?;
        Ok(prototype)
    }

    fn quad_points(&self, id: usize) -> [usize; 4] {
        match self.objects[id].geometry.as_deref() { Some(&Geometry::Quad(points)) => points, _ => unreachable!("the receiver was checked") }
    }

    fn new_quad_value(&mut self, points: [[f64; 4]; 4]) -> Result<Value, Fault> {
        self.hold_new_objects(|runtime| {
            let mut ids = [0; 4];
            for (id, point) in ids.iter_mut().zip(points) {
                let Value::Object(point) = runtime.new_point_value(point, true)? else { unreachable!("a point is an object") };
                *id = point;
            }
            runtime.new_geometry_value(Geometry::Quad(ids))
        })
    }
}

#[cfg(test)]
#[path = "quad_api_tests.rs"]
mod tests;
