//! One page over each layout limit, and one that just fits.
use super::*;

fn page(body: &str) -> (Document, Layout) {
    let doc = crate::html::parse_loaded_document(
        &format!("<!doctype html><style>body{{margin:0}}</style><body>{body}"), &|| Ok(())).unwrap();
    let layout = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

fn limit(body: &str) -> Option<LayoutLimit> {
    page(body).1.reached_limit.get().map(|reached| reached.limit)
}

#[test]
fn ordinary_pages_report_no_limit() {
    for body in ["", "<p>Text</p>", "<div style='display:grid'><p>a</p><p>b</p></div>",
        "<table><tr><td>a<td>b</table>", "<div style='display:flex'><i>a</i><input></div>",
        "<div style='position:absolute;top:-9999px'>a</div>"] {
        assert_eq!(limit(body), None, "{body}");
    }
}

#[test]
fn too_many_boxes_are_reported_with_the_node_that_was_reached() {
    assert_eq!(limit(&"<br>".repeat(MAX_VISITS / 2)), None);
    let (doc, layout) = page(&"<br>".repeat(MAX_VISITS + 10));
    let reached = layout.reached_limit.get().unwrap();
    assert_eq!(reached.limit, LayoutLimit::Boxes);
    assert!(reached.node > MAX_VISITS / 2 && reached.node < doc.nodes.len(), "{reached:?}");
}

#[test]
fn text_runs_paint_items_and_height_are_reported() {
    let lines = |count: usize| format!("<pre style='margin:0;font-size:1px;line-height:1px'>{}</pre>", "x\n".repeat(count));
    assert_eq!(limit(&lines(MAX_RUNS / 2)), None);
    assert_eq!(limit(&lines(MAX_RUNS + 5)), Some(LayoutLimit::TextRuns));
    let boxes = "<div style='height:1px;background:red;border-style:solid;border-width:1px 2px 3px 4px;border-color:red blue green black'></div>".repeat(35_000);
    assert_eq!(limit(&(lines(90_000) + &boxes)), Some(LayoutLimit::PaintItems));
    // One length is at most 10,000 pixels, so the height comes from several.
    let tall = |count: usize| "<div style='height:10000px'></div>".repeat(count) + "<p>end</p>";
    assert_eq!(limit(&tall(90)), None);
    assert_eq!(limit(&tall(110)), Some(LayoutLimit::Height));
}

#[test]
fn content_below_the_depth_limit_is_reported() {
    let nested = |depth: usize, text: &str| {
        let mut doc = crate::html::parse(&format!("<!doctype html><body>{}{text}", "<div></div>".repeat(depth)));
        let body = (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "body")).unwrap();
        // The parser stops at fewer open elements than script can nest.
        let children = std::mem::take(&mut doc.nodes[body].children);
        let mut parent = body;
        for child in children {
            doc.nodes[parent].children.push(child);
            parent = child;
        }
        build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new()).reached_limit.get().map(|reached| reached.limit)
    };
    assert_eq!(nested(100, "text"), None);
    assert_eq!(nested(150, "text"), Some(LayoutLimit::Depth));
}

#[test]
fn container_limits_report_only_what_they_leave_out() {
    let repeat = |open: &str, item: &str, count: usize, close: &str| format!("{open}{}\n{close}", item.repeat(count));
    let absolute = "<i style='position:absolute'>a</i>";
    assert_eq!(limit(&repeat("<div>", absolute, MAX_POSITIONED, "</div>")), None);
    assert_eq!(limit(&repeat("<div>", absolute, MAX_POSITIONED + 1, "</div>")), Some(LayoutLimit::PositionedBoxes));
    let flex = "<div style='display:flex;flex-direction:column'>";
    assert_eq!(limit(&repeat(flex, "<i>a</i>", MAX_FLEX_ITEMS, "</div>")), None);
    assert_eq!(limit(&repeat(flex, "<i>a</i>", MAX_FLEX_ITEMS + 1, "</div>")), Some(LayoutLimit::FlexItems));
    assert_eq!(limit(&repeat("<div style='display:grid'>", "<i>a</i>", MAX_FLEX_ITEMS + 1, "</div>")), Some(LayoutLimit::Grid));
    assert_eq!(limit(&repeat("<table>", "<tr><td>a", 2_048, "</table>")), None);
    assert_eq!(limit(&repeat("<table>", "<tr><td>a", 2_049, "</table>")), Some(LayoutLimit::TableSize));
    assert_eq!(limit(&repeat("<table><tr>", "<td>a", 128, "</table>")), None);
    assert_eq!(limit(&repeat("<table><tr>", "<td>a", 129, "</table>")), Some(LayoutLimit::TableSize));
    assert_eq!(limit(&repeat("<div>", "<input>", forms::MAX_CONTROLS, "</div>")), None);
    assert_eq!(limit(&repeat("<div>", "<input>", forms::MAX_CONTROLS + 1, "</div>")), Some(LayoutLimit::Controls));
    assert_eq!(limit(&repeat("<div style='display:flex'><div>", "<i>a</i>", MAX_VISITS / 2 + 1, "</div></div>")), Some(LayoutLimit::Measurements));
}

#[test]
fn cancellation_is_not_a_limit_and_descriptions_name_the_values() {
    let doc = crate::html::parse(&"<p>text</p>".repeat(50));
    let interrupt = crate::javascript::ExecutionInterrupt::new();
    interrupt.cancel();
    let styles = |_: usize| None;
    assert!(build_worker_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new(), &styles, &Book::empty(), &interrupt).is_err());
    for (limit, value) in [(LayoutLimit::Boxes, MAX_VISITS), (LayoutLimit::TextRuns, MAX_RUNS), (LayoutLimit::PaintItems, MAX_ITEMS),
        (LayoutLimit::Height, MAX_HEIGHT as usize), (LayoutLimit::Depth, MAX_DEPTH), (LayoutLimit::PositionedBoxes, MAX_POSITIONED),
        (LayoutLimit::FlexItems, MAX_FLEX_ITEMS), (LayoutLimit::Measurements, MAX_VISITS)] {
        let digits: String = limit.description().chars().filter(char::is_ascii_digit).collect();
        assert_eq!(digits, value.to_string(), "{limit:?}");
    }
}

#[test]
fn flex_work_limits_are_reported_only_when_the_work_was_needed() {
    // Attribute text counts as work to read an item again.
    let long = "a".repeat(MAX_FLEX_RELAYOUT * RELAYOUT_BYTES_PER_UNIT);
    let columns = |width: &str, data: &str| format!("<div style='display:flex;flex-flow:column wrap;width:300px;height:100px'>\
        <p style='height:60px;{width}'>one</p><p title='{data}' style='height:60px;{width}'>two</p></div>");
    assert_eq!(limit(&columns("", "short")), None);
    assert_eq!(limit(&columns("", &long)), Some(LayoutLimit::FlexRepeat));
    // Items with their own width are right after the first pass.
    assert_eq!(limit(&columns("width:80px", &long)), None);

    let row = format!("<div style='display:flex'>{}</div>", "<i style='flex:1'>a</i>".repeat(20));
    limits::FLEX_WORK.set(20);
    assert_eq!(limit(&row), None);
    limits::FLEX_WORK.set(19);
    assert_eq!(limit(&row), Some(LayoutLimit::FlexWork));
    limits::FLEX_WORK.set(MAX_FLEX_WORK);
    assert_eq!(limit(&row), None);
}
