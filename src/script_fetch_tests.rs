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
        fetch('/ordinary-get', {referrerPolicy:'no-referrer'}).catch(reject);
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
