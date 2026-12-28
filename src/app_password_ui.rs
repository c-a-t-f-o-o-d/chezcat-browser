//! Browser-owned password controls. The page cannot open this panel, inspect
//! its editors, or authorize a saved-secret operation. Authentication is bound
//! to one native continuation and is never cached as an unlocked session.
use super::*;
use std::time::{Duration, Instant};

#[path = "app_password_paint.rs"]
mod password_paint;
#[path = "app_password_visibility.rs"]
mod password_visibility;
#[path = "app_page_password_fill.rs"]
pub(in crate::app) mod native_fill;

const REVEAL_TIME: Duration = Duration::from_secs(30);
const OFFER_TIME: Duration = Duration::from_secs(120);
const CREDENTIAL_CHARACTERS: usize = crate::forms::MAX_VALUE_UNITS;

// Generic single-line Editor deliberately filters control characters. Saved
// credentials must instead preserve their exact value or visibly refuse it.
fn set_credential(editor: &mut Editor, value: &str) -> Result<(), String> {
    if value.contains('\0') || value.chars().count() > CREDENTIAL_CHARACTERS {
        return Err("This credential cannot be represented in the password editor; nothing was saved.".into());
    }
    for ch in &mut editor.chars { unsafe { std::ptr::write_volatile(ch, '\0') }; }
    editor.chars.clear();
    editor.chars.extend(value.chars());
    editor.cursor = editor.chars.len(); editor.anchor = editor.cursor; editor.offset = 0;
    Ok(())
}
fn insert_credential(editor: &mut Editor, value: &str) -> Result<(), String> {
    let range = editor.range();
    let count = value.chars().count();
    if value.contains('\0') || editor.chars.len() - range.len() + count > CREDENTIAL_CHARACTERS {
        return Err("The pasted credential is unsupported or too long; the field was not changed.".into());
    }
    let start = range.start;
    editor.chars.splice(range, value.chars());
    editor.cursor = start + count; editor.anchor = editor.cursor;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Search, Row(u64), Add, Site, Username, Secret, Save, Back, Reveal, Copy,
    Fill, Edit, Delete, ConfirmDelete, Reload,
}
impl Command {
    pub(super) fn is_field(self) -> bool {
        matches!(self, Self::Search | Self::Site | Self::Username | Self::Secret)
    }
}
#[derive(Clone, Copy)]
pub(super) enum Mode {
    List,
    Edit { id: Option<u64>, offered: bool },
    ConfirmDelete { id: u64 },
}

/// An owned short-lived secret, deliberately without Debug or Clone.
/// Wiping is best effort; it cannot erase OS clipboard history or other copies.
pub(crate) struct SecretText(String);
#[cfg(test)]
crate::wire::wire!(struct SecretText(text));
impl SecretText {
    fn new(value: String) -> Self { Self(value) }
    pub(crate) fn as_str(&self) -> &str { &self.0 }
}
impl Drop for SecretText {
    fn drop(&mut self) {
        // Also cover spare capacity, which may retain earlier editor contents.
        // No reference to this owned allocation escapes this destructor.
        let pointer = self.0.as_mut_ptr();
        for index in 0..self.0.capacity() {
            unsafe { std::ptr::write_volatile(pointer.add(index), 0) };
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

pub(super) struct PasswordPanel {
    mode: Mode,
    query: Editor,
    site: Editor,
    username: Editor,
    secret: Editor,
    selected: Option<u64>,
    revealed: Option<(u64, Instant)>,
    fill_target: Option<crate::password_forms::FillTarget>,
    native_target: Option<native_fill::Prepared>,
    active_fill: Option<native_fill::Pending>,
}
impl PasswordPanel {
    fn new() -> Self {
        Self { mode: Mode::List, query: Editor::default(), site: Editor::default(),
            username: Editor::default(), secret: Editor { chars: Vec::with_capacity(CREDENTIAL_CHARACTERS), ..Editor::default() }, selected: None,
            revealed: None, fill_target: None, native_target: None, active_fill: None }
    }
    pub(super) fn editor_ref(&self, command: Command) -> Option<&Editor> {
        match (self.mode, command) {
            (Mode::List, Command::Search) => Some(&self.query),
            (Mode::Edit { offered: false, .. }, Command::Site) => Some(&self.site),
            (Mode::Edit { .. }, Command::Username) => Some(&self.username),
            (Mode::Edit { .. }, Command::Secret) => Some(&self.secret),
            _ => None,
        }
    }
    pub(super) fn editor(&mut self, command: Command) -> Option<&mut Editor> {
        match (self.mode, command) {
            (Mode::List, Command::Search) => Some(&mut self.query),
            (Mode::Edit { offered: false, .. }, Command::Site) => Some(&mut self.site),
            (Mode::Edit { .. }, Command::Username) => Some(&mut self.username),
            (Mode::Edit { .. }, Command::Secret) => Some(&mut self.secret),
            _ => None,
        }
    }
}
impl Drop for PasswordPanel {
    fn drop(&mut self) {
        // Backspace/drain can leave removed characters in the allocation's
        // spare capacity. Write bytes without reading uninitialized elements.
        let pointer = self.secret.chars.as_mut_ptr().cast::<u8>();
        for index in 0..self.secret.chars.capacity() * std::mem::size_of::<char>() {
            unsafe { std::ptr::write_volatile(pointer.add(index), 0) };
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

impl App {
    pub fn show_passwords(&mut self) {
        self.password_offer = None;
        let error = self.load_password_store().err();
        let mut panel = BrowserPanel::new(PanelKind::Passwords, Action::Password(Command::Search));
        let mut passwords = PasswordPanel::new();
        passwords.selected = self.password_store.as_ref().and_then(|s| s.records().first()).map(|e| e.id);
        panel.passwords = Some(passwords);
        if let Some(error) = error { panel.error = error; }
        self.begin_browser_panel(panel);
    }

    fn load_password_store(&mut self) -> Result<(), String> {
        #[cfg(test)]
        if self.password_store.as_ref().is_some_and(|store| store.path().is_none()) { return Ok(()); }
        self.password_store = None;
        if !crate::password_security::available() {
            return Err("Password storage requires Windows account protection.".into());
        }
        let path = self.profile.path().ok_or("Open a persistent browser profile to save passwords.")?;
        self.password_store = Some(crate::password_store::Store::open(path)?);
        Ok(())
    }

    pub(in crate::app::browser_ui) fn release_password_store(&mut self) {
        // Production stores always have a path. Test-only memory stores model
        // persistent state without touching a real user profile.
        if self.password_store.as_ref().is_some_and(|store| store.path().is_some()) {
            self.password_store = None;
        }
    }

    pub(in crate::app::browser_ui) fn password_panel_open(&self) -> bool {
        self.browser_panel.as_ref().is_some_and(|p| matches!(p.kind, PanelKind::Passwords))
    }
    fn passwords(&self) -> Option<&PasswordPanel> {
        self.browser_panel.as_ref()?.passwords.as_ref()
    }
    fn passwords_mut(&mut self) -> Option<&mut PasswordPanel> {
        self.browser_panel.as_mut()?.passwords.as_mut()
    }
    fn password_error(&mut self, error: String) {
        if let Some(panel) = &mut self.browser_panel { panel.error = error; }
        self.failed = false;
    }
    fn password_ids(&self) -> Vec<u64> {
        let Some(panel) = self.passwords() else { return Vec::new(); };
        let query = panel.query.text().to_lowercase();
        self.password_store.as_ref().map_or_else(Vec::new, |store| {
            store.records().iter().filter(|entry| query.is_empty()
                || entry.origin.to_lowercase().contains(&query)
                || entry.username.to_lowercase().contains(&query)).map(|e| e.id).collect()
        })
    }
    fn password_selected(&self) -> Option<&crate::password_store::Entry> {
        self.password_store.as_ref()?.record(self.passwords()?.selected?)
    }
    fn password_revealed_text(&self) -> Option<&str> {
        let panel = self.passwords()?;
        let (id, until) = panel.revealed?;
        if !matches!(panel.mode, Mode::List) || panel.selected != Some(id) || Instant::now() >= until { return None; }
        self.password_store.as_ref()?.password(id).ok()
    }
    /// OS focus loss hides an existing reveal without granting or invalidating
    /// a still-owned native dialog continuation. Logical activation has its own
    /// stricter continuation invalidation in the browser coordinator.
    pub fn hide_passwords(&mut self) {
        if let Some(panel) = self.passwords_mut() { panel.revealed = None; }
    }
    pub fn password_deadline(&self) -> Option<Instant> {
        self.passwords().and_then(|p| p.revealed.map(|(_, due)| due))
            .into_iter().chain(self.password_offer.as_ref().map(|offer| offer.expires)).min()
    }
    pub fn poll_passwords(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        if self.passwords().is_some_and(|p| p.revealed.is_some_and(|(_, until)| now >= until)) {
            self.hide_passwords(); changed = true;
        }
        if self.password_offer.as_ref().is_some_and(|offer| offer.request != self.next_request || now >= offer.expires)
            || self.failed && self.pending.is_none() {
            self.password_offer = None;
        }
        if self.password_offer.is_some() && self.pending.is_none() && self.browser_panel.is_none()
            && !self.menu && !self.downloads_open() && !self.bookmark_popup_open()
            && self.focus == Focus::Page && self.view == View::Page {
            if let Some(offer) = self.password_offer.take() { self.offer_password(offer.candidate); changed = true; }
        }
        changed
    }

    fn offer_password(&mut self, candidate: crate::password_forms::Candidate) {
        if let Err(error) = self.load_password_store() {
            self.status = format!("Password saving unavailable: {error}");
            return;
        }
        let existing = self.password_store.as_ref().and_then(|store| store.records().iter()
            .find(|entry| entry.origin == candidate.origin && entry.username == candidate.username)).map(|e| e.id);
        if existing.is_some_and(|id| self.password_store.as_ref().and_then(|s| s.password(id).ok()) == Some(candidate.password())) {
            self.release_password_store();
            return;
        }
        let mut panel = BrowserPanel::new(PanelKind::Passwords, Action::Password(Command::Save));
        let mut state = PasswordPanel::new();
        state.mode = Mode::Edit { id: existing, offered: true };
        state.site.set(&candidate.origin);
        if let Err(error) = set_credential(&mut state.username, &candidate.username)
            .and_then(|_| set_credential(&mut state.secret, candidate.password())) {
            self.release_password_store(); self.status = error; return;
        }
        state.selected = existing;
        panel.passwords = Some(state);
        self.begin_browser_panel(panel);
    }

    /// Only called after native user submission has survived validation,
    /// submit-event cancellation and CSP. Script-only requests never call here.
    pub(in crate::app) fn capture_password_submission(&self, owner: usize, submitter: Option<usize>, submission: &crate::forms::Submission) -> Option<crate::password_forms::Candidate> {
        if !crate::password_security::available() || self.profile.path().is_none() { return None; }
        crate::password_forms::capture(&self.document, &self.forms, &self.password_visible_nodes(),
            &self.location, &self.base_location, owner, submitter, submission, true)
    }
    /// What a page says that the user typed. The page cannot offer it for
    /// another site than the one that the window shows.
    pub(in crate::app) fn password_offer_of_page(&self, candidate: Option<crate::password_forms::Candidate>) -> Option<crate::password_forms::Candidate> {
        let shown = crate::password_forms::saved_origin(&self.document_policy, &self.location).ok()?;
        candidate.filter(|candidate| candidate.origin == shown)
    }
    pub(in crate::app) fn queue_password_offer(&mut self, candidate: Option<crate::password_forms::Candidate>) {
        if let Some(check) = &mut self.beforeunload {
            check.password_candidate = candidate;
            return;
        }
        self.password_offer = candidate.filter(|_| self.pending.is_some()).map(|candidate| PasswordOffer {
            candidate, request: self.next_request, expires: Instant::now() + OFFER_TIME,
        });
    }

    pub(in crate::app::browser_ui) fn sync_password_panel(&mut self) {
        if !self.password_panel_open() { return; }
        let ids = self.password_ids();
        let rows = self.password_visible_rows();
        let fields = self.browser_controls().into_iter().filter_map(|control| {
            if let Action::Password(command) = control.action { command.is_field().then_some((command, control.rect.w)) } else { None }
        }).collect::<Vec<_>>();
        let font = self.ui_font_spec(2);
        if let Some(panel) = &mut self.browser_panel {
            panel.first = panel.first.min(ids.len().saturating_sub(rows));
            if let Some(state) = &mut panel.passwords {
                if state.selected.is_some_and(|id| !ids.contains(&id)) && matches!(state.mode, Mode::List) {
                    state.selected = None; state.revealed = None; state.fill_target = None; state.native_target = None; state.active_fill = None;
                }
                for (command, width) in fields {
                    if let Some(editor) = state.editor(command) {
                        if command == Command::Secret {
                            // Scroll by the displayed mask, never by the width
                            // of secret characters hidden behind those marks.
                            let mut masked = Editor { chars: vec!['*'; editor.chars.len()],
                                cursor: editor.cursor, anchor: editor.anchor, offset: editor.offset, side: 0 };
                            crate::ui_text::ensure_visible(&mut masked, width - 16, font.as_ref());
                            editor.offset = masked.offset;
                        } else {
                            crate::ui_text::ensure_visible(editor, width - 16, font.as_ref());
                        }
                    }
                }
            }
        }
    }
    pub(in crate::app::browser_ui) fn password_secret_focused(&self) -> bool {
        self.browser_panel.as_ref().is_some_and(|panel| panel.focus == Action::Password(Command::Secret))
    }
    pub(in crate::app::browser_ui) fn password_paste(&mut self, text: &str) {
        let Some(panel) = &mut self.browser_panel else { return; };
        let Action::Password(command) = panel.focus else { return; };
        let limit = match command { Command::Search => 256, Command::Site => 2048, Command::Username | Command::Secret => CREDENTIAL_CHARACTERS, _ => return };
        if let Some(editor) = panel.passwords.as_mut().and_then(|p| p.editor(command)) {
            if matches!(command, Command::Username | Command::Secret) {
                if let Err(error) = insert_credential(editor, text) { panel.error = error; return; }
            } else { editor.insert(text, limit); }
        }
        if command == Command::Search { panel.first = 0; if let Some(state) = &mut panel.passwords { state.revealed = None; } }
        self.sync_browser_panel();
    }
    pub(in crate::app::browser_ui) fn password_wheel(&mut self, delta: i32) {
        let ids = self.password_ids();
        let rows = self.password_visible_rows();
        let max = (self.password_content_height() - self.browser_body().h).max(0);
        let Some(panel) = &mut self.browser_panel else { return; };
        panel.wheel_remainder = panel.wheel_remainder.saturating_add(delta);
        let steps = panel.wheel_remainder / 120;
        panel.wheel_remainder %= 120;
        let list = ids.len() > rows && matches!(panel.hover, Some(Action::Password(Command::Row(_) | Command::Search)));
        if list && panel.passwords.as_ref().is_some_and(|p| matches!(p.mode, Mode::List)) {
            panel.first = (panel.first as i32).saturating_sub(steps.saturating_mul(3)).clamp(0, ids.len().saturating_sub(rows) as i32) as usize;
        } else { panel.scroll = panel.scroll.saturating_sub(steps.saturating_mul(48)).clamp(0, max); }
        panel.hover = None;
    }
    fn select_password(&mut self, id: u64) {
        if self.password_store.as_ref().and_then(|s| s.record(id)).is_none() { return; }
        if let Some(panel) = &mut self.browser_panel {
            if let Some(state) = &mut panel.passwords {
                state.selected = Some(id); state.revealed = None; state.fill_target = None; state.native_target = None; state.active_fill = None;
                panel.focus = Action::Password(Command::Row(id)); panel.error.clear();
            }
        }
        let ids = self.password_ids();
        let rows = self.password_visible_rows();
        if let Some(index) = ids.iter().position(|candidate| *candidate == id) {
            if let Some(panel) = &mut self.browser_panel {
                if index < panel.first { panel.first = index; }
                if index >= panel.first + rows { panel.first = index + 1 - rows; }
            }
        }
        self.ensure_browser_focus_visible();
    }

    pub(in crate::app::browser_ui) fn password_key(&mut self, key: u32, ctrl: bool, shift: bool, alt: bool) -> PlatformAction {
        if ctrl && alt { return PlatformAction::None; }
        if ctrl && key == 0x4c || alt && key == 0x44 {
            self.close_browser_panel(); self.focus_address(); return PlatformAction::None;
        }
        if alt { return PlatformAction::None; }
        if key == 0x1b && !ctrl { return self.password_activate(Command::Back); }
        let Some(focus) = self.browser_panel.as_ref().map(|p| p.focus) else { return PlatformAction::None; };
        if ctrl && key == 0x46 && self.passwords().is_some_and(|p| matches!(p.mode, Mode::List)) {
            self.browser_panel.as_mut().unwrap().focus = Action::Password(Command::Search);
            self.ensure_browser_focus_visible(); return PlatformAction::None;
        }
        if ctrl {
            // A password editor always remains masked. Ctrl+C/X cannot bypass
            // the explicit Copy action's current-user authentication.
            if self.password_secret_focused() && matches!(key, 0x43 | 0x58) { return PlatformAction::None; }
            let hidden = self.password_secret_focused();
            if let Some(editor) = self.browser_panel.as_mut().and_then(BrowserPanel::editor) {
                match key {
                    0x41 => editor.select_all(),
                    0x56 => return PlatformAction::Paste,
                    0x43 | 0x58 => {
                        let text = editor.selected();
                        if text.is_empty() { return PlatformAction::None; }
                        return if key == 0x58 { PlatformAction::Cut(text) } else { PlatformAction::Copy(text) };
                    },
                    0x24 => editor.move_to(0, shift),
                    0x23 => editor.move_to(editor.chars.len(), shift),
                    _ => { editor.word_key(key, shift, hidden); },
                }
                self.sync_browser_panel();
            }
            return PlatformAction::None;
        }
        if key == 0x09 {
            let order = self.browser_focus_order();
            if !order.is_empty() {
                let current = order.iter().position(|action| *action == focus).unwrap_or(0);
                let next = if shift { (current + order.len() - 1) % order.len() } else { (current + 1) % order.len() };
                self.browser_panel.as_mut().unwrap().focus = order[next];
                self.pending_surrogate = None; self.ensure_browser_focus_visible();
            }
            return PlatformAction::None;
        }
        if matches!(focus, Action::Password(Command::Row(_) | Command::Search)) && matches!(key, 0x26 | 0x28 | 0x21 | 0x22) {
            let ids = self.password_ids();
            if !ids.is_empty() {
                let index = self.passwords().and_then(|p| p.selected).and_then(|id| ids.iter().position(|entry| *entry == id));
                let rows = self.password_visible_rows();
                let next = match key {
                    0x26 => index.map_or(ids.len() - 1, |i| i.saturating_sub(1)),
                    0x21 => index.map_or(0, |i| i.saturating_sub(rows)),
                    0x22 => index.map_or(0, |i| (i + rows).min(ids.len() - 1)),
                    _ => index.map_or(0, |i| (i + 1).min(ids.len() - 1)),
                };
                self.select_password(ids[next]);
            }
            return PlatformAction::None;
        }
        if let Some(editor) = self.browser_panel.as_mut().and_then(BrowserPanel::editor) {
            match key {
                0x08 => editor.backspace(), 0x2e => editor.delete(),
                0x25 => editor.left(shift), 0x27 => editor.right(shift),
                0x24 => editor.move_to(0, shift), 0x23 => editor.move_to(editor.chars.len(), shift),
                0x0d => {
                    if self.passwords().is_some_and(|p| matches!(p.mode, Mode::Edit { .. })) {
                        return self.password_activate(Command::Save);
                    }
                },
                _ => {},
            }
            if focus == Action::Password(Command::Search) { self.hide_passwords(); }
            self.sync_browser_panel();
        } else if matches!(key, 0x0d | 0x20) {
            match focus {
                Action::Password(command) => return self.password_activate(command),
                Action::Close => self.close_browser_panel(), _ => {},
            }
        }
        PlatformAction::None
    }

    pub(in crate::app::browser_ui) fn password_activate(&mut self, command: Command) -> PlatformAction {
        self.invalidate_platform_requests();
        match command {
            Command::Row(id) => self.select_password(id),
            Command::Reload => self.show_passwords(),
            Command::Back => {
                let offered = self.passwords().is_some_and(|p| matches!(p.mode, Mode::Edit { offered: true, .. }));
                if offered || self.passwords().is_some_and(|p| matches!(p.mode, Mode::List)) { self.close_browser_panel(); }
                else { self.show_passwords(); }
            },
            Command::Add => self.edit_password(None),
            Command::Save => self.save_password(),
            Command::Delete => {
                if let Some(id) = self.passwords().and_then(|p| p.selected) {
                    self.hide_passwords();
                    if let Some(panel) = &mut self.browser_panel {
                        if let Some(state) = &mut panel.passwords { state.mode = Mode::ConfirmDelete { id }; }
                        panel.platform_identity = std::rc::Rc::new(()); panel.focus = Action::Password(Command::Back); panel.scroll = 0;
                    }
                }
            },
            Command::ConfirmDelete => {
                let id = self.passwords().and_then(|p| if let Mode::ConfirmDelete { id } = p.mode { Some(id) } else { None });
                if let Some(id) = id {
                    self.hide_passwords();
                    let result = self.password_store.as_ref()
                        .ok_or_else(|| "Password storage is unavailable.".to_owned())
                        .and_then(|store| store.ensure_current());
                    if let Err(error) = result { self.password_error(error); return PlatformAction::None; }
                    return PlatformAction::AuthenticatePassword { id, operation: PasswordOperation::Delete };
                }
            },
            Command::Reveal | Command::Copy | Command::Edit | Command::Fill => {
                if command == Command::Reveal && self.password_revealed_text().is_some() { self.hide_passwords(); return PlatformAction::None; }
                let Some(id) = self.passwords().filter(|p| matches!(p.mode, Mode::List)).and_then(|p| p.selected) else { return PlatformAction::None; };
                self.hide_passwords();
                let result = self.password_store.as_ref().ok_or_else(|| "Password storage is unavailable.".to_owned()).and_then(|store| store.ensure_current());
                if let Err(error) = result { self.password_error(error); return PlatformAction::None; }
                if command == Command::Fill {
                    let Some(entry) = self.password_store.as_ref().and_then(|store| store.record(id)) else { return PlatformAction::None; };
                    if self.native_page_active() {
                        match self.prepare_native_password(&entry.origin, &entry.username) {
                            Ok(target) => { if let Some(state) = self.passwords_mut() { state.native_target = Some(target); } }
                            Err(error) => { self.password_error(error); return PlatformAction::None; }
                        }
                    } else {
                        match crate::password_forms::fill_target(&self.document, &self.forms, &self.password_visible_nodes(),
                            &self.location, &self.base_location, &entry.origin, &entry.username) {
                            Ok(target) => { if let Some(state) = self.passwords_mut() { state.fill_target = Some(target); } }
                            Err(error) => { self.password_error(error); return PlatformAction::None; }
                        }
                    }
                }
                let operation = match command { Command::Reveal => PasswordOperation::Reveal, Command::Copy => PasswordOperation::Copy,
                    Command::Edit => PasswordOperation::Edit, _ => PasswordOperation::Fill };
                return PlatformAction::AuthenticatePassword { id, operation };
            },
            _ => {},
        }
        self.sync_browser_panel();
        PlatformAction::None
    }

    fn edit_password(&mut self, id: Option<u64>) {
        let mut state = PasswordPanel::new();
        state.mode = Mode::Edit { id, offered: false }; state.selected = id;
        if let Some(id) = id {
            let Some(entry) = self.password_store.as_ref().and_then(|s| s.record(id)) else { return; };
            state.site.set(&entry.origin);
            if let Err(error) = set_credential(&mut state.username, &entry.username) { self.password_error(error); return; }
            // The old password stays in the vault; a blank editor preserves it.
        } else if let Ok(origin) = crate::password_store::canonical_origin(&self.location.display()) { state.site.set(&origin); }
        let mut panel = BrowserPanel::new(PanelKind::Passwords, Action::Password(Command::Site));
        panel.passwords = Some(state);
        self.begin_browser_panel(panel);
    }
    fn save_password(&mut self) {
        let Some(state) = self.passwords() else { return; };
        let Mode::Edit { id, offered } = state.mode else { return; };
        let site = state.site.text(); let username = state.username.text();
        // Add is available without system authentication. Do not let it reach
        // Store::upsert's deliberate existing-record update path.
        if id.is_none() && !offered {
            let duplicate = self.password_store.as_ref()
                .ok_or_else(|| "Password storage is unavailable.".to_owned())
                .and_then(|store| {
                    store.ensure_current()?;
                    Ok(store.matching_origin(&site)?.iter().any(|entry| entry.username == username))
                });
            match duplicate {
                Ok(true) => {
                    self.password_error("A password is already saved for this site and username. Use Edit after system verification.".into());
                    return;
                }
                Err(error) => { self.password_error(error); return; },
                Ok(false) => {},
            }
        }
        let mut secret = SecretText::new(state.secret.text());
        if secret.as_str().is_empty() {
            if let Some(id) = id {
                match self.password_store.as_ref().ok_or_else(|| "Password storage is unavailable.".to_owned()).and_then(|store| {
                    store.ensure_current()?; Ok(SecretText::new(store.password(id)?.to_owned()))
                }) {
                    Ok(value) => secret = value,
                    Err(error) => { self.password_error(error); return; },
                }
            }
        }
        let result = self.password_store.as_mut().ok_or_else(|| "Password storage is unavailable.".to_owned())
            .and_then(|store| store.upsert(id, &site, &username, secret.as_str()));
        match result {
            Ok(saved) => { self.show_passwords(); self.select_password(saved); self.status = "Password saved on this computer.".into(); },
            Err(error) => self.password_error(error),
        }
    }

    pub(in crate::app) fn password_authentication_current(&self, id: u64, operation: PasswordOperation) -> bool {
        self.passwords().is_some_and(|panel| {
            let current = if operation == PasswordOperation::Delete {
                matches!(panel.mode, Mode::ConfirmDelete { id: confirmed } if confirmed == id)
            } else {
                matches!(panel.mode, Mode::List)
            };
            current && panel.selected == Some(id)
                && (operation != PasswordOperation::Fill || if self.native_page_active() { panel.native_target.is_some() } else { panel.fill_target.is_some() })
        }) && self.password_store.as_ref().and_then(|store| store.record(id)).is_some()
    }
    /// Called only by a successful, identity-checked native continuation.
    pub(in crate::app) fn password_authenticated(&mut self, id: u64, operation: PasswordOperation) -> Option<PlatformAction> {
        if !self.password_authentication_current(id, operation) { return None; }
        if let Err(error) = self.password_store.as_ref()?.ensure_current() { self.password_error(error); return None; }
        match operation {
            PasswordOperation::Reveal => {
                self.passwords_mut()?.revealed = Some((id, Instant::now() + REVEAL_TIME));
            },
            PasswordOperation::Copy => {
                let text = SecretText::new(self.password_store.as_ref()?.password(id).ok()?.to_owned());
                self.status = "Password copy authorized.".into();
                return Some(PlatformAction::CopyPassword(text));
            },
            PasswordOperation::Edit => self.edit_password(Some(id)),
            PasswordOperation::Delete => {
                let result = self.password_store.as_mut()?.remove(id);
                match result {
                    Ok(()) => { self.show_passwords(); self.status = "Saved password deleted.".into(); },
                    Err(error) => { self.password_error(error); return None; },
                }
            },
            PasswordOperation::Fill => {
                let result = if self.native_page_active() { self.submit_saved_native_password(id) } else { self.fill_saved_password(id) };
                if let Err(error) = result { self.password_error(error); return None; }
            },
        }
        Some(PlatformAction::None)
    }

    fn fill_saved_password(&mut self, id: u64) -> Result<(), String> {
        let target = self.passwords_mut().and_then(|state| state.fill_target.take()).ok_or("Choose the saved password again.")?;
        target.validate(&self.document, &self.forms, &self.password_visible_nodes(), &self.location, &self.base_location, None)?;
        if self.pending.is_some() || self.resubmission.is_some()
            || self.scripting.as_ref().is_some_and(|page| page.has_navigation_request()) {
            return Err("Wait for navigation to finish before filling a password.".into());
        }
        let store = self.password_store.as_ref().ok_or("Password storage is unavailable.")?;
        store.ensure_current()?;
        let entry = store.record(id).ok_or("The saved password no longer exists.")?;
        if entry.origin != target.form.origin { return Err("The saved password belongs to a different site.".into()); }
        let username = entry.username.clone();
        let secret = SecretText::new(store.password(id)?.to_owned());
        use crate::password_forms::{fits, NO_EXACT_VALUE};
        if !fits(self.forms.controls[&target.form.password_node].max_length, secret.as_str())
            || target.form.username_node.is_some_and(|node| !fits(self.forms.controls[&node].max_length, &username)) {
            return Err(NO_EXACT_VALUE.into());
        }
        let epoch = self.script_epoch; let request = self.next_request;
        if let Some(node) = target.form.username_node {
            if target.username_before != username {
                self.forms.fill(node, &username)?;
                self.script_event(node, "input", false);
                if self.script_epoch != epoch || self.next_request != request || self.pending.is_some()
                    || self.scripting.as_ref().is_some_and(|page| page.has_navigation_request()) {
                    return Err("The page requested navigation. The password was not filled.".into());
                }
                target.validate(&self.document, &self.forms, &self.password_visible_nodes(),
                    &self.location, &self.base_location, Some(&username))?;
                self.forms.show_validity(node);
                self.script_event(node, "change", false);
            }
        }
        if self.script_epoch != epoch || self.next_request != request || self.pending.is_some()
            || self.scripting.as_ref().is_some_and(|page| page.has_navigation_request()) {
            return Err("The page navigated while filling the username. The password was not filled.".into());
        }
        target.validate(&self.document, &self.forms, &self.password_visible_nodes(), &self.location, &self.base_location, Some(&username))?;
        // Recheck the field after username handlers; never silently truncate.
        if !fits(self.forms.controls[&target.form.password_node].max_length, secret.as_str()) {
            return Err("The password field changed. The password was not filled.".into());
        }
        self.forms.fill(target.form.password_node, secret.as_str())?;
        self.close_browser_panel();
        self.focus_control(target.form.password_node);
        if self.script_epoch != epoch || self.next_request != request { return Ok(()); }
        self.script_event(target.form.password_node, "input", false);
        if self.script_epoch == epoch && self.next_request == request {
            self.forms.show_validity(target.form.password_node);
            self.script_event(target.form.password_node, "change", false);
        }
        self.sync_editors();
        self.status = "Saved sign-in filled. Review the form, then sign in.".into();
        Ok(())
    }
}

#[cfg(test)]
#[path = "app_password_ui_tests.rs"]
mod tests;
