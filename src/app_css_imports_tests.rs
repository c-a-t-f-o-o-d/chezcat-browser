//! Pages whose sheets import others, from a server and from files.
use super::*;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

#[path = "app_css_links_tests.rs"]
mod links;
#[path = "app_css_names_tests.rs"]
mod names;
#[path = "app_control_states_tests.rs"]
mod controls;

/// The status and headers of a file and its bytes.
type Answer = (String, Vec<u8>);

struct Server {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn new(answer: impl Fn(&str, u16) -> Option<Answer> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (stopped, requests) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
        let (stop, seen, answer) = (stopped.clone(), requests.clone(), Arc::new(answer));
        let worker = std::thread::spawn(move || for stream in listener.incoming() {
            if stop.load(Ordering::Relaxed) { break; }
            let Ok(mut stream) = stream else { break };
            let (seen, answer) = (seen.clone(), answer.clone());
            std::thread::spawn(move || {
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let (mut request, mut byte) = (Vec::new(), [0u8; 1]);
                while !request.ends_with(b"\r\n\r\n") {
                    if request.len() > 32768 || stream.read_exact(&mut byte).is_err() { return; }
                    request.push(byte[0]);
                }
                let request = String::from_utf8_lossy(&request);
                let path = request.split_ascii_whitespace().nth(1).unwrap_or("");
                seen.lock().unwrap().push(path.to_owned());
                let (head, body) = answer(path, address.port()).unwrap_or_else(|| ("404 Not Found\r\nContent-Type: text/css".into(), b"#a{width:999px}".to_vec()));
                let _ = stream.write_all(format!("HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = stream.write_all(&body);
            });
        });
        Self { address, stopped, requests, worker: Some(worker) }
    }
    fn count(&self, path: &str) -> usize { self.requests.lock().unwrap().iter().filter(|seen| *seen == path).count() }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.address);
        if let Some(worker) = self.worker.take() { worker.join().unwrap(); }
    }
}

fn css(text: &str) -> Option<Answer> { Some(("200 OK\r\nContent-Type: text/css".into(), text.as_bytes().to_vec())) }
fn html(headers: &str, text: &str) -> Option<Answer> { Some((format!("200 OK\r\nContent-Type: text/html{headers}"), text.as_bytes().to_vec())) }

/// Boxes from a to h, and a script that puts their widths into the title.
const BOXES: &str = "<div id=a class=x>x</div><div id=b>x</div><div id=c>x</div><div id=d>x</div><div id=e>x</div><div id=f>x</div><div id=g>x</div><div id=h>x</div>";
const WIDTHS: &str = "<script>window.onload=function(){var out='widths';for(var id of 'abcdefgh')out+=' '+document.getElementById(id).offsetWidth;document.title=out;}</script>";

/// Runs the same steps in a window that keeps its page and in one whose page
/// has a thread of its own.
fn in_both(mut run: impl FnMut(&mut App)) {
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, &mut run).unwrap();
}

fn title(app: &mut App, start: impl Fn(&mut App)) -> String {
    app.scripts_enabled = true;
    app.resize(640, 480);
    start(app);
    wait(app, |app| app.document.title.starts_with("widths"));
    app.document.title.clone()
}

fn wait(app: &mut App, condition: impl Fn(&App) -> bool) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !condition(app) {
        assert!(Instant::now() < limit, "{} {} {} {:?}", app.document.title, app.status, app.scripting.as_ref().map(|page| page.report()).unwrap_or_default(), app.events);
        app.poll_load();
        if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn at(server: &Server, path: &str) -> Location { navigation::address(&format!("http://{}{path}", server.address), &Location::home()).unwrap() }

fn site(path: &str, port: u16) -> Option<Answer> {
    match path {
        "/page" => html("", &format!("<!doctype html><html><head><title>-</title><link rel=stylesheet href=/css/main.css></head><body>{BOXES}{WIDTHS}</body></html>")),
        "/css/main.css" => css(&format!("@charset \"utf-8\";@layer low;@import 'a/one.css';@import url(missing.css);@import 'text.txt';@import url('print.css') print;@import 'wide.css' (min-width:9999px);
            @import 'layer.css' layer(high);@import 'layer.css' layer(low);@import '/redirect.css';@import url(http://localhost:{port}/foreign.css);#a{{width:11px}}@import 'late.css';")),
        // Weaker than the rule of the main sheet, but with a stronger selector for b.
        "/css/a/one.css" => css("@import '../../b/two.css';@import '../main.css';@import 'one.css';#a{width:22px}body #b{width:22px}#c{width:22px;background-image:url(pic.ppm)}"),
        "/b/two.css" => css("#b{width:33px}#c{width:33px}#d{width:33px}"),
        "/css/text.txt" => Some(("200 OK\r\nContent-Type: text/plain".into(), b"#d{width:99px}".to_vec())),
        "/css/wide.css" => css("#d{width:98px}"),
        "/css/print.css" | "/css/late.css" => css("#d{width:97px}"),
        // Both layers are weaker than rules outside of them.
        "/css/layer.css" => css("#a{width:1px}#e{width:44px}"),
        "/redirect.css" => Some(("302 Found\r\nLocation: /far/away.css".into(), Vec::new())),
        "/far/away.css" => css("@import 'near.css';#f{width:55px;background-image:url(far.ppm)}"),
        "/far/near.css" => css("#g{width:66px}"),
        "/foreign.css" => css("#h{width:77px}"),
        "/css/a/pic.ppm" | "/far/far.ppm" => Some(("200 OK\r\nContent-Type: image/x-portable-pixmap".into(), b"P6\n1 1\n255\n\x64\0\0".to_vec())),
        _ => None,
    }
}

#[test]
fn imports_of_a_linked_sheet_count_in_their_places() {
    in_both(|app| {
        let server = Server::new(site);
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 11 22 22 33 44 55 66 77", "{:?}", app.events);
        wait(app, |_| server.count("/css/a/pic.ppm") + server.count("/far/far.ppm") == 2);
        for (path, times) in [("/css/main.css", 1), ("/css/a/one.css", 1), ("/b/two.css", 1), ("/css/layer.css", 1), ("/css/wide.css", 1), ("/far/near.css", 1), ("/foreign.css", 1), ("/css/missing.css", 1),
            ("/css/print.css", 0), ("/css/late.css", 0), ("/pic.ppm", 0), ("/css/pic.ppm", 0), ("/css/far.ppm", 0)] {
            assert_eq!(server.count(path), times, "{path}: {:?}", server.requests.lock().unwrap());
        }
        // A report leaves out the path.
        let failed: Vec<_> = app.events.iter().filter(|event| event.starts_with("IMPORTED STYLESHEET")).collect();
        assert!(failed.len() == 2 && failed[0].contains("HTTP 404") && failed[1].contains("text/css"), "{failed:?}");
    });
}

#[test]
fn imports_count_on_a_page_without_scripts() {
    let server = Server::new(site);
    let mut app = App::new();
    app.scripts_enabled = false;
    app.resize(640, 480);
    app.navigate_location(at(&server, "/page"), true);
    wait(&mut app, |app| !app.is_loading());
    let width = |id: &str| {
        let node = (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(id)).unwrap();
        app.page.border_rects[node].unwrap().width
    };
    assert_eq!(["a", "b", "c", "d", "e", "f", "g", "h"].map(width), [11, 22, 22, 33, 44, 55, 66, 77], "{:?}", app.events);
    assert_eq!((server.count("/css/print.css"), server.count("/css/a/one.css")), (0, 1));
}

#[test]
fn the_policy_of_a_page_covers_imports() {
    for (policy, expected, asked) in [("style-src 'self'", "widths 10 20 612", (1, 0)), ("style-src 'nonce-ok'", "widths 10 612 612", (0, 0)), ("style-src 'nonce-ok' http://localhost:*", "widths 10 612 30", (0, 1)),
        ("style-src 'none'", "widths 612 612 612", (0, 0)), ("style-src *", "widths 10 20 30", (1, 1))] {
        in_both(|app| {
            let policy = policy.to_owned();
            let server = Server::new(move |path, port| match path {
                "/page" => html(&format!("\r\nContent-Security-Policy: {policy}"), "<!doctype html><html><head><title>-</title><link rel=stylesheet nonce=ok href=/main.css></head><body><div id=a>x</div><div id=b>x</div><div id=c>x</div><script>
                    window.onload=function(){var out='widths';for(var id of 'abc')out+=' '+document.getElementById(id).offsetWidth;document.title=out;}</script></body></html>"),
                "/main.css" => css(&format!("@import 'own.css';@import 'http://localhost:{port}/other.css';#a{{width:10px}}")),
                "/own.css" => css("#b{width:20px}"),
                "/other.css" => css("#c{width:30px}"),
                _ => None,
            });
            let seen = title(app, |app| app.navigate_location(at(&server, "/page"), true));
            assert_eq!(seen, expected, "{:?}", app.events);
            assert_eq!((server.count("/own.css"), server.count("/other.css")), asked);
        });
    }
}

#[test]
fn an_import_falls_back_to_the_encoding_of_its_sheet() {
    in_both(|app| {
        let server = Server::new(|path, _| match path {
            "/page" => html(";charset=utf-8", "<!doctype html><html><head><title>-</title><link rel=stylesheet href=/main.css></head><body><div id=a class=\u{e9}>x</div><div id=b class=\u{e9}>x</div><div id=c class=\u{e9}>x</div><script>
                window.onload=function(){var out='widths';for(var id of 'abc')out+=' '+document.getElementById(id).offsetWidth;document.title=out;}</script></body></html>"),
            "/main.css" => Some(("200 OK\r\nContent-Type: text/css;charset=windows-1252".into(), b"@import 'same.css';@import 'own.css';#a.\xe9{width:10px}".to_vec())),
            "/same.css" => Some(("200 OK\r\nContent-Type: text/css".into(), b"#b.\xe9{width:20px}".to_vec())),
            "/own.css" => Some(("200 OK\r\nContent-Type: text/css;charset=utf-8".into(), "#c.\u{e9}{width:30px}".into())),
            _ => None,
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10 20 30", "{:?}", app.events);
    });
}

#[test]
fn a_link_of_a_script_loads_after_its_imports() {
    in_both(|app| {
        let server = Server::new(|path, _| match path {
            "/page" => html("", "<!doctype html><html><head><title>-</title></head><body><div id=a>x</div><div id=b>x</div><script>
                var link=document.createElement('link');link.rel='stylesheet';link.href='/main.css';
                link.onerror=function(){document.title='widths error';};
                link.onload=function(){document.title='widths '+document.getElementById('a').offsetWidth+' '+document.getElementById('b').offsetWidth;};
                document.head.appendChild(link);</script></body></html>"),
            // One import is missing, which is no error of the link.
            "/main.css" => css("@import 'none.css';@import 'slow.css';#a{width:10px}"),
            "/slow.css" => { std::thread::sleep(Duration::from_millis(120)); css("#b{width:20px}") }
            _ => None,
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10 20", "{:?}", app.events);
    });
}

#[test]
fn a_page_of_files_imports_files() {
    let folder = std::env::temp_dir().join(format!("chezcat-css-imports-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("css dir")).unwrap();
    std::fs::write(folder.join("page.html"), format!("<!doctype html><html><head><title>-</title><link rel=stylesheet href=main.css></head><body>{BOXES}{WIDTHS}</body></html>")).unwrap();
    std::fs::write(folder.join("main.css"), "@import 'css%20dir/one.css';@import 'gone.css';@import '../outside.css';#a{width:11px}#d,#e,#f,#g,#h{width:1px}").unwrap();
    std::fs::write(folder.join("css dir/one.css"), "@import url('two.css') screen;@import '../main.css';#a{width:22px}#b{width:22px;background-image:url(pic.ppm)}").unwrap();
    std::fs::write(folder.join("css dir/two.css"), "#b{width:33px}#c{width:33px}").unwrap();
    std::fs::write(folder.join("css dir/pic.ppm"), b"P6\n1 1\n255\n\x64\0\0").unwrap();
    in_both(|app| {
        assert_eq!(title(app, |app| app.open(&folder.join("page.html"))), "widths 11 22 33 1 1 1 1 1", "{:?}", app.events);
        wait(app, |app| !app.is_loading());
        let events = app.events.join("\n");
        assert!(!events.contains("pic.ppm: "), "{events}");
        assert!(events.contains("IMPORTED STYLESHEET"), "{events}");
    });
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The sheet of the linked test in a style element with the same base address.
fn site_with_block(path: &str, port: u16) -> Option<Answer> {
    if path != "/block" { return site(path, port); }
    let sheet = String::from_utf8(site("/css/main.css", port).unwrap().1).unwrap();
    html("", &format!("<!doctype html><html><head><title>-</title><base href=/css/><style>{sheet}</style></head><body>{BOXES}{WIDTHS}</body></html>"))
}

#[test]
fn imports_of_a_style_element_count_in_their_places() {
    in_both(|app| {
        let server = Server::new(site_with_block);
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/block"), true)), "widths 11 22 22 33 44 55 66 77", "{:?}", app.events);
        wait(app, |_| server.count("/css/a/pic.ppm") + server.count("/far/far.ppm") == 2);
        for (path, times) in [("/css/a/one.css", 1), ("/b/two.css", 1), ("/css/layer.css", 1), ("/far/near.css", 1), ("/foreign.css", 1), ("/css/print.css", 0), ("/css/late.css", 0)] {
            assert_eq!(server.count(path), times, "{path}: {:?}", server.requests.lock().unwrap());
        }
    });
    let server = Server::new(site_with_block);
    let mut app = App::new();
    app.scripts_enabled = false;
    app.resize(640, 480);
    app.navigate_location(at(&server, "/block"), true);
    wait(&mut app, |app| !app.is_loading());
    let width = |id: &str| {
        let node = (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(id)).unwrap();
        app.page.border_rects[node].unwrap().width
    };
    assert_eq!(["a", "b", "c", "d", "e", "f", "g", "h"].map(width), [11, 22, 22, 33, 44, 55, 66, 77], "{:?}", app.events);
}

/// Three boxes, and a function that gives their widths.
const THREE: &str = "<div id=a>x</div><div id=b>x</div><div id=c>x</div>";
const LOOK: &str = "function look(){return ' '+['a','b','c'].map(function(id){return document.getElementById(id).offsetWidth}).join(' ')}";

fn small(path: &str, _: u16) -> Option<Answer> {
    match path {
        "/one.css" => css("#b{width:20px}"),
        "/two.css" => css("#c{width:30px}"),
        "/slow.css" => { std::thread::sleep(Duration::from_millis(150)); css("#b{width:44px}") }
        _ => None,
    }
}

#[test]
fn scripts_wait_for_the_imports_of_a_style_element() {
    for style in ["<style>@import 'slow.css';#a{width:10px}</style>", "<script>document.write(\"<style>@import 'slow.css';#a{width:10px}</style>\")</script>"] {
        in_both(|app| {
            let server = Server::new(move |path, port| match path {
                "/page" => html("", &format!("<!doctype html><html><head><title>-</title></head><body>{THREE}{style}<script>{LOOK};document.title='widths'+look()</script></body></html>")),
                _ => small(path, port),
            });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10 44 612", "{style} {:?}", app.events);
        });
    }
}

#[test]
fn a_refused_style_element_asks_for_nothing() {
    for (policy, attributes, expected, asked) in [
        ("style-src 'unsafe-inline' 'self'", "", "widths 10 20 612", 1), ("style-src 'unsafe-inline'", "", "widths 10 612 612", 0),
        ("style-src 'self'", "", "widths 612 612 612", 0), ("style-src 'nonce-ok'", "nonce=ok", "widths 10 612 612", 0),
        ("style-src 'nonce-ok' 'self'", "nonce=ok", "widths 10 20 612", 1), ("style-src 'nonce-ok' 'self'", "nonce=no", "widths 612 612 612", 0),
        ("style-src *", "", "widths 612 612 612", 0), ("img-src 'self'", "type=text/less", "widths 612 612 612", 0),
        ("img-src 'self'", "type=TEXT/css", "widths 10 20 612", 1), ("img-src 'self'", "media=print", "widths 612 612 612", 1),
    ] {
        in_both(|app| {
            let server = Server::new(move |path, port| match path {
                "/page" => html(&format!("\r\nContent-Security-Policy: {policy}"), &format!("<!doctype html><html><head><title>-</title><style {attributes}>@import 'one.css';#a{{width:10px}}</style></head>
                    <body>{THREE}<script>{LOOK};window.onload=function(){{document.title='widths'+look()}}</script></body></html>")),
                _ => small(path, port),
            });
            let seen = title(app, |app| app.navigate_location(at(&server, "/page"), true));
            assert_eq!((seen.as_str(), server.count("/one.css")), (expected, asked), "{policy} {attributes} {:?}", app.events);
        });
    }
}

#[test]
fn imports_follow_the_changes_of_a_style_element() {
    in_both(|app| {
        let server = Server::new(|path, port| match path {
            "/page" => html("", &format!("<!doctype html><html><head><title>-</title></head><body>{THREE}<script>{LOOK};
                var seen=[],style=document.createElement('style');
                function then(widths,next){{if(look()===widths)next();else setTimeout(function(){{then(widths,next)}},5)}}
                style.textContent=\"@import 'one.css';#a{{width:10px}}\";document.head.appendChild(style);seen.push(look());
                then(' 10 20 612',function(){{
                    style.textContent=\"@import 'two.css';#a{{width:11px}}\";seen.push(look());
                    then(' 11 612 30',function(){{
                        style.textContent=\"@import 'slow.css';\";style.firstChild.data=\"@import 'one.css';#a{{width:12px}}\";seen.push(look());
                        then(' 12 20 612',function(){{
                            style.remove();seen.push(look());style.textContent=\"@import 'none.css';@import 'two.css';\";seen.push(look());document.body.appendChild(style);
                            then(' 612 612 30',function(){{style.textContent='#a{{width:13px}}';seen.push(look());document.title='widths'+seen.join(',')}});
                        }});
                    }});
                }});</script></body></html>")),
            _ => small(path, port),
        });
        // The own rules count at once, and nothing of a text before stays.
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)),
            "widths 10 612 612, 11 612 612, 12 612 612, 612 612 612, 612 612 612, 13 612 612", "{:?}", app.events);
        let until = Instant::now() + Duration::from_millis(300);
        wait(app, |_| Instant::now() > until);
        assert_eq!((app.styles.len(), app.pending_stylesheets), (0, 0), "{:?}", app.events);
        assert!(app.scripting.as_ref().is_none_or(|page| !page.report().contains("Error")), "{:?}", app.events);
    });
}

#[test]
fn sheets_without_an_encoding_have_that_of_the_page() {
    in_both(|app| {
        let server = Server::new(|path, _| match path {
            "/page" => Some(("200 OK\r\nContent-Type: text/html;charset=windows-1252".into(), format!("<!doctype html><html><head><title>-</title><style>@import 'plain.css';@import 'own.css';</style><link rel=stylesheet href=link.css></head>
                <body><div id=a class=\u{e9}>x</div><div id=b class=\u{e9}>x</div><div id=c class=\u{e9}>x</div><script>{LOOK};window.onload=function(){{document.title='widths'+look()}}</script></body></html>")
                .chars().map(|character| character as u8).collect())),
            "/link.css" => Some(("200 OK\r\nContent-Type: text/css".into(), b"#c.\xe9{width:30px}".to_vec())),
            "/plain.css" => Some(("200 OK\r\nContent-Type: text/css".into(), b"#a.\xe9{width:10px}".to_vec())),
            "/own.css" => Some(("200 OK\r\nContent-Type: text/css;charset=utf-8".into(), "#b.\u{e9}{width:20px}".into())),
            _ => None,
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10 20 30", "{:?}", app.events);
    });
}

#[test]
fn a_style_element_of_a_file_imports_files() {
    let folder = std::env::temp_dir().join(format!("chezcat-css-block-imports-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("css")).unwrap();
    std::fs::write(folder.join("page.html"), format!("<!doctype html><html><head><title>-</title><style>@import 'css/one.css';@import 'gone.css';#a{{width:11px}}</style></head><body>{THREE}
        <script>{LOOK};window.onload=function(){{var before=look();document.querySelector('style').textContent='#b{{width:44px}}';document.title='widths'+before+','+look()}}</script></body></html>")).unwrap();
    std::fs::write(folder.join("css/one.css"), "@import 'two.css';#a{width:22px}#b{width:22px}").unwrap();
    std::fs::write(folder.join("css/two.css"), "#c{width:33px}").unwrap();
    in_both(|app| {
        assert_eq!(title(app, |app| app.open(&folder.join("page.html"))), "widths 11 22 33, 612 44 612", "{:?}", app.events);
        wait(app, |app| !app.is_loading() && app.styles.is_empty());
    });
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Files of the markup and pictures share what a load may download. A file
/// that a script asks for later has its own limit.
#[test]
fn only_files_of_the_markup_take_from_the_downloads_of_the_load() {
    let sheet = |length: usize| css(&format!("#a{{width:70px}}/*{}*/", "x".repeat(length)));
    let page = |sheet: &str, script: &str, late: &str| html("", &format!("<body><div id=a>x</div><link rel=stylesheet href={sheet}><script async src={script}></script><p id=late title={late}>"));
    let server = Server::new(move |path, _| match path {
        "/less" => page("/small.css", "/a.js", "/large"),
        "/more" => page("/large.css", "/b.js", "/small"),
        "/none" => html("", "<title>widths</title><p>none"),
        "/small.css" => sheet(1_000),
        "/large.css" => sheet(21_000),
        "/small.js" | "/large.js" => Some(("200 OK\r\nContent-Type: text/javascript".into(),
            format!("document.title='widths '+document.getElementById('a').offsetWidth;/*{}*/", "x".repeat(if path == "/small.js" { 1_000 } else { 31_000 })).into_bytes())),
        "/a.js" | "/b.js" => Some(("200 OK\r\nContent-Type: text/javascript".into(), b"window.onload=function(){var link=document.createElement('link');link.rel='stylesheet';
            var late=document.getElementById('late').title;link.href=late+'.css';
            link.onload=function(){var script=document.createElement('script');script.src=late+'.js';document.body.appendChild(script)};document.body.appendChild(link)}//".iter().copied()
            .chain(std::iter::repeat_n(b'x', if path == "/a.js" { 0 } else { 4_000 })).collect())),
        _ => None,
    });
    in_both(|app| {
        let mut left = |path: &str| {
            title(app, |app| app.navigate_location(at(&server, path), true));
            wait(app, |app| !app.is_loading());
            app.load_network.as_ref().unwrap().reserve(usize::MAX, &AtomicBool::new(false)).map(|left| left.limit())
        };
        // Each page has loaded both sheets, one of them for its script. The
        // script that comes last is not counted either.
        assert_eq!(left("/less").unwrap() - left("/more").unwrap(), 24_000);
        // Without such files the page has nothing to share.
        assert!(left("/none").is_err());
    });
    assert_eq!(["/small.css", "/large.css", "/small.js", "/large.js"].map(|path| server.count(path)), [4, 4, 2, 2]);
}
