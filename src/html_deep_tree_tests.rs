//! Trees whose depth only the number of their nodes limits.
use super::*;

/// Far less than a recursive walk through these trees needs.
fn on_a_small_stack(run: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(256 * 1024).spawn(run).unwrap().join().unwrap();
}

/// The number of elements from the root to the element with this id.
fn depth(doc: &Document, id: &str) -> usize {
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    doc.nodes.ancestors(node).filter(|&node| node != 0).count()
}

#[test]
fn documents_of_any_depth_are_parsed_whole() {
    on_a_small_stack(|| for (open, close) in [("<div>", "</div>"), ("<b>", "</b>"), ("<svg><g>", "</g></svg>"), ("<ul><li>", "</li></ul>"), ("<x-a class=c>", "</x-a>")] {
        let levels = open.matches('<').count() * 20_000;
        let source = format!("<!doctype html><title>Deep</title>{}<a id=inner>x</a>{}<a id=outer>y</a>", open.repeat(20_000), close.repeat(20_000));
        let doc = parse_loaded_document(&source, &|| Ok(())).unwrap();
        assert_eq!((depth(&doc, "inner"), depth(&doc, "outer")), (levels + 3, 3), "{open}");
        assert_eq!(doc.title, "Deep");
        drop(doc);
    });
}

#[test]
fn content_that_moves_in_a_deep_document_keeps_its_place() {
    on_a_small_stack(|| {
        // The table puts the text in front of itself, and `</a>` moves the block.
        let source = format!("{}<table>text<tr><td id=cell></table><a id=link>1<div id=block>2</a>3", "<div>".repeat(20_000));
        let doc = parse_loaded_document(&source, &|| Ok(())).unwrap();
        assert_eq!(depth(&doc, "cell"), 20_006);
        assert_eq!(depth(&doc, "block"), 20_003);
        let fragment = parse_fragment(&source.replace("20_000", ""), "div", true);
        assert!(fragment.unwrap_err().contains("node limit"));
        let source = source.replacen(&"<div>".repeat(5_000), "", 1);
        let fragment = parse_fragment(&source, "div", true).unwrap();
        for (node, item) in fragment.nodes.iter().enumerate() { assert!(item.children.iter().all(|&child| child > node)); }
    });
}

#[test]
fn a_document_of_nested_elements_only_ends_at_the_node_limit() {
    on_a_small_stack(|| {
        let doc = parse_loaded_document(&"<div>".repeat(MAX_LOADED_DOCUMENT_NODES - 4), &|| Ok(())).unwrap();
        assert_eq!(doc.nodes.len(), MAX_LOADED_DOCUMENT_NODES);
        let error = parse_loaded_document(&"<div>".repeat(MAX_LOADED_DOCUMENT_NODES), &|| Ok(())).unwrap_err();
        assert!(error.contains("node limit"), "{error}");
    });
}

#[test]
fn xml_documents_of_any_depth_are_parsed_whole() {
    on_a_small_stack(|| {
        let source = format!("<html xmlns='http://www.w3.org/1999/xhtml'><body>{}<i id='inner'/>{}</body></html>", "<div>".repeat(20_000), "</div>".repeat(20_000));
        let doc = xml::parse(&source, 30_000, &mut |_| Ok(())).unwrap();
        assert_eq!(depth(&doc, "inner"), 20_003);
    });
}

#[test]
fn a_cancelled_deep_parse_publishes_nothing_and_the_next_one_is_whole() {
    on_a_small_stack(|| {
        let source = "<div>".repeat(20_000);
        let calls = std::cell::Cell::new(0);
        let check = || { calls.set(calls.get() + 1); if calls.get() == 1000 { Err("cancelled".into()) } else { Ok(()) } };
        assert_eq!(parse_loaded_document(&source, &check).unwrap_err(), "cancelled");
        assert_eq!(calls.get(), 1000);
        assert_eq!(parse_loaded_document(&source, &|| Ok(())).unwrap().nodes.len(), 20_004);
    });
}
