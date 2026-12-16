use super::*;
use std::time::Duration;

fn fields(value: &str) -> Vec<(String, String)> {
    vec![("Strict-Transport-Security".into(), value.into())]
}

#[test]
fn accepts_ordered_and_quoted_directives_without_trusting_unknown_text() {
    assert_eq!(
        parse_field("includeSubDomains; Max-Age=\"1\\2\"; extension=\"a;b\""),
        Some(Directive { max_age: "12".into(), include_subdomains: true })
    );
    assert_eq!(
        parse_field("max-age=0"),
        Some(Directive { max_age: "0".into(), include_subdomains: false })
    );
    assert_eq!(
        parse_field("MAX-AGE=18446744073709551615; unknown=token"),
        Some(Directive { max_age: u64::MAX.to_string(), include_subdomains: false })
    );
    assert_eq!(parse_field("max-age=000184467440737095516160000"),
        Some(Directive { max_age: "184467440737095516160000".into(), include_subdomains: false }));
}

#[test]
fn rejects_ambiguous_or_malformed_fields_as_a_whole() {
    for field in [
        "",
        "includeSubDomains",
        "max-age=-1",
        "max-age=1; max-AGE=2",
        "max-age=1; includeSubDomains=value",
        "max-age=1; extension=\"unterminated",
        "max-age=1; extension=\"bad\rvalue\"",
        "max-age=\"1 2\"",
        "max-age=1; ; extension=ok",
        "max-age=1; extension=two words",
    ] {
        assert_eq!(parse_field(field), None, "{field:?}");
    }
}

#[test]
fn host_matching_uses_labels_and_excludes_ip_literals() {
    assert_eq!(domain("EXAMPLE.test."), Some("example.test".into()));
    assert_eq!(domain("127.0.0.1"), None);
    assert_eq!(domain("::1"), None);
    assert_eq!(domain("example.test.."), None);
    assert!(governs("example.test", false, "example.test"));
    assert!(!governs("example.test", false, "a.example.test"));
    assert!(governs("example.test", true, "a.example.test"));
    assert!(!governs("example.test", true, "badexample.test"));
    assert!(!governs("example.test", true, "example.test.evil"));
}

#[test]
fn upgrades_transport_scheme_and_port_without_changing_request_target() {
    let plain = crate::url::parse("http://example.test/path?q=1").unwrap().0;
    let upgraded = upgrade(&plain);
    assert_eq!(upgraded.display(), "https://example.test/path?q=1");
    let custom = crate::url::parse("http://example.test:8080/path").unwrap().0;
    assert_eq!(upgrade(&custom).display(), "https://example.test:8080/path");
    let secure = crate::url::parse("https://example.test:8443/path").unwrap().0;
    assert_eq!(upgrade(&secure), secure);
}

#[test]
fn first_authenticated_field_controls_host_only_and_ancestor_lifetimes() {
    let store = Store::memory();
    let wall = UNIX_EPOCH + Duration::from_secs(1_000_000);
    let steady = Instant::now();
    let parent = crate::url::parse("https://example.test/").unwrap().0;
    let child = crate::url::parse("https://child.example.test/").unwrap().0;
    let plain_child = crate::url::parse("http://child.example.test/path").unwrap().0;
    assert!(!store.observe(&plain_child, &fields("max-age=10"), wall, steady).unwrap());
    assert_eq!(store.transport_url(&plain_child, wall, steady).unwrap(), plain_child);
    store.observe(&parent, &fields("max-age=10; includeSubDomains"), wall, steady).unwrap();
    store.observe(&child, &fields("max-age=4"), wall, steady).unwrap();
    assert!(store.transport_url(&plain_child, wall, steady).unwrap().secure);
    store.observe(&child, &fields("max-age=0"), wall, steady).unwrap();
    assert!(store.transport_url(&plain_child, wall, steady).unwrap().secure);
    let duplicate = vec![
        ("Strict-Transport-Security".into(), "max-age=0".into()),
        ("Strict-Transport-Security".into(), "max-age=100".into()),
    ];
    store.observe(&parent, &duplicate, wall, steady).unwrap();
    assert_eq!(store.transport_url(&plain_child, wall, steady).unwrap(), plain_child);
}

#[test]
fn steady_elapsed_and_forward_wall_clock_expire_without_backward_extension() {
    let store = Store::memory();
    let wall = UNIX_EPOCH + Duration::from_secs(1_000_000);
    let steady = Instant::now();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://example.test/").unwrap().0;
    store.observe(&secure, &fields("max-age=10"), wall, steady).unwrap();
    assert!(store.transport_url(&plain, wall - Duration::from_secs(20), steady + Duration::from_secs(9)).unwrap().secure);
    assert_eq!(store.transport_url(&plain, wall, steady + Duration::from_secs(10)).unwrap(), plain);
    store.observe(&secure, &fields("max-age=10"), wall, steady).unwrap();
    assert_eq!(store.transport_url(&plain, wall + Duration::from_secs(10), steady).unwrap(), plain);
}

#[test]
fn huge_finite_lifetime_keeps_decimal_precision_and_expires_at_boundary() {
    assert_eq!(decimal_add_u64("999999999999999999999999999999", 2),
        "1000000000000000000000000000001");
    assert_eq!(decimal_sub_u64("1000000000000000000000000000001", 2),
        Some("999999999999999999999999999999".into()));
    let store = Store::memory();
    let wall = UNIX_EPOCH + Duration::from_secs(1_000_000);
    let steady = Instant::now();
    let secure = crate::url::parse("https://example.test/").unwrap().0;
    let plain = crate::url::parse("http://example.test/").unwrap().0;
    let age = "999999999999999999999999999999";
    store.observe(&secure, &fields(&format!("max-age={age}")), wall, steady).unwrap();
    assert!(store.transport_url(&plain, wall + Duration::from_secs(1), steady + Duration::from_secs(1)).unwrap().secure);
    assert_eq!(decimal_sub_u64(age, 1), Some("999999999999999999999999999998".into()));
}
