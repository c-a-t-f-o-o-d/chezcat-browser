use super::*;
use crate::cookies::Session;
use crate::http::{FetchMode, Request, Response, FormPostEncoding};
use std::io::Write;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Notes on which connection each request came, and keeps connections open.
struct Server { url: HttpUrl, seen: Arc<Mutex<Vec<(usize, String)>>>, closed: Arc<AtomicUsize>, gate: Arc<(Mutex<usize>, Condvar)> }

impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = crate::url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap().0;
        let (seen, closed, gate) = (Arc::<Mutex<Vec<_>>>::default(), Arc::<AtomicUsize>::default(), Arc::<(Mutex<usize>, Condvar)>::default());
        let (notes, ends, doors) = (seen.clone(), closed.clone(), gate.clone());
        std::thread::spawn(move || for (number, stream) in listener.incoming().enumerate() {
            let (mut stream, notes, ends, doors) = (stream.unwrap(), notes.clone(), ends.clone(), doors.clone());
            std::thread::spawn(move || {
                while let Some(head) = head(&mut stream) {
                    let line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_owned();
                    let path = line.split(' ').nth(1).unwrap().to_owned();
                    notes.lock().unwrap().push((number, line.clone()));
                    if path.starts_with("/held") {
                        let mut open = doors.0.lock().unwrap();
                        while *open == 0 { open = doors.1.wait(open).unwrap(); }
                        *open -= 1;
                    }
                    let body = if line.starts_with("HEAD") { "" } else { "ok" };
                    if write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{body}").is_err() { break; }
                    // Reads the next request and says nothing to it.
                    if path == "/last" { self::head(&mut stream); break; }
                }
                ends.fetch_add(1, Ordering::SeqCst);
            });
        });
        Self { url, seen, closed, gate }
    }

    fn at(&self, path: &str) -> HttpUrl { self.url.resolve(path).unwrap().0 }
    fn seen(&self) -> Vec<(usize, String)> { self.seen.lock().unwrap().clone() }
    fn connections(&self) -> usize { self.seen().iter().map(|(number, _)| number + 1).max().unwrap_or(0) }
    fn open(&self, count: usize) { *self.gate.0.lock().unwrap() += count; self.gate.1.notify_all(); }
    fn wait_for(&self, requests: usize) { until(|| self.seen().len() >= requests); }
    fn wait_for_closed(&self, connections: usize) { until(|| self.closed.load(Ordering::SeqCst) >= connections); }
}

/// The request with its body, or nothing when the other end has closed.
fn head(stream: &mut std::net::TcpStream) -> Option<String> {
    let (mut head, mut byte) = (Vec::new(), [0]);
    while !head.ends_with(b"\r\n\r\n") {
        if !matches!(stream.read(&mut byte), Ok(1)) { return None; }
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let length = head.lines().find_map(|line| line.strip_prefix("Content-Length: ")).map_or(0, |length| length.parse().unwrap());
    stream.read_exact(&mut vec![0; length]).ok()?;
    Some(head)
}

fn until(ready: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ready() { assert!(Instant::now() < end, "nothing happened"); std::thread::sleep(Duration::from_millis(1)); }
}

/// One browser with its session.
#[derive(Clone)]
struct Browser { session: Arc<Session>, trust: Arc<trust::Store> }

impl Browser {
    fn new() -> Self { Self { session: Arc::default(), trust: Arc::new(trust::Store::unconfigured()) } }

    /// Every call is a load of its own.
    fn load<T>(&self, work: impl FnOnce(&Pool<'_>) -> T) -> T {
        let cancel = Arc::new(AtomicBool::new(false));
        work(&Pool::new(&cancel, &self.trust).with_cookie_session(self.session.clone(), None))
    }
    fn visit(&self, url: &HttpUrl) -> Response {
        self.load(|pool| pool.fetch_document(url, &Request::Get, FetchMode::Normal)).unwrap()
    }
    fn send(&self, url: &HttpUrl) -> Response {
        let form = Request::FormPost { encoding: FormPostEncoding::UrlEncoded, body: b"a=b".to_vec(), origin: Some(url.clone()) };
        self.load(|pool| pool.fetch_document(url, &form, FetchMode::Normal)).unwrap()
    }
    fn file(&self, url: &HttpUrl) -> Response {
        self.load(|pool| pool.fetch_kind(url, 100, Some(&url.origin()), FetchMode::Normal, "image")).unwrap()
    }
    /// A font for a page of `origin`, without credentials for other servers.
    fn font(&self, url: &HttpUrl, origin: &Origin) {
        // The server grants nothing, so another origin gets an error. The
        // request has reached the server all the same.
        let _ = self.load(|pool| pool.fetch_font(url, 100, origin, FetchMode::Normal, "font", &|_| Ok(()), false));
    }
}

#[test]
fn loads_of_one_session_share_their_connections() {
    let (server, browser) = (Server::new(), Browser::new());
    browser.visit(&server.at("/page"));
    browser.file(&server.at("/picture"));
    browser.font(&server.at("/font"), &server.url.origin());
    browser.send(&server.at("/form"));
    browser.visit(&server.at("/next"));
    let seen = server.seen();
    assert_eq!(seen.iter().map(|(_, line)| line.as_str()).collect::<Vec<_>>(),
        ["GET /page", "GET /picture", "GET /font", "POST /form", "GET /next"]);
    assert_eq!(server.connections(), 1, "{seen:?}");
    // Another browser session opens its own.
    Browser::new().visit(&server.at("/page"));
    assert_eq!(server.connections(), 2);
}

/// A visit of the user can open a connection into the local network. A page of
/// a public address still needs its own permission to use it.
#[test]
fn an_open_connection_gives_no_permission() {
    use crate::http::{AddressSpace, LocalNetworkAccess};
    let (server, browser) = (Server::new(), Browser::new());
    browser.visit(&server.at("/page"));
    let ask = |source| {
        let trace = network_trace::Trace::default();
        trace.set_local_network_owner(Arc::<LocalNetworkAccess>::default()).unwrap();
        trace.bind_document_address(server.url.origin(), source).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let pool = Pool::new(&cancel, &browser.trust).with_cookie_session(browser.session.clone(), None).with_network_trace(trace);
        pool.fetch_kind(&server.at("/picture"), 100, Some(&server.url.origin()), FetchMode::Normal, "image").map(drop)
    };
    assert_eq!(browser.session.connections().waiting(), 1);
    let refused = ask(AddressSpace::Public).unwrap_err();
    assert!(refused.contains("cannot access a more private network address"), "{refused}");
    assert_eq!(server.seen().len(), 1, "nothing was sent");
    // A page that came from there may ask.
    ask(AddressSpace::Loopback).unwrap();
    assert_eq!(server.seen().len(), 2);
}

#[test]
fn a_connection_tells_no_server_who_comes_from_elsewhere() {
    let (server, browser) = (Server::new(), Browser::new());
    let page = |address: &str| crate::url::parse(address).unwrap().0.origin();
    browser.visit(&server.at("/page"));
    let on = |origin: &Origin| { browser.font(&server.at("/font"), origin); server.seen().last().unwrap().0 };
    // Two sites, and the server's own pages, are three visitors.
    let (first, second) = (on(&page("http://one.example/")), on(&page("http://two.example/")));
    assert_eq!((first, second), (1, 2));
    // Pages of one site are one visitor.
    assert_eq!(on(&page("http://www.one.example/")), first);
    // The scheme belongs to the site.
    let site = |address: &str| Partition::of(&page(address));
    assert!(site("https://one.example/") == site("https://www.one.example:8443/"));
    assert!(site("https://one.example/") != site("http://one.example/"));
    // A document in a sandbox shares with itself only.
    let (own, other) = (Origin::opaque(), Origin::opaque());
    assert_eq!((on(&own), on(&other), on(&own)), (3, 4, 3));
}

#[test]
fn requests_with_and_without_credentials_use_two_connections() {
    let (server, browser) = (Server::new(), Browser::new());
    let key = |credentials| Key::new(Party::Document { origin: Some(&server.url.origin()), credentials }, &server.url, &browser.trust);
    assert!(key(true) == Key::new(Party::Visit, &server.url, &browser.trust));
    assert!(key(true) == key(true) && key(false) == key(false) && key(true) != key(false));
    // Nor do those that accepted different certificates.
    assert!(key(true) != Key::new(Party::Visit, &server.url, &trust::Store::unconfigured()));
}

#[test]
fn clearing_cookies_closes_the_connections_of_the_visits() {
    let (server, browser) = (Server::new(), Browser::new());
    browser.visit(&server.at("/page"));
    assert_eq!(browser.session.connections().waiting(), 1);
    std::thread::scope(|scope| {
        // Its connection was opened before and is not kept after.
        let busy = scope.spawn(|| browser.visit(&server.at("/held")));
        server.wait_for(2);
        browser.visit(&server.at("/other"));
        browser.session.clear().unwrap();
        server.wait_for_closed(1);
        server.open(1);
        busy.join().unwrap();
    });
    server.wait_for_closed(2);
    assert_eq!(browser.session.connections().waiting(), 0);
    browser.visit(&server.at("/page"));
    assert_eq!(server.connections(), 3);
}

#[test]
fn connections_close_after_a_while_and_with_their_session() {
    let (server, browser) = (Server::new(), Browser::new());
    browser.visit(&server.at("/page"));
    browser.session.connections().age(IDLE_TIME - Duration::from_secs(20));
    browser.visit(&server.at("/page"));
    assert_eq!(server.connections(), 1);
    // Nobody asks for anything, and it closes all the same.
    browser.session.connections().age(IDLE_TIME);
    server.wait_for_closed(1);
    browser.visit(&server.at("/page"));
    assert_eq!(server.connections(), 2);
    drop(browser);
    server.wait_for_closed(2);
}

#[test]
fn a_server_gets_a_few_connections_and_a_visit_waits_for_none() {
    let (server, browser) = (Server::new(), Browser::new());
    std::thread::scope(|scope| {
        let held: Vec<_> = (0..PER_SERVER).map(|_| scope.spawn(|| browser.file(&server.at("/held")))).collect();
        server.wait_for(PER_SERVER);
        let next = scope.spawn(|| browser.file(&server.at("/next")));
        until(|| browser.session.connections().queued() == 1);
        // The user can leave a page whose requests never end.
        browser.visit(&server.at("/visit"));
        browser.font(&server.at("/elsewhere"), &Origin::opaque());
        assert!(!server.seen().iter().any(|(_, line)| line == "GET /next"));
        server.open(1);
        let next = next.join().unwrap();
        assert!(next.events.iter().any(|event| event.contains("the request waits")), "{:?}", next.events);
        server.open(PER_SERVER);
        for held in held { held.join().unwrap(); }
    });
}

#[test]
fn a_request_that_waits_can_be_stopped() {
    let (server, browser) = (Server::new(), Browser::new());
    std::thread::scope(|scope| {
        let held: Vec<_> = (0..PER_SERVER).map(|_| scope.spawn(|| browser.file(&server.at("/held")))).collect();
        server.wait_for(PER_SERVER);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (server, browser) = (&server, &browser);
        let next = scope.spawn(move || Pool::new(&stop, &browser.trust).with_cookie_session(browser.session.clone(), None)
            .fetch_kind(&server.at("/next"), 100, Some(&server.url.origin()), FetchMode::Normal, "image"));
        until(|| browser.session.connections().queued() == 1);
        cancel.store(true, Ordering::Release);
        assert!(next.join().unwrap().unwrap_err().contains("cancelled"));
        server.open(PER_SERVER);
        for held in held { held.join().unwrap(); }
    });
    assert_eq!(server.seen().len(), PER_SERVER);
}

#[test]
fn a_closed_connection_costs_no_request() {
    let (server, browser) = (Server::new(), Browser::new());
    // The server takes the next request on this connection and closes it.
    browser.file(&server.at("/last"));
    let answer = browser.file(&server.at("/again"));
    assert!(answer.events.iter().any(|event| event.contains("retrying once")), "{:?}", answer.events);
    assert_eq!(server.seen(), [(0, "GET /last".to_owned()), (1, "GET /again".to_owned())]);
    // A form is not sent twice. It takes no connection that has waited.
    browser.session.connections().age(RECENT);
    browser.send(&server.at("/form"));
    assert_eq!(server.seen()[2], (2, "POST /form".to_owned()));
}

#[test]
fn only_requests_without_an_effect_are_sent_again() {
    use crate::http::script_request::{ScriptCredentials, ScriptMethod, ScriptRequest};
    let ask = |method| {
        let (server, browser) = (Server::new(), Browser::new());
        // The server takes the next request on this connection and closes it.
        browser.file(&server.at("/last"));
        let request = ScriptRequest { method, headers: Vec::new(), body: Vec::new() };
        let answer = browser.load(|pool| pool.fetch_script_request(&server.at("/again"), &request, 100, &server.url.origin(),
            ScriptCredentials::SameOrigin, &crate::csp::PolicySet::new(&crate::navigation::Location::home()), &|_| Ok(())));
        let seen = server.seen();
        (answer.is_ok(), seen[1..].to_vec())
    };
    assert_eq!(ask(ScriptMethod::Head), (true, vec![(1, "HEAD /again".to_owned())]));
    assert_eq!(ask(ScriptMethod::Options), (true, vec![(1, "OPTIONS /again".to_owned())]));
    assert_eq!(ask(ScriptMethod::Post), (false, Vec::new()));
}

#[test]
fn a_connection_forgets_the_request_that_it_served() {
    let clock = Clock::default();
    let cancel = Arc::new(AtomicBool::new(true));
    let later = Deadline::from(Instant::now() + Duration::from_secs(60));
    clock.set(later, &cancel);
    assert!(clock.check().unwrap_err().contains("cancelled"));
    clock.rest();
    assert_eq!(Arc::strong_count(&cancel), 1);
    assert!(clock.check().is_err());
    clock.set(later, &Arc::default());
    clock.check().unwrap();
}
