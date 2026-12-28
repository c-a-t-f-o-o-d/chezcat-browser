//! XHTML and SVG files in the window, from the file to pixels, scripts and links.
use super::super::session::{Limits, Session};
use super::super::*;
use std::time::{Duration, Instant};

struct Files(std::path::PathBuf);
impl Files {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("chezcat-xml-page-{name}-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn write(&self, name: &str, text: &str) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}
impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn open(files: &Files, name: &str, text: &str) -> App {
    let mut app = App::new();
    app.resize(400, 300);
    app.set_javascript_enabled(true);
    app.open(&files.write(name, text));
    assert!(!app.failed, "{}", app.status);
    clean(&app);
    app
}
fn clean(app: &App) {
    let report = app.scripting.as_ref().unwrap().report();
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{report}");
}
fn eval(app: &mut App, source: &str) {
    let result = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, source);
    assert_eq!(result.errors, 0, "{source}\n{}", app.scripting.as_ref().unwrap().report());
    app.reflow_preserving_drag();
}
fn same(app: &mut App, expression: &str, expected: &str) {
    eval(app, &format!("var got=String({expression});if(got!=={expected:?})throw new Error('got '+got)"));
}
fn pixel(app: &App, x: usize, y: usize) -> u32 {
    let canvas = app.draw();
    canvas.pixels[(y + app.content_top() as usize) * canvas.width + x] & 0xffffff
}

const XHTML: &str = "http://www.w3.org/1999/xhtml";

#[test]
fn xhtml_page_has_styles_scripts_and_exact_names() {
    let files = Files::new("xhtml");
    let source = format!("<?xml version='1.0' encoding='utf-8'?>
<!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.0 Strict//EN' 'http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd'>
<html xmlns='{XHTML}'><head><title>Paper</title>
<style type='text/css'>/*<![CDATA[*/ html,body{{margin:0}} body > .box{{width:100px;height:50px;background:#ff0000}} /*]]>*/</style>
<script type='text/javascript'>//<![CDATA[
var seen=[document.readyState,document.getElementById('box')===null,1 < 2 && 'raw'].join();
//]]></script></head>
<body><div class='box' id='box'/><p id='text'>a&nbsp;b</p><myTag id='own'/>
<script>seen+=[';',document.getElementById('text').textContent.length,document.getElementById('late')===null].join();document.getElementById('box').onclick=function(){{document.title='clicked'}};</script><i id='late'/></body></html>");
    let mut app = open(&files, "page.xhtml", &source);
    assert_eq!(app.document.title, "Paper");
    assert_eq!((pixel(&app, 50, 25), pixel(&app, 150, 25)), (0xff0000, 0xffffff));
    same(&mut app, "seen", "loading,true,raw;,3,true");
    same(&mut app, "[document.contentType,document.readyState,document.compatMode,document.doctype.publicId]", "application/xhtml+xml,complete,CSS1Compat,-//W3C//DTD XHTML 1.0 Strict//EN");
    same(&mut app, "[document.documentElement.tagName,document.body.nodeName,document.head.localName,document.getElementById('own').tagName]", "html,body,head,myTag");
    same(&mut app, "[document.getElementsByTagName('DIV').length,document.getElementsByTagName('div').length,document.querySelectorAll('mytag').length,document.querySelectorAll('myTag').length]", "0,1,0,1");
    same(&mut app, "[document.getElementById('box') instanceof HTMLDivElement,document.getElementById('own') instanceof HTMLElement,document.body instanceof HTMLBodyElement]", "true,true,true");
    // New elements belong to XHTML and keep their names.
    same(&mut app, "(function(){var a=document.createElement('p'),b=document.createElement('P');return [a.namespaceURI,a.tagName,a instanceof HTMLParagraphElement,b.localName]})()",
        &format!("{XHTML},p,true,P"));
    eval(&mut app, "var made=document.createElement('div');made.setAttribute('style','width:30px;height:30px;background:#0000ff');document.body.insertBefore(made,document.body.firstChild)");
    assert_eq!((pixel(&app, 15, 15), pixel(&app, 15, 40)), (0x0000ff, 0xff0000));
    eval(&mut app, "document.title='Second'");
    same(&mut app, "document.querySelector('title').textContent", "Second");
    let mut app = open(&files, "untitled.xhtml", &format!("<html xmlns='{XHTML}'><head/><body/></html>"));
    eval(&mut app, "document.title='Third'");
    same(&mut app, "[document.title,document.head.lastChild.namespaceURI,document.head.lastChild.localName]", &format!("Third,{XHTML},title"));
}

/// The element at a point of the page, by its identifier.
fn hit(app: &App, x: i32, y: i32) -> &str {
    app.page.element_node_at(x, y).and_then(|node| app.document.attr(node, "id")).unwrap_or("")
}

#[test]
fn xhtml_page_drawings_and_formulas_have_pixels_hits_and_edits() {
    let files = Files::new("foreign");
    let source = format!("<html xmlns='{XHTML}' xmlns:s='http://www.w3.org/2000/svg' xmlns:x='http://www.w3.org/1999/xlink'><head><title>Mixed</title>
<style><![CDATA[ body{{margin:0}} body>*{{position:absolute}} mspace{{background:#ff0000}} mspace.on{{background:#0000ff}} ]]></style></head><body>
<math xmlns='http://www.w3.org/1998/Math/MathML' id='sum' style='left:20px;top:20px'><mrow id='row'><mspace id='one' width='20px' height='20px'/></mrow></math>
<s:svg id='art' width='120' height='60' viewBox='0 0 60 30' style='left:20px;top:80px'><s:defs><s:linearGradient id='ramp'><s:stop id='stop' stop-color='#ff0000'/></s:linearGradient>
<s:rect id='shape' width='10' height='10' fill='#00ff00'/></s:defs>
<s:rect id='box' width='20' height='20' fill='url(#ramp)'/><s:use id='copy' x:href='#shape' x='30'/>
<s:foreignObject x='45' width='15' height='15'><div xmlns='{XHTML}' id='inside' style='width:10px;height:10px;background:#0000ff'/></s:foreignObject><rect id='wrong' width='60' height='30'/></s:svg></body></html>");
    let mut app = open(&files, "mixed.xhtml", &source);
    // An element of XHTML with the name of a shape is no shape.
    same(&mut app, "[document.getElementById('wrong').namespaceURI,document.getElementById('box').namespaceURI]", &format!("{XHTML},http://www.w3.org/2000/svg"));
    assert_eq!([(30, 30), (30, 90), (90, 90), (115, 90), (70, 130)].map(|(x, y)| pixel(&app, x, y)), [0xff0000, 0xff0000, 0x00ff00, 0x0000ff, 0xffffff]);
    assert_eq!([(30, 30), (30, 90), (90, 90), (115, 90), (70, 130)].map(|(x, y)| hit(&app, x, y)), ["one", "box", "copy", "inside", "art"]);
    eval(&mut app, "var space=document.createElementNS('http://www.w3.org/1998/Math/MathML','mspace');space.setAttribute('width','30px');space.setAttribute('height','20px');space.setAttribute('class','on');space.id='two';
        document.getElementById('row').appendChild(space);
        var circle=document.createElementNS('http://www.w3.org/2000/svg','circle');circle.id='dot';for(var pair of [['cx',25],['cy',25],['r',5]])circle.setAttribute(pair[0],pair[1]);document.getElementById('art').appendChild(circle);
        document.getElementById('stop').setAttribute('stop-color','#0000ff');document.getElementById('shape').setAttribute('fill','#ff0000')");
    assert_eq!([(30, 30), (50, 30), (30, 90), (90, 90), (70, 130)].map(|(x, y)| pixel(&app, x, y)), [0xff0000, 0x0000ff, 0x0000ff, 0xff0000, 0x000000]);
    assert_eq!([(50, 30), (70, 130), (100, 130)].map(|(x, y)| hit(&app, x, y)), ["two", "dot", "art"]);
    eval(&mut app, "document.getElementById('one').remove();document.getElementById('dot').remove();document.getElementById('box').setAttribute('width','5')");
    assert_eq!([(30, 30), (60, 30), (35, 90), (70, 130)].map(|(x, y)| (pixel(&app, x as usize, y as usize), hit(&app, x, y))), [(0x0000ff, "two"), (0xffffff, ""), (0xffffff, "art"), (0xffffff, "art")]);
    clean(&app);
}

#[test]
fn changes_of_definitions_reach_the_shapes_that_use_them() {
    let files = Files::new("definitions");
    let square = |at: usize, attrs: &str| format!("<rect x='{}' width='30' height='30' {attrs}/>", at * 40);
    let source = format!("<html xmlns='{XHTML}'><head><title>Definitions</title><style>body{{margin:0}}.blue{{stop-color:#0000ff}}</style></head><body><svg xmlns='http://www.w3.org/2000/svg' style='display:block' width='320' height='40'><defs id='defs'>
<linearGradient id='g'><stop id='g1' stop-color='#ff0000'/></linearGradient>
<pattern id='p' width='1' height='1'><rect id='p1' width='30' height='30' fill='#ff0000'/></pattern>
<marker id='m' markerUnits='userSpaceOnUse' markerWidth='30' markerHeight='30'><rect id='m1' width='30' height='30' fill='#ff0000'/></marker>
<clipPath id='c'><rect id='c1' x='120' width='30' height='30'/></clipPath>
<mask id='k'><rect id='k1' x='160' width='30' height='30' fill='#fff'/></mask>
<rect id='u1' width='30' height='30' fill='#ff0000'/>
<filter id='f' x='0' y='0' width='1' height='1'><feFlood id='f1' flood-color='#ff0000'/></filter></defs>{}{}<path d='M80 0h1' marker-start='url(#m)'/>{}{}<use id='u' href='#u1' x='200'/>{}</svg></body></html>",
        square(0, "fill='url(#g)'"), square(1, "fill='url(#p)'"), square(3, "fill='#ff0000' clip-path='url(#c)'"), square(4, "fill='#ff0000' mask='url(#k)'"), square(6, "filter='url(#f)'"));
    let mut app = open(&files, "definitions.xhtml", &source);
    let colors = |app: &App| [0, 1, 2, 3, 4, 5, 6].map(|at| pixel(app, at * 40 + 15, 15));
    const RED: u32 = 0xff0000;
    const BLUE: u32 = 0x0000ff;
    const WHITE: u32 = 0xffffff;
    assert_eq!(colors(&app), [RED; 7]);
    // Attributes, rules and the size of the content.
    eval(&mut app, "function at(id){return document.getElementById(id)}
        at('g1').setAttribute('class','blue');for(var id of ['p1','m1','u1'])at(id).setAttribute('fill','#0000ff');at('f1').setAttribute('flood-color','#0000ff');at('c1').setAttribute('width','5');at('k1').setAttribute('fill','#000')");
    assert_eq!(colors(&app), [BLUE, BLUE, BLUE, WHITE, WHITE, BLUE, BLUE]);
    // Definitions that go. A missing clip does not clip.
    eval(&mut app, "var gone=['g','p','m','c','k','u1','f'].map(function(id){var node=at(id);node.remove();return node})");
    assert_eq!(colors(&app), [WHITE, WHITE, WHITE, RED, WHITE, WHITE, 0]);
    // They come back with other content.
    eval(&mut app, "at0=gone[0].firstElementChild;at0.removeAttribute('class');at0.setAttribute('stop-color','#ff0000');gone[4].firstElementChild.setAttribute('fill','#fff');gone.forEach(function(node){at('defs').appendChild(node)})");
    assert_eq!(colors(&app), [RED, BLUE, BLUE, WHITE, RED, BLUE, BLUE]);
    // A reference to another definition.
    eval(&mut app, "at('u').setAttribute('href','#k1');at('k1').id='other'");
    assert_eq!(colors(&app)[5], WHITE);
    clean(&app);
}

#[test]
fn xhtml_page_scripts_cannot_write_into_the_parser() {
    let files = Files::new("write");
    let mut app = open(&files, "write.xhtml", &format!("<html xmlns='{XHTML}'><body><script>var caught='';try{{document.write('x')}}catch(e){{caught=e.name}}</script></body></html>"));
    same(&mut app, "[caught,document.body.textContent.indexOf('x')]", "InvalidStateError,34");
}

#[test]
fn xhtml_templates_keep_their_content_apart() {
    let files = Files::new("template");
    let mut app = open(&files, "template.xhtml", &format!("<html xmlns='{XHTML}'><body><template id='t'><b id='inside'>x</b><script>throw 'ran'</script></template></body></html>"));
    same(&mut app, "(function(){var t=document.getElementById('t'),c=t.content.firstChild;return [t.childNodes.length,document.getElementById('inside'),t.content.childNodes.length,c.namespaceURI===t.namespaceURI,c.tagName,c.ownerDocument===document,c.ownerDocument.contentType]})()",
        "0,,2,true,b,false,application/xml");
    same(&mut app, "(function(){var copy=document.getElementById('t').cloneNode(true),n=document.importNode(copy.content.firstChild,true);document.body.appendChild(n);return document.getElementById('inside').textContent})()", "x");
}

#[test]
fn a_wrong_xhtml_file_shows_its_error_and_the_next_one_opens() {
    let files = Files::new("wrong");
    let mut app = App::new();
    app.resize(400, 300);
    app.set_javascript_enabled(true);
    app.open(&files.write("wrong.xhtml", &format!("<html xmlns='{XHTML}'><body style='background:#ff0000'>\n<p>text</body><script>throw 1</script></html>")));
    assert!(!app.failed, "{}", app.status);
    clean(&app);
    same(&mut app, "[document.documentElement.localName,document.documentElement.textContent]",
        "parsererror,XML error on line 2 at column 14: The end tag \"body\" does not match the start tag \"p\".");
    assert_ne!(pixel(&app, 200, 100), 0xff0000);
    app.open(&files.write("right.xhtml", &format!("<html xmlns='{XHTML}'><body style='background:#00ff00'/></html>")));
    assert_eq!(pixel(&app, 200, 100), 0x00ff00);
}

const DRAWING: &str = "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' viewBox='0 0 40 30'>
<title>Map</title><style>.sea{fill:#0000ff}</style>
<rect class='sea' id='sea' width='40' height='30'/><a id='go' xlink:href='next.xhtml'><rect id='land' width='10' height='10' fill='#00ff00'/></a>
<script>var order=[document.getElementById('sea')!==null,document.getElementById('late')===null].join();</script><g id='late'/></svg>";

#[test]
fn svg_file_fills_the_window_and_has_a_document() {
    let files = Files::new("drawing");
    let mut app = open(&files, "map.svg", DRAWING);
    assert_eq!(app.document.title, "Map");
    let page = (app.height as i32 - app.content_top()) as usize;
    let scale = (400.0 / 40.0f64).min(page as f64 / 30.0);
    let (left, top) = (((400.0 - 40.0 * scale) / 2.0) as usize, ((page as f64 - 30.0 * scale) / 2.0) as usize);
    let at = |x: f64, y: f64| (left + (x * scale) as usize, top + (y * scale) as usize);
    let ((x, y), (u, v)) = (at(5.0, 5.0), at(30.0, 20.0));
    assert_eq!((pixel(&app, x, y), pixel(&app, u, v)), (0x00ff00, 0x0000ff), "{}", app.status);
    same(&mut app, "[order,document.contentType,document.querySelectorAll('style').length,document.querySelector('style').localName,(function(r){return [r.left,r.top,r.width-document.documentElement.clientWidth,r.height-innerHeight].join(' ')})(document.documentElement.getBoundingClientRect()),document.documentElement instanceof SVGSVGElement,document.title,document.body,document.head]", "true,true,image/svg+xml,1,style,0 0 0 0,true,Map,,");
    assert!(app.page.height <= app.height as i32 - app.content_top(), "nothing to scroll");
    eval(&mut app, "document.getElementById('sea').setAttribute('style','fill:#ff0000')");
    assert_eq!(pixel(&app, u, v), 0xff0000);
    eval(&mut app, "document.title='New'");
    same(&mut app, "document.querySelector('title').textContent", "New");
    eval(&mut app, "var old=document.querySelector('title');old.parentNode.removeChild(old);document.title='First'");
    same(&mut app, "[document.documentElement.firstChild.localName,document.documentElement.firstChild.namespaceURI,document.title]", "title,http://www.w3.org/2000/svg,First");
}

/// The same file as a picture runs, loads and opens nothing. A test of the
/// drawings compares that. As a page it does all of it.
#[test]
fn svg_file_as_a_page_runs_and_loads_what_it_names() {
    let files = Files::new("modes");
    files.write("other.ppm", "P3\n1 1\n255\n0 0 255\n");
    files.write("other.css", ".box{background:#ff0000}");
    let mut app = open(&files, "active.svg", "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'><script>document.title='ran'</script>
<foreignObject width='40' height='20'><div xmlns='http://www.w3.org/1999/xhtml' onclick=\"document.title='clicked'\" style='position:relative;height:20px'>
<script>window.inner=document.querySelectorAll('img').length</script><link rel='stylesheet' href='other.css'/><img src='other.ppm' width='10' height='20' style='position:absolute;left:0' alt=''/>
<div class='box' style='position:absolute;left:10px;width:10px;height:20px'/><a href='other.html' id='link' style='position:absolute;left:30px;width:10px;height:20px;background:#00ff00'/></div></foreignObject></svg>");
    let end = Instant::now() + Duration::from_secs(20);
    while pixel(&app, 5, 10) != 0x0000ff {
        assert!(Instant::now() < end, "{:?} {}", app.events, app.status);
        if !app.poll_load() { std::thread::sleep(Duration::from_millis(1)); }
    }
    assert_eq!([15, 25, 35].map(|x| pixel(&app, x, 10)), [0xff0000, 0xffffff, 0x00ff00]);
    same(&mut app, "[document.title,inner,document.getElementById('link') instanceof HTMLAnchorElement]", "ran,0,true");
    assert!(app.page.link_at(35, 10).is_some_and(|address| address.ends_with("other.html")));
    eval(&mut app, "document.querySelector('.box').dispatchEvent(new Event('click',{bubbles:true}))");
    same(&mut app, "document.title", "clicked");
}

#[test]
fn svg_file_with_a_size_keeps_it() {
    let files = Files::new("size");
    let app = open(&files, "size.svg", "<svg xmlns='http://www.w3.org/2000/svg' width='60' height='40'><rect width='100%' height='100%' fill='#ff0000'/></svg>");
    assert_eq!([pixel(&app, 0, 0), pixel(&app, 59, 39), pixel(&app, 60, 20), pixel(&app, 20, 40)], [0xff0000, 0xff0000, 0xffffff, 0xffffff]);
}

/// Opens a file in a window with its own page worker.
fn window(path: &std::path::Path, action: impl FnOnce(&mut App)) {
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let id = session.window_ids().next().unwrap();
    session.with_active(id, |app| {
        app.resize(400, 300);
        let loaded = crate::loader::local_with_scripts(&crate::navigation::explicit(path).unwrap(), true).unwrap();
        assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
        until(app, "the first frame", |app| app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
        action(app);
    }).unwrap();
}
fn until(app: &mut App, what: &str, ready: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ready(app) {
        assert!(Instant::now() < end, "Waiting for {what}: {:?} {}", app.native_page_frame().map(|frame| frame.title.clone()), app.status);
        if !(app.poll_load() | app.poll_native_page() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
    }
}

#[test]
fn svg_file_events_run_its_scripts_in_a_window() {
    let files = Files::new("events");
    let path = files.write("events.svg", "<svg xmlns='http://www.w3.org/2000/svg' width='100' height='100'><title>ready</title><rect id='box' width='100' height='100' fill='#00ff00'/>
<script>var log=[];['mousedown','mouseup','click'].forEach(function(type){document.getElementById('box').addEventListener(type,function(e){log.push(e.type+':'+e.target.id);document.title=log.join(' ')})})</script></svg>");
    window(&path, |app| {
        until(app, "the title", |app| app.native_page_frame().is_some_and(|frame| frame.title == "ready"));
        let top = app.content_top();
        app.pointer_down(20, top + 20, false);
        app.pointer_up(20, top + 20);
        until(app, "the events", |app| app.native_input_frame().is_some_and(|frame| frame.title == "mousedown:box mouseup:box click:box"));
    });
}

#[test]
fn svg_file_runs_scripts_from_other_files_in_order() {
    let files = Files::new("external");
    files.write("one.js", "order.push('one',document.getElementById('after')===null)");
    files.write("two.js", "order.push('two')");
    files.write("style.css", "rect{fill:#ff0000}");
    let mut app = open(&files, "scripts.svg", "<svg xmlns='http://www.w3.org/2000/svg' xmlns:x='http://www.w3.org/1999/xlink' xmlns:h='http://www.w3.org/1999/xhtml' width='50' height='50'>
<h:link rel='stylesheet' href='style.css'/><script>var order=[];function note(e){order.push(e.type+':'+e.target.id)}
document.addEventListener('load',note,true);document.addEventListener('error',note,true)</script>
<script id='a' href='one.js' x:href='two.js' async='async'>order.push('never')</script><script id='b' x:href='two.js'/><script>order.push('last')</script><rect id='after' width='50' height='50'/></svg>");
    same(&mut app, "order", "one,true,load:a,two,load:b,last");
    assert_eq!(pixel(&app, 25, 25), 0xff0000);
}

#[test]
fn links_of_an_svg_file_open_the_next_page() {
    let files = Files::new("links");
    files.write("next.xhtml", &format!("<html xmlns='{XHTML}'><head><title>Next page</title></head><body><p>here</p></body></html>"));
    let mut app = open(&files, "map.svg", &DRAWING.replace("viewBox='0 0 40 30'", "width='40' height='30'"));
    let top = app.content_top();
    // Outside of the link nothing happens.
    app.pointer_down(30, top + 20, false);
    app.pointer_up(30, top + 20);
    assert!(!app.is_loading() && app.document.title == "Map");
    app.pointer_down(5, top + 5, false);
    app.pointer_up(5, top + 5);
    let end = Instant::now() + Duration::from_secs(20);
    while app.document.title != "Next page" {
        assert!(Instant::now() < end, "{} {}", app.document.title, app.status);
        if !app.poll_load() { std::thread::sleep(Duration::from_millis(1)); }
    }
    assert_eq!(app.document.content_type, "application/xhtml+xml");
}
