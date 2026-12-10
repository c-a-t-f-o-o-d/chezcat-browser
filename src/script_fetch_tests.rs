use super::*;

fn fixture(source: &str) -> (Page, Document, Forms) {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    let location = crate::navigation::address(
        "http://fetch.test/document",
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
fn window_fetch_admission_abort_and_late_completion_stay_with_the_owner() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var signalOwner = new AbortController(), reason = {source:'caller'}, seen = [];
        var request = new Request('/resource', {method:'HEAD',mode:'same-origin',
            referrerPolicy:'no-referrer',credentials:'omit',signal:signalOwner.signal});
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
        fetch('http://other.test/foreign', {method:'HEAD',referrerPolicy:'no-referrer'}).catch(reject);
        fetch('/unsupported-method', {method:'POST',referrerPolicy:'no-referrer'}).catch(reject);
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
fn window_fetch_refuses_inherited_post_without_disturbing_its_body() {
    let (mut page, mut doc, mut forms) = fixture(r#"
        var original = new Request('/preserved', {method:'POST',body:'kept'});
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
    let response = crate::http::Response {
        document_timing: None,
        url: request.target.clone(),
        redirected: false,
        fragment: None,
        status: 200,
        status_text: "OK".into(),
        encoded_body_bytes: body.len(),
        protocol: Some("HTTP/1.1"),
        request_is_post: false,
        cookie_same_site: true,
        headers: vec![("content-type".into(), "text/plain".into())],
        body: body.to_vec(),
        events: Vec::new(),
    };
    let (reply, charge) = network::Reply::finish(response, None, None,
        page.state.xhr.used.clone(), page.state.limits.capacity.script_storage_bytes).unwrap();
    let delivery = match stage {
        0 => Delivery::Headers(reply, charge),
        1 => Delivery::Body(reply, charge),
        _ => Delivery::Finished(Ok(reply), Some(charge)),
    };
    Completion { epoch: 1, request: request.clone(), delivery }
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
        fetch('/live', {referrerPolicy:'no-referrer'}).then(function(response){
            var old = response.body.getReader();
            old.closed.catch(function(error){if(error instanceof TypeError) events.push('released');});
            old.read().catch(function(error){if(error instanceof TypeError) events.push('old');});
            old.releaseLock();
            var current = response.body.getReader();
            current.read().then(function(chunk){
                if(!chunk.done && chunk.value[0]===97) events.push('bytes');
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
