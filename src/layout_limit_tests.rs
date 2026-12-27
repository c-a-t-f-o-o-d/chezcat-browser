//! One page over each layout limit, and one that just fits.
use super::*;
use limits::Budget;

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

/// The limit that a page reaches when it may use only this much.
fn limit_with(budget: Budget, body: &str) -> Option<LayoutLimit> {
    limits::BUDGET.set(budget);
    let reached = limit(body);
    limits::BUDGET.set(limits::BUDGET_OF_A_PAGE);
    reached
}

#[test]
fn too_many_boxes_are_reported_with_the_node_that_was_reached() {
    let budget = Budget { visits: 400, ..limits::BUDGET_OF_A_PAGE };
    assert_eq!(limit_with(budget, &"<br>".repeat(380)), None);
    limits::BUDGET.set(budget);
    let (doc, layout) = page(&"<br>".repeat(410));
    limits::BUDGET.set(limits::BUDGET_OF_A_PAGE);
    let reached = layout.reached_limit.get().unwrap();
    assert_eq!(reached.limit, LayoutLimit::Boxes);
    assert!(reached.node > 380 && reached.node < doc.nodes.len(), "{reached:?}");
}

#[test]
fn a_node_takes_no_more_visits_than_the_limit_counts_with() {
    let positioned = "<i style='position:absolute'></i>";
    let nested = |style: &str| format!("<div style='{style}'>").repeat(3) + "<b style='height:30px'>a</b><b hidden></b>" + &"</div>".repeat(3);
    let table = |cell: &str| format!("<div style='display:table'>{}</div>", format!("<i style='display:table-cell{cell}'></i><div style='display:table-row'></div>").repeat(100));
    let mut most = [0.0f64; 2];
    for body in [
        "<br>".repeat(200), "<p>a</p>".repeat(100), positioned.repeat(200), format!("<!--a-->{positioned}").repeat(100),
        format!("<div style='display:flex'>{}</div>", positioned.repeat(200)), format!("<div style='display:grid'>{}</div>", positioned.repeat(200)),
        "<div style='position:absolute'><div style='position:fixed'></div></div>".repeat(100), "<ul><li>a<li>b</ul>".repeat(50),
        format!("<table>{}</table>", "<tr>".repeat(200)), format!("<table>{}</table>", "<tr><td>a<td style='position:absolute'>".repeat(100)),
        table(""), table(";position:absolute"), "<table><caption>a</caption><td><table><td>a</table></table>".repeat(50),
        nested("display:flex").repeat(50), nested("display:inline-flex").repeat(50), nested("display:grid").repeat(50), nested("display:inline-block").repeat(50),
        nested("display:flex;flex-flow:column wrap;height:50px").repeat(50), nested("display:flex;align-items:stretch;flex-direction:column").repeat(50),
        "<button><b>a</b></button><select><option>a</select><input type=hidden>".repeat(50), "<math><mi>x</mi></math>".repeat(50),
    ] {
        let (doc, layout) = page(&body);
        assert_eq!(layout.reached_limit.get(), None, "{body:.80}");
        for (most, visits) in most.iter_mut().zip(limits::VISITED.get()) { *most = most.max(visits as f64 / doc.nodes.len() as f64); }
    }
    // Placing comes twice to some nodes, and measuring once.
    assert!(most[0] > 1.9 && most[0] <= VISITS_PER_NODE as f64 && most[1] > 0.9 && most[1] <= 1.0, "{most:?}");
}

#[test]
fn a_page_as_large_as_the_parser_admits_is_whole() {
    // Text, forced lines, and boxes with all of the items that a box can have.
    let boxes = "<b class=a></b>";
    for (item, nodes, height) in [("<p>a</p>", 2, 20), ("<br>", 1, 20), (boxes, 1, 5)] {
        let count = (crate::html::MAX_LOADED_DOCUMENT_NODES - 40) / nodes;
        let (doc, layout) = page(&format!("<style>*{{margin:0;font-size:16px;line-height:20px}}.a{{display:block;height:1px;background:red;border:2px solid;\
            border-color:red blue green black}}</style><p style='opacity:.5'>a</p>{}<p>end</p>", item.repeat(count)));
        assert!(doc.nodes.len() > crate::html::MAX_LOADED_DOCUMENT_NODES - 40, "{}", doc.nodes.len());
        assert_eq!(layout.reached_limit.get(), None, "{item}");
        assert_eq!(layout.runs.last().map(|run| run.text.as_str()), Some("end"), "{item}");
        assert_eq!(layout.height, count as i32 * height + 40 + 16, "{item}");
        // One element with opacity does not take the page away.
        assert!(!layout.opacity_unavailable && layout.opacity_groups.len() == 1, "{item}");
    }
}

#[test]
fn text_runs_paint_items_and_height_are_reported() {
    let lines = |count: usize| format!("<pre style='margin:0;font-size:1px;line-height:1px'>{}</pre>", "x\n".repeat(count));
    let runs = Budget { runs: 1_000, ..limits::BUDGET_OF_A_PAGE };
    assert_eq!(limit_with(runs, &lines(500)), None);
    assert_eq!(limit_with(runs, &lines(1_005)), Some(LayoutLimit::TextRuns));
    let boxes = "<div style='height:1px;background:red;border-style:solid;border-width:1px 2px 3px 4px;border-color:red blue green black'></div>".repeat(350);
    let items = Budget { items: 2_500, ..limits::BUDGET_OF_A_PAGE };
    assert_eq!(limit_with(items, &boxes), None);
    assert_eq!(limit_with(items, &(lines(900) + &boxes)), Some(LayoutLimit::PaintItems));
    // One length is at most 10,000 pixels, so the height comes from several.
    let tall = |height: i32| "<div style='height:10000px'></div>".repeat(height as usize / 10_000) + "<p>end</p>";
    assert_eq!(limit(&tall(MAX_HEIGHT - 100_000)), None);
    assert_eq!(limit(&tall(MAX_HEIGHT + 100_000)), Some(LayoutLimit::Height));
}

#[test]
fn a_page_beyond_the_former_height_has_its_places() {
    // Rows of tables and flexible containers, and boxes with a place of their
    // own, far below the first million of pixels.
    let (doc, layout) = page(&format!("<style>p{{margin:0}}</style>{}<table style='border-spacing:0'><td style='padding:0;height:50px'><p>cell</p></table>\
        <div style='display:flex;height:40px;align-items:flex-end'><p>flex</p></div><div style='display:grid;row-gap:10px'><p>one</p><p>two</p></div>\
        <div style='position:relative'><p style='position:absolute;top:7px'>placed</p></div>", "<div style='height:10000px'></div>".repeat(1_600)));
    assert_eq!(layout.reached_limit.get(), None);
    let y = |text: &str| layout.runs.iter().find(|run| run.text == text).unwrap_or_else(|| panic!("{text}")).y - 16_000_000;
    // A line is 20 pixels high, and its text starts one pixel below its top.
    assert_eq!([y("cell"), y("flex"), y("one"), y("two"), y("placed")], [1, 50 + 20 + 1, 90 + 1, 90 + 20 + 10 + 1, 140 + 7 + 1]);
    assert!(layout.height > 16_000_000 && doc.nodes.len() < 2_000);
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
    let _small = crate::forms::limits::small();
    let repeat = |open: &str, item: &str, count: usize, close: &str| format!("{open}{}\n{close}", item.repeat(count));
    let few = Budget { entries: 20, ..limits::BUDGET_OF_A_PAGE };
    for (open, item, close, reached) in [
        ("<div>", "<i style='position:absolute'>a</i>", "</div>", LayoutLimit::PositionedBoxes),
        ("<div style='display:flex;flex-direction:column'>", "<i>a</i>", "</div>", LayoutLimit::FlexItems),
        ("<div style='display:grid'>", "<i>a</i>", "</div>", LayoutLimit::Grid),
        ("<table>", "<tr><td>a", "</table>", LayoutLimit::TableSize),
        ("<table>", "<tr>", "</table>", LayoutLimit::TableSize),
        ("<table><tr>", "<td>a", "</table>", LayoutLimit::TableSize),
        ("<div style='display:table'>", "<i style='display:table-cell'>a</i>", "</div>", LayoutLimit::TableSize),
    ] {
        assert_eq!(limit_with(few, &repeat(open, item, 20, close)), None, "{open}{item}");
        assert_eq!(limit_with(few, &repeat(open, item, 21, close)), Some(reached), "{open}{item}");
    }
    assert_eq!(limit(&repeat("<div>", "<input>", crate::forms::limits::SMALL.controls, "</div>")), None);
    assert_eq!(limit(&repeat("<div>", "<input>", crate::forms::limits::SMALL.controls + 1, "</div>")), Some(LayoutLimit::Controls));
    let measured = repeat("<div style='display:flex'><div>", "<i>a</i>", 201, "</div></div>");
    assert_eq!(limit_with(Budget { visits: 400, ..limits::BUDGET_OF_A_PAGE }, &measured), Some(LayoutLimit::Measurements));
}

#[test]
fn containers_beyond_the_former_limits_show_their_last_entry() {
    // Lines are 20 pixels high, and a text starts one pixel below its line.
    let y = |body: String| {
        let (_, layout) = page(&format!("<style>table{{border-spacing:0}}td{{padding:0}}</style>{body}"));
        assert_eq!(layout.reached_limit.get(), None);
        layout.runs.iter().find(|run| run.text == "last").unwrap().y - 1
    };
    let rows = "<tr><td>a<td>b<td>c<td>d<td>e".repeat(5_000);
    assert_eq!(y(format!("<table>{rows}<tr><td>last</table>")), 100_000);
    assert_eq!(y(format!("<table><tr>{}<td>last<tr><td>b</table>", "<td>a".repeat(3_000))), 0);
    let group = "<div style='display:table-row-group'><b style='display:table-cell'>a</b></div>".repeat(5_000);
    assert_eq!(y(format!("<div style='display:table;border-spacing:0'>{group}<b style='display:table-cell'>last</b></div>")), 100_000);
    let items = "<p style='margin:0'>a</p>".repeat(5_000);
    assert_eq!(y(format!("<div style='display:flex;flex-direction:column'>{items}<p style='margin:0'>last</p></div>")), 100_000);
    assert_eq!(y(format!("<div style='display:grid;grid-template-columns:1fr 1fr'>{items}<p style='margin:0'>last</p></div>")), 50_000);
    let placed = "<b style='position:absolute'>a</b>".repeat(5_000);
    assert_eq!(y(format!("{placed}<b style='position:absolute;top:70px'>last</b>")), 70);
}

#[test]
fn a_container_with_all_nodes_of_a_page_is_whole() {
    for (open, item, nodes) in [("<table>", "<tr><td>a", 3), ("<div style='display:flex;flex-direction:column'>", "<p>a</p>", 2), ("<div>", "<b style='position:absolute'>a</b>", 2)] {
        let count = (crate::html::MAX_LOADED_DOCUMENT_NODES - 40) / nodes;
        let (_, layout) = page(&format!("<style>p{{margin:0}}</style>{open}{}", item.repeat(count)));
        assert_eq!(layout.reached_limit.get(), None, "{open}{item}");
        assert_eq!(layout.runs.len(), count, "{open}{item}");
    }
}

#[test]
fn a_whole_page_of_wrapped_columns_is_laid_out_again() {
    // The columns settle their widths after a first pass over all items.
    let (_, layout) = page(&format!("<div style='display:flex;flex-flow:column wrap;height:400px'>{}</div>", "<p>a</p><p>aaaa <b>b</b></p>".repeat(20_000)));
    assert_eq!(layout.reached_limit.get(), None);
}

#[test]
fn sums_over_a_container_stay_in_range() {
    // 70,000 entries of 32,768 pixels are wider than an i32 together.
    for (open, item) in [("<div style='display:flex'>", "<p style='flex:none;width:32768px'></p>"), ("<div style='display:flex;gap:32768px'>", "<p></p>"),
        ("<div style='display:flex;flex-direction:column'>", "<p style='flex:none;height:32768px'></p>"),
        ("<div style='display:grid;gap:32768px'>", "<p></p>"),
        ("<table><tr>", "<td style='min-width:32768px;width:32768px'>"), ("<table style='border-spacing:32768px'><tr>", "<td>")] {
        // The box around it takes its width from the sums as well.
        let (_, layout) = page(&format!("<div style='position:absolute'>{open}{}", item.repeat(70_000)));
        assert!(layout.height <= MAX_HEIGHT, "{open}{item}");
    }
}

#[test]
fn a_positioned_text_is_measured_as_a_block_of_its_own() {
    // Lines can end between these characters, also before the box is placed.
    let text = "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{6587}";
    let width = |tag: &str| {
        let (doc, layout) = page(&format!("a<div style='position:relative;width:10px'><{tag} id=t style='position:absolute'>{text}</{tag}><{tag} style='position:absolute'>{text}</{tag}></div>"));
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
        layout.client_boxes[node].unwrap().width
    };
    assert_eq!(width("i"), width("div"));
}

#[test]
fn cancellation_is_not_a_limit_and_descriptions_name_the_values() {
    let doc = crate::html::parse(&"<p>text</p>".repeat(50));
    let interrupt = crate::javascript::ExecutionInterrupt::new();
    interrupt.cancel();
    let styles = |_: usize| None;
    assert!(build_worker_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new(), &styles, &Book::empty(), &interrupt).is_err());
    for (limit, value) in [(LayoutLimit::Boxes, MAX_VISITS), (LayoutLimit::TextRuns, MAX_RUNS), (LayoutLimit::PaintItems, MAX_ITEMS),
        (LayoutLimit::Height, MAX_HEIGHT as usize), (LayoutLimit::Depth, MAX_DEPTH), (LayoutLimit::PositionedBoxes, MAX_ENTRIES),
        (LayoutLimit::FlexItems, MAX_ENTRIES), (LayoutLimit::Measurements, MAX_VISITS)] {
        let digits: String = limit.description().chars().filter(char::is_ascii_digit).collect();
        assert_eq!(digits, value.to_string(), "{limit:?}");
    }
}

#[test]
fn flex_work_limits_are_reported_only_when_the_work_was_needed() {
    // Attribute text counts as work to read an item again.
    let long = "a".repeat(2 * MAX_FLEX_RELAYOUT * RELAYOUT_BYTES_PER_UNIT);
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
