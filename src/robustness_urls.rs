//! Web addresses as a robustness target: one address alone, and references
//! resolved against it. An input is an address on its first line and a
//! reference on each further line.

use super::*;
use crate::url::{parse, serialize_fragment, HttpUrl};

static SEEDS: &[&[u8]] = &[
    b"http://example.com/",
    b"http://example.com",
    b"https://example.com:8443/a/b/../c/./d?x=1&y=2#top",
    b"http://127.0.0.1:8080/index.html",
    b"http://[::1]:8080/a?b#c",
    b"https://[2001:db8::1]/",
    // The parser takes names in their ASCII form only; other characters come from the changes.
    b"https://example.org/stra%C3%9Fe?q=%C3%A4#%C3%B6",
    b"https://xn--bcher-kva.example/",
    b"HTTP://EXAMPLE.COM:80/%7Euser/%2e%2e/file%20name",
    b"https://example.com/a%2Fb?q=%26%3D#%23",
    b"https://example.com/a/b/c/d\n../../e?f#g",
    b"https://example.com/a/b\n//other.example:444/p",
    b"https://example.com/a/b?q\n?r=1\n#frag",
    b"http://example.com/a/\nhttps://second.example/x/./y/../z",
    b"https://example.com/dir/file\n/absolute/path\nsibling\n./\n../..",
];

static TOKENS: &[&[u8]] = &[
    b"http://",
    b"https://",
    b"ftp://",
    b"//",
    b"/../",
    b"/./",
    b"..",
    b"%",
    b"%00",
    b"%2e",
    b"%2F",
    b"%zz",
    b"@",
    b":",
    b":0",
    b":65535",
    b":65536",
    b"[",
    b"]",
    b"[::1]",
    b"[::ffff:127.0.0.1]",
    b"127.1",
    b"0x7f.0.0.1",
    b"4294967295",
    b"xn--",
    b"xn--a",
    b"#",
    b"?",
    b"\\",
    b"\t",
    b"\n",
    b" ",
    b".",
    "\u{3002}".as_bytes(),
    "\u{200d}".as_bytes(),
    "\u{202e}".as_bytes(),
    "\u{ff0f}".as_bytes(),
    "\u{1f600}".as_bytes(),
    b"\xff",
    b"\xc0\xaf",
];

/// What every address that the parser gave must keep: its written form
/// parses again, to the same address.
fn check(url: &HttpUrl) {
    let written = url.display();
    let _ = url.request_target();
    let _ = url.host_header();
    let again = parse(&written).map(|(url, _)| url);
    assert_eq!(again.as_ref(), Ok(url), "an address does not survive being written: {written}");
}

fn read(input: &[u8]) {
    let text = String::from_utf8_lossy(input);
    let mut lines = text.split('\n');
    let first = lines.next().unwrap_or("");
    let _ = serialize_fragment(first, 256);
    let Ok((base, _)) = parse(first) else { return };
    check(&base);
    // No further line still resolves the empty reference.
    for reference in lines.chain([""]) {
        if let Ok((resolved, _)) = base.resolve(reference) {
            check(&resolved);
            let _ = base.same_origin(&resolved);
        }
    }
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: SEEDS,
        tokens: TOKENS,
        longest: 2 * 1024,
        // A test build on a busy machine. An address takes microseconds.
        time: Duration::from_secs(5),
        hang: Duration::from_secs(300),
        memory: 16 << 20,
        parse,
    }
}

/// The hosts of the seeds, of their first lines and of what their references resolve to.
fn seed_hosts() -> Vec<String> {
    let mut hosts = Vec::new();
    for seed in SEEDS {
        let text = std::str::from_utf8(seed).expect("every seed is text");
        let mut lines = text.split('\n');
        let (base, _) = parse(lines.next().unwrap()).expect("every seed starts with a well-formed address");
        for reference in lines {
            let resolved = base.resolve(reference).unwrap_or_else(|refusal| panic!("a reference of a seed does not resolve: {reference}: {refusal}"));
            hosts.push(resolved.0.host);
        }
        hosts.push(base.host);
    }
    hosts
}

/// Planted in the test, not in the parser: a changed address that still
/// parses, with a host that no seed has, counts as a defect.
fn read_and_refuse_new_hosts(input: &[u8]) {
    let text = String::from_utf8_lossy(input);
    if let Ok((url, _)) = parse(text.split('\n').next().unwrap_or("")) {
        assert!(seed_hosts().contains(&url.host), "a new host");
    }
}

#[test]
fn every_address_seed_is_well_formed() {
    let hosts = seed_hosts();
    assert!(hosts.len() > SEEDS.len());
    // Names are written in their ASCII form, and an address without brackets.
    assert!(hosts.contains(&"xn--bcher-kva.example".to_string()) && hosts.contains(&"::1".to_string()));
    for seed in SEEDS {
        read(seed);
    }
}

#[test]
fn changed_addresses_do_not_break_the_parser() {
    let target = target("addresses", read);
    let count = inputs(10_000);
    let report = run(&target, seed(0x0a11), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_address_target_reaches_addresses_that_parse() {
    // The changes are not all refused: many give an address that parses, to
    // a host that no seed has, which the planted check reports.
    let target = target("addresses planted host", read_and_refuse_new_hosts);
    let report = run(&target, 0x0a11, 10_000);
    assert!(!report.failures.is_empty(), "{}", report.describe());
    let hosts = seed_hosts();
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("a new host")), "{}", report.describe());
        let text = String::from_utf8_lossy(&failure.input);
        let (url, _) = parse(text.split('\n').next().unwrap()).unwrap();
        assert!(!hosts.contains(&url.host));
        if let Some(kept) = &failure.kept {
            let _ = std::fs::remove_file(kept);
        }
    }
}
