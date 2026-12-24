//! Paints and effects of a page that name elements of SVG files.
use super::*;

const DEFINITIONS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" color="#00aa00">
<style>.brand{stop-color:#00ff00}</style>
<linearGradient id="class"><stop class="brand"/></linearGradient>
<linearGradient id="base"><stop stop-color="#123456"/></linearGradient>
<radialGradient id="chain" xlink:href="#base"/>
<linearGradient id="outside" href="/other.svg#shape"/>
<linearGradient id="current"><stop stop-color="currentColor"/></linearGradient>
<rect id="dot" width="20" height="20" fill="#ff8000"/>
<pattern id="pattern" width="20" height="20" patternUnits="userSpaceOnUse"><use href="#dot"/></pattern>
<clipPath id="none"><rect width="0" height="0"/></clipPath>
<clipPath id="corner"><rect width="5" height="5"/></clipPath>
<mask id="hidden"/>
<mask id="shown" maskUnits="userSpaceOnUse" width="20" height="20"><rect width="20" height="20" fill="white"/></mask>
<filter id="flood" x="0" y="0" width="1" height="1"><feFlood flood-color="#ff00ff"/></filter>
<marker id="marker" markerUnits="userSpaceOnUse" markerWidth="20" markerHeight="20" refX="10" refY="10"><rect width="20" height="20" fill="#0080ff"/></marker>
</svg>"##;
const SHEET: &str = ".sheet{fill:url(../defs.svg#class)}.near{fill:url('defs (1).svg#near')}.cut{clip-path:url(../defs.svg#none)}.flood{filter:url(../defs.svg#flood)}";
const NEAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg"><linearGradient id="near"><stop stop-color="#654321"/></linearGradient></svg>"##;
const HEADER: &str = "<link rel=stylesheet href=/css/style.css><style>.rule{fill:url(/defs.svg#class)}.variable{--paint:url(defs.svg#base);fill:var(--paint)}</style>";

const SHAPES: [(&str, u32); 31] = [
    ("<rect width='20' height='20' fill='url(/defs.svg#class)'/>", 0x00ff00),
    ("<rect width='20' height='20' fill='URL( \"defs.svg#chain\" ) red'/>", 0x123456),
    ("<rect width='20' height='20' style='fill:url(/defs.svg#current);color:red'/>", 0x00aa00),
    ("<rect width='20' height='20' class='rule'/>", 0x00ff00),
    ("<rect width='20' height='20' class='variable'/>", 0x123456),
    ("<rect width='20' height='20' class='sheet'/>", 0x00ff00),
    ("<rect width='20' height='20' class='near'/>", 0x654321),
    ("<g fill='url(/defs.svg#pattern)'><rect width='20' height='20'/></g>", 0xff8000),
    ("<path d='M0 10H20' stroke-width='20' stroke='url(/defs.svg#pattern)'/>", 0xff8000),
    ("<linearGradient id='mine' href='/defs.svg#base'/><rect width='20' height='20' fill='url(#mine)'/>", 0x123456),
    ("<rect width='20' height='20' fill='red' clip-path='url(/defs.svg#none)'/>", WHITE),
    ("<rect width='20' height='20' fill='red' clip-path='url(/defs.svg#corner)'/>", WHITE),
    ("<rect width='20' height='20' fill='red' class='cut'/>", WHITE),
    ("<rect width='20' height='20' fill='red' mask='url(/defs.svg#hidden)'/>", WHITE),
    ("<rect width='20' height='20' fill='#ff0000' style='mask:url(/defs.svg#shown)'/>", 0xff0000),
    ("<rect width='20' height='20' filter='url(/defs.svg#flood)'/>", 0xff00ff),
    ("<rect width='20' height='20' class='flood'/>", 0xff00ff),
    ("<path d='M10 10H11' marker-start='url(/defs.svg#marker)'/>", 0x0080ff),
    ("<path d='M9 10H10' style='marker-end:url(/defs.svg#marker)'/>", 0x0080ff),
    // The page names itself by its own address.
    ("<linearGradient id='self'><stop stop-color='#abcdef'/></linearGradient><rect width='20' height='20' fill='url(/shapes#self)'/>", 0xabcdef),
    ("<symbol id='framed'><rect width='20' height='20' fill='url(/defs.svg#class)'/></symbol><use href='#framed'/>", 0x00ff00),
    // Missing elements, elements of another kind, and files of other files.
    ("<rect width='20' height='20' fill='url(/defs.svg#missing) #0000ff'/>", 0x0000ff),
    ("<rect width='20' height='20' fill='url(/defs.svg#dot) #0000ff'/>", 0x0000ff),
    ("<rect width='20' height='20' fill='url(/defs.svg#missing)'/>", WHITE),
    ("<rect width='20' height='20' fill='url(/defs.svg#outside) #0000ff'/>", WHITE),
    ("<rect width='20' height='20' fill='url(/none.svg#a) #0000ff'/>", 0x0000ff),
    ("<rect width='20' height='20' fill='#0000ff' clip-path='url(/none.svg#a)'/>", 0x0000ff),
    ("<rect width='20' height='20' fill='#0000ff' filter='url(/none.svg#a)'/>", 0x0000ff),
    ("<rect width='20' height='20' fill='#0000ff' mask='url(/none.svg#a)'/>", WHITE),
    // This mask would be a picture of the file, which is not supported.
    ("<rect width='20' height='20' fill='#0000ff' mask='url(/defs.svg#dot)'/>", 0x0000ff),
    ("<rect width='20' height='20' fill='url(data:image/svg+xml,x#a) #0000ff'/>", 0x0000ff),
];

fn files() -> Pages {
    HashMap::from([("/defs.svg", DEFINITIONS.to_owned()), ("/css/style.css", SHEET.to_owned()), ("/css/defs%20(1).svg", NEAR.to_owned())])
}

#[test]
fn svg_paints_and_effects_use_elements_of_files() {
    let shapes: Vec<&str> = SHAPES.iter().map(|(content, _)| *content).collect();
    let site = Site::new(|_| { let mut pages = files(); pages.insert("/shapes", page(HEADER, &shapes)); pages });
    let check = |app: &mut App, scripts: bool| {
        site.open(app, "/shapes", scripts);
        wait(app, "load", |app| site.count("/defs.svg") > 0 && loaded(app));
        poll(app, 100);
        let wrong: Vec<String> = SHAPES.iter().zip(colors(app, shapes.len())).filter(|((_, right), found)| found != right)
            .map(|((content, right), found)| format!("{found:06x}, not {right:06x}: {content}")).collect();
        assert!(wrong.is_empty(), "scripts {scripts}: {}\n{}\n{:?}", wrong.len(), wrong.join("\n"), app.events);
    };
    check(&mut App::new(), false);
    assert_eq!(["/defs.svg", "/none.svg", "/other.svg"].map(|path| site.count(path)), [1, 1, 0]);
    in_window(|app| check(app, true));
}

#[test]
fn svg_paints_and_effects_obey_the_rules_for_files() {
    let foreign = Site::new(|_| files());
    let near = "<rect width='20' height='20' fill='url(/defs.svg#class) #0000ff'/>";
    let away = format!("<rect width='20' height='20' fill='url(http://{}/defs.svg#class) #0000ff'/>", foreign.address);
    let cut = format!("<rect width='20' height='20' fill='#0000ff' style='clip-path:url(http://{0}/defs.svg#none);filter:url(http://{0}/defs.svg#flood)'/>", foreign.address);
    let masked = format!("<rect width='20' height='20' mask='url(http://{}/defs.svg#shown)'/>", foreign.address);
    let base = format!("<base href='http://{}/'>", foreign.address);
    let relative = "<rect width='20' height='20' fill='url(defs.svg#class) #0000ff'/>";
    let site = Site::new(|_| {
        let mut pages = files();
        pages.extend([("/away", page("", &[&away])), ("/cut", page("", &[&cut])), ("/masked", page("", &[&masked])), ("/based", page(&base, &[relative])), ("/strict", page("", &[near])),
            ("/sandbox", page("", &[near])), ("/off", page("", &[near])), ("/near", page("", &[near]))]);
        pages
    });
    let requests = || site.count("/defs.svg") + foreign.count("/defs.svg");
    for path in ["/away", "/cut", "/masked", "/based", "/strict", "/sandbox", "/off", "/near"] {
        let (before, drawn) = (requests(), path == "/near");
        let color = match path { "/near" => 0x00ff00, "/masked" => WHITE, _ => 0x0000ff };
        in_window(|app| {
            site.open(app, path, false);
            app.images_enabled = path != "/off";
            wait(app, path, |app| site.count(path) > 0 && !app.is_loading());
            poll(app, 60);
            assert_eq!(colors(app, 1), [color], "{path}: {:?}", app.events);
        });
        assert_eq!(requests() - before, usize::from(drawn), "{path}");
    }
}

#[test]
fn svg_paints_follow_changes_and_their_files_hold_the_load_event() {
    let script = "<script>onload=function(){\
        document.getElementById('a').setAttribute('fill','url(/defs.svg#base)');\
        document.getElementById('b').setAttribute('clip-path','url(/defs.svg#none)');\
        document.getElementById('c').removeAttribute('mask');\
        document.getElementById('d').setAttribute('fill','url(\"/css/defs (1).svg#near\")');\
        document.title='changed'}</script>";
    let site = Site::new(|_| { let mut pages = files(); pages.insert("/page", page(script, &[
        "<rect id='a' width='20' height='20' fill='url(/defs.svg#class)'/>",
        "<rect id='b' width='20' height='20' fill='#ff0000'/>",
        "<rect id='c' width='20' height='20' fill='#ff0000' mask='url(/defs.svg#hidden)'/>",
        "<rect id='d' width='20' height='20' fill='#ff0000'/>",
    ])); pages });
    in_window(|app| {
        site.open(app, "/page", true);
        wait(app, "changes", |app| app.document.title == "changed" && colors(app, 4) == [0x123456, WHITE, 0xff0000, 0x654321]);
    });
    assert_eq!(site.count("/defs.svg"), 1);
    let site = Site::new(|_| HashMap::from([("/late", page("<script>onload=function(){document.title='loaded'}</script>",
        &["<rect width='20' height='20' fill='url(/held.svg#fade) #0000ff'/>"]))]));
    in_window(|app| {
        site.open(app, "/late", true);
        wait(app, "request", |app| site.count("/held.svg") == 1 && colors(app, 1) == [0x0000ff]);
        poll(app, 100);
        assert_ne!(app.document.title, "loaded");
        site.release();
        wait(app, "load", |app| app.document.title == "loaded" && colors(app, 1) == [0x123456]);
    });
}

#[test]
fn svg_clips_of_files_bound_the_pointer() {
    let site = Site::new(|_| { let mut pages = files(); pages.insert("/page", page("", &[
        "<rect id='cut' width='20' height='20' fill='red' clip-path='url(/defs.svg#corner)'/>",
    ])); pages });
    let mut app = App::new();
    site.open(&mut app, "/page", false);
    wait(&mut app, "load", |app| site.count("/defs.svg") > 0 && loaded(app) && colors(app, 1) == [WHITE]);
    let hit = |at| app.page.element_node_at(at, at).and_then(|node| app.document.attr(node, "id"));
    assert_eq!([hit(2), hit(15)], [Some("cut"), None]);
}

#[test]
fn svg_pictures_are_not_bound_by_the_allowance_of_svg_files() {
    // More than SVG files may be requested, as a page with many photos has.
    let shapes: Vec<String> = (0..300).map(|at| format!("<image href='/red.ppm?{at}' width='20' height='20'/>")).collect();
    let shapes: Vec<&str> = shapes.iter().map(String::as_str).collect();
    let files: String = (0..300).map(|at| format!("<use href='/icons.svg?{at}#shape'/>")).collect();
    let site = Site::new(|_| {
        let mut pages = pictures();
        pages.extend([("/icons.svg", ICONS.to_owned()), ("/pictures", page("", &shapes)), ("/files", page("", &[&files]))]);
        pages
    });
    in_window(|app| {
        site.open(app, "/pictures", true);
        wait(app, "pictures", |app| site.count("/red.ppm") == 300 && loaded(app) && colors(app, 150) == vec![0xff0000; 150]);
        site.open(app, "/files", true);
        wait(app, "files", |app| site.count("/icons.svg") == 256 && loaded(app));
        poll(app, 100);
        assert_eq!(site.count("/icons.svg"), 256);
        assert!(app.events.iter().any(|event| event.contains("SVG file request limit reached (256 per document).")));
    });
}
