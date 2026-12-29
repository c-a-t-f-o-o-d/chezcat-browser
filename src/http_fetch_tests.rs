//! One request for every kind of file. The table says what each of them sends
//! and gets, at its own origin, at others, and on its way between them.
use super::*;
use stylesheet::tests::Site;

const PIXEL: &[u8] = b"P6\n1 1\n255\nabc";
/// As text of a sheet, a script or a font.
const TEXT: &[u8] = b"/* */";

struct Sites { page: Site, near: Site, far: Site }

impl Sites {
    /// `near` is another origin of the same site, `far` is another site.
    fn new() -> Self {
        let sites = Self { page: Site::new("127.0.0.1"), near: Site::new("127.0.0.1"), far: Site::new("localhost") };
        let own = sites.page.origin.origin().to_string();
        for (name, body, mime) in [("script", TEXT, "text/javascript"), ("style", TEXT, "text/css"),
            ("image", PIXEL, "image/x-portable-pixmap"), ("font", TEXT, "font/ttf"), ("media", TEXT, "video/x-ivf")] {
            let fields = |allowed: &str| format!("Content-Type: {mime}\r\nSet-Cookie: {name}=set\r\nAccess-Control-Allow-Origin: {allowed}\r\nAccess-Control-Allow-Credentials: true\r\n");
            for (site, allowed) in [(&sites.page, "null"), (&sites.near, own.as_str()), (&sites.far, own.as_str())] {
                site.put(&format!("/{name}"), 200, &fields(allowed), body);
            }
            sites.far.put(&format!("/{name}-null"), 200, &fields("null"), body);
            sites.near.put(&format!("/{name}-kept"), 200, &format!("{}Cross-Origin-Resource-Policy: same-origin\r\n", fields(&own)), body);
            let allows = format!("Access-Control-Allow-Origin: {own}\r\nAccess-Control-Allow-Credentials: true\r\n");
            sites.near.jump(&format!("/{name}-back"), &sites.page.url(&format!("/{name}")), &allows);
            sites.near.jump(&format!("/{name}-on"), &sites.far.url(&format!("/{name}-null")), &allows);
        }
        sites
    }
}

/// One line for each request: the fields that the servers got, then the
/// result and whether the last server could set its cookie.
fn table(ask: impl Fn(&Pool<'_>, &HttpUrl, &Origin, &'static str, CorsSettingsMode, (bool, bool)) -> Result<(usize, String), String> + Sync) -> String {
    let ask = &ask;
    // The name `localhost` can take a second for each connection.
    std::thread::scope(|scope| {
        ["script", "style", "image", "font", "media"].map(|name| scope.spawn(move || rows(name, ask)))
            .into_iter().map(|rows| rows.join().unwrap()).collect()
    })
}

fn rows(name: &'static str, ask: &(impl Fn(&Pool<'_>, &HttpUrl, &Origin, &'static str, CorsSettingsMode, (bool, bool)) -> Result<(usize, String), String> + Sync)) -> String {
    let sites = Sites::new();
    let (cancel, trust) = (Arc::new(AtomicBool::new(false)), trust::Store::unconfigured());
    let origin = sites.page.origin.origin();
    let mut lines = String::new();
    let plain = (false, false);
    for (cors, label, embedder) in [
        (CorsSettingsMode::NoCors, "-", plain), (CorsSettingsMode::NoCors, "corp", (true, false)),
        (CorsSettingsMode::NoCors, "bare", (false, true)),
        (CorsSettingsMode::Anonymous, "cors", plain), (CorsSettingsMode::UseCredentials, "credentials", plain),
    ] {
        if name == "font" && cors != CorsSettingsMode::Anonymous || embedder != plain && !matches!(name, "script" | "style") { continue; }
        for (way, url) in [("own", sites.page.url(&format!("/{name}"))), ("near", sites.near.url(&format!("/{name}"))),
            ("kept", sites.near.url(&format!("/{name}-kept"))), ("back", sites.near.url(&format!("/{name}-back"))),
            ("on", sites.near.url(&format!("/{name}-on")))] {
            let cookies = Arc::new(crate::cookies::Session::default());
            cookies.set_http(&sites.page.origin, "own=1; Path=/").unwrap();
            let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(origin.clone()));
            let result = ask(&pool, &url, &origin, name, cors, embedder);
            let mut sent = Vec::new();
            for site in [&sites.page, &sites.near, &sites.far] {
                for request in site.take() {
                    let field = |name: &str| request.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": ")).unwrap_or("-").to_owned();
                    let origin_field = if field("Origin") == origin.to_string() { "page".into() } else { field("Origin") };
                    let order = if request.contains("-back ") || request.contains("-on ") { 0 } else { 1 };
                    sent.push((order, format!("[{} {} {} {} {}]", field("Sec-Fetch-Dest"), field("Sec-Fetch-Mode"), field("Sec-Fetch-Site"), origin_field, field("Cookie"))));
                }
            }
            sent.sort();
            let stored = [&sites.page, &sites.far].iter().any(|site| cookies.document(&site.origin).contains("=set"));
            let sent: Vec<_> = sent.into_iter().map(|(_, text)| text).collect();
            let result = match result {
                Ok((bytes, kind)) => format!("{bytes} {kind}"),
                Err(error) => error.lines().next().unwrap().to_owned(),
            };
            lines += &format!("{name} {label} {way}: {} {result}{}\n", sent.concat(), if stored { ", cookie" } else { "" });
        }
    }
    lines
}

#[test]
fn every_kind_of_file_keeps_its_rules_for_origins_cookies_and_answers() {
    let table = table(|pool, url, origin, name, cors, (require_corp, credentialless)| {
        let embedder = Embedder { require_corp, credentialless };
        let allow = |_: &HttpUrl| Ok(());
        let fetch = match name {
            "script" => Fetch { embedder, ..Fetch::file(url, origin, Destination::Script, name, cors, 4096, &allow) },
            "style" => Fetch::style(url, origin, cors, 4096, embedder, &allow),
            "image" => Fetch::file(url, origin, Destination::Image, name, cors, 4096, &allow),
            "font" => Fetch::file(url, origin, Destination::Font, name, cors, 4096, &allow),
            _ if cors == CorsSettingsMode::NoCors => Fetch { mode: Mode::SameOrigin, credentials: ScriptCredentials::Include,
                ..Fetch::file(url, origin, Destination::Media, name, cors, 4096, &allow) },
            _ => Fetch::file(url, origin, Destination::Media, name, cors, 4096, &allow),
        };
        Ok(pool.fetch(fetch).map(|response| (response.body.len(), if response.kind == ResponseKind::Opaque { "opaque" } else { "open" }.into()))?)
    });
    let expected = include_str!("http_fetch_table.txt").replace('\r', "");
    for (line, (got, wanted)) in table.lines().zip(expected.lines()).enumerate() { assert_eq!(got, wanted, "line {}", line + 1); }
    assert_eq!(table.lines().count(), expected.lines().count());
}

#[test]
fn a_sandboxed_page_loads_media_of_its_server_without_changing_cookies() {
    let sites = Sites::new();
    let (cancel, trust) = (Arc::new(AtomicBool::new(false)), trust::Store::unconfigured());
    let mut policy = crate::csp::PolicySet::new(&crate::navigation::Location { url: Some(sites.page.origin.clone()), path: None, root: None, fragment: None });
    policy.add_header("sandbox allow-scripts");
    let origin = policy.document_origin(&crate::navigation::Location { url: Some(sites.page.origin.clone()), path: None, root: None, fragment: None }).unwrap();
    assert!(origin.is_opaque());
    let cookies = Arc::new(crate::cookies::Session::default());
    cookies.set_http(&sites.page.origin, "own=1; Path=/").unwrap();
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(origin.clone()));
    let ask = |url: &HttpUrl| pool.fetch(Fetch { mode: Mode::SameOrigin, credentials: ScriptCredentials::Include,
        ..Fetch::file(url, &origin, Destination::Media, "media", CorsSettingsMode::NoCors, 4096, &|_| Ok(())) });
    assert_eq!(ask(&sites.page.url("/media")).unwrap().body, TEXT);
    let media = Fetch { mode: Mode::SameOrigin, credentials: ScriptCredentials::Include,
        ..Fetch::file(&sites.page.origin, &origin, Destination::Media, "media", CorsSettingsMode::NoCors, 4096, &|_| Ok(())) };
    assert!(!media.may_set_cookies(&sites.page.origin));
    let own = sites.page.origin.origin();
    assert!(Fetch { origin: Some(&own), ..media }.may_set_cookies(&sites.page.origin));
    let requests = sites.page.take();
    assert!(requests.len() == 1 && !requests[0].contains("\r\nCookie:") && !requests[0].contains("\r\nOrigin:"), "{requests:?}");
    assert_eq!(cookies.document(&sites.page.origin), "own=1");
    assert!(ask(&sites.near.url("/media")).unwrap_err().message.contains("Cross-origin"));
    assert!(sites.near.take().is_empty());
}

#[test]
fn a_secure_page_asks_no_insecure_address_for_any_kind_of_file() {
    let (cancel, trust) = (Arc::new(AtomicBool::new(false)), trust::Store::unconfigured());
    let pool = Pool::new(&cancel, &trust);
    let origin = crate::url::parse("https://page.test/").unwrap().0.origin();
    let site = Site::new("127.0.0.1");
    for destination in [Destination::Script, Destination::Style, Destination::Image, Destination::Font, Destination::Media] {
        for cors in [CorsSettingsMode::NoCors, CorsSettingsMode::Anonymous] {
            // The policy of the page decides about pictures that it only shows.
            if (destination, cors) == (Destination::Image, CorsSettingsMode::NoCors) { continue; }
            let failure = pool.fetch(Fetch::file(&site.url("/file"), &origin, destination, "file", cors, 4096, &|_| Ok(()))).unwrap_err();
            assert_eq!(failure.received_bytes, 0, "{destination:?} {cors:?} {failure}");
        }
    }
    assert!(site.take().is_empty());
}

#[test]
fn a_page_that_upgrades_its_requests_follows_no_redirect_to_an_insecure_address() {
    let (cancel, trust) = (Arc::new(AtomicBool::new(false)), trust::Store::unconfigured());
    let pool = Pool::new(&cancel, &trust);
    let (page, other) = (Site::new("127.0.0.1"), Site::new("127.0.0.1"));
    page.jump("/start", &other.url("/file"), "");
    let origin = page.origin.origin();
    for upgrade_insecure in [false, true] {
        let asked = Mutex::new(Vec::new());
        let guard = |url: &HttpUrl| { asked.lock().unwrap().push(url.secure); Ok(()) };
        let start = page.url("/start");
        let result = pool.fetch(Fetch { upgrade_insecure,
            ..Fetch::style(&start, &origin, CorsSettingsMode::NoCors, 4096, Embedder::default(), &guard) });
        assert!(result.is_err());
        assert_eq!(*asked.lock().unwrap(), [false, upgrade_insecure]);
        let plain = other.take().iter().filter(|request| request.starts_with("GET ")).count();
        assert_eq!(plain, usize::from(!upgrade_insecure));
    }
}

#[test]
fn foreign_files_of_a_credentialless_page_need_their_type_before_the_body() {
    let url = crate::url::parse("https://page.test/").unwrap().0;
    let origin = url.origin();
    let asks = |destination, cors, credentialless, crossed| Fetch { embedder: Embedder { require_corp: false, credentialless },
        ..Fetch::file(&url, &origin, destination, "file", cors, 4096, &|_| Ok(())) }.opaque_type(crossed);
    let none = CorsSettingsMode::NoCors;
    assert!(matches!(asks(Destination::Script, none, true, true), Some(OpaqueMime::Script)));
    assert!(matches!(asks(Destination::Style, none, true, true), Some(OpaqueMime::Style)));
    assert!(asks(Destination::Script, none, true, false).is_none());
    assert!(asks(Destination::Script, none, false, true).is_none());
    assert!(asks(Destination::Script, CorsSettingsMode::Anonymous, true, true).is_none());
}
