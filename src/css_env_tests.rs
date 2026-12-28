//! `env()` in styles, conditions and custom properties.
//! https://www.w3.org/TR/css-env-1/#env-function
use super::*;

fn style(sheet: &str) -> Style {
    let doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style><div id=p><div id=t>a</div></div>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).expect("no element");
    Style::clone(&compute(&doc, &HashMap::new())[node])
}

/// Both rules give the element the same look.
fn same(own: &str, wanted: &str) {
    assert_eq!(format!("{:?}", style(&format!("#t{{{own}}}"))), format!("{:?}", style(&format!("#t{{{wanted}}}"))), "{own}");
}

#[test]
fn each_known_variable_has_its_value() {
    for side in ["top", "right", "bottom", "left"] {
        for name in [format!("safe-area-inset-{side}"), format!("safe-area-max-inset-{side}")] {
            same(&format!("padding-{side}:4px;padding-{side}:env({name})"), &format!("padding-{side}:0px"));
            same(&format!("padding-{side}:max(12px, env({name}))"), &format!("padding-{side}:12px"));
            same(&format!("padding-{side}:calc(8px + env({name}, 50px))"), &format!("padding-{side}:8px"));
        }
    }
    same("line-height:env(preferred-text-scale)", "line-height:1");
    same("font-size:calc(20px * env(preferred-text-scale))", "font-size:20px");
}

#[test]
fn a_fallback_stands_in_for_a_variable_that_does_not_exist() {
    for (own, wanted) in [
        ("width:env(other, 9px)", "width:9px"), ("width:env(other,)", "width:auto"), ("width:5px;width:env(other)", "width:auto"), ("margin:env(other, 1px 2px) 3px", "margin:1px 2px 3px"),
        ("width:env(a, env(b, env(safe-area-inset-top, 4px)))", "width:0px"), ("width:env(a, env(b, 7px))", "width:7px"), ("width:env(--own, 7px)", "width:7px"),
        // The names are case-sensitive, and the function is not.
        ("width:ENV(safe-area-inset-top, 6px)", "width:0px"), ("width:env(Safe-Area-Inset-Top, 6px)", "width:6px"),
        // The variables of divided windows do not exist, with any place.
        ("width:env(viewport-segment-width 0 0, 6px)", "width:6px"), ("width:env(viewport-segment-left 1 0, 6px)", "width:6px"), ("width:env(viewport-segment-width, 6px)", "width:6px"),
        // A place for a variable without dimensions names none of its values.
        ("width:env(safe-area-inset-top 0, 6px)", "width:6px"), ("width:env(safe-area-inset-top 0)", "width:auto"),
        ("width:env( /**/ safe-area-inset-top /**/ , 6px )", "width:0px"), ("width:env(safe-\\61rea-inset-top, 6px)", "width:0px"),
        ("color:env(a, rgb(1, 2, 3))", "color:rgb(1, 2, 3)"), ("font:env(a, 700 12px/2 b)", "font:700 12px/2 b"), ("flex:env(a, 1 1) 5px", "flex:1 1 5px"),
        ("transform:translate(env(a, 5px), 6px)", "transform:translate(5px, 6px)"), ("grid-template-columns:env(a, 5px) 1fr", "grid-template-columns:5px 1fr"),
        ("background:env(a, red)", "background:red"), ("border:env(a, 2px) solid", "border:2px solid"), ("z-index:env(a, 4)", "z-index:4"),
    ] { same(own, wanted); }
}

#[test]
fn a_wrong_use_leaves_the_earlier_declaration() {
    for wrong in ["env()", "env(,1px)", "env(1px)", "env(a b, 1px)", "env(a -1, 1px)", "env(a 1.5, 1px)", "env(a 1px, 1px)", "env(initial, 1px)", "env(default, 1px)", "env('a', 1px)",
        "env(a, 1px;)", "env(a, ])", "env(a / 1, 1px)", "calc(1px + env())", "environment(a, 1px)", "env (a, 1px)", "-env(a, 1px)"] {
        same(&format!("width:3px;width:{wrong}"), "width:3px");
        assert!(!supports::declaration("width", wrong), "{wrong}");
    }
    for right in ["env(a)", "env(a 0 1)", "env(a,)", "calc(env(a) + 1px)", "env(a, b, c)"] { assert!(supports::declaration("width", right), "{right}"); }
}

#[test]
fn custom_properties_and_variables_work_together() {
    same("--gap:env(safe-area-inset-top, 9px);width:var(--gap)", "--gap:0px;width:0px");
    same("--gap:env(other);width:var(--gap, 8px)", "--gap:initial;width:8px");
    same("--gap:4px;width:env(other, var(--gap))", "--gap:4px;width:4px");
    same("width:var(--none, env(other, 3px))", "width:3px");
    same("--a:env(other, var(--b));--b:var(--a);width:var(--a, 2px)", "--a:initial;--b:initial;width:2px");
    // A child inherits the value and not the use.
    assert_eq!(style("#p{--gap:env(other, 4px)}#t{--other:1px;width:var(--gap)}").width, Length::Px(4.0));
    // Two numbers and names do not grow together.
    same("width:5px;width:env(other, 1)px", "width:auto");
}

#[test]
fn conditions_and_drawings_take_it_too() {
    assert_eq!(style("@supports (padding:max(0px, env(safe-area-inset-left))){#t{width:2px}}").width, Length::Px(2.0));
    assert_eq!(style("@supports not (padding:env()){#t{width:2px}}").width, Length::Px(2.0));
    let picture = |value: &str| {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'><style>rect{{{value}}}</style><rect width='4' height='4'/></svg>");
        crate::image::decode(source.as_bytes()).expect(value).pixels[0]
    };
    for (own, wanted) in [("fill:env(other, #00ff00)", "fill:#00ff00"), ("--c:env(other, #0000ff);fill:var(--c)", "fill:#0000ff"), ("fill:red;fill:env(other)", "")] {
        assert_eq!(picture(own), picture(wanted), "{own}");
    }
}
