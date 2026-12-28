//! Fonts from other origins are requested in CORS mode.
//! https://www.w3.org/TR/css-fonts-4/#font-fetching-requirements
use super::*;
use crate::font::tests::fixture_font;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;

type Answers = Arc<Mutex<HashMap<String, (String, Vec<u8>)>>>;

/// A host on this machine. It gives the prepared answers and keeps the requests.
pub(super) struct Host { pub(super) origin: String, answers: Answers, seen: Arc<Mutex<Vec<String>>>, stop: Arc<AtomicBool>, thread: Option<std::thread::JoinHandle<()>> }

impl Host {
    pub(super) fn new(name: &str) -> Self {
        let listener = TcpListener::bind((name, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{name}:{}", listener.local_addr().unwrap().port());
        let (answers, seen, stop) = (Answers::default(), Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (prepared, log, end) = (answers.clone(), seen.clone(), stop.clone());
        let thread = std::thread::spawn(move || while !end.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else { std::thread::sleep(Duration::from_millis(2)); continue };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let (mut request, mut byte) = (Vec::new(), [0]);
            while !request.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) { request.push(byte[0]); }
            let request = String::from_utf8(request).unwrap();
            let Some(path) = request.split(' ').nth(1).map(str::to_owned) else { continue };
            log.lock().unwrap().push(request);
            let (head, body) = prepared.lock().unwrap().get(&path).cloned().unwrap_or_else(|| ("404 Not Found\r\n".into(), Vec::new()));
            let _ = write!(stream, "HTTP/1.1 {head}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(&body);
        });
        Self { origin, answers, seen, stop, thread: Some(thread) }
    }
    pub(super) fn put(&self, path: &str, head: String, body: Vec<u8>) { self.answers.lock().unwrap().insert(path.into(), (head, body)); }
    pub(super) fn font(&self, path: &str, fields: &str) { self.put(path, format!("200 OK\r\nContent-Type: font/ttf\r\n{fields}"), fixture_font()); }
    pub(super) fn redirect(&self, path: &str, to: &str, fields: &str) { self.put(path, format!("302 Found\r\nLocation: {to}\r\n{fields}"), Vec::new()); }
    pub(super) fn text(&self, path: &str, kind: &str, fields: &str, text: &str) { self.put(path, format!("200 OK\r\nContent-Type: {kind}\r\n{fields}"), text.into()); }
    pub(super) fn requests(&self, path: &str) -> Vec<String> {
        self.seen.lock().unwrap().iter().filter(|request| request.split(' ').nth(1) == Some(path)).cloned().collect()
    }
    /// The one request of this path.
    pub(super) fn request(&self, path: &str) -> String {
        let found = self.requests(path);
        assert_eq!(found.len(), 1, "{path}");
        found[0].clone()
    }
    fn page(&self, fields: &str, faces: &[(&str, String)]) -> Loaded {
        let rules: String = faces.iter().map(|(name, source)| format!("@font-face{{font-family:{name};src:{source}}}")).collect();
        let text: String = faces.iter().map(|(name, _)| format!("<p style='font-family:{name}'>AV</p>")).collect();
        self.open(fields, &format!("<style>{rules}</style>{text}"))
    }
    pub(super) fn open(&self, fields: &str, source: &str) -> Loaded {
        self.text("/page", "text/html", fields, source);
        let location = navigation::address(&format!("{}/page", self.origin), &Location::home()).unwrap();
        super::super::load(&location, &Arc::new(AtomicBool::new(false)), &|_| {}, &crate::trust::Store::unconfigured(), http::FetchMode::Normal, true).unwrap()
    }
}
impl Drop for Host { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); self.thread.take().unwrap().join().unwrap(); } }

pub(super) fn field<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.lines().skip(1).find_map(|line| line.split_once(':').filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim()))
}

pub(super) fn has(loaded: &Loaded, name: &str) -> bool {
    loaded.fonts.select(&[name.into()], 400, false).is_some_and(|face| face.family == name)
}

const ANY: &str = "Access-Control-Allow-Origin: *\r\n";

#[test]
fn a_font_of_another_origin_needs_the_permission_of_its_host() {
    let (page, other) = (Host::new("127.0.0.1"), Host::new("127.0.0.1"));
    let cases = [
        ("Any", ANY.to_owned(), true), ("Exact", format!("Access-Control-Allow-Origin: {}\r\n", page.origin), true),
        ("Silent", String::new(), false), ("Wrong", format!("Access-Control-Allow-Origin: {}\r\n", other.origin), false),
        ("Null", "Access-Control-Allow-Origin: null\r\n".into(), false), ("Twice", format!("{ANY}{ANY}"), false),
    ];
    let mut faces: Vec<_> = cases.iter().map(|(name, fields, _)| {
        other.font(&format!("/{name}"), fields);
        (*name, format!("url({}/{name})", other.origin))
    }).collect();
    // A refused source gives way to the next one.
    other.font("/refused", "");
    other.font("/allowed", ANY);
    faces.push(("Second", format!("url({0}/refused),url({0}/allowed) format('truetype')", other.origin)));
    // The type and status rules are those of the page's own fonts.
    other.put("/Html", format!("200 OK\r\nContent-Type: text/html\r\n{ANY}"), fixture_font());
    faces.push(("Html", format!("url({}/Html)", other.origin)));
    other.put("/Gone", format!("410 Gone\r\nContent-Type: font/ttf\r\n{ANY}"), fixture_font());
    faces.push(("Gone", format!("url({}/Gone)", other.origin)));
    // Cookies do not know ports, so one of the page would fit the other host.
    let loaded = page.page("Set-Cookie: visit=1; Path=/\r\n", &faces);
    for (name, _, allowed) in &cases { assert_eq!(has(&loaded, name), *allowed, "{name}: {:?}", loaded.events); }
    assert!(has(&loaded, "Second") && !has(&loaded, "Html") && !has(&loaded, "Gone"));
    for path in ["/Any", "/Exact", "/Silent", "/Wrong", "/Null", "/Twice", "/refused", "/allowed", "/Html", "/Gone"] {
        let request = other.request(path);
        assert_eq!(field(&request, "Origin"), Some(page.origin.as_str()), "{path}");
        assert_eq!(field(&request, "Cookie"), None, "{path}");
        assert_eq!(["Dest", "Mode", "Site"].map(|name| field(&request, &format!("Sec-Fetch-{name}"))), [Some("font"), Some("cors"), Some("same-site")], "{path}");
    }
    assert!(loaded.events.iter().any(|event| event.contains("missing Access-Control-Allow-Origin")), "{:?}", loaded.events);
}

#[test]
fn fonts_of_the_page_origin_need_no_permission_and_get_its_cookies() {
    let page = Host::new("127.0.0.1");
    page.font("/own", "");
    page.redirect("/moved", "/target", "");
    page.font("/target", "");
    let loaded = page.page("Set-Cookie: visit=1; Path=/\r\n", &[("Own", "url(/own)".into()), ("Moved", "url(/moved)".into())]);
    assert!(has(&loaded, "Own") && has(&loaded, "Moved"), "{:?}", loaded.events);
    for path in ["/own", "/moved", "/target"] {
        let request = page.request(path);
        assert_eq!((field(&request, "Origin"), field(&request, "Cookie")), (None, Some("visit=1")), "{path}");
        assert_eq!(["Dest", "Mode", "Site"].map(|name| field(&request, &format!("Sec-Fetch-{name}"))), [Some("font"), Some("cors"), Some("same-origin")], "{path}");
    }
}

#[test]
fn redirects_of_fonts_keep_the_origin_or_hide_it() {
    let (page, one, two) = (Host::new("127.0.0.1"), Host::new("127.0.0.1"), Host::new("localhost"));
    let exact = format!("Access-Control-Allow-Origin: {}\r\n", page.origin);
    let null = "Access-Control-Allow-Origin: null\r\n";
    // Away from the page: the host that has the font decides.
    page.redirect("/out", &format!("{}/out", one.origin), "");
    one.font("/out", &exact);
    page.redirect("/closed", &format!("{}/closed", one.origin), "");
    one.font("/closed", "");
    // From one host to another: both decide, and the second one gets no origin.
    one.redirect("/on", &format!("{}/on", two.origin), &exact);
    two.font("/on", null);
    one.redirect("/named", &format!("{}/named", two.origin), &exact);
    two.font("/named", &exact);
    one.redirect("/silent", &format!("{}/silent", two.origin), "");
    two.font("/silent", ANY);
    // Back to the page: it is a CORS request still.
    one.redirect("/back", &format!("{}/back", page.origin), ANY);
    page.font("/back", null);
    one.redirect("/bare", &format!("{}/bare", page.origin), ANY);
    page.font("/bare", "");
    let at = |host: &Host, path: &str| format!("url({}{path})", host.origin);
    let loaded = page.page("Set-Cookie: visit=1; Path=/\r\n", &[("Out", at(&page, "/out")), ("Closed", at(&page, "/closed")), ("On", at(&one, "/on")),
        ("Named", at(&one, "/named")), ("Silent", at(&one, "/silent")), ("Back", at(&one, "/back")), ("Bare", at(&one, "/bare"))]);
    let found: Vec<_> = ["Out", "Closed", "On", "Named", "Silent", "Back", "Bare"].into_iter().filter(|name| has(&loaded, name)).collect();
    assert_eq!(found, ["Out", "On", "Back"], "{:?}", loaded.events);
    assert_eq!(field(&one.request("/out"), "Origin"), Some(page.origin.as_str()));
    for request in [two.request("/on"), two.request("/named"), page.request("/back"), page.request("/bare")] {
        assert_eq!((field(&request, "Origin"), field(&request, "Cookie")), (Some("null"), None), "{request}");
        assert_eq!(field(&request, "Sec-Fetch-Site"), Some(if request.contains("Host: localhost") { "cross-site" } else { "same-site" }), "{request}");
    }
    assert!(two.requests("/silent").is_empty(), "a redirect without permission is not followed");
}

#[test]
fn a_policy_decides_before_every_request_of_a_font() {
    let (page, one, two) = (Host::new("127.0.0.1"), Host::new("localhost"), Host::new("localhost"));
    one.font("/font", ANY);
    one.redirect("/moved", &format!("{}/font", two.origin), ANY);
    two.font("/font", ANY);
    let faces = [("Font", format!("url({}/font)", one.origin)), ("Moved", format!("url({}/moved)", one.origin))];
    for (policy, font, moved) in [
        ("font-src *".to_owned(), true, true), (format!("font-src {} {}", one.origin, two.origin), true, true), (format!("font-src {}", one.origin), true, false),
        ("font-src 'self'".into(), false, false), ("font-src 'none'".into(), false, false), ("default-src 'self' 'unsafe-inline'".into(), false, false),
        (format!("default-src 'none'; style-src 'unsafe-inline'; font-src {}/font", one.origin), true, false),
    ] {
        for host in [&one, &two] { host.seen.lock().unwrap().clear(); }
        let loaded = page.page(&format!("Content-Security-Policy: {policy}\r\n"), &faces);
        assert_eq!((has(&loaded, "Font"), has(&loaded, "Moved")), (font, moved), "{policy}: {:?}", loaded.events);
        assert_eq!((one.requests("/font").len(), two.requests("/font").len()), (usize::from(font), usize::from(moved)), "{policy}");
    }
}

#[test]
fn fonts_of_a_foreign_style_sheet_name_the_page_as_their_origin() {
    let (page, other) = (Host::new("127.0.0.1"), Host::new("localhost"));
    other.text("/style/sheet.css", "text/css", "", &format!("@font-face{{font-family:Near;src:url(near)}}@font-face{{font-family:Home;src:url({}/home)}}", page.origin));
    other.font("/style/near", ANY);
    page.font("/home", "");
    let loaded = page.open("", &format!("<link rel=stylesheet href='{}/style/sheet.css'><p style='font-family:Near'>AV</p><p style='font-family:Home'>AV</p>", other.origin));
    assert!(has(&loaded, "Near") && has(&loaded, "Home"), "{:?}", loaded.events);
    assert_eq!(field(&other.request("/style/near"), "Origin"), Some(page.origin.as_str()));
    assert_eq!(field(&other.request("/style/near"), "Sec-Fetch-Site"), Some("cross-site"));
    assert_eq!(field(&page.request("/home"), "Origin"), None);
}

#[test]
fn a_secure_page_requests_no_font_without_encryption() {
    let other = Host::new("127.0.0.1");
    other.font("/font", ANY);
    let url = |text: &str| crate::url::parse(text).unwrap().0;
    let (cancel, trust) = (Arc::new(AtomicBool::new(false)), crate::trust::Store::unconfigured());
    let pool = http::Pool::new(&cancel, &trust);
    let fetch = |origin: &str, limit| pool.fetch_font(&url(&format!("{}/font", other.origin)), limit, &url(origin).origin(), http::FetchMode::Normal, "font", &|_| Ok(()), false);
    assert!(fetch("https://secure.test/", 1 << 20).unwrap_err().contains("unencrypted"));
    assert!(other.requests("/font").is_empty());
    assert_eq!(fetch("http://plain.test/", 1 << 20).unwrap().body, fixture_font());
    // The limit of the caller holds for every origin.
    assert!(fetch("http://plain.test/", 16).is_err());
}
