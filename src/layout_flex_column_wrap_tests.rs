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

/// Counts interruption checks and repeated passes on this thread so that tests
/// can stop layout at an exact, reproducible point.
pub(super) mod probe {
    use crate::javascript::ExecutionInterrupt;
    use std::cell::RefCell;

    #[derive(Default)]
    pub(crate) struct Probe {
        pub polls: usize,
        /// Interruption checks made before and after each repeated pass.
        pub repeats: Vec<(usize, usize)>,
        pub denied: usize,
        pub cancel: Option<(usize, ExecutionInterrupt)>,
        /// Report an exhausted resource limit from this check onwards.
        pub exhaust: Option<usize>,
    }

    thread_local!(static PROBE: RefCell<Probe> = RefCell::default());

    pub(crate) fn with<T>(probe: Probe, run: impl FnOnce() -> T) -> (T, Probe) {
        PROBE.set(probe);
        let value = run();
        (value, PROBE.take())
    }

    pub(crate) fn poll() -> bool {
        PROBE.with_borrow_mut(|probe| {
            probe.polls += 1;
            if let Some((at, interrupt)) = &probe.cancel {
                if probe.polls >= *at { interrupt.cancel(); }
            }
            probe.exhaust.is_some_and(|at| probe.polls >= at)
        })
    }

    pub(crate) fn repeat_started() -> usize {
        PROBE.with_borrow_mut(|probe| {
            probe.repeats.push((probe.polls, usize::MAX));
            probe.repeats.len() - 1
        })
    }

    pub(crate) fn repeat_finished(index: usize) {
        PROBE.with_borrow_mut(|probe| probe.repeats[index].1 = probe.polls);
    }

    pub(crate) fn repeat_denied() {
        PROBE.with_borrow_mut(|probe| probe.denied += 1);
    }
}
use probe::Probe;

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
    for (value, xs) in [
        ("flex-end", [-20, 20]), ("center", [-10, 30]), ("unsafe center", [-10, 30]), ("safe center", [0, 40]),
        ("space-between", [0, 40]), ("space-around", [0, 40]), ("space-evenly", [0, 40]), ("stretch", [0, 40]),
    ] {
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
fn percentage_heights_need_a_definite_container_height() {
    // Bounds on an automatic height limit the lines but are no percentage basis.
    let css = format!("{TILE}#box{{height:auto;min-height:100px}}#b,#c{{height:60%}}");
    let p = page(&css, &boxes("a b c"));
    assert_eq!(p.rects("box a b c"), [(0, 0, 300, 100), (0, 0, 40, 40), (0, 40, 40, 0), (0, 40, 40, 0)]);
    let p = page(&format!("{css}.i{{width:auto}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 300, 40), (0, 40, 300, 0), (0, 40, 300, 0)]);
    // The same percentages count once the height is definite, or assigned.
    let definite = [(0, 0, 300, 100), (0, 0, 40, 40), (0, 40, 40, 60), (150, 0, 40, 60)];
    let p = page(&format!("{css}#box{{height:100px}}"), &boxes("a b c"));
    assert_eq!(p.rects("box a b c"), definite);
    let p = page(&format!("{css}#box{{min-height:0;width:300px}}#o{{display:flex;height:100px}}"), &format!("<div id=o>{}</div>", boxes("a b c")));
    assert_eq!(p.rects("box a b c"), definite);
    // Widths, margins and nested percentages use the final line geometry.
    let p = page(&format!("{TILE}.i{{width:25%}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 75, 40), (0, 40, 75, 40), (150, 0, 75, 40)]);
    let p = page(&format!("{TILE}.i{{margin:5%;width:auto;height:30px}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(15, 15, 70, 30), (115, 15, 70, 30), (215, 15, 70, 30)]);
    let p = page(&format!("{TILE}#a{{width:auto}}#k{{width:50%;height:50%}}"),
        "<div id=box><div id=a class=i><div id=k></div></div><div class=i></div><div class=i></div></div>");
    assert_eq!(p.rects("a k"), [(0, 0, 150, 40), (0, 0, 75, 20)]);
}

/// A height that a parent assigns is a percentage basis whether or not it
/// happens to equal the height the container already had.
#[test]
fn assigned_heights_resolve_percentages_at_every_size() {
    let columns = |x| [(0, 0, 40, 40), (0, 40, 40, 60), (x, 0, 40, 60)];
    for parent in [
        "#o{display:flex;height:100px}",
        "#o{display:flex;flex-direction:column;height:100px}#box{flex:1}",
        "#o{display:flex;flex-flow:column wrap;height:100px}#box{flex:1}",
        "#o{display:grid;height:100px}",
        "#o{display:grid;height:200px}#box{height:50%!important}",
        "#o{display:flex;flex-direction:column;height:100px}#m{display:flex;flex:1}",
    ] {
        for bounds in ["", "min-height:100px", "min-height:99px", "max-height:100px", "min-height:100px;max-height:100px", "min-height:50%"] {
            for height in ["60%", "calc(50% + 10px)", "calc(70% - 10px)"] {
                let css = format!("{TILE}#box{{height:auto;{bounds}}}{parent}#b,#c{{height:{height}}}#m{{width:300px}}");
                let inner = boxes("a b c");
                let inner = if parent.contains("#m") { format!("<div id=m>{inner}</div>") } else { inner };
                let p = page(&css, &format!("<div id=o>{inner}</div>"));
                assert_eq!(p.rects("a b c"), columns(150), "{parent} {bounds} {height}");
                assert_eq!(p.rect("box"), (0, 0, 300, 100), "{parent} {bounds} {height}");
            }
            let css = format!("{TILE}#box{{height:auto;{bounds};flex-wrap:wrap-reverse}}{parent}#b,#c{{height:60%}}#m{{width:300px}}");
            let inner = boxes("a b c");
            let inner = if parent.contains("#m") { format!("<div id=m>{inner}</div>") } else { inner };
            let p = page(&css, &format!("<div id=o>{inner}</div>"));
            assert_eq!(p.rects("a b c"), columns(0).map(|(x, y, w, h)| (260 - if y == 0 && h == 60 { 150 } else { x }, y, w, h)),
                "{parent} {bounds} reversed");
        }
    }
    // The same holds when the assigned height equals the natural one.
    let p = page(&format!("{TILE}#o{{display:flex;height:80px}}#box{{height:auto}}#c{{height:60%}}"),
        &format!("<div id=o>{}</div>", boxes("a b c")));
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (0, 40, 40, 40), (150, 0, 40, 48)]);
    // Without stretching, bounds alone still give percentages no basis.
    let p = page(&format!("{TILE}#o{{display:flex;height:100px;align-items:flex-start}}#box{{height:auto;min-height:100px}}#b,#c{{height:60%}}"),
        &format!("<div id=o>{}</div>", boxes("a b c")));
    assert_eq!(p.rects("b c"), [(0, 40, 40, 0), (0, 40, 40, 0)]);
}

/// Percentages of a height that is known before layout bound the columns that
/// a shrink-to-fit width has to include.
#[test]
fn shrink_to_fit_width_resolves_known_percentage_heights() {
    for height in [
        "height:50%", "height:calc(25% + 50px)", "height:calc(60% - 20px)", "max-height:50%",
        "max-height:calc(40% + 20px)", "height:300%;max-height:50%", "height:10%;min-height:50%",
    ] {
        for (parent, own) in [
            ("#o{height:200px}", "display:inline-flex"),
            ("#o{height:200px}#m{height:100%}", "display:inline-flex"),
            ("html,body{height:100%}#o{height:50%}", "display:inline-flex"),
            ("#o{height:200px;position:relative}", "position:absolute"),
            ("#o{height:200px;display:flex}#m{display:flex}", ""),
            ("#o{height:200px;box-sizing:border-box;border:solid red;border-width:0}", "display:inline-flex"),
        ] {
            let nested = parent.contains("#m");
            for (wrap, xs) in [("wrap", [0, 0, 40]), ("wrap-reverse", [40, 40, 0])] {
                let inner = boxes("a b c");
                let inner = if nested { format!("<div id=m>{inner}</div>") } else { inner };
                let p = page(
                    &format!("{TILE}{parent}#box{{width:auto;height:auto;{own};{height};flex-wrap:{wrap}}}"),
                    &format!("<div id=o>{inner}</div>"),
                );
                assert_eq!(p.rect("box"), (0, 0, 80, 100), "{parent} {height} {wrap}");
                assert_eq!(p.rects("a b c").iter().map(|r| r.0).collect::<Vec<_>>(), xs, "{parent} {height} {wrap}");
            }
        }
    }
    // Heights that stretching or opposing insets determine are known as well.
    for (parent, own) in [
        ("#o{height:100px;display:flex}", "height:auto"),
        ("#o{height:120px;display:flex}", "height:auto;margin:5px 0 15px"),
        ("#o{height:150px;position:relative}", "height:auto;position:absolute;top:20px;bottom:30px"),
    ] {
        let p = page(&format!("{TILE}{parent}#box{{width:auto;{own}}}"), &format!("<div id=o>{}</div>", boxes("a b c")));
        assert_eq!((p.rect("box").2, p.rect("box").3), (80, 100), "{parent} {own}");
    }
    // A percentage without a basis is automatic: one column.
    let p = page(&format!("{TILE}#box{{display:inline-flex;width:auto;height:50%}}"), &format!("<div id=o>{}</div>", boxes("a b c")));
    assert_eq!(p.rect("box"), (0, 0, 40, 120));
}

/// Percentages of the width being computed do not shrink the measured columns.
#[test]
fn shrink_to_fit_columns_use_content_widths_for_percentage_items() {
    let item = |id: &str| format!("<div id={id} class=i><p></p></div>");
    let body = format!("<div id=box>{}{}{}</div>", item("a"), item("b"), item("c"));
    let css = format!("{TILE}p{{margin:0;width:48px;height:10px}}#box{{display:inline-flex;width:auto}}");
    for (width, item) in [
        ("width:auto", 48), ("width:50%", 48), ("width:calc(25% + 24px)", 48),
        ("width:auto;max-width:50%", 48), ("width:auto;min-width:50%", 48), ("width:auto;max-width:calc(50% - 8px)", 40),
    ] {
        let p = page(&format!("{css}.i{{{width}}}"), &body);
        assert_eq!(p.rects("box a c"), [(0, 0, 96, 100), (0, 0, item, 40), (48, 0, item, 40)], "{width}");
    }
}

/// The minimum is the widest item and the maximum every column, so a box in a
/// narrow container shrinks to it and lets the columns overflow.
#[test]
fn shrink_to_fit_columns_shrink_to_the_available_width() {
    for (wrap, xs) in [("wrap", [0, 40]), ("wrap-reverse", [20, -20])] {
        for (available, width) in [(200, 80), (80, 80), (60, 60), (20, 40)] {
            let p = page(
                &format!("{TILE}#o{{width:{available}px}}#box{{display:inline-flex;width:auto;flex-wrap:{wrap}}}"),
                &format!("<div id=o>{}</div>", boxes("a b c")),
            );
            assert_eq!(p.rect("box").2, width, "{wrap} {available}");
            if width == 60 {
                assert_eq!([p.rect("a").0, p.rect("c").0], xs, "{wrap}");
            }
        }
    }
}

#[test]
fn check_gap_on_auto_vs_definite() {
    let cases = [
        ("height:80px", "25%", [0, 40, 80]),
        ("height:auto;max-height:80px", "0px", [0, 0, 40]),
        ("height:auto;max-height:80px", "25%", [0, 0, 40]),
    ];
    for (h, gap, expected) in cases {
        let css = format!("#box{{display:flex;flex-flow:column wrap;width:200px;{h};row-gap:{gap};align-content:flex-start}}.i{{flex:none;width:40px;height:40px}}");
        let p = page(&css, &boxes("a b c"));
        assert_eq!([p.rect("a").0, p.rect("b").0, p.rect("c").0], expected, "{h} {gap}");
    }
}

#[test]
fn check_gap_calc_on_auto() {
    let css = "#box{display:flex;flex-flow:column wrap;width:200px;height:auto;row-gap:calc(5px + 25%);align-content:flex-start}.i{flex:none;width:40px;height:40px}";
    let p = page(css, &boxes("a b c"));
    assert_eq!([p.rect("a").1, p.rect("b").1, p.rect("c").1], [0, 45, 90]);
}

/// A percentage row gap counts as zero while the height is automatic, also
/// after a minimum or maximum changed it, and keeps any length added to it.
/// https://drafts.csswg.org/css-gaps-1/#gap-percent
#[test]
fn percentage_row_gaps_of_automatic_heights_keep_only_their_length() {
    let item = ".i{flex:none;width:40px;height:40px}";
    let base = format!("#box{{display:flex;width:200px;align-content:flex-start}}{item}");
    for (gap, length) in [("25%", 0), ("calc(5px + 25%)", 5), ("calc(25% + 5px)", 5), ("calc(25% - 5px)", 0)] {
        let step = 40 + length;
        for wrap in ["nowrap", "wrap", "wrap-reverse"] {
            let x = if wrap == "wrap-reverse" { 160 } else { 0 };
            let single = [(x, 0, 40, 40), (x, step, 40, 40), (x, 2 * step, 40, 40)];
            for bounds in ["", "min-height:300px", "max-height:300px", "min-height:10%;max-height:50%"] {
                let p = page(&format!("{base}#box{{flex-flow:column {wrap};row-gap:{gap};{bounds}}}"), &boxes("a b c"));
                assert_eq!(p.rects("a b c"), single, "{wrap} {gap} {bounds}");
            }
            if wrap == "nowrap" { continue; }
            // A maximum is still the limit at which columns wrap.
            let next = if x == 0 { 40 } else { 120 };
            for bounds in ["max-height:90px", "max-height:80px;min-height:90px"] {
                let p = page(&format!("{base}#box{{flex-flow:column {wrap};row-gap:{gap};{bounds}}}"), &boxes("a b c"));
                assert_eq!(p.rects("a b c"), [single[0], single[1], (next, 0, 40, 40)], "{wrap} {gap} {bounds}");
            }
            // The same gap applies when the items are laid out a second time.
            let p = page(&format!("{base}#box{{flex-flow:column {wrap};row-gap:{gap};max-height:90px;align-content:stretch}}.i{{width:auto}}"),
                &boxes("a b c"));
            let (first, second) = if x == 0 { (0, 100) } else { (100, 0) };
            assert_eq!(p.rects("a b c"), [(first, 0, 100, 40), (first, step, 100, 40), (second, 0, 100, 40)], "{wrap} {gap} repeated");
            // And in the width measured for a shrink-to-fit container.
            let p = page(&format!("{base}#box{{display:inline-flex;width:auto;flex-flow:column {wrap};row-gap:{gap};max-height:90px}}"),
                &boxes("a b c"));
            assert_eq!(p.rect("box").2, 80, "{wrap} {gap} shrink-to-fit");
        }
        // Row containers separate their lines by the same gap.
        for bounds in ["", "min-height:200px", "max-height:50px"] {
            let p = page(&format!("{base}#box{{width:40px;flex-flow:row wrap;row-gap:{gap};{bounds}}}"), &boxes("a b c"));
            assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (0, step, 40, 40), (0, 2 * step, 40, 40)], "row {gap} {bounds}");
        }
    }
    // A definite height, specified or assigned, remains the basis.
    for (parent, height) in [
        ("", "height:200px"),
        ("", "height:300px;max-height:200px"),
        ("#o{height:400px}", "height:50%"),
        ("#o{display:flex;height:200px}", "height:auto"),
        ("#o{display:flex;height:200px}", "height:auto;min-height:200px"),
        ("#o{display:flex;flex-direction:column;height:200px}", "flex:1"),
        ("#o{display:grid;height:200px}", "height:auto"),
    ] {
        for (gap, length) in [("25%", 50), ("calc(5px + 25%)", 55), ("calc(25% - 5px)", 45)] {
            for (wrap, first, second) in [("wrap", 0, 40), ("wrap-reverse", 160, 120)] {
                let p = page(&format!("{base}#box{{flex-flow:column {wrap};row-gap:{gap};{height}}}{parent}"),
                    &format!("<div id=o>{}</div>", boxes("a b c")));
                assert_eq!(p.rects("a b c"), [(first, 0, 40, 40), (first, 40 + length, 40, 40), (second, 0, 40, 40)],
                    "{parent} {height} {gap} {wrap}");
            }
        }
    }
}

/// Compare generated containers with a direct calculation of their lines, over
/// parents that make the height definite in different ways or not, percentages mixed
/// with lengths, minimum and maximum heights, gaps and both cross directions.
#[test]
fn generated_columns_match_a_direct_calculation() {
    // A length `percent`% + `pixels` and its value against a 200px basis.
    let length = |percent: i32, pixels: i32| match (percent, pixels) {
        (0, _) => format!("{pixels}px"),
        (_, 0) => format!("{percent}%"),
        _ => format!("calc({percent}% + {pixels}px)"),
    };
    let mut state = 7u32;
    let mut next = |bound: i32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 16) as i32 % bound
    };
    for case in 0..800 {
        let (parent, own, specified) = [
            ("", "display:inline-flex", false),
            ("", "display:inline-flex", false),
            ("height:200px", "display:inline-flex", true),
            ("height:200px;position:relative", "position:absolute;top:0;left:0", true),
            ("height:200px;display:flex", "", true),
            ("height:200px;display:flex", "", false),
            ("height:200px;display:flex;flex-direction:column;align-items:flex-start", "flex:none", true),
        ][next(7) as usize];
        // The basis of the container is always 200px, unless there is none.
        let definite = !parent.is_empty();
        let mut pick = |percents: [i32; 4], pixels: [i32; 4]| {
            let (percent, pixels) = (percents[next(4) as usize], pixels[next(4) as usize]);
            (length(percent, pixels), (definite || percent == 0).then_some((200 * percent / 100 + pixels).max(0)))
        };
        let height = pick([0, 25, 50, 75], [40, 60, 90, 20]);
        let minimum = pick([0, 0, 10, 30], [0, 10, 50, 0]);
        let maximum = pick([0, 50, 60, 100], [90, 100, 120, 30]);
        let (minimum, maximum) = ((minimum.0, minimum.1.unwrap_or(0)), (maximum.0, maximum.1.unwrap_or(i32::MAX)));
        // A percentage of the content height; the lines of a cyclic one remain.
        let resolve = |content: i32, percent: i32, pixels: i32| {
            f64::from(content * percent).mul_add(0.01, f64::from(pixels)).round() as i32
        };
        let (gap_percent, gap_pixels, column_gap) =
            ([0, 0, 5, 10][next(4) as usize], [0, 5, 10, 0][next(4) as usize], [0, 7, 3, 0][next(4) as usize]);
        let sizes: Vec<(i32, i32, i32)> = (0..7).map(|_| {
            let (percent, pixels) = ([0, 0, 0, 10, 20, 50][next(6) as usize], [10, 20, 30, 40][next(4) as usize]);
            (percent, pixels, 10 + 10 * next(5))
        }).collect();
        // Without a basis, percentage heights are automatic: these are empty.
        let natural = sizes.iter().map(|&(percent, pixels, _)| if percent == 0 { pixels } else { 0 }).sum::<i32>() + 6 * gap_pixels;
        let content = if !definite { natural } else if specified { height.1.unwrap() } else { 200 }.min(maximum.1).max(minimum.1);
        let gaps = (resolve(if definite { content } else { 0 }, gap_percent, gap_pixels), column_gap);
        let items: Vec<(String, i32, i32)> = sizes.iter().map(|&(percent, pixels, width)| {
            let height = if definite || percent == 0 { resolve(content, percent, pixels) } else { 0 };
            (length(percent, pixels), width, height)
        }).collect();
        let reverse = next(2) == 1;
        // Collect lines, then place them from the cross-start edge.
        let mut lines: Vec<(i32, i32)> = Vec::new();
        let mut places = Vec::new();
        for &(_, width, height) in &items {
            let line = lines.len().saturating_sub(1);
            match lines.last_mut() {
                Some((used, widest)) if *used + gaps.0 + height <= content => {
                    places.push((line, *used + gaps.0));
                    *used += gaps.0 + height;
                    *widest = width.max(*widest);
                }
                _ => {
                    places.push((lines.len(), 0));
                    lines.push((height, width));
                }
            }
        }
        let total: i32 = lines.iter().map(|line| line.1).sum::<i32>() + gaps.1 * (lines.len() as i32 - 1);
        let expected: Vec<Rect> = items.iter().zip(&places).map(|(&(_, width, height), &(line, y))| {
            let start = lines[..line].iter().map(|line| line.1 + gaps.1).sum::<i32>();
            (if reverse { total - start - width } else { start }, y, width, height)
        }).collect();

        let ids = "a b c d e f g";
        let sizes: String = ids.split(' ').zip(&items)
            .map(|(id, (height, width, _))| format!("#{id}{{width:{width}px;height:{height}}}")).collect();
        let css = format!("#o{{width:2000px;{parent}}}#box{{display:flex;flex-flow:column {};align-content:flex-start;{own};\
            height:{};min-height:{};max-height:{};gap:{} {}px}}.i{{flex:none}}{sizes}",
            if reverse { "wrap-reverse" } else { "wrap" }, if specified { &height.0 } else { "auto" },
            minimum.0, maximum.0, length(gap_percent, gap_pixels), gaps.1);
        let p = page_at(&css, &format!("<div id=o>{}</div>", boxes(ids)), 2000, 400, 1.0);
        // Baseline alignment may move an inline-level container as a whole.
        let (x, y, width, height) = p.rect("box");
        assert_eq!((x, width, height), (0, total, content), "case {case}: {css}");
        let actual: Vec<Rect> = p.rects(ids).into_iter().map(|r| (r.0, r.1 - y, r.2, r.3)).collect();
        assert_eq!(actual, expected, "case {case}: {css}");
    }
}

#[test]
fn grid_items_and_table_cells_never_overlap_their_columns() {
    let tall = |body: String| format!("<div id=g>{body}<div id=t></div></div>");
    let grid = format!("{TILE}#g{{display:grid;grid-template-columns:200px 100px}}#t{{height:160px}}#box{{width:auto}}");
    // The row height is known only after the item was laid out in one column.
    // Its stretched items cannot be repeated there, so the column is kept.
    let p = page(&format!("{grid}#box{{height:50%}}.i{{width:auto}}"), &tall(boxes("a b c")));
    assert_eq!(p.rects("box a b c"), [(0, 0, 200, 80), (0, 0, 200, 40), (0, 40, 200, 40), (0, 80, 200, 40)]);
    let nested = format!("<div id=row>{}</div>", boxes("a b c"));
    let p = page(&format!("{grid}#row{{display:flex;height:50%}}#box{{flex:1;height:auto}}.i{{width:auto}}"), &tall(nested));
    assert_eq!(p.rects("box a b c"), [(0, 0, 200, 80), (0, 0, 200, 40), (0, 40, 200, 40), (0, 80, 200, 40)]);
    // Items whose widths do not depend on the lines are free to break.
    let p = page(&format!("{grid}#box{{height:50%}}"), &tall(boxes("a b c")));
    assert_eq!(p.rects("box a b c"), [(0, 0, 200, 80), (0, 0, 40, 40), (0, 40, 40, 40), (100, 0, 40, 40)]);
    // Heights known in time break and stretch as they do elsewhere.
    for height in ["height:80px", "height:auto;max-height:80px"] {
        let p = page(&format!("{grid}#box{{{height}}}.i{{width:auto}}"), &tall(boxes("a b c")));
        assert_eq!(p.rects("box a b c"), [(0, 0, 200, 80), (0, 0, 100, 40), (0, 40, 100, 40), (100, 0, 100, 40)], "{height}");
    }
    let table = format!("{TILE}table{{border-spacing:0}}td{{padding:0}}");
    let cell = format!("<table><tr><td id=t>{}</table>", boxes("a b c"));
    let p = page(&format!("{table}#t{{height:160px;width:300px}}#box{{height:50%;width:auto}}.i{{width:auto}}"), &cell);
    assert_eq!(p.rects("box a b c"), [(0, 0, 300, 80), (0, 0, 150, 40), (0, 40, 150, 40), (150, 0, 150, 40)]);
    // An automatic table is as wide as every column of its cell.
    let p = page(&format!("{table}#box{{width:auto}}"), &cell);
    assert_eq!(p.rects("t c"), [(0, 0, 80, 100), (40, 0, 40, 40)]);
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

/// Lay out `doc` and hand every interruption check to `probe`.
fn probed(doc: &Document, probe: Probe) -> (Result<Layout, String>, Probe) {
    let interrupt = probe.cancel.as_ref().map_or_else(crate::javascript::ExecutionInterrupt::new, |c| c.1.clone());
    probe::with(probe, || build_worker_viewport(doc, 600, 400, 1.0, &HashMap::new(), &HashMap::new(),
        &|_| None, &Book::empty(), &interrupt))
}

/// Pages whose stretched or nested columns need a repeated pass, with every
/// kind of output that a discarded pass can leave behind.
fn repeating_pages() -> Vec<Document> {
    let item = |id: &str| format!("<div id={id} class=i><a href={id}>{id}</a><input name={id}>\
        <span style='background:lime'>s</span><b style='position:relative;left:1px'>r</b>\
        <u style='position:absolute;top:0'>p</u></div>");
    let items: String = ["a", "b", "c", "d", "e"].map(item).concat();
    let css = "html,body{margin:0}.w{display:flex;flex-flow:column wrap;width:4000px;height:130px}\
        .i{flex:none;height:60px;background:red}";
    [
        format!("<div class=w>{items}</div>"),
        format!("<div class=w>text{items}<img src=x>more</div><p>after</p>"),
        // A nested container keeps its own item records inside a box record.
        format!("<div class=w><div class=i style='height:120px'><div class=w style='width:auto;height:100%'>{items}</div></div>{items}</div>"),
        format!("<div style='display:flex;max-height:130px'><div class=w style='height:auto;flex:1'>{items}</div><ol><li>x</ol></div>"),
        format!("<div class=w style='display:inline-flex;width:auto'>{items}<div class=i>wide enough to stretch the rest of its line</div></div>"),
        format!("<div style='display:grid;grid-template-rows:90px'><div class=w style='height:auto'>{items}</div></div>\
            <table><tr><td><div class=w>{items}</div><td>t</table>"),
    ].map(|body| crate::html::parse(&format!("<style>{css}</style>{body}"))).into()
}

/// No box, run or hit region may refer to output that no longer exists, and an
/// incomplete page may omit content but never repeat it.
fn assert_consistent(doc: &Document, layout: &Layout, context: &str) {
    let mut runs: Vec<_> = layout.runs.iter().map(|run| (run.node, run.text.clone())).collect();
    let total = runs.len();
    runs.sort_unstable();
    runs.dedup();
    assert_eq!(runs.len(), total, "{context}: repeated text");
    let mut controls: Vec<_> = layout.controls.iter().map(|control| control.node).collect();
    controls.sort_unstable();
    controls.dedup();
    assert_eq!(controls.len(), layout.controls.len(), "{context}: repeated control");
    for (node, rect) in layout.border_rects.iter().enumerate() {
        if let Some(rect) = rect {
            assert!(rect.width >= 0 && rect.height >= 0 && node < doc.nodes.len(), "{context}: {rect:?}");
        }
    }
    for y in (0..layout.height.min(400)).step_by(40) {
        for x in (0..600).step_by(40) {
            let _ = (layout.link_at(x, y), layout.link_node_at(x, y));
        }
    }
}

#[test]
fn cancelling_any_part_of_a_repeated_pass_is_safe() {
    for (index, doc) in repeating_pages().iter().enumerate() {
        let (complete, trace) = probed(doc, Probe::default());
        assert!(complete.is_ok());
        assert!(!trace.repeats.is_empty(), "page {index} never repeats");
        let cancel = |at: usize| {
            let interrupt = crate::javascript::ExecutionInterrupt::new();
            let (result, probe) = probed(doc, Probe { cancel: Some((at, interrupt)), ..Probe::default() });
            assert!(probe.polls >= at, "page {index}: check {at} was not reached");
            assert!(result.is_err(), "page {index}: cancelled at check {at} of {}", trace.polls);
        };
        for &(start, end) in &trace.repeats {
            // The first check, every one between, the last, and just after.
            for at in [start + 1, start + 2, usize::midpoint(start, end), end - 1, end] {
                cancel(at);
            }
        }
        (1..=trace.polls).for_each(cancel);
    }
}

#[test]
fn a_limit_reached_in_a_repeated_pass_leaves_consistent_output() {
    for (index, doc) in repeating_pages().iter().enumerate() {
        let (_, trace) = probed(doc, Probe::default());
        for at in 1..=trace.polls {
            let (layout, _) = probed(doc, Probe { exhaust: Some(at), ..Probe::default() });
            assert_consistent(doc, &layout.unwrap(), &format!("page {index}, check {at}"));
        }
    }
}

#[test]
fn layout_after_a_cancelled_pass_is_unaffected() {
    for doc in repeating_pages() {
        let (first, trace) = probed(&doc, Probe::default());
        let interrupt = crate::javascript::ExecutionInterrupt::new();
        let at = trace.repeats[0].0 + 2;
        assert!(probed(&doc, Probe { cancel: Some((at, interrupt)), ..Probe::default() }).0.is_err());
        let again = probed(&doc, Probe::default()).0.unwrap();
        assert_eq!(format!("{:?}{:?}", first.unwrap().items, trace.repeats),
            format!("{:?}{:?}", again.items, probed(&doc, Probe::default()).1.repeats));
    }
}

#[test]
fn an_exhausted_relayout_budget_keeps_a_complete_page() {
    // Each level repeats its whole subtree once, until the page's budget is
    // spent. The columns that follow can no longer be repeated.
    let filler: String = (0..3_000).map(|n| format!("<i>{n}</i>")).collect();
    let nested = (0..8).fold(filler, |body, _| format!("<div class=w><div>{body}</div><div class=t></div></div>"));
    let css = format!("html,body{{margin:0}}{TILE}.w{{display:flex;flex-flow:column wrap;width:600px;max-height:200px}}\
        .t{{height:150px}}.i{{width:auto}}s{{display:none}}");
    // One level costs less than these columns, so once a level has been denied
    // the remainder cannot pay for them either.
    let columns = format!("<div id=box><div id=a class=i>A{}</div><div id=b class=i>B</div><div id=c class=i>C</div></div>",
        "<s></s>".repeat(7_500));
    let load = |body: String| {
        let doc = crate::html::parse(&format!("<style>{css}</style>{body}"));
        let (layout, trace) = probed(&doc, Probe::default());
        (Page { doc, layout: layout.unwrap() }, trace)
    };
    // The same columns alone are repeated and stretch across their lines.
    let (alone, trace) = load(columns.clone());
    assert_eq!((trace.repeats.len(), trace.denied), (1, 0));
    assert_eq!(alone.rects("a b c"), [(0, 0, 150, 40), (0, 40, 150, 40), (150, 0, 150, 40)]);

    // Columns that wrap only at the height their parent assigns were laid out
    // for one line. Unrepeated, they keep it instead of overlapping.
    let row = format!("<div style='display:flex;width:300px;height:100px'>{}</div>",
        columns.replace("id=box", "id=box style='flex:1;height:auto'"));
    let (p, trace) = load(row.clone());
    assert_eq!((trace.repeats.is_empty(), trace.denied), (false, 0));
    assert_eq!(p.rects("a b c"), alone.rects("a b c"));
    let (p, trace) = load(format!("{nested}{row}"));
    assert!(trace.denied > 0);
    let (_, top, width, height) = p.rect("box");
    assert_eq!((width, height), (300, 100));
    assert_eq!(p.rects("a b c"), [(0, top, 300, 40), (0, top + 40, 300, 40), (0, top + 80, 300, 40)]);

    let (p, trace) = load(format!("{nested}{columns}<b>end</b>"));
    assert!(!trace.repeats.is_empty() && trace.denied > 0, "{} repeats, {} denied", trace.repeats.len(), trace.denied);
    // The fallback breaks and positions the same lines at unstretched widths.
    let (_, top, width, height) = p.rect("box");
    assert_eq!((width, height), (300, 100));
    let letter = p.rect("a").2;
    assert!(letter > 0 && letter < 40);
    assert_eq!((p.rect("a").0, p.rect("a").1, p.rect("b").1), (0, top, top + 40));
    assert_eq!((p.rect("c").0, p.rect("c").1), (alone.rect("c").0, top));
    // Every piece of content is present exactly once.
    let mut text = p.text();
    assert_eq!(text.len(), 3_000 + 4);
    text.sort_unstable();
    text.dedup();
    assert_eq!(text.len(), 3_000 + 4);
}

#[test]
fn repeated_work_counts_text_and_hidden_nodes() {
    // Every level doubles the passes over its content unless they are charged
    // for the text and the skipped nodes that each pass reads again.
    let nest = |content: &str| (0..12).fold(content.to_owned(), |body, _|
        format!("<div class=w><div>{body}</div><div class=t></div></div>"));
    let css = ".w{display:flex;flex-flow:column wrap;width:500px;max-height:200px}.t{height:150px}s{display:none}";
    let repeats = |content: &str| {
        let doc = crate::html::parse(&format!("<style>{css}</style>{}", nest(content)));
        let (layout, trace) = probed(&doc, Probe::default());
        layout.unwrap();
        (trace.repeats.len(), trace.denied)
    };
    let (small, _) = repeats("x");
    assert!(small > 100, "{small}");
    let words = 60_000;
    let (text, denied) = repeats(&"word ".repeat(words));
    assert!(text <= 8 && denied > 0, "{text} passes over {} bytes", words * 5);
    let (hidden, denied) = repeats(&"<s></s>".repeat(10_000));
    assert!(hidden <= 8 && denied > 0, "{hidden} passes over 10000 hidden nodes");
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
    // The query applies up to and including its boundary width.
    let css = format!("{TILE}#box{{align-content:flex-start}}@media(max-width:300px){{#box{{flex-wrap:nowrap}}}}");
    for (width, expected) in [
        (300, [(0, 0, 40, 40), (0, 40, 40, 40), (0, 80, 40, 40)]),
        (301, [(0, 0, 40, 40), (0, 40, 40, 40), (40, 0, 40, 40)]),
    ] {
        let p = page_at(&css, &boxes("a b c"), width, 400, 1.0);
        assert_eq!(p.rects("a b c"), expected, "{width}");
    }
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
    // The application lays pages out on an 8 MiB stack; cover the whole range
    // up to and beyond the depth limit there.
    std::thread::Builder::new().stack_size(8 * 1024 * 1024).spawn(|| {
        for (css, attributes) in [
            (".w{display:flex;flex-flow:column wrap;max-height:300px;align-content:flex-start}", ["", ""]),
            (".w{display:flex;flex-flow:column wrap;height:300px}", ["", ""]),
            (".w{display:inline-flex;flex-flow:column wrap;max-height:300px}", ["", ""]),
            (".w{display:flex;flex-flow:column wrap;max-height:300px}", ["", " style='display:grid'"]),
            (".w{display:inline-flex;flex-flow:column wrap;max-height:300px}", ["", " style='flex-flow:row wrap'"]),
        ] {
            for levels in [40, 60, 100, 120, 200] {
                let body = (0..levels).fold("<b>leaf</b>".to_owned(), |body, level|
                    format!("<div class=w{}>{body}<i>x</i></div>", attributes[level % 2]));
                let p = page(css, &body);
                let count = |text: &str| p.text().iter().filter(|&&run| run == text).count();
                if levels <= 120 {
                    assert_eq!((count("leaf"), count("x")), (1, levels), "{css} {levels}");
                } else {
                    // Content past the depth limit is dropped, never repeated.
                    assert!(count("leaf") == 0 && count("x") <= levels, "{css} {levels}");
                }
            }
        }
    }).unwrap().join().unwrap();
}

/// Two fixed 40px items along the main axis, or on two lines along the cross
/// axis, in a container with 60px of room.
#[test]
fn distributed_alignment_never_overflows_the_start_edge() {
    let place = |flow: &str, property: &str, value: &str| {
        let (row, wrapped) = (flow.starts_with("row"), property == "align-content");
        // Lines form when the main size holds just one item.
        let (width, height) = match (row, wrapped) {
            (true, false) | (false, true) => (60, 40),
            _ => (40, 60),
        };
        let p = page(
            &format!("#box{{display:flex;flex-flow:{flow};width:{width}px;height:{height}px;{property}:{value}}}\
                .i{{flex:none;width:40px;height:40px}}"),
            &boxes("a b"),
        );
        let (a, b) = (p.rect("a"), p.rect("b"));
        if width == 60 { (a.0, b.0) } else { (a.1, b.1) }
    };
    for direction in ["row", "row-reverse", "column", "column-reverse"] {
        for wrap in ["nowrap", "wrap", "wrap-reverse"] {
            let flow = format!("{direction} {wrap}");
            for property in ["justify-content", "align-content"] {
                let wrapped = property == "align-content";
                // Main-axis overflow needs one line; cross-axis overflow, several.
                if (wrap == "nowrap") == wrapped { continue; }
                let reverse = if wrapped { wrap == "wrap-reverse" } else { direction.ends_with("reverse") };
                let expect = |(a, b)| if reverse { (20 - a, 20 - b) } else { (a, b) };
                for value in ["space-around", "space-evenly", "space-between", "safe center", "safe flex-end"] {
                    if wrapped || wrap == "nowrap" {
                        assert_eq!(place(&flow, property, value), expect((0, 40)), "{flow} {property}:{value}");
                    }
                }
                // Positional values without `safe` still overflow both edges.
                for value in ["center", "unsafe center"] {
                    if wrapped || wrap == "nowrap" {
                        assert_eq!(place(&flow, property, value), expect((-10, 30)), "{flow} {property}:{value}");
                    }
                }
            }
        }
    }
}

#[test]
fn distributed_overflow_is_clipped_and_hit_tested_from_the_start_edge() {
    let body = "<div id=box><a id=a href=one></a><a id=b href=two></a><a id=c href=three></a></div>";
    for value in ["space-around", "space-evenly"] {
        for (flow, xs, hits) in [
            ("column wrap", [0, 0, 40], [Some("one"), Some("three")]),
            ("column wrap-reverse", [20, 20, -20], [Some("three"), Some("one")]),
        ] {
            let p = page(
                &format!("#box{{display:flex;flex-flow:{flow};align-content:{value};width:60px;height:80px;overflow:hidden}}\
                    #box>a{{flex:none;width:40px;height:40px;background:red}}"),
                body,
            );
            assert_eq!(["a", "b", "c"].map(|id| p.rect(id).0), xs, "{flow} {value}");
            assert_eq!([2, 58].map(|x| p.layout.link_at(x, 5)), hits, "{flow} {value}");
            assert_eq!([-2, 62].map(|x| p.layout.link_at(x, 5)), [None, None], "{flow} {value}");
            // Overflow past the end edge scrolls, which is the left one of
            // reversed lines; past the start edge it cannot.
            let range = if flow.ends_with("reverse") { (-20, 0) } else { (0, 20) };
            assert_eq!(p.layout.scroll_widths[p.node("box")], Some(80), "{flow} {value}");
            assert_eq!(p.layout.scroll_range(p.node("box"), true), Some(range), "{flow} {value}");
        }
    }
}

#[test]
fn row_wrapping_geometry_is_unchanged() {
    let p = page(&format!("{TILE}#box{{flex-flow:row wrap;width:100px;height:200px;gap:5px 10px}}"), &boxes("a b c"));
    assert_eq!(p.rects("a b c"), [(0, 0, 40, 40), (50, 0, 40, 40), (0, 103, 40, 40)]);
}
