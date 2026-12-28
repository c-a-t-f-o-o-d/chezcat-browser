//! What the user has done with a control, and what the browser filled in.
//! https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#user-validity
use super::*;

/// The marks of one control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct UserMarks {
    /// The user has completed a change or tried to send the form, so the page
    /// may show whether the value is right.
    pub(crate) validity: bool,
    /// The browser filled in the value, and nobody has changed it since.
    pub(crate) filled: bool,
}

impl Control {
    /// A copy of an `input` keeps the state of a checkbox, whatever its type is
    /// now. The marks of the user stay behind.
    /// https://html.spec.whatwg.org/multipage/input.html#the-input-element:concept-node-clone-ext
    pub(super) fn copy_checkedness(&mut self, original: &Control) {
        (self.checked, self.dirty_checked, self.indeterminate) = (original.checked, original.dirty_checked, original.indeterminate);
    }
}

impl Forms {
    /// The user edited a control. It had this text before, and a script or
    /// the user had written it.
    pub(crate) fn note_edit(&mut self, node: usize, before: String, by_user: bool) {
        if !by_user || self.edited.as_ref().is_none_or(|(edited, _)| *edited != node) { self.edited = Some((node, before)); }
    }

    /// The user leaves a control or presses Enter in it. Tells whether that
    /// completes a change of its text. A text that a script set does not count.
    pub(crate) fn complete_edit(&mut self, node: usize) -> bool {
        let Some((edited, before)) = self.edited.take() else { return false };
        let changed = edited == node && self.controls.get(&node).is_some_and(|control| control.last_value_change_user && control.value.text() != before);
        if changed { self.show_validity(node); }
        changed
    }

    /// The user has completed a change of a control.
    pub(crate) fn show_validity(&mut self, node: usize) {
        if let Some(control) = self.controls.get_mut(&node).filter(|control| !control.button_element) { control.user.validity = true; }
    }

    /// The user or a script sends a form. Tells whether a mark is new.
    pub(crate) fn show_validity_of_form(&mut self, owner: usize) -> bool {
        let mut new = false;
        for control in self.controls.values_mut().filter(|control| control.owner == Some(owner) && !control.button_element) {
            new |= !std::mem::replace(&mut control.user.validity, true);
        }
        new
    }

    /// The browser writes a value that the user has chosen into a field.
    pub(crate) fn fill(&mut self, node: usize, text: &str) -> Result<(), String> {
        self.script_set_value(node, text)?;
        if let Some(control) = self.controls.get_mut(&node) { control.user.filled = true; }
        Ok(())
    }
}
