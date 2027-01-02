//! Numbers of siblings in the values of every property.
use super::*;
use std::sync::Arc;

fn id(doc: &Document, name: &str) -> usize { (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap() }

#[test]
fn a_use_has_no_arguments() {
    let place = Place { index: 3, count: 7 };
    let read = |text: &str| counted(text, place);
    assert_eq!(read("sibling-index()").as_deref(), Some("calc(3)"));
    assert_eq!(read("calc(10px * SIBLING-index( ) / sibling-Count(/**/))").as_deref(), Some("calc(10px * calc(3) / calc(7))"));
    assert_eq!((read("sibling-index(2)"), read("calc(1px*sibling-count(of li))")), (None, None));
    for other in ["'sibling-index()'", "url(sibling-index())", "sibling-index", "my-sibling-index()", "sibling-index ()"] {
        assert!(!contains(other), "{other}");
    }
    assert!(contains("s\\69 bling-index()"));
}

/// The functions are numbers in all properties that take numbers.
#[test]
fn every_property_counts() {
    let values = [
        ("width", "calc(sibling-index() * 10px + sibling-count() * 1%)", "calc(20px + 3%)"), ("height", "calc(1em * sibling-index())", "2em"), ("min-width", "max(5px, sibling-index() * 3px)", "6px"),
        ("margin", "calc(sibling-index() * 1px) 4px", "2px 4px"), ("padding-left", "calc(sibling-count() * 1px)", "3px"), ("border", "calc(sibling-index() * 1px) solid red", "2px solid red"),
        ("z-index", "sibling-index()", "2"), ("order", "calc(-1 * sibling-index())", "-2"), ("flex", "sibling-index() 1 auto", "2 1 auto"), ("flex-grow", "sibling-count()", "3"), ("flex-shrink", "sibling-index()", "2"),
        ("opacity", "calc(sibling-index() / 10)", ".2"), ("line-height", "sibling-index()", "2"), ("font-size", "calc(10px + sibling-index() * 1px)", "12px"), ("font-weight", "calc(sibling-index() * 100)", "200"),
        ("color", "rgb(calc(sibling-index() * 20) 0 0)", "rgb(40 0 0)"), ("background-color", "hsl(calc(sibling-index() * 30) 100% 50%)", "hsl(60 100% 50%)"), ("background-position", "calc(sibling-index() * 5px) 0", "10px 0"),
        ("transform", "translate(calc(sibling-index() * 5px), 1px)", "translate(10px, 1px)"), ("translate", "calc(sibling-index() * 5px)", "10px"), ("border-radius", "calc(sibling-index() * 2px)", "4px"),
        ("letter-spacing", "calc(sibling-index() * 1px)", "2px"), ("word-spacing", "calc(sibling-index() * 1px)", "2px"), ("text-indent", "calc(sibling-index() * 1px)", "2px"), ("tab-size", "sibling-index()", "2"),
        ("top", "calc(sibling-index() * 1px)", "2px"), ("gap", "calc(sibling-index() * 1px)", "2px"), ("counter-increment", "c sibling-index()", "c 2"), ("grid-column", "sibling-index()", "2"),
        ("grid-template-columns", "repeat(2, calc(sibling-index() * 10px))", "repeat(2, 20px)"), ("initial-letter", "sibling-index()", "2"), ("text-shadow", "calc(sibling-index() * 1px) 1px red", "2px 1px red"),
        ("scroll-margin", "calc(sibling-index() * 1px)", "2px"),
    ];
    for (name, value, number) in values {
        assert!(supports::declaration(name, number) && supports::declaration(name, value), "{name}");
        let style = |value: &str| {
            let doc = crate::html::parse(&format!("<!doctype html><style>p{{{name}:{value}}}</style><div><p>a</p>text<!-- comment --><p id=a>b</p><p style='display:none'>c</p></div>"));
            format!("{:?}", compute(&doc, &HashMap::new())[id(&doc, "a")])
        };
        assert_ne!(style(number), style("inherit"), "{name}");
        assert_eq!(style(value), style(number), "{name}");
    }
}

fn widths(sheet: &str, body: &str) -> String {
    let doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style>{body}"));
    let styles = compute(&doc, &HashMap::new());
    (0..doc.nodes.len()).filter_map(|node| Some(format!("{}:{:?}", doc.attr(node, "id")?, styles[node].width))).collect::<Vec<_>>().join(" ").replace("Px(", "").replace(".0)", "")
}

#[test]
fn elements_alone_are_counted() {
    let sheet = "li{width:calc(sibling-index() * 10px + sibling-count() * 1px)}";
    assert_eq!(widths(sheet, "<ul>x<li id=a>1<!----><li id=b style='display:none'>2<li id=c>3<ul><li id=d></ul></ul>"), "a:13 b:23 c:33 d:11");
    // The root has no siblings. Other children of a list count too.
    assert_eq!(widths("html,li{width:calc(sibling-index() * 10px + sibling-count() * 1px)}", "<html id=r><body><ul><p>x</p><li id=a></ul>"), "r:11 a:22");
}

/// A custom property keeps the function, and the element that uses it counts.
#[test]
fn custom_properties_count_where_they_are_used() {
    assert_eq!(widths("ul{--w:calc(sibling-index() * 10px)}li{width:var(--w)}#c{--w:sibling-count();width:calc(var(--w) * 1px)}", "<p>1<p>2<ul><li id=a><li id=b><li id=c></ul>"), "a:10 b:20 c:3");
    // One that turns out to be wrong leaves no earlier value.
    assert_eq!(widths("ul{--w:sibling-index(2)}li{width:5px;width:calc(var(--w) * 1px)}", "<ul><li id=a></ul>"), "a:Auto");
    assert_eq!(widths("li{width:calc(var(--w, sibling-index()) * 1px)}", "<ul><li><li id=a></ul>"), "a:2");
}

#[test]
fn a_mistake_keeps_the_value_before_it() {
    for wrong in ["sibling-index()", "calc(1px * sibling-index(1))", "calc(1px + sibling-count())", "calc(1px * sibling-index(of li))", "sibling-index()px"] {
        assert_eq!(widths(&format!("li{{width:7px;width:{wrong}}}"), "<ul><li id=a></ul>"), "a:7", "{wrong}");
        assert!(!supports::declaration("width", wrong), "{wrong}");
    }
    assert!(supports::declaration("z-index", "sibling-index()") && supports::declaration("z-index", "Sibling-Count( )"));
    assert!(!supports::declaration("z-index", "sibling-index(2)") && !supports::declaration("z-index", "calc(1.5px * sibling-index())"));
    assert!(supports::declaration("--x", "sibling-index(2)"));
}

/// Equal elements share one style, and their place keeps them apart.
#[test]
fn equal_elements_have_their_own_numbers() {
    let doc = crate::html::parse("<!doctype html><style>p{width:calc(1px*sibling-index())}</style><div><p><b></b></p><p><b></b></p></div><div><p></p><p></p></div>");
    let styles = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None).styles;
    let found: Vec<_> = (0..doc.nodes.len()).filter(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "p")).collect();
    assert!(Arc::ptr_eq(&styles[found[0]], &styles[found[2]]) && Arc::ptr_eq(&styles[found[1]], &styles[found[3]]));
    assert!(!Arc::ptr_eq(&styles[found[0]], &styles[found[1]]));
}

/// Generated boxes, first letters and markers use the place of their element.
#[test]
fn boxes_of_an_element_have_its_place() {
    let doc = crate::html::parse("<!doctype html><style>li::before{content:'x';padding-left:calc(1px*sibling-index())}li::first-letter{font-size:calc(10px*sibling-index())}</style><ul><li>a<li>b<li>c</ul>");
    let output = compute_with_environment_and_properties(&doc, &HashMap::new(), None, None);
    let text = format!("{:?}", output.computed_properties.generated().iter().map(|made| made.style.padding[3].clone()).collect::<Vec<_>>());
    assert_eq!(text, "[Px(1.0), Px(2.0), Px(3.0)]");
}
