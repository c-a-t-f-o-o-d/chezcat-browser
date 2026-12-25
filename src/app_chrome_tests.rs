//! Browser-chrome input checks: real local navigation, cancellation and keyboard
//! ownership. These deliberately avoid network services and persistent profiles.
use super::chrome::ChromeAction;
use super::*;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "chezcat-chrome-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn file(&self, name: &str, markup: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, markup).unwrap();
        path
    }
    fn app(&self) -> App {
        let mut app = App::new();
        app.open(&self.file(
            "home.html",
            "<title>My home</title><h1>Home</h1><p>target target</p>",
        ));
        let mut data = app.profile.data().clone();
        data.settings.home = Some(app.location.display());
        app.profile.save(data).unwrap();
        app
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn center(app: &App, action: ChromeAction) -> (i32, i32) {
    let (x, y, w, h) = app.chrome_rect(action).expect("visible chrome action");
    (x + w / 2, y + h / 2)
}
fn click(app: &mut App, action: ChromeAction) -> PlatformAction {
    let (x, y) = center(app, action);
    assert!(matches!(
        app.pointer_down(x, y, false),
        PlatformAction::None
    ));
    // WM_PAINT refreshes the known client size between press and release.
    // Repainting at the same size must preserve the pressed button.
    app.resize(app.width, app.height);
    let _paint = app.draw();
    app.pointer_up(x, y)
}
fn shot(app: &App, name: &str) {
    let Some(folder) = std::env::var_os("CHEZCAT_CHROME_SHOTS") else {
        return;
    };
    let folder = PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut output = std::io::BufWriter::new(std::fs::File::create(folder.join(name)).unwrap());
    let canvas = app.draw();
    write!(output, "P6\n{} {}\n255\n", canvas.width, canvas.height).unwrap();
    for pixel in canvas.pixels {
        output
            .write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])
            .unwrap();
    }
}

fn reload_pixels(app: &App) -> Vec<u32> {
    let (x, y, width, height) = app.chrome_rect(ChromeAction::Reload).unwrap();
    let canvas = app.draw();
    (y..y + height).flat_map(|row| {
        let start = row as usize * canvas.width + x as usize;
        canvas.pixels[start..start + width as usize].iter().copied()
    }).collect()
}

fn hold_native_page(app: &mut App) -> std::sync::mpsc::Sender<()> {
    use std::sync::mpsc;
    use std::time::Duration;
    let page_key = app.native_page_key().unwrap();
    let (entered, running) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    app.try_native_page_command(page_worker::Command::ObserveDocument(page_key, Box::new(move |_| {
        entered.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
    }))).map_err(|(reason, _)| reason).unwrap();
    running.recv_timeout(Duration::from_secs(10)).unwrap();
    release
}

#[test]
fn navigation_loading_ignores_completed_page_clicks_timers_and_reflow() {
    use std::time::{Duration, Instant};
    for scripting in [false, true] {
        let fixture = Fixture::new();
        let path = fixture.file("idle.html", concat!(
            "<!doctype html><title>Ready</title><p>Plain text</p>",
            "<button id=timer type=button>Start timer</button>",
            "<script>document.getElementById('timer').onclick=function(){",
            "setTimeout(function(){document.title='Timer complete';},0);};</script>"
        ));
        let mut initial = App::new();
        initial.scripts_enabled = scripting;
        let mut session = session::Session::adopt(Box::new(initial), session::Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(640, 400);
            app.open(&path);
            app.test_wait_for_native_page();
            assert!(!app.is_navigation_loading());
            let refresh = reload_pixels(app);
            let run = app.native_page_frame().unwrap().viewport.runs.iter()
                .find(|run| run.text.contains("Plain")).unwrap();
            let point = (run.x + 2, app.content_top() + run.y + 2);
            let release = hold_native_page(app);
            app.pointer_down(point.0, point.1, false);
            app.pointer_up(point.0, point.1);
            assert!(app.is_loading(), "the document owner is deliberately occupied");
            assert!(!app.is_navigation_loading(), "ordinary input must keep Refresh");
            assert_eq!(reload_pixels(app), refresh);
            release.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                app.poll_load();
                app.poll_page_timer();
                assert!(!app.is_navigation_loading(), "plain-text input is not a navigation");
                if !app.is_loading() { break; }
                assert!(Instant::now() < deadline,
                    "Plain-text input did not settle: scripting={scripting}, title={:?}, status={:?}",
                    app.document.title, app.status);
                std::thread::yield_now();
            }
            app.pointer_down(580, app.content_top() + 180, false);
            app.pointer_up(580, app.content_top() + 180);
            assert!(!app.is_navigation_loading(), "whitespace input must keep Refresh");
            app.test_wait_for_native_page();
            if scripting {
                // General background input currently has no author click
                // dispatch. Use the real control path to start an author timer.
                let frame = app.native_page_frame().unwrap();
                let button = frame.viewport.controls.first().unwrap();
                let point = (button.x + button.width / 2,
                    app.content_top() + button.y + button.height / 2 - frame.scroll);
                app.pointer_down(point.0, point.1, false);
                app.pointer_up(point.0, point.1);
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    assert!(!app.is_navigation_loading(), "button and timer work must keep Refresh");
                    app.poll_load();
                    app.poll_page_timer();
                    if !app.is_loading() && app.document.title == "Timer complete" { break; }
                    assert!(Instant::now() < deadline,
                        "Button timer did not finish: title={:?}, loading={}, ready={:?}, status={:?}",
                        app.document.title, app.is_loading(),
                        app.native_page_frame().and_then(|frame| frame.ready), app.status);
                    std::thread::yield_now();
                }
                assert!(!app.is_navigation_loading());
            }
            app.resize(700, 440);
            assert!(app.native_page_frame().is_none(), "the old frame no longer fits the viewport");
            assert!(!app.is_navigation_loading(), "reflow preserves document readiness");
            app.test_wait_for_native_page();
            assert!(!app.failed);
        }).unwrap();
    }
}

#[test]
fn navigation_loading_refreshes_busy_completed_page_and_stops_real_replacement() {
    let fixture = Fixture::new();
    let path = fixture.file("reload.html", "<!doctype html><title>Original</title><p>Original</p>");
    let next = fixture.file("next.html", "<!doctype html><title>Replacement</title><p>Next</p>");
    let mut session = session::Session::adopt(Box::new(App::new()), session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.open(&path);
        app.test_wait_for_native_page();
        let release = hold_native_page(app);
        fixture.file("reload.html", "<!doctype html><title>Reloaded</title><p>Reloaded</p>");
        assert!(app.is_loading() && !app.is_navigation_loading());
        click(app, ChromeAction::Reload);
        assert!(app.is_navigation_loading(), "Refresh starts a real navigation while the old worker is occupied");
        release.send(()).unwrap();
        app.test_wait_for_native_page();
        assert_eq!(app.document.title, "Reloaded", "Refresh must reload instead of canceling background work");
        assert!(!app.is_navigation_loading());

        let release = hold_native_page(app);
        app.open(&next);
        assert!(app.is_navigation_loading(), "the old completed frame cannot hide replacement navigation");
        click(app, ChromeAction::Reload);
        assert!(!app.is_navigation_loading(), "Stop cancels the actual pending replacement");
        release.send(()).unwrap();
        app.test_wait_for_native_page();
        assert_eq!(app.document.title, "Reloaded");
        assert!(app.pending.is_none());
        assert!(!app.native_navigation_pending());
    }).unwrap();
}

#[test]
fn toolbar_icons_navigate_and_refresh_the_displayed_local_document() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let original = app.location.display();
    let next = fixture.file("next.html", "<title>Second page</title><h1>Second</h1>");
    app.open(&next);
    assert_eq!(app.document.title, "Second page");

    click(&mut app, ChromeAction::Back);
    assert_eq!(app.location.display(), original);
    assert_eq!(app.document.title, "My home");
    click(&mut app, ChromeAction::Forward);
    assert_eq!(app.document.title, "Second page");
    assert!(!app.chrome_enabled(ChromeAction::Forward));

    // Model a Back navigation that has not committed yet. Forward must let
    // the user return to the still-displayed page while that load is pending.
    let previous = app.history_index - 1;
    app.pending = Some(Pending {
        id: app.next_request,
        location: app.history.borrow().entry(previous).unwrap().location.clone(),
        kind: NavigationKind::History(previous, Some(0)),
        mode: crate::http::FetchMode::Normal,
        request: app.history.borrow().entry(previous).unwrap().request.clone(),
        attachment_policy: None,
        committed: false,
        scroll_target: None,
    });
    assert!(app.chrome_enabled(ChromeAction::Forward));
    click(&mut app, ChromeAction::Forward);
    assert!(app.pending.is_none());
    assert_eq!(app.document.title, "Second page");
    assert!(!app.chrome_enabled(ChromeAction::Forward));

    fixture.file(
        "next.html",
        "<title>Updated on disk</title><h1>Updated</h1>",
    );
    let visits = app.history.len();
    click(&mut app, ChromeAction::Reload);
    assert_eq!(app.document.title, "Updated on disk");
    assert_eq!(
        app.history.len(),
        visits,
        "reload does not add a navigation"
    );
    click(&mut app, ChromeAction::Home);
    assert_eq!(app.location.display(), original);
    assert_eq!(app.document.title, "My home");
    assert_eq!(
        app.profile.data().settings.home.as_deref(),
        Some(original.as_str())
    );
}

#[test]
fn chrome_clicks_require_matching_release_and_cancel_without_navigation() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open(&fixture.file("next.html", "<title>Stay here</title>"));
    let location = app.location.display();
    let (x, y) = center(&app, ChromeAction::Home);
    app.pointer_down(x, y, false);
    assert_eq!(
        app.location.display(),
        location,
        "press alone must not navigate"
    );
    app.pointer_up(x, BAR_HEIGHT + 20);
    assert_eq!(
        app.location.display(),
        location,
        "release outside cancels the action"
    );

    app.pointer_down(x, y, false);
    app.pointer_cancel();
    app.pointer_up(x, y);
    assert_eq!(
        app.location.display(),
        location,
        "capture loss cancels the action"
    );

    app.pointer_down(x, y, false);
    let other = center(&app, ChromeAction::Reload);
    app.pointer_up(other.0, other.1);
    assert_eq!(app.document.title, "Stay here");
    assert_eq!(app.location.display(), location);

    click(&mut app, ChromeAction::Menu);
    let (x, y) = center(&app, ChromeAction::MenuItem(0));
    assert!(matches!(
        app.pointer_down(x, y, false),
        PlatformAction::None
    ));
    assert!(app.menu, "the menu remains open while a row is pressed");
    assert!(matches!(app.pointer_up(x, y), PlatformAction::OpenFile));
    assert!(!app.menu);
}

#[test]
fn compact_menu_scrolls_without_scrolling_the_page_and_reaches_history() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.resize(420, 260);
    click(&mut app, ChromeAction::Menu);
    assert!(app.menu);
    assert!(app.chrome_rect(ChromeAction::MenuItem(12)).is_none());
    let page_scroll = app.scroll;
    shot(&app, "menu-small-top.ppm");
    for _ in 0..13 {
        if app.chrome_rect(ChromeAction::MenuItem(12)).is_some() {
            break;
        }
        app.wheel(-120, false);
    }
    assert_eq!(
        app.scroll, page_scroll,
        "wheel input belongs to the open menu"
    );
    assert!(app.chrome_rect(ChromeAction::MenuItem(0)).is_none());
    let (_, y, _, h) = app.chrome_rect(ChromeAction::MenuItem(12)).unwrap();
    assert!(y >= BAR_HEIGHT && y + h <= app.height - FOOT_HEIGHT);
    shot(&app, "menu-small-bottom.ppm");
    click(&mut app, ChromeAction::MenuItem(12));
    assert!(!app.menu);
    assert!(app.browser_panel.is_some());
    shot(&app, "menu-small-history.ppm");

    // Pointer selection of the History menu row must reach the same History
    // screen as the existing Ctrl+H command, not merely open any native panel.
    let via_menu = app.draw().pixels;
    app.key(0x1b, false, false, false);
    app.key(0x48, true, false, false);
    assert!(
        app.draw().pixels == via_menu,
        "the History menu action must display the History panel"
    );
}

#[test]
fn grouped_menu_keeps_every_action_reachable_in_narrow_windows() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.resize(280, 260);
    app.key(0x46, false, false, true); // Alt+F
    let (left, _, width, _) = app.menu_geometry();
    assert!(left >= 0 && left + width <= app.width);

    let mut visited = std::collections::BTreeSet::new();
    for _ in 0..16 {
        let id = app.chrome.menu_selected.expect("keyboard selection");
        assert!(visited.insert(id), "each action appears once before wrapping");
        let action = ChromeAction::MenuItem(id);
        let (x, y, w, h) = app.chrome_rect(action).expect("selection stays visible");
        assert!(x >= 0 && x + w <= app.width);
        assert!(y >= BAR_HEIGHT && y + h <= app.height - FOOT_HEIGHT);
        assert_eq!(app.chrome_hit(x + w / 2, y + h / 2), Some(action));
        app.key(0x28, false, false, false); // Down
    }
    assert_eq!(visited, (0..16).collect());
    assert_eq!(app.chrome.menu_selected, Some(0));
    app.key(0x26, false, false, false); // Up wraps to About, beyond Passwords.
    assert_eq!(app.chrome.menu_selected, Some(14));
    app.key(0x21, false, false, false); // Page Up keeps the selection in view.
    assert!(app.chrome_rect(ChromeAction::MenuItem(app.chrome.menu_selected.unwrap())).is_some());
    app.key(0x22, false, false, false); // Page Down reaches the last group again.
    assert_eq!(app.chrome.menu_selected, Some(14));
    shot(&app, "menu-narrow-keyboard.ppm");
}

#[test]
fn toolbar_and_menu_keyboard_focus_own_their_keys() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open(&fixture.file("keys.html", "<title>Keys stay in chrome</title><input id=q value=unchanged><script>document.addEventListener('keydown',function(){document.title='Page key fired';});</script>"));
    app.key(0x4c, true, false, false); // Ctrl+L
    app.key(0x09, false, true, false); // Shift+Tab, to Home
    assert!(app.chrome.focus == Some(ChromeAction::Home));
    app.key(0x41, false, false, false); // Letter A belongs to the focused icon.
    assert_eq!(app.document.title, "Keys stay in chrome");
    app.key(0x20, false, false, false);
    assert_eq!(app.document.title, "My home");

    app.key(0x46, false, false, true); // Alt+F
    assert!(app.menu);
    app.key(0x23, false, false, false); // End
    assert_eq!(app.chrome.menu_selected, Some(14));
    assert!(app.chrome_rect(ChromeAction::MenuItem(14)).is_some());
    app.key(0x24, false, false, false); // Home
    assert_eq!(app.chrome.menu_selected, Some(0));
    assert!(matches!(
        app.key(0x0d, false, false, false),
        PlatformAction::OpenFile
    ));
    assert!(!app.menu);

    app.key(0x46, false, false, true);
    app.key(0x1b, false, false, false);
    assert!(!app.menu);
    assert!(app.chrome.focus == Some(ChromeAction::Menu));
    app.key(0x0d, false, false, false);
    assert!(app.menu, "keyboard focus can reopen the menu");
    shot(&app, "menu-keyboard.ppm");
    assert_eq!(app.document.title, "My home");
}

#[test]
fn hover_leave_and_disabled_navigation_do_not_capture_page_input() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let back = center(&app, ChromeAction::Back);
    // The initial about:home entry may precede the first opened local file;
    // reach its beginning before testing the disabled affordance.
    while app.chrome_enabled(ChromeAction::Back) {
        click(&mut app, ChromeAction::Back);
    }
    assert!(!app.wants_hand(back.0, back.1));
    let location = app.location.display();
    click(&mut app, ChromeAction::Back);
    assert_eq!(app.location.display(), location);
    assert!(!app.wants_hand(0, 0), "empty toolbar space is not a button");

    let home = center(&app, ChromeAction::Home);
    app.pointer_move(home.0, home.1, false);
    assert!(app.chrome.hover == Some(ChromeAction::Home));
    shot(&app, "toolbar-home-hover.ppm");
    assert!(app.pointer_leave());
    assert!(app.chrome.hover.is_none());
    assert!(app.hover.is_none());
    app.pointer_move(home.0, home.1, false);
    app.pointer_down(home.0, home.1, false);
    app.pointer_cancel();
    assert!(app.chrome.pressed.is_none());
    assert!(app.chrome.hover.is_none());

    // Native panels cover the find bar. Hidden find buttons must not expose
    // their hover/tooltip over the panel's own header controls.
    app.search("target");
    let hidden_find = center(&app, ChromeAction::FindClose);
    app.show_history();
    app.pointer_move(hidden_find.0, hidden_find.1, false);
    assert!(
        app.chrome.hover.is_none(),
        "covered find controls must not be hit"
    );
    app.key(0x1b, false, false, false);

    // Once focus returns to the address field, ordinary text editing keeps its
    // original meaning rather than triggering focused icon commands.
    app.key(0x4c, true, false, false);
    app.paste("https://example.test/a path");
    app.key(0x24, false, false, false);
    app.text_input('x');
    assert!(app.focus == Focus::Address);
    assert_eq!(app.address.text(), "xhttps://example.test/a path");
    assert_eq!(app.location.display(), location);
}

#[test]
fn replacing_a_long_address_by_clicking_shows_the_first_character_after_repaint() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.resize(480, 360);
    let location = app.location.display();
    let (left, width) = app.address_rect();
    assert!(location.chars().count() > ((width - 16) / 12) as usize);
    let (x, y) = (left + 30, 34);
    app.pointer_down(x, y, false);
    app.resize(app.width, app.height);
    let _paint = app.draw();
    app.pointer_up(x, y);
    assert!(app.focus == Focus::Address);
    assert_eq!(app.address.selected(), location);
    assert!(app.address.offset > 0, "selected long URL starts scrolled");

    let mut expected = String::new();
    for ch in "google.com".chars() {
        app.text_input(ch);
        expected.push(ch);
        // Match the normal Windows WM_CHAR -> repaint -> resize path.
        app.resize(app.width, app.height);
        let _paint = app.draw();
        if expected == "g" {
            shot(&app, "address-first-character.ppm");
        }
        assert_eq!(
            app.address.text(),
            expected,
            "typing preserves the actual address"
        );
        assert_eq!(
            app.address.offset, 0,
            "painting must not hide the first character"
        );
    }
    shot(&app, "address-replacement.ppm");
    assert_eq!(
        navigation::address(&app.address.text(), &app.location)
            .unwrap()
            .display(),
        "https://google.com/",
        "the complete visible hostname is the hostname navigation receives"
    );
    app.key(0x41, true, false, false);
    assert_eq!(app.address.selected(), "google.com");
    app.pointer_down(left + 8, y, false);
    app.resize(app.width, app.height);
    app.pointer_up(left + 8, y);
    assert_eq!(
        app.address.cursor, 0,
        "the visible start is also the editing start"
    );
    app.text_input('x');
    assert_eq!(app.address.text(), "xgoogle.com");
    assert_eq!(
        app.location.display(),
        location,
        "editing alone does not navigate"
    );
}

#[test]
fn address_zoom_steps_reset_limits_and_cancellation_preserve_the_page() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.resize(1100, 760);
    let location = app.location.clone();
    app.focus_address();
    app.address.set("https://example.test/unsubmitted");
    for _ in 0..3 { click(&mut app, ChromeAction::ZoomIn); }
    assert!((app.zoom - 1.3).abs() < 0.0001);
    assert_eq!(app.location, location);
    assert_eq!(app.address.text(), "https://example.test/unsubmitted");
    shot(&app, "address-zoom-130.ppm");
    click(&mut app, ChromeAction::ZoomOut);
    assert!((app.zoom - 1.2).abs() < 0.0001);
    click(&mut app, ChromeAction::ZoomReset);
    assert_eq!(app.zoom, 1.0);

    let plus = center(&app, ChromeAction::ZoomIn);
    let minus = center(&app, ChromeAction::ZoomOut);
    app.pointer_down(plus.0, plus.1, false);
    app.pointer_up(minus.0, minus.1);
    assert_eq!(app.zoom, 1.0, "release on another button cancels");
    app.pointer_down(plus.0, plus.1, false);
    app.resize(1050, 760);
    app.pointer_up(plus.0, plus.1);
    assert_eq!(app.zoom, 1.0, "resize retires the captured control");
    let plus = center(&app, ChromeAction::ZoomIn);
    app.pointer_down(plus.0, plus.1, false);
    app.pointer_cancel();
    app.pointer_up(plus.0, plus.1);
    assert_eq!(app.zoom, 1.0, "capture cancellation does not zoom");

    app.set_zoom(f32::MAX);
    assert_eq!(app.zoom, 3.0);
    assert!(!app.chrome_enabled(ChromeAction::ZoomIn));
    click(&mut app, ChromeAction::ZoomIn);
    assert_eq!(app.zoom, 3.0);
    app.set_zoom(-f32::MAX);
    assert_eq!(app.zoom, 0.5);
    assert!(!app.chrome_enabled(ChromeAction::ZoomOut));
    click(&mut app, ChromeAction::ZoomOut);
    assert_eq!(app.zoom, 0.5);
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        app.set_zoom(invalid);
        assert_eq!(app.zoom, 0.5, "nonfinite input is refused");
    }
    let mut data = app.profile.data().clone();
    data.settings.default_zoom = 125;
    app.profile.save(data).unwrap();
    click(&mut app, ChromeAction::ZoomReset);
    assert_eq!(app.zoom, 1.25);
    app.key(0xbb, true, false, false);
    assert!((app.zoom - 1.35).abs() < 0.0001);
    app.key(0xbd, true, false, false);
    assert_eq!(app.zoom, 1.25);
    assert_eq!(app.location, location);
}

#[test]
fn responsive_address_controls_do_not_overlap_text_or_each_other() {
    use ChromeAction::*;
    let fixture = Fixture::new();
    let mut app = fixture.app();
    let actions = [Back, Forward, Reload, Home, ZoomOut, ZoomReset, ZoomIn, Bookmark, Downloads, Menu];
    for width in [1280, 1100, 800, 799, 680, 608, 607, 560, 559, 492, 491, 480, 420, 392, 391, 320, 210, 160, 100, 40, 32, 1] {
        app.resize(width, 480);
        let (text_x, text_width) = app.address_rect();
        let shell = app.address_shell_rect();
        if app.chrome_rect(ZoomIn).is_some() {
            assert!(text_width >= 192, "inline zoom must leave readable address text");
        }
        let mut boxes = Vec::new();
        for action in actions {
            if let Some((x, y, w, h)) = app.chrome_rect(action) {
                assert!(x >= 0 && x + w <= width && y >= 0 && y + h <= BAR_HEIGHT, "{width}: {action:?}");
                assert_eq!(app.chrome_hit(x + w / 2, y + h / 2), Some(action));
                assert!(text_width == 0 || x + w <= text_x || x >= text_x + text_width, "{width}: {action:?} covers editable address");
                for (other, left, right) in &boxes {
                    assert!(x + w <= *left || x >= *right, "{width}: {action:?} overlaps {other:?}");
                }
                boxes.push((action, x, x + w));
                if matches!(action, ZoomOut | ZoomReset | ZoomIn | Bookmark) {
                    assert!(x >= shell.0 && x + w <= shell.0 + shell.2);
                }
            }
        }
        assert!(app.chrome_rect(Menu).is_some(), "menu fallback remains visible");
        let _ = app.draw();
        app.open_menu(true);
        let _ = app.draw();
        app.key(0x1b, false, false, false);
        assert!(!app.menu);
    }
    app.resize(1100, 760);
    app.focus_address();
    app.key(0x09, false, false, false);
    assert_eq!(app.chrome.focus, Some(ZoomOut));
    app.key(0x09, false, false, false);
    assert_eq!(app.chrome.focus, Some(ZoomReset));
    app.key(0x09, false, false, false);
    assert_eq!(app.chrome.focus, Some(ZoomIn));
    app.key(0x09, false, false, false);
    assert_eq!(app.chrome.focus, Some(Bookmark));
    app.focus_chrome(ZoomIn);
    let zoom_before_resize = app.zoom;
    app.resize(320, 480);
    assert_eq!(app.chrome.focus, Some(Menu), "a hidden action transfers focus to the visible menu");
    app.key(0x0d, false, false, false);
    assert!(app.menu);
    assert_eq!(app.zoom, zoom_before_resize, "Enter must not activate the hidden zoom button");
    app.key(0x1b, false, false, false);
    app.focus_address();
    app.key(0x09, false, false, false);
    assert_eq!(app.chrome.focus, Some(Bookmark), "hidden zoom controls are skipped");
    shot(&app, "address-compact-320.ppm");
    app.resize(420, 480);
    shot(&app, "address-compact-420.ppm");
}

#[test]
fn cat_bookmark_star_tracks_the_displayed_page_and_keeps_existing_edit_action() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.resize(1100, 760);
    let original = app.location.clone();
    let mut data = app.profile.data().clone();
    data.settings.dark_mode = true;
    app.profile.save(data).unwrap();
    assert!(!app.current_bookmarked());
    shot(&app, "address-star-unsaved.ppm");
    click(&mut app, ChromeAction::Bookmark);
    assert!(app.browser_panel.is_some(), "empty star opens the bookmark editor");
    assert!(app.profile.data().bookmarks.is_empty(), "opening the editor alone does not save");
    app.key(0x1b, false, false, false);
    let mut data = app.profile.data().clone();
    data.bookmarks.push(crate::profile::Bookmark {
        title: "Saved home".into(), url: original.display(), folder: 0, order: 1,
    });
    app.profile.save(data).unwrap();
    assert!(app.current_bookmarked());
    app.focus_address();
    app.address.set("https://example.test/unsubmitted");
    assert!(app.current_bookmarked(), "the indicator follows the shown document, not edited text");
    app.focus = Focus::Page;
    app.chrome.hover = None;
    shot(&app, "address-star-saved.ppm");
    click(&mut app, ChromeAction::Bookmark);
    assert!(app.browser_panel.is_some(), "saved star opens the existing bookmark for editing");
    assert_eq!(app.profile.data().bookmarks.len(), 1);
    assert_eq!(app.location, original);
    app.key(0x1b, false, false, false);
    app.open(&fixture.file("unbookmarked.html", "<title>Another page</title><p>Another destination</p>"));
    assert!(!app.current_bookmarked());
    app.history_move(-1);
    assert!(app.current_bookmarked(), "back navigation restores saved-page state");
    let mut data = app.profile.data().clone();
    data.bookmarks.clear();
    app.profile.save(data).unwrap();
    assert!(!app.current_bookmarked());
}
