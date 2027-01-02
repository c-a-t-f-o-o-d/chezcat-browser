use super::*;
use crate::{csp::PolicySet, image::Bitmap, loader::Script, scripting::Page};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn resource_document(markup: &str, source: &str) -> (App, PageDocument) {
    let mut app = App::new();
    app.location = navigation::address("https://resources.test/start", &Location::home()).unwrap();
    app.base_location = app.location.clone();
    let document = html::parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap();
    let sources = (0..document.nodes.len()).filter_map(|node|
        document.attr(node, "src").map(|source| (node, source.to_owned()))).collect();
    let mut doc = PageDocument::new(document);
    let mut page = Page::new();
    app.page_startup(None, sources, true).bind(&mut page, &doc.document, app.history.local().unwrap());
    let result = doc.turn().start_before_load(page, &[Script { node:0, label:"fixture".into(), source:source.into() }], &PolicySet::default());
    assert_eq!(result.errors, 0, "{}", doc.scripting.as_ref().unwrap().report());
    (app, doc)
}

fn bitmap(width: usize) -> Arc<Bitmap> {
    Arc::new(Bitmap { width, height: 1, pixels: vec![0xff332211; width] })
}

#[test]
fn parser_image_callbacks_retire_superseded_sources_before_window_load() {
    let (app, mut doc) = resource_document("<title>waiting</title><img id='first' src='/one'><img id='second' src='/two'>",
        "var first=document.getElementById('first'),second=document.getElementById('second');var calls='';first.onload=function(){calls+='a';second.src='/three';};second.onload=function(){calls+='b';};window.onload=function(){document.title=calls+'-load';};");
    let first = (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n,"id")==Some("first")).unwrap();
    let second = (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n,"id")==Some("second")).unwrap();
    let update = loader::ImageUpdate { files: HashMap::new(), images: HashMap::from([(first, bitmap(4)), (second, bitmap(9))]),
        animations: HashMap::new(), outcomes: vec![(first,true), (second,true)], events: Vec::new(), skipped: 0 };
    let mut command = app.resource_command(Delivery::Initial(update)).0;
    let ResourceCommand::Initial { dispatch_events, .. } = &mut command else { unreachable!() };
    *dispatch_events = true;
    let ResourceResult::Images { current, .. } = command.deliver(&mut doc)
        else { panic!("parser images did not return") };
    assert_eq!(current.iter().map(|(node, _)| *node).collect::<Vec<_>>(), [first]);
    doc.turn().finish_loading();
    assert_eq!(doc.document.title, "waiting");
    let request = doc.scripting.as_mut().unwrap().take_image_changes().2.pop_front().unwrap();
    let asset = DecodedImage { bitmap: bitmap(7), animation: None, notice: None };
    let ResourceResult::Images { current, .. } = app.resource_command(Delivery::Image(request.clone(), Ok(asset))).0.deliver(&mut doc)
        else { panic!("replacement image did not return") };
    assert_eq!(current[0].0, second);
    assert_eq!(current[0].1, Some(Admitted::Whole));
    let page = doc.scripting.as_mut().unwrap();
    page.set_background_pending(false);
    page.finish_background_loading(&mut doc.document, &mut doc.forms);
    assert_eq!(doc.document.title, "ab-load", "{}", page.report());
    assert!(matches!(app.resource_command(Delivery::Image(request, Err("late".into()))).0.deliver(&mut doc), ResourceResult::Retired));
}

#[test]
fn parser_image_settlement_can_apply_pixels_without_author_callbacks() {
    let (app, mut doc) = resource_document(
        "<title>waiting</title><img id='photo' src='/one'>",
        "document.getElementById('photo').onload=()=>document.title='callback';",
    );
    let node = (0..doc.document.nodes.len())
        .find(|&node| doc.document.attr(node, "id") == Some("photo")).unwrap();
    let update = loader::ImageUpdate {
        files: HashMap::new(),
        images: HashMap::from([(node, bitmap(4))]), animations: HashMap::new(),
        outcomes: vec![(node, true)], events: Vec::new(), skipped: 0,
    };
    let (mut command, pictures) = app.resource_command(Delivery::Initial(update));
    let ResourceCommand::Initial { dispatch_events, .. } = &mut command else { unreachable!() };
    *dispatch_events = false;
    let ResourceResult::Images { current, parser: true, .. } = command.deliver(&mut doc) else {
        panic!("Parser image did not settle");
    };
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].0, node);
    assert_eq!(current[0].1, Some(Admitted::Whole));
    assert_eq!(pictures.assets[&node].bitmap.width, 4);
    assert_eq!(doc.document.title, "waiting");
}

#[test]
fn a_page_admits_pictures_by_their_sizes_and_keeps_an_animation_static_that_does_not_fit() {
    let (mut app, mut doc) = resource_document(
        "<title>waiting</title><img id='one' src='/one'><img id='two' src='/two'><img id='three' src='/three'>",
        "var names='';for(var id of ['one','two','three']){var image=document.getElementById(id);image.onload=image.onerror=function(e){names+=this.id+' '+e.type+' '+this.naturalWidth+';';document.title=names;};}");
    let node = |doc: &PageDocument, id: &str| (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n, "id") == Some(id)).unwrap();
    let [one, two, three] = ["one", "two", "three"].map(|id| node(&doc, id));
    // Four such pictures are all that a document can have.
    let large = || Arc::new(Bitmap { width: 2048, height: 2048, pixels: vec![0; 2048 * 2048] });
    for background in 0..3 { app.backgrounds.insert(background, large()); }
    let first = large();
    let frames = [first.clone(), large()].map(|bitmap| crate::image::ImageFrame { bitmap, delay_ms: 100 }).into();
    let update = loader::ImageUpdate {
        files: HashMap::new(),
        images: HashMap::from([(one, first.clone()), (two, first), (three, bitmap(5))]),
        animations: HashMap::from([(one, Arc::new(crate::image::Animation { frames, plays: None, film: None }))]),
        outcomes: vec![(one, true), (two, true), (three, true)], events: vec!["arrived".into()], skipped: 0,
    };
    let (mut command, mut pictures) = app.resource_command(Delivery::Initial(update));
    let ResourceCommand::Initial { dispatch_events, .. } = &mut command else { unreachable!() };
    *dispatch_events = true;
    let ResourceResult::Images { current, events, .. } = command.deliver(&mut doc) else { panic!("the pictures did not settle") };
    assert_eq!(current, [(one, Some(Admitted::WithoutMotion)), (two, Some(Admitted::Whole)), (three, None)]);
    assert_eq!(events, [format!("IMAGE node {three}: Decoded image budget exceeded (64 MiB).")]);
    assert_eq!(pictures.events, ["arrived"]);
    assert_eq!(doc.document.title, "one load 2048;two load 2048;three error 0;");
    let asset = pictures.assets.get_mut(&one).unwrap();
    assert!(asset.animation.is_some());
    Admitted::WithoutMotion.apply(asset);
    assert!(asset.animation.is_none() && asset.notice.as_ref().is_some_and(|notice| notice.contains("kept static")));
}

#[test]
fn stylesheet_completion_keeps_current_final_base_and_updates_geometry_before_handler() {
    let (app, mut doc) = resource_document("<title>waiting</title><div id='box'>box</div>",
        "var link=document.createElement('link');link.rel='stylesheet';link.href='/initial.css';link.onload=function(){document.title='width-'+document.getElementById('box').clientWidth;};document.head.appendChild(link);");
    let request = doc.scripting.as_mut().unwrap().take_sheet_orders().pop_front().unwrap();
    let final_base = navigation::address("https://resources.test/redirected/final.css", &app.location).unwrap();
    let text = "#box { width: 73px }";
    let response = FetchedStylesheet::from_test_response(text.as_bytes(), final_base.clone());
    let ResourceResult::Stylesheet { source: Some((css, base)), .. } =
        ResourceCommand::Stylesheet(request.number, Ok(response), HashMap::new()).deliver(&mut doc)
        else { panic!("sheet was not applied") };
    assert_eq!(css, text);
    assert_eq!(base, final_base);
    assert_eq!(doc.document.title,"width-73","{}", doc.scripting.as_ref().unwrap().report());
}

/// A local server that keeps every path beginning with `/held` until its release.
struct Site {
    address: std::net::SocketAddr,
    stopped: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    heads: Arc<Mutex<Vec<String>>>,
    /// What forms have posted.
    bodies: Arc<Mutex<Vec<String>>>,
    gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Site {
    fn new(files: &[(&'static str, &str)]) -> Self {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let files: Arc<HashMap<String, String>> = Arc::new(files.iter().map(|(path, body)| ((*path).to_owned(), (*body).to_owned())).collect());
        let (stopped, requests, gate) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())), Arc::new((Mutex::new(false), std::sync::Condvar::new())));
        let (stop, seen, held) = (stopped.clone(), requests.clone(), gate.clone());
        let (bodies, heads) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
        let headed = heads.clone();
        let posted = bodies.clone();
        let worker = std::thread::spawn(move || {
            let mut children = Vec::new();
            for stream in listener.incoming() {
                if stop.load(Ordering::Relaxed) { break; }
                let Ok(mut stream) = stream else { break };
                let (seen, held, files, posted, headed) = (seen.clone(), held.clone(), files.clone(), posted.clone(), headed.clone());
                children.push(std::thread::spawn(move || {
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let (mut request, mut byte) = (Vec::new(), [0u8; 1]);
                    while !request.ends_with(b"\r\n\r\n") {
                        if stream.read_exact(&mut byte).is_err() { return; }
                        request.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&request);
                    let path = head.split_ascii_whitespace().nth(1).unwrap_or("").to_owned();
                    if let Some(length) = head.lines().find_map(|line| line.strip_prefix("Content-Length: ")) {
                        let mut body = vec![0; length.trim().parse().unwrap()];
                        if stream.read_exact(&mut body).is_err() { return; }
                        posted.lock().unwrap().push(String::from_utf8(body).unwrap());
                    }
                    headed.lock().unwrap().push(head.clone().into_owned());
                    seen.lock().unwrap().push(path.clone());
                    if path.starts_with("/held") {
                        let _ = held.1.wait_timeout_while(held.0.lock().unwrap(), Duration::from_secs(30), |open| !*open).unwrap();
                    }
                    let kind = if path.ends_with(".js") { "text/javascript" } else if path.ends_with(".ppm") { "image/x-portable-pixmap" } else if path.ends_with(".css") { "text/css" } else { "text/html" };
                    // One kind of file comes without a type.
                    let kind = if path.ends_with(".bare") { String::new() } else { format!("Content-Type: {kind}\r\n") };
                    // The files of one folder are for every page.
                    let grant = if path.starts_with("/shared/") { "Access-Control-Allow-Origin: *\r\n" } else { "" };
                    // Some files come as the body of an error.
                    let found = if path.starts_with("/gone") { "404 Not Found" } else { "200 OK" };
                    let (status, body) = files.get(&path).map_or(("404 Not Found", ""), |body| (found, body));
                    // The body of these is where the file is.
                    let (status, grant, body) = if path.starts_with("/to/") { ("302 Found", format!("Location: {body}\r\n"), "") } else { (status, grant.to_owned(), body) };
                    let _ = write!(stream, "HTTP/1.1 {status}\r\n{kind}{grant}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                }));
            }
            for child in children { child.join().unwrap(); }
        });
        Self { address, stopped, requests, heads, bodies, gate, worker: Some(worker) }
    }
    fn seen(&self, path: &str) -> bool { self.requests.lock().unwrap().iter().any(|request| request == path) }
    /// The values of a field in the requests for this file, in their order.
    fn sent(&self, path: &str, field: &str) -> Vec<Option<String>> {
        self.heads.lock().unwrap().iter().filter(|head| head.split_ascii_whitespace().nth(1) == Some(path))
            .map(|head| head.lines().find_map(|line| line.strip_prefix(&format!("{field}: "))).map(str::to_owned)).collect()
    }
    fn hold(&self) { *self.gate.0.lock().unwrap() = false; }
    fn release(&self) {
        *self.gate.0.lock().unwrap() = true;
        self.gate.1.notify_all();
    }
    fn open(&self, app: &mut App, path: &str) {
        app.resize(640, 480);
        app.scripts_enabled = true;
        app.navigate_location(navigation::address(&format!("http://{}{path}", self.address), &Location::home()).unwrap(), true);
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.release();
        self.stopped.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        self.worker.take().unwrap().join().unwrap();
    }
}

fn turn(app: &mut App) {
    app.poll_load();
    if app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
    std::thread::sleep(Duration::from_millis(2));
}

/// The limit only ends a run that hangs.
#[track_caller]
fn wait(app: &mut App, what: &str, condition: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(40);
    while !condition(app) {
        assert!(Instant::now() < deadline, "{what}: {} at {}, loading {}, loaded {} {:?}", app.document.title, app.scroll, app.is_loading(), app.test_page_loaded(), app.events.iter().rev().take(12).collect::<Vec<_>>());
        turn(app);
    }
}

/// Once with a page that the App owns, and once with a page that a document
/// thread owns, as in the browser window.
fn both(run: impl Fn(&mut App)) {
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| run(app)).unwrap();
}

/// The title says what has run and which paragraphs exist, as often as a timer runs.
const WAITING: &str = "<!doctype html><title>Waiting</title><script>var log='';\
    document.addEventListener('DOMContentLoaded',function(){log+=' content'});onload=function(){log+=' load'};\
    setInterval(function(){var ids='';document.querySelectorAll('p').forEach(function(p){ids+=p.id});document.title=ids+':'+log;},40);</script>\
    <p id=a>a</p><script>document.write('<script src=/held.js><\\/script><p id=c>c</p>');log+=' writer'</script><p id=d>d</p><script>log+=' next'</script>";

#[test]
fn a_page_works_while_its_parser_waits_for_a_written_script() {
    both(|app| {
        let site = Site::new(&[("/page", WAITING), ("/held.js", "log+=' file';document.write('<p id=b>b</p>')")]);
        site.open(app, "/page");
        wait(app, "the page before the script", |app| app.document.title == "a: writer" && site.seen("/held.js"));
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(150) { turn(app); }
        assert_eq!(app.document.title, "a: writer");
        site.release();
        wait(app, "the rest of the page", |app| app.document.title == "abcd: writer file next content load");
        wait(app, "the end of loading", |app| !app.is_loading());
    });
}

#[test]
fn a_written_script_that_is_missing_does_not_hold_the_page() {
    both(|app| {
        let site = Site::new(&[("/page", WAITING)]);
        site.release();
        site.open(app, "/page");
        wait(app, "the page without the script", |app| app.document.title == "acd: writer next content load");
    });
}

#[test]
fn a_page_whose_parser_waits_can_be_left() {
    both(|app| {
        let site = Site::new(&[("/page", WAITING), ("/held.js", "log+=' file'"), ("/other", "<!doctype html><title>Other</title>")]);
        site.open(app, "/page");
        wait(app, "the page before the script", |app| app.document.title == "a: writer" && site.seen("/held.js"));
        site.open(app, "/other");
        wait(app, "the other page", |app| app.document.title == "Other" && !app.is_loading());
        site.release();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(150) { turn(app); }
        assert_eq!(app.document.title, "Other");
    });
}

#[test]
fn stop_ends_the_parser_that_waits() {
    both(|app| {
        let site = Site::new(&[("/page", WAITING), ("/held.js", "log+=' file'")]);
        site.open(app, "/page");
        wait(app, "the page before the script", |app| app.document.title == "a: writer" && site.seen("/held.js"));
        app.stop_loading();
        wait(app, "the end of loading", |app| !app.is_loading());
        site.release();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300) { turn(app); }
        assert_eq!(app.document.title, "a: writer");
    });
}

const PICTURE: &str = "P3\n1 1\n255\n255 0 0\n";

#[test]
fn a_picture_that_arrives_before_the_parser_reaches_it_still_reports_it() {
    let watch = "<script>['load','error'].forEach(function(kind){document.addEventListener(kind,function(event){if(event.target.localName==='img')log+=' '+event.target.id},true)});</script><p id=a>a</p>";
    let waiting = WAITING.replace("<p id=a>a</p>", watch).replace("<p id=d>d</p>", "<p id=d>d</p><img id=later src=/b.ppm><img id=missing src=/missing.ppm>");
    both(|app| {
        let site = Site::new(&[("/page", &waiting), ("/held.js", "log+=' file'"), ("/b.ppm", PICTURE)]);
        site.open(app, "/page");
        wait(app, "the pictures of the markup", |app| app.document.title == "a: writer" && site.seen("/b.ppm") && site.seen("/missing.ppm"));
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300) { turn(app); }
        site.release();
        wait(app, "the load event", |app| app.document.title.ends_with(" load"));
        for event in [" later", " missing"] {
            assert_eq!(app.document.title.matches(event).count(), 1, "{event}: {}", app.document.title);
        }
    });
}

#[test]
fn a_page_opens_at_a_fragment_that_the_parser_reaches_later() {
    let tall = WAITING.replace("<p id=d>d</p>", "<div style='height:3000px'></div><p id=d>d</p><div style='height:3000px'></div>");
    both(|app| {
        let site = Site::new(&[("/page", &tall), ("/held.js", "log+=' file'")]);
        site.open(app, "/page#d");
        wait(app, "the page before the script", |app| app.document.title == "a: writer" && site.seen("/held.js"));
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) { turn(app); }
        assert_eq!(app.scroll, 0);
        site.release();
        wait(app, "the load event", |app| app.document.title.ends_with(" load"));
        wait(app, "the place of the fragment", |app| app.scroll > 2500);
    });
}

/// Two scripts of the markup, of which the first is on its way.
fn markup(first: &str) -> String {
    WAITING.replace("<script>document.write('<script src=/held.js><\\/script><p id=c>c</p>');log+=' writer'</script>", &format!("<script>log+=' first'</script>{first}<p id=c>c</p><script src=/quick.js></script>"))
}

#[test]
fn a_page_is_shown_and_runs_until_a_script_that_has_not_arrived() {
    let page = markup("<script src=/held.js onload=\"log+=' loaded'\"></script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.js", "log+=' held';document.write('<p id=b>b</p>')"), ("/quick.js", "log+=' quick'")]);
        site.open(app, "/page");
        // The later file does not wait for the slow one.
        wait(app, "the page before the script", |app| app.document.title == "a: first" && site.seen("/held.js") && site.seen("/quick.js"));
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) { turn(app); }
        assert_eq!(app.document.title, "a: first");
        site.release();
        wait(app, "the rest of the page", |app| app.document.title == "abcd: first held loaded quick next content load");
        wait(app, "the end of loading", |app| !app.is_loading());
    });
}

#[test]
fn a_script_of_the_markup_that_is_missing_reports_an_error_at_its_place() {
    let page = markup("<script src=/held.js onerror=\"log+=' missing'\"></script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/quick.js", "log+=' quick'")]);
        site.release();
        site.open(app, "/page");
        wait(app, "the whole page", |app| app.document.title == "acd: first missing quick next content load");
    });
}

#[test]
fn a_deferred_script_on_its_way_does_not_hold_the_markup() {
    let page = markup("<script defer src=/held.js></script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.js", "log+=' held'"), ("/quick.js", "log+=' quick'")]);
        site.open(app, "/page");
        wait(app, "the parsed page", |app| app.document.title == "acd: first quick next" && site.seen("/held.js"));
        site.release();
        wait(app, "the deferred script", |app| app.document.title == "acd: first quick next held content load");
    });
}

#[test]
fn a_policy_and_an_integrity_value_refuse_a_script_of_the_markup() {
    let page = markup("<script src=/bad.js integrity='sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=' onerror=\"log+=' integrity'\"></script>")
        .replace("<script src=/quick.js>", "<meta http-equiv=Content-Security-Policy content=\"script-src 'unsafe-inline'\"><script src=/quick.js onerror=\"log+=' policy'\">");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/bad.js", "log+=' bad'"), ("/quick.js", "log+=' quick'")]);
        site.open(app, "/page");
        wait(app, "the whole page", |app| app.document.title == "acd: first integrity policy next content load");
        assert!(site.seen("/bad.js") && !site.seen("/quick.js"));
    });
}

#[test]
fn a_reloaded_page_returns_to_its_place_when_the_parser_gets_there() {
    let page = markup("<script src=/held.js></script>").replace("<p id=d>d</p>", "<div style='height:6000px'></div><p id=d>d</p>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.js", "log+=' held'"), ("/quick.js", "log+=' quick'")]);
        site.release();
        site.open(app, "/page");
        wait(app, "the first load", |app| app.document.title.ends_with(" load") && !app.is_loading() && app.max_scroll() > 3000);
        app.set_scroll(2400);
        wait(app, "the scrolled page", |app| app.scroll == 2400 && !app.is_loading());
        site.hold();
        app.reload();
        wait(app, "the page before the script", |app| app.document.title == "a: first");
        assert!(app.max_scroll() < 2400);
        site.release();
        wait(app, "the second load", |app| app.document.title.ends_with(" load"));
        wait(app, "the old place", |app| app.scroll == 2400);
    });
}

#[test]
fn refused_and_arriving_scripts_keep_the_order_of_the_markup() {
    let page = "<!doctype html><title>Waiting</title><meta http-equiv=Content-Security-Policy content=\"script-src 'nonce-n'\"><script nonce=n>var log='';\
        document.addEventListener('error',function(event){log+=' !'+event.target.id},true);document.addEventListener('load',function(event){if(event.target.id)log+=' '+event.target.id},true);\
        onload=function(){log+=' load'};setInterval(function(){document.title=log},40)</script>\
        <script id=r src=/r.js></script><script id=q nonce=n src=/quick.js></script><script id=s src=/s.js></script><script id=t src=/t.js></script><script id=h nonce=n src=/held.js></script><script nonce=n>log+=' next'</script>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/held.js", "log+=' held'"), ("/quick.js", "log+=' quick'")]);
        site.open(app, "/page");
        wait(app, "the scripts before the slow one", |app| app.document.title == "!r quick q !s !t" && site.seen("/held.js"));
        site.release();
        wait(app, "all scripts", |app| app.document.title == "!r quick q !s !t held h next load");
        assert!(!site.seen("/r.js") && !site.seen("/s.js") && !site.seen("/t.js"));
    });
}

#[test]
fn slow_async_scripts_leave_room_for_one_that_the_parser_needs() {
    let slow: String = (0..5).map(|number| format!("<script async src=/held{number}.js></script>")).collect();
    let page = WAITING.replace("<p id=a>a</p><script>document.write('<script src=/held.js><\\/script><p id=c>c</p>');log+=' writer'</script>", &format!("{slow}<script src=/quick.js></script>"));
    assert!(page.contains("/held4.js") && !page.contains("/held.js"));
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/quick.js", "log+=' quick'")]);
        site.open(app, "/page");
        wait(app, "the parsed page", |app| app.document.title == "d: quick next content");
        // None of the slow files had to end first.
        wait(app, "a slow file", |_| site.seen("/held0.js"));
        assert!(!site.seen("/held3.js") && !site.seen("/held4.js"));
        site.release();
        wait(app, "the load event", |app| app.document.title == "d: quick next content load");
    });
}

/// The scripts after a style sheet say which color its rule gave.
const COLOR: &str = "log+=' '+getComputedStyle(document.querySelector('p')).color";
const LISTEN: &str = "<script>['load','error'].forEach(function(kind){document.addEventListener(kind,function(event){if(event.target.localName==='link')log+=' '+event.target.id+'-'+kind},true)})</script>";
const RULE: &str = "p{color:rgb(1, 2, 3)}";

fn sheet_page(first: &str) -> String {
    markup(&format!("{LISTEN}{first}")).replace("<script>log+=' next'</script>", &format!("<script>{COLOR}</script>"))
}

#[test]
fn a_style_sheet_in_the_body_holds_only_the_scripts_after_it() {
    let page = sheet_page("<link id=sheet rel=stylesheet href=/held.css>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", RULE), ("/quick.js", COLOR)]);
        site.open(app, "/page");
        wait(app, "the page before the script", |app| app.document.title == "ac: first" && site.seen("/held.css") && site.seen("/quick.js"));
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) { turn(app); }
        assert_eq!(app.document.title, "ac: first");
        site.release();
        wait(app, "the rest of the page", |app| app.document.title == "acd: first sheet-load rgb(1, 2, 3) rgb(1, 2, 3) content load");
        wait(app, "the end of loading", |app| !app.is_loading());
        assert!(app.styles.values().any(|css| css == RULE));
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| *path == "/held.css").count(), 1);
    });
}

#[test]
fn a_style_sheet_that_no_script_follows_holds_only_the_load_event() {
    let page = sheet_page("").replace(&format!("<script>{COLOR}</script>"), "<link id=sheet rel=stylesheet href=/held.css>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", RULE), ("/quick.js", "log+=' quick'")]);
        site.open(app, "/page");
        wait(app, "the parsed page", |app| app.document.title == "acd: first quick content" && site.seen("/held.css"));
        site.release();
        wait(app, "the load event", |app| app.document.title == "acd: first quick content sheet-load load");
    });
}

#[test]
fn a_style_sheet_that_is_missing_or_refused_lets_the_scripts_go_on() {
    let policy = "<meta http-equiv=Content-Security-Policy content=\"style-src 'none'\">";
    let missing = sheet_page("<link id=sheet rel=stylesheet href=/held.css>");
    let refused = missing.replace("<title>", &format!("{policy}<title>"));
    let integrity = missing.replace("rel=stylesheet", "rel=stylesheet integrity=sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=");
    let color = "rgb(38, 54, 74)";
    for (page, css, asked) in [(&missing, None, true), (&refused, Some(RULE), false), (&integrity, Some(RULE), true)] {
        both(|app| {
            let mut files = vec![("/page", page.as_str()), ("/quick.js", COLOR)];
            files.extend(css.map(|css| ("/held.css", css)));
            let site = Site::new(&files);
            site.open(app, "/page");
            if asked { wait(app, "the page before the script", |app| app.document.title == "ac: first" && site.seen("/held.css")); }
            site.release();
            wait(app, "the rest of the page", |app| app.document.title == format!("acd: first sheet-error {color} {color} content load"));
            assert_eq!(site.seen("/held.css"), asked);
        });
    }
}

#[test]
fn scripts_stop_waiting_for_a_style_sheet_that_leaves_or_changes() {
    for (change, after) in [("sheet.remove()", "acd: first changed quick next content load"), ("sheet.disabled=true", "acd: first changed quick next content load"),
        ("sheet.href='/other.css'", "acd: first changed sheet-load quick next content load")] {
        let page = markup(&format!("{LISTEN}<link id=sheet rel=stylesheet href=/held.css><script>1</script>"))
            .replace("<p id=a>", &format!("<script>setTimeout(function wait(){{var sheet=document.getElementById('sheet');if(!sheet||!document.title.startsWith('a:'))return setTimeout(wait,40);log+=' changed';{change}}},40)</script><p id=a>"));
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/held.css", RULE), ("/other.css", RULE), ("/quick.js", "log+=' quick'")]);
            site.open(app, "/page");
            wait(app, "the rest of the page", |app| app.document.title == after);
            site.release();
        });
    }
}

#[test]
fn a_written_script_waits_for_a_written_style_sheet() {
    let write = format!("<script>document.write('<link id=sheet rel=stylesheet href=/held.css><script>{}<\\/script><p id=b>b</p>');log+=' writer'</script>", COLOR.replace('\'', "\\'"));
    let page = sheet_page(&write);
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", RULE), ("/quick.js", "log+=' quick'")]);
        site.open(app, "/page");
        wait(app, "the page before the script", |app| app.document.title == "a: first writer" && site.seen("/held.css"));
        site.release();
        wait(app, "the rest of the page", |app| app.document.title == "abcd: first writer sheet-load rgb(1, 2, 3) quick rgb(1, 2, 3) content load");
    });
}

#[test]
fn a_style_sheet_that_arrives_before_the_parser_reaches_it_waits_with_its_event() {
    let page = sheet_page("<script src=/held.js></script><link id=sheet rel=stylesheet href=/early.css><link id=bare rel=stylesheet href=/type.bare>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/early.css", RULE), ("/type.bare", "#c{color:rgb(4, 5, 6)}"), ("/held.js", COLOR),
            ("/quick.js", "log+=' '+getComputedStyle(document.getElementById('c')).color")]);
        site.open(app, "/page");
        wait(app, "both style sheets", |app| app.document.title == "a: first" && site.seen("/early.css") && site.seen("/type.bare"));
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) { turn(app); }
        assert_eq!(app.document.title, "a: first");
        site.release();
        // A sheet has no effect before its element is in the document.
        wait(app, "the rest of the page", |app| app.document.title.ends_with(" content load"));
        let log = app.document.title.clone();
        assert_eq!(log, "acd: first rgb(38, 54, 74) sheet-load bare-load rgb(4, 5, 6) rgb(1, 2, 3) content load");
    });
}

#[test]
fn stop_ends_the_wait_for_a_style_sheet() {
    let page = sheet_page("<link id=sheet rel=stylesheet href=/held.css>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", RULE), ("/quick.js", "log+=' quick'"), ("/next", "<title>Next</title>")]);
        site.open(app, "/page");
        wait(app, "the page before the script", |app| app.document.title == "ac: first" && site.seen("/held.css"));
        app.stop_loading();
        site.release();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) { turn(app); }
        assert!(!app.document.title.contains("quick"), "{}", app.document.title);
        site.open(app, "/next");
        wait(app, "the next page", |app| app.document.title == "Next" && !app.is_loading());
    });
}

#[test]
fn a_page_keeps_its_place_when_a_style_sheet_moves_the_text() {
    let page = "<!doctype html><title>Waiting</title><body><link rel=stylesheet href=/held.css><div id=space>space</div><p id=target>target</p><div style='height:3000px'></div>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/held.css", "#space{height:1500px}")]);
        site.open(app, "/page#target");
        wait(app, "the page before the sheet", |app| site.seen("/held.css") && app.max_scroll() > 2000);
        let before = app.scroll;
        assert!(before < 500, "{before}");
        site.release();
        wait(app, "the target", |app| app.scroll > 1500 && app.scroll < 1700);
        wait(app, "the end of loading", |app| !app.is_loading());
        app.set_scroll(300);
        app.reload();
        wait(app, "the second load", |app| !app.is_loading() && app.scroll == 300);
    });
}

/// Every change of the readiness and every event of a load.
const STATES: &str = "<script>var log='';function note(what){log+=what+' '}\
    document.addEventListener('readystatechange',function(){note(document.readyState)});document.addEventListener('DOMContentLoaded',function(){note('content')});onload=function(){note('load')};\
    setInterval(function(){document.title=document.querySelectorAll('p').length+' '+log+'| '+document.readyState},20)</script><p>a</p>";

/// Go on with the document as a click in it does.
fn touch(app: &mut App) {
    app.pointer_down(200, 400, false);
    app.pointer_up(200, 400);
}

#[test]
fn a_stopped_document_is_complete_without_the_events_of_a_load() {
    let page = format!("<!doctype html><title>Waiting</title>{STATES}<script src=/held.js></script><p>b</p><script>note('next')</script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.js", "note('held')")]);
        site.open(app, "/page");
        wait(app, "the page before the script", |app| app.document.title == "1 | loading" && site.seen("/held.js"));
        app.stop_loading();
        site.release();
        touch(app);
        wait(app, "the readiness", |app| app.document.title == "1 interactive complete | complete");
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) { turn(app); }
        assert_eq!(app.document.title, "1 interactive complete | complete");
    });
}

#[test]
fn a_stop_during_a_script_keeps_the_document_as_it_is() {
    let page = format!("<!doctype html><title>Waiting</title>{STATES}<script src=/held.js></script><p>b</p><script>document.title='running';for(;;){{}}</script><p>c</p><script>note('next')</script>");
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        let site = Site::new(&[("/page", &page), ("/held.js", "note('held')")]);
        site.open(app, "/page");
        wait(app, "the page before the script", |app| app.document.title == "1 | loading" && site.seen("/held.js"));
        site.release();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300) { turn(app); }
        app.stop_loading();
        touch(app);
        wait(app, "the readiness", |app| app.document.title == "2 held interactive complete | complete");
    }).unwrap();
}

#[test]
fn a_script_can_leave_the_page_while_the_parser_waits() {
    let page = format!("<!doctype html><title>Waiting</title>{STATES}<script>setTimeout(function(){{note('leaves');location.href='/heldnext'}},60)</script><script src=/held.js></script><p>b</p>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.js", "note('held');new Image().src='/late.ppm'"), ("/heldnext", "<title>Next</title>")]);
        site.open(app, "/page");
        wait(app, "the request of the next page", |_| site.seen("/heldnext"));
        site.release();
        wait(app, "the next page", |app| app.document.title == "Next" && !app.is_loading());
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) { turn(app); }
        assert_eq!((app.document.title.as_str(), site.seen("/late.ppm")), ("Next", false));
    });
}

#[test]
fn the_parser_goes_on_when_the_page_cannot_be_left() {
    let page = format!("<!doctype html><title>Waiting</title>{STATES}<script>setTimeout(function(){{note('leaves');location.href='/heldnext.js'}},60)</script><script src=/held.js></script><p>b</p><script>note('next')</script><p>c</p>");
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        let site = Site::new(&[("/page", &page), ("/held.js", "note('held')")]);
        site.open(app, "/page");
        wait(app, "the request of the next page", |_| site.seen("/heldnext.js"));
        site.release();
        wait(app, "the load event", |app| app.document.title.ends_with("load | complete"));
        assert_eq!(app.document.title, "3 leaves held next interactive content complete load | complete");
    }).unwrap();
}

#[test]
fn a_slow_style_sheet_does_not_hold_back_the_others() {
    let page = format!("<!doctype html><title>Waiting</title><body><script>var log='';onload=function(){{log+=' load'}};setInterval(function(){{document.title=getComputedStyle(document.querySelector('p')).color+log}},20)</script>{LISTEN}\
        <p>a</p><link id=slow rel=stylesheet href=/held.css><link id=quick rel=stylesheet href=/quick.css>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", "p{color:rgb(4, 5, 6)!important}"), ("/quick.css", RULE)]);
        site.open(app, "/page");
        wait(app, "the second style sheet", |app| app.document.title == "rgb(1, 2, 3) quick-load" && site.seen("/held.css"));
        site.release();
        wait(app, "the load event", |app| app.document.title == "rgb(4, 5, 6) quick-load slow-load load");
    });
}

/// The order of the elements counts, and not the one in which files arrive.
#[test]
fn an_earlier_style_sheet_that_arrives_last_stays_the_weaker_one() {
    let page = format!("<!doctype html><title>Waiting</title><body><script>var log='';onload=function(){{log+=' load'}};setInterval(function(){{var s=getComputedStyle(document.querySelector('p'));document.title=s.color+' '+s.opacity+log}},20)</script>{LISTEN}\
        <p>a</p><link id=slow rel=stylesheet href=/held.css><link id=quick rel=stylesheet href=/quick.css>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", "p{color:rgb(4, 5, 6);opacity:.5}"), ("/quick.css", RULE)]);
        site.open(app, "/page");
        wait(app, "the second style sheet", |app| app.document.title == "rgb(1, 2, 3) 1 quick-load" && site.seen("/held.css"));
        site.release();
        wait(app, "the load event", |app| app.document.title == "rgb(1, 2, 3) 0.5 quick-load slow-load load");
    });
}

#[test]
fn style_sheets_that_a_script_adds_leave_room_for_one_that_a_script_waits_for() {
    let add = "<script>for(var i=0;i<6;i++){var sheet=document.createElement('link');sheet.rel='stylesheet';sheet.href='/held'+i+'.css';document.head.appendChild(sheet)}\
        document.write('<link id=sheet rel=stylesheet href=/quick.css>')</script>";
    let page = sheet_page(add);
    both(|app| {
        let mut files = vec![("/page", page.as_str()), ("/quick.css", RULE), ("/quick.js", "log+=' quick'")];
        files.extend(["/held0.css", "/held1.css", "/held2.css", "/held3.css", "/held4.css", "/held5.css"].map(|path| (path, "")));
        let site = Site::new(&files);
        site.open(app, "/page");
        wait(app, "the scripts of the page", |app| app.document.title == "acd: first sheet-load quick rgb(1, 2, 3) content" && site.seen("/held0.css"));
        site.release();
        wait(app, "the load event", |app| app.document.title.ends_with(" load") && app.document.title.matches("-load").count() == 7);
    });
}

const BOX: u32 = 0x4521cd;

/// A page with one box of a color that nothing else has. `head` comes after
/// the script that listens, `body` after the box.
fn boxed(head: &str, body: &str) -> String {
    format!("<!doctype html><title>Waiting</title><script>var log='';onload=function(){{log+=' load'}};setInterval(function(){{document.title=document.querySelectorAll('div').length+log}},20)</script>\
        {LISTEN}{head}<body><div style='width:300px;height:80px;background:#4521cd'>box</div>{body}")
}

fn shows(app: &App, color: u32) -> bool { app.raster_current_document().canvas.pixels.contains(&color) }

fn go_on(app: &mut App, time: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(time) { turn(app); }
}

#[test]
fn a_style_sheet_in_the_head_holds_the_picture_and_the_scripts_after_it() {
    let page = boxed("<script>log+=' before'</script><link id=sheet rel=stylesheet href=/held.css><link id=other rel=stylesheet href=/quick.css><script src=/quick.js></script>",
        "<script>log+=' '+getComputedStyle(document.querySelector('div')).color</script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", "div{color:rgb(1, 2, 3)}"), ("/quick.css", ""), ("/quick.js", "log+=' file'")]);
        site.open(app, "/page");
        wait(app, "the script before the sheet", |app| app.document.title.starts_with("0 before") && ["/held.css", "/quick.css", "/quick.js"].iter().all(|path| site.seen(path)));
        go_on(app, 150);
        assert!(app.document.title.starts_with("0 before") && !app.document.title.contains("file"), "{}", app.document.title);
        site.release();
        wait(app, "the rest of the page", |app| app.document.title.ends_with(" load") && !app.is_loading());
        assert!(app.document.title.starts_with("1 before") && app.document.title.ends_with(" file rgb(1, 2, 3) load"), "{}", app.document.title);
        wait(app, "the picture", |app| shows(app, BOX));
    });
}

#[test]
fn nothing_is_drawn_until_the_style_sheets_of_the_head_are_there_or_missing() {
    for (sheet, end) in [("/held.css", "1 sheet-load load"), ("/held-gone.css", "1 sheet-error load")] {
        let page = boxed(&format!("<link id=sheet rel=stylesheet href={sheet}>"), "");
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/held.css", "p{}")]);
            site.open(app, "/page");
            // The document is complete behind the empty picture.
            wait(app, "the document", |app| app.document.title == "1" && site.seen(sheet));
            go_on(app, 150);
            assert!(!shows(app, BOX), "{sheet}");
            site.release();
            wait(app, "the picture", |app| shows(app, BOX));
            wait(app, "the load event", |app| app.document.title == end);
        });
    }
}

#[test]
fn a_style_sheet_that_leaves_the_head_or_a_stop_shows_the_page() {
    let page = boxed("<link id=sheet rel=stylesheet href=/held.css>", "<script></script>");
    for stop in [false, true] {
        let page = if stop { page.clone() } else { page.replace("setInterval(", "setTimeout(function(){document.getElementById('sheet').remove()},200);setInterval(") };
        let page = page.replace("<script></script>", "");
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/held.css", "")]);
            site.open(app, "/page");
            // A removal can come before the first look at the page.
            wait(app, "the document", |app| site.seen("/held.css") && (app.document.title == "1" || !stop && app.document.title == "1 load"));
            if stop { assert!(!shows(app, BOX)); app.stop_loading(); }
            wait(app, if stop { "the picture after the stop" } else { "the picture after the removal" }, |app| shows(app, BOX));
        });
    }
}

#[test]
fn equal_links_of_the_markup_share_a_file_and_later_policies_count_for_later_links_only() {
    let page = boxed("<link id=one rel=stylesheet href=/held.css><link id=two rel=stylesheet href=/held.css>", "<link id=three rel=stylesheet href=/held.css>");
    let strict = boxed("<link id=one rel=stylesheet href=/held.css><meta http-equiv=Content-Security-Policy content=\"style-src 'unsafe-inline'\"><link id=two rel=stylesheet href=/held.css>", "");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/strict", &strict), ("/held.css", RULE)]);
        site.open(app, "/page");
        wait(app, "the request", |_| site.seen("/held.css"));
        go_on(app, 60);
        site.release();
        wait(app, "the load event", |app| app.document.title == "1 one-load two-load three-load load");
        assert_eq!(app.styles.len(), 3);
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| *path == "/held.css").count(), 1);
        site.open(app, "/strict");
        wait(app, "the load event", |app| app.document.title.ends_with(" load") && app.document.title.contains("error"));
        assert!(app.document.title.contains(" one-load") && app.document.title.contains(" two-error"), "{}", app.document.title);
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| *path == "/held.css").count(), 2);
    });
}

#[test]
fn a_link_that_leaves_does_not_take_the_shared_file_from_the_next_one() {
    let page = boxed("<link id=one rel=stylesheet href=/held.css><link id=two rel=stylesheet href=/held.css>", "")
        .replace("setInterval(", "setTimeout(function(){document.getElementById('one').remove();log+=' removed'},150);setInterval(");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", RULE)]);
        site.open(app, "/page");
        wait(app, "the first link to leave", |app| app.document.title == "1 removed" && site.seen("/held.css"));
        assert!(!shows(app, BOX));
        site.release();
        wait(app, "the load event", |app| app.document.title == "1 removed two-load load");
        assert_eq!(app.styles.len(), 1);
    });
}

#[test]
fn a_page_in_waiting_keeps_the_place_that_a_script_or_the_history_asks_for() {
    let page = boxed("<link id=sheet rel=stylesheet href=/held.css>", "<p style='height:4000px'>long</p>");
    let moved = page.replace("setInterval(", "setTimeout(function(){scrollTo(0,300);log+=' moved'},100);setInterval(");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/moved", &moved), ("/held.css", "")]);
        site.open(app, "/moved");
        wait(app, "the script", |app| app.document.title == "1 moved" && site.seen("/held.css"));
        go_on(app, 80);
        site.release();
        wait(app, "the place of the script", |app| app.scroll == 300 && app.document.title.ends_with(" load") && !app.is_loading());
        site.open(app, "/page");
        wait(app, "the second page", |app| app.document.title == "1 sheet-load load" && !app.is_loading() && shows(app, BOX));
        site.hold();
        app.set_scroll(40);
        go_on(app, 80);
        let before = site.requests.lock().unwrap().len();
        app.reload();
        wait(app, "the page again", |app| app.document.title == "1" && site.requests.lock().unwrap().len() >= before + 2);
        go_on(app, 80);
        site.release();
        wait(app, "the place before", |app| app.scroll == 40 && app.document.title.ends_with(" load") && shows(app, BOX));
    });
}

#[test]
fn a_page_of_the_same_site_stays_visible_until_the_next_one_can_be_drawn() {
    let old = "<!doctype html><title>Old</title><body style='background:#a92f47'>old";
    let next = boxed("<link id=sheet rel=stylesheet href=/held.css>", "");
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| for same in [true, false] {
        let files = [("/old", old), ("/next", next.as_str()), ("/held.css", "")];
        let (site, other) = (Site::new(&files), Site::new(&files));
        site.open(app, "/old");
        wait(app, "the old page", |app| app.document.title == "Old" && shows(app, 0xa92f47));
        let target = if same { &site } else { &other };
        target.open(app, "/next");
        wait(app, "the next document", |app| app.document.title == "1" && target.seen("/held.css"));
        go_on(app, 80);
        assert_eq!((shows(app, 0xa92f47), shows(app, BOX)), (same, false));
        target.release();
        wait(app, "the next picture", |app| shows(app, BOX));
        assert!(!shows(app, 0xa92f47));
    }).unwrap();
}

/// The page that `go` writes in place of the one that is there.
const REWRITE: &str = "<script>var log='';setInterval(function(){document.title=document.querySelectorAll('div').length+log+'|'+document.readyState},20);function state(){log+=' '+document.readyState}\
    function go(){document.open();document.onreadystatechange=state;onload=function(){log+=' load'};\
    document.write('<!doctype html><style>div{width:300px;height:80px;background:#4521cd}</style><link rel=stylesheet href=/quick.css><script src=/quick.js></'+'script><body><div><button style=\"width:200px;height:60px\" onclick=\"log+=\\' clicked\\'\">new</button></div><img src=/dot.ppm onload=\"log+=\\' picture\\'\">');\
    document.close();log+=' closed'}</script>";

#[test]
fn a_page_that_scripts_write_after_loading_is_drawn_and_works() {
    // The last script waits for a file that never comes before the new page.
    for (start, body, held) in [("addEventListener('load',go)", "", false), ("document.querySelector('button').onclick=function(){setTimeout(go,200)}", "", false), ("document.querySelector('button').onclick=go", "", false), ("setTimeout(go,60)", "<img src=/held-a.ppm><link rel=stylesheet href=/held-a.css><script src=/held.js></script><p>never</p><img src=/held-b.ppm><link rel=stylesheet href=/held-b.css><script async src=/held-b.js></script>", true)] {
        let page = format!("<!doctype html><title>Old</title>{REWRITE}<body style='background:#a92f47'><button style='width:200px;height:60px'>old</button>{}<script>{start}</script>{body}", "<p>line".repeat(80));
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/held.js", "log+=' held'"), ("/held-b.js", "log+=' held'"), ("/held-a.ppm", PICTURE), ("/held-b.ppm", PICTURE), ("/held-a.css", "div{height:0!important}"),
                ("/held-b.css", "div{height:0!important}"), ("/quick.js", "log+=' file'"), ("/quick.css", "div{color:red}"), ("/dot.ppm", PICTURE)]);
            site.open(app, "/page");
            let click = |app: &mut App| {
                let y = app.content_top() + 30;
                app.pointer_down(100, y, false);
                app.pointer_up(100, y);
            };
            if start.contains("onclick") {
                wait(app, "the old page", |app| app.document.title == "0|complete" && shows(app, 0xa92f47) && !app.is_loading());
                click(app);
                wait(app, "the turn of the click", |app| !app.native_input_pending());
                go_on(app, 60);
                app.set_scroll(300);
            }
            if held {
                // A script on its way holds the load event, also when it will not run.
                wait(app, "the new page", |app| app.document.title.contains(" picture") && shows(app, BOX));
                go_on(app, 80);
                assert!(app.document.title.ends_with("|interactive"), "{}", app.document.title);
                site.release();
            }
            wait(app, "the new page", |app| app.document.title.contains(" load") && app.document.title.ends_with("|complete") && shows(app, BOX));
            assert!(!shows(app, 0xa92f47));
            wait(app, "the end of loading", |app| !app.is_loading());
            let title = app.document.title.clone();
            let end = title.trim_start_matches("1 closed").replace(" picture", "");
            assert_eq!(end, " file interactive complete load|complete", "{start}: {title}");
            assert_eq!(title.matches(" picture").count(), 1, "{title}");
            assert_eq!(app.scroll, 0);
            click(app);
            wait(app, "the click", |app| app.document.title.contains(" clicked"));
            assert!(!app.failed, "{}", app.status);
        });
    }
}

#[test]
fn a_document_that_a_script_has_emptied_stays_usable() {
    let page = "<!doctype html><title>Old</title><body style='background:#a92f47'><input autofocus><p>old<script>function more(){document.write('<div style=\"width:300px;height:80px;background:#4521cd\">')}\
        onload=function(){setTimeout(function(){document.open();setTimeout(more,400)},60)}</script>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/other", "<!doctype html><title>Other</title>")]);
        site.open(app, "/page");
        wait(app, "the old page", |app| shows(app, 0xa92f47));
        wait(app, "the empty page", |app| !shows(app, 0xa92f47) && app.document.title.is_empty());
        // The user goes on with a page that has no element at all.
        touch(app);
        app.set_scroll(50);
        app.resize(500, 400);
        app.resize(640, 480);
        go_on(app, 40);
        assert!(!shows(app, BOX) && !app.failed);
        wait(app, "the text that comes later", |app| shows(app, BOX));
        // The document was never closed, and can be left.
        wait(app, "an idle page", |app| !app.is_loading());
        site.open(app, "/other");
        wait(app, "the other page", |app| app.document.title == "Other" && !app.is_loading());
        app.key(0x25, false, false, true); // Alt+Left
        wait(app, "the old page again", |app| shows(app, 0xa92f47));
    });
}

/// Ask for files that never come, stop, and ask for others.
const STOPPING: &str = "<script>['a','b'].forEach(function(name){var x=new XMLHttpRequest;x.open('GET','/held-x'+name);x.onloadend=x.onerror=x.onabort=x.onreadystatechange=function(){note('xhr'+x.readyState)};x.send()});\
    fetch('/held-f',{referrerPolicy:'no-referrer'}).then(function(){note('fetched')},function(){note('refused')});\
    function ask(name,held){var i=new Image;i.onload=i.onerror=function(){note(name+'-image')};i.src=held+'.ppm';document.body.appendChild(i);\
    var s=document.createElement('script');s.src=held+'.js';s.onload=s.onerror=function(){note(name+'-script')};document.body.appendChild(s);\
    var l=document.createElement('link');l.rel='stylesheet';l.href=held+'.css';l.onload=l.onerror=function(){note(name+'-sheet')};document.body.appendChild(l)}\
    var done=new XMLHttpRequest;done.open('GET','/quick.js');done.send();\
    function halt(){log='';var was=done.readyState;stop();if(done.readyState!==was||was===4&&!done.responseText)note('lost');note('stopped');ask('new','/quick');fetch('/quick.js',{referrerPolicy:'no-referrer'}).then(function(){note('new-fetch')})}</script>";

const STOPPED_FILES: [(&str, &str); 11] = [("/held-a.ppm", PICTURE), ("/held-b.ppm", PICTURE), ("/held.ppm", PICTURE), ("/held.js", "note('held')"), ("/held.css", "p{color:red}"), ("/held-a.css", "p{color:red}"),
    ("/held-f", "x"), ("/held-xa", "x"), ("/quick.ppm", PICTURE), ("/quick.js", "note('quick')"), ("/quick.css", "div{background:#4521cd}")];

/// What the page has noted, in the order of the alphabet.
fn noted(app: &App) -> Vec<String> {
    let title = &app.document.title;
    let mut notes: Vec<String> = title.split('|').next().unwrap().split_whitespace().skip(1).map(str::to_owned).collect();
    notes.sort();
    notes
}

#[test]
fn a_page_stops_its_files_and_asks_for_new_ones() {
    // First while the parser waits, then when only files are missing.
    for (rest, held, paragraphs, states) in [
        ("<script>setTimeout(halt,500)</script><link rel=stylesheet href=/held-a.css><script src=/held.js></script><p>b</p>", &["/held.js", "/held-a.css"][..], 1, &["complete", "interactive"][..]),
        ("<script>addEventListener('DOMContentLoaded',function(){ask('old','/held');setTimeout(halt,500)})</script><p>b</p>", &["/held.js", "/held.css", "/held.ppm"][..], 2, &["complete", "load"][..]),
    ] {
        let page = format!("<!doctype html><title>Waiting</title>{STATES}{STOPPING}<div style='width:300px;height:80px;background-image:url(/held-b.ppm)'></div><img src=/held-a.ppm onload=\"note('markup')\">{rest}");
        both(|app| {
            let site = Site::new(&[("/page", page.as_str())].into_iter().chain(STOPPED_FILES).collect::<Vec<_>>());
            site.open(app, "/page");
            wait(app, "the requests", |app| app.document.title.contains(" stopped") || held.iter().chain(&["/held-a.ppm", "/held-f", "/held-xa", "/held-xb"]).all(|path| site.seen(path)));
            let mut all: Vec<&str> = ["stopped", "new-image", "new-script", "new-sheet", "new-fetch", "quick"].into_iter().chain(states.iter().copied()).collect();
            all.sort();
            wait(app, "the new files", |app| noted(app).len() >= all.len() && shows(app, BOX));
            wait(app, "the end of loading", |app| !app.is_loading());
            site.release();
            go_on(app, 300);
            assert_eq!(noted(app), all, "{}", app.document.title);
            assert!(app.document.title.starts_with(&format!("{paragraphs} ")) && app.document.title.ends_with("| complete"), "{}", app.document.title);
            assert!(!app.failed && !app.status.starts_with("Loading http"), "{}", app.status);
        });
    }
}

#[test]
fn a_page_that_stops_at_once_is_shown_as_far_as_it_got() {
    let page = "<!doctype html><title>Waiting</title><link rel=stylesheet href=/held.css><div style='width:300px;height:80px;background:#4521cd'>box</div><script>stop();document.title='stopped '+document.readyState</script><p>no</p><script>document.title='no'</script>";
    let leaves = "<!doctype html><title>Waiting</title><script>location.href='/other';stop();location.href='/next'</script>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/held.css", "div{display:none}"), ("/leaves", leaves), ("/next", "<title>Next</title>")]);
        site.open(app, "/page");
        // The script waits for the sheet before it.
        go_on(app, 200);
        assert!(!shows(app, BOX));
        site.release();
        wait(app, "the stopped page", |app| app.document.title == "stopped complete" && !app.is_loading());
        site.open(app, "/leaves");
        wait(app, "the later address", |app| app.document.title == "Next" && !app.is_loading());
        assert!(!site.seen("/other"));
    });
}

#[test]
fn load_and_error_handlers_in_the_markup_run() {
    let page = format!("<!doctype html><title>Waiting</title>{STATES}<link rel=stylesheet href=/quick.css onload=\"note(this.localName+'-'+event.type)\"><link rel=stylesheet href=/none.css onerror=\"note('sheet-'+event.type)\" onload=\"note('no')\">\
        <img id=i src=/quick.ppm onload=\"note(this.id+this.width+typeof this.onload+event.type)\"><img src=/none.ppm onload=\"note('no')\" onerror=\"note(this.nodeName+event.type)\"><img id=gone src=/held.ppm onload=\"note('no')\">\
        <script>note(typeof document.getElementById('i').onload+typeof document.images[1].onerror);document.getElementById('gone').removeAttribute('onload')</script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/quick.css", ""), ("/quick.ppm", PICTURE), ("/held.ppm", PICTURE)]);
        site.open(app, "/page");
        wait(app, "the slow picture", |app| site.seen("/held.ppm") && app.document.title.contains("IMGerror"));
        site.release();
        wait(app, "the load event", |app| app.document.title.ends_with(" load | complete"));
        let notes = noted(app);
        for note in ["link-load", "sheet-error", "i1functionload", "IMGerror", "functionfunction", "load"] {
            assert_eq!(notes.iter().filter(|known| *known == note).count(), 1, "{note}: {}", app.document.title);
        }
        assert!(!notes.iter().any(|note| note == "no"), "{}", app.document.title);
    });
}

#[test]
fn a_style_sheet_for_print_is_loaded_aside_and_applies_when_its_media_changes() {
    let page = format!("<!doctype html><title>Waiting</title>{STATES}<link rel=stylesheet media=print href=/held.css onload=\"note('sheet');this.media='all'\"><link rel=stylesheet media=print href=/quick.css>\
        <script>note('script')</script><script src=/quick.js></script><div style='width:300px;height:80px;background:#4521cd'></div><b></b>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.css", "b{display:block;width:300px;height:80px;background:#13a7c6}"), ("/quick.css", "div{display:none}"), ("/quick.js", "note('file')")]);
        site.open(app, "/page");
        // Neither the picture nor the scripts wait, but the load event does.
        wait(app, "the page without the sheet", |app| shows(app, BOX) && app.document.title == "1 script file interactive content | interactive" && site.seen("/held.css") && site.seen("/quick.css"));
        go_on(app, 150);
        assert!(!shows(app, 0x13a7c6) && !app.document.title.contains(" load"));
        site.release();
        wait(app, "the rules of the sheet", |app| shows(app, 0x13a7c6) && app.document.title == "1 script file interactive content sheet complete load | complete");
        // The other one is for paper.
        assert!(shows(app, BOX));
    });
}

#[test]
fn a_change_of_the_media_while_a_style_sheet_loads_does_not_hide_the_page() {
    // The second page stops waiting when its sheet is no longer for the screen.
    let page = |media: &str, next: &str| format!("<!doctype html><title>Waiting</title>{STATES}<script>setTimeout(()=>{{var link=document.querySelector('link');link.media='{next}';note(link.media)}},400)</script>\
        <link rel=stylesheet media='{media}' href=/held.css><body><div style='width:300px;height:80px;background:#4521cd'></div><b></b>");
    both(|app| {
        for (media, next) in [("print", "all"), ("all", "print")] {
            let page = page(media, next);
            let site = Site::new(&[("/page", &page), ("/held.css", "b{display:block;width:300px;height:80px;background:#13a7c6}")]);
            site.open(app, "/page");
            wait(app, "the change of the media", |app| app.document.title.contains(next));
            wait(app, "the page without the sheet", |app| shows(app, BOX));
            go_on(app, 150);
            assert!(shows(app, BOX) && !shows(app, 0x13a7c6) && !app.document.title.contains(" load"), "{media}");
            site.release();
            wait(app, "the load event", |app| app.document.title.ends_with(" load | complete"));
            wait(app, "the rules of the sheet", |app| shows(app, 0x13a7c6) == (next == "all") && shows(app, BOX));
        }
    });
}

#[test]
fn a_handler_submits_the_form_of_its_element_by_name() {
    let page = "<!doctype html><title>Waiting</title><form action=/next><input name=q value=first><select name=s onchange=\"form.q.value=value;form.submit()\"><option value=1>1<option value=2>2</select></form>\
        <script>var s=document.querySelector('select');with(s){value='2'}s.dispatchEvent(new Event('change'))</script>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/next?q=2&s=2", "<!doctype html><title>Sent</title><p>sent")]);
        site.open(app, "/page");
        wait(app, "the next page", |app| app.document.title == "Sent");
        assert!(site.seen("/next?q=2&s=2"));
    });
}

#[test]
fn a_page_that_waits_for_a_script_has_the_form_state_of_its_markup_so_far() {
    let page = "<!doctype html><title>Waiting</title><form><input type=radio name=r value=1 checked><select><option>one<option>two</select>\
        <script>function state(){var all=document.querySelectorAll('input'),list=[];for(var i=0;i<all.length;i++)list.push(all[i].checked);return list.join()}\
        setTimeout(function(){document.title='early '+state()},30)</script><script src=/held.js></script><input type=radio name=r value=2 checked></form><script>document.title+=' late '+state()</script>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/held.js", "document.title+=' held '+state()")]);
        site.open(app, "/page");
        wait(app, "the state before the script", |app| app.document.title == "early true");
        site.release();
        wait(app, "the state after it", |app| app.document.title == "early true held true late false,true");
    });
}

#[test]
fn every_kind_of_classic_script_sees_the_markup_before_it() {
    let look = "document.title+=' '+document.querySelectorAll('p').length+(document.getElementById('last')?'+':'-')";
    let page = format!("<!doctype html><title>Seen</title><p>1<script>{look}</script><p>2<svg><script>{look}</script></svg><p>3<svg><script href=/quick.js></script></svg><p>4<script src=/quick.js></script><p id=last>5<script>{look}</script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/quick.js", look)]);
        site.open(app, "/page");
        wait(app, "the last script", |app| app.document.title.ends_with('+'));
        assert_eq!(app.document.title, "Seen 1- 2- 3- 4- 5+");
    });
}

#[test]
fn a_page_scrolls_for_its_script_while_the_window_asks_for_new_views() {
    let page = "<!doctype html><title>Waiting</title><body style='margin:0'><p style='height:4000px'>long</p>\
        <script>onload=function(){document.title='loaded';setTimeout(function(){scrollTo(0,300);document.title='moved'},200)}</script>";
    both(|app| {
        let site = Site::new(&[("/page", page)]);
        site.open(app, "/page");
        wait(app, "the loaded page", |app| app.document.title == "loaded");
        let start = Instant::now();
        // A frame that is drawn when the window asks for another view is left out.
        while start.elapsed() < Duration::from_millis(400) {
            turn(app);
            std::thread::sleep(Duration::from_millis(20));
            app.request_visual_update();
        }
        wait(app, "the place of the script", |app| app.document.title == "moved" && app.scroll == 300);
    });
}

#[test]
fn a_page_with_many_fields_and_buttons_shows_all_and_sends_its_form() {
    let page = format!("<!doctype html><title>Form</title><form method=post action=/next>{}{}<button name=last value=yes style='position:fixed;left:0;top:0;width:200px;height:60px'>Send</button></form>",
        "<input name=a value=1>".repeat(400), "<button name=b>Other</button>".repeat(399));
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/next", "<!doctype html><title>Next</title>")]);
        site.open(app, "/page");
        wait(app, "the page", |app| app.document.title == "Form" && app.test_page_loaded());
        assert_eq!(app.page_limit_notice(), None);
        let y = app.content_top() + 30;
        app.pointer_down(100, y, false);
        app.pointer_up(100, y);
        wait(app, "the answer to the form", |app| app.document.title == "Next");
        let bodies = site.bodies.lock().unwrap();
        assert_eq!(*bodies, ["a=1&".repeat(400) + "last=yes"]);
    });
}

/// A picture of this width and height, all of one color.
fn colored(width: usize, height: usize, color: &str) -> String {
    format!("P3\n{width} {height}\n255\n{}", format!("{color}\n").repeat(width * height))
}

const LOOK: &str = "function look(i){return i.id+':'+i.currentSrc.split('/').pop()+' '+i.naturalWidth+'x'+i.naturalHeight}\
    function say(event){document.title+=' '+(event.type=='load'?look(event.target):event.target.id+':'+event.type)}\
    document.addEventListener('load',function(event){if(event.target.nodeName=='IMG')say(event)},true);document.addEventListener('error',function(event){if(event.target.nodeName=='IMG')say(event)},true);";

#[test]
fn pictures_of_scripts_and_written_markup_show_the_file_that_they_choose() {
    // The window is 640 pixels wide and shows one pixel for each CSS pixel.
    let set = "<source media='(max-width:500px)' srcset=/small.ppm><source type=image/unknown srcset=/small.ppm><source type=image/x-portable-pixmap srcset='/small.ppm 9x, /large.ppm 2x'>";
    let cases = [
        ("an attribute", "var i=new Image;i.id='i';i.setAttribute('srcset','/large.ppm 2x');document.body.appendChild(i)".to_owned(), "i:large.ppm 60x20"),
        ("a property and widths", "var i=document.createElement('img');i.id='i';document.body.appendChild(i);i.src='/small.ppm';i.sizes='60px';i.srcset='/small.ppm 30w, /large.ppm 120w'".to_owned(), "i:large.ppm 60x20"),
        ("markup of a script", format!("document.body.innerHTML=\"<picture>{set}<img id=i src=/small.ppm></picture>\""), "i:large.ppm 60x20"),
        ("a picture of elements", "var p=document.createElement('picture'),s=document.createElement('source'),i=document.createElement('img');i.id='i';s.srcset='/large.ppm 2x';s.media='(min-width:500px)';i.src='/small.ppm';p.append(s,i);document.body.append(p)".to_owned(), "i:large.ppm 60x20"),
        ("a copy", format!("var t=document.createElement('template');t.innerHTML=\"<picture>{set}<img id=i src=/small.ppm></picture>\";document.body.append(document.importNode(t.content,true))"), "i:large.ppm 60x20"),
        ("written markup", format!("document.write(\"<picture>{set}<img id=i src=/small.ppm></picture>\")"), "i:large.ppm 60x20"),
        ("a written set", "document.write('<img id=i srcset=\"/large.ppm 2x\">')".to_owned(), "i:large.ppm 60x20"),
        ("no file that fits", "document.body.innerHTML='<picture><source srcset=/large.ppm media=print><img id=i></picture>'".to_owned(), "i:error"),
        ("a file that is missing", "document.body.innerHTML='<img id=i srcset=\"/none.ppm 1x\" src=/small.ppm>'".to_owned(), "i:error"),
    ];
    let (small, large) = (colored(3, 1, "250 0 0"), colored(120, 40, "69 33 205"));
    for (what, script, expected) in cases {
        let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><script>{LOOK}{script}</script>");
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/large.ppm", &large)]);
            site.open(app, "/page");
            wait(app, what, |app| app.document.title != "Seen" && app.test_page_loaded());
            assert_eq!(app.document.title, format!("Seen {expected}"), "{what}");
            assert!(!site.seen("/small.ppm"), "{what}");
            if expected.contains("large") {
                wait(app, "its pixels", |app| shows(app, 0x4521cd));
                let drawn = app.raster_current_document().canvas.pixels.iter().filter(|&&pixel| pixel == 0x4521cd).count();
                assert_eq!(drawn, 60 * 20, "{what}");
            }
        });
    }
}

#[test]
fn a_changed_picture_chooses_again_and_keeps_only_the_last_choice() {
    let files = [("/one.ppm", colored(1, 1, "1 1 1")), ("/two.ppm", colored(2, 1, "2 2 2")), ("/three.ppm", colored(3, 1, "3 3 3")), ("/four.ppm", colored(4, 1, "4 4 4"))];
    let start = "<picture id=p><source id=s srcset=/two.ppm><img id=i src=/one.ppm></picture><p id=q></p>";
    for (what, script, expected) in [
        ("the set of the source", "s.srcset='/three.ppm'", "i:three.ppm 3x1"),
        ("its media", "s.media='print'", "i:one.ppm 1x1"),
        ("its type", "s.type='image/unknown'", "i:one.ppm 1x1"),
        ("its removal", "s.remove()", "i:one.ppm 1x1"),
        ("a source in front", "var n=document.createElement('source');n.srcset='/three.ppm';p.insertBefore(n,s)", "i:three.ppm 3x1"),
        ("a source behind the image", "var n=document.createElement('source');n.srcset='/three.ppm';p.append(n)", "i:two.ppm 2x1"),
        ("the image outside", "q.append(i)", "i:one.ppm 1x1"),
        ("the image replaced", "var n=new Image;n.id='n';n.src='/four.ppm';p.replaceChild(n,i)", "n:two.ppm 2x1"),
        ("all content", "p.innerHTML='<source srcset=/four.ppm><img id=n src=/one.ppm>'", "n:four.ppm 4x1"),
        ("many changes", "s.srcset='/one.ppm';s.srcset='/four.ppm';i.srcset='/one.ppm';s.srcset='/three.ppm'", "i:three.ppm 3x1"),
        ("a new src that no one sees", "i.src='/four.ppm'", "i:two.ppm 2x1"),
        ("the set taken away", "s.remove();i.srcset='/three.ppm 1x';i.removeAttribute('srcset')", "i:one.ppm 1x1"),
        ("before a microtask", "s.srcset='/three.ppm';var seen=i.currentSrc.split('/').pop()+i.complete;Promise.resolve().then(function(){document.title+=' '+seen+' '+i.complete})", "two.ppmfalse false i:three.ppm 3x1"),
    ] {
        let page = format!("<!doctype html><title>Wait</title>{start}<script>{LOOK}var p=document.getElementById('p'),q=document.getElementById('q'),s=document.getElementById('s'),i=document.getElementById('i');\
            onload=function(){{setTimeout(function(){{document.title='Go';try{{{script}}}catch(error){{document.title+=' '+error}}}},0)}}</script>");
        both(|app| {
            let site = Site::new(&[("/page", &page), (files[0].0, &files[0].1), (files[1].0, &files[1].1), (files[2].0, &files[2].1), (files[3].0, &files[3].1)]);
            site.open(app, "/page");
            wait(app, what, |app| app.document.title.starts_with("Go ") && app.document.title.ends_with("x1") && !app.is_loading());
            assert_eq!(app.document.title, format!("Go {expected}"), "{what}");
        });
    }
}

#[test]
fn written_pictures_choose_after_an_outer_file_and_in_an_opened_document() {
    let picture = "<picture><source srcset=/two.ppm><img id=i src=/one.ppm></picture>";
    let (one, two) = (colored(1, 1, "1 1 1"), colored(2, 1, "2 2 2"));
    for (what, script) in [
        ("after an outer script", format!("document.write(\"<script src=/outer.js><\\/script>{picture}\")")),
        ("an opened document", format!("onload=function(){{setTimeout(function(){{document.open();document.write(\"<title>Seen</title><script>{LOOK}<\\/script>{picture}\");document.close()}},0)}}")),
        ("a change in an opened document", format!("onload=function(){{setTimeout(function(){{document.open();document.write(\"<title>Seen</title><script>{LOOK}<\\/script><img id=i>\");document.close();document.getElementById('i').srcset='/two.ppm'}},0)}}")),
    ] {
        let page = format!("<!doctype html><title>Seen</title><script>{LOOK}</script><script>{script}</script>");
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/outer.js", "var outer=1;"), ("/one.ppm", &one), ("/two.ppm", &two)]);
            site.open(app, "/page");
            wait(app, what, |app| app.document.title.contains("i:") && !app.is_loading());
            assert_eq!(app.document.title, "Seen i:two.ppm 2x1", "{what}");
            assert!(!site.seen("/one.ppm"), "{what}");
        });
    }
}

#[test]
fn a_late_file_does_not_replace_the_later_choice() {
    let (late, last) = (colored(4, 1, "4 4 4"), colored(3, 1, "3 3 3"));
    let page = format!("<!doctype html><title>Seen</title><body><picture><source id=s><img id=i></picture><script>{LOOK}var s=document.getElementById('s'),i=document.getElementById('i');\
        s.srcset='/held.ppm';var n=0;setInterval(function(){{if(!n&&innerWidth>700){{n=1;s.srcset='/last.ppm'}}}},20)</script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.ppm", &late), ("/last.ppm", &last)]);
        site.open(app, "/page");
        wait(app, "the held request", |_| site.seen("/held.ppm"));
        app.resize(800, 480);
        wait(app, "the later file", |app| app.document.title.contains("last.ppm"));
        site.release();
        wait(app, "the end", |app| !app.is_loading());
        for _ in 0..20 { turn(app); std::thread::sleep(Duration::from_millis(5)); }
        assert_eq!(app.document.title, "Seen i:last.ppm 3x1");
    });
}

/// How many pixels of the page have this color.
fn area(app: &App, color: u32) -> usize { app.raster_current_document().canvas.pixels.iter().filter(|&&pixel| pixel == color).count() }

/// Wait for a new size of the window, and for what follows it.
fn settled(app: &mut App) {
    for _ in 0..30 { turn(app); std::thread::sleep(Duration::from_millis(3)); }
    wait(app, "a page at rest", |app| app.test_page_loaded() && !app.is_loading());
}

const WIDE: &str = "<!doctype html><title>Seen</title><body style='margin:0'><picture><source media='(min-width:700px)' srcset='/large.ppm 2x'><img id=i src=/small.ppm></picture>";

#[test]
fn a_picture_follows_the_size_and_the_zoom_of_the_window() {
    let (small, large) = (colored(9, 9, "250 0 0"), colored(120, 40, "69 33 205"));
    let markup = format!("{WIDE}<script>{LOOK}</script>");
    let made = format!("<!doctype html><title>Seen</title><body style='margin:0'><script>{LOOK}document.body.innerHTML=\"<picture><source media='(min-width:700px)' srcset='/large.ppm 2x'><img id=i src=/small.ppm></picture>\"</script>");
    for (what, page) in [("markup", &markup), ("a script", &made)] {
        both(|app| {
            let site = Site::new(&[("/page", page), ("/small.ppm", &small), ("/large.ppm", &large)]);
            site.open(app, "/page");
            wait(app, what, |app| app.document.title == "Seen i:small.ppm 9x9");
            settled(app);
            assert!(!site.seen("/large.ppm"), "{what}");
            app.resize(800, 480);
            wait(app, "the large file", |app| app.document.title == "Seen i:small.ppm 9x9 i:large.ppm 60x20" && area(app, 0x4521cd) == 60 * 20);
            settled(app);
            app.resize(820, 480);
            settled(app);
            assert_eq!(app.document.title, "Seen i:small.ppm 9x9 i:large.ppm 60x20", "{what}: the same choice");
            app.resize(640, 480);
            wait(app, "the small file", |app| app.document.title == "Seen i:small.ppm 9x9 i:large.ppm 60x20 i:small.ppm 9x9" && area(app, 0xfa0000) == 81);
            settled(app);
            app.set_zoom(0.5);
            wait(app, "the zoom", |app| app.document.title.ends_with("i:small.ppm 9x9 i:large.ppm 60x20"));
        });
    }
}

#[test]
fn another_density_of_the_same_file_needs_no_request() {
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><img id=i srcset='/large.ppm 120w' sizes='(min-width:700px) 60px, 30px'><script>{LOOK}</script>");
    let large = colored(120, 40, "69 33 205");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "the picture", |app| app.document.title == "Seen i:large.ppm 30x10");
        settled(app);
        app.resize(800, 480);
        wait(app, "the new density", |app| app.document.title == "Seen i:large.ppm 30x10 i:large.ppm 60x20" && area(app, 0x4521cd) == 60 * 20);
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| *path == "/large.ppm").count(), 1);
    });
}

#[test]
fn a_file_that_fails_after_a_change_of_the_window_leaves_the_picture() {
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><picture><source media='(min-width:700px)' srcset=/none.ppm><img id=i src=/small.ppm></picture><script>{LOOK}</script>");
    let small = colored(9, 9, "250 0 0");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/small.ppm", &small)]);
        site.open(app, "/page");
        wait(app, "the picture", |app| app.document.title == "Seen i:small.ppm 9x9");
        settled(app);
        for width in [800, 820, 640] {
            app.resize(width, 480);
            wait(app, "the request", |_| site.seen("/none.ppm"));
            settled(app);
            assert_eq!((app.document.title.as_str(), area(app, 0xfa0000)), ("Seen i:small.ppm 9x9", 81), "{width}");
        }
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| path.ends_with(".ppm")).count(), 2);
    });
}

#[test]
fn a_picture_follows_the_window_without_scripts() {
    let (small, large) = (colored(9, 9, "250 0 0"), colored(120, 40, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", WIDE), ("/small.ppm", &small), ("/large.ppm", &large)]);
        app.resize(640, 480);
        app.scripts_enabled = false;
        app.navigate_location(navigation::address(&format!("http://{}/page", site.address), &Location::home()).unwrap(), true);
        wait(app, "the small file", |app| area(app, 0xfa0000) == 81);
        settled(app);
        assert!(!app.scripts_enabled && app.scripting.is_none());
        app.resize(800, 480);
        wait(app, "the large file", |app| area(app, 0x4521cd) == 60 * 20 && area(app, 0xfa0000) == 0);
        app.resize(640, 480);
        wait(app, "the small file again", |app| area(app, 0xfa0000) == 81);
    });
}

#[test]
fn a_change_of_a_script_wins_over_a_file_for_the_window() {
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><picture><source id=s media='(min-width:700px)' srcset=/held.ppm><img id=i src=/small.ppm></picture><script>{LOOK}\
        var n=0;setInterval(function(){{if(!n&&innerWidth>850&&!document.getElementById('i').complete){{n=1;document.getElementById('s').srcset='/large.ppm'}}}},20)</script>");
    let (small, held, large) = (colored(9, 9, "250 0 0"), colored(5, 5, "1 2 3"), colored(120, 40, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/held.ppm", &held), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "the picture", |app| app.document.title == "Seen i:small.ppm 9x9");
        app.resize(800, 480);
        wait(app, "the held request", |_| site.seen("/held.ppm"));
        app.resize(900, 480);
        wait(app, "the file of the script", |app| app.document.title == "Seen i:small.ppm 9x9 i:large.ppm 120x40");
        site.release();
        for _ in 0..30 { turn(app); std::thread::sleep(Duration::from_millis(3)); }
        assert_eq!((app.document.title.as_str(), area(app, 0x010203)), ("Seen i:small.ppm 9x9 i:large.ppm 120x40", 0));
    });
}

#[test]
fn stop_leaves_the_shown_picture() {
    let page = WIDE.replace("'/large.ppm 2x'", "/held.ppm");
    let (small, held) = (colored(9, 9, "250 0 0"), colored(60, 20, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/held.ppm", &held)]);
        site.open(app, "/page");
        wait(app, "the small file", |app| area(app, 0xfa0000) == 81);
        settled(app);
        app.resize(800, 480);
        wait(app, "the held request", |app| site.seen("/held.ppm") && app.is_loading());
        app.stop_loading();
        site.release();
        for _ in 0..30 { turn(app); std::thread::sleep(Duration::from_millis(3)); }
        assert!(!app.is_loading());
        assert_eq!((area(app, 0xfa0000), area(app, 0x4521cd)), (81, 0));
    });
}

#[test]
fn a_window_that_changes_while_the_page_loads_counts_after_the_load() {
    let page = format!("{WIDE}<img src=/held.ppm><script>{LOOK}</script>");
    let (small, held, large) = (colored(9, 9, "250 0 0"), colored(5, 5, "1 2 3"), colored(120, 40, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/held.ppm", &held), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "the held file", |_| site.seen("/held.ppm"));
        app.resize(800, 480);
        for _ in 0..30 { turn(app); std::thread::sleep(Duration::from_millis(3)); }
        assert!(app.is_loading() && !site.seen("/large.ppm"));
        site.release();
        wait(app, "the large file", |app| area(app, 0x4521cd) == 60 * 20 && app.document.title.ends_with("i:large.ppm 60x20"));
    });
}

#[test]
fn a_picture_and_a_style_sheet_see_the_same_window() {
    let page = "<!doctype html><style>div{width:50px;height:10px}@media(min-width:640px){div{background:rgb(1, 2, 250)}}</style><div></div><picture><source media='(min-width:640px)' srcset=/large.ppm><img src=/small.ppm></picture>";
    let (small, large) = (colored(9, 9, "250 0 0"), colored(60, 20, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", page), ("/small.ppm", &small), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "both at 640 pixels", |app| area(app, 0x0102fa) == 500 && area(app, 0x4521cd) == 60 * 20);
        settled(app);
        app.resize(639, 480);
        wait(app, "none at 639 pixels", |app| area(app, 0x0102fa) == 0 && area(app, 0xfa0000) == 81);
    });
    // 640 pixels are 581.8 of the page at this zoom, for its first files too.
    let page = page.replace("640px", "581.5px");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/large.ppm", &large)]);
        app.set_zoom(1.1);
        site.open(app, "/page");
        wait(app, "both at 581.8 pixels", |app| area(app, 0x0102fa) > 500 && area(app, 0x4521cd) > 60 * 20);
        settled(app);
        assert!(!site.seen("/small.ppm"));
        app.resize(639, 480);
        wait(app, "none at 580.9 pixels", |app| area(app, 0x0102fa) == 0 && area(app, 0xfa0000) > 81);
    });
}

/// Images that say in the title what they hear, also outside of the document.
const HEAR: &str = "function hear(i,id){i.id=id;i.onload=i.onerror=function(event){document.title+=' '+id+':'+event.type+' '+i.naturalWidth+'x'+i.naturalHeight+(i.isConnected?' in':' out')};return i}\
    function wide(run){var timer=setInterval(function(){if(innerWidth<700)return;clearInterval(timer);try{run()}catch(error){document.title+=' '+error}},20)}";

fn heard(script: &str) -> String {
    format!("<!doctype html><title>Seen</title><body style='margin:0'><script>{HEAR}onload=function(){{document.title+=' page'}};{script}</script>")
}

fn count(site: &Site, path: &str) -> usize { site.requests.lock().unwrap().iter().filter(|request| *request == path).count() }

#[test]
fn an_image_outside_of_the_document_loads_and_shows_the_same_file_when_it_enters() {
    let large = colored(120, 40, "69 33 205");
    const ENTER: &str = "wide(function(){document.body.append(i);if(!i.complete||i.naturalWidth<60)throw 'not there'})";
    for (what, script, expected) in [
        ("the constructor", "var i=hear(new Image,'i');i.src='/large.ppm';", " i:load 120x40 out"),
        ("an element", "var i=hear(document.createElement('img'),'i');i.setAttribute('srcset','/large.ppm 2x');", " i:load 60x20 out"),
        ("written markup", "var d=document.createElement('div');d.innerHTML='<img src=/large.ppm>';var i=hear(d.firstChild,'i');", " i:load 120x40 out"),
        ("a copy", "var t=document.createElement('template');t.innerHTML='<img src=/large.ppm>';var i=hear(document.importNode(t.content,true).firstChild,'i');", " i:load 120x40 out"),
    ] {
        let page = heard(&format!("{script}{ENTER}"));
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/large.ppm", &large)]);
            site.open(app, "/page");
            // The page is loaded when its images are.
            wait(app, what, |app| app.document.title.ends_with(" page"));
            settled(app);
            assert_eq!(app.document.title, format!("Seen{expected} page"), "{what}");
            assert_eq!((count(&site, "/large.ppm"), area(app, 0x4521cd), app.images.len()), (1, 0, 0), "{what}");
            let size = if expected.contains("60") { 60 * 20 } else { 120 * 40 };
            assert_eq!(app.dynamic_images.as_ref().unwrap().kept().len(), 1, "{what}");
            app.resize(800, 480);
            wait(app, "its pixels", |app| area(app, 0x4521cd) == size);
            settled(app);
            assert_eq!(app.document.title, format!("Seen{expected} page"), "{what}: no second event");
            assert_eq!(count(&site, "/large.ppm"), 1, "{what}: no second request");
            assert!(app.dynamic_images.as_ref().unwrap().kept().is_empty(), "{what}");
        });
    }
}

#[test]
fn a_page_uses_images_outside_of_the_document_as_it_likes() {
    let (large, small) = (colored(120, 40, "69 33 205"), colored(9, 9, "250 0 0"));
    for (what, script, expected, blue, red, requests) in [
        ("shown by its own event", "var i=new Image;hear(i,'i');var say=i.onload;i.onload=function(event){document.body.append(i);say(event)};i.src='/large.ppm';",
            " i:load 120x40 in page", 4800, 0, [1, 0]),
        ("in the document before its file", "var i=hear(new Image,'i');i.src='/large.ppm';document.body.append(i);", " i:load 120x40 in page", 4800, 0, [1, 0]),
        ("only the last of two files", "var i=hear(new Image,'i');i.src='/large.ppm';i.src='/small.ppm';", " i:load 9x9 out page", 0, 0, [0, 1]),
        ("a missing file", "var i=hear(new Image,'i');i.src='/none.ppm';", " i:error 0x0 out page", 0, 0, [0, 0]),
        ("a file that is no picture", "var i=hear(new Image,'i');i.src='/page';", " i:error 0x0 out page", 0, 0, [0, 0]),
        ("one after the other in one image", "var i=new Image;i.onload=function(){document.title+=' '+i.naturalWidth;i.onload=function(){document.title+=' '+i.naturalWidth;document.body.append(i)};i.src='/small.ppm'};i.src='/large.ppm';",
            " 120 9 page", 0, 81, [1, 1]),
        ("a new file on the way in", "var i=hear(new Image,'i');i.src='/large.ppm';wide(function(){i.src='/small.ppm';document.body.append(i)});", " i:load 120x40 out page i:load 9x9 in", 0, 81, [1, 1]),
        ("out again with another file", "document.body.innerHTML='<img id=i src=/large.ppm>';var i=hear(document.getElementById('i'),'i');wide(function(){i.remove();i.src='/small.ppm'});",
            " i:load 120x40 in page i:load 9x9 out", 0, 0, [1, 1]),
        ("in and out at once", "var i=hear(new Image,'i');i.src='/large.ppm';wide(function(){document.body.append(i);i.remove();document.title+=' '+i.complete+i.naturalWidth});", " i:load 120x40 out page true120", 0, 0, [1, 0]),
        ("a template", "var t=document.createElement('template');t.innerHTML='<img src=/large.ppm>';", " page", 0, 0, [0, 0]),
    ] {
        let page = heard(script);
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/large.ppm", &large), ("/small.ppm", &small)]);
            site.open(app, "/page");
            wait(app, what, |app| app.document.title.contains(" page"));
            settled(app);
            app.resize(800, 480);
            settled(app);
            wait(app, what, |app| app.document.title == format!("Seen{expected}"));
            settled(app);
            assert_eq!(app.document.title, format!("Seen{expected}"), "{what}");
            assert_eq!((area(app, 0x4521cd), area(app, 0xfa0000)), (blue, red), "{what}");
            assert_eq!([count(&site, "/large.ppm"), count(&site, "/small.ppm")], requests, "{what}");
        });
    }
}

#[test]
fn an_image_outside_of_the_document_does_not_hold_up_the_pictures_of_the_page() {
    let page = heard("var a=hear(new Image,'a');a.src='/held.ppm';document.body.append(hear(new Image,'b'));document.getElementById('b').src='/large.ppm';");
    let large = colored(120, 40, "69 33 205");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held.ppm", PICTURE), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "the picture of the page", |app| app.document.title == "Seen b:load 120x40 in" && area(app, 0x4521cd) == 4800);
        // The other request has a thread of its own and can come later.
        wait(app, "the other request", |_| site.seen("/held.ppm"));
        site.release();
        wait(app, "the other image", |app| app.document.title == "Seen b:load 120x40 in a:load 1x1 out page");
    });
}

#[test]
fn an_image_whose_file_had_to_go_asks_again_without_another_event() {
    let page = heard("var i=hear(new Image,'i');i.src='/large.ppm';wide(function(){document.body.append(i)});");
    let large = colored(120, 40, "69 33 205");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "its file", |app| app.document.title.ends_with(" page"));
        settled(app);
        app.dynamic_images.as_ref().unwrap().drop_kept();
        app.resize(800, 480);
        wait(app, "its pixels", |app| area(app, 0x4521cd) == 4800);
        settled(app);
        assert_eq!((app.document.title.as_str(), count(&site, "/large.ppm")), ("Seen i:load 120x40 out page", 2));
    });
}

#[test]
fn a_page_takes_the_files_of_its_images_with_it() {
    let page = heard("var i=hear(new Image,'i');i.src='/large.ppm';");
    let large = colored(120, 40, "69 33 205");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/next", "<!doctype html><title>Next</title>"), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "its file", |app| app.document.title.ends_with(" page"));
        settled(app);
        assert_eq!(app.dynamic_images.as_ref().unwrap().kept().len(), 1);
        site.open(app, "/next");
        wait(app, "the next page", |app| app.document.title == "Next");
        settled(app);
        assert!(app.dynamic_images.as_ref().is_none_or(|worker| worker.kept().is_empty()));
    });
}

#[test]
fn an_image_outside_of_the_document_follows_the_window_and_enters_with_its_last_file() {
    let page = heard("var p=document.createElement('picture');p.innerHTML=\"<source media='(min-width:700px)' srcset='/large.ppm 2x'><img src=/small.ppm>\";var i=hear(p.lastChild,'i');\
        var timer=setInterval(function(){if(innerWidth<850)return;clearInterval(timer);document.body.append(p)},20);");
    let (large, small) = (colored(120, 40, "69 33 205"), colored(9, 9, "250 0 0"));
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/large.ppm", &large), ("/small.ppm", &small)]);
        site.open(app, "/page");
        wait(app, "its first file", |app| app.document.title == "Seen i:load 9x9 out page");
        settled(app);
        app.resize(800, 480);
        wait(app, "the file for a wider window", |app| app.document.title == "Seen i:load 9x9 out page i:load 60x20 out");
        settled(app);
        assert_eq!((area(app, 0x4521cd), area(app, 0xfa0000), app.images.len()), (0, 0, 0));
        app.resize(900, 480);
        wait(app, "its pixels", |app| area(app, 0x4521cd) == 60 * 20);
        settled(app);
        assert_eq!((app.document.title.as_str(), area(app, 0xfa0000)), ("Seen i:load 9x9 out page i:load 60x20 out", 0));
        assert_eq!([count(&site, "/small.ppm"), count(&site, "/large.ppm")], [1, 1]);
    });
}

#[test]
fn a_page_shows_a_picture_once_it_is_decoded() {
    const TELL: &str = "function tell(promise,name){return promise.then(function(value){document.title+=' '+name+':'+value},function(error){document.title+=' '+name+':'+error.name})}\
        function wide(run){var timer=setInterval(function(){if(innerWidth<700)return;clearInterval(timer);run()},20)}";
    let large = colored(120, 40, "69 33 205");
    for (what, body, script, held, end, shown) in [
        ("an image outside of the document", "", "var i=new Image;i.src='/large.ppm';tell(i.decode(),'i').then(function(){document.body.append(i)});", "", " i:undefined", 4800),
        ("an image of the markup", "<img id=i src=/large.ppm>", "tell(document.getElementById('i').decode(),'i');", "", " i:undefined", 4800),
        ("a missing file", "", "var i=new Image;i.src='/none.ppm';tell(i.decode(),'i');", "", " i:EncodingError", 0),
        ("a file that is no picture", "", "var i=new Image;i.src='/page';tell(i.decode(),'i');", "", " i:EncodingError", 0),
        ("after its event", "", "var i=new Image;i.onload=function(){document.title+=' load';tell(i.decode(),'later')};i.src='/large.ppm';tell(i.decode(),'i');", "", " load i:undefined later:undefined", 0),
        ("another file on the way", "", "var i=new Image;i.src='/held.ppm';tell(i.decode(),'i');wide(function(){i.src='/large.ppm';tell(i.decode(),'next')});", "/held.ppm", " i:EncodingError next:undefined", 0),
        ("a page that stops", "", "var i=new Image;i.src='/held.ppm';tell(i.decode(),'i');wide(function(){window.stop()});", "/held.ppm", " i:EncodingError", 0),
    ] {
        let page = format!("<!doctype html><title>Seen</title><body style='margin:0'>{body}<script>{TELL}{script}</script>");
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/large.ppm", &large), ("/held.ppm", PICTURE)]);
            site.open(app, "/page");
            if !held.is_empty() {
                wait(app, what, |_| site.seen(held));
                app.resize(800, 480);
            }
            wait(app, what, |app| app.document.title.len() >= "Seen".len() + end.len());
            assert_eq!(app.document.title, format!("Seen{end}"), "{what}");
            site.release();
            wait(app, what, |app| area(app, 0x4521cd) == shown);
            settled(app);
            assert_eq!((app.document.title.as_str(), area(app, 0x4521cd)), (format!("Seen{end}").as_str(), shown), "{what}");
        });
    }
}

#[test]
fn a_page_shows_images_with_crossorigin_of_another_server() {
    let large = colored(120, 40, "69 33 205");
    let assets = Site::new(&[("/shared/large.ppm", &large), ("/large.ppm", &large), ("/shared/small.ppm", PICTURE)]);
    let other = format!("http://localhost:{}", assets.address.port());
    for (what, body, area_shown, asked) in [
        ("an image of the markup", "<img crossorigin src=OTHER/shared/large.ppm>", 4800, &["/shared/large.ppm"][..]),
        ("without a grant", "<img crossorigin src=OTHER/large.ppm>", 0, &["/large.ppm"][..]),
        ("with credentials for every page", "<img crossorigin=use-credentials src=OTHER/shared/large.ppm>", 0, &["/shared/large.ppm"][..]),
        ("with and without", "<img crossorigin src=OTHER/shared/large.ppm><img src=OTHER/shared/large.ppm>", 9600, &["/shared/large.ppm", "/shared/large.ppm"][..]),
        ("an image of a script", "<script>var i=new Image;i.crossOrigin='anonymous';i.src='OTHER/shared/large.ppm';i.decode().then(function(){document.body.append(i)})</script>", 4800, &["/shared/large.ppm"][..]),
        ("a wider window", "<picture><source media='(min-width: 700px)' srcset=OTHER/shared/large.ppm><img crossorigin src=OTHER/shared/small.ppm></picture>", 4800, &["/shared/large.ppm", "/shared/small.ppm"][..]),
    ] {
        let page = format!("<!doctype html><title>Seen</title><meta http-equiv=Content-Security-Policy content=\"img-src 'self' {other}\"><body style='margin:0'>{}", body.replace("OTHER", &other));
        both(|app| {
            assets.requests.lock().unwrap().clear();
            assets.heads.lock().unwrap().clear();
            let site = Site::new(&[("/page", &page)]);
            site.open(app, "/page");
            if what == "a wider window" {
                wait(app, what, |app| assets.seen("/shared/small.ppm") && app.test_page_loaded());
                app.resize(800, 480);
            }
            wait(app, what, |app| assets.requests.lock().unwrap().len() >= asked.len() && area(app, 0x4521cd) == area_shown);
            settled(app);
            let mut requests = assets.requests.lock().unwrap().clone();
            requests.sort();
            assert_eq!((area(app, 0x4521cd), requests), (area_shown, asked.iter().map(|path| (*path).to_owned()).collect()), "{what}");
            let own = Some(format!("http://{}", site.address));
            let marked = asked.iter().flat_map(|path| assets.sent(path, "Origin")).filter(|origin| *origin == own).count();
            // Without the attribute the page is not named.
            assert_eq!(marked, if what == "with and without" { 2 } else { asked.len() }, "{what}");
        });
    }
}

#[test]
fn a_page_tells_its_images_the_referrer_that_it_allows() {
    const FULL: &str = "PAGE/page?x=1";
    for (what, body, expected) in [
        ("a page without a policy", "<img src=/a.ppm>", &[("/a.ppm", &[Some(FULL)][..])][..]),
        ("a policy between two images", "<img src=/a.ppm><meta name=referrer content=no-referrer><img src=/b.ppm>", &[("/a.ppm", &[Some(FULL)]), ("/b.ppm", &[None])]),
        ("an attribute", "<meta name=referrer content=no-referrer><img referrerpolicy=origin src=/a.ppm>", &[("/a.ppm", &[Some("PAGE/")])]),
        ("an image of a script", "<meta name=referrer content=origin><script>new Image().src='/a.ppm';var i=new Image;i.referrerPolicy='no-referrer';i.src='/b.ppm'</script>", &[("/a.ppm", &[Some("PAGE/")]), ("/b.ppm", &[None])]),
        ("written markup", "<meta name=referrer content=origin><div id=d></div><script>document.getElementById('d').innerHTML='<img src=/a.ppm><img referrerpolicy=no-referrer src=/b.ppm>'</script>", &[("/a.ppm", &[Some("PAGE/")]), ("/b.ppm", &[None])]),
        ("a changed attribute", "<img id=i src=/a.ppm><script>addEventListener('load',function(){var i=document.getElementById('i');i.referrerPolicy='no-referrer';i.src='/b.ppm'})</script>", &[("/a.ppm", &[Some(FULL)]), ("/b.ppm", &[None])]),
        // The page has this file already.
        ("nothing but the attribute", "<script>var i=new Image;i.onload=function(){i.onload=null;i.referrerPolicy='no-referrer';new Image().src='/b.ppm'};i.src='/a.ppm'</script>", &[("/a.ppm", &[Some(FULL)]), ("/b.ppm", &[Some(FULL)])]),
        ("a wider window", "<picture><source media='(min-width: 700px)' srcset=/b.ppm><img referrerpolicy=origin src=/a.ppm></picture>", &[("/a.ppm", &[Some("PAGE/")]), ("/b.ppm", &[Some("PAGE/")])]),
        ("a background", "<div style='width:9px;height:9px;background:url(/a.ppm)'></div>", &[("/a.ppm", &[None])]),
    ] {
        let page = format!("<!doctype html><title>Seen</title><body>{body}");
        both(|app| {
            let site = Site::new(&[("/page?x=1", &page), ("/a.ppm", PICTURE), ("/b.ppm", PICTURE)]);
            site.open(app, "/page?x=1");
            if what == "a wider window" {
                wait(app, what, |app| site.seen("/a.ppm") && app.test_page_loaded());
                app.resize(800, 480);
            }
            wait(app, what, |_| expected.iter().all(|(path, values)| site.sent(path, "Referer").len() >= values.len()));
            settled(app);
            for (path, values) in expected {
                let values: Vec<_> = values.iter().map(|value| value.map(|value| value.replace("PAGE", &format!("http://{}", site.address)))).collect();
                assert_eq!(site.sent(path, "Referer"), values, "{what} {path}");
            }
        });
    }
}

#[test]
fn an_image_shows_a_file_again_that_its_page_has_loaded() {
    let (large, small) = (colored(120, 40, "69 33 205"), colored(9, 9, "250 0 0"));
    const NEXT: &str = "var turns=['/small.ppm','/large.ppm','/small.ppm'];var i=hear(new Image,'i');document.body.append(i);\
        i.addEventListener('load',function(){if(turns.length)i.src=turns.shift()});i.src='/large.ppm';";
    for (what, script, expected, blue, red, requests) in [
        ("back and forth", NEXT, " i:load 120x40 in i:load 9x9 in i:load 120x40 in i:load 9x9 in page", 0, 81, [1, 1]),
        ("loaded ahead", "var a=hear(new Image,'a');var i=hear(new Image,'i');document.body.append(i);a.addEventListener('load',function(){i.src='/large.ppm'});a.src='/large.ppm';",
            " a:load 120x40 out i:load 120x40 in page", 4800, 0, [1, 0]),
        ("many at once", "for(var n=0;n<5;n++){var i=hear(new Image,'n'+n);document.body.append(i);i.src='/large.ppm'}",
            " n0:load 120x40 in n1:load 120x40 in n2:load 120x40 in n3:load 120x40 in n4:load 120x40 in page", 5 * 4800, 0, [1, 0]),
        ("another density", "var a=hear(new Image,'a');var i=hear(new Image,'i');document.body.append(i);a.addEventListener('load',function(){i.srcset='/large.ppm 2x'});a.src='/large.ppm';",
            " a:load 120x40 out i:load 60x20 in page", 1200, 0, [1, 0]),
        ("another mode", "var a=hear(new Image,'a');var i=hear(new Image,'i');i.crossOrigin='';document.body.append(i);a.addEventListener('load',function(){i.src='/large.ppm'});a.src='/large.ppm';",
            " a:load 120x40 out i:load 120x40 in page", 4800, 0, [2, 0]),
        ("a file that failed", "var i=hear(new Image,'i');var again=true;i.addEventListener('error',function(){if(again){again=false;i.src='/none.ppm'}});i.src='/none.ppm';",
            " i:error 0x0 out i:error 0x0 out page", 0, 0, [0, 0]),
    ] {
        let page = heard(script);
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/large.ppm", &large), ("/small.ppm", &small)]);
            site.open(app, "/page");
            wait(app, what, |app| app.document.title == format!("Seen{expected}"));
            settled(app);
            assert_eq!(app.document.title, format!("Seen{expected}"), "{what}");
            assert_eq!((area(app, 0x4521cd), area(app, 0xfa0000)), (blue, red), "{what}");
            assert_eq!([count(&site, "/large.ppm"), count(&site, "/small.ppm")], requests, "{what}");
            if what == "a file that failed" { assert_eq!(count(&site, "/none.ppm"), 2); }
        });
    }
}

#[test]
fn images_of_scripts_show_the_files_of_the_markup() {
    let (large, small) = (colored(120, 40, "69 33 205"), colored(9, 9, "250 0 0"));
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><img id=i src=/large.ppm><script>{HEAR}var i=document.getElementById('i');\
        wide(function(){{var turns=['/large.ppm'];hear(i,'i');i.addEventListener('load',function(){{if(turns.length)i.src=turns.shift()}});i.src='/small.ppm'}})</script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/next", "<!doctype html><title>Next</title><script></script><body><img src=/small.ppm>"), ("/large.ppm", &large), ("/small.ppm", &small)]);
        site.open(app, "/page");
        wait(app, "the picture of the markup", |app| app.test_page_loaded() && area(app, 0x4521cd) == 4800);
        settled(app);
        app.resize(800, 480);
        wait(app, "both files", |app| app.document.title == "Seen i:load 9x9 in i:load 120x40 in" && area(app, 0x4521cd) == 4800);
        settled(app);
        assert_eq!([count(&site, "/large.ppm"), count(&site, "/small.ppm")], [1, 1]);
        // Another page asks for itself.
        site.open(app, "/next");
        wait(app, "the next page", |app| app.test_page_loaded() && area(app, 0xfa0000) == 81);
        assert_eq!([count(&site, "/large.ppm"), count(&site, "/small.ppm")], [1, 2]);
    });
}

#[test]
fn a_picture_gets_each_file_once_while_the_window_changes_its_size() {
    let markup = format!("{WIDE}<script>{LOOK}</script>");
    let (small, large) = (colored(9, 9, "250 0 0"), colored(120, 40, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", &markup), ("/small.ppm", &small), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "the small file", |app| app.test_page_loaded() && area(app, 0xfa0000) == 81);
        for _ in 0..3 {
            settled(app);
            app.resize(800, 480);
            wait(app, "the large file", |app| area(app, 0x4521cd) == 1200);
            settled(app);
            app.resize(640, 480);
            wait(app, "the small file again", |app| area(app, 0xfa0000) == 81);
        }
        assert_eq!([count(&site, "/large.ppm"), count(&site, "/small.ppm")], [1, 1]);
    });
}

#[test]
fn an_image_in_the_body_of_an_error_is_shown() {
    let (large, small) = (colored(120, 40, "69 33 205"), colored(9, 9, "250 0 0"));
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><script>{HEAR}</script><img id=m src=/gone.ppm><script>hear(document.getElementById('m'),'m');\
        onload=function(){{var i=new Image;hear(i,'i');document.body.append(i);i.src='/gone-too.ppm';hear(new Image,'n').src='/gone.html'}}</script>\
        <div style='width:9px;height:9px;background:url(/gone-behind.ppm)'></div>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/gone.ppm", &large), ("/gone-too.ppm", &small), ("/gone.html", "<p>Gone"), ("/gone-behind.ppm", &colored(9, 9, "1 2 250"))]);
        site.open(app, "/page");
        // The image outside of the document has a thread of its own.
        wait(app, "all files", |app| [" m:load", " i:load", " n:error"].iter().all(|event| app.document.title.contains(event)) && area(app, 0x0102fa) == 81);
        settled(app);
        let title = app.document.title.replace(" n:error 0x0 out", "");
        assert_eq!((title.as_str(), app.document.title.len() - title.len()), ("Seen m:load 120x40 in i:load 9x9 in", 16));
        assert_eq!((area(app, 0x4521cd), area(app, 0xfa0000)), (4800, 81));
        assert!(app.events.iter().any(|event| event.contains("HTTP 404")), "{:?}", app.events);
    });
}

#[test]
fn a_page_shows_images_that_another_server_takes_over() {
    let (large, small, last) = (colored(120, 40, "69 33 205"), colored(9, 9, "250 0 0"), colored(9, 9, "1 2 250"));
    both(|app| {
        let assets = Site::new(&[("/shared/large.ppm", &large), ("/shared/small.ppm", &small), ("/shared/last.ppm", &last)]);
        let other = Site::new(&[]);
        let away = |path: &str| format!("http://localhost:{}{path}", assets.address.port());
        // The page names its servers, because they are not public ones.
        let page = format!("<!doctype html><title>Seen</title><meta http-equiv=content-security-policy content=\"default-src 'self' 'unsafe-inline'; img-src 'self' localhost:{}\">\
            <body style='margin:0'><script>{HEAR}</script><img id=m src=/to/large><script>hear(document.getElementById('m'),'m');\
            onload=function(){{var i=new Image;hear(i,'i');document.body.append(i);i.src='/to/small';hear(new Image,'n').src='/to/closed'}}</script>\
            <div style='width:9px;height:9px;background:url(/to/last)'></div>", assets.address.port());
        let site = Site::new(&[("/page", &page), ("/to/large", &away("/shared/large.ppm")), ("/to/small", &away("/shared/small.ppm")), ("/to/last", &away("/shared/last.ppm")),
            ("/to/closed", &format!("http://localhost:{}/shared/large.ppm", other.address.port()))]);
        site.open(app, "/page");
        wait(app, "all files", |app| [" m:load", " i:load", " n:error"].iter().all(|event| app.document.title.contains(event)) && area(app, 0x0102fa) == 81);
        settled(app);
        assert_eq!((area(app, 0x4521cd), area(app, 0xfa0000)), (4800, 81));
        assert!(other.requests.lock().unwrap().is_empty());
    });
}

#[test]
fn lazy_images_arrive_while_the_reader_scrolls_and_do_not_hold_the_load_event() {
    let (near, far, added) = (colored(30, 30, "69 33 205"), colored(20, 20, "250 0 0"), colored(10, 10, "1 2 250"));
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><script>{HEAR}onload=function(){{document.title+=' window'}}</script>\
        <img id=n loading=lazy width=30 height=30 src=/held-near.ppm><img id=h loading=lazy style='display:none' src=/hidden.ppm><div style='height:4000px'></div>\
        <img id=f loading=lazy width=20 height=20 src=/far.ppm><script>['n','h','f'].forEach(function(i){{hear(document.getElementById(i),i)}})</script>");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/held-near.ppm", &near), ("/far.ppm", &far), ("/hidden.ppm", &far), ("/added.ppm", &added)]);
        site.open(app, "/page");
        wait(app, "load event", |app| app.document.title.contains(" window") && site.seen("/held-near.ppm"));
        assert!(!app.document.title.contains("n:"), "{}", app.document.title);
        site.release();
        wait(app, "image in the view", |app| app.document.title.contains(" n:load") && shows(app, 0x4521cd));
        settled(app);
        assert!(!site.seen("/far.ppm") && !site.seen("/hidden.ppm"), "{:?}", site.requests.lock().unwrap());
        app.key(0x23, false, true, false);
        wait(app, "image at the end", |app| app.document.title.contains(" f:load") && area(app, 0xfa0000) == 400);
        assert!(!site.seen("/hidden.ppm"));
        assert_eq!(count(&site, "/far.ppm"), 1);
    });
}

#[test]
fn a_lazy_image_of_a_script_chooses_in_the_window_that_reaches_it() {
    let (large, small) = (colored(40, 40, "69 33 205"), colored(20, 20, "250 0 0"));
    let page = "<!doctype html><title>Seen</title><body style='margin:0'><div id=space style='height:4000px'></div><script>onload=function(){\
        var i=new Image;i.id='i';i.loading='lazy';i.sizes='(min-width:700px) 40px, 20px';i.srcset='/small.ppm 20w, /large.ppm 40w';document.body.append(i);document.title='ready'};\
        onkeydown=function(){document.getElementById('space').style.height='20px'}</script>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/small.ppm", &small), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "page", |app| app.document.title == "ready");
        settled(app);
        app.resize(900, 480);
        settled(app);
        assert_eq!(count(&site, "/small.ppm") + count(&site, "/large.ppm"), 0);
        app.key(0x41, false, false, false);
        wait(app, "image that came into the view", |app| area(app, 0x4521cd) == 1600);
        assert_eq!((count(&site, "/small.ppm"), count(&site, "/large.ppm")), (0, 1));
    });
}

#[test]
fn a_page_without_scripts_asks_for_lazy_images_at_once() {
    let far = colored(20, 20, "250 0 0");
    both(|app| {
        let site = Site::new(&[("/page", "<!doctype html><title>Seen</title><div style='height:4000px'></div><img loading=lazy src=/far.ppm>"), ("/far.ppm", &far)]);
        app.resize(640, 480);
        app.scripts_enabled = false;
        app.navigate_location(navigation::address(&format!("http://{}/page", site.address), &Location::home()).unwrap(), true);
        wait(app, "far image", |_| site.seen("/far.ppm"));
    });
}

#[test]
fn a_script_gives_the_style_sheet_a_picture_in_a_custom_property() {
    let picture = colored(20, 20, "69 33 205");
    let page = "<!doctype html><title>Seen</title><style>#a{width:20px;height:20px;background:var(--picture)}</style><body><div id=a></div><div id=b style='width:20px;height:20px'></div>\
        <script>onkeydown=function(){document.getElementById('a').style.setProperty('--picture','url(\"/one.ppm?a;b\")');\
        document.getElementById('b').style.cssText+=';--a\\\\ b: url(/two.ppm);background:var(--a\\\\ b)'}</script>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/one.ppm?a;b", &picture), ("/two.ppm", &picture)]);
        site.open(app, "/page");
        settled(app);
        assert_eq!(area(app, 0x4521cd), 0);
        app.key(0x41, false, false, false);
        wait(app, "both pictures", |app| area(app, 0x4521cd) == 800);
    });
}

#[test]
fn an_image_with_automatic_sizes_asks_for_the_file_of_its_width() {
    let (large, small) = (colored(40, 40, "69 33 205"), colored(20, 20, "250 0 0"));
    let page = "<!doctype html><title></title><body style='margin:0'><script>addEventListener('load',function(event){if(event.target.id)document.title+=event.target.currentSrc.slice(-9)},true);\
        onkeydown=function(event){document.getElementById('i').style.width=event.key==='A'||event.key==='a'?'40px':'10px'}</script>\
        <img id=i loading=lazy sizes=auto style='width:20px;height:40px' srcset='/small.ppm 20w, /large.ppm 40w'>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/small.ppm", &small), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "small file", |app| area(app, 0xfa0000) == 800 && app.document.title == "small.ppm");
        settled(app);
        assert_eq!((count(&site, "/small.ppm"), count(&site, "/large.ppm")), (1, 0));
        app.key(0x41, false, false, false);
        wait(app, "large file", |app| area(app, 0x4521cd) == 1600 && app.document.title == "small.ppmlarge.ppm");
        app.key(0x42, false, false, false);
        wait(app, "narrow image", |app| area(app, 0x4521cd) == 400);
        settled(app);
        assert_eq!((count(&site, "/small.ppm"), count(&site, "/large.ppm")), (1, 1));
        assert_eq!(app.document.title, "small.ppmlarge.ppm");
    });
}

#[test]
fn a_picture_takes_its_size_from_the_source_that_the_window_chooses() {
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><picture><source id=s media='(min-width:700px)' srcset='/large.ppm 2x' width=100 height=50><img id=i src=/small.ppm width=30 height=20></picture>\
        <script>{LOOK}var i=document.getElementById('i'),s=document.getElementById('s');onkeydown=function(){{s.setAttribute('width','70');document.title+=' '+i.width+'x'+i.height+' '+i.offsetWidth+'x'+i.offsetHeight}}</script>");
    let (small, large) = (colored(9, 9, "250 0 0"), colored(120, 40, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "the size of the image", |app| area(app, 0xfa0000) == 30 * 20);
        settled(app);
        app.resize(800, 480);
        wait(app, "the size of the source", |app| area(app, 0x4521cd) == 100 * 50);
        app.key(0x41, false, false, false);
        wait(app, "a new width of the source", |app| area(app, 0x4521cd) == 70 * 50);
        assert!(app.document.title.ends_with(" 70x50 70x50"), "{}", app.document.title);
        app.resize(640, 480);
        wait(app, "the size of the image again", |app| area(app, 0xfa0000) == 30 * 20);
    });
}

#[test]
fn a_stopped_page_follows_the_window_when_it_goes_on() {
    let (small, large) = (colored(9, 9, "250 0 0"), colored(120, 40, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", WIDE), ("/small.ppm", &small), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "the small file", |app| area(app, 0xfa0000) == 81);
        settled(app);
        app.stop_loading();
        let stopped = app.native_page_stopped();
        app.resize(800, 480);
        if stopped {
            go_on(app, 150);
            assert!(!site.seen("/large.ppm"));
            assert_eq!(area(app, 0xfa0000), 81);
        } else {
            wait(app, "the request for the large file", |app| site.seen("/large.ppm") && area(app, 0xfa0000) != 81);
        }
        // A page that Stop has halted goes on with the next key.
        app.key(0x41, false, false, false);
        wait(app, "the large file", |app| area(app, 0x4521cd) == 60 * 20);
        assert!(!app.native_page_stopped());
    });
}

#[test]
fn an_image_of_the_markup_that_moves_needs_no_second_request() {
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><picture><source srcset=/large.ppm><img id=i src=/small.ppm></picture><p id=p></p><script>{LOOK}onkeydown=function(){{var i=document.getElementById('i');(i.parentNode.id=='p'?document.querySelector('picture'):document.getElementById('p')).append(i)}}</script>");
    let (small, large) = (colored(9, 9, "250 0 0"), colored(60, 20, "69 33 205"));
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/large.ppm", &large)]);
        site.open(app, "/page");
        wait(app, "the source", |app| area(app, 0x4521cd) == 60 * 20);
        settled(app);
        assert!(!site.seen("/small.ppm"));
        app.key(0x41, false, false, false);
        wait(app, "the own file", |app| area(app, 0xfa0000) == 81);
        settled(app);
        app.key(0x41, false, false, false);
        wait(app, "the source again", |app| area(app, 0x4521cd) == 60 * 20);
        settled(app);
        assert_eq!((count(&site, "/small.ppm"), count(&site, "/large.ppm")), (1, 1));
    });
}

#[test]
fn a_source_that_a_script_changes_counts_for_the_image_after_it() {
    let source = "var s=document.createElement('source');s.srcset='/large.ppm';s.setAttribute('width','30');s.setAttribute('height','10');document.getElementById('p').prepend(s)";
    let (small, large) = (colored(9, 9, "250 0 0"), colored(60, 20, "69 33 205"));
    let (large_seen, small_seen) = ((300, 0, "Seen i:large.ppm 60x20"), (0, 81, "Seen i:small.ppm 9x9"));
    for (before, script, (large_area, small_area, title)) in [
        ("", source.to_owned(), large_seen),
        ("", format!("{source};s.media='print'"), small_seen),
        ("<source srcset=/large.ppm>", "document.querySelector('source').remove()".into(), small_seen),
        ("<source srcset=/small.ppm width=30 height=10>", "document.querySelector('source').srcset='/large.ppm'".into(), large_seen),
    ] {
        for rest in ["", "<script src=/held.js></script>"] {
            let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><script>{LOOK}</script><picture id=p>{before}<script>{script}</script><img id=i src=/small.ppm></picture>{rest}");
            both(|app| {
                let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/large.ppm", &large), ("/held.js", "")]);
                site.open(app, "/page");
                wait(app, &script, |app| (area(app, 0x4521cd), area(app, 0xfa0000)) == (large_area, small_area));
                go_on(app, 30);
                site.release();
                settled(app);
                // The loader may ask for the file of the markup, but the page
                // learns only of the one that the image has chosen, and once.
                assert_eq!(app.document.title, title, "{script}{rest}");
            });
        }
    }
}

#[test]
fn images_come_in_the_order_of_their_priority() {
    let page = "<!doctype html><title>Wait</title><body><script>var first=new Image;first.src='/held.ppm';\
        function add(name,priority,late){var i=new Image;if(!late)i.fetchPriority=priority;i.src='/'+name+'.ppm';if(late)i.setAttribute('fetchpriority',priority);return i}\
        var n=0;setInterval(function(){if(!n&&innerWidth>700){n=1;var list=[add('auto','auto'),add('low','low'),add('high','high')];setTimeout(function(){\
            list.push(add('later-low','low'),add('later','unknown'),add('later-high','HIGH',true));list.forEach(function(i){i.onload=function(){if(list.every(function(i){return i.complete}))document.title='All'}})},0)}},20)</script>";
    let file = colored(1, 1, "1 1 1");
    both(|app| {
        let site = Site::new(&[("/page", page), ("/held.ppm", &file), ("/auto.ppm", &file), ("/low.ppm", &file), ("/high.ppm", &file), ("/later-low.ppm", &file), ("/later.ppm", &file), ("/later-high.ppm", &file)]);
        site.open(app, "/page");
        wait(app, "the first request", |_| site.seen("/held.ppm"));
        app.resize(800, 480);
        for _ in 0..100 { turn(app); }
        site.release();
        wait(app, "all files", |app| app.document.title == "All");
        let requests: Vec<_> = site.requests.lock().unwrap().iter().filter(|path| path.ends_with(".ppm")).cloned().collect();
        assert_eq!(requests, ["/held.ppm", "/high.ppm", "/later-high.ppm", "/auto.ppm", "/later.ppm", "/low.ppm", "/later-low.ppm"]);
    });
}

#[test]
fn a_wider_window_asks_for_the_files_in_the_order_of_their_priority() {
    let picture = |name: &str, priority: &str| format!("<picture><source media='(min-width:700px)' srcset=/{name}.ppm><img fetchpriority={priority} src=/small.ppm></picture>");
    let page = format!("<!doctype html><title>Page</title><body>{}{}{}{}", picture("low", "low"), picture("auto", "auto"), picture("high", "high"), picture("other", "fast"));
    let file = colored(2, 2, "1 2 3");
    both(|app| {
        let site = Site::new(&[("/page", &page), ("/small.ppm", &file), ("/low.ppm", &file), ("/auto.ppm", &file), ("/high.ppm", &file), ("/other.ppm", &file)]);
        site.open(app, "/page");
        wait(app, "the page", |app| app.test_page_loaded() && !app.is_loading());
        settled(app);
        app.resize(800, 480);
        wait(app, "all files", |_| site.seen("/low.ppm"));
        let requests: Vec<_> = site.requests.lock().unwrap().iter().filter(|path| path.ends_with(".ppm") && *path != "/small.ppm").cloned().collect();
        assert_eq!(requests, ["/high.ppm", "/auto.ppm", "/other.ppm", "/low.ppm"]);
    });
}

#[test]
fn a_shown_image_stays_until_its_new_file_fails() {
    let page = format!("<!doctype html><title>Seen</title><body style='margin:0'><img id=i src=/small.ppm><script>{LOOK}var i=document.getElementById('i'),n=0;\
        setInterval(function(){{if(n<1&&innerWidth>700){{n=1;i.src='/held-FILE';document.title='Asked '+look(i)+i.complete}}\
            if(n==1&&i.complete){{n=2;document.title+=' then '+look(i)}}if(n==2&&innerWidth>800){{n=3;i.src='/large.ppm'}}}},20)</script>");
    let (small, large) = (colored(9, 9, "250 0 0"), colored(12, 4, "69 33 205"));
    // One file is missing, and the other one is damaged.
    for file in ["none.ppm", "bad.ppm"] {
        let page = page.replace("FILE", file);
        both(|app| {
            let site = Site::new(&[("/page", &page), ("/small.ppm", &small), ("/held-bad.ppm", "P3\n9 9\n255\n1 2"), ("/large.ppm", &large)]);
            site.open(app, "/page");
            wait(app, "the picture", |app| app.document.title == "Seen i:small.ppm 9x9" && area(app, 0xfa0000) == 81);
            app.resize(750, 480);
            wait(app, "the request", |app| app.document.title.starts_with("Asked") && site.requests.lock().unwrap().iter().any(|path| path.starts_with("/held-")));
            for _ in 0..50 { turn(app); }
            assert_eq!((app.document.title.as_str(), area(app, 0xfa0000)), ("Asked i:small.ppm 9x9false", 81), "{file}");
            site.release();
            wait(app, "the failure", |app| app.document.title.contains("then"));
            settled(app);
            assert_eq!((app.document.title.clone(), area(app, 0xfa0000)), (format!("Asked i:small.ppm 9x9false i:error then i:held-{file} 0x0"), 0), "{file}");
            app.resize(850, 480);
            wait(app, "the next file", |app| app.document.title.ends_with("i:large.ppm 12x4") && area(app, 0x4521cd) == 48);
        });
    }
}

#[test]
fn the_images_of_the_markup_come_in_the_order_of_their_priority() {
    // Three files are requested at the same time. An `input` has no priority.
    let page = "<!doctype html><title>Page</title><body><img fetchpriority=low src=/low-a.ppm><img fetchpriority=LOW src=/low-b.ppm><img fetchpriority=low src=/low-c.ppm>\
        <script>var between=1</script><input type=image fetchpriority=high src=/auto-a.ppm><img src=/auto-b.ppm><img fetchpriority=fast src=/auto-c.ppm>\
        <img fetchpriority=high src=/high-a.ppm><picture><source srcset=/high-b.ppm><img fetchpriority=High src=/none.ppm></picture><img fetchpriority=high src=/high-c.ppm>";
    let names: Vec<_> = ["/low", "/auto", "/high"].iter().flat_map(|kind| ["a", "b", "c"].map(|name| &*format!("{kind}-{name}.ppm").leak())).collect();
    let file = colored(4, 4, "250 0 0");
    both(|app| {
        for scripts in [true, false] {
            let mut files = vec![("/page", page)];
            files.extend(names.iter().map(|&name| (name, file.as_str())));
            let site = Site::new(&files);
            app.resize(640, 480);
            app.scripts_enabled = scripts;
            app.navigate_location(navigation::address(&format!("http://{}/page", site.address), &Location::home()).unwrap(), true);
            wait(app, "the images", |app| !app.is_loading() && area(app, 0xfa0000) == 9 * 16);
            assert_eq!(app.scripts_enabled, scripts);
            let requests: Vec<_> = site.requests.lock().unwrap().iter().filter(|path| path.ends_with(".ppm")).cloned().collect();
            let kinds: Vec<_> = requests.chunks(3).map(|some| {
                let mut some = some.to_vec();
                some.sort();
                some
            }).collect();
            let expected = ["/high", "/auto", "/low"].map(|kind| ["a", "b", "c"].map(|name| format!("{kind}-{name}.ppm")).to_vec());
            assert_eq!(kinds, expected, "scripts {scripts}");
        }
    });
}

#[test]
fn files_of_style_sheets_have_one_kind_of_line_break_and_no_null_characters() {
    let page = "<!doctype html><title>Wait</title><link rel=stylesheet href=/main.css><style>#p{--c:1\r\n2;--d:3\u{c}4}</style><p id=p>Text</p>\
        <script>onload=function(){var s=getComputedStyle(document.getElementById('p'));document.title=['--a','--b','--c','--d','--e','--f','--g','color'].map(function(name){return escape(s.getPropertyValue(name))}).join('|')}</script>";
    let main = "@import\r\n'/other.css';\u{c}#p{--a:1\r\n2\r3\u{c}4\n5\0 6;color:\rrgb(1,2,3);color:\0red}";
    let other = "#p\r{--b:1\r2\0;--e:'a\0b'}\u{c}#p{--f:'open\r;--g:1}";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/main.css", main), ("/other.css", other)]);
        site.open(app, "/page");
        wait(app, "the values", |app| app.document.title.contains('|'));
        assert_eq!(app.document.title, "1%0A2%0A3%0A4%0A5%uFFFD%206|1%0A2%uFFFD|1%0A2|3%0A4|%27a%uFFFDb%27||1|rgb%281%2C%202%2C%203%29");
    });
}

/// A style element is complete once its imports are there, and the script
/// after it waits for that.
#[test]
fn a_style_element_hears_load_once_its_imports_have_come() {
    let page = "<!doctype html><title>Log</title><script>var log='';function note(event){log+=' '+event.type+':'+event.target.id}</script>\
        <style id=a onload=note(event) onerror=note(event)>@import '/held.css';</style><script>log+=' one'</script>\
        <style id=b onload=note(event) onerror=note(event)>p{}</style><p id=p>x</p><script>log+=' two';onload=function(){log+=' window';\
        var made=document.createElement('style');made.id='c';made.onerror=note;made.onload=function(event){note(event);\
        if(made.id==='c'){made.id='d';made.textContent='p{}'}else document.title=log};made.textContent=\"@import '/quick.css';\";document.head.append(made)}</script>";
    both(|app| {
        let site = Site::new(&[("/page", page), ("/held.css", "p{margin:0}"), ("/quick.css", "p{margin:1px}")]);
        site.open(app, "/page");
        wait(app, "the request", |_| site.seen("/held.css"));
        for _ in 0..20 { turn(app); }
        assert_eq!(app.document.title, "Log");
        site.release();
        wait(app, "the last event", |app| app.document.title.contains(':'));
        assert_eq!(app.document.title.trim(), "load:a one load:b two window load:c load:d");
    });
}

/// An import that is missing is an error of a style element, and its other
/// rules apply. In a file the imports come with the page, without a request.
#[test]
fn a_style_element_hears_an_error_when_an_import_is_missing() {
    let page = "<!doctype html><title>Log</title><script>var log='';function note(event){log+=' '+event.type+':'+event.target.id}</script>\
        <style id=a onload=note(event) onerror=note(event)>@import 'good.css';@import 'none.css';p{width:40px}</style><script>log+=' '+document.querySelectorAll('style').length</script>\
        <style id=b onload=note(event) onerror=note(event)>@import 'good.css';</style><script>log+=' 2'</script><style id=c onload=note(event) onerror=note(event)>@import 'nested.css';</style>\
        <p id=p>x</p><script>log+=' script';onload=function(){var p=document.getElementById('p');log+=' '+p.offsetWidth+'x'+p.offsetHeight;more()}</script>";
    let made = "<script>function more(){var made=document.createElement('style');made.id='d';made.onload=made.onerror=function(event){note(event);\
        if(made.id==='d'){made.id='e';made.textContent=\"@import 'good.css';\"}else document.title=log};made.textContent=\"@import 'none.css';\";document.head.append(made)}</script>";
    let (good, nested) = ("p{height:30px}", "@import 'none.css';");
    let served = page.replace("<style id=a", &format!("{made}<style id=a"));
    both(|app| {
        let site = Site::new(&[("/page", &served), ("/good.css", good), ("/nested.css", nested)]);
        site.open(app, "/page");
        wait(app, "the last event", |app| app.document.title.contains(':'));
        assert_eq!(app.document.title.trim(), "error:a 1 load:b 2 error:c script 40x30 error:d load:e");
    });
    let folder = std::env::temp_dir().join(format!("chezcat-style-imports-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let local = page.replace("<style id=a", "<script>function more(){document.title=log}</script><style id=a");
    for (name, text) in [("page.html", local.as_str()), ("good.css", good), ("nested.css", nested)] { std::fs::write(folder.join(name), text).unwrap(); }
    both(|app| {
        app.resize(640, 480);
        app.scripts_enabled = true;
        app.open(&folder.join("page.html"));
        wait(app, "the page of files", |app| app.document.title.contains(':'));
        assert_eq!(app.document.title.trim(), "error:a 1 load:b 2 error:c script 40x30");
    });
    std::fs::remove_dir_all(&folder).unwrap();
}

#[path = "app_fragment_moves_tests.rs"]
mod fragment_moves_tests;
