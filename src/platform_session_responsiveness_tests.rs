//! A page callback marks its real execution interval. Only this test-owned HWND receives input.
use super::*;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const BEGIN: &str = "console.log: native-window-regression-begin";
const END: &str = "console.log: native-window-regression-end";
const KEY_DOWN: u32 = 0x0100;
const F6: usize = 0x75;

#[derive(Default)]
struct Interval {
    hwnd: usize,
    started: Option<Instant>,
    finished: Option<Instant>,
    address_focused: Option<Instant>,
    post_failed: bool,
}

static INTERVAL: Mutex<Option<Interval>> = Mutex::new(None);

fn observe_console(message: &str) {
    if message != BEGIN && message != END {
        return;
    }
    let mut slot = INTERVAL.lock().unwrap();
    let Some(interval) = slot.as_mut() else { return };
    if message == BEGIN && interval.started.is_none() {
        interval.started = Some(Instant::now());
        interval.post_failed = unsafe {
            PostMessageW(interval.hwnd as Handle, KEY_DOWN, F6, 0x00400001) == 0
        };
    } else if message == END {
        interval.finished = Some(Instant::now());
    }
}

struct Registration;
impl Registration {
    fn new(hwnd: Handle) -> Self {
        *INTERVAL.lock().unwrap() = Some(Interval { hwnd: hwnd as usize, ..Interval::default() });
        *crate::scripting::TEST_LOG_OBSERVER.lock().unwrap() = Some(observe_console);
        TEST_F6_DISPATCHED.with(|slot| slot.set(Some(key_dispatched)));
        Self
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        TEST_F6_DISPATCHED.with(|slot| slot.set(None));
        *crate::scripting::TEST_LOG_OBSERVER.lock().unwrap() = None;
        *INTERVAL.lock().unwrap() = None;
    }
}

#[link(name = "user32")]
extern "system" {
    fn MsgWaitForMultipleObjectsEx(
        count: u32, handles: *const Handle, timeout: u32, wake_mask: u32, flags: u32,
    ) -> u32;
}

unsafe fn pump_until(shell: &Shell, label: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !done() {
        assert!(Instant::now() < deadline, "Timed out waiting for {label}");
        arm_scheduler();
        let mut message: Message = zeroed();
        if PeekMessageW(&mut message, shell.hwnd, 0, 0, 1) == 0 {
            // Wait for queue activity with a watchdog. Timing assertions use actual page events.
            assert_ne!(MsgWaitForMultipleObjectsEx(0, null(), 100, 0x04ff, 4), u32::MAX);
            continue;
        }
        dispatch_native(&message);
    }
}

unsafe fn post_key(hwnd: Handle, key: usize, scan: isize) {
    assert_ne!(PostMessageW(hwnd, KEY_DOWN, key, scan), 0);
}

#[test]
fn keys_held_outside_of_a_test_do_not_change_its_commands() {
    ui_thread(|| unsafe {
        let files = LinkFiles::new("");
        let mut app = files.app();
        app.open(&files.0.join("target.html"));
        app.wait_for_load();
        let shell = Shell::new(app);
        let focused = || observe_tab(shell.origin(), |app| app.native_test_address_focused()).unwrap();
        let press = || SendMessageW(shell.hwnd, KEY_DOWN, F6, 0x00400001);
        hold_keys(&[0x11, 0xa2]);
        press();
        assert!(!focused());
        hold_keys(&[]);
        press();
        assert!(focused());
    });
}

#[test]
fn hidden_native_address_focus_precedes_bounded_timer_completion_and_back_recovers() {
    ui_thread(|| unsafe {
        let files = LinkFiles::new("");
        let path = files.0.join("target.html");
        let mut app = files.app();
        app.set_javascript_enabled(true);
        app.open(&path);
        app.wait_for_load();
        assert_eq!(app.document.title, "Native destination");
        let shell = Shell::new(app);
        let origin = shell.origin();
        let focused = || observe_tab(origin, |app| app.native_test_address_focused()).unwrap();

        // Same HWND, dispatch and page path. The initial destination contains no script.
        assert!(!focused());
        post_key(shell.hwnd, F6, 0x00400001);
        pump_until(&shell, "plain page address focus", focused);
        post_key(shell.hwnd, 0x1b, 0x00010001);
        pump_until(&shell, "plain page Escape", || !focused());

        fs::write(&path, r#"<!doctype html><title>Native timed page</title>
            <script>setTimeout(function() {
                console.log('native-window-regression-begin');
                var start = Date.now(), iterations = 0;
                while (Date.now() - start < 300 && iterations < 20000) { iterations++; }
                console.log('native-window-regression-end');
            }, 0);</script>"#).unwrap();
        let _registration = Registration::new(shell.hwnd);
        post_key(shell.hwnd, 0x74, 0x003f0001);
        pump_until(&shell, "page execution and actual address focus", || {
            let slot = INTERVAL.lock().unwrap();
            let interval = slot.as_ref().unwrap();
            assert!(!interval.post_failed, "Failed to queue F6 at page work start");
            interval.address_focused.is_some() && interval.finished.is_some()
        });
        let (start, focus, finish) = {
            let slot = INTERVAL.lock().unwrap();
            let interval = slot.as_ref().unwrap();
            (interval.started.unwrap(), interval.address_focused.unwrap(), interval.finished.unwrap())
        };
        eprintln!("Native address focus after {:?}; page callback ended after {:?}",
            focus.saturating_duration_since(start), finish.saturating_duration_since(start));

        post_key(shell.hwnd, 0x1b, 0x00010001);
        pump_until(&shell, "Escape after the workload", || !focused());
        post_key(shell.hwnd, 0xa6, 0x006a0001);
        pump_until(&shell, "Back to prior local page", || {
            observe_tab(origin, |app| app.document.title == "Native source").unwrap()
        });
        post_key(shell.hwnd, F6, 0x00400001);
        pump_until(&shell, "address input after navigation", focused);
        assert!(start <= focus && focus < finish,
            "F6 reached app focus after {:?}; the page callback finished after {:?}",
            focus.saturating_duration_since(start), finish.saturating_duration_since(start));
    });
}

fn key_dispatched(hwnd: Handle) {
    let Some(origin) = (unsafe { binding(hwnd) }).and_then(owner_for) else { return };
    if !observe_tab(origin, |app| app.native_test_address_focused()).unwrap_or(false) { return }
    let mut slot = INTERVAL.lock().unwrap();
    if let Some(interval) = slot.as_mut() {
        if interval.hwnd == hwnd as usize && interval.started.is_some() {
            interval.address_focused.get_or_insert_with(Instant::now);
        }
    }
}

#[path="platform_session_layout_responsiveness_tests.rs"]
mod layout_interval;
