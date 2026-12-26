use super::*;
use Decision::*;
use Resource::*;

fn url(text: &str) -> HttpUrl {
    crate::url::parse(text).unwrap().0
}

fn list(text: &str) -> FilterList<'_> {
    FilterList::read(text.as_bytes(), || false).unwrap()
}

fn blocked(rule: &str, address: &str) -> bool {
    let filters = list(rule);
    assert!(filters.skipped.is_empty(), "{rule}");
    matches!(filters.decide(&url(address), &url("https://example.com/"), Script), Refused(_))
}

#[test]
fn bytes_headers_and_hidden_rules() {
    let data = b"\xef\xbb\xbf[Adblock Plus 2.0]\r\n! note\n\n# comment\nexample.org,~a.example.org##.ad\n#@#div > span\n##.box";
    let filters = FilterList::read(data, || false).unwrap();
    assert!(filters.skipped.is_empty());
    assert_eq!(filters.hidden.len(), 3);
    assert_eq!(filters.hidden[0].line, 5);
    assert_eq!(filters.hidden[0].domains, "example.org,~a.example.org");
    assert_eq!(filters.hidden[0].selector, ".ad");
    assert!(filters.hidden[1].exception);
    assert_eq!(filters.hidden[1].selector, "div > span");
    assert_eq!(filters.hidden[2].domains, "");
    assert!(filters.entries.is_empty());
}

#[test]
fn anchors_stars_and_separators() {
    let address = "https://sub.example.com:8443/Path/ad?x=1";
    for rule in ["path", "|https://sub.*Path**ad^x=1|", "||example.com^", "ad^x=1^", "*1|"] {
        assert!(blocked(rule, address), "{rule}");
    }
    for rule in ["|example", "||ample.com", "||path", "Path|", "path$match-case", "sub^"] {
        assert!(!blocked(rule, address), "{rule}");
    }
    assert!(!blocked("||example.com^", "https://example.org/example.com/"));
    for tail in ["a", "0", "_", "-", ".", "%20"] {
        assert!(!blocked("ad^", &format!("https://example.org/ad{tail}")));
    }
    assert!(blocked("Path$match-case", address));
}

#[test]
fn exact_hosts_and_priorities() {
    let rule = "0.0.0.0 ADS.example.com # local";
    assert!(blocked(rule, "https://ads.example.com/"));
    assert!(!blocked(rule, "https://sub.ads.example.com/"));
    assert!(blocked("127.0.0.1\ta.test", "http://a.test/"));
    assert!(blocked("::1 a.test", "http://a.test/"));
    let target = url("https://ads.example.com/banner");
    let decide = |filters: &'static str| list(filters).decide(&target, &target, Image);
    assert_eq!(decide("banner\n@@banner\n@@ads"), Exception(Source { line: 2, text: "@@banner" }));
    assert_eq!(decide("@@ads\nbanner$important"), Refused(Source { line: 2, text: "banner$important" }));
    assert_eq!(decide("banner$important\n@@ads$important"),
        Exception(Source { line: 2, text: "@@ads$important" }));
    assert_eq!(decide("missing"), NoMatch);
}

#[test]
fn site_and_document_domains() {
    let target = url("https://static.example.com/a");
    let check = |rule: &str, doc: &str| {
        matches!(list(rule).decide(&target, &url(doc), Script), Refused(_))
    };
    assert!(check("$~third-party", "https://www.example.com/"));
    assert!(!check("$third-party", "https://www.example.com/"));
    assert!(check("$third-party", "http://www.example.com/"));
    assert!(check("$third-party", "https://example.org/"));
    let rule = "||example.com^$script,third-party,domain=example.org|~a.example.org";
    assert!(check(rule, "https://b.example.org/"));
    assert!(!check(rule, "https://sub.a.example.org/"));
    assert!(!check(rule, "https://badexample.org/"));
    assert!(check("*$domain=~example.org", "https://other.test/"));
}

#[test]
fn all_resource_masks() {
    let target = url("https://example.com/asset");
    let kinds = [Script, Image, Stylesheet, Font, Media, XmlHttpRequest,
        Subdocument, Document, WebSocket, Ping, Other];
    for kind in kinds {
        for negate in ["", "~"] {
            let rule = format!("asset${negate}{}", format!("{kind:?}").to_ascii_lowercase());
            let filters = list(&rule);
            for actual in kinds {
                let result = filters.decide(&target, &target, actual);
                assert_eq!(matches!(result, Refused(_)), (kind == actual) == negate.is_empty());
            }
        }
    }
    let ws = list("|wss://example.com^$websocket");
    assert!(matches!(ws.decide(&target, &target, WebSocket), Refused(_)));
    assert!(blocked("asset$script,image,~font", "https://example.org/asset"));
}

#[test]
fn rejected_lines_are_never_applied() {
    let data = b"/ads/\n@@/ads/$image\nads$script,unknown\n\xff\n0.0.0.0 a.test b.test\nads$domain=~\n!#if x\nads\n!#endif\nads$image,~image\nexample.com#?#div\n@@";
    let filters = FilterList::read(data, || false).unwrap();
    assert_eq!(filters.skipped.len(), 12);
    for (i, skip) in filters.skipped.iter().enumerate() {
        assert_eq!(skip.line, i + 1);
        assert!(!skip.reason.is_empty());
    }
    assert!(filters.entries.is_empty());
    let huge = "a".repeat(1_000_000);
    assert_eq!(list(&huge).skipped[0].line, 1);
    assert!(blocked(&"*".repeat(65536), "https://example.org/"));
}

#[test]
fn stop_and_storage_limit() {
    let mut polls = 0;
    let data = vec![b'a'; 100_000];
    let result = FilterList::read(&data, || { polls += 1; polls == 4 });
    assert!(matches!(result, Err(ReadError::Stopped)));
    let data = vec![0; MAX_BYTES + 1];
    let Err(error) = FilterList::read(&data, || false) else { panic!() };
    assert_eq!(error, ReadError::Limit(MAX_BYTES));
    assert!(error.to_string().contains(&MAX_BYTES.to_string()));
    let mut bytes = size_of::<usize>();
    let mut items = Vec::new();
    append(&mut items, 1usize, &mut bytes).unwrap();
    assert_eq!(append(&mut items, 2, &mut bytes), Err(ReadError::Limit(MAX_BYTES)));
}

#[test]
fn index_preserves_matches() {
    let filters = list("||a.test^\n@@ok\nxyz*^\n^z|\n1234567890$important\n|https://b.test/path|\n*^end");
    assert!(filters.skipped.is_empty());
    for host in ["a.test", "b.test", "sub.a.test"] {
        for path in ["path", "missing", "OK", "ok1234567890", "XYZ?", "z", "end"] {
            let target = url(&format!("https://{host}/{path}"));
            let expected = filters.entries.iter().map(|e| &e.rule)
                .filter(|r| r.matches(&target.display(), host))
                .max_by_key(|r| (r.options.important, r.exception, std::cmp::Reverse(r.source.line)))
                .map_or(NoMatch, |r| if r.exception { Exception(r.source) } else { Refused(r.source) });
            assert_eq!(filters.decide(&target, &target, Script), expected);
        }
    }
}

#[test]
fn shared_suffix_does_not_force_a_single_bucket() {
    use std::fmt::Write;
    let mut data = String::new();
    for a in 'a'..='z' {
        for b in 'a'..='z' {
            writeln!(data, "||images.{a}{b}.example.org^").unwrap();
        }
    }
    let filters = list(&data);
    assert_eq!(filters.entries.len(), 676);
    assert!(filters.buckets.iter().all(|slot| slot.count < 10));
    let target = url("https://images.zz.example.org/");
    assert!(matches!(filters.decide(&target, &target, Image), Refused(_)));
}

#[test]
#[ignore = "manual timing"]
fn generated_list_timing() {
    use std::fmt::Write;
    use std::time::Instant;

    let mut data = String::new();
    for n in 0..100_000 {
        writeln!(data, "||ad{n:06}.test^$script,third-party").unwrap();
    }
    let document = url("https://example.org/");
    let requests: Vec<_> = (0..10_000).map(|i| {
        let n = i * 19 % 100_000;
        let prefix = if i % 2 == 0 { "ad" } else { "ok" };
        url(&format!("https://{prefix}{n:06}.test/path"))
    }).collect();
    let start = Instant::now();
    let filters = list(&data);
    let read = start.elapsed();
    assert_eq!(filters.entries.len(), 100_000);
    assert!(filters.skipped.is_empty());
    let start = Instant::now();
    let count = requests.iter().filter(|r| matches!(filters.decide(r, &document, Script), Refused(_))).count();
    let elapsed = start.elapsed();
    assert_eq!(count, 5000);
    println!("{} bytes, read {read:?}, 10000 decisions {elapsed:?}", data.len());
}
