//! DOMRectList. The rectangles are properties of the list, which page code
//! cannot replace, remove or add to.
//! https://drafts.fxtf.org/geometry/#DOMRectList
use super::engine_interface_tables::{Objects, Run};
use super::matrix_api::Geometry;
use super::{property_index, Fault, Runtime, Value};
use crate::interface_description::{Argument, Exposure, Interface, LiveProperties, Member, Parent, Signature, Type};

fn unsigned_long(value: f64) -> usize { if value.is_finite() { value.trunc().rem_euclid(4_294_967_296.) as usize } else { 0 } }

const RECT: Type = Type::Nullable(&Type::Interface("DOMRect"));

pub(super) static INTERFACE: Interface<Objects> = Interface {
    name: "DOMRectList",
    parent: Parent::None,
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |runtime, id| runtime.rect_list_length(id).is_some(),
    constructor: None,
    mixins: &[],
    members: &[
        Member::read_only("length", Type::UNSIGNED_LONG, Run::Member(|runtime, id, _, _| Ok(Value::Number(runtime.rect_list_length(id).unwrap_or(0) as f64)))),
        Member::operation("item", &[Signature::new(&[Argument::new("index", Type::UNSIGNED_LONG).converts_itself()], RECT)], Run::Member(|runtime, id, args, host| {
            let index = unsigned_long(runtime.coordinate(&args[0], host)?);
            if index >= runtime.rect_list_length(id).unwrap_or(0) { return Ok(Value::Null); }
            runtime.get_property(id, &index.to_string())
        })),
    ],
    live: LiveProperties::NONE,
};

impl Runtime {
    pub(super) fn initialize_rect_list_api(&mut self) -> Result<usize, Fault> {
        let prototype = self.new_object(None)?;
        self.install_described_interface("DOMRectList", prototype)?;
        let values = self.array_iterator_intrinsic(super::collections::Mode::Values);
        self.store_symbol_property(prototype, self.symbol_iterator.unwrap(), values, Some((false, true, true)))?;
        Ok(prototype)
    }

    pub(super) fn new_rect_list(&mut self, rects: Vec<[f64; 4]>) -> Result<Value, Fault> {
        if rects.len() > self.limits.heap.object_properties { return Err(Fault::new("The rectangles exceed the property allowance of an object.")); }
        self.hold_new_objects(|runtime| {
            let list = runtime.new_geometry_value(Geometry::List(rects.len()))?;
            let Value::Object(id) = list else { unreachable!("a list is an object") };
            for (index, rect) in rects.into_iter().enumerate() {
                let rect = runtime.new_rect_value(rect, true)?;
                runtime.store_property(id, index.to_string(), rect, Some((true, false, true)))?;
            }
            Ok(list)
        })
    }

    fn rect_list_length(&self, id: usize) -> Option<usize> {
        match self.objects[id].geometry.as_deref() { Some(&Geometry::List(length)) => Some(length), _ => None }
    }

    /// Whether a name is an index of a list, which page code cannot define.
    pub(super) fn rect_list_index(&self, id: usize, name: &str) -> Option<bool> {
        let length = self.rect_list_length(id)?;
        property_index(name).map(|index| index < length)
    }
}
