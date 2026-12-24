use super::super::page_resources::{load_critical_resources, LoadStats};
use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

const PIXEL: &str = "P3\n1 1\n255\n255 0 0\n";

/// A local site that records which paths were requested.
struct Site { origin: String, seen: Arc<Mutex<Vec<String>>>, stop: Arc<AtomicBool>, thread: Option<std::thread::JoinHandle<()>> }

impl Site {
    /// `reply` gives the status line rest, extra headers and body of a path.
    /// None keeps the connection open without an answer.
    fn new(reply: impl Fn(&str) -> Option<(&'static str, String, String)> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("localhost:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://localhost:{}", listener.local_addr().unwrap().port());
        let (seen, stop, reply) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)), Arc::new(reply));
        let (log, end) = (seen.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut open = Vec::new();
            while !end.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (log, reply, end) = (log.clone(), reply.clone(), end.clone());
                        open.push(std::thread::spawn(move || answer(stream, &log, &*reply, &end)));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
            for thread in open { thread.join().unwrap(); }
        });
        Self { origin, seen, stop, thread: Some(thread) }
    }
    fn at(&self, path: &str) -> Location { navigation::address(&format!("{}{path}", self.origin), &Location::home()).unwrap() }
    fn url(&self, path: &str) -> HttpUrl { self.at(path).url.unwrap() }
    fn seen(&self) -> Vec<String> { self.seen.lock().unwrap().clone() }
}
impl Drop for Site {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); self.thread.take().unwrap().join().unwrap(); }
}

fn answer(mut stream: TcpStream, log: &Mutex<Vec<String>>, reply: &dyn Fn(&str) -> Option<(&'static str, String, String)>, stop: &AtomicBool) {
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        match stream.read(&mut byte) {
            Ok(0) => return,
            Ok(_) => request.push(byte[0]),
            Err(_) if stop.load(Ordering::Relaxed) => return,
            Err(_) => {}
        }
    }
    let path = String::from_utf8(request).unwrap().split(' ').nth(1).unwrap().to_owned();
    log.lock().unwrap().push(path.clone());
    match reply(&path) {
        Some((status, headers, body)) => {
            let _ = write!(stream, "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
        None => while !stop.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(5)); },
    }
}

fn typed(kind: &str, body: &str) -> Option<(&'static str, String, String)> {
    Some(("200 OK", format!("Content-Type: {kind}\r\n"), body.into()))
}

fn redirect(to: &str) -> Option<(&'static str, String, String)> {
    Some(("302 Found", format!("Location: {to}\r\n"), String::new()))
}

fn page_site() -> Site {
    Site::new(|path| match path {
        "/" => typed("text/html", "<!doctype html><link rel=stylesheet href=/a.css><script src=/a.js></script><p id=p>x<img src=/a.ppm><img src=/b.ppm><img src=/missing.ppm>"),
        "/a.css" => typed("text/css", "p{color:#010203}"),
        "/a.js" => typed("text/javascript", "var a=1;"),
        "/a.ppm" | "/b.ppm" => typed("image/x-portable-pixmap", PIXEL),
        _ => Some(("404 Not Found", String::new(), String::new())),
    })
}

fn thread_name() -> String { std::thread::current().name().unwrap_or("").to_owned() }

/// Load a page and note what arrives, and on which threads.
fn load(location: &Location, complete: bool, cancel: &AtomicBool, mut each: impl FnMut(Delivery) + Send) -> (Result<LoadEnd, String>, Vec<String>, Vec<String>) {
    let (progress, delivered) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    let end = load_request_progressively(location, &http::Request::Get, cancel, &|_| progress.lock().unwrap().push(thread_name()),
        &trust::Store::unconfigured(), http::FetchMode::Normal, LoadOptions::default(), crate::network_trace::Trace::default(),
        Arc::new(crate::cookies::Session::default()), complete, &mut |delivery| {
            delivered.lock().unwrap().push(thread_name());
            each(delivery);
            Ok(())
        });
    (end, progress.into_inner().unwrap(), delivered.into_inner().unwrap())
}

#[test]
fn a_page_is_opened_and_decoded_off_the_network_thread() {
    let site = page_site();
    let network = std::thread::Builder::new().name("network-side".into()).spawn(move || {
        let (mut document, mut pictures, mut trace) = (None, 0, None);
        let (end, progress, delivered) = load(&site.at("/"), false, &AtomicBool::new(false), |delivery| match delivery {
            Delivery::Document(loaded) => {
                // The style sheet and the script are here, no picture is.
                assert_eq!((loaded.styles.len(), loaded.scripts.len(), loaded.images.len()), (1, 1, 0));
                trace = Some(loaded.network.clone());
                document = Some(loaded);
            }
            Delivery::Images(update) => pictures += update.images.len(),
            Delivery::Download(_) => panic!("a page is not a download"),
        });
        assert_eq!((end.unwrap().skipped, pictures), (1, 2));
        assert_eq!(document.unwrap().scripts[0].source, "var a=1;");
        assert!(trace.is_some());
        // Every part leaves the page side, every request the network side.
        assert!(delivered.len() >= 2 && delivered.iter().all(|name| name == "page-open"), "{delivered:?}");
        assert!(progress.len() >= 5 && progress.iter().all(|name| name == "network-side"), "{progress:?}");
        assert_eq!(site.seen()[..3], ["/", "/a.css", "/a.js"]);
    }).unwrap();
    network.join().unwrap();
}

#[test]
fn a_complete_load_delivers_one_document_with_its_pictures() {
    let site = page_site();
    let mut parts = Vec::new();
    let (end, _, delivered) = load(&site.at("/"), true, &AtomicBool::new(false), |delivery| parts.push(delivery));
    let end = end.unwrap();
    assert_eq!(delivered, ["page-open"]);
    let Some(Delivery::Document(loaded)) = parts.pop() else { panic!("no document") };
    assert_eq!((loaded.images.len(), loaded.skipped, end.skipped, end.events.len()), (2, 1, 1, 0));
    let at = |text: &str| loaded.events.iter().position(|event| event.starts_with(text)).unwrap_or_else(|| panic!("{text}: {:?}", loaded.events));
    assert!(at("DISPLAY READY") < at("IMAGE /a.ppm") && at("IMAGE /missing.ppm") < at("LOAD TIMING"));
}

/// Ask the network side of a document directly, as a page side that skips its own checks.
fn ask<T: Send>(document: Location, policy: Option<&str>, questions: impl FnOnce(&Port) -> T + Send) -> T {
    let (cancel, trust) = (AtomicBool::new(false), trust::Store::unconfigured());
    let pool = http::Pool::new(&cancel, &trust);
    let mut policies = csp::PolicySet::new(&document);
    policy.into_iter().for_each(|policy| policies.add_header(policy));
    Network::new(&pool, http::FetchMode::Normal, document, &|_| {}).serve(|port| {
        if policy.is_some() { port.policies(&policies); }
        questions(port)
    }).unwrap()
}

fn text(url: HttpUrl) -> WantedText {
    WantedText { url, node: 1, nonce: None, cors: http::CorsSettingsMode::NoCors, limit: 1000, direct: false }
}

#[test]
fn the_network_side_enforces_the_policies_itself() {
    let site = Site::new(|path| match path {
        "/ok/a.js" => typed("text/javascript", "1"),
        "/ok/a.css" => typed("text/css", "p{}"),
        "/ok/a.ppm" => typed("image/x-portable-pixmap", PIXEL),
        "/ok/leave" => redirect("//127.0.0.1:1/x"),
        "/ok/away" => redirect("/ok/a.js"),
        _ => None,
    });
    let policy = format!("default-src {}/ok/", site.origin);
    let refused = |policy: Option<&str>| ask(site.at("/"), policy, |port| {
        let url = || site.url("/other");
        let mut errors: Vec<String> = [port.script(text(url())), port.stylesheet(text(url())), port.font(&url(), 1000)]
            .into_iter().map(|answer| answer.unwrap_err().message).collect();
        let images = port.images((0..3).map(|node| WantedImage { url: url(), node, unmarked: true }).collect(), 1000);
        assert_eq!(images.len(), 3);
        errors.extend(images.into_iter().map(Result::unwrap_err));
        errors
    });
    // Without policies there is no request at all.
    for error in refused(None) { assert_eq!(error, "The page has not given its content policies."); }
    for error in refused(Some(&policy)) { assert!(error.contains("Content Security Policy") || error.contains("CSP"), "{error}"); }
    assert!(site.seen().is_empty(), "{:?}", site.seen());
    ask(site.at("/"), Some(&policy), |port| {
        let script = port.script(text(site.url("/ok/a.js"))).unwrap();
        assert_eq!((&script.body[..], script.status, script.received_bytes, script.integrity_eligible), (&b"1"[..], 200, 1, true));
        let style = port.stylesheet(text(site.url("/ok/a.css"))).unwrap();
        assert_eq!((&style.body[..], style.hops.len()), (&b"p{}"[..], 1));
        // A redirect leaves the allowed addresses.
        assert!(port.script(text(site.url("/ok/leave"))).is_err());
        assert!(port.stylesheet(text(site.url("/ok/leave"))).is_err());
        assert!(port.font(&site.url("/ok/leave"), 1000).is_err());
        // A module cannot be redirected, a classic script can.
        let away = text(site.url("/ok/away"));
        assert!(port.script(away.clone()).is_ok());
        let error = port.script(WantedText { direct: true, ..away }).unwrap_err();
        assert!(error.message.contains("Redirected JavaScript modules"), "{}", error.message);
        // Answers keep the order of the request.
        let images = port.images(["/ok/a.ppm", "/other", "/ok/a.ppm"].iter().enumerate()
            .map(|(node, path)| WantedImage { url: site.url(path), node, unmarked: true }).collect(), 1000);
        assert_eq!(images.iter().map(Result::is_ok).collect::<Vec<_>>(), [true, false, true]);
    });
    assert!(!site.seen().iter().any(|path| path == "/other"));
}

#[test]
fn files_are_read_only_for_a_local_page_inside_its_folder() {
    let root = std::env::temp_dir().join(format!("chezcat-page-port-{}", std::process::id()));
    std::fs::create_dir_all(root.join("page")).unwrap();
    for name in ["page/index.html", "page/a.css", "secret.txt"] { std::fs::write(root.join(name), name).unwrap(); }
    let page = navigation::explicit(&root.join("page/index.html")).unwrap();
    let style = navigation::resolve("a.css", &page).unwrap();
    let outside = navigation::explicit(&root.join("secret.txt")).unwrap();
    ask(page, Some(""), |port| {
        assert_eq!(port.file(&style, 100).unwrap(), b"page/a.css");
        assert!(port.file(&style, 3).is_err());
        assert!(port.file(&outside, 100).unwrap_err().contains("outside"));
        // The page side cannot widen the folder either.
        assert!(port.file(&Location { root: outside.root.clone(), ..style.clone() }, 100).is_err());
        assert!(port.script(text(navigation::address("http://127.0.0.1:1/", &Location::home()).unwrap().url.unwrap())).unwrap_err()
            .message.contains("Local pages do not automatically fetch"));
    });
    let web = navigation::address("http://127.0.0.1:1/", &Location::home()).unwrap();
    assert!(ask(web, Some(""), |port| port.file(&style, 100)).unwrap_err().contains("cannot load local files"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_stop_during_a_request_ends_both_sides_without_a_document() {
    let site = Site::new(|path| match path {
        "/" => typed("text/html", "<link rel=stylesheet href=/never.css><p>x"),
        _ => None,
    });
    let cancel = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| load(&site.at("/"), false, &cancel, |_| panic!("a stopped load delivers nothing")));
        while site.seen().len() < 2 { std::thread::sleep(Duration::from_millis(2)); }
        cancel.store(true, Ordering::Relaxed);
        let (end, _, delivered) = running.join().unwrap();
        assert!(end.is_err() && delivered.is_empty());
    });
}

#[test]
fn a_page_side_without_a_network_side_fails_every_question() {
    let (asks, inbox) = mpsc::channel();
    let (_, answers) = mpsc::channel();
    drop(inbox);
    let port = Port { asks, answers };
    let url = navigation::address("http://127.0.0.1:1/", &Location::home()).unwrap().url.unwrap();
    port.progress("lost".into());
    assert_eq!(port.settle().unwrap_err(), ENDED);
    assert_eq!(port.check(&url).unwrap_err(), ENDED);
    assert_eq!(port.script(text(url.clone())).unwrap_err().message, ENDED);
    let images = port.images(vec![WantedImage { url, node: 0, unmarked: true }; 2], 10);
    assert_eq!(images.into_iter().map(Result::unwrap_err).collect::<Vec<_>>(), [ENDED; 2]);
}

#[test]
fn entries_of_the_network_view_are_there_when_a_part_arrives() {
    // Eight blocked pictures are only told, never asked for.
    let site = Site::new(|path| match path {
        "/" => typed("text/html", &"<img src=/x.ppm>".repeat(8)),
        _ => None,
    });
    let options = LoadOptions { images: false, ..LoadOptions::default() };
    let mut rows = None;
    load_request_progressively(&site.at("/"), &http::Request::Get, &AtomicBool::new(false), &|_| {}, &trust::Store::unconfigured(),
        http::FetchMode::Normal, options, crate::network_trace::Trace::default(), Arc::new(crate::cookies::Session::default()), false,
        &mut |delivery| {
            if let Delivery::Document(loaded) = delivery { rows = Some(loaded.network.snapshot().rows.len()); }
            Ok(())
        }).unwrap();
    assert_eq!(rows, Some(9));
}

#[test]
fn the_scan_needs_no_connection_for_an_inert_page() {
    let mut loaded = local(&Location::home()).unwrap();
    loaded.document = html::parse("<template><link rel=stylesheet href=/a.css><script src=/a.js></script></template><script type=text/plain src=/b.js></script><p>x");
    let (cancel, options) = (AtomicBool::new(false), LoadOptions::default());
    let mut stats = LoadStats::new(Instant::now());
    let (asks, inbox) = mpsc::channel();
    let (_, answers) = mpsc::channel();
    load_critical_resources(&mut loaded, &mut stats, &cancel, &Port { asks, answers }, http::FetchMode::Normal,
        options.script_capacity, options.stylesheet_limits, false).unwrap();
    assert!(!inbox.try_iter().any(|ask| matches!(ask, Ask::Script(_) | Ask::Stylesheet(_) | Ask::Font { .. } | Ask::Images { .. } | Ask::File { .. })));
}
