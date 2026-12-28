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

/// Runs in a second process of this program for the test below.
#[test]
fn second_process_makes_an_origin() {
    if std::env::var_os("CHEZCAT_TEST_OTHER_PAGE").is_none() { return; }
    let mut bytes = crate::wire::Output::new();
    crate::wire::Wire::write(&Origin::opaque(), &mut bytes);
    println!("origin:{:?};", bytes.to_vec());
}

#[test]
fn pages_of_two_processes_never_have_the_same_opaque_origin() {
    let made = || {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["url::origin::tests::second_process_makes_an_origin", "--exact", "--no-capture", "--test-threads=1"])
            .env("CHEZCAT_TEST_OTHER_PAGE", "1").output().unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        let list = text.split_once("origin:[").and_then(|(_, rest)| rest.split_once("];")).expect(&text).0;
        let bytes: Vec<u8> = list.split(", ").map(|byte| byte.parse().unwrap()).collect();
        <Origin as crate::wire::Wire>::read(&mut crate::wire::Input::new(&bytes)).unwrap()
    };
    let (one, two) = (made(), made());
    // Both are the first of their process.
    let number = |origin: &Origin| match origin.0 { Kind::Opaque { id, .. } => id, Kind::Tuple(_) => panic!("{origin} is not opaque") };
    assert_eq!((number(&one), number(&two)), (1, 1));
    assert_ne!(one, two);
    let own = Origin(Kind::Opaque { maker: maker(), id: 1, server: None });
    assert!(own != one && own != two && one == one.clone());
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
