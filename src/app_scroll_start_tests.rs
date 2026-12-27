//! Pages and boxes that start at their right side or at their bottom, for the
//! wheel, for the focus and for scripts.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct Fixture(PathBuf);

impl Fixture {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("chezcat-scroll-start-{}-{}.html", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&path, source).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

/// Run a check in a window that keeps its page itself, and in one whose page
/// has a thread of its own.
fn in_both(source: &str, check: impl Fn(&mut App)) {
    let fixture = Fixture::new(source);
    let run = |app: &mut App| {
        app.scripts_enabled = true;
        app.resize(640, 480);
        app.open(&fixture.0);
        check(app);
    };
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, run).unwrap();
}

#[track_caller]
fn wait(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    let until = Instant::now() + Duration::from_secs(40);
    while !done(app) {
        assert!(Instant::now() < until, "{what}: {} {} {:?}", app.document.title, app.scroll_x, app.events);
        app.poll_load();
        if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn pixel(app: &mut App, x: i32, y: i32) -> u32 {
    let y = app.content_top() + y;
    let canvas = app.draw();
    canvas.pixels[y as usize * canvas.width + x as usize] & 0xff_ffff
}

#[test]
fn the_wheel_reaches_the_left_end_of_a_page_from_right_to_left() {
    // 1,400 px of colors in a window of 628 px: the first color is at the right.
    let page = "<!doctype html><html><head><title>Wide</title><style>body{margin:0}#row{display:flex;width:1400px}#row div{flex:none;width:200px;height:90px}</style></head>\
        <body dir=rtl><div id=row><div style='background:#112233'></div><div style='background:#223344'></div><div style='background:#334455'></div><div style='background:#445566'></div>\
        <div style='background:#556677'></div><div style='background:#667788'></div><div style='background:#778899'></div></div></body></html>";
    in_both(page, |app| {
        wait(app, "page", |app| app.document.title == "Wide" && !app.is_loading());
        let until = Instant::now() + Duration::from_secs(40);
        while pixel(app, 620, 40) != 0x112233 {
            assert!(Instant::now() < until, "first paint {:06x}", pixel(app, 620, 40));
            app.poll_load();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(app.scroll_x, 0);
        // There is nothing to the right of the start.
        app.wheel_with_target(-240, false, None, true);
        assert_eq!(app.scroll_x, 0);
        app.wheel_with_target(120, false, None, true);
        assert_eq!(app.scroll_x, -72);
        for _ in 0..20 { app.wheel_with_target(120, false, None, true); }
        assert_eq!(app.scroll_x, 628 - 1400);
        let until = Instant::now() + Duration::from_secs(40);
        while pixel(app, 3, 40) != 0x778899 {
            assert!(Instant::now() < until, "last color {:06x}", pixel(app, 3, 40));
            app.poll_load();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(pixel(app, 620, 40), 0x445566);
        // And all the way back.
        for _ in 0..20 { app.wheel_with_target(-120, false, None, true); }
        assert_eq!(app.scroll_x, 0);
    });
}

#[test]
fn scripts_count_from_the_start_of_a_box() {
    let page = r#"<!doctype html><html><head><title>Waiting</title><style>body{margin:0}
        .p{overflow:auto;width:100px;height:50px}.w{width:500px;height:20px}.f{display:flex}.f div{flex:none;width:100px;height:60px}</style></head><body dir=rtl>
        <div id=wide style="width:1400px;height:10px"></div>
        <div id=a class=p><div class=w id=inner></div></div>
        <div id=b class="p f" style="flex-direction:column-reverse;direction:ltr"><div></div><div></div><div id=last></div></div>
        <div id=c class="p f" style="flex-direction:row-reverse"><div></div><div></div><div></div></div>
        <script>
        // The last box is taller than its panel: its lower side comes into view.
        var out = [], a = document.getElementById('a'), b = document.getElementById('b'), c = document.getElementById('c'), root = document.documentElement;
        function at(x) { return x === 0 ? 0 : x; }
        out.push(a.scrollWidth, at(a.scrollLeft)); a.scrollLeft = -150; out.push(a.scrollLeft, document.getElementById('inner').getBoundingClientRect().right - a.getBoundingClientRect().right);
        a.scrollLeft = 70; out.push(at(a.scrollLeft)); a.scrollLeft = -9000; out.push(a.scrollLeft); a.scrollTo(-20, 0); a.scrollBy(-5, 0); out.push(a.scrollLeft);
        out.push('|', b.scrollHeight, at(b.scrollTop)); b.scrollTop = 40; out.push(at(b.scrollTop)); b.scrollTop = -9000; out.push(b.scrollTop);
        b.scrollTop = 0; document.getElementById('last').scrollIntoView({block: 'nearest', inline: 'nearest'}); out.push(b.scrollTop);
        out.push('|', c.scrollWidth, at(c.scrollLeft)); c.scrollLeft = 120; out.push(c.scrollLeft); c.scrollLeft = -5; out.push(at(c.scrollLeft));
        out.push('|', root.scrollWidth, at(window.scrollX)); window.scrollTo(-300, 0); out.push(window.scrollX, root.scrollLeft); window.scrollTo(-9000, 0); out.push(window.scrollX);
        window.scrollTo(9000, 0); out.push(at(window.scrollX)); window.scrollTo(-64, 0);
        document.title = out.join(' ');
        </script></body></html>"#;
    let expected = "500 0 -150 150 0 -400 -25 | 180 0 0 -130 -120 | 300 0 120 0 | 1400 0 -300 -300 -772 0";
    in_both(page, |app| {
        wait(app, "script", |app| app.document.title.starts_with(|first: char| first.is_ascii_digit()));
        assert_eq!(app.document.title, expected);
        // The window follows the last offset that the script asked for.
        wait(app, "offset", |app| app.scroll_x == -64);
    });
}

#[test]
fn an_element_comes_into_view_at_the_start_of_its_box() {
    let page = r#"<!doctype html><html><head><title>Waiting</title><style>body{margin:0}
        .p{overflow:auto;width:100px;height:30px;white-space:nowrap}.w{position:relative;width:500px;height:20px}.t{position:absolute;left:200px;width:40px;height:20px}</style></head><body>
        <div class=p dir=ltr><div class=w><div class=t></div></div></div><div class=p dir=rtl><div class=w><div class=t></div></div></div>
        <script>
        var out = [];
        for (const box of document.querySelectorAll('.p')) for (const inline of ['start', 'center', 'end', 'nearest']) {
            box.scrollLeft = 0;
            var target = box.querySelector('.t'); target.scrollIntoView({block: 'nearest', inline: inline});
            out.push(target.getBoundingClientRect().left - box.getBoundingClientRect().left);
        }
        document.title = out.join(' ');
        </script></body></html>"#;
    in_both(page, |app| {
        wait(app, "script", |app| app.document.title.starts_with(|first: char| first.is_ascii_digit()));
        assert_eq!(app.document.title, "0 30 60 60 60 30 0 0");
    });
}

#[test]
fn the_wheel_and_the_focus_move_a_box_from_its_start() {
    let mut app = App::new();
    app.resize(640, 480);
    app.document = html::parse("<!doctype html><html><head><style>body{margin:0}.p{overflow:auto;width:100px;height:60px}</style></head><body>\
        <div id=a class=p dir=rtl><div style='width:500px;height:30px'><button id=far style='position:relative;right:400px;width:60px;height:20px'></button></div></div>\
        <div id=b class=p style='display:flex;flex-direction:column-reverse'><div style='flex:none;height:300px'></div></div></body></html>");
    app.forms = Forms::new(&app.document);
    app.reflow();
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(name)).unwrap();
    let (a, b, far, top) = (id(&app, "a"), id(&app, "b"), id(&app, "far"), app.content_top());
    app.wheel_with_target(120, false, Some((50, top + 10)), true);
    assert_eq!(app.page.nested_scrolls_x().get(&a), Some(&-72));
    app.wheel_with_target(-1200, false, Some((50, top + 10)), true);
    assert_eq!(app.page.nested_scrolls_x().get(&a), None);
    app.wheel_with_target(120, false, Some((50, top + 90)), false);
    assert_eq!((app.page.nested_scrolls().get(&b), app.scroll), (Some(&-72), 0));
    app.wheel_with_target(1200, false, Some((50, top + 90)), false);
    assert_eq!(app.page.nested_scrolls().get(&b), Some(&-240));
    // The button is 400 px to the left of the start.
    let changed = app.page.reveal_control_in_nested_scrollports(&app.document, far);
    let place = app.page.controls.iter().find(|control| control.node == far).unwrap();
    assert!(!changed.is_empty() && place.x >= 0 && place.x + place.width <= 100, "{changed:?} {}", place.x);
}
