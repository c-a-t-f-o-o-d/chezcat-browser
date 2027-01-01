//! What the modes without a window write for a page in its page process is
//! what they write for a page that the browser holds itself.
use super::*;
use std::time::Instant;

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("chezcat-headless-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn page(&self, text: &str) -> OsString {
        let path = self.0.join("page.html");
        std::fs::write(&path, text).unwrap();
        path.into_os_string()
    }
    fn read(&self, name: &str) -> Option<String> { std::fs::read(self.0.join(name)).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned()) }
    fn outputs(&self, wait: Duration) -> Outputs {
        Outputs { picture: Some(self.0.join("picture.ppm")), activity: Some(self.0.join("report.txt")), source: Some(self.0.join("source.html")), script: None, wait }
    }
}
impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn views() -> Views {
    Views { source: false, resources: false, find: None, scroll: 0, inspector: None, inspector_window: false, width: 640, height: 480, browser: None }
}

fn browser(there: bool) -> App {
    let mut app = App::new();
    app.resize(640, 480);
    if there { app.test_page_elsewhere(); }
    app
}

/// The report without what the clock says, and without how the page came into its tab.
fn lines(report: &str) -> Vec<String> {
    report.lines().filter(|line| !line.contains(" ms")).map(|line| {
        let words = line.split(' ').filter(|word| !["layout=", "navigation_queued=", "navigation_committed="].iter().any(|start| word.starts_with(start)));
        words.collect::<Vec<_>>().join(" ")
    }).collect()
}

const PAGE: &str = "<!doctype html><title>Before</title><style>p{color:#c81e3a}div{opacity:.5}</style>\
    <p>Some text with <a href=one.html>one</a> and <a href=two.html>another</a></p><div>half</div>\
    <script>var n=0;function step(){if(++n<4)setTimeout(step,20);else{document.title='After '+n;document.querySelector('p').style.background='#2f8f5b'}}step();throw new Error('from a script')</script>";

#[test]
fn the_outputs_for_a_page_elsewhere_are_those_of_a_page_in_the_browser() {
    let folder = Folder::new("same");
    // A sheet with too many declarations is left out, and the report says so.
    let address = folder.page(&format!("{PAGE}<style>body{{opacity:.9}}</style><style>i{{{}}}</style>", "height:1px;".repeat(4097)));
    let mut here = browser(false);
    here.open_argument(&address);
    here.wait_for_load();
    here.wait_for_script_timers(Duration::from_secs(20));
    let (report, source) = (lines(&here.activity_report_export()), here.document_source().to_owned());
    write_picture(&here.draw(), &folder.0.join("here.ppm")).unwrap();
    let picture = std::fs::read(folder.0.join("here.ppm")).unwrap();
    // The page has something for each part that only it knows.
    for part in ["Page title: After 4", "from a script", "Status: JavaScript subset: 1 script error(s).", "CSS: CSS node", "PAINT: root/body group opacity", "viewport_link_regions=2", "0 pending timer(s)"] {
        assert!(report.iter().any(|line| line.contains(part)), "{part}: {report:#?}");
    }
    for there in [false, true] {
        run(browser(there), Some(address.clone()), views(), folder.outputs(Duration::from_secs(20))).unwrap();
        assert_eq!(lines(&folder.read("report.txt").unwrap()), report, "elsewhere {there}");
        assert_eq!(folder.read("source.html").unwrap(), source);
        assert!(std::fs::read(folder.0.join("picture.ppm")).unwrap() == picture, "another picture, elsewhere {there}");
    }
}

#[test]
fn waiting_ends_when_the_page_has_nothing_left_to_do() {
    let folder = Folder::new("wait");
    // The steps change nothing that is shown, only the last one does.
    let steps = "<title>Before</title><script>var n=0;function step(){if(++n<6)setTimeout(step,40);else{document.title='After';throw new Error('late')}}step()</script>";
    let endless = "<title>Before</title><script>var n=0;setInterval(function(){n++},30)</script>";
    for there in [false, true] {
        let start = Instant::now();
        run(browser(there), Some(folder.page(steps)), views(), folder.outputs(Duration::from_secs(60))).unwrap();
        let report = folder.read("report.txt").unwrap();
        assert!(report.contains("Page title: After") && report.contains("Status: JavaScript subset: 1 script error(s)."), "elsewhere {there}");
        assert!(start.elapsed() < Duration::from_secs(40), "it waited for the whole time");
        let start = Instant::now();
        run(browser(there), Some(folder.page(endless)), views(), folder.outputs(Duration::from_millis(400))).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(400) && start.elapsed() < Duration::from_secs(30), "{:?}", start.elapsed());
    }
}

#[test]
fn a_page_is_drawn_without_its_first_root_and_without_any() {
    let folder = Folder::new("roots");
    let drawn = |markup: &str, there: bool| {
        run(browser(there), Some(folder.page(markup)), views(), folder.outputs(Duration::from_secs(20))).unwrap();
        (std::fs::read(folder.0.join("picture.ppm")).unwrap(), folder.read("report.txt").unwrap())
    };
    let written = "<!doctype html><html><head><title>New</title></head><body><p style='color:#c02040'>written</p></body></html>";
    let replaced = "<!doctype html><title>Old</title><style>p{color:#2040c0}</style><p>old<input value=x><script>onload=function(){\
        var root=document.createElement('html');root.innerHTML=\"<head><title>New</title></head><body><p style='color:#c02040'>written</p></body>\";document.replaceChild(root,document.documentElement)}</script>";
    let empty = "<!doctype html><title>Old</title><p>old<input value=x><script>onload=function(){document.documentElement.remove()}</script>";
    let back = "<!doctype html><title>New</title><p style='color:#c02040'>written</p><script>onload=function(){\
        var root=document.documentElement;document.querySelector('script').remove();root.remove();setTimeout(function(){document.append(root,document.createComment('end'))},0)}</script>";
    for there in [false, true] {
        let new = drawn(written, there).0;
        for markup in [replaced, back] {
            let (picture, report) = drawn(markup, there);
            assert!(report.contains("Page title: New") && !report.contains("script error"), "elsewhere {there}: {report}");
            assert!(picture == new, "another picture, elsewhere {there}: {markup}");
        }
        let (picture, report) = drawn(empty, there);
        assert!(!report.contains("Page title: Old") && !report.contains("script error"), "elsewhere {there}: {report}");
        assert!(picture != new && picture == drawn("<!doctype html><title></title>", there).0, "the page is not empty, elsewhere {there}");
        let box_root = "<!doctype html><title>Old</title><p>old<script>onload=function(){var root=document.createElement('div');\
            root.style.cssText='width:60px;height:40px;background:#c02040';document.replaceChild(root,document.documentElement)}</script>";
        let (picture, report) = drawn(box_root, there);
        assert!(!report.contains("script error"), "elsewhere {there}: {report}");
        // Each pixel has three bytes behind the head of the file.
        let pixels = &picture[picture.len() % 3..];
        assert!(pixels.chunks_exact(3).filter(|pixel| *pixel == [0xc0, 0x20, 0x40]).count() >= 60 * 40, "no box, elsewhere {there}");
    }
}

#[test]
fn options_change_the_picture_of_a_page_elsewhere() {
    let folder = Folder::new("views");
    let address = folder.page(&format!("{PAGE}{}", "<p>line".repeat(80)));
    let picture = |there: bool, views: Views| {
        run(browser(there), Some(address.clone()), views, folder.outputs(Duration::from_secs(20))).unwrap();
        std::fs::read(folder.0.join("picture.ppm")).unwrap()
    };
    let plain = picture(true, views());
    let choices: [fn() -> Views; 5] = [|| Views { source: true, ..views() }, || Views { scroll: 200, ..views() }, || Views { find: Some("line".into()), ..views() },
        || Views { inspector: Some("elements".into()), ..views() }, || Views { inspector: Some("elements".into()), inspector_window: true, ..views() }];
    for (at, choice) in choices.iter().enumerate() {
        let there = picture(true, choice());
        assert!(there != plain, "choice {at} changed nothing");
        // An App without a session holds the page itself.
        let mut here = browser(false);
        here.open_argument(&address);
        here.wait_for_load();
        here.wait_for_script_timers(Duration::from_secs(20));
        here.show_page_errors();
        let views = choice();
        let detached = views.inspector_window;
        views.apply(&mut here);
        here.wait_for_load();
        write_picture(&if detached { here.draw_inspector_window() } else { here.draw() }, &folder.0.join("here.ppm")).unwrap();
        assert!(there == std::fs::read(folder.0.join("here.ppm")).unwrap(), "choice {at} shows something else");
    }
}

#[test]
fn a_page_whose_process_ends_is_an_error_without_a_picture() {
    let folder = Folder::new("ends");
    // The page has more to do when its process ends. Without that, its last
    // frame is all that there is to write.
    let address = folder.page("<title>Before</title><script>setTimeout(function(){document.title='ends after this frame'},50);setInterval(function(){},10)</script>");
    let error = run(browser(true), Some(address), views(), folder.outputs(Duration::from_secs(20))).unwrap_err();
    assert!(error.contains("This page has ended unexpectedly."), "{error}");
    assert!(folder.read("report.txt").unwrap().contains(&error));
    assert!(folder.read("picture.ppm").is_none() && folder.read("source.html").is_none());
}

#[test]
fn a_page_that_is_not_there_is_an_error() {
    let folder = Folder::new("missing");
    let missing = folder.0.join("missing.html").into_os_string();
    for there in [false, true] {
        let error = run(browser(there), Some(missing.clone()), views(), folder.outputs(Duration::ZERO)).unwrap_err();
        assert!(!error.is_empty() && folder.read("picture.ppm").is_none(), "{error}");
    }
}

#[test]
fn timers_run_only_in_the_time_of_the_wait() {
    let folder = Folder::new("rest");
    // The first timer is due long before the page is painted.
    let address = folder.page("<title>0</title><p>text<script>var n=0;function step(){document.title=++n;setTimeout(step,1)}setTimeout(step,0);\
        onload=function(){document.querySelector('p').textContent='loaded'}</script>");
    for (wait, ran) in [(0, false), (300, true)] {
        run(browser(true), Some(address.clone()), views(), folder.outputs(Duration::from_millis(wait))).unwrap();
        let report = folder.read("report.txt").unwrap();
        assert_eq!(!report.contains("Page title: 0\n"), ran, "{wait} ms: {report}");
        assert!(folder.read("source.html").unwrap().contains("setTimeout"));
    }
}

#[test]
fn timers_rest_again_after_the_wait() {
    let folder = Folder::new("after");
    let address = folder.page("<title>0</title><p>text<script>var n=0;setInterval(function(){document.title=++n},1)</script>");
    let mut session = Session::adopt(Box::new(browser(true)), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        write(app, Some(address), views(), folder.outputs(Duration::from_millis(200))).unwrap();
        let title = |app: &App| app.activity_report_export().lines().find(|line| line.starts_with("Page title: ")).unwrap().to_owned();
        // A task that had begun may still end.
        app.ask_for_next_turn(Instant::now() + Duration::from_secs(20));
        let first = title(app);
        assert_ne!(first, "Page title: 0");
        std::thread::sleep(Duration::from_millis(100));
        app.ask_for_next_turn(Instant::now() + Duration::from_secs(20));
        assert_eq!(title(app), first);
    }).unwrap();
}

#[test]
fn a_busy_script_does_not_make_the_wait_longer() {
    let folder = Folder::new("busy");
    let address = folder.page("<p>text<script>setTimeout(function(){var start=Date.now();while(Date.now()-start<6000);},10)</script>");
    let mut session = Session::adopt(Box::new(browser(true)), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.rest_page_timers(true);
        app.open_argument(&address);
        app.wait_for_load();
        app.rest_page_timers(false);
        let start = Instant::now();
        app.wait_for_script_timers(Duration::from_millis(300));
        assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
    }).unwrap();
}

/// Serves a page with a style sheet that arrives after the markup.
pub(crate) fn serve(page: &'static str) -> (String, std::thread::JoinHandle<()>, std::sync::Arc<std::sync::atomic::AtomicBool>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopped = stop.clone();
    let thread = std::thread::spawn(move || for stream in listener.incoming() {
        if stopped.load(std::sync::atomic::Ordering::Relaxed) { return; }
        let Ok(mut stream) = stream else { continue };
        let (mut request, mut byte) = (Vec::new(), [0u8]);
        while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|count| count == 1) { request.push(byte[0]); }
        let (kind, body) = if request.starts_with(b"GET / ") { ("text/html", page) } else { ("text/css", "body{margin:0}") };
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    });
    (format!("http://{address}/"), thread, stop)
}

#[test]
fn a_script_that_waits_for_a_style_sheet_runs_before_the_outputs() {
    let folder = Folder::new("held");
    let (address, server, stop) = serve("<!doctype html><title>0</title><link rel=stylesheet href=/a.css><p>text<script>document.title='script';\
        var n=0;setInterval(function(){document.title='timer '+(++n)},1)</script><script>onload=function(){document.title+=' loaded'}</script>");
    for _ in 0..3 {
        run(browser(true), Some(address.clone().into()), views(), folder.outputs(Duration::ZERO)).unwrap();
        // The timers of the page still rest.
        assert!(folder.read("report.txt").unwrap().contains("Page title: script loaded\n"), "{}", folder.read("report.txt").unwrap());
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = std::net::TcpStream::connect(address.trim_start_matches("http://").trim_end_matches('/'));
    server.join().unwrap();
}
