//! `float` and `clear` in the cascade.
//! https://www.w3.org/TR/2011/REC-CSS2-20110607/visuren.html#propdef-float
use super::*;

/// The computed style of the element with the id `t`.
fn style(sheet: &str, body: &str) -> Style {
    let doc = crate::html::parse(&format!("<!doctype html><style>{sheet}</style><body>{body}"));
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).expect("no element");
    Style::clone(&compute(&doc, &HashMap::new())[node])
}
fn sides(sheet: &str) -> (FloatSide, FloatSide) {
    let style = style(sheet, "<div id=p><b id=t>x</b></div>");
    (style.float, style.clear)
}

#[test]
fn every_keyword_counts_and_nothing_else() {
    use FloatSide::*;
    for (value, side) in [("none", None), ("left", Left), ("RIGHT", Right), ("inline-start", InlineStart), ("inline-end", InlineEnd)] {
        assert_eq!(sides(&format!("#t{{float:{value};clear:{value}}}")), (side, side), "{value}");
        assert!(supports::declaration("float", value) && supports::declaration("clear", value));
    }
    assert_eq!(sides("#t{float:left;float:both;clear:both}"), (Left, Both));
    for wrong in ["both", "center", "left right", "0", "'left'", ""] {
        assert_eq!(sides(&format!("#t{{float:left;float:{wrong}}}")).0, Left, "{wrong}");
        assert!(!supports::declaration("float", wrong), "{wrong}");
    }
    assert!(!supports::declaration("clear", "all"));
}

#[test]
fn neither_is_inherited_and_the_keywords_work() {
    use FloatSide::*;
    assert_eq!(sides("#p{float:left;clear:right}"), (None, None));
    assert_eq!(sides("#p{float:left;clear:right}#t{float:inherit;clear:inherit}"), (Left, Right));
    for word in ["initial", "unset", "revert"] { assert_eq!(sides(&format!("b{{float:left;clear:left}}#t{{float:{word};clear:{word}}}")), (None, None), "{word}"); }
    assert_eq!(sides("@layer a,b;@layer a{#t{float:right}}@layer b{#t{float:left;float:revert-layer}}").0, Right);
    assert_eq!(sides("#t{--side:right;float:var(--side);clear:var(--other,left)}"), (Right, Left));
    assert_eq!(sides("#t{float:left;float:var(--other)}").0, None);
    assert_eq!(sides("#t{float:left;all:initial}").0, None);
}

/// https://www.w3.org/TR/2011/REC-CSS2-20110607/visuren.html#dis-pos-flo
#[test]
fn a_float_is_a_block_and_a_positioned_box_does_not_float() {
    for display in ["inline", "inline-block", "block", "table-cell", "table-row"] {
        assert_eq!(style(&format!("#t{{float:left;display:{display}}}"), "<b id=t>x</b>").display, Display::Block, "{display}");
    }
    for (display, wanted) in [("inline-flex", Display::Flex), ("flex", Display::Flex), ("grid", Display::Grid), ("table", Display::Table), ("none", Display::None)] {
        assert_eq!(style(&format!("#t{{float:left;display:{display}}}"), "<b id=t>x</b>").display, wanted, "{display}");
    }
    for position in ["absolute", "fixed"] { assert_eq!(sides(&format!("#t{{float:left;position:{position}}}")).0, FloatSide::None, "{position}"); }
    assert_eq!(sides("#t{float:left;position:relative}").0, FloatSide::Left);
    // An item of a flexible box keeps the value.
    assert_eq!(sides("#p{display:flex}#t{float:left}").0, FloatSide::Left);
}

/// https://html.spec.whatwg.org/multipage/rendering.html#images-3
#[test]
fn attributes_of_older_pages_float_and_clear() {
    use FloatSide::*;
    for (body, float, clear) in [
        ("<img id=t align=left>", Left, None), ("<img id=t align=RIGHT>", Right, None), ("<img id=t align=middle>", None, None),
        ("<table id=t align=left></table>", Left, None), ("<table id=t align=center></table>", None, None), ("<div id=t align=left></div>", None, None),
        ("<iframe id=t align=left></iframe>", Left, None), ("<object id=t align=right></object>", Right, None),
        ("<input id=t type=IMAGE align=left>", Left, None), ("<input id=t align=left>", None, None),
        ("<br id=t clear=left>", None, Left), ("<br id=t clear=right>", None, Right), ("<br id=t clear=all>", None, Both), ("<br id=t clear=Both>", None, Both),
        ("<br id=t clear=x>", None, None), ("<p id=t clear=all></p>", None, None),
    ] {
        let style = style("", body);
        assert_eq!((style.float, style.clear), (float, clear), "{body}");
    }
    assert_eq!(style("img{float:none}", "<img id=t align=left>").float, None);
}
