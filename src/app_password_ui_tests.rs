//! Real App panel input and one-shot continuation checks, without an OS dialog
//! or clipboard. Stores are explicit memory fixtures, never real profiles.
//! Form fixtures load local markup and assign an HTTPS location in this test
//! only; these checks cover host matching/event behavior, not TLS transport.
use super::*;
use crate::app::{PlatformCompletion, PlatformRequest};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

const SITE: &str = "https://login.example.test";
const USER: &str = "alice@example.test";
const SECRET: &str = "Fixture-only-Secret-42";
const LOGIN: &str = "<!doctype html><title>Password fixture</title><style>input,button{display:block;margin:8px}</style><form id=f method=post action=/login><input id=u name=username autocomplete=username><input id=p name=password type=password autocomplete=current-password><button id=submit>Sign in</button></form>";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("chezcat-password-ui-{}-{}",
            std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, content: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn page(&self, content: &str) -> App {
        let mut app = App::new();
        app.resize(1100, 760);
        app.set_javascript_enabled(true);
        app.open(&self.file("page.html", content));
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        app.location = crate::navigation::address(&format!("{SITE}/start"), &Location::home()).unwrap();
        app.base_location = app.location.clone();
        if let Some(page) = &mut app.scripting {
            page.set_location(&app.location);
            page.set_resource_base(&app.base_location);
        }
        app.password_store = Some(crate::password_store::Store::memory());
        app
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn manager() -> App {
    let mut app = App::new();
    app.resize(1100, 760);
    app.password_store = Some(crate::password_store::Store::memory());
    app.show_passwords();
    assert!(app.browser_panel.as_ref().unwrap().error.is_empty());
    app
}

fn add_record(app: &mut App, origin: &str, username: &str, password: &str) -> u64 {
    app.password_store.as_mut().unwrap().upsert(None, origin, username, password).unwrap()
}

fn seeded() -> (App, u64, u64) {
    let mut app = manager();
    let first = add_record(&mut app, SITE, USER, SECRET);
    let second = add_record(&mut app, "https://notes.example.test", "bob@example.test", "Another-fixture-secret");
    app.show_passwords();
    (app, first, second)
}

fn click(app: &mut App, command: Command) -> PlatformAction {
    let action = Action::Password(command);
    // Scroll the real target into view, then exercise normal hit/press/release.
    app.browser_panel.as_mut().unwrap().focus = action;
    app.ensure_browser_focus_visible();
    let control = app.browser_controls().into_iter()
        .find(|control| control.action == action && control.enabled)
        .expect("enabled password panel control");
    let (x, y) = (control.rect.x + control.rect.w / 2, control.rect.y + control.rect.h / 2);
    assert!(x >= 0 && x < app.width && y >= app.chrome_bottom() && y < app.content_bottom());
    assert!(app.browser_action_at(x, y) == Some(action), "password action must be a visible native hit");
    assert!(matches!(app.pointer_down(x, y, false), PlatformAction::None));
    app.pointer_up(x, y)
}

fn replace_field(app: &mut App, field: Command, text: &str) {
    assert!(matches!(click(app, field), PlatformAction::None));
    assert!(matches!(app.key(0x41, true, false, false), PlatformAction::None));
    let action = app.key(0x56, true, false, false);
    assert!(matches!(action, PlatformAction::Paste));
    let request = app.platform_request(action);
    assert!(app.complete_platform_request(request, PlatformCompletion::Paste(text.into())));
}

fn authentication(app: &mut App, command: Command, operation: PasswordOperation) -> PlatformRequest {
    let action = click(app, command);
    assert!(matches!(&action, PlatformAction::AuthenticatePassword { operation: actual, .. } if *actual == operation));
    assert!(app.password_revealed_text().is_none());
    app.platform_request(action)
}

fn approve(app: &mut App, request: PlatformRequest) -> Option<PlatformAction> {
    app.complete_platform_request_with_action(request, PlatformCompletion::PasswordAuthenticated)
}

fn node(app: &App, id: &str) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(id)).unwrap()
}

fn value(app: &App, id: &str) -> String {
    app.forms.controls[&node(app, id)].value.text()
}

fn evaluate(app: &mut App, script: &str) {
    let page = app.scripting.as_mut().unwrap();
    let outcome = page.console_eval(&mut app.document, &mut app.forms, script);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    if outcome.layout_changed { app.reflow(); }
}

fn candidate(app: &App) -> crate::password_forms::Candidate {
    let owner = node(app, "f");
    let submission = app.forms.submit_request(&app.document, owner, None, &app.location, &app.base_location).unwrap();
    crate::password_forms::capture(&app.document, &app.forms, &app.password_visible_nodes(),
        &app.location, &app.base_location, owner, None, &submission, true).unwrap()
}

fn shot(app: &App, name: &str) {
    let Some(folder) = std::env::var_os("CHEZCAT_PASSWORD_SHOTS") else { return; };
    let folder = PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut output = std::io::BufWriter::new(std::fs::File::create(folder.join(name)).unwrap());
    let canvas = app.draw();
    write!(output, "P6\n{} {}\n255\n", canvas.width, canvas.height).unwrap();
    for pixel in canvas.pixels {
        output.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]).unwrap();
    }
}

#[test]
fn password_manual_save_edit_delete_require_explicit_commits() {
    let mut app = manager();
    assert!(matches!(click(&mut app, Command::Add), PlatformAction::None));
    replace_field(&mut app, Command::Site, SITE);
    replace_field(&mut app, Command::Username, USER);
    replace_field(&mut app, Command::Secret, SECRET);
    assert!(app.password_store.as_ref().unwrap().records().is_empty());
    shot(&app, "password-add.ppm");
    click(&mut app, Command::Back);
    assert!(app.password_store.as_ref().unwrap().records().is_empty());

    click(&mut app, Command::Add);
    replace_field(&mut app, Command::Site, &format!("{SITE}/an/example/path"));
    replace_field(&mut app, Command::Username, USER);
    replace_field(&mut app, Command::Secret, SECRET);
    click(&mut app, Command::Save);
    let id = app.passwords().unwrap().selected.unwrap();
    assert_eq!(app.password_store.as_ref().unwrap().records().len(), 1);
    assert_eq!(app.password_store.as_ref().unwrap().record(id).unwrap().origin, SITE);
    assert_eq!(app.password_store.as_ref().unwrap().password(id).unwrap(), SECRET);
    app.close_browser_panel();
    app.show_passwords();
    assert_eq!(app.password_store.as_ref().unwrap().password(id).unwrap(), SECRET);

    let request = authentication(&mut app, Command::Edit, PasswordOperation::Edit);
    assert!(matches!(app.passwords().unwrap().mode, Mode::List));
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::None)));
    assert!(matches!(app.passwords().unwrap().mode, Mode::Edit { id: Some(current), offered: false } if current == id));
    assert!(app.passwords().unwrap().secret.chars.is_empty());
    replace_field(&mut app, Command::Username, "updated@example.test");
    assert_eq!(app.password_store.as_ref().unwrap().record(id).unwrap().username, USER);
    click(&mut app, Command::Save);
    assert_eq!(app.password_store.as_ref().unwrap().record(id).unwrap().username, "updated@example.test");
    assert_eq!(app.password_store.as_ref().unwrap().password(id).unwrap(), SECRET);

    let request = authentication(&mut app, Command::Edit, PasswordOperation::Edit);
    assert!(approve(&mut app, request).is_some());
    replace_field(&mut app, Command::Secret, "Replacement-fixture-secret");
    assert_eq!(app.password_store.as_ref().unwrap().password(id).unwrap(), SECRET);
    click(&mut app, Command::Save);
    assert_eq!(app.password_store.as_ref().unwrap().password(id).unwrap(), "Replacement-fixture-secret");
    click(&mut app, Command::Delete);
    assert!(matches!(app.passwords().unwrap().mode, Mode::ConfirmDelete { id: current } if current == id));
    assert!(app.password_store.as_ref().unwrap().record(id).is_some());
    shot(&app, "password-delete-confirmation.ppm");
    click(&mut app, Command::Back);
    assert!(app.password_store.as_ref().unwrap().record(id).is_some());
    click(&mut app, Command::Delete);
    let request = authentication(&mut app, Command::ConfirmDelete, PasswordOperation::Delete);
    assert!(app.password_store.as_ref().unwrap().record(id).is_some());
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::None)));
    assert!(app.password_store.as_ref().unwrap().records().is_empty());
}

#[test]
fn password_manual_add_duplicate_does_not_replace_saved_secret_without_authentication() {
    let (mut app, id, _) = seeded();
    assert!(matches!(click(&mut app, Command::Add), PlatformAction::None));
    replace_field(&mut app, Command::Site, "https://LOGIN.EXAMPLE.TEST:443/other");
    replace_field(&mut app, Command::Username, USER);
    replace_field(&mut app, Command::Secret, "Unauthorized-replacement");
    assert!(matches!(click(&mut app, Command::Save), PlatformAction::None));
    assert_eq!(app.password_store.as_ref().unwrap().password(id).unwrap(), SECRET);
    assert_eq!(app.password_store.as_ref().unwrap().records().len(), 2);
    assert!(matches!(app.passwords().unwrap().mode, Mode::Edit { id: None, offered: false }));
    assert!(app.browser_panel.as_ref().unwrap().error.contains("Edit"));
    click(&mut app, Command::Back);
    click(&mut app, Command::Add);
    replace_field(&mut app, Command::Site, SITE);
    replace_field(&mut app, Command::Username, "another@example.test");
    replace_field(&mut app, Command::Secret, "New-fixture-secret");
    click(&mut app, Command::Save);
    assert_eq!(app.password_store.as_ref().unwrap().records().len(), 3);
    assert_eq!(app.password_store.as_ref().unwrap().password(id).unwrap(), SECRET);
}

#[test]
fn password_masked_editor_refuses_copy_and_cut_and_masks_paint() {
    let mut app = manager();
    click(&mut app, Command::Add);
    replace_field(&mut app, Command::Secret, "first-secret");
    app.key(0x41, true, false, false);
    let before = app.passwords().unwrap().secret.text();
    for key in [0x43, 0x58] {
        assert!(matches!(app.key(key, true, false, false), PlatformAction::None));
        assert_eq!(app.passwords().unwrap().secret.text(), before);
    }
    let first = app.draw();
    // Same-length secrets produce identical masked editor pixels.
    replace_field(&mut app, Command::Secret, "other-secret");
    app.key(0x41, true, false, false);
    let second = app.draw();
    assert_eq!((first.width, first.height), (second.width, second.height));
    assert!(first.pixels == second.pixels, "masked editor paint must not depend on the secret's characters");
    assert!(app.password_store.as_ref().unwrap().records().is_empty());
}

#[test]
fn password_manual_paste_preserves_tabs_in_both_credential_fields() {
    let mut app = manager();
    let username = "ali\tce@example.test";
    let password = "Fixture\t密碼🔑";
    click(&mut app, Command::Add);
    replace_field(&mut app, Command::Site, SITE);
    replace_field(&mut app, Command::Username, username);
    replace_field(&mut app, Command::Secret, password);
    assert_eq!(app.passwords().unwrap().username.text(), username);
    assert_eq!(app.passwords().unwrap().secret.text(), password);
    assert!(app.password_store.as_ref().unwrap().records().is_empty());
    click(&mut app, Command::Save);
    let store = app.password_store.as_ref().unwrap();
    assert_eq!(store.records().len(), 1);
    let record = &store.records()[0];
    assert_eq!(record.username, username);
    assert_eq!(store.password(record.id).unwrap(), password);
}

#[test]
fn password_reveal_and_copy_only_follow_matching_authentication_completion() {
    let (mut app, _, _) = seeded();
    shot(&app, "password-list.ppm");
    let wrong = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    assert!(app.complete_platform_request_with_action(wrong, PlatformCompletion::Paste("not-authentication".into())).is_none());
    assert!(app.password_revealed_text().is_none());
    let request = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::None)));
    assert_eq!(app.password_revealed_text(), Some(SECRET));
    let request = authentication(&mut app, Command::Copy, PasswordOperation::Copy);
    assert!(app.password_revealed_text().is_none());
    let Some(PlatformAction::CopyPassword(text)) = approve(&mut app, request) else {
        panic!("only successful authentication may produce a secret clipboard action");
    };
    assert_eq!(text.as_str(), SECRET);
    assert!(!app.status.contains(SECRET));
    assert!(app.password_revealed_text().is_none());
}

#[test]
fn password_selection_and_keyboard_focus_changes_reject_pending_authentication() {
    let (mut app, first, second) = seeded();
    let request = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    click(&mut app, Command::Row(second));
    assert!(approve(&mut app, request).is_none());
    assert!(app.password_revealed_text().is_none());
    click(&mut app, Command::Row(first));
    let request = authentication(&mut app, Command::Copy, PasswordOperation::Copy);
    app.key(0x09, false, false, false);
    assert!(approve(&mut app, request).is_none());
    assert!(app.password_revealed_text().is_none());
}

#[test]
fn password_foreign_tab_reopened_panel_and_superseded_dialog_are_rejected() {
    let (mut first, _, _) = seeded();
    let (mut second, _, _) = seeded();
    let request = authentication(&mut first, Command::Reveal, PasswordOperation::Reveal);
    assert!(approve(&mut second, request).is_none());
    assert!(first.password_revealed_text().is_none() && second.password_revealed_text().is_none());

    let request = authentication(&mut first, Command::Reveal, PasswordOperation::Reveal);
    first.close_browser_panel();
    first.show_passwords();
    assert!(approve(&mut first, request).is_none());
    let stale = authentication(&mut first, Command::Reveal, PasswordOperation::Reveal);
    let fresh = authentication(&mut first, Command::Copy, PasswordOperation::Copy);
    assert!(approve(&mut first, stale).is_none());
    assert!(matches!(approve(&mut first, fresh), Some(PlatformAction::CopyPassword(_))));
    assert!(first.password_revealed_text().is_none());
}

#[test]
fn password_navigation_and_cancel_deny_access_but_owned_dialog_focus_cleanup_does_not() {
    let fixture = Fixture::new();
    let (mut app, _, _) = seeded();
    let canceled = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    drop(canceled);
    assert!(app.password_revealed_text().is_none());
    let request = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    app.open(&fixture.file("other.html", "<title>Other document</title><p>Other page</p>"));
    app.show_passwords();
    assert!(approve(&mut app, request).is_none());
    assert!(app.password_revealed_text().is_none());

    let request = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    app.pointer_cancel();
    app.main_window_focus();
    app.hide_passwords();
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::None)));
    assert_eq!(app.password_revealed_text(), Some(SECRET));
}

#[test]
fn password_reveal_expires_and_hides_without_a_timer_sleep() {
    let (mut app, id, _) = seeded();
    let request = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    assert!(approve(&mut app, request).is_some());
    assert!(app.password_deadline().is_some());
    app.passwords_mut().unwrap().revealed = Some((id, Instant::now() - Duration::from_secs(1)));
    assert!(app.password_revealed_text().is_none());
    assert!(app.poll_passwords());
    assert!(app.passwords().unwrap().revealed.is_none());
    assert!(app.password_deadline().is_none());
    let request = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    assert!(approve(&mut app, request).is_some());
    assert!(matches!(click(&mut app, Command::Reveal), PlatformAction::None));
    assert!(app.password_revealed_text().is_none());
    let request = authentication(&mut app, Command::Reveal, PasswordOperation::Reveal);
    assert!(approve(&mut app, request).is_some());
    app.hide_passwords();
    assert!(app.password_revealed_text().is_none());
}

#[test]
fn worker_page_saved_fill_preserves_authentication_and_rechecks_username_handlers() {
    worker_saved_fill_cases(&["accepted", "hidden", "navigation"]);
}

#[test]
fn worker_page_saved_fill_revoked_after_submission_keeps_both_fields_empty() {
    worker_saved_fill_cases(&["revoked after submission"]);
}

/// The user can still withdraw the password while a handler of the page runs.
#[test]
fn worker_page_saved_fill_revoked_during_the_username_handler_keeps_the_password() {
    worker_saved_fill_cases(&["revoked while the page runs"]);
}

fn worker_saved_fill_cases(scenarios: &[&str]) {
    use crate::app::session::{Limits, Session};
    let fixture = Fixture::new();
    for &scenario in scenarios {
        let conceal_after_username = scenario == "hidden";
        let script = if conceal_after_username {
            "<script>document.getElementById('u').oninput=function(){document.getElementById('p').style.display='none';};</script>"
        } else if scenario == "revoked while the page runs" {
            "<script>document.getElementById('u').oninput=function(){document.cookie='reached=1';var end=Date.now()+8000;while(document.cookie.indexOf('go=1')<0&&Date.now()<end){}document.title=document.cookie;};</script>"
        } else {
            "<script>var order='';document.getElementById('u').oninput=function(){order+='uI';};document.getElementById('u').onchange=function(){order+='uC';};document.getElementById('p').oninput=function(){order+='pI';};document.getElementById('p').onchange=function(){document.title=order+'pC';};</script>"
        };
        let path = fixture.file("native-login.html", &format!("{LOGIN}{script}"));
        let mut loaded = crate::loader::local_with_scripts(&crate::navigation::explicit(&path).unwrap(), true).unwrap();
        loaded.location = crate::navigation::address(&format!("{SITE}/start"), &Location::home()).unwrap();
        loaded.base = loaded.location.clone();
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, e)| e).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(1100, 760);
            app.set_javascript_enabled(true);
            app.password_store = Some(crate::password_store::Store::memory());
            let id = add_record(app, SITE, USER, SECRET);
            assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
            app.test_wait_for_native_page();
            assert!(app.native_page_active());
            assert!(app.native_page_frame().is_some_and(|v| !v.visible_password_controls.is_empty()));
            app.show_passwords();
            app.select_password(id);
            // The native panel changes the viewport; authenticate the frame actually displayed afterward.
            app.test_wait_for_native_page();
            // Native hover can repaint :hover geometry. Let the visible Fill
            // control settle before the authentication click captures its frame.
            let fill = app.browser_controls().into_iter().find(|c|
                c.enabled && c.action == Action::Password(Command::Fill)).unwrap();
            app.pointer_move(fill.rect.x + fill.rect.w / 2, fill.rect.y + fill.rect.h / 2, false);
            app.test_wait_for_native_page();
            let request = authentication(app, Command::Fill, PasswordOperation::Fill);
            assert!(app.test_page_read(|d, f, _| {
                let p = (0..d.nodes.len()).find(|&n| d.attr(n,"id")==Some("p")).unwrap();
                f.controls[&p].value.chars.is_empty()
            }));
            if scenario == "navigation" {
                app.open_address("http://[");
                assert!(approve(app,request).is_none());
                assert!(app.test_page_read(|d,f,_| f.controls.iter().filter(|(_,c)|c.password).all(|(_,c)|c.value.chars.is_empty()) && d.title == "Password fixture"));
                return;
            }
            if scenario == "revoked after submission" {
                use crate::app::page_worker::Command as PageCommand;
                let page_key = app.native_page_key().unwrap();
                let (entered, started) = std::sync::mpsc::channel();
                let (release, resume) = std::sync::mpsc::channel();
                let deadline = Duration::from_secs(12);
                // This read-only turn holds the owner without replacing its displayed frame.
                app.try_native_page_command(PageCommand::ObserveDocument(page_key, Box::new(move |_| {
                    let _ = entered.send(());
                    let _ = resume.recv_timeout(deadline);
                }))).map_err(|(reason, _)| reason).unwrap();
                started.recv_timeout(deadline).unwrap();
                assert!(matches!(approve(app, request), Some(PlatformAction::None)));
                assert!(app.passwords().unwrap().active_fill.is_some(), "The authorized command must be admitted");
                // An invalid new address revokes the grant and retains the original document.
                app.open_address("http://[");
                assert!(app.passwords().unwrap().active_fill.is_none());
                release.send(()).unwrap();
                app.test_wait_for_native_page();
                assert_eq!(app.native_page_key(), Some(page_key));
                assert!(app.test_page_read(|doc, forms, _| ["u", "p"].iter().all(|id| {
                    let node = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(*id)).unwrap();
                    forms.controls[&node].value.chars.is_empty()
                }) && doc.title == "Password fixture"));
                return;
            }
            assert!(matches!(approve(app, request), Some(PlatformAction::None)));
            if scenario == "revoked while the page runs" {
                let site = app.location.url.clone().unwrap();
                let deadline = Instant::now() + Duration::from_secs(12);
                while app.cookies.document(&site) != "reached=1" {
                    assert!(Instant::now() < deadline, "The handler never ran");
                    std::thread::sleep(Duration::from_millis(1));
                }
                app.open_address("http://[");
                assert!(app.passwords().unwrap().active_fill.is_none());
                app.cookies.set_document(&site, "go=1").unwrap();
                app.test_wait_for_native_page();
                assert!(app.test_page_read(|doc, forms, _| {
                    let at = |id| (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap();
                    forms.controls[&at("u")].value.chars.iter().copied().eq(USER.chars())
                        && forms.controls[&at("p")].value.chars.is_empty() && doc.title == "reached=1; go=1"
                }));
                return;
            }
            app.test_wait_for_native_page();
            let result = app.test_page_read(|d, f, _| {
                let at = |id| (0..d.nodes.len()).find(|&n| d.attr(n,"id")==Some(id)).unwrap();
                (f.controls[&at("u")].value.chars.iter().copied().eq(USER.chars()),
                 f.controls[&at("p")].value.chars.iter().copied().eq(SECRET.chars()),
                 f.controls[&at("p")].value.chars.is_empty(), d.title.clone(),
                 [f.controls[&at("u")].user, f.controls[&at("p")].user])
            });
            assert!(result.0, "{scenario}: the username was not written, panel error {:?}, fill pending {}",
                app.browser_panel.as_ref().map(|panel| panel.error.as_str()),
                app.passwords().is_some_and(|panel| panel.active_fill.is_some()));
            if conceal_after_username {
                assert!(result.2 && !result.1, "A field hidden by the username handler must remain empty");
            } else {
                assert!(result.1);
                assert_eq!(result.3, "uIuCpIpC");
                assert_eq!(result.4, [crate::forms::UserMarks { validity: true, filled: true }; 2]);
            }
        }).unwrap();
    }
}

#[test]
fn password_fill_requires_authentication_and_never_submits_the_form() {
    let fixture = Fixture::new();
    let source = format!("{LOGIN}<script>document.getElementById('p').onchange=function(){{document.title='Password field changed';}};
        document.getElementById('p').addEventListener('change',function(){{if(document.querySelectorAll('input:autofill:user-valid').length!==2)throw 'marks'}});</script>");
    let mut app = fixture.page(&source);
    add_record(&mut app, SITE, USER, SECRET);
    app.show_passwords();
    let request_id = app.next_request;
    let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
    assert_eq!((value(&app, "u"), value(&app, "p")), (String::new(), String::new()));
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::None)));
    assert_eq!(value(&app, "u"), USER);
    assert_eq!(value(&app, "p"), SECRET);
    assert_eq!(app.document.title, "Password field changed");
    assert!(app.browser_panel.is_none() && !app.is_loading());
    assert_eq!(app.next_request, request_id);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
}

#[test]
fn password_email_username_fill_still_requires_native_authentication() {
    let fixture = Fixture::new();
    let source = LOGIN.replace("<input id=u", "<input type=email id=u");
    let mut app = fixture.page(&source);
    add_record(&mut app, SITE, "alice@example.test", SECRET);
    app.show_passwords();
    let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
    assert_eq!((value(&app, "u"), value(&app, "p")), (String::new(), String::new()));
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::None)));
    assert_eq!(value(&app, "u"), "alice@example.test");
    assert_eq!(value(&app, "p"), SECRET);
    assert!(app.browser_panel.is_none());
}

#[test]
fn password_forms_require_visible_paint_inside_viewport_and_overflow_clip() {
    let fixture = Fixture::new();
    for (name, source) in [
        ("transparent ancestor", LOGIN.replace("<form id=f", "<form style='opacity:0' id=f")),
        ("transparent field", LOGIN.replace("<input id=p", "<input style='opacity:0' id=p")),
        ("calculated transparent ancestor", LOGIN.replace("<form id=f", "<form style='opacity:calc(0)' id=f")),
        ("unsupported opacity", LOGIN.replace("<form id=f", "<form style='opacity:min(0,.75)' id=f")),
        ("horizontal offscreen", LOGIN.replace("<form id=f", "<form style='position:absolute;left:1500px;top:20px;width:300px' id=f")),
        ("vertical offscreen", LOGIN.replace("<form id=f", "<form style='position:absolute;left:20px;top:1500px;width:300px' id=f")),
        ("translated offscreen", LOGIN.replace("<form id=f", "<form style='transform:translate(1500px,0)' id=f")),
        ("overflow clipped", LOGIN.replace("<form id=f", "<form style='height:20px;overflow:hidden' id=f")),
        ("native scrollbar gutter", format!("{}<div style='height:2000px'></div>", LOGIN.replace("<input id=p",
            "<input style='position:absolute;left:1090px;top:100px;width:8px;margin:0' id=p"))),
    ] {
        let mut app = fixture.page(&source);
        let password = node(&app, "p");
        let geometry = app.page.controls.iter().find(|control| control.node == password)
            .expect("invisible fixtures retain native control geometry");
        assert!(geometry.width > 0 && geometry.height > 0, "{name}");
        assert!(!app.password_visible_nodes().contains(&password), "{name}");
        add_record(&mut app, SITE, USER, SECRET);
        app.show_passwords();
        assert!(matches!(click(&mut app, Command::Fill), PlatformAction::None), "{name}");
        assert!(!app.browser_panel.as_ref().unwrap().error.is_empty(), "{name}");
        assert_eq!(value(&app, "p"), "", "{name}");
        app.close_browser_panel();
        let username = node(&app, "u");
        app.forms.script_set_value(username, USER).unwrap();
        app.forms.script_set_value(password, SECRET).unwrap();
        let owner = node(&app, "f");
        let submission = app.forms.submit_request(&app.document, owner, None,
            &app.location, &app.base_location).unwrap();
        assert!(crate::password_forms::capture(&app.document, &app.forms, &app.password_visible_nodes(),
            &app.location, &app.base_location, owner, None, &submission, true).is_none(), "{name}");
    }
}

#[test]
fn password_form_can_fill_after_scrolling_translated_fields_into_view() {
    let fixture = Fixture::new();
    let source = format!("{}<div style='height:2000px'></div>", LOGIN.replace("<form id=f",
        "<form style='position:absolute;left:20px;top:1000px;width:300px;transform:translate(20px,10px)' id=f"));
    let mut app = fixture.page(&source);
    let username = node(&app, "u");
    let password = node(&app, "p");
    assert!(!app.password_visible_nodes().contains(&password));
    let top = app.page.controls.iter().find(|control| control.node == username).unwrap().y;
    app.set_scroll(top - 40);
    assert!(app.scroll > 0);
    let visible = app.password_visible_nodes();
    assert!(visible.contains(&username) && visible.contains(&password));
    add_record(&mut app, SITE, USER, SECRET);
    app.show_passwords();
    let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::None)));
    assert_eq!((value(&app, "u"), value(&app, "p")), (USER.into(), SECRET.into()));
}

#[test]
fn password_fixed_fields_remain_visible_after_document_scroll() {
    let fixture = Fixture::new();
    let source = format!("{}<div style='height:2000px'></div>", LOGIN
        .replace("<input id=u", "<input style='position:fixed;left:400px;top:20px;width:240px' id=u")
        .replace("<input id=p", "<input style='position:fixed;left:400px;top:80px;width:240px' id=p"));
    let mut app = fixture.page(&source);
    let username = node(&app, "u");
    let password = node(&app, "p");
    assert!(app.page.control_is_fixed(username) && app.page.control_is_fixed(password));
    assert!(app.password_visible_nodes().contains(&password));
    app.set_scroll(800);
    assert_eq!(app.scroll, 800);
    let visible = app.password_visible_nodes();
    assert!(visible.contains(&username) && visible.contains(&password));
    add_record(&mut app, SITE, USER, SECRET);
    app.show_passwords();
    let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::None)));
    assert_eq!(value(&app, "p"), SECRET);
}

#[test]
fn password_fill_refuses_saved_newlines_without_normalizing_or_partial_fill() {
    let fixture = Fixture::new();
    for password in ["Fixture\nSecret", "Fixture\rSecret", "Fixture\r\nSecret"] {
        let mut app = fixture.page(LOGIN);
        add_record(&mut app, SITE, USER, password);
        app.show_passwords();
        let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
        assert!(approve(&mut app, request).is_none());
        assert_eq!((value(&app, "u"), value(&app, "p")), (String::new(), String::new()));
        assert!(app.browser_panel.as_ref().unwrap().error.contains("exactly"));
        let store = app.password_store.as_ref().unwrap();
        assert_eq!(store.password(store.records()[0].id).unwrap(), password);
    }
}

#[test]
fn password_fill_refuses_foreign_origin_typed_password_and_auth_time_mutation() {
    let fixture = Fixture::new();
    let mut app = fixture.page(LOGIN);
    add_record(&mut app, "https://other.example.test", USER, SECRET);
    app.show_passwords();
    assert!(matches!(click(&mut app, Command::Fill), PlatformAction::None));
    assert_eq!(value(&app, "p"), "");
    assert!(!app.browser_panel.as_ref().unwrap().error.is_empty());

    let mut app = fixture.page(LOGIN);
    add_record(&mut app, SITE, USER, SECRET);
    let password = node(&app, "p");
    app.forms.script_set_value(password, "already typed").unwrap();
    app.show_passwords();
    assert!(matches!(click(&mut app, Command::Fill), PlatformAction::None));
    assert_eq!(value(&app, "p"), "already typed");

    let mut app = fixture.page(LOGIN);
    add_record(&mut app, SITE, USER, SECRET);
    app.show_passwords();
    let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
    evaluate(&mut app, "document.getElementById('p').value='changed while authenticating';");
    assert!(approve(&mut app, request).is_none());
    assert_eq!(value(&app, "p"), "changed while authenticating");
    assert_eq!(value(&app, "u"), "");

    let mut app = fixture.page(LOGIN);
    add_record(&mut app, SITE, USER, SECRET);
    app.show_passwords();
    let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
    evaluate(&mut app, "document.getElementById('f').action='https://other.example.test/receive';");
    assert!(approve(&mut app, request).is_none());
    assert_eq!((value(&app, "u"), value(&app, "p")), (String::new(), String::new()));
}

#[test]
fn password_fill_rechecks_username_handlers_before_disclosing_secret() {
    let fixture = Fixture::new();
    for (handler, expected_password) in [
        ("document.getElementById('p').value='handler value';", "handler value"),
        ("document.getElementById('f').action='https://other.example.test/receive';", ""),
        ("document.getElementById('p').readOnly=true;", ""),
    ] {
        let source = format!("{LOGIN}<script>document.getElementById('u').oninput=function(){{{handler}}};</script>");
        let mut app = fixture.page(&source);
        add_record(&mut app, SITE, USER, SECRET);
        app.show_passwords();
        let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
        assert!(approve(&mut app, request).is_none());
        assert_eq!(value(&app, "p"), expected_password);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        assert!(app.browser_panel.is_some());
        assert!(!app.browser_panel.as_ref().unwrap().error.is_empty());
    }
}

#[test]
fn password_fill_stops_on_navigation_queued_by_each_username_event() {
    let fixture = Fixture::new();
    for (handlers, expected_title) in [
        ("u.oninput=function(){document.title='input requested navigation';location.href='/after-input';};u.onchange=function(){document.title='change must not run';};", "input requested navigation"),
        ("u.oninput=function(){document.title='input completed';};u.onchange=function(){document.title='change requested navigation';location.href='/after-change';};", "change requested navigation"),
    ] {
        let source = format!("{LOGIN}<script>var u=document.getElementById('u');{handlers}</script>");
        let mut app = fixture.page(&source);
        add_record(&mut app, SITE, USER, SECRET);
        app.show_passwords();
        let request_id = app.next_request;
        let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
        assert!(approve(&mut app, request).is_none());
        assert_eq!(value(&app, "u"), USER);
        assert_eq!(value(&app, "p"), "");
        assert_eq!(app.document.title, expected_title);
        assert!(app.scripting.as_ref().unwrap().has_navigation_request());
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        // The guard observes the queued navigation without starting a request.
        assert!(app.pending.is_none());
        assert_eq!(app.next_request, request_id);
        assert!(!app.browser_panel.as_ref().unwrap().error.is_empty());
    }
}

#[test]
fn password_fill_rejects_navigation_already_queued_during_authentication() {
    let fixture = Fixture::new();
    let mut app = fixture.page(LOGIN);
    add_record(&mut app, SITE, USER, SECRET);
    app.show_passwords();
    let request = authentication(&mut app, Command::Fill, PasswordOperation::Fill);
    evaluate(&mut app, "location.href='/after-authentication';");
    assert!(app.scripting.as_ref().unwrap().has_navigation_request());
    assert!(app.pending.is_none());
    assert!(approve(&mut app, request).is_none());
    assert_eq!((value(&app, "u"), value(&app, "p")), (String::new(), String::new()));
    assert!(app.scripting.as_ref().unwrap().has_navigation_request());
}

#[test]
fn password_queued_offer_is_canceled_by_stop_or_opening_a_local_document() {
    let fixture = Fixture::new();
    for open_local in [false, true] {
        let mut app = fixture.page(LOGIN);
        let username = node(&app, "u");
        let password = node(&app, "p");
        app.forms.script_set_value(username, USER).unwrap();
        app.forms.script_set_value(password, SECRET).unwrap();
        let offered = candidate(&app);
        let submission = app.forms.submit_request(&app.document, node(&app, "f"), None,
            &app.location, &app.base_location).unwrap();
        // Represent an owned pending POST without creating a worker or socket.
        app.pending = Some(crate::app::Pending {
            id: app.next_request,
            location: submission.location,
            kind: NavigationKind::New,
            mode: crate::http::FetchMode::Normal,
            request: submission.request,
            attachment_policy: None,
            committed: false,
            scroll_target: None,
        });
        app.queue_password_offer(Some(offered));
        assert!(app.password_offer.is_some());
        if open_local {
            // A completed POST can also have an offer waiting for an idle UI.
            // Opening a local document does not advance the HTTP request ID.
            app.pending = None;
            let before_request = app.next_request;
            app.open(&fixture.file("replacement.html", "<title>Replacement document</title><p>Local page</p>"));
            assert_eq!(app.next_request, before_request);
            assert_eq!(app.document.title, "Replacement document");
        } else {
            assert!(app.is_loading());
            app.stop_loading();
        }
        assert!(app.pending.is_none());
        assert!(app.password_offer.is_none());
        assert!(!app.poll_passwords());
        assert!(app.browser_panel.is_none());
        assert!(app.password_store.as_ref().unwrap().records().is_empty());
    }
}

#[test]
fn password_save_offer_is_local_and_does_not_persist_without_save() {
    let fixture = Fixture::new();
    let mut app = fixture.page(LOGIN);
    let username = node(&app, "u");
    let password = node(&app, "p");
    app.forms.script_set_value(username, USER).unwrap();
    app.forms.script_set_value(password, SECRET).unwrap();
    app.offer_password(candidate(&app));
    assert!(matches!(app.passwords().unwrap().mode, Mode::Edit { id: None, offered: true }));
    assert!(app.passwords().unwrap().editor_ref(Command::Site).is_none());
    assert!(app.password_store.as_ref().unwrap().records().is_empty());
    shot(&app, "password-save-offer.ppm");
    click(&mut app, Command::Back);
    assert!(app.browser_panel.is_none());
    assert!(app.password_store.as_ref().unwrap().records().is_empty());
    app.offer_password(candidate(&app));
    click(&mut app, Command::Save);
    let store = app.password_store.as_ref().unwrap();
    assert_eq!(store.records().len(), 1);
    let saved = &store.records()[0];
    assert_eq!((saved.origin.as_str(), saved.username.as_str()), (SITE, USER));
    assert_eq!(store.password(saved.id).unwrap(), SECRET);
}

#[test]
fn password_captured_offer_preserves_tabs_through_review_and_save() {
    let fixture = Fixture::new();
    let mut app = fixture.page(LOGIN);
    let username = "ali\tce@example.test";
    let password = "Fixture\t密碼🔑";
    let username_node = node(&app, "u");
    let password_node = node(&app, "p");
    app.forms.script_set_value(username_node, username).unwrap();
    app.forms.script_set_value(password_node, password).unwrap();
    let offered = candidate(&app);
    assert_eq!(offered.username, username);
    assert_eq!(offered.password(), password);
    app.offer_password(offered);
    assert_eq!(app.passwords().unwrap().username.text(), username);
    assert_eq!(app.passwords().unwrap().secret.text(), password);
    assert!(app.password_store.as_ref().unwrap().records().is_empty());
    click(&mut app, Command::Save);
    let store = app.password_store.as_ref().unwrap();
    assert_eq!(store.records().len(), 1);
    let saved = &store.records()[0];
    assert_eq!(saved.username, username);
    assert_eq!(store.password(saved.id).unwrap(), password);
}

#[test]
fn password_panel_small_viewport_keeps_controls_accessible() {
    let (mut app, _, _) = seeded();
    app.resize(480, 620);
    shot(&app, "password-list-small.ppm");
    let request = authentication(&mut app, Command::Copy, PasswordOperation::Copy);
    assert!(matches!(approve(&mut app, request), Some(PlatformAction::CopyPassword(_))));
    click(&mut app, Command::Add);
    replace_field(&mut app, Command::Site, "https://small.example.test");
    replace_field(&mut app, Command::Username, "small@example.test");
    replace_field(&mut app, Command::Secret, "Small-fixture-secret");
    shot(&app, "password-add-small.ppm");
    click(&mut app, Command::Save);
    assert_eq!(app.password_store.as_ref().unwrap().records().len(), 3);
}

#[test]
fn password_delete_requires_current_account_authentication_after_confirmation() {
    let (mut app, id, _) = seeded();
    assert!(matches!(click(&mut app, Command::Delete), PlatformAction::None));
    assert!(matches!(app.passwords().unwrap().mode, Mode::ConfirmDelete { id: current } if current == id));
    let action = click(&mut app, Command::ConfirmDelete);
    assert!(matches!(action, PlatformAction::AuthenticatePassword { id: current, .. } if current == id));
    assert!(app.password_store.as_ref().unwrap().record(id).is_some());
}

#[test]
fn password_delete_cancellation_stale_panel_and_other_record_do_not_remove() {
    let (mut app, first, second) = seeded();
    click(&mut app, Command::Delete);
    let canceled = authentication(&mut app, Command::ConfirmDelete, PasswordOperation::Delete);
    drop(canceled);
    assert!(app.password_store.as_ref().unwrap().record(first).is_some());

    let stale = authentication(&mut app, Command::ConfirmDelete, PasswordOperation::Delete);
    click(&mut app, Command::Back);
    assert!(approve(&mut app, stale).is_none());
    assert!(app.password_store.as_ref().unwrap().record(first).is_some());

    click(&mut app, Command::Row(second));
    click(&mut app, Command::Delete);
    let other = authentication(&mut app, Command::ConfirmDelete, PasswordOperation::Delete);
    assert!(matches!(approve(&mut app, other), Some(PlatformAction::None)));
    assert!(app.password_store.as_ref().unwrap().record(first).is_some());
    assert!(app.password_store.as_ref().unwrap().record(second).is_none());
}

const NOTES: &str = "https://notes.example.test";

/// A page on a thread of its own at the address of `SITE`, with the panel open.
fn on_worker_page(markup: &str, check: impl FnOnce(&mut App)) {
    use crate::app::session::{Limits, Session};
    let fixture = Fixture::new();
    let path = fixture.file("sign-in.html", markup);
    let mut loaded = crate::loader::local_with_scripts(&crate::navigation::explicit(&path).unwrap(), true).unwrap();
    loaded.location = crate::navigation::address(&format!("{SITE}/start"), &Location::home()).unwrap();
    loaded.base = loaded.location.clone();
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.resize(1100, 760);
        app.set_javascript_enabled(true);
        app.password_store = Some(crate::password_store::Store::memory());
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        app.test_wait_for_native_page();
        app.show_passwords();
        app.test_wait_for_native_page();
        assert!(app.native_page_frame().is_some_and(|frame| frame.password_fill_target.is_some()));
        check(app);
    }).unwrap();
}

/// Everything that crosses for one record, as bytes.
fn authorized(app: &mut App, id: u64) -> Result<Vec<u8>, String> {
    let entry = app.password_store.as_ref().unwrap().record(id).unwrap();
    let (site, username) = (entry.origin.clone(), entry.username.clone());
    let prepared = app.prepare_native_password(&site, &username)?;
    app.passwords_mut().unwrap().native_target = Some(prepared);
    let fill = app.authorize_password_fill(id)?;
    let mut bytes = crate::wire::Output::new();
    crate::wire::Wire::write(&fill, &mut bytes);
    Ok(bytes.to_vec())
}

fn times(bytes: &[u8], text: &str) -> usize {
    bytes.windows(text.len()).filter(|part| *part == text.as_bytes()).count()
}

#[test]
fn a_fill_carries_one_password_and_no_other_record() {
    on_worker_page(LOGIN, |app| {
        let id = add_record(app, SITE, USER, SECRET);
        add_record(app, SITE, "carol@example.test", "Second-secret-of-the-site");
        add_record(app, NOTES, "bob@example.test", "Another-fixture-secret");
        let bytes = authorized(app, id).unwrap();
        assert_eq!((times(&bytes, SECRET), times(&bytes, USER)), (1, 1));
        for other in ["carol@", "Second-secret", "bob@", "Another-fixture", "notes.example"] {
            assert_eq!(times(&bytes, other), 0, "{other} crosses");
        }
        // The page draws below the panel, but it does not hear what is in it.
        app.select_password(id);
        app.passwords_mut().unwrap().revealed = Some((id, Instant::now() + REVEAL_TIME));
        assert_eq!(app.password_revealed_text(), Some(SECRET));
        let mut view = crate::wire::Output::new();
        crate::wire::Wire::write(&app.capture_viewport_request(1, None).unwrap(), &mut view);
        for own in [SECRET, USER, "Second-secret", "notes.example"] { assert_eq!(times(&view, own), 0, "{own} crosses with a view"); }
    });
}

#[test]
fn a_user_name_crosses_only_when_its_field_needs_it() {
    let filled = LOGIN.replace("<input id=u ", &format!("<input id=u value='{USER}' "));
    assert_ne!(filled, LOGIN);
    on_worker_page(&filled, |app| {
        let id = add_record(app, SITE, USER, SECRET);
        let frame = app.native_page_frame().unwrap().password_fill_target.clone().unwrap();
        assert_eq!(frame.username_before, USER);
        assert_eq!(frame.username_to_write(USER, SECRET), Ok(None));
        assert_eq!(frame.username_to_write("another", SECRET), Ok(Some("another".into())));
        // The page has the name already: it is in the form that it described.
        assert_eq!(times(&authorized(app, id).unwrap(), USER), 1);
        // The page still fills the password beside the name.
        app.passwords_mut().unwrap().native_target = Some(app.prepare_native_password(SITE, USER).unwrap());
        app.submit_saved_native_password(id).unwrap();
        app.test_wait_for_native_page();
        assert!(app.test_page_read(|doc, forms, _| {
            let text = |name| forms.controls[&(0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(name)).unwrap()].value.text();
            text("u") == USER && text("p") == SECRET
        }));
    });
}

#[test]
fn a_password_that_the_form_cannot_take_stays_in_the_window() {
    on_worker_page(LOGIN, |app| {
        let id = add_record(app, SITE, USER, "two\nlines");
        assert_eq!(authorized(app, id), Err(crate::password_forms::NO_EXACT_VALUE.into()));
        let frame = app.native_page_frame().unwrap().password_fill_target.clone().unwrap();
        for secret in ["a\rb", "a\0b"] { assert!(frame.username_to_write(USER, secret).is_err()); }
        assert!(frame.username_to_write("two\nlines", SECRET).is_err());
    });
    on_worker_page(&LOGIN.replace("<input id=p ", "<input id=p maxlength=4 "), |app| {
        let long = add_record(app, SITE, USER, "12345");
        assert_eq!(authorized(app, long), Err(crate::password_forms::NO_EXACT_VALUE.into()));
        let short = add_record(app, SITE, "carol@example.test", "1234");
        assert_eq!(times(&authorized(app, short).unwrap(), "1234"), 1);
    });
}

#[test]
fn the_window_decides_which_site_may_have_a_password() {
    on_worker_page(LOGIN, |app| {
        let id = add_record(app, SITE, USER, SECRET);
        let other = add_record(app, NOTES, "bob@example.test", "Another-fixture-secret");
        assert!(authorized(app, id).is_ok());
        assert!(authorized(app, other).unwrap_err().contains("different origin"));
        // The page still says that its form belongs to the first site.
        let (location, base) = (app.location.clone(), app.base_location.clone());
        app.location = crate::navigation::address(&format!("{NOTES}/start"), &Location::home()).unwrap();
        app.base_location = app.location.clone();
        for id in [id, other] { assert!(authorized(app, id).unwrap_err().contains("different origin")); }
        (app.location, app.base_location) = (location, base);
        assert!(authorized(app, id).is_ok());
        // The window knows of a sandbox that the page does not tell.
        app.document_policy.add_header("sandbox allow-forms allow-scripts");
        assert!(authorized(app, id).unwrap_err().contains("sandbox"));
    });
}

#[test]
fn a_page_offers_a_password_only_for_the_site_that_is_shown() {
    let fixture = Fixture::new();
    let mut source = fixture.page(LOGIN);
    for (id, text) in [("u", USER), ("p", SECRET)] {
        let node = node(&source, id);
        source.forms.script_set_value(node, text).unwrap();
    }
    for (site, sandboxed, taken) in [(SITE, false, true), (NOTES, false, false), (SITE, true, false)] {
        on_worker_page(LOGIN, |app| {
            // Nothing listens there, and nothing waits for an answer.
            let target = crate::navigation::address("https://127.0.0.1:1/login", &Location::home()).unwrap();
            let mut submission = source.forms.submit_request(&source.document, node(&source, "f"), None,
                &source.location, &source.base_location).unwrap();
            submission.location = target;
            let mut offered = candidate(&source);
            offered.origin = site.into();
            if sandboxed { app.document_policy.add_header("sandbox allow-forms allow-scripts"); }
            let ticket = crate::app::page_worker::Ticket { page_key: app.native_page_key().unwrap(), sequence: 1 };
            let result = crate::app::page_input::InputResult::sent(app.location.clone(), submission, Some(offered));
            app.apply_native_input_result(ticket, result);
            let queued = app.password_offer.is_some()
                || app.beforeunload.as_ref().is_some_and(|check| check.password_candidate.is_some());
            assert!(app.pending.is_some() || app.beforeunload.is_some(), "the form itself is sent");
            assert_eq!(queued, taken, "{site} {sandboxed}");
            app.stop_loading();
        });
    }
}

/// The vault has one owner, the window. A file that names it is on this list.
#[test]
fn only_files_of_the_window_name_the_vault() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name.starts_with("password_store") { continue; }
        let source = std::fs::read_to_string(&path).unwrap();
        if ["password_store::Store", "password_store::Entry", ".password_store", "password_store:"].iter().any(|word| {
            source.match_indices(word).any(|(at, _)| !source[at + word.len()..].starts_with(':'))
        }) { files.push(name); }
    }
    files.sort();
    assert_eq!(files, ["app.rs", "app_browser_ui.rs", "app_page_password_fill.rs", "app_password_paint.rs", "app_password_ui.rs"]);
}
