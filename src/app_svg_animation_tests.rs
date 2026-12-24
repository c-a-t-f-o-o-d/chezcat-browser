use super::super::session::{Limits, Session};
use super::*;
use std::sync::mpsc::{channel, Receiver};

const RED: u32 = 0xffff0000;

struct Folder(std::path::PathBuf);
impl Folder {
    fn page(name: &str, markup: &str) -> Self {
        let path = std::env::temp_dir().join(format!("chezcat-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("index.html"), markup).unwrap();
        std::fs::write(path.join("motion.gif"), include_bytes!("../pages/images/format-animated.gif")).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn page(body: &str, scripts: bool) -> App {
    let mut app = App::new();
    app.scripts_enabled = scripts;
    app.resize(800, 600);
    app.document = html::parse(&format!("<!DOCTYPE html><body style='margin:0'>{body}"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
fn node(app: &App, id: &str) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(id)).unwrap()
}
/// The first red column in the middle row of a drawing.
fn left(app: &App, id: &str) -> Option<usize> {
    let image = &app.images[&node(app, id)];
    let row = image.height / 2 * image.width;
    image.pixels[row..row + image.width].iter().position(|pixel| *pixel == RED)
}
fn started(app: &App, id: &str) -> Instant { app.page.drawings[&node(app, id)].started() }

const SLIDE: &str = "<svg id=slide width=100 height=20><rect width=10 height=20 fill=red><animate attributeName=x from=0 to=80 dur=8s fill=freeze /></rect></svg>";

#[test]
fn page_drawings_move_without_scripts_or_layout() {
    let mut app = page(SLIDE, false);
    let start = started(&app, "slide");
    let items = app.page.items.as_ptr();
    for (seconds, expected) in [(1., 10), (4., 40), (8., 80)] {
        assert!(app.next_page_timer().is_some());
        assert!(app.poll_svg_motions(start + Duration::from_secs_f64(seconds)));
        assert_eq!(left(&app, "slide"), Some(expected));
    }
    assert_eq!(app.page.items.as_ptr(), items);
    // It stays at the end and needs no more time.
    assert!(app.next_page_timer().is_none());
    assert!(!app.poll_svg_motions(start + Duration::from_secs(20)));
}

#[test]
fn page_animation_goes_on_after_a_layout() {
    let mut app = page(&format!("{SLIDE}<p id=text>Text</p>"), false);
    let start = started(&app, "slide");
    app.poll_svg_motions(start + Duration::from_secs(4));
    let shown = app.images[&node(&app, "slide")].clone();
    app.reflow();
    assert!(Arc::ptr_eq(&app.images[&node(&app, "slide")], &shown));
    // Changed content keeps the clock of the drawing.
    let bar = app.document.nodes.iter().position(|n| matches!(&n.kind, html::NodeKind::Element { tag, .. } if tag == "rect")).unwrap();
    if let html::NodeKind::Element { attrs, .. } = &mut app.document.nodes[bar].kind {
        attrs.iter_mut().find(|attr| attr.name.html_is("width")).unwrap().value = String::from("20").into();
    }
    app.reflow();
    assert_eq!(started(&app, "slide"), start);
    app.poll_svg_motions(start + Duration::from_secs(6));
    assert_eq!(left(&app, "slide"), Some(60));
}

#[test]
fn page_animation_waits_while_nobody_sees_it() {
    let mut app = page(&format!("<div style='height:900px'></div>{SLIDE}"), false);
    let start = started(&app, "slide");
    assert!(app.next_page_timer().is_none());
    assert!(!app.poll_svg_motions(start + Duration::from_secs(2)));
    app.set_scroll(600);
    assert!(app.next_page_timer().is_some());
    assert!(app.poll_svg_motions(start + Duration::from_secs(4)));
    assert_eq!(left(&app, "slide"), Some(40));
    app.view = View::Resources;
    assert!(app.next_page_timer().is_none());
}

#[test]
fn page_animation_reads_page_styles_references_and_buttons() {
    let mut app = page("<style>.a{fill:blue;color:red}</style>
        <svg id=paint width=100 height=20><rect class=a width=100 height=20><animate attributeName=fill to=red dur=4s fill=freeze /></rect></svg>
        <svg id=path width=100 height=20><path id=way d='M0 0H80'/><rect class=a width=10 height=20 style='fill:red'><animateMotion dur=4s><mpath href='#way'/></animateMotion></rect></svg>
        <button><svg id=icon width=20 height=20><rect width=20 height=20 fill=blue><set attributeName=fill to=red begin=1s /></rect></svg></button>
        <svg id=still width=20 height=20><rect width=20 height=20 fill=red /></svg>", false);
    let start = started(&app, "paint");
    app.poll_svg_motions(start + Duration::from_secs(2));
    assert_eq!(app.images[&node(&app, "paint")].pixels[0], 0xff800080);
    assert_eq!(left(&app, "path"), Some(40));
    app.poll_svg_motions(start + Duration::from_secs(5));
    assert_eq!(app.images[&node(&app, "paint")].pixels[0], RED);
    assert_eq!(app.images[&node(&app, "icon")].pixels[0], RED);
    assert!(app.svg_motions.has(node(&app, "icon")) && !app.svg_motions.has(node(&app, "still")));
}

#[test]
fn page_animation_that_is_too_much_stops_at_its_last_frame() {
    let mut app = page("<svg id=slide width=100 height=20><rect width=10 height=20 fill=red>
        <set id=a attributeName=x to=1 dur=.001s begin='0s;b.end' /><set id=b attributeName=x to=2 dur=.001s begin='a.end' /></rect></svg>", false);
    let start = started(&app, "slide");
    app.poll_svg_motions(start + Duration::from_secs(1));
    let shown = left(&app, "slide");
    assert!(shown.is_some());
    assert!(!app.poll_svg_motions(start + Duration::from_secs(1_000_000)));
    assert_eq!(left(&app, "slide"), shown);
    assert!(app.next_page_timer().is_none());
    assert!(app.events.iter().any(|event| event.contains("Inline SVG animation stopped")), "{:?}", app.events);
}

#[track_caller]
fn until(app: &mut App, wake: &Receiver<()>, probe: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.poll_load();
        app.poll_page_timer();
        if probe(app) { return; }
        assert!(Instant::now() < deadline, "The expected frame did not arrive: {} {:?}", app.status, app.events);
        let _ = wake.recv_timeout(Duration::from_millis(5));
    }
}

fn native(folder: &Folder, run: impl FnOnce(&mut App, &Receiver<()>)) {
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        let (sender, wake) = channel();
        app.set_load_wake(Arc::new(move || { let _ = sender.send(()); }));
        app.scripts_enabled = true;
        app.resize(640, 400);
        app.open(&folder.0.join("index.html"));
        until(app, &wake, |app| app.native_page_frame().is_some_and(|frame| frame.ready == Some("complete")));
        run(app, &wake);
    }).unwrap();
}
fn reds(app: &App) -> usize {
    app.native_page_frame().map_or(0, |frame| frame.canvas.pixels.iter().filter(|pixel| **pixel & 0xffffff == 0xff0000).count())
}

#[test]
fn window_repaints_only_the_moving_part_of_a_frame() {
    let folder = Folder::page("svg-motion", "<!DOCTYPE html><title>Motion</title><body style='margin:0'>
        <svg width=300 height=100 style='opacity:.999'><rect width=10 height=100 fill='#0000ff'/><rect width=20 height=100 fill='#f00'>
        <animate attributeName=width from=20 to=200 begin=.5s dur=.5s fill=freeze /></rect></svg>
        <div style='position:absolute;left:30px;top:20px;width:40px;height:20px;background:lime'>Over</div>
        <p>Other text</p>");
    native(&folder, |app, wake| {
        until(app, wake, |app| reds(app) > 0);
        let (before, revision) = (reds(app), app.native_page_frame().unwrap().revision);
        assert!(before <= 2000 && before > 1000, "{before}");
        until(app, wake, |app| app.next_svg_frame().is_none() && app.native_motion_due().is_none() && !app.native_page.motion.in_flight()
            && reds(app) > 15_000);
        // The same view of the page, with new pixels.
        let frame = app.native_page_frame().unwrap();
        assert_eq!(frame.revision, revision);
        let patched = frame.canvas.pixels.clone();
        app.request_native_presentation();
        until(app, wake, |app| app.native_page_frame().is_some_and(|frame| frame.revision > revision) && !app.native_page_busy());
        assert!(patched == app.native_page_frame().unwrap().canvas.pixels);
    });
}

const SPINNER: &str = "<!DOCTYPE html><title>Spinner</title><body style='margin:0'><svg width=200 height=50><rect width=20 height=50 fill='#f00'>
    <animate attributeName=width values='20;200;20' dur=.4s repeatCount=indefinite /></rect></svg><a id=next href='other.html'>Next</a>";

/// Wait for a repaint, and only when the browser asks to be woken for it.
#[track_caller]
fn moves(app: &mut App, wake: &Receiver<()>) {
    let first = reds(app);
    let deadline = Instant::now() + Duration::from_secs(20);
    while reds(app) == first {
        assert!(Instant::now() < deadline, "The picture stands still: {} {:?}", app.status, app.events);
        app.poll_load();
        match app.next_page_timer() {
            Some(due) if due <= Instant::now() => { app.poll_page_timer(); }
            Some(due) => { let _ = wake.recv_timeout(due - Instant::now().min(due)); }
            None => { wake.recv_timeout(Duration::from_secs(10)).expect("Neither a timer nor an answer is awaited."); }
        }
    }
}

#[test]
fn window_motion_waits_in_hidden_tabs_and_ends_with_stop() {
    let folder = Folder::page("motion-hidden", SPINNER);
    native(&folder, |app, wake| {
        for _ in 0..5 { moves(app, wake); }
        assert!(!app.is_loading());
        app.set_host_document_visibility(false);
        assert!(app.native_motion_due().is_none());
        until(app, wake, |app| !app.native_page.motion.in_flight() && !app.native_page_busy());
        let still = reds(app);
        for _ in 0..20 { app.poll_load(); app.poll_page_timer(); std::thread::sleep(Duration::from_millis(5)); }
        assert_eq!(reds(app), still);
        app.set_host_document_visibility(true);
        moves(app, wake);
        app.stop_native_page();
        assert!(app.native_motion_due().is_none());
    });
}

#[test]
fn window_motion_starts_again_on_the_next_page() {
    let folder = Folder::page("motion-next", SPINNER);
    std::fs::write(folder.0.join("other.html"), SPINNER.replace("Spinner", "Other")).unwrap();
    native(&folder, |app, wake| {
        moves(app, wake);
        until(app, wake, |app| app.native_page.motion.in_flight());
        app.open(&folder.0.join("other.html"));
        until(app, wake, |app| app.native_page_frame().is_some_and(|frame| frame.title == "Other" && frame.ready == Some("complete")));
        for _ in 0..5 { moves(app, wake); }
    });
}

#[test]
fn window_ignores_pixels_of_an_earlier_view() {
    let folder = Folder::page("motion-old", SPINNER);
    native(&folder, |app, wake| {
        until(app, wake, |app| app.native_page.motion.in_flight());
        let revision = app.native_page_frame().unwrap().revision;
        app.request_native_presentation();
        until(app, wake, |app| app.native_page_frame().is_some_and(|frame| frame.revision > revision));
        for _ in 0..5 { moves(app, wake); }
    });
}

#[test]
fn window_shows_the_frames_of_animated_images() {
    let folder = Folder::page("gif-motion", "<!DOCTYPE html><title>Motion</title><body style='margin:0'><img src=motion.gif width=160 height=96>");
    native(&folder, |app, wake| {
        until(app, wake, |app| !app.animations.is_empty() && !app.is_loading());
        let frame = app.native_page_frame().unwrap();
        let (first, revision) = (frame.canvas.pixels.clone(), frame.revision);
        until(app, wake, |app| app.native_page_frame().is_some_and(|frame| frame.revision == revision && frame.canvas.pixels != first));
        let node = *app.animations.keys().next().unwrap();
        // The window follows the picture that the browser selected.
        until(app, wake, |app| {
            let image = &app.images[&node];
            app.native_page_frame().is_some_and(|frame| {
                let at = app.content_top() as usize * frame.canvas.width;
                frame.canvas.pixels[at] & 0xffffff == image.pixels[0] & 0xffffff
            })
        });
        app.view = View::Source;
        assert!(app.native_motion_due().is_none());
    });
}
