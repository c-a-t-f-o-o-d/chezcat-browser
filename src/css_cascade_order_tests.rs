//! The order of declarations by CSS Cascade 5, 6.1 to 6.5: origin and
//! importance, the element itself, layers, specificity and place.
use super::*;

const RED: u32 = 0xff0000;
const BLUE: u32 = 0x0000ff;

fn styled(markup: &str, environment: Option<MediaEnvironment>) -> Style {
    let mut document = crate::html::parse(&format!("<!doctype html>{markup}"));
    document.media_environment = environment;
    let node = (0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some("t")).expect("no element");
    compute(&document, &HashMap::new())[node].clone()
}

/// The color of an element, in a sheet where RED and BLUE stand for rules.
fn color(sheet: &str) -> u32 {
    styled(&format!("<style>{}</style><p id=t>a</p>", sheet.replace("RED", "#t{color:#f00}").replace("BLUE", "#t{color:#00f}")), None).color
}

#[test]
fn a_layer_rule_has_lists_of_names() {
    let paths = |names: &[&[&str]]| Some(names.iter().map(|path| path.iter().map(|name| name.to_string()).collect::<Vec<_>>()).collect::<Vec<_>>());
    for (rule, statement, wanted) in [
        ("@layer a", true, paths(&[&["a"]])), ("@layer a", false, paths(&[&["a"]])), ("@LAYER a.b.c", false, paths(&[&["a", "b", "c"]])),
        (r"@\6c ayer a", true, paths(&[&["a"]])), ("@layer/**/a/**/.b , /* c */ d ", true, paths(&[&["a", "b"], &["d"]])),
        (r"@layer \61 .b", true, paths(&[&["a", "b"]])), (r"@layer a\.b", true, paths(&[&["a.b"]])), (r"@layer \31 st", true, paths(&[&["1st"]])),
        ("@layer --x, _y, \u{e9}", true, paths(&[&["--x"], &["_y"], &["\u{e9}"]])), ("@layer default,none,Default", true, paths(&[&["default"], &["none"], &["Default"]])),
        ("@layer", false, paths(&[&[]])), ("@layer /**/ ", false, paths(&[&[]])), ("@layer", true, None),
        ("@layer a,b", false, None), ("@layer a .b", true, None), ("@layer a. b", true, None), ("@layer a..b", true, None), ("@layer .a", true, None),
        ("@layer a.", true, None), ("@layer a,", true, None), ("@layer ,a", true, None), ("@layer 1", true, None), ("@layer a b", true, None),
        ("@layer a()", true, None), ("@layer 'a'", true, None), ("@layer(a)", true, None), ("@layer a,INITIAL", true, None), ("@layer a.inherit", true, None),
        ("@layer unset", false, None), ("@layer revert", true, None), (r"@layer revert-\6c ayer", true, None), ("@layers a", true, None), ("@media a", true, None),
    ] { assert_eq!(layer_names(rule, statement), wanted, "{rule}"); }
}

#[test]
fn equal_paths_are_one_layer() {
    for (sheet, wanted) in [
        ("@layer a,b;@layer b{RED}@layer a{BLUE}", RED),
        ("@layer default,theme;@layer theme{RED}@layer default{BLUE}", RED),
        (r"@layer \61,b;@layer b{RED}@layer a{BLUE}", RED),
        ("@layer a.b,x;@layer x{RED}@layer a{@layer b{BLUE}}", RED),
        // A point in a name does not divide it, and names keep their case.
        (r"@layer a\.b,x;@layer x{RED}@layer a.b{BLUE}", BLUE),
        ("@layer A,x;@layer x{RED}@layer a{BLUE}", BLUE),
        // A name inside of a layer is not the one outside.
        ("@layer base,framework;@layer base{RED}@layer framework{@layer base{BLUE}}", BLUE),
        ("@layer framework,base;@layer base{RED}@layer framework{@layer base{BLUE}}", RED),
        // Layers without a name are different ones, and so are those in them.
        ("@layer{@layer a,b;}@layer{@layer b{RED}@layer a{BLUE}}", BLUE),
        ("@layer{@layer a,b;@layer b{RED}@layer a{BLUE}}", RED),
        // An invalid rule names no layer, and its block is dropped.
        ("@layer a{RED}@layer inherit{BLUE}", RED), ("@layer a{RED}@layer x.unset{BLUE}", RED), ("@layer a{RED}@layer x,y{BLUE}", RED),
        ("@layer b,initial;@layer a{RED}@layer b{BLUE}", BLUE),
    ] { assert_eq!(color(sheet), wanted, "{sheet}"); }
}

#[test]
fn layers_follow_their_first_declaration_with_nested_ones_first() {
    // The example of 6.4.3: reset.type, reset, framework.theme, framework, none.
    let places = ["@layer reset.type{X}", "@layer reset{X}", "@layer framework{@layer theme{X}}", "@layer framework{X}", "X"];
    let names = "@layer reset.type;@layer framework{@layer theme;}@layer reset;";
    for low in 0..places.len() {
        for high in low + 1..places.len() {
            let (low, high) = (places[low], places[high]);
            for (first, second) in [(low, high), (high, low)] {
                let sheet = |low_word: &str, high_word: &str, end: &str| {
                    let rule = |place: &str| place.replace('X', &format!("#t{{color:{}{end}}}", if place == low { low_word } else { high_word }));
                    color(&format!("{names}{}{}", rule(first), rule(second)))
                };
                assert_eq!(sheet("#00f", "#f00", ""), RED, "{first}{second}");
                assert_eq!(sheet("#f00", "#00f", "!important"), RED, "important {first}{second}");
            }
        }
    }
}

/// Where a color can come from, from the weakest to the strongest place.
const LADDER: &[(&str, &str)] = &[
    ("parent", ""), ("attribute", ""),
    ("sheet", "@layer a{#t#t{color:X}}"), ("sheet", "@layer b.c{#t{color:X}}"), ("sheet", "@layer b{*{color:X}}"), ("sheet", "@layer b{mi{color:X}}"),
    ("sheet", "*{color:X}"), ("sheet", "mi{color:X}"), ("sheet", ".k{color:X}"), ("sheet", "math>.k{color:X}"), ("sheet", "#t{color:X}"),
    ("style", "color:X"),
    ("sheet", "*{color:X!important}"), ("sheet", "#t{color:X!important}"), ("sheet", "@layer b{*{color:X!important}}"), ("sheet", "@layer b{#t{color:X!important}}"),
    ("sheet", "@layer b.c{*{color:X!important}}"), ("sheet", "@layer a{*{color:X!important}}"),
    ("style", "color:X!important"),
];

#[test]
fn each_stronger_key_wins_in_every_order_of_the_text() {
    for low in 0..LADDER.len() {
        for high in low + 1..LADDER.len() {
            for (first, second) in [(low, high), (high, low)] {
                let (mut sheet, mut parent, mut own, mut style) = (String::from("@layer a,b.c,b;"), String::new(), String::new(), String::new());
                for at in [first, second] {
                    let value = if at == high { "#f00" } else { "#00f" };
                    match LADDER[at] {
                        ("parent", _) => parent = format!("style='color:{value}'"),
                        ("attribute", _) => own = format!("mathcolor='{value}'"),
                        ("style", text) => style += &format!("{};", text.replace('X', value)),
                        (_, text) => sheet += &text.replace('X', value),
                    }
                }
                let markup = format!("<style>{sheet}</style><math {parent}><mi id=t class=k {own} style='{style}'>a</mi></math>");
                assert_eq!(styled(&markup, None).color, RED, "{markup}");
            }
        }
    }
    // The look that the browser gives an element is weaker than any rule.
    assert_eq!(styled("<style>@layer a{*{font-weight:300}}</style><h1 id=t>a</h1>", None).font_weight, 300);
}

#[test]
fn the_last_of_equal_declarations_wins() {
    let red = "#t{color:#f00}";
    let blue = "#t{color:#00f}";
    for (sheets, wanted) in [
        (format!("<style>{red}{blue}</style>"), BLUE), (format!("<style>{blue}{red}</style>"), RED), ("<style>#t{color:#f00;color:#00f}</style>".into(), BLUE),
        ("<style>#t{color:#f00;color:#00f;color:bogus}</style>".into(), BLUE), (format!("<style>{red}</style><style>{blue}</style>"), BLUE),
        (format!("<style>{blue}</style><div><style>{red}</style></div>"), RED), ("<style>p#t{color:#f00}#t{color:#00f}</style>".into(), RED),
        ("<style>#t,p#t{color:#f00}#t{color:#00f}</style>".into(), RED),
    ] { assert_eq!(styled(&format!("{sheets}<p id=t>a</p>"), None).color, wanted, "{sheets}"); }
}

#[test]
fn only_true_conditions_give_layers_a_place() {
    let sheet = "@media (min-width:600px){@layer layout{p{margin:0}}}@layer theme,layout;@layer theme{RED}@layer layout{BLUE}"
        .replace("RED", "#t{color:#f00}").replace("BLUE", "#t{color:#00f}");
    let at = |width: f64| styled(&format!("<style>{sheet}</style><p id=t>a</p>"), Some(MediaEnvironment { width, height: 400.0, hover: Hover::Hover })).color;
    // In a wide window the layer in the condition is declared first.
    assert_eq!([at(700.0), at(500.0)], [RED, BLUE]);
    for (sheet, wanted) in [
        ("@supports (display:block){@layer b;}@layer a,b;@layer a{RED}@layer b{BLUE}", RED),
        ("@supports (display:bogus){@layer b;}@layer a,b;@layer a{BLUE}@layer b{RED}", RED),
        ("@media print{@layer b{BLUE}}@layer a,b;@layer a{BLUE}@layer b{RED}", RED),
        ("@media screen{@layer b{@media print{@layer x;}@layer y{RED}@layer x{BLUE}}}", BLUE),
    ] { assert_eq!(color(sheet), wanted, "{sheet}"); }
}

#[test]
fn only_a_table_element_has_space_between_its_cells_by_itself() {
    let spacing = |markup: &str| styled(markup, None).border_spacing.map(|length| match length { Length::Px(size) => size, other => panic!("{other:?}") });
    for (markup, wanted) in [
        ("<table id=t></table>", [2.0; 2]), ("<p id=t>a</p>", [0.0; 2]), ("<div style='display:table' id=t></div>", [0.0; 2]),
        ("<table><tr><td id=t>a</table>", [2.0; 2]), ("<table style='border-spacing:7px'><tr><td><table id=t></table></table>", [2.0; 2]),
        ("<div style='border-spacing:7px'><div id=t></div></div>", [7.0; 2]), ("<table id=t cellspacing=5></table>", [5.0; 2]),
        ("<table id=t style='border-spacing:initial'></table>", [0.0; 2]), ("<table id=t style='border-spacing:unset'></table>", [0.0; 2]),
        ("<table id=t cellspacing=5 style='border-spacing:revert'></table>", [2.0; 2]), ("<table><tr><td><math id=t></math></table>", [0.0; 2]),
        ("<style>*{border-spacing:3px 4px}</style><table id=t></table>", [3.0, 4.0]),
    ] { assert_eq!(spacing(markup), wanted, "{markup}"); }
}
