//! Original native form entry collection and trusted formdata dispatch.
//! https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#constructing-the-entry-list
use super::*;

impl Page {
    pub(crate) fn prepare_user_form_submission(
        &mut self, doc: &mut Document, forms: &mut Forms, owner: usize, submitter: Option<usize>,
        current: &crate::navigation::Location, base: &crate::navigation::Location,
    ) -> (Outcome, Result<Option<crate::forms::Submission>, String>) {
        if !self.state.enabled || !doc.scripting_enabled {
            let submission = forms.validated_submit_request_with_policy(doc, owner, submitter, current, base,
                &self.state.dynamic.policy).map(Some);
            return (Outcome::default(), submission);
        }
        let before = self.state.errors;
        let previous_caller = self.state.navigation_incumbent.replace(WINDOW);
        let result = (|| {
            if self.has_navigation_request() || self.runtime.invocation_failed_fatally() {
                return Ok(None);
            }
            let submission = {
                let mut bridge = Bridge { doc, forms, state: &mut self.state };
                if !bridge.user_form_submission_live(owner)? {
                    return Ok(None);
                }
                self.runtime.invoke_user_form_submission(
                    node_handle(owner), submitter.map(node_handle), WINDOW, &mut bridge, current, base,
                )?
            };
            // A listener or its checkpoint can remove the form or replace the
            // native default action with its own queued navigation.
            if self.has_navigation_request() {
                return Ok(None);
            }
            if let Some(submission) = &submission {
                self.state.dynamic.policy.allows_form_action(&submission.location)?;
                poll_form_data(&self.state)?;
            }
            Ok(submission)
        })();
        self.state.navigation_incumbent = previous_caller;
        let outcome = Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        };
        (outcome, result)
    }
}

impl Bridge<'_> {
    pub(super) fn native_user_form_submission_target(
        &mut self, form: u32, submitter: Option<u32>,
        current: &crate::navigation::Location, base: &crate::navigation::Location,
    ) -> Result<Option<crate::forms::SubmissionTarget>, String> {
        if self.state.navigation.is_some() || self.state.history.has_traversals() {
            return Ok(None);
        }
        let owner = self.node(form)?;
        if !self.user_form_submission_live(owner)? {
            return Ok(None);
        }
        let submitter = submitter.map(|button| self.node(button)).transpose()?;
        self.state.copies(64 * 1024)?;
        let base = self.state.dynamic.base.as_ref().unwrap_or(base);
        self.forms.submission_target_with_policy(self.doc, owner, submitter, current, base,
            false, Some(&self.state.dynamic.policy)).map(Some)
    }

    fn user_form_submission_live(&mut self, owner: usize) -> Result<bool, String> {
        poll_form_data(self.state)?;
        if self.state.retiring || self.state.beforeunload_dispatching {
            return Ok(false);
        }
        self.state.rebuild(self.doc)?;
        if !self.state.dom.connected.get(owner).copied().unwrap_or(false) {
            return Ok(false);
        }
        self.native_node_access(node_handle(owner)).map_err(|(_, error)| error)?;
        Ok(!self.form_entry_list_active(node_handle(owner))?)
    }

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
