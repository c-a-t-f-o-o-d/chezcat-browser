//! Original combined collapse/forced-break/no-soft-wrap witnesses.
use super::*;

fn page(body: &str, mode: &str, width: i32, zoom: f32) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:24px;white-space:{mode}}}</style><body>{body}</body>"));
    let layout = build_viewport(&doc, width, 480, zoom, &HashMap::new(), &HashMap::new());
    (doc, layout)
}
fn geometry(layout: &Layout) -> Vec<(String, i32, i32, i32)> {
    layout.runs.iter().map(|run| (run.text.clone(), run.x, run.y, run.width())).collect()
}

#[test]
fn preserve_breaks_nowrap_collapses_spaces_keeps_blank_lines_and_overflows_without_soft_wrap() {
    for zoom in [1.0, 2.0] {
        for mode in ["preserve-breaks nowrap", "nowrap preserve-breaks", "none preserve-breaks nowrap"] {
            let (_, actual) = page("  alpha\t beta gamma\n\n delta \t epsilon  ", mode, 80, zoom);
            let (_, control) = page("alpha beta gamma<br><br>delta epsilon", "nowrap", 80, zoom);
            assert_eq!(geometry(&actual), geometry(&control), "{mode}/{zoom}");
            assert_eq!(actual.runs.len(), 5);
            assert_eq!(actual.runs[0].y, actual.runs[2].y);
            assert_eq!(actual.runs[3].y - actual.runs[0].y, (48.0 * zoom) as i32);
            assert!(actual.runs[2].x + actual.runs[2].width() > 80);
            let (_, wrapped) = page("alpha beta gamma", "pre-line", 80, zoom);
            assert!(wrapped.runs.last().unwrap().y > wrapped.runs[0].y);
        }
    }
}

#[test]
fn preserve_breaks_nowrap_crlf_is_one_break_and_dom_text_is_preserved() {
    let (mut doc, _) = page("alpha", "preserve-breaks nowrap", 80, 1.0);
    let node = doc.nodes.iter().position(|n| matches!(&n.kind, NodeKind::Text(s) if s == "alpha")).unwrap();
    let text = "alpha beta\r\n gamma delta\r epsilon zeta\n eta theta";
    doc.nodes[node].kind = NodeKind::Text(text.into());
    for zoom in [1.0, 2.0] {
        let actual = build_viewport(&doc, 80, 480, zoom, &HashMap::new(), &HashMap::new());
        let (_, control) = page("alpha beta<br>gamma delta<br>epsilon zeta<br>eta theta", "nowrap", 80, zoom);
        assert_eq!(geometry(&actual), geometry(&control));
    }
    assert!(matches!(&doc.nodes[node].kind, NodeKind::Text(s) if s == text));
}

#[test]
fn preserve_breaks_nowrap_intrinsic_width_keeps_each_forced_line_unbreakable_across_fragments() {
    for zoom in [1.0, 2.0] {
        let (control_doc, control) = page("<span id=box style='display:inline-block'>aaaa bb</span>", "nowrap", 40, zoom);
        let box_width = |d: &Document, l: &Layout| {
            let node = (0..d.nodes.len()).find(|&n| d.attr(n, "id") == Some("box")).unwrap();
            l.border_rects[node].unwrap().width
        };
        let expected = box_width(&control_doc, &control);
        assert!(expected > 40);
        for body in ["aaaa bb\nccc", "aaaa <span>bb\nccc</span>", "<span>aaaa bb\n</span>ccc"] {
            let (doc, actual) = page(&format!("<span id=box style='display:inline-block'>{body}</span>"), "preserve-breaks nowrap", 40, zoom);
            assert_eq!(box_width(&doc, &actual), expected, "{body}/{zoom}");
            assert_eq!(actual.runs.len(), 3);
            assert_eq!(actual.runs[0].y, actual.runs[1].y);
            assert!(actual.runs[2].y > actual.runs[1].y);
        }
    }
}

#[test]
fn preserve_breaks_nowrap_atomic_inline_children_do_not_wrap_before_forced_break() {
    for zoom in [1.0, 2.0] {
        let atoms = "a<span style='display:inline-block;width:40px'>b</span><span style='display:inline-block;width:40px'>c</span>";
        let (_, actual) = page(&format!("{atoms}\nd"), "preserve-breaks nowrap", 60, zoom);
        let (_, control) = page(&format!("{atoms}<br>d"), "nowrap", 60, zoom);
        assert_eq!(geometry(&actual), geometry(&control));
        assert_eq!(actual.runs.len(), 4);
        assert_eq!(actual.runs[0].y, actual.runs[2].y);
        assert!(actual.runs[3].y > actual.runs[2].y);
    }
}
