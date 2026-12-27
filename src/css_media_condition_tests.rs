//! Media conditions by themselves. Sheets and windows have their own tests.
use super::*;

fn window() -> Option<MediaEnvironment> { Some(MediaEnvironment { width: 640.0, height: 480.0, hover: Hover::Hover }) }

/// What a list says now, whether each query can ever match, and its text.
fn read(source: &str, window: Option<MediaEnvironment>) -> (Option<bool>, Vec<bool>, String) {
    let (mut now, mut ever, mut text) = (None, Vec::new(), Vec::new());
    queries(source, window, true, |value, can, own| { now = Some(now == Some(true) || value == Some(true)); ever.push(can); text.push(own.to_owned()); });
    let mut bare = Vec::new();
    queries(source, window, false, |value, can, own| bare.push((value, can, own.is_empty() || own == "not all")));
    assert!(bare.iter().all(|query| query.2) && bare.iter().map(|query| query.1).eq(ever.iter().copied()) && bare.iter().any(|query| query.0 == Some(true)) == (now == Some(true)), "{source}");
    (now, ever, text.join(", "))
}
fn says(source: &str) -> bool { read(source, window()).0 == Some(true) }
fn text(source: &str) -> String { read(source, None).2 }

#[test]
fn conditions_join_and_negate_groups() {
    // One feature that is true here and one that is not.
    let named = |source: &str| source.replace('T', "(width: 640px)").replace('F', "(width: 1px)").replace('U', "(future: 1)");
    for (source, expected) in [
        ("T", true), ("F", false), ("U", false), ("not T", false), ("not F", true), ("not U", false),
        ("T and T", true), ("T and F", false), ("F or T", true), ("F or F", false), ("F or F or T", true),
        ("(T)", true), ("((T))", true), ("not (F)", true), ("not (not T)", true), ("(not F) and T", true),
        ("(T or F) and T", true), ("(T and F) or T", true), ("(T and F) or F", false), ("not (T and F)", true), ("not ((F) or (T))", false),
        // Something unknown matters only where the rest does not decide.
        ("T or U", true), ("U or T", true), ("F or U", false), ("T and U", false), ("not (F and U)", true), ("not (T and U)", false), ("not (T or U)", false), ("(not U) or T", true),
        ("screen and T", true), ("screen and not F", true), ("screen and (F or T)", true), ("not screen and F", true), ("not print and U", true), ("not screen and U", false),
        ("print or T", false), ("print, T", true), ("U, T", true),
    ] {
        assert_eq!(says(&named(source)), expected, "{source}");
        assert_eq!(says(&text(&named(source))), expected, "{source} by its text");
    }
    // What the grammar does not have is no query at all.
    for source in ["T and F or T", "T or T and T", "not T and T", "T and not F", "not not T", "T T", "T and", "and T", "or", "T or", "screen or T", "screen and T or T", "screen T",
        "not", "only", "only T", "only not screen", "layer", "not and", "()T", "T)", "[T]", "{T}", "screen;", "T and(width)", "not(width)", "a b", "(width:1px"] {
        let source = named(source);
        let (now, ever, own) = read(&source, window());
        if source == "(width:1px" { assert_eq!((now, own.as_str()), (Some(false), "(width: 1px)")); continue; }
        assert_eq!((now, ever, own.as_str()), (Some(false), vec![false], "not all"), "{source}");
    }
}

#[test]
fn an_error_ends_at_the_next_comma_outside_of_blocks() {
    for (source, own) in [
        ("(example, all,), speech", "not all, speech"), ("&test, speech", "not all, speech"), ("(example, speech", "not all"), ("screen,", "screen, not all"), (",", "not all, not all"),
        ("[a, all], all", "not all, all"), ("f(a, all), all", "not all, all"), ("'a, all', all", "not all, all"), ("(a), all", "not all, all"), ("a), all", "not all, all"), ("'a\n, all", "not all, all"),
    ] { assert_eq!(text(source), own, "{source}"); }
    assert_eq!(read("", window()), (None, vec![], String::new()));
    assert_eq!(read(" /* none */ \n", window()).0, None);
}

#[test]
fn types_have_no_effect_when_unknown() {
    for (source, expected, own) in [("all", true, "all"), ("SCREEN", true, "screen"), ("print", false, "print"), ("tv", false, "tv"), ("not tv", true, "not tv"), ("only screen", true, "only screen"),
        ("not all", false, "not all"), ("only all and (width)", true, "only all and (width)"), ("all and (width)", true, "(width)"), ("not all and (width: 1px)", true, "not all and (width: 1px)"),
        ("s\\63 reen", true, "s\\63 reen"), ("scr/**/een", false, "not all"), ("screen/**/and/**/(width)", true, "screen and (width)"), ("-1a", false, "not all"), ("--a", false, "--a")] {
        assert_eq!((says(source), text(source).as_str()), (expected, own), "{source}");
    }
}

#[test]
fn lengths_numbers_and_ratios_compare_in_every_form() {
    for (source, expected, own) in [
        ("(width: 640px)", true, "(width: 640px)"), ("( MIN-WIDTH : 40EM )", true, "(min-width: 40em)"), ("(min-width: 40.01em)", false, "(min-width: 40.01em)"), ("(max-width: +6.40E2PX)", true, "(max-width: 640px)"),
        ("(width >= 40rem)", true, "(width >= 40rem)"), ("(40rem > width)", false, "(40rem > width)"), ("(1px < width <= 640px)", true, "(1px < width <= 640px)"), ("(900px > width >= 641px)", false, "(900px > width >= 641px)"),
        ("(640px = width)", true, "(640px = width)"), ("(width<900px)", true, "(width < 900px)"),
        // A window is never narrower than nothing.
        ("(width <= -100px)", false, "(width <= -100px)"), ("(height > -100px)", true, "(height > -100px)"), ("(min-width: -1px)", true, "(min-width: -1px)"), ("(max-width: -1px)", false, "(max-width: -1px)"),
        ("(width: 0)", false, "(width: 0px)"), ("(max-width: 1e999px)", true, "(max-width: 340282346638528860000000000000000000000px)"), ("(min-width: 0)", true, "(min-width: 0px)"),
        ("(min-width: 80ex)", true, "(min-width: 80ex)"), ("(min-width: 6in)", true, "(min-width: 6in)"), ("(min-width: 17cm)", false, "(min-width: 17cm)"), ("(max-width: 480pt)", true, "(max-width: 480pt)"),
        ("(min-width: 100vw)", true, "(min-width: 100vw)"), ("(height: 100vmin)", true, "(height: 100vmin)"), ("(min-width: calc(30em + 160px))", true, "(min-width: calc(30em + 160px))"),
        ("(width < calc( 1px * 640 ))", false, "(width < calc( 1px * 640 ))"),
        ("(aspect-ratio: 4/3)", true, "(aspect-ratio: 4 / 3)"), ("(min-aspect-ratio: 16 / 9)", false, "(min-aspect-ratio: 16 / 9)"), ("(aspect-ratio > 1)", true, "(aspect-ratio > 1 / 1)"), ("(1/1 < aspect-ratio < 3/2)", true, "(1 / 1 < aspect-ratio < 3 / 2)"),
        ("(aspect-ratio < 1/0)", true, "(aspect-ratio < 1 / 0)"), ("(aspect-ratio >= 0/0)", false, "(aspect-ratio >= 0 / 0)"),
        ("(color)", true, "(color)"), ("(min-color: 8)", true, "(min-color: 8)"), ("(color > 8)", false, "(color > 8)"), ("(color-index)", false, "(color-index)"), ("(monochrome: 0)", true, "(monochrome: 0)"), ("(color: -1)", false, "(color: -1)"),
    ] {
        assert_eq!((says(source), text(source).as_str()), (expected, own), "{source}");
        assert_eq!(says(own), expected, "{own}");
    }
    for body in ["min-width", "max-color", "min-width > 1px", "width == 1px", "width > = 1px", "width >= 2", "width: 1", "width: 1%", "width: 1px 2px", "width:", ": 1px", "width: a", "width: 640remx", "1px < 2px", "width > height",
        "1px < width > 2px", "1px = width = 2px", "1px < width = 2px", "0 < 1px < width < 2px", "color: 8.0", "color: 1e1", "color: 8px", "color:20example", "aspect-ratio: -4/3", "aspect-ratio: 4/", "aspect-ratio: 4 3",
        "min-orientation: portrait", "min-grid: 0", "width: calc(1px + 1%)", "width: calc(1)", "width: min(1px, 2px) 1px", "--a: 1", "unknown", "", " ", "'width'", "width!"] {
        let source = format!("not ({body})");
        assert!(!says(&source) && text(&source) == "not all", "{body}");
    }
}

#[test]
fn words_describe_the_screen_the_pointer_and_missing_settings() {
    for (name, yes, others, alone) in [
        ("orientation", "landscape", &["portrait"][..], true), ("hover", "hover", &["none"], true), ("any-hover", "hover", &["none"], true), ("pointer", "fine", &["none", "coarse"], true), ("any-pointer", "fine", &["none", "coarse"], true),
        ("prefers-color-scheme", "light", &["dark"], true), ("forced-colors", "none", &["active"], false), ("inverted-colors", "none", &["inverted"], false),
        ("prefers-reduced-motion", "no-preference", &["reduce"], false), ("prefers-reduced-transparency", "no-preference", &["reduce"], false), ("prefers-reduced-data", "no-preference", &["reduce"], false),
        ("prefers-contrast", "no-preference", &["less", "more", "custom"], false), ("update", "fast", &["none", "slow"], true), ("scan", "progressive", &["interlace"], true),
        ("overflow-block", "scroll", &["none", "paged"], true), ("overflow-inline", "scroll", &["none"], true), ("color-gamut", "srgb", &["p3", "rec2020"], true),
        ("dynamic-range", "standard", &["high"], true), ("video-dynamic-range", "standard", &["high"], true), ("grid", "0", &["1"], false),
    ] {
        assert_eq!(says(&format!("({name})")), alone, "{name}");
        assert!(says(&format!("({}: {})", name.to_uppercase(), yes.to_uppercase())), "{name}");
        for other in others { assert!(!says(&format!("({name}: {other})")) && says(&format!("not ({name}: {other})")), "{name} {other}"); }
        for bad in ["sideways", "2", "1px", "'none'"] { assert_eq!(text(&format!("({name}: {bad})")), "not all", "{name} {bad}"); }
        assert_eq!(text(&format!("({name} > 1)")), "not all", "{name}");
    }
    let without = |hover| Some(MediaEnvironment { hover, ..window().unwrap() });
    for (hover, none, some) in [(Hover::None, true, false), (Hover::Unknown, false, false)] {
        for name in ["hover", "pointer"] {
            assert_eq!(read(&format!("({name}: none)"), without(hover)).0, Some(none));
            assert_eq!(read(&format!("({name})"), without(hover)).0, Some(some));
        }
    }
}

#[test]
fn a_query_without_a_window_can_still_match_later() {
    for (source, now, ever) in [
        ("(min-width: 1px)", false, true), ("not (min-width: 1px)", false, true), ("screen and (min-width: 1px)", false, true), ("print and (min-width: 1px)", false, false), ("print", false, false), ("all", true, true),
        ("(min-width: 1px) or (color)", true, true), ("(future) or (min-width: 1px)", false, true), ("(future) and (min-width: 1px)", false, false), ("(prefers-color-scheme: dark)", false, false), ("(max-width: 1px) and (monochrome)", false, false), ("(min-width: 50vw)", false, true),
    ] {
        let (is, can, _) = read(source, None);
        assert_eq!((is, can), (Some(now), vec![ever]), "{source}");
    }
    // The text of a part that is not known stays where the rest can decide.
    assert_eq!(text("( Future  Thing ) OR (Width)"), "( Future  Thing ) or (width)");
    assert_eq!(text("f(1, 2) or (width)"), "f(1, 2) or (width)");
    assert_eq!(text("(future"), "not all");
    assert_eq!(text("(width) or (future"), "(width) or (future)");
}

#[test]
fn deep_and_long_conditions_end() {
    let deep = |depth: usize| format!("{}(width){}", "(".repeat(depth), ")".repeat(depth));
    assert!(says(&deep(DEPTH)) && !says(&deep(DEPTH + 1)) && !says(&deep(200_000)));
    assert!(says(&format!("{} or (width)", deep(200_000))));
    let start = std::time::Instant::now();
    let long = "(future) or ".repeat(100_000) + "(width)";
    assert!(says(&long) && says(&("print,".repeat(100_000) + "all")));
    assert!(!says(&"not ".repeat(100_000)) && !says(&"(not ".repeat(100_000)));
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn only_a_known_density_makes_the_resolution_a_feature() {
    let source = "(min-resolution: 1.5dppx)";
    let at = |density| { let mut now = None; queries_at(source, window(), density, false, |value, _, _| now = value); now };
    assert_eq!((at(Some(2.0)), at(Some(1.0)), at(None)), (Some(true), Some(false), None));
    assert_eq!(read(source, window()), (Some(false), vec![false], "not all".to_owned()));
}
