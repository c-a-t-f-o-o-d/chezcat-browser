//! A saved password crosses to the document owner only after its one-shot OS grant.
use super::{App, SecretText};
use crate::app::page_document::PageDocument;
use crate::app::page_presentation::ViewportRequest;
use crate::app::page_worker::{Command, PageKey, Ticket};
use crate::javascript::ExecutionInterrupt;
use crate::navigation::Location;
use crate::password_forms::{fits, FillTarget, NO_EXACT_VALUE};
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

/// What the user has chosen, until the prompt is answered. It stays with the
/// window.
pub(super) struct Prepared {
    form: ShownForm,
    saved_username: String,
}

/// The form of the frame that the user saw.
struct ShownForm {
    basis: Ticket,
    revision: u64,
    scroll: i32,
    current: Location,
    base: Location,
    target: Arc<FillTarget>,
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

/// The one password that the user has allowed crosses once, for one field.
/// Nothing else of the vault crosses but a user name that its field needs.
pub(in crate::app) struct AuthorizedFill {
    form: ShownForm,
    username: Option<String>,
    secret: SecretText,
    guard: Number<Grant>,
}

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct AuthorizedFill { form, username, secret, guard });
    wire!(struct ShownForm { basis, revision, scroll, current, base, target });
}

impl App {
    /// The page says which form it shows, and the window decides whether the
    /// site of a record is the one that it shows.
    fn password_form_matches(&self, target: &FillTarget, site: &str, username: &str) -> Result<(), String> {
        if crate::password_forms::saved_origin(&self.document_policy, &self.location)? != target.form.origin {
            return Err("This saved password belongs to a different origin.".into());
        }
        target.matches_record(site, username)
    }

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
        self.password_form_matches(&target, site, username)?;
        Ok(Prepared {
            form: ShownForm {
                basis,
                revision: frame.revision,
                scroll: frame.scroll,
                current: self.location.clone(),
                base: self.base_location.clone(),
                target,
            },
            saved_username: username.to_owned(),
        })
    }

    /// What crosses to the page after the prompt of Windows.
    pub(super) fn authorize_password_fill(&mut self, id: u64) -> Result<AuthorizedFill, String> {
        let Prepared { form, saved_username } = self
            .passwords_mut()
            .and_then(|p| p.native_target.take())
            .ok_or("Choose the saved password again.")?;
        let (basis, frame) = self
            .password_input_frame()
            .ok_or("Wait for the sign-in page to finish updating.")?;
        if basis != form.basis
            || frame.revision != form.revision
            || frame.scroll != form.scroll
            || form.current != self.location
            || form.base != self.base_location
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
        if row.username != saved_username {
            return Err("The selected saved password changed.".into());
        }
        self.password_form_matches(&form.target, &row.origin, &row.username)?;
        let secret = site.password(id)?;
        let username = form.target.username_to_write(&row.username, secret)?;
        let secret = SecretText::new(secret.to_owned());
        Ok(AuthorizedFill { form, username, secret, guard: Number::keep(Grant::Armed) })
    }

    pub(super) fn submit_saved_native_password(&mut self, id: u64) -> Result<(), String> {
        let fill = self.authorize_password_fill(id)?;
        let view = self
            .capture_viewport_request(fill.form.revision, None)
            .ok_or("The page viewport is unavailable.")?;
        let guard = fill.guard.clone();
        let command = Command::PasswordFill(fill.basis().page_key, Box::new(fill), Box::new(view));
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

fn event(doc: &mut PageDocument, node: usize, name: &str) {
    if let Some(vm) = &mut doc.scripting {
        vm.begin_job();
        vm.invalidate_geometry();
        vm.dispatch(&mut doc.document, &mut doc.forms, node, name, false);
    }
}

impl AuthorizedFill {
    pub(in crate::app) fn basis(&self) -> Ticket {
        self.form.basis
    }
    pub(in crate::app) fn current(&self) -> &Location {
        &self.form.current
    }

    fn valid(&self, doc: &PageDocument, signal: &ExecutionInterrupt) -> bool {
        !signal.is_cancelled()
            && self.guard.is_armed()
            && doc.scripting.as_ref().is_none_or(|vm| {
                vm.password_fill_context_matches(
                    &self.form.current,
                    &self.form.base,
                    self.form.scroll,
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
            || painted.scroll != self.form.scroll
            || painted.revision != self.form.revision
            || painted.document_epoch != self.form.basis.page_key.document
        {
            return Err("The form moved or changed. Choose the saved password again.".into());
        }
        self.form.target.validate(
            &doc.document,
            &doc.forms,
            &painted.visible_password_controls,
            &self.form.current,
            &self.form.base,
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
        if page_key != self.form.basis.page_key {
            return Err("The password belongs to another document.".into());
        }
        self.verify(doc, &mut view, signal, None)?;
        let target = &self.form.target;
        let password = target.form.password_node;
        // Without a value the field already has the name of the record.
        let username = self.username.as_deref();
        if let Some(value) = username {
            let node = target.form.username_node.filter(|node| fits(doc.forms.controls[node].max_length, value))
                .ok_or(NO_EXACT_VALUE)?;
            doc.forms.script_set_value(node, value)?;
            event(doc, node, "input");
            self.verify(doc, &mut view, signal, username)?;
            event(doc, node, "change");
        }
        self.verify(doc, &mut view, signal, username)?;
        if !fits(doc.forms.controls[&password].max_length, self.secret.as_str()) {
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
