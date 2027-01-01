//! Whole pages in the page process of their tab. They show and answer what
//! they do on a thread of the window.
use crate::app::page_presentation::frame_changes::SIZES;
use crate::wire::{Output, Wire};
use super::*;
use crate::app::session::{Limits, Session};
use crate::loader::page_process::{lines};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// A site that knows a few files. `/echo` answers with the cookies of the
/// request. `/slow` never answers, and counts who has given up.
/// How many requests for `/slow` have come, and how many have been given up.
#[derive(Default)]
struct Slow { came: AtomicUsize, left: AtomicUsize, paths: std::sync::Mutex<Vec<String>> }

struct Site { address: std::net::SocketAddr, stop: Arc<AtomicBool>, slow: Arc<Slow>, thread: Option<std::thread::JoinHandle<()>> }

impl Site {
    fn new(files: &'static [(&'static str, &'static str, &'static [u8])]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (address, stop, slow) = (listener.local_addr().unwrap(), Arc::new(AtomicBool::new(false)), Arc::<Slow>::default());
        let (stopped, gone) = (stop.clone(), slow.clone());
        let thread = std::thread::spawn(move || for stream in listener.incoming() {
            if stopped.load(Ordering::Relaxed) { return; }
            let Ok(stream) = stream else { continue };
            let gone = gone.clone();
            std::thread::spawn(move || answer(stream, files, &gone));
        });
        Self { address, stop, slow, thread: Some(thread) }
    }
    /// How often a file was asked for.
    fn asked(&self, path: &str) -> usize { self.slow.paths.lock().unwrap().iter().filter(|asked| *asked == path).count() }
    fn at(&self, path: &str) -> crate::navigation::Location {
        crate::navigation::address(&format!("http://{}{path}", self.address), &crate::navigation::Location::home()).unwrap()
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}

fn answer(mut stream: TcpStream, files: &[(&str, &str, &[u8])], slow: &Slow) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let (mut request, mut part) = (Vec::new(), [0; 2048]);
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut part) { Ok(count) if count > 0 => request.extend_from_slice(&part[..count]), _ => return }
    }
    let request = String::from_utf8_lossy(&request).into_owned();
    let path = request.split(' ').nth(1).unwrap_or("/").split('?').next().unwrap_or("/");
    slow.paths.lock().unwrap().push(path.to_owned());
    if path == "/slow" {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        slow.came.fetch_add(1, Ordering::Relaxed);
        if matches!(stream.read(&mut part), Ok(0)) { slow.left.fetch_add(1, Ordering::Relaxed); }
        return;
    }
    let cookies = request.lines().find_map(|line| line.strip_prefix("Cookie: ")).unwrap_or("none").to_owned();
    let (status, kind, body) = match files.iter().find(|file| file.0 == path) {
        Some((_, kind, body)) => ("200 OK", *kind, body.to_vec()),
        None if path == "/echo" => ("200 OK", "text/plain", cookies.into_bytes()),
        None => ("404 Not Found", "text/plain", Vec::new()),
    };
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nSet-Cookie: seen=yes\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
}

/// Runs a journey with a page on a thread, and with one in its page process.
fn in_both(run: impl Fn(&mut App)) {
    let blank = Site::new(&[("/", "text/html", b"<title>blank</title>")]);
    for there in [false, true] {
        let app = App::new();
        let side = app.page_side;
        if there { lines::move_pages(side); }
        let mut session = Session::adopt(Box::new(app), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(640, 480);
            app.navigate_location(blank.at("/"), true);
            title(app, "blank");
            assert!(app.native_page_active());
            assert_eq!(lines::to_page(side).flatten().is_some(), there, "the page is where it should be");
            run(app);
        }).unwrap();
    }
}

#[track_caller]
fn until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let start = Instant::now();
    loop {
        app.poll_load();
        app.poll_page_timer();
        if done(app) { return; }
        assert!(start.elapsed() < Duration::from_secs(20), "{what}: title {:?}, status {:?}", app.title(), app.status);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[track_caller]
fn title(app: &mut App, title: &str) { until(app, title, |app| app.document.title == title); }

#[test]
fn a_page_loads_and_runs_in_its_page_process() {
    let site = Site::new(&[
        ("/", "text/html", b"<!doctype html><title>markup</title><link rel=stylesheet href=/a.css><p id=p>Text</p><script src=/a.js></script>"),
        ("/a.css", "text/css", b"p{width:123px}"),
        ("/a.js", "text/javascript", b"var n=0;var t=setInterval(function(){if(++n==3){clearInterval(t);document.title='done '+document.getElementById('p').offsetWidth}},5)"),
    ]);
    in_both(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "done 123");
        assert_eq!(app.location, site.at("/"));
    });
}

/// Tabs whose pages are in their page processes, and one with a page on a thread.
fn tabs() -> (Session, [super::super::session::TabId; 3]) {
    let app = App::new();
    lines::move_pages(app.page_side);
    let mut session = Session::adopt(Box::new(app), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let first = session.active(window).unwrap().unwrap();
    let others = [session.new_tab(window).unwrap(), session.new_tab(window).unwrap()];
    session.with_tab(others[0], |app| lines::move_pages(app.page_side)).unwrap();
    (session, [first, others[0], others[1]])
}

#[track_caller]
fn all(session: &mut Session, what: &str, mut done: impl FnMut(&mut Session) -> bool) {
    let start = Instant::now();
    while !done(session) {
        session.poll(64).unwrap();
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn shows(session: &mut Session, tab: super::super::session::TabId, title: &str) -> bool { session.with_tab(tab, |app| app.document.title == title).unwrap() }

#[test]
fn a_page_in_its_process_answers_input_and_keeps_its_history() {
    let site = Site::new(&[
        ("/", "text/html", b"<!doctype html><title>first</title><style>body{margin:0}input,button{display:block;width:200px;height:40px}</style>\
            <input id=i><button id=b>Go</button><script>var i=document.getElementById('i');i.oninput=function(){document.title='typed '+i.value};\
            document.getElementById('b').onclick=function(e){document.title='clicked '+e.isTrusted+' '+i.value;location.hash='x'};\
            onhashchange=function(){document.title+=' '+(location.hash||'none')}</script>"),
        ("/next", "text/html", b"<!doctype html><title>next</title><script>document.title='next '+history.length</script>"),
    ]);
    in_both(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "first");
        until(app, "the first frame", |app| app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
        let top = app.content_top();
        app.pointer_down(20, top + 20, false);
        app.pointer_up(20, top + 20);
        for letter in "ab".chars() { app.text_input(letter); }
        title(app, "typed ab");
        app.pointer_down(20, top + 60, false);
        app.pointer_up(20, top + 60);
        title(app, "clicked true ab #x");
        app.navigate_location(site.at("/next"), true);
        until(app, "the next page", |app| app.document.title.starts_with("next "));
        // Back to the same document, and in it to its first entry.
        app.key(0x25, false, false, true);
        until(app, "the page before", |app| app.location.url.as_ref().is_some_and(|url| url.path == "/") && !app.is_loading());
        assert_eq!(app.location.fragment.as_deref(), Some("x"));
    });
}

#[test]
fn a_page_in_its_process_asks_the_window_for_its_cookies() {
    let site = Site::new(&[
        ("/", "text/html", b"<title>first</title><script>var before=document.cookie;document.cookie='own=1';\
            fetch('/echo',{referrerPolicy:'no-referrer'}).then(function(r){return r.text()}).then(function(sent){document.title=[before,document.cookie,sent].join('|')})</script>"),
    ]);
    in_both(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "seen=yes|seen=yes; own=1|seen=yes; own=1");
    });
}

#[test]
fn records_go_with_their_owner_on_the_other_side() {
    use crate::loader::page_process::tests::told;
    let site = Site::new(&[("/", "text/html", b"<title>first</title><script>document.title='ready '+location.hash+location.search</script>")]);
    let (mut session, tabs) = tabs();
    session.with_tab(tabs[0], |app| for turn in 0..3 {
        let mut target = site.at("/");
        target.url.as_mut().unwrap().query = Some(format!("{turn}"));
        app.navigate_location(target, true);
        title(app, &format!("ready ?{turn}"));
        // The window has let go of the document that started, and the page of
        // the cookies of the one before.
        until(app, "one door", |app| crate::cookies::doors(app.page_side) == 1);
        until(app, "no document", |app| told(app.page_side, "documents") == 0);
    }).unwrap();
}

#[test]
fn a_stop_reaches_a_load_that_only_computes_in_a_page_process() {
    use crate::loader::page_process::tests::told;
    let site = Site::new(&[("/", "text/html", b"<title>first</title><p data-test-load=waits>"), ("/next", "text/html", b"<title>next</title>")]);
    let (mut session, tabs) = tabs();
    session.with_tab(tabs[0], |app| {
        app.navigate_location(site.at("/next"), true);
        title(app, "next");
        app.navigate_location(site.at("/"), true);
        until(app, "the load", |app| told(app.page_side, "loads") == 1);
        app.stop_loading();
        until(app, "the end of the load", |app| told(app.page_side, "loads") == 0);
        assert_eq!(app.document.title, "next");
    }).unwrap();
}

#[test]
fn a_page_in_its_process_ends_the_requests_of_its_window() {
    let site = Site::new(&[
        ("/", "text/html", b"<title>first</title><script>var x=new XMLHttpRequest();x.open('GET','/slow');x.onabort=function(){\
            fetch('/echo',{referrerPolicy:'no-referrer'}).then(function(r){document.title='aborted '+r.status})};x.send();onhashchange=function(){x.abort()}</script>"),
    ]);
    in_both(|app| {
        let before = site.slow.left.load(Ordering::Relaxed);
        app.navigate_location(site.at("/"), true);
        until(app, "the request", |_| site.slow.came.load(Ordering::Relaxed) == before + 1);
        let mut target = site.at("/");
        target.fragment = Some("abort".into());
        app.navigate_location(target, true);
        title(app, "aborted 200");
        until(app, "the end of the connection", |_| site.slow.left.load(Ordering::Relaxed) == before + 1);
    });
}

#[test]
fn a_script_without_end_in_a_page_process_is_stopped() {
    let site = Site::new(&[
        ("/", "text/html", b"<title>first</title><script>onload=function(){setTimeout(function(){document.title='runs';setTimeout(function(){for(;;){}},0)},0)}</script>"),
        ("/next", "text/html", b"<title>next</title><script>document.title='goes on'</script>"),
    ]);
    in_both(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "runs");
        app.navigate_location(site.at("/next"), true);
        title(app, "goes on");
    });
}

#[test]
fn channels_reach_pages_in_other_processes_and_on_threads() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title><script>var c=new BroadcastChannel('all'),heard=[];c.onmessage=function(e){\
        heard.push(e.data);document.title=heard.sort().join()};onhashchange=function(){c.postMessage(location.hash.slice(1))};document.title='ready'</script>")]);
    let (mut session, tabs) = tabs();
    for tab in tabs { session.with_tab(tab, |app| app.navigate_location(site.at("/"), true)).unwrap(); }
    all(&mut session, "three pages", |session| tabs.iter().all(|tab| shows(session, *tab, "ready")));
    for (at, tab) in tabs.into_iter().enumerate() {
        let mut target = site.at("/");
        target.fragment = Some(format!("m{at}"));
        session.with_tab(tab, |app| app.navigate_location(target, true)).unwrap();
    }
    all(&mut session, "each message in both other tabs", |session| ["m1,m2", "m0,m2", "m0,m1"].iter().zip(tabs).all(|(heard, tab)| shows(session, tab, heard)));
    let places = tabs.map(|tab| session.with_tab(tab, |app| lines::to_page(app.page_side).flatten().is_some()).unwrap());
    assert_eq!(places, [true, true, false]);
}

#[test]
fn a_page_in_its_process_runs_its_last_script_when_its_tab_closes() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title><script>addEventListener('pagehide',function(){document.cookie='last='+document.title});addEventListener('pageshow',function(){document.title='ready'})</script>")]);
    let (mut session, tabs) = tabs();
    let url = site.at("/").url.unwrap();
    // The page of the last tab is on a thread.
    for tab in [tabs[2], tabs[0]] {
        session.with_tab(tab, |app| app.navigate_location(site.at("/"), true)).unwrap();
        all(&mut session, "the page", |session| shows(session, tab, "ready"));
        let cookies = session.with_tab(tab, |app| app.cookies.clone()).unwrap();
        assert!(!cookies.document(&url).contains("last"));
        let ended = (tab == tabs[0]).then(|| crate::loader::page_process::tests::watch(session.with_tab(tab, |app| app.page_side).unwrap()));
        session.close_tab(tab).unwrap();
        let what = format!("the cookie of the last script, {}", if tab == tabs[0] { "there" } else { "here" });
        all(&mut session, &what, |_| cookies.document(&url).contains("last=ready"));
        cookies.set_document(&url, "last=; max-age=0").unwrap();
        // The process was only kept for that script.
        if let Some(ended) = ended { all(&mut session, "the end of the process", |_| ended()); }
    }
}

/// The browser itself chooses nothing for a tab.
#[test]
fn every_tab_of_a_window_has_a_page_process_of_its_own() {
    use crate::loader::page_process::tests::{kill, running};
    let site = Site::new(&[("/", "text/html", b"<title>first</title><p>Text<script>document.title='shown'</script>"),
        ("/next", "text/html", b"<title>second</title><script>document.title='next'</script>")]);
    super::PROCESSES.set(true);
    // The first tab has decoded something before its window took it over.
    let app = App::new();
    let start = b"P3 1 1 255 255 0 0";
    crate::loader::page_decode::decode(app.page_side, crate::loader::page_decode::Picture((&start[..]).into()), &|| Ok(())).unwrap();
    let mut session = Session::adopt(Box::new(app), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let mut tabs = vec![session.active(window).unwrap().unwrap()];
    for _ in 0..2 { tabs.push(session.new_tab(window).unwrap()); }
    for &tab in &tabs { session.with_tab(tab, |app| app.navigate_location(site.at("/"), true)).unwrap(); }
    for &tab in &tabs { all(&mut session, "each page", |session| shows(session, tab, "shown")); }
    let sides: Vec<_> = tabs.iter().map(|&tab| session.with_tab(tab, |app| app.page_side).unwrap()).collect();
    let mut processes: Vec<u32> = sides.iter().map(|&side| running(side).expect("a page process")).collect();
    assert!(!processes.contains(&std::process::id()));
    processes.sort_unstable();
    processes.dedup();
    assert_eq!(processes.len(), 3, "each tab has its own");
    kill(sides[1]);
    all(&mut session, "the message of the tab", |session| session.with_tab(tabs[1], |app| app.failed && app.status.contains("ended unexpectedly")).unwrap());
    // The window and the other tabs still answer, and this one opens again.
    for tab in [tabs[0], tabs[2], tabs[1]] {
        session.with_tab(tab, |app| { assert_eq!(app.failed, tab == tabs[1]); app.navigate_location(site.at("/next"), true); }).unwrap();
        all(&mut session, "the next page", |session| shows(session, tab, "next"));
    }
    session.close_tab(tabs[1]).unwrap();
    assert!(lines::to_page(sides[1]).is_none(), "nothing is left of a closed tab");
    super::PROCESSES.set(false);
}

#[test]
fn a_closed_page_that_never_answers_ends_with_its_process() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title><script>document.title='never answers'</script>")]);
    let (mut session, tabs) = tabs();
    session.with_tab(tabs[0], |app| app.navigate_location(site.at("/"), true)).unwrap();
    all(&mut session, "the page", |session| shows(session, tabs[0], "never answers"));
    let ended = crate::loader::page_process::tests::watch(session.with_tab(tabs[0], |app| app.page_side).unwrap());
    session.closing_time = Duration::from_millis(300);
    let closed = Instant::now();
    session.close_tab(tabs[0]).unwrap();
    assert!(session.poll_closed_pages(), "the page had time for its last script");
    // The browser can end only when no page is left.
    while session.poll_closed_pages() {
        assert!(closed.elapsed() < Duration::from_secs(20), "the closed page is still there");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(closed.elapsed() >= Duration::from_millis(300));
    all(&mut session, "the end of the process", |_| ended());
    // The other tabs go on.
    session.with_tab(tabs[1], |app| app.navigate_location(site.at("/"), true)).unwrap();
    all(&mut session, "another tab", |session| shows(session, tabs[1], "never answers"));
}

/// Its page thread does nothing any more once it has shown this.
const HANGS: &[u8] = b"<title>first</title><script>onbeforeunload=function(){return 'stay'};document.title='hangs after this frame'</script>";

#[test]
fn a_tab_leaves_a_page_that_does_not_answer() {
    let site = Site::new(&[("/", "text/html", ENTRIES), ("/hangs", "text/html", HANGS), ("/next", "text/html", ENTRIES)]);
    let time = Duration::from_millis(400);
    super::TEST_LEAVING_TIME.set(Some(time));
    // To another address, back, and to the same one.
    for (way, shown) in [("next", "/next null 4"), ("back", "/ null 3"), ("reload", "hangs after this frame")] {
        there(|app| {
            app.navigate_location(site.at("/"), true);
            title(app, "/ null 2");
            app.navigate_location(site.at("/hangs"), true);
            title(app, "hangs after this frame");
            let process = crate::loader::page_process::tests::running(app.page_side);
            let start = Instant::now();
            match way { "next" => app.navigate_location(site.at("/next"), true), "back" => drop(app.key(0x25, false, false, true)), _ => app.reload() }
            until(app, way, |app| app.document.title == shown && !app.failed && crate::loader::page_process::tests::running(app.page_side) != process);
            assert!(start.elapsed() >= time, "{way}: the page had time to answer");
        });
    }
    super::TEST_LEAVING_TIME.set(None);
}

#[test]
fn a_page_that_hangs_while_another_one_loads_does_not_keep_the_tab() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title><script>onpagehide=onbeforeunload=function(){};setTimeout(function(){document.title='hangs after this frame'},700);document.title='shown'</script>"),
        ("/late", "text/html", b"<title>late</title><script>document.title='late page'</script>"), ("/next", "text/html", ENTRIES)]);
    super::TEST_LEAVING_TIME.set(Some(Duration::from_millis(400)));
    there(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "hangs after this frame");
        // As if the page had allowed it before.
        app.start_checked_request(super::super::beforeunload::NavigationRequest { location: site.at("/late"), kind: super::super::NavigationKind::New,
            mode: crate::http::FetchMode::Normal, request: crate::http::Request::Get, form_policy: None, link_origin: None, link_policy: None, native_form_origin: None, local: false });
        until(app, "the end of the page", |app| !app.native_page_active() && app.history.local().is_some());
        assert!(app.failed && app.status.contains("ended unexpectedly"), "{}", app.status);
        app.navigate_location(site.at("/next"), true);
        title(app, "/next null 3");
    });
    super::TEST_LEAVING_TIME.set(None);
}

#[test]
fn a_tab_closes_when_its_page_does_not_answer() {
    let site = Site::new(&[("/hangs", "text/html", HANGS)]);
    super::TEST_LEAVING_TIME.set(Some(Duration::from_millis(400)));
    there(|app| {
        app.navigate_location(site.at("/hangs"), true);
        title(app, "hangs after this frame");
        let id = app.start_close_preflight().unwrap();
        until(app, "the answer for the window", |app| app.close_preflight_state(id) != super::super::beforeunload::CloseCheck::Pending);
        assert!(app.close_preflight_state(id) == super::super::beforeunload::CloseCheck::Allowed);
    });
    super::TEST_LEAVING_TIME.set(None);
}

#[test]
fn a_page_that_answers_is_asked_and_keeps_its_process() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title><button>b</button><script>var n=0;onbeforeunload=function(e){e.preventDefault();return 'stay'};document.title='shown'</script>"), ("/next", "text/html", ENTRIES)]);
    super::TEST_LEAVING_TIME.set(Some(Duration::from_millis(400)));
    there(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "shown");
        let process = crate::loader::page_process::tests::running(app.page_side);
        // Only a page that the user has used may ask.
        app.pointer_down(200, app.content_top() + 150, false);
        app.pointer_up(200, app.content_top() + 150);
        app.visibility.visible = true;
        app.navigate_location(site.at("/next"), true);
        let mut question = None;
        until(app, "the question for the user", |app| { question = app.take_beforeunload_prompt(); question.is_some() });
        // The user may think longer than a page.
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(900) { app.poll_load(); std::thread::sleep(Duration::from_millis(5)); }
        assert_eq!(crate::loader::page_process::tests::running(app.page_side), process);
        app.confirm_beforeunload(question.unwrap(), false);
        assert!(app.document.title == "shown" && !app.failed);
    });
    super::TEST_LEAVING_TIME.set(None);
}

#[test]
fn a_page_does_not_open_in_the_window_when_its_process_cannot_start() {
    use crate::loader::page_process::tests::MISSING;
    let site = Site::new(&[("/", "text/html", b"<title>first</title><script>document.title='shown'</script>")]);
    let (mut session, tabs) = tabs();
    let side = session.with_tab(tabs[0], |app| app.page_side).unwrap();
    MISSING.lock().unwrap().push(side);
    session.with_tab(tabs[0], |app| {
        app.navigate_location(site.at("/"), true);
        until(app, "the answer", |app| !app.is_loading() && app.failed);
        assert!(app.status.contains("Cannot start the page process"), "{}", app.status);
        assert!(!app.native_page_active() && app.scripting.is_none());
        assert_ne!(app.document.title, "shown");
        // The load has failed already. A page that is loaded has no other way.
        assert!(app.reserve_initial_native_page().is_err_and(|error| error.contains("Cannot start the page process")));
    }).unwrap();
    MISSING.lock().unwrap().retain(|other| *other != side);
    // The next try starts one.
    session.with_tab(tabs[0], |app| app.navigate_location(site.at("/"), true)).unwrap();
    all(&mut session, "the page", |session| shows(session, tabs[0], "shown"));
}

const FILM: &[u8] = include_bytes!("../tools/fixtures/scene-intra.ivf");

#[test]
fn a_page_in_its_process_and_its_window_control_one_film() {
    let site = Site::new(&[("/film.ivf", "video/x-ivf", FILM), ("/", "text/html", b"<!doctype html><title>first</title><style>body{margin:0}button{display:block;width:200px;height:40px}</style>\
        <button id=b>Play</button><video id=v src=/film.ivf controls width=64 height=48></video><script>\
        var v=document.getElementById('v');v.addEventListener('playing',function(){document.title='plays '+v.videoWidth;setTimeout(function(){v.pause()},50)});\
        v.addEventListener('pause',function(){document.title+=', pauses '+(v.currentTime>0)});\
        v.addEventListener('canplay',function(){document.title='ready'});document.getElementById('b').onclick=function(){v.play()}</script>")]);
    in_both(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "ready");
        until(app, "the first frame", |app| app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
        let top = app.content_top();
        app.pointer_down(20, top + 20, false);
        app.pointer_up(20, top + 20);
        title(app, "plays 64, pauses true");
        until(app, "the window pauses too", |app| app.media_report().contains("paused=true"));
        let (side, open) = (app.page_side, crate::media_tasks::there::open);
        assert_eq!(open(side), 1);
        if lines::to_page(side).is_some() {
            crate::loader::page_process::tests::kill(side);
            until(app, "the end of the line", |_| open(side) == 0);
        }
    });
}

#[test]
fn a_page_process_that_ends_takes_only_its_own_page_with_it() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title><script>var n=0;setInterval(function(){document.title='turn '+(++n%2)},5)</script>")]);
    let (mut session, tabs) = tabs();
    for tab in tabs { session.with_tab(tab, |app| app.navigate_location(site.at("/"), true)).unwrap(); }
    let runs = |session: &mut Session, tab| { all(session, "a page that runs", |session| shows(session, tab, "turn 0")); all(session, "a page that goes on", |session| shows(session, tab, "turn 1")); };
    for tab in tabs { runs(&mut session, tab); }
    let side = session.with_tab(tabs[0], |app| app.page_side).unwrap();
    crate::loader::page_process::tests::kill(side);
    all(&mut session, "the end of the page", |session| session.with_tab(tabs[0], |app| !app.native_page_active()).unwrap());
    // Everybody else goes on, and the tab with a new process too.
    for tab in &tabs[1..] { runs(&mut session, *tab); }
    session.with_tab(tabs[0], |app| {
        assert!(app.failed && app.status.contains("ended unexpectedly. Reload"), "{}", app.status);
        assert_eq!(app.location, site.at("/"));
        app.reload();
    }).unwrap();
    for tab in tabs { runs(&mut session, tab); }
}

/// The first tab, with its page in its process.
fn there(run: impl FnOnce(&mut App)) {
    let (mut session, tabs) = tabs();
    session.with_tab(tabs[0], |app| { app.resize(640, 480); run(app) }).unwrap();
}

/// Ends the process of a page, and waits until its tab has heard of it.
fn end(app: &mut App) {
    crate::loader::page_process::tests::kill(app.page_side);
    until(app, "the end of the page", |app| !app.native_page_active() && app.history.local().is_some());
}

const ENTRIES: &[u8] = b"<!doctype html><title>first</title><script>var s=history.state;document.title=location.pathname+location.search+' '+(s&&s.n)+' '+history.length;\
    onpopstate=function(e){document.title='pop '+(e.state&&e.state.n)+' '+location.search}</script>";

#[test]
fn a_tab_keeps_its_history_when_its_page_process_ends() {
    let site = Site::new(&[("/", "text/html", ENTRIES), ("/b", "text/html", ENTRIES), ("/push", "text/html",
        b"<!doctype html><title>push</title><script>onload=function(){setTimeout(function(){history.replaceState({n:1},'','?one');history.pushState({n:2},'','?two');document.title='pushed'},0)}</script>")]);
    there(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "/ null 2");
        app.navigate_location(site.at("/push"), true);
        title(app, "pushed");
        // Nothing came from the page since its last turn.
        end(app);
        assert_eq!(app.location.url.as_ref().and_then(|url| url.query.as_deref()), Some("two"));
        assert_eq!(app.address.text(), app.location.display());
        // Another page after it, and back over the entries that the page made.
        app.navigate_location(site.at("/b"), true);
        title(app, "/b null 5");
        end(app);
        app.reload();
        title(app, "/b null 5");
        app.key(0x25, false, false, true);
        title(app, "pushed");
        assert_eq!(app.location.url.as_ref().and_then(|url| url.query.as_deref()), Some("two"));
    });
}

#[test]
fn a_tab_opens_its_pages_after_its_process_ended_at_any_moment() {
    let site = Site::new(&[("/", "text/html", b"<title>markup</title><p>Text<script src=/a.js></script><script>document.title='shown'</script>"),
        ("/a.js", "text/javascript", b"var a=1"), ("/ok", "text/html", b"<title>fine</title><script>document.title='ok'</script>")]);
    there(|app| for wait in [0, 1, 2, 3, 5, 8, 12, 20, 40] {
        app.navigate_location(site.at("/"), true);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(wait) { app.poll_load(); app.poll_page_timer(); }
        crate::loader::page_process::tests::kill(app.page_side);
        // It either shows the page or says why not.
        until(app, &format!("an end after {wait} ms"), |app| !app.is_loading() && (app.document.title == "shown" || app.failed));
        app.navigate_location(site.at("/ok"), true);
        // The window can hear of the end only now. The new load was in that
        // process too, so the tab says it and the next try works.
        until(app, "the next page", |app| app.document.title == "ok" || app.failed);
        if app.failed {
            assert!(app.status.contains("ended"), "{}", app.status);
            app.navigate_location(site.at("/ok"), true);
        }
        title(app, "ok");
    });
}

#[test]
fn a_tab_whose_page_has_ended_loads_what_would_be_a_move_inside_of_it() {
    let site = Site::new(&[("/", "text/html", ENTRIES), ("/push", "text/html",
        b"<!doctype html><title>push</title><p id=x>x<script>onhashchange=function(){document.title='moved to '+location.hash};onload=function(){setTimeout(function(){if(!location.search)history.pushState({n:1},'','?one');document.title=location.search+location.hash+' '+history.length},0)}</script>")]);
    there(|app| {
        app.navigate_location(site.at("/push"), true);
        title(app, "?one 3");
        // Back to an entry of the same document.
        end(app);
        app.key(0x25, false, false, true);
        title(app, "?one 3");
        // The same address again adds no entry.
        end(app);
        app.navigate_location(site.at("/push?one"), true);
        title(app, "?one 3");
        // A fragment of the page that has ended.
        end(app);
        let next = crate::navigation::resolve("#x", &app.location).unwrap();
        app.navigate_location(next, true);
        until(app, "the fragment", |app| app.document.title == "?one#x 4");
        // The new page moves in itself again. It is not loaded anew.
        let next = crate::navigation::resolve("#y", &app.location).unwrap();
        app.navigate_location(next, true);
        title(app, "moved to #y");
    });
}

#[test]
fn a_tab_keeps_the_entry_that_the_last_frame_of_its_page_belongs_to() {
    let site = Site::new(&[("/", "text/html", b"<title>x</title><p>Text<script>onload=function(){setTimeout(function(){\
        history.pushState({n:1},'','?shown');document.title='ends after this frame'},0)}</script>")]);
    there(|app| {
        app.navigate_location(site.at("/"), true);
        until(app, "the end of the page", |app| app.failed && app.history.local().is_some());
        assert_eq!(app.location.url.as_ref().and_then(|url| url.query.as_deref()), Some("shown"));
        assert_eq!(app.history.local().unwrap().borrow().len(), 3);
    });
}

/// A page of many texts with a drawing, a line that stays, and a counter.
fn long_page() -> &'static [u8] {
    let mut page = String::from("<title>x</title><style>body{margin:0}#top{position:fixed;top:0;left:0}</style><div id=top>stays</div><svg width=300 height=200>");
    for index in 0..60 { page += &format!("<path id=q{index} d='M{index} 0 L 20 20 L 5 {index} Z'/>"); }
    page += "</svg><p id=clock>0</p>";
    for index in 0..400 { page += &format!("<p>Paragraph {index} has <a href=#x{index}>a link</a> and a few more words in it.</p>"); }
    page += "<script>onkeydown=function(event){if(event.key=='b')document.getElementById('q30').setAttribute('d','M0 0 H90 V90 H0 Z');else document.getElementById('clock').textContent+='1'};document.title='shown'</script>";
    page.leak().as_bytes()
}

/// What a frame shows, without the parts that belong to one tab only.
fn seen(app: &App) -> (Vec<u32>, i32, Vec<u8>) {
    let frame = app.native_page_frame().unwrap();
    let mut bytes = Output::new();
    let shown = &frame.shown;
    shown.write(&mut bytes);
    (frame.canvas.pixels.clone(), frame.scroll, bytes.to_vec())
}

#[test]
fn frames_from_a_page_process_send_changes_and_show_the_same() {
    let site = Site::new(Box::leak(Box::new([("/", "text/html", long_page())])));
    let (mut session, tabs) = tabs();
    let mut frames = Vec::new();
    for tab in [tabs[0], tabs[2]] {
        frames.push(session.with_tab(tab, |app| {
            app.use_system_fonts();
            app.resize(800, 600);
            app.navigate_location(site.at("/"), true);
            title(app, "shown");
            until(app, "the load", |app| !app.is_loading() && !app.native_page_busy());
            let mut seen_frames = vec![seen(app)];
            let mut sizes = Vec::new();
            for step in ["again", "down", "far", "up", "key", "drawing", "gone", "back"] {
                SIZES.lock().unwrap().remove(&app.page_side);
                let before = app.native_page_frame().unwrap().frame_number;
                match step { "down" => app.set_scroll(60), "far" => app.set_scroll(5000), "up" => app.set_scroll(4980), "key" => { app.set_scroll(0); app.key(0x41, false, false, false); } "drawing" => { app.key(0x42, false, false, false); } "gone" => app.set_scroll(3000), "back" => app.set_scroll(0), _ => {} }
                app.request_native_presentation();
                until(app, step, |app| app.native_page_frame().is_some_and(|frame| frame.frame_number > before) && !app.native_page_busy()
                    && app.native_page_frame().unwrap().scroll == app.scroll);
                seen_frames.push(seen(app));
                sizes.push((step, SIZES.lock().unwrap().remove(&app.page_side)));
            }
            (seen_frames, sizes)
        }).unwrap());
    }
    let [(there, sizes), (here, none)] = &frames[..] else { unreachable!() };
    for (step, (there, here)) in there.iter().zip(here).enumerate() { assert!(there == here, "step {step}, scroll {} and {}", there.1, here.1); }
    assert!(none.iter().all(|(_, sizes)| sizes.is_none()));
    // 800x600 pixels are 1.9 MB, and the texts and targets are more.
    let size = |step: &str| sizes.iter().find(|(name, _)| *name == step).unwrap().1.as_ref().unwrap().clone();
    assert!(size("again").iter().all(|size| *size < 25_000), "{sizes:?}");
    assert!(size("down").iter().all(|size| *size < 60 * 800 * 4 + 25_000), "{sizes:?}");
    assert!(size("up").iter().all(|size| *size < 20 * 800 * 4 + 25_000), "{sizes:?}");
}

type Requests = crate::scripting::BrowserRequests;

/// What a page asks when it gives itself another origin.
fn as_if_from(mut requests: Requests, origin: &crate::navigation::Location) -> Requests {
    for order in &mut requests.scripts { order.origin = origin.clone(); }
    for (_, orders) in &mut requests.stylesheets { for order in orders { order.origin = origin.clone(); } }
    for (_, _, orders) in &mut requests.images { for order in orders { order.origin = origin.clone(); } }
    if let Some(order) = &mut requests.native { order.name(crate::url::Origin::of(origin)); }
    if let Some(crate::scripting::Navigation { request: crate::http::Request::FormPost { origin: own, .. }, .. }) = &mut requests.navigation { *own = origin.url.clone(); }
    requests
}

pub(in crate::app) fn as_another_site(requests: Requests) -> Requests {
    as_if_from(requests, &crate::navigation::address("http://other.test/", &crate::navigation::Location::home()).unwrap())
}

pub(in crate::app) fn refers_to_another_site(mut requests: Requests) -> Requests {
    let other = crate::navigation::address("http://other.test/", &crate::navigation::Location::home()).unwrap();
    if let Some(order) = &mut requests.native { order.refer(other.url.as_ref().unwrap()); }
    requests
}

pub(in crate::app) fn refers_to_itself(mut requests: Requests) -> Requests {
    if let Some(order) = &mut requests.native { let own = order.target.clone(); order.refer(&own); }
    requests
}

/// What a page asks when it forgets the policies of its answer.
pub(in crate::app) fn without_policies(mut requests: Requests) -> Requests {
    for order in &mut requests.scripts { order.policy = Arc::new(order.policy.forgotten()); }
    for (_, orders) in &mut requests.stylesheets { for order in orders { order.policy = Arc::new(order.policy.forgotten()); } }
    for (_, _, orders) in &mut requests.images { for order in orders { order.policy = order.policy.forgotten(); } }
    if let Some(order) = &mut requests.native { order.forget_policies(); }
    if let Some(policy) = requests.navigation.as_mut().and_then(|next| next.form_policy.as_mut()) { *policy = policy.forgotten(); }
    requests
}

pub(in crate::app) fn without_a_form_policy(mut requests: Requests) -> Requests {
    if let Some(next) = &mut requests.navigation { next.form_policy = None; }
    requests
}

pub(in crate::app) fn as_a_sandbox(mut requests: Requests) -> Requests {
    if let Some(order) = &mut requests.native {
        let page = crate::navigation::Location { url: Some(order.target.clone()), path: None, root: None, fragment: None };
        order.name(crate::url::Origin::sandboxed(&page));
    }
    requests
}

/// A picture of such a page is a file, and it goes to one.
pub(in crate::app) fn as_a_local_page(requests: Requests) -> Requests {
    let file = crate::navigation::Location { path: Some("C:/pages/page.html".into()), root: Some("C:/pages".into()), url: None, fragment: None };
    let mut requests = as_if_from(requests, &file);
    for (_, _, orders) in &mut requests.images { for order in orders { order.base = file.clone(); } }
    if let Some(next) = &mut requests.navigation { next.target = file; }
    requests
}

/// Each of them asks for `/asked` once its title says who it claims to be.
const ASKING: &[(&str, &[u8])] = &[
    ("/fetch", b"fetch('/asked',{referrerPolicy:'no-referrer'}).then(function(){document.title='answered'})"),
    ("/script", b"var e=document.createElement('script');e.src='/asked';e.onload=function(){document.title='answered'};document.head.appendChild(e)"),
    ("/sheet", b"var e=document.createElement('link');e.rel='stylesheet';e.href='/asked.css';e.onload=function(){document.title='answered'};document.head.appendChild(e)"),
    ("/picture", b"var e=document.createElement('img');e.src='/asked.svg';e.onload=function(){document.title='answered'};document.body.appendChild(e)"),
    ("/form", b"document.getElementById('f').submit()"),
];

/// A page that asks as `title`, and says so first.
fn asking(title: &str, script: &[u8]) -> &'static [u8] {
    let mut page = format!("<!doctype html><html><head><title>first</title></head><body><form id=f method=post action=/answered></form><script>onclick=function(){{document.title='{title}';").into_bytes();
    page.extend_from_slice(script);
    page.extend_from_slice(b"}</script></body></html>");
    page.leak()
}

fn asking_site(title: &str) -> Site { asking_site_with(title, "text/html") }

/// The type of its pages can bring more fields along.
fn asking_site_with(title: &str, kind: &'static str) -> Site {
    let mut files: Vec<(&'static str, &'static str, &'static [u8])> = ASKING.iter().map(|(path, script)| (*path, kind, asking(title, script))).collect();
    files.push(("/asked", "text/javascript", b"var asked=1"));
    files.push(("/asked.css", "text/css", b"p{color:red}"));
    files.push(("/asked.svg", "image/svg+xml", b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>"));
    files.push(("/answered", "text/html", b"<title>answered</title>"));
    Site::new(files.leak())
}

fn ask(app: &mut App, site: &Site, path: &str) {
    app.navigate_location(site.at(path), true);
    title(app, "first");
    until(app, "the loaded page", |app| !app.is_loading());
    let top = app.content_top();
    app.pointer_down(300, top + 200, false);
    app.pointer_up(300, top + 200);
}

#[test]
fn a_page_process_that_asks_as_someone_else_ends_and_gets_nothing() {
    for claim in ["asks as another site", "asks as a local page"] {
        let site = asking_site(claim);
        there(|app| for (path, _) in ASKING {
            ask(app, &site, path);
            until(app, &format!("the end of {path}, which {claim}"), |app| !app.native_page_active());
            assert!(app.failed && app.status.contains("ended unexpectedly"), "{path}: {}", app.status);
            assert_eq!(app.location, site.at(path));
            assert_ne!(app.document.title, "answered");
        });
        for path in ["/asked", "/asked.css", "/asked.svg", "/answered"] { assert_eq!(site.asked(path), 0, "{claim}: {path}"); }
    }
}

#[test]
fn a_page_process_that_names_the_referrer_of_another_site_ends() {
    let site = asking_site("refers to another site");
    there(|app| {
        ask(app, &site, "/fetch");
        until(app, "the end of the page", |app| !app.native_page_active());
        assert_eq!(site.asked("/asked"), 0);
    });
    let site = asking_site("refers to itself");
    there(|app| { ask(app, &site, "/fetch"); title(app, "answered"); });
}

#[test]
fn a_page_that_asks_as_itself_gets_what_it_asks_for() {
    let site = asking_site("asks as itself");
    in_both(|app| for (path, _) in ASKING { ask(app, &site, path); title(app, "answered"); });
}

/// A page whose answer brings policies that allow all that it asks for.
const WITH_POLICIES: &str = "text/html\r\nContent-Security-Policy: default-src 'self' 'unsafe-inline'; form-action 'self'\r\nCross-Origin-Embedder-Policy: credentialless";

#[test]
fn a_page_process_that_forgets_the_policies_of_its_answer_ends_and_gets_nothing() {
    for (claim, paths) in [("asks without its policies", &["/fetch", "/script", "/sheet", "/picture", "/form"][..]),
        ("posts without a policy", &["/form"]), ("asks as a sandbox", &["/fetch"])] {
        let site = asking_site_with(claim, WITH_POLICIES);
        there(|app| for path in paths {
            ask(app, &site, path);
            until(app, &format!("the end of {path}, which {claim}"), |app| !app.native_page_active());
            assert!(app.failed && app.status.contains("ended unexpectedly"), "{path}: {}", app.status);
            assert_ne!(app.document.title, "answered");
        });
        for path in ["/asked", "/asked.css", "/asked.svg", "/answered"] { assert_eq!(site.asked(path), 0, "{claim}: {path}"); }
    }
}

#[test]
fn a_page_asks_with_the_policies_of_its_answer_and_of_its_markup() {
    let site = asking_site_with("asks as itself", WITH_POLICIES);
    in_both(|app| for (path, _) in ASKING { ask(app, &site, path); title(app, "answered"); });
    let site = Site::new(&[("/", "text/html\r\nContent-Security-Policy: img-src 'none'", b"<title>first</title><meta http-equiv=Content-Security-Policy content=\"font-src 'none'\"><script>document.write(\"<meta http-equiv=Content-Security-Policy content='media-src none'>\");fetch('/echo',{referrerPolicy:'no-referrer'}).then(function(){document.title='answered'})</script>")]);
    in_both(|app| { app.navigate_location(site.at("/"), true); title(app, "answered"); });
}

#[test]
fn a_page_process_cannot_load_a_document_without_the_policies_of_its_answer() {
    const PICTURES: &str = "text/html\r\nContent-Security-Policy: img-src 'none'";
    let site = Site::new(&[("/", "text/html", b"<title>first</title>"), ("/asked.svg", "image/svg+xml", b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>"),
        ("/honest", PICTURES, b"<title>honest</title><img src=/asked.svg>"),
        ("/tells", PICTURES, b"<title>lies</title><img src=/asked.svg><p data-test-load=tells-less>"),
        ("/brings", PICTURES, b"<title>lies</title><img src=/asked.svg><p data-test-load=brings-less>")]);
    there(|app| {
        app.navigate_location(site.at("/honest"), true);
        title(app, "honest");
        for path in ["/tells", "/brings"] {
            app.navigate_location(site.at("/"), true);
            until(app, "a page that is honest", |app| app.document.title == "first" && app.native_page_active() && !app.is_loading());
            app.navigate_location(site.at(path), true);
            until(app, "the end of the page", |app| !app.native_page_active() && !app.is_loading());
            assert_ne!(app.document.title, "lies");
        }
    });
    assert_eq!(site.asked("/asked.svg"), 0);
}

#[test]
fn a_page_process_cannot_say_that_its_document_came_from_elsewhere() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title>"), ("/lies", "text/html", b"<title>lies</title><p data-test-load=elsewhere>")]);
    there(|app| {
        app.navigate_location(site.at("/"), true);
        title(app, "first");
        app.navigate_location(site.at("/lies"), true);
        until(app, "the end of the page", |app| !app.native_page_active() && !app.is_loading());
        assert_ne!(app.document.title, "lies");
        assert!(app.location.url.as_ref().is_none_or(|url| url.host != "other.test"));
        app.navigate_location(site.at("/"), true);
        until(app, "a new process", |app| app.document.title == "first" && app.native_page_active());
    });
}

#[test]
fn a_page_process_opens_channels_only_for_its_own_origin() {
    let site = Site::new(&[
        ("/", "text/html", b"<title>first</title><script>var c=new BroadcastChannel('own');document.title='open'</script>"),
        ("/lies", "text/html", b"<title>first</title><script>var c=new BroadcastChannel('names another site')</script>"),
        ("/sandbox", "text/html", b"<title>first</title><script>var c=new BroadcastChannel('names a sandbox')</script>"),
    ]);
    let other = Site::new(&[("/", "text/html", b"<title>other</title>")]);
    there(|app| {
        // The next document opens in the process that is there.
        app.navigate_location(other.at("/"), true);
        title(app, "other");
        app.navigate_location(site.at("/"), true);
        title(app, "open");
        for _ in 0..50 { app.poll_load(); app.poll_page_timer(); std::thread::sleep(Duration::from_millis(1)); }
        assert!(app.native_page_active());
        for path in ["/lies", "/sandbox"] {
            app.navigate_location(site.at(path), true);
            until(app, "the end of the page", |app| !app.native_page_active());
            app.navigate_location(site.at("/"), true);
            until(app, "a new process", |app| app.document.title == "open" && app.native_page_active());
        }
    });
}

#[test]
fn a_page_process_cannot_put_an_address_of_another_site_into_the_history() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title><script>onclick=function(){history.pushState(1,'',location.search?'#names-another-site':'?own');document.title='moved '+history.length}</script>")]);
    there(|app| {
        ask(app, &site, "/");
        until(app, "the own address", |app| app.document.title.starts_with("moved") && app.location == site.at("/?own"));
        assert!(app.native_page_active());
        let top = app.content_top();
        app.pointer_down(300, top + 200, false);
        app.pointer_up(300, top + 200);
        until(app, "the end of the page", |app| !app.native_page_active() && app.history.local().is_some());
        let stack = app.history.local().unwrap().borrow();
        assert!(stack.current().unwrap().location.url.as_ref().is_some_and(|url| url.host != "other.test"));
    });
}

#[test]
fn a_local_page_loads_a_picture_of_its_folder() {
    let folder = std::env::temp_dir().join(format!("chezcat-local-page-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("page.html"), "<title>first</title><body><script>onclick=function(){var e=document.createElement('img');e.src='dot.svg';e.onload=function(){document.title='picture '+e.naturalWidth};document.body.appendChild(e)}</script>").unwrap();
    std::fs::write(folder.join("dot.svg"), "<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>").unwrap();
    in_both(|app| {
        let page = crate::navigation::address(folder.join("page.html").to_str().unwrap(), &crate::navigation::Location::home()).unwrap();
        app.navigate_location(page, true);
        title(app, "first");
        until(app, "the loaded page", |app| !app.is_loading());
        let top = app.content_top();
        app.pointer_down(300, top + 200, false);
        app.pointer_up(300, top + 200);
        title(app, "picture 4");
        app.navigate_location(crate::navigation::Location::home(), true);
        until(app, "the home page", |app| app.location == crate::navigation::Location::home() && !app.is_loading());
        assert!(app.native_page_active() && !app.failed);
    });
    let _ = std::fs::remove_dir_all(&folder);
}

/// Only the real place of a file tells whether it is in the folder.
#[test]
fn scripts_of_a_local_page_reach_the_files_of_its_folder_only() {
    let folder = std::env::temp_dir().join(format!("chezcat-local-files-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("site/inner")).unwrap();
    let dot = "<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>";
    for name in ["site/dot.svg", "site/inner/dot.svg", "other.svg"] { std::fs::write(folder.join(name), dot).unwrap(); }
    std::fs::write(folder.join("site/inner/wide.css"), "#box{width:123px}").unwrap();
    std::fs::write(folder.join("other.css"), "#box{width:9px}").unwrap();
    std::fs::write(folder.join("site/page.html"), "<title>first</title><link rel=stylesheet href='inner/wide.css'><link rel=stylesheet href='../other.css'>\
        <body><div id=box></div><img id=own src='inner/dot.svg'><img id=other src='../other.svg'><script>var width=function(id){return document.getElementById(id).naturalWidth};var said=[];['dot.svg','inner/../inner/dot.svg','../other.svg','missing.svg','../missing.svg'].forEach(function(name,at){\
        var e=document.createElement('img');e.onload=function(){tell(at,'yes')};e.onerror=function(){tell(at,'no')};e.src=name});\
        function tell(at,what){said[at]=what;if(said.filter(Boolean).length==5)document.title=said.concat(document.getElementById('box').offsetWidth,width('own'),width('other')).join()}</script>").unwrap();
    in_both(|app| {
        let page = crate::navigation::explicit(&folder.join("site/page.html")).unwrap();
        app.navigate_location(page, true);
        title(app, "yes,yes,no,no,no,123,4,0");
    });
    let _ = std::fs::remove_dir_all(&folder);
}

/// Fonts that are read on use, fonts by their own names, in a drawing too, and
/// the measures of formulas.
#[cfg(windows)]
#[test]
fn a_page_in_its_process_draws_with_every_installed_font() {
    const FILES: &[(&str, &str, &[u8])] = &[("/", "text/html", "<!doctype html><meta charset=utf-8><title>first</title><style>body{margin:0;font:30px Arial}span{display:inline-block}@font-face{font-family:Own;src:local('Arial Bold')}</style>\
        <p><span id=own style='font-family:Own'>AVAVAV</span> <span id=bold style='font-weight:700'>AVAVAV</span> <span id=usual>AVAVAV</span></p>\
        <p>\u{1f600} \u{6f22}\u{5b57} \u{d55c}\u{ae00} <span style='font-family:Segoe UI Light'>light</span></p><p><math><msup><msqrt><mi>x</mi></msqrt><msup><mn>2</mn><mn>3</mn></msup></msup></math></p>\
        <img src=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='300' height='60'%3E%3Cstyle%3E@font-face{font-family:O;src:local('Georgia')}%3C/style%3E%3Ctext y='40' font-size='40' font-family='O'%3EAVAVAV%3C/text%3E%3C/svg%3E\">\
        <script>var w=function(id){return document.getElementById(id).offsetWidth};setInterval(function(){document.title=w('own')===w('bold')&&w('own')!==w('usual')?'bold':'other '+w('own')},10)</script>".as_bytes())];
    let site = Site::new(FILES);
    let first = std::cell::RefCell::new(None);
    in_both(|app| {
        app.use_system_fonts();
        app.navigate_location(site.at("/"), true);
        title(app, "bold");
        until(app, "the picture", |app| !app.is_loading());
        let pixels = |app: &App| app.native_page_frame().map(|frame| frame.canvas.pixels.clone());
        let mut same = (None, Instant::now());
        // The fonts of a page can come one after another.
        until(app, "a picture that stays", |app| { let now = pixels(app); if now != same.0 { same = (now, Instant::now()); } same.0.is_some() && same.1.elapsed() > Duration::from_millis(300) });
        let now = same.0.unwrap();
        let colors: std::collections::BTreeSet<u32> = now.iter().copied().filter(|pixel| { let [_, r, g, b] = pixel.to_be_bytes(); r.abs_diff(b) > 60 && g > b }).collect();
        assert!(colors.len() > 20, "the emoji has its colors, not {}", colors.len());
        let mut first = first.borrow_mut();
        match &*first { None => *first = Some(now), Some(first) => assert!(*first == now, "the same picture in both") }
    });
}

#[test]
fn the_window_knows_itself_how_a_document_was_loaded() {
    let site = Site::new(&[("/", "text/html", b"<title>first</title>"), ("/honest", "text/html", b"<title>honest</title>"), ("/lies", "text/html", b"<title>lies</title><p data-test-load=facts>")]);
    there(|app| {
        let facts = |app: &App| (app.cookie_same_site, app.document_address_space, app.current_request.is_post());
        // Both loads begin at a page of the same site.
        app.navigate_location(site.at("/"), true);
        title(app, "first");
        app.navigate_location(site.at("/honest"), true);
        title(app, "honest");
        let honest = facts(app);
        assert!(honest.1.is_some() && !honest.2);
        app.navigate_location(site.at("/lies"), true);
        title(app, "lies");
        assert_eq!(facts(app), honest);
    });
}

#[test]
fn waiting_for_a_page_waits_for_what_it_has_asked_for() {
    let site = Site::new(&[("/answered", "text/html", b"<title>before</title><script>fetch('/echo',{referrerPolicy:'no-referrer'}).then(function(answer){return answer.text()}).then(function(){setTimeout(function(){document.title='after'},30)})</script>"),
        ("/open", "text/html", b"<title>before</title><script>fetch('/slow',{referrerPolicy:'no-referrer'}).then(function(){document.title='after'})</script>")]);
    in_both(|app| {
        app.navigate_location(site.at("/answered"), true);
        app.wait_for_load();
        let start = Instant::now();
        app.wait_for_script_timers(Duration::from_secs(40));
        assert_eq!(app.document.title, "after");
        assert!(start.elapsed() < Duration::from_secs(30));
        app.navigate_location(site.at("/open"), true);
        app.wait_for_load();
        let start = Instant::now();
        app.wait_for_script_timers(Duration::from_millis(500));
        assert!(start.elapsed() >= Duration::from_millis(500), "it did not wait for the answer: {:?}", start.elapsed());
        assert_eq!(app.document.title, "before");
    });
}

const LINKS: &[u8] = b"<!doctype html><title>links</title><body style='font-size:30px'><a href=/read#part>HHHH</a> <a href=/new>HHHH</a> <span id=s></span><script>
addEventListener('keydown',function(e){var s=document.getElementById('s');
if(e.key=='a'){s.innerHTML='<a href=\"https://elsewhere.example/secret\">HHHH</a>'}
if(e.key=='b'){s.textContent=''}
if(e.key=='c'){var b=document.createElement('base');b.href='/folder/';s.innerHTML='<a href=read>HHHH</a>';document.head.appendChild(b)}
if(e.key=='d'){s.innerHTML='<a href=read>HHHH</a>'}
if(e.key=='e'){history.pushState(null,'','/pushed/page')}
document.title='key '+e.key})</script>";

/// How many pixels of the page have a color.
fn colored(app: &App, color: u32) -> usize {
    app.native_page_frame().map_or(0, |frame| frame.canvas.pixels.iter().filter(|pixel| **pixel == color).count())
}

#[track_caller]
fn told(app: &App, known: &[&str]) {
    let told = &app.native_page.told_links.as_ref().unwrap().visited_urls;
    assert_eq!(*told, known.iter().map(|address| (*address).to_owned()).collect(), "only what the page has links to");
    let mut view = Output::new();
    Wire::write(&app.capture_viewport_request(1, None).unwrap(), &mut view);
    let view = view.to_vec();
    assert!(!view.windows(8).any(|part| part == b"no-link-"), "the view has an address that the page does not know");
}

#[test]
fn a_page_learns_which_of_its_own_links_were_visited_and_no_other_address() {
    let site = Site::new(&[("/", "text/html", LINKS), ("/plain", "text/html", b"<!doctype html><title>plain</title><body style=font-size:30px><a href=/new>HHHH</a>")]);
    const NEW: u32 = 0x0011dd;
    const SEEN: u32 = 0xdd1100;
    in_both(|app| {
        app.use_system_fonts();
        let mut data = app.profile.data().clone();
        (data.settings.link_color, data.settings.visited_color) = (Some(NEW), Some(SEEN));
        app.profile.save(data).unwrap();
        let (read, secret) = (site.at("/read").display(), "https://elsewhere.example/secret");
        app.visited.extend([read.clone(), secret.to_owned()]);
        app.visited.extend((0..3000).map(|number| format!("https://elsewhere.example/no-link-{number}")));
        app.navigate_location(site.at("/"), true);
        title(app, "links");
        // The answer is an update of its own, without input or a timer.
        until(app, "both colors", |app| !app.is_loading() && colored(app, SEEN) > 0 && colored(app, NEW) > 0);
        let one = colored(app, SEEN);
        assert_eq!(one, colored(app, NEW), "both links have the same letters");
        told(app, &[&read]);

        app.key(0x41, false, false, false);
        app.text_input('a');
        until(app, "a new link", |app| colored(app, SEEN) == 2 * one);
        told(app, &[&read, secret]);
        app.key(0x42, false, false, false);
        app.text_input('b');
        until(app, "no second link", |app| colored(app, SEEN) == one && app.native_page.told_links.as_ref().unwrap().visited_urls.len() == 1);
        told(app, &[&read]);

        // What the history loses or the settings change shows at once.
        app.visited.remove(&read);
        app.rebuild_link_colors();
        until(app, "a cleared history", |app| colored(app, SEEN) == 0 && colored(app, NEW) == 2 * one);
        told(app, &[]);
        let mut data = app.profile.data().clone();
        data.settings.link_color = Some(0x00aa22);
        app.profile.save(data).unwrap();
        app.rebuild_link_colors();
        until(app, "another color", |app| colored(app, 0x00aa22) == 2 * one);

        // The address of a link can change with that of the document, and with
        // its base.
        let pushed = site.at("/pushed/read").display();
        app.visited.insert(pushed.clone());
        app.key(0x44, false, false, false);
        app.text_input('d');
        until(app, "a relative link", |app| colored(app, 0x00aa22) == 3 * one);
        app.key(0x45, false, false, false);
        app.text_input('e');
        until(app, "another address", |app| colored(app, SEEN) == one);
        told(app, &[&pushed]);
        let moved = site.at("/folder/read").display();
        app.visited.insert(moved.clone());
        app.key(0x43, false, false, false);
        app.text_input('c');
        until(app, "another base", |app| colored(app, SEEN) == one && app.base_location == site.at("/folder/"));
        told(app, &[&moved]);

        // Another document gets nothing that the links of this one tell.
        app.script_epoch += 1;
        assert!(app.link_marks().unwrap().visited_urls.is_empty());
        app.script_epoch -= 1;
        app.navigate_location(site.at("/plain"), true);
        title(app, "plain");
        until(app, "the other page", |app| !app.is_loading() && colored(app, 0x00aa22) == one);
        told(app, &[]);
    });
}

#[test]
fn a_page_is_drawn_again_for_new_links_whether_or_not_they_were_visited() {
    let site = Site::new(&[("/", "text/html", LINKS)]);
    in_both(|app| {
        let mut data = app.profile.data().clone();
        data.settings.visited_color = Some(0xdd1100);
        app.profile.save(data).unwrap();
        let mut views = Vec::new();
        for visited in [false, true] {
            if visited { app.visited.insert("https://elsewhere.example/secret".into()); }
            app.navigate_location(site.at(if visited { "/?again" } else { "/" }), true);
            until(app, "the load", |app| !app.is_loading() && app.title() == "links - ChezCat");
            // How many views the window asks for when it sees the link.
            app.key(0x41, false, false, false);
            app.text_input('a');
            let mut last = app.native_page.frame.as_ref().unwrap().1.frame_number;
            until(app, "the frame with the link", |app| {
                let frame = &app.native_page.frame.as_ref().unwrap().1;
                let new = std::mem::replace(&mut last, frame.frame_number) != frame.frame_number;
                new && frame.shown.aims.links.len() == 3
            });
            views.push(app.native_page.revision - app.native_page.frame.as_ref().unwrap().1.revision);
            until(app, "the answer", |app| !app.is_loading());
            assert_eq!(app.native_page.told_links.as_ref().unwrap().visited_urls.len(), usize::from(visited));
        }
        assert_eq!(views, [1, 1], "a script cannot tell them apart");
    });
}

#[test]
fn a_page_learns_nothing_of_visits_without_a_color_for_links() {
    let site = Site::new(&[("/", "text/html", LINKS)]);
    in_both(|app| {
        app.visited.insert(site.at("/read").display());
        app.navigate_location(site.at("/"), true);
        title(app, "links");
        until(app, "the load", |app| !app.is_loading() && app.native_page_frame().is_some());
        assert!(app.link_marks().is_none() && app.native_page.told_links.is_none());
    });
}
