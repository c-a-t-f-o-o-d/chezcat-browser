//! Element operations that create script objects or run other operations.
use super::{Fault, Host, PropertyKey, Runtime, Value};

#[path = "svg_text_operations.rs"]
mod svg_text;
#[path = "svg_geometry_operations.rs"]
mod svg_geometry;
#[path = "svg_path_data_operations.rs"]
mod svg_path_data;
pub(crate) use svg_geometry::BOX_OPTIONS;
#[path = "client_rect_operations.rs"]
mod client_rects;
#[path = "focus_operations.rs"]
mod focus;
pub(crate) use focus::{FocusOptions, FOCUS_OPTIONS};
#[path = "fragment_operations.rs"]
mod fragment;
pub(crate) use fragment::FragmentStep;
#[path = "rendered_text_operations.rs"]
mod rendered_text;

/// An operation of a described interface that the engine runs.
#[derive(Clone, Copy)]
pub(crate) struct ScriptedOperation(fn(&mut Runtime, u32, &[Value], &mut dyn Host) -> Result<Value, Fault>);

impl ScriptedOperation {
    pub(super) const fn new(run: fn(&mut Runtime, u32, &[Value], &mut dyn Host) -> Result<Value, Fault>) -> Self { Self(run) }

    pub(crate) const TOGGLE_ATTRIBUTE: Self = Self(toggle_attribute);
    pub(crate) const ATTRIBUTE_NAMES: Self = Self(attribute_names);
    pub(crate) const ANIMATION_START: Self = Self(animation_start);
    pub(crate) const ANIMATION_DURATION: Self = Self(animation_duration);

    pub(crate) const ANIMATION_HANDLERS: [Self; 3] = [Self(animation_handler::<0>), Self(animation_handler::<1>), Self(animation_handler::<2>)];

    pub(super) fn run(self, runtime: &mut Runtime, object: u32, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        (self.0)(runtime, object, args, host)
    }
}

fn toggle_attribute(runtime: &mut Runtime, object: u32, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
    let name = &args[..1];
    let Value::Bool(present) = runtime.call_host(object, "hasAttribute", name, host)? else {
        return Err(Fault::new("Native attribute presence did not return a boolean."));
    };
    // An undefined second argument counts as false, not as omitted.
    let desired = args.get(1).map_or(!present, Value::truthy);
    if desired && !present {
        let name = runtime.copy_value(&args[0])?;
        runtime.call_host(object, "setAttribute", &[name, Value::String(String::new())], host)?;
    } else if present && !desired {
        runtime.call_host(object, "removeAttribute", name, host)?;
    }
    Ok(Value::Bool(desired))
}

fn animation_start(runtime: &mut Runtime, object: u32, _: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
    match host.animation_start(object).map_err(Fault::new)? {
        Some(time) => Ok(Value::Number(time)),
        None => Err(Fault::thrown(runtime.native_dom_exception("InvalidStateError", "The animation has no interval that begins.")?)),
    }
}

fn animation_handler<const INDEX: usize>(runtime: &mut Runtime, object: u32, _: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
    runtime.settle_content_handler(object, ["onbegin", "onend", "onrepeat"][INDEX], host)?;
    host.animation_handler(object, INDEX).map_err(Fault::new)
}

fn animation_duration(runtime: &mut Runtime, object: u32, _: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
    match host.animation_duration(object) {
        Some(time) => Ok(Value::Number(time)),
        None => Err(Fault::thrown(runtime.native_dom_exception("NotSupportedError", "The animation has no simple duration.")?)),
    }
}

fn attribute_names(runtime: &mut Runtime, object: u32, _: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
    let names = host.attribute_name_snapshot(object).map_err(Fault::new)?;
    if names.len() > runtime.limits.heap.object_properties {
        return Err(Fault::new("Attribute names exceed the array/property allowance."));
    }
    let output = Value::Object(runtime.new_object(Some(names.len()))?);
    for (index, name) in names.into_iter().enumerate() {
        runtime.step()?;
        let (text, units) = name.into_parts();
        let value = units.map_or_else(|| Value::String(text), Value::StringUnits);
        runtime.create_data_property(&output, PropertyKey::String(index.to_string()), value, host)?;
    }
    Ok(output)
}
