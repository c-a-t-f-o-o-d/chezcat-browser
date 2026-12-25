//! HTML inside inline SVG: its pixels, pointer targets and element boxes.
use super::super::session::{Limits, Session};
use super::*;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

fn open(body: &str) -> App {
    let mut app = App::new();
    app.resize(600, 400);
    app.document = crate::html::parse(&format!("<!DOCTYPE html><style>body{{margin:0;background:#fff}}p{{margin:0}}</style><body>{body}"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    assert!(!app.status.starts_with("Inline SVG"), "{}", app.status);
    app
}
fn node(app: &App, id: &str) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(id)).unwrap_or_else(|| panic!("{id}"))
}
/// The colors of the page at some points.
fn colors<const N: usize>(app: &App, points: [(usize, usize); N]) -> [u32; N] {
    let canvas = app.draw();
    points.map(|(x, y)| canvas.pixels[(y + app.content_top() as usize) * canvas.width + x] & 0xffffff)
}
fn rect(app: &App, id: &str) -> [i32; 4] {
    let rect = app.page.border_rects[node(app, id)].unwrap_or_else(|| panic!("{id} has no box"));
    [rect.x, rect.y, rect.width, rect.height]
}
const RED: u32 = 0xff0000;
const LIME: u32 = 0x00ff00;
const BLUE: u32 = 0x0000ff;
const WHITE: u32 = 0xffffff;

#[test]
fn foreign_content_paints_between_the_shapes_around_it() {
    let app = open("<svg width=200 height=100><rect width=200 height=100 fill=lime />
        <foreignObject x=20 y=10 width=100 height=60><div id=box style='background:red;height:40px;width:50%'></div></foreignObject>
        <rect x=30 y=20 width=10 height=10 fill=blue /></svg>");
    assert_eq!(colors(&app, [(19, 20), (20, 10), (69, 49), (70, 20), (25, 50), (35, 25)]), [LIME, RED, RED, LIME, LIME, BLUE]);
    assert_eq!(rect(&app, "box"), [20, 10, 50, 40]);
}

#[test]
fn foreign_content_follows_the_scale_and_the_turn_of_the_drawing() {
    let body = |transform: &str| format!("<svg width=200 height=100 viewBox='0 0 100 50'><g transform='{transform}'>
        <foreignObject x=10 y=5 width=20 height=20><div id=box style='background:red;width:10px;height:5px'></div></foreignObject></g></svg>");
    let app = open(&body(""));
    assert_eq!(colors(&app, [(19, 11), (20, 10), (39, 19), (40, 12), (30, 20)]), [WHITE, RED, RED, WHITE, WHITE]);
    assert_eq!(rect(&app, "box"), [20, 10, 20, 10]);
    let app = open(&body("translate(50) rotate(90)"));
    // The box now runs down from its corner, to the left.
    assert_eq!(rect(&app, "box"), [80, 20, 10, 20]);
    assert_eq!(colors(&app, [(85, 30), (78, 30), (92, 30), (85, 18), (85, 42)]), [RED, WHITE, WHITE, WHITE, WHITE]);
    let app = open(&body("scale(.1 .3)"));
    assert_eq!(rect(&app, "box"), [2, 3, 2, 3]);
}

#[test]
fn foreign_text_is_as_sharp_as_text_of_the_page() {
    let text = "<p style='font:20px sans-serif'>Hill &amp; valley</p>";
    let plain = open(&format!("<div style='position:absolute;left:30px;top:20px;width:200px'>{text}</div>")).draw();
    for (view, wide) in [("", "x=30 y=20 width=200 height=60"), ("viewBox='0 0 400 100'", "x=30 y=20 width=200 height=60"), ("", "x=30.3 y=19.8 width=200 height=60")] {
        let drawn = open(&format!("<svg width=400 height=100 {view}><foreignObject {wide}>{text}</foreignObject></svg>")).draw();
        assert!(plain.pixels == drawn.pixels, "{view} {wide}");
    }
}

#[test]
fn foreign_content_keeps_its_transparency() {
    let app = open("<svg width=100 height=50><rect width=100 height=50 fill=blue /><g opacity=.5><foreignObject width=50 height=50>
        <div style='background:red;height:50px;width:25px'></div></foreignObject></g>
        <foreignObject x=50 width=50 height=50><div style='background:red;height:50px;width:25px;opacity:.5'></div></foreignObject></svg>");
    let [group, own, clear, rest] = colors(&app, [(10, 10), (60, 10), (30, 10), (90, 10)]);
    for mixed in [group, own] {
        assert!((mixed >> 16).abs_diff(128) <= 1 && (mixed & 255).abs_diff(128) <= 1 && mixed >> 8 & 255 == 0, "{mixed:06x}");
    }
    assert_eq!((clear, rest), (BLUE, BLUE));
}

#[test]
fn foreign_content_ends_at_its_box_unless_overflow_shows() {
    let body = |overflow: &str| format!("<svg width=100 height=50><foreignObject x=20 y=10 width=20 height=10 style='{overflow}'>
        <div id=box style='background:red;width:40px;height:30px;margin:-5px 0 0 -10px'></div></foreignObject></svg>");
    let points = [(12, 8), (25, 15), (45, 15), (25, 30), (55, 15)];
    let app = open(&body(""));
    assert_eq!(colors(&app, points), [WHITE, RED, WHITE, WHITE, WHITE]);
    assert_eq!(rect(&app, "box"), [10, 5, 40, 30]);
    let app = open(&body("overflow:visible"));
    assert_eq!(colors(&app, points), [RED, RED, RED, RED, WHITE]);
    assert_eq!(rect(&app, "box"), [10, 5, 40, 30]);
    let hit = |x, y| app.page.element_node_at(x, y) == Some(node(&app, "box"));
    assert_eq!([(12, 8), (45, 15), (55, 15)].map(|(x, y)| hit(x, y)), [true, true, false]);
}

#[test]
fn foreign_boxes_are_the_containing_block_of_their_content() {
    let app = open("<div style='position:relative;transform:translate(0px)'><svg width=200 height=100 style='opacity:.999'><foreignObject x=50 y=20 width=100 height=60>
        <div id=fixed style='position:fixed;right:0;bottom:0;width:10px;height:10px;background:red'></div>
        <div id=absolute style='position:absolute;left:10%;top:50%;width:20px;height:10px;background:lime;z-index:2'></div>
        <div id=flex style='display:flex'><b id=second style='order:2;width:20px;height:10px;background:blue'></b><b id=first style='width:30px;height:10px'></b></div>
        <div id=moved style='transform:translate(5px,10px);width:10px;height:10px;background:blue'></div>
        </foreignObject></svg></div>");
    assert_eq!(rect(&app, "fixed"), [140, 70, 10, 10]);
    assert_eq!(rect(&app, "absolute"), [60, 50, 20, 10]);
    assert_eq!((rect(&app, "first"), rect(&app, "second")), ([50, 20, 30, 10], [80, 20, 20, 10]));
    let seen = app.page.visual_border_rects[node(&app, "moved")].unwrap();
    assert_eq!((seen.x, seen.y, seen.width, seen.height), (55., 40., 10., 10.));
    let [fixed, absolute, second, moved] = colors(&app, [(145, 75), (65, 55), (85, 25), (57, 45)]);
    assert!(fixed >> 16 > 250 && absolute >> 8 & 255 > 250 && second & 255 > 250 && moved & 255 > 250, "{fixed:x} {absolute:x} {second:x} {moved:x}");
}

#[test]
fn foreign_content_can_hold_drawings_and_formulas() {
    let app = open("<svg width=200 height=100><foreignObject x=20 y=10 width=150 height=80><p id=text>a</p>
        <svg id=inner width=50 height=40 style='display:block'><rect width=50 height=40 fill=red />
        <foreignObject x=10 y=10 width=20 height=20><div id=deep style='width:10px;height:10px;background:blue'></div></foreignObject></svg>
        <math><mi>x</mi></math></foreignObject></svg>");
    let [x, y, width, height] = rect(&app, "inner");
    assert_eq!((x, width, height), (20, 50, 40));
    assert_eq!(rect(&app, "deep"), [30, y + 10, 10, 10]);
    assert_eq!(colors(&app, [(22, y as usize + 2), (35, y as usize + 15), (45, y as usize + 15)]), [RED, BLUE, RED]);
    assert_eq!(app.page.element_node_at(35, y + 15), Some(node(&app, "deep")));
}

#[test]
fn foreign_content_inside_itself_stops_at_a_limit_on_a_small_stack() {
    std::thread::Builder::new().stack_size(1 << 20).spawn(|| {
        for (depth, whole) in [(8, true), (9, false), (40, false)] {
            let app = open(&format!("{}<p id=last>x</p>{}", "<svg width=90 height=90><foreignObject width=90 height=90>".repeat(depth), "</foreignObject></svg>".repeat(depth)));
            assert_eq!(app.page.reached_limit.get().is_none(), whole, "{depth}");
            assert_eq!(app.page.border_rects[node(&app, "last")].is_some(), whole, "{depth}");
        }
    }).unwrap().join().unwrap();
}

#[test]
fn foreign_content_receives_the_pointer() {
    let app = open("<svg width=300 height=100 viewBox='0 0 150 50'><rect id=back width=150 height=50 fill=lime />
        <a href='/outer'><foreignObject id=object x=10 y=5 width=60 height=40><div id=label style='width:30px;height:10px'>A</div>
        <a id=link href='/inner' style='display:block;width:20px;height:10px'>B</a><input id=check type=checkbox></foreignObject></a>
        <foreignObject id=through x=80 y=5 width=60 height=40 pointer-events=none><div style='height:10px'></div>
        <div id=on style='pointer-events:auto;height:10px'></div></foreignObject></svg>");
    let at = |x, y| app.page.element_node_at(x, y).and_then(|node| app.document.attr(node, "id"));
    assert_eq!([(10, 10), (30, 20), (30, 40), (120, 60)].map(|(x, y)| at(x, y)), [Some("back"), Some("label"), Some("link"), Some("object")]);
    assert_eq!([(10, 10), (30, 20), (30, 40)].map(|(x, y)| app.page.link_at(x, y)), [None, Some("/outer"), Some("/inner")]);
    assert_eq!([(180, 20), (180, 40), (180, 60)].map(|(x, y)| at(x, y)), [Some("back"), Some("on"), Some("back")]);
    let [x, y, width, height] = rect(&app, "check");
    assert_eq!(app.page.control_at(x + width / 2, y + height / 2), Some(node(&app, "check")));
}

#[test]
fn foreign_content_that_is_not_drawn_has_no_boxes() {
    for (body, shown) in [
        ("<foreignObject width=20 height=20 display=none>#</foreignObject>", false),
        ("<g display=none><foreignObject width=20 height=20>#</foreignObject></g>", false),
        ("<foreignObject width=20 height=20 requiredExtensions='urn:x'>#</foreignObject>", false),
        ("<foreignObject width=20 height=20 requiredExtensions='http://www.w3.org/1999/xhtml'>#</foreignObject>", true),
        ("<switch><foreignObject width=20 height=20 requiredExtensions='http://www.w3.org/1999/xhtml'>#</foreignObject><rect width=20 height=20 fill=blue /></switch>", true),
        ("<defs><foreignObject width=20 height=20>#</foreignObject></defs>", false),
        ("<switch><rect width=1 height=1 /><foreignObject width=20 height=20>#</foreignObject></switch>", false),
        ("<switch><g systemLanguage=xx /><foreignObject width=20 height=20>#</foreignObject><rect width=20 height=20 /></switch>", true),
        ("<svg x=0 width=20 height=20><foreignObject width='100%' height='100%'>#</foreignObject></svg>", true),
    ] {
        let app = open(&format!("<svg width=100 height=50>{}</svg>", body.replace('#', "<div id=box style='width:10px;height:10px;background:red'></div>")));
        assert_eq!(app.page.border_rects[node(&app, "box")].is_some(), shown, "{body}");
        assert_eq!(colors(&app, [(5, 5)]), [if shown { RED } else { WHITE }], "{body}");
    }
    // Without a size the content is laid out, but only overflow shows it.
    let app = open("<svg width=100 height=50><foreignObject><div id=box style='width:10px;height:10px;background:red'></div></foreignObject></svg>");
    assert_eq!((rect(&app, "box"), colors(&app, [(5, 5)])), ([0, 0, 10, 10], [WHITE]));
}

#[test]
fn foreign_formula_in_a_switch_replaces_its_fallback() {
    let space = "<mspace id=part width=20px height=10px style='background:red' />";
    let body = |names: &str| format!("<svg width=100 height=50><switch><foreignObject x=10 y=10 width=60 height=30 requiredExtensions='{names}'><math id=sum style='display:block math'>{space}</math></foreignObject>
        <rect id=other width=100 height=50 fill=blue /></switch></svg>");
    let math = "http://www.w3.org/1998/Math/MathML";
    let app = open(&body(math));
    let [x, y, width, height] = rect(&app, "part");
    assert_eq!([width, height], [20, 10]);
    let middle = ((x + 10) as usize, (y + 5) as usize);
    assert_eq!(colors(&app, [middle, (2, 2)]), [RED, WHITE]);
    assert_eq!(app.page.element_node_at(x + 10, y + 5), Some(node(&app, "part")));
    let app = open(&body(&format!("{math} urn:x")));
    assert_eq!(colors(&app, [middle, (2, 2)]), [BLUE, BLUE]);
    assert!(app.page.border_rects[node(&app, "part")].is_none());
    assert_eq!(app.page.element_node_at(2, 2), Some(node(&app, "other")));
}

#[test]
fn foreign_content_follows_changes_and_moves_with_the_page() {
    let mut app = open("<div style='height:500px'></div><svg id=icon width=100 height=50><foreignObject width=50 height=50><div id=box style='width:10px;height:10px;background:red'></div></foreignObject></svg><div style='height:500px'></div>");
    app.set_scroll(400);
    assert_eq!(colors(&app, [(5, 105)]), [RED]);
    let shown = app.images[&node(&app, "icon")].clone();
    app.reflow();
    assert!(std::sync::Arc::ptr_eq(&app.images[&node(&app, "icon")], &shown));
    let at = node(&app, "box");
    if let NodeKind::Element { attrs, .. } = &mut app.document.nodes[at].kind {
        attrs.iter_mut().find(|attr| attr.name.html_is("style")).unwrap().value = String::from("width:20px;height:10px;background:blue").into();
    }
    app.stylesheet_cache = None;
    app.reflow();
    assert_eq!(colors(&app, [(5, 105), (15, 105)]), [BLUE, BLUE]);
    assert_eq!(rect(&app, "box"), [0, 500, 20, 10]);
}

#[test]
fn page_without_scripts_shows_a_background_that_arrives_later() {
    let folder = std::env::temp_dir().join(format!("chezcat-foreign-page-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("back.ppm"), b"P6\n1 1\n255\n\x00\x00\xff").unwrap();
    std::fs::write(folder.join("index.html"), "<!DOCTYPE html><body style='margin:0'><svg width=100 height=50><foreignObject width=50 height=50>
        <div style='height:50px;background:url(back.ppm)'></div></foreignObject></svg>").unwrap();
    let mut app = App::new();
    app.scripts_enabled = false;
    app.resize(600, 400);
    app.open(&folder.join("index.html"));
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.backgrounds.is_empty() {
        assert!(Instant::now() < deadline, "{} {:?}", app.status, app.events);
        app.poll_load();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(colors(&app, [(10, 10), (60, 10)]), [BLUE, WHITE]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn window_measures_paints_and_hits_foreign_content() {
    let folder = std::env::temp_dir().join(format!("chezcat-foreign-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("back.ppm"), b"P6\n1 1\n255\n\x00\x00\xff").unwrap();
    std::fs::write(folder.join("index.html"), "<!DOCTYPE html><title>Labels</title><body style='margin:0'>
        <svg id=chart width=400 height=200 viewBox='0 0 200 100'><g transform='translate(10,20)'><foreignObject id=object width=0 height=0>
        <div id=label style='display:inline-block;width:40px;height:20px;background:#f00'></div></foreignObject></g>
        <foreignObject x=100 width=50 height=50><div style='height:50px;background:url(back.ppm)'></div></foreignObject>
        <foreignObject x=0 y=60 width=100 height=40><button id=press style='width:50px;height:20px'>Press</button></foreignObject></svg>
        <script>var label=document.getElementById('label'),box=label.getBoundingClientRect();
        document.getElementById('object').setAttribute('width',box.width/2);document.getElementById('object').setAttribute('height',box.height/2);
        document.getElementById('press').onclick=function(){label.style.background='#0f0'};
        document.title=[box.x,box.y,box.width,box.height,label.offsetWidth,label.clientHeight,label.offsetParent===document.body].join(' ');</script>").unwrap();
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        let (sender, wake) = channel();
        app.set_load_wake(std::sync::Arc::new(move || { let _ = sender.send(()); }));
        app.scripts_enabled = true;
        app.resize(640, 400);
        app.open(&folder.join("index.html"));
        let count = |app: &App, color: u32| app.native_page_frame().map_or(0, |frame| frame.canvas.pixels.iter().filter(|pixel| **pixel & 0xffffff == color).count());
        let mut until = |app: &mut App, probe: &dyn Fn(&App) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                app.poll_load();
                app.poll_page_timer();
                if probe(app) { return; }
                let title = app.native_page_frame().map(|frame| frame.title.clone());
                assert!(Instant::now() < deadline, "The expected frame did not arrive: {title:?} {} {:?} {:?}", app.status, app.events, [RED, BLUE, LIME].map(|color| count(app, color)));
                let _ = wake.recv_timeout(Duration::from_millis(5));
            }
        };
        until(app, &|app| count(app, RED) == 3200 && count(app, BLUE) == 10_000);
        // Rectangles are those of the page, sizes those of the content.
        assert_eq!(&*app.native_page_frame().unwrap().title, "20 40 80 40 40 20 true");
        let y = app.content_top() + 140;
        app.pointer_down(30, y, false);
        app.pointer_up(30, y);
        until(app, &|app| count(app, LIME) == 3200 && count(app, RED) == 0);
    }).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
}
