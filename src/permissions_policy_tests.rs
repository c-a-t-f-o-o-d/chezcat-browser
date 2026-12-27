use super::*;
use DefaultList::{All, SameOrigin};

fn run(f: impl FnOnce(&Features, &mut Budget<'_>)) {
    let mut b = Budget { bytes: 65536, depth: 3, work: 500000, stop: &mut || false };
    let features = Features::new(&[("geolocation", SameOrigin), ("fullscreen", SameOrigin),
        ("camera", All), ("microphone", All)], &mut b).unwrap();
    f(&features, &mut b);
}

fn site(name: &str) -> Origin {
    Origin::network(&format!("https://{name}")).unwrap()
}

fn frame<'a>(allow: &'a str, target: &'a Origin) -> Frame<'a> {
    Frame { iframe: true, allow: Some(allow), allow_fullscreen: false, declared: Some(target) }
}

#[test]
fn published_header_examples() {
    run(|features, b| {
        let owner = site("parent.test");
        for (line, expected) in [
            ("fullscreen=(), geolocation=()", [false, false, false, false]),
            (r#"geolocation=(self "https://example.com")"#, [true, true, false, false]),
            (r#"geolocation=(self "https://*.example.com")"#, [true, false, true, false]),
            (r#"geolocation=(self "https://example.com:*")"#, [true, true, false, true]),
            ("geolocation=*", [true; 4]),
        ] {
            let doc = Document::top(features, owner.clone(), Response {
                enforcement: &[line.as_bytes()], ..Response::default()
            }, b).unwrap();
            for (origin, result) in [owner.clone(), site("example.com"), site("a.example.com"),
                site("example.com:444")].iter().zip(expected) {
                assert_eq!(doc.enabled("geolocation", origin, b), Ok(result), "{line}");
            }
            assert_eq!(doc.enabled("unregistered", &owner, b), Ok(false));
        }
    });
}

#[test]
fn structured_values_and_duplicates() {
    run(|features, b| {
        let owner = site("parent.test");
        let policy = Declared::header(features, &[
            b"camera=(), microphone=(?1 2.5 :YQ==: unsupported);report-to=voice",
            br#"camera=("https://a.test" "https://a.test" self;p=42);report-to=a;report-to=b"#,
            br#"fullscreen=("bad value" * self);report-to="wrong", geolocation=123;report-to=no"#,
        ], &owner, b).unwrap();
        assert_eq!(policy.entries.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(),
            ["camera", "microphone", "fullscreen"]);
        let camera = policy.get("camera", b).unwrap().unwrap();
        assert_eq!(camera.expressions().collect::<Vec<_>>(), ["https://a.test"]);
        assert!(camera.matches(&owner, b).unwrap());
        assert_eq!(policy.endpoint("camera", b), Ok(Some("b")));
        assert_eq!(policy.endpoint("microphone", b), Ok(Some("voice")));
        assert_eq!(policy.endpoint("geolocation", b), Ok(None));
        assert_eq!(policy.endpoint("fullscreen", b), Ok(None));
        assert!(!policy.get("microphone", b).unwrap().unwrap().matches(&owner, b).unwrap());
        assert!(policy.get("fullscreen", b).unwrap().unwrap().matches(&Origin::Opaque(9), b).unwrap());
    });
}

#[test]
fn malformed_field_discards_dictionary() {
    run(|features, b| {
        let owner = site("a.test");
        for bad in [
            "\tcamera=()", "camera=(),", "camera=(), X=*", "camera=(), x=(self,self)", "camera=(), x=1234567890123456",
            "camera=(), x=1.2345", "camera=(), x=:x:", "camera=(), x=(*)x", "camera=(), x=?3",
            "camera=(), x=\"open", "camera=(), x=\"bad\\z\"", "camera=(), x=(self\t*)",
            "camera=(), x=((self))", "camera=(), x=*;=a", "camera=(), x=é", "camera=(), x=?0\r\n",
        ] {
            let result = Declared::header(features, &[bad.as_bytes()], &owner, b).unwrap();
            assert!(result.entries.is_empty() && result.endpoints.is_empty(), "{bad}");
        }
        let valid = Declared::header(features, &[br#"camera=(), x="a\"b";v=:YQ:, y=-2.3, z"#],
            &owner, b).unwrap();
        assert_eq!(valid.entries.len(), 1);
        assert!(Declared::header(features, &[b"camera=()", &[255]], &owner, b).unwrap().entries.is_empty());
    });
}

#[test]
fn sources_ports_paths_and_opaque_origins() {
    run(|features, b| {
        let doc = site("parent.test");
        for (value, yes, no) in [
            ("http:", "https://a.test", "ftp://a.test"),
            ("https://*.test", "https://a.test", "http://a.test"),
            ("https://a.test:444", "https://a.test:444", "https://a.test"),
            ("https://a.test/", "https://a.test", "https://xa.test"),
            ("a.test", "http://a.test", "https://a.test:8888"),
            ("ws:", "https://a.test", "ftp://a.test"),
        ] {
            let text = format!("camera=\"{value}\"");
            let p = Declared::header(features, &[text.as_bytes()], &doc, b).unwrap();
            let list = p.get("camera", b).unwrap().unwrap();
            assert!(list.matches(&Origin::network(yes).unwrap(), b).unwrap(), "{value}");
            assert!(!list.matches(&Origin::network(no).unwrap(), b).unwrap());
            assert!(!list.matches(&Origin::Opaque(1), b).unwrap());
        }
        let p = Declared::header(features, &[br#"camera="https://a.test/path", microphone="https://127.0.0.1""#], &doc, b).unwrap();
        assert!(!p.get("camera", b).unwrap().unwrap().matches(&site("a.test"), b).unwrap());
        assert!(!p.get("microphone", b).unwrap().unwrap().matches(&site("127.0.0.1"), b).unwrap());
        let p = Declared::header(features, &[b"camera=self, microphone=*"], &Origin::Opaque(1), b).unwrap();
        assert!(p.get("camera", b).unwrap().unwrap().matches(&Origin::Opaque(1), b).unwrap());
        assert!(!p.get("camera", b).unwrap().unwrap().matches(&Origin::Opaque(2), b).unwrap());
        assert!(p.get("microphone", b).unwrap().unwrap().matches(&Origin::Opaque(2), b).unwrap());
    });
}

#[test]
fn attribute_keywords_urls_and_fullscreen() {
    run(|features, b| {
        let owner = site("parent.test");
        let src = site("child.test");
        let mut attrs = frame(" ;unknown *; camera 'none'; camera *; fullscreen; \
            geolocation 'SeLf' 'SrC'; microphone https://ok.test/path https://u:p@bad.test \
            blob:https://bad.test/id data:,x https://*.bad.test", &src);
        attrs.allow_fullscreen = true;
        let p = Declared::attributes(features, &owner, &attrs, b).unwrap();
        assert!(!p.get("camera", b).unwrap().unwrap().matches(&src, b).unwrap());
        let full = p.get("fullscreen", b).unwrap().unwrap();
        assert!(full.matches(&src, b).unwrap());
        assert!(!full.matches(&owner, b).unwrap());
        let geo = p.get("geolocation", b).unwrap().unwrap();
        assert!(geo.matches(&owner, b).unwrap() && geo.matches(&src, b).unwrap());
        let mic = p.get("microphone", b).unwrap().unwrap();
        assert_eq!(mic.expressions().collect::<Vec<_>>(), ["https://ok.test"]);
        attrs.allow = Some("geolocation 'none' *");
        let p = Declared::attributes(features, &owner, &attrs, b).unwrap();
        for name in ["geolocation", "fullscreen"] {
            assert!(p.get(name, b).unwrap().unwrap().matches(&owner, b).unwrap());
        }
        attrs.iframe = false;
        assert!(Declared::attributes(features, &owner, &attrs, b).unwrap().entries.is_empty());
    });
}

#[test]
fn inheritance_and_navigation() {
    run(|features, b| {
        let a = site("a.test");
        let child = site("b.test");
        let parent = Document::top(features, a.clone(), Response::default(), b).unwrap();
        assert!(!parent.enabled("geolocation", &child, b).unwrap());
        assert!(parent.policy(false).permits("geolocation", &child, true, b).unwrap());
        let empty = frame("", &child);
        let delegated = frame("geolocation", &child);
        let bare = parent.child(&empty, child.clone(), Response::default(), b).unwrap();
        assert!(!bare.enabled("geolocation", &child, b).unwrap());
        assert!(bare.enabled("camera", &child, b).unwrap());
        let same = parent.child(&empty, a.clone(), Response::default(), b).unwrap();
        assert!(same.enabled("geolocation", &a, b).unwrap());
        let view = parent.frame_policy(&delegated, b).unwrap();
        assert_eq!(view.inherited.get("geolocation"), Some(&true));
        let redirected = site("redirect.test");
        let page = parent.child(&delegated, redirected.clone(), Response::default(), b).unwrap();
        assert!(!page.enabled("geolocation", &redirected, b).unwrap());
        assert_eq!(view.inherited.get("geolocation"), Some(&true));
        let opaque = Origin::Opaque(4);
        let page = parent.child(&frame("geolocation", &opaque), opaque.clone(), Response::default(), b).unwrap();
        assert!(page.enabled("geolocation", &opaque, b).unwrap());
        assert!(!page.enabled("geolocation", &Origin::Opaque(5), b).unwrap());
    });
}

#[test]
fn parent_denial_is_final() {
    run(|features, b| {
        let child = site("b.test");
        for line in ["camera=()", "camera=self", r#"camera="https://b.test""#] {
            let parent = Document::top(features, site("a.test"), Response {
                enforcement: &[line.as_bytes()], ..Response::default()
            }, b).unwrap();
            let page = parent.child(&frame("camera *", &child), child.clone(), Response {
                enforcement: &[b"camera=*;report-to=disabled"], ..Response::default()
            }, b).unwrap();
            assert!(!page.enabled("camera", &child, b).unwrap());
            assert!(page.policy(false).declared.get("camera", b).unwrap().is_none());
            assert_eq!(page.policy(false).declared.endpoint("camera", b).unwrap(), Some("disabled"));
            let nested = page.child(&frame("camera *", &child), child.clone(), Response::default(), b).unwrap();
            assert!(!nested.enabled("camera", &child, b).unwrap());
        }
    });
}

#[test]
fn reporting_is_separate() {
    run(|features, b| {
        let owner = site("a.test");
        let doc = Document::top(features, owner.clone(), Response {
            enforcement: &[b"camera=();report-to=block"],
            report_only: &[b"camera=();report-to=observe, microphone=();report-to=log"],
        }, b).unwrap();
        assert_eq!(doc.decide("camera", &owner, true, b).unwrap().violation,
            Some((Disposition::Enforce, Some("block"))));
        assert_eq!(doc.decide("microphone", &owner, false, b).unwrap(),
            Decision { enabled: true, violation: None });
        let (allowed, report) = request(Some(&doc), "microphone", &owner, b).unwrap();
        assert!(allowed);
        let report = report.unwrap();
        assert_eq!(report.kind(), "permissions-policy-violation");
        assert_eq!(report.disposition_name(), "report");
        assert_eq!(report.endpoint, Some("log"));
        assert!(!request(None, "camera", &owner, b).unwrap().0);
        let potential = doc.potential(&frame("", &owner), None, b).unwrap();
        assert_eq!(potential.len(), 2);
        assert_eq!(potential[0].disposition_name(), "enforce");
        assert_eq!(potential[1].kind(), "potential-permissions-policy-violation");
        assert!(matches!(potential[1].violation, Violation::Potential { allow: Some(""), src: None }));
    });
}

#[test]
fn limits_and_cancellation() {
    run(|features, b| {
        let origin = site("a.test");
        let parse = |b: &mut Budget<'_>| Declared::header(features, &[b"camera=(self;p=1)"], &origin, b);
        b.depth = 2;
        assert!(matches!(parse(b), Err(Error::Depth)));
        b.depth = 3;
        b.bytes = 1;
        assert!(matches!(parse(b), Err(Error::Size)));
        b.bytes = 1000;
        b.work = 1;
        assert!(matches!(parse(b), Err(Error::Work)));
        let mut polls = 0;
        let mut stop = || { polls += 1; polls > 6 };
        let mut budget = Budget { bytes: 1000, depth: 3, work: 1000, stop: &mut stop };
        assert!(matches!(parse(&mut budget), Err(Error::Cancelled)));
    });
}

#[test]
fn document_domain_and_default_origin_are_distinct() {
    run(|features, b| {
        let mut left = site("one.example.com");
        let mut right = site("two.example.com");
        for origin in [&mut left, &mut right] {
            if let Origin::Tuple { domain, .. } = origin {
                *domain = Some("example.com".into());
            }
        }
        let doc = Document::top(features, left, Response {
            enforcement: &[b"geolocation=self"], ..Response::default()
        }, b).unwrap();
        assert!(doc.enabled("geolocation", &right, b).unwrap());
        assert!(!doc.enabled("fullscreen", &right, b).unwrap());
        assert!(!doc.enabled("geolocation", &site("one.example.com"), b).unwrap());
    });
}

#[test]
fn absent_empty_and_unsupported() {
    run(|features, b| {
        let own = site("a.test");
        for (header, present, enabled) in [
            ("", false, true), ("camera", false, true), ("camera=NONE", false, true),
            ("camera=(unsupported)", true, false), ("camera=()", true, false),
            ("camera=(self)", true, true), ("camera=*, camera=()", true, false),
            ("camera=(), camera=?1", false, true),
        ] {
            let doc = Document::top(features, own.clone(), Response {
                enforcement: &[header.as_bytes()], ..Response::default()
            }, b).unwrap();
            assert_eq!(doc.policy(false).declared.get("camera", b).unwrap().is_some(), present);
            assert_eq!(doc.enabled("camera", &own, b), Ok(enabled));
        }
        assert!(matches!(Features::new(&[("camera", All), ("camera", All)], b), Err(Error::Registry)));
        let no_target = Frame { iframe: true, allow: Some("camera"), declared: None, allow_fullscreen: false };
        let p = Declared::attributes(features, &own, &no_target, b).unwrap();
        assert!(!p.get("camera", b).unwrap().unwrap().matches(&own, b).unwrap());
    });
}
