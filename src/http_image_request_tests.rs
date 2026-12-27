use super::*;
use crate::http::stylesheet::tests::Site;

const PIXEL: &[u8] = b"P6\n1 1\n255\nabc";

fn marks(crossorigin: Option<&str>, policy: Policy) -> ImageMarks { ImageMarks { referrer: policy, ..ImageMarks::new(crossorigin, None, None) } }

fn field<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.lines().find_map(|line| line.split_once(": ").filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value))
}

/// The policies of a page of `page` that may show the images of `assets`.
fn policies(page: &Site, assets: &[&Site]) -> crate::csp::PolicySet {
    let location = crate::navigation::Location { url: Some(page.origin.clone()), path: None, root: None, fragment: None };
    let mut policy = crate::csp::PolicySet::new(&location);
    policy.add_header(&format!("img-src 'self' {}", assets.iter().map(|site| format!("localhost:{}", site.origin.port)).collect::<Vec<_>>().join(" ")));
    policy
}

/// Ask for an image of a page of `page`, with a cookie for the server of both.
fn ask(page: &Site, policy: &crate::csp::PolicySet, url: &HttpUrl, marks: ImageMarks) -> Result<Vec<u8>, String> {
    let (cancel, trust, cookies) = (AtomicBool::new(false), trust::Store::unconfigured(), Arc::new(crate::cookies::Session::default()));
    cookies.set_http(&page.origin, "kept=1; Path=/; SameSite=Strict").unwrap();
    let pool = Pool::new(&cancel, &trust).with_cookie_session(cookies, Some(page.origin.origin()));
    pool.fetch_image(url, 4096, &page.origin.origin(), FetchMode::Normal, "image", policy, 1, marks, Some(&page.origin)).map(|response| response.body)
}

/// The same for several images at once. A connection to the name `localhost`
/// can take seconds, because its first address is not served.
fn ask_all(page: &Site, policy: &crate::csp::PolicySet, wanted: &[(HttpUrl, ImageMarks)]) -> Vec<Result<Vec<u8>, String>> {
    std::thread::scope(|scope| {
        let asked: Vec<_> = wanted.iter().map(|(url, marks)| scope.spawn(move || ask(page, policy, url, *marks))).collect();
        asked.into_iter().map(|asked| asked.join().unwrap()).collect()
    })
}

#[test]
fn the_server_decides_about_an_image_with_crossorigin() {
    let (page, assets) = (Site::new("localhost"), Site::new("localhost"));
    let own = page.origin.origin().to_string();
    let policy = policies(&page, &[&assets]);
    let grants = [
        ("/exact", format!("Access-Control-Allow-Origin: {own}\r\n")),
        ("/any", "Access-Control-Allow-Origin: *\r\n".into()),
        ("/credentials", format!("Access-Control-Allow-Origin: {own}\r\nAccess-Control-Allow-Credentials: true\r\n")),
        ("/other", "Access-Control-Allow-Origin: http://other.test\r\n".into()),
        ("/twice", "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Origin: *\r\n".into()),
        ("/none", String::new()),
        // CORS replaces the policy for files that a page only displays.
        ("/corp", "Access-Control-Allow-Origin: *\r\nCross-Origin-Resource-Policy: same-origin\r\n".into()),
    ];
    for (path, headers) in &grants { assets.put(path, 200, headers, PIXEL); }
    for (mode, shown, cookie) in [("", &["/exact", "/any", "/credentials", "/corp"][..], None), ("use-credentials", &["/credentials"][..], Some("kept=1"))] {
        let wanted: Vec<_> = grants.iter().map(|(path, _)| (assets.url(path), marks(Some(mode), Policy::NoReferrer))).collect();
        for ((path, _), result) in grants.iter().zip(ask_all(&page, &policy, &wanted)) {
            assert_eq!(result.is_ok(), shown.contains(path), "{mode} {path}: {result:?}");
            assert!(result.is_ok() || result.unwrap_err().contains("CORS"), "{mode} {path}");
        }
        let requests = assets.take();
        assert_eq!(requests.len(), grants.len(), "{mode}");
        for request in requests {
            assert_eq!((field(&request, "Origin"), field(&request, "Cookie")), (Some(own.as_str()), cookie), "{mode} {request}");
        }
    }
    // The policy of the page is asked before the server is.
    let closed = policies(&page, &[]);
    assert!(ask(&page, &closed, &assets.url("/any"), marks(Some(""), Policy::NoReferrer)).unwrap_err().contains("Content Security Policy"));
    assert!(assets.take().is_empty());
    // An embedder policy accepts the grant.
    let mut strict = policies(&page, &[&assets]);
    strict.add_embedder_header("require-corp");
    assert_eq!(ask(&page, &strict, &assets.url("/any"), marks(Some(""), Policy::NoReferrer)).unwrap(), PIXEL);
}

#[test]
fn an_image_with_crossorigin_of_the_page_itself_needs_no_grant() {
    let (page, assets, mut closed) = (Site::new("127.0.0.1"), Site::new("localhost"), Site::new("localhost"));
    let policy = policies(&page, &[&assets]);
    page.put("/own", 200, "", PIXEL);
    page.jump("/away", &assets.url("/any"), "");
    assets.put("/any", 200, "Access-Control-Allow-Origin: *\r\n", PIXEL);
    page.jump("/refused", &assets.url("/none"), "");
    assets.put("/none", 200, "", PIXEL);
    page.jump("/closed", &closed.url("/any"), "");
    for mode in ["", "use-credentials"] {
        assert_eq!(ask(&page, &policy, &page.url("/own"), marks(Some(mode), Policy::NoReferrer)).unwrap(), PIXEL);
        let requests = page.take();
        assert_eq!((field(&requests[0], "Origin"), field(&requests[0], "Cookie")), (None, Some("kept=1")), "{mode}");
    }
    // A redirect to another server needs its grant, and that of the policy.
    let anonymous = marks(Some(""), Policy::NoReferrer);
    assert_eq!(ask(&page, &policy, &page.url("/away"), anonymous).unwrap(), PIXEL);
    assert_eq!(field(&assets.take()[0], "Origin"), Some(page.origin.origin().to_string().as_str()));
    assert!(ask(&page, &policy, &page.url("/refused"), anonymous).unwrap_err().contains("CORS"));
    assert!(ask(&page, &policy, &page.url("/closed"), anonymous).unwrap_err().contains("Content Security Policy"));
    assert_eq!(closed.finish(), 0);
    // Without the attribute such a redirect is refused as before.
    assert!(ask(&page, &policy, &page.url("/away"), marks(None, Policy::NoReferrer)).is_err());
}

#[test]
fn the_referrer_follows_the_policy_at_every_address() {
    let (page, assets) = (Site::new("127.0.0.1"), Site::new("localhost"));
    let policy = policies(&page, &[&assets]);
    page.put("/own", 200, "", PIXEL);
    page.jump("/again", &page.url("/own"), "");
    page.jump("/less", &page.url("/own"), "Referrer-Policy: origin\r\n");
    page.jump("/nothing", &page.url("/own"), "Referrer-Policy: no-referrer\r\n");
    assets.put("/any", 200, "Access-Control-Allow-Origin: *\r\n", PIXEL);
    let (full, origin) = (page.origin.display(), format!("{}/", page.origin.origin()));
    let (full, origin) = (Some(full.as_str()), Some(origin.as_str()));
    for (referrer, expected) in [
        (Policy::NoReferrer, None), (Policy::NoReferrerWhenDowngrade, full), (Policy::Origin, origin), (Policy::OriginWhenCrossOrigin, full),
        (Policy::SameOrigin, full), (Policy::StrictOrigin, origin), (Policy::StrictOriginWhenCrossOrigin, full), (Policy::UnsafeUrl, full),
    ] {
        for mode in [None, Some("")] {
            let marks = marks(mode, referrer);
            for (path, last) in [("/own", expected), ("/again", expected), ("/less", expected.and(origin)), ("/nothing", None)] {
                ask(&page, &policy, &page.url(path), marks).unwrap();
                let requests = page.take();
                assert_eq!(field(&requests[0], "Referer"), expected, "{referrer:?} {path}");
                assert_eq!(field(requests.last().unwrap(), "Referer"), last, "{referrer:?} {path}");
            }
        }
    }
    // An unsecured page tells other servers nothing.
    let wanted = [None, Some("")].map(|mode| (assets.url("/any"), marks(mode, Policy::UnsafeUrl)));
    assert!(ask_all(&page, &policy, &wanted).iter().all(Result::is_ok));
    assert_eq!(assets.take().iter().map(|request| field(request, "Referer")).collect::<Vec<_>>(), [None, None]);
    // Neither does a page in a sandbox tell its own.
    let mut sandboxed = policies(&page, &[]);
    sandboxed.add_header("sandbox allow-scripts");
    let location = crate::navigation::Location { url: Some(page.origin.clone()), path: None, root: None, fragment: None };
    let opaque = sandboxed.document_origin(&location).unwrap();
    let (cancel, trust) = (AtomicBool::new(false), trust::Store::unconfigured());
    let _ = Pool::new(&cancel, &trust).fetch_image(&page.url("/own"), 4096, &opaque, FetchMode::Normal, "image", &sandboxed, 1,
        marks(None, Policy::UnsafeUrl), Some(&page.origin));
    let requests = page.take();
    assert_eq!(requests.iter().map(|request| field(request, "Referer")).collect::<Vec<_>>(), [None]);
}

#[test]
fn the_attributes_come_before_the_policy_of_the_page() {
    let default = Policy::StrictOriginWhenCrossOrigin;
    for (attribute, page, expected) in [
        (None, None, default), (Some("origin"), None, Policy::Origin), (Some("ORIGIN"), Some(Policy::NoReferrer), Policy::Origin),
        (Some("no-referrer"), Some(Policy::UnsafeUrl), Policy::NoReferrer), (None, Some(Policy::SameOrigin), Policy::SameOrigin),
        (Some(""), Some(Policy::SameOrigin), Policy::SameOrigin), (Some("never"), None, default), (Some(" origin"), Some(Policy::NoReferrer), Policy::NoReferrer),
    ] {
        assert_eq!(ImageMarks::new(None, attribute, page).referrer, expected, "{attribute:?} {page:?}");
    }
    for (attribute, expected) in [(None, CorsSettingsMode::NoCors), (Some(""), CorsSettingsMode::Anonymous), (Some("x"), CorsSettingsMode::Anonymous),
        (Some("Use-Credentials"), CorsSettingsMode::UseCredentials)] {
        assert_eq!(ImageMarks::new(attribute, None, None).cors, expected, "{attribute:?}");
    }
}
