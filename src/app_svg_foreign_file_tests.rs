//! SVG files with HTML inside, in the ways a page can show them.
use super::*;
use crate::image::decode;

const RED: u32 = 0xffff0000;
const LIME: u32 = 0xff00ff00;
const BLUE: u32 = 0xff0000ff;

/// A file of 40 by 20 pixels. `div` elements are HTML.
fn file(body: &str) -> String {
    let body = body.replace("<div", "<div xmlns='http://www.w3.org/1999/xhtml'");
    format!("<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='40' height='20'>{body}</svg>")
}
fn draw(body: &str) -> Bitmap { decode(file(body).as_bytes()).unwrap_or_else(|error| panic!("{error}: {body}")) }
fn at(bitmap: &Bitmap, x: usize, y: usize) -> u32 { bitmap.pixels[y * bitmap.width + x] }
fn hex(source: &str) -> String { source.bytes().map(|byte| format!("%{byte:02X}")).collect() }
fn picture(color: &str) -> String {
    let markup = format!("<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10' fill='{color}'/></svg>");
    format!("data:image/svg+xml,{}", hex(&markup))
}

#[test]
fn file_shows_html_between_its_shapes() {
    let bitmap = draw("<rect width='40' height='20' fill='lime'/><foreignObject x='10' y='5' width='20' height='10'>
        <div style='background:red;width:50%;height:40px'/></foreignObject><rect x='12' y='7' width='2' height='2' fill='blue'/>");
    assert_eq!([(9, 6), (10, 5), (19, 14), (20, 6), (15, 16), (13, 8)].map(|(x, y)| at(&bitmap, x, y)), [LIME, RED, RED, LIME, LIME, BLUE]);
    // Transparent where nothing is painted.
    let bitmap = draw("<foreignObject width='40' height='20'><div style='background:red;width:10px;height:10px;opacity:.5'/></foreignObject>");
    assert!((at(&bitmap, 5, 5) >> 24).abs_diff(128) <= 1);
    assert_eq!(at(&bitmap, 15, 5), 0);
}

#[test]
fn file_lays_out_html_at_the_size_it_is_drawn_in() {
    let source = "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20' viewBox='0 0 20 10'><g transform='rotate(90 5 5)'>
        <foreignObject width='10' height='10'><p xmlns='http://www.w3.org/1999/xhtml' style='margin:0;width:5px;height:2px;background:red'/></foreignObject></g></svg>";
    let bitmap = decode(source.as_bytes()).unwrap();
    assert_eq!([(19, 1), (16, 9), (15, 1), (19, 11)].map(|(x, y)| at(&bitmap, x, y)), [RED, RED, 0, 0]);
}

#[test]
fn file_rules_reach_its_html() {
    let bitmap = draw("<style>@media (width: 40px) {.a div {background: red}} foreignObject {font-size: 10px; color: blue} .b {width: 1em; height: 1em; background: currentcolor}</style>
        <g class='a'><foreignObject width='10' height='20'><div style='height:20px'/></foreignObject></g>
        <foreignObject x='20' width='20' height='20'><div class='b'/></foreignObject>");
    assert_eq!([(5, 15), (15, 5), (29, 9), (30, 9), (29, 10)].map(|(x, y)| at(&bitmap, x, y)), [RED, 0, BLUE, 0, 0]);
}

#[test]
fn file_switch_prefers_html_over_its_replacement() {
    // The markup of exported diagrams.
    let bitmap = draw("<switch><foreignObject style='overflow: visible' pointer-events='none' width='100%' height='100%' requiredFeatures='http://www.w3.org/TR/SVG11/feature#Extensibility'>
        <div style='display: flex; align-items: unsafe center; justify-content: unsafe center; width: 38px; height: 1px; padding-top: 10px; margin-left: 1px;'>
        <div style='box-sizing: border-box; font-size: 0px; text-align: center;'><div style='display: inline-block; width: 10px; height: 6px; background: red'/></div></div>
        </foreignObject><rect width='40' height='20' fill='blue'/></switch>");
    assert_eq!([(14, 10), (15, 7), (24, 12), (25, 10), (20, 5), (20, 15)].map(|(x, y)| at(&bitmap, x, y)), [0, RED, RED, 0, 0, 0]);
    let bitmap = draw("<switch><foreignObject width='40' height='20' requiredExtensions='urn:x'><div>a</div></foreignObject><rect width='40' height='20' fill='blue'/></switch>");
    assert_eq!(at(&bitmap, 20, 10), BLUE);
    // The markup of older drawing libraries, and the example of MathML Core.
    let bitmap = draw("<switch><foreignObject width='40' height='20' requiredExtensions='http://www.w3.org/1999/xhtml'><div style='height:20px;background:red'/></foreignObject><rect width='40' height='20' fill='blue'/></switch>");
    assert_eq!(at(&bitmap, 20, 10), RED);
    let bitmap = draw("<switch><foreignObject width='40' height='20' requiredExtensions='http://www.w3.org/1998/Math/MathML'><math xmlns='http://www.w3.org/1998/Math/MathML' display='block'><mspace width='40px' height='20px' style='background:red'/></math></foreignObject><rect width='40' height='20' fill='blue'/></switch>");
    assert_eq!(at(&bitmap, 20, 10), RED);
}

#[test]
fn file_namespaces_decide_what_html_is() {
    let prefixed = "<svg xmlns='http://www.w3.org/2000/svg' xmlns:h='http://www.w3.org/1999/xhtml' width='40' height='20'><foreignObject width='40' height='20'>
        <h:div style='height:10px;background:red'/></foreignObject></svg>";
    assert_eq!(at(&decode(prefixed.as_bytes()).unwrap(), 5, 5), RED);
    // An HTML paragraph is a block, an unknown element with that name is not.
    let blocks = |namespace: &str| {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'><foreignObject width='40' height='20'>
            <p xmlns='{namespace}' style='margin:0;font-size:5px;background:red'>i</p></foreignObject></svg>");
        at(&decode(source.as_bytes()).unwrap(), 39, 2) == RED
    };
    assert!(blocks("http://www.w3.org/1999/xhtml"));
    assert!(!blocks("urn:x"));
    // Drawings and formulas inside.
    let bitmap = draw("<foreignObject width='40' height='20'><div><svg xmlns='http://www.w3.org/2000/svg' width='10' height='10' style='display:block'>
        <rect width='10' height='10' fill='blue'/><foreignObject width='5' height='5'><div style='height:5px;background:red'/></foreignObject></svg></div></foreignObject>");
    assert_eq!([(2, 2), (7, 7), (12, 2)].map(|(x, y)| at(&bitmap, x, y)), [RED, BLUE, 0]);
    // The parts of a fraction stand above each other.
    let rows = |body: &str| {
        let bitmap = draw(&format!("<foreignObject width='40' height='20'><div style='font-size:7px;line-height:1'>{body}</div></foreignObject>"));
        (0..20).filter(|&y| (0..40).any(|x| at(&bitmap, x, y) != 0)).count()
    };
    let fraction = "<mfrac><mi>a</mi><mi>a</mi></mfrac>";
    assert!(rows(&format!("<math xmlns='http://www.w3.org/1998/Math/MathML'>{fraction}</math>")) > rows(fraction));
}

#[test]
fn file_pictures_come_from_the_file_only() {
    let (red, blue) = (picture("#f00"), picture("#00f"));
    let bitmap = draw(&format!("<foreignObject width='40' height='20'><div style='height:20px;background:url(&quot;{blue}&quot;) 10px 0 no-repeat'><img src='{red}' style='display:block'/></div></foreignObject>"));
    assert_eq!([(5, 5), (15, 5), (25, 5)].map(|(x, y)| at(&bitmap, x, y)), [RED, BLUE, 0]);
    // Files inside files end at the same limit as image elements.
    let nested = |depth: usize| (0..depth).fold(picture("#f00"), |inner, _| {
        let source = file(&format!("<foreignObject width='40' height='20'><div><img src='{inner}' style='display:block;width:10px;height:10px'/></div></foreignObject>"));
        format!("data:image/svg+xml,{}", hex(&source))
    });
    for (depth, shown) in [(1, true), (2, true), (3, false)] {
        let bitmap = draw(&format!("<foreignObject width='40' height='20'><div><img src='{}' style='display:block;width:40px;height:20px'/></div></foreignObject>", nested(depth)));
        assert_eq!(at(&bitmap, 1, 1) == RED || at(&bitmap, 1, 1) >> 16 & 255 > 200, shown, "{depth}");
    }
}

#[test]
fn file_content_can_be_reused_by_frames() {
    let source = file("<foreignObject x='20' width='20' height='20'><div style='height:20px;background:red'/></foreignObject><rect width='10' height='20' fill='blue'><animate attributeName='x' values='0;10' calcMode='discrete' dur='2s'/></rect>");
    let image = crate::image::decode_asset_checked(source.as_bytes(), &|| Ok(())).unwrap();
    let animation = image.animation.expect("It moves");
    let film = animation.film.as_ref().unwrap();
    let timeline = std::cell::RefCell::new(None);
    for (time, blue, clear) in [(0., 5, 15), (1., 15, 5), (2., 5, 15)] {
        let frame = film.frame(time, &timeline, &|| Ok(())).unwrap();
        assert_eq!([blue, clear, 30].map(|x| at(&frame, x, 10)), [BLUE, 0, RED], "{time}");
    }
}

#[test]
fn file_layout_stops_and_fits_on_a_small_stack() {
    std::thread::Builder::new().stack_size(1 << 20).spawn(|| {
        let deep = format!("<foreignObject width='40' height='20'><div>{}<b style='display:block;height:9px;background:red'/>{}</div></foreignObject>", "<div>".repeat(50), "</div>".repeat(50));
        assert_eq!(at(&draw(&deep), 5, 5), RED);
        let body = format!("<foreignObject width='40' height='20'><div>{}</div></foreignObject>", "<div>words</div>".repeat(8_000));
        let calls = std::cell::Cell::new(0);
        let started = Instant::now();
        // The reader asks many times before layout begins.
        let stop = || { calls.set(calls.get() + 1); if started.elapsed() > Duration::from_millis(150) { Err(String::from("stopped")) } else { Ok(()) } };
        assert_eq!(crate::image::decode_checked(file(&body).as_bytes(), &stop).err().as_deref(), Some("stopped"));
        assert!(started.elapsed() < Duration::from_secs(20));
    }).unwrap().join().unwrap();
}

struct Folder(std::path::PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("chezcat-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, text: &str) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}
impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

/// A file that tries to run, load and open things. Only the red box shows.
fn active() -> String {
    file("<script>document.title='ran'; document.documentElement.innerHTML=''</script>
        <style>@import url(other.css); rect {fill: blue}</style>
        <image href='other.ppm' width='10' height='20'/>
        <foreignObject width='40' height='20'><div onclick=\"document.title='clicked'\" style='position:relative;height:20px'>
        <script>document.title='inner'</script><link rel='stylesheet' href='other.css'/>
        <img src='other.ppm' width='10' height='20' style='position:absolute;left:0' alt=''/>
        <div style='position:absolute;left:10px;width:10px;height:20px;background:url(other.ppm)'/>
        <iframe src='other.html' style='position:absolute;left:20px;width:10px;height:20px;border:0'/>
        <a href='other.html' id='link' style='position:absolute;left:30px;width:10px;height:20px;background:red'/></div></foreignObject>")
}

fn loaded(app: &mut App, path: &std::path::Path, ready: impl Fn(&App) -> bool) {
    app.open(path);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready(app) {
        assert!(Instant::now() < deadline, "{} {:?}", app.status, app.events);
        app.poll_load();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn document_modes_expose_different_things() {
    let folder = Folder::new("svg-modes");
    folder.write("other.ppm", "P3\n1 1\n255\n0 0 255\n");
    folder.write("other.css", "div {background: blue !important}");
    folder.write("other.html", "<body style='background:blue'>");
    let picture = folder.write("active.svg", &active());
    let quiet = |app: &App| {
        let asked: Vec<&String> = app.events.iter().filter(|event| event.contains("other.")).collect();
        assert!(asked.is_empty(), "{asked:?}");
        assert!(!["ran", "inner", "clicked"].contains(&app.document.title.as_str()), "{}", app.document.title);
        assert!(!(0..app.document.nodes.len()).any(|node| app.document.attr(node, "id") == Some("link")));
    };
    let check = |app: &App, bitmap: &Bitmap| {
        // The missing picture keeps its mark.
        assert_eq!([15, 25, 35].map(|x| at(bitmap, x, 10)), [0, 0, RED]);
        assert!(!bitmap.pixels.contains(&BLUE));
        quiet(app);
    };
    let mut app = App::new();
    app.resize(300, 200);
    app.scripts_enabled = true;
    // The file itself is the document of the window.
    loaded(&mut app, &picture, |app| !app.images.is_empty());
    let shown = app.images.values().next().unwrap().clone();
    check(&app, &shown);
    // The picture is one element, whose links are out of reach.
    let node = *app.images.keys().next().unwrap();
    let frame = app.native_page_frame().map(|frame| frame.viewport.clone());
    let place = |page: &layout::ViewportLayout| page.items.iter().find_map(|item| match *item {
        layout::PaintItem::Image { node: at, x, y, .. } if at == node => Some((page.element_node_at(x + 35, y + 10), page.link_at(x + 35, y + 10).is_none())), _ => None });
    let seen = frame.as_ref().map_or_else(|| place(&app.page), |frame| place(frame));
    assert_eq!(seen, Some((Some(node), true)));
    // Replaced pictures and backgrounds.
    let page = folder.write("page.html", "<!DOCTYPE html><title>Page</title><body style='margin:0'><a href='outer.html'><img id=picture src=active.svg></a><div style='width:40px;height:20px;background:url(active.svg)'></div>");
    let mut app = App::new();
    app.resize(300, 200);
    app.scripts_enabled = false;
    loaded(&mut app, &page, |app| !app.images.is_empty() && !app.backgrounds.is_empty());
    check(&app, &app.images.values().next().unwrap().clone());
    check(&app, &app.backgrounds.values().next().unwrap().clone());
    assert_eq!(app.page.link_at(35, 10).map(|link| link.ends_with("outer.html")), Some(true));
    assert_eq!(app.document.title, "Page");
    // Inline markup belongs to the page: its elements and links are real.
    let page = folder.write("inline.html", "<!DOCTYPE html><title>Page</title><body style='margin:0'><svg width=40 height=20 style='display:block'><foreignObject width=40 height=20>
        <div style='position:relative;height:20px'><div style='position:absolute;left:10px;width:10px;height:20px;background:url(other.ppm)'></div>
        <a href='other.html' id='link' style='position:absolute;left:30px;width:10px;height:20px;background:red'></a></div></foreignObject></svg>");
    let mut app = App::new();
    app.resize(300, 200);
    app.scripts_enabled = false;
    loaded(&mut app, &page, |app| !app.backgrounds.is_empty());
    assert!(app.events.iter().any(|event| event.contains("BACKGROUND IMAGE")), "{:?}", app.events);
    assert_eq!(app.page.link_at(35, 10), Some("other.html"));
    assert!((0..app.document.nodes.len()).any(|node| app.document.attr(node, "id") == Some("link")));
}
