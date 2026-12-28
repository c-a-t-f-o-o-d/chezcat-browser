//! Offline checks for document requests initiated by Location.
use super::*;

const SOURCE: &str = "https://source.test/start";
const TARGET: &str = "https://next.test:443/visit?q=1#part";

fn location(address: &str) -> Location {
    navigation::address(address, &Location::home()).unwrap()
}

fn script_options(source: &str) -> LoadOptions {
    let origin = location(source).url.map(|url| url.origin());
    LoadOptions {
        script_origin: origin.clone(),
        cookie_origin: origin,
        ..LoadOptions::default()
    }
}

#[test]
fn location_pins_the_destination_but_retains_the_initiator() {
    let options = script_options(SOURCE);
    let target = location(TARGET);
    let get = http::Request::Get;
    assert_eq!(
        options.script_document_pin(&target, &get).unwrap(),
        (target.url.as_ref().map(crate::url::HttpUrl::origin), true)
    );
    assert_eq!(options.cookie_origin, location(SOURCE).url.map(|url| url.origin()));
    assert_eq!(
        options
            .script_document_pin(&location("https://source.test/next"), &get)
            .unwrap(),
        (location(SOURCE).url.map(|url| url.origin()), false)
    );
    assert_eq!(
        LoadOptions::default()
            .script_document_pin(&target, &get)
            .unwrap(),
        (None, false)
    );
    for cookie_origin in [
        None,
        target.url.clone(),
        // One site, and another origin.
        location("https://www.source.test/stale").url,
    ] {
        let mismatched = LoadOptions {
            cookie_origin: cookie_origin.map(|url| url.origin()),
            ..options.clone()
        };
        assert!(mismatched.script_document_pin(&target, &get).is_err());
    }
    assert!(options
        .script_document_pin(&Location::home(), &get)
        .is_err());
}

#[test]
fn forms_cannot_use_cross_origin_location_permission() {
    let mut options = script_options(SOURCE);
    let target = location(TARGET);
    let post = http::Request::FormPost {
        body: b"field=value".to_vec(),
        origin: location(SOURCE).url,
        encoding: http::FormPostEncoding::UrlEncoded,
    };
    assert!(options.script_document_pin(&target, &post).is_err());
    // Even an unrestricted form-action policy distinguishes a GET form from Location.
    options.form_policy = Some(Arc::new(csp::PolicySet::new(&location(SOURCE))));
    for request in [http::Request::Get, post] {
        assert!(options.script_document_pin(&target, &request).is_err());
        assert_eq!(
            options
                .script_document_pin(&location("https://source.test/form"), &request)
                .unwrap(),
            (location(SOURCE).url.map(|url| url.origin()), false)
        );
    }
}

#[test]
fn cross_origin_location_requires_https_and_a_nonlocal_dns_target_on_port_443() {
    let get = http::Request::Get;
    assert!(script_options("http://source.test/start")
        .script_document_pin(&location(TARGET), &get)
        .is_err());
    let options = script_options(SOURCE);
    for address in [
        "http://next.test:443/",
        "https://source.test:8443/",
        "https://next.test:80/",
        "https://intranet/",
        "https://co.uk/",
        "https://localhost/",
        "https://app.LOCALHOST./",
        "https://printer.local/",
        "https://server.internal/",
        "https://router.home.arpa/",
        "https://127.0.0.1/",
        "https://192.168.1.1/",
        "https://[::1]/",
        "https://[::ffff:127.0.0.1]/",
        "https://8.8.8.8/",
    ] {
        assert!(
            options
                .script_document_pin(&location(address), &get)
                .is_err(),
            "{address}"
        );
    }
}

#[test]
fn eligible_location_is_still_blocked_by_request_rules_before_dns() {
    let mut options = script_options(SOURCE);
    options.blocking = Arc::new(crate::blocking::Policy::new(&crate::blocking::Config {
        enabled: true,
        builtins: false,
        rules: vec!["host:next.test".into()],
    }));
    let error = load_with_options(
        &location(TARGET),
        &Arc::new(AtomicBool::new(false)),
        &|_| {},
        &trust::Store::unconfigured(),
        http::FetchMode::Normal,
        options,
    )
    .err()
    .expect("the destination rule must block this Location request");
    assert!(error.contains("Blocked by request rule"), "{error}");
}

#[test]
fn location_pool_refuses_redirect_hops_outside_the_selected_origin() {
    let get = http::Request::Get;
    let (pin, public_only) = script_options(SOURCE)
        .script_document_pin(&location(TARGET), &get)
        .unwrap();
    let trust = trust::Store::unconfigured();
    let cancel = Arc::new(AtomicBool::new(false));
    // Submit each candidate to the pool's per-hop guard directly. If a hop
    // passes the guard, cancel before connection checkout can perform DNS.
    let stop = |_: &crate::url::HttpUrl| {
        cancel.store(true, Ordering::Relaxed);
        Ok(())
    };
    let pool = http::Pool::new(&cancel, &trust)
        .with_document_origin(pin, public_only)
        .with_document_filter(&stop);
    for hop in [
        SOURCE,
        "https://third.test/",
        "https://next.test:8443/",
        "http://next.test/",
    ] {
        cancel.store(false, Ordering::Relaxed);
        let url = location(hop).url.unwrap();
        let error = pool
            .fetch_document(&url, &get, http::FetchMode::Normal)
            .unwrap_err();
        assert!(
            error.contains("Cross-origin script navigation"),
            "{hop} {error}"
        );
        let snapshot = pool.network_trace().snapshot();
        let row = snapshot.rows.last().unwrap();
        assert_eq!(row.url, url.display());
        assert_eq!(row.outcome, crate::network_trace::Outcome::Blocked);
        assert!(row.phases.is_empty());
    }
    cancel.store(false, Ordering::Relaxed);
    let allowed = location("https://next.test/other-path").url.unwrap();
    let error = pool
        .fetch_document(&allowed, &get, http::FetchMode::Normal)
        .unwrap_err();
    assert!(error.contains("cancelled"), "{error}");
}

#[test]
fn automatic_cross_origin_location_cannot_dispatch_attachment_downloads() {
    let attachment = Some("Attachment; filename=example.txt");
    assert!(document_attachment(attachment, true).is_err());
    assert!(document_attachment(attachment, false).unwrap());
    assert!(!document_attachment(Some("inline"), true).unwrap());
    assert!(!document_attachment(None, true).unwrap());
}
