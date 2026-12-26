//! A page whose script runtime cannot start stays readable and says so.
use super::*;
use std::time::{Duration, Instant};

const REFUSED: &str = "<html data-test-start-steps=20><title>Refused</title><body style='margin:20px'><p>Readable text</p><button id=b onclick=\"document.title='ran'\">Go</button><script>document.title='ran';</script></body></html>";
const WORKING: &str = "<title>Next</title><p>Text</p><script>document.title='Next ran';</script>";

struct File(PathBuf);
impl Drop for File {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

fn file(name: &str, source: &str) -> File {
    let file = File(std::env::temp_dir().join(format!("chezcat-start-{name}-{}.html", std::process::id())));
    std::fs::write(&file.0, source).unwrap();
    file
}

/// Runs what the window loop runs until the condition holds.
fn wait(app: &mut App, what: &str, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready(app) || app.native_page_busy() {
        assert!(Instant::now() < deadline, "{what}: {:?}, {}", app.document.title, app.status);
        app.poll_native_page();
        app.poll_load();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn open(app: &mut App, file: &File, title: &str) {
    app.open(&file.0);
    wait(app, title, |app| app.document.title == title && !app.is_loading());
    assert!(!app.failed, "{}", app.status);
}

fn stays_readable(app: &mut App) {
    assert_eq!(app.status, SCRIPTS_NOT_STARTED);
    // The text is painted, and the report gives the reason.
    let own;
    let canvas = match app.native_page_frame() { Some(frame) => &frame.canvas, None => { own = app.draw(); &own } };
    assert!(canvas.pixels.iter().any(|pixel| pixel & 0xffffff == 0x26364a));
    app.show_resources();
    wait(app, "the report", |app| app.script_activity().contains("Scripts could not start on this page"));
    assert!(app.script_activity().contains("Execution step limit reached (20 per job)"), "{}", app.script_activity());
    app.show_resources();
    wait(app, "the page", |_| true);
}

fn works(app: &mut App, file: &File) {
    open(app, file, "Next ran");
    assert_ne!(app.status, SCRIPTS_NOT_STARTED);
    assert!(!app.script_activity().contains("could not start"), "{}", app.script_activity());
}

#[test]
fn a_page_whose_scripts_cannot_start_stays_readable_and_the_next_page_runs() {
    let (refused, working) = (file("refused", REFUSED), file("working", WORKING));
    let mut app = App::new();
    app.set_javascript_enabled(true);
    open(&mut app, &refused, "Refused");
    assert!(app.scripting.is_none());
    stays_readable(&mut app);
    works(&mut app, &working);
}

/// The first frame can come before the end of the load, which has a status too.
#[test]
fn the_end_of_the_load_keeps_the_notice_of_scripts_that_could_not_start() {
    let refused = file("early-frame", REFUSED);
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let tab = session.active(session.window_ids().next().unwrap()).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.set_javascript_enabled(true);
        app.open(&refused.0);
        let hold = app.worker.as_ref().unwrap().hold_completion_for_test();
        wait(app, "the first frame", |app| app.document.title == "Refused"
            && app.native_page_frame().is_some_and(|frame| frame.start_failure.is_some()));
        assert!(app.is_loading());
        assert_eq!(app.status, SCRIPTS_NOT_STARTED);
        drop(hold);
        wait(app, "the end of the load", |app| !app.is_loading());
        stays_readable(app);
    }).unwrap();
}

#[test]
fn a_page_thread_whose_scripts_cannot_start_leaves_the_window_and_other_tabs_working() {
    let (refused, working) = (file("refused-tab", REFUSED), file("working-tab", WORKING));
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let first = session.active(window).unwrap().unwrap();
    session.with_tab(first, |app| { app.set_javascript_enabled(true); works(app, &working); }).unwrap();
    let second = session.new_tab(window).unwrap();
    session.with_tab(second, |app| {
        app.set_javascript_enabled(true);
        open(app, &refused, "Refused");
        assert!(app.native_page_frame().unwrap().start_failure.is_some());
        stays_readable(app);
    }).unwrap();
    session.with_tab(first, |app| works(app, &working)).unwrap();
    // The same page thread takes the next page.
    session.with_tab(second, |app| works(app, &working)).unwrap();
}
