//! A saved password crosses to the document owner only after its one-shot OS grant.
use super::{App, SecretText};
use crate::app::page_document::PageDocument;
use crate::app::page_presentation::ViewportRequest;
use crate::app::page_worker::{Command, PageKey, Ticket};
use crate::javascript::ExecutionInterrupt;
use crate::navigation::Location;
use crate::password_forms::FillTarget;
use crate::loader::numbered::{Number, Numbered, Records};
use std::sync::{Arc, Mutex};

/// What has become of one grant. Only an armed one can change.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Grant { Armed, Revoked, Committed }

impl Numbered for Grant {
    fn records() -> &'static Mutex<Records<Self>> {
        static GRANTS: Mutex<Records<Grant>> = Mutex::new(Records::new());
        &GRANTS
    }
    #[cfg(test)]
    fn sample() -> Self { Self::Armed }
}

impl Number<Grant> {
    fn is_armed(&self) -> bool { self.with(|grant| *grant == Grant::Armed) }

    /// Whether the grant was still armed.
    fn settle(&self, outcome: Grant) -> bool {
        self.with(|grant| {
            let armed = *grant == Grant::Armed;
            if armed { *grant = outcome; }
            armed
        })
    }
}

pub(super) struct Prepared {
    basis: Ticket,
    revision: u64,
    scroll: i32,
    current: Location,
    base: Location,
    target: Arc<FillTarget>,
    saved_username: String,
}

pub(super) struct Pending {
    ticket: Ticket,
    guard: Number<Grant>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.guard.settle(Grant::Revoked);
    }
}

pub(in crate::app) struct AuthorizedFill {
    prepared: Prepared,
    username: String,
    secret: SecretText,
    guard: Number<Grant>,
}

/// The one password that the user has allowed crosses once, for this form.
#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct AuthorizedFill { prepared, username, secret, guard });
    wire!(struct Prepared { basis, revision, scroll, current, base, target, saved_username });
}

impl App {
    pub(super) fn prepare_native_password(
        &self,
        site: &str,
        username: &str,
    ) -> Result<Prepared, String> {
        let (basis, frame) = self
            .password_input_frame()
            .ok_or("Wait for the sign-in page to finish updating.")?;
        let target = frame
            .password_fill_target
            .clone()
            .ok_or("Choose a page with one unambiguous visible sign-in form.")?;
        target.matches_record(site, username)?;
        Ok(Prepared {
            basis,
            revision: frame.revision,
            scroll: frame.scroll,
            current: self.location.clone(),
            base: self.base_location.clone(),
            target,
            saved_username: username.to_owned(),
        })
    }

    pub(super) fn submit_saved_native_password(&mut self, id: u64) -> Result<(), String> {
        let prepared = self
            .passwords_mut()
            .and_then(|p| p.native_target.take())
            .ok_or("Choose the saved password again.")?;
        let (basis, frame) = self
            .password_input_frame()
            .ok_or("Wait for the sign-in page to finish updating.")?;
        if basis != prepared.basis
            || frame.revision != prepared.revision
            || frame.scroll != prepared.scroll
            || prepared.current != self.location
            || prepared.base != self.base_location
        {
            return Err("The sign-in page changed. Choose the saved password again.".into());
        }
        let site = self
            .password_store
            .as_ref()
            .ok_or("Password storage is unavailable.")?;
        site.ensure_current()?;
        let row = site
            .record(id)
            .ok_or("The saved password no longer exists.")?;
        if row.username != prepared.saved_username {
            return Err("The selected saved password changed.".into());
        }
        prepared.target.matches_record(&row.origin, &row.username)?;
        let username = row.username.clone();
        let secret = SecretText::new(site.password(id)?.to_owned());
        let view = self
            .capture_viewport_request(prepared.revision, None)
            .ok_or("The page viewport is unavailable.")?;
        let guard = Number::keep(Grant::Armed);
        let fill = AuthorizedFill {
            prepared,
            username,
            secret,
            guard: guard.clone(),
        };
        let command = Command::PasswordFill(basis.page_key, Box::new(fill), Box::new(view));
        let ticket = self
            .try_native_page_command(command)
            .map_err(|_| "The document is busy. Choose the saved password again.")?;
        self.passwords_mut()
            .expect("captured password panel")
            .active_fill = Some(Pending { ticket, guard });
        Ok(())
    }

    pub(in crate::app) fn revoke_native_password_fill(&mut self) {
        if let Some(panel) = self.passwords_mut() {
            panel.active_fill = None;
        }
    }

    pub(in crate::app) fn accept_native_password_fill(
        &mut self,
        ticket: Ticket,
        result: Result<(), String>,
    ) {
        if !self
            .passwords()
            .and_then(|panel| panel.active_fill.as_ref())
            .is_some_and(|op| op.ticket == ticket)
        {
            return;
        }
        self.revoke_native_password_fill();
        match result {
            Ok(()) => {
                self.close_browser_panel();
                self.status = "Saved sign-in filled. Review the form, then sign in.".into();
            }
            Err(error) => self.password_error(error),
        }
    }
}

fn fits(control: &crate::forms::Control, value: &str) -> bool {
    let length = value.encode_utf16().count();
    length <= control.max_length
        && length <= crate::forms::MAX_VALUE_UNITS
        && !value.chars().any(|ch| matches!(ch, '\r' | '\n' | '\0'))
}

fn event(doc: &mut PageDocument, node: usize, name: &str) {
    if let Some(vm) = &mut doc.scripting {
        vm.begin_job();
        vm.invalidate_geometry();
        vm.dispatch(&mut doc.document, &mut doc.forms, node, name, false);
    }
}

impl AuthorizedFill {
    pub(in crate::app) fn basis(&self) -> Ticket {
        self.prepared.basis
    }
    pub(in crate::app) fn current(&self) -> &Location {
        &self.prepared.current
    }

    fn valid(&self, doc: &PageDocument, signal: &ExecutionInterrupt) -> bool {
        !signal.is_cancelled()
            && self.guard.is_armed()
            && doc.scripting.as_ref().is_none_or(|vm| {
                vm.password_fill_context_matches(
                    &self.prepared.current,
                    &self.prepared.base,
                    self.prepared.scroll,
                )
            })
    }

    fn verify(
        &self,
        doc: &mut PageDocument,
        view: &mut ViewportRequest,
        signal: &ExecutionInterrupt,
        username: Option<&str>,
    ) -> Result<(), String> {
        if !self.valid(doc, signal) {
            return Err("The saved password authorization is no longer current.".into());
        }
        let painted = view.verify_password_paint(doc, signal)?;
        if !self.valid(doc, signal)
            || painted.paint_refused
            || painted.scroll != self.prepared.scroll
            || painted.revision != self.prepared.revision
            || painted.document_epoch != self.prepared.basis.page_key.document
        {
            return Err("The form moved or changed. Choose the saved password again.".into());
        }
        self.prepared.target.validate(
            &doc.document,
            &doc.forms,
            &painted.visible_password_controls,
            &self.prepared.current,
            &self.prepared.base,
            username,
        )
    }

    pub(in crate::app) fn apply(
        self,
        page_key: PageKey,
        doc: &mut PageDocument,
        mut view: Box<ViewportRequest>,
        signal: &ExecutionInterrupt,
    ) -> Result<(), String> {
        if page_key != self.prepared.basis.page_key {
            return Err("The password belongs to another document.".into());
        }
        self.verify(doc, &mut view, signal, None)?;
        let target = &self.prepared.target;
        let username = target.form.username_node;
        let password = target.form.password_node;
        if !fits(&doc.forms.controls[&password], self.secret.as_str())
            || username.is_some_and(|n| !fits(&doc.forms.controls[&n], &self.username))
        {
            return Err(
                "This form cannot accept a saved value exactly; nothing was filled.".into(),
            );
        }
        if let Some(node) = username {
            if target.username_before != self.username {
                doc.forms.script_set_value(node, &self.username)?;
                event(doc, node, "input");
                self.verify(doc, &mut view, signal, Some(&self.username))?;
                event(doc, node, "change");
            }
        }
        self.verify(doc, &mut view, signal, Some(&self.username))?;
        if !fits(&doc.forms.controls[&password], self.secret.as_str()) {
            return Err("The password field changed. The password was not filled.".into());
        }
        if !self.guard.settle(Grant::Committed) { return Err("The saved password authorization expired.".into()); }
        doc.forms.script_set_value(password, self.secret.as_str())?;
        let previous = doc.document.native_focus.get();
        if let Some(vm) = &mut doc.scripting {
            vm.begin_job();
            vm.focus_transition(&mut doc.document, &mut doc.forms, previous, Some(password));
        } else {
            doc.document.native_focus.set(Some(password));
        }
        let current = |doc: &PageDocument| {
            !signal.is_cancelled()
                && doc
                    .scripting
                    .as_ref()
                    .is_none_or(|vm| !vm.has_navigation_request())
        };
        if current(doc) {
            event(doc, password, "input");
            if current(doc) {
                event(doc, password, "change");
            }
        }
        Ok(())
    }
}
