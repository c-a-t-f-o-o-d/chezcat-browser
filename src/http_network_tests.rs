use super::*;
use crate::network_trace::{Outcome, PhaseKind, Trace};
use std::net::TcpListener;
use std::sync::Barrier;

fn request_head(stream: &mut TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut bytes = Vec::new();
    let mut byte = [0];
    while !bytes.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        assert!(bytes.len() < 32768);
    }
    String::from_utf8(bytes).unwrap()
}

#[test]
fn clear_site_data_contexts_requires_secure_credential_eligible_exact_directive() {
    let cookies = crate::cookies::Session::default();
    let source = crate::url::parse("https://account.example.test/logout").unwrap().0;
    let same = crate::url::parse("https://account.example.test/other").unwrap().0;
    let sibling = crate::url::parse("https://app.example.test/").unwrap().0;
    let plain = crate::url::parse("http://account.example.test/logout").unwrap().0;
    let source_origin = source.origin();
    let access = crate::cookies::Access::new(Some(&source_origin), &source);
    for invalid in ["executionContexts", "\"ExecutionContexts\"", "\"executionContexts\"x", "\"cache\""] {
        let headers = vec![("Clear-Site-Data".into(), invalid.into())];
        let generation = cookies.clear_generation().unwrap();
        store_response_cookies(Some(&cookies), &source, access, true, Some(generation), &headers).unwrap();
        assert_eq!(cookies.context_generation(&same).unwrap(), 0, "{invalid}");
    }
    let headers = vec![("Clear-Site-Data".into(), "\"executionContexts\"".into())];
    store_response_cookies(None, &source, access, true, None, &headers).unwrap();
    store_response_cookies(Some(&cookies), &plain,
        crate::cookies::Access::new(Some(&plain.origin()), &plain), true,
        Some(cookies.clear_generation().unwrap()), &headers).unwrap();
    assert_eq!(cookies.context_generation(&same).unwrap(), 0);
    store_response_cookies(Some(&cookies), &source, access, true,
        Some(cookies.clear_generation().unwrap()), &headers).unwrap();
    assert_eq!(cookies.context_generation(&same).unwrap(), 1);
    assert_eq!(cookies.context_generation(&sibling).unwrap(), 0);
    assert_eq!(cookies.context_generation(&plain).unwrap(), 0);
    let headers = vec![("Clear-Site-Data".into(), "\"*\"".into())];
    store_response_cookies(Some(&cookies), &source, access, true,
        Some(cookies.clear_generation().unwrap()), &headers).unwrap();
    assert_eq!(cookies.context_generation(&same).unwrap(), 2);
}

#[test]
fn clear_site_data_cache_requires_secure_eligible_quoted_directive_and_scopes_origin() {
    let session = crate::cookies::Session::default();
    let source = crate::url::parse("https://api.example.test/logout").unwrap().0;
    let same = crate::url::parse("https://api.example.test/write").unwrap().0;
    let sibling = crate::url::parse("https://api.example.test:444/write").unwrap().0;
    let other = crate::url::parse("https://other.example.test/write").unwrap().0;
    let plain = crate::url::parse("http://api.example.test/logout").unwrap().0;
    let source_origin = source.origin();
    let access = crate::cookies::Access::new(Some(&source_origin), &source);
    for invalid in ["cache", "\"Cache\"", "\"cache\"x", "\"storage\""] {
        let headers = vec![("Clear-Site-Data".into(), invalid.into())];
        store_response_cookies(Some(&session), &source, access, true,
            Some(session.clear_generation().unwrap()), &headers).unwrap();
        assert_eq!(session.cache_generation(&same).unwrap(), 0, "{invalid}");
    }
    let headers = vec![("Clear-Site-Data".into(), "\"cache\"".into())];
    store_response_cookies(None, &source, access, true, None, &headers).unwrap();
    store_response_cookies(Some(&session), &plain,
        crate::cookies::Access::new(Some(&plain.origin()), &plain), true,
        Some(session.clear_generation().unwrap()), &headers).unwrap();
    assert_eq!(session.cache_generation(&same).unwrap(), 0);
    store_response_cookies(Some(&session), &source, access, true,
        Some(session.clear_generation().unwrap()), &headers).unwrap();
    assert_eq!(session.cache_generation(&same).unwrap(), 1);
    assert_eq!(session.cache_generation(&sibling).unwrap(), 0);
    assert_eq!(session.cache_generation(&other).unwrap(), 0);
    let headers = vec![("Clear-Site-Data".into(), "\"*\"".into())];
    store_response_cookies(Some(&session), &source, access, true,
        Some(session.clear_generation().unwrap()), &headers).unwrap();
    assert_eq!(session.cache_generation(&same).unwrap(), 2);
}

#[test]
fn clear_site_data_cookies_removes_secure_site_after_set_cookie_only() {
    let cookies = crate::cookies::Session::default();
    let source = crate::url::parse("https://login.example.test/logout").unwrap().0;
    let sibling = crate::url::parse("https://app.example.test/").unwrap().0;
    let unrelated = crate::url::parse("https://other.example.org/").unwrap().0;
    let source_origin = source.origin();
    let access = crate::cookies::Access::new(Some(&source_origin), &source);
    cookies.set_http(&source, "login=old; Secure; HttpOnly; Path=/").unwrap();
    cookies.set_http(&sibling, "app=old; Secure; Path=/").unwrap();
    cookies.set_http(&unrelated, "other=kept; Secure; Path=/").unwrap();
    let generation = cookies.clear_generation().unwrap();
    let headers = vec![
        ("Set-Cookie".into(), "login=new; Secure; HttpOnly; Path=/".into()),
        ("Clear-Site-Data".into(), "\"cache\", \"cookies\"".into()),
    ];
    let _ = store_response_cookies(Some(&cookies), &source, access, true, Some(generation), &headers);
    assert!(cookies.request_header(&source, true, false).is_empty());
    assert!(cookies.request_header(&sibling, true, false).is_empty());
    assert_eq!(cookies.request_header(&unrelated, true, false), "other=kept");
}

#[test]
fn clear_site_data_cookie_directive_requires_quoted_secure_eligible_response() {
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://example.test/").unwrap().0;
    for (field, should_clear) in [
        ("cookies", false),
        ("\"cookies\"x", false),
        ("\"Cookies\"", false),
        ("\"storage\"", false),
        ("\"storage\", \"*\"", true),
    ] {
        let cookies = crate::cookies::Session::default();
        cookies.set_http(&secure, "kept=secret; Secure; Path=/").unwrap();
        let headers = vec![("cLeAr-SiTe-DaTa".into(), field.into())];
        let secure_origin = secure.origin();
        let access = crate::cookies::Access::new(Some(&secure_origin), &secure);
        let generation = cookies.clear_generation().unwrap();
        let _ = store_response_cookies(Some(&cookies), &secure, access, true, Some(generation), &headers);
        assert_eq!(cookies.request_header(&secure, true, false).is_empty(), should_clear, "{field}");
    }
    let cookies = crate::cookies::Session::default();
    cookies.set_http(&secure, "kept=secret; Secure; Path=/").unwrap();
    let headers = vec![("Clear-Site-Data".into(), "\"cookies\"".into())];
    let plain_origin = plain.origin();
    let access = crate::cookies::Access::new(Some(&plain_origin), &plain);
    let generation = cookies.clear_generation().unwrap();
    let _ = store_response_cookies(Some(&cookies), &plain, access, true, Some(generation), &headers);
    assert_eq!(cookies.request_header(&secure, true, false), "kept=secret");
    let _ = store_response_cookies(None, &secure,
        crate::cookies::Access::new(Some(&secure.origin()), &secure), true, Some(generation), &headers);
    assert_eq!(cookies.request_header(&secure, true, false), "kept=secret");
}

#[test]
fn cookie_clear_does_not_restore_an_in_flight_response() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = crate::url::parse(&format!("http://127.0.0.1:{}/cookie", listener.local_addr().unwrap().port())).unwrap().0;
    let (requested_tx, requested_rx) = std::sync::mpsc::sync_channel(1);
    let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
    let peer = std::thread::spawn(move || {
        let (mut old, _) = listener.accept().unwrap();
        assert!(request_head(&mut old).starts_with("GET /cookie "));
        requested_tx.send(()).unwrap();
        release_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        old.write_all(b"HTTP/1.1 200 OK\r\nSet-Cookie: stale=one; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        drop(old);
        let (mut fresh, _) = listener.accept().unwrap();
        assert!(request_head(&mut fresh).starts_with("GET /cookie "));
        fresh.write_all(b"HTTP/1.1 200 OK\r\nSet-Cookie: fresh=two; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    let cookies = Arc::new(crate::cookies::Session::default());
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), None);
            pool.fetch_document(&url, &Request::Get, FetchMode::Normal).unwrap()
        });
        requested_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(cookies.clear().unwrap(), 0);
        release_tx.send(()).unwrap();
        assert_eq!(first.join().unwrap().status, 200);
    });
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies.clone(), None);
    assert_eq!(pool.fetch_document(&url, &Request::Get, FetchMode::Normal).unwrap().status, 200);
    peer.join().unwrap();
    let visible = cookies.document(&url);
    assert!(visible.contains("fresh=two"), "{visible}");
    assert!(!visible.contains("stale=one"), "{visible}");
    cookies.set_document(&url, "script=three; Path=/").unwrap();
    assert!(cookies.document(&url).contains("script=three"));
}

#[test]
fn hsts_policy_upgrades_direct_and_redirect_targets_before_plain_http_bytes() {
    fn rejecting_tls_peer() -> (u16, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut header = [0u8; 5];
            stream.read_exact(&mut header).unwrap();
            assert_eq!(header[0], 22, "the first bytes must be a TLS handshake, not HTTP");
            let length = usize::from(u16::from_be_bytes([header[3], header[4]]));
            assert!(length <= 16_384);
            let mut hello = vec![0; length];
            stream.read_exact(&mut hello).unwrap();
            stream.write_all(&[21, 3, 3, 0, 2, 2, 40]).unwrap();
        });
        (port, peer)
    }

    let (direct_port, direct_peer) = rejecting_tls_peer();
    let (redirect_port, redirect_peer) = rejecting_tls_peer();
    let store = Arc::new(hsts::Store::memory());
    let secure = crate::url::parse("https://localhost/").unwrap().0;
    store.observe(&secure,
        &[("Strict-Transport-Security".into(), "max-age=3600".into())],
        SystemTime::now(), Instant::now()).unwrap();
    let trust = trust::Store::from_file(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tools/https-demo/demo-roots.pem")).unwrap().with_hsts_store(store);
    let cancel = Arc::new(AtomicBool::new(false));
    let direct = crate::url::parse(&format!("http://localhost:{direct_port}/direct")).unwrap().0;
    assert!(fetch(&direct, 1024, None, &cancel, &trust, FetchMode::Normal).is_err());
    direct_peer.join().unwrap();

    let source = TcpListener::bind("127.0.0.1:0").unwrap();
    let source_port = source.local_addr().unwrap().port();
    let source_peer = std::thread::spawn(move || {
        let (mut stream, _) = source.accept().unwrap();
        assert!(request_head(&mut stream).starts_with("GET /start "));
        stream.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{redirect_port}/after\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
    });
    let start = crate::url::parse(&format!("http://127.0.0.1:{source_port}/start")).unwrap().0;
    assert!(fetch(&start, 1024, None, &cancel, &trust, FetchMode::Normal).is_err());
    source_peer.join().unwrap();
    redirect_peer.join().unwrap();
}

#[test]
fn successful_redirect_activity_omits_path_and_query_secrets() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let (mut first, _) = listener.accept().unwrap();
        assert!(request_head(&mut first).starts_with("GET /start "));
        first.write_all(b"HTTP/1.1 302 Found\r\nLocation: /reset-token-private?code=secret-value\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        drop(first);
        let (mut second, _) = listener.accept().unwrap();
        assert!(request_head(&mut second).starts_with("GET /reset-token-private?code=secret-value "));
        second.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
    });
    let url = crate::url::parse(&format!("http://127.0.0.1:{port}/start")).unwrap().0;
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    let response = pool.fetch_document(&url, &Request::Get, FetchMode::Normal).unwrap();
    peer.join().unwrap();
    assert_eq!(response.body, b"ok");
    assert!(response.redirected);
    assert!(response.events.iter().any(|event| event.contains("HTTP 302 redirect to http://127.0.0.1:")));
    assert!(!response.events.iter().any(|event| event.contains("reset-token-private") || event.contains("secret-value")), "successful response activity exposed URL data");
}
#[test]
fn navigation_timing_uses_final_redirect_request_first_byte_and_last_byte_before_decode() {
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();let port=listener.local_addr().unwrap().port();let trace=Trace::default();let observed=trace.clone();
    let peer=std::thread::spawn(move|| {
        let(mut redirect,_)=listener.accept().unwrap();assert!(request_head(&mut redirect).starts_with("GET /redirect "));std::thread::sleep(Duration::from_millis(25));
        redirect.write_all(b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();drop(redirect);
        let(mut stream,_)=listener.accept().unwrap();assert!(request_head(&mut stream).starts_with("GET /final "));
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n").unwrap();
        // Wait for the actual client to observe/parse these headers, avoiding
        // a scheduler-dependent assumption that a sleep alone split its reads.
        let until=Instant::now()+Duration::from_secs(3);
        while !observed.snapshot().rows.iter().any(|r|r.url.ends_with("/final")&&r.status==Some(200)&&r.http_bytes>0) {assert!(Instant::now()<until);std::thread::sleep(Duration::from_millis(1));}
        std::thread::sleep(Duration::from_millis(25));stream.write_all(b"abc").unwrap();
    });
    let url=crate::url::parse(&format!("http://127.0.0.1:{port}/redirect")).unwrap().0;let cancel=Arc::new(AtomicBool::new(false));let trust=trust::Store::unconfigured();let pool=Pool::new(&cancel,&trust).with_network_trace(trace.clone());
    let response=pool.fetch_document(&url,&Request::Get,FetchMode::Normal).unwrap();peer.join().unwrap();assert_eq!(response.body,b"abc");assert!(response.url.display().ends_with("/final"));assert!(response.redirected);
    let t=response.document_timing.unwrap();let start=t.value("navigationStart").unwrap();let request=t.value("requestStart").unwrap();let first=t.value("responseStart").unwrap();let last=t.value("responseEnd").unwrap();
    assert!(request>=start+15,"final request must follow the real delayed redirect");assert!(first>=request);assert!(last>=first+15,"first byte must precede the withheld body");
    assert!(last<=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64);assert_eq!(t.value("redirectStart"),None);
}

#[test]
fn navigation_timing_stale_get_retry_returns_only_the_successful_fresh_attempt() {
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();let port=listener.local_addr().unwrap().port();let trace=Trace::default();
    let peer=std::thread::spawn(move|| {
        let(mut old,_)=listener.accept().unwrap();request_head(&mut old);old.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx").unwrap();
        assert!(request_head(&mut old).starts_with("GET /document "));std::thread::sleep(Duration::from_millis(25));drop(old);
        let(mut fresh,_)=listener.accept().unwrap();assert!(request_head(&mut fresh).starts_with("GET /document "));fresh.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\ny").unwrap();
    });
    let cancel=Arc::new(AtomicBool::new(false));let trust=trust::Store::unconfigured();let pool=Pool::new(&cancel,&trust).with_network_trace(trace.clone());let base=crate::url::parse(&format!("http://127.0.0.1:{port}/warm")).unwrap().0;
    let warm=pool.fetch_kind(&base,100,Some(&base.origin()),FetchMode::Normal,"image").unwrap();assert!(warm.document_timing.is_none());
    let document=crate::url::parse(&format!("http://127.0.0.1:{port}/document")).unwrap().0;let response=pool.fetch_document(&document,&Request::Get,FetchMode::Normal).unwrap();peer.join().unwrap();assert_eq!(response.body,b"y");
    let rows=trace.snapshot().rows;assert_eq!(rows.len(),3);assert_eq!(rows[1].outcome,Outcome::Failed);assert!(rows[1].reused_connection);assert_eq!(rows[2].outcome,Outcome::Complete);assert!(!rows[2].reused_connection);
    let t=response.document_timing.unwrap();assert!(t.value("requestStart").unwrap()-t.value("navigationStart").unwrap()>=rows[2].start.as_millis() as u64);assert!(response.events.iter().any(|e|e.contains("retrying once")));
}

#[test]
fn network_trace_measures_real_wait_receive_and_connection_reuse() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        request_head(&mut stream);
        std::thread::sleep(Duration::from_millis(35));
        let head = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n";
        stream.write_all(head).unwrap();
        stream.write_all(b"a").unwrap();
        std::thread::sleep(Duration::from_millis(40));
        stream.write_all(b"bc").unwrap();
        request_head(&mut stream);
        stream
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .unwrap();
        head.len()
    });
    let url = crate::url::parse(&format!("http://127.0.0.1:{port}/delayed"))
        .unwrap()
        .0;
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let trace = Trace::default();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace.clone());
    assert_eq!(
        pool.fetch_kind(&url, 100, None, FetchMode::Normal, "image")
            .unwrap()
            .body,
        b"abc"
    );
    assert_eq!(
        pool.fetch_kind(&url, 100, None, FetchMode::Normal, "image")
            .unwrap()
            .status,
        204
    );
    let header_bytes = peer.join().unwrap();
    let snapshot = trace.snapshot();
    assert_eq!(snapshot.rows.len(), 2);
    let first = &snapshot.rows[0];
    assert_eq!(first.outcome, Outcome::Complete);
    assert_eq!(first.status, Some(200));
    assert_eq!(first.http_bytes, header_bytes + 3);
    assert_eq!(first.encoded_bytes, Some(3));
    assert!(!first.reused_connection);
    assert!(!first
        .phases
        .iter()
        .any(|p| matches!(p.kind, PhaseKind::Dns | PhaseKind::Tls)));
    for kind in [PhaseKind::Wait, PhaseKind::Receive] {
        let phase = first.phases.iter().find(|p| p.kind == kind).unwrap();
        assert!(
            phase.end.unwrap() - phase.start >= Duration::from_millis(20),
            "{kind:?}: {phase:?}"
        );
    }
    assert!(snapshot.rows[1].reused_connection);
    assert!(!snapshot.rows[1]
        .phases
        .iter()
        .any(|p| matches!(p.kind, PhaseKind::Connect | PhaseKind::Dns | PhaseKind::Tls)));
    assert!(first.end.unwrap() <= snapshot.rows[1].start);
    for row in &snapshot.rows {
        for pair in row.phases.windows(2) {
            assert!(pair[0].end.unwrap() <= pair[1].start);
        }
    }
}

#[test]
fn network_trace_records_redirect_each_attempt_and_partial_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        for index in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let head = request_head(&mut stream);
            if index == 0 {
                assert!(head.starts_with("GET /redirect "));
                stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /short\r\nContent-Length: 500\r\nConnection: close\r\n\r\n").unwrap();
            } else {
                assert!(head.starts_with("GET /short "));
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nxy",
                    )
                    .unwrap();
            }
        }
    });
    let url = crate::url::parse(&format!("http://127.0.0.1:{port}/redirect"))
        .unwrap()
        .0;
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let trace = Trace::default();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace.clone());
    assert!(pool
        .fetch_kind(&url, 100, None, FetchMode::Normal, "document")
        .is_err());
    peer.join().unwrap();
    let rows = trace.snapshot().rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].status, Some(302));
    assert!(rows[0].note.contains("intentionally skipped"));
    assert_eq!(rows[0].encoded_bytes, None); // Redirect body intentionally not processed.
    assert!(rows[0].end.unwrap() <= rows[1].start);
    assert_eq!(rows[1].outcome, Outcome::Failed);
    assert_eq!(rows[1].status, Some(200));
    assert!(rows[1].http_bytes > 2);
    assert_eq!(rows[1].encoded_bytes, None);
    assert!(rows[1].note.contains("truncated"));
}

#[test]
fn network_trace_measures_overlapping_actual_parallel_requests() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let barrier = Arc::new(Barrier::new(3));
    let peer = std::thread::spawn(move || {
        let mut peers = Vec::new();
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let barrier = barrier.clone();
            peers.push(std::thread::spawn(move || {
                request_head(&mut stream);
                barrier.wait();
                std::thread::sleep(Duration::from_millis(25));
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx",
                    )
                    .unwrap();
            }));
        }
        for peer in peers {
            peer.join().unwrap();
        }
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let trace = Trace::default();
    let pool = Pool::new(&cancel, &trust).with_network_trace(trace.clone());
    std::thread::scope(|scope| {
        for index in 0..3 {
            let pool = &pool;
            scope.spawn(move || {
                let url = crate::url::parse(&format!("http://127.0.0.1:{port}/image-{index}"))
                    .unwrap()
                    .0;
                assert_eq!(
                    pool.fetch_kind(&url, 100, None, FetchMode::Normal, "image")
                        .unwrap()
                        .body,
                    b"x"
                );
            });
        }
    });
    peer.join().unwrap();
    let rows = trace.snapshot().rows;
    assert_eq!(rows.len(), 3);
    let last_start = rows.iter().map(|row| row.start).max().unwrap();
    let first_end = rows.iter().map(|row| row.end.unwrap()).min().unwrap();
    assert!(last_start < first_end, "parallel intervals must overlap");
    assert!(rows.iter().all(|row| row.outcome == Outcome::Complete));
}

#[test]
fn document_download_limit_is_selected_from_real_headers_without_replay() {
    let cancel = AtomicBool::new(false);
    let content = vec![b'a'; 2 * 1024 * 1024 + 1];
    for (disposition, accepted) in [
        ("attachment; filename=test.bin", true),
        ("inline; filename=test.html", false),
        ("attachevil", false),
    ] {
        let mut wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Disposition: {disposition}\r\n\r\n",
            content.len()
        )
        .into_bytes();
        wire.extend_from_slice(&content);
        let response = read_response_traced(
            wire.as_slice(),
            BodyLimits::uniform(MAX_BODY_BYTES),
            &cancel,
            Instant::now() + Duration::from_secs(3),
            true,
            None,
            true,
            false,
        );
        assert_eq!(response.is_ok(), accepted, "{disposition}");
        if accepted {
            assert_eq!(response.unwrap().body, content);
        } else {
            assert!(response.err().unwrap().text.contains("2097152-byte limit"));
        }
    }
}

#[test]
fn network_trace_records_block_before_dns_without_a_connection() {
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let trace = Trace::default();
    let filter = |_url: &HttpUrl| Err("Test resource policy".to_owned());
    let pool = Pool::new(&cancel, &trust)
        .with_resource_filter(&filter)
        .with_network_trace(trace.clone());
    let url = crate::url::parse("http://must-not-resolve.invalid/blocked")
        .unwrap()
        .0;
    assert!(pool
        .fetch_kind(&url, 100, Some(&url.origin()), FetchMode::Normal, "script")
        .is_err());
    let rows = trace.snapshot().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, Outcome::Blocked);
    assert!(rows[0].phases.is_empty());
    assert_eq!(rows[0].http_bytes, 0);
}

#[test]
fn document_fetch_metadata_wire_tracks_foreign_redirect() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let (mut first, _) = listener.accept().unwrap();
        let initial = request_head(&mut first);
        first.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/middle\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
        drop(first);
        let (mut second, _) = listener.accept().unwrap();
        let middle = request_head(&mut second);
        second.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
        drop(second);
        let (mut third, _) = listener.accept().unwrap();
        let final_request = request_head(&mut third);
        third.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
        (initial, middle, final_request)
    });
    let origin = crate::url::parse(&format!("http://127.0.0.1:{port}/source")).unwrap().0;
    let target = crate::url::parse(&format!("http://127.0.0.1:{port}/start")).unwrap().0;
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust)
        .with_cookie_session(Arc::new(crate::cookies::Session::default()), Some(origin.origin()))
        .with_navigation_initiator(NavigationInitiator::ActivatedLink(Some(origin.origin())));
    let response = pool.fetch_document(&target, &Request::Get, FetchMode::Normal).unwrap();
    assert_eq!(response.body, b"ok");
    let (initial, middle, final_request) = peer.join().unwrap();
    fn field(request: &str, name: &str) -> Vec<String> {
        request.lines().filter_map(|line| line.split_once(':')
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim().to_owned())).collect()
    }
    assert_eq!(field(&initial, "Sec-Fetch-Site"), ["same-origin"]);
    assert_eq!(field(&middle, "Sec-Fetch-Site"), ["cross-site"]);
    assert_eq!(field(&final_request, "Sec-Fetch-Site"), ["cross-site"], "foreign redirect must remain tainted on return");
    for request in [&initial, &middle, &final_request] {
        assert_eq!(field(request, "Sec-Fetch-Mode"), ["navigate"]);
        assert_eq!(field(request, "Sec-Fetch-Dest"), ["document"]);
        assert_eq!(field(request, "Sec-Fetch-User"), ["?1"]);
    }
    assert!(initial.starts_with("GET /start "));
    assert!(final_request.starts_with("GET /final "));
}

#[test]
fn document_fetch_metadata_refuses_insecure_hosts_and_keeps_direct_none() {
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://example.test/").unwrap().0;
    let same_site = crate::url::parse("https://example.test:444/").unwrap().0;
    let empty = "GET / HTTP/1.1\r\n\r\n";
    let mut request = empty.to_owned();
    let mut worst = FetchSite::SameOrigin;
    append_document_fetch_metadata(&mut request, &plain, &NavigationInitiator::Direct, &mut worst).unwrap();
    assert_eq!(request, empty, "non-trustworthy HTTP must not assert browser metadata");
    append_document_fetch_metadata(&mut request, &secure, &NavigationInitiator::Direct, &mut worst).unwrap();
    assert!(request.contains("Sec-Fetch-Site: none\r\n"));
    request = empty.to_owned();
    append_document_fetch_metadata(&mut request, &same_site, &NavigationInitiator::Origin(secure.origin()), &mut worst).unwrap();
    assert!(request.contains("Sec-Fetch-Site: same-site\r\n"));
    request = empty.to_owned();
    append_document_fetch_metadata(&mut request, &secure, &NavigationInitiator::Opaque, &mut worst).unwrap();
    assert!(request.contains("Sec-Fetch-Site: cross-site\r\n"));
    assert!(!request.contains("Sec-Fetch-User:"));
    request = empty.to_owned();
    append_document_fetch_metadata(&mut request, &plain,
        &NavigationInitiator::ActivatedLink(Some(secure.origin())), &mut worst).unwrap();
    assert_eq!(request, empty, "non-trustworthy target must not assert activation");
    request = empty.to_owned();
    append_document_fetch_metadata(&mut request, &secure,
        &NavigationInitiator::ActivatedLink(None), &mut worst).unwrap();
    assert!(request.contains("Sec-Fetch-Site: cross-site\r\n"));
    assert!(request.contains("Sec-Fetch-User: ?1\r\n"));
}

#[test]
fn script_fetch_metadata_only_asserts_trustworthy_target_and_tracks_site() {
    let owner = crate::url::parse("https://example.test/start").unwrap().0;
    let ordinary_http = crate::url::parse("http://example.test/data").unwrap().0;
    let sibling = crate::url::parse("https://sub.example.test/data").unwrap().0;
    let foreign = crate::url::parse("https://other.test/data").unwrap().0;
    let mut worst = FetchSite::SameOrigin;
    let mut wire = "GET / HTTP/1.1\r\n\r\n".to_owned();
    let plain = wire.clone();
    append_script_fetch_metadata(&mut wire, &ordinary_http, &owner.origin(),
        ScriptFetchMode::Cors, &mut worst).unwrap();
    assert_eq!(wire, plain);
    worst = FetchSite::SameOrigin;
    wire = plain.clone();
    append_script_fetch_metadata(&mut wire, &sibling, &owner.origin(),
        ScriptFetchMode::Cors, &mut worst).unwrap();
    assert!(wire.contains("Sec-Fetch-Site: same-site\r\n"));
    wire = plain.clone();
    append_script_fetch_metadata(&mut wire, &foreign, &owner.origin(),
        ScriptFetchMode::Cors, &mut worst).unwrap();
    assert!(wire.contains("Sec-Fetch-Site: cross-site\r\n"));
    wire = plain;
    append_script_fetch_metadata(&mut wire, &owner, &owner.origin(),
        ScriptFetchMode::Cors, &mut worst).unwrap();
    assert!(wire.contains("Sec-Fetch-Site: cross-site\r\n"));
}

#[test]
fn resource_fetch_metadata_omits_insecure_and_classifies_same_site() {
    let owner = crate::url::parse("https://example.test/start").unwrap().0;
    let ordinary = crate::url::parse("http://example.test/asset").unwrap().0;
    let sibling = crate::url::parse("https://sub.example.test/asset").unwrap().0;
    let foreign = crate::url::parse("https://other.test/asset").unwrap().0;
    let mut worst = FetchSite::SameOrigin;
    let empty = "GET / HTTP/1.1\r\n\r\n";
    let mut wire = empty.to_owned();
    append_resource_fetch_metadata(&mut wire, &ordinary, &owner.origin(), "no-cors", "image", &mut worst).unwrap();
    assert_eq!(wire, empty, "ordinary insecure host receives no metadata");
    worst = FetchSite::SameOrigin;
    wire = empty.to_owned();
    append_resource_fetch_metadata(&mut wire, &sibling, &owner.origin(), "no-cors", "style", &mut worst).unwrap();
    assert!(wire.contains("Sec-Fetch-Site: same-site\r\n"));
    assert!(wire.contains("Sec-Fetch-Dest: style\r\n"));
    wire = empty.to_owned();
    append_resource_fetch_metadata(&mut wire, &foreign, &owner.origin(), "cors", "style", &mut worst).unwrap();
    assert!(wire.contains("Sec-Fetch-Site: cross-site\r\n"));
    wire = empty.to_owned();
    append_resource_fetch_metadata(&mut wire, &owner, &owner.origin(), "no-cors", "image", &mut worst).unwrap();
    assert!(wire.contains("Sec-Fetch-Site: cross-site\r\n"));
}

#[test]
fn classic_script_fetch_metadata_matched_wire() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = crate::url::parse(&format!(
        "http://127.0.0.1:{}/asset.js", listener.local_addr().unwrap().port()
    )).unwrap().0;
    let peer = std::thread::spawn(move || {
        let mut wires = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            wires.push(request_head(&mut stream));
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Length: 4\r\nConnection: close\r\n\r\nok()").unwrap();
        }
        wires
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let pool = Pool::new(&cancel, &trust);
    for mode in [CorsSettingsMode::NoCors, CorsSettingsMode::Anonymous] {
        let reply = pool.fetch_classic_script(&url, 4096, 4096, &url.origin(),
            FetchMode::Normal, mode, &|_| Ok(())).unwrap_or_else(|failure| panic!("{}", failure.message));
        assert_eq!(reply.response.body, b"ok()");
        assert!(!reply.muted_errors);
    }
    let wires = peer.join().unwrap();
    assert_eq!(wires.len(), 2);
    for (wire, mode) in wires.iter().zip(["no-cors", "cors"]) {
        assert!(wire.contains("\r\nSec-Fetch-Dest: script\r\n"));
        assert!(wire.contains(&format!("\r\nSec-Fetch-Mode: {mode}\r\n")));
        assert!(wire.contains("\r\nSec-Fetch-Site: same-origin\r\n"));
        assert_eq!(wire.matches("\r\nSec-Fetch-Dest:").count(), 1);
        assert!(!wire.contains("\r\nSec-Fetch-User:"));
    }
}

#[test]
fn bad_http_port_table_covers_service_boundaries_and_keeps_web_ports() {
    for port in [0, 21, 22, 25, 53, 110, 143, 389, 554, 587, 993, 2049,
        4190, 5060, 6000, 6665, 6667, 6669, 6679, 6697, 10080] {
        assert!(bad_http_port(port), "service port {port} must be blocked");
    }
    for port in [80, 81, 443, 444, 8080, 8443, 6664, 6670, 10081] {
        assert!(!bad_http_port(port), "ordinary port {port} must remain eligible");
    }
}

#[test]
fn bad_http_ports_block_direct_and_redirect_before_service_bytes() {
    let (listener, port) = [10080u16, 6667, 6000].into_iter()
        .find_map(|port| TcpListener::bind(("127.0.0.1", port)).ok().map(|listener| (listener, port)))
        .expect("an owned bad-port fixture must be available");
    listener.set_nonblocking(true).unwrap();
    let service = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let wire = request_head(&mut stream);
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
                    return Some(wire);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    std::thread::sleep(Duration::from_millis(5)),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return None,
                Err(error) => panic!("owned listener failed: {error}"),
            }
        }
    });
    let bad_url = crate::url::parse(&format!("http://127.0.0.1:{port}/touch")).unwrap().0;
    let cancel = Arc::new(AtomicBool::new(false));
    let trust = trust::Store::unconfigured();
    let direct = fetch_request(&bad_url, &Request::Get, 128, None, &cancel, &trust, FetchMode::Normal).unwrap_err();
    assert!(direct.contains("blocked service port"), "{direct}");

    let source = TcpListener::bind("127.0.0.1:0").unwrap();
    let source_url = crate::url::parse(&format!(
        "http://127.0.0.1:{}/start", source.local_addr().unwrap().port())).unwrap().0;
    let location = bad_url.display();
    let redirect = std::thread::spawn(move || {
        let (mut stream, _) = source.accept().unwrap();
        let wire = request_head(&mut stream);
        let response = format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        stream.write_all(response.as_bytes()).unwrap();
        wire
    });
    let redirected = fetch_request(&source_url, &Request::Get, 128, None, &cancel, &trust, FetchMode::Normal).unwrap_err();
    assert!(redirected.contains("blocked service port"), "{redirected}");
    assert!(redirect.join().unwrap().starts_with("GET /start HTTP/1.1\r\n"),
        "the ordinary source port must remain reachable");
    assert!(service.join().unwrap().is_none(), "neither path may contact the service port");
}
