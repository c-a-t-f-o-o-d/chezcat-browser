use super::*;

const LIMIT: usize = 1024 * 1024;

fn page_request(used: &Arc<AtomicUsize>, timeout: u32) -> Arc<Request> {
    let target = crate::url::parse("http://example.test/data").unwrap().0;
    let policy = crate::csp::PolicySet::new(&crate::navigation::Location {
        url: Some(target.clone()), path: None, fragment: None, root: None,
    });
    let origin = target.origin();
    let outgoing = http::ScriptRequest {
        method: http::ScriptMethod::Post, headers: vec![("x-kind".into(), "test".into())], body: b"sent".to_vec(),
    };
    Request::prepare(Id { receiver: 7, generation: 3 }, target, origin, outgoing, http::ScriptCredentials::SameOrigin,
        policy, timeout, 4096, used.clone(), LIMIT).unwrap()
}

fn head() -> ReplyHead {
    ReplyHead {
        url: crate::url::parse("http://example.test/data").unwrap().0, redirected: false,
        kind: ScriptResponseKind::Basic, status: 200, status_text: "OK".into(),
        headers: vec![("content-type".into(), "text/plain".into())],
    }
}

fn end(bytes: &[u8]) -> News {
    News::Finished { head: head(), bytes: bytes.to_vec(), encoded_body_bytes: bytes.len(), fragment: None }
}

fn count(used: &Arc<AtomicUsize>) -> usize { used.load(Ordering::Acquire) }

#[test]
fn the_window_makes_its_own_request_from_the_facts_and_counts_it_itself() {
    let (page, window) = (Arc::default(), Arc::default());
    let changes = Changes::default();
    let first = page_request(&page, 0);
    let held = count(&page);
    let order = first.order(&changes, LIMIT);
    assert_eq!((order.number, order.storage_limit, count(&page)), (1, LIMIT, held));
    let request = order.request(window, LIMIT).unwrap();
    assert_eq!(request.target.path, "/data");
    assert_eq!(request.outgoing, first.outgoing);
    assert_eq!((request.credentials, request.response_limit), (http::ScriptCredentials::SameOrigin, 4096));
    assert_eq!(request.id.generation, 1, "news for it carries the number");
    drop(first);
    assert_eq!(count(&page), 0, "the request of the window holds nothing of the page");

    let window: Arc<AtomicUsize> = Arc::default();
    let second = page_request(&page, 0);
    let small = second.order(&changes, LIMIT);
    assert_eq!(small.number, 2);
    assert!(small.request(window.clone(), 16).is_err(), "the window refuses what it has no room for");
    let request = second.order(&changes, LIMIT).request(window.clone(), LIMIT).unwrap();
    assert_eq!(count(&window), count(&page));
    drop(request);
    assert_eq!(count(&window), 0);
}

/// Stylesheets and other requests have numbers of one row, but one kind can
/// come to the window before earlier numbers of the other kind.
#[test]
fn a_stop_reaches_a_stylesheet_also_when_later_requests_came_first() {
    let used: Arc<AtomicUsize> = Arc::default();
    let changes = Changes::default();
    let transfers = changes.window();
    let (sheet, other) = (changes.number(), changes.number());
    let page = page_request(&used, 0);
    let order = page.order(&changes, LIMIT);
    let number = order.number;
    let later = changes.number();
    let window = order.request(used.clone(), LIMIT).unwrap();
    transfers.admit(number, &window);
    // Neither stylesheet has come, and the request has.
    changes.stop(sheet);
    let (stopped, going) = (transfers.stop_of(sheet), transfers.stop_of(other));
    let read = |flags: [&Arc<AtomicBool>; 2]| flags.map(|flag| flag.load(Ordering::Acquire));
    assert_eq!(read([&stopped, &going]), [true, false]);
    changes.stop(other);
    assert_eq!(read([&stopped, &going]), [true, true]);
    assert!(!window.cancel.load(Ordering::Acquire));

    // The other way round: a later stylesheet does not hide an abort.
    let next = page_request(&used, 0);
    let order = next.order(&changes, LIMIT);
    let number = order.number;
    let last = transfers.stop_of(changes.number());
    next.abort();
    let window = order.request(used, LIMIT).unwrap();
    transfers.admit(number, &window);
    assert!(window.cancel.load(Ordering::Acquire) && !last.load(Ordering::Acquire));

    drop((stopped, going));
    changes.stop(sheet);
    assert!(transfers.known().early.is_empty(), "a stop after the end is not kept");
    changes.stop(later);
    assert!(transfers.known().early.is_empty(), "a number below the newest one of its kind is over");
}

#[test]
fn an_abort_reaches_only_the_request_with_its_number() {
    let used: Arc<AtomicUsize> = Arc::default();
    let changes = Changes::default();
    let transfers = changes.window();
    let pages = [page_request(&used, 0), page_request(&used, 0), page_request(&used, 0)];
    let orders = pages.each_ref().map(|page| page.order(&changes, LIMIT));
    let numbers = orders.each_ref().map(|order| order.number);
    // The last one is given up before the window has it.
    pages[2].abort();
    let windows = orders.map(|order| order.request(used.clone(), LIMIT).unwrap());
    for (number, window) in numbers.iter().zip(&windows) { transfers.admit(*number, window); }
    let stopped = || windows.each_ref().map(|window| window.cancel.load(Ordering::Acquire));
    assert_eq!(stopped(), [false, false, true]);
    pages[1].abort();
    assert_eq!(stopped(), [false, true, true]);
    let [first, ..] = windows;
    drop(first);
    pages[0].abort();
    assert!(transfers.known().early.is_empty(), "an abort after the end is not kept");
    let next = page_request(&used, 0);
    let order = next.order(&changes, LIMIT);
    let number = order.number;
    let window = order.request(used.clone(), LIMIT).unwrap();
    transfers.admit(number, &window);
    assert!(!window.cancel.load(Ordering::Acquire));
    assert_eq!(transfers.known().sent.len(), 3, "the request that ended is forgotten");
}

#[test]
fn a_new_timeout_reaches_a_request_on_its_way_and_a_running_one() {
    let used: Arc<AtomicUsize> = Arc::default();
    let changes = Changes::default();
    let transfers = changes.window();
    let admit = |page: &Request, change: Option<u32>| {
        let order = page.order(&changes, LIMIT);
        let number = order.number;
        if let Some(millis) = change { page.set_timeout(millis); }
        let window = order.request(used.clone(), LIMIT).unwrap();
        transfers.admit(number, &window);
        window.timeout.start();
        window
    };
    let expires = |window: &Request| {
        let end = Instant::now() + Duration::from_secs(5);
        while !window.timeout.expired() {
            assert!(Instant::now() < end, "the timeout did not arrive");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let page = page_request(&used, 0);
    let window = admit(&page, None);
    assert!(!window.timeout.expired());
    page.set_timeout(1);
    expires(&window);
    page.set_timeout(0);
    assert!(window.timeout.expired(), "a timeout that has passed stays passed");
    expires(&admit(&page_request(&used, 0), Some(1)));
    expires(&admit(&page_request(&used, 1), None));
    assert!(!admit(&page_request(&used, 1), Some(0)).timeout.expired());
}

#[test]
fn a_reply_comes_in_parts_and_the_page_counts_it() {
    let used: Arc<AtomicUsize> = Arc::default();
    let request = page_request(&used, 0);
    let before = count(&used);
    let Some(Delivery::Headers(first, _)) = request.receive(News::Headers(head()), &used, LIMIT) else { panic!("headers") };
    assert_eq!((first.head.status, first.head.header("Content-Type")), (200, Some("text/plain")));
    let Some(Delivery::Body(part, charge)) = request.receive(
        News::Body { bytes: b"ab".to_vec(), whole: 1000 }, &used, LIMIT) else { panic!("part") };
    assert_eq!((part.body.as_slice(), part.encoded_body_bytes), (&b"ab"[..], 2));
    assert!(Arc::ptr_eq(&part.head, &first.head), "the head is kept once");
    assert!(count(&used) >= before + 1002, "the part and the room for the whole");
    drop((part, charge));

    let Some(Delivery::Finished(Ok(whole), Some(charge))) = request.receive(end(b"abcd"), &used, LIMIT) else { panic!("end") };
    assert_eq!(whole.body, b"abcd");
    assert!(Arc::ptr_eq(&whole.head, &first.head));
    drop((whole, charge, first));
    assert_eq!(count(&used), before, "nothing stays with the request");
    assert!(matches!(request.receive(News::UploadSent, &used, LIMIT), Some(Delivery::UploadSent)));
}

#[test]
fn a_part_without_room_is_left_out_and_a_shown_part_keeps_room_for_the_end() {
    let used: Arc<AtomicUsize> = Arc::default();
    let request = page_request(&used, 0);
    let before = count(&used);
    assert!(request.receive(News::Body { bytes: b"ab".to_vec(), whole: 4 }, &used, LIMIT).is_none(), "no headers yet");
    assert!(request.receive(News::Headers(head()), &used, before).is_none());
    request.receive(News::Headers(head()), &used, LIMIT).unwrap();
    let limit = count(&used) + 500;
    assert!(request.receive(News::Body { bytes: b"ab".to_vec(), whole: 501 }, &used, limit).is_none());
    assert!(request.receive(News::Body { bytes: b"ab".to_vec(), whole: 499 }, &used, limit).is_none());
    assert_eq!(count(&used), limit - 500, "a part that was left out holds nothing");
    let part = request.receive(News::Body { bytes: b"ab".to_vec(), whole: 400 }, &used, limit).unwrap();
    let other = Lease::new(used.clone(), limit - count(&used), limit).unwrap();
    let Some(Delivery::Finished(Ok(reply), Some(_))) = request.receive(end(&[b'x'; 400]), &used, limit) else {
        panic!("the end had its room")
    };
    assert_eq!(reply.body.len(), 400);
    drop((part, reply, other));

    let full = Lease::new(used.clone(), limit - count(&used), limit).unwrap();
    assert!(matches!(request.receive(end(b"late"), &used, limit), Some(Delivery::Finished(Err(Failure::Storage), None))));
    drop(full);
    assert!(matches!(request.receive(News::Failed(Failure::Timeout), &used, limit),
        Some(Delivery::Finished(Err(Failure::Timeout), Some(_)))));
    assert!(matches!(request.receive(TransferNews::refused(1).news, &used, limit),
        Some(Delivery::Finished(Err(Failure::Storage), Some(_)))));
}

#[test]
fn a_failure_gives_back_the_room_for_the_whole_body() {
    let used: Arc<AtomicUsize> = Arc::default();
    let request = page_request(&used, 0);
    let before = count(&used);
    request.receive(News::Headers(head()), &used, LIMIT).unwrap();
    request.receive(News::Body { bytes: b"ab".to_vec(), whole: 1000 }, &used, LIMIT).unwrap();
    assert!(count(&used) >= before + 1000);
    request.receive(News::Failed(Failure::Network("reset".into())), &used, LIMIT).unwrap();
    assert_eq!(count(&used), before);
}
