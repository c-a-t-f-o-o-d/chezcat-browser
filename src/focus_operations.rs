//! Moving the focus while the calling script waits.
//! https://html.spec.whatwg.org/multipage/interaction.html#focus-management-apis
use super::super::{Fault, Host, Runtime, Value};
use super::ScriptedOperation;
use crate::interface_description::{DefaultValue, Dictionary, Field, Type};

pub(crate) static FOCUS_OPTIONS: Dictionary = Dictionary {
    name: "FocusOptions",
    parent: None,
    fields: &[Field::new("focusVisible", Type::Boolean), Field::or("preventScroll", Type::Boolean, DefaultValue::Boolean(false))],
};

#[derive(Clone, Copy, Default)]
pub(crate) struct FocusOptions {
    /// Whether to show which element has the focus. Without a wish it stays as it is.
    pub(crate) visible: Option<bool>,
    pub(crate) prevent_scroll: bool,
}

impl ScriptedOperation {
    pub(crate) const FOCUS: Self = Self(|runtime, object, args, host| {
        let options = options(runtime, args.first().unwrap_or(&Value::Undefined), host)?;
        runtime.give_focus(object, options, host)?;
        Ok(Value::Undefined)
    });
    pub(crate) const BLUR: Self = Self(|runtime, object, _, host| {
        runtime.move_focus(object, false, host)?;
        Ok(Value::Undefined)
    });
}

fn options(runtime: &mut Runtime, source: &Value, host: &mut dyn Host) -> Result<FocusOptions, Fault> {
    let mut options = FocusOptions::default();
    if matches!(source, Value::Null | Value::Undefined) { return Ok(options); }
    if !matches!(source, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
        return Err(Fault::exception("TypeError", "FocusOptions requires an object dictionary."));
    }
    for field in FOCUS_OPTIONS.fields {
        let value = runtime.read_property(source, field.name, host)?;
        if matches!(value, Value::Undefined) { continue; }
        if field.name == "preventScroll" { options.prevent_scroll = value.truthy(); } else { options.visible = Some(value.truthy()); }
    }
    Ok(options)
}

impl Runtime {
    /// Focus an element and show it to the user.
    pub(in super::super) fn give_focus(&mut self, object: u32, options: FocusOptions, host: &mut dyn Host) -> Result<(), Fault> {
        self.move_focus(object, true, host)?;
        host.show_focus(object, options).map_err(Fault::new)
    }

    pub(super) fn move_focus(&mut self, object: u32, gain: bool, host: &mut dyn Host) -> Result<(), Fault> {
        let caller = self.native_access_caller.unwrap_or_else(|| self.browser_global.map(|(window, _)| window));
        host.native_operation_caller(caller);
        let Some(token) = host.begin_focus_change(object, gain).map_err(Fault::new)? else { return Ok(()) };
        let result = (|| {
            loop {
                self.step()?;
                host.native_operation_caller(caller);
                let Some(event) = host.next_focus_event(token).map_err(Fault::new)? else { return Ok(()) };
                self.dispatch_native_event(event, host)?;
            }
        })();
        host.finish_focus_change(token);
        host.native_operation_caller(caller);
        result
    }
}
