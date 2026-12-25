//! How results of a page reach the thread of its window. The window is hidden
//! and runs the message loop of the browser.
use super::*;
use crate::app::page_worker::TEST_WAITS;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[link(name = "user32")]
extern "system" {
    fn MsgWaitForMultipleObjectsEx(count: u32, handles: *const Handle, timeout: u32, wake_mask: u32, flags: u32) -> u32;
}

/// The loop of the browser. The limit only ends a run that hangs.
unsafe fn pump(label: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "Timed out waiting for {label}: {:?}",
            records().first().and_then(|route| owner_for(*route)).and_then(|owner| observe_tab(owner, |app| format!("{} {}", app.document.title, app.status)).ok()));
        arm_scheduler();
        let mut message: Message = zeroed();
        if PeekMessageW(&mut message, null_mut(), 0, 0, 1) == 0 {
            // The browser sleeps here until a message comes, and so does this.
            assert_ne!(MsgWaitForMultipleObjectsEx(0, null(), 10_000, 0x04ff, 4), u32::MAX);
            continue;
        }
        dispatch_native(&message);
    }
}

unsafe fn page(source: &str) -> (Fixture, Shell) {
    let fixture = Fixture::new();
    let path = fixture.root.join("page.html");
    fs::write(&path, source).unwrap();
    let mut app = App::new();
    app.set_javascript_enabled(true);
    let shell = Shell::new(app);
    with_tab(shell.origin(), |app| app.open(&path)).unwrap();
    (fixture, shell)
}

fn title(shell: &Shell) -> String { observe_tab(shell.origin(), |app| app.document.title.clone()).unwrap() }

/// Median, the value that 95 of 100 stay below, and the largest one.
fn spread(mut waits: Vec<Duration>) -> [Duration; 3] {
    waits.sort();
    [waits[waits.len() / 2], waits[waits.len() * 95 / 100], waits[waits.len() - 1]]
}

/// A web server for a page and its files, by their paths and media types.
/// It holds the answer for `/held` until it is told to give it.
struct Server(std::net::SocketAddr, Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>, Arc<AtomicBool>);
impl Server {
    fn new(files: &'static [(&'static str, &'static str, &'static str)]) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (address, stop) = (listener.local_addr().unwrap(), Arc::new(AtomicBool::new(false)));
        let (stopped, release) = (stop.clone(), Arc::new(AtomicBool::new(false)));
        let held = release.clone();
        let worker = std::thread::spawn(move || std::thread::scope(|scope| for stream in listener.incoming() {
            if stopped.load(Ordering::Relaxed) { break; }
            let Ok(mut stream) = stream else { break };
            let released = &held;
            scope.spawn(move || {
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let (mut request, mut byte) = (Vec::new(), [0u8; 1]);
                while !request.ends_with(b"\r\n\r\n") {
                    if stream.read_exact(&mut byte).is_err() { return; }
                    request.push(byte[0]);
                }
                let path = String::from_utf8_lossy(&request).split_ascii_whitespace().nth(1).unwrap_or("").to_owned();
                while path == "/held" && !released.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(5)); }
                let (status, kind, body) = files.iter().find(|file| file.0 == path).map_or(("404 Not Found", "text/plain", ""), |file| ("200 OK", file.1, file.2));
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }));
        Self(address, stop, Some(worker), release)
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
        self.3.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect_timeout(&self.0, Duration::from_secs(1));
        self.2.take().unwrap().join().unwrap();
    }
}

#[test]
fn results_come_to_the_window_without_a_regular_look_for_them() {
    ui_thread(|| unsafe {
        let server = Server::new(&[
            ("/style.css", "text/css", "#wide{width:123px;height:9px}"), ("/later.css", "text/css", "#wide{height:45px}"),
            ("/first.js", "text/javascript", "var log = [];"), ("/later.js", "text/javascript", "done('script');"), ("/data", "text/plain", "text"),
            ("/photo.svg", "image/svg+xml", "<svg xmlns='http://www.w3.org/2000/svg' width='3' height='2'><rect width='3' height='2'/></svg>"),
            ("/page", "text/html", "<!doctype html><title>Wait</title><link rel=stylesheet href=style.css><div id=wide></div><img src=photo.svg><script src=first.js></script><script>
                function done(what) { log.push(what); if (log.length < 4) return; var wide = document.getElementById('wide');
                    document.title = log.sort().join() + ' ' + wide.offsetWidth + 'x' + wide.offsetHeight; }
                function add(name, set) { var e = document.createElement(name); set(e); document.body.appendChild(e); return e; }
                onload = function() { add('script', function(e) { e.src = 'later.js'; });
                    var image = add('img', function(e) { e.src = 'photo.svg?later'; }); image.onload = image.onerror = function(e) { done(e.type); };
                    add('link', function(e) { e.rel = 'stylesheet'; e.href = 'later.css'; e.onload = function() { done('sheet'); }; });
                    fetch('data', { referrerPolicy: 'no-referrer' }).then(function(r) { return r.text(); }).then(done, function(e) { done(String(e)); }); };</script>"),
        ]);
        let mut app = App::new();
        app.set_javascript_enabled(true);
        let shell = Shell::new(app);
        crate::app::session::TEST_NO_SEARCH.with(|slot| slot.set(true));
        let address = format!("http://{}/page", server.0);
        assert!(with_tab(shell.origin(), |app| app.begin_desktop_navigation(Some(address.as_ref()))).unwrap().is_some());
        // The picture has an address that the server does not know.
        pump("the page and what its scripts ask for", || title(&shell) == "error,script,sheet,text 123x45");
    });
}

#[test]
fn a_window_rests_while_an_answer_is_awaited() {
    // With the list of requests in view, the window shows how their times grow.
    for view in [None, Some("network")] {
        ui_thread(move || unsafe {
            let server = Server::new(&[("/held", "text/javascript", "document.title='late';"), ("/page", "text/html",
                "<!doctype html><title>Wait</title><p>text</p><script>onload = function() { document.title = 'asked'; var s = document.createElement('script'); s.src = 'held'; document.body.appendChild(s); };</script>")]);
            let mut app = App::new();
            app.set_javascript_enabled(true);
            let shell = Shell::new(app);
            let owner = shell.origin();
            // After the rest, only the message of the answer can wake the window.
            crate::app::session::TEST_NO_SEARCH.with(|slot| slot.set(true));
            let address = format!("http://{}/page", server.0);
            assert!(with_tab(owner, |app| app.begin_desktop_navigation(Some(address.as_ref()))).unwrap().is_some());
            pump("the page", || title(&shell) == "asked");
            if let Some(view) = view { with_tab(owner, |app| { app.open_inspector(); app.inspector_tab_by_name(view); }).unwrap(); }
            let pause = |time| {
                let end = Instant::now() + Duration::from_millis(time);
                SetTimer(shell.hwnd, 1, 20, None);
                pump("the pause", || Instant::now() > end);
                KillTimer(shell.hwnd, 1);
                wake::TEST_ORDER.with_borrow_mut(std::mem::take).iter().filter(|step| **step == "results").count()
            };
            pause(300);
            let looks = pause(1000);
            eprintln!("{looks} results while nothing came, {view:?}");
            assert_eq!((title(&shell).as_str(), observe_tab(owner, |app| app.network_needs_tick()).unwrap()), ("asked", view.is_some()));
            assert!(looks <= 5, "{looks}");
            server.3.store(true, Ordering::Relaxed);
            pump("the answer", || title(&shell) == "late");
        });
    }
}

#[test]
fn many_results_hold_up_neither_input_nor_painting() {
    ui_thread(|| unsafe {
        let shell = Shell::new(App::new());
        let origin = shell.origin();
        let ring = edit(|browser| browser.session.tab_wake(origin.tab)).unwrap();
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| while !stop.load(Ordering::Relaxed) { ring(); });
            struct Stop<'a>(&'a AtomicBool);
            impl Drop for Stop<'_> { fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); } }
            let _stop = Stop(&stop);
            let count = |what: &str| wake::TEST_ORDER.with_borrow(|order| order.iter().filter(|step| **step == what).count());
            // Windows paints no hidden window, so this looks at who is asked first.
            pump("many results", || count("results") >= 50);
            let order = wake::TEST_ORDER.with_borrow_mut(std::mem::take);
            assert!(order.iter().enumerate().all(|(at, step)| *step != "results" || at > 0 && order[at - 1] == "paint"), "{order:?}");
            // While input waits, its results come with the timer, which Windows hands out last.
            wake::TEST_INPUT.with(|slot| slot.set(true));
            wake::TEST_ORDER.with_borrow_mut(Vec::clear);
            let mut timers = 0;
            while timers < 5 {
                arm_scheduler();
                let mut message: Message = zeroed();
                assert_eq!(GetMessageW(&mut message, null_mut(), 0, 0), 1);
                let results = count("results");
                if message.message == 0x0113 { timers += 1; }
                DispatchMessageW(&message);
                assert_eq!(count("results"), results);
            }
            assert!(count("input") > 0 && count("results") == 0);
            wake::TEST_INPUT.with(|slot| slot.set(false));
            pump("results after the input", || count("results") > 0);
        });
    });
}

#[test]
fn the_message_goes_to_a_window_that_is_still_open() {
    ui_thread(|| unsafe {
        let shell = Shell::new(App::new());
        let ring = wake::bell();
        let messages = |hwnd: Handle| {
            let mut message: Message = zeroed();
            let mut count = 0;
            while PeekMessageW(&mut message, hwnd, wake::RESULT, wake::RESULT, 1) != 0 { count += 1; }
            count
        };
        let (other, _) = mutate(|browser| browser.session.new_window(700, 500)).unwrap();
        let peer = create_main(other, false).unwrap();
        (messages(shell.hwnd), messages(peer));
        // Another thread rings, as the workers do.
        let answer = |expected: bool| { let ring = ring.clone(); assert_eq!(std::thread::spawn(move || ring()).join().unwrap(), expected); };
        answer(true);
        assert_eq!((messages(shell.hwnd), messages(peer)), (1, 0));
        SendMessageW(shell.hwnd, 0x0010, 0, 0);
        assert_eq!((IsWindow(shell.hwnd), IsWindow(peer)), (0, 1));
        messages(peer);
        answer(true);
        assert_eq!(messages(peer), 1);
        for route in registry(|routes| routes.close_all()).unwrap() { destroy_route(route); }
        assert_eq!(IsWindow(peer), 0);
        answer(false);
    });
}

#[test]
fn the_wait_of_results_and_the_rate_of_frame_callbacks_are_measured() {
    ui_thread(|| unsafe {
        let (_fixture, shell) = page("<!doctype html><title>Measure</title><p id=p>0</p><script>
            var turns = 0, frames = 0, from = 0, p = document.getElementById('p');
            function turn() { p.textContent = ++turns; if (turns < 200) setTimeout(turn, 0); else { from = performance.now(); requestAnimationFrame(frame); } }
            function frame() { p.textContent = ++frames; var time = performance.now() - from;
                if (time < 1000) requestAnimationFrame(frame); else document.title = 'frames ' + Math.round(frames * 1000 / time); }
            onload = function() { document.title = 'loaded'; setTimeout(turn, 50); };</script>");
        pump("the page", || title(&shell) == "loaded");
        TEST_WAITS.with_borrow_mut(|waits| *waits = Some(Vec::new()));
        let start = Instant::now();
        pump("the measurement", || title(&shell).starts_with("frames"));
        let waits = TEST_WAITS.with_borrow_mut(|waits| waits.take().unwrap());
        eprintln!("{} results, wait {:?} (median, 95%, largest); {} per second; {:?}", waits.len(), spread(waits.clone()), title(&shell), start.elapsed());
        assert!(waits.len() > 200);
    });
}
