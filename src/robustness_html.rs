//! The HTML parser as a robustness target: markup through every entry that
//! a loaded page, an inert document and a fragment set by script use.

use super::*;
use crate::html::{parse, parse_fragment, parse_inert_html, parse_loaded_document, parse_loaded_document_with_scripting};
use std::sync::OnceLock;

/// The project's own pages.
static SEEDS: &[&[u8]] = &[
    include_bytes!("../pages/start.html"),
    include_bytes!("../pages/second.html"),
    include_bytes!("../pages/testing.html"),
    include_bytes!("../pages/browser-controls.html"),
    include_bytes!("../pages/forms.html"),
    include_bytes!("../pages/flex-demo.html"),
    include_bytes!("../pages/text-demo.html"),
    include_bytes!("../pages/position-demo.html"),
    include_bytes!("../pages/fonts.html"),
    include_bytes!("../pages/gallery.html"),
    include_bytes!("../pages/javascript-demo.html"),
    include_bytes!("../pages/compat-demo.html"),
    // What the pages lack: tables, a list of choices, a template, foreign content, formatting left open.
    b"<!DOCTYPE html><title>t</title><table><caption>c</caption><colgroup><col></colgroup><thead><tr><th>h</th></tr></thead><tbody><tr><td>a<td>b</tr></tbody></table><select><optgroup label=g><option>one<option selected>two</select><template><tr><td>x</td></tr></template><svg viewBox='0 0 1 1'><foreignObject><p>in</p></foreignObject><title>s</title></svg><math><mi>x</mi><annotation-xml encoding='text/html'><b>y</b></annotation-xml></math><p><b><i>open<p>next</b></i><textarea>&lt;raw&gt;</textarea><noscript><p>off</p></noscript><!-- note --><plaintext>rest",
];

static TOKENS: &[&[u8]] = &[
    b"<!DOCTYPE html>",
    b"<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 3.2//EN\">",
    b"<html>",
    b"<head>",
    b"<body>",
    b"</body>",
    b"</html>",
    b"<frameset>",
    b"<table>",
    b"</table>",
    b"<caption>",
    b"<colgroup>",
    b"<tbody>",
    b"<tr>",
    b"<td>",
    b"</td>",
    b"<select>",
    b"</select>",
    b"<option>",
    b"<template>",
    b"</template>",
    b"<svg>",
    b"</svg>",
    b"<math>",
    b"<foreignObject>",
    b"<annotation-xml encoding=text/html>",
    b"<script>",
    b"</script>",
    b"<style>",
    b"</style>",
    b"<textarea>",
    b"<title>",
    b"<plaintext>",
    b"<noscript>",
    b"<form>",
    b"<p>",
    b"</p>",
    b"<b>",
    b"</b>",
    b"<i>",
    b"<a>",
    b"<nobr>",
    b"<li>",
    b"<dd>",
    b"<h1>",
    b"<button>",
    b"<br>",
    b"</br>",
    b"<image>",
    b"<!--",
    b"-->",
    b"--!>",
    b"<![CDATA[",
    b"]]>",
    b"<?",
    b"</",
    b"/>",
    b"&amp;",
    b"&#x0;",
    b"&#1114112;",
    b"&#xD800;",
    b"&notit;",
    b"&",
    b"=",
    b"\"",
    b"'",
    b"`",
    b"\0",
    b"\r",
    b"\x0c",
    b"<",
    b">",
];

/// The contexts a fragment is parsed in when script sets the content of an element.
const CONTEXTS: [&str; 10] = ["div", "table", "tr", "select", "template", "svg", "title", "textarea", "script", "html"];

fn read(input: &[u8]) {
    let text = String::from_utf8_lossy(input);
    let go_on = || Ok(());
    let _ = parse(&text);
    let _ = parse_loaded_document(&text, &go_on);
    let _ = parse_loaded_document_with_scripting(&text, true, &go_on);
    let _ = parse_inert_html(&text, 4096, &go_on);
    // An allowance that most pages exceed.
    let _ = parse_inert_html(&text, 16, &go_on);
    for context in CONTEXTS {
        let _ = parse_fragment(&text, context, false);
    }
    let _ = parse_fragment(&text, "div", true);
    // A caller that gives up: the parser must end with its refusal.
    let _ = parse_loaded_document(&text, &|| Err("Stopped.".to_string()));
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: SEEDS,
        tokens: TOKENS,
        longest: 24 * 1024,
        // A test build on a busy machine, with many readings of one input.
        time: Duration::from_secs(30),
        hang: Duration::from_secs(300),
        // Several trees of one page at a time are far below this.
        memory: 256 << 20,
        parse,
    }
}

/// How many nodes the plain reading and the loaded reading of a page give.
fn sizes(text: &str) -> (usize, usize) {
    (parse(text).nodes.len(), parse_loaded_document(text, &|| Ok(())).map_or(0, |document| document.nodes.len()))
}

fn seed_sizes() -> &'static Vec<(usize, usize)> {
    static SIZES: OnceLock<Vec<(usize, usize)>> = OnceLock::new();
    SIZES.get_or_init(|| SEEDS.iter().map(|seed| sizes(std::str::from_utf8(seed).expect("every seed is text"))).collect())
}

/// Planted in the test, not in the parser: a changed page whose tree has a
/// size that no seed has counts as a defect.
fn read_and_refuse_new_trees(input: &[u8]) {
    assert!(seed_sizes().contains(&sizes(&String::from_utf8_lossy(input))), "a new tree");
}

#[test]
fn every_html_seed_is_well_formed() {
    for (seed, &(plain, loaded)) in SEEDS.iter().zip(seed_sizes()) {
        // Every seed gives a tree by both readings, and more than its frame.
        assert!(plain > 8 && loaded > 8, "{plain} {loaded}");
        read(seed);
    }
}

#[test]
fn changed_pages_do_not_break_the_html_parser() {
    let target = target("html", read);
    let count = inputs(800);
    let report = run(&target, seed(0x47e1), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_html_target_reaches_trees_that_no_seed_gives() {
    let target = target("html planted tree", read_and_refuse_new_trees);
    let report = run(&target, 0x47e1, 800);
    assert!(!report.failures.is_empty(), "{}", report.describe());
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("a new tree")), "{}", report.describe());
        assert!(!seed_sizes().contains(&sizes(&String::from_utf8_lossy(&failure.input))));
        if let Some(kept) = &failure.kept {
            let _ = std::fs::remove_file(kept);
        }
    }
}
