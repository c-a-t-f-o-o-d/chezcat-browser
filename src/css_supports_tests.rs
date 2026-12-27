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
        ("(display:grid)", true), ("(display: grid)", true), ("not (display:grid)", false), ("(float:left)", false), ("not (float:left)", true),
        ("(display:grid) and (not (float:left))", true), ("(float:left) or (color:red)", true), ("(display:grid) and (float:left)", false),
        ("((display:grid))", true), ("(--a:b)", true), ("(width:calc(1px + 2px))", true), ("(width:var(--a))", true), ("(gap:1px)", true),
        ("(content:\"}\") or (color:red)", true), ("/**/(/**/display/**/:/**/grid)", true), ("(DISPLAY:GRID)", true), ("(display:grid !important)", true),
        ("selector(a > b)", true), ("selector(:nothing)", false), ("not selector(:nothing)", true), ("font-format(woff2)", true), ("font-tech(color-COLRv1)", false),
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
        ("p{color:blue}@supports (display:grid){@media print{p{color:red}}}", BLUE), ("p{color:blue}@supports (float:left){@media screen{p{color:red}}}", BLUE),
        ("p{color:blue}@supports (display:grid){@supports (float:left){p{color:red}}}", BLUE), ("@supports (float:left){@supports (display:grid){p{color:blue}}p{color:blue}}p{color:red}", RED),
        ("@supports (display:grid){@layer a{p.c{color:blue}}}p{color:red}", RED),
        // Only a block whose condition holds gives an order of layers.
        ("@supports (display:grid){@layer b,a;}@layer a{p{color:red}}@layer b{p{color:blue}}", RED), ("@supports (float:left){@layer b,a;}@layer a{p{color:red}}@layer b{p{color:blue}}", BLUE),
    ] { assert_eq!(color(sheet), expected, "{sheet}"); }
    let faces = font_faces("@supports (display:grid){@font-face{font-family:A;src:url(a)}}@supports not (display:grid){@font-face{font-family:B;src:url(b)}}");
    assert_eq!(faces.iter().map(|face| &*face.family).collect::<Vec<_>>(), ["A"]);
}

#[test]
fn blocks_count_with_what_is_in_them() {
    let count = |source: &str| StylesheetLimits::default().accept(source, StylesheetUsage::default()).unwrap().rules;
    assert_eq!(count("@supports (float:left){p{}q{}}"), 3);
    let few = StylesheetLimits { rules: 2, ..StylesheetLimits::default() };
    assert!(few.accept("@supports (float:left){p{}q{}}", StylesheetUsage::default()).is_err());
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
