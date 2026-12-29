use super::*;
use std::collections::HashMap;

/// The style of the element `t` with these rules.
fn style(rules: &str) -> Style {
    let doc = crate::html::parse(&format!("<html><head><style>{rules}</style></head><body><div id=p><div id=t></div></div></body></html>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
    compute(&doc, &HashMap::new()).swap_remove(node)
}

/// The same declarations in a sheet and attached to the element.
fn both(declarations: &str) -> [Style; 2] {
    let doc = crate::html::parse(&format!("<html><body><div><div id=t style=\"{declarations}\"></div></div></body></html>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
    [style(&format!("#t{{{declarations}}}")), compute(&doc, &HashMap::new()).swap_remove(node)]
}

fn same(one: &Style, other: &Style, what: &str) {
    assert_eq!(format!("{one:?}"), format!("{other:?}"), "{what}");
}

/// Two values for each kind of property.
fn samples(name: &str) -> [&'static str; 2] {
    if name.ends_with("radius") { return ["7px", "calc(2px + 1em)"]; }
    if name.ends_with("-width") { return ["3px", "thick"]; }
    if name.ends_with("-style") { return ["solid", "none"]; }
    if name.ends_with("-color") { return ["#123456", "rgb(1 2 3 / 50%)"]; }
    if name.starts_with("border") { return ["2px solid red", "solid 5px #00ff00"]; }
    if name.starts_with("max-") { return ["40px", "none"]; }
    if name.ends_with("size") { return ["31px", "50%"]; }
    ["4px", "calc(1em + 2px)"]
}

#[test]
fn the_tables_are_in_order_and_name_only_properties_that_exist() {
    assert_eq!(NAMES.len(), 64);
    assert!(NAMES.windows(2).all(|pair| pair[0].0 < pair[1].0));
    assert!(SHORTHANDS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    for &(name, ltr, rtl) in NAMES {
        assert!(supports::PROPERTIES.binary_search(&name).is_ok(), "{name}");
        assert_eq!(ltr.len(), rtl.len());
        for physical in ltr.iter().chain(rtl) { assert!(!property_table::places(physical, false).is_empty() && !known(physical), "{physical}"); }
        assert_eq!(components(name).is_some(), ltr.len() == 2 || name.starts_with("border-") && !name.ends_with("radius")
            && !["width", "style", "color"].iter().any(|part| name.ends_with(part)), "{name}");
    }
    for &(name, parts) in SHORTHANDS {
        for rtl in [false, true] {
            let mut own: Vec<usize> = parts.iter().flat_map(|part| property_table::places(part, rtl)).collect();
            let mut whole = property_table::places(name, rtl);
            own.sort_unstable();
            whole.sort_unstable();
            assert_eq!(own, whole, "{name}");
        }
    }
}

#[test]
fn every_logical_name_sets_what_its_physical_names_set() {
    for &(name, _, _) in NAMES {
        for direction in ["ltr", "rtl"] {
            let names = physical(name, direction == "rtl").unwrap();
            // Borders only have a color and a width that can be seen with a style.
            let base = format!("direction:{direction};font-size:20px;border:1px solid blue;margin:1px 2px 3px 4px;border-radius:1px 2px 3px 4px");
            for value in samples(name) {
                let whole: String = names.iter().map(|name| format!(";{name}:{value}")).collect();
                let want = both(&format!("{base}{whole}"));
                for (got, want) in both(&format!("{base};{name}:{value}")).iter().zip(&want) { same(got, want, &format!("{name}:{value} {direction}")); }
                // The same through a custom property.
                let got = style(&format!("#p{{--v:{value}}}#t{{{base};{name}:var(--v)}}"));
                same(&got, &want[0], &format!("{name}:var {value} {direction}"));
                // Every name takes keywords and values in capital letters.
                same(&both(&format!("{base};{}:{}", name.to_uppercase(), value.to_uppercase()))[0], &want[0], name);
            }
            for word in ["initial", "unset", "revert", "revert-layer"] {
                let physical: String = names.iter().map(|name| format!(";{name}:{word}")).collect();
                for (got, want) in both(&format!("{base};{name}:{word}")).iter().zip(both(&format!("{base}{physical}"))) {
                    same(got, &want, &format!("{name}:{word} {direction}"));
                }
            }
        }
    }
}

#[test]
fn a_start_side_and_an_end_side_can_have_their_own_values() {
    for &(name, parts) in SHORTHANDS.iter().filter(|row| row.1.len() == 2) {
        let [one, two] = samples(name);
        for direction in ["ltr", "rtl"] {
            let want = style(&format!("#t{{direction:{direction};{}:{one};{}:{two}}}", parts[0], parts[1]));
            for value in [format!("{name}:{one} {two}"), format!("--a:{one};--b:{two};{name}:var(--a) var(--b)"), format!("--a:{one} {two};{name}:var(--a)")] {
                let got = style(&format!("#t{{direction:{direction};{value}}}"));
                same(&got, &want, &format!("{value} {direction}"));
            }
        }
    }
    use Length::Px;
    assert_eq!(style("#t{direction:rtl;inset-inline:1px 2px;inset-block:3px 4px}").inset, [Px(3.0), Px(1.0), Px(4.0), Px(2.0)]);
    assert_eq!(style("#t{direction:rtl;border-inline:3px solid red;border-inline-end-width:9px}").border_width, [Px(3.0), Px(3.0), Px(3.0), Px(9.0)]);
    assert_eq!(style("#t{direction:rtl;border-inline:3px solid red}").border_solid, [false, true, false, true]);
}

#[test]
fn logical_and_physical_names_compete_in_the_order_of_the_cascade() {
    use Length::Px;
    // The example of section 4.
    let rule = "margin-inline-start:1px;margin-left:2px;margin-inline-end:3px";
    assert_eq!(style(&format!("#t{{{rule}}}")).margin, [Px(0.0), Px(3.0), Px(0.0), Px(2.0)]);
    assert_eq!(style(&format!("#t{{direction:rtl;{rule}}}")).margin, [Px(0.0), Px(1.0), Px(0.0), Px(3.0)]);
    for (rules, width) in [
        ("#t{width:1px;inline-size:2px}", 2.0),
        ("#t{inline-size:2px;width:1px}", 1.0),
        ("#t{inline-size:2px!important;width:1px}", 2.0),
        ("#t{inline-size:2px}div{width:1px}", 2.0),
        ("@layer a{#t{inline-size:2px}}div{width:1px}", 1.0),
        ("@layer a{#t{width:1px}}#t{width:3px;inline-size:revert-layer}", 1.0),
        ("#t{inline-size:2px;width:var(--none)}", -1.0),
        ("#t{inline-size:2px;inline-size:var(--none)}", -1.0),
    ] {
        assert_eq!(style(rules).width, if width < 0.0 { Length::Auto } else { Px(width) }, "{rules}");
    }
    // The direction counts wherever it is declared.
    assert_eq!(style("#t{inset-inline-start:5px}div{direction:rtl}").inset[1], Px(5.0));
}

#[test]
fn a_start_side_inherits_the_start_side_of_the_parent() {
    use Length::Px;
    let parent = "font-size:10px;margin:1px 2em 3px 4px;padding:1px 2px 3px 4px;border-style:solid;border-width:1px 2px 3px 4px;\
        border-left-color:red;border-right-color:lime;inset:1px 2px 3px 4px;scroll-margin:1px 2px 3px 4px;border-radius:1px 2px 3px 4px;width:50px";
    let names = "margin-inline:inherit;padding-inline-start:inherit;border-inline:inherit;inset-inline-end:inherit;scroll-margin-inline:inherit;\
        margin-block:inherit;border-start-start-radius:inherit;inline-size:inherit";
    for (own, expected) in [("ltr", [2, 4]), ("rtl", [4, 2])] {
        let got = style(&format!("#p{{{parent}}}#t{{font-size:5px;direction:{own};{names}}}"));
        let [right, left] = expected.map(|value| Px(value as f32));
        assert_eq!(got.border_width, [Px(3.0), right.clone(), Px(3.0), left.clone()], "{own}");
        assert_eq!(got.scroll_margin, [Px(0.0), right, Px(0.0), left]);
        // Lengths of the font are those of the parent.
        let long = Px(20.0);
        assert_eq!(got.margin, if own == "ltr" { [Px(1.0), long, Px(3.0), Px(4.0)] } else { [Px(1.0), Px(4.0), Px(3.0), long] });
        assert_eq!(got.padding, if own == "ltr" { [Px(0.0), Px(0.0), Px(0.0), Px(4.0)] } else { [Px(0.0), Px(4.0), Px(0.0), Px(0.0)] });
        assert_eq!(got.inset[if own == "ltr" { 1 } else { 3 }], Px(2.0));
        assert_eq!(got.inset[if own == "ltr" { 3 } else { 1 }], Length::Auto);
        assert_eq!(got.border_color[if own == "ltr" { 3 } else { 1 }], Some(0xff0000));
        assert_eq!(got.border_radius[usize::from(own == "rtl")], Some(Px(1.0)));
        assert_eq!(got.width, Px(50.0));
    }
    // `all` sets the physical names last.
    assert_eq!(style("#p{margin:1px 2px 3px 4px}#t{all:inherit;direction:rtl}").margin, [Px(1.0), Px(2.0), Px(3.0), Px(4.0)]);
}

#[test]
fn a_value_that_is_not_valid_leaves_the_one_before() {
    for (name, values) in [
        ("inline-size", &["-1px", "1px 2px", "red", "none", "5"][..]),
        ("max-block-size", &["auto", "-1px", "1px 1px"]),
        ("padding-inline", &["-1px", "1px 2px 3px", "auto", "1px, 2px"]),
        ("margin-block-start", &["1px 2px", "none"]),
        ("inset-inline", &["1px 2px 3px", "none", "1px / 2px"]),
        ("inset-inline-start", &["1px 2px"]),
        ("border-inline", &["1px solid red blue", "1px, 2px"]),
        ("border-block-width", &["1px 2px 3px", "-1px", "5%"]),
        ("border-inline-start-width", &["1px 2px"]),
        ("border-inline-color", &["red green blue", "7px"]),
        ("border-start-end-radius", &["-1px", "1px / 2px", "1px 2px 3px"]),
        ("scroll-margin-inline", &["5%", "auto", "1px 2px 3px"]),
        ("scroll-padding-inline-end", &["-1px", "1px 2px"]),
    ] {
        for value in values {
            let first = samples(name)[0];
            let want = both(&format!("{name}:{first}"));
            for (got, want) in both(&format!("{name}:{first};{name}:{value}")).iter().zip(&want) { same(got, want, &format!("{name}:{value}")); }
            assert!(!supports::declaration(name, value), "{name}:{value}");
        }
    }
}

#[test]
fn supports_knows_every_logical_name() {
    for &(name, physical, _) in NAMES {
        for value in samples(name).into_iter().chain(["inherit", "revert-layer", "var(--x) 1"]) {
            assert_eq!(supports::declaration(name, value), supports::declaration(physical[0], value), "{name}:{value}");
        }
        assert!(supports::declaration(name, samples(name)[0]), "{name}");
        assert!(!supports::declaration(name, "nothing"), "{name}");
    }
    assert!(supports::declaration("margin-inline", "auto 1px") && supports::declaration("border-inline-style", "solid none"));
    assert!(!supports::declaration("inline-side", "1px"));
    assert_eq!(style("@supports (inset-inline:1px 2px){#t{width:7px}}").width, Length::Px(7.0));
}

#[test]
fn names_meet_when_both_can_set_one_side() {
    for (one, other, expected) in [
        ("margin-left", "margin-inline-start", true), ("margin-left", "margin-inline-end", true), ("margin-left", "margin-block", false),
        ("margin-inline-start", "margin-inline-end", false), ("margin-inline", "margin-inline-end", true), ("width", "inline-size", true),
        ("width", "block-size", false), ("border-left", "border-inline-color", true), ("border-left-width", "border-inline-color", false),
        ("margin-left", "margin", false), ("inset", "inset-block-end", true), ("width", "width", false), ("--x", "inline-size", false),
        ("border-top-left-radius", "border-start-end-radius", true), ("border-radius", "border-end-end-radius", true),
    ] {
        assert_eq!((meet(one, other), meet(other, one)), (expected, expected), "{one} {other}");
    }
    assert_eq!(inside("margin-inline"), ["margin-inline-end", "margin-inline-start"]);
    assert_eq!(inside("border-inline").len(), 11);
    assert!(inside("margin-inline-end").is_empty() && inside("margin").is_empty());
    assert_eq!((pair("inset-block-end"), pair("border-inline-start-color"), pair("inline-size")), (Some(("inset-block", 1)), Some(("border-inline-color", 0)), None));
}
