//! Original Window FormDataEvent constructor and readonly formData attribute.
//! https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#the-formdataevent-interface
use super::{Fault, Ordinary, Runtime, Value};

pub(crate) const NAME: &str = "FormDataEvent";
pub(crate) const GET_FORM_DATA: &str = "\0FormDataEvent.get.formData";

impl Runtime {
    pub(crate) fn define_form_data_event_interface(&mut self, window: u32) -> Result<(), String> {
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            let parent = *self.native_constructor_prototypes.get(&(window, "Event"))
                .ok_or_else(|| Fault::new("FormDataEvent requires the canonical Event interface."))?;
            let constructor = self.objects[parent].properties.get("constructor")
                .ok_or_else(|| Fault::new("Canonical Event constructor is unavailable."))?;
            let Value::Function(base) = *constructor.value.as_value()? else {
                return Err(Fault::new("Canonical Event constructor is invalid."));
            };
            let prototype = self.new_object(None)?;
            self.objects[prototype].prototype = Some(Ordinary::Object(parent));
            self.defer_event_constructor(window, prototype, base, NAME)?;
            self.define_host_attribute(prototype, window, "formData", GET_FORM_DATA, None)?;
            self.store_symbol_property(
                prototype, self.symbol_to_string_tag.unwrap(), Value::String(NAME.into()),
                Some((false, false, true)),
            )?;
            self.native_constructor_prototypes.insert((window, NAME), prototype);
            self.global_attributes.insert(NAME.into(), (false, true, true));
            Ok(())
        })();
        self.restore_transient_marker(marker);
        result.map_err(Fault::display)
    }
}
