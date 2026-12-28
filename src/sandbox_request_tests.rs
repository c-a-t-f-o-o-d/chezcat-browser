//! A sandbox takes the origin of a document. Its server then sees requests
//! of a stranger: https://html.spec.whatwg.org/multipage/browsers.html#sandboxing
use super::font_cors_tests::{field, has, Host};
use super::*;

const PICTURE: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\xff\0\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
const COOKIES: &str = "Set-Cookie: visit=1; Path=/\r\nSet-Cookie: strict=2; Path=/; SameSite=Strict\r\n";
const PAGE: &str = "<link rel=stylesheet href=/style><link rel=stylesheet href=/shared crossorigin>\
    <style>@font-face{font-family:Open;src:url(/open)}@font-face{font-family:Named;src:url(/named)}\
    @font-face{font-family:Closed;src:url(/closed)}</style>\
    <img src=/picture><img src=/moved><img src=/kept>\
    <p style='font-family:Open'>AV</p><p style='font-family:Named'>AV</p><p style='font-family:Closed'>AV</p>";

fn host() -> Host {
    let host = Host::new("127.0.0.1");
    host.text("/style", "text/css", "Set-Cookie: sheet=3; Path=/\r\n", "p { color: rgb(1, 2, 3) }");
    host.text("/shared", "text/css", "Access-Control-Allow-Origin: null\r\n", "p { margin: 0 }");
    let picture = "200 OK\r\nContent-Type: image/gif\r\n";
    host.put("/picture", format!("{picture}Set-Cookie: picture=4; Path=/\r\n"), PICTURE.into());
    host.redirect("/moved", "/picture-target", "");
    host.put("/picture-target", picture.into(), PICTURE.into());
    host.put("/kept", format!("{picture}Cross-Origin-Resource-Policy: same-origin\r\n"), PICTURE.into());
    host.font("/open", "Access-Control-Allow-Origin: *\r\n");
    host.font("/named", "Access-Control-Allow-Origin: null\r\n");
    host.font("/closed", "");
    host
}

const PATHS: [&str; 9] = ["/style", "/shared", "/picture", "/moved", "/picture-target", "/kept", "/open", "/named", "/closed"];

fn seen(host: &Host, path: &str) -> [Option<String>; 3] {
    let request = host.request(path);
    ["Origin", "Cookie", "Sec-Fetch-Site"].map(|name| field(&request, name).map(str::to_owned))
}

#[test]
fn a_page_in_a_sandbox_asks_its_server_as_a_stranger() {
    let host = host();
    let loaded = host.open(&format!("{COOKIES}Content-Security-Policy: sandbox\r\n"), PAGE);
    for path in PATHS {
        let cors = matches!(path, "/shared" | "/open" | "/named" | "/closed");
        let expected = [cors.then(|| "null".to_owned()), None, Some("cross-site".to_owned())];
        assert_eq!(seen(&host, path), expected, "{path}");
    }
    // Its own server still gives it what it gives to every page.
    assert_eq!(loaded.images.len(), 2, "{:?}", loaded.events);
    assert_eq!([has(&loaded, "Open"), has(&loaded, "Named"), has(&loaded, "Closed")], [true, true, false], "{:?}", loaded.events);
    assert!(loaded.events.iter().any(|event| event.contains("Cross-Origin-Resource-Policy same-origin blocked")), "{:?}", loaded.events);
}

#[test]
fn a_sandbox_that_allows_the_origin_changes_no_request() {
    for policy in ["", "Content-Security-Policy: sandbox allow-same-origin\r\n"] {
        let host = host();
        let loaded = host.open(&format!("{COOKIES}{policy}"), PAGE);
        for path in PATHS {
            let [origin, cookie, site] = seen(&host, path);
            assert_eq!((origin, site.as_deref()), (None, Some("same-origin")), "{policy}{path}");
            assert!(cookie.is_some_and(|cookie| cookie.contains("visit=1") && cookie.contains("strict=2")), "{policy}{path}");
        }
        assert_eq!(loaded.images.len(), 3, "{policy}{:?}", loaded.events);
        assert!(has(&loaded, "Open") && has(&loaded, "Named") && has(&loaded, "Closed"), "{policy}{:?}", loaded.events);
    }
}

/// Two of the policies of one document can have a sandbox. Each of them has
/// to allow the origin.
#[test]
fn every_sandbox_of_a_document_has_to_allow_its_origin() {
    let host = host();
    host.open(&format!("{COOKIES}Content-Security-Policy: sandbox allow-same-origin\r\nContent-Security-Policy: sandbox\r\n"), PAGE);
    assert_eq!(seen(&host, "/picture"), [None, None, Some("cross-site".into())]);
}

/// The user goes to the next page of the site and reloads it. The page does not ask for
/// itself, so its sandbox does not keep the cookies of the site from it.
#[test]
fn a_load_by_the_user_does_not_ask_for_the_page_in_the_sandbox() {
    let host = host();
    for path in ["/page", "/next"] {
        host.text(path, "text/html", &format!("{COOKIES}Content-Security-Policy: sandbox\r\n"), "<title>Kept</title><img src=/picture>");
    }
    let mut app = crate::app::App::new();
    for path in ["/page", "/next"] {
        app.open_address(&format!("{}{path}", host.origin));
        app.wait_for_load();
    }
    app.reload();
    app.wait_for_load();
    let pages: Vec<_> = ["/page", "/next"].iter().flat_map(|path| host.requests(path)).map(|request| field(&request, "Cookie").map(str::to_owned)).collect();
    let both = Some("visit=1; strict=2".to_owned());
    assert_eq!(pages, [None, both.clone(), both]);
    for request in host.requests("/picture") { assert_eq!(field(&request, "Cookie"), None, "{request}"); }
}

/// The policies of a page arrive after its address. Only then is it known
/// who asks for something on a network that is less public.
#[test]
fn local_networks_learn_the_origin_that_the_sandbox_left() {
    for (policy, opaque) in [("sandbox", true), ("sandbox allow-same-origin", false), ("default-src *", false)] {
        let host = host();
        host.text("/page", "text/html", &format!("Content-Security-Policy: {policy}\r\n"), "<title>Kept</title>");
        let network = crate::network_trace::Trace::default();
        network.set_local_network_owner(Arc::new(http::LocalNetworkAccess::default())).unwrap();
        let location = navigation::address(&format!("{}/page", host.origin), &Location::home()).unwrap();
        load_request_progressively(&location, &http::Request::Get, &Arc::new(AtomicBool::new(false)), &|_| {}, &crate::trust::Store::unconfigured(),
            http::FetchMode::Normal, LoadOptions::default(), network.clone(), Arc::default(), true, &mut |_| Ok(())).unwrap();
        let origin = network.document_access(false).unwrap().unwrap().origin;
        assert_eq!(origin.is_opaque(), opaque, "{policy}");
        assert!(origin.came_from(location.url.as_ref().unwrap()), "{policy}");
    }
}
