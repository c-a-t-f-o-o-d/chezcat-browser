//! Native lifetime controls use only new hidden HWNDs on a dedicated UI thread.
//! No OS input, owner windows, clipboard or live sites.
use super::*;
use std::fs;
use std::sync::Mutex;
static SERIAL: Mutex<()> = Mutex::new(());
#[link(name = "user32")]
extern "system" {
    fn IsWindow(hwnd: Handle) -> i32;
    fn SetKeyboardState(state: *const u8) -> i32;
}
struct Shell {
    instance: Handle,
    initial: WindowId,
    hwnd: Handle,
}
impl Shell {
    unsafe fn new(app: App) -> Self {
        let instance = GetModuleHandleW(null());
        assert!(!instance.is_null());
        let name = wide(CLASS);
        let class = WindowClass {
            style: 3,
            procedure: Some(procedure),
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu_name: null(),
            class_name: name.as_ptr(),
        };
        assert_ne!(
            RegisterClassW(&class),
            0,
            "{}",
            std::io::Error::last_os_error()
        );
        inspector_window::register(instance, null_mut()).unwrap();
        let session = Session::adopt(Box::new(app), Limits::default())
            .map_err(|(_, e)| e)
            .unwrap();
        let initial = session.window_ids().next().unwrap();
        NATIVE.with(|s| *s.borrow_mut() = Some(Registry::new(40).unwrap()));
        BROWSER.with(|s| {
            *s.borrow_mut() = Some(Browser {
                startup: None,
                session,
                ui: SessionUi::new(),
                instance: instance as usize,
                large: 0,
                small: 0,
                finalizing: false,
                final_error: None,
                show_auxiliary: false,
                scheduler_failed: false,
            })
        });
        TEST_REENTRY_BUSY.with(|s| s.set(false));
        let hwnd = create_main(initial, false).unwrap();
        assert_eq!(IsWindow(hwnd), 1);
        Self {
            instance,
            initial,
            hwnd,
        }
    }
    fn origin(&self) -> InputOwner {
        owner_for(unsafe { binding(self.hwnd) }.unwrap()).unwrap()
    }
}
impl Drop for Shell {
    fn drop(&mut self) {
        unsafe {
            let routes = registry(|r| r.close_all()).unwrap_or_default();
            for route in routes {
                destroy_route(route);
            }
            let _ = shutdown_attempt();
            inspector_window::unregister(self.instance);
            let name = wide(CLASS);
            UnregisterClassW(name.as_ptr(), self.instance);
            BROWSER.with(|s| s.borrow_mut().take());
            NATIVE.with(|s| s.borrow_mut().take());
            INPUT.with(|s| *s.borrow_mut() = InputRoutes::new());
            // The dedicated UI thread exits after this fixture. An unrestricted
            // queue drain can repeatedly retrieve an unvalidated WM_PAINT.
        }
    }
}
unsafe fn has_quit(remove: bool) -> bool {
    let mut message: Message = zeroed();
    PeekMessageW(&mut message, null_mut(), 0x12, 0x12, u32::from(remove)) != 0
}
/// The keys that this thread takes for held down. A new thread begins with the
/// ones of the real keyboard, and F6 would be another command with Ctrl.
unsafe fn hold_keys(keys: &[usize]) {
    let mut state = [0u8; 256];
    for &key in keys { state[key] = 0x80; }
    assert_ne!(SetKeyboardState(state.as_ptr()), 0);
}
fn ui_thread(body: impl FnOnce() + Send + 'static) {
    // Every body has a thread of its own, so one that failed leaves nothing to the next.
    let _serial = SERIAL.lock().unwrap_or_else(|failed| failed.into_inner());
    std::thread::spawn(move || {
        TEST_MODAL_ERRORS.with(|slot| *slot.borrow_mut() = Some(Vec::new()));
        unsafe { hold_keys(&[]); }
        body();
        let errors = TEST_MODAL_ERRORS.with(|slot| slot.borrow_mut().take().unwrap());
        assert!(errors.is_empty(), "Unexpected native modal errors: {errors:?}");
    }).join().unwrap();
}

#[test]
fn hidden_native_numeric_keys_reenter_close_and_retire_pinned_inspector_without_quitting_peer() {
    ui_thread(|| unsafe {
        let shell = Shell::new(App::new());
        let initial = shell.origin();
        let main = binding(shell.hwnd).unwrap();
        assert_eq!(GetWindowLongPtrW(shell.hwnd, -21) as usize, main.key);
        let request = with_tab(initial, |a| a.platform_request(PlatformAction::Paste)).unwrap();
        with_tab(initial, |a| a.detach_inspector()).unwrap();
        inspector_window::sync(shell.initial);
        let tools = inspector_routes(shell.initial)
            .into_iter()
            .find(|r| r.owner == Owner::Inspector(initial.window, initial.tab))
            .unwrap();
        assert_eq!(IsWindow(tools.hwnd as Handle), 1);
        let inspected = owner_for(tools).unwrap();
        assert!(inspected.inspector);
        let (other, tab) = mutate(|b| b.session.new_window(700, 500)).unwrap();
        let peer = create_main(other, false).unwrap();
        let peer_route = binding(peer).unwrap();
        assert_ne!(peer_route.key, main.key);
        let armed = records()
            .into_iter()
            .filter(|r| r.timer.is_some())
            .collect::<Vec<_>>();
        assert_eq!(
            armed.len(),
            1,
            "Only one browser scheduling timer may be armed."
        );
        let deadline = armed[0].timer;
        arm_scheduler();
        assert_eq!(
            registry(|r| r.get(armed[0].key)).flatten().unwrap().timer,
            deadline,
            "Ordinary activity postponed an already armed browser deadline."
        );
        // DestroyWindow synchronously reenters DESTROY/NCDESTROY. The production
        // callback records Browser/registry borrows still held at that boundary.
        SendMessageW(shell.hwnd, 0x0010, 0, 0);
        assert_eq!(IsWindow(shell.hwnd), 0);
        assert_eq!(IsWindow(tools.hwnd as Handle), 0);
        assert_eq!(IsWindow(peer), 1);
        let armed = records()
            .into_iter()
            .filter(|r| r.timer.is_some())
            .collect::<Vec<_>>();
        assert_eq!(armed.len(), 1);
        assert_eq!(armed[0].owner, Owner::Main(other));
        assert!(binding(shell.hwnd).is_none());
        assert!(binding(tools.hwnd as Handle).is_none());
        assert!(with_tab(inspected, |_| panic!("Closed inspector reached an App.")).is_err());
        assert!(with_tab(initial, |a| a.complete_platform_request(
            request,
            PlatformCompletion::Paste("late".into())
        ))
        .is_err());
        assert!(!TEST_REENTRY_BUSY.with(|s| s.get()));
        assert!(!has_quit(false));
        assert_eq!(
            edit(|b| Ok((b.session.window_count(), b.session.active(other)?))).unwrap(),
            (1, Some(tab))
        );
        assert!(!native_matches(main));
        assert!(native_matches(peer_route));
    });
}

#[test]
fn hidden_password_expiry_survives_busy_owner_retirement_without_os_clipboard() {
    ui_thread(|| unsafe {
        let shell = Shell::new(App::new());
        let (other, _) = mutate(|b| b.session.new_window(700, 500)).unwrap();
        let peer = create_main(other, false).unwrap();
        password_clipboard::test_install_lease(shell.hwnd);
        password_clipboard::test_clear_result(Some(false));
        SendMessageW(shell.hwnd, 0x0010, 0, 0);
        assert_eq!(IsWindow(shell.hwnd), 0);
        assert_eq!(IsWindow(peer), 1);
        assert_eq!(password_clipboard::test_timer_host(), Some(peer as usize));
        password_clipboard::test_clear_result(Some(true));
        SendMessageW(peer, 0x0113, password_clipboard::EXPIRY_TIMER, 0);
        assert_eq!(password_clipboard::test_timer_host(), None);
        password_clipboard::test_clear_result(None);
    });
}

#[test]
fn hidden_native_translated_text_is_purged_before_tab_replacement() {
    ui_thread(|| unsafe {
        let shell = Shell::new(App::new());
        edit(|b| b.ui.frame(&b.session, shell.initial))
            .expect("A newly created native window must have a UI binding before input.");
        let first = shell.origin();
        let key = Message {
            window: shell.hwnd,
            message: 0x0100,
            wparam: 0x41,
            lparam: 0x001e0001,
            time: 17,
            point: Point { x: 0, y: 0 },
            private: 0,
        };
        dispatch_native(&key);
        let mut character: Message = zeroed();
        assert_ne!(
            PeekMessageW(&mut character, shell.hwnd, 0x0102, 0x0102, 0),
            0,
            "TranslateMessage did not post text for this private HWND."
        );
        assert_eq!(
            INPUT.with(|r| r.borrow().text(shell.hwnd as usize, character.lparam)),
            Some(first)
        );
        let next = mutate(|b| b.session.new_tab(shell.initial)).unwrap();
        assert_ne!(next, first.tab);
        assert_eq!(
            PeekMessageW(&mut character, shell.hwnd, 0x0102, 0x0102, 0),
            0,
            "Old translated text survived the logical tab switch."
        );
        assert!(INPUT
            .with(|r| r.borrow().text(shell.hwnd as usize, 0x001e0001))
            .is_none());
        dispatch_native(&key);
        assert_ne!(
            PeekMessageW(&mut character, shell.hwnd, 0x0102, 0x0102, 1),
            0
        );
        let origin = INPUT
            .with(|r| r.borrow().text(shell.hwnd as usize, character.lparam))
            .unwrap();
        assert_eq!(origin.tab, next);
        dispatch_native(&character);
        assert!(!TEST_REENTRY_BUSY.with(|s| s.get()));
        assert!(!has_quit(false));
    });
}

struct Fixture {
    root: PathBuf,
    file: PathBuf,
    permissions: Option<std::fs::Permissions>,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "chezcat-hidden-native-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        Self {
            file: root.join("history.txt"),
            root,
            permissions: None,
        }
    }
    fn readonly(&mut self) {
        let original = fs::metadata(&self.file).unwrap().permissions();
        let mut changed = original.clone();
        changed.set_readonly(true);
        fs::set_permissions(&self.file, changed).unwrap();
        self.permissions = Some(original);
    }
    fn writable(&mut self) {
        if let Some(p) = self.permissions.take() {
            fs::set_permissions(&self.file, p).unwrap();
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.writable();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn posted_desktop_startup_keeps_local_parser_images_ready_and_waits_without_blocking_the_window() {
    ui_thread(|| unsafe {
        let fixture = Fixture::new();
        let location = fixture.root.join("opened.html");
        fs::write(&location, "<title>pending</title><img id='photo' src='photo.ppm'><script>var photo=document.getElementById('photo');if(!photo.complete||photo.naturalWidth!==1)throw 'local image not assembled';window.onload=function(){document.title='local startup complete';};</script>").unwrap();
        fs::write(fixture.root.join("photo.ppm"), b"P3\n1 1\n255\n255 0 0\n").unwrap();
        let shell = Shell::new(App::new());
        let owner = shell.origin();
        edit(|b| {
            b.startup = Some(InitialTab { window: owner.window, tab: owner.tab,
                address: Some(location.into_os_string()), request: None,
                views: crate::desktop_startup::Views { source: false, resources: false, find: None, scroll: 0,
                    inspector: Some("console".into()), inspector_window: false, width: 600, height: 400, browser: None } });
            Ok(())
        }).unwrap();
        assert_ne!(PostMessageW(shell.hwnd, START_INITIAL_TAB, 0, 0), 0);
        assert!(observe_tab(owner, |a| !a.is_loading() && !a.native_page_active()).unwrap());
        let mut initial: Message = zeroed();
        assert_ne!(PeekMessageW(&mut initial, shell.hwnd, START_INITIAL_TAB, START_INITIAL_TAB, 1), 0);
        dispatch_native(&initial);
        assert!(observe_tab(owner, App::is_loading).unwrap());
        assert!(edit(|b| Ok(b.startup.as_ref().is_some_and(|i| i.request.is_some()))).unwrap());
        // The dispatch returned to the HWND queue before it consumed a single
        // document result or applied the command-line inspector selection.
        let route = binding(shell.hwnd).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(15);
        loop {
            poll(route);
            if edit(|b| Ok(b.startup.is_none())).unwrap()
                && observe_tab(owner, |a| a.document.title == "local startup complete").unwrap() { break; }
            assert!(Instant::now() < deadline, "{}", observe_tab(owner, |a| format!("{} | {}", a.document.title, a.status)).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(observe_tab(owner, |a| a.native_page_active() && !a.failed).unwrap());
    });
}
#[test]
fn hidden_native_final_close_pumps_messages_until_the_page_owner_retires() {
    ui_thread(|| unsafe {
        use crate::app::page_worker::Command;
        use std::{sync::mpsc::channel, time::Duration};

        let fixture = Fixture::new();
        let page = fixture.root.join("closing.html");
        fs::write(&page, "<title>Waiting to close</title><script>window.onunload=function(){};</script>").unwrap();
        let shell = Shell::new(App::new());
        let owner = shell.origin();
        let (entered, running) = channel();
        let (release, blocked) = channel();
        edit(|b| b.session.with_tab(owner.tab, |app| {
            app.open(&page);
            app.test_wait_for_native_page();
            let page_key = app.native_page_key().unwrap();
            app.try_native_page_command(Command::ObserveDocument(page_key, Box::new(move |_| {
                entered.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
            }))).map_err(|(reason, _)| format!("Observation refused: {reason:?}"))
        })).unwrap().unwrap();
        running.recv_timeout(Duration::from_secs(5)).unwrap();

        // Exercise finalization after admission with the old worker still busy.
        mutate(|b| b.session.close_window(shell.initial)).unwrap();
        close_native(shell.initial, true);
        assert_eq!(IsWindow(shell.hwnd), 1);
        assert!(binding(shell.hwnd).is_none());
        assert!(!has_quit(false));
        assert!(edit(|b| Ok(!b.session.shutdown_complete() && b.session.poll_closed_pages())).unwrap());
        assert!(observe_tab(owner, |_| ()).is_err());
        release.send(()).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while IsWindow(shell.hwnd) != 0 {
            let mut timer: Message = zeroed();
            if PeekMessageW(&mut timer, shell.hwnd, 0x0113, 0x0113, 1) != 0 {
                dispatch_native(&timer);
            }
            assert!(Instant::now() < deadline, "The closing timer did not finish finalization");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(has_quit(true));
        assert!(edit(|b| Ok(b.session.shutdown_complete())).unwrap());
    });
}

unsafe fn close_answer<const ACCEPTED: bool>(route: Binding, question: CloseQuestion) -> bool {
    assert!(attached(route));
    assert!(edit(|b| Ok(b.session.close_question_current(route.owner.window(), question))).unwrap());
    assert!(registry(|_| ()).is_some());
    ACCEPTED
}

#[test]
fn hidden_native_explicit_close_keeps_routes_until_beforeunload_is_accepted() {
    ui_thread(|| unsafe {
        let fixture = Fixture::new();
        let page = fixture.root.join("confirm-close.html");
        fs::write(&page, "<title>Close confirmation</title><script>window.onbeforeunload=function(){return 'confirm';};</script>").unwrap();
        let shell = Shell::new(App::new());
        let owner = shell.origin();
        with_tab(owner, |app| {
            app.open(&page);
            app.test_wait_for_native_page();
            app.key(0x41, false, false, false);
            app.test_wait_for_native_page();
        }).unwrap();
        TEST_CLOSE_CHOICE.with(|slot| slot.set(Some(close_answer::<false>)));
        SendMessageW(shell.hwnd, 0x0010, 0, 0);
        assert!(binding(shell.hwnd).is_some());
        let deadline = Instant::now() + std::time::Duration::from_secs(6);
        while edit(|b| Ok(b.session.has_requested_close(shell.initial))).unwrap() {
            SendMessageW(shell.hwnd, 0x0113, TIMER, 0);
            assert!(Instant::now() < deadline, "Close denial did not release the request.");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(TEST_CLOSE_CHOICE.with(|slot| slot.get().is_none()));
        assert!(observe_tab(owner, |app| app.title()).unwrap().contains("Close confirmation"));

        TEST_CLOSE_CHOICE.with(|slot| slot.set(Some(close_answer::<true>)));
        SendMessageW(shell.hwnd, 0x0010, 0, 0);
        let deadline = Instant::now() + std::time::Duration::from_secs(6);
        while IsWindow(shell.hwnd) != 0 {
            SendMessageW(shell.hwnd, 0x0113, TIMER, 0);
            assert!(Instant::now() < deadline, "Accepted close did not retire the native host.");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(TEST_CLOSE_CHOICE.with(|slot| slot.get().is_none()));
        assert!(observe_tab(owner, |_| ()).is_err());
    });
}

#[test]
fn hidden_native_final_history_failure_keeps_retry_host_and_posts_quit_only_after_success() {
    ui_thread(|| unsafe {
        let mut fixture = Fixture::new();
        let page = fixture.root.join("page.html");
        fs::write(&page, "<title>Native lifetime</title><p>offline</p>").unwrap();
        let mut store = crate::history::Store::open(fixture.file.clone()).unwrap();
        store
            .configure(
                crate::history::Policy {
                    enabled: true,
                    retention_days: None,
                    clear_on_exit: true,
                },
                now(),
            )
            .unwrap();
        let mut app = App::new();
        app.attach_browsing_history(store);
        app.open(&page);
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while app.is_loading() {
            assert!(Instant::now() < deadline, "Offline fixture did not commit.");
            app.poll_load();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            app.title().contains("Native lifetime"),
            "The committed App document was not the offline fixture."
        );
        let shell = Shell::new(app);
        assert_eq!(
            crate::history::Store::open(fixture.file.clone())
                .unwrap()
                .data()
                .entries
                .len(),
            1
        );
        let before = fs::read(&fixture.file).unwrap();
        fixture.readonly();
        TEST_HISTORY_CHOICE.with(|s| s.set(Some(2))); // test-owned Cancel; no modal UI.
        SendMessageW(shell.hwnd, 0x0010, 0, 0);
        assert_eq!(IsWindow(shell.hwnd), 1);
        assert!(binding(shell.hwnd).is_none());
        assert!(!has_quit(false));
        assert!(edit(|b| b.session.new_window(1, 1)).is_err());
        assert_eq!(fs::read(&fixture.file).unwrap(), before);
        assert!(edit(|b| Ok(b.finalizing && b.final_error.is_some())).unwrap());
        assert!(!TEST_REENTRY_BUSY.with(|s| s.get()));
        fixture.writable();
        SendMessageW(shell.hwnd, 0x0010, 0, 0);
        assert_eq!(IsWindow(shell.hwnd), 0);
        assert!(has_quit(true));
        assert!(crate::history::Store::open(fixture.file.clone())
            .unwrap()
            .data()
            .entries
            .is_empty());
        let after = fs::read(&fixture.file).unwrap();
        shutdown_attempt().unwrap();
        assert_eq!(fs::read(&fixture.file).unwrap(), after);
        assert!(!TEST_REENTRY_BUSY.with(|s| s.get()));
    });
}

// New original hidden-HWND link controls; every existing assertion above is retained.
#[path = "platform_session_link_tests.rs"]
mod links;

#[path = "platform_session_paint_tests.rs"]
mod paint;

#[path = "platform_session_wake_tests.rs"]
mod wake_order;
