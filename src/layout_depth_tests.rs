use super::*;
use std::cell::Cell;

thread_local! {
    /// The lowest stack address that layout has reached on this thread, and
    /// what the last layout with a stack of its own has used of it.
    static LOWEST: Cell<usize> = const { Cell::new(usize::MAX) };
    static USED: Cell<usize> = const { Cell::new(0) };
    /// Levels to place, and the size of the stack, where a test asks for less.
    pub(super) static LESS: Cell<(usize, usize)> = const { Cell::new((usize::MAX, LARGEST)) };
}

/// Remember the lowest stack address that layout reached on this thread.
#[inline(never)]
pub(in crate::layout) fn note() {
    let here = Room::here();
    LOWEST.with(|lowest| lowest.set(lowest.get().min(here)));
}

/// Lay out with fewer levels than a page can have.
pub(in crate::layout) fn with_levels<T>(levels: usize, run: impl FnOnce() -> T) -> T {
    let before = LESS.replace((levels, LARGEST));
    let result = run();
    LESS.set(before);
    result
}

/// What tests set and read on their own thread, for a layout on another one.
pub(super) struct Carried {
    budget: limits::Budget,
    flex_work: usize,
    visited: [usize; 2],
    finished: Vec<box_tree::FinishedBox>,
    probe: flex_column_wrap_tests::probe::Probe,
    used: usize,
    less: (usize, usize),
}

impl Carried {
    pub(super) fn of_this_thread() -> Self {
        Self {
            budget: limits::BUDGET.get(), flex_work: limits::FLEX_WORK.get(), visited: limits::VISITED.get(),
            finished: box_tree::FINISHED.take(), probe: flex_column_wrap_tests::probe::swap(Default::default()),
            used: USED.get(), less: LESS.get(),
        }
    }

    pub(super) fn take_over(self) {
        limits::BUDGET.set(self.budget);
        limits::FLEX_WORK.set(self.flex_work);
        limits::VISITED.set(self.visited);
        box_tree::FINISHED.set(self.finished);
        flex_column_wrap_tests::probe::swap(self.probe);
        USED.set(self.used);
        LESS.set(self.less);
    }
}

/// Note what a layout has used of a stack that began at an address.
pub(super) fn used_from(start: usize) { USED.set(start.saturating_sub(LOWEST.get())); }

const KINDS: [(&str, &str, usize); 17] = [
    ("<div>", "</div>", 1),
    ("<div style='height:1px;overflow:auto'>", "</div>", 1),
    ("<span>", "</span>", 1),
    ("<div style='float:left'>", "</div>", 1),
    ("<div style='position:relative'>", "</div>", 1),
    ("<div style='position:absolute'>", "</div>", 1),
    ("<div style='display:inline-block'>", "</div>", 1),
    ("<div style='display:flex'>", "</div>", 1),
    ("<div style='display:flex;flex-direction:column'>", "</div>", 1),
    ("<div style='display:flex;flex-wrap:wrap'>", "</div>", 1),
    ("<div style='display:inline-flex'>", "</div>", 1),
    ("<div style='display:grid'>", "</div>", 1),
    ("<div style='display:table'>", "</div>", 1),
    ("<div style='display:table'><div style='display:table-caption'>", "</div></div>", 2),
    ("<table><tr><td>", "</table>", 4),
    ("<ul><li>", "</ul>", 2),
    ("<div style='display:table'><div style='display:table-row'><div style='display:table-cell'>", "</div></div></div>", 3),
];

fn nested(open: &str, close: &str, count: usize, inside: &str) -> Document {
    crate::html::parse(&format!("<!doctype html><body style='margin:0'>{}{inside}{}", open.repeat(count), close.repeat(count)))
}

#[test]
fn boxes_of_ordinary_pages_fit_a_small_stack() {
    // Default threads have 2 MiB. Leave room for the caller and the leaf.
    const ALLOWANCE: usize = 1280 * 1024;
    let mut over = Vec::new();
    for (open, close, height) in KINDS.into_iter().chain([("<button>", "</button>", 1)]) {
        let used = std::thread::Builder::new().stack_size(32 * 1024 * 1024).spawn(move || {
            let doc = nested(open, close, (ORDINARY - 3) / height, "x");
            assert!(levels(&doc) <= ORDINARY && levels(&doc) + height + 3 >= ORDINARY || open == "<button>", "{open}: {}", levels(&doc));
            let start = Room::here();
            let page = layout(&doc, 400);
            assert!(!page.border_rects.is_empty());
            start - LOWEST.get()
        }).unwrap().join().unwrap();
        if used > ALLOWANCE { over.push((open, used)); }
    }
    assert!(over.is_empty(), "{over:?}");
}

#[test]
fn deep_boxes_of_every_kind_show_their_content() {
    let mut over = Vec::new();
    for (open, close, height) in KINDS {
        let count = 1200 / height;
        let doc = nested(open, close, count, "<a href=u>x</a>");
        let page = layout(&doc, 400);
        assert!(USED.get() > 0 && levels(&doc) >= count * height, "{open}");
        assert_eq!(page.reached_limit.get(), None, "{open}");
        assert_eq!(page.runs.iter().map(|run| run.text.as_str()).collect::<String>().replace(['\u{2022}', '\u{25e6}', '\u{25aa}'], ""), "x", "{open}");
        if USED.get() > levels(&doc) * LEVEL { over.push((open, USED.get() / levels(&doc))); }
    }
    assert!(over.is_empty(), "{over:?}");
}

#[test]
fn a_deep_page_looks_like_a_flat_one() {
    let inside = "<p id=p style='margin:3px 5px;border:1px solid red;width:50%'>one <b>two</b> three</p>\
        <div style='position:relative;height:30px'><i id=i style='position:absolute;right:4px;bottom:2px'>four</i></div>\
        <div style='overflow:hidden;height:20px'><div id=s style='width:900px;height:70px;background:blue'></div></div><a id=a href=u>five</a>";
    let look = |count: usize| {
        let doc = nested("<div>", "</div>", count, inside);
        let page = build_viewport(&doc, 500, 300, 1.0, &HashMap::new(), &HashMap::new());
        let node = |id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
        let places = ["p", "i", "s"].map(|id| page.border_rects[node(id)].map(|rect| (rect.x, rect.y, rect.width, rect.height)));
        let runs: Vec<_> = page.runs.iter().map(|run| (run.x, run.y, run.text.to_string())).collect();
        let link = page.runs.iter().find(|run| run.text == "five").unwrap();
        let hit = page.hit_at(link.x + 2, link.y + 2).map(|hit| doc.attr(hit.region.node, "id").map(str::to_owned));
        assert_eq!(page.reached_limit.get(), None);
        assert!(places.iter().all(Option::is_some), "{places:?}");
        (places, runs, page.height, page.viewport_scroll_height, page.viewport_scroll_width, hit)
    };
    let flat = look(1);
    assert!(flat.5.is_some() && flat.1.len() >= 5, "{flat:?}");
    for count in [100, 117, 118, 119, 126, 127, 128, 129, 130, 500, 5000] { assert_eq!(look(count), flat, "{count}"); }
}

#[test]
fn facts_from_far_ancestors_reach_deep_content() {
    let find = |doc: &Document, id: &str| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
    let wrap = |outer: &str, inside: &str| crate::html::parse(&format!(
        "<!doctype html><body style='margin:0'>{outer}{}{inside}{}", "<div>".repeat(400), "</div>".repeat(400)));
    // The box around a positioned one, clips, links and scrolling boxes.
    let doc = wrap("<div id=o style='position:relative;margin:10px;width:200px;height:100px;overflow:hidden'>",
        "<i id=i style='position:absolute;right:0;bottom:0;width:20px;height:10px'></i><b id=b style='display:block;height:900px'></b>");
    let page = layout(&doc, 400);
    let rect = |id: &str| page.border_rects[find(&doc, id)].map(|rect| (rect.x, rect.y, rect.width, rect.height)).unwrap_or_else(|| panic!("{id}"));
    assert_eq!((rect("o"), rect("i"), rect("b")), ((10, 10, 200, 100), (190, 100, 20, 10), (10, 10, 200, 900)));
    assert!(page.viewport_scroll_height < 900, "{}", page.viewport_scroll_height);
    let doc = wrap("<div style='position:fixed;top:5px;left:6px'>", "<b id=b style='display:block'>x</b>");
    let page = layout(&doc, 400);
    assert!(page.border_rects[find(&doc, "b")].unwrap().fixed);
    let doc = wrap("<div style='transform:translate(7px,8px)'>", "<b id=b style='position:fixed;left:1px;top:2px'>x</b>");
    let page = layout(&doc, 400);
    let moved = page.visual_border_rects[find(&doc, "b")].unwrap();
    assert_eq!((moved.x, moved.y), (8.0, 10.0));
    // Percentages of heights and stretched rows go through every level.
    for style in ["height:100%", "display:flex", "display:flex;flex-direction:column;height:100%"] {
        let doc = crate::html::parse(&format!("<!doctype html><body style='margin:0'><div style='height:70px;display:flex'>{}<div id=b style='height:50%;width:9px'></div>{}",
            format!("<div style='flex:1;{style}'>").repeat(300), "</div>".repeat(300)));
        let page = layout(&doc, 400);
        assert_eq!((page.reached_limit.get(), page.border_rects[find(&doc, "b")].unwrap().height), (None, 35), "{style}");
    }
    // The first baseline comes from the deepest box.
    let doc = crate::html::parse(&format!("<!doctype html><body style='margin:0'>x{}<b style='display:block;padding-top:30px'>y</b>{}",
        "<div style='display:inline-flex'>".repeat(300), "</div>".repeat(300)));
    let page = layout(&doc, 400);
    assert_eq!(page.runs.iter().map(|run| (run.text.to_string(), run.y)).collect::<Vec<_>>(), [("x".to_owned(), 31), ("y".to_owned(), 31)]);
}

#[test]
fn the_end_of_a_stack_is_a_limit_that_is_reported() {
    let doc = nested("<div>", "</div>", 3000, "deep</div><p>after</p>");
    let shown = |page: &Layout| page.runs.iter().map(|run| run.text.to_string()).collect::<String>();
    // A stack with room for some hundred levels only.
    LESS.set((usize::MAX, 4 * RESERVE));
    let page = layout(&doc, 400);
    LESS.set((usize::MAX, LARGEST));
    assert_eq!(page.reached_limit.get().map(|reached| reached.limit), Some(LayoutLimit::Depth));
    assert_eq!(shown(&page), "");
    let page = with_levels(ORDINARY, || layout(&doc, 400));
    assert_eq!(page.reached_limit.get().map(|reached| reached.limit), Some(LayoutLimit::Depth));
    // The next page has everything again.
    let page = layout(&doc, 400);
    assert_eq!((page.reached_limit.get(), shown(&page).as_str()), (None, "deepafter"));
}

#[test]
fn a_deep_page_can_be_cancelled() {
    let doc = nested("<div>", "</div>", 2000, "x");
    let styles = |_: usize| None;
    let run = |interrupt: &crate::javascript::ExecutionInterrupt|
        build_worker_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new(), &styles, &Book::empty(), interrupt).map(|page| page.runs.len());
    let interrupt = crate::javascript::ExecutionInterrupt::new();
    assert_eq!(run(&interrupt).unwrap(), 1);
    let probe = flex_column_wrap_tests::probe::Probe { cancel: Some((900, interrupt.clone())), ..Default::default() };
    let (result, probe) = flex_column_wrap_tests::probe::with(probe, || run(&interrupt));
    assert!(result.is_err() && probe.polls >= 900, "{}", probe.polls);
}

#[test]
fn levels_are_counted_without_a_stack() {
    assert_eq!(levels(&crate::html::parse(&"<div>".repeat(200))), 200);
    assert_eq!(levels(&crate::html::parse(&"<p>x</p>".repeat(200))), 2);
    std::thread::Builder::new().stack_size(256 * 1024).spawn(|| {
        assert_eq!(levels(&crate::html::parse_loaded_document(&"<div>".repeat(100_000), &|| Ok(())).unwrap()), 100_002);
    }).unwrap().join().unwrap();
}
