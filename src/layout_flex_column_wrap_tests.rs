//! Column flex line breaking, per-line sizing, cross-axis placement and the
//! interaction geometry that follows from them.
use super::*;

type Rect = (i32, i32, i32, i32);

struct Page {
    doc: Document,
    layout: Layout,
}

impl Page {
    fn node(&self, id: &str) -> usize {
        (0..self.doc.nodes.len())
            .find(|&n| self.doc.attr(n, "id") == Some(id))
            .unwrap_or_else(|| panic!("missing #{id}"))
    }

    fn rect(&self, id: &str) -> Rect {
        let b = self.layout.border_rects[self.node(id)].unwrap_or_else(|| panic!("no box for #{id}"));
        (b.x, b.y, b.width, b.height)
    }

    fn rects(&self, ids: &str) -> Vec<Rect> {
        ids.split(' ').map(|id| self.rect(id)).collect()
    }

    fn text(&self) -> Vec<&str> {
        self.layout.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

fn page_at(css: &str, body: &str, width: i32, height: i32, zoom: f32) -> Page {
    let doc = crate::html::parse(&format!(
        "<html><head><style>html,body{{margin:0}}{css}</style></head><body>{body}</body></html>"
    ));
    let layout = build_viewport(&doc, width, height, zoom, &HashMap::new(), &HashMap::new());
    Page { doc, layout }
}

fn page(css: &str, body: &str) -> Page {
    page_at(css, body, 600, 400, 1.0)
}

fn boxes(ids: &str) -> String {
    let items: String = ids.split(' ').map(|id| format!("<div id={id} class=i></div>")).collect();
    format!("<div id=box>{items}</div>")
}

const TILE: &str = "#box{display:flex;flex-flow:column wrap;width:300px;height:100px}\
    .i{flex:none;width:40px;height:40px}";

#[test]
fn definite_height_breaks_columns_and_stretches_lines() {
    let p = page(TILE, &boxes("a b c d e"));
    assert_eq!(p.rect("box"), (0, 0, 300, 100));
    assert_eq!(
        p.rects("a b c d e"),
        [(0, 0, 40, 40), (0, 40, 40, 40), (100, 0, 40, 40), (100, 40, 40, 40), (200, 0, 40, 40)]
    );
    let p = page(&format!("{TILE}#box{{align-content:flex-start}}"), &boxes("a b c d e"));
    assert_eq!(
        p.rects("a b c d e"),
        [(0, 0, 40, 40), (0, 40, 40, 40), (40, 0, 40, 40), (40, 40, 40, 40), (80, 0, 40, 40)]
    );
}

#[test]
fn a_line_breaks_only_past_the_inner_main_size() {
    for (height, third) in [(120, (0, 80, 40, 40)), (119, (150, 0, 40, 40))] {
        let p = page(&format!("{TILE}#box{{height:{height}px}}"), &boxes("a b c"));
        assert_eq!(p.rect("c"), third, "{height}");
    }
    // Padding and borders are outside the content box unless box-sizing says otherwise.
    for (sizing, third) in [("content-box", (15, 95, 40, 40)), ("border-box", (165, 15, 40, 40))] {
        let p = page(
            &format!("{TILE}#box{{height:120px;padding:10px;border:5px solid red;box-sizing:{sizing};width:{}px}}",
                if sizing == "border-box" { 330 } else { 300 }),
            &boxes("a b c"),
        );
        assert_eq!(p.rect("c"), third, "{sizing}");
    }
}

#[test]
fn nowrap_columns_keep_one_shrinking_line() {
    let p = page(
        &format!("{TILE}#box{{flex-wrap:nowrap}}.i{{flex:0 1 auto;min-height:0}}"),
        &boxes("a b c d e"),
    );
    assert_eq!(
        p.rects("a b c d e"),
        [(0, 0, 40, 20), (0, 20, 40, 20), (0, 40, 40, 20), (0, 60, 40, 20), (0, 80, 40, 20)]
    );
}

#[test]
fn reversed_axes_are_independent() {
    for (flow, expected) in [
        ("column wrap-reverse", [(260, 0), (260, 40), (220, 0)]),
        ("column-reverse wrap", [(0, 60), (0, 20), (40, 60)]),
        ("column-reverse wrap-reverse", [(260, 60), (260, 20), (220, 60)]),
    ] {
        let p = page(&format!("{TILE}#box{{flex-flow:{flow};align-content:flex-start}}"), &boxes("a b c"));
        let actual: Vec<_> = p.rects("a b c").into_iter().map(|r| (r.0, r.1)).collect();
        assert_eq!(actual, expected, "{flow}");
    }
}

#[test]
fn row_gap_takes_part_in_breaking_and_column_gap_separates_lines() {
    let css = format!("{TILE}#box{{align-content:flex-start;gap:20px 7px}}");
    let p = page(&css, &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (0, 60, 40, 40), (47, 0, 40, 40)]);
    // One more pixel of gap no longer fits two items.
    let p = page(&format!("{css}#box{{row-gap:21px}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (47, 0, 40, 40), (94, 0, 40, 40)]);
    // Percentages use the matching content-box dimension.
    let p = page(&format!("{css}#box{{gap:10% 5%}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (0, 50, 40, 40), (55, 0, 40, 40)]);
}

#[test]
fn every_line_resolves_its_own_flexible_lengths() {
    let css = "#box{display:flex;flex-flow:column wrap;align-content:flex-start;width:300px;height:100px}\
        .i{flex:1 1 40px;width:30px;min-height:0}";
    let p = page(css, &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 30, 50), (0, 50, 30, 50), (30, 0, 30, 100)]);
    // Weighted growth, a maximum that freezes, and an oversized item that shrinks alone.
    let p = page(
        &format!("{css}#b{{flex-grow:3}}#c{{max-height:45px}}#e{{flex:0 1 150px}}"),
        &boxes("a b c d e f"),
    );
    assert_eq!(
        p.rects("a b c d e f"),
        [(0, 0, 30, 45), (0, 45, 30, 55), (30, 0, 30, 45), (30, 45, 30, 55), (60, 0, 30, 100), (90, 0, 30, 100)]
    );
    // Minimum sizes count towards the hypothetical size used for breaking.
    let p = page(&format!("{css}.i{{flex:0 0 10px;min-height:60px}}"), &boxes("a b"));
    assert_eq!(p.rects("a b"), [(0, 0, 30, 60), (30, 0, 30, 60)]);
}

#[test]
fn oversized_empty_and_zero_height_items_break_predictably() {
    let p = page(
        &format!("{TILE}#box{{align-content:flex-start}}#a,#c{{height:150px}}#b{{height:100px}}#d{{height:0}}"),
        &boxes("a b d c"),
    );
    // The zero-height item stays with the line it still fits.
    assert_eq!(p.rects("a b d c"), [(0, 0, 40, 150), (40, 0, 40, 100), (40, 100, 40, 0), (80, 0, 40, 150)]);
    let p = page(TILE, "<div id=box></div>");
    assert_eq!(p.rect("box"), (0, 0, 300, 100));
    let p = page(&format!("{TILE}#box{{height:0;align-content:flex-start}}"), &boxes("a b"));
    assert_eq!(p.rects("a b"), [(0, 0, 40, 40), (40, 0, 40, 40)]);
}

#[test]
fn margins_padding_and_borders_contribute_to_both_axes() {
    let p = page(
        "#box{display:flex;flex-flow:column wrap;align-content:flex-start;width:300px;height:100px}\
         .i{flex:none;width:20px;height:20px;margin:3px 5px 7px 11px;padding:4px;border:2px solid red}",
        &boxes("a b c"),
    );
    // Outer height is 20 + 12 + 10 = 42 and outer width is 20 + 12 + 16 = 48.
    assert_eq!(p.rects("a b c"), [(11, 3, 32, 32), (11, 45, 32, 32), (59, 3, 32, 32)]);
    // A negative margin lets a third item fit the same line.
    let p = page(
        &format!("{TILE}#box{{align-content:flex-start}}#b{{margin-top:-20px}}"),
        &boxes("a b c"),
    );
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (0, 20, 40, 40), (0, 60, 40, 40)]);
}

#[test]
fn align_content_distributes_columns() {
    // Two 40px lines in 300px leave 220px.
    for (value, xs) in [
        ("flex-start", [0, 40]),
        ("flex-end", [220, 260]),
        ("center", [110, 150]),
        ("space-between", [0, 260]),
        ("space-around", [55, 205]),
        ("space-evenly", [73, 187]),
        ("stretch", [0, 150]),
    ] {
        let p = page(&format!("{TILE}#box{{align-content:{value}}}"), &boxes("a b c"));
        assert_eq!([p.rect("a").0, p.rect("c").0], xs, "{value}");
    }
    // Overflowing lines: positional values overflow, distributed values fall back.
    for (value, xs) in [("flex-end", [-20, 20]), ("center", [-10, 30]), ("space-between", [0, 40]), ("stretch", [0, 40])] {
        let p = page(&format!("{TILE}#box{{width:60px;align-content:{value}}}"), &boxes("a b c"));
        assert_eq!([p.rect("a").0, p.rect("c").0], xs, "{value}");
    }
}

#[test]
fn align_items_uses_the_line_rather_than_the_container() {
    let css = format!("{TILE}#box{{align-content:flex-start}}#b{{width:80px}}");
    for (align, x, reversed) in [
        ("flex-start", 0, 260), ("center", 20, 240), ("flex-end", 40, 220),
        ("start", 0, 220), ("end", 40, 260), ("baseline", 0, 260),
    ] {
        let p = page(&format!("{css}#a{{align-self:{align}}}"), &boxes("a b c"));
        assert_eq!((p.rect("a").0, p.rect("c").0), (x, 80), "{align}");
        let p = page(&format!("{css}#box{{flex-wrap:wrap-reverse}}#a{{align-self:{align}}}"), &boxes("a b c"));
        assert_eq!((p.rect("a").0, p.rect("c").0), (reversed, 180), "{align} reversed");
    }
}

#[test]
fn auto_margins_absorb_space_within_their_own_line() {
    let css = format!("{TILE}#box{{align-content:flex-start}}#b{{width:80px}}");
    let p = page(&format!("{css}#a{{margin-left:auto}}#c{{margin-top:auto}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(40, 0, 40, 40), (0, 40, 80, 40), (80, 60, 40, 40)]);
    let p = page(&format!("{css}#a{{margin:0 auto}}#c{{margin:auto 0}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(20, 0, 40, 40), (0, 40, 80, 40), (80, 30, 40, 40)]);
}

#[test]
fn justify_content_applies_to_each_column() {
    for (value, ys) in [
        ("flex-end", [20, 60, 60]),
        ("center", [10, 50, 30]),
        ("space-between", [0, 60, 0]),
        ("space-around", [5, 55, 30]),
    ] {
        let p = page(&format!("{TILE}#box{{justify-content:{value}}}"), &boxes("a b c"));
        assert_eq!([p.rect("a").1, p.rect("b").1, p.rect("c").1], ys, "{value}");
    }
}

#[test]
fn stretched_items_take_the_final_line_width() {
    let css = "#box{display:flex;flex-flow:column wrap;width:300px;height:100px}.i{flex:none;height:40px}\
        #b{width:80px}#c{width:20px}";
    // Lines are 80 and 20 wide; stretching adds 100 to each.
    let p = page(css, &boxes("a b c d"));
    assert_eq!(p.rects("a b c d"), [(0, 0, 180, 40), (0, 40, 80, 40), (180, 0, 20, 40), (180, 40, 120, 40)]);
    let p = page(&format!("{css}#box{{align-content:flex-start}}"), &boxes("a b c d"));
    assert_eq!(p.rects("a b c d"), [(0, 0, 80, 40), (0, 40, 80, 40), (80, 0, 20, 40), (80, 40, 20, 40)]);
    let p = page(&format!("{css}#a{{max-width:50px}}#d{{min-width:150px}}"), &boxes("a b c d"));
    // The minimum widens the second line: 80 + 150 leaves 35 for each line.
    assert_eq!(p.rects("a b c d"), [(0, 0, 50, 40), (0, 40, 80, 40), (115, 0, 20, 40), (115, 40, 185, 40)]);
    let p = page(&format!("{css}#box{{align-items:flex-start}}"), &boxes("a b c d"));
    assert_eq!((p.rect("a").2, p.rect("d").2), (0, 0));
}

#[test]
fn stretched_text_is_laid_out_again_at_the_final_width() {
    let p = page(
        "#box{display:flex;flex-flow:column wrap;width:400px;height:60px;line-height:30px;text-align:right}\
         #box>a{flex:none;background:red}",
        "<div id=box><a id=a href=one>A</a><a id=b href=two>B</a><a id=c href=three>C</a></div>",
    );
    assert_eq!(p.rects("a b c"), [(0, 0, 200, 30), (0, 30, 200, 30), (200, 0, 200, 30)]);
    assert_eq!(p.text(), ["A", "B", "C"]);
    for (run, right) in p.layout.runs.iter().zip([200, 200, 400]) {
        assert_eq!(run.x + run.width(), right, "{}", run.text);
    }
    // The whole stretched area is interactive and maps to its own link.
    for (x, y, target) in [(2, 2, "one"), (198, 58, "two"), (202, 2, "three")] {
        assert_eq!(p.layout.link_at(x, y), Some(target));
    }
    assert_eq!(p.layout.link_at(202, 40), None);
}

#[test]
fn indefinite_height_keeps_one_column() {
    let css = format!("{TILE}#box{{height:auto;gap:10% 5px}}");
    let p = page(&css, &boxes("a b c"));
    assert_eq!(p.rect("box"), (0, 0, 300, 120));
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (0, 40, 40, 40), (0, 80, 40, 40)]);
    // A percentage of an auto-height parent is indefinite as well.
    let p = page(&format!("{css}#box{{height:50%}}"), &format!("<div>{}</div>", boxes("a b c")));
    assert_eq!(p.rect("c"), (0, 80, 40, 40));
    let p = page(&format!("{css}#box{{height:50%;gap:0}}"), &format!("<div style='height:160px'>{}</div>", boxes("a b c")));
    assert_eq!((p.rect("box").3, p.rect("c")), (80, (150, 0, 40, 40)));
}

#[test]
fn maximum_and_minimum_heights_bound_the_automatic_main_size() {
    let css = format!("{TILE}#box{{height:auto}}");
    let p = page(&format!("{css}#box{{max-height:80px}}"), &format!("{}<p id=after>x</p>", boxes("a b c")));
    assert_eq!(p.rect("box"), (0, 0, 300, 80));
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (0, 40, 40, 40), (150, 0, 40, 40)]);
    let p = page(&format!("{css}#box{{max-height:80px}}.i{{width:auto}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 150, 40), (0, 40, 150, 40), (150, 0, 150, 40)]);
    let p = page(&format!("{css}#box{{max-height:120px}}"), &boxes("a b c"));
    assert_eq!((p.rect("box").3, p.rect("c")), (120, (0, 80, 40, 40)));
    let p = page(&format!("{css}#box{{min-height:180px}}#b{{flex-grow:1}}"), &boxes("a b c"));
    assert_eq!(p.rects("box a b c"), [(0, 0, 300, 180), (0, 0, 40, 40), (0, 40, 40, 100), (0, 140, 40, 40)]);
    // The definite height is bounded before lines are collected.
    let p = page(&format!("{TILE}#box{{height:400px;max-height:80px}}"), &boxes("a b c"));
    assert_eq!(p.rect("c"), (150, 0, 40, 40));
}

#[test]
fn nested_columns_wrap_at_the_height_their_parent_assigns() {
    let inner = "#box{display:flex;flex-flow:column wrap}.i{flex:none;height:40px}";
    for (outer, offset) in [
        // Stretched in a definite row, a maximum-height row, and a flexed column item.
        ("#outer{display:flex;height:100px;width:300px}#box{flex:1}", 0),
        ("#outer{display:flex;max-height:100px;width:300px}#box{flex:1}", 0),
        ("#outer{display:flex;flex-direction:column;height:130px;width:300px}#head{flex:none;height:30px}#box{flex:1;min-height:0}", 30),
        ("#outer{display:flex;flex-flow:column wrap;height:130px;width:300px}#head{flex:none;height:30px}#box{flex:1 1 60px;min-height:0}", 30),
    ] {
        let head = if offset == 0 { "" } else { "<div id=head></div>" };
        let p = page(&format!("{inner}{outer}"), &format!("<div id=outer>{head}{}</div>", boxes("a b c")));
        assert_eq!(
            p.rects("box a b c"),
            [(0, offset, 300, 100), (0, offset, 150, 40), (0, offset + 40, 150, 40), (150, offset, 150, 40)],
            "{outer}"
        );
    }
}

#[test]
fn shrink_to_fit_width_includes_every_column() {
    let css = format!("{TILE}#box{{width:auto;column-gap:10px}}");
    for display in [
        "#box{display:inline-flex}",
        "#box{position:absolute;left:0;top:0}",
        "#outer{display:flex}#box{flex:none}",
    ] {
        let p = page(&format!("{css}{display}"), &format!("<div id=outer>{}</div>", boxes("a b c d e")));
        assert_eq!(p.rect("box"), (0, 0, 140, 100), "{display}");
        assert_eq!(p.rect("e"), (100, 0, 40, 40), "{display}");
    }
    let p = page(
        &format!("{css}#box{{display:inline-flex;height:auto;max-height:80px;padding:5px}}"),
        &boxes("a b c"),
    );
    assert_eq!(p.rects("box c"), [(0, 0, 100, 90), (55, 5, 40, 40)]);
    // An automatic height has one column, however wide its items are.
    let p = page(&format!("{css}#box{{display:inline-flex;height:auto}}#b{{width:70px}}"), &boxes("a b c"));
    assert_eq!(p.rect("box"), (0, 0, 70, 120));
}

#[test]
fn shrink_to_fit_measurement_leaves_no_paint_or_counters_behind() {
    let p = page(
        "ol{display:inline-flex;flex-flow:column wrap;height:60px;line-height:30px;margin:0;padding:0 0 0 30px;column-gap:30px}",
        "<ol id=box><li id=a><a href=one>A</a><li id=b><input id=field value=x><li id=c>C</ol>",
    );
    let text = p.text();
    for expected in ["1.", "2.", "3.", "A", "C"] {
        assert_eq!(text.iter().filter(|&&run| run == expected).count(), 1, "{expected}: {text:?}");
    }
    assert_eq!(p.layout.controls.len(), 1);
    assert_eq!(p.rect("c").1, 0);
    assert!(p.rect("c").0 >= p.rect("b").0 + p.rect("b").2 + 30);
    let anchors: Vec<_> = p.layout.anchors.iter().map(|a| a.0.as_str()).collect();
    assert_eq!(anchors, ["box", "a", "b", "field", "c"]);
}

#[test]
fn a_second_layout_pass_replaces_the_first() {
    // Stretching changes every item's width, including nested boxes, links,
    // relative offsets, inline decorations and absolutely positioned children.
    let p = page(
        "#box{display:flex;flex-flow:column wrap;width:400px;height:60px;line-height:30px;position:relative}\
         .i{flex:none;background:red}#moved{position:relative;left:9px}#pin{position:absolute;right:0;top:0}\
         span{background:lime}#b{position:relative}",
        "<div id=box><div id=a class=i><span>A</span></div><div id=b class=i>B<i id=pin>P</i></div><div id=c class=i><b id=moved>C</b></div></div>",
    );
    assert_eq!(p.rects("a b c"), [(0, 0, 200, 30), (0, 30, 200, 30), (200, 0, 200, 30)]);
    let mut text = p.text();
    text.sort_unstable();
    assert_eq!(text, ["A", "B", "C", "P"]);
    let run = |text: &str| p.layout.runs.iter().find(|run| run.text == text).unwrap();
    assert_eq!(run("C").x, 209);
    assert_eq!(run("P").x + run("P").width(), 200);
    let fills = |fill: u32| p.layout.items.iter().filter(|item| matches!(item,
        PaintItem::Rect { color, .. } if *color == fill)).count();
    assert_eq!((fills(0xff0000), fills(0x00ff00)), (3, 1));
}

#[test]
fn repeated_and_single_passes_produce_the_same_page() {
    // Explicit widths equal to the final line widths need no second pass, so
    // both pages must agree in every observable output.
    let contents = [
        "<ol><li>one<li value=7><a href=u>two</a><li>three</ol>",
        "<table><caption>t</caption><tr><td>a<td><b>b</b></table><p id=p>c</p>",
        "<div style='display:grid;grid-template-columns:20px 20px'><i>a</i><i>b</i><i>c</i></div>",
        "<label>n<input name=q value=v></label><button>go</button><textarea>t</textarea>",
        "<div style='position:relative;left:3px'>r<span style='position:absolute;top:2px;left:4px'>s</span></div>",
        "<span style='background:lime;border:1px solid red'>x <a name=k href=v>y</a></span> z",
        "<div style='display:flex;flex-flow:column wrap;height:50px'><p>a</p><p>b</p><p>c</p></div>",
        "<div style='float:left;display:inline-block'>f</div><details open><summary>g</summary>h</details>",
    ];
    for (index, first) in contents.iter().enumerate() {
        let second = contents[(index + 1) % contents.len()];
        let body = format!("<ol>x<li>before</ol><div id=box><div id=a class=i>{first}</div><div id=b class=i>{second}</div></div><p>after</p>");
        let css = "#box{display:flex;flex-flow:column wrap;width:1480px;height:300px}.i{flex:none;height:200px;background:red}";
        let repeated = page_at(css, &body, 1500, 400, 1.0);
        let (a, b) = (repeated.rect("a"), repeated.rect("b"));
        assert!(b.0 == a.2 && a.2 + b.2 == 1480, "{index}: {a:?} {b:?}");
        let single = page_at(&format!("{css}#a{{width:{}px}}#b{{width:{}px}}", a.2, b.2), &body, 1500, 400, 1.0);
        let outputs = |p: &Page| {
            let layout = &p.layout;
            let runs: Vec<_> = layout.runs.iter()
                .map(|r| (r.node, r.x, r.y, r.text.clone(), r.separator_before, r.link)).collect();
            let rects: Vec<_> = layout.border_rects.iter().map(|r| r.map(|r| (r.x, r.y, r.width, r.height))).collect();
            let hits: Vec<_> = (0..layout.height).step_by(7).flat_map(|y| (0..1500).step_by(7).map(move |x| (x, y)))
                .map(|(x, y)| (layout.link_node_at(x, y), layout.link_at(x, y).map(str::to_owned))).collect();
            (runs, rects, hits, format!("{:?}{:?}", layout.items, layout.controls), layout.anchors.clone(),
                (layout.height, layout.scroll_widths.clone(), layout.scroll_heights.clone()))
        };
        let (repeated, single) = (outputs(&repeated), outputs(&single));
        assert_eq!(repeated.0, single.0, "{index}");
        assert_eq!(repeated.1, single.1, "{index}");
        assert_eq!(repeated.2, single.2, "{index}");
        assert_eq!(repeated.3, single.3, "{index}");
        assert_eq!((repeated.4, repeated.5), (single.4, single.5), "{index}");
    }
}

#[test]
fn an_exhausted_relayout_budget_keeps_a_complete_page() {
    // Too many nodes to repeat: lines still wrap and all content appears once.
    let filler = "<i>x</i>".repeat(MAX_FLEX_RELAYOUT / 8);
    let nested = (0..4).fold(filler, |body, _| format!("<div class=w><div>{body}</div></div>"));
    let p = page(
        &format!("{TILE}.w{{display:flex;flex-flow:column wrap;max-height:200px}}i{{display:none}}.i{{width:auto}}"),
        &format!("{}<div>{nested}<b>end</b></div>", boxes("a b c")),
    );
    assert_eq!(p.rect("c"), (150, 0, 150, 40));
    assert_eq!(p.text(), ["end"]);
}

#[test]
fn replaced_items_keep_their_flexed_height_when_the_line_widens() {
    let doc = crate::html::parse(
        "<style>html,body{margin:0}#box{display:flex;flex-flow:column wrap;width:300px;height:100px}\
         #box>*{flex:none}</style><div id=box><img id=a src=a><img id=b src=b><img id=c src=c></div>",
    );
    let sizes = (0..doc.nodes.len())
        .filter(|&n| matches!(&doc.nodes[n].kind, NodeKind::Element { tag, .. } if tag == "img"))
        .map(|n| (n, (60, 50)))
        .collect();
    let layout = build_viewport(&doc, 600, 400, 1.0, &HashMap::new(), &sizes);
    let p = Page { doc, layout };
    assert_eq!(p.rects("a b c"), [(0, 0, 150, 50), (0, 50, 150, 50), (150, 0, 150, 50)]);
}

#[test]
fn order_is_applied_before_lines_are_collected() {
    let p = page(&format!("{TILE}#box{{align-content:flex-start}}#c{{order:-1}}"), &boxes("a b c"));
    assert_eq!(p.rects("c a b"), [(0, 0, 40, 40), (0, 40, 40, 40), (40, 0, 40, 40)]);
}

#[test]
fn viewport_changes_and_zoom_rebreak_columns() {
    let css = format!("{TILE}#box{{width:100%;height:50vh;align-content:flex-start}}");
    for (height, last) in [(400, (0, 80, 40, 40)), (200, (40, 0, 40, 40)), (100, (80, 0, 40, 40))] {
        let p = page_at(&css, &boxes("a b c"), 600, height, 1.0);
        assert_eq!(p.rect("c"), last, "{height}");
    }
    let p = page_at("@media(max-width:300px){#box{flex-wrap:nowrap!important}}", "", 600, 400, 1.0);
    assert!(p.text().is_empty());
    let p = page_at(TILE, &boxes("a b c"), 600, 400, 2.0);
    assert_eq!(p.rects("box a b c"), [(0, 0, 600, 200), (0, 0, 80, 80), (0, 80, 80, 80), (300, 0, 80, 80)]);
}

#[test]
fn overflowing_columns_are_clipped_and_scrollable() {
    let css = "#box{display:flex;flex-flow:column wrap;align-content:flex-start;width:60px;height:80px;overflow:hidden}\
        #box>a{flex:none;width:40px;height:40px;background:red}";
    let body = "<div id=box><a id=a href=one></a><a id=b href=two></a><a id=c href=three></a></div>";
    let p = page(css, body);
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (0, 40, 40, 40), (40, 0, 40, 40)]);
    assert_eq!(p.layout.link_at(5, 45), Some("two"));
    assert_eq!(p.layout.link_at(55, 5), Some("three"));
    assert_eq!(p.layout.link_at(65, 5), None);
    let node = p.node("box");
    assert_eq!((p.layout.scroll_widths[node], p.layout.scroll_heights[node]), (Some(80), Some(80)));
    let p = page(&format!("{css}#box{{overflow:visible}}"), body);
    assert_eq!(p.layout.link_at(65, 5), Some("three"));
}

#[test]
fn deeply_nested_wrapping_columns_stay_bounded() {
    let mut body = "<b>leaf</b>".to_owned();
    for _ in 0..40 {
        body = format!("<div class=w>{body}<i>x</i></div>");
    }
    let p = page(".w{display:flex;flex-flow:column wrap;max-height:300px;align-content:flex-start}", &body);
    assert_eq!(p.text().iter().filter(|&&text| text == "leaf").count(), 1);
    assert_eq!(p.text().iter().filter(|&&text| text == "x").count(), 40);
}

#[test]
fn row_wrapping_geometry_is_unchanged() {
    let p = page(&format!("{TILE}#box{{flex-flow:row wrap;width:100px;height:200px;gap:5px 10px}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (50, 0, 40, 40), (0, 103, 40, 40)]);
}
