use super::*;
use crate::app::{App, View};
use crate::profile::NewTabFocus;
use std::fs;
use std::path::PathBuf;

struct Files(PathBuf);
impl Files {
    fn new() -> Self {
        let mut random = [0u8; 8];
        crate::random::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!("chezcat-context-menu-{:x}", u64::from_ne_bytes(random)));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("next.html"), "<!doctype html><title>Menu destination</title><p id=destination>Next page</p>").unwrap();
        fs::write(path.join("source.html"), "<!doctype html><title>Menu source</title><style>body{margin:0}a,button{display:block;width:180px;height:36px}</style><a id=link href='next.html#destination' onclick=\"document.title='Unexpected author click'\">Link</a><a id=missing href='missing.html#part' download='missing.bin'>Download</a><button id=button>Button</button><p>Page background</p>").unwrap();
        Self(path)
    }
    fn session(&self, native: bool) -> (Session, SessionUi, WindowId, TabId) {
        let mut app = App::new();
        app.resize(900, 668);
        if !native { app.open(&self.0.join("source.html")); }
        let mut session = Session::adopt(Box::new(app), super::super::super::Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        let mut ui = SessionUi::new();
        ui.resize(&mut session, window, 900, 700).unwrap();
        if native {
            session.with_tab(tab, |app| { app.open(&self.0.join("source.html")); app.test_wait_for_native_page(); }).unwrap();
        }
        (session, ui, window, tab)
    }
}
impl Drop for Files { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn point(session: &mut Session, tab: TabId, id: &'static str) -> (i32, i32) {
    session.with_tab(tab, |app| {
        let node = app.test_page_read(move |document, _, _|
            (0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some(id)).unwrap());
        let layout = if app.native_page_active() { &*app.native_page_frame().unwrap().viewport } else { &*app.page };
        let rect = layout.border_rects[node].unwrap();
        (rect.x + rect.width / 2, STRIP_HEIGHT + app.content_top() + rect.y - app.scroll + rect.height / 2)
    }).unwrap()
}
fn background(session: &Session, tab: TabId) -> (i32, i32) {
    session.observe_tab(tab, |app| (400, STRIP_HEIGHT + app.content_top() + 160)).unwrap()
}
fn menu(ui: &mut SessionUi, session: &mut Session, window: WindowId, point: (i32, i32)) -> Option<ContextMenu> {
    let origin = ui.context_menu_origin(session, window).unwrap().unwrap();
    ui.context_menu_from_origin(session, origin, point.0, point.1).unwrap()
}
fn choose_page(ui: &mut SessionUi, session: &mut Session, window: WindowId, tab: TabId, command: PageCommand) {
    let point = background(session, tab);
    let context = menu(ui, session, window, point).unwrap();
    assert!(ui.run_context_menu(session, context, ContextCommand::Page(command)).unwrap().repaint);
    session.with_tab(tab, |app| app.test_wait_for_native_page()).unwrap();
}

#[test]
fn context_menu_link_copy_resolves_missing_download_without_opening_or_author_clicks() {
    for native in [false, true] {
        let files = Files::new();
        let (mut session, mut ui, window, tab) = files.session(native);
        let point = point(&mut session, tab, "missing");
        let context = menu(&mut ui, &mut session, window, point).unwrap();
        let labels: Vec<_> = context.entries().into_iter().map(|(_, label, _)| label).collect();
        assert_eq!(labels, ["Open in new tab", "Open in new window", "Copy link address"]);
        let result = ui.run_context_menu(&mut session, context, ContextCommand::CopyLinkAddress).unwrap();
        let request = result.request.expect("Copy produces one owned native request");
        assert_eq!((request.window, request.tab), (window, tab));
        let expected = session.observe_tab(tab, |app|
            crate::navigation::selection_url("missing.html#part", &app.base_location).unwrap()).unwrap();
        assert!(matches!(request.request.action(), PlatformAction::Copy(address) if *address == expected));
        assert!(!files.0.join("missing.html").exists());
        assert_eq!(session.tab_count(), 1);
        session.observe_tab(tab, |app| {
            assert_eq!(app.document.title, "Menu source");
            assert!(app.downloads.entries().is_empty());
        }).unwrap();
    }
}

#[test]
fn context_menu_new_tab_uses_saved_focus_and_preserves_source_document() {
    for native in [false, true] { for focus in NewTabFocus::ALL {
        let files = Files::new();
        let (mut session, mut ui, window, tab) = files.session(native);
        session.with_tab(tab, |app| {
            let mut data = app.profile.data().clone();
            data.settings.new_tab_focus = focus;
            app.profile.save(data).unwrap();
        }).unwrap();
        let point = point(&mut session, tab, "link");
        let context = menu(&mut ui, &mut session, window, point).unwrap();
        ui.run_context_menu(&mut session, context, ContextCommand::OpenNewTab).unwrap();
        if native {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while session.tab_count() == 1 {
                assert!(std::time::Instant::now() < deadline);
                session.poll(32).unwrap();
                ui.poll_native_anchor(&mut session, window).unwrap();
                std::thread::yield_now();
            }
        }
        assert_eq!(session.tab_count(), 2);
        let new_tab = *session.window_tabs(window).unwrap().last().unwrap();
        assert_eq!(session.active(window).unwrap(), Some(if focus == NewTabFocus::Foreground { new_tab } else { tab }));
        session.with_tab(new_tab, |app| app.test_assert_loaded_link_title("Menu destination")).unwrap();
        session.observe_tab(tab, |app| assert_eq!(app.document.title, "Menu source")).unwrap();
    }}
}

#[test]
fn context_menu_page_commands_follow_real_history_and_original_source() {
    let files = Files::new();
    let (mut session, mut ui, window, tab) = files.session(true);
    let point = background(&session, tab);
    let context = menu(&mut ui, &mut session, window, point).unwrap();
    let entries = context.entries();
    assert!(entries.contains(&(ContextCommand::Page(PageCommand::Forward), "Forward", false)));
    assert!(!entries.iter().any(|(command, _, _)| *command == ContextCommand::Page(PageCommand::Stop)));
    assert!(ui.run_context_menu(&mut session, context, ContextCommand::OpenNewTab).unwrap().request.is_none());
    session.with_tab(tab, |app| { app.open(&files.0.join("next.html")); app.test_wait_for_native_page(); }).unwrap();
    choose_page(&mut ui, &mut session, window, tab, PageCommand::Back);
    session.observe_tab(tab, |app| assert_eq!(app.document.title, "Menu source")).unwrap();
    let point = background(&session, tab);
    let context = menu(&mut ui, &mut session, window, point).unwrap();
    assert!(context.entries().contains(&(ContextCommand::Page(PageCommand::Forward), "Forward", true)));
    ui.run_context_menu(&mut session, context, ContextCommand::Page(PageCommand::Forward)).unwrap();
    session.with_tab(tab, |app| app.test_assert_loaded_link_title("Menu destination")).unwrap();
    fs::write(files.0.join("next.html"), "<!doctype html><title>Reloaded menu page</title><p>Reloaded source</p>").unwrap();
    choose_page(&mut ui, &mut session, window, tab, PageCommand::Reload);
    session.observe_tab(tab, |app| assert_eq!(app.document.title, "Reloaded menu page")).unwrap();
    choose_page(&mut ui, &mut session, window, tab, PageCommand::ViewSource);
    session.observe_tab(tab, |app| {
        assert!(app.view == View::Source);
        assert!(app.document_source().contains("Reloaded source"));
    }).unwrap();
}

#[test]
fn context_menu_stale_page_and_link_commands_never_rebind_to_current_owner() {
    for link in [false, true] { for change in 0..4 {
        let files = Files::new();
        let (mut session, mut ui, window, tab) = files.session(false);
        let point = if link { point(&mut session, tab, "link") } else { background(&session, tab) };
        let context = menu(&mut ui, &mut session, window, point).unwrap();
        match change {
            0 => { session.with_tab(tab, |app| app.invalidate_platform_requests()).unwrap(); },
            1 => { ui.resize(&mut session, window, 940, 700).unwrap(); ui.resize(&mut session, window, 900, 700).unwrap(); },
            2 => { let other = ui.new_tab(&mut session, window).unwrap(); assert!(other.repaint);
                session.switch_tab(window, tab).unwrap(); },
            _ => { ui.invalidate_link_context(window); },
        }
        let command = if link { ContextCommand::CopyLinkAddress } else { ContextCommand::Page(PageCommand::ViewSource) };
        let result = ui.run_context_menu(&mut session, context, command).unwrap();
        assert!(result.request.is_none());
        session.observe_tab(tab, |app| assert!(app.view == View::Page)).unwrap();
    }}
}

#[test]
fn context_menu_form_controls_and_chrome_do_not_receive_page_menu() {
    let files = Files::new();
    let (mut session, mut ui, window, tab) = files.session(false);
    let button = point(&mut session, tab, "button");
    assert!(menu(&mut ui, &mut session, window, button).is_none());
    assert!(menu(&mut ui, &mut session, window, (10, STRIP_HEIGHT + 10)).is_none());
    let point = background(&session, tab);
    session.with_tab(tab, |app| app.show_settings()).unwrap();
    assert!(menu(&mut ui, &mut session, window, point).is_none());
}

#[test]
fn context_menu_stop_is_offered_only_for_loading_and_cancels_the_original_request() {
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
    struct HeldSite { address: std::net::SocketAddr, stop: Arc<AtomicBool>, worker: Option<std::thread::JoinHandle<()>> }
    impl HeldSite {
        fn new() -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            let worker = std::thread::spawn(move || {
                let mut peers = Vec::new();
                while !stopped.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => { assert!(peers.len() < 4); peers.push(stream); },
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {},
                        Err(error) => panic!("{error}"),
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            });
            Self { address, stop, worker: Some(worker) }
        }
    }
    impl Drop for HeldSite {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            self.worker.take().unwrap().join().unwrap();
        }
    }
    let site = HeldSite::new();
    let files = Files::new();
    let (mut session, mut ui, window, tab) = files.session(false);
    session.with_tab(tab, |app| app.open_address(&format!("http://{}/waiting", site.address))).unwrap();
    assert!(session.observe_tab(tab, |app| app.is_loading()).unwrap());
    let point = background(&session, tab);
    let context = menu(&mut ui, &mut session, window, point).unwrap();
    assert!(context.entries().contains(&(ContextCommand::Page(PageCommand::Stop), "Stop", true)));
    assert!(ui.run_context_menu(&mut session, context, ContextCommand::Page(PageCommand::Stop)).unwrap().repaint);
    session.observe_tab(tab, |app| {
        assert!(!app.is_loading());
        assert_eq!(app.document.title, "Menu source");
        assert_eq!(app.status, "Loading stopped.");
    }).unwrap();
    let context = menu(&mut ui, &mut session, window, point).unwrap();
    assert!(!context.entries().iter().any(|(command, _, _)| *command == ContextCommand::Page(PageCommand::Stop)));
    assert!(!ui.run_context_menu(&mut session, context, ContextCommand::Page(PageCommand::Stop)).unwrap().repaint);
}

#[test]
fn context_menu_preference_also_applies_to_modified_links_and_shift_reverses_it() {
    for button in [0, 1] { for shift in [false, true] {
        let files = Files::new();
        let (mut session, mut ui, window, tab) = files.session(false);
        session.with_tab(tab, |app| {
            let mut data = app.profile.data().clone();
            data.settings.new_tab_focus = NewTabFocus::Foreground;
            app.profile.save(data).unwrap();
        }).unwrap();
        let point = point(&mut session, tab, "link");
        ui.link_pointer_down(&mut session, window, point.0, point.1, button, shift).unwrap();
        ui.link_pointer_up(&mut session, window, point.0, point.1,
            AnchorMouseInput { button, ctrl: button == 0, shift, ..AnchorMouseInput::default() }).unwrap();
        assert_eq!(session.tab_count(), 2);
        let new_tab = *session.window_tabs(window).unwrap().last().unwrap();
        assert_eq!(session.active(window).unwrap(), Some(if shift { tab } else { new_tab }));
    }}
}

#[test]
fn context_menu_pending_scroll_does_not_reclassify_visible_links_or_controls_as_background() {
    let files = Files::new();
    let source = files.0.join("source.html");
    let mut html = fs::read_to_string(&source).unwrap();
    html.push_str("<div style='height:1800px'>Scroll space</div>");
    fs::write(source, html).unwrap();
    let (mut session, mut ui, window, tab) = files.session(true);
    let link = point(&mut session, tab, "link");
    let control = point(&mut session, tab, "button");
    let blank = background(&session, tab);
    session.with_tab(tab, |app| {
        app.scroll_by(100);
        assert_eq!(app.scroll, 100);
        assert_eq!(app.native_page_frame().unwrap().scroll, 0);
        assert!(app.native_input_frame().is_none());
    }).unwrap();
    assert!(menu(&mut ui, &mut session, window, link).is_none());
    assert!(menu(&mut ui, &mut session, window, control).is_none());
    assert!(matches!(menu(&mut ui, &mut session, window, blank), Some(ContextMenu::Page(_))),
        "Browser page commands stay available over displayed background during page work");
}

#[test]
fn context_menu_closed_tab_completion_is_a_noop_even_for_new_tab_preference_lookup() {
    let files = Files::new();
    let (mut session, mut ui, window, tab) = files.session(false);
    let point = point(&mut session, tab, "link");
    let context = menu(&mut ui, &mut session, window, point).unwrap();
    let replacement = session.new_tab(window).unwrap();
    session.close_tab(tab).unwrap();
    let result = ui.run_context_menu(&mut session, context, ContextCommand::OpenNewTab).unwrap();
    assert!(!result.repaint && result.request.is_none());
    assert_eq!(session.tab_count(), 1);
    assert_eq!(session.active(window).unwrap(), Some(replacement));
}

#[test]
fn context_menu_and_modified_links_use_latest_preference_saved_in_another_window() {
    for context_menu in [false, true] {
        let files = Files::new();
        let (mut session, mut ui, window, tab) = files.session(false);
        let (other_window, other_tab) = session.new_window(900, 668).unwrap();
        ui.resize(&mut session, other_window, 900, 700).unwrap();
        session.with_tab(other_tab, |app| {
            let mut data = app.profile.data().clone();
            data.settings.new_tab_focus = NewTabFocus::Foreground;
            app.profile.save(data).unwrap();
        }).unwrap();
        assert_eq!(session.observe_tab(tab, |app| app.profile.data().settings.new_tab_focus).unwrap(),
            NewTabFocus::Background, "Source App deliberately retains an older read snapshot");
        let point = point(&mut session, tab, "link");
        if context_menu {
            let context = menu(&mut ui, &mut session, window, point).unwrap();
            ui.run_context_menu(&mut session, context, ContextCommand::OpenNewTab).unwrap();
        } else {
            ui.link_pointer_down(&mut session, window, point.0, point.1, 1, false).unwrap();
            ui.link_pointer_up(&mut session, window, point.0, point.1,
                AnchorMouseInput { button: 1, ..AnchorMouseInput::default() }).unwrap();
        }
        assert_eq!(session.window_tabs(window).unwrap().len(), 2);
        assert_ne!(session.active(window).unwrap(), Some(tab));
    }
}
