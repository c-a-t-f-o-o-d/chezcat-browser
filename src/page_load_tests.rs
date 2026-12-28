use super::super::document_source::{receive, Received};
use super::*;
use std::path::PathBuf;

#[path = "page_load_xml_tests.rs"]
mod xml_pages;

struct Files(PathBuf);
impl Files {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("chezcat-page-load-{name}-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn received(&self, name: &str, bytes: &[u8]) -> Result<ReceivedDocument, String> {
        std::fs::write(self.0.join(name), bytes).unwrap();
        receive_local(navigation::explicit(&self.0.join(name)).unwrap())
    }
}
impl Drop for Files {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn receive_local(location: Location) -> Result<ReceivedDocument, String> {
    let (cancel, trust) = (Arc::new(AtomicBool::new(false)), trust::Store::unconfigured());
    let received = receive(location, &http::Request::Get, &cancel, &|_| {}, &http::Pool::new(&cancel, &trust),
        http::FetchMode::Normal, &LoadOptions::default(), false, false, &crate::network_trace::Trace::default(),
        &mut |_| panic!("a local file delivers nothing early"))?;
    let Received::Document(received) = received else { panic!("a local file is not a download") };
    Ok(*received)
}

fn open_with(received: ReceivedDocument, options: &LoadOptions) -> Result<Loaded, String> {
    open(received, &PageOptions::new(options, http::FetchMode::Normal), &AtomicBool::new(false))
}

fn document(body: &[u8]) -> ReceivedDocument {
    ReceivedDocument { body: body.to_vec(), ..receive_local(Location::home()).unwrap() }
}

#[test]
fn the_network_side_hands_over_the_bytes_as_they_are() {
    let files = Files::new("bytes");
    // Neither the encoding nor a broken picture is noticed before the page side.
    for (name, bytes, kind, document_type) in [
        ("page.html", &b"<meta charset=windows-1252><p>\x80\xff"[..], DocumentKind::Html, "text/html"),
        ("note.txt", b"\xff\xfea\0", DocumentKind::Text, "text/plain"),
        ("photo.png", b"no picture", DocumentKind::Image, "image/png"),
        ("clip.ivf", b"no video", DocumentKind::Video, "video/x-ivf"),
        ("sound.WAV", b"no sound", DocumentKind::Audio, "audio/wav"),
        ("both.mkv", b"no container", DocumentKind::AudioAndVideo, "video/x-matroska"),
    ] {
        let received = files.received(name, bytes).unwrap();
        assert_eq!((received.kind, &received.body[..], &received.document_type[..]), (kind, bytes, document_type), "{name}");
        assert!(received.content_type.is_empty() && received.policies.is_empty(), "{name}");
        let opened = open_with(received, &LoadOptions::default());
        assert_eq!(opened.is_ok(), matches!(kind, DocumentKind::Html | DocumentKind::Text), "{name}");
    }
}

#[test]
fn the_page_side_selects_the_encoding_and_keeps_the_text_limit() {
    let open = |received| open_with(received, &LoadOptions::default());
    let text = |loaded: &Loaded| loaded.raw.clone();
    // The response header wins over the document, and a byte order mark over both.
    let page = b"<meta charset=utf-8><title>\x80</title>";
    let header = open(ReceivedDocument { content_type: "text/html; charset=windows-1252".into(), ..document(page) }).unwrap();
    assert!(text(&header).contains("<title>\u{20ac}</title>"));
    assert!(text(&open(document(page)).unwrap()).contains("<title>\u{fffd}</title>"));
    let marked = open(ReceivedDocument { content_type: "text/html; charset=utf-8".into(), ..document(b"\xff\xfeh\0i\0") }).unwrap();
    assert_eq!(text(&marked), "hi");
    // Text is shown, not read as markup, and has no charset declaration.
    let plain = open(ReceivedDocument { kind: DocumentKind::Text, document_type: "text/plain".into(), ..document(page) }).unwrap();
    assert_eq!(plain.document.content_type, "text/plain");
    assert!(plain.document.nodes.iter().all(|node| html::html_name(node) != "meta"));
    assert!(open(ReceivedDocument { text_limit: 4, ..document(b"12345") }).is_err());
    assert!(open(ReceivedDocument { text_limit: 5, ..document(b"12345") }).is_ok());
}

#[test]
fn response_facts_reach_the_document_and_its_policy() {
    let location = Location { url: Some(navigation::address("https://example.test/a/page", &Location::home()).unwrap().url.unwrap()), path: None, root: None, fragment: None };
    let received = ReceivedDocument {
        location: location.clone(), redirected: true, cookie_same_site: true, notice: "HTTP 200".into(),
        policies: vec!["script-src 'none'; base-uri 'self'".into()],
        events: vec!["first".into()],
        ..document(b"<meta http-equiv=Content-Security-Policy content=\"img-src 'none'\"><base href=https://other.test/><base href=/b/><p>x")
    };
    let loaded = open_with(received, &LoadOptions::default()).unwrap();
    assert_eq!((loaded.location.clone(), loaded.document_redirected, loaded.cookie_same_site, &loaded.notice[..]), (location.clone(), true, true, "HTTP 200"));
    assert_eq!(loaded.events[0], "first");
    // Only the first base element counts, and the policy refuses it.
    assert_eq!((loaded.base.clone(), loaded.base_is_document_url), (location, true));
    assert!(loaded.events.iter().any(|event| event.starts_with("BASE skipped")));
    assert_eq!(loaded.document.style_policy, loaded.csp);
    assert_ne!(loaded.csp, csp::PolicySet::new(&loaded.location));
    // A script block says so, and markup of noscript is then parsed.
    let noscript = |javascript| open_with(document(b"<body><noscript><i>x</i></noscript>"), &LoadOptions { javascript, ..LoadOptions::default() }).unwrap();
    for (javascript, parsed) in [(true, false), (false, true)] {
        let loaded = noscript(javascript);
        assert_eq!(loaded.scripting_blocked.is_some(), parsed);
        assert_eq!(loaded.document.nodes.iter().any(|node| html::html_name(node) == "i"), parsed);
    }
}

#[test]
fn a_document_has_the_language_of_its_response() {
    for kind in [DocumentKind::Html, DocumentKind::Text, DocumentKind::Xml] {
        let body: &[u8] = b"<html xmlns='http://www.w3.org/1999/xhtml'><body><p>x</p></body></html>";
        let loaded = open_with(ReceivedDocument { kind, language: "de".into(), ..document(body) }, &LoadOptions::default()).unwrap();
        assert_eq!(loaded.document.response_language, "de", "{kind:?}");
        let element = (0..loaded.document.nodes.len()).find(|&node| html::html_name(&loaded.document.nodes[node]) == "body").unwrap();
        let mut budget = usize::MAX;
        assert_eq!(crate::css::query_all(&loaded.document, ":lang(de)", &[element], None, &mut budget).unwrap(), [element], "{kind:?}");
    }
    assert_eq!(open_with(document(b"<p>x"), &LoadOptions::default()).unwrap().document.response_language, "");
}

#[test]
fn a_cancelled_load_opens_nothing() {
    let stop = AtomicBool::new(true);
    for kind in [DocumentKind::Html, DocumentKind::Text, DocumentKind::Image, DocumentKind::Video, DocumentKind::Audio, DocumentKind::AudioAndVideo] {
        let received = ReceivedDocument { kind, ..document(b"<p>x") };
        assert!(open(received, &PageOptions::new(&LoadOptions::default(), http::FetchMode::Normal), &stop).is_err(), "{kind:?}");
    }
}
