//! Stylesheets as a robustness target: a changed sheet in a fixed page,
//! through the rules, the cascade and the layout that follows from them.

use super::*;
use crate::css::{
    font_faces_with_limits, media_query_list_matches, parse_solid_color, serialize_media_query_list, stylesheet_diagnostics,
    stylesheet_usage, valid_query_selector, StylesheetLimits,
};
use std::collections::HashMap;
use std::sync::OnceLock;

/// A sheet that names what the project's own sheets do not: conditions, font
/// faces, the selector forms, the functions of a value and the layout modes.
const WIDE: &[u8] = b"@charset \"utf-8\";
@import url(other.css) screen;
:root { --gap: 4px; --tone: #336699; color-scheme: light dark }
@font-face { font-family: Seed; src: url(seed.woff) format('woff'), local('Seed'); font-weight: 400 700; font-style: italic }
@media screen and (min-width: 300px) and (max-width: 80em), print and (orientation: landscape) { #a > p.d { margin: 1em auto } }
@supports (display: grid) and (not (display: none)) { .b { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)) 20%; gap: var(--gap, 2px) } }
@keyframes pulse { from { opacity: 0 } 50% { opacity: .5 } to { opacity: 1 } }
html, body { margin: 0; padding: 0 }
div#a.b.c { width: calc(100% - 2 * var(--gap)); min-height: min(10vh, 40px); max-width: clamp(100px, 50%, 30em); box-sizing: border-box }
p:first-child, li:nth-child(2n + 1), li:not(.e):last-of-type { color: rgb(10 20 30 / 50%); background: hsl(120deg 50% 50%) }
a[href^='#'], a[href$=x i], input[type=text]:focus-visible, *|*:is(b, i) ~ span { text-decoration: underline dotted red; outline: 1px solid currentColor }
ul > li + li::before { content: '\\2022  ' attr(class) \"\\\"\"; counter-increment: item 2 }
table { border-collapse: collapse; border-spacing: 2px 4px } td { border: 1px solid #abc; padding: .25em 1e1px; vertical-align: middle }
.d { font: italic bold 12px/1.5 'Seed', serif; letter-spacing: -0.5px; text-transform: uppercase; white-space: pre-wrap; overflow-wrap: anywhere }
.e { position: absolute; inset: 0 auto auto 10%; z-index: 2147483647; transform: translate(10px, -5%) rotate(45deg) scale(1.5); transition: opacity .2s ease-in-out 1s }
b { display: inline-block; float: left; clear: both; margin: -1px !important; background: linear-gradient(to right, red 0%, color-mix(in srgb, blue 40%, white) 100%) }
span { display: flex; flex: 1 1 0%; flex-wrap: wrap; justify-content: space-between; animation: pulse 2s infinite alternate }
img { width: 3ch; height: auto; aspect-ratio: 16 / 9; object-fit: cover; border-radius: 50% / 10px; visibility: hidden; opacity: 0.5 }
/* a comment */ input { all: unset; width: 100% ; height: 1.5rem }
";

/// The sheets of the project's own pages, and one wide sheet.
fn seeds() -> &'static [&'static [u8]] {
    static SEEDS: OnceLock<Vec<&'static [u8]>> = OnceLock::new();
    SEEDS.get_or_init(|| {
        let pages: [&'static str; 4] = [
            include_str!("../pages/testing.html"),
            include_str!("../pages/browser-controls.html"),
            include_str!("../pages/image-workshop.html"),
            include_str!("../pages/flex-demo.html"),
        ];
        let mut seeds: Vec<&'static [u8]> =
            vec![WIDE, include_bytes!("../pages/styles.css"), include_bytes!("../pages/blocking/advert.css")];
        for page in pages {
            // What stands between the first style tags of the page.
            if let Some((_, rest)) = page.split_once("<style>") {
                if let Some((sheet, _)) = rest.split_once("</style>") {
                    seeds.push(sheet.as_bytes());
                }
            }
        }
        seeds
    })
}

static TOKENS: &[&[u8]] = &[
    b"{",
    b"}",
    b"(",
    b")",
    b"[",
    b"]",
    b";",
    b":",
    b",",
    b"/*",
    b"*/",
    b"\\",
    b"\\0 ",
    b"\\10ffff ",
    b"\\110000 ",
    b"\"",
    b"'",
    b"\n",
    b"@media ",
    b"@supports ",
    b"@import ",
    b"@font-face ",
    b"@keyframes ",
    b"@layer ",
    b"@container ",
    b"@namespace ",
    b"@page ",
    b"!important",
    b"calc(",
    b"min(",
    b"max(",
    b"clamp(",
    b"var(--",
    b"var(--gap, ",
    b"url(",
    b"attr(",
    b"rgb(",
    b"hsl(",
    b"color-mix(",
    b"linear-gradient(",
    b"repeat(",
    b":is(",
    b":not(",
    b":has(",
    b":where(",
    b":nth-child(",
    b"::before",
    b"::first-line",
    b" > ",
    b" + ",
    b" ~ ",
    b"*",
    b"|",
    b"&",
    b"#",
    b".",
    b"-",
    b"--",
    b"%",
    b"px",
    b"em",
    b"vw",
    b"fr",
    b"deg",
    b"0",
    b"-0",
    b"1e9999",
    b"99999999999999999999",
    b"-2147483648",
    b".5",
    b"infinity",
    b"NaN",
    b"inherit",
    b"initial",
    b"unset",
    b"auto",
    b"none",
    b"display:",
    b"position:",
    b"width:",
    b"margin:",
    b"font:",
    b"grid-template-columns:",
    b"transform:",
    b"content:",
];

/// The fixed page: a little of everything that a selector can name.
fn page(sheet: &str) -> crate::html::Document {
    // The first line of the sheet also stands as the declarations of one element.
    let inline = sheet.lines().next().unwrap_or("").replace('"', "'");
    crate::html::parse(&format!(
        "<!DOCTYPE html><html><head><title>t</title><style>{sheet}</style></head><body><div id=\"a\" class=\"b c\"><p class=\"d\">Text <a href=\"#x\">link</a> <b>bold</b> <i>slant</i></p><ul><li>one</li><li class=\"e\">two</li><li>three</li></ul><table><tr><td>cell</td><td>next</td></tr></table><input type=\"text\" value=\"v\"><img alt=\"i\"><span style=\"{inline}\">last</span></div></body></html>"
    ))
}

fn read(input: &[u8]) {
    let text = String::from_utf8_lossy(input);
    let document = page(&text);
    let external = HashMap::new();
    let _ = stylesheet_diagnostics(&document, &external);
    let _ = stylesheet_usage(&document, &external);
    let _ = crate::layout::layout(&document, 320);
    // The same sheet for a window that its conditions may treat differently.
    let _ = crate::layout::layout(&document, 1200);
    let _ = font_faces_with_limits(&text, StylesheetLimits::default());
    // A line of the sheet where script or markup gives a selector, a condition or a color.
    for line in text.lines().take(4) {
        let _ = valid_query_selector(line);
        let _ = serialize_media_query_list(line);
        let _ = media_query_list_matches(line, None);
        let _ = parse_solid_color(line);
    }
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: seeds(),
        tokens: TOKENS,
        longest: 16 * 1024,
        // A test build on a busy machine, with two layouts of the page for one input.
        time: Duration::from_secs(30),
        hang: Duration::from_secs(300),
        memory: 256 << 20,
        parse,
    }
}

/// How many rules of a sheet the page accepts.
fn rules(sheet: &str) -> usize {
    stylesheet_usage(&page(sheet), &HashMap::new()).rules
}

fn seed_rules() -> &'static Vec<usize> {
    static RULES: OnceLock<Vec<usize>> = OnceLock::new();
    RULES.get_or_init(|| seeds().iter().map(|seed| rules(std::str::from_utf8(seed).expect("every seed is text"))).collect())
}

/// Planted in the test, not in the style code: a changed sheet with a number
/// of accepted rules that no seed has counts as a defect.
fn read_and_refuse_new_rule_counts(input: &[u8]) {
    assert!(seed_rules().contains(&rules(&String::from_utf8_lossy(input))), "a new number of rules");
}

#[test]
fn every_stylesheet_seed_is_well_formed() {
    assert_eq!(seeds().len(), 7);
    // Every seed gives rules, and the wide sheet many.
    assert!(seed_rules().iter().all(|&rules| rules > 0), "{:?}", seed_rules());
    assert!(seed_rules()[0] >= 12, "{:?}", seed_rules());
    for seed in seeds() {
        read(seed);
    }
}

#[test]
fn changed_stylesheets_do_not_break_style_and_layout() {
    let target = target("stylesheets", read);
    let count = inputs(600);
    let report = run(&target, seed(0xc55), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_stylesheet_target_reaches_rules_that_no_seed_gives() {
    let target = target("stylesheets planted rules", read_and_refuse_new_rule_counts);
    let report = run(&target, 0xc55, 600);
    assert!(!report.failures.is_empty(), "{}", report.describe());
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("a new number of rules")), "{}", report.describe());
        assert!(!seed_rules().contains(&rules(&String::from_utf8_lossy(&failure.input))));
        if let Some(kept) = &failure.kept {
            let _ = std::fs::remove_file(kept);
        }
    }
}
