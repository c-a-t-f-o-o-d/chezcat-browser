//! Whole values: what each property takes, and that it refuses the rest.
//! https://www.w3.org/TR/css-values-4/#component-combinators
use super::*;
use super::super::*;

/// The computed style of a box, as text.
fn style(declarations: &str) -> String {
    let doc = crate::html::parse(&format!("<html><head><style>#a{{{declarations}}}</style></head><body><p id=a>x</p></body></html>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
    let out = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    format!("{:?} {:?} {:?} {:?}", out.styles[node], out.computed_properties.read_opacity(node), out.computed_properties.read_transform(node), out.computed_properties.read_font_size(node))
}

/// A property, values with an effect and values that are not valid.
const PROPERTIES: &[(&str, &[&str], &[&str])] = &[
    ("display", &["inline", "flex", "none", "inline-block", "grid", "list-item"], &["block block", "foo", "flex 1"]),
    ("position", &["relative", "sticky", "fixed"], &["relative absolute", "foo"]),
    ("flex", &["1", "none", "auto", "1 2", "1 2 10px", "10px", "1 10px", "10px 1", "10px 1 2"], &["1 2 3 4", "1 10px 2", "-1", "1 none", "1,2"]),
    ("flex-flow", &["wrap", "row wrap", "wrap row", "column-reverse nowrap"], &["row row", "row wrap wrap", "wrap nowrap"]),
    ("flex-grow", &["1.5"], &["-1", "1px", "1 1"]),
    ("order", &["1", "-5", "+3"], &["1.0", "a", "1 2"]),
    ("gap", &["1px", "1px 2%", "normal 3px"], &["1px 2px 3px", "-1px", "1px,2px", "auto"]),
    ("margin", &["1px", "1px 2px", "1px auto 3px", "1px 2px 3px 4px", "-1px"], &["1px 2px 3px 4px 5px", "1px,2px", "1", "none"]),
    ("padding", &["1px", "1px 2% 3em 4px"], &["-1px", "auto", "1px 2px 3px 4px 5px"]),
    ("inset", &["1px", "auto 2px", "1px 2px 3px 4px"], &["1px 2px 3px 4px 5px", "none"]),
    ("border", &["1px solid red", "red solid 1px", "solid 1px red", "solid", "red", "1px", "0"], &["1px 2px", "solid solid", "red blue", "1px solid red x", "1px,solid", "-1px solid"]),
    ("border-top", &["2px solid", "solid red"], &["solid dotted", "1px 1px"]),
    ("border-width", &["1px", "thin medium thick 0"], &["1px 2px 3px 4px 5px", "-1px", "solid"]),
    ("border-style", &["solid"], &["solid x", "1px", "solid dotted double groove inset"]),
    ("border-color", &["red", "red blue #fff rgb(1 2 3)"], &["red blue green black white", "1px"]),
    ("border-radius", &["1px", "1px 2px 3px 4px"], &["1px /", "/ 1px", "1px 2px 3px 4px 5px", "1px / 2px / 3px", "-1px"]),
    ("border-spacing", &["1px", "1px 2px"], &["1px 2px 3px", "-1px", "1%"]),
    ("background", &["red", "url(a.png)", "url(a.png) no-repeat", "center / cover url(a.png)"], &["red blue", "red, url(a.png)", "url(a.png) / cover", "cover", "1px 2px 3px red", "no-repeat repeat-x repeat", "url(a.png) url(b.png)", "red,,blue", ",red"]),
    ("background-color", &["red", "currentcolor"], &["red blue", "none", "#12345"]),
    ("background-image", &["url(a.png)"], &["red", "url(a.png) url(b.png)", "linear-gradient(red)", "linear-gradient(red blue)", "linear-gradient(to, red, blue)", "linear-gradient(red,,blue)", "linear-gradient(to right right, red, blue)", "linear-gradient(red, blue,)"]),
    ("background-position", &["left", "center", "1px", "1px 2%", "right 3px bottom 4px", "right 3px center", "bottom 3px right"], &["top top", "left right", "1px left", "top 1px", "1px 2px 3px", "left 1px 2px", "left 1px top 2px 3px", "1px left 2px"]),
    ("background-size", &["cover", "contain", "1px", "1px auto"], &["cover cover", "-1px", "1px 2px 3px", "auto cover"]),
    ("background-repeat", &["repeat-x", "no-repeat repeat"], &["repeat-x repeat", "repeat repeat repeat", "repeat-x repeat-y"]),
    ("background-origin", &["border-box", "padding-box, content-box"], &["text", "border-box border-box"]),
    ("background-clip", &["text", "content-box"], &["border-box text x", "margin-box"]),
    ("color", &["red", "rgb(1,2,3)", "hsl(1 2% 3%)", "#abc", "color(srgb 1 0 0)", "lab(50% 1 2)", "oklch(.5 .1 20)", "color-mix(in srgb, red, blue 20%)", "light-dark(red, blue)"], &["rgb(1,2)", "rgb(1,2,3,4,5)", "rgb(1 2,3)", "rgb(1,2 3)", "#ab", "red x", "rgb(1,2,3 / 4)", "rgb(1 2 3 4)", "hsl(1,2,3)", "rgb(1%,2,3)", "rgb(,1,2,3)", "rgb(1,,2,3)"]),
    ("font", &["12px a", "bold 12px a", "italic bold small-caps 12px/1.5 a, b", "bold italic 12px/20px \"a b\", serif", "12px / 2 a", "condensed 12px a", "normal normal 12px a", "12px a b"], &["12px", "a", "bold", "12px a,", "12px ,a", "bold bold 12px a", "12px bold a,", "12px/ a", "1.5/12px a", "12px a,,b", "italic oblique 12px a", "normal normal normal normal normal 12px a", "12"]),
    ("font-family", &["a", "\"a b\"", "a b, c", "a, serif", "sans-serif"], &["a,,b", "a \"b\"", ",a", "a,", "1a", "a 1", "\"a\" b", "inherit, a"]),
    ("font-size", &["12px", "large", "larger", "120%", "1.2em"], &["-1px", "12", "large larger", "1px 2px"]),
    ("font-weight", &["bold", "450", "lighter"], &["0", "1001", "bold 400", "1px"]),
    ("font-style", &["italic", "oblique", "oblique 10deg"], &["italic oblique", "oblique 100deg", "10deg"]),
    ("font-stretch", &["condensed", "80%"], &["-1%", "condensed 80%"]),
    ("line-height", &["1.5", "20px", "120%"], &["-1", "a", "1 2"]),
    ("letter-spacing", &["1px", "-1px"], &["1", "1px 2px"]),
    ("word-spacing", &["1px"], &["1"]),
    ("text-align", &["left", "center"], &["left right", "middle"]),
    ("text-decoration", &["underline", "underline red", "wavy underline red 2px", "underline overline"], &["underline underline", "none underline", "red blue", "1px 2px"]),
    ("content", &["none", "''", "'A' \"b\"", "attr(title)", "ATTR( data-x , 'y' )", "attr(x raw-string)", "attr(|x)", "Open-Quote 'x'no-close-quote", "close-quote no-open-quote", "contents", "'x' / 'y'", "'x'/'y' attr(z)", "'x' / ''"],
        &["auto", "x", "'x' none", "normal 'x'", "'x', 'y'", "'x' /", "/ 'x'", "'x' / open-quote", "'x' / 'y' / 'z'", "attr()", "attr(1)", "attr(x y)", "attr(x, y)", "attr(x,)", "counter()", "url(a) 'x' none"]),
    ("contain", &["style", "STYLE"], &["style style", "none style", "auto", "layout", "strict"]),
    ("counter-reset", &["a", "a 2 b -3", "reversed(a)", "Reversed( a ) 4", "a calc(1 + 1)"], &["1", "a 1.5", "a, b", "none a", "reversed(1)", "a 1 2"]),
    ("counter-increment", &["a", "a 2 b -3", "a 0"], &["1", "a 1px", "a, b", "a none", "reversed(a)"]),
    ("counter-set", &["a", "a 2 b -3"], &["1", "a 1e1", "'a'", "reversed(a) 1"]),
    ("quotes", &["none", "'a' 'b'", "'' ''", "'a' 'b' \"c\" 'd'"], &["'a'", "'a' 'b' 'c'", "a b", "auto none", "'a', 'b'", "none 'a' 'b'"]),
    ("text-overflow", &["ellipsis", "ELLIPSIS clip", "'x'", "'x' 'y'", "fade", "fade() fade(10%)", "fade(-1px)", "fade(calc(1em + 1%))"], &["none", "auto", "clip clip clip", "clip, clip", "fade(2)", "fade(red)", "fade(1px, 2px)", "x"]),
    ("text-shadow", &["1px 2px", "red 1px 2px 3px, 0 0 1px"], &["1px", "1px 2px red blue", "1px 2px,"]),
    ("text-emphasis", &["dot", "open red", "'x' blue", "red"], &["dot red open", "dot dot", "red blue"]),
    ("text-emphasis-style", &["open", "circle filled", "'x'"], &["open filled", "'x' dot"]),
    ("text-emphasis-color", &["red"], &["red blue"]),
    ("text-emphasis-position", &["under", "left over"], &["left", "over under"]),
    ("text-decoration-line", &["underline", "underline line-through"], &["none underline", "underline underline"]),
    ("text-indent", &["1px", "5%", "1px hanging", "hanging 1px each-line"], &["hanging", "1px 2px", "1px hanging hanging"]),
    ("white-space", &["nowrap", "pre", "pre-wrap", "break-spaces"], &["nowrap pre", "foo"]),
    ("overflow", &["hidden", "auto scroll", "clip"], &["hidden hidden hidden", "foo"]),
    ("visibility", &["hidden", "collapse"], &["hidden visible"]),
    ("opacity", &[".5", "50%", "-1"], &["a", "1 2", "1px"]),
    ("z-index", &["1", "-3"], &["1.5", "1px"]),
    ("transform", &["translate(1px)", "translate(1px, 2%) translateX(3px)"], &["translate()", "translate(1px,2px,3px)", "rotate(3)", "none none", "scale(1px)", "matrix(1,2,3)", "translate(1px 2px)", "rotate(1deg,2deg)", "translate(1px),rotate(3deg)"]),
    ("translate", &["1px", "1px 2px"], &["1px,2px", "none 1px", "1"]),
    ("list-style", &["square", "none", "square inside url(a.png)", "inside square", "none inside"], &["inside outside", "square circle", "none none none", "none square circle"]),
    ("list-style-image", &["url(a.png)", "url(\"A b.png\")", "src(\"a.png\")"], &["a.png", "url(a.png) none", "url(a.png) url(b.png)", "src(a.png)", "inside"]),
    ("list-style-position", &["inside", "INSIDE"], &["inside outside", "left", "inside 1px"]),
    ("marker-side", &["match-parent"], &["match-parent match-self", "left", "parent"]),
    ("list-style-type", &["decimal", "none", "upper-roman", "\"x\"", "armenian", "Own", "symbols('a')"], &["disc circle", "\"x\" \"y\"", "symbols()", "symbols('a' 1)"]),
    ("object-fit", &["cover", "contain", "scale-down"], &["cover contain"]),
    ("object-position", &["left", "1px 2px", "right 3px top 1px"], &["left left", "1px 2px 3px"]),
    ("width", &["1px", "5%", "calc(1px + 2%)"], &["none", "-1px", "1", "1px 2px"]),
    ("max-width", &["1px"], &["auto", "-1px"]),
    ("box-sizing", &["border-box"], &["padding-box"]),
    ("direction", &["rtl"], &["rtl ltr"]),
    ("grid-template-columns", &["1fr 2fr", "repeat(3, 1fr)", "auto", "min-content max-content"], &["1fr,2fr", "repeat(0, 1fr)", "repeat(1fr)", "minmax(1fr, 1px)", "[a] [b] 1px", "none 1px", "-1px", "repeat(2, repeat(2, 1fr))", "[a", "1fr]"]),
    ("grid-column", &["1", "1 / 3", "span 2", "1 / span 2", "-1"], &["0", "1 / 2 / 3", "span 0", "span", "span -1", "1 a 2", "auto 1", "1.5"]),
    ("justify-content", &["center", "space-between", "flex-start", "safe center", "start", "left", "stretch"], &["center center", "safe", "center safe", "baseline", "auto"]),
    ("align-items", &["center", "baseline", "safe end", "first baseline"], &["auto", "left", "baseline last", "center end"]),
    ("align-self", &["center", "unsafe center"], &["left", "auto center"]),
    ("justify-items", &["center", "legacy", "legacy left", "left legacy", "start"], &["auto", "legacy legacy", "legacy start"]),
    ("place-items", &["center", "center start", "stretch"], &["center start end", "auto"]),
    ("place-content", &["center", "space-between center", "start left"], &["left", "center center center"]),
    ("pointer-events", &["none"], &["none auto"]),
    ("tab-size", &["4", "10px"], &["-1", "4 4"]),
    ("hyphens", &["auto"], &["auto manual"]),
    ("word-break", &["break-all", "keep-all"], &["break-all keep-all"]),
    ("overflow-wrap", &["anywhere", "break-word"], &["anywhere break-word"]),
    ("caption-side", &["bottom"], &["bottom top"]),
    ("content-visibility", &["hidden"], &["auto hidden"]),
    ("text-align", &["center", "end", "justify", "justify-all"], &["auto", "justify-all center", "inter-word"]),
    ("text-align-all", &["center", "end", "justify"], &["auto", "justify-all", "left right"]),
    ("text-align-last", &["center", "start", "end", "justify"], &["justify-all", "auto left"]),
    ("text-justify", &["none", "inter-word", "inter-character", "distribute", "ruby"], &["justify", "none inter-word"]),
    ("text-transform", &["capitalize", "UPPERCASE", "full-width lowercase", "full-size-kana full-width capitalize", "math-auto"], &["none uppercase", "uppercase capitalize", "full-width full-width", "math-auto full-width", "titlecase", "uppercase, full-width"]),
    ("hanging-punctuation", &["first", "last", "force-end", "allow-end", "last first", "FIRST allow-end last"], &["none first", "first first", "force-end allow-end", "end", "first, last"]),
    ("ruby-position", &["over", "UNDER", "alternate under", "over alternate", "inter-character"], &["over under", "alternate alternate", "inter-character over", "between", ""]),
    ("ruby-align", &["start", "center", "space-between"], &["end", "left", "start center"]),
    ("ruby-merge", &["merge", "auto"], &["none", "collapse", "merge auto"]),
    ("ruby-overhang", &["none"], &["start", "auto none"]),
    ("initial-letter", &["3", "2.5", "3 2", "3 drop", "RAISE 3", "drop 1.5", "calc(1 + 1) calc(3)", "calc(.5)"], &["0", ".9", "-2", "3 0", "3 2.5", "3 -1", "drop", "3 2 drop", "drop drop", "3px", "50%", "drop 2 3", "2 normal"]),
    ("initial-letter-align", &["ideographic", "hanging", "leading", "border-box", "BORDER-BOX alphabetic"], &["alphabetic border-box", "border-box border-box", "hanging leading", "content-box", "baseline"]),
    ("initial-letter-wrap", &["first", "all", "GRID", "3px", "-20%", "calc(10% - 1em)"], &["auto", "first all", "3", "1px 2px", "both"]),
];

/// The value without the first one is refused as a whole, so the first stays.
fn refused(property: &str, first: &str, value: &str) {
    assert_eq!(style(&format!("{property}:{first};{property}:{value}")), style(&format!("{property}:{first}")), "{property}: {value:?} behind {first}");
}

#[test]
fn a_value_that_is_not_valid_leaves_the_earlier_one() {
    let none = style("");
    for &(property, valid, invalid) in PROPERTIES {
        for first in valid {
            assert_ne!(style(&format!("{property}:{first}")), none, "{property}: {first} has an effect");
            for value in invalid { refused(property, first, value); }
        }
    }
}

#[test]
fn no_property_takes_a_part_of_a_value() {
    for &(property, valid, _) in PROPERTIES {
        let first = valid[0];
        refused(property, first, "");
        for value in valid {
            for wrong in [format!("{value},"), format!(",{value}"), format!("{value}/"), format!("/{value}"), format!("{value} ()"), format!("{value} []"), format!("{value} #"),
                format!("{value} 1zz"), format!("{value} junk(1)"), format!("({value})"), format!("{value} inherit"), format!("initial {value}"), format!("{value} unset"), format!("revert {value}")] {
                refused(property, first, &wrong);
            }
            // Any word is a name of a font, of a grid line, of a counter or of its style.
            if matches!(property, "list-style" | "font" | "font-family" | "grid-column" | "counter-reset" | "counter-increment" | "counter-set") { continue; }
            for wrong in [format!("{value} junk"), format!("junk {value}"), format!("{value},junk")] { refused(property, first, &wrong); }
        }
    }
}

#[test]
fn values_that_are_not_drawn_yet_leave_the_earlier_one() {
    for (property, first, values) in [
        ("background", "red", &["linear-gradient(red, blue)", "url(a.png), blue", "fixed blue", "url(a.png) center / cover no-repeat, linear-gradient(red, blue)"][..]),
        ("background-image", "url(a.png)", &["linear-gradient(red, blue)", "url(b.png), none"]), ("background-repeat", "repeat-x", &["space round", "repeat, no-repeat"]),
        ("background-size", "cover", &["50% 50%, cover"]), ("background-position", "center", &["left, 1px 2px"]), ("border", "1px solid red", &["2px dotted blue"]),
        ("border-style", "solid", &["none dashed", "double"]), ("display", "inline", &["run-in", "ruby flow"]), ("width", "3px", &["fit-content(2px)", "contain"]),
        ("grid-template-columns", "1fr 2fr", &["subgrid", "[a] 1px"]), ("list-style", "square", &["linear-gradient(red, blue)", "square linear-gradient(red, blue)"]),
        ("text-align", "center", &["'.' center"]), ("text-justify", "none", &["ruby auto", "inter-character no-compress"]), ("font", "12px a", &["caption"]),
    ] {
        for value in values { refused(property, first, value); }
    }
}

/// Values that mean the same.
fn alike(property: &str, values: &[&str]) {
    let first = style(&format!("{property}:{}", values[0]));
    assert_ne!(first, style(""), "{property}: {}", values[0]);
    for value in values { assert_eq!(style(&format!("{property}:{value}")), first, "{property}: {value}"); }
}

#[test]
fn parts_stand_in_the_order_that_the_grammar_gives() {
    // a || b || c : one or more of them in any order.
    alike("border", &["3px solid red", "3px red solid", "solid 3px red", "solid red 3px", "red 3px solid", "red solid 3px"]);
    alike("flex-flow", &["column wrap", "wrap column"]);
    alike("list-style", &["square inside url(a.png)", "inside url(a.png) square", "url(a.png) square inside"]);
    alike("background", &["red url(a.png) no-repeat 1px 2px / 3px 4px", "url(a.png) 1px 2px / 3px 4px red no-repeat", "no-repeat red 1px 2px/3px 4px url(a.png)"]);
    alike("font", &["italic small-caps bold 12px a", "bold italic small-caps 12px a", "small-caps bold normal italic 12px a"]);
    // a && b : both of them in any order.
    alike("background-position", &["right 3px bottom 4px", "bottom 4px right 3px"]);
    alike("text-indent", &["7px hanging each-line", "hanging 7px each-line", "each-line hanging 7px"]);
    // a b : both of them in this order.
    for (property, first, value) in [("justify-content", "center", "end safe"), ("align-items", "center", "baseline last"), ("background-position", "center", "1px left"),
        ("font", "12px a", "/2 13px a"), ("flex", "7", "1 10px 2"), ("grid-column", "2", "3 span /")] { refused(property, first, value); }
    // a b | c stands for one of two sequences, and no part goes from one to the other.
    for (property, first, value) in [("flex", "7", "none 1"), ("flex", "7", "1 auto none"), ("background-size", "cover", "contain 1px"), ("background-repeat", "repeat-x", "repeat-y repeat"),
        ("text-decoration-line", "underline", "none underline"), ("overflow", "hidden", "auto auto auto")] { refused(property, first, value); }
}

#[test]
fn parts_are_repeated_as_often_as_the_grammar_says() {
    for (property, part, most) in [("margin", "3px", 4), ("padding", "3px", 4), ("inset", "3px", 4), ("border-width", "5px", 4), ("border-color", "red", 4), ("border-radius", "3px", 4),
        ("border-spacing", "3px", 2), ("gap", "3px", 2), ("overflow", "hidden", 2), ("background-size", "3px", 2), ("color", "red", 1), ("width", "3px", 1), ("z-index", "3", 1)] {
        let none = style("");
        for count in 1..most + 3 {
            let value = vec![part; count].join(" ");
            assert_eq!(style(&format!("{property}:{value}")) != none, count <= most, "{property}: {value}");
        }
    }
    // Lists have at least 20 items.
    // https://www.w3.org/TR/css-values-4/#component-multipliers
    for count in [1, 2, 17, 20, 40] {
        let names: Vec<_> = (0..count).map(|index| format!("n{index}")).collect();
        for value in [names.join(","), names.join(" , "), names.iter().map(|name| format!("'{name}'")).collect::<Vec<_>>().join(",")] { assert_eq!(font_families(&value).unwrap(), names); }
        assert_ne!(style(&format!("grid-template-columns:{}", vec!["1fr"; count].join(" "))), style(""), "{count} columns");
        assert_ne!(style(&format!("transform:{}", vec!["translateX(1px)"; count.min(20)].join(" "))), style(""), "{count} functions");
    }
    // A group with ! has at least one part.
    for property in ["border", "flex-flow", "list-style", "background", "font", "text-decoration"] {
        let first = PROPERTIES.iter().find(|row| row.0 == property).unwrap().1[0];
        for value in ["", " ", "/**/"] { refused(property, first, value); }
    }
}

#[test]
fn commas_between_the_items_of_a_list_are_the_only_ones_that_count() {
    let names = |value: &str| font_families(value);
    let list = |items: &[&str]| Some(items.iter().map(|item| FontFamily::from(*item)).collect::<Vec<_>>());
    assert_eq!(names("'a, b',c"), list(&["a, b", "c"]));
    assert_eq!(names(r"a\, b, c"), list(&["a, b", "c"]));
    assert_eq!(names("\"it's, \\\"so\\\"\" , d"), list(&["it's, \"so\"", "d"]));
    for value in ["", ",", "a,", ",a", "a,,b", "a, ,b", "a,'b", "a,(b)", "a,b c 1", "a,b!"] { assert_eq!(names(value), None, "{value}"); }
    let red = style("color:rgb(255,0,0)");
    for value in ["rgb(255,0,0)", "rgb( 255 , 0 , 0 )", "var(--no,rgb(255,0,0))", "var(--no,var(--none,rgb(255,0,0)))"] { assert_eq!(style(&format!("color:{value}")), red, "{value}"); }
    for value in ["rgb(255,,0,0)", "rgb(255,0,0,)", "rgb(,255,0,0)", "rgb(255,0),0"] { refused("color", "blue", value); }
    // One wrong item makes the whole list invalid. Lists of media queries keep the other items.
    refused("font-family", "a", "b, 1c, d");
    refused("background", "red", "url(a.png), junk, blue");
    assert_eq!(style("}@media junk junk, all{#a{color:rgb(255,0,0)}}#b{"), red);
}

#[test]
fn lists_have_the_marker_of_the_whole_value() {
    let marker = |declarations: &str| {
        let doc = crate::html::parse(&format!("<html><head><style>ul{{list-style-type:circle}}#a{{{declarations}}}</style></head><body><ul><li id=a>x</li></ul></body></html>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("a")).unwrap();
        compute(&doc, &HashMap::new())[node].list_style.clone()
    };
    use ListStyle::{Circle, Disc, Square, UpperRoman};
    for (value, expected) in [("square", Square), ("SQUARE Inside", Square), ("outside upper-roman", UpperRoman), ("inside", Disc), ("url(a.png)", Disc), ("url(a.png) square", Square),
        ("none", ListStyle::None), ("none none", ListStyle::None), ("none inside", ListStyle::None), ("url(a.png) none", ListStyle::None), ("none square", Square), ("Own inside", ListStyle::Named("Own".into())), ("'A' outside", ListStyle::Text("A".into())), ("square outside none", Square),
        ("inherit", Circle), ("unset", Circle), ("initial", Disc), ("var(--kind)", Square), ("var(--no, none inside)", ListStyle::None), ("var(--wrong)", Circle), ("var(--no)", Circle)] {
        assert_eq!(marker(&format!("--kind:inside square;--wrong:square circle;list-style:upper-roman;list-style:{value}")), expected, "{value}");
    }
    for value in ["square circle", "inside outside", "none none none", "none none square", "none square url(a.png)", "none none url(a.png)", "url(a.png) url(b.png)", "square junk", "square 'x'", "square, circle",
        "square / inside", "inherit square", "1px", ""] {
        assert_eq!(marker(&format!("list-style:upper-roman;list-style:{value}")), UpperRoman, "{value}");
    }
    assert_eq!(marker("list-style:inside"), Disc, "a part that is left out has its first value");
}

#[test]
fn names_of_fonts_are_made_of_whole_words() {
    let names = |value: &str| font_families(value);
    for (value, expected) in [("Times  New\tRoman", "Times New Roman"), ("-apple-system", "-apple-system"), ("a1 b2", "a1 b2"), (r"\31 a", "1a"), (r"a\20 b", "a b"), ("\u{ff2d}\u{ff33} \u{30b4}", "\u{ff2d}\u{ff33} \u{30b4}"),
        ("'inherit'", "inherit"), ("'1 a'", "1 a"), ("inherited", "inherited"), ("_a --b", "_a --b")] {
        assert_eq!(names(value), Some(vec![FontFamily::from(expected)]), "{value}");
    }
    for value in ["a 1", "1a", "a 2b", "a #b", "a.b", "a+b", "a'b'", "'a' b", "'a' 'b'", "inherit", "a, inherit", "a initial", "UNSET b", "default", "a, revert-layer", r"inheri\74", "a\u{d7}b"] { assert_eq!(names(value), None, "{value}"); }
    // Four words stand before the size.
    alike("font", &["12px b", "normal 12px b", "normal normal normal normal 12px b"]);
    for value in ["normal normal normal normal normal 12px b", "italic normal normal normal normal 12px b", "12px inherit", "12px b, 1"] { refused("font", "bold 13px a", value); }
}

/// Whether such a value is valid is only known when it is used. Then it is too
/// late for the earlier value.
#[test]
fn a_value_with_a_variable_replaces_the_earlier_one_before_it_is_read() {
    for (property, first) in [("width", "3px"), ("margin", "3px"), ("border", "1px solid red"), ("background", "red"), ("background-color", "red"), ("list-style", "square"), ("display", "inline"), ("z-index", "3")] {
        for value in ["var(--x)", "var(--no)", "3px var(--x)"] {
            assert_eq!(style(&format!("--x:junk junk;{property}:{first};{property}:{value}")), style(&format!("--x:junk junk;{property}:unset")), "{property}: {value}");
        }
        for value in ["var(x)", "var()", "var(--x) )"] { refused(property, first, value); }
    }
    assert_eq!(style("--x:none;background-color:red;background-color:var(--x)"), style("--x:none;background-color:unset"));
}

/// https://www.w3.org/TR/css-values-4/#calc-type-checking
#[test]
fn a_calculation_with_the_wrong_type_makes_the_value_invalid() {
    for (property, first) in [
        ("margin", "1px"), ("padding", "1px 2px"), ("inset", "1px"), ("width", "3px"), ("height", "3px"), ("max-width", "3px"), ("min-height", "3px"), ("gap", "1px"),
        ("border-width", "2px"), ("border-radius", "8px"), ("border-top-left-radius", "8px"), ("border-spacing", "1px"), ("font-size", "12px"), ("letter-spacing", "1px"),
        ("word-spacing", "1px"), ("text-indent", "1px"), ("flex-basis", "10px"), ("translate", "1px"), ("background", "red"), ("background-position", "left"),
        ("background-size", "cover"), ("object-position", "left"),
    ] {
        for wrong in ["calc(1px + 1s)", "calc(1s)", "calc(1deg)", "calc(1px * 1px)", "calc(2 * 3)", "calc(1px + 1)", "calc(1px / 1px)", "min(1px, 1s)", "max(1, 2)",
            "clamp(1px, 2, 3px)", "calc(1px + 1zz)", "calc(1px +2px)", "abs(1s)", "hypot(1px, 1)"] {
            refused(property, first, wrong);
        }
    }
    // In the shorthands every place of a length is checked.
    for wrong in ["0 calc(1px + 1s) red", "url(a.png) 0 0 / calc(1s) red", "calc(1px + 1) 0 blue"] { refused("background", "green", wrong); }
    for wrong in ["1px calc(1s)", "1px / calc(1deg)", "calc(1px + 1s) 2px 3px 4px"] { refused("border-radius", "8px", wrong); }
}

/// Lengths of every kind count in the places where no picture is drawn yet.
#[test]
fn a_calculation_that_is_a_length_stays_valid() {
    for length in ["calc(1px + 2%)", "min(1px, 2vw)", "max(1em, 1rch)", "clamp(none, 1cqw, 2dvmin)", "round(1px, 2q)", "calc(1px * sign(2s))", "CALC(1PX + 1EM)"] {
        for value in [format!("{length} 0 blue"), format!("url(a) 0 {length} / {length}, red")] { assert!(shorthand_names::valid("background", &value), "{value}"); }
        for value in [format!("1px {length}"), format!("1px / {length} 2px")] { assert!(radius::valid("border-radius", &value), "{value}"); }
    }
    for wrong in ["scale(calc(1px))", "scale(calc(2 * 1s))", "rotate(calc(1px))", "rotate(calc(2))", "translateX(calc(1px + 1s))", "translate3d(0, 0, calc(1s))"] {
        refused("transform", "translate(1px)", wrong);
    }
    // Lengths can be parts of an angle and of a number.
    for right in ["rotate(atan2(1px, 0px))", "rotate(calc(1deg * sign(2em)))", "scale(calc(sign(-1px) * 2))", "scale(max(10%, 20%))"] {
        assert_ne!(style(&format!("transform:translate(1px);transform:{right}")), style("transform:translate(1px)"), "{right}");
    }
}
