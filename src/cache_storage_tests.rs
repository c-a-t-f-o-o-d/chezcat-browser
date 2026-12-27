use super::*;

fn limits() -> Limits {
    Limits { partitions: 4, key_bytes: 64, caches: 8, name_bytes: 64, entries: 32,
        headers: 32, record_bytes: 8192, batch: 32, quota: 65536 }
}

fn work() -> Work<'static> { Work::new(1 << 20, &|| false) }

fn get(path: &str) -> Request {
    Request { method: "GET".into(), url: format!("https://example.org{path}"), headers: Vec::new() }
}

fn reply(code: u16) -> Response {
    Response { status: code, kind: Kind::Basic, headers: Vec::new(), body: Body::Bytes(vec![1, 2]) }
}

fn vary(field: &str) -> Response {
    let mut r = reply(200);
    r.headers.push(("Vary".into(), field.as_bytes().to_vec()));
    r
}

fn lookup(b: &Bucket, c: &Cache, r: &Request) -> Option<Response> {
    b.match_one(c, r, Options::default(), |_| false, &mut work()).unwrap()
}

fn setup() -> (Bucket, Cache) {
    let mut b = Bucket { limits: limits(), lists: vec![] };
    let c = b.open("shell-v1", &mut work()).unwrap();
    (b, c)
}

#[test]
fn partitions_and_retained_lists() {
    let mut s = Storage::new(limits());
    let w = &mut work();
    let b = s.partition(b"first", w).unwrap();
    assert!(!b.has("assets", w).unwrap());
    let cache = b.open("assets", w).unwrap();
    let second = b.open("assets", w).unwrap();
    b.put(&cache, get("/x"), reply(200), w).unwrap();
    assert_eq!(lookup(b, &second, &get("/x")), Some(reply(200)));
    b.open("other", w).unwrap();
    assert!(b.remove("assets", w).unwrap());
    assert!(!b.remove("assets", w).unwrap());
    let fresh = b.open("assets", w).unwrap();
    assert_eq!(b.names(w).unwrap(), ["other", "assets"]);
    assert_eq!(lookup(b, &fresh, &get("/x")), None);
    assert_eq!(lookup(b, &cache, &get("/x")), Some(reply(200)));
    let old_size = b.usage(w).unwrap();
    drop(second);
    drop(cache);
    assert!(b.usage(w).unwrap() < old_size);
    let b = s.partition(b"second", w).unwrap();
    assert!(!b.has("assets", w).unwrap());
    b.open("assets", w).unwrap();
    assert_eq!(b.put(&fresh, get("/x"), reply(200), w), Err(Error::InvalidState));
}

#[test]
fn options_and_combined_headers() {
    let (mut b, c) = setup();
    let w = &mut work();
    let mut r = get("/a?q=1#x");
    r.headers = vec![("X".into(), b"a".to_vec()), ("x".into(), b"b".to_vec())];
    let mut response = vary(" x , accept-language");
    response.headers.push(("vAry".into(), b"Y".to_vec()));
    b.put(&c, r.clone(), response.clone(), w).unwrap();
    let mut q = get("/a?q=1#y");
    q.headers.push(("x".into(), b"a, b".to_vec()));
    assert_eq!(lookup(&b, &c, &q), Some(response.clone()));
    q.headers.push(("Y".into(), Vec::new()));
    assert_eq!(lookup(&b, &c, &q), None);
    q.url = get("/a?q=2").url;
    q.method = "POST".into();
    let all = Options { ignore_search: true, ignore_method: true, ignore_vary: true };
    for options in [Options { ignore_search: false, ..all }, Options { ignore_method: false, ..all },
        Options { ignore_vary: false, ..all }] {
        assert!(b.keys(&c, Some(&q), options, w).unwrap().is_empty());
    }
    assert_eq!(b.match_one(&c, &q, all, |_| false, w), Ok(Some(response)));
    assert!(!b.delete(&c, q.clone(), Options::default(), w).unwrap());
    assert!(b.delete(&c, q.clone(), all, w).unwrap());
    assert!(!b.delete(&c, q, all, w).unwrap());
    assert!(!query::matches(&Pair { request: r.clone(), response: vary("*") },
        &r, Options::default(), w).unwrap());
}

#[test]
fn ordered_search_and_copied_views() {
    let (mut b, c) = setup();
    let w = &mut work();
    let other = b.open("other", w).unwrap();
    let a = get("/index?v=1");
    let z = get("/index?v=2");
    b.put(&other, a.clone(), reply(404), w).unwrap();
    b.put(&c, a.clone(), reply(200), w).unwrap();
    b.put(&c, z.clone(), reply(201), w).unwrap();
    let opts = Options { ignore_search: true, ..Options::default() };
    assert_eq!(b.find(None, &z, opts, |_| true, w), Ok(Some(reply(200))));
    assert_eq!(b.find(Some("other"), &z, opts, |_| true, w), Ok(Some(reply(404))));
    assert_eq!(b.find(Some("missing"), &a, opts, |_| true, w), Ok(None));
    assert_eq!(b.names(w).unwrap().len(), 2);
    let mut copied = b.match_all(&c, None, opts, |_| true, w).unwrap();
    copied[0].body = Body::None;
    assert_eq!(lookup(&b, &c, &a), Some(reply(200)));
    let mut keys = b.keys(&c, None, opts, w).unwrap();
    keys[0].url.clear();
    b.put(&c, a.clone(), reply(202), w).unwrap();
    assert_eq!(b.keys(&c, None, opts, w).unwrap(), [z.clone(), a]);
    assert_eq!(b.match_all(&c, Some(&z), opts, |_| true, w).unwrap(), [reply(201), reply(202)]);
}

#[test]
fn opaque_policy_applies_before_first_result() {
    let (mut b, c) = setup();
    let w = &mut work();
    let r = get("/x?a");
    b.put(&c, r.clone(), reply(200), w).unwrap();
    let hidden = Response { kind: Kind::Opaque, ..reply(200) };
    b.put(&c, get("/x?b"), hidden, w).unwrap();
    let opts = Options { ignore_search: true, ..Options::default() };
    assert_eq!(b.find(None, &r, opts, |_| false, w), Err(Error::Type));
    let copy = b.match_all(&c, None, opts, |_| true, w).unwrap();
    assert_eq!(copy[1], Response { kind: Kind::Opaque, status: 0, headers: vec![], body: Body::None });
    assert_eq!(b.keys(&c, None, opts, w).unwrap().len(), 2);
}

#[derive(Default)]
struct Source {
    starts: Vec<(String, bool)>,
    aborted: Vec<usize>,
    results: BTreeMap<usize, Result<Response>>,
}

impl Fetch for Source {
    type Ticket = usize;

    fn start(&mut self, r: &Request, bypass: bool) -> Result<usize> {
        let id = self.starts.len();
        self.starts.push((r.url.clone(), bypass));
        Ok(id)
    }

    fn finish(&mut self, ticket: &mut usize) -> Result<Response> {
        self.results.remove(ticket).unwrap_or_else(|| Ok(reply(200)))
    }

    fn abort(&mut self, ticket: usize) { self.aborted.push(ticket); }
}

#[test]
fn shell_example_and_singleton_add() {
    let (mut b, c) = setup();
    let w = &mut work();
    let mut source = Source::default();
    let requests: Vec<_> = ["/app.html", "/assets/v1/base.css", "/assets/v1/app.js",
        "/assets/v1/logo.png", "/assets/v1/intro_video.webm"].into_iter().map(get).collect();
    for i in (0..5).rev() { source.results.insert(i, Ok(reply(200 + i as u16))); }
    b.add_all(&c, requests.clone(), true, &mut source, w).unwrap();
    assert!(source.starts.iter().all(|(_, bypass)| *bypass));
    assert_eq!(b.keys(&c, None, Options::default(), w).unwrap(), requests);
    for (i, request) in requests.iter().enumerate() {
        assert_eq!(lookup(&b, &c, request), Some(reply(200 + i as u16)));
    }
    b.add(&c, get("/fallback.html"), false, &mut source, w).unwrap();
    assert!(!source.starts[5].1);
    assert!(source.aborted.is_empty());
}

#[test]
fn add_preflight_failure_and_abort() {
    let (mut b, c) = setup();
    let w = &mut work();
    for bad in [Request { method: "POST".into(), ..get("/") },
        Request { url: "data:,a".into(), ..get("/") }] {
        let mut source = Source::default();
        assert_eq!(b.add_all(&c, vec![get("/a"), bad], false, &mut source, w), Err(Error::Type));
        assert!(source.starts.is_empty());
    }
    for (result, expected) in [
        (Ok(reply(404)), Error::Type), (Ok(reply(206)), Error::Type),
        (Ok(vary("x, *")), Error::Type), (Err(Error::Body), Error::Body),
        (Ok(Response { kind: Kind::NetworkError, ..reply(200) }), Error::Type),
        (Ok(Response { body: Body::Aborted, ..reply(200) }), Error::Abort),
    ] {
        let mut source = Source::default();
        source.results.insert(1, result);
        assert_eq!(b.add_all(&c, vec![get("/a"), get("/b")], false, &mut source, w), Err(expected));
        assert_eq!(source.aborted, [0, 1]);
        assert_eq!(lookup(&b, &c, &get("/a")), None);
    }
    let mut source = Source::default();
    source.results.insert(0, Ok(reply(500)));
    assert_eq!(b.add(&c, get("/a"), false, &mut source, w), Err(Error::Type));
    assert_eq!(b.add_all(&c, vec![get("/a"), get("/a#f")], false, &mut source, w),
        Err(Error::InvalidState));
    assert!(b.keys(&c, None, Options::default(), w).unwrap().is_empty());
}

#[test]
fn put_validation_preserves_prior_record() {
    let (mut b, c) = setup();
    let w = &mut work();
    let q = get("/failure");
    b.put(&c, q.clone(), reply(500), w).unwrap();
    for (body, error) in [(Body::Disturbed, Error::Type), (Body::Locked, Error::Type),
        (Body::Failed, Error::Body), (Body::Aborted, Error::Abort)] {
        let r = Response { body, ..reply(200) };
        assert_eq!(b.put(&c, q.clone(), r, w), Err(error));
    }
    for r in [reply(206), vary("*"), vary("bad field"), vary("x\r\ny")] {
        assert_eq!(b.put(&c, q.clone(), r, w), Err(Error::Type));
    }
    for url in ["file:///x", "https://", "https://user@a.test/", "/unresolved"] {
        assert_eq!(b.put(&c, Request { url: url.into(), ..q.clone() }, reply(200), w), Err(Error::Type));
    }
    assert_eq!(lookup(&b, &c, &q), Some(reply(500)));
}

#[test]
fn batch_results_and_conflict_rollback() {
    let (mut b, c) = setup();
    let w = &mut work();
    let q = get("/a");
    b.put(&c, q.clone(), reply(200), w).unwrap();
    let size = b.usage(w).unwrap();
    for bad in [
        Operation { response: None, ..Operation::put(get("/x"), reply(201)) },
        Operation { options: Some(Options::default()), ..Operation::put(get("/x"), reply(201)) },
        Operation { response: Some(reply(201)), ..Operation::delete(get("/x"), None) },
    ] {
        assert_eq!(b.batch(&c, vec![Operation::delete(q.clone(), None), bad], w), Err(Error::Type));
        assert_eq!(b.usage(w), Ok(size));
    }
    let ops = vec![Operation::delete(q.clone(), None), Operation::put(get("/b"), reply(202)),
        Operation::delete(get("/b#f"), None)];
    assert_eq!(b.batch(&c, ops, w), Err(Error::InvalidState));
    assert_eq!(lookup(&b, &c, &q), Some(reply(200)));
    let ops = vec![Operation::delete(get("/missing"), None), Operation::delete(q.clone(), None),
        Operation::put(q.clone(), reply(201))];
    let pairs = b.batch(&c, ops, w).unwrap();
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0].request, q);
    assert_eq!(pairs[0].response, reply(200));
    assert_eq!(pairs[1].response, reply(201));
}

#[test]
fn variants_and_multi_delete() {
    let (mut b, c) = setup();
    let w = &mut work();
    let mut x = get("/x");
    x.headers.push(("accept".into(), b"text/plain".to_vec()));
    let y = get("/x");
    b.batch(&c, vec![Operation::put(x.clone(), vary("Accept")),
        Operation::put(y.clone(), vary("accept"))], w).unwrap();
    let opts = Options { ignore_vary: true, ..Options::default() };
    let deleted = b.batch(&c, vec![Operation::delete(y.clone(), Some(opts))], w).unwrap();
    assert_eq!(deleted.len(), 2);
    assert_eq!(deleted[0].request, x);
    assert_eq!(deleted[1].request, y);
}

#[test]
fn quota_limits_and_mid_batch_cancellation() {
    let (mut b, c) = setup();
    let w = &mut work();
    let size = b.usage(w).unwrap();
    let cost = Pair { request: get("/a"), response: reply(200) }.size().unwrap();
    b.limits.quota = size + cost;
    let operations = || vec![Operation::put(get("/a"), reply(200)), Operation::put(get("/b"), reply(201))];
    assert_eq!(b.batch(&c, operations(), w), Err(Error::QuotaExceeded));
    assert_eq!(b.usage(w), Ok(size));
    b.put(&c, get("/a"), reply(200), w).unwrap();
    assert!(matches!(b.open("", w), Err(Error::QuotaExceeded)));
    b.limits.quota = 65536;
    let poll = std::cell::Cell::new(0);
    let stop = || { poll.set(poll.get() + 1); poll.get() > 14 };
    assert_eq!(b.batch(&c, operations(), &mut Work::new(10000, &stop)), Err(Error::Cancelled));
    assert_eq!(b.usage(w), Ok(size + cost));
    assert_eq!(b.keys(&c, None, Options::default(), &mut Work::new(0, &|| false)), Err(Error::Limit));
    b.limits.batch = 1;
    assert_eq!(b.batch(&c, operations(), w), Err(Error::Limit));
    b.limits.entries = 1;
    assert_eq!(b.put(&c, get("/b"), reply(201), w), Err(Error::Limit));
    assert_eq!(b.usage(w), Ok(size + cost));
}

#[test]
fn endpoint_clear_retires_only_its_own_tokens() {
    let mut s = Storage::new(Limits { partitions: 2, ..limits() });
    let w = &mut work();
    let old = s.partition(b"first", w).unwrap().open("x", w).unwrap();
    let b = s.partition(b"other", w).unwrap();
    let other = b.open("x", w).unwrap();
    b.put(&other, get("/"), reply(200), w).unwrap();
    assert!(matches!(s.partition(b"third", w), Err(Error::Limit)));
    assert!(s.clear_partition(b"first", w).unwrap());
    let b = s.partition(b"first", w).unwrap();
    b.open("x", w).unwrap();
    assert_eq!(b.keys(&old, None, Options::default(), w), Err(Error::InvalidState));
    assert_eq!(lookup(s.partition(b"other", w).unwrap(), &other, &get("/")), Some(reply(200)));
}
