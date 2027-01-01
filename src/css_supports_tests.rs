use super::super::{compute, font_faces, StylesheetLimits, StylesheetUsage};
use super::*;

const RED: u32 = 0xff0000;
const BLUE: u32 = 0x0000ff;

/// The color of the paragraph, which is black without a rule.
fn color(sheet: &str) -> u32 {
    let doc = crate::html::parse(&format!("<style>{sheet}</style><body><p class=c>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "class").is_some()).unwrap();
    compute(&doc, &std::collections::HashMap::new())[node].color
}

#[test]
fn rules_apply_when_the_browser_does_what_the_condition_asks() {
    for (condition, holds) in [
        ("(display:grid)", true), ("(display: grid)", true), ("not (display:grid)", false), ("(float:middle)", false), ("not (float:middle)", true),
        ("(display:grid) and (not (float:middle))", true), ("(float:middle) or (color:red)", true), ("(display:grid) and (float:middle)", false),
        ("((display:grid))", true), ("(--a:b)", true), ("(width:calc(1px + 2px))", true), ("(width:var(--a))", true), ("(gap:1px)", true),
        ("(content:\"}\") or (color:red)", true), ("/**/(/**/display/**/:/**/grid)", true), ("(DISPLAY:GRID)", true), ("(display:grid !important)", true),
        ("selector(a > b)", true), ("selector(:nothing)", false), ("not selector(:nothing)", true), ("font-format(woff2)", true), ("font-tech(color-COLRv1)", true), ("font-tech(palettes)", false),
        // For later standards, and what does not follow the grammar.
        ("nothing(1)", false), ("not nothing(1)", true), ("(nothing 1)", false), ("not (nothing 1)", true), ("", false), ("display:grid", false), ("not", false), ("not(display:grid)", false),
        ("(display:grid) and (color:red) or (width:1px)", false), ("(display:grid) and", false), ("(display:grid", false), ("(display:grid;color:red)", false), ("(display:grid) (color:red)", false),
        // The page does not turn or scale elements.
        ("(transform:translate(1px))", true), ("(transform:rotate(1deg))", false), ("(transform:scaleX(2))", false),
    ] {
        assert_eq!(rule(condition), holds, "{condition}");
        // Text in a style element ends at the end of the block that is open.
        if condition == "(display:grid" { continue; }
        assert_eq!(color(&format!("p{{color:blue}}@supports {condition}{{p{{color:red}}}}")), if holds { RED } else { BLUE }, "{condition}");
    }
    for (sheet, expected) in [
        ("@supports(display:grid){p{color:red}}", RED), ("@SUPPORTS (display:grid){p{color:red}}", RED), (r"@\73upports (display:grid){p{color:red}}", RED),
        ("@supports (display:grid){p{color:blue}}p{color:red}", RED), ("p{color:red}@supports (display:grid){p{color:blue}", BLUE),
        ("p{color:blue}@supports (display:grid);p{color:red}", RED), ("p{color:blue}@supports-x (display:grid){p{color:red}}", BLUE),
    ] { assert_eq!(color(sheet), expected, "{sheet}"); }
}

#[test]
fn conditions_layers_and_media_stand_inside_of_each_other() {
    for (sheet, expected) in [
        ("p{color:blue}@media screen{@supports (display:grid){p{color:red}}}", RED), ("p{color:blue}@media print{@supports (display:grid){p{color:red}}}", BLUE),
        ("p{color:blue}@supports (display:grid){@media print{p{color:red}}}", BLUE), ("p{color:blue}@supports (float:middle){@media screen{p{color:red}}}", BLUE),
        ("p{color:blue}@supports (display:grid){@supports (float:middle){p{color:red}}}", BLUE), ("@supports (float:middle){@supports (display:grid){p{color:blue}}p{color:blue}}p{color:red}", RED),
        ("@supports (display:grid){@layer a{p.c{color:blue}}}p{color:red}", RED),
        // Only a block whose condition holds gives an order of layers.
        ("@supports (display:grid){@layer b,a;}@layer a{p{color:red}}@layer b{p{color:blue}}", RED), ("@supports (float:middle){@layer b,a;}@layer a{p{color:red}}@layer b{p{color:blue}}", BLUE),
    ] { assert_eq!(color(sheet), expected, "{sheet}"); }
    let faces = font_faces("@supports (display:grid){@font-face{font-family:A;src:url(a)}}@supports not (display:grid){@font-face{font-family:B;src:url(b)}}");
    assert_eq!(faces.iter().map(|face| &*face.family).collect::<Vec<_>>(), ["A"]);
}

#[test]
fn blocks_count_with_what_is_in_them() {
    let count = |source: &str| StylesheetLimits::default().accept(source, StylesheetUsage::default()).unwrap().rules;
    assert_eq!(count("@supports (float:middle){p{}q{}}"), 3);
    let few = StylesheetLimits { rules: 2, ..StylesheetLimits::default() };
    assert!(few.accept("@supports (float:middle){p{}q{}}", StylesheetUsage::default()).is_err());
    // Nesting costs no stack.
    let deep = format!("p{{color:blue}}{}p{{color:red}}{}", "@supports (display:grid){".repeat(5000), "}".repeat(5000));
    assert_eq!(color(&deep), RED);
}

#[test]
fn the_properties_are_in_the_order_of_their_bytes() { assert!(PROPERTIES.windows(2).all(|pair| pair[0] < pair[1])); }

#[test]
fn an_opaque_color_replaces_an_earlier_one() {
    let mut count = 0;
    for value in ["red", "#123", "#123f", "#1238", "#010203", "#040506", "rgb(1 2 3)", "rgb(1 2 3 / .5)", "rgb(1 2 3 / 1)", "rgba(1,2,3,0)", "hsl(20 50% 50%)", "lab(50% 20 20)", "color(srgb 1 0 0)",
        "color-mix(in srgb, red, blue)", "color-mix(in srgb, red, transparent)", "transparent", "currentcolor", "canvas", "RED", "re/**/d", "none", "red blue", "light-dark(red, blue)"] {
        if !opaque(value) { continue; }
        count += 1;
        for name in ["color", "background-color", "background"] { assert!(replaces(name, value), "{name}: {value}"); }
    }
    assert!((8..18).contains(&count), "{count}");
}

#[test]
fn what_changes_a_page_is_supported_and_what_does_not_is_not() {
    use super::super::{compute_with_environment_and_properties, property_table, HashMap, Style};
    let look = |sheet: &str| {
        let document = crate::html::parse(&format!("<!doctype html><style>{sheet}</style><div id=t>a</div>"));
        let node = (0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some("t")).unwrap();
        let cascade = compute_with_environment_and_properties(&document, &HashMap::new(), None, None);
        let mut style = Style::clone(&cascade.styles[node]);
        style.sized = [false; 2];
        format!("{:?} {:?} {style:?}", cascade.computed_properties.read_touch_action(node), cascade.computed_properties.read_opacity(node))
    };
    let values = ["none", "auto", "normal", "0", "1", "5", "-3", "0.5", "1px", "-1px", "7%", "2em", "1px 2px", "1px 2px 3px 4px", "1px 2px 3px 4px 5px", "#123456", "red", "currentcolor",
        "transparent", "#12345678", "url(a.png)", "url(a.png) red", "a.png", "solid", "dashed", "2px solid red", "center", "start", "end", "flex-end", "space-between", "hidden", "visible",
        "scroll", "clip", "block", "flex", "grid", "table", "contents", "relative", "fixed", "sticky", "border-box", "content-box", "padding-box", "contain", "cover", "left", "right top",
        "repeat-x", "row", "column wrap", "wrap", "nowrap", "bold", "700", "1200", "italic", "oblique 20deg", "small-caps", "Arial", "italic 20px Arial", "\"smcp\"", "square", "disc", "underline",
        "underline dotted", "pre", "break-all", "anywhere", "strict", "compact", "math-auto", "add(1)", "auto-add", "translateX(5px)", "rotate(20deg)", "scale(2)", "pan-x", "pixelated", "isolate",
        "2 / 3", "span 2", "10px 20px", "repeat(2,1fr)", "fit-content", "min-content", "calc(1px + 2px)", "calc(1px + 2)", "thin", "1px 2px 3px", "bogus", "1px bogus", "", ")", "a b c"];
    let mut wrong = Vec::new();
    let plain = look("");
    let names = PROPERTIES.iter().copied().chain(property_table::LONGHANDS.iter().filter(|longhand| longhand.take.is_some()).map(|longhand| longhand.name)).collect::<std::collections::BTreeSet<_>>();
    for name in names {
        let start = look(&format!("#t{{{name}:initial}}"));
        for value in values {
            let (ours, above) = (look(&format!("#t{{{name}:{value}}}")), look(&format!("#t{{{name}:initial;{name}:{value}}}")));
            let follows = ours != plain || above != start;
            // A value that leaves the look as it is says nothing.
            // Of a line only its place is drawn, and the reader of opacity
            // does not tell a calculation of another kind from a long one.
            let known = matches!((name, value), ("text-decoration", "underline dotted") | ("opacity", "calc(1px + 2px)" | "calc(1px + 2)"));
            if follows && !known && !declaration(name, value) { wrong.push(format!("{name}: {value} works")); }
        }
    }
    assert!(wrong.is_empty(), "{} wrong\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn properties_of_drawings_grids_and_formulas_have_their_values() {
    for (name, right, wrong) in [
        ("stroke-width", "2px", "2 px"), ("stroke-dasharray", "1 2, 3", "a"), ("stroke-linecap", "round", "circle"), ("stroke-linejoin", "bevel", "1"), ("fill-opacity", "50%", "2px"),
        ("fill-rule", "EvenOdd", "odd"), ("clip-rule", "nonzero", "0"), ("cx", "10%", "a"), ("r", "5px", "-5px"), ("rx", "auto", "round"), ("text-anchor", "middle", "center"),
        ("stop-color", "red", "reddish"), ("paint-order", "stroke fill", "fill fill"), ("vector-effect", "non-scaling-stroke", "none none"), ("marker-end", "url(#a)", "a"),
        ("marker", "none", "5"), ("grid-column", "1 / span 2", "1 / 2 / 3"), ("grid-column-start", "-1", "0"), ("grid-column-end", "auto", "1px"), ("math-depth", "add(2)", "2.5"),
        ("math-style", "compact", "small"), ("math-shift", "normal", "none"), ("text-transform", "math-auto", "math"),
    ] {
        for (value, wanted) in [(right, true), (wrong, false), ("", false), ("var(--a)", true), ("inherit", true)] {
            assert_eq!(rule(&format!("({name}:{value})")), wanted, "{name}: {value}");
        }
    }
    // A page has to show its replacement for what only drawings follow.
    for text in ["filter:none", "clip-path:none", "mask:none", "mix-blend-mode:multiply", "text-emphasis-skip:spaces", "transform-origin:0 0"] {
        assert!(!rule(&format!("({text})")), "{text}");
    }
    assert!(DRAWING.is_sorted() && PROPERTIES.is_sorted());
}
