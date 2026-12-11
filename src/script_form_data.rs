//! Original native form entry collection and trusted formdata dispatch.
//! https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#constructing-the-entry-list
use super::*;

impl Bridge<'_> {
    pub(super) fn form_entry_list_active(&mut self, form: u32) -> Result<bool, String> {
        self.state.work(self.state.synthetic_dispatches.len())?;
        // Collection cannot call script. During listener execution the
        // tracked event represents the per-form construction guard.
        Ok(self.state.synthetic_dispatches.iter().any(|dispatch| {
            dispatch.is_trusted_form_data_for(form, &self.state.created_events)
        }))
    }

    pub(super) fn collect_native_form_data(
        &mut self,
        form: u32,
        submitter: Option<&Value>,
        entry: &mut crate::forms::FormEntryVisitor<'_>,
    ) -> Result<(), (&'static str, String)> {
        fn native_error(message: String) -> (&'static str, String) { ("Error", message) }
        self.state.rebuild(self.doc).map_err(native_error)?;
        let submitter = self.validate_form_request(form, submitter.map(std::slice::from_ref).unwrap_or(&[]))?;
        let node = self.node(form).map_err(native_error)?;
        if self.form_entry_list_active(form).map_err(native_error)? {
            return Err(("InvalidStateError", "The form is already constructing its entry list.".into()));
        }
        let mut root = node;
        while let Some(parent) = self.state.tree.parents[root] {
            poll_form_data(self.state).map_err(native_error)?;
            self.state.work(1).map_err(native_error)?;
            root = parent;
        }
        let count = self.doc.nodes.len();
        let bound = count.checked_mul(2 * size_of::<usize>())
            .and_then(|bytes| bytes.checked_add(count))
            .ok_or_else(|| native_error("Form entry order storage overflow.".into()))?;
        if bound > self.state.retained_limit.saturating_sub(self.state.retained) {
            return Err(native_error("Form entry order exceeds the native storage allowance.".into()));
        }
        self.state.work(count).map_err(native_error)?;
        self.state.copies(bound).map_err(native_error)?;
        poll_form_data(self.state).map_err(native_error)?;
        let mut order = self.forms.control_tree_order_with_poll(self.doc, &[root], || {
            poll_form_data(self.state)
        }).map_err(native_error)?;
        let mut kept = 0;
        for i in 0..order.len() {
            let control = order[i];
            if self.forms.controls[&control].owner != Some(node) {
                continue;
            }
            let mut excluded = false;
            let mut parent = self.state.tree.parents[control];
            while let Some(ancestor) = parent {
                poll_form_data(self.state).map_err(native_error)?;
                self.state.work(1).map_err(native_error)?;
                if self.doc.nodes[ancestor].namespace == crate::html::Namespace::Html && tag(self.doc, ancestor) == "datalist" {
                    excluded = true;
                    break;
                }
                parent = self.state.tree.parents[ancestor];
            }
            if !excluded {
                order[kept] = control;
                kept += 1;
            }
        }
        order.truncate(kept);
        poll_form_data(self.state).map_err(native_error)?;
        self.forms.visit_successful_controls(self.doc, node, submitter, order, entry).map_err(native_error)
    }

    pub(super) fn begin_native_form_data_event(&mut self, form: u32, data: usize) -> Result<usize, String> {
        self.native_node_access(form).map_err(|(_, error)| error)?;
        poll_form_data(self.state)?;
        let fields = [("bubbles", Value::Bool(true)), ("formData", Value::Object(data))];
        let Value::Host(event) = self.construct_form_data_event(WINDOW, &[Value::String("formdata".into())], Some(&fields))?
        else { unreachable!() };
        self.begin_trusted_event(form, event)
    }
}

fn poll_form_data(state: &State) -> Result<(), String> {
    if state.execution_interrupt.as_ref().is_some_and(|signal| signal.is_cancelled()) {
        return Err("Script execution cancelled.".into());
    }
    script_text_content::deadline(state)
}
