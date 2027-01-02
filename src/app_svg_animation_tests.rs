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
fn started(app: &App, id: &str) -> Instant { app.page.drawings[&node(app, id)].clock().reaches(0.).unwrap() }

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
fn page_pointer_finds_moving_shapes_where_they_are_shown() {
    let mut app = page("<svg id=slide width=100 height=20 pointer-events=visiblePainted><rect id=bar width=10 height=20 fill=red>
        <animate attributeName=x from=0 to=80 dur=8s fill=freeze /></rect><g><rect id=way width=5 height=20><animateMotion path='M20 0H100' dur=8s /></rect></g></svg>", false);
    let (slide, bar, way) = (node(&app, "slide"), node(&app, "bar"), node(&app, "way"));
    let hits = |app: &App| [5, 22, 45, 62, 85].map(|x| app.page.drawings[&slide].at(x, 10).map(|(node, _)| node));
    let start = started(&app, "slide");
    assert_eq!(hits(&app), [Some(bar), Some(way), None, None, None]);
    app.poll_svg_motions(start + Duration::from_secs(4));
    assert_eq!(hits(&app), [None, None, Some(bar), Some(way), None]);
    // A new layout and time that nobody sees change nothing.
    app.reflow();
    assert_eq!(hits(&app), [None, None, Some(bar), Some(way), None]);
    app.view = View::Resources;
    app.poll_svg_motions(start + Duration::from_secs(8));
    assert_eq!(hits(&app), [None, None, Some(bar), Some(way), None]);
    app.view = View::Page;
    app.poll_svg_motions(start + Duration::from_secs(8));
    assert_eq!(hits(&app), [None, None, None, None, Some(bar)]);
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
    assert!(app.svg_motions.has((node(&app, "icon"), Layer::Image)) && !app.svg_motions.has((node(&app, "still"), Layer::Image)));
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
    assert!(app.events.iter().any(|event| event.contains("SVG animation stopped")), "{:?}", app.events);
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

const FILE: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='200' height='50'><rect width='20' height='50' fill='#f00'>
    <animate attributeName='width' values='20;200;20' dur='.4s' repeatCount='indefinite'/></rect></svg>";

/// The frames of a page whose pictures are files.
fn files_move(name: &str, body: &str) {
    let folder = Folder::page(name, &format!("<!DOCTYPE html><title>Files</title><body style='margin:0'>{body}<p>Text</p>"));
    std::fs::write(folder.0.join("wait.svg"), FILE).unwrap();
    native(&folder, |app, wake| {
        until(app, wake, |app| !app.is_loading() && !app.films().is_empty() && reds(app) > 0);
        let revision = app.native_page_frame().unwrap().revision;
        for _ in 0..5 { moves(app, wake); }
        assert_eq!(app.native_page_frame().unwrap().revision, revision, "{name} was laid out again");
        app.set_host_document_visibility(false);
        assert!(app.native_motion_due().is_none());
    });
}

#[test]
fn window_shows_moving_svg_files() {
    files_move("svg-file", "<img src=wait.svg>");
    files_move("svg-file-size", "<img src=wait.svg width=100 height=100 style='object-fit:cover'><img src=wait.svg>");
    files_move("svg-background", "<div style='width:300px;height:120px;background:url(wait.svg)'>Over</div>");
    files_move("svg-body", "<style>body{background:url(wait.svg) no-repeat}</style>");
    files_move("svg-control", "<style>button{width:90px;height:40px;background:url(wait.svg)}</style><button></button>");
}

#[test]
fn window_shows_the_frames_of_animated_backgrounds() {
    let folder = Folder::page("gif-background", "<!DOCTYPE html><title>Motion</title><body style='margin:0'><div style='width:200px;height:120px;background:url(motion.gif)'></div>");
    native(&folder, |app, wake| {
        until(app, wake, |app| !app.background_animations.is_empty() && !app.is_loading());
        let frame = app.native_page_frame().unwrap();
        let (first, revision) = (frame.canvas.pixels.clone(), frame.revision);
        until(app, wake, |app| app.native_page_frame().is_some_and(|frame| frame.revision == revision && frame.canvas.pixels != first));
    });
}

#[test]
fn page_files_move_and_follow_their_replacement() {
    let folder = Folder::page("svg-file-page", "<body style='margin:0'><img id=one src=wait.svg><img id=two src=wait.svg><div id=back style='width:200px;height:50px;background:url(wait.svg)'></div>");
    std::fs::write(folder.0.join("wait.svg"), FILE).unwrap();
    let mut app = App::new();
    app.scripts_enabled = false;
    app.resize(800, 600);
    app.open(&folder.0.join("index.html"));
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.backgrounds.is_empty() || app.animations.len() < 2 { app.poll_load(); assert!(Instant::now() < deadline); std::thread::sleep(Duration::from_millis(2)); }
    let films = app.films();
    let (one, two, back) = (node(&app, "one"), node(&app, "two"), node(&app, "back"));
    assert_eq!(films.len(), 3);
    // References to one file show the same time.
    let start = films[&(one, Layer::Image)].1;
    assert_eq!(films[&(two, Layer::Image)].1, start);
    app.poll_svg_motions(start + Duration::from_millis(100_100));
    let row = |bitmap: &Bitmap| bitmap.pixels[..200].iter().filter(|pixel| **pixel == RED).count();
    assert_eq!((row(&app.images[&one]), row(&app.images[&two])), (110, 110));
    assert_ne!(row(&app.backgrounds[&back]), 20);
    // Without images nothing is left to move.
    app.set_images_enabled(false);
    assert!(app.next_page_timer().is_none());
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
fn window_pointer_meets_moving_shapes_where_it_shows_them() {
    let folder = Folder::page("svg-targets", "<!doctype html><title>Page</title><style>body{margin:0}svg{display:block}</style>
        <svg width=100 height=20><a href=next><rect width=10 height=20 fill=red><animate attributeName=x from=0 to=80 dur=1s fill=freeze /></rect></a></svg>");
    native(&folder, |app, wake| {
        let revision = app.native_page_frame().unwrap().revision;
        until(app, wake, |app| app.next_svg_frame().is_none() && app.native_motion_due().is_none() && !app.native_page.motion.in_flight()
            && app.native_page_frame().is_some_and(|frame| frame.canvas.pixels[app.content_top() as usize * app.width as usize + 85] & 0xffffff == 0xff0000));
        let frame = app.native_page_frame().unwrap();
        assert_eq!(frame.revision, revision, "no new layout");
        assert_eq!([5, 45, 85].map(|x| frame.shown.link_at(x, 10)), [None, None, Some("next")]);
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

#[test]
fn page_important_rules_stay_above_animated_values() {
    let mut app = page("<style>.a{fill:lime!important}.b{fill:lime}.c{width:30px!important}#d{fill:bogus!important}</style>
        <svg id=drawing width=100 height=40><g fill=blue><rect class=a width=20 height=20><set attributeName=fill to=red /></rect>
        <rect class=b x=20 width=20 height=20><set attributeName=fill to=red /></rect>
        <rect x=40 width=20 height=20 style='fill:blue!important'><set attributeName=fill to=red /></rect>
        <rect id=d x=60 width=20 height=20><set attributeName=fill to=red /></rect>
        <rect class=c y=20 width=10 height=20 fill=red><animate attributeName=width from=60 to=60 dur=9s /></rect></g></svg>", false);
    let start = started(&app, "drawing");
    app.poll_svg_motions(start + Duration::from_secs(1));
    let image = &app.images[&node(&app, "drawing")];
    assert_eq!([10, 30, 50, 70].map(|x| image.pixels[10 * image.width + x]), [0xff00ff00, RED, 0xff0000ff, RED]);
    assert_eq!([29, 31].map(|x| image.pixels[30 * image.width + x]), [RED, 0]);
}

#[test]
fn window_shows_moving_pictures_in_drawings() {
    let folder = Folder::page("svg-picture-motion", "<!DOCTYPE html><title>Pictures</title><body style='margin:0'>
        <svg width=160 height=96><image href=motion.gif width=160 height=96 /></svg><svg id=still width=20 height=20><rect width=20 height=20 /></svg>");
    native(&folder, |app, wake| {
        let mut frames = std::collections::HashSet::new();
        for _ in 0..4 {
            let seen = frames.clone();
            let frame = |app: &App| app.native_page_frame().map(|frame| {
                let at = app.content_top() as usize * frame.canvas.width;
                frame.canvas.pixels[at..at + 60 * frame.canvas.width].to_vec()
            });
            until(app, wake, |app| frame(app).is_some_and(|pixels| !seen.contains(&pixels) && pixels.iter().any(|pixel| *pixel & 0xffffff != 0xffffff)));
            frames.insert(frame(app).unwrap());
        }
    });
}

#[test]
fn page_drawing_follows_a_begin_that_a_script_gives() {
    let mut app = page(&SLIDE.replace("dur=8s", "id=motion begin=indefinite dur=8s"), false);
    let start = started(&app, "slide");
    assert!(app.next_page_timer().is_none() && !app.poll_svg_motions(start + Duration::from_secs(3)));
    let motion = node(&app, "motion");
    app.document.svg_times.give(motion, false, 2.);
    app.reflow();
    assert_eq!(started(&app, "slide"), start);
    app.poll_svg_motions(start + Duration::from_secs(6));
    assert_eq!(left(&app, "slide"), Some(40));
    app.document.svg_times.give(motion, true, 7.);
    app.reflow();
    app.poll_svg_motions(start + Duration::from_secs(9));
    assert_eq!(left(&app, "slide"), Some(50));
    assert!(app.next_page_timer().is_none(), "the end of the interval is the last frame");
}

#[test]
fn page_drawing_stands_while_its_clock_is_paused() {
    let mut app = page(SLIDE, false);
    let (slide, now) = (node(&app, "slide"), Instant::now());
    let mut set = |time: f64, paused: bool| {
        let mut clock = crate::html::svg_time::Clock::new(now);
        clock.seek(time, now);
        clock.pause(paused, now);
        app.document.svg_times.set_clock(slide, clock);
        app.reflow();
        app.poll_svg_motions(now + Duration::from_secs(2));
        (left(&app, "slide"), app.next_page_timer().is_some())
    };
    assert_eq!(set(3., true), (Some(30), false));
    assert_eq!(set(5., true), (Some(50), false));
    assert_eq!(set(1., false), (Some(30), true));
}

#[test]
fn window_scripts_and_clicks_move_a_drawing() {
    let folder = Folder::page("svg-control", "<!DOCTYPE html><title>Control</title><body style='margin:0'>
        <label for=box><svg id=svg width=100 height=100><rect id=bar width=100 height=100 fill='#0000ff'>
        <set id=paint attributeName=fill to='#ff0000' begin='bar.click' dur=.3s /><set id=first attributeName=y to=0 begin=0s dur=.1s /></rect></svg></label><input id=box type=checkbox>
        <script>var log=[];['first','paint'].forEach(function(id){var set=document.getElementById(id);
            set.onbegin=function(){log.push(id+' begins');document.title=log.join(', ')};
            set.addEventListener('endEvent',function(){log.push(id+' ends');document.title=log.join(', ')})})</script>");
    native(&folder, |app, wake| {
        let title = |app: &App, wanted: &str| app.native_page_frame().is_some_and(|frame| frame.title == wanted);
        until(app, wake, |app| title(app, "first begins, first ends") && app.native_input_frame().is_some());
        assert_eq!(reds(app), 0);
        let (x, y) = (50, app.content_top() + 50);
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        until(app, wake, |app| title(app, "first begins, first ends, paint begins") && reds(app) == 10_000);
        until(app, wake, |app| title(app, "first begins, first ends, paint begins, paint ends") && reds(app) == 0);
    });
}

/// A drawing that one key makes red and another one blue again, and a field.
const KEYS: &str = "<svg id=svg width=100 height=100 style='display:block'><rect width=100 height=100 fill='#0000ff'>
    <set id=paint attributeName=fill to='#ff0000' begin='accessKey(r)' end='accessKey(b)' /></rect></svg><input id=field>";

fn type_key(app: &mut App, key: &str, ctrl: bool) {
    let key_code = key.to_ascii_uppercase().as_bytes()[0] as u32;
    for down in [true, false] { app.key_event(crate::scripting::KeyboardInput { down, key: key.into(), key_code, ctrl, ..Default::default() }); }
}

#[test]
fn page_keys_move_a_drawing_with_and_without_scripts() {
    for scripts in [false, true] {
        let mut app = page(KEYS, scripts);
        let blue = |app: &App| app.images[&node(app, "svg")].pixels[5050] & 0xffffff == 0x0000ff;
        let wait = |app: &mut App, wanted: bool| {
            let end = Instant::now() + Duration::from_secs(20);
            while blue(app) != wanted {
                assert!(Instant::now() < end, "scripts {scripts}, blue {wanted}");
                app.poll_svg_motions(Instant::now());
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        assert!(blue(&app));
        for (key, ctrl) in [("x", false), ("R", false), ("b", false)] {
            type_key(&mut app, key, ctrl);
            app.poll_svg_motions(Instant::now());
            assert!(blue(&app), "{key}");
        }
        type_key(&mut app, "r", false);
        wait(&mut app, false);
        type_key(&mut app, "b", false);
        wait(&mut app, true);
        // A key in a field of the browser is none of the page.
        app.focus_address();
        type_key(&mut app, "r", false);
        app.poll_svg_motions(Instant::now());
        assert!(blue(&app));
    }
}

#[test]
fn window_keys_move_a_drawing_wherever_the_focus_is() {
    let folder = Folder::page("svg-keys", &format!("<!DOCTYPE html><title>Keys</title><body style='margin:0'>{KEYS}
        <script>var log=[],field=document.getElementById('field'),paint=document.getElementById('paint');
            ['beginEvent','endEvent'].forEach(function(name){{paint.addEventListener(name,function(){{log.push(name);show()}})}});
            function show(){{document.title=log.join(', ')+': '+field.value}}field.oninput=show;
            field.addEventListener('keydown',function(event){{if(event.key=='b')event.preventDefault()}});field.focus();document.title='Ready'</script>"));
    native(&folder, |app, wake| {
        let title = |app: &App, wanted: &str| app.native_page_frame().is_some_and(|frame| frame.title == wanted);
        let letter = |app: &mut App, key: &str| {
            app.key_event(crate::scripting::KeyboardInput { down: true, key: key.into(), key_code: key.to_ascii_uppercase().as_bytes()[0] as u32, ..Default::default() });
            if let Some(translation) = app.take_native_translation() { for &unit in &translation.units { app.native_key_unit(translation.key, unit); } }
        };
        until(app, wake, |app| title(app, "Ready") && app.native_input_frame().is_some());
        assert_eq!(reds(app), 0);
        // The field takes the letter too.
        letter(app, "r");
        until(app, wake, |app| title(app, "beginEvent: r") && reds(app) == 10_000);
        // A page that prevents what the key does in the field does not stop it.
        letter(app, "b");
        until(app, wake, |app| title(app, "beginEvent, endEvent: r") && reds(app) == 0);
    });
}
