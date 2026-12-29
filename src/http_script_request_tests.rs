//! Original owned loopback request/CORS/policy/body/refusal checks.
use super::*;
use std::net::TcpListener;
use std::thread::{self, JoinHandle};
impl Pool<'_> {
    pub(crate) fn fetch_script_request(
        &self, url: &HttpUrl, request: &ScriptRequest, limit: usize, origin: &Origin, credentials: ScriptCredentials,
        policy: &crate::csp::PolicySet, guard: &ResourceFilter<'_>,
    ) -> Result<Response, String> {
        self.fetch_script_request_observed(url, request, limit, origin, credentials, policy, guard, false, false,
            FetchMode::Normal, ScriptRedirect::Follow, ScriptOriginHeader::Owner, None, None, None).map(|(response, _)| response)
    }

    /// Says the kind of the response with each part of it.
    #[allow(clippy::too_many_arguments)]
    fn fetch_script_request_observed(
        &self, url: &HttpUrl, request: &ScriptRequest, limit: usize, origin: &Origin, credentials: ScriptCredentials,
        policy: &crate::csp::PolicySet, guard: &ResourceFilter<'_>, force_preflight: bool, mode: impl Into<Mode>,
        cache: FetchMode, redirect: ScriptRedirect, origin_header: ScriptOriginHeader,
        referrer: Option<(&script_referrer::Spec, &HttpUrl)>,
        mut on_response: Option<&mut dyn FnMut(ScriptResponseKind, ResponseUpdate<'_>)>,
        body_sent: Option<&mut dyn FnMut()>,
    ) -> Result<(Response, ScriptResponseKind), String> {
        let payload = Request::Script { request: request.try_copy()?, origin: origin.clone(), origin_header };
        let observed = on_response.is_some();
        let mut kind = ScriptResponseKind::Basic;
        let mut observe = |update: ResponseUpdate<'_>| {
            if let ResponseUpdate::Headers(response) = &update { kind = response.kind; }
            on_response.as_deref_mut().unwrap()(kind, update);
        };
        let response = self.fetch_for_script(Fetch {
            origin: Some(origin), mode: mode.into(), credentials, redirect, cache, limit, guard: Some(guard),
            referrer: referrer.map(|(spec, document)| spec.hops(document)), force_preflight,
            on_response: observed.then_some(&mut observe as &mut dyn FnMut(ResponseUpdate<'_>)),
            body_sent: body_sent.map(|sent| sent as &mut dyn FnMut()),
            ..Fetch::document(url, &payload)
        }, policy)?;
        let kind = response.kind;
        Ok((response, kind))
    }
}

impl From<bool> for Mode {
    fn from(no_cors: bool) -> Self { if no_cors { Self::NoCors } else { Self::Cors } }
}

struct Site {
    origin: HttpUrl,
    routes: Arc<Mutex<Vec<(Option<&'static str>, String, Vec<u8>)>>>,
    seen: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl Site {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = crate::url::parse(&format!(
            "http://127.0.0.1:{}/document",
            listener.local_addr().unwrap().port()
        ))
        .unwrap()
        .0;
        let routes = Arc::new(Mutex::new(Vec::<(Option<&'static str>, String, Vec<u8>)>::new()));
        let served = routes.clone();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let requests = seen.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            while !done.load(Ordering::Acquire) && Instant::now() < deadline {
                let (mut stream, _) = match listener.accept() {
                    Ok(pair) => pair,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    Err(e) => panic!("owned script listener: {e}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read_exact(&mut byte).is_err() {
                        break;
                    }
                    head.push(byte[0]);
                    assert!(head.len() <= MAX_HEADER_BYTES);
                }
                let head = String::from_utf8(head).unwrap();
                let size = head
                    .lines()
                    .find_map(|line| {
                        line.split_once(':')
                            .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                            .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                assert!(size < 2 * 1024 * 1024);
                let mut body = vec![0; size];
                stream.read_exact(&mut body).unwrap();
                let mut parts = head.split_whitespace();
                let method = parts.next().unwrap_or("").to_owned();
                let path = parts.next().unwrap_or("").to_owned();
                requests.lock().unwrap().push((head, body));
                let routes = served.lock().unwrap();
                let wire = routes
                    .iter()
                    .find(|(verb, key, _)| *key == path && verb.is_none_or(|verb| verb == method))
                    .map(|(_, _, wire)| wire.as_slice())
                    .unwrap_or(
                        b"HTTP/1.1 404 Missing\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                let _ = stream.write_all(wire);
            }
        });
        Self {
            origin,
            routes,
            seen,
            stop,
            worker: Some(worker),
        }
    }
    fn url(&self, path: &str) -> HttpUrl {
        self.origin.resolve(path).unwrap().0
    }
    fn serialized(&self) -> String {
        format!("http://{}", self.origin.host_header())
    }
    fn put(&self, path: &str, status: u16, headers: &str, body: &[u8]) {
        self.respond(None, path, status, headers, body);
    }
    fn respond(&self, method: Option<&'static str>, path: &str, status: u16, headers: &str, body: &[u8]) {
        // A 204 preflight has no content and must not declare body framing.
        assert!(status != 204 || body.is_empty());
        let length = if status == 204 { String::new() } else { format!("Content-Length: {}\r\n", body.len()) };
        let mut wire = format!(
            "HTTP/1.1 {status} Fixture\r\n{headers}{length}Connection: close\r\n\r\n"
        )
        .into_bytes();
        wire.extend_from_slice(body);
        self.routes.lock().unwrap().push((method, path.into(), wire));
    }
    fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}
impl Drop for Site {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            if let Err(error) = worker.join() {
                if !thread::panicking() {
                    std::panic::resume_unwind(error);
                }
            }
        }
    }
}
fn policy(origin: &HttpUrl, text: &str) -> crate::csp::PolicySet {
    let mut policy = crate::csp::PolicySet::new(&crate::navigation::Location {
        url: Some(origin.clone()),
        path: None,
        fragment: None,
        root: None,
    });
    policy.add_header(text);
    policy
}
fn allow(_: &HttpUrl) -> Result<(), String> {
    Ok(())
}
fn req(method: ScriptMethod, headers: &[(&str, &str)], body: &[u8]) -> ScriptRequest {
    ScriptRequest {
        method,
        headers: headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
        body: body.to_vec(),
    }
}
fn field<'a>(head: &'a str, key: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        line.split_once(':')
            .filter(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.trim())
    })
}

#[test]
fn script_request_no_cors_filters_live_and_terminal_responses_after_crossing() {
    let source = Site::new();
    let target = Site::new();
    source.put("/basic", 200, "X-Fixture: visible\r\n", b"owner bytes");
    target.put("/foreign", 418, "X-Fixture: filtered\r\n", b"foreign bytes");
    target.put("/return", 302, &format!("Location: {}/basic\r\n", source.serialized()), b"");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policies = policy(&source.origin, "connect-src *");
    let check_opaque = |response: &Response| {
        assert_eq!(response.status, OPAQUE_STATUS);
        assert!(response.status_text.is_empty() && response.headers.is_empty());
        assert!(response.body.is_empty() && !response.redirected);
        assert_eq!(response.encoded_body_bytes, 0);
    };
    for url in [target.url("/foreign"), target.url("/return")] {
        let mut heads = 0;
        let (response, kind) = pool.fetch_script_request_observed(
            &url, &req(ScriptMethod::Get, &[], b""), 4096, &source.origin.origin(),
            ScriptCredentials::Omit, &policies, &allow, false, true, FetchMode::Normal,
            ScriptRedirect::Follow, ScriptOriginHeader::Owner, None,
            Some(&mut |kind, update| {
                assert_eq!(kind, ScriptResponseKind::Opaque);
                match update {
                    ResponseUpdate::Headers(head) => {
                        check_opaque(&head);
                        heads += 1;
                    }
                    ResponseUpdate::Body(..) => panic!("opaque body entered the observer"),
                }
            }), None,
        ).unwrap();
        assert_eq!(kind, ScriptResponseKind::Opaque);
        check_opaque(&response);
        assert_eq!(heads, 1);
    }
    let (response, kind) = pool.fetch_script_request_observed(
        &source.url("/basic"), &req(ScriptMethod::Get, &[], b""), 4096, &source.origin.origin(),
        ScriptCredentials::Omit, &policies, &allow, false, true, FetchMode::Normal,
        ScriptRedirect::Follow, ScriptOriginHeader::Owner, None, None, None,
    ).unwrap();
    assert_eq!(kind, ScriptResponseKind::Basic);
    assert_eq!(response.body, b"owner bytes");
    assert_eq!(response.header("x-fixture"), Some("visible"));
    let seen = target.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    for (head, body) in seen.iter() {
        assert!(head.starts_with("GET ") && body.is_empty());
        assert_eq!(field(head, "Origin"), None);
        assert_eq!(field(head, "Referer"), None);
    }
}

#[test]
fn script_request_no_cors_enforces_policies_and_post_wire_fields() {
    let source = Site::new();
    let target = Site::new();
    target.put("/post", 200, "X-Fixture: filtered\r\n", b"hidden");
    target.put("/blocked", 200, "Cross-Origin-Resource-Policy: same-origin\r\n", b"hidden");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policies = policy(&source.origin, "connect-src *");
    let mut embedded = policy(&source.origin, "connect-src *");
    embedded.add_embedder_header("require-corp");
    let connect_only_self = policy(&source.origin, "connect-src 'self'");
    for (rules, redirect, headers) in [
        (&policies, ScriptRedirect::Manual, &[][..]),
        (&policies, ScriptRedirect::Follow, &[("X-Fixture", "refused")][..]),
        (&embedded, ScriptRedirect::Follow, &[][..]),
        (&connect_only_self, ScriptRedirect::Follow, &[][..]),
    ] {
        let result = pool.fetch_script_request_observed(
            &target.url("/blocked"), &req(ScriptMethod::Get, headers, b""), 4096,
            &source.origin.origin(), ScriptCredentials::Omit, rules, &allow, false, true, FetchMode::Normal,
            redirect, ScriptOriginHeader::Owner, None,
            Some(&mut |_, _| panic!("refused response was published")), None,
        );
        assert!(result.is_err());
        assert_eq!(target.count(), 0);
    }
    let blocked = pool.fetch_script_request_observed(
        &target.url("/blocked"), &req(ScriptMethod::Get, &[], b""), 4096,
        &source.origin.origin(), ScriptCredentials::Omit, &policies, &allow, false, true, FetchMode::Normal,
        ScriptRedirect::Follow, ScriptOriginHeader::Owner, None,
        Some(&mut |_, _| panic!("CORP-blocked response was published")), None,
    );
    assert!(blocked.unwrap_err().contains("Cross-Origin-Resource-Policy"));
    let (response, kind) = pool.fetch_script_request_observed(
        &target.url("/post"), &req(ScriptMethod::Post, &[("content-type", "text/plain")], b"sample"),
        4096, &source.origin.origin(), ScriptCredentials::Omit, &policies, &allow, false, true, FetchMode::Normal,
        ScriptRedirect::Follow, ScriptOriginHeader::Null, None, None, None,
    ).unwrap();
    assert_eq!(kind, ScriptResponseKind::Opaque);
    assert!(response.body.is_empty());
    let seen = target.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    let (head, body) = &seen[1];
    assert!(head.starts_with("POST /post "));
    assert_eq!(field(head, "Origin"), Some("null"));
    assert_eq!(field(head, "Referer"), None);
    assert_eq!(body, b"sample");
}
#[test]
fn script_request_real_post_non_success_body_headers_and_large_payload_keep_form_limits_separate() {
    let site = Site::new();
    site.put("/post",418,"Content-Type: application/json\r\nX-Private: visible\r\nSet-Cookie: script_http=kept; Path=/\r\n",b"{\"actual\":true}");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let cookies = Arc::new(crate::cookies::Session::default());
    let pool =
        Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(site.origin.origin()));
    let body = "{\"original\":\"".to_owned() + &"x".repeat(140000) + "\"}";
    let request = req(
        ScriptMethod::Post,
        &[
            ("Content-Type", "application/json"),
            ("X-Original", "live"),
            ("Accept", "application/json"),
        ],
        body.as_bytes(),
    );
    let response = pool
        .fetch_script_request(
            &site.url("/post"),
            &request,
            4096,
            &site.origin.origin(),
            ScriptCredentials::SameOrigin,
            &policy(&site.origin, "connect-src 'self'"),
            &allow,
        )
        .unwrap();
    assert_eq!(response.status, 418);
    assert_eq!(response.body, b"{\"actual\":true}");
    assert_eq!(response.header("x-private"), Some("visible"));
    assert_eq!(response.header("set-cookie"), None);
    assert!(cookies.document(&site.origin).contains("script_http=kept"));
    let seen = site.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].0.starts_with("POST /post HTTP/1.1"));
    assert_eq!(field(&seen[0].0, "Content-Type"), Some("application/json"));
    assert_eq!(
        field(&seen[0].0, "Origin"),
        Some(site.serialized().as_str())
    );
    assert_eq!(seen[0].0.matches("Accept:").count(), 1);
    assert_eq!(seen[0].1, body.as_bytes());
    assert!(super::super::request(
        &site.url("/post"),
        &Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: vec![b'x'; crate::http::MAX_FORM_BYTES + 1],
            origin: Some(site.origin.clone())
        },
        FetchMode::Normal
    )
    .unwrap_err()
    .contains("64 MiB"));
}
#[test]
fn script_request_real_cors_filters_headers_and_obeys_credential_modes() {
    let a = Site::new();
    let b = Site::new();
    let headers=format!("Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Credentials: true\r\nAccess-Control-Expose-Headers: X-Visible\r\nX-Visible: kept\r\nX-Secret: hidden\r\nContent-Type: text/plain\r\nSet-Cookie: server=real; Path=/\r\n",a.serialized());
    b.put("/data", 200, &headers, b"real foreign body");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let cookies = Arc::new(crate::cookies::Session::default());
    cookies
        .set_http(&b.origin, "fixture=kept; Path=/; SameSite=Strict")
        .unwrap();
    let pool =
        Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(a.origin.origin()));
    let request = req(ScriptMethod::Get, &[], b"");
    let p = policy(&a.origin, "connect-src *");
    for credentials in [
        ScriptCredentials::SameOrigin,
        ScriptCredentials::Include,
        ScriptCredentials::Omit,
    ] {
        let response = pool
            .fetch_script_request(
                &b.url("/data"),
                &request,
                4096,
                &a.origin.origin(),
                credentials,
                &p,
                &allow,
            )
            .unwrap();
        assert_eq!(response.body, b"real foreign body");
        assert_eq!(response.header("x-visible"), Some("kept"));
        assert_eq!(response.header("x-secret"), None);
        assert_eq!(response.header("set-cookie"), None);
        assert_eq!(response.header("access-control-allow-origin"), None);
    }
    let seen = b.seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    for (index, (head, _)) in seen.iter().enumerate() {
        assert_eq!(field(head, "Origin"), Some(a.serialized().as_str()));
        assert_eq!(field(head, "Cookie").is_some(), index == 1);
    }
}
#[test]
fn script_response_observer_only_receives_admitted_cross_origin_headers_and_bytes() {
    let source = Site::new();
    let target = Site::new();
    target.put("/denied", 200, "X-Private: hidden\r\n", b"denied bytes");
    target.put("/allowed", 200, "Access-Control-Allow-Origin: *\r\nX-Private: hidden\r\n", b"allowed bytes");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policies = policy(&source.origin, "connect-src *");

    for (path, allowed) in [("/denied", false), ("/allowed", true)] {
        let mut events = Vec::new();
        let mut observe = |kind, update: ResponseUpdate<'_>| match update {
            ResponseUpdate::Headers(head) => {
                assert_eq!(kind, ScriptResponseKind::Cors);
                assert_eq!(head.status, 200);
                assert_eq!(head.header("x-private"), None);
                events.push(Vec::new());
            }
            ResponseUpdate::Body(prefix, _) => events.push(prefix.to_vec()),
        };
        let result = pool.fetch_script_request_observed(
            &target.url(path), &req(ScriptMethod::Get, &[], b""), 4096,
            &source.origin.origin(), ScriptCredentials::Omit, &policies, &allow, false, false, FetchMode::Normal,
            ScriptRedirect::Follow, ScriptOriginHeader::Owner, None, Some(&mut observe), None,
        );
        if allowed {
            let (response, kind) = result.unwrap();
            assert_eq!(kind, ScriptResponseKind::Cors);
            assert_eq!(response.body, b"allowed bytes");
            assert!(events.first().is_some_and(Vec::is_empty));
            assert_eq!(events.last().map(Vec::as_slice), Some(b"allowed bytes".as_slice()));
        } else {
            assert!(result.unwrap_err().contains("CORS"));
            assert!(events.is_empty());
        }
    }
}

#[test]
fn script_cors_response_grant_list_filters_live_and_final_headers() {
    let source = Site::new();
    let target = Site::new();
    let fields = format!(
        "Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Credentials: true\r\n\
         Content-Type: text/plain\r\nX-Listed: one\r\nX-Second: two\r\nX-Unlisted: other\r\n\
         Set-Cookie: observed=one; Path=/\r\nSet-Cookie2: observed=two; Path=/\r\n",
        source.serialized()
    );
    for (path, grants) in [
        ("/repeated", "Access-Control-Expose-Headers: x-LISTED, ,\r\nAccess-Control-Expose-Headers: X-Second\r\n"),
        ("/wildcard", "Access-Control-Expose-Headers: X-Listed, X-Second, *, Set-Cookie, Set-Cookie2\r\n"),
        ("/invalid", "Access-Control-Expose-Headers: X-Listed, X-Second, *\r\nAccess-Control-Expose-Headers: unexpected value\r\n"),
    ] {
        target.put(path, 200, &format!("{fields}{grants}"), b"response");
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policies = policy(&source.origin, "connect-src *");
    let request = req(ScriptMethod::Get, &[], b"");

    for (path, credentials, listed, unlisted) in [
        ("/repeated", ScriptCredentials::Omit, true, false),
        ("/wildcard", ScriptCredentials::Omit, true, true),
        ("/wildcard", ScriptCredentials::Include, true, false),
        ("/invalid", ScriptCredentials::Omit, false, false),
        ("/invalid", ScriptCredentials::Include, false, false),
    ] {
        let verify_headers = |response: &Response| {
            assert_eq!(response.header("content-type"), Some("text/plain"));
            assert_eq!(response.header("x-listed"), listed.then_some("one"));
            assert_eq!(response.header("x-second"), listed.then_some("two"));
            assert_eq!(response.header("x-unlisted"), unlisted.then_some("other"));
            assert_eq!(response.header("set-cookie"), None);
            assert_eq!(response.header("set-cookie2"), None);
        };
        let mut live_headers = 0;
        let mut observe = |kind, update: ResponseUpdate<'_>| {
            assert_eq!(kind, ScriptResponseKind::Cors);
            if let ResponseUpdate::Headers(head) = update {
                verify_headers(&head);
                live_headers += 1;
            }
        };
        let (response, kind) = pool.fetch_script_request_observed(
            &target.url(path), &request, 4096, &source.origin.origin(), credentials, &policies,
            &allow, false, false, FetchMode::Normal, ScriptRedirect::Follow, ScriptOriginHeader::Owner, None,
            Some(&mut observe), None,
        ).unwrap();
        assert_eq!(kind, ScriptResponseKind::Cors);
        assert_eq!(live_headers, 1);
        verify_headers(&response);
        assert_eq!(response.body, b"response");
    }
}

#[test]
fn script_preflight_cache_grants_are_scoped_and_expire() {
    let target = crate::url::parse("http://127.0.0.1:8123/write?key=one").unwrap().0;
    let other = crate::url::parse("http://127.0.0.1:8123/write?key=two").unwrap().0;
    let now = Instant::now();
    let age = Duration::from_secs(5);
    let cache = PreflightCache::default();
    let key = PreflightKey { origin: "http://127.0.0.1:8180", target: &target, credentialed: false, generation: 0 };
    let credentialed = PreflightKey { credentialed: true, ..key };
    let headers = ["x-mixed".to_owned()];
    let authorization = ["authorization".to_owned()];

    cache.remember(key, &["PATCH"], &["*"], age, now);
    assert!(cache.permits(key, &ScriptMethod::Patch, &headers, false, now));
    assert!(!cache.permits(key, &ScriptMethod::Patch, &authorization, false, now));
    assert!(!cache.permits(key, &ScriptMethod::Put, &headers, false, now));
    assert!(!cache.permits(key, &ScriptMethod::Post, &headers, true, now));
    assert!(!cache.permits(credentialed, &ScriptMethod::Patch, &headers, false, now));
    assert!(!cache.permits(PreflightKey { target: &other, ..key }, &ScriptMethod::Patch, &headers, false, now));
    assert!(!cache.permits(PreflightKey { origin: "http://127.0.0.1:8181", ..key }, &ScriptMethod::Patch, &headers, false, now));
    assert!(!PreflightCache::default().permits(key, &ScriptMethod::Patch, &headers, false, now));

    cache.remember(credentialed, &["PATCH"], &["*", "AuThorization"], age, now);
    assert!(!cache.permits(credentialed, &ScriptMethod::Patch, &headers, false, now));
    assert!(cache.permits(credentialed, &ScriptMethod::Patch, &authorization, false, now));
    assert!(cache.permits(key, &ScriptMethod::Patch, &headers, false, now + age - Duration::from_millis(1)));
    assert!(!cache.permits(key, &ScriptMethod::Patch, &headers, false, now + age));

    cache.remember(key, &["PATCH"], &["X-Mixed"], age, now + age);
    assert!(cache.permits(key, &ScriptMethod::Patch, &headers, false, now + age));
    cache.remember(key, &["PATCH"], &["X-Mixed"], Duration::ZERO, now + age);
    assert!(!cache.permits(key, &ScriptMethod::Patch, &headers, false, now + age));
}

#[test]
fn site_data_cache_generation_invalidates_each_worker_without_touching_other_origins() {
    let session = crate::cookies::Session::default();
    let target = crate::url::parse("https://api.example.test/write").unwrap().0;
    let other = crate::url::parse("https://other.example.test/write").unwrap().0;
    let source = crate::url::parse("https://api.example.test/logout").unwrap().0;
    let origin = "https://page.example.org";
    let headers = ["x-write".to_owned()];
    let now = Instant::now();
    let age = Duration::from_secs(60);
    let first = PreflightCache::default();
    let second = PreflightCache::default();
    let key = PreflightKey { origin, target: &target, credentialed: false, generation: 0 };
    let other_key = PreflightKey { target: &other, ..key };
    for cache in [&first, &second] {
        cache.remember(key, &["PUT"], &["X-Write"], age, now);
        cache.remember(other_key, &["PUT"], &["X-Write"], age, now);
        assert!(cache.permits(key, &ScriptMethod::Put, &headers, false, now));
    }
    let source_origin = source.origin();
    let access = crate::cookies::Access::new(Some(&source_origin), &source);
    store_response_cookies(Some(&session), &source, access, true,
        Some(session.clear_generation().unwrap()),
        &[("Clear-Site-Data".into(), "\"cache\"".into())]).unwrap();
    let current = session.cache_generation(&target).unwrap();
    assert_eq!(current, 1);
    for cache in [&first, &second] {
        let fresh = PreflightKey { generation: current, ..key };
        assert!(!cache.permits(fresh, &ScriptMethod::Put, &headers, false, now));
        assert!(cache.permits(other_key, &ScriptMethod::Put, &headers, false, now));
        // A preflight started before the clear cannot restore authority.
        cache.remember(key, &["PUT"], &["X-Write"], age, now);
        assert!(!cache.permits(fresh, &ScriptMethod::Put, &headers, false, now));
        cache.remember(fresh, &["PUT"], &["X-Write"], age, now);
        assert!(cache.permits(fresh, &ScriptMethod::Put, &headers, false, now));
    }
}

#[test]
fn script_preflight_cache_max_age_uses_default_zero_and_ceiling() {
    for (values, seconds) in [
        (&[][..], 5),
        (&["\t 0 "][..], 0),
        (&["007"][..], 7),
        (&["-1"][..], 5),
        (&["0, 1"][..], 5),
        (&["10", "10"][..], 5),
        (&["123456789012345678901234567890"][..], 600),
    ] {
        let fields = values.iter().map(|value| ("Access-Control-Max-Age".to_owned(), (*value).to_owned())).collect::<Vec<_>>();
        assert_eq!(max_age(&fields), Duration::from_secs(seconds));
    }
}

#[test]
fn script_preflight_cache_reuses_valid_grants_and_recovers_after_refusal() {
    let owner = Site::new();
    let server = Site::new();
    let base = format!("Access-Control-Allow-Origin: {}\r\n", owner.serialized());
    let permits = format!(
        "{base}Access-Control-Allow-Methods: PUT, PATCH\r\nAccess-Control-Allow-Headers: X-First, X-Second\r\nAccess-Control-Max-Age: 120\r\n"
    );
    server.respond(Some("OPTIONS"), "/entry", 204, &permits, b"");
    server.respond(Some("PUT"), "/entry", 200, &base, b"first");
    server.respond(Some("PATCH"), "/entry", 200, &base, b"second");
    let trust = trust::Store::unconfigured();
    let cancel = Arc::new(AtomicBool::new(false));
    let cache = PreflightCache::default();
    let policies = policy(&owner.origin, "connect-src *");
    let pool = Pool::new(&cancel, &trust).with_script_preflight_cache(&cache);
    let target = server.url("/entry");

    let send = |method, name, guard: &ResourceFilter<'_>| {
        pool.fetch_script_request(
            &target, &req(method, &[(name, "value")], b"body"), 1024, &owner.origin.origin(),
            ScriptCredentials::Omit, &policies, guard,
        )
    };
    assert_eq!(send(ScriptMethod::Put, "X-First", &allow).unwrap().body, b"first");
    assert_eq!(send(ScriptMethod::Patch, "X-Second", &allow).unwrap().body, b"second");
    assert_eq!(server.count(), 3);

    let deny = |_: &HttpUrl| Err("resource policy refused".to_owned());
    assert!(send(ScriptMethod::Patch, "X-Second", &deny).unwrap_err().contains("resource policy"));
    assert_eq!(server.count(), 3);
    assert_eq!(send(ScriptMethod::Put, "X-First", &allow).unwrap().body, b"first");
    assert_eq!(server.count(), 5);

    server.routes.lock().unwrap().retain(|(method, _, _)| *method != Some("PATCH"));
    server.respond(Some("PATCH"), "/entry", 200, "", b"fixture response");
    assert!(send(ScriptMethod::Patch, "X-Second", &allow).unwrap_err().contains("CORS"));
    assert_eq!(server.count(), 6);
    assert_eq!(send(ScriptMethod::Put, "X-First", &allow).unwrap().body, b"first");
    assert_eq!(server.count(), 8);
}

#[test]
fn script_request_extension_method_requires_an_exact_preflight_and_cache_grant() {
    let owner = Site::new();
    let server = Site::new();
    let cors = format!("Access-Control-Allow-Origin: {}\r\n", owner.serialized());
    let grants = format!("{cors}Access-Control-Allow-Methods: ProPFind\r\nAccess-Control-Max-Age: 120\r\n");
    server.respond(Some("OPTIONS"), "/entry", 204, &grants, b"");
    server.respond(Some("ProPFind"), "/entry", 200, &cors, b"accepted");
    let trust = trust::Store::unconfigured();
    let cancel = Arc::new(AtomicBool::new(false));
    let cache = PreflightCache::default();
    let trace = network_trace::Trace::default();
    let pool = Pool::new(&cancel, &trust)
        .with_script_preflight_cache(&cache)
        .with_network_trace(trace.clone());
    let target = server.url("/entry");
    let policies = policy(&owner.origin, "connect-src *");
    let send = |method| {
        pool.fetch_script_request(
            &target, &req(ScriptMethod::from_fetch(method), &[], b"payload"), 1024, &owner.origin.origin(),
            ScriptCredentials::Omit, &policies, &allow,
        )
    };
    assert_eq!(send("ProPFind".into()).unwrap().body, b"accepted");
    assert_eq!(send("ProPFind".into()).unwrap().body, b"accepted");
    assert!(send("PROPFIND".into()).unwrap_err().contains("method"));
    assert!(send("a".repeat(MAX_LINE_BYTES + 1)).is_err());
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen.len(), 4);
    assert_eq!(field(&seen[0].0, "Access-Control-Request-Method"), Some("ProPFind"));
    for (head, body) in &seen[1..3] {
        assert!(head.starts_with("ProPFind /entry HTTP/1.1\r\n"));
        assert_eq!(body, b"payload");
    }
    assert_eq!(field(&seen[3].0, "Access-Control-Request-Method"), Some("PROPFIND"));
    let methods: Vec<_> = trace.snapshot().rows.into_iter().map(|row| row.method).collect();
    assert!(methods.contains(&"EXTENSION"));
    assert!(!methods.contains(&"ProPFind"));
}

#[test]
fn script_cors_range_safelist_controls_the_wire_preflight() {
    let source = Site::new();
    let target = Site::new();
    let origin = source.serialized();
    let cors = format!("Access-Control-Allow-Origin: {origin}\r\n");
    target.respond(Some("GET"), "/range", 206, &cors, b"part");
    target.respond(Some("OPTIONS"), "/range", 403, &cors, b"denied");
    target.respond(
        Some("OPTIONS"),
        "/granted",
        204,
        &format!("{cors}Access-Control-Allow-Headers: range\r\n"),
        b"",
    );
    target.respond(Some("GET"), "/granted", 206, &cors, b"part");

    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policies = policy(&source.origin, "connect-src *");
    let fetch = |path, headers: &[(&str, &str)]| {
        pool.fetch_script_request(
            &target.url(path),
            &req(ScriptMethod::Get, headers, b""),
            4096,
            &source.origin.origin(),
            ScriptCredentials::Omit,
            &policies,
            &allow,
        )
    };

    let safe = ["bytes=0-", "bytes=0002-2", "bytes=18446744073709551616-18446744073709551617"];
    for value in safe {
        assert_eq!(fetch("/range", &[("Range", value)]).unwrap().body, b"part");
    }

    let oversized = format!("bytes={}-", "0".repeat(122));
    let unsafe_values = [
        "bytes=-5",
        "bytes=5-4",
        "bytes=0-5,8-10",
        "bytes= 0-5",
        "Bytes=0-5",
        "bytes=18446744073709551617-18446744073709551616",
        oversized.as_str(),
    ];
    for value in unsafe_values {
        assert!(fetch("/range", &[("Range", value)]).unwrap_err().contains("preflight"));
    }
    assert!(fetch("/range", &[("Range", "bytes=0-5"), ("range", "bytes=8-10")])
        .unwrap_err()
        .contains("preflight"));
    assert_eq!(fetch("/granted", &[("Range", "bytes=-5")]).unwrap().body, b"part");

    let seen = target.seen.lock().unwrap();
    assert_eq!(seen.len(), safe.len() + unsafe_values.len() + 3);
    for ((head, _), value) in seen.iter().zip(safe) {
        assert!(head.starts_with("GET /range "));
        assert_eq!(field(head, "Range"), Some(value));
    }
    for (head, body) in &seen[safe.len()..seen.len() - 1] {
        assert!(head.starts_with("OPTIONS "));
        assert_eq!(field(head, "Access-Control-Request-Headers"), Some("range"));
        assert_eq!(field(head, "Range"), None);
        assert!(body.is_empty());
    }
    let (last, _) = seen.last().unwrap();
    assert!(last.starts_with("GET /granted "));
    assert_eq!(field(last, "Range"), Some("bytes=-5"));
}

#[test]
fn script_request_cors_denial_does_not_send_preflighted_request() {
    let a = Site::new();
    let b = Site::new();
    b.put("/missing", 200, "X-Secret: private\r\n", b"unreadable");
    b.put(
        "/wild",
        200,
        "Access-Control-Allow-Origin: *\r\n",
        b"unreadable",
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let p = policy(&a.origin, "connect-src *");
    let get = req(ScriptMethod::Get, &[], b"");
    assert!(pool
        .fetch_script_request(
            &b.url("/missing"),
            &get,
            4096,
            &a.origin.origin(),
            ScriptCredentials::SameOrigin,
            &p,
            &allow
        )
        .unwrap_err()
        .contains("CORS"));
    assert!(pool
        .fetch_script_request(
            &b.url("/wild"),
            &get,
            4096,
            &a.origin.origin(),
            ScriptCredentials::Include,
            &p,
            &allow
        )
        .unwrap_err()
        .contains("wildcard"));
    let before = b.count();
    b.respond(Some("OPTIONS"), "/denied", 403, &format!(
        "Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Credentials: true\r\n", a.serialized()), b"refused");
    for request in [
        req(ScriptMethod::Put, &[], b"write"),
        req(
            ScriptMethod::Post,
            &[("Content-Type", "application/json")],
            b"{}",
        ),
        req(ScriptMethod::Get, &[("X-Private", "secret")], b""),
    ] {
        assert!(pool
            .fetch_script_request(
                &b.url("/denied"),
                &request,
                4096,
                &a.origin.origin(),
                ScriptCredentials::Include,
                &p,
                &allow
            )
            .unwrap_err()
            .contains("preflight"));
    }
    let seen = b.seen.lock().unwrap();
    assert_eq!(seen.len(), before + 3);
    for (head, body) in &seen[before..] {
        assert!(head.starts_with("OPTIONS /denied "));
        assert!(body.is_empty());
        assert_eq!(field(head, "X-Private"), None);
    }
}

#[test]
fn script_preflight_grants_credentials_and_authorization_only_on_actual_request() {
    let a = Site::new();
    let b = Site::new();
    let cors = format!("Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Credentials: true\r\n", a.serialized());
    b.respond(Some("OPTIONS"), "/write", 200, &format!(
        "{cors}Access-Control-Allow-Methods: PUT\r\nAccess-Control-Allow-Headers: X-Z, Content-Type\r\nAccess-Control-Allow-Headers: Authorization, x-a\r\nSet-Cookie: preflight=forbidden; Path=/\r\n"),
        b"ignored regardless of the final body budget");
    b.respond(Some("PUT"), "/write", 200, &format!("{cors}Set-Cookie: written=yes; Path=/\r\n"), b"done");
    let cookies = Arc::new(crate::cookies::Session::default());
    cookies.set_document(&b.origin, "prior=yes; Path=/; SameSite=Strict").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), Some(a.origin.origin()));
    let request = req(ScriptMethod::Put, &[
        ("X-Z", "last"), ("Content-Type", "application/json"), ("X-A", "first"), ("Authorization", "fixture")
    ], b"upload");
    let response = pool.fetch_script_request(&b.url("/write"), &request, 4, &a.origin.origin(),
        ScriptCredentials::Include, &policy(&a.origin, "connect-src *"), &allow).unwrap();
    assert_eq!(response.body, b"done");
    let seen = b.seen.lock().unwrap();
    let [(options, empty), (actual, payload)] = seen.as_slice() else { panic!("unexpected requests: {seen:?}"); };
    assert!(options.starts_with("OPTIONS /write "));
    assert_eq!(field(options, "Access-Control-Request-Headers"), Some("authorization,content-type,x-a,x-z"));
    assert_eq!(field(options, "Access-Control-Request-Method"), Some("PUT"));
    for field_name in ["Authorization", "Cookie", "Content-Type", "X-A", "X-Z"] {
        assert_eq!(field(options, field_name), None);
    }
    assert!(empty.is_empty());
    assert!(actual.starts_with("PUT /write "));
    assert_eq!(field(actual, "Authorization"), Some("fixture"));
    assert_eq!(field(actual, "Cookie"), Some("prior=yes"));
    assert_eq!(field(actual, "Access-Control-Request-Method"), None);
    assert_eq!(payload, b"upload");
    assert!(cookies.document(&b.origin).contains("written=yes"));
    assert!(!cookies.document(&b.origin).contains("preflight="));
}

#[test]
fn script_preflight_rejects_malformed_and_overbroad_grants_and_never_follows_options_redirect() {
    let a = Site::new();
    let b = Site::new();
    let cors = format!("Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Credentials: true\r\n", a.serialized());
    let cases = [
        ("/method-case", 204, format!("{cors}Access-Control-Allow-Methods: put\r\nAccess-Control-Allow-Headers: authorization\r\n"), ScriptCredentials::Omit, "method"),
        ("/headers", 204, format!("{cors}Access-Control-Allow-Methods: PUT\r\nAccess-Control-Allow-Headers: authorization, [bad]\r\n"), ScriptCredentials::Omit, "token"),
        ("/authorization", 204, format!("{cors}Access-Control-Allow-Methods: *\r\nAccess-Control-Allow-Headers: *\r\n"), ScriptCredentials::Omit, "unsafe request header"),
        ("/credential-method", 204, format!("{cors}Access-Control-Allow-Methods: *\r\nAccess-Control-Allow-Headers: authorization\r\n"), ScriptCredentials::Include, "method"),
        ("/credential-header", 204, format!("{cors}Access-Control-Allow-Methods: PUT\r\nAccess-Control-Allow-Headers: *\r\n"), ScriptCredentials::Include, "unsafe request header"),
        ("/redirect", 307, format!("{cors}Location: {}\r\n", a.url("/must-not-contact").display()), ScriptCredentials::Omit, "status"),
    ];
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policy = policy(&a.origin, "connect-src *");
    let request = req(ScriptMethod::Put, &[("Authorization", "fixture")], b"write");
    for (path, status, headers, credentials, error) in &cases {
        b.respond(Some("OPTIONS"), path, *status, headers, b"");
        let observed = pool.fetch_script_request(&b.url(path), &request, 128,
            &a.origin.origin(), *credentials, &policy, &allow).unwrap_err();
        assert!(observed.contains(error), "{path}: {observed}");
    }
    b.respond(Some("OPTIONS"), "/recovery", 204, "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: *\r\nAccess-Control-Allow-Headers: *, authorization\r\n", b"");
    b.respond(Some("PUT"), "/recovery", 200, "Access-Control-Allow-Origin: *\r\n", b"recovered");
    assert_eq!(pool.fetch_script_request(&b.url("/recovery"), &request, 128, &a.origin.origin(),
        ScriptCredentials::Omit, &policy, &allow).unwrap().body, b"recovered");
    assert_eq!(a.count(), 0);
    let seen = b.seen.lock().unwrap();
    assert_eq!(seen.len(), cases.len() + 2);
    assert!(seen[..cases.len()].iter().all(|(head, body)| head.starts_with("OPTIONS ") && body.is_empty()));
}
#[test]
fn script_preflight_uses_redirected_method_headers_and_null_origin() {
    let a = Site::new();
    let b = Site::new();
    let c = Site::new();
    let cors = format!("Access-Control-Allow-Origin: {}\r\n", a.serialized());
    b.respond(Some("OPTIONS"), "/first", 204, &format!(
        "{cors}Access-Control-Allow-Headers: authorization, content-type, x-test\r\n"), b"");
    b.respond(Some("POST"), "/first", 303, &format!(
        "{cors}Location: {}\r\n", c.url("/last").display()), b"");
    c.respond(Some("OPTIONS"), "/last", 204,
        "Access-Control-Allow-Origin: null\r\nAccess-Control-Allow-Headers: x-test\r\n", b"");
    c.respond(Some("GET"), "/last", 200, "Access-Control-Allow-Origin: null\r\n", b"final");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let request = req(ScriptMethod::Post, &[
        ("Authorization", "first-only"), ("Content-Type", "application/json"), ("X-Test", "permitted")
    ], b"upload");
    let response = pool.fetch_script_request(&b.url("/first"), &request, 32, &a.origin.origin(),
        ScriptCredentials::SameOrigin, &policy(&a.origin, "connect-src *"), &allow).unwrap();
    assert!(response.redirected);
    assert_eq!(response.body, b"final");
    let requests = c.seen.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(field(&requests[0].0, "Access-Control-Request-Method"), Some("GET"));
    assert_eq!(field(&requests[0].0, "Access-Control-Request-Headers"), Some("x-test"));
    for (head, body) in requests.iter() {
        assert_eq!(field(head, "Origin"), Some("null"));
        assert_eq!(field(head, "Authorization"), None);
        assert_eq!(field(head, "Content-Type"), None);
        assert!(body.is_empty());
    }
}

#[test]
fn script_request_connect_path_applies_only_before_redirect() {
    let mut site = Site::new();
    site.origin.host = "localhost".into();
    site.put("/assets/entry", 302, "Location: /other/final\r\n", b"");
    site.put("/other/final", 200, "Content-Type: text/plain\r\n", b"redirected script body");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policy = policy(&site.origin, &format!(
        "connect-src http://localhost:{}/assets/entry", site.origin.port,
    ));
    let result = pool.fetch_script_request(
        &site.url("/assets/entry"), &req(ScriptMethod::Get, &[], b""), 4096,
        &site.origin.origin(), ScriptCredentials::SameOrigin, &policy, &allow,
    );
    let seen = site.seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "result={result:?}");
    assert!(seen[0].0.starts_with("GET /assets/entry "));
    assert!(seen[1].0.starts_with("GET /other/final "));
    assert_eq!(result.unwrap().body, b"redirected script body");
}

#[test]
fn script_request_connect_default_meta_redirect_blocking_mixed_content_and_cancel_precede_bytes() {
    let a = Site::new();
    let b = Site::new();
    a.put(
        "/jump",
        302,
        &format!("Location: {}\r\n", b.url("/foreign").display()),
        b"",
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let request = req(ScriptMethod::Get, &[], b"");
    for text in ["default-src 'none'", "connect-src 'none'; default-src *"] {
        assert!(pool
            .fetch_script_request(
                &a.url("/denied"),
                &request,
                4096,
                &a.origin.origin(),
                ScriptCredentials::SameOrigin,
                &policy(&a.origin, text),
                &allow
            )
            .unwrap_err()
            .contains("connect-src"));
    }
    assert_eq!(a.count(), 0);
    let mut meta = policy(&a.origin, "connect-src *");
    meta.add_meta("connect-src 'none'", 999);
    assert!(pool
        .fetch_script_request(
            &a.url("/denied"),
            &request,
            4096,
            &a.origin.origin(),
            ScriptCredentials::SameOrigin,
            &meta,
            &allow
        )
        .unwrap_err()
        .contains("connect-src"));
    assert_eq!(a.count(), 0);
    assert!(pool
        .fetch_script_request(
            &a.url("/jump"),
            &request,
            4096,
            &a.origin.origin(),
            ScriptCredentials::SameOrigin,
            &policy(&a.origin, "connect-src 'self'"),
            &allow
        )
        .unwrap_err()
        .contains("connect-src"));
    assert_eq!(a.count(), 1);
    assert_eq!(b.count(), 0);
    let deny = |_: &HttpUrl| Err("owned request-blocking refusal".into());
    assert!(pool
        .fetch_script_request(
            &a.url("/denied"),
            &request,
            4096,
            &a.origin.origin(),
            ScriptCredentials::SameOrigin,
            &policy(&a.origin, "connect-src *"),
            &deny
        )
        .unwrap_err()
        .contains("request-blocking"));
    assert_eq!(a.count(), 1);
    let mut secure = a.origin.clone();
    secure.secure = true;
    assert!(pool
        .fetch_script_request(
            &a.url("/denied"),
            &request,
            4096,
            &secure.origin(),
            ScriptCredentials::SameOrigin,
            &policy(&secure, "connect-src *"),
            &allow
        )
        .unwrap_err()
        .contains("unencrypted"));
    assert_eq!(a.count(), 1);
    cancel.store(true, Ordering::Release);
    assert!(pool
        .fetch_script_request(
            &a.url("/denied"),
            &request,
            4096,
            &a.origin.origin(),
            ScriptCredentials::SameOrigin,
            &policy(&a.origin, "connect-src *"),
            &allow
        )
        .is_err());
    assert_eq!(a.count(), 1);
}
#[test]
fn script_request_real_redirect_rewrites_post_body_and_keeps_other_native_method_bytes() {
    let a = Site::new();
    a.put("/jump", 303, "Location: /final\r\n", b"");
    a.put("/final", 200, "Content-Type: text/plain\r\n", b"real final");
    a.put("/put", 201, "", b"stored");
    a.put("/replay", 307, "Location: /extension\r\n", b"");
    a.respond(Some("ProPFind"), "/extension", 200, "", b"replayed");
    a.put("/rewrite", 303, "Location: /final\r\n", b"");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let p = policy(&a.origin, "connect-src 'self'");
    let request = req(
        ScriptMethod::Post,
        &[("Content-Type", "text/plain"), ("X-Original", "kept")],
        b"actual body",
    );
    let response = pool
        .fetch_script_request(
            &a.url("/jump"),
            &request,
            4096,
            &a.origin.origin(),
            ScriptCredentials::SameOrigin,
            &p,
            &allow,
        )
        .unwrap();
    assert!(response.redirected);
    assert!(!response.request_is_post);
    assert_eq!(response.body, b"real final");
    let request = req(
        ScriptMethod::Put,
        &[("Content-Type", "application/json")],
        b"{\"write\":true}",
    );
    assert_eq!(
        pool.fetch_script_request(
            &a.url("/put"),
            &request,
            4096,
            &a.origin.origin(),
            ScriptCredentials::SameOrigin,
            &p,
            &allow
        )
        .unwrap()
        .status,
        201
    );
    let request = req(ScriptMethod::from_fetch("ProPFind".into()),
        &[("Content-Type", "text/plain")], b"extension data");
    for (path, expected) in [("/replay", &b"replayed"[..]), ("/rewrite", &b"real final"[..])] {
        let response = pool.fetch_script_request(
            &a.url(path), &request, 4096, &a.origin.origin(), ScriptCredentials::SameOrigin, &p, &allow,
        ).unwrap();
        assert!(response.redirected);
        assert_eq!(response.body, expected);
    }
    let seen = a.seen.lock().unwrap();
    assert!(seen[0].0.starts_with("POST /jump"));
    assert_eq!(seen[0].1, b"actual body");
    assert!(seen[1].0.starts_with("GET /final"));
    assert_eq!(field(&seen[1].0, "Content-Type"), None);
    assert_eq!(field(&seen[1].0, "Content-Length"), None);
    assert!(seen[1].1.is_empty());
    assert_eq!(field(&seen[1].0, "X-Original"), Some("kept"));
    assert!(seen[2].0.starts_with("PUT /put"));
    assert_eq!(seen[2].1, b"{\"write\":true}");
    assert!(seen[3].0.starts_with("ProPFind /replay"));
    assert!(seen[4].0.starts_with("ProPFind /extension"));
    assert_eq!(seen[4].1, b"extension data");
    assert_eq!(field(&seen[4].0, "Content-Type"), Some("text/plain"));
    assert!(seen[5].0.starts_with("ProPFind /rewrite"));
    assert!(seen[6].0.starts_with("GET /final"));
    assert!(seen[6].1.is_empty());
    assert_eq!(field(&seen[6].0, "Content-Type"), None);
}
#[test]
fn script_request_header_method_validation_and_response_wildcard_never_leak_cookie() {
    for method in ["", "G ET", "GET\r\nPOST"] {
        assert_eq!(ScriptMethod::parse(method).unwrap_err().0, "SyntaxError");
    }
    for method in ["CONNECT", "trace", "Track"] {
        assert_eq!(ScriptMethod::parse(method).unwrap_err().0, "SecurityError");
    }
    assert_eq!(ScriptMethod::parse("post").unwrap(), ScriptMethod::Post);
    for name in [
        "Cookie",
        "Host",
        "Origin",
        "Content-Length",
        "Sec-Fetch-Site",
        "Proxy-Authorization",
        "X-HTTP-Method-Override",
    ] {
        assert!(forbidden_header(name));
        assert!(validate_header(name, "secret").is_err());
    }
    assert!(validate_header("X-Original", "good\r\nCookie: injected").is_err());
    assert!(validate_header("bad name", "x").is_err());
    let mut headers = vec![
        ("Set-Cookie".into(), "private=1".into()),
        ("X-Visible".into(), "real".into()),
        ("Access-Control-Expose-Headers".into(), "*".into()),
    ];
    filter_response_headers(&mut headers, true, ScriptCredentials::SameOrigin);
    assert!(!headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("set-cookie")));
    assert!(headers.iter().any(|(name, _)| name == "X-Visible"));
}

#[test]
fn script_request_head_uses_real_bodyless_framing_and_native_reason_phrase() {
    let a = Site::new();
    a.routes.lock().unwrap().push((None, "/head".into(), b"HTTP/1.1 503 Caf\xe9\r\nContent-Length: 8192\r\nContent-Encoding: br\r\nConnection: close\r\n\r\n".to_vec()));
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let request = req(ScriptMethod::Head, &[], b"");
    let response = pool
        .fetch_script_request(
            &a.url("/head"),
            &request,
            4096,
            &a.origin.origin(),
            ScriptCredentials::SameOrigin,
            &policy(&a.origin, "connect-src 'self'"),
            &allow,
        )
        .unwrap();
    assert_eq!(response.status, 503);
    assert_eq!(response.status_text, "Caf\u{e9}");
    assert_eq!(response.encoded_body_bytes, 0);
    assert!(response.body.is_empty());
    assert_eq!(response.header("content-length"), Some("8192"));
    let seen = a.seen.lock().unwrap();
    assert!(seen[0].0.starts_with("HEAD /head"));
    assert_eq!(field(&seen[0].0, "Content-Length"), None);
}

#[test]
fn script_request_referrer_follows_admitted_hops_with_decreasing_detail() {
    use crate::http::script_referrer::{Policy, Spec};
    let site = Site::new();
    let owner = site.url("/document?owned=1#fragment");
    site.put("/choose-origin", 302,
        "Location: /try-to-restore\r\nReferrer-Policy: unsafe-url, origin\r\n", b"");
    site.put("/try-to-restore", 302,
        "Location: /choose-none\r\nReferrer-Policy: unsafe-url\r\n", b"");
    site.put("/choose-none", 302,
        "Location: /still-none\r\nReferrer-Policy: no-referrer\r\n", b"");
    site.put("/still-none", 302,
        "Location: /done\r\nReferrer-Policy: unsafe-url\r\n", b"");
    site.put("/done", 200, "", b"");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policies = policy(&owner, "connect-src 'self'");
    let referrer = Spec::from_request(Policy::UnsafeUrl, "about:client".into());
    let (response, kind) = pool.fetch_script_request_observed(
        &site.url("/choose-origin"), &req(ScriptMethod::Head, &[], b""), 4096,
        &owner.origin(), ScriptCredentials::Omit, &policies, &allow, false, false, FetchMode::Normal,
        ScriptRedirect::Follow, ScriptOriginHeader::Owner, Some((&referrer, &owner)), None, None,
    ).unwrap();
    assert_eq!(kind, ScriptResponseKind::Basic);
    assert_eq!(response.status, 200);
    let full = owner.display();
    let origin = format!("{}/", site.serialized());
    let seen = site.seen.lock().unwrap();
    assert_eq!(seen.len(), 5);
    for ((head, body), value) in seen.iter().zip([
        Some(full.as_str()), Some(origin.as_str()), Some(origin.as_str()), None, None,
    ]) {
        assert!(head.starts_with("HEAD ") && body.is_empty());
        assert_eq!(field(head, "Referer"), value);
        assert_eq!(field(head, "Origin"), None);
    }
}

#[test]
fn forced_safelisted_preflight_without_allow_methods_reuses_successful_grant() {
    let owner = Site::new();
    let server = Site::new();
    let cors = format!("Access-Control-Allow-Origin: {}\r\n", owner.serialized());
    server.respond(Some("OPTIONS"), "/forced", 204,
        &format!("{cors}Access-Control-Max-Age: 120\r\n"), b"");
    server.respond(Some("GET"), "/forced", 200, &cors, b"accepted");
    let trust = trust::Store::unconfigured();
    let cancel = Arc::new(AtomicBool::new(false));
    let cache = PreflightCache::default();
    let policies = policy(&owner.origin, "connect-src *");
    let pool = Pool::new(&cancel, &trust).with_script_preflight_cache(&cache);
    let target = server.url("/forced");
    let request = req(ScriptMethod::Get, &[], b"");
    for _ in 0..2 {
        let (response, kind) = pool.fetch_script_request_observed(
            &target, &request, 1024, &owner.origin.origin(), ScriptCredentials::Omit,
            &policies, &allow, true, false, FetchMode::Normal, ScriptRedirect::Follow,
            ScriptOriginHeader::Owner, None, None, None,
        ).unwrap();
        assert_eq!(kind, ScriptResponseKind::Cors);
        assert_eq!(response.body, b"accepted");
    }
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen.len(), 3, "a successful forced preflight should be cached");
    assert!(seen[0].0.starts_with("OPTIONS "));
    assert!(seen[1].0.starts_with("GET "));
    assert!(seen[2].0.starts_with("GET "));
}

#[test]
fn forced_safelisted_preflight_does_not_infer_method_from_explicit_grant() {
    let owner = Site::new();
    let server = Site::new();
    let cors = format!("Access-Control-Allow-Origin: {}\r\n", owner.serialized());
    server.respond(Some("OPTIONS"), "/explicit", 204,
        &format!("{cors}Access-Control-Allow-Methods: POST\r\nAccess-Control-Max-Age: 120\r\n"), b"");
    server.respond(Some("GET"), "/explicit", 200, &cors, b"accepted");
    let trust = trust::Store::unconfigured();
    let cancel = Arc::new(AtomicBool::new(false));
    let cache = PreflightCache::default();
    let policies = policy(&owner.origin, "connect-src *");
    let pool = Pool::new(&cancel, &trust).with_script_preflight_cache(&cache);
    let target = server.url("/explicit");
    let request = req(ScriptMethod::Get, &[], b"");
    for _ in 0..2 {
        let (response, kind) = pool.fetch_script_request_observed(
            &target, &request, 1024, &owner.origin.origin(), ScriptCredentials::Omit,
            &policies, &allow, true, false, FetchMode::Normal, ScriptRedirect::Follow,
            ScriptOriginHeader::Owner, None, None, None,
        ).unwrap();
        assert_eq!(kind, ScriptResponseKind::Cors);
        assert_eq!(response.body, b"accepted");
    }
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen.len(), 4, "explicit grants must remain narrow");
    assert!(seen[0].0.starts_with("OPTIONS "));
    assert!(seen[1].0.starts_with("GET "));
    assert!(seen[2].0.starts_with("OPTIONS "));
    assert!(seen[3].0.starts_with("GET "));
}

#[test]
fn script_fetch_reload_uses_cache_bypass_headers_on_actual_wire() {
    let site = Site::new();
    site.put("/reload", 200, "", b"fresh");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policies = policy(&site.origin, "connect-src 'self'");
    let (response, kind) = pool.fetch_script_request_observed(
        &site.url("/reload"), &req(ScriptMethod::Get, &[], b""), 1024,
        &site.origin.origin(), ScriptCredentials::Omit, &policies, &allow, false, false,
        FetchMode::FullReload, ScriptRedirect::Follow, ScriptOriginHeader::Owner,
        None, None, None,
    ).unwrap();
    assert_eq!(kind, ScriptResponseKind::Basic);
    assert_eq!(response.body, b"fresh");
    let seen = site.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(field(&seen[0].0, "Cache-Control"), Some("no-cache"));
    assert_eq!(field(&seen[0].0, "Pragma"), Some("no-cache"));
}

#[test]
fn script_fetch_metadata_cors_and_preflight_wire() {
    let mut owner = Site::new();
    owner.origin.host = "localhost".into();
    owner.put("/local", 200, "", b"local");
    let target = Site::new();
    let cors = format!("Access-Control-Allow-Origin: {}\r\n", owner.serialized());
    target.put("/foreign", 200, &cors, b"foreign");
    target.respond(Some("OPTIONS"), "/preflight", 204,
        &format!("{cors}Access-Control-Allow-Methods: PUT\r\n"), b"");
    target.respond(Some("PUT"), "/preflight", 200, &cors, b"saved");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let rules = policy(&owner.origin, "connect-src *");
    let local = pool.fetch_script_request(&owner.url("/local"),
        &req(ScriptMethod::Get, &[], b""), 32, &owner.origin.origin(),
        ScriptCredentials::Omit, &rules, &allow).unwrap();
    assert_eq!(local.body, b"local");
    let foreign = pool.fetch_script_request(&target.url("/foreign"),
        &req(ScriptMethod::Get, &[], b""), 32, &owner.origin.origin(),
        ScriptCredentials::Omit, &rules, &allow).unwrap();
    assert_eq!(foreign.body, b"foreign");
    let saved = pool.fetch_script_request(&target.url("/preflight"),
        &req(ScriptMethod::Put, &[], b"data"), 32, &owner.origin.origin(),
        ScriptCredentials::Omit, &rules, &allow).unwrap();
    assert_eq!(saved.body, b"saved");
    let own = owner.seen.lock().unwrap();
    let other = target.seen.lock().unwrap();
    assert_eq!(own.len(), 1);
    assert_eq!(other.len(), 3);
    assert!(other[0].0.starts_with("GET /foreign "));
    assert!(other[1].0.starts_with("OPTIONS /preflight "));
    assert!(other[2].0.starts_with("PUT /preflight "));
    for (head, expected_site) in [(&own[0].0, "same-origin"),
        (&other[0].0, "cross-site"), (&other[1].0, "cross-site"),
        (&other[2].0, "cross-site")] {
        assert_eq!(field(head, "Sec-Fetch-Site"), Some(expected_site));
        assert_eq!(field(head, "Sec-Fetch-Mode"), Some("cors"));
        assert_eq!(field(head, "Sec-Fetch-Dest"), Some("empty"));
        assert_eq!(field(head, "Sec-Fetch-User"), None);
    }
}

#[test]
fn script_fetch_metadata_modes_and_redirect_taint() {
    let mut owner = Site::new();
    owner.origin.host = "localhost".into();
    let foreign = Site::new();
    owner.put("/local", 200, "", b"local");
    owner.put("/start", 302,
        &format!("Location: {}\r\n", foreign.url("/middle").display()), b"");
    owner.put("/end", 200, "Access-Control-Allow-Origin: null\r\n", b"end");
    foreign.put("/opaque", 200, "", b"hidden");
    foreign.put("/middle", 302, &format!(
        "Access-Control-Allow-Origin: {}\r\nLocation: {}\r\n",
        owner.serialized(), owner.url("/end").display()), b"");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let rules = policy(&owner.origin, "connect-src *");
    let request = req(ScriptMethod::Get, &[], b"");
    let (local, _) = pool.fetch_script_request_observed(
        &owner.url("/local"), &request, 32, &owner.origin.origin(), ScriptCredentials::Omit,
        &rules, &allow, false, Mode::SameOrigin, FetchMode::Normal,
        ScriptRedirect::Follow, ScriptOriginHeader::Owner, None, None, None).unwrap();
    assert_eq!(local.body, b"local");
    let (_, kind) = pool.fetch_script_request_observed(
        &foreign.url("/opaque"), &request, 32, &owner.origin.origin(), ScriptCredentials::Omit,
        &rules, &allow, false, Mode::NoCors, FetchMode::Normal,
        ScriptRedirect::Follow, ScriptOriginHeader::Owner, None, None, None).unwrap();
    assert_eq!(kind, ScriptResponseKind::Opaque);
    let returned = pool.fetch_script_request(
        &owner.url("/start"), &request, 32, &owner.origin.origin(),
        ScriptCredentials::Omit, &rules, &allow).unwrap();
    assert_eq!(returned.body, b"end");
    let own = owner.seen.lock().unwrap();
    let other = foreign.seen.lock().unwrap();
    assert_eq!(own.len(), 3);
    assert_eq!(other.len(), 2);
    assert_eq!(field(&own[0].0, "Sec-Fetch-Mode"), Some("same-origin"));
    assert_eq!(field(&other[0].0, "Sec-Fetch-Mode"), Some("no-cors"));
    assert_eq!(field(&own[1].0, "Sec-Fetch-Site"), Some("same-origin"));
    assert_eq!(field(&other[1].0, "Sec-Fetch-Site"), Some("cross-site"));
    assert_eq!(field(&own[2].0, "Sec-Fetch-Site"), Some("cross-site"));
    for (head, _) in own.iter().chain(other.iter()) {
        assert_eq!(field(head, "Sec-Fetch-Dest"), Some("empty"));
        assert_eq!(field(head, "Sec-Fetch-User"), None);
    }
}

#[test]
fn local_network_public_origin_no_cors_baseline() {
    let source = crate::url::parse("http://public.example/").unwrap().0;
    let target = Site::new();
    target.put("/touch", 200, "", b"local device");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let policies = policy(&source, "connect-src *");
    let (response, kind) = pool.fetch_script_request_observed(
        &target.url("/touch"), &req(ScriptMethod::Get, &[], b""), 4096, &source.origin(),
        ScriptCredentials::Omit, &policies, &allow, false, true, FetchMode::Normal,
        ScriptRedirect::Follow, ScriptOriginHeader::Owner, None, None, None,
    ).unwrap();
    assert_eq!(kind, ScriptResponseKind::Opaque);
    assert_eq!(response.status, OPAQUE_STATUS);
    assert_eq!(target.seen.lock().unwrap().len(), 1);
}

#[test]
fn document_address_space_uses_final_connected_peer() {
    let site = Site::new();
    site.put("/redirect", 302,
        &format!("Location: {}\r\n", site.url("/final").display()), b"");
    site.put("/final", 200, "Content-Type: text/html\r\n", b"<title>local</title>");
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    assert!(pool.document_address_space().is_err());
    let response = pool.fetch_document(&site.url("/redirect"), &Request::Get,
        FetchMode::Normal).unwrap();
    assert!(response.redirected);
    assert_eq!(response.body, b"<title>local</title>");
    assert_eq!(pool.document_address_space().unwrap(), AddressSpace::Loopback);
    assert_eq!(site.seen.lock().unwrap().len(), 2);
}

#[test]
fn local_network_requests_of_an_opaque_origin_are_refused_without_a_prompt() {
    let site = Site::new();
    site.put("/touch", 200, "", b"device");
    let source = crate::navigation::address("https://public.example/", &crate::navigation::Location::home()).unwrap();
    for (space, allowed) in [(AddressSpace::Public, false), (AddressSpace::Local, false), (AddressSpace::Loopback, true)] {
        let owner = Arc::new(LocalNetworkAccess::default());
        let trace = network_trace::Trace::default();
        trace.set_local_network_owner(owner.clone()).unwrap();
        trace.bind_document_address(source.url.as_ref().unwrap().origin(), space).unwrap();
        trace.set_document_origin(Origin::sandboxed(&source)).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let trust = trust::Store::unconfigured();
        let pool = Pool::new(&cancel, &trust).with_network_trace(trace);
        let before = site.count();
        let result = pool.fetch_kind(&site.url("/touch"), 128, None, FetchMode::Normal, "image");
        assert_eq!(result.is_ok(), allowed);
        if let Err(error) = result { assert!(error.contains("without an origin of its own"), "{error}"); }
        assert_eq!(site.count() - before, usize::from(allowed));
        assert!(!owner.prompt_pending());
    }
}

#[test]
fn local_network_pool_sends_only_after_browser_grant_and_stops_after_revocation() {
    let site = Site::new();
    site.put("/touch", 200, "", b"device");
    let source = crate::url::parse("https://public.example/").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let trace = network_trace::Trace::default();
    trace.set_local_network_owner(owner.clone()).unwrap();
    trace.bind_document_address(source.origin(), AddressSpace::Public).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace);
    let (tx, rx) = std::sync::mpsc::channel();
    owner.set_wake(Arc::new(move || { let _ = tx.send(()); }));
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| pool.fetch_kind(&site.url("/touch"), 128, None,
            FetchMode::Normal, "image"));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(site.count(), 0, "no request byte can precede the prompt");
        let prompt = owner.take_prompt().unwrap();
        assert_eq!(prompt.target, AddressSpace::Loopback);
        owner.confirm(prompt.token, true);
        assert_eq!(pending.join().unwrap().unwrap().body, b"device");
    });
    assert_eq!(site.count(), 1);
    owner.revoke_all();
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| pool.fetch_kind(&site.url("/touch"), 128, None,
            FetchMode::Normal, "image"));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, false);
        assert!(pending.join().unwrap().unwrap_err().contains("permission was denied"));
    });
    assert_eq!(site.count(), 1, "revoked connection must send no second request");
}

#[test]
fn local_network_unbound_page_trace_denies_resources_but_allows_top_level_document() {
    let site = Site::new();
    site.put("/page", 200, "Content-Type: text/html\r\n", b"<title>device</title>");
    let owner = Arc::new(LocalNetworkAccess::default());
    let trace = network_trace::Trace::default();
    trace.set_local_network_owner(owner).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace);
    let error = pool.fetch_kind(&site.url("/page"), 128, None, FetchMode::Normal, "image").unwrap_err();
    assert!(error.contains("not verified yet"), "{error}");
    assert_eq!(site.count(), 0);
    let document = pool.fetch_document(&site.url("/page"), &Request::Get,
        FetchMode::Normal).unwrap();
    assert_eq!(document.body, b"<title>device</title>");
    assert_eq!(site.count(), 1);
}

#[test]
fn local_network_page_initiated_document_post_is_guarded_before_socket() {
    let site = Site::new();
    site.respond(Some("POST"), "/submit", 200, "Content-Type: text/html\r\n", b"accepted");
    let owner = Arc::new(LocalNetworkAccess::default());
    let trace = network_trace::Trace::default();
    trace.set_local_network_owner(owner.clone()).unwrap();
    trace.bind_document_address(crate::url::parse("https://public.example/").unwrap().0.origin(),
        AddressSpace::Public).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace);
    let post = Request::FormPost { body: b"a=1".to_vec(), origin: None,
        encoding: FormPostEncoding::UrlEncoded };
    let (tx, rx) = std::sync::mpsc::channel();
    owner.set_wake(Arc::new(move || { let _ = tx.send(()); }));
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| pool.fetch_document(&site.url("/submit"), &post,
            FetchMode::Normal));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(site.count(), 0);
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, false);
        assert!(pending.join().unwrap().unwrap_err().contains("permission was denied"));
    });
    assert_eq!(site.count(), 0, "denied POST must not reach the local service");
    owner.revoke_all();
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| pool.fetch_document(&site.url("/submit"), &post,
            FetchMode::Normal));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, true);
        assert_eq!(pending.join().unwrap().unwrap().body, b"accepted");
    });
    assert_eq!(site.count(), 1);
}

#[test]
fn local_network_redirect_rechecks_permission_after_revocation() {
    let next = Site::new();
    next.put("/touch", 200, "", b"private");
    let first = TcpListener::bind("127.0.0.1:0").unwrap();
    let first_port = first.local_addr().unwrap().port();
    let owner = Arc::new(LocalNetworkAccess::default());
    let server_owner = owner.clone();
    let redirect = next.url("/touch").display();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = first.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
            assert!(head.len() < 4096);
        }
        assert!(head.starts_with(b"GET /first HTTP/1.1\r\n"));
        server_owner.revoke_all();
        stream.write_all(format!("HTTP/1.1 302 Redirect\r\nLocation: {redirect}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
    });
    let trace = network_trace::Trace::default();
    trace.set_local_network_owner(owner.clone()).unwrap();
    trace.bind_document_address(crate::url::parse("https://public.example/").unwrap().0.origin(),
        AddressSpace::Public).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace);
    let initial = crate::url::parse(&format!("http://127.0.0.1:{first_port}/first")).unwrap().0;
    let (tx, rx) = std::sync::mpsc::channel();
    owner.set_wake(Arc::new(move || { let _ = tx.send(()); }));
    std::thread::scope(|scope| {
        let request = scope.spawn(|| pool.fetch_kind(&initial, 128, None,
            FetchMode::Normal, "image"));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, true);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, false);
        assert!(request.join().unwrap().unwrap_err().contains("permission was denied"));
    });
    server.join().unwrap();
    assert_eq!(next.count(), 0, "redirect destination saw no request after revocation");
}

#[test]
fn local_network_reused_socket_rechecks_revoked_permission() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
            assert!(head.len() < 4096);
        }
        assert!(head.starts_with(b"GET /touch HTTP/1.1\r\n"));
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
        let mut next = [0u8; 1];
        match stream.read(&mut next) {
            Ok(0) => {}
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            other => panic!("revoked pooled socket received request data: {other:?}"),
        }
    });
    let source = crate::url::parse("https://public.example/").unwrap().0;
    let target = crate::url::parse(&format!("http://127.0.0.1:{port}/touch")).unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let trace = network_trace::Trace::default();
    trace.set_local_network_owner(owner.clone()).unwrap();
    trace.bind_document_address(source.origin(), AddressSpace::Public).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    owner.set_wake(Arc::new(move || { let _ = tx.send(()); }));
    std::thread::scope(|scope| {
        let first = scope.spawn(|| pool.fetch_kind(&target, 128, None, FetchMode::Normal, "image"));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, true);
        assert_eq!(first.join().unwrap().unwrap().body, b"ok");
        owner.revoke_all();
        let second = scope.spawn(|| pool.fetch_kind(&target, 128, None, FetchMode::Normal, "image"));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, false);
        assert!(second.join().unwrap().unwrap_err().contains("permission was denied"));
    });
    peer.join().unwrap();
    let rows = trace.snapshot().rows;
    assert_eq!(rows.len(), 2);
    assert!(rows[1].reused_connection, "revocation must screen the idle pooled socket");
}

#[test]
fn local_to_loopback_requires_browser_grant_and_revocation() {
    let site = Site::new();
    site.put("/touch", 200, "", b"host service");
    let source = crate::url::parse("https://192.168.1.2/").unwrap().0;
    let owner = Arc::new(LocalNetworkAccess::default());
    let trace = network_trace::Trace::default();
    trace.set_local_network_owner(owner.clone()).unwrap();
    trace.bind_document_address(source.origin(), AddressSpace::Local).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace);
    let (tx, rx) = std::sync::mpsc::channel();
    owner.set_wake(Arc::new(move || { let _ = tx.send(()); }));
    std::thread::scope(|scope| {
        let denied = scope.spawn(|| pool.fetch_kind(&site.url("/touch"), 128, None,
            FetchMode::Normal, "image"));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(site.count(), 0, "LAN page must not send to loopback before consent");
        let prompt = owner.take_prompt().unwrap();
        assert_eq!(prompt.target, AddressSpace::Loopback);
        owner.confirm(prompt.token, false);
        assert!(denied.join().unwrap().unwrap_err().contains("permission was denied"));
    });
    assert_eq!(site.count(), 0);
    owner.revoke_all();
    std::thread::scope(|scope| {
        let allowed = scope.spawn(|| pool.fetch_kind(&site.url("/touch"), 128, None,
            FetchMode::Normal, "image"));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(site.count(), 0);
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, true);
        assert_eq!(allowed.join().unwrap().unwrap().body, b"host service");
    });
    assert_eq!(site.count(), 1);
    owner.revoke_all();
    std::thread::scope(|scope| {
        let revoked = scope.spawn(|| pool.fetch_kind(&site.url("/touch"), 128, None,
            FetchMode::Normal, "image"));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(site.count(), 1);
        let prompt = owner.take_prompt().unwrap();
        owner.confirm(prompt.token, false);
        assert!(revoked.join().unwrap().unwrap_err().contains("permission was denied"));
    });
    assert_eq!(site.count(), 1, "revocation must stop the next request before bytes");
    assert!(owner.check(owner.generation().unwrap(), &source.origin(), AddressSpace::Local,
        AddressSpace::Local, &cancel, (Instant::now() + Duration::from_secs(1)).into()).is_ok(),
        "same-space LAN requests keep their existing behavior");
    assert!(owner.check(owner.generation().unwrap(), &source.origin(), AddressSpace::Loopback,
        AddressSpace::Loopback, &cancel, (Instant::now() + Duration::from_secs(1)).into()).is_ok(),
        "loopback documents retain their local service access");
    let insecure = crate::url::parse("http://192.168.1.2/").unwrap().0;
    let error = owner.check(owner.generation().unwrap(), &insecure.origin(), AddressSpace::Local,
        AddressSpace::Loopback, &cancel, (Instant::now() + Duration::from_secs(1)).into()).unwrap_err();
    assert!(error.contains("insecure page"), "{error}");
}
