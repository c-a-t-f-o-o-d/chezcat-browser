//! Original native loopback transport checks, not App/pixel or public-site proof.
use super::*;
use std::net::TcpListener;
use std::thread::{self, JoinHandle};

/// What the tests read of a style sheet.
#[derive(Debug)]
struct Sheet { hops: Vec<HttpUrl>, cross_origin: bool, integrity_eligible: bool, received_bytes: usize, response: Response }

impl Pool<'_> {
    fn fetch_stylesheet(
        &self, url: &HttpUrl, limit: usize, origin: &Origin, cache: FetchMode, cors: StylesheetMode, guard: &ResourceFilter<'_>,
    ) -> Result<Sheet, Failure> {
        let mut response = self.fetch(Fetch { cache, ..Fetch::style(url, origin, cors, limit, Embedder::default(), guard) })?;
        Ok(Sheet { hops: std::mem::take(&mut response.hops), cross_origin: response.kind != ResponseKind::Basic,
            integrity_eligible: response.kind != ResponseKind::Opaque, received_bytes: response.body.len(), response })
    }
}

/// The state of a request for a style sheet.
fn route(origin: &Origin, cors: StylesheetMode, limit: usize) -> Route<'_> {
    let url = crate::url::parse("https://any.test/").unwrap().0;
    let credentials = Fetch::style(&url, origin, cors, limit, Embedder::default(), &|_| Ok(())).credentials;
    Route::of_page(origin, credentials, limit).unwrap()
}

pub(in crate::http) struct Site {
    pub origin: HttpUrl,
    routes: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
    requests: Arc<Mutex<Vec<String>>>,
    contacts: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Site {
    pub fn new(host: &str) -> Self {
        // Every socket binds to the supported loopback address. The localhost
        // spelling supplies a separate exact host/site without127.0.0.2.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = crate::url::parse(&format!("http://{host}:{}/document", listener.local_addr().unwrap().port())).unwrap().0;
        let routes = Arc::new(Mutex::new(Vec::<(String, Vec<u8>)>::new()));
        let served = routes.clone();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let contacts = Arc::new(AtomicUsize::new(0));
        let contacted = contacts.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                let stopping = done.load(Ordering::Acquire) || Instant::now() >= deadline;
                let (mut stream, _) = match listener.accept() {
                    Ok(pair) => pair,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        if stopping { break; }
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    Err(error) => panic!("owned stylesheet listener failed: {error}"),
                };
                contacted.fetch_add(1, Ordering::Relaxed);
                // Accepted Winsock sockets can inherit listener nonblocking.
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
                stream.set_write_timeout(Some(Duration::from_millis(200))).unwrap();
                let read_deadline = Instant::now() + Duration::from_secs(2);
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") && head.len() < MAX_HEADER_BYTES && Instant::now() < read_deadline {
                    let mut byte = [0];
                    match stream.read(&mut byte) {
                        Ok(0) => break,
                        Ok(_) => head.push(byte[0]),
                        Err(error) if matches!(error.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {},
                        Err(_) => break,
                    }
                }
                let request = String::from_utf8(head).unwrap();
                let path = request.split_whitespace().nth(1).unwrap_or("");
                let wire = served.lock().unwrap().iter().find(|(key, _)| key == path).map(|(_, wire)| wire.clone())
                    .unwrap_or_else(|| b"HTTP/1.1 404 Missing\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec());
                seen.lock().unwrap().push(request);
                let _ = stream.write_all(&wire);
            }
        });
        Self { origin, routes, requests, contacts, stop, worker: Some(worker) }
    }

    pub fn url(&self, path: &str) -> HttpUrl { self.origin.resolve(path).unwrap().0 }
    pub fn put(&self, path: &str, status: u16, headers: &str, body: &[u8]) {
        let mut wire = format!("HTTP/1.1 {status} Original\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n", body.len()).into_bytes();
        wire.extend_from_slice(body);
        self.wire(path, wire);
    }
    fn wire(&self, path: &str, wire: Vec<u8>) { self.routes.lock().unwrap().push((path.into(), wire)); }
    pub fn jump(&self, path: &str, to: &HttpUrl, headers: &str) {
        self.put(path, 302, &format!("Location: {}\r\n{headers}", to.display()), b"");
    }
    pub fn take(&self) -> Vec<String> { std::mem::take(&mut *self.requests.lock().unwrap()) }
    pub fn finish(&mut self) -> usize {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() { worker.join().unwrap(); }
        self.contacts.load(Ordering::Relaxed)
    }
}
impl Drop for Site {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            if let Err(failure) = worker.join() {
                if !thread::panicking() { std::panic::resume_unwind(failure); }
            }
        }
    }
}

fn marks(unmarked: bool) -> image_request::ImageMarks {
    image_request::ImageMarks::new((!unmarked).then_some(""), None, None)
}

fn allow(_: &HttpUrl) -> Result<(), String> { Ok(()) }
const CSS: &[u8] = b"#target { width:137px; color:#13579b } #tail { height:29px }";

#[test]
fn stylesheet_native_foreign_get_includes_same_site_cookies_and_retains_hops() {
    let first = Site::new("127.0.0.1");
    let second = Site::new("127.0.0.1");
    second.put("/assets/final.css", 200, "Content-Type: text/css; charset=utf-8\r\n", CSS);
    first.jump("/jump", &second.url("/assets/final.css"), "");
    let cookies = Arc::new(crate::cookies::Session::default());
    cookies.set_http(&second.origin, "fixture=kept; Path=/; SameSite=Strict").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies, Some(first.origin.origin()));
    let result = pool.fetch_stylesheet(&first.url("/jump"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap();
    assert!(result.cross_origin);
    assert_eq!(result.response.body, CSS);
    assert_eq!(result.response.url, second.url("/assets/final.css"));
    assert_eq!(result.hops, [first.url("/jump"), second.url("/assets/final.css")]);
    let request = second.take().pop().unwrap();
    assert!(request.starts_with("GET /assets/final.css HTTP/1.1\r\n"));
    assert!(request.contains("\r\nCookie: fixture=kept\r\n"));
    assert!(!request.contains("\r\nOrigin:"), "unmarked no-CORS GET must not invent a CORS header");
}

#[test]
fn image_csp_bare_host_checks_redirect_before_contact() {
    let first = Site::new("127.0.0.1");
    let assets = Site::new("localhost");
    let mut other = Site::new("localhost");
    let pixel = b"P6\n1 1\n255\nabc";
    let public = "Content-Type: image/x-portable-pixmap\r\nAccess-Control-Allow-Origin: *\r\nSet-Cookie: ignored=1; Path=/\r\n";
    assets.jump("/start", &assets.url("/pixel.ppm"), public);
    assets.put("/pixel.ppm", 200, public, pixel);
    assets.jump("/redirect", &other.url("/private.ppm"), public);
    assets.jump("/opaque", &assets.url("/never.ppm"), "");
    // A body read here would report unexpected EOF or the body limit.
    assets.wire("/private", b"HTTP/1.1 200 OK\r\nContent-Length: 10000000\r\n\r\n".to_vec());
    assets.put("/corp", 200, &format!("{public}Cross-Origin-Resource-Policy: same-origin\r\n"), pixel);
    assets.put("/isolated", 200, public, pixel);
    assets.put("/corp-only", 200,
        "Content-Type: image/x-portable-pixmap\r\nCross-Origin-Resource-Policy: cross-origin\r\nSet-Cookie: omitted=1; Path=/\r\n", pixel);
    assets.put("/duplicate", 200, &format!("{public}Access-Control-Allow-Origin: *\r\n"), pixel);
    let location = crate::navigation::Location {
        url: Some(first.origin.clone()), path: None, root: None, fragment: None,
    };
    let mut policy = crate::csp::PolicySet::new(&location);
    policy.add_header(&format!("default-src 'none'; img-src 'self' localhost:{}", assets.origin.port));
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let cookies = Arc::new(crate::cookies::Session::default());
    cookies.set_http(&assets.origin, "original=1; Path=/").unwrap();
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(first.origin.origin()));
    let fetch = |path: &str, p: &crate::csp::PolicySet, unmarked: bool| pool.fetch_image(
        &assets.url(path), 4096, &first.origin.origin(), FetchMode::Normal, "image", p, 1, marks(unmarked), None,
    );
    assert_eq!(fetch("/start", &policy, true).unwrap().body, pixel);
    assert!(cookies.document(&assets.origin).contains("original=1"));
    assert!(!cookies.document(&assets.origin).contains("ignored="));
    assert!(fetch("/private", &policy, true).unwrap_err().contains("public wildcard response"));
    for path in ["/opaque", "/corp", "/duplicate"] {
        assert!(fetch(path, &policy, true).is_err(), "{path}");
    }
    let denied = fetch("/redirect", &policy, true).unwrap_err();
    assert!(denied.contains("Content Security Policy"), "{denied}");
    let mut two = crate::csp::PolicySet::new(&location);
    // Another server can take over if the page allows it and the server does.
    let next = Site::new("localhost");
    two.add_header(&format!("img-src localhost:{} localhost:{}", assets.origin.port, next.origin.port));
    assets.jump("/next", &next.url("/pixel.ppm"), public);
    assets.jump("/next-private", &next.url("/private.ppm"), public);
    next.put("/pixel.ppm", 200, public, pixel);
    next.put("/private.ppm", 200, "", pixel);
    assert_eq!(fetch("/next", &two, true).unwrap().body, pixel);
    assert!(fetch("/next-private", &two, true).unwrap_err().contains("public wildcard response"));
    let requests = assets.take();
    assert_eq!(requests.len(), 9);
    assert!(requests.iter().all(|request| !request.to_ascii_lowercase().contains("\r\ncookie:")
        && !request.to_ascii_lowercase().contains("\r\norigin:")));
    // A marked image asks with its origin, and needs a grant.
    assert!(fetch("/opaque", &policy, false).unwrap_err().contains("CORS"));
    let marked = assets.take();
    assert_eq!(marked.len(), 1);
    assert!(marked[0].contains(&format!("\r\nOrigin: {}\r\n", first.origin.origin())) && !marked[0].contains("\r\nCookie:"));
    for header in ["", "img-src *", "img-src http:", "img-src 'none'"] {
        let mut denied = crate::csp::PolicySet::new(&location);
        if !header.is_empty() { denied.add_header(header); }
        assert!(fetch("/refused", &denied, true).is_err());
    }
    policy.add_embedder_header("require-corp");
    assert!(fetch("/isolated", &policy, true).unwrap_err().contains("require-corp"));
    assert_eq!(fetch("/corp-only", &policy, true).unwrap().body, pixel);
    assert!(!cookies.document(&assets.origin).contains("omitted="));
    let requests = assets.take();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|request| !request.to_ascii_lowercase().contains("\r\ncookie:")
        && !request.to_ascii_lowercase().contains("\r\norigin:")));
    assert_eq!(other.finish(), 0);
}

#[test]
fn stylesheet_csp_bare_host_fetches_only_the_authorized_port_across_redirects() {
    let first = Site::new("127.0.0.1");
    let assets = Site::new("localhost");
    let mut other = Site::new("localhost");
    first.jump("/start", &assets.url("/sheet.css"), "");
    assets.put("/sheet.css", 200, "Content-Type: text/css\r\n", CSS);
    assets.jump("/redirect", &other.url("/sheet.css"), "");
    other.put("/sheet.css", 200, "Content-Type: text/css\r\n", CSS);

    let location = |url: &HttpUrl| crate::navigation::Location {
        url: Some(url.clone()), path: None, root: None, fragment: None,
    };
    let mut policy = crate::csp::PolicySet::new(&location(&first.origin));
    policy.add_header(&format!("default-src 'none'; style-src 'self' localhost:{}", assets.origin.port));
    let guard = |target: &HttpUrl| policy.allows_external_style(1, None, &location(target));
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let fetch = |url: &HttpUrl| pool.fetch_stylesheet(
        url, 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &guard,
    );
    let sheet = fetch(&first.url("/start")).unwrap();
    assert_eq!(sheet.hops, [first.url("/start"), assets.url("/sheet.css")]);
    assert_eq!(sheet.response.body, CSS);
    assert!(!sheet.integrity_eligible);

    let denied = fetch(&assets.url("/redirect")).unwrap_err();
    assert!(denied.message.contains("Content Security Policy"), "{denied}");
    let requests = assets.take();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].starts_with("GET /redirect HTTP/1.1\r\n"));
    assert_eq!(other.finish(), 0, "redirect policy must run before connecting");
}

#[test]
fn stylesheet_native_filter_element_guard_mixed_content_and_marked_mode_precede_contact() {
    let first = Site::new("127.0.0.1");
    let mut forbidden = Site::new("localhost");
    forbidden.put("/sheet.css", 200, "Content-Type: text/css\r\n", CSS);
    first.jump("/jump", &forbidden.url("/sheet.css"), "");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let deny = |target: &HttpUrl| if target.host == "localhost" { Err("original stylesheet policy refusal".into()) } else { Ok(()) };
    let trace = network_trace::Trace::default();
    let pool = Pool::new(&cancel, &trust).with_resource_filter(&deny).with_network_trace(trace.clone());
    assert!(pool.fetch_stylesheet(&forbidden.url("/sheet.css"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err().message.contains("policy refusal"));
    assert!(pool.fetch_stylesheet(&first.url("/jump"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err().message.contains("policy refusal"));
    let plain = Pool::new(&cancel, &trust);
    assert!(plain.fetch_stylesheet(&first.url("/jump"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &deny).unwrap_err().message.contains("policy refusal"));
    assert!(plain.fetch_stylesheet(&forbidden.url("/sheet.css"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::Anonymous, &deny).unwrap_err().message.contains("policy refusal"));
    let mut secure = first.origin.clone(); secure.secure = true;
    assert!(plain.fetch_stylesheet(&forbidden.url("/sheet.css"), 4096, &secure.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err().message.contains("unencrypted"));
    assert!(trace.snapshot().rows.iter().filter(|row| row.outcome == network_trace::Outcome::Blocked).count() >= 2);
    // Drain already queued accepts before the zero-contact assertion.
    assert_eq!(forbidden.finish(), 0);
}

#[test]
fn stylesheet_cors_applies_response_and_cookie_rules_to_the_selected_mode() {
    let first = Site::new("127.0.0.1");
    let second = Site::new("127.0.0.1");
    let origin = format!("http://{}", first.origin.host_header());
    second.put("/anonymous", 200, "Content-Type: text/css\r\nAccess-Control-Allow-Origin: *\r\nSet-Cookie: omitted=1; Path=/\r\nCross-Origin-Resource-Policy: same-origin\r\n", CSS);
    second.put("/include", 200, &format!("Content-Type: text/css\r\nAccess-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Credentials: true\r\nSet-Cookie: admitted=1; Path=/\r\n"), CSS);
    let cookies = Arc::new(crate::cookies::Session::default());
    cookies.set_http(&first.origin, "original=1; Path=/; SameSite=Strict").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(first.origin.origin()));
    let anonymous = pool.fetch_stylesheet(&second.url("/anonymous"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::Anonymous, &allow).unwrap();
    assert!(anonymous.integrity_eligible);
    assert!(!cookies.document(&second.origin).contains("omitted="));
    let wildcard = pool.fetch_stylesheet(&second.url("/anonymous"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::UseCredentials, &allow).unwrap_err();
    assert!(wildcard.message.contains("wildcard"));
    assert_eq!(wildcard.received_bytes, CSS.len());
    let include = pool.fetch_stylesheet(&second.url("/include"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::UseCredentials, &allow).unwrap();
    assert!(include.integrity_eligible);
    assert!(cookies.document(&second.origin).contains("admitted=1"));
    let requests = second.take();
    assert_eq!(requests.len(), 3);
    assert!(requests.iter().all(|request| request.contains(&format!("\r\nOrigin: {origin}\r\n"))));
    assert!(!requests[0].contains("\r\nCookie:"));
    assert!(requests[1..].iter().all(|request| request.contains("\r\nCookie:") && request.contains("original=1")));
}

#[test]
fn stylesheet_cors_requires_the_foreign_hop_and_null_origin_return_to_authorize() {
    let first = Site::new("127.0.0.1");
    let second = Site::new("127.0.0.1");
    let origin = format!("http://{}", first.origin.host_header());
    first.jump("/start", &second.url("/foreign"), "");
    second.jump("/foreign", &first.url("/back"), &format!("Access-Control-Allow-Origin: {origin}\r\n"));
    second.jump("/unauthorized", &first.url("/must-not-contact"), "");
    first.put("/back", 200, "Content-Type: text/css\r\nAccess-Control-Allow-Origin: null\r\n", CSS);
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let response = pool.fetch_stylesheet(&first.url("/start"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::Anonymous, &allow).unwrap();
    assert!(response.cross_origin && response.integrity_eligible);
    assert!(first.take().iter().any(|request| request.starts_with("GET /back ") && request.contains("\r\nOrigin: null\r\n")));
    let refusal = pool.fetch_stylesheet(&second.url("/unauthorized"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::Anonymous, &allow).unwrap_err();
    assert!(refusal.message.contains("missing Access-Control-Allow-Origin"));
    assert!(first.take().is_empty());
}

#[test]
fn stylesheet_native_foreign_mime_is_unambiguous_and_taint_survives_return_home() {
    let first = Site::new("127.0.0.1");
    let second = Site::new("localhost");
    first.put("/missing.css", 200, "", CSS);
    second.put("/missing.css", 200, "", CSS);
    second.put("/wrong.css", 200, "Content-Type: text/html\r\n", b"<p>not CSS</p>");
    second.put("/duplicate.css", 200, "Content-Type: text/css\r\nContent-Type: text/plain\r\n", CSS);
    second.put("/final-valid.css", 200, "Content-Type: text/plain\r\nContent-Type: text/css; charset=utf-8\r\n", CSS);
    second.put("/mixedcase.css", 200, "Content-Type: TeXt/CsS; charset=utf-8\r\n", CSS);
    first.jump("/out", &second.url("/back"), "");
    second.jump("/back", &first.url("/missing.css"), "");
    let cancel = Arc::new(AtomicBool::new(false)); let trust = trust::Store::unconfigured(); let pool = Pool::new(&cancel, &trust);
    assert!(!pool.fetch_stylesheet(&first.url("/missing.css"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap().cross_origin);
    for path in ["/missing.css", "/wrong.css", "/duplicate.css"] {
        let error = pool.fetch_stylesheet(&second.url(path), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err();
        assert!(error.message.contains("Content-Type") || error.message.contains("content-type"), "{error}");
    }
    assert_eq!(pool.fetch_stylesheet(&second.url("/mixedcase.css"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap().response.body, CSS);
    assert_eq!(pool.fetch_stylesheet(&second.url("/final-valid.css"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap().response.body, CSS);
    let error = pool.fetch_stylesheet(&first.url("/out"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err();
    assert!(error.message.contains("Cross-origin stylesheets require"), "return-home must retain foreign taint: {error}");
}

#[test]
fn stylesheet_native_nosniff_requires_css_type_without_breaking_legacy_missing_type() {
    let site = Site::new("127.0.0.1");
    site.put("/legacy.css", 200, "", CSS);
    site.put("/blocked.css", 200, "X-Content-Type-Options: nosniff\r\n", CSS);
    site.put("/valid.css", 200,
        "X-Content-Type-Options: NoSnIfF, future\r\nContent-Type: text/css; charset=utf-8\r\n", CSS);
    site.put("/ignored.css", 200, "X-Content-Type-Options: future, nosniff\r\n", CSS);
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let fetch = |path: &str| pool.fetch_stylesheet(&site.url(path), 4096, &site.origin.origin(),
        FetchMode::Normal, StylesheetMode::NoCors, &allow);
    assert_eq!(fetch("/legacy.css").unwrap().response.body, CSS);
    let blocked = fetch("/blocked.css").unwrap_err();
    assert!(blocked.message.contains("nosniff"), "{blocked}");
    assert_eq!(fetch("/valid.css").unwrap().response.body, CSS);
    assert_eq!(fetch("/ignored.css").unwrap().response.body, CSS);
}

#[test]
fn stylesheet_native_corp_cookie_effects_precede_refusal_and_redirect_following() {
    let first = Site::new("127.0.0.1");
    let second = Site::new("127.0.0.1");
    let mut untouched = Site::new("localhost");
    second.put("/blocked.css", 200, "Content-Type: text/css\r\nCross-Origin-Resource-Policy: same-origin\r\nSet-Cookie: accepted=kept; SameSite=Strict; Path=/\r\n", CSS);
    second.put("/site.css", 200, "Content-Type: text/css\r\nCross-Origin-Resource-Policy: same-site\r\n", CSS);
    second.put("/case.css", 200, "Content-Type: text/css\r\nCross-Origin-Resource-Policy: SAME-ORIGIN\r\n", CSS);
    second.put("/duplicate.css", 200, "Content-Type: text/css\r\nCross-Origin-Resource-Policy: same-origin\r\nCross-Origin-Resource-Policy: same-site\r\n", CSS);
    second.jump("/blocked-jump", &untouched.url("/never.css"), "Cross-Origin-Resource-Policy: same-origin\r\n");
    let cookies = Arc::new(crate::cookies::Session::default());
    let cancel = Arc::new(AtomicBool::new(false)); let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(first.origin.origin()));
    assert!(pool.fetch_stylesheet(&second.url("/blocked.css"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err().message.contains("same-origin blocked"));
    assert!(cookies.request_header(&second.origin, true, false).contains("accepted=kept"));
    for path in ["/site.css", "/case.css", "/duplicate.css"] {
        pool.fetch_stylesheet(&second.url(path), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap();
    }
    assert!(pool.fetch_stylesheet(&second.url("/site.css"), 4096, &untouched.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err().message.contains("same-site blocked"));
    assert!(pool.fetch_stylesheet(&second.url("/blocked-jump"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err().message.contains("same-origin blocked"));
    assert_eq!(untouched.finish(), 0);
}

#[test]
fn stylesheet_native_cross_site_cookies_and_redirect_history_remain_restricted() {
    let first = Site::new("127.0.0.1");
    let second = Site::new("localhost");
    first.jump("/out", &second.url("/back"), "");
    second.jump("/back", &first.url("/final.css"), "Set-Cookie: foreign=new; SameSite=Strict; Path=/\r\nSet-Cookie: old=; Max-Age=0; SameSite=Strict; Path=/\r\nSet-Cookie: fresh=new; Path=/\r\n");
    first.put("/final.css", 200, "Content-Type: text/css\r\n", CSS);
    let cookies = Arc::new(crate::cookies::Session::default());
    cookies.set_http(&first.origin, "home=held; SameSite=Strict; Path=/").unwrap();
    cookies.set_http(&second.origin, "old=held; SameSite=Strict; Path=/").unwrap();
    let cancel = Arc::new(AtomicBool::new(false)); let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(first.origin.origin()));
    let result = pool.fetch_stylesheet(&first.url("/out"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap();
    assert!(result.cross_origin);
    assert_eq!(result.hops, [first.url("/out"), second.url("/back"), first.url("/final.css")]);
    let home = first.take();
    assert_eq!(home.len(), 2);
    assert!(home[0].contains("Cookie: home=held"));
    assert!(!home[1].contains("\r\nCookie:"), "A→B→A must not restore Strict cookies");
    assert!(!second.take()[0].contains("\r\nCookie:"));
    assert_eq!(cookies.request_header(&second.origin, true, false), "old=held", "cross-site responses must not create/delete non-None cookies");
}

#[test]
fn stylesheet_https_credentials_do_not_authorize_unpartitioned_third_party_cookies() {
    let origin = crate::url::parse("https://document.example.test/").unwrap().0;
    let first_party = crate::url::parse("https://assets.example.test/sheet.css").unwrap().0;
    let third_party = crate::url::parse("https://assets.other.test/sheet.css").unwrap().0;
    let cookies = crate::cookies::Session::default();
    cookies.set_http(&third_party, "eligible=held; Secure; SameSite=None; Path=/").unwrap();
    cookies.set_http(&first_party, "first=held; Secure; SameSite=None; Path=/").unwrap();
    assert_eq!(cookies.request_header(&third_party, false, false), "eligible=held");
    for mode in [StylesheetMode::NoCors, StylesheetMode::UseCredentials] {
        let own = origin.origin();
        let mut state = route(&own, mode, 4096);
        state.enter(&third_party).unwrap();
        assert!(state.credentials_allowed());
        let access = crate::cookies::Access::new(Some(&own), &third_party);
        assert!(cookies.set_http_with_access(
            &third_party, "eligible=; Secure; SameSite=None; Path=/; Max-Age=0", access, false,
        ).is_err());
        cookies.set_http_with_access(
            &third_party, "partition=retained; Secure; Partitioned; SameSite=None; Path=/", access, false,
        ).unwrap();
        assert_eq!(cookies.request_header_with_access(&third_party, access, false, false), "partition=retained");
        state.redirect(&third_party, &first_party);
        state.enter(&first_party).unwrap();
        assert!(!state.same_site(&first_party), "redirect taint still controls SameSite");
        let access = crate::cookies::Access::new(Some(&own), &first_party);
        assert_eq!(cookies.request_header_with_access(&first_party, access, false, false), "first=held");
    }
    assert_eq!(cookies.request_header(&third_party, false, false), "eligible=held");
}

fn stored_gzip(body: &[u8]) -> Vec<u8> {
    assert!(body.len() <= u16::MAX as usize);
    let mut wire = vec![31, 139, 8, 0, 0, 0, 0, 0, 0, 255, 1];
    wire.extend_from_slice(&(body.len() as u16).to_le_bytes());
    wire.extend_from_slice(&(!(body.len() as u16)).to_le_bytes());
    wire.extend_from_slice(body);
    let mut crc = u32::MAX;
    for &byte in body {
        crc ^= u32::from(byte);
        for _ in 0..8 { crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1)); }
    }
    wire.extend_from_slice(&(!crc).to_le_bytes());
    wire.extend_from_slice(&(body.len() as u32).to_le_bytes());
    wire
}

#[test]
fn stylesheet_native_complete_framing_encoding_status_and_small_limit_refuse_publication() {
    let site = Site::new("127.0.0.1");
    let origin = Site::new("localhost");
    site.put("/gzip.css", 200, "Content-Type: text/css\r\nContent-Encoding: gzip\r\n", &stored_gzip(CSS));
    site.put("/partial.css", 206, "Content-Type: text/css\r\nContent-Range: bytes 0-2/100\r\n", CSS);
    site.put("/range.css", 200, "Content-Type: text/css\r\nContent-Range: bytes 0-2/100\r\n", CSS);
    site.put("/missing.css", 404, "Content-Type: text/css\r\n", CSS);
    site.wire("/truncated.css", b"HTTP/1.1 200 Original\r\nContent-Type: text/css\r\nContent-Length: 100\r\nConnection: close\r\n\r\nshort".to_vec());
    let cancel = Arc::new(AtomicBool::new(false)); let trust = trust::Store::unconfigured(); let pool = Pool::new(&cancel, &trust);
    assert_eq!(pool.fetch_stylesheet(&site.url("/gzip.css"), 4096, &origin.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap().response.body, CSS);
    assert!(pool.fetch_stylesheet(&site.url("/gzip.css"), CSS.len() - 1, &origin.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).is_err());
    for path in ["/partial.css", "/range.css", "/missing.css", "/truncated.css"] {
        assert!(pool.fetch_stylesheet(&site.url(path), 4096, &origin.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).is_err(), "{path}");
    }
}

#[test]
fn stylesheet_native_cancellation_before_redirect_contact_recovers_without_retry() {
    let first = Site::new("127.0.0.1");
    let mut second = Site::new("localhost");
    second.put("/sheet.css", 200, "Content-Type: text/css\r\n", CSS);
    first.jump("/jump", &second.url("/sheet.css"), "");
    let cancel = Arc::new(AtomicBool::new(false)); let trust = trust::Store::unconfigured();
    let cancel_next = |target: &HttpUrl| {
        if target.host == "localhost" { cancel.store(true, Ordering::Release); }
        Ok(())
    };
    let pool = Pool::new(&cancel, &trust);
    assert!(pool.fetch_stylesheet(&first.url("/jump"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &cancel_next).unwrap_err().message.contains("cancelled"));
    assert!(second.take().is_empty());
    cancel.store(false, Ordering::Release);
    assert_eq!(pool.fetch_stylesheet(&first.url("/jump"), 4096, &first.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap().response.body, CSS);
    assert_eq!(second.take().len(), 1, "only the explicit fresh recovery request may arrive");
    assert_eq!(second.finish(), 1);
}

#[test]
fn stylesheet_native_provenance_stays_within_existing_http_redirect_bound() {
    let site = Site::new("127.0.0.1");
    for index in 0..MAX_REDIRECTS { site.jump(&format!("/{index}"), &site.url(&format!("/{}", index + 1)), ""); }
    site.put(&format!("/{MAX_REDIRECTS}"), 200, "Content-Type: text/css\r\n", CSS);
    let cancel = Arc::new(AtomicBool::new(false)); let trust = trust::Store::unconfigured(); let pool = Pool::new(&cancel, &trust);
    let result = pool.fetch_stylesheet(&site.url("/0"), 4096, &site.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap();
    assert_eq!(result.hops.len(), MAX_REDIRECTS + 1);
    for (index, hop) in result.hops.iter().enumerate() { assert_eq!(*hop, site.url(&format!("/{index}"))); }
    assert!(!result.cross_origin);
}

#[test]
fn stylesheet_native_rejected_complete_bodies_retain_exact_page_budget_charges() {
    let page = Site::new("127.0.0.1");
    let server = Site::new("127.0.0.1");
    server.put("/wrong-mime.css", 200, "Content-Type: text/html\r\n", CSS);
    server.put("/corp.css", 200, "Content-Type: text/css\r\nCross-Origin-Resource-Policy: same-origin\r\n", CSS);
    server.put("/status.css", 404, "Content-Type: text/css\r\n", CSS);
    server.put("/later.css", 200, "Content-Type: text/css\r\n", CSS);
    let cancel = Arc::new(AtomicBool::new(false)); let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let budget = CSS.len() * 3;
    let mut charged = 0usize;
    for path in ["/wrong-mime.css", "/corp.css", "/status.css"] {
        let remaining = budget.checked_sub(charged).unwrap();
        let error = pool.fetch_stylesheet(&server.url(path), remaining.min(4096), &page.origin.origin(),
            FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err();
        assert_eq!(error.received_bytes, CSS.len(), "{path}: {error}");
        charged = charged.checked_add(error.received_bytes).unwrap();
    }
    assert_eq!(charged, budget, "Complete rejected payloads cannot disappear from native accounting");
    let requests = server.take();
    assert_eq!(requests.len(), 3);
    assert!(!requests.iter().any(|request| request.starts_with("GET /later.css ")));
    // Root's actual parser integration separately exercises refusing the next
    // LINK after charging these typed failures; this is its native HTTP seam.
}

#[test]
fn stylesheet_native_redirect_body_skip_and_final_failure_accounting_are_truthful() {
    let page = Site::new("127.0.0.1");
    let server = Site::new("127.0.0.1");
    server.put("/good.css", 200, "Content-Type: text/css\r\n", CSS);
    server.put("/bad.css", 200, "Content-Type: text/html\r\n", CSS);
    let redirect_body = vec![b'x'; 8192];
    page.put("/good-jump", 302, &format!("Location: {}\r\n", server.url("/good.css").display()), &redirect_body);
    page.put("/bad-jump", 302, &format!("Location: {}\r\n", server.url("/bad.css").display()), &redirect_body);
    page.put("/corp-jump", 302, &format!("Location: {}\r\nCross-Origin-Resource-Policy: same-origin\r\n", server.url("/good.css").display()), &redirect_body);
    let cancel = Arc::new(AtomicBool::new(false)); let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let result = pool.fetch_stylesheet(&page.url("/good-jump"), CSS.len(), &page.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap();
    assert_eq!(result.received_bytes, CSS.len());
    assert_eq!(result.response.body, CSS);
    assert_eq!(result.hops.len(), 2);
    let failure = pool.fetch_stylesheet(&page.url("/bad-jump"), CSS.len(), &page.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err();
    assert_eq!(failure.received_bytes, CSS.len());
    assert!(failure.message.contains("Content-Type"));
    // A redirect's body is deliberately not decoded/downloaded as CSS. Do not
    // fabricate charges from its declared Content-Length or prefetched wire.
    let foreign_page = Site::new("localhost");
    let failure = pool.fetch_stylesheet(&page.url("/corp-jump"), CSS.len(), &foreign_page.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap_err();
    assert_eq!(failure.received_bytes, 0);
    assert!(failure.message.contains("same-origin blocked"));
}

#[test]
fn stylesheet_accounting_bounds_remaining_hop_allowance_and_checks_overflow() {
    // State arithmetic control, not invented network/transport observations.
    let origin = crate::url::parse("https://document.example.test/").unwrap().0;
    let own = origin.origin();
    let state = route(&own, StylesheetMode::NoCors, 10);
    assert_eq!(state.remaining_bytes(), 10);
    state.received(4).unwrap();
    assert_eq!(state.remaining_bytes(), 6);
    state.received(6).unwrap();
    assert_eq!(state.remaining_bytes(), 0);
    assert!(state.received(1).unwrap_err().contains("aggregate body allowance"));
    assert_eq!(state.failure("observed rejection".into()).received_bytes, 11);
    let own = origin.origin();
    let state = route(&own, StylesheetMode::NoCors, usize::MAX);
    state.received(usize::MAX).unwrap();
    assert!(state.received(1).unwrap_err().contains("overflow"));
    assert_eq!(state.failure("overflow".into()).received_bytes, usize::MAX);
}

#[test]
fn stylesheet_completed_body_charge_precedes_post_read_cancel_and_deadline() {
    // Deterministic original framing-parser/handoff boundary control. This does
    // not claim to reproduce a scheduling race or a real socket-retention fault.
    let origin = crate::url::parse("https://document.example.test/").unwrap().0;
    let mut wire = format!("HTTP/1.1 200 Original\r\nContent-Length: {}\r\nContent-Type: text/css\r\nConnection: keep-alive\r\n\r\n", CSS.len()).into_bytes();
    wire.extend_from_slice(CSS);
    for cancelled in [true, false] {
        let cancel = AtomicBool::new(false);
        let message = read_response(&wire[..], 4096, &cancel,
            Instant::now() + Duration::from_secs(2), true).unwrap();
        assert_eq!(message.body, CSS);
        assert!(message.reusable);
        let own = origin.origin();
        let state = route(&own, StylesheetMode::NoCors, 4096);
        let deadline = if cancelled {
            cancel.store(true, Ordering::Release);
            Instant::now() + Duration::from_secs(2)
        } else { Instant::now() };
        let calls = std::cell::Cell::new(0);
        let error = complete_response(Some(&state), message.body.len(), || {
            calls.set(calls.get() + 1);
            check(&cancel, deadline)
        }).unwrap_err();
        assert_eq!(calls.get(), 1);
        assert!(error.contains(if cancelled { "cancelled" } else { "timed out" }), "{error}");
        let failure = state.failure(error);
        assert_eq!(failure.received_bytes, CSS.len(), "Known completed data must survive failed handoff");
        assert_eq!(state.remaining_bytes(), 4096 - CSS.len());
    }
}

#[test]
fn resource_fetch_metadata_image_and_stylesheet_wire() {
    let owner = Site::new("127.0.0.1");
    let foreign = Site::new("localhost");
    let pixel = b"P6\n1 1\n255\nabc";
    owner.put("/own.ppm", 200, "Content-Type: image/x-portable-pixmap\r\n", pixel);
    foreign.put("/foreign.ppm", 200,
        "Content-Type: image/x-portable-pixmap\r\nAccess-Control-Allow-Origin: *\r\n", pixel);
    foreign.put("/plain.css", 200, "Content-Type: text/css\r\n", CSS);
    foreign.put("/cors.css", 200, &format!(
        "Content-Type: text/css\r\nAccess-Control-Allow-Origin: {}\r\n", format!("http://{}", owner.origin.host_header())), CSS);
    let location = crate::navigation::Location {
        url: Some(owner.origin.clone()), path: None, root: None, fragment: None,
    };
    let mut policy = crate::csp::PolicySet::new(&location);
    policy.add_header(&format!("img-src 'self' localhost:{}; style-src *", foreign.origin.port));
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    assert_eq!(pool.fetch_image(&owner.url("/own.ppm"), 4096, &owner.origin.origin(),
        FetchMode::Normal, "image", &policy, 1, marks(true), None).unwrap().body, pixel);
    assert_eq!(pool.fetch_image(&foreign.url("/foreign.ppm"), 4096, &owner.origin.origin(),
        FetchMode::Normal, "image", &policy, 1, marks(true), None).unwrap().body, pixel);
    assert_eq!(pool.fetch_stylesheet(&foreign.url("/plain.css"), 4096, &owner.origin.origin(),
        FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap().response.body, CSS);
    assert_eq!(pool.fetch_stylesheet(&foreign.url("/cors.css"), 4096, &owner.origin.origin(),
        FetchMode::Normal, StylesheetMode::Anonymous, &allow).unwrap().response.body, CSS);
    let own = owner.take();
    let other = foreign.take();
    assert_eq!(own.len(), 1);
    assert_eq!(other.len(), 3);
    for (request, site, mode, destination) in [
        (&own[0], "same-origin", "no-cors", "image"),
        (&other[0], "cross-site", "no-cors", "image"),
        (&other[1], "cross-site", "no-cors", "style"),
        (&other[2], "cross-site", "cors", "style"),
    ] {
        for (name, value) in [("Sec-Fetch-Site", site), ("Sec-Fetch-Mode", mode),
            ("Sec-Fetch-Dest", destination)] {
            assert!(request.contains(&format!("\r\n{name}: {value}\r\n")), "{name}: {value}");
        }
        assert!(!request.contains("\r\nSec-Fetch-User:"));
    }
}

#[test]
fn resource_fetch_metadata_stylesheet_redirect_return_stays_cross_site() {
    let owner = Site::new("127.0.0.1");
    let foreign = Site::new("localhost");
    owner.jump("/start.css", &foreign.url("/middle.css"), "");
    foreign.jump("/middle.css", &owner.url("/end.css"), "");
    owner.put("/end.css", 200, "Content-Type: text/css\r\n", CSS);
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let reply = pool.fetch_stylesheet(&owner.url("/start.css"), 4096,
        &owner.origin.origin(), FetchMode::Normal, StylesheetMode::NoCors, &allow).unwrap();
    assert_eq!(reply.response.body, CSS);
    let own = owner.take();
    let other = foreign.take();
    assert_eq!(own.len(), 2);
    assert_eq!(other.len(), 1);
    for (request, site) in [(&own[0], "same-origin"),
        (&other[0], "cross-site"), (&own[1], "cross-site")] {
        assert!(request.contains(&format!("\r\nSec-Fetch-Site: {site}\r\n")));
        assert!(request.contains("\r\nSec-Fetch-Mode: no-cors\r\n"));
        assert!(request.contains("\r\nSec-Fetch-Dest: style\r\n"));
    }
}
