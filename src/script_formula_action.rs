//! What `maction` writes into the page after a click or a key of the user.
use super::*;

impl Page {
    /// Show the next child. The page hears of it through its observers.
    pub(crate) fn step_formula(&mut self, doc: &mut Document, forms: &mut Forms, node: usize) -> Outcome {
        let value = crate::mathml::action::following(doc, node);
        self.write_formula(doc, forms, |runtime, bridge, observed| {
            let record = if observed { runtime.prepare_native_attribute_observation(node_handle(node), "selection", bridge)? } else { None };
            let result = bridge.attribute(node, "selection", Some(value));
            runtime.finish_details_activation_observation(record, bridge)?;
            result
        })
    }

    /// Give an element another text.
    pub(crate) fn type_formula(&mut self, doc: &mut Document, forms: &mut Forms, place: usize, text: String) -> Outcome {
        self.write_formula(doc, forms, |runtime, bridge, observed| {
            let record = if observed { runtime.prepare_native_text_observation(node_handle(place), &text, bridge)? } else { None };
            let result = bridge.set_text_content(place, text.into());
            runtime.finish_details_activation_observation(record, bridge)?;
            result
        })
    }

    /// Tell the page that the person has changed the text of a part.
    pub(crate) fn formula_input(&mut self, doc: &mut Document, forms: &mut Forms, node: usize) -> Outcome {
        if !self.state.enabled || !doc.scripting_enabled { return Outcome::default(); }
        let before = self.state.errors;
        self.dispatch_composed_status(doc, forms, node_handle(node), "input", false, true, true, None, None, None);
        Outcome { prevented: false, layout_changed: std::mem::take(&mut self.state.changed), errors: self.state.errors.saturating_sub(before) }
    }

    fn write_formula(&mut self, doc: &mut Document, forms: &mut Forms,
        write: impl FnOnce(&mut crate::javascript::Runtime, &mut Bridge<'_>, bool) -> Result<(), String>) -> Outcome {
        let before = self.state.errors;
        let observed = self.state.enabled && doc.scripting_enabled;
        let result = write(&mut self.runtime, &mut Bridge { doc, forms, state: &mut self.state }, observed);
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
