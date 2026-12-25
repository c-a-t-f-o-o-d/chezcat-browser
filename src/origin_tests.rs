use super::*;

fn at(address: &str) -> Location {
    crate::navigation::address(address, &Location::home()).unwrap()
}

#[test]
fn origins_of_web_addresses_are_their_scheme_host_and_port() {
    let own = Origin::of(&at("https://example.test/one?two#three"));
    for (address, same, text) in [
        ("https://example.test/other", true, "https://example.test"),
        ("https://EXAMPLE.test:443/", true, "https://example.test"),
        ("http://example.test/one?two#three", false, "http://example.test"),
        ("http://example.test:443/", false, "http://example.test:443"),
        ("https://example.test:8443/", false, "https://example.test:8443"),
        ("https://www.example.test/", false, "https://www.example.test"),
        ("https://[2001:db8::1]:8443/", false, "https://[2001:db8::1]:8443"),
    ] {
        let location = at(address);
        let other = Origin::of(&location);
        assert_eq!(own == other, same, "{address}");
        assert_eq!(own.owns(location.url.as_ref().unwrap()), same, "{address}");
        assert!(other.owns(location.url.as_ref().unwrap()) && !other.is_opaque());
        assert_eq!(other.to_string(), text);
    }
}

#[test]
fn opaque_origins_have_one_text_and_equal_only_themselves() {
    let file = Location { url: None, path: Some("C:/pages/one.html".into()), root: Some("C:/pages".into()), fragment: None };
    let web = at("https://example.test/");
    let all = [Origin::of(&file), Origin::of(&file), Origin::of(&Location::home()), Origin::opaque()];
    for (index, origin) in all.iter().enumerate() {
        assert!(origin.is_opaque());
        assert_eq!(origin.to_string(), "null");
        assert!(!origin.owns(web.url.as_ref().unwrap()));
        assert_ne!(*origin, Origin::of(&web));
        for (other, value) in all.iter().enumerate() {
            assert_eq!(origin == value, index == other);
        }
        assert_eq!(*origin, origin.clone(), "an inherited origin is the same one");
    }
}

#[test]
fn a_sandbox_leaves_the_limits_of_a_server_and_none_of_its_rights() {
    let secure = at("https://example.test/one");
    let [own, sibling, plain] = ["https://example.test/two", "https://www.example.test/", "http://example.test/"]
        .map(|address| at(address).url.unwrap());
    let origin = Origin::sandboxed(&secure);
    assert!(origin.is_opaque() && origin.is_secure() && origin.came_from(&own));
    assert!(!origin.came_from(&sibling) && !origin.came_from(&plain));
    for url in [&own, &sibling, &plain] { assert!(!origin.owns(url) && !origin.same_site(url)); }
    assert_eq!(origin.to_string(), "null");
    assert_ne!(origin, Origin::of(&secure));
    assert_ne!(origin, Origin::sandboxed(&secure), "two loads do not trust each other");
    assert_eq!(origin, origin.clone());

    let kept = Origin::of(&secure);
    assert!(kept.is_secure() && kept.came_from(&own) && kept.same_site(&own) && kept.same_site(&sibling));
    assert!(!kept.same_site(&plain) && !kept.owns(&sibling));
    assert!(!Origin::of(&at("http://example.test/")).is_secure());
    let home = Origin::sandboxed(&Location::home());
    assert!(home.is_opaque() && !home.is_secure() && !home.came_from(&own));
}
