//! Pages with SVG files on local test servers, as the App shows them.
use super::*;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const ICONS: &str = r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" fill="#aaaaaa">
<style>.brand{fill:#00ff00}.tinted{fill:var(--tint,#0000ff)}#late rect{fill:#ff00ff}.quiet{pointer-events:none}</style>
<script>document.title='run'</script>
<linearGradient id="fade"><stop stop-color="#123456"/></linearGradient>
<linearGradient id="faded" xlink:href="#fade"/>
<clipPath id="none"><rect width="0" height="0"/></clipPath>
<symbol id="plain" viewBox="0 0 10 10"><rect width="10" height="10"/></symbol>
<symbol id="current" viewBox="0 0 10 10"><rect width="10" height="10" fill="currentColor"/></symbol>
<symbol id="class" viewBox="0 0 10 10"><rect class="brand" width="10" height="10"/></symbol>
<symbol id="tinted" viewBox="0 0 10 10"><g><rect class="tinted" width="10" height="10"/></g></symbol>
<symbol id="gradient" viewBox="0 0 10 10"><rect fill="url( '#faded' )" width="10" height="10"/></symbol>
<symbol id="late" viewBox="0 0 10 10"><rect width="10" height="10" style="stroke:none"/></symbol>
<symbol id="inner" viewBox="0 0 10 10"><use href="#plain" fill="#ff8000"/></symbol>
<symbol id="clipped" viewBox="0 0 10 10"><rect clip-path="url(#none)" width="10" height="10"/></symbol>
<symbol id="loop" viewBox="0 0 10 10"><use href="#loop"/></symbol>
<symbol id="ping" viewBox="0 0 10 10"><use href="#pong"/></symbol><symbol id="pong" viewBox="0 0 10 10"><use href="#ping"/></symbol>
<symbol id="ring" viewBox="0 0 10 10"><rect width="10" height="10" fill="#00aa00"/><use href="#ring"/></symbol>
<h:div xmlns:h="http://www.w3.org/1999/xhtml" id="html">text</h:div>
<symbol id="outside" viewBox="0 0 10 10"><use href="/other.svg#shape"/><image href="/picture.png" width="10" height="10"/></symbol>
<rect id="shape" width="20" height="20"/><rect id="wide" width="5vw" height="20" fill="#ff0000"/>
<g id="quiet" class="quiet"><rect width="20" height="20"/></g></svg>"##;
const OTHER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect id="shape" width="20" height="20" fill="#00ffff"/></svg>"##;

type Pages = HashMap<&'static str, String>;

struct Site {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Site {
    fn new(pages: impl FnOnce(SocketAddr) -> Pages) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let pages = Arc::new(pages(address));
        let stopped = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let (stop, seen, held) = (stopped.clone(), requests.clone(), gate.clone());
        let worker = std::thread::spawn(move || {
            let mut children = Vec::new();
            for stream in listener.incoming() {
                if stop.load(Ordering::Relaxed) { break; }
                let Ok(mut stream) = stream else { break };
                let (seen, held, pages) = (seen.clone(), held.clone(), pages.clone());
                children.push(std::thread::spawn(move || {
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let (mut request, mut byte) = (Vec::new(), [0u8; 1]);
                    while !request.ends_with(b"\r\n\r\n") {
                        if stream.read_exact(&mut byte).is_err() { return; }
                        request.push(byte[0]);
                    }
                    let path = String::from_utf8_lossy(&request).split_ascii_whitespace().nth(1).unwrap_or("").split('?').next().unwrap().to_owned();
                    seen.lock().unwrap().push(path.clone());
                    if path.starts_with("/held") {
                        let _ = held.1.wait_timeout_while(held.0.lock().unwrap(), Duration::from_secs(8), |open| !*open).unwrap();
                    }
                    let (mut status, mut mime, mut more) = ("200 OK", "image/svg+xml; charset=utf-8", String::new());
                    let body = match path.as_str() {
                        "/icons.svg" | "/held.svg" | "/folder/icons.svg" => ICONS.to_owned(),
                        "/other.svg" => OTHER.to_owned(),
                        "/moved.ppm" => { status = "302 Found"; more = "Location: /red.ppm\r\n".into(); String::new() }
                        "/moved.svg" => { status = "302 Found"; more = "Location: /icons.svg\r\n".into(); String::new() }
                        "/away.svg" => {
                            status = "302 Found";
                            more = format!("Location: http://localhost:{}/icons.svg\r\n", address.port());
                            String::new()
                        }
                        "/text.svg" => { mime = "text/plain"; ICONS.to_owned() }
                        "/page.svg" => { mime = "text/html"; ICONS.to_owned() }
                        "/broken.svg" => "<svg><g></svg>".to_owned(),
                        _ => match pages.get(path.as_str()) {
                            Some(page) => {
                                if !path.ends_with(".svg") { mime = if path.ends_with(".css") { "text/css" } else if path.ends_with(".ppm") { "image/x-portable-pixmap" } else { "text/html; charset=utf-8" }; }
                                if path == "/open.ppm" { more = "Access-Control-Allow-Origin: *\r\n".into(); }
                                if path == "/strict" { more = "Content-Security-Policy: img-src 'none'\r\n".into(); }
                                if path == "/sandbox" { more = "Content-Security-Policy: sandbox allow-scripts\r\n".into(); }
                                page.clone()
                            }
                            None => { status = "404 Not Found"; ICONS.to_owned() }
                        },
                    };
                    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n{more}\r\n", body.len());
                    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes()));
                }));
            }
            for child in children { child.join().unwrap(); }
        });
        Self { address, stopped, requests, gate, worker: Some(worker) }
    }
    fn count(&self, path: &str) -> usize {
        self.requests.lock().unwrap().iter().filter(|request| request.as_str() == path).count()
    }
    fn release(&self) {
        *self.gate.0.lock().unwrap() = true;
        self.gate.1.notify_all();
    }
    fn open(&self, app: &mut App, path: &str, scripts: bool) {
        app.resize(640, 480);
        app.scripts_enabled = scripts;
        app.images_enabled = true;
        let location = navigation::address(&format!("http://{}{path}", self.address), &Location::home()).unwrap();
        app.navigate_location(location, true);
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.release();
        self.stopped.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        self.worker.take().unwrap().join().unwrap();
    }
}

/// One turn of the window: responses, then due timers.
fn turn(app: &mut App) {
    app.poll_load();
    if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
}

/// The limit only ends a run that hangs. Hundreds of requests take seconds
/// when other programs keep the computer busy.
fn wait(app: &mut App, what: &str, condition: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(40);
    while !condition(app) {
        assert!(Instant::now() < deadline, "{what}: {:?} {} {:?}", colors(app, 1), app.document.title, app.events.iter().rev().take(9).collect::<Vec<_>>());
        turn(app);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn poll(app: &mut App, time: u64) {
    let deadline = Instant::now() + Duration::from_millis(time);
    while Instant::now() < deadline {
        turn(app);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Run with a page that a document thread owns, as in the browser window.
fn in_window(run: impl FnOnce(&mut App)) {
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, run).unwrap();
}

/// The colors at the center of 20 pixel squares, ten in a row.
fn colors(app: &App, count: usize) -> Vec<u32> {
    let frame = app.native_page_frame();
    let own;
    let (canvas, top) = match frame {
        Some(frame) => (&frame.canvas, app.content_top() - frame.scroll),
        None => { own = app.draw(); (&own, app.content_top() - app.scroll) }
    };
    (0..count).map(|at| {
        let (x, y) = (at % 10 * 20 + 10, (at / 10 * 20 + 10) as i32 + top);
        canvas.pixels[y as usize * canvas.width + x] & 0xffffff
    }).collect()
}

const HEAD: &str = "<!doctype html><style>body{margin:0;background:white}svg.icon{position:absolute;width:20px;height:20px}</style>";

fn page(head: &str, uses: &[&str]) -> String {
    let icons: String = uses.iter().enumerate().map(|(at, content)|
        format!("<svg class=icon style='left:{}px;top:{}px'>{content}</svg>", at % 10 * 20, at / 10 * 20)).collect();
    format!("{HEAD}{head}<body>{icons}</body>")
}

fn loaded(app: &App) -> bool {
    !app.is_loading() && (!app.native_page_active() || app.native_page_frame().is_some_and(|frame| frame.ready == Some("complete")))
}

const WHITE: u32 = 0xffffff;

const DRAWN: [(&str, u32); 21] = [
    ("<use href='/icons.svg#ring'/>", 0x00aa00),
    ("<use href='/icons.svg#plain'/>", 0x000000),
    ("<use xlink:href='/icons.svg#plain' fill='red'/>", 0xff0000),
    ("<use href='icons.svg#current' style='color:#102030'/>", 0x102030),
    ("<use href='/icons.svg#class' fill='red'/>", 0x00ff00),
    ("<use href='/icons.svg#tinted'/>", 0x0000ff),
    ("<use href='/icons.svg#tinted' style='--tint:#334455'/>", 0x334455),
    ("<g style='--dark:#554433'><use href='/icons.svg#tinted' style='--tint:var(--dark)'/></g>", 0x554433),
    ("<use href='/icons.svg#gradient'/>", 0x123456),
    ("<linearGradient id='fade'><stop stop-color='#ff0000'/></linearGradient><use href='/icons.svg#plain' fill='url(#fade)'/>", 0xff0000),
    ("<use href='/icons.svg#late' class='red'/>", 0xff00ff),
    ("<use href='/icons.svg#inner' fill='blue'/>", 0xff8000),
    ("<use href='/icons.svg#shape' class='red'/>", 0xff0000),
    ("<use href='/other.svg#shape'/>", 0x00ffff),
    ("<use href='/other.svg'/>", 0x00ffff),
    ("<use href='/moved.svg#class'/>", 0x00ff00),
    ("<use href='/icons.svg#plain' xlink:href='#missing' fill='#010203'/>", 0x010203),
    ("<symbol id='wrap' viewBox='0 0 10 10'><use href='/icons.svg#class'/></symbol><use href='#wrap'/>", 0x00ff00),
    ("<use href='/icons.svg#wide'/>", 0xff0000),
    ("<rect id='own' width='20' height='20' fill='#0a0b0c'/><rect width='20' height='20' fill='white'/><use href='/page#own'/>", 0x0a0b0c),
    ("<use href='/icons.svg#plain' x='-100'/><use href='/icons.svg#plain' width='10' height='40' x='5' y='-5' fill='lime'/>", 0x00ff00),
];

const NOTHING: [&str; 13] = [
    "<use href='/icons.svg#ping'/>",
    "<use href='/icons.svg#html'/>",
    "<use href='/icons.svg#missing'/>",
    "<use href='/icons.svg#clipped'/>",
    "<use href='/icons.svg#loop'/>",
    "<use href='/icons.svg#outside'/>",
    "<use href='/none.svg#plain'/>",
    "<use href='/text.svg#plain'/>",
    "<use href='/page.svg#plain'/>",
    "<use href='/broken.svg#plain'/>",
    "<use href='/away.svg#plain'/>",
    "<rect id='here' width='20' height='20'/><rect width='20' height='20' fill='white'/><use href='/none.svg#x' xlink:href='#here'/>",
    "<use href='data:image/svg+xml,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22%3E%3Crect id=%22a%22 width=%2220%22 height=%2220%22/%3E%3C/svg%3E#a'/>",
];

#[test]
fn svg_files_are_drawn_by_the_use_elements_of_a_page() {
    let uses: Vec<&str> = DRAWN.iter().map(|(content, _)| *content).chain(NOTHING).collect();
    let expected: Vec<u32> = DRAWN.iter().map(|(_, color)| *color).chain(NOTHING.map(|_| WHITE)).collect();
    let site = Site::new(|_| HashMap::from([("/page", page("<style>.red{fill:red}rect.brand,symbol rect{fill:#777777}</style>", &uses))]));
    let check = |app: &mut App, scripts: bool| {
        site.open(app, "/page", scripts);
        wait(app, "load", |app| site.count("/icons.svg") > 0 && loaded(app));
        poll(app, 100);
        let found = colors(app, uses.len());
        let wrong: Vec<String> = uses.iter().zip(found.iter().zip(&expected)).filter(|(_, (found, right))| found != right)
            .map(|(content, (found, right))| format!("{found:06x}, not {right:06x}: {content}")).collect();
        assert!(wrong.is_empty(), "scripts {scripts}: {}\n{}\n{:?}", wrong.len(), wrong.join("\n"), app.events);
    };
    check(&mut App::new(), false);
    // The redirected request adds one.
    assert_eq!(["/icons.svg", "/other.svg", "/moved.svg", "/away.svg"].map(|path| site.count(path)), [2, 1, 1, 1]);
    assert_eq!(site.count("/picture.png"), 0);
    in_window(|app| check(app, true));
    assert_eq!(["/icons.svg", "/other.svg", "/moved.svg", "/away.svg"].map(|path| site.count(path)), [4, 2, 2, 2]);
}

#[test]
fn svg_files_of_other_sites_and_against_the_rules_are_never_requested() {
    let foreign = Site::new(|_| HashMap::new());
    let icon = "<use href='/icons.svg#plain'/>";
    let other = format!("<use href='http://{}/icons.svg#plain'/>", foreign.address);
    let site = Site::new(|own| HashMap::from([
        ("/foreign", page("", &[&other])),
        ("/name", page("", &[&format!("<use href='http://localhost:{}/icons.svg#plain'/>", own.port())])),
        ("/strict", page("", &[icon])),
        ("/sandbox", page("", &[icon])),
        ("/meta", page("<meta http-equiv='Content-Security-Policy' content=\"img-src 'none'\">", &[icon])),
        ("/base", page(&format!("<base href='http://{}/'>", foreign.address), &["<use href='icons.svg#plain'/>"])),
        ("/plain", page("", &[icon])),
    ]));
    for path in ["/foreign", "/name", "/strict", "/sandbox", "/meta", "/base", "/plain"] {
        for scripts in [false, true] {
            in_window(|app| {
                site.open(app, path, scripts);
                if path == "/plain" { app.images_enabled = false; }
                wait(app, path, |app| site.count(path) > 0 && !app.is_loading());
                poll(app, 60);
                assert_eq!(colors(app, 1), [WHITE], "{path}");
            });
        }
        assert_eq!((site.count("/icons.svg"), foreign.count("/icons.svg")), (0, 0), "{path}");
    }
}

#[test]
fn svg_file_addresses_follow_the_base_of_the_page() {
    let site = Site::new(|_| HashMap::from([("/page", page("<base href='/folder/deep/page'>", &[
        "<use href='../icons.svg#class'/>",
        "<linearGradient id='here'><stop stop-color='#ff0000'/></linearGradient><rect width='20' height='20' fill='url(#here)'/>",
        "<rect width='20' height='20' style='fill:url(\"#here\")'/>",
        "<symbol id='local'><rect width='20' height='20' fill='#0000ff'/></symbol><use href='#local'/>",
    ]))]));
    let mut app = App::new();
    site.open(&mut app, "/page", false);
    wait(&mut app, "load", |app| site.count("/folder/icons.svg") > 0 && !app.is_loading());
    assert_eq!(colors(&app, 4), [0x00ff00, 0xff0000, 0xff0000, 0x0000ff]);
}

#[test]
fn svg_files_hold_the_load_event_and_late_ones_stay_away() {
    let script = "<script>onload=function(){document.title='loaded'};function swap(){document.getElementById('a').setAttribute('href','/icons.svg#class')}</script>";
    let held = "<use id=a href='/held.svg#plain'/>";
    let site = Site::new(|_| HashMap::from([
        ("/wait", page(script, &[held])),
        ("/swap", page(&format!("{script}<script>addEventListener('DOMContentLoaded',function(){{setTimeout(swap,150)}})</script>"), &[held])),
        ("/next", page("", &["<rect width='20' height='20' fill='#0000ff'/>"])),
    ]));
    in_window(|app| {
        // A replaced address is abandoned, and does not hold the event.
        site.open(app, "/swap", true);
        wait(app, "replacement", |app| site.count("/icons.svg") == 1 && app.document.title == "loaded" && colors(app, 1) == [0x00ff00]);
        assert_eq!(site.count("/held.svg"), 1);
        site.release();
        poll(app, 150);
        assert_eq!(colors(app, 1), [0x00ff00]);
    });
    *site.gate.0.lock().unwrap() = false;
    in_window(|app| {
        site.open(app, "/wait", true);
        wait(app, "request", |app| site.count("/held.svg") == 2 && app.native_page_frame().is_some_and(|frame| frame.ready == Some("interactive")));
        poll(app, 100);
        assert_eq!((app.document.title.as_str(), colors(app, 1)), ("", vec![WHITE]));
        site.release();
        wait(app, "load event", |app| app.document.title == "loaded" && colors(app, 1) == [0]);
    });
    *site.gate.0.lock().unwrap() = false;
    in_window(|app| {
        // Leaving the page abandons the request.
        site.open(app, "/wait", true);
        wait(app, "request", |_| site.count("/held.svg") == 3);
        site.open(app, "/next", true);
        wait(app, "next page", |app| loaded(app) && colors(app, 1) == [0x0000ff]);
        site.release();
        poll(app, 150);
        assert_eq!(colors(app, 1), [0x0000ff]);
    });
}

#[test]
fn svg_files_belong_to_their_use_element_for_the_pointer() {
    let site = Site::new(|_| HashMap::from([("/page", page("", &[
        "<use id='first' href='/icons.svg#plain'/>",
        "<g id='group'><use id='second' href='/icons.svg#quiet'/></g>",
        "<use id='third' href='/icons.svg#quiet' style='pointer-events:auto'/>",
    ]))]));
    let mut app = App::new();
    site.open(&mut app, "/page", false);
    wait(&mut app, "load", |app| site.count("/icons.svg") > 0 && !app.is_loading());
    let hit = |x| app.page.element_node_at(x, 10).and_then(|node| app.document.attr(node, "id"));
    assert_eq!([hit(10), hit(30), hit(50)], [Some("first"), None, None]);
}

#[test]
fn svg_files_kept_from_before_obey_newer_rules_and_stopped_ones_stay_stopped() {
    let site = Site::new(|_| HashMap::from([("/page", page("", &["<use href='/icons.svg#plain'/>"]))]));
    let mut app = App::new();
    site.open(&mut app, "/page", false);
    wait(&mut app, "load", |app| site.count("/icons.svg") > 0 && !app.is_loading());
    let written = || vec![Wanted::Elements { address: "/icons.svg".into(), sheet: None }];
    // An unused file stays, and is drawn again without a request.
    for _ in 0..300 {
        assert!(app.sync_svg_resources(Vec::new()) && app.svg_sprites.available().is_empty());
        assert!(app.sync_svg_resources(written()) && app.svg_sprites.available().len() == 1);
    }
    assert!(app.sync_svg_resources(Vec::new()));
    app.document_policy.add_meta("img-src 'none'", 1);
    assert!(app.sync_svg_resources(written()) && app.svg_sprites.available().is_empty());
    assert_eq!(site.count("/icons.svg"), 1);

    let mut app = App::new();
    site.open(&mut app, "/page", false);
    wait(&mut app, "load", |app| site.count("/icons.svg") == 2 && !app.is_loading());
    app.sync_svg_resources(vec![Wanted::Elements { address: "/held.svg".into(), sheet: None }]);
    wait(&mut app, "request", |_| site.count("/held.svg") == 1);
    assert!(app.is_loading());
    app.cancel_background_requests();
    assert!(!app.is_loading());
    site.release();
    poll(&mut app, 100);
    assert!(!app.sync_svg_resources(vec![Wanted::Elements { address: "/held.svg".into(), sheet: None }]) && app.svg_sprites.available().is_empty());
    assert_eq!(site.count("/held.svg"), 1);
}

#[test]
fn svg_references_follow_attribute_and_source_changes() {
    let script = "<script>onload=function(){\
        document.getElementById('both').removeAttribute('href');\
        document.getElementById('source').setAttribute('fill','#0000ff');\
        document.getElementById('gone').removeAttribute('id');\
        document.title='changed'}</script>";
    let site = Site::new(|_| HashMap::from([("/page", page(script, &[
        "<use id='both' href='/icons.svg#class' xlink:href='/icons.svg#current' style='color:#102030'/>",
        "<symbol id='shared'><rect id='source' width='20' height='20' fill='#ff0000'/></symbol><use href='#shared'/>",
        "<use href='#shared'/>",
        "<symbol id='gone'><rect width='20' height='20'/></symbol><use href='#gone'/>",
    ]))]));
    in_window(|app| {
        site.open(app, "/page", true);
        wait(app, "changes", |app| app.document.title == "changed" && colors(app, 4) == [0x102030, 0x0000ff, 0x0000ff, WHITE]);
    });
    assert_eq!(site.count("/icons.svg"), 1);
}

const PICTURES: [(&str, u32); 14] = [
    ("<image href='/red.ppm' width='20' height='20'/>", 0xff0000),
    ("<image xlink:href='red.ppm' width='20' height='20'/>", 0xff0000),
    ("<image href='/two.ppm' x='-5' width='20' height='20' preserveAspectRatio='none' image-rendering='pixelated'/>", 0x0000ff),
    ("<image href='/two.ppm' width='20' height='20' image-rendering='pixelated' preserveAspectRatio='xMidYMin meet'/>", WHITE),
    ("<image href='/large.ppm'/>", 0x00ff00),
    ("<image href='/moved.ppm' width='20' height='20'/>", 0xff0000),
    ("<g fill='red'><image href='/plain.svg' width='20' height='20'/></g>", 0x000000),
    ("<image href='/plain.svg#part' width='20' height='20' style='fill:red'/>", 0x000000),
    ("<symbol id='framed'><image href='/red.ppm' width='20' height='20'/></symbol><use href='#framed'/>", 0xff0000),
    ("<filter id='painted' x='0' y='0' width='1' height='1'><feImage href='/red.ppm' preserveAspectRatio='none'/></filter><rect width='20' height='20' filter='url(#painted)'/>", 0xff0000),
    ("<clipPath id='corner'><rect width='5' height='5'/></clipPath><image href='/red.ppm' width='20' height='20' clip-path='url(#corner)'/>", WHITE),
    ("<image href='/none.ppm' width='20' height='20'/>", WHITE),
    ("<image href='/pictures' width='20' height='20'/>", WHITE),
    ("<rect id='shape' width='20' height='20'/><rect width='20' height='20' fill='white'/><image href='#shape' width='20' height='20'/><image href='' width='20' height='20'/>", WHITE),
];

fn pictures() -> Pages {
    HashMap::from([
        ("/red.ppm", "P3 1 1 255 255 0 0\n".to_owned()),
        ("/open.ppm", "P3 1 1 255 255 0 0\n".to_owned()),
        ("/two.ppm", "P3 2 1 255 255 0 0 0 0 255\n".to_owned()),
        ("/large.ppm", format!("P3 20 20 255 {}\n", "0 255 0 ".repeat(400))),
        ("/plain.svg", "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/><rect id='part' width='1' height='1' fill='lime'/></svg>".to_owned()),
    ])
}

#[test]
fn svg_pictures_are_drawn_from_files() {
    let uses: Vec<&str> = PICTURES.iter().map(|(content, _)| *content).collect();
    let site = Site::new(|_| { let mut pages = pictures(); pages.insert("/pictures", page("", &uses)); pages });
    let check = |app: &mut App, scripts: bool| {
        site.open(app, "/pictures", scripts);
        wait(app, "load", |app| site.count("/red.ppm") > 0 && loaded(app));
        poll(app, 100);
        let wrong: Vec<String> = PICTURES.iter().zip(colors(app, uses.len())).filter(|((_, right), found)| found != right)
            .map(|((content, right), found)| format!("{found:06x}, not {right:06x}: {content}")).collect();
        assert!(wrong.is_empty(), "scripts {scripts}: {}\n{}\n{:?}", wrong.len(), wrong.join("\n"), app.events);
    };
    check(&mut App::new(), false);
    // The redirected request adds one.
    assert_eq!(["/red.ppm", "/two.ppm", "/plain.svg"].map(|path| site.count(path)), [2, 1, 1]);
    in_window(|app| check(app, true));
}

#[test]
fn svg_pictures_follow_the_image_rules_of_the_page() {
    let foreign = Site::new(|_| pictures());
    let away = format!("<image href='http://localhost:{}/open.ppm' width='20' height='20'/>", foreign.address.port());
    // The other site does not offer this one to every page.
    let closed = away.replace("open", "red");
    let marked = away.replace("<image", "<image crossorigin");
    let near = "<image href='/red.ppm' width='20' height='20'/>";
    let named = format!("<meta http-equiv='Content-Security-Policy' content='img-src http://localhost:{}'>", foreign.address.port());
    let site = Site::new(|_| {
        let mut pages = pictures();
        pages.extend([("/away", page("", &[&away])), ("/marked", page(&named, &[&marked])), ("/strict", page("", &[near])),
            ("/other", page(&named, &[near])), ("/off", page("", &[near])), ("/named", page(&named, &[&away])), ("/closed", page(&named, &[&closed])), ("/sandbox", page("", &[near]))]);
        pages
    });
    let requests = || ["/red.ppm", "/open.ppm"].iter().map(|path| site.count(path) + foreign.count(path)).sum::<usize>();
    for (path, color, sent) in [("/away", WHITE, 0), ("/marked", 0xff0000, 1), ("/strict", WHITE, 0), ("/other", WHITE, 0), ("/off", WHITE, 0),
        ("/closed", WHITE, 1), ("/named", 0xff0000, 1), ("/sandbox", 0xff0000, 1)] {
        let before = requests();
        in_window(|app| {
            site.open(app, path, false);
            app.images_enabled = path != "/off";
            wait(app, path, |app| site.count(path) > 0 && !app.is_loading());
            poll(app, 60);
            assert_eq!(colors(app, 1), [color], "{path}: {:?}", app.events);
        });
        assert_eq!(requests() - before, sent, "{path}");
    }
}

#[test]
fn svg_pictures_of_local_pages_come_from_local_files() {
    let folder = std::env::temp_dir().join(format!("chezcat-svg-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("red.ppm"), "P3 1 1 255 255 0 0\n").unwrap();
    std::fs::write(folder.join("icons.svg"), ICONS).unwrap();
    std::fs::write(folder.join("page.html"), page("", &["<image href='red.ppm' width='20' height='20'/>", "<use href='icons.svg#class'/>"])).unwrap();
    let mut app = App::new();
    app.resize(640, 480);
    app.scripts_enabled = false;
    app.open_address(&folder.join("page.html").display().to_string());
    wait(&mut app, "local page", |app| !app.is_loading() && colors(app, 1) == [0xff0000]);
    // Files of a local page have no common site.
    assert_eq!(colors(&app, 2), [0xff0000, WHITE]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[path = "app_svg_references_tests.rs"]
mod references;

#[path = "app_compressed_drawing_tests.rs"]
mod compressed;
