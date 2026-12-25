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
