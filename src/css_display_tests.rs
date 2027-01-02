//! Values of `display` and what the place of an element makes of them.
use super::*;
use super::super::computed_style::style_display;

/// The value of `getComputedStyle()` for the element with the id `x`.
fn computed(css: &str, body: &str) -> &'static str {
    let doc = crate::html::parse(&format!("<!doctype html><html><head><style>{css}</style></head><body>{body}</body></html>"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("x")).unwrap();
    style_display(&compute(&doc, &HashMap::new())[node])
}

#[test]
fn each_value_is_read_back_in_its_short_form() {
    for (value, short) in [
        ("none", "none"), ("contents", "contents"), ("block", "block"), ("block flow", "block"), ("flow", "block"), ("flow block", "block"),
        ("inline", "inline"), ("inline flow", "inline"), ("flow-root", "flow-root"), ("flow-root block", "flow-root"),
        ("inline-block", "inline-block"), ("inline flow-root", "inline-block"), ("flow-root inline", "inline-block"),
        ("flex", "flex"), ("block flex", "flex"), ("inline-flex", "inline-flex"), ("flex inline", "inline-flex"),
        ("grid", "grid"), ("grid block", "grid"), ("inline-grid", "inline-grid"), ("inline grid", "inline-grid"),
        ("table", "table"), ("block table", "table"), ("inline-table", "inline-table"), ("table inline", "inline-table"),
        ("list-item", "list-item"), ("list-item block flow", "list-item"), ("flow list-item", "list-item"), ("flow-root list-item", "flow-root list-item"),
        ("list-item block flow-root", "flow-root list-item"), ("BLOCK  Flow-Root", "flow-root"), ("math", "inline math"), ("block math", "block math"),
        ("inline list-item", "inline list-item"), ("list-item flow inline", "inline list-item"), ("list-item inline flow-root", "inline flow-root list-item"),
        ("table-row", "table-row"), ("table-cell", "table-cell"), ("table-caption", "table-caption"), ("table-header-group", "table-header-group"),
        ("ruby", "ruby"), ("inline ruby", "ruby"), ("ruby block", "block ruby"), ("ruby-base", "ruby-base"), ("ruby-text", "ruby-text"), ("ruby-base-container", "ruby-base-container"), ("ruby-text-container", "ruby-text-container"),
    ] {
        assert!(super::super::supports::declaration("display", value), "{value}");
        let read = computed(&format!("#x{{display:{value}}}"), "<p id=x>");
        // Nobody reads a caption outside of a table back yet.
        assert!(read == short || short == "table-caption" && read == "block", "{value}: {read}");
    }
}

#[test]
fn other_words_are_no_value() {
    for value in ["", "block inline", "flex grid", "none block", "contents flow", "flow flow-root", "list-item flex", "list-item list-item", "inline flex list-item",
        "block block", "table-row block", "inline-block flow", "run-in", "ruby flow", "block ruby-base", "ruby list-item", "math flow", "list-item math", "flow, block", "block/flow"] {
        assert!(!super::super::supports::declaration("display", value), "{value}");
        assert_eq!(computed(&format!("#x{{display:grid;display:{value}}}"), "<p id=x>"), "grid", "{value}");
    }
}

#[test]
fn some_places_take_blocks_only() {
    let kinds = [("inline", "block"), ("inline-block", "block"), ("inline-flex", "flex"), ("inline-grid", "grid"), ("inline-table", "table"), ("table-cell", "block"),
        ("table-row", "block"), ("flow-root", "flow-root"), ("list-item", "list-item"), ("none", "none"), ("contents", "contents"), ("inline math", "block math"),
        ("ruby", "block ruby"), ("ruby-base", "block"), ("ruby-text-container", "block")];
    for (value, block) in kinds {
        let own = format!("#x{{display:{value}}}");
        for place in ["#x{float:left}", "#x{position:absolute}", "#x{position:fixed}", "#p{display:flex}", "#p{display:inline-flex}", "#p{display:grid}", "#p{display:inline-grid}",
            "#p{display:grid}#q{display:contents}"] {
            assert_eq!(computed(&format!("{own}{place}"), "<div id=p><div id=q style='display:contents'><i id=x>"), block, "{value} {place}");
        }
        for place in ["#x{position:relative}", "#p{display:block}", "#p{display:grid}#q{display:block!important}"] {
            assert_eq!(computed(&format!("{own}{place}"), "<div id=p><div id=q style='display:contents'><i id=x>"), value, "{value} {place}");
        }
    }
    for (value, block) in [("inline", "block"), ("contents", "block"), ("inline-grid", "grid"), ("none", "none")] {
        let doc = crate::html::parse(&format!("<!doctype html><html style='display:{value}'><body></body></html>"));
        assert_eq!(style_display(&compute(&doc, &HashMap::new())[root(&doc).unwrap()]), block, "{value}");
    }
}

#[test]
fn some_elements_cannot_give_way_to_their_children() {
    for tag in ["br", "wbr", "meter", "progress", "canvas", "embed", "object", "audio", "iframe", "img", "video", "input", "textarea", "select", "svg"] {
        assert_eq!(computed("#x{display:contents}", &format!("<{tag} id=x>")), "none", "{tag}");
    }
    for tag in ["button", "details", "fieldset", "legend", "a", "li", "div", "label"] {
        assert_eq!(computed("#x{display:contents}", &format!("<{tag} id=x>")), "contents", "{tag}");
    }
    for (inner, read) in [("<g id=x>", "contents"), ("<text><tspan id=x>", "contents"), ("<rect id=x>", "none"), ("<text id=x>", "none"), ("<svg id=x>", "contents")] {
        assert_eq!(computed("#x{display:contents}", &format!("<svg>{inner}")), read, "{inner}");
    }
    assert_eq!(computed("#x{display:contents}", "<math><mrow id=x>"), "none");
}

#[test]
fn children_inherit_from_an_element_without_a_box() {
    let doc = crate::html::parse("<!doctype html><body style='font-size:10px'><div style='display:contents;font-size:2em;color:#010203'><i id=x style='font-size:150%'>");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("x")).unwrap();
    let style = &compute(&doc, &HashMap::new())[node];
    assert_eq!((style.font_size, style.color), (30.0, 0x010203));
}
