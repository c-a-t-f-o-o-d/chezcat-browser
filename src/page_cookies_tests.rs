use crate::cookies::Session;
use crate::loader::numbered::Side;
use crate::html::Document;
use crate::forms::Forms;
use crate::loader::Script;
use crate::scripting::Page;
use std::sync::Arc;

fn url(text: &str) -> crate::url::HttpUrl {
    crate::navigation::address(text, &crate::navigation::Location::home()).unwrap().url.unwrap()
}

fn page(address: &str, session: &Arc<Session>, source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<!doctype html><title>Start</title><body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address(address, &crate::navigation::Location::home()).unwrap());
    page.set_cookie_session(session.clone());
    let script = Script { node: 0, source: source.into(), label: "page cookies".into() };
    assert_eq!(page.start(&mut doc, &mut forms, &[script]).errors, 0, "{}", page.report());
    (doc, forms, page)
}

/// `Clear-Site-Data` ends the documents that are open. The next one starts
/// with nothing and works.
#[test]
fn a_page_loaded_after_its_site_cleared_its_data_can_use_cookies() {
    let session = Arc::new(Session::default());
    let address = "https://example.test/page";
    let show = "document.cookie = 'seen=' + document.title; document.title = document.cookie;";
    let (doc, ..) = page(address, &session, show);
    assert_eq!(doc.title, "seen=Start");

    let (mut old, mut forms, mut open) = page(address, &session, "");
    session.clear_site_data_cookies(&url(address)).unwrap();
    session.clear_site_data_contexts(&url(address)).unwrap();
    open.console_eval(&mut old, &mut forms, "document.cookie = 'late=1'; document.title = 'read:' + document.cookie;");
    assert_eq!(old.title, "read:", "a document from before cannot bring anything back");
    assert_eq!(session.document(&url(address)), "");

    let (doc, ..) = page(address, &session, show);
    assert_eq!(doc.title, "seen=Start");
    assert_eq!(session.document(&url(address)), "seen=Start");
}

#[test]
fn a_door_opens_the_cookies_of_its_own_origin_only() {
    let session = Arc::new(Session::default());
    session.set_document(&url("https://other.test/"), "theirs=1").unwrap();
    session.set_document(&url("https://example.test/"), "ours=1").unwrap();
    let door = session.door(Side::TEST, Some(&url("https://example.test/start")));
    assert_eq!(door.read(&url("https://example.test/start")), "ours=1");
    // The path changes with `history.pushState()`.
    door.write(&url("https://example.test/deep/page"), "deep=1; Path=/deep").unwrap();
    assert_eq!(door.read(&url("https://example.test/deep/page")), "deep=1; ours=1");
    assert_eq!(door.read(&url("https://example.test/start")), "ours=1");
    for other in ["https://other.test/", "http://example.test/", "https://example.test:444/", "https://sub.example.test/"] {
        assert_eq!(door.read(&url(other)), "", "{other}");
        assert!(door.write(&url(other), "in=1").is_err(), "{other}");
    }
    assert_eq!(session.document(&url("https://other.test/")), "theirs=1");

    let local = session.door(Side::TEST, None);
    assert_eq!(local.read(&url("https://example.test/")), "");
    assert!(local.write(&url("https://example.test/"), "in=1").is_err());
}

#[test]
fn a_door_that_was_sent_opens_until_its_last_owner_goes() {
    let session = Arc::new(Session::default());
    let address = url("https://example.test/");
    session.set_document(&address, "ours=1").unwrap();
    // The first owner goes on the way.
    let sent = crate::wire::across_line(Side::TEST, session.door(Side::TEST, Some(&address)));
    assert_eq!((sent.read(&address), Arc::strong_count(&session)), ("ours=1".into(), 2));
    sent.write(&address, "more=1").unwrap();
    assert_eq!(session.document(&address), "ours=1; more=1");
    assert_eq!(sent.read(&url("https://other.test/")), "");
    drop(sent);
    assert_eq!(Arc::strong_count(&session), 1);
}

#[test]
fn a_door_closes_with_its_page_and_lets_the_session_go() {
    let session = Arc::new(Session::default());
    let address = "https://example.test/page";
    let (.., first) = page(address, &session, "document.cookie = 'first=1';");
    let (mut doc, mut forms, mut second) = page(address, &session, "document.cookie = 'second=1';");
    assert_eq!(Arc::strong_count(&session), 3);
    drop(first);
    assert_eq!(Arc::strong_count(&session), 2);
    second.console_eval(&mut doc, &mut forms, "document.title = document.cookie;");
    assert_eq!(doc.title, "first=1; second=1");
    drop(second);
    assert_eq!(Arc::strong_count(&session), 1);

    let door = session.door(Side::TEST, Some(&url(address)));
    let left = Arc::downgrade(&session);
    drop(session);
    assert_eq!(door.read(&url(address)), "first=1; second=1");
    drop(door);
    assert!(left.upgrade().is_none());
}

/// Nobody gave this page a session, so that its cookies are its own.
#[test]
fn a_page_without_a_window_has_cookies_of_its_own() {
    let titles = ["one", "two"].map(|name| {
        let mut doc = crate::html::parse("<!doctype html><title>Start</title><body>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::new();
        page.set_location(&crate::navigation::address("https://example.test/", &crate::navigation::Location::home()).unwrap());
        let source = format!("document.cookie = '{name}=1'; document.title = document.cookie;");
        let script = Script { node: 0, source: source.into(), label: "own cookies".into() };
        assert_eq!(page.start(&mut doc, &mut forms, &[script]).errors, 0, "{}", page.report());
        doc.title.clone()
    });
    assert_eq!(titles, ["one=1", "two=1"]);
}

/// The window answers a number and an address. It takes neither on trust.
#[test]
fn the_window_answers_only_open_doors_and_their_own_addresses() {
    let session = Arc::new(Session::default());
    let address = url("https://example.test/");
    session.set_document(&address, "ours=1").unwrap();
    let door = session.door(Side::TEST, Some(&address));
    let number = door.0.number();
    let read = |door, address: &str| super::answer(Side::TEST, super::Question { door, url: url(address), write: None });
    let write = |door, address: &str| super::answer(Side::TEST, super::Question { door, url: url(address), write: Some("in=1".into()) });
    assert_eq!(read(number, "https://example.test/deep").unwrap(), "ours=1");
    assert!(read(number, "https://other.test/").is_err() && write(number, "https://other.test/").is_err());
    assert!(read(u64::MAX, "https://example.test/").is_err());
    drop(door);
    assert!(read(number, "https://example.test/").is_err() && write(number, "https://example.test/").is_err());
    assert_eq!((session.document(&address), session.document(&url("https://other.test/"))), ("ours=1".into(), String::new()));
}

#[test]
fn every_question_and_answer_about_cookies_crosses_as_bytes() {
    use crate::wire::{check, Pick, Wire};
    let mut pick = Pick::default();
    for _ in 0..40 {
        check(&super::Question::any(&mut pick), super::Question::write, super::Question::read);
        check(&super::Answer::any(&mut pick), super::Answer::write, super::Answer::read);
    }
}

#[test]
fn a_door_opens_for_its_own_page_side_only() {
    let session = Arc::new(Session::default());
    let address = url("https://example.test/");
    session.set_document(&address, "ours=1").unwrap();
    let sides = [Side::new(), Side::new()];
    let doors = sides.map(|side| session.door(side, Some(&address)));
    let ask = |side, door: &super::Door, write: Option<&str>|
        super::answer(side, super::Question { door: door.0.number(), url: address.clone(), write: write.map(Into::into) });
    for (own, other) in [(0, 1), (1, 0)] {
        assert_eq!(doors[own].side(), sides[own]);
        assert!(ask(sides[own], &doors[own], None).unwrap().contains("ours=1"));
        // Both pages have the same address. The number still belongs to one.
        assert!(ask(sides[other], &doors[own], None).is_err());
        assert!(ask(sides[other], &doors[own], Some("in=1")).is_err());
    }
    assert_eq!(session.document(&address), "ours=1");
}
