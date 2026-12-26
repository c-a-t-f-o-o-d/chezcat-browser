//! Boxes are drawn from their final place and size, in tree order.
use super::*;

fn page(body: &str) -> (Document, Layout) {
    let doc = crate::html::parse_loaded_document(
        &format!("<!doctype html><style>body{{margin:0}}</style><body>{body}"), &|| Ok(())).unwrap();
    let layout = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

/// Colored rectangles in drawing order, and `text` for each run between them.
fn drawn(page: &Layout) -> Vec<(u32, [i32; 4])> {
    page.items.iter().filter_map(|item| match item {
        PaintItem::Rect { x, y, width, height, color, .. } => Some((*color, [*x, *y, *width, *height])),
        PaintItem::Text(run) => Some((u32::MAX, [page.runs[*run].x, 0, 0, 0])),
        _ => None,
    }).collect()
}

#[test]
fn a_box_is_drawn_below_its_content_and_after_earlier_siblings() {
    let (_, page) = page("<div style='background:#010101;height:50px;border-left:3px solid #020202'>a\
        <div style='background:#030303;height:10px'></div></div><div style='background:#040404;height:5px'></div>");
    let colors: Vec<_> = drawn(&page).into_iter().map(|(color, _)| color).collect();
    assert_eq!(colors, [0x010101, 0x020202, u32::MAX, 0x030303, 0x040404]);
}

#[test]
fn moved_and_stretched_boxes_are_drawn_once_where_they_end() {
    // The items are measured first, then centered, stretched and moved.
    let (_, page) = page("<div style='display:flex;height:100px;justify-content:center'>\
        <div style='width:40px;background:#010101;border-bottom:4px solid #020202'><p style='height:9px;margin:0;background:#030303'></p></div>\
        <div style='width:60px;height:20px;align-self:flex-end;background:#040404;position:relative;left:5px;top:-7px'></div></div>");
    assert_eq!(drawn(&page), [
        (0x010101, [150, 0, 40, 100]),
        (0x020202, [150, 96, 40, 4]),
        (0x030303, [150, 0, 40, 9]),
        (0x040404, [195, 73, 60, 20]),
    ]);
    // Stretched items of wrapping columns are laid out twice and drawn once.
    let (_, page) = self::page("<div style='display:flex;flex-flow:column wrap;width:300px;height:100px'>\
        <p style='height:60px;margin:0;background:#010101'></p><p style='height:60px;margin:0;background:#020202'></p></div>");
    assert_eq!(drawn(&page), [(0x010101, [0, 0, 150, 60]), (0x020202, [150, 0, 150, 60])]);
}

#[test]
fn group_and_row_backgrounds_cover_the_cells_at_the_final_height() {
    let (_, page) = page("<table style='border-spacing:2px'><tbody style='background:#010101'><tr style='background:#020202'>\
        <td style='padding:0;width:30px;height:10px'></td><td style='padding:0;width:50px;height:40px;background:#030303'></td></tr></table>");
    assert_eq!(drawn(&page), [
        (0x010101, [2, 2, 30, 40]), (0x010101, [34, 2, 50, 40]),
        (0x020202, [2, 2, 30, 40]), (0x020202, [34, 2, 50, 40]),
        (0x030303, [34, 2, 50, 40]),
    ]);
}

#[test]
fn boxes_draw_no_more_than_the_limit_allows() {
    // Each box draws a background, four borders and a hit region.
    let one = "<b class=b></b>";
    let page = |count: usize| {
        let body = format!("<style>.b{{display:block;background:#010101;border:1px solid #020202}}</style>{}", one.repeat(count));
        self::page(&format!("<div style='display:grid;grid-template-columns:1px'></div>{body}")).1
    };
    let few = page(100);
    assert_eq!(few.items.iter().filter(|item| matches!(item, PaintItem::Rect { .. })).count(), 500);
    let items = 2_500;
    limits::BUDGET.set(limits::Budget { items, ..limits::BUDGET_OF_A_PAGE });
    let lines: String = "a<br>".repeat(900);
    let (_, many) = self::page(&format!("<style>.b{{display:block;background:#010101;border:1px solid #020202}}</style>{}{lines}", one.repeat(300)));
    limits::BUDGET.set(limits::BUDGET_OF_A_PAGE);
    assert!(many.items.len() <= items, "{}", many.items.len());
    assert!(many.reached_limit.get().is_some());
}
