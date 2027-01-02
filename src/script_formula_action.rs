//! The `selection` attribute of `maction` after a click or a key of the user.
use super::*;

impl Page {
    /// Show the next child. The page hears of it through its observers.
    pub(crate) fn step_formula(&mut self, doc: &mut Document, forms: &mut Forms, node: usize) -> Outcome {
        let before = self.state.errors;
        let observed = self.state.enabled && doc.scripting_enabled;
        let result = (|| -> Result<(), String> {
            let value = crate::mathml::action::following(doc, node);
            let mut bridge = Bridge { doc, forms, state: &mut self.state };
            let record = if observed {
                self.runtime.prepare_native_attribute_observation(node_handle(node), "selection", &mut bridge)?
            } else { None };
            let result = bridge.attribute(node, "selection", Some(value));
            self.runtime.finish_details_activation_observation(record, &bridge)?;
            result
        })();
        match result {
            Ok(()) if observed => { self.microtask_checkpoint(doc, forms); }
            Ok(()) => {}
            Err(error) => self.state.error("Formula action", &error),
        }
        Outcome {
            prevented: false,
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
        }
    }
}
