//! Pages whose fonts arrive late from local test servers, as the App shows them.
use super::*;
use crate::font::tests::fixture_font;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Condvar;
use std::time::Duration;

type Files = HashMap<&'static str, (String, Vec<u8>)>;

/// A server that keeps every path beginning with `/held` until its release.
struct Site {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Site {
    fn new(pages: &[(&'static str, &str, &str)]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut files: Files = pages.iter().map(|(path, fields, page)| {
            let page = page.replace("OTHER", &format!("http://localhost:{}", address.port()));
            (*path, (format!("200 OK\r\nContent-Type: text/{}\r\n{fields}", if path.ends_with(".css") { "css" } else { "html" }), page.into_bytes()))
        }).collect();
        for path in ["/font.ttf", "/held.ttf", "/held-too.ttf", "/held-three.ttf", "/sheets/own.ttf"] { files.insert(path, ("200 OK\r\nContent-Type: font/ttf\r\n".into(), fixture_font())); }
        files.insert("/open.ttf", ("200 OK\r\nContent-Type: font/ttf\r\nAccess-Control-Allow-Origin: *\r\n".into(), fixture_font()));
        files.insert("/away.ttf", (format!("302 Found\r\nLocation: http://localhost:{}/open.ttf\r\n", address.port()), Vec::new()));
        files.insert("/near.ttf", ("302 Found\r\nLocation: /open.ttf\r\n".into(), Vec::new()));
        files.insert("/text.ttf", ("200 OK\r\nContent-Type: text/html\r\n".into(), fixture_font()));
        files.insert("/bad.ttf", ("200 OK\r\nContent-Type: font/ttf\r\n".into(), b"no font".to_vec()));
        let files = Arc::new(files);
        let (stopped, requests, gate) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())), Arc::new((Mutex::new(false), Condvar::new())));
        let (stop, seen, held) = (stopped.clone(), requests.clone(), gate.clone());
        let worker = std::thread::spawn(move || {
            let mut children = Vec::new();
            for stream in listener.incoming() {
                if stop.load(Ordering::Relaxed) { break; }
                let Ok(mut stream) = stream else { break };
                let (seen, held, files) = (seen.clone(), held.clone(), files.clone());
                children.push(std::thread::spawn(move || {
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let (mut request, mut byte) = (Vec::new(), [0u8; 1]);
                    while !request.ends_with(b"\r\n\r\n") {
                        if stream.read_exact(&mut byte).is_err() { return; }
                        request.push(byte[0]);
                    }
                    let path = String::from_utf8_lossy(&request).split_ascii_whitespace().nth(1).unwrap_or("").to_owned();
                    seen.lock().unwrap().push(path.clone());
                    if path.starts_with("/held") {
                        let _ = held.1.wait_timeout_while(held.0.lock().unwrap(), Duration::from_secs(30), |open| !*open).unwrap();
                    }
                    let (head, body) = files.get(path.split('?').next().unwrap()).cloned().unwrap_or_else(|| ("404 Not Found\r\nContent-Type: font/ttf\r\n".into(), fixture_font()));
                    let _ = write!(stream, "HTTP/1.1 {head}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).and_then(|()| stream.write_all(&body));
                }));
            }
            for child in children { child.join().unwrap(); }
        });
        Self { address, stopped, requests, gate, worker: Some(worker) }
    }
    fn count(&self, path: &str) -> usize { self.requests.lock().unwrap().iter().filter(|request| request.as_str() == path).count() }
    fn release(&self) {
        *self.gate.0.lock().unwrap() = true;
        self.gate.1.notify_all();
    }
    fn open(&self, app: &mut App, path: &str) {
        app.resize(640, 480);
        app.scripts_enabled = true;
        app.navigate_location(navigation::address(&format!("http://{}{path}", self.address), &Location::home()).unwrap(), true);
    }
}

#[test]
fn the_thread_that_fetches_a_font_does_not_parse_it() {
    let site = Site::new(&[]);
    let app = App::new();
    let origin = navigation::address(&format!("http://{}/page", site.address), &Location::home()).unwrap();
    let load = |source: &str, bytes: Option<Vec<u8>>| {
        let face = crate::css::font_faces(&format!("@font-face{{font-family:Own;src:url('{source}')}}")).remove(0);
        let job = Job {
            side: app.page_side,
            order: Order { id: 1, since: Instant::now(), face: Arc::new(face), base: None, bytes: bytes.map(Arc::new) },
            base: origin.clone(), origin: origin.clone(), policy: Arc::new(crate::csp::PolicySet::new(&origin)),
            blocking: Arc::new(crate::blocking::Policy::default()), network: crate::network_trace::Trace::default(),
        };
        let worker = Worker::new(app.wake.clone(), app.trust.clone(), app.cookies.clone(), 0, 0);
        let result = worker.loader.load(&job, &mut Vec::new());
        (result.is_ok(), crate::loader::page_decode::tests::seen())
    };
    let parsed = vec!["Font on page-decode".to_owned()];
    assert_eq!(load("/font.ttf", None), (true, parsed.clone()));
    assert_eq!(load("/bad.ttf", None), (false, parsed.clone()));
    assert_eq!(load("/font.ttf", Some(fixture_font())), (true, parsed.clone()));
    assert_eq!(load("data:font/ttf,none", None), (false, vec!["DataAddress on page-decode".to_owned(), parsed[0].clone()]));
    assert_eq!(load("/none.ttf", None), (false, Vec::new()));
}

impl Drop for Site {
    fn drop(&mut self) {
        self.release();
        self.stopped.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        self.worker.take().unwrap().join().unwrap();
    }
}

fn turn(app: &mut App) {
    app.poll_load();
    if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
}

/// The limit only ends a run that hangs.
#[track_caller]
fn wait(app: &mut App, what: &str, condition: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(40);
    while !condition(app) {
        assert!(Instant::now() < deadline, "{what}: {} {} {:?}", red(app), app.document.title, app.events.iter().rev().take(12).collect::<Vec<_>>());
        turn(app);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn poll(app: &mut App, time: u64) {
    let deadline = Instant::now() + Duration::from_millis(time);
    while Instant::now() < deadline {
        turn(app);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Once with a page that the App owns, and once with a page that a document
/// thread owns, as in the browser window.
fn both(run: impl Fn(&mut App)) {
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| run(app)).unwrap();
}

/// The title names the elements that are as wide as the same text in a font
/// that came with the page, then whether the page has loaded.
fn page(faces: &str, body: &str) -> String {
    let known: String = fixture_font().iter().map(|byte| format!("%{byte:02x}")).collect();
    format!("<!doctype html><title>Waiting</title><style>@font-face{{font-family:Known;src:url(data:,{known})}}{faces}
        span{{display:inline-block;font-size:40px}}</style><p><span id=known style='font-family:Known'>AVAVAV</span></p>{body}<script>
        var loaded = false; onload = function() {{ loaded = true; }};
        function show() {{
            var wide = document.getElementById('known').offsetWidth, found = '';
            document.querySelectorAll('.late').forEach(function(late) {{ if (late.offsetWidth === wide) found += late.id; }});
            document.title = '[' + found + ']' + (loaded ? ' loaded' : '');
        }}
        setInterval(show, 10);</script>")
}

fn late(id: &str, family: &str) -> String { format!("<p><span class=late id={id} style='font-family:{family}'>AVAVAV</span></p>") }

/// What is painted below the text that never changes.
fn painted(app: &App) -> Vec<u32> {
    let own;
    let canvas = match app.native_page_frame() { Some(frame) => &frame.canvas, None => { own = app.draw(); &own } };
    let from = canvas.pixels.len() / 4;
    canvas.pixels[from..].iter().map(|pixel| pixel & 0xffffff).collect()
}

#[test]
fn text_is_shown_before_a_swap_font_and_changes_when_it_arrives() {
    let source = page("@font-face{font-family:Late;font-display:swap;src:url(/held.ttf)}", &late("a", "Late"));
    let checks = source.replace("(loaded ?", "document.fonts.check('40px Late','A') + (loaded ?");
    both(|app| {
        let site = Site::new(&[("/page", "", &checks)]);
        site.open(app, "/page");
        wait(app, "the first text", |app| app.document.title == "[]false" && site.count("/held.ttf") == 1);
        poll(app, 60);
        // The load event waits for the font, but the text does not.
        assert_eq!(app.document.title, "[]false");
        assert!(app.is_loading());
        let before = painted(app);
        site.release();
        wait(app, "the font", |app| app.document.title == "[a]true loaded" && app.test_page_loaded());
        poll(app, 40);
        assert_ne!(painted(app), before);
        assert_eq!(site.count("/held.ttf"), 1);
        assert!(app.events.iter().any(|event| event == "FONT Late 400: loaded after the page was shown"), "{:?}", app.events);
    });
}

#[test]
fn a_font_is_loaded_when_later_text_needs_it() {
    let faces = "@font-face{font-family:Later;src:url(/open.ttf)}
        @font-face{font-family:Part;src:url(/held.ttf);unicode-range:U+58}@font-face{font-family:Part;src:url(/held-too.ttf);unicode-range:U+41-56}";
    let source = page(faces, "<p><span id=a class=late>AVAVAV</span></p><p><span id=b class=late style='font-family:Part'>...</span></p>");
    let start = source.replace("onload = function() { ", "onload = function() { setTimeout(function() { document.getElementById('a').style.fontFamily = 'Later'; }, 60); setTimeout(function() { document.getElementById('b').textContent = 'AVAVAV'; }, 400); ");
    assert_ne!(start, source);
    both(|app| {
        let site = Site::new(&[("/page", "", &start)]);
        site.release();
        site.open(app, "/page");
        wait(app, "the first text", |app| app.document.title == "[] loaded");
        assert_eq!(site.count("/open.ttf") + site.count("/held.ttf") + site.count("/held-too.ttf"), 0);
        wait(app, "a family that a script sets", |app| app.document.title.starts_with("[a"));
        wait(app, "text that a script adds", |app| app.document.title.starts_with("[ab]"));
        poll(app, 40);
        // Only the face with these characters is asked for, and only once.
        assert_eq!((site.count("/open.ttf"), site.count("/held.ttf"), site.count("/held-too.ttf")), (1, 0, 1));
        assert!(!app.late_fonts.pending());
        wait(app, "the end of loading", |app| app.test_page_loaded());
    });
}

/// Wrong entries and descriptors take nothing else with them, and files that
/// cannot be used are not requested.
#[test]
fn sources_that_cannot_be_used_are_passed_over_without_a_request() {
    // One font can be for many characters, each in a range of its own.
    let ranges: String = (0..600).map(|index| format!("U+{:X},", 0x4e00 + 2 * index)).collect();
    let source = page(&"@font-face{font-family:List;unicode-range:MANYU+41,U+56;src:url(/font.ttf?svg) format('svg'), nonsense, url(/font.ttf?tech) tech(palettes), url(/missing.ttf), url(/font.ttf?good) format('truetype'), url(/font.ttf?last)}
        @font-face{font-family:Kept;src:url(/font.ttf?kept);src:url(/font.ttf?eot) format('embedded-opentype');font-weight:none;unicode-range:nothing}
        @font-face{font-family:Other;src:url(/font.ttf?other);unicode-range:U+430-44F}
        @font-face{font-family:None;src:url(/font.ttf?none) format('zebra')}".replace("MANY", &ranges),
        &[late("a", "List"), late("b", "Kept"), late("c", "Other"), late("d", "None")].concat());
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the fonts", |app| app.document.title == "[ab] loaded" && app.test_page_loaded());
        poll(app, 40);
        let mut asked: Vec<String> = site.requests.lock().unwrap().iter().filter(|path| path.contains(".ttf")).cloned().collect();
        asked.sort();
        assert_eq!(asked, ["/font.ttf?good", "/font.ttf?kept", "/missing.ttf"]);
        assert_eq!(app.document.title, "[ab] loaded");
    });
}

#[test]
fn an_optional_font_that_comes_too_late_changes_nothing() {
    let source = page("@font-face{font-family:Late;font-display:optional;src:url(/held.ttf)}", &late("a", "Late"));
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the first text", |app| app.document.title == "[]" && site.count("/held.ttf") == 1);
        poll(app, 200);
        let before = painted(app);
        site.release();
        wait(app, "the end of loading", |app| app.document.title.ends_with("loaded") && app.test_page_loaded());
        poll(app, 60);
        assert_eq!(app.document.title, "[] loaded");
        assert!(painted(app) == before);
        assert_eq!(site.count("/held.ttf"), 1);
        assert!(app.events.iter().any(|event| event == "FONT Late 400: arrived too late for its font-display"), "{:?}", app.events);
    });
}

#[test]
fn late_fonts_keep_to_policy_origin_and_media_type() {
    let face = |name: &str, source: &str| format!("@font-face{{font-family:{name};font-display:swap;src:{source}}}");
    let faces = [
        face("Missing", "url(/missing.ttf)"), face("Text", "url(/text.ttf)"), face("Bad", "url(/bad.ttf)"),
        face("Closed", "url(OTHER/font.ttf)"), face("Open", "url(OTHER/open.ttf)"),
        face("Second", "url(/missing.ttf),url(/font.svg) format('svg'),url(/open.ttf)"),
    ].concat();
    let body: String = [("a", "Missing"), ("b", "Text"), ("c", "Bad"), ("d", "Closed"), ("e", "Open"), ("f", "Second")].map(|(id, family)| late(id, family)).concat();
    let source = page(&faces, &body);
    both(|app| {
        let site = Site::new(&[("/page", "", &source), ("/none", "Content-Security-Policy: font-src 'none'\r\n", &source)]);
        site.open(app, "/page");
        wait(app, "the fonts", |app| app.document.title == "[ef] loaded" && app.test_page_loaded());
        // A file that is missing is asked for once.
        assert_eq!((site.count("/missing.ttf"), site.count("/font.svg")), (1, 0));
        let before = site.requests.lock().unwrap().len();
        site.open(app, "/none");
        wait(app, "the page without fonts", |app| app.location.display().ends_with("/none") && app.document.title.ends_with("loaded") && app.test_page_loaded());
        poll(app, 40);
        assert_eq!(site.requests.lock().unwrap().len(), before + 1, "{:?}", site.requests.lock().unwrap());
    });
}

#[test]
fn a_font_of_the_page_before_does_not_reach_the_next_one() {
    let first = page("@font-face{font-family:Late;font-display:swap;src:url(/held.ttf)}", &late("a", "Late"));
    let next = page("@font-face{font-family:Late;font-display:swap;src:url(/missing.ttf)}", &late("a", "Late"));
    both(|app| {
        let site = Site::new(&[("/page", "", &first), ("/next", "", &next)]);
        site.open(app, "/page");
        wait(app, "the first page", |app| app.document.title == "[]" && site.count("/held.ttf") == 1);
        site.open(app, "/next");
        wait(app, "the next page", |app| app.location.display().ends_with("/next") && app.document.title == "[] loaded" && app.test_page_loaded());
        site.release();
        poll(app, 120);
        assert_eq!(app.document.title, "[] loaded");
    });
}

#[test]
fn stop_ends_the_wait_for_a_late_font() {
    let source = page("@font-face{font-family:Late;font-display:swap;src:url(/held.ttf)}", &late("a", "Late"));
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the first text", |app| app.document.title == "[]" && site.count("/held.ttf") == 1);
        app.stop_loading();
        assert!(!app.late_fonts.pending());
        site.release();
        poll(app, 120);
        assert_eq!(site.count("/held.ttf"), 1);
        assert!(!app.document.title.contains('a'), "{}", app.document.title);
    });
}

/// A page that takes each step when its title shows the elements before it.
/// The number after them counts the steps.
fn steps(faces: &str, body: &str, steps: &[(&str, &str)]) -> String {
    let list: Vec<String> = steps.iter().map(|(before, run)| format!("['[{before}]', function() {{ {run} }}]")).collect();
    let source = page(faces, body).replace("(loaded ?", "at + (loaded ?");
    source.replace("var loaded = false;", &format!("var at = 0, steps = [{}];
        function sheet(id, text) {{ var style = document.createElement('style'); style.id = id; style.textContent = text; document.head.appendChild(style); }}
        function drop(id) {{ var old = document.getElementById(id); old.parentNode.removeChild(old); }}
        setInterval(function() {{ if (loaded && at < steps.length && document.title.indexOf(steps[at][0] + at) === 0) steps[at++][1](); }}, 30);
        var loaded = false;", list.join(",")))
}

#[test]
fn faces_follow_the_sheets_that_scripts_add_and_remove() {
    let source = steps("", &[late("a", "Late"), late("b", "Own")].concat(), &[
        ("", "sheet('s', '@font-face{font-family:Late;src:url(open.ttf)}')"),
        // The sheet in the page keeps its base when the page gets another name.
        ("a", "history.pushState(null, '', '/deep/name'); var link = document.createElement('link'); link.id = 'l'; link.rel = 'stylesheet'; link.href = '/sheets/late.css'; document.head.appendChild(link)"),
        ("ab", "drop('s')"),
        ("b", "document.getElementById('l').disabled = true"),
        ("", "document.getElementById('l').disabled = false"),
    ]);
    both(|app| {
        let site = Site::new(&[("/page", "", &source), ("/sheets/late.css", "", "@font-face{font-family:Own;font-display:swap;src:url(own.ttf)}")]);
        site.open(app, "/page");
        wait(app, "the last step", |app| app.document.title.starts_with("[b]5"));
        poll(app, 60);
        assert!(app.document.title.starts_with("[b]5") && !app.late_fonts.pending());
        assert_eq!((site.count("/open.ttf"), site.count("/sheets/own.ttf")), (1, 1), "{:?}", site.requests.lock().unwrap());
        assert_eq!(site.count("/deep/open.ttf"), 0);
    });
}

#[test]
fn faces_in_conditions_follow_the_window_after_loading() {
    let source = steps("@media (max-width:500px){@font-face{font-family:Late;src:url(/open.ttf)}}", &late("a", "Late"), &[]);
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the wide page", |app| app.document.title == "[]0 loaded" && app.test_page_loaded());
        assert_eq!(site.count("/open.ttf"), 0);
        for _ in 0..2 {
            app.resize(400, 480);
            wait(app, "the narrow page", |app| app.document.title == "[a]0 loaded");
            app.resize(640, 480);
            wait(app, "the wide page again", |app| app.document.title == "[]0 loaded");
        }
        assert_eq!(site.count("/open.ttf"), 1);
    });
}

#[test]
fn a_face_that_goes_while_its_font_is_on_the_way_is_forgotten() {
    let source = steps("", &late("a", "Late"), &[]).replace("var loaded = false;", "sheet('s', '@font-face{font-family:Late;font-display:swap;src:url(/held.ttf)}'); setTimeout(function() { drop('s'); }, 1500); var loaded = false;");
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the request", |_| site.count("/held.ttf") == 1);
        assert!(app.late_fonts.pending() && !app.document.title.ends_with("loaded"));
        // The page does not wait for it any longer, and no request has ended.
        let start = Instant::now();
        wait(app, "the end of loading", |app| app.document.title == "[]0 loaded" && !app.late_fonts.pending());
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
        site.release();
        poll(app, 120);
        assert_eq!(app.document.title, "[]0 loaded");
    });
}

#[test]
fn a_face_goes_with_a_sheet_of_the_page_source() {
    let body = format!("<style id=s>@font-face{{font-family:Late;src:url(/open.ttf)}}</style>{}", late("a", "Late"));
    let source = steps("", &body, &[("a", "drop('s')")]);
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the sheet that goes", |app| app.document.title.starts_with("[]1"));
        poll(app, 60);
        assert_eq!((app.document.title.as_str(), site.count("/open.ttf")), ("[]1 loaded", 1));
    });
}

/// How long text waits for its font.
const PERIOD: Duration = Duration::from_secs(3);

/// Try something that has to be quick. A busy computer can be too slow for it
/// now and then. A page that waits by mistake is late every time.
fn in_time(what: &str, mut quick: impl FnMut() -> bool) { assert!((0..5).any(|_| quick()), "{what}"); }

/// Text does not show before its time is over, counted from the start.
fn unseen(app: &App, start: Instant) { let red = red(app); assert!(red == 0 || start.elapsed() >= PERIOD, "{red} after {:?}", start.elapsed()); }

const RED: &str = ".late{color:#ff0000}";

/// How much red text is painted.
fn red(app: &App) -> usize {
    painted(app).iter().filter(|pixel| *pixel >> 16 > 200 && *pixel >> 8 & 255 < 90 && *pixel & 255 < 90).count()
}

#[test]
fn text_waits_unseen_for_its_font_for_three_seconds() {
    for display in ["", "font-display:block;"] {
        let source = page(&format!("{RED}@font-face{{font-family:Late;{display}src:url(/held.ttf)}}"), &late("a", "Late"));
        both(|app| in_time("text that waits for three seconds", || {
            let site = Site::new(&[("/page", "", &source)]);
            let start = Instant::now();
            site.open(app, "/page");
            wait(app, "the page", |app| app.document.title == "[]" && site.count("/held.ttf") == 1);
            poll(app, 60);
            // The page is there, and scripts measure the next font.
            let shown = start.elapsed();
            unseen(app, start);
            wait(app, "the end of the time", |app| red(app) > 100);
            let over = start.elapsed();
            assert!(over >= PERIOD, "{over:?}");
            assert_eq!(app.document.title, "[]");
            let before = painted(app);
            site.release();
            wait(app, "the font", |app| app.document.title == "[a] loaded");
            poll(app, 40);
            assert!(red(app) > 100 && painted(app) != before);
            shown < Duration::from_millis(2500) && over < Duration::from_secs(6)
        }));
    }
}

#[test]
fn unseen_text_appears_with_its_font_or_when_there_is_none() {
    let faces = format!("{RED}@font-face{{font-family:Late;src:url(/held.ttf)}}@font-face{{font-family:None;src:url(/missing.ttf)}}");
    let (font, none) = (page(&faces, &late("a", "Late")), page(&faces, &late("a", "None")));
    both(|app| in_time("text with its font, and without one", || {
        let site = Site::new(&[("/page", "", &font), ("/none", "", &none)]);
        let start = Instant::now();
        site.open(app, "/page");
        wait(app, "the page", |app| app.document.title == "[]" && site.count("/held.ttf") == 1);
        poll(app, 40);
        unseen(app, start);
        site.release();
        wait(app, "the font", |app| app.document.title == "[a] loaded" && red(app) > 100);
        site.open(app, "/none");
        wait(app, "the next font", |app| app.location.display().ends_with("/none") && app.document.title == "[] loaded" && red(app) > 100);
        start.elapsed() < Duration::from_millis(2900)
    }));
}

#[test]
fn stop_shows_the_text_that_waits() {
    let source = page(&format!("{RED}@font-face{{font-family:Late;src:url(/held.ttf)}}"), &late("a", "Late"));
    both(|app| in_time("text after a stop", || {
        let site = Site::new(&[("/page", "", &source)]);
        let start = Instant::now();
        site.open(app, "/page");
        wait(app, "the page", |app| app.document.title == "[]" && site.count("/held.ttf") == 1);
        poll(app, 40);
        unseen(app, start);
        app.stop_loading();
        wait(app, "the text", |app| red(app) > 100);
        start.elapsed() < Duration::from_millis(2900)
    }));
}

#[test]
fn several_fonts_are_on_their_way_at_the_same_time() {
    let faces = "@font-face{font-family:A;src:url(/held.ttf)}@font-face{font-family:B;src:url(/held-too.ttf)}@font-face{font-family:C;src:url(/held-three.ttf)}
        @font-face{font-family:D;src:url(/held.ttf)}";
    let source = page(faces, &[late("a", "A"), late("b", "B"), late("c", "C"), late("d", "D")].concat());
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "all requests", |_| ["/held.ttf", "/held-too.ttf", "/held-three.ttf"].iter().all(|path| site.count(path) == 1));
        site.release();
        wait(app, "all fonts", |app| app.document.title == "[abcd] loaded");
        // Two faces with one file ask for it once.
        assert_eq!(site.count("/held.ttf"), 1);
    });
}

#[test]
fn a_page_gets_its_fonts_from_a_hundred_files() {
    // One family has a file for each letter, and others have a file of their own.
    let part = |name: &str, at: usize| format!("@font-face{{font-family:Parts;src:url(/font.ttf?{name}{at});unicode-range:U+{:X}}}", 0x4e00 + at);
    let faces: String = (0..100).map(|at| part("none", at)).chain((0..60).map(|at| format!("@font-face{{font-family:F{at};src:url(/font.ttf?own{at})}}")))
        .chain(["@font-face{font-family:Parts;src:url(/font.ttf?a);unicode-range:U+41}@font-face{font-family:Parts;src:url(/font.ttf?v);unicode-range:U+56}".to_owned()]).collect();
    let body: String = (0..60).map(|at| late(&format!("f{at}-"), &format!("F{at}"))).chain([late("parts", "Parts")]).collect();
    // The letters of two files have no kerning, so that their text is wider.
    let found: String = (0..60).map(|at| format!("f{at}-")).collect();
    let source = page(&faces, &body);
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "all fonts", |app| app.document.title == format!("[{found}] loaded"));
        assert_eq!(app.events.iter().filter(|event| *event == "FONT Parts 400: loaded after the page was shown").count(), 2);
        assert!((0..60).all(|at| site.count(&format!("/font.ttf?own{at}")) == 1) && site.count("/font.ttf?a") == 1 && site.count("/font.ttf?v") == 1);
        assert!((0..100).all(|at| site.count(&format!("/font.ttf?none{at}")) == 0));
    });
}

#[test]
fn redirects_of_late_fonts_keep_to_policy_and_request_rules() {
    let faces = "@font-face{font-family:A;src:url(/away.ttf)}@font-face{font-family:B;src:url(/near.ttf)}";
    let source = page(faces, &[late("a", "A"), late("b", "B")].concat());
    both(|app| {
        let site = Site::new(&[("/page", "", &source), ("/self", "Content-Security-Policy: font-src 'self' data:\r\n", &source)]);
        let opened = |app: &mut App, path: &str, title: &str| {
            site.requests.lock().unwrap().clear();
            site.open(app, path);
            wait(app, path, |app| app.location.display().ends_with(path) && app.document.title == title && !app.late_fonts.pending());
            poll(app, 40);
            assert_eq!(app.document.title, title, "{path} {:?}", site.requests.lock().unwrap());
            ["/away.ttf", "/near.ttf", "/open.ttf"].map(|path| site.count(path))
        };
        assert_eq!(opened(app, "/page", "[ab] loaded"), [1, 1, 2]);
        // The policy also decides about the address that a redirect names.
        assert_eq!(opened(app, "/self", "[b] loaded"), [1, 1, 1]);
        let mut data = app.profile.data().clone();
        data.settings.blocking = crate::blocking::Config { enabled: true, builtins: false,
            rules: vec![format!("url:http://localhost:{}/open.ttf", site.address.port()), format!("url:http://{}/near.ttf", site.address)] };
        app.profile.save(data).unwrap();
        assert_eq!(opened(app, "/page", "[] loaded"), [1, 0, 0]);
    });
}

#[test]
fn html_inside_of_a_drawing_waits_unseen_for_the_same_time() {
    let text = |font: &str| format!("<svg width=200 height=60><foreignObject width=200 height=60><div style='font:32px {font};color:#ff0000'>AVAV</div></foreignObject></svg>");
    let faces = "@font-face{font-family:Late;src:url(/held.ttf)}@font-face{font-family:None;src:url(/missing.ttf)}";
    let (font, none) = (page(faces, &text("Late")), page(faces, &text("None")));
    both(|app| in_time("content in a drawing", || {
        let site = Site::new(&[("/page", "", &font), ("/none", "", &none)]);
        let start = Instant::now();
        site.open(app, "/none");
        wait(app, "the next font", |app| app.location.display().ends_with("/none") && app.document.title == "[] loaded" && red(app) > 100);
        let failed = start.elapsed();
        let start = Instant::now();
        site.open(app, "/page");
        wait(app, "the page", |app| app.location.display().ends_with("/page") && site.count("/held.ttf") == 1);
        poll(app, 60);
        unseen(app, start);
        wait(app, "the end of the time", |app| red(app) > 100);
        let over = start.elapsed();
        assert!(over >= PERIOD, "{over:?}");
        let before = painted(app);
        site.release();
        wait(app, "the font", |app| !app.late_fonts.pending() && red(app) > 100 && painted(app) != before);
        failed < Duration::from_millis(2500) && over < Duration::from_secs(6)
    }));
}

#[test]
fn scripts_wait_until_the_fonts_of_the_page_are_ready() {
    let faces = "@font-face{font-family:Late;font-display:swap;src:url(/held.ttf)}@font-face{font-family:Bad;font-display:swap;src:url(/bad.ttf)}@font-face{font-family:Spare;src:url(/font.ttf)}";
    let source = page(faces, &[late("a", "Late"), late("b", "Bad")].concat()).replace("setInterval(show, 10);", "
        var log = [], fonts = document.fonts, wide = function(id) { return document.getElementById(id).offsetWidth === document.getElementById('known').offsetWidth; };
        function names(e) { return Array.from(e.fontfaces).map(function(f) { return f.family; }).join(); }
        ['loading', 'loadingdone', 'loadingerror'].forEach(function(name) { fonts.addEventListener(name, function(e) { log.push(name + names(e)); document.title = log.join(' ') + ' ' + fonts.status; }); });
        fonts.ready.then(function(set) { log.push('ready ' + (set === fonts) + wide('a') + wide('b')); });");
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the request", |_| site.count("/held.ttf") == 1 && site.count("/bad.ttf") == 1);
        poll(app, 80);
        assert!(!app.document.title.contains("ready") && !app.document.title.contains("done"), "{}", app.document.title);
        site.release();
        wait(app, "the events", |app| app.document.title.contains("loadingerror"));
        assert!(app.document.title.ends_with("ready truetruefalse loadingdoneKnown,Late loadingerrorBad loaded") || app.document.title.ends_with("ready truetruefalse loadingdoneLate loadingerrorBad loaded"), "{}", app.document.title);
        assert_eq!(site.count("/font.ttf"), 0, "no text needs it");
    });
}

#[test]
fn faces_of_scripts_come_from_addresses_and_bytes_and_change_what_is_painted() {
    let run = "
        var one = new FontFace('One', 'url(/held.ttf)'), log = [];
        function report() { document.title = log.sort().join(' ') + ' ' + document.fonts.size; }
        onload = function() {
            one.load().then(function(f) { document.fonts.add(f); log.push('one ' + f.status); report(); });
            fetch('/font.ttf', { referrerPolicy: 'no-referrer' }).then(function(r) { return r.arrayBuffer(); }).then(function(b) { return new FontFace('Two', b).loaded; }).then(function(f) { document.fonts.add(f); log.push('two'); report(); });
            var three = new FontFace('Three', 'url(/open.ttf)'); document.fonts.add(three); document.fonts.load('40px Three').then(function(all) { log.push('three ' + all.length); report(); });
        };";
    let source = page("", &[late("a", "One"), late("b", "Two"), late("c", "Three")].concat()).replace("setInterval(show, 10);", run);
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "two faces", |app| app.document.title == "three 1 two 3");
        poll(app, 60);
        let before = painted(app);
        site.release();
        wait(app, "the third face", |app| app.document.title == "one loaded three 1 two 4");
        poll(app, 60);
        assert_ne!(painted(app), before);
        assert_eq!((site.count("/held.ttf"), site.count("/font.ttf"), site.count("/open.ttf")), (1, 1, 1));
    });
}

#[test]
fn faces_of_scripts_keep_to_policy_origin_and_media_type() {
    let known: String = fixture_font().iter().map(|byte| format!("{byte},")).collect();
    let run = format!("
        var log = [], bytes = new Uint8Array([{known}]);
        onload = function() {{
            var all = [['missing', 'url(/missing.ttf)'], ['type', 'url(/text.ttf)'], ['bad', 'url(/bad.ttf)'], ['closed', 'url(OTHER/font.ttf)'], ['open', 'url(OTHER/open.ttf)'], ['second', 'url(/missing.ttf),url(/open.ttf)'], ['bytes', bytes]];
            all.forEach(function(item) {{ var f = new FontFace(item[0], item[1]); f.load(); f.loaded.then(function() {{ return ''; }}, function(e) {{ return '!' + e.name; }}).then(function(end) {{
                log.push(item[0] + end); if (log.length === all.length) document.title = log.sort().join(' '); }}); }});
        }};");
    let source = page("", "").replace("setInterval(show, 10);", &run);
    both(|app| {
        let site = Site::new(&[("/page", "", &source), ("/none", "Content-Security-Policy: font-src 'none'\r\n", &source)]);
        site.open(app, "/page");
        wait(app, "the answers", |app| app.document.title == "bad!NetworkError bytes closed!NetworkError missing!NetworkError open second type!NetworkError");
        let before = site.requests.lock().unwrap().len();
        site.open(app, "/none");
        wait(app, "the page whose policy has no fonts", |app| app.document.title == "bad!NetworkError bytes closed!NetworkError missing!NetworkError open!NetworkError second!NetworkError type!NetworkError");
        assert_eq!(site.requests.lock().unwrap().len(), before + 1, "{:?}", site.requests.lock().unwrap());
    });
}

/// No font that arrives later brings the news along.
#[test]
fn scripts_hear_of_a_font_that_fails_alone() {
    let source = page("", "").replace("setInterval(show, 10);", "
        onload = function() { setTimeout(function() {
            var f = new FontFace('None', 'url(/missing.ttf)'); f.load().catch(function(e) { document.title = e.name + ' ' + f.status; });
        }, 60); };");
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the answer", |app| app.document.title == "NetworkError error");
        assert_eq!(site.count("/missing.ttf"), 1);
    });
}

#[test]
fn scripts_hear_when_the_window_gives_up_a_font() {
    let source = page("", "").replace("setInterval(show, 10);", "
        onload = function() { setTimeout(function() {
            var f = new FontFace('Late', 'url(/held.ttf)'); f.load().catch(function(e) { document.title = e.name + ' ' + f.status; });
        }, 60); };");
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the request", |_| site.count("/held.ttf") == 1);
        app.cancel_background_requests();
        wait(app, "the answer", |app| app.document.title == "NetworkError error");
    });
}

#[test]
fn stop_and_the_next_page_end_the_faces_of_scripts() {
    let source = page("", "").replace("setInterval(show, 10);", "
        var f = new FontFace('Late', 'url(/held.ttf)'); f.load().catch(function(e) { document.title = e.name + ' ' + f.status; });");
    both(|app| {
        let site = Site::new(&[("/page", "", &source), ("/again", "", &source), ("/next", "", "<title>Next</title>")]);
        site.open(app, "/page");
        wait(app, "the request", |_| site.count("/held.ttf") == 1);
        app.stop_loading();
        // Scripts of a stopped page in the window do not run any more.
        if app.native_page_active() { poll(app, 60); assert_eq!(app.document.title, "Waiting"); } else {
            wait(app, "the end of the wait", |app| app.document.title == "NetworkError error");
        }
        site.open(app, "/again");
        wait(app, "the next request", |_| site.count("/held.ttf") == 2);
        site.open(app, "/next");
        wait(app, "the next page", |app| app.document.title == "Next");
        site.release();
        poll(app, 60);
        assert_eq!(app.document.title, "Next");
        assert!(!app.late_fonts.pending());
    });
}

/// The fonts are part of the page, and all of them are the same file.
#[test]
fn pages_measure_text_as_its_rule_says() {
    let known: String = fixture_font().iter().map(|byte| format!("%{byte:02x}")).collect();
    let face = |name: &str, rule: &str| format!("@font-face{{font-family:{name};src:url(data:,{known});{rule}}}");
    let faces = [face("Usual", ""), face("Large", "size-adjust:150%"), face("Low", "ascent-override:50%;descent-override:10%;line-gap-override:0%")].concat();
    let source = format!("<!doctype html><title>Waiting</title><style>{faces} span{{display:inline-block;font-size:40px}} #em{{width:1em;height:10px}}</style>
        <p><span id=usual style='font-family:Usual'>AAAA</span></p><p><span id=large style='font-family:Large'>AAAA</span></p><p><span id=low style='font-family:Low'>AAAA</span></p>
        <p style='font-family:Large'><span id=em></span></p><style id=change></style><script>
        function show() {{ document.title = ['usual', 'large', 'low', 'em'].map(function(id) {{ var e = document.getElementById(id); return e.offsetWidth + 'x' + e.offsetHeight; }}).join(' '); }}
        onload = function() {{ show(); setTimeout(function() {{
            document.getElementById('change').textContent = \"@font-face{{font-family:Usual;src:url(data:,{known});size-adjust:50%}}\"; setInterval(show, 10); }}, 100); }};</script>");
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the measures", |app| app.document.title == "109x48 163x72 109x24 40x10");
        poll(app, 30);
        let before = painted(app);
        // The later face of the family counts, with other measures.
        wait(app, "the new rule", |app| app.document.title == "54x24 163x72 109x24 40x10");
        poll(app, 60);
        assert!(before.iter().any(|pixel| *pixel != before[0]));
    });
}

#[test]
fn a_family_says_how_long_its_text_waits() {
    let faces = "@font-feature-values Late{font-display:swap}@font-face{font-family:Late;src:url(/held.ttf)}@font-face{font-family:Late;font-weight:700;font-display:block;src:url(/held-too.ttf)}";
    let source = page(&format!("{RED}{faces}"), &late("a", "Late"));
    let own = source.replace(RED, &format!("{RED}.late{{font-weight:700}}"));
    both(|app| in_time("a family with a time of its own", || {
        let site = Site::new(&[("/page", "", &source), ("/own", "", &own)]);
        let start = Instant::now();
        site.open(app, "/own");
        wait(app, "a face with its own value", |app| app.document.title == "[]" && site.count("/held-too.ttf") == 1);
        poll(app, 40);
        unseen(app, start);
        site.open(app, "/page");
        wait(app, "the text in another font", |app| app.document.title == "[]" && site.count("/held.ttf") == 1 && red(app) > 100);
        let quick = start.elapsed() < Duration::from_millis(2900);
        site.release();
        wait(app, "the font", |app| app.document.title == "[a] loaded");
        quick
    }));
}

/// The first font has an axis for its weight, and the second one a wider o
/// for Turkish and for a feature.
#[test]
fn pages_choose_glyphs_and_axes_by_language_and_settings() {
    use crate::font::layout::tests::{lookup, single, table_in};
    let url = |data: &[u8]| data.iter().map(|byte| format!("%{byte:02x}")).collect::<String>();
    let wide = || lookup(1, 0, vec![single(&[(4, 7)])]);
    let turkish = crate::font::tests::fixture_font_with(&[], vec![(*b"GSUB", table_in(b"latn", b"TRK ", &[(b"locl", &[0])], vec![wide()]))]);
    let (axis, turkish) = (url(&crate::font::tests::variable_fixture()), url(&turkish));
    let source = format!("<!doctype html><title>Waiting</title><style>@font-face{{font-family:V;font-weight:100 900;src:url(data:,{axis})}}@font-face{{font-family:H;font-variation-settings:'wght' 800;src:url(data:,{axis})}}
        @font-face{{font-family:T;src:url(data:,{turkish})}} span{{display:inline-block;font:100px V}} .t{{font-family:T}} .set{{font-variation-settings:'wght' 650}}</style>
        <p><span id=a>AA</span></p><p><span id=b class=set>AA</span></p><p><span id=c style='font-family:H'>AA</span></p><p><span id=d class=t>oo</span></p><p><span id=e class=t lang=tr>oo</span></p>
        <svg width=400 height=120 class=set font-family=V font-size=100><text id=f y=100>AA</text></svg><math id=g class=set style='font-family:V;font-size:100px'><mtext>AA</mtext></math>
        <script>function show() {{ document.title = 'abcdefg'.split('').map(function(id) {{ var e = document.getElementById(id); return Math.round(id == 'f' ? e.getComputedTextLength() : e.getBoundingClientRect().width); }}).join(' '); }}
        onload = function() {{ show(); setTimeout(function() {{ document.getElementById('a').setAttribute('style', 'font-variation-settings:\"wght\" 900'); document.getElementById('d').lang = 'tr-TR'; document.getElementById('e').lang = 'de'; show(); }}, 100); }};</script>");
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the first widths", |app| app.document.title == "136 146 152 120 140 146 146");
        wait(app, "the new widths", |app| app.document.title == "156 146 152 140 120 146 146");
    });
}

/// The same for instances and languages that rules and styles name.
#[test]
fn pages_name_an_instance_and_a_language() {
    use crate::font::layout::tests::{lookup, single, table_in};
    let url = |data: &[u8]| data.iter().map(|byte| format!("%{byte:02x}")).collect::<String>();
    let turkish = crate::font::tests::fixture_font_with(&[], vec![(*b"GSUB", table_in(b"latn", b"TRK ", &[(b"locl", &[0])], vec![lookup(1, 0, vec![single(&[(4, 7)])])]))]);
    let (named, turkish) = (url(&crate::font::tests::named_fixture()), url(&turkish));
    let source = format!("<!doctype html><title>Waiting</title><style>@font-face{{font-family:H;font-named-instance:'schwer';src:url(data:,{named})}}@font-face{{font-family:N;font-named-instance:'None';src:url(data:,{named})}}
        @font-face{{font-family:R;font-language-override:'TRK';src:url(data:,{turkish})}}@font-face{{font-family:T;src:url(data:,{turkish})}} span{{display:inline-block;font:100px T}} .r{{font-family:R}}</style>
        <p><span id=a style='font-family:H'>AA</span></p><p><span id=b style='font-family:N'>AA</span></p><p><span id=c class=r>oo</span></p><p><span id=d class=r style='font-language-override:\"DEU\"'>oo</span></p>
        <p><span id=e style='font-language-override:\"TRK\"' lang=de>oo</span></p><p><span id=f>oo</span></p><math id=g style='font:100px T;font-language-override:\"TRK\"'><mtext>oo</mtext></math>
        <script>function show() {{ document.title = 'abcdefg'.split('').map(function(id) {{ return Math.round(document.getElementById(id).getBoundingClientRect().width); }}).join(' '); }}
        onload = function() {{ show(); setTimeout(function() {{ document.getElementById('f').style.fontLanguageOverride = '\"TRK\"'; document.getElementById('e').style.fontLanguageOverride = 'normal'; show(); }}, 100); }};</script>");
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the first widths", |app| app.document.title == "156 136 140 120 140 120 140");
        wait(app, "the new widths", |app| app.document.title == "156 136 140 120 120 140 140");
    });
}

/// Pictures with red text, each alone on a page.
const PICTURES: [&str; 5] = [
    "<svg width=300 height=60 fill=#ff0000><text y=40 font-size=40 font-family=Late,Known>AVAVAV</text></svg>",
    // It moves only at first and then stays.
    "<svg width=300 height=60 fill=#ff0000><text y=40 font-size=40 font-family=Late,Known>AVAVAV</text><rect width=9 height=9 y=50 fill=blue><animate attributeName=x to=90 dur=.1s fill=freeze /></rect></svg>",
    "<math><mtext><svg width=300 height=60 fill=#ff0000><text y=40 font-size=40 font-family=Late,Known>AVAVAV</text></svg></mtext></math>",
    "<math style='color:#ff0000;font-size:40px;font-family:Late,Known'><mtext>AVAVAV</mtext></math>",
    "<math style='color:#ff0000;font-size:40px'><mtext><math style='font-family:Late,Known'><mtext>AVAVAV</mtext></math></mtext></math>",
];

fn embedded() -> String { fixture_font().iter().map(|byte| format!("%{byte:02x}")).collect() }

/// The other font of the page has smaller letters.
fn pictured(face: &str, picture: &str) -> String {
    let known = embedded();
    format!("<!doctype html><title>Page</title><style>@font-face{{font-family:Late;{face}}}@font-face{{font-family:Known;size-adjust:50%;src:url(data:,{known})}}</style><p style='height:120px'></p><p>{picture}</p>")
}

/// How much red the picture has with its font.
fn finished(app: &mut App, picture: &str) -> usize {
    let site = Site::new(&[("/ready", "", &pictured(&format!("src:url(data:,{})", embedded()), picture))]);
    site.open(app, "/ready");
    wait(app, picture, |app| !app.is_loading() && red(app) > 100);
    poll(app, 150);
    red(app)
}

#[test]
fn text_of_pictures_waits_unseen_for_its_font() {
    both(|app| for picture in PICTURES {
        let ready = finished(app, picture);
        let site = Site::new(&[("/page", "", &pictured("src:url(/held.ttf)", picture))]);
        site.open(app, "/page");
        wait(app, picture, |_| site.count("/held.ttf") == 1);
        poll(app, 200);
        assert_eq!(red(app), 0, "{picture}");
        site.release();
        wait(app, picture, |app| red(app) == ready && !app.is_loading());
        assert_eq!(site.count("/held.ttf"), 1);
    });
}

#[test]
fn text_of_pictures_appears_when_the_time_is_over() {
    let all = PICTURES.concat();
    both(|app| {
        let ready = finished(app, &all);
        let site = Site::new(&[("/page", "", &pictured("src:url(/held.ttf)", &all)), ("/missing", "", &pictured("src:url(/missing.ttf)", &all))]);
        site.open(app, "/missing");
        wait(app, "the pictures without the font", |app| app.location.display().ends_with("/missing") && !app.is_loading() && red(app) != ready && red(app) > 100);
        poll(app, 150);
        let other = red(app);
        let start = Instant::now();
        site.open(app, "/page");
        wait(app, "the request", |_| site.count("/held.ttf") == 1);
        poll(app, 200);
        unseen(app, start);
        wait(app, "all pictures in the other font", |app| red(app) == other);
        assert!(start.elapsed() >= PERIOD, "{:?}", start.elapsed());
        site.release();
        wait(app, "all pictures with the font", |app| red(app) == ready && !app.is_loading());
    });
}

#[test]
fn text_of_pictures_follows_the_display_of_its_face() {
    both(|app| for picture in PICTURES {
        let ready = finished(app, picture);
        let site = Site::new(&[("/swap", "", &pictured("font-display:swap;src:url(/held.ttf)", picture)), ("/missing", "", &pictured("src:url(/missing.ttf)", picture)),
            ("/other", "", &pictured("src:url(/held-too.ttf);unicode-range:U+58", picture))]);
        // Without a request, or after one that failed, nothing waits.
        in_time(picture, || {
            site.requests.lock().unwrap().clear();
            let quick = ["/other", "/missing"].map(|path| {
                let start = Instant::now();
                site.open(app, path);
                wait(app, picture, |app| app.location.display().ends_with(path) && !app.is_loading() && red(app) > 100);
                start.elapsed() < Duration::from_millis(2500)
            });
            assert_eq!((site.count("/missing.ttf"), site.count("/held-too.ttf")), (1, 0));
            quick == [true; 2]
        });
        site.open(app, "/swap");
        wait(app, picture, |app| site.count("/held.ttf") == 1 && red(app) > 100);
        poll(app, 60);
        assert_ne!(red(app), ready, "{picture}");
        site.release();
        wait(app, picture, |app| red(app) == ready && !app.is_loading());
    });
}

#[test]
#[cfg(windows)]
fn local_sources_name_one_installed_font() {
    // The title has the elements whose text is as wide as that of the element
    // that they name.
    let faces = "@font-face{font-family:A;src:local('arial bold'),url(/missing.ttf)}@font-face{font-family:B;src:local(Arial-BoldMT)}
        @font-face{font-family:C;font-weight:700;src:local(ArialMT)}@font-face{font-family:D;src:local(Arial Black)}
        @font-face{font-family:E;src:local(Helvetica),local('sans-serif'),local('Arial Fett'),local(Arial Regular),local(Cambria),url(/open.ttf)}";
    let known = page(faces, "");
    let texts: String = [("a", "A", "bold"), ("b", "B", "bold"), ("c", "C;font-weight:700", "usual"), ("d", "D", "black"), ("e", "E", "known"), ("f", "F", "bold")]
        .map(|(id, family, like)| format!("<p><span class=text id={id} title={like} style='font-family:{family}'>AVAVAV</span></p>")).concat();
    let like = "<p><span id=usual style='font-family:Arial'>AVAVAV</span></p><p><span id=bold style='font-family:Arial;font-weight:700'>AVAVAV</span></p>
        <p><span id=black style='font-family:Arial Black'>AVAVAV</span></p>";
    let script = "<script>
        var added = ''; new FontFace('F', 'local(\"Arial Bold\")').load().then(function(face) { document.fonts.add(face); added = ' added'; });
        new FontFace('G', 'local(Helvetica)').load().then(null, function() { added += ' refused'; });
        function width(id) { return document.getElementById(id).offsetWidth; }
        show = function() {
            var found = '';
            document.querySelectorAll('.text').forEach(function(text) { if (text.offsetWidth === width(text.title)) found += text.id; });
            var all = [width('usual'), width('bold'), width('black'), width('known')], apart = all.every(function(own, at) { return all.indexOf(own) === at; });
            document.title = '[' + found + ']' + (apart ? ' apart' : ' widths ' + all.join()) + (added.indexOf('added') < 0 ? '' : ' added') + (added.indexOf('refused') < 0 ? '' : ' refused') + (loaded ? ' loaded' : '');
        }; setInterval(function() { show(); }, 10);</script>";
    let source = format!("{known}{texts}{like}{script}").replace("setInterval(show, 10);", "");
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        app.use_system_fonts();
        site.open(app, "/page");
        wait(app, "the fonts", |app| app.document.title == "[abcdef] apart added refused loaded" && app.test_page_loaded());
        assert_eq!((site.count("/open.ttf"), site.count("/missing.ttf")), (1, 0));
    });
}

#[test]
#[cfg(windows)]
fn keywords_and_quoted_names_lead_to_different_fonts() {
    let faces = "@font-face{font-family:'serif';src:url(/open.ttf)}@font-face{font-family:'Stra\\df e';src:url(/near.ttf)}@font-face{font-family:sans-serif;src:url(/missing.ttf)}";
    // Those with a file of the page, then those with an installed font.
    let lists = [("a", "\"serif\""), ("b", "STRASSE"), ("c", "generic(fangsong),\"serif\",serif"), ("d", "ui-rounded,\"Serif\""), ("e", "\"serif\";font-family:menu"), ("f", "Arial;font:40px \"serif\"")];
    let others = [("u", "serif"), ("v", "generic(kai),serif,\"serif\""), ("w", "Serif;font-family:generic(serif)")];
    let body: String = lists.iter().chain(&others).map(|(id, list)| late(id, list)).collect();
    let drawing = |id: &str, list: &str| format!("<svg width=400 height=50><text id={id} y=40 font-size=40 font-family='{list}'>AVAVAV</text></svg>");
    let likes = "<p><span id=times style='font-family:Times New Roman'>AVAVAV</span></p><p><span id=comic style='font-family:Comic Sans MS'>AVAVAV</span></p>
        <p><span id=fantasy style='font-family:fantasy'>AVAVAV</span></p>";
    let script = "<script>
        function width(id) { return document.getElementById(id).offsetWidth; }
        function drawn(id) { return Math.round(document.getElementById(id).getComputedTextLength()); }
        var before = show;
        show = function() {
            before();
            var same = width('u') === width('times') && width('v') === width('times') && width('w') === width('times') && width('times') !== width('known');
            document.title += (same ? ' installed' : '') + (width('fantasy') === width('comic') ? ' fantasy' : '') + (Math.abs(drawn('x') - width('known')) <= 1 && Math.abs(drawn('y') - width('times')) <= 1 ? ' drawn' : '');
        }; setInterval(function() { show(); }, 10);</script>";
    let source = format!("{}{likes}{}{}{script}", page(faces, &body).replace("setInterval(show, 10);", ""), drawing("x", "generic(kai), \"serif\""), drawing("y", "serif"));
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        app.use_system_fonts();
        site.open(app, "/page");
        // One of the addresses leads to the other.
        wait(app, "the fonts", |app| app.document.title == "[abcdef] loaded installed fantasy drawn" && app.test_page_loaded());
        assert_eq!((site.count("/open.ttf"), site.count("/near.ttf"), site.count("/missing.ttf")), (2, 1, 0));
    });
}

/// Boxes take their size from a font that no text needs, and follow it when it
/// arrives, for the layout and for scripts.
#[test]
fn sizes_in_units_of_a_font_change_when_it_arrives() {
    let boxes: String = ["Known", "Late"].iter().map(|family| format!(
        "<div class={family} style='font:40px {family};width:10cap;height:2lh'></div><svg class={family} style='font:40px {family}' width=300 height=20><rect width='5cap' height='20' fill='#00f'/></svg>")).collect();
    let source = page("@font-face{font-family:Late;font-display:swap;src:url(/held.ttf)}", &boxes).replace("function show() {", "function show() {
        var sizes = ['Known', 'Late'].map(function(name) { var box = document.querySelector('div.' + name); return [box.offsetWidth, box.offsetHeight, getComputedStyle(box).width, document.querySelector('rect').getBBox().width].join(); });
        document.title = (sizes[0] === sizes[1] ? 'same' : 'other') + (loaded ? ' loaded' : ''); return;");
    let blue = |app: &App| painted(app).iter().filter(|pixel| **pixel == 0x0000ff).count();
    both(|app| {
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the sizes without the font", |app| app.document.title == "other" && site.count("/held.ttf") == 1);
        poll(app, 60);
        let before = blue(app);
        site.release();
        wait(app, "the font", |app| app.document.title == "same loaded" && app.test_page_loaded());
        poll(app, 40);
        assert!(before > 0 && blue(app) != before, "{before} {}", blue(app));
        assert_eq!(site.count("/held.ttf"), 1);
    });
}

/// The width of text, the places in it, its lines, its baseline and its ink
/// follow the same measures of an installed font as the units.
#[cfg(windows)]
#[test]
fn text_lines_places_and_ink_agree_with_the_units_of_a_font() {
    const FAMILIES: [&str; 5] = ["Arial", "Times New Roman", "Consolas", "Georgia", "Segoe UI"];
    let rows: String = FAMILIES.iter().map(|family| format!("<div class=row style='font:40px {family}'><span class=text>0000000000</span><p class=width></p><p class=line></p></div>")).collect();
    let inks: String = FAMILIES.iter().map(|family| format!("<div style='font:50px {family};height:72px'><b style='background:#0000ff;height:1cap'></b><i>H</i><b style='background:#00ff00;height:1ex'></b><u>x</u></div>")).collect();
    let source = format!("<!doctype html><title>Waiting</title><style>body{{margin:0}}p{{margin:0}}.text{{display:inline-block}}.width{{width:10ch;height:1px}}.line{{width:9px;height:1lh}}
        b{{display:inline-block;width:20px}}i{{color:#ff0000;font-style:normal}}u{{color:#ff00ff;text-decoration:none}}</style><body>{inks}{rows}<script>
        onload = function() {{
            var wrong = '';
            document.querySelectorAll('.row').forEach(function(row, at) {{
                var text = row.querySelector('.text'), width = row.querySelector('.width').getBoundingClientRect().width, line = row.querySelector('.line').getBoundingClientRect().height;
                var place = document.createRange(); place.setStart(text.firstChild, 0); place.setEnd(text.firstChild, 5);
                var found = [text.getBoundingClientRect().width - width, 2 * place.getBoundingClientRect().width - width, text.getBoundingClientRect().height - line];
                if (found.some(function(part) {{ return Math.abs(part) > 1.01; }})) wrong += at + ':' + found.join() + ' ';
            }});
            document.title = 'done ' + wrong;
        }};</script></body>");
    both(|app| {
        app.use_system_fonts();
        app.resize(700, 1100);
        let site = Site::new(&[("/page", "", &source)]);
        site.open(app, "/page");
        wait(app, "the measures", |app| app.document.title.starts_with("done") && app.test_page_loaded());
        assert_eq!(app.document.title.trim_end(), "done");
        poll(app, 60);
        let own;
        let canvas = match app.native_page_frame() { Some(frame) => &frame.canvas, None => { own = app.draw(); &own } };
        // The rows of the page that have a color as strong as this.
        let rows = |color: u32| -> Vec<bool> {
            canvas.pixels.chunks(canvas.width).map(|row| row.iter().any(|pixel| pixel & 0xffffff == color)).collect()
        };
        let runs = |color: u32| -> Vec<[usize; 2]> {
            let mut runs: Vec<[usize; 2]> = Vec::new();
            for (at, _) in rows(color).iter().enumerate().filter(|(_, has)| **has) {
                match runs.last_mut().filter(|last| last[1] == at) { Some(last) => last[1] += 1, None => runs.push([at, at + 1]) }
            }
            runs
        };
        for (box_color, ink) in [(0x0000ff, 0xff0000), (0x00ff00, 0xff00ff)] {
            let (boxes, letters) = (runs(box_color), runs(ink));
            assert_eq!((boxes.len(), letters.len()), (FAMILIES.len(), FAMILIES.len()), "{boxes:?} {letters:?}");
            for ((family, own), letter) in FAMILIES.iter().zip(&boxes).zip(&letters) {
                assert!((0..2).all(|end| own[end].abs_diff(letter[end]) <= 1), "{family}: {own:?} {letter:?}");
            }
        }
    });
}
