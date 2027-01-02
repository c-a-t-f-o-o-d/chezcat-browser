//! Path data that scripts read and write as a list of segments.
//! https://svgwg.org/specs/paths/#InterfaceSVGPathData
use super::super::{Fault, Host, PropertyKey, Runtime, Value};
use super::ScriptedOperation;
use crate::image::SvgOutline;

/// The letter of a command and its numbers.
type Segment = (u8, Vec<f64>);

impl ScriptedOperation {
    pub(crate) const PATH_DATA: Self = Self(|runtime, object, args, host| {
        let settings = args.first().unwrap_or(&Value::Undefined);
        let normalize = match settings {
            Value::Null | Value::Undefined => false,
            Value::Object(_) | Value::Function(_) | Value::Host(_) => runtime.geometry_call(|runtime| runtime.read_property(settings, "normalize", host))?.truthy(),
            _ => return Err(Fault::exception("TypeError", "SVGPathDataSettings requires an object dictionary.")),
        };
        let mut segments = segments(runtime, object, host)?;
        if normalize { segments = SvgOutline::normalized(&segments); }
        list(runtime, segments.iter().map(Ok), host, |runtime, segment, host| segment_value(runtime, segment, host))
    });
    pub(crate) const SET_PATH_DATA: Self = Self(|runtime, object, args, host| {
        let refused = || Fault::exception("TypeError", "setPathData requires a sequence of path segments.");
        let segments = sequence(runtime, &args[0], refused, host, |runtime, value, host| {
            if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) { return Err(Fault::exception("TypeError", "SVGPathSegment requires an object dictionary.")); }
            let missing = |name: &str| Fault::exception("TypeError", &format!("A path segment needs a {name}."));
            let kind = match runtime.geometry_call(|runtime| runtime.read_property(value, "type", host))? {
                Value::Undefined => return Err(missing("type")),
                kind => runtime.geometry_call(|runtime| runtime.primitive_with_hint(kind, true, host))?.script_text()?,
            };
            let values = match runtime.geometry_call(|runtime| runtime.read_property(value, "values", host))? {
                Value::Undefined => return Err(missing("list of values")),
                values => sequence(runtime, &values, || missing("list of values"), host, |runtime, value, host| {
                    let number = runtime.coordinate(value, host)?;
                    let single = f64::from(number as f32);
                    if single.is_finite() { Ok(single) } else { Err(Fault::exception("TypeError", "The values of a path segment are finite numbers.")) }
                })?,
            };
            // A text that is no command ends the path where it stands.
            let command = match kind.as_bytes() { &[letter] => letter, _ => b' ' };
            Ok((command, values))
        })?;
        runtime.work(segments.len())?;
        let text = Value::String(SvgOutline::path_text(&segments));
        runtime.call_host(object, "setAttribute", &[Value::String("d".into()), text], host)?;
        Ok(Value::Undefined)
    });
    pub(crate) const PATH_SEGMENT_AT: Self = Self(|runtime, object, args, host| {
        let segments = segments(runtime, object, host)?;
        runtime.work(segments.len())?;
        SvgOutline::segment_at(&segments, args[0].to_number()).map_or(Ok(Value::Null), |segment| segment_value(runtime, segment, host))
    });
}

/// The segments of the `d` attribute. An element without one has none.
fn segments(runtime: &mut Runtime, object: u32, host: &mut dyn Host) -> Result<Vec<Segment>, Fault> {
    let text = match runtime.call_host(object, "getAttribute", &[Value::String("d".into())], host)? {
        Value::Null => return Ok(Vec::new()),
        value => value.script_text()?,
    };
    runtime.work(text.len())?;
    SvgOutline::segments(&text, &mut || Ok(())).map_err(Fault::new)
}

fn segment_value(runtime: &mut Runtime, (command, values): &Segment, host: &mut dyn Host) -> Result<Value, Fault> {
    let object = Value::Object(runtime.new_object(None)?);
    rooted(runtime, &object, |runtime| {
        runtime.create_data_property(&object, PropertyKey::String("type".into()), Value::String(char::from(*command).to_string()), host)?;
        let values = list(runtime, values.iter().map(Ok), host, |_, value, _| Ok(Value::Number(*value)))?;
        runtime.create_data_property(&object, PropertyKey::String("values".into()), values, host)
    })?;
    Ok(object)
}

/// A new array with one value for each item.
fn list<T>(runtime: &mut Runtime, items: impl ExactSizeIterator<Item = Result<T, Fault>>, host: &mut dyn Host,
    mut make: impl FnMut(&mut Runtime, T, &mut dyn Host) -> Result<Value, Fault>) -> Result<Value, Fault> {
    if items.len() > runtime.limits.heap.object_properties { return Err(Fault::new("Path segments exceed the array/property allowance.")); }
    let array = Value::Object(runtime.new_object(Some(items.len()))?);
    rooted(runtime, &array, |runtime| {
        for (index, item) in items.enumerate() {
            runtime.step()?;
            let value = make(runtime, item?, host)?;
            runtime.create_data_property(&array, PropertyKey::String(index.to_string()), value, host)?;
        }
        Ok(())
    })?;
    Ok(array)
}

/// The items of a list of the page, each converted before the next is asked for.
fn sequence<T>(runtime: &mut Runtime, source: &Value, refused: impl Fn() -> Fault, host: &mut dyn Host,
    mut convert: impl FnMut(&mut Runtime, &Value, &mut dyn Host) -> Result<T, Fault>) -> Result<Vec<T>, Fault> {
    if !matches!(source, Value::Object(_) | Value::Function(_) | Value::Host(_)) { return Err(refused()); }
    rooted(runtime, source, |runtime| {
        let method = runtime.iterator_method(source, host)?.ok_or_else(&refused)?;
        let source = runtime.copy_value(source)?;
        let mut iterator = runtime.iterator_from_method(source, method, host)?;
        let mut items = Vec::new();
        while let Some(value) = runtime.iterator_next(&mut iterator, host)? {
            runtime.step()?;
            if items.len() >= runtime.limits.heap.object_properties { return Err(Fault::new("A list of path data exceeds the array/property allowance.")); }
            items.push(rooted(runtime, &value, |runtime| convert(runtime, &value, host))?);
        }
        Ok(items)
    })
}

/// Page code that runs in between cannot drop the value.
fn rooted<T>(runtime: &mut Runtime, value: &Value, run: impl FnOnce(&mut Runtime) -> Result<T, Fault>) -> Result<T, Fault> {
    let marker = runtime.root_marker();
    runtime.push_transient_value(value)?;
    let result = run(runtime);
    runtime.restore_root_marker(marker);
    result
}
