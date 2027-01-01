//! Scripts read the layout on screen and lay a page out again only when
//! something that it depends on has changed.
use super::*;

const PAGE: &str = "<!doctype html><style>body{margin:0}#box{width:80px;height:40px}#panel{width:50px;height:50px;overflow:auto}#tall{height:500px}</style>\
    <div id=box>text</div><div id=panel><div id=tall></div></div>";

struct Script {
    doc: Document,
    forms: Forms,
    geometry: Geometry,
}

impl Script {
    fn new(source: &str) -> Self {
        let doc = crate::html::parse(source);
        let forms = Forms::new(&doc);
        let geometry = Geometry::new(400, 300, 1.0, &HashMap::new(), HashMap::new(), &Book::empty());
        Self { doc, forms, geometry }
    }

    fn node(&self, id: &str) -> usize {
        (0..self.doc.nodes.len()).find(|&node| self.doc.attr(node, "id") == Some(id)).unwrap()
    }

    fn page(&self) -> Layout {
        layout::build_viewport(&self.doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new())
    }

    fn sync(&mut self, page: &Layout) {
        self.geometry.sync(400, 300, 1.0, HashMap::new(), page);
    }

    fn height(&mut self, id: &str) -> f64 {
        let (node, mut work, mut copies) = (self.node(id), usize::MAX, usize::MAX);
        self.geometry.read(&self.doc, &self.forms, node, false, "clientHeight", &mut work, &mut copies).unwrap()
    }

    fn top(&mut self, id: &str) -> f64 {
        let (node, mut work, mut copies) = (self.node(id), usize::MAX, usize::MAX);
        self.geometry.bounding_rect(&self.doc, &self.forms, node, &mut work, &mut copies).unwrap()[1]
    }

    /// How many layouts scripts have caused in this job.
    fn layouts(&self) -> usize {
        Limits::default().layouts_per_job - self.geometry.remaining
    }
}

#[test]
fn scripts_hold_the_geometry_of_the_page_and_not_a_copy() {
    let mut script = Script::new(PAGE);
    let page = script.page();
    script.sync(&page);
    assert_eq!(script.height("box"), 40.0);
    assert!(Arc::ptr_eq(&script.geometry.nodes, &page.shared_geometry()));
    assert_eq!(script.layouts(), 0);
}

#[test]
fn a_scroll_changes_only_the_view_that_scrolls() {
    let mut script = Script::new(PAGE);
    let page = script.page();
    script.sync(&page);
    let (panel, tall) = (script.node("panel"), script.node("tall"));
    assert_eq!(script.top("tall"), 40.0);
    script.geometry.sync_nested_scroll(&script.doc, panel, 30);
    assert_eq!(script.top("tall"), 10.0);
    // The page on screen has not been scrolled yet.
    assert!(page.visual_border_rects.is_empty());
    assert_eq!(page.border_rects[tall].unwrap().y, 40);
    assert_eq!(script.layouts(), 0);
}

#[test]
fn a_sideways_scroll_of_the_page_keeps_document_coordinates_for_scripts() {
    let mut script = Script::new("<!doctype html><style>body{margin:0}#wide{width:900px;height:10px}</style><div id=wide></div>");
    let mut page = script.page();
    page.set_root_scroll_x(120, 400);
    script.sync(&page);
    let wide = script.node("wide");
    assert_eq!(page.visual_border_rects[wide].unwrap().x, -120.0);
    assert_eq!(script.geometry.nodes.visual_border_rects[wide].unwrap().x, 0.0);
}

#[test]
fn the_pointer_costs_a_layout_only_where_styles_depend_on_it() {
    let mut plain = Script::new(PAGE);
    let page = plain.page();
    plain.sync(&page);
    for id in ["box", "panel", "tall", "box"] {
        plain.doc.native_hover.set(Some(plain.node(id)));
        assert_eq!(plain.height("box"), 40.0);
    }
    assert_eq!(plain.layouts(), 0);

    let mut hovered = Script::new(&PAGE.replace("</style>", "#box:hover{height:60px}</style>"));
    let page = hovered.page();
    hovered.sync(&page);
    assert_eq!((hovered.height("box"), hovered.layouts()), (40.0, 0));
    hovered.doc.native_hover.set(Some(hovered.node("box")));
    assert_eq!((hovered.height("box"), hovered.layouts()), (60.0, 1));
    // The same element again.
    hovered.doc.native_hover.set(Some(hovered.node("box")));
    assert_eq!((hovered.height("box"), hovered.layouts()), (60.0, 1));
    hovered.doc.native_hover.set(None);
    assert_eq!((hovered.height("box"), hovered.layouts()), (40.0, 2));
}

#[test]
fn a_page_shows_its_layout_again_only_while_it_holds() {
    let fresh = || { let mut script = Script::new(PAGE); let page = script.page(); script.sync(&page); assert!(script.geometry.shows_page()); script };
    assert!(!Script::new(PAGE).geometry.shows_page());
    // Scripts read it, which changes nothing.
    let mut script = fresh();
    assert_eq!(script.height("box"), 40.0);
    assert!(script.geometry.shows_page());
    // A change stays one, also after a script has asked for a layout.
    script.geometry.invalidate();
    assert!(!script.geometry.shows_page());
    assert_eq!((script.height("box"), script.layouts()), (40.0, 1));
    assert!(script.geometry.measured && !script.geometry.shows_page());
    let page = script.page();
    script.sync(&page);
    assert!(script.geometry.shows_page());

    let mut script = fresh();
    let panel = script.node("panel");
    script.geometry.sync_nested_scroll(&script.doc, panel, 30);
    assert!(!script.geometry.shows_page());

    let waits: [fn(&mut Geometry); 4] = [
        |geometry| geometry.pending_scroll = Some(5), |geometry| geometry.pending_scroll_x = Some(5),
        |geometry| geometry.pending_nested_scrolls.push((1, 5)), |geometry| geometry.pending_nested_scrolls_x.push((1, 5)),
    ];
    for wait in waits {
        let mut script = fresh();
        wait(&mut script.geometry);
        assert!(!script.geometry.shows_page());
    }
}

#[test]
fn computed_styles_follow_the_pointer_without_a_layout() {
    let mut script = Script::new(&PAGE.replace("</style>", "#box{--state:rest}#box:hover{--state:over}</style>"));
    let node = script.node("box");
    let mut read = |script: &mut Script| {
        let (mut work, mut copies) = (usize::MAX, usize::MAX);
        script.geometry.computed_custom_property(&script.doc, &script.forms, node, "--state", &mut work, &mut copies).unwrap()
    };
    assert_eq!(read(&mut script).as_deref(), Some("rest"));
    script.doc.native_hover.set(Some(node));
    assert_eq!(read(&mut script).as_deref(), Some("over"));
    assert!(!script.geometry.measured);
}

/// Time of one size question after a pointer move, and of the hand-over.
#[cfg(chezcat_probes)]
#[test]
fn geometry_question_after_a_pointer_move() {
    use std::time::Instant;
    let rows: String = (0..15_000).map(|row| format!("<div id=r{row}><span>Row {row} text</span></div>")).collect();
    let mut script = Script::new(&format!("<!doctype html><style>body{{margin:0}}</style>{rows}"));
    script.geometry.fonts = Book::system();
    let page = layout::build_viewport_with_fonts(&script.doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new(), None, &Book::system());
    let print = |name: &str, mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        println!("MEASURE {name} {:.4} {:.4} {:.4} ms", times[times.len() / 2], times[0], times[times.len() - 1]);
    };
    let ms = |start: Instant| start.elapsed().as_secs_f64() * 1_000.0;
    let mut shared = Vec::new();
    let mut copied = Vec::new();
    for _ in 0..9 {
        let start = Instant::now();
        script.sync(&page);
        shared.push(ms(start));
        let start = Instant::now();
        std::hint::black_box(NodeGeometry::clone(&page.shared_geometry()));
        copied.push(ms(start));
    }
    print("hand_over_shared", shared);
    print("hand_over_copied", copied);
    for (name, discard) in [("question_after_move_reused", false), ("question_after_move_discarded", true)] {
        script.sync(&page);
        script.geometry.begin_job();
        let mut times = Vec::new();
        for row in 0..5 {
            script.doc.native_hover.set(Some(script.node(&format!("r{row}"))));
            if discard { script.geometry.invalidate(); }
            let start = Instant::now();
            script.height("r0");
            times.push(ms(start));
        }
        println!("FACT {name} layouts {} for 5 moves", script.layouts());
        print(name, times);
    }
}
