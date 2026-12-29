//! Original local whitespace fixtures; no external browser or font is needed.
use super::*;

fn page(body: &str, mode: &str, width: i32) -> (Document, Layout) {
    let doc = crate::html::parse(&format!(
        "<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode}}}</style><body>{body}</body>"
    ));
    let layout = build_viewport(&doc, width, 480, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

fn run<'a>(page: &'a Layout, text: &str) -> &'a TextRun {
    page.runs.iter().find(|run| run.text == text).unwrap_or_else(|| panic!("missing {text:?}"))
}

#[test]
fn pre_line_collapses_horizontal_space_and_preserves_breaks() {
    let (_, actual) = page("  alpha \t beta  \n \t gamma \t delta  ", "pre-line", 400);
    let (_, expected) = page("alpha beta<br>gamma delta", "normal", 400);
    for text in ["alpha", "beta", "gamma", "delta"] {
        let a = run(&actual, text); let e = run(&expected, text);
        assert_eq!((a.x, a.y, a.width()), (e.x, e.y, e.width()), "{text}");
    }
    assert_eq!(actual.runs.len(), 4);
}

#[test]
fn pre_line_keeps_blank_lines_and_ordinary_word_wrap() {
    let (_, actual) = page("alpha\n\n beta gamma delta", "pre-line", 90);
    let (_, expected) = page("alpha<br><br>beta gamma delta", "normal", 90);
    for text in ["alpha", "beta", "gamma", "delta"] {
        let a = run(&actual, text); let e = run(&expected, text);
        assert_eq!((a.x, a.y), (e.x, e.y), "{text}");
    }
    assert!(run(&actual, "beta").y > run(&actual, "alpha").y);
    assert!(run(&actual, "delta").y > run(&actual, "beta").y);
}

#[test]
fn pre_line_inherits_through_inline_boxes_and_keeps_dom_text() {
    let source = "a <span> \n b </span><em> c</em>";
    let (doc, actual) = page(source, "pre-line", 400);
    let (_, expected) = page("a<br><span>b </span><em>c</em>", "normal", 400);
    for text in ["a", "b", "c"] {
        let a = run(&actual, text); let e = run(&expected, text);
        assert_eq!((a.x, a.y), (e.x, e.y), "{text}");
    }
    assert!(doc.nodes.iter().any(|n| matches!(&n.kind, NodeKind::Text(s) if s == " \n b ")));
}

#[test]
fn pre_line_crlf_is_one_break_without_rewriting_the_dom() {
    let (mut doc, _) = page("alpha", "pre-line", 400);
    let node = doc.nodes.iter().position(|n| matches!(&n.kind, NodeKind::Text(s) if s == "alpha")).unwrap();
    doc.nodes[node].kind = NodeKind::Text("alpha\r\n beta\r gamma\n delta".into());
    let actual = build_viewport(&doc, 400, 480, 1.0, &HashMap::new(), &HashMap::new());
    let (_, expected) = page("alpha<br>beta gamma<br>delta", "normal", 400);
    // A carriage return alone is a space.
    for text in ["alpha", "beta", "gamma", "delta"] {
        let a = run(&actual, text); let e = run(&expected, text);
        assert_eq!((a.x, a.y), (e.x, e.y));
    }
    assert!(matches!(&doc.nodes[node].kind, NodeKind::Text(s) if s == "alpha\r\n beta\r gamma\n delta"));
}

#[test]
fn pre_line_intrinsic_width_uses_the_longest_collapsed_line() {
    let (doc, actual) = page("<span id=box style='display:inline-block'>a  b\nccc</span>", "pre-line", 400);
    let (refdoc, expected) = page("<span id=box style='display:inline-block'>a b</span>", "normal", 400);
    let box_of = |d: &Document, l: &Layout| {
        let node = (0..d.nodes.len()).find(|&n| d.attr(n,"id") == Some("box")).unwrap();
        l.border_rects[node].unwrap().width
    };
    assert_eq!(box_of(&doc, &actual), box_of(&refdoc, &expected));
    assert!(run(&actual,"ccc").y > run(&actual,"a").y);
}

#[test]
fn pre_line_intrinsic_carries_breaks_across_inline_children() {
    for body in ["aaaa\n<span>b</span>", "<span>aaaa\n<span>b</span></span>", "<span>aaaa\n</span>b"] {
        let (doc, actual) = page(&format!("<span id=box style='display:inline-block'>{body}</span>"), "pre-line", 400);
        let node = (0..doc.nodes.len()).find(|&n| doc.attr(n,"id") == Some("box")).unwrap();
        assert_eq!(actual.border_rects[node].unwrap().width, run(&actual,"aaaa").width(), "{body}");
    }
}

#[test]
fn pre_line_intrinsic_retains_the_last_line_for_following_siblings() {
    let (doc, actual) = page("<span id=box style='display:inline-block'><span>aaaa\nb</span><span>cccc</span></span>", "pre-line", 400);
    let node = (0..doc.nodes.len()).find(|&n| doc.attr(n,"id") == Some("box")).unwrap();
    assert_eq!(actual.border_rects[node].unwrap().width, run(&actual,"b").width()+run(&actual,"cccc").width());
}

#[test]
fn pre_line_intrinsic_carries_collapsed_space_through_empty_inline_text() {
    let (doc, actual) = page("<span id=box style='display:inline-block'>a<span> \t </span>b</span>", "pre-line", 400);
    let node = (0..doc.nodes.len()).find(|&n| doc.attr(n,"id") == Some("box")).unwrap();
    let rect=actual.border_rects[node].unwrap();
    assert_eq!(run(&actual,"a").y,run(&actual,"b").y);
    assert_eq!(rect.width, run(&actual,"b").x+run(&actual,"b").width()-rect.x);
}

#[test]
fn pre_line_intrinsic_keeps_collapsed_spaces_from_normal_and_nowrap_children() {
    for body in [
        "<span style='white-space:normal'>a </span>b",
        "a<span style='white-space:normal'> \t </span>b",
        "a<span style='white-space:normal'>\n b</span>",
        "<span style='white-space:nowrap'>a\t</span>b",
        "<span style='white-space:nowrap'>a\nb </span>c",
        "<span style='white-space:normal'><em>a </em></span>b",
        "a<span style='white-space:normal;font-size:8px'> <em style='font-size:16px'>b</em></span>",
    ] {
        let (doc, actual) = page(&format!("<span id=box style='display:inline-block'>{body}</span>"), "pre-line", 400);
        let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();
        let rect=actual.border_rects[node].unwrap();
        let first=actual.runs.first().unwrap();
        assert!(actual.runs.iter().all(|r|r.y==first.y), "unexpected wrap: {body}");
        let right=actual.runs.iter().map(|r|r.x+r.width()).max().unwrap();
        assert_eq!(rect.width,right-rect.x,"{body}");
    }
}

#[test]
fn pre_line_intrinsic_keeps_atomic_and_decoration_space_consumption_distinct() {
    for body in [
        "a <span><i style='display:inline-block;width:8px;height:8px'></i></span>b",
        "a <span><i style='display:inline-block;width:0;height:8px'></i></span>b",
        "a <span style='padding-left:8px'></span>b",
        "a<span style='padding-left:8px'> </span>b",
    ] {
        let (doc, actual)=page(&format!("<span id=box style='display:inline-block'>{body}</span>"),"pre-line",400);
        let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();
        let rect=actual.border_rects[node].unwrap();
        let a=run(&actual,"a");let b=run(&actual,"b");
        assert_eq!(a.y,b.y,"{body}");
        assert_eq!(rect.width,b.x+b.width()-rect.x,"{body}");
    }
}

#[test]
fn pre_line_intrinsic_trims_leading_space_after_empty_decoration() {
    let (doc, actual)=page("<span id=box style='display:inline-block'><span style='padding-left:8px'></span> a</span>","pre-line",400);
    let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();
    let rect=actual.border_rects[node].unwrap();
    assert_eq!(rect.width,8+run(&actual,"a").width());
}

#[test]
fn pre_line_intrinsic_puts_inline_edges_only_on_first_and_last_lines() {
    for (body, first, last, middle) in [("aaaa\nb","aaaa","b",None),("a\nbbbbbb\nc","a","c",Some("bbbbbb"))] {
        let (doc, actual)=page(&format!("<span id=box style='display:inline-block'><span style='padding-left:8px;padding-right:24px'>{body}</span></span>"),"pre-line",400);
        let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();
        let expected=(8+run(&actual,first).width()).max(24+run(&actual,last).width()).max(middle.map_or(0,|text|run(&actual,text).width()));
        assert_eq!(actual.border_rects[node].unwrap().width,expected,"{body}");
    }
}

#[test]
fn pre_line_intrinsic_puts_inline_margins_on_first_and_last_fragments() {
    for (body, first, last, middle) in [("aaaa\nb","aaaa","b",None),("a\nbbbbbb\nc","a","c",Some("bbbbbb"))] {
        let (doc, actual)=page(&format!("<span id=box style='display:inline-block'><span style='margin-left:8px;margin-right:24px'>{body}</span></span>"),"pre-line",400);
        let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();
        let expected=(8+run(&actual,first).width()).max(24+run(&actual,last).width()).max(middle.map_or(0,|text|run(&actual,text).width()));
        assert_eq!(actual.border_rects[node].unwrap().width,expected,"{body}");
    }
}

#[test]
fn pre_line_intrinsic_keeps_breaks_in_normal_wrappers_without_text() {
    for body in ["a<span style='white-space:normal'><br></span>b", "a<span style='white-space:normal'><span><br></span></span>b"] {
        let (doc, actual)=page(&format!("<span id=box style='display:inline-block'>{body}</span>"),"pre-line",400);
        let node=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();
        assert_eq!(actual.border_rects[node].unwrap().width,run(&actual,"a").width().max(run(&actual,"b").width()),"{body}");
        assert!(run(&actual,"b").y>run(&actual,"a").y,"{body}");
    }
}
