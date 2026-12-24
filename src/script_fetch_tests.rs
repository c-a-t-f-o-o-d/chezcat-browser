use super::*;

fn fixture(source: &str) -> (Page, Document, Forms) {
    fixture_at("http://fetch.test/document", source)
}

fn fixture_at(url: &str, source: &str) -> (Page, Document, Forms) {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    let location = crate::navigation::address(
        url,
        &crate::navigation::Location::home(),
    ).unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    let result = page.start(
        &mut doc,
        &mut forms,
        &[Script {
            node: 0,
            label: "Fetch ownership fixture".into(),
            source: source.into(),
        }],
    );
    assert_eq!(result.errors, 0, "{}", page.report());
    (page, doc, forms)
}

fn inspect(page: &mut Page, doc: &mut Document, forms: &mut Forms, source: &str) {
    let result = page.console_eval(doc, forms, source);
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn window_fetch_data_url_resolves_local_binary_response_without_network() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var state='pending';
        fetch('data:text/plain;base64,aGVsbG8h#ignored', {mode:'same-origin'}).then(function(response){
            if(response.type!=='basic'||response.status!==200||!response.ok||
               response.url!=='data:text/plain;base64,aGVsbG8h'||
               response.headers.get('content-type')!=='text/plain') throw 'response metadata';
            return response.text();
        }).then(function(text){state=text;},function(error){state='rejected:'+error;});
    "#);
    assert!(page.take_native_request().is_none(), "data URL must not reach network dispatch");
    inspect(&mut page, &mut doc, &mut forms, "if(state!=='hello!')throw state;");
}

#[test]
fn window_fetch_data_url_post_binary_and_preaborted_signal_keep_native_semantics() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var state='pending', abort='pending', controller=new AbortController();
        controller.abort('stopped');
        fetch('data:application/octet-stream,%00%FF',
              {method:'POST',body:'unused',mode:'no-cors'}).then(function(response){
            if(response.type!=='basic'||response.status!==200||
               response.headers.get('content-type')!=='application/octet-stream')
                throw 'response metadata';
            return response.bytes();
        }).then(function(bytes){state=bytes.length+':'+bytes[0]+':'+bytes[1];},
                function(error){state='rejected:'+error;});
        fetch('data:,ignored',{signal:controller.signal}).then(function(){abort='fulfilled';},
            function(reason){abort=reason;});
    "#);
    assert!(page.take_native_request().is_none(), "data URL must not reach network dispatch");
    inspect(&mut page, &mut doc, &mut forms,
        "if(state!=='2:0:255'||abort!=='stopped')throw state+':'+abort;");
}

#[test]
fn window_fetch_integrity_hands_over_only_verified_terminal_responses() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    const MATCH: &str = "sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=";
    const WRONG: &str = "sha512-wrong";
    const GZIP_ABC: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\xff\x4b\x4c\x4a\x06\x00\xc2\x41\x24\x35\x03\x00\x00\x00";
    for (name, foreign, mode, method, status, headers, length, body, expected) in [
        ("basic", false, "same-origin", "GET", 200, "", 3, &b"abc"[..], "basic:200:abc"),
        ("strongest", false, "same-origin", "GET", 200, "", 3, &b"abc"[..], "network-error"),
        ("decoded-cors", true, "cors", "GET", 404,
            "Access-Control-Allow-Origin: *\r\nContent-Encoding: gzip\r\n", GZIP_ABC.len(), GZIP_ABC, "cors:404:abc"),
        ("opaque", true, "no-cors", "GET", 200, "", 3, &b"abc"[..], "network-error"),
        ("head", false, "same-origin", "HEAD", 200, "", 3, &b""[..], "network-error"),
        ("null-body", false, "same-origin", "GET", 204, "", 0, &b""[..], "network-error"),
        ("truncated", false, "same-origin", "GET", 200, "", 4, &b"abc"[..], "network-error"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let owner = if foreign { "127.0.0.1:1".into() } else { address.to_string() };
        let extra = if name == "strongest" { WRONG } else { "" };
        let (mut page, mut doc, mut forms) = fixture_at(&format!("http://{owner}/document"), &format!(r#"
            var state = 'pending';
            var request = new Request('http://{address}/integrity', {{
                referrer:'', method:'{method}', mode:'{mode}',
                integrity:'\ud800ignored {MATCH} {extra}'
            }});
            fetch(request).then(function(response) {{
                state = 'exposed';
                return response.text().then(function(text) {{
                    state = response.type + ':' + response.status + ':' + text;
                }});
            }}, function(error) {{
                state = error instanceof TypeError ? 'network-error' : 'unexpected error';
            }});
        "#));
        let request = page.take_native_request().expect("integrity Fetch admitted");
        let (sent, prefix_sent) = std::sync::mpsc::channel();
        let (finish, finish_body) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut input = BufReader::new(&stream);
            let mut line = String::new();
            input.read_line(&mut line).unwrap();
            assert_eq!(line, format!("{method} /integrity HTTP/1.1\r\n"));
            while line != "\r\n" {
                line.clear();
                assert_ne!(input.read_line(&mut line).unwrap(), 0);
            }
            let prefix = body.len().min(1);
            write!(stream, "HTTP/1.1 {status} Test\r\nContent-Length: {length}\r\n{headers}Connection: close\r\n\r\n").unwrap();
            stream.write_all(&body[..prefix]).unwrap();
            sent.send(()).unwrap();
            finish_body.recv_timeout(Duration::from_secs(3)).unwrap();
            stream.write_all(&body[prefix..]).unwrap();
        });
        let worker = network::Worker::new(
            Arc::new(|| {}),
            Arc::new(crate::trust::Store::unconfigured()),
            Arc::new(crate::cookies::Session::default()),
            page.state.xhr.used.clone(),
            page.state.limits.capacity.script_storage_bytes,
        ).unwrap();
        worker.submit(1, request, Arc::new(crate::blocking::Policy::default()),
            crate::network_trace::Trace::default()).unwrap();
        prefix_sent.recv_timeout(Duration::from_secs(3)).unwrap();
        inspect(&mut page, &mut doc, &mut forms, "if(state!=='pending') throw state;");
        finish.send(()).unwrap();
        server.join().unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let completion = loop {
            if let Some(completion) = worker.poll() { break completion; }
            assert!(Instant::now() < deadline, "{name}: terminal response deadline");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(matches!(completion.delivery, Delivery::Finished(..)), "{name}: leaked a response preview");
        let result = page.complete_native_request(&mut doc, &mut forms, completion);
        assert_eq!(result.errors, 0, "{name}: {}", page.report());
        inspect(&mut page, &mut doc, &mut forms, &format!("if(state!=='{expected}') throw '{name}: '+state;"));
        assert!(worker.poll().is_none(), "{name}: duplicate delivery");
    }
}

#[test]
fn window_fetch_admission_abort_and_late_completion_stay_with_the_owner() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var signalOwner = new AbortController(), reason = {source:'caller'}, seen = [];
        var request = new Request('/resource', {method:'HEAD',mode:'same-origin',
            referrerPolicy:'no-referrer',credentials:'omit',signal:signalOwner.signal,
            integrity:'sha256-never-published'});
        fetch(request).then(function(){seen.push('late success');},
            function(error){seen.push(error === reason ? 'abort' : 'bad reason');});
        signalOwner.abort(reason);
        seen.push('inline');
    "#);
    let request = page.take_native_request().expect("admitted Fetch snapshot");
    assert_eq!(request.consumer, Consumer::Fetch);
    assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire));
    assert!(!page.has_native_script_requests());
    inspect(&mut page, &mut doc, &mut forms,
        "if(seen.join(',')!=='inline,abort') throw seen.join(',');");
    let result = page.complete_native_request(&mut doc, &mut forms, Completion {
        epoch: 1,
        request,
        delivery: Delivery::Finished(Err(network::Failure::Storage), None),
    });
    assert_eq!(result.errors, 0);
    inspect(&mut page, &mut doc, &mut forms,
        "if(seen.join(',')!=='inline,abort') throw 'stale settlement';");
}

#[test]
fn window_fetch_denies_unavailable_paths_without_queueing_and_cancels_on_clear() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var denied = 0;
        function reject(error) { if(error instanceof TypeError) denied++; }
        fetch('/no-referrer-provenance', {method:'HEAD'}).catch(reject);
        fetch('http://other.test/foreign', {method:'HEAD',mode:'same-origin',referrerPolicy:'no-referrer'}).catch(reject);
        fetch('/forbidden-method', {method:'trAce',referrerPolicy:'no-referrer'}).catch(reject);
        var stopped = AbortSignal.abort('pre-aborted');
        fetch('/pre-aborted', {method:'HEAD',referrerPolicy:'no-referrer',signal:stopped})
            .catch(function(error){ if(error==='pre-aborted') denied++; });
        fetch('/navigation', {method:'HEAD',referrerPolicy:'no-referrer'});
    "#);
    assert_eq!(page.native_request_pending_count(), 1);
    let request = page.take_native_request().unwrap();
    assert_eq!(request.target.path, "/navigation");
    assert!(page.has_native_script_requests());
    inspect(&mut page, &mut doc, &mut forms, "if(denied!==4) throw denied;");
    page.clear_host_requests();
    assert!(!page.has_native_script_requests());
    assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire));
}

#[test]
fn window_fetch_admits_extension_method_spelling_and_rejects_invalid_paths() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var denied = 0;
        function reject(e) { if (e instanceof TypeError) denied++; }
        var inherited = new Request('/custom', {
            method:'ProPFind', body:'payload', mode:'same-origin', referrerPolicy:'no-referrer'
        });
        fetch(inherited);
        fetch('/lower-patch', {method:'patch',referrerPolicy:'no-referrer'});
        fetch('/no-cors', {method:'ProPFind',mode:'no-cors',referrerPolicy:'no-referrer'}).catch(reject);
        fetch('/bad-token', {method:'has space',referrerPolicy:'no-referrer'}).catch(reject);
        fetch('/forbidden', {method:'CoNnEcT',referrerPolicy:'no-referrer'}).catch(reject);
        if (!inherited.bodyUsed || inherited.method !== 'ProPFind') throw 'request identity';
    "#);
    let inherited = page.take_native_request().unwrap();
    assert_eq!(inherited.outgoing.method.name(), "ProPFind");
    assert_eq!(inherited.outgoing.body, b"payload");
    assert_eq!(page.take_native_request().unwrap().outgoing.method.name(), "patch");
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if (denied !== 3) throw denied;");
}

#[test]
fn window_fetch_preserves_redirect_mode_with_native_admission_guards() {
    use crate::http::ScriptRedirect;

    let (mut page, mut doc, mut forms) = fixture(r#"
        var denied=0;
        function reject(error) { if(error instanceof TypeError) denied++; }
        fetch('/manual', {redirect:'manual',referrer:''});
        var request = new Request('/error',{method:'POST',body:'native',redirect:'error',referrer:''});
        fetch(request);
        fetch('/default', {referrer:''});
        fetch('http://other.test/foreign', {redirect:'manual',mode:'same-origin',referrer:''}).catch(reject);
        fetch('/missing-referrer-provenance', {redirect:'error'}).catch(reject);
        if(!request.bodyUsed) throw 'upload was not admitted';
    "#);
    for (path, redirect) in [
        ("/manual", ScriptRedirect::Manual),
        ("/error", ScriptRedirect::Error),
        ("/default", ScriptRedirect::Follow),
    ] {
        let request = page.take_native_request().expect("admitted Fetch");
        assert_eq!(request.redirect, redirect);
        assert_eq!(request.target.path, path);
    }
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(denied!==2) throw 'lost admission guard';");
}

#[test]
fn window_fetch_refuses_inherited_post_with_unknown_origin_policy_without_disturbing_its_body() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var original = new Request('/preserved', {method:'POST',body:'kept',mode:'no-cors',referrer:''});
        var before = original.body;
        var refused = false, consumed = false;
        fetch(original).catch(function(error){refused = error instanceof TypeError;});
        if (before.locked || original.bodyUsed || original.body !== before) throw 'changed source';
        original.text().then(function(text){consumed = text === 'kept';});
    "#);
    assert_eq!(page.native_request_pending_count(), 0);
    inspect(&mut page, &mut doc, &mut forms, "if(!refused || !consumed) throw 'source unavailable';");
}

#[test]
fn window_fetch_post_origin_follows_the_document_referrer_policy() {
    use crate::http::{ScriptOriginHeader::{Null, Owner}, script_referrer::Policy};
    let (mut page, mut doc, mut forms) = fixture("var denied=0;function reject(error){if(error instanceof TypeError) denied++;}");
    for (policy, own, limited) in [
        (None, Owner, None),
        (Some(Policy::Origin), Owner, None),
        (Some(Policy::SameOrigin), Owner, None),
        (Some(Policy::NoReferrer), Null, Some(Null)),
    ] {
        doc.response_referrer_policy = policy;
        inspect(&mut page, &mut doc, &mut forms, r#"
            denied=0;
            var body={method:'POST',body:'bytes',referrer:''};
            var request=new Request('/own',{ ...body, mode:'same-origin' });
            fetch(request);
            if(!request.bodyUsed) throw 'body not taken';
            fetch('/own-put',{ ...body, mode:'same-origin', method:'PUT' });
            fetch('/explicit',{ ...body, mode:'same-origin', referrerPolicy:'no-referrer' });
            fetch('/cors',{ ...body, mode:'cors' });
            fetch('/limited',{ ...body, mode:'no-cors' }).catch(reject);
        "#);
        let sent: Vec<_> = std::iter::from_fn(|| page.take_native_request())
            .map(|request| (request.target.path.clone(), request.origin_header)).collect();
        let mut expected = vec![("/own".to_owned(), own), ("/own-put".to_owned(), own),
            ("/explicit".to_owned(), Null), ("/cors".to_owned(), Owner)];
        expected.extend(limited.map(|origin| ("/limited".to_owned(), origin)));
        assert_eq!(sent, expected, "{policy:?}");
        inspect(&mut page, &mut doc, &mut forms, &format!("if(denied!=={}) throw denied;", usize::from(limited.is_none())));
    }
}

#[test]
fn window_fetch_selects_native_origin_from_mode_and_keeps_authority() {
    use crate::http::ScriptOriginHeader;

    let (mut page, mut doc, mut forms) = fixture(r#"
        var rejected = 0;
        function reject(error){if(error instanceof TypeError) rejected++;}
        var basic={method:'POST',body:'bytes',referrerPolicy:'no-referrer',credentials:'omit',
            headers:{'Origin':'http://spoof.test','X-Private':'kept in request guard'}};
        fetch('/own',{ ...basic, mode:'same-origin' });
        fetch('/limited',{ ...basic, mode:'no-cors' });
        fetch('/cors',{ ...basic, mode:'cors' });
        fetch('/basic', {mode:'no-cors',referrer:''});
        fetch('http://other.test/invalid',{ ...basic, mode:'no-cors',referrerPolicy:'',referrer:'' }).catch(reject);
        fetch('/put',{ ...basic, mode:'no-cors', method:'PUT' }).catch(reject);
    "#);
    for (path, origin, author_header) in [
        ("/own", ScriptOriginHeader::Null, true),
        ("/limited", ScriptOriginHeader::Null, false),
        ("/cors", ScriptOriginHeader::Owner, true),
        ("/basic", ScriptOriginHeader::Owner, false),
    ] {
        let request = page.take_native_request().unwrap();
        assert_eq!(request.target.path, path);
        assert_eq!(request.origin_header, origin);
        assert!(request.origin.same_origin(&request.target));
        assert_eq!(request.outgoing.headers.iter().any(|(name, _)| name == "x-private"), author_header);
        assert!(!request.outgoing.headers.iter().any(|(name, _)| name == "origin"));
    }
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(rejected!==2) throw 'lost policy guard';");
}

#[test]
fn window_fetch_blob_input_admits_exact_bytes_with_guarded_content_type() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var rejected = 0, source = new Uint8Array([4, 5, 0, 255, 6]);
        var blob = new Blob([new DataView(source.buffer, 1, 3)],{type:'  APPLICATION/OCTET-STREAM  '});
        source[1] = 99;
        blob.toString = function(){throw 'Blob conversion fallback';};
        var options = {method:'POST',body:blob,credentials:'omit',referrerPolicy:'no-referrer'};
        fetch('/own',{...options,mode:'same-origin'});
        fetch('http://other.test/limited',{...options,mode:'no-cors'});
        fetch('/override',{...options,mode:'same-origin',headers:{'Content-Type':'text/plain'}});
        fetch('/get',{...options,method:'GET',body:new Blob()}).catch(function(e){
            if(e instanceof TypeError) rejected++;
        });
    "#);
    for (path, media_type) in [
        ("/own", Some("application/octet-stream")),
        ("/limited", None),
        ("/override", Some("text/plain")),
    ] {
        let request = page.take_native_request().unwrap();
        assert_eq!(request.target.path, path);
        assert_eq!(request.outgoing.body, [5, 0, 255]);
        assert_eq!(request.outgoing.headers.iter().find(|(name, _)| name == "content-type")
            .map(|(_, value)| value.as_str()), media_type);
    }
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(rejected!==1) throw 'missing GET refusal';");
}

#[test]
fn window_fetch_admits_buffered_cors_with_guarded_credentials() {
    use crate::http::{ScriptCredentials, ScriptMethod, ScriptOriginHeader};

    let (mut page, mut doc, mut forms) = fixture(r#"
        var rejected = 0;
        function reject(error){if(error instanceof TypeError) rejected++;}
        var url = 'http://other.test/';
        var options = {mode:'cors', credentials:'omit', referrerPolicy:'no-referrer'};
        fetch(url + 'get',options);
        fetch(url + 'head',{...options,method:'HEAD'});
        fetch(url + 'same',{...options,mode:'same-origin'}).catch(reject);
        fetch(url + 'send',{...options,method:'POST',body:'copied'});
        fetch(url + 'patch',{...options,method:'PATCH',body:'changed',credentials:'same-origin'});
        fetch(url + 'credentialed',{...options,credentials:'include'});
        fetch(url + 'no-cors-unsuppressed',{mode:'no-cors',credentials:'include'}).catch(reject);
        fetch(url + 'default-credentials',{mode:'cors',referrer:''});
        fetch(url + 'unsuppressed',{mode:'cors',credentials:'omit'}).catch(reject);
    "#);
    for (path, method, credentials, body) in [
        ("/get", ScriptMethod::Get, ScriptCredentials::Omit, ""),
        ("/head", ScriptMethod::Head, ScriptCredentials::Omit, ""),
        ("/send", ScriptMethod::Post, ScriptCredentials::Omit, "copied"),
        ("/patch", ScriptMethod::Patch, ScriptCredentials::SameOrigin, "changed"),
        ("/credentialed", ScriptMethod::Get, ScriptCredentials::Include, ""),
        ("/default-credentials", ScriptMethod::Get, ScriptCredentials::SameOrigin, ""),
    ] {
        let request = page.take_native_request().unwrap();
        assert_eq!(request.target.path, path);
        assert_eq!(request.outgoing.method, method);
        assert_eq!(request.target_scope, network::TargetScope::Cors);
        assert_eq!(request.credentials, credentials);
        assert_eq!(request.outgoing.body, body.as_bytes());
        assert_eq!(request.origin_header, ScriptOriginHeader::Owner);
        assert!(!request.origin.same_origin(&request.target));
    }
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(rejected!==3) throw 'lost cross-origin admission guard';");
}

#[test]
fn window_fetch_admits_foreign_no_cors_with_guarded_headers_and_origin() {
    use crate::http::{ScriptCredentials, ScriptMethod, ScriptOriginHeader};

    let (mut page, _, _) = fixture(r#"
        fetch('http://other.test/upload',{
            mode:'no-cors', credentials:'include', method:'POST', body:'original',
            referrerPolicy:'no-referrer', headers:{'Accept':'text/plain','X-Private':'dropped'}
        });
    "#);
    let request = page.take_native_request().unwrap();
    assert_eq!(request.target.path, "/upload");
    assert_eq!(request.target_scope, network::TargetScope::NoCors);
    assert_eq!(request.outgoing.method, ScriptMethod::Post);
    assert_eq!(request.credentials, ScriptCredentials::Include);
    assert_eq!(request.origin_header, ScriptOriginHeader::Null);
    assert_eq!(request.outgoing.body, b"original");
    assert!(request.outgoing.headers.iter().any(|(name, _)| name == "accept"));
    assert!(!request.outgoing.headers.iter().any(|(name, _)| name == "x-private"));
    assert!(page.take_native_request().is_none());
}

#[test]
fn window_fetch_cancels_all_requests_using_the_same_signal() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var controller = new AbortController(), exact = 0, reason = {};
        var options = {method:'HEAD',referrer:'',signal:controller.signal};
        fetch('/first',options).catch(function(error){if(error===reason) exact++;});
        fetch('/second',options).catch(function(error){if(error===reason) exact++;});
        controller.abort(reason);
    "#);
    assert!(!page.has_native_script_requests());
    for path in ["/first", "/second"] {
        let request = page.take_native_request().unwrap();
        assert_eq!(request.target.path, path);
        assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire));
    }
    inspect(&mut page, &mut doc, &mut forms, "if(exact!==2) throw exact;");
}

fn live_delivery(
    page: &Page,
    request: &Arc<network::Request>,
    body: &[u8],
    stage: u8,
) -> Completion {
    use crate::http::script_request::ScriptResponseKind;

    let opaque = request.target_scope == network::TargetScope::NoCors;
    let response = crate::http::Response {
        document_timing: None,
        url: request.target.clone(),
        redirected: false,
        fragment: None,
        status: if opaque { crate::http::OPAQUE_STATUS } else { 200 },
        status_text: if opaque { String::new() } else { "OK".into() },
        encoded_body_bytes: body.len(),
        protocol: Some("HTTP/1.1"),
        request_is_post: false,
        cookie_same_site: true,
        headers: if opaque { Vec::new() } else { vec![("content-type".into(), "text/plain".into())] },
        body: body.to_vec(),
        events: Vec::new(),
    };
    let (reply, charge) = network::Reply::finish(
        response, if opaque { ScriptResponseKind::Opaque } else { ScriptResponseKind::Basic }, None, None,
        page.state.xhr.used.clone(), page.state.limits.capacity.script_storage_bytes).unwrap();
    let delivery = match stage {
        0 => Delivery::Headers(reply, charge),
        1 => Delivery::Body(reply, charge),
        _ => Delivery::Finished(Ok(reply), Some(charge)),
    };
    Completion { epoch: 1, request: request.clone(), delivery }
}

#[test]
fn window_fetch_opaque_headers_retain_native_abort_ownership_until_finish() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var controller = new AbortController(), reason = {}, settled = 0, rejected = 0;
        var options = {mode:'no-cors',referrer:'',signal:controller.signal};
        function check(response) {
            if(response.type!=='opaque' || response.status!==0 || response.body!==null ||
               response.url!=='' || response.redirected) throw 'invalid opaque response';
            settled++;
        }
        fetch('http://other.test/first',options).then(check);
        fetch('http://other.test/finished',options).then(check);
        fetch('http://other.test/waiting',options).catch(function(error){if(error===reason) rejected++;});
    "#);
    let first = page.take_native_request().unwrap();
    let finished = page.take_native_request().unwrap();
    let waiting = page.take_native_request().unwrap();
    for (request, stage) in [(&first, 0), (&finished, 0), (&finished, 2)] {
        let delivery = live_delivery(&page, request, &[], stage);
        assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0);
    }
    inspect(&mut page, &mut doc, &mut forms, "if(settled!==2) throw 'missing opaque responses'; controller.abort(reason);");
    let acquire = std::sync::atomic::Ordering::Acquire;
    assert!(first.cancel.load(acquire) && waiting.cancel.load(acquire));
    assert!(!finished.cancel.load(acquire));
    assert!(!page.has_native_script_requests());
    let late = live_delivery(&page, &first, &[], 2);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, late).errors, 0);
    inspect(&mut page, &mut doc, &mut forms, "if(settled!==2 || rejected!==1) throw 'invalid abort settlement';");
}

#[test]
fn window_fetch_live_body_resolves_headers_first_and_delivers_independent_branches() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var stages = [], reader;
        fetch('/live', {referrerPolicy:'no-referrer'}).then(function(response) {
            if(response.body===null || response.bodyUsed) throw 'invalid initial body';
            stages.push('head');
            response.clone().text().then(function(text){stages.push(text);});
            reader=response.body.getReader();
            reader.read().then(function(first){
                if(first.done || first.value.length!==2) throw 'invalid first read';
                stages.push(first.value[0]);
                reader.read().then(function(next){
                    if(next.done || next.value.length!==1) throw 'invalid tail';
                    stages.push(next.value[0]);
                    reader.read().then(function(end){if(end.done) stages.push('end');});
                });
            });
        });
    "#);
    let request = page.take_native_request().unwrap();
    for (stage, prefix, expected) in [
        (0, &b""[..], "head"),
        (1, &b"ab"[..], "head,97"),
        (2, &b"abc"[..], "head,97,abc,99,end"),
    ] {
        let delivery = live_delivery(&page, &request, prefix, stage);
        let result = page.complete_native_request(&mut doc, &mut forms, delivery);
        assert_eq!(result.errors, 0, "{}", page.report());
        inspect(&mut page, &mut doc, &mut forms,
            &format!("if(stages.join(',')!=='{expected}') throw stages.join(',');"));
    }
    assert!(!page.has_native_script_requests());
}

#[test]
fn window_fetch_live_byob_keeps_fifo_and_claims_terminal_reads_before_reentry() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var steps=[], stream, reader;
        fetch('/live-into',{referrerPolicy:'no-referrer'}).then(function(response){
            response.clone().text().then(function(text){if(text!=='abcde')throw text;steps.push('clone');});
            stream=response.body;
            reader=stream.getReader({mode:'byob'});
            reader.closed.then(function(){steps.push('closed');});
            var input=new ArrayBuffer(6);
            reader.read(new Uint16Array(input,2,2),{min:2}).then(function(result){
                if(result.done||result.value.length!==2||result.value.byteOffset!==2||
                   new Uint8Array(result.value.buffer).join()!=='0,0,97,98,99,100') throw 'first';
                steps.push('first');
            });
            reader.read(new Uint8Array(1)).then(function(result){
                if(result.done||result.value[0]!==101)throw 'tail';
                steps.push('tail');
            });
            reader.read(new DataView(new ArrayBuffer(4),1,2)).then(function(result){
                if(!result.done||!(result.value instanceof DataView)||result.value.byteLength!==0||
                   result.value.byteOffset!==1)throw 'queued EOF';
                steps.push('eof');
            });
            if(!input.detached||!response.bodyUsed)throw 'admission';
            steps.push('headers');
        });
    "#);
    let request = page.take_native_request().unwrap();
    for (stage, prefix, expected) in [(0, &b""[..], "headers"), (1, &b"ab"[..], "headers"), (1, &b"abcd"[..], "headers,first")] {
        let delivery = live_delivery(&page, &request, prefix, stage);
        assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0, "{}", page.report());
        inspect(&mut page, &mut doc, &mut forms,
            &format!("if(steps.join()!=='{expected}')throw steps.join();"));
    }
    inspect(&mut page, &mut doc, &mut forms, r#"
        Object.defineProperty(Object.prototype,'then',{configurable:true,get:function(){
            if(stream.locked && this.value instanceof Uint8Array && this.value[0]===101) {
                reader.releaseLock();
                steps.push('released');
            }
        }});
    "#);
    let final_delivery = live_delivery(&page, &request, b"abcde", 2);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, final_delivery).errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, r#"
        delete Object.prototype.then;
        if(stream.locked || steps.join()!=='headers,first,released,clone,closed,tail,eof')throw steps.join();
    "#);
    assert!(!page.has_native_script_requests());
}

#[test]
fn window_fetch_live_byob_alignment_error_is_branch_local() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var hits=0, response, reader, error;
        fetch('/misaligned',{referrerPolicy:'no-referrer'}).then(function(value){
            response=value;
            response.clone().text().then(function(text){if(text!=='abc')throw text;hits++;});
            reader=response.body.getReader({mode:'byob'});
            reader.closed.catch(function(reason){if(!(reason instanceof TypeError))throw reason;error=reason;hits++;});
            reader.read(new Uint16Array(2),{min:2}).catch(function(reason){if(error!==reason)throw reason;hits++;});
        });
    "#);
    let request = page.take_native_request().unwrap();
    for (stage, prefix) in [(0, &b""[..]), (2, &b"abc"[..])] {
        let delivery = live_delivery(&page, &request, prefix, stage);
        assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(hits!==3 || !response.bodyUsed)throw hits;
        reader.releaseLock();
        var fallback=response.body.getReader();
        fallback.read().catch(function(reason){if(reason!==error)throw reason;hits++;});
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(hits!==4)throw hits;");
}

#[test]
fn window_fetch_live_byob_release_cancel_abort_and_retirement_leave_no_stale_reads() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var cancelled, retiring, aborter=new AbortController(), abortReason={}, hits=[];
        var frame=document.createElement('iframe');
        frame.hidden=true;
        document.body.appendChild(frame);
        var child=frame.contentWindow;
        var ChildByob=child.ReadableStreamBYOBReader, ChildPromise=child.Promise, ChildObject=child.Object;
        fetch('/cancel',{referrerPolicy:'no-referrer'}).then(function(response){
            var dropped=response.body.getReader({mode:'byob'});
            dropped.read(new Uint8Array(2),{min:2}).catch(function(e){if(!(e instanceof TypeError))throw e;hits.push('released');});
            dropped.releaseLock();
            cancelled=new ChildByob(response.body);
            var pending=cancelled.read(new Uint8Array(3),{min:3});
            if(!(pending instanceof ChildPromise))throw 'pending BYOB Promise realm';
            pending.then(function(result){
                if(!result.done||result.value!==undefined||
                   Object.getPrototypeOf(result)!==ChildObject.prototype)throw 'cancelled read result';
                hits.push('cancelled');
            });
        });
        fetch('/abort',{referrerPolicy:'no-referrer',signal:aborter.signal}).then(function(response){
            var reader=response.body.getReader({mode:'byob'});
            reader.read(new Uint8Array(2)).catch(function(e){if(e!==abortReason)throw e;hits.push('aborted');});
        });
        fetch('/retire',{referrerPolicy:'no-referrer'}).then(function(response){
            retiring=response.body.getReader({mode:'byob'});
            function stale(){hits.push('stale');}
            retiring.read(new Uint8Array(2)).then(stale,stale);
        });
    "#);
    let cancel = page.take_native_request().unwrap();
    let abort = page.take_native_request().unwrap();
    let retire = page.take_native_request().unwrap();
    for request in [&cancel, &abort, &retire] {
        let headers = live_delivery(&page, request, &[], 0);
        assert_eq!(page.complete_native_request(&mut doc, &mut forms, headers).errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms,
        "ReadableStreamBYOBReader.prototype.cancel.call(cancelled); aborter.abort(abortReason);");
    page.retire_closed_document(&mut doc, &mut forms);
    for request in [&cancel, &abort, &retire] {
        assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire));
        let late = live_delivery(&page, request, b"late", 2);
        assert_eq!(page.complete_native_request(&mut doc, &mut forms, late).errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms, "if(hits.join()!=='released,cancelled,aborted')throw hits.join();");
}

#[test]
fn window_fetch_live_blob_finishes_on_the_network_task_with_exact_bytes() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var phases=[], stored, originalBlob=Blob;
        fetch('/live-blob',{referrerPolicy:'no-referrer'}).then(function(response) {
            phases.push('headers');
            var promise=response.blob();
            if(!(promise instanceof Promise)||!response.bodyUsed||!response.body.locked) throw 'body admission';
            promise.then(function(blob){
                if(!(blob instanceof originalBlob)||blob.type!=='text/plain'||blob.size!==3) throw 'native metadata';
                stored=blob;
                phases.push('blob');
            });
            response.blob().catch(function(error){if(error instanceof TypeError)phases.push('locked');});
        });
    "#);
    let request = page.take_native_request().unwrap();
    for (stage, bytes, expected) in [
        (0, &b""[..], "headers,locked"),
        (1, &b"\xff\x00"[..], "headers,locked"),
        (2, &b"\xff\x00\x01"[..], "headers,locked,blob"),
    ] {
        let delivery = live_delivery(&page, &request, bytes, stage);
        let result = page.complete_native_request(&mut doc, &mut forms, delivery);
        assert_eq!(result.errors, 0, "{}", page.report());
        inspect(&mut page, &mut doc, &mut forms,
            &format!("if(phases.join(',')!=='{expected}') throw phases.join(',');"));
    }
    inspect(&mut page, &mut doc, &mut forms, r#"
        new Response(stored).bytes().then(function(bytes){
            if(bytes[0]===255&&bytes[1]===0&&bytes[2]===1)phases.push('exact');
        });
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(phases[3]!=='exact') throw 'incorrect Blob bytes';");
    assert!(!page.has_native_script_requests());
}

#[test]
fn window_fetch_live_blob_preserves_abort_reason_and_ignores_late_delivery() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var exposures=0, rejected=0, reason={kind:'exact'}, controller=new AbortController();
        fetch('/abort-blob',{referrerPolicy:'no-referrer',signal:controller.signal}).then(function(response){
            response.blob().then(function(){exposures++;},function(error){if(error===reason)rejected++;});
        });
    "#);
    let request = page.take_native_request().unwrap();
    let delivery = live_delivery(&page, &request, &[], 0);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0);
    inspect(&mut page, &mut doc, &mut forms, "controller.abort(reason);");
    let late = live_delivery(&page, &request, b"late", 2);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, late).errors, 0);
    inspect(&mut page, &mut doc, &mut forms, "if(exposures||rejected!==1)throw 'Blob lifetime or abort identity';");
    assert!(!page.has_native_script_requests());
}

#[test]
fn window_fetch_live_async_iterator_preserves_abort_reason_and_retires_its_reader() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var response, iterator, failure, done, bodies=0;
        var controller=new AbortController(), reason={exact:'abort'};
        fetch('/iterator', {referrerPolicy:'no-referrer',signal:controller.signal}).then(function(value) {
            response=value;
            iterator=response.body.values();
            iterator.next().then(function(){bodies++;}, function(error){failure=error;});
            iterator.next().then(function(step){done=step.done;});
        });
    "#);
    let request = page.take_native_request().unwrap();
    let delivery = live_delivery(&page, &request, &[], 0);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0);
    inspect(&mut page, &mut doc, &mut forms,
        "if(!response.body.locked||failure||done||bodies)throw 'iterator did not wait for live source';");
    inspect(&mut page, &mut doc, &mut forms, "controller.abort(reason);");
    inspect(&mut page, &mut doc, &mut forms,
        "if(response.body.locked||failure!==reason||!done||bodies)throw 'abort reason or retirement';");
    let late = live_delivery(&page, &request, b"late", 2);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, late).errors, 0);
    assert!(!page.has_native_script_requests());
}

#[test]
fn window_fetch_live_async_iterator_queues_return_during_sibling_read_settlement() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var response, iterator, reads=0, first, last, lockedAtReturn;
        fetch('/iterator', {referrerPolicy:'no-referrer'}).then(function(value) {
            response=value;
            var a=response.clone().body.getReader(), b=response.clone().body.getReader();
            iterator=response.body.values();
            Object.defineProperty(Object.prototype,'then',{configurable:true,get:function(){
                if(!Object.prototype.hasOwnProperty.call(this,'done'))return undefined;
                if(++reads===1){
                    iterator.next().then(function(step){first=step;});
                }else if(reads===2){
                    iterator.return(17).then(function(step){last=step;});
                    lockedAtReturn=response.body.locked;
                }
                return undefined;
            }});
            a.read();
            b.read();
        });
    "#);
    let request = page.take_native_request().unwrap();
    let headers = live_delivery(&page, &request, &[], 0);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, headers).errors, 0);
    let data = live_delivery(&page, &request, b"x", 2);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, data).errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, r#"
        delete Object.prototype.then;
        if(reads!==4||!lockedAtReturn||!first||first.done||first.value[0]!==120||
           !last||!last.done||last.value!==17||response.body.locked)
            throw 'reentrant iterator return '+reads+':'+lockedAtReturn+':'+!!first+':'+!!last;
    "#);
}

#[test]
fn window_fetch_live_body_abort_rejects_body_without_rejecting_delivered_response() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var cameBack = false, discharged = false, aborted = false;
        var controller = new AbortController(), reason = {why:'exact'};
        fetch('/live', {referrerPolicy:'no-referrer',signal:controller.signal}).then(function(response) {
            cameBack = response.ok;
            var reader = response.body.getReader();
            reader.closed.catch(function(error){discharged = error===reason;});
            reader.read().catch(function(error){aborted = error===reason;});
        }, function(){throw 'fetch rejected after headers';});
    "#);
    let request = page.take_native_request().unwrap();
    let delivery = live_delivery(&page, &request, &[], 0);
    let result = page.complete_native_request(&mut doc, &mut forms, delivery);
    assert_eq!(result.errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, "if(!cameBack||discharged||aborted) throw 'invalid before abort';");
    inspect(&mut page, &mut doc, &mut forms, "controller.abort(reason);");
    inspect(&mut page, &mut doc, &mut forms, "if(!cameBack||!discharged||!aborted) throw 'missing exact body abort';");
    assert!(!page.has_native_script_requests());
    assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire));
    let late = live_delivery(&page, &request, b"late", 2);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, late).errors, 0);
}

#[test]
fn window_fetch_live_body_retains_transport_until_both_cancelled_branches_retire() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var first, second, events=[];
        fetch('/live', {referrerPolicy:'no-referrer'}).then(function(response) {
            first = response;
            second = response.clone();
            first.body.cancel('first').then(function(){events.push('first');});
        });
    "#);
    let request = page.take_native_request().unwrap();
    let delivery = live_delivery(&page, &request, &[], 0);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0, "{}", page.report());
    assert!(page.has_native_script_requests());
    assert!(!request.cancel.load(std::sync::atomic::Ordering::Acquire));
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(events.length || !first.bodyUsed || second.bodyUsed) throw 'invalid first cancellation';
        second.body.cancel('second').then(function(){events.push('second');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(events.join(',')!=='first,second') throw events.join(',');");
    assert!(!page.has_native_script_requests());
    assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire));
}

#[test]
fn window_fetch_live_body_release_rejects_old_reads_and_keeps_received_bytes() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var events=[];
        var frame=document.createElement('iframe');
        frame.hidden=true;
        document.body.appendChild(frame);
        var child=frame.contentWindow;
        var ChildReader=child.ReadableStreamDefaultReader, ChildPromise=child.Promise, ChildBytes=child.Uint8Array;
        fetch('/live', {referrerPolicy:'no-referrer'}).then(function(response){
            var old = new ReadableStreamDefaultReader(response.body);
            old.closed.catch(function(error){if(error instanceof TypeError) events.push('released');});
            old.read().catch(function(error){if(error instanceof TypeError) events.push('old');});
            old.releaseLock();
            var current = new ChildReader(response.body), pending=current.read();
            if(!(pending instanceof ChildPromise))throw 'live Promise realm';
            pending.then(function(chunk){
                if(!chunk.done && chunk.value instanceof ChildBytes && chunk.value[0]===97) events.push('bytes');
            });
        });
    "#);
    let request = page.take_native_request().unwrap();
    let delivery = live_delivery(&page, &request, &[], 0);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, "if(events.join(',')!=='released,old') throw events.join(',');");
    let delivery = live_delivery(&page, &request, b"a", 2);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, "if(events.join(',')!=='released,old,bytes') throw events.join(',');");
}

#[test]
fn window_fetch_live_body_retirement_drops_pending_reads_and_ignores_late_delivery() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var callbacks = 0;
        fetch('/live', {referrerPolicy:'no-referrer'}).then(function(response) {
            var reader = response.body.getReader();
            function stale(){ callbacks++; }
            reader.closed.then(stale, stale);
            reader.read().then(stale, stale);
        });
    "#);
    let request = page.take_native_request().unwrap();
    let headers = live_delivery(&page, &request, &[], 0);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, headers).errors, 0);
    assert!(page.has_native_script_requests());
    page.retire_closed_document(&mut doc, &mut forms);
    assert!(!page.has_native_script_requests());
    assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire));
    let late = live_delivery(&page, &request, b"late bytes", 2);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, late).errors, 0);
    inspect(&mut page, &mut doc, &mut forms, "if(callbacks) throw 'stale callback';");
}

#[test]
fn window_fetch_live_reader_closed_is_handled_before_and_after_error() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var early, current, handled=0, unhandled=0, response, reason={tag:'abort'};
        var controller = new AbortController();
        window.onunhandledrejection = function(){ unhandled++; };
        fetch('/live', {referrerPolicy:'no-referrer', signal:controller.signal}).then(function(value) {
            response=value;
            early=response.body.getReader();
            early.read().catch(function(error){ if(error===reason) handled++; });
        });
    "#);
    let request = page.take_native_request().unwrap();
    let headers = live_delivery(&page, &request, &[], 0);
    assert_eq!(page.complete_native_request(&mut doc, &mut forms, headers).errors, 0);
    inspect(&mut page, &mut doc, &mut forms, "controller.abort(reason);");
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(handled!==1 || unhandled!==0) throw 'early reader.closed was reported';
        early.releaseLock();
        current=response.body.getReader();
        if(!response.body.locked) throw 'failed stream reader not installed';
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(unhandled!==0) throw 'late reader.closed was reported';
        current.closed.catch(function(error){ if(error===reason) handled++; });
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(handled!==2) throw 'lost exact closed reason';");
}

#[test]
fn window_fetch_buffered_upload_owns_bytes_and_applies_body_headers() {
    use crate::http::ScriptMethod;

    let (mut page, mut doc, mut forms) = fixture(r#"
        var opts = {method:'POST', referrerPolicy:'no-referrer', credentials:'omit'};
        var upstream = new Request('/inherited', {method:'POST',
            body:new URLSearchParams('a=two+words'), referrerPolicy:'no-referrer', credentials:'omit'});
        var sibling = upstream.clone();
        var source = new Request(upstream);
        var stream = source.body;
        if(!upstream.body.locked) throw 'request proxy lock missing';
        fetch(source);
        if(!source.bodyUsed || stream.locked || upstream.body.locked || sibling.bodyUsed)
            throw 'upload did not finish its source branch';
        var result, eof;
        stream.getReader().read().then(function(value){eof=value.done;});
        sibling.text().then(function(value){result=value;});
        fetch('/text', { ...opts, body:'hello' });
        var view = new Uint8Array([9, 8, 7, 6]);
        fetch('/binary', { ...opts, method:'PUT', body:view.subarray(1,3),
            headers:{'Content-Type':'application/fetch-test','Origin':'https://ignored.test',
                     'Referer':'https://ignored.test','Cookie':'auth=ignored'} });
        view[1] = 0;
    "#);
    let expected = [
        ("/inherited", ScriptMethod::Post, &b"a=two+words"[..], "application/x-www-form-urlencoded;charset=UTF-8"),
        ("/text", ScriptMethod::Post, &b"hello"[..], "text/plain;charset=UTF-8"),
        ("/binary", ScriptMethod::Put, &[8, 7][..], "application/fetch-test"),
    ];
    for (path, method, bytes, content_type) in expected {
        let request = page.take_native_request().expect("admitted upload");
        assert_eq!(request.target.path, path);
        assert_eq!(request.outgoing.method, method);
        assert_eq!(request.outgoing.body, bytes);
        assert_eq!(request.outgoing.headers, [("content-type".into(), content_type.into())]);
    }
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms,
        "if(result!=='a=two+words' || !eof || !source.bodyUsed) throw 'clone or source EOF lost';");
}

#[test]
fn window_form_data_bodyinit_serializes_a_native_snapshot_in_request_response_and_fetch() {
    use crate::http::ScriptMethod;

    let (mut page, mut doc, mut forms) = fixture(r#"
        var calls=0, snapshots=[], form=new FormData();
        form.append('é"\rx\n','left\rright\nlast\r\n');
        form.append('k',new File([new Uint8Array([0,255,13,10,66])],'a"\rb\nz'));
        form.append('k',new File(['tail'],'photo.txt',{type:'TEXT/PLAIN'}));
        form.toString=function(){calls++;throw 'author toString';};
        form[Symbol.iterator]=function(){calls++;throw 'author iterator';};
        form.entries=function(){calls++;throw 'author entries';};
        var request=new Request('/buffered',{method:'POST',body:form});
        var response=new Response(form);
        var override=new Response(form,{headers:{'Content-Type':'application/custom'}});
        var requestType=request.headers.get('content-type'), responseType=response.headers.get('content-type');
        if(!requestType.startsWith('multipart/form-data; boundary=')||
           !responseType.startsWith('multipart/form-data; boundary=')||requestType===responseType||
           override.headers.get('content-type')!=='application/custom')
            throw 'multipart metadata';
        request.text().then(function(text){snapshots.push(text);});
        response.text().then(function(text){snapshots.push(text);});
        fetch('/multipart',{method:'POST',body:form,credentials:'omit',referrerPolicy:'no-referrer'});
        form.set('k','changed after snapshots');
        if(calls)throw 'author FormData methods called';
    "#);
    let upload = page.take_native_request().expect("admitted native multipart upload");
    assert_eq!(upload.target.path, "/multipart");
    assert_eq!(upload.outgoing.method, ScriptMethod::Post);
    assert_eq!(upload.outgoing.headers.len(), 1);
    let (name, value) = &upload.outgoing.headers[0];
    assert_eq!(name, "content-type");
    let boundary = value.strip_prefix("multipart/form-data; boundary=").unwrap();
    assert!((1..=70).contains(&boundary.len()));
    assert!(boundary.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let mut expected = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"é%22%0D%0Ax%0D%0A\"\r\n\r\n\
         left\r\nright\r\nlast\r\n\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"k\"; filename=\"a%22%0Db%0Az\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    ).into_bytes();
    expected.extend_from_slice(&[0, 255, 13, 10, 66]);
    expected.extend_from_slice(format!(
        "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"k\"; filename=\"photo.txt\"\r\n\
         Content-Type: text/plain\r\n\r\ntail\r\n--{boundary}--\r\n"
    ).as_bytes());
    assert_eq!(upload.outgoing.body, expected);
    assert!(page.take_native_request().is_none());

    inspect(&mut page, &mut doc, &mut forms, r#"
        if (calls || snapshots.length!==2) throw 'buffered multipart completion';
        for(var text of snapshots){
            if(!text.includes('name="k"; filename="photo.txt"')||text.includes('changed after snapshots'))
                throw 'live FormData leaked into snapshot';
        }
    "#);
}

#[test]
fn window_fetch_refused_buffered_upload_does_not_transfer_or_send() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var results=[];
        function record(name) {return function(error){results.push(name);};}
        var opts = {method:'POST',referrerPolicy:'no-referrer',body:'retained'};
        var cross = new Request('http://other.test/upload', {...opts,mode:'same-origin'});
        fetch(cross).catch(record('cross'));
        var abort = new AbortController();
        var onAbort = new Request('/aborted', { ...opts, signal:abort.signal });
        abort.abort('exact');
        fetch(onAbort).catch(function(error){if(error==='exact') results.push('abort');});
        if(cross.bodyUsed || cross.body.locked || onAbort.bodyUsed || onAbort.body.locked)
            throw 'refused body transferred';
        var locked = new Request('/locked', opts);
        locked.body.getReader();
        fetch(locked).catch(record('locked'));
        if(locked.bodyUsed || !locked.body.locked) throw 'existing lock changed';
    "#);
    assert!(!page.has_native_script_requests());
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms,
        "if(results.join(',')!=='cross,abort,locked') throw results.join(',');");
}

#[test]
fn fetch_body_read_buffered_request_and_response_follow_existing_microtasks() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var stages=[], bytes=new Uint8Array([255,0,1]);
        var upstream=new Request('/upload',{method:'POST',body:bytes});
        var request=new Request(upstream);
        var response=new Response('',{headers:{'content-type':'text/initial'}});
        var blank=new Request('/no-body',{headers:{'content-type':'text/empty'}});
        if(!upstream.body.locked) throw 'upstream proxy lock';
        request.blob().then(function(blob){
            if(blob.size!==3||blob.type!==''||Object.getPrototypeOf(blob)!==Blob.prototype) throw 'request Blob';
            stages.push('request');
            return new Response(blob).bytes();
        }).then(function(copy){
            if(copy[0]!==255||copy[1]!==0||copy[2]!==1) throw 'binary content';
            stages.push('bytes');
        });
        response.blob().then(function(blob){
            if(blob.size!==0||blob.type!=='text/final') throw 'empty non-null stream';
            stages.push('response');
        });
        response.headers.set('content-type','text/final');
        blank.blob().then(function(blob){
            if(blob.size!==0||blob.type!=='text/empty'||blank.bodyUsed) throw 'null request';
            stages.push('null');
        });
        request.blob().catch(function(error){
            if(!(error instanceof TypeError)) throw 'already used';
            stages.push('unusable');
        });
        if(!request.bodyUsed||!request.body.locked||!response.bodyUsed||!response.body.locked||
           upstream.body.locked||!upstream.bodyUsed) throw 'read admission or proxy release';
        Promise.resolve().then(function(){stages.push('microtask');});
    "#);
    let first = page.next_fetch_body_read().expect("first networking task");
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, first + 1).is_none());
    inspect(&mut page, &mut doc, &mut forms,
        "if(stages.join(',')!=='null,unusable,microtask') throw stages.join(',');");
    assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, first).unwrap().errors, 0, "{}", page.report());
    let second = page.next_fetch_body_read().expect("second networking task");
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, first).is_none());
    inspect(&mut page, &mut doc, &mut forms,
        "if(stages.join(',')!=='null,unusable,microtask,request,bytes') throw stages.join(',');");
    assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, second).unwrap().errors, 0, "{}", page.report());
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms,
        "if(stages.join(',')!=='null,unusable,microtask,request,bytes,response') throw stages.join(',');");
}

#[test]
fn fetch_formdata_buffered_request_and_response_share_exact_networking_order() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var stages=[], mime='application/x-www-form-urlencoded';
        var headers={'Content-Type':mime};
        var request=new Request('/form',{method:'POST',headers:headers,
            body:'?tag=first&x=a+b&bare&&x=b%2Bc&broken=%C3%28&=empty&bad=%zz&sep=a=b'});
        var response=new Response(new Uint8Array([239,187,191,107,61,255]),{headers:headers});
        var copy=response.clone();
        request.formData().then(function(data){
            if(!(data instanceof FormData)||Array.from(data.keys()).join(',')!=='?tag,x,bare,x,broken,,bad,sep'||
               data.get('?tag')!=='first'||data.getAll('x').join('/')!=='a b/b+c'||
               data.get('broken')!=='\uFFFD('||data.get('bare')!==''||data.get('')!=='empty'||
               data.get('bad')!=='%zz'||data.get('sep')!=='a=b')throw 'byte decoding';
            stages.push('request');
        });
        response.formData().then(function(data){
            if(data.get('\uFEFFk')!=='\uFFFD'||data.has('k'))throw 'BOM or invalid UTF-8';
            stages.push('response');
        });
        response.formData().catch(function(error){
            if(!(error instanceof TypeError))throw error;
            stages.push('used');
        });
        if(!request.bodyUsed||!request.body.locked||!response.bodyUsed||!response.body.locked||
           copy.bodyUsed)throw 'body ownership';
        Promise.resolve().then(function(){stages.push('microtask');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(stages.join(',')!=='used,microtask')throw stages.join(',');");
    for expected in ["used,microtask,request", "used,microtask,request,response"] {
        let ticket = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
        inspect(&mut page, &mut doc, &mut forms, &format!("if(stages.join(',')!=='{expected}')throw stages.join(',');"));
    }
    assert!(page.next_fetch_body_read().is_none());
}

#[test]
fn fetch_multipart_formdata_preserves_order_native_file_metadata_and_raw_bytes() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var headers={'Content-Type':'multipart/form-data; boundary="a b"'};
        var raw='\r\npreface\r\n--a b\t\r\n' +
          'cOntent-Disposition: FORM-DATA (a(b\\)c)); NAME="k"; ignored="x"\r\n' +
          'X(Extension): valid\r\n\t continuation\r\nContent-Transfer-Encoding: base64\r\n\r\n' +
          '\uFEFFYWJj\r\n' +
          '--a b\r\nContent-Disposition: form-data;\r\n\tname="k"; filename="disk\\\\a%20+b"; filename*=ignored\r\n' +
          'Content-Type: Text/X-Mixed;\r\n Label="A B"\t\r\n\r\n' +
          'Z\u0000\r\n\r\n' +
          '--a b\r\nContent-Disposition: form-data; name=""; filename=""\r\n\r\n\r\n' +
          '--a b\r\nContent-Disposition: form-data; name=bad; filename=e\r\nContent-Type: bad type\r\n\r\n\r\n' +
          '--a b\r\nContent-Disposition: form-data; name=opaque\r\nContent-Type: multipart/mixed; boundary=y\r\n\r\n' +
          '--y--\r\n--a b-- \r\nepilogue --a b';
        var input=new TextEncoder().encode(raw), NativeFile=File, NativeFormData=FormData, events=[];
        for(var i=0;i<input.length;i++)if(input[i]===90)input[i]=255;
        var response=new Response(input,{headers:headers});
        var request=new Request('/test',{method:'POST',body:'--a b--',headers:headers});
        var authorReads=0;
        Object.defineProperty(response.headers,'get',{get(){authorReads++;throw 'Headers.get';}});
        File=function(){throw 'author File';};
        FormData=function(){throw 'author FormData';};
        response.formData().then(function(data){
            if(!(data instanceof NativeFormData)||Array.from(data.keys()).join('|')!=='k|k||bad|opaque'||
               data.get('k')!=='\uFEFFYWJj'||data.get('opaque')!=='--y--'||authorReads)throw 'text and order';
            var file=data.getAll('k')[1], empty=data.get('');
            if(!(file instanceof NativeFile)||!(file instanceof Blob)||file.name!=='disk\\a%20+b'||
               file.size!==4||file.type!=='text/x-mixed; label="a b"'||!Number.isFinite(file.lastModified))
                throw 'native File and its original metadata';
            if(!(empty instanceof NativeFile)||empty.name!==''||empty.size!==0||empty.type!=='text/plain'||
               data.get('bad').type!=='')throw 'missing or invalid media type';
            var slice=file.slice(0,1,'application/octet-stream');
            if(slice.size!==1||slice.type!=='application/octet-stream'||slice instanceof NativeFile)
                throw 'genuine native backing';
            events.push('response');
            new Response(file).bytes().then(function(bytes){
                if(bytes.length!==4||bytes[0]!==255||bytes[1]!==0||bytes[2]!==13||bytes[3]!==10)
                    throw 'raw File backing';
                events.push('file');
            });
        });
        request.formData().then(function(data){
            if(!(data instanceof NativeFormData)||Array.from(data).length)throw 'zero-part container';
            events.push('request');
        });
        if(!request.bodyUsed||!request.body.locked||!response.bodyUsed||!response.body.locked)throw 'own the body';
        Promise.resolve().then(function(){events.push('microtask');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(events.join(',')!=='microtask')throw events.join(',');");
    for expected in ["microtask,response,file", "microtask,response,file,request"] {
        let ticket = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
        inspect(&mut page, &mut doc, &mut forms, &format!("if(events.join(',')!=='{expected}')throw events.join(',');"));
    }
    assert!(page.next_fetch_body_read().is_none());
}

#[test]
fn fetch_multipart_formdata_rejects_malformed_later_parts_and_keeps_the_body_used() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var headers={'Content-Type':'multipart/form-data; boundary=X'}, rejected=0;
        var first='--X\r\nContent-Disposition: form-data; name=first; filename=x\r\n\r\nbytes\r\n--X\r\n';
        var end='\r\n\r\nlast\r\n--X--';
        var faults=[
          'Content-Disposition: form-data; name=one; NAME=two',
          'Content-Disposition: form-data; filename=x',
          'Content-Disposition: inline; name=x',
          'Content-Disposition: form-data; name=x; filename=one; FILENAME=two',
          'Content-Disposition: form-data; name=x; filename*="open',
          'Content-Disposition: form-data; name=x\r\nContent-Disposition: form-data; name=x',
          'Content-Disposition: form-data; name=x\r\nContent-Type: text/plain\r\nContent-type: text/plain',
          'Content-Disposition: form-data; name=x\r\nX-Bad: ignored\u007f',
          ' Content-Disposition: form-data; name=x',
          'Content-Disposition: form-data; name=x\nX-Bad: line',
          'Content-Disposition: form-data; n(comment)ame=x',
          'Content-Disposition: form-data; name=x;'
        ];
        for(var bad of faults){
            var response=new Response(first+bad+end,{headers:headers});
            response.formData().then(function(){throw 'partial entries escaped';},function(error){
                if(!(error instanceof TypeError))throw error;
                rejected++;
            });
            if(!response.bodyUsed||!response.body.locked)throw 'invalid metadata changed body ownership';
        }
    "#);
    for _ in 0..12 {
        let ticket = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(rejected!==faults.length)throw rejected;");
}

#[test]
fn fetch_body_read_cancelled_ticket_cannot_deliver_replacement_or_retired_body() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var callbacks=0;
        function delivered(){callbacks++;}
        var formType={'Content-Type':'application/x-www-form-urlencoded'};
        new Response('name=cancelled',{headers:formType}).formData().then(delivered, delivered);
    "#);
    let cancelled = page.next_fetch_body_read().unwrap();
    page.clear_host_requests();
    assert!(page.next_fetch_body_read().is_none());

    inspect(&mut page, &mut doc, &mut forms,
        "new Response('survives stale ticket').blob().then(delivered, delivered);");
    let current = page.next_fetch_body_read().unwrap();
    assert_ne!(current, cancelled);
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, cancelled).is_none());
    assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, current).unwrap().errors, 0);
    inspect(&mut page, &mut doc, &mut forms,
        "if(callbacks!==1) throw callbacks; new Response('name=retired',{headers:formType}).formData().then(delivered, delivered);");
    let retired = page.next_fetch_body_read().unwrap();
    page.retire_closed_document(&mut doc, &mut forms);
    assert!(page.next_fetch_body_read().is_none());
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, retired).is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(callbacks!==1) throw 'retired body callback';");
}

#[test]
fn window_fetch_body_read_post_terminal_result_and_failure_wait_for_networking() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var closed, failed, stages=[], reason={origin:'exact'};
        var controller=new AbortController();
        fetch('/closed',{referrerPolicy:'no-referrer'}).then(function(response){closed=response;});
        fetch('/failed',{referrerPolicy:'no-referrer',signal:controller.signal}).then(function(response){failed=response;});
    "#);
    let closed = page.take_native_request().unwrap();
    let failed = page.take_native_request().unwrap();
    for delivery in [live_delivery(&page, &closed, &[], 0), live_delivery(&page, &failed, &[], 0),
        live_delivery(&page, &closed, &[255, 0, 1], 2)]
    {
        assert_eq!(page.complete_native_request(&mut doc, &mut forms, delivery).errors, 0);
    }
    inspect(&mut page, &mut doc, &mut forms, r#"
        controller.abort(reason);
        closed.blob().then(function(blob){
            if(blob.type!=='text/plain'||blob.size!==3) throw 'closed result';
            return new Response(blob).bytes();
        }).then(function(bytes){
            if(bytes[0]!==255||bytes[1]!==0||bytes[2]!==1) throw 'closed binary';
            stages.push('closed');
        });
        failed.blob().catch(function(error){
            if(error!==reason) throw 'failed read lost exact abort identity';
            stages.push('failed');
        });
        if(!closed.bodyUsed||!closed.body.locked||!failed.bodyUsed||!failed.body.locked)
            throw 'terminal reads were not admitted';
        Promise.resolve().then(function(){stages.push('microtask');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(stages.join(',')!=='microtask') throw stages.join(',');");
    for _ in 0..2 {
        let ticket = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms,
        "if(stages.join(',')!=='microtask,closed,failed') throw stages.join(',');");
}

#[test]
fn window_fetch_uses_default_referrer_policy_for_secure_document_reads() {
    let (mut page, mut doc, mut forms) = fixture_at("https://fetch.test/document?private=1", "");
    assert!(doc.response_referrer_policy.is_none());
    assert!(doc.meta_referrer_policy.is_none());
    inspect(&mut page, &mut doc, &mut forms, r#"
        var denied = 0;
        function reject(error) { if (error instanceof TypeError) denied++; }
        fetch('/default-local');
        fetch('https://foreign.test/default-cors');
        fetch('https://foreign.test/default-opaque', {mode:'no-cors'});
        fetch('https://foreign.test/blocked-same-origin', {mode:'same-origin'}).catch(reject);
    "#);
    for (path, scope) in [
        ("/default-local", network::TargetScope::Cors),
        ("/default-cors", network::TargetScope::Cors),
        ("/default-opaque", network::TargetScope::NoCors),
    ] {
        let request = page.take_native_request().expect("default policy should admit the read");
        assert_eq!(request.target.path, path);
        assert_eq!(request.target_scope, scope);
    }
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if (denied !== 1) throw 'same-origin authority changed';");
}

#[test]
fn window_fetch_referrer_inherits_committed_suppression_for_read_modes() {
    use crate::http::script_referrer::Policy;
    let (mut page, mut doc, mut forms) = fixture("");
    doc.response_referrer_policy = Some(Policy::NoReferrer);
    inspect(&mut page, &mut doc, &mut forms, r#"
        var denied=0;
        function reject(error) { if(error instanceof TypeError) denied++; }
        var request=new Request('/default-read');
        if (request.referrerPolicy!=='') throw 'changed reflected policy';
        fetch(request);
        fetch('/same-origin-head', {mode:'same-origin',method:'HEAD'});
        fetch('http://foreign.test/cors');
        fetch('http://foreign.test/opaque', {mode:'no-cors', method:'HEAD'});
        fetch('http://foreign.test/forbidden', {mode:'same-origin'}).catch(reject);
        fetch('/write', {method:'POST'}).catch(reject);
    "#);
    let read = page.take_native_request().expect("admitted default-mode local read");
    assert_eq!(read.target.path, "/default-read");
    let head = page.take_native_request().expect("admitted same-origin HEAD");
    assert_eq!(head.target.path, "/same-origin-head");
    let cors = page.take_native_request().expect("admitted cross-origin CORS GET");
    assert_eq!(cors.target.path, "/cors");
    assert_eq!(cors.target_scope, network::TargetScope::Cors);
    assert_eq!(cors.credentials, crate::http::ScriptCredentials::SameOrigin);
    let opaque = page.take_native_request().expect("admitted cross-origin no-CORS HEAD");
    assert_eq!(opaque.target.path, "/opaque");
    assert_eq!(opaque.target_scope, network::TargetScope::NoCors);
    assert_eq!(opaque.outgoing.method, crate::http::ScriptMethod::Head);
    let write = page.take_native_request().expect("admitted same-origin POST without a referrer");
    assert_eq!(write.target.path, "/write");
    assert_eq!(write.origin_header, crate::http::ScriptOriginHeader::Owner);
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(denied!==1) throw 'incorrect admission: '+denied;");
    for policy in [None, Some(Policy::Origin), Some(Policy::UnsafeUrl)] {
        doc.response_referrer_policy = policy;
        inspect(&mut page, &mut doc, &mut forms, r#"
            denied=0;
            fetch('/without-supported-policy').catch(reject);
            fetch('http://foreign.test/without-supported-policy').catch(reject);
        "#);
        assert!(page.take_native_request().is_none());
        inspect(&mut page, &mut doc, &mut forms, "if(denied!==2) throw 'unsupported policy admitted';");
    }
}

#[test]
fn window_fetch_referrer_limits_inherited_disclosure_from_http_to_same_origin_mode_reads() {
    use crate::http::script_referrer::Policy;
    let (mut page, mut doc, mut forms) = fixture("");
    doc.response_referrer_policy = Some(Policy::Origin);
    inspect(&mut page, &mut doc, &mut forms, r#"
        var denied = 0;
        function reject(error) { if (error instanceof TypeError) denied++; }
        var request = new Request('/origin', {mode:'same-origin', method:'HEAD'});
        fetch(request);
        if (request.referrerPolicy !== '') throw 'inherited policy became explicit';
        fetch('/cors').catch(reject);
        fetch('/no-cors', {mode:'no-cors'}).catch(reject);
        fetch('http://foreign.test/read', {mode:'same-origin'}).catch(reject);
        fetch('/write', {mode:'same-origin', method:'POST'}).catch(reject);
        fetch('/explicit-omission', {mode:'same-origin', referrerPolicy:'no-referrer'});
    "#);
    doc.response_referrer_policy = None;
    inspect(&mut page, &mut doc, &mut forms,
        "fetch('/no-document-policy', {mode:'same-origin'}).catch(reject);");
    let requests: Vec<_> = std::iter::from_fn(|| page.take_native_request())
        .map(|request| (request.target.path.clone(), request.outgoing.method.clone())).collect();
    assert_eq!(requests, [
        ("/origin".to_owned(), crate::http::ScriptMethod::Head),
        ("/write".to_owned(), crate::http::ScriptMethod::Post),
        ("/explicit-omission".to_owned(), crate::http::ScriptMethod::Get),
    ]);
    inspect(&mut page, &mut doc, &mut forms, "if (denied !== 4) throw 'wrong request refusals';");
}

#[test]
fn window_fetch_referrer_admits_cors_and_no_cors_reads_from_the_secure_document() {
    use crate::http::script_referrer::Policy;
    let (mut page, mut doc, mut forms) = fixture_at("https://fetch.test/document?private=1", "");
    doc.response_referrer_policy = Some(Policy::Origin);
    inspect(&mut page, &mut doc, &mut forms, r#"
        var rejected = 0;
        function reject(error) { if (error instanceof TypeError) rejected++; }
        fetch('https://foreign.test/response');
        fetch('https://foreign.test/other-source', {referrer:'/other'}).catch(reject);
        fetch('https://foreign.test/opaque', {mode:'no-cors'});
        fetch('http://localhost/insecure').catch(reject);
        fetch('https://foreign.test/strict-scope', {mode:'same-origin'}).catch(reject);
        var meta = document.createElement('meta');
        meta.name = 'referrer';
        meta.content = 'strict-origin';
        document.body.appendChild(meta);
        fetch('https://foreign.test/meta', {method:'HEAD'});
        meta.content = 'unsafe-url';
        fetch('https://foreign.test/wide');
        meta.content = 'no-referrer';
        fetch('https://foreign.test/omit');
    "#);
    use crate::http::ScriptMethod::{Get, Head};
    use network::TargetScope::{Cors, NoCors};
    for (path, method, scope) in [
        ("/response", Get, Cors), ("/opaque", Get, NoCors), ("/meta", Head, Cors),
        ("/wide", Get, Cors), ("/omit", Get, Cors),
    ] {
        let request = page.take_native_request().unwrap();
        assert_eq!(request.target.path, path);
        assert_eq!(request.target_scope, scope);
        assert_eq!(request.outgoing.method, method);
    }
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if (rejected !== 3) throw rejected;");
}

#[test]
fn window_fetch_referrer_copies_explicit_policy_for_one_document_and_rejects_stale_owners() {
    let (mut page, mut doc, mut forms) = fixture_at("https://fetch.test/document?private=1", "");
    page.state.history.document = 17;
    inspect(&mut page, &mut doc, &mut forms, r#"
        var denied = 0;
        function reject(error) { if (error instanceof TypeError) denied++; }
        var request = new Request('https://foreign.test/copied', {
            referrer:'/selected?value=1#hidden', referrerPolicy:'unsafe-url'
        });
        var clone = request.clone();
        if (clone.referrerPolicy !== 'unsafe-url') throw 'wrong clone policy';
        fetch(clone);
        fetch(new Request(request));
        fetch('https://foreign.test/direct', {mode:'no-cors', method:'HEAD', referrerPolicy:'origin'});
        fetch(request, {credentials:'omit'});
        fetch(new Request(request, {referrerPolicy:''}));
        fetch('http://localhost/downgrade', {referrerPolicy:'unsafe-url'}).catch(reject);
    "#);
    for path in ["/copied", "/copied", "/direct", "/copied", "/copied"] {
        assert_eq!(page.take_native_request().unwrap().target.path, path);
    }
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if (denied !== 1) throw denied;");

    page.state.history.document = 18;
    inspect(&mut page, &mut doc, &mut forms, "fetch(request).catch(reject);");
    assert!(page.take_native_request().is_none());
    page.state.history.document = 17;
    let changed = crate::navigation::address("https://different.test/document",
        &crate::navigation::Location::home()).unwrap();
    page.set_location(&changed);
    inspect(&mut page, &mut doc, &mut forms, "fetch(clone).catch(reject);");
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if (denied !== 3) throw denied;");
}

#[test]
fn window_fetch_referrer_tracks_connected_meta_writes_and_removal() {
    let (mut page, mut doc, mut forms) = fixture("");
    inspect(&mut page, &mut doc, &mut forms, r#"
        var refused = 0;
        function reject(error) { if (error instanceof TypeError) refused++; }
        var meta = document.createElement('meta');
        meta.name = 'ReFeRrEr';
        meta.setAttribute('content', 'NeVeR');
        fetch('/detached').catch(reject);
        document.body.appendChild(meta);
        fetch('/connected');
        meta.content = 'always';
        fetch('/relaxed').catch(reject);
        meta.content = ' no-referrer';
        fetch('/invalid').catch(reject);
        meta.getAttributeNode('content').value = 'no-referrer';
        fetch('/attr-value');
        meta.removeAttribute('name');
        fetch('/name-removed');
    "#);
    assert_eq!(doc.meta_referrer_policy.map(crate::html::MetaReferrerPolicy::policy),
        Some(crate::http::script_referrer::Policy::NoReferrer));
    let paths: Vec<_> = std::iter::from_fn(|| page.take_native_request())
        .map(|request| request.target.path.clone()).collect();
    assert_eq!(paths, ["/connected", "/attr-value", "/name-removed"]);
    inspect(&mut page, &mut doc, &mut forms, "if (refused !== 3) throw refused;");
}

#[test]
fn window_fetch_referrer_applies_committed_meta_subtrees_in_insertion_order() {
    let (mut page, mut doc, mut forms) = fixture("");
    inspect(&mut page, &mut doc, &mut forms, r#"
        var refused = 0;
        function reject(error) { if (error instanceof TypeError) refused++; }
        function policy(content) {
            var meta = document.createElement('meta');
            meta.name = 'referrer';
            meta.content = content;
            return meta;
        }
        var first = policy('never'), last = policy('always'), batch = document.createDocumentFragment();
        batch.appendChild(first);
        batch.appendChild(last);
        fetch('/before-batch').catch(reject);
        document.body.appendChild(batch);
        fetch('/after-batch').catch(reject);
        var watch = new MutationObserver(function () {});
        watch.observe(document.body, {childList: true});
        var before = first.previousSibling;
        document.body.insertBefore(first, first);
        var records = watch.takeRecords();
        watch.disconnect();
        if (records.length !== 2 || records[0].target !== document.body ||
            records[1].target !== document.body || records[0].removedNodes.length !== 1 ||
            records[0].removedNodes[0] !== first || records[0].addedNodes.length !== 0 ||
            records[1].removedNodes.length !== 0 || records[1].addedNodes.length !== 1 ||
            records[1].addedNodes[0] !== first || records[0].previousSibling !== before ||
            records[1].previousSibling !== before || records[0].nextSibling !== last ||
            records[1].nextSibling !== last || first.nextSibling !== last)
            throw 'self-insertion records';
        fetch('/self-inserted');
        last.content = 'always';
        fetch('/reset').catch(reject);
        document.body.replaceChild(first, first);
        fetch('/reinserted');
        document.body.removeChild(first);
        fetch('/removed');
        var bad = policy('always');
        bad.httpEquiv = 'content-security-policy';
    "#);
    let denied = page.console_eval(&mut doc, &mut forms, "document.body.appendChild(bad);");
    assert_eq!(denied.errors, 1, "{}", page.report());
    assert!(page.report().contains("metadata requires document processing"));
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (bad.isConnected) throw 'pragma moved';
        fetch('/after-refusal');
    "#);
    assert_eq!(doc.meta_referrer_policy.map(crate::html::MetaReferrerPolicy::policy),
        Some(crate::http::script_referrer::Policy::NoReferrer));
    let paths: Vec<_> = std::iter::from_fn(|| page.take_native_request())
        .map(|request| request.target.path.clone()).collect();
    assert_eq!(paths, ["/self-inserted", "/reinserted", "/removed", "/after-refusal"]);
    inspect(&mut page, &mut doc, &mut forms, "if (refused !== 3) throw refused;");
}

#[test]
fn window_fetch_referrer_admits_only_the_supported_owned_source() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var denied=0;
        function reject(error) { if(error instanceof TypeError) denied++; }
        fetch('/owned', {mode:'same-origin',method:'HEAD',referrerPolicy:'origin'});
        fetch('/explicit', {mode:'same-origin',referrer:'/selected?q=1#ignored',
            referrerPolicy:'same-origin',headers:{Referer:'http://foreign.test/spoof'}});
        fetch('/unsupported-scope', {mode:'cors',referrerPolicy:'unsafe-url'}).catch(reject);
        fetch('/unsupported-verb', {mode:'same-origin',method:'POST',referrerPolicy:'origin'}).catch(reject);
        fetch('/missing-policy', {mode:'same-origin'}).catch(reject);
        var client = new Request('/client-fallback', {mode:'same-origin',
            referrer:'http://foreign.test/private',referrerPolicy:'unsafe-url'});
        if (client.referrer !== 'about:client') throw 'foreign source must use client';
        fetch(client);
        fetch('/malformed-source', {mode:'same-origin',referrer:'http://',
            referrerPolicy:'unsafe-url'}).catch(reject);
    "#);
    let owned = page.take_native_request().expect("owned Window referrer");
    assert_eq!(owned.target.path, "/owned");
    assert_eq!(owned.origin.path, "/document");
    assert_eq!(owned.outgoing.method, crate::http::ScriptMethod::Head);
    let explicit = page.take_native_request().expect("explicit same-origin referrer");
    assert_eq!(explicit.target.path, "/explicit");
    assert!(explicit.outgoing.headers.is_empty());
    let fallback = page.take_native_request().expect("fallback to the owned Window referrer");
    assert_eq!(fallback.target.path, "/client-fallback");
    assert!(page.take_native_request().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(denied!==4) throw 'incorrect admission: '+denied;");
}
