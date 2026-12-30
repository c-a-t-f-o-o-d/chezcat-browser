//! Original loopback images through the real App, resource worker and decoder.
use super::*;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

struct Site {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
    redirect: Arc<Mutex<Option<String>>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Site {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let redirect = Arc::new(Mutex::new(None::<String>));
        let redirecting = redirect.clone();
        let (stop, seen, held) = (stopped.clone(), requests.clone(), gate.clone());
        let worker = std::thread::spawn(move || {
            let mut workers = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                if stop.load(Ordering::Relaxed) { break; }
                let (seen, held) = (seen.clone(), held.clone());
                let redirecting = redirecting.clone();
                workers.push(std::thread::spawn(move || {
                    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    stream.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                    let mut request = Vec::new();
                    let mut byte = [0u8; 1];
                    while !request.ends_with(b"\r\n\r\n") && request.len() < 32768 {
                        if stream.read_exact(&mut byte).is_err() { return; }
                        request.push(byte[0]);
                    }
                    let request = String::from_utf8_lossy(&request);
                    let path = request.split_ascii_whitespace().nth(1).unwrap_or("").to_owned();
                    seen.lock().unwrap().push(path.clone());
                    if path == "/history-length-failure" { return; } // Deterministic EOF before HTTP headers.
                    let redirect_target = if path.starts_with("/history-redirect") { redirecting.lock().unwrap().take() } else { None };
                    let mut status = "200 OK";
                    let mut headers = String::new();
                    let mut mime = "text/html";
                    let body = match path.as_str() {
                        _ if redirect_target.is_some() => {
                            status = "302 Found";
                            headers = format!("Location: {}\r\n", redirect_target.unwrap());
                            Vec::new()
                        }
                        "/one.ppm" | "/assets/one.ppm" | "/folder/one.ppm" | "/two.ppm" | "/held.ppm" | "/forbidden.ppm" => {
                            if path == "/held.ppm" {
                                let _ = held.1.wait_timeout_while(held.0.lock().unwrap(), Duration::from_secs(8), |open| !*open).unwrap();
                            }
                            mime = "image/x-portable-pixmap";
                            let (w, h, color) = if path == "/two.ppm" { (1, 3, [0, 255, 0]) }
                                else if path == "/held.ppm" { (4, 2, [0, 0, 255]) }
                                else { (2, 1, [255, 0, 0]) };
                            let mut bytes = format!("P6\n{w} {h}\n255\n").into_bytes();
                            bytes.extend(std::iter::repeat_n(color, w * h).flatten());
                            bytes
                        }
                        "/gallery" | "/gallery-blocked" => {
                            if path == "/gallery-blocked" {
                                headers = "Content-Security-Policy: img-src 'none'\r\n".into();
                            }
                            br#"<html><head><style>body{margin:0}img{position:absolute;top:20px;width:60px;height:48px}</style></head><body>
                            <img id="a" style="left:10px" src="/one.ppm" data-src="/tile-a.ppm">
                            <img id="b" style="left:90px" src="/one.ppm" data-src="/tile-b.ppm">
                            <img id="c" style="left:170px" src="/one.ppm" data-src="/tile-c.ppm">
                            <img id="d" style="left:250px" src="/one.ppm" data-src="/tile-d.ppm" srcset=" ,  ">
                            <div id="more"></div></body></html>"#.to_vec()
                        }
                        "/tile-a.ppm" | "/tile-b.ppm" | "/tile-c.ppm" | "/tile-d.ppm" => {
                            mime = "image/x-portable-pixmap";
                            let mut bytes = b"P6\n80 64\n255\n".to_vec();
                            bytes.extend(std::iter::repeat_n([20, 150, 90], 80 * 64).flatten());
                            bytes
                        }
                        "/shape.svg" => { mime = "image/svg+xml"; br#"<svg xmlns="http://www.w3.org/2000/svg"><rect id="a" width="2" height="2"/></svg>"#.to_vec() }
                        "/motion.gif" => { mime = "image/gif"; include_bytes!("../pages/images/format-animated.gif").to_vec() }
                        "/ends.ppm" => { mime = "image/x-portable-pixmap"; crate::loader::page_process::tests::ENDS.to_vec() }
                        "/bad.ppm" => { mime = "image/x-portable-pixmap"; b"not an image".to_vec() }
                        "/missing.ppm" => { status = "404 Not Found"; b"missing".to_vec() }
                        "/small.png" => { mime = "image/png"; include_bytes!("../pages/images/alpha.png").to_vec() }
                        "/over.png" => { mime = "image/png"; oversized_png() }
                        "/redirect.ppm" => {
                            status = "302 Found";
                            headers = format!("Location: http://localhost:{}/forbidden.ppm\r\n", address.port());
                            Vec::new()
                        }
                        "/sheet-one.css" | "/sheet-two.css" => {
                            mime = "text/css";
                            b"body { color: green }".to_vec()
                        }
                        "/strict-start" => {
                            headers = "Content-Security-Policy: script-src 'nonce-Seed' 'strict-dynamic' 'self'\r\n".into();
                            br#"<html><head><title>Pending</title></head><body>
<script async src="/refused.js"></script>
<script type="application/x-example">throw 'data block';</script>
<script nonce="Seed">
var dependency = document.createElement('script');
dependency.onload = function () {
    if (document.title !== 'Dependency ran' || this.readyState !== undefined || 'readyState' in this || !document.readyState)
        throw 'script state';
    var picture = new Image();
    picture.onload = function () { document.title = 'Ready'; };
    document.body.appendChild(picture);
    picture.src = '/two.ppm';
};
dependency.src = '/dependency.js';
document.head.appendChild(dependency);
</script></body></html>"#.to_vec()
                        }
                        "/dependency.js" => {
                            status = "302 Found";
                            headers = "Location: /loaded.js\r\n".into();
                            Vec::new()
                        }
                        "/loaded.js" => {
                            mime = "text/javascript";
                            b"document.title='Dependency ran';".to_vec()
                        }
                        "/fresh" => b"<html><head><title>Fresh document</title></head><body><p>Fresh</p></body></html>".to_vec(),
                        _ => {
                            let source = if path == "/parser-held" { "/held.ppm" } else if path == "/start" { "/one.ppm" } else { "" };
                            let base = if path == "/base" || path.starts_with("/history-explicit-base") || path.starts_with("/history-blocked-base") { "<base href='/assets/'>" } else { "" };
                            let history_content = if path.starts_with("/history-form") { "<form id=history-form><input id=entry name=q value=original><button id=go name=send>Go</button></form><div style='height:2000px'>History form fixture</div>" }
                                else if path.starts_with("/history") { "<input id=entry value=original><div style='height:2000px'>History scroll fixture</div>" }
                                else if path == "/beforeunload-start" { "<form id=reentrant method=post action='/reentrant-form'><input name=value value=stale></form>" }
                                else { "" };
                            let meta = if path == "/meta" { "<meta http-equiv='Content-Security-Policy' content=\"img-src 'none'\">" } else { "" };
                            if path == "/blocked" { headers = "Content-Security-Policy: script-src 'unsafe-inline'; img-src 'none'\r\n".into(); }
                            if path.starts_with("/history-blocked-base") { headers = "Content-Security-Policy: base-uri 'none'\r\n".into(); }
                            let body_handler = if path == "/history-retire" {
                                r#" onpagehide="retire(event)" onunload="retireUnload(event)""#
                            } else { "" };
                            let action = match path.as_str() {
                                "/history-retire" => r#"
                                    function retire(event) {
                                        if (!(event instanceof PageTransitionEvent) || !event.isTrusted ||
                                            event.target!==document || event.currentTarget!==window ||
                                            event.persisted || document.readyState!=='complete' ||
                                            history.state!==17 || history.scrollRestoration!=='auto' ||
                                            document.cookie!=='' || document.hidden) throw Error('wrong outgoing lifecycle');
                                        history.scrollRestoration='manual';
                                        if(history.scrollRestoration!=='manual') throw Error('outgoing mode');
                                        history.pushState(18,'','#stale');
                                        history.go(0);
                                        location.href='/fresh';
                                        if(history.state!==17 || location.hash) throw Error('retiring navigable changed');
                                        document.cookie='retired=event; Path=/';
                                        queueMicrotask(function(){
                                            document.cookie='retired=ready; Path=/';
                                        });
                                        setTimeout(function(){document.cookie='late=bad; Path=/';},0);
                                    }
                                    document.addEventListener('visibilitychange',function(event) {
                                        if (!event.isTrusted || !document.hidden || document.cookie!=='retired=ready') {
                                            throw Error('retirement visibility order');
                                        }
                                        document.cookie='retired=hidden; Path=/';
                                    });
                                    function retireUnload(event) {
                                        if (!(event instanceof Event) || event instanceof PageTransitionEvent ||
                                            !event.isTrusted || event.bubbles || event.cancelable ||
                                            event.target!==document || event.currentTarget!==window ||
                                            document.cookie!=='retired=hidden' || history.state!==17)
                                            throw Error('wrong unload lifecycle');
                                        queueMicrotask(function(){
                                            document.cookie='retired=unload; Path=/';
                                        });
                                    }
                                    if(document.cookie==='retired=unload'){
                                        if(history.state!==17 || history.scrollRestoration!=='manual' || document.hidden) throw Error('replacement lost state');
                                        document.title='Retirement complete';
                                    } else {
                                        history.replaceState(17,'');
                                        document.title='Original realm';
                                    }
                                "#,
                                "/history-close" => r#"
                                    history.replaceState(31,'');
                                    window.addEventListener('pagehide',function(e) {
                                        if (!e.isTrusted || e.persisted || document.hidden) throw Error('wrong close pagehide');
                                        document.cookie='closing=pagehide; Path=/';
                                    });
                                    document.addEventListener('visibilitychange',function(e) {
                                        if (!e.isTrusted || !document.hidden || document.cookie!=='closing=pagehide')
                                            throw Error('wrong close visibility');
                                        document.cookie='closing=hidden; Path=/';
                                    });
                                    window.onunload=function(e) {
                                        if (!e.isTrusted || e.target!==document || e.currentTarget!==window ||
                                            this!==window || !document.hidden || document.cookie!=='closing=hidden' ||
                                            history.state!==31) throw Error('wrong close unload');
                                        queueMicrotask(function(){document.cookie='closing=done; Path=/';});
                                        setTimeout(function(){document.cookie='closing=timer; Path=/';},0);
                                        location.assign('/fresh');
                                    };
                                    document.title='Close fixture';
                                "#,
                                "/beforeunload-start" => r#"
                                    var checks=0;
                                    window.addEventListener('beforeunload',function(e){
                                        if(!e.isTrusted || !(e instanceof BeforeUnloadEvent) || e.target!==window)
                                            throw Error('wrong preflight owner');
                                        document.cookie='checked='+(++checks)+'; Path=/';
                                        e.returnValue='page text must stay private';
                                        location.assign('/reentrant');
                                        document.getElementById('reentrant').submit();
                                    });
                                    window.addEventListener('pagehide',function(){
                                        document.cookie='retired=yes; Path=/';
                                    });
                                    window.addEventListener('keydown',function(){document.title='Input recorded';});
                                    document.title='Beforeunload ready';
                                "#,
                                "/beforeunload-history" => r#"
                                    window.onbeforeunload=function(){
                                        history.replaceState(42,'','?changed');
                                        document.cookie='traversal=checked; Path=/';
                                        return 'confirm';
                                    };
                                    document.title='History preflight ready';
                                "#,
                                "/history-push-startup" => "var historyRuns=1,historyStart=history.length;history.pushState('first','','?p=1#first');history.replaceState('replaced','','?p=2#second');history.pushState('third','','?p=3#third');if(history.length!==historyStart+2||history.state!=='third'||location.search!=='?p=3'||document.URL!==location.href)throw Error('startup ordered pushes');",
                                "/history-startup" => "if(history.state!==null)throw Error('initial entry');history.replaceState('startup','','/history-startup-clean?keep=2#ready');if(history.state!=='startup'||document.URL!==location.origin+'/history-startup-clean?keep=2#ready')throw Error('startup History');var startupMarker=61;",
                                path if path.starts_with("/history-length") => "var startupHistoryLength=history.length;history.replaceState(null,'');if(history.length!==startupHistoryLength)throw Error('replacement count');Promise.resolve().then(function(){if(history.length!==startupHistoryLength)throw Error('microtask count');document.title='History count ready';});",
                                "/parser-held" => "img.src='/two.ppm';",
                                "/blocked" | "/meta" | "/disabled" => "img.src='/forbidden.ppm';",
                                "/base" => "img.src='one.ppm';",
                                "/redirect" => "img.src='/redirect.ppm';",
                                _ => "",
                            };
                            let denied = matches!(path.as_str(), "/blocked" | "/meta" | "/redirect" | "/disabled");
                            let window_check = if denied { "if(loads||errors!==1||windows!==1||!img.complete||img.naturalWidth)throw Error('resource denial');document.title+='-window-'+windows;" } else { "" };
                            format!(r#"<html><head><title>Waiting</title>{base}</head><body{body_handler}><img id=picture src='{source}'>{meta}{history_content}<script>
var img=document.getElementById('picture'),loads=0,errors=0,windows=0,order='';
img.onload=function(event){{if(!(this instanceof HTMLImageElement)||!(this instanceof Image)||this!==img||event.target!==img||event.type!=='load'||!img.complete||!img.naturalWidth)throw Error('image completion');loads++;order+='L';document.title='loaded-'+loads;}};
img.onerror=function(event){{if(!(event.target instanceof HTMLImageElement)||this!==img||event.target!==img||!img.complete||img.naturalWidth!==0)throw Error('broken image');errors++;order+='E';document.title='error-'+errors;}};
window.onload=function(){{windows++;order+='W';{window_check}}};
{action}
</script></body></html>"#).into_bytes()
                        }
                    };
                    let response = format!("HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n", body.len());
                    let _ = stream.write_all(response.as_bytes()).and_then(|_| stream.write_all(&body));
                }));
            }
            for worker in workers { worker.join().unwrap(); }
        });
        Self { address, stopped, requests, gate, redirect, worker: Some(worker) }
    }
    fn location(&self, path: &str) -> Location {
        navigation::address(&format!("http://{}{path}", self.address), &Location::home()).unwrap()
    }
    fn release(&self) { *self.gate.0.lock().unwrap() = true; self.gate.1.notify_all(); }
    fn requested(&self, path: &str) -> bool { self.requests.lock().unwrap().iter().any(|seen| seen == path) }
}
impl Drop for Site {
    fn drop(&mut self) {
        self.release();
        self.stopped.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.address);
        self.worker.take().unwrap().join().unwrap();
    }
}
fn wait(app: &mut App, condition: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(6);
    while !condition(app) && Instant::now() < deadline { app.poll_load(); std::thread::sleep(Duration::from_millis(2)); }
    assert!(condition(app), "{}\n{:?}\n{}", app.document.title, app.events, app.scripting.as_ref().map(|page| page.report()).unwrap_or_default());
}
fn open(site: &Site, path: &str) -> App {
    let mut app = App::new();
    app.resize(640, 480);
    app.navigate_location(site.location(path), true);
    app
}
fn eval(app: &mut App, source: &str) {
    let outcome = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, source);
    assert_eq!(outcome.errors, 0, "{}", app.scripting.as_ref().unwrap().report());
    if outcome.layout_changed { app.reflow(); }
    app.poll_load();
}
/// A well-formed PNG one pixel wider than the largest image that is decoded.
fn oversized_png() -> Vec<u8> {
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    let header = [&16_385u32.to_be_bytes()[..], &1u32.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
    for (kind, data) in [(b"IHDR", header), (b"IEND", Vec::new())] {
        file.extend((data.len() as u32).to_be_bytes());
        let checked = [&kind[..], &data].concat();
        file.extend(&checked);
        file.extend(crate::compression::crc32(&checked).to_be_bytes());
    }
    file
}
fn image(app: &App) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some("picture")).unwrap()
}

#[test]
fn attribute_nodes_connected_image_source_keeps_real_attr_ownership_and_decoded_pixels() {
    let site=Site::new();let mut app=open(&site,"/start");wait(&mut app,|app|!app.is_loading());
    eval(&mut app,"var original=img.getAttributeNode('src'),incoming=document.createAttribute('src');incoming.value='/two.ppm';if(img.setAttributeNode(incoming)!==original||original.ownerElement!==null||original.value!=='/one.ppm'||incoming.ownerElement!==img||img.getAttributeNode('src')!==incoming)throw 'source identity';original.value='/must-not-fetch.ppm';");
    wait(&mut app,|app|!app.is_loading());
    assert_eq!(app.images[&image(&app)].pixels,[0xff00ff00;3]);assert!(!site.requested("/must-not-fetch.ppm"));
    eval(&mut app,"if(loads!==2||errors||img.naturalHeight!==3||incoming.value!=='/two.ppm')throw 'real replacement';incoming.value='/one.ppm';");
    wait(&mut app,|app|!app.is_loading());
    assert_eq!(app.images[&image(&app)].width,2);assert!(site.requested("/two.ppm"));
    eval(&mut app,"if(loads!==3||errors||original.ownerElement!==null||img.getAttributeNode('src')!==incoming)throw 'new Attr setter';");
}

#[test]
fn attribute_metadata_attribution_remains_inert_while_real_image_requests_stay_separate() {
    let site=Site::new();let mut app=open(&site,"/start");wait(&mut app,|app|!app.is_loading());
    eval(&mut app,"img.setAttribute('attributionsrc','/must-not-report');var attr=document.createAttribute('attributionsrc');attr.value='/must-not-report-either';var old=img.setAttributeNode(attr);if(old.value!=='/must-not-report'||img.getAttribute('attributionsrc')!=='/must-not-report-either'||'attributionSrc' in img)throw 'inert metadata/capability';img.src='/two.ppm';");
    wait(&mut app,|app|!app.is_loading());
    assert_eq!(app.images[&image(&app)].pixels,[0xff00ff00;3]);assert!(!site.requested("/must-not-report")&&!site.requested("/must-not-report-either"));
}

fn update_gallery(app: &mut App) -> [usize; 4] {
    [
        "var a=document.getElementById('a');a.loading='lazy';a.src=a.dataset.src;",
        "var b=document.getElementById('b');b.setAttribute('decoding','async');b.src=b.dataset.src;",
        "var c=document.getElementById('c');c.fetchPriority='high';c.src=c.dataset.src;",
        "var d=document.getElementById('d');d.setAttribute('src',d.dataset.src);",
    ].map(|script| {
        let result = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, script);
        if result.layout_changed { app.reflow(); }
        app.poll_load();
        wait(app, |app| !app.is_loading());
        result.errors as usize
    })
}

fn gallery_pixels(app: &App) -> [u32; 4] {
    let canvas = app.draw();
    let row = (app.content_top() - app.scroll + 44) as usize * canvas.width;
    [40, 120, 200, 280].map(|x| canvas.pixels[row + x] & 0xffffff)
}

#[test]
fn gallery_loads_real_thumbnails_after_hints_and_empty_candidates() {
    let site = Site::new();
    let mut app = open(&site, "/gallery");
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(gallery_pixels(&app), [0xff0000; 4]);
    let errors = update_gallery(&mut app);
    let requests = ["/tile-a.ppm", "/tile-b.ppm", "/tile-c.ppm", "/tile-d.ppm"]
        .map(|path| site.requests.lock().unwrap().iter().filter(|url| *url == path).count());
    assert_eq!(errors, [0; 4]);
    assert_eq!(requests, [1; 4]);
    assert_eq!(gallery_pixels(&app), [0x14965a; 4]);
    eval(&mut app, r#"
        for (var tile of [a,b,c,d]) {
            if (!tile.complete || tile.naturalWidth!==80 || tile.naturalHeight!==64 ||
                tile.currentSrc!==location.origin+tile.dataset.src) throw 'thumbnail source';
        }
    "#);
    app.resize(700, 500);
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(gallery_pixels(&app), [0x14965a; 4]);
    assert_eq!(site.requests.lock().unwrap().iter().filter(|url| url.starts_with("/tile-")).count(), 4);
}

#[test]
fn gallery_hints_preserve_attributes_without_requesting_sources() {
    let site = Site::new();
    let mut app = open(&site, "/gallery");
    wait(&mut app, |app| !app.is_loading());
    let before = site.requests.lock().unwrap().clone();
    eval(&mut app, r#"
        var img=document.getElementById('a'),box=document.getElementById('more');
        if(!('loading' in img)||!('decoding' in img)||!('fetchPriority' in img)||
            img.loading!=='eager'||img.decoding!=='auto'||img.fetchPriority!=='auto')throw 'defaults';
        img.setAttribute('loading','LaZy');img.decoding='AsYnC';img.fetchPriority='LOW';
        if(img.loading!=='lazy'||img.decoding!=='async'||img.fetchPriority!=='low'||
            img.getAttribute('decoding')!=='AsYnC'||img.getAttribute('fetchpriority')!=='LOW')throw 'keywords';
        var attr=img.getAttributeNode('loading'),calls=0;
        img.loading={toString:function(){calls++;return 'unknown';}};
        if(calls!==1||attr.value!=='unknown'||img.loading!=='eager')throw 'reflection';
        img.decoding=' sync ';img.fetchPriority='fast';
        if(img.decoding!=='auto'||img.fetchPriority!=='auto')throw 'invalid';
        img.decoding='SYNC';img.removeAttribute('loading');
        if(img.decoding!=='sync'||img.loading!=='eager'||img.hasAttribute('loading'))throw 'reset';
        var marker={},caught=false;
        try{img.decoding={toString:function(){throw marker;}};}catch(x){caught=x===marker;}
        if(!caught||img.decoding!=='sync'||'loading' in box)throw 'conversion or receiver';
    "#);
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(*site.requests.lock().unwrap(), before);
    assert_eq!(gallery_pixels(&app), [0xff0000; 4]);
}

#[test]
fn gallery_empty_sets_allow_fragment_and_template_fallback_only_on_connection() {
    let site = Site::new();
    let mut app = open(&site, "/gallery");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, r#"
        var box=document.getElementById('more'),t=document.createElement('template');
        t.innerHTML='<img srcset="" loading=lazy src="/tile-a.ppm">';
        var frag=document.importNode(t.content,true),first=frag.firstChild;
        if(first.isConnected||first.currentSrc!==''||first.loading!=='lazy')throw 'inert';
    "#);
    assert!(!site.requested("/tile-a.ppm"));
    eval(&mut app, r#"
        box.innerHTML='<img srcset=" , " decoding=async src="/tile-b.ppm">';
        var second=box.firstChild;
        box.appendChild(frag);
    "#);
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(first.naturalWidth!==80||second.naturalHeight!==64)throw 'fallback';");
    eval(&mut app, r#"box.innerHTML='<img srcset="/forbidden.ppm 2x, /two.ppm 1x" src="/bad.ppm">';"#);
    wait(&mut app, |app| !app.is_loading());
    assert!(site.requested("/two.ppm") && !site.requested("/forbidden.ppm") && !site.requested("/bad.ppm"));
    eval(&mut app, "if(first.parentNode||second.parentNode||box.firstChild.naturalHeight!==3)throw 'a set with files';");
}

#[test]
fn gallery_image_updates_still_obey_policy_and_image_settings() {
    for (path, enabled) in [("/gallery-blocked", true), ("/gallery", false)] {
        let site = Site::new();
        let mut app = App::new();
        app.resize(640, 480);
        app.images_enabled = enabled;
        app.navigate_location(site.location(path), true);
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(update_gallery(&mut app), [0; 4]);
        assert!(app.images.is_empty());
        assert!(!site.requested("/one.ppm"));
        assert!(!site.requests.lock().unwrap().iter().any(|url| url.starts_with("/tile-")));
    }
}

#[test]
fn connected_images_fetch_real_pixels_and_commit_before_events() {
    let site = Site::new();
    let mut app = open(&site, "/start");
    wait(&mut app, |app| !app.is_loading());
    let node = image(&app);
    assert_eq!(app.images[&node].pixels, [0xffff0000; 2]);
    eval(&mut app, "if(loads!==1||windows!==1||order!=='LW'||img.naturalWidth!==2||img.naturalHeight!==1||img.getBoundingClientRect().width!==2)throw Error('initial');var source=img.getAttributeNode('src'),snapshot=img.getBoundingClientRect(),old=img.currentSrc;img.src='/two.ppm';if(img.complete||img.currentSrc!==old||img.naturalWidth!==2||source.value!=='/two.ppm')throw Error('pending');");
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(app.images[&node].pixels, [0xff00ff00; 3]);
    eval(&mut app, "if(loads!==2||errors||windows!==1||!img.complete||img.naturalWidth!==1||img.naturalHeight!==3||img.currentSrc!==location.origin+'/two.ppm'||img.getBoundingClientRect().height!==3||snapshot.width!==2)throw Error('replacement');source.value='/one.ppm';");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(loads!==3||errors||windows!==1||img.naturalWidth!==2)throw Error('Attr path');img.setAttribute('src','/two.ppm');");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(loads!==4||errors||windows!==1)throw Error('raw attr path');img.removeAttributeNS(null,'src');if(!img.complete||img.currentSrc!==''||img.naturalWidth!==0||source.ownerElement!==null)throw Error('remove');");
    assert!(!app.images.contains_key(&node));
    assert!(site.requested("/one.ppm") && site.requested("/two.ppm"));
    eval(&mut app, "img.onload=null;img.src='/motion.gif';");
    wait(&mut app, |app| !app.is_loading());
    assert!(app.animations.contains_key(&node));
    eval(&mut app, "img.src='/two.ppm';");
    wait(&mut app, |app| !app.is_loading());
    assert!(!app.animations.contains_key(&node));
    assert!(app.next_image_frame().is_none());
    assert_eq!(app.images[&node].pixels, [0xff00ff00; 3]);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
}

#[test]
fn replace_child_connected_images_keep_detached_request_owner_and_load_replacement_pixels() {
    let site=Site::new();
    let mut app=open(&site,"/start");
    wait(&mut app,|app|!app.is_loading());
    eval(&mut app,"img.src='/held.ppm';");
    wait(&mut app,|_|site.requested("/held.ppm"));
    eval(&mut app,"var replacement=new Image(),replacementLoads=0;replacement.id='replacement';replacement.src='/two.ppm';replacement.onload=function(){if(!replacement.complete||replacement.naturalHeight!==3)throw Error('replacement pixels');replacementLoads++;};if(document.body.replaceChild(replacement,img)!==img||img.parentNode!==null||img.isConnected||!replacement.isConnected||img.ownerDocument!==document)throw Error('replace image identity');");
    site.release();
    wait(&mut app,|app|!app.is_loading());
    eval(&mut app,"if(loads!==2||replacementLoads!==1||errors||img.naturalWidth!==4||img.isConnected||replacement.naturalHeight!==3||windows!==1)throw Error('detached and new requests');");
    let replacement=(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some("replacement")).unwrap();
    assert_eq!(app.images[&replacement].pixels,[0xff00ff00;3]);
    assert!(site.requested("/held.ppm")&&site.requested("/two.ppm"));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
}

#[test]
fn connected_images_cancel_superseded_requests_and_discard_parser_results() {
    let site = Site::new();
    let mut app = open(&site, "/start");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "img.src='/held.ppm';");
    wait(&mut app, |_| site.requested("/held.ppm"));
    eval(&mut app, "img.src='/two.ppm';");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(loads!==2||errors||windows!==1||img.naturalHeight!==3)throw Error('supersession');");
    site.release();
    for _ in 0..10 { app.poll_load(); }
    assert_eq!(app.images[&image(&app)].pixels, [0xff00ff00; 3]);

    let site = Site::new();
    let mut app = open(&site, "/parser-held");
    wait(&mut app, |app| app.document.title == "loaded-1");
    assert!(site.requested("/held.ppm") && site.requested("/two.ppm"));
    site.release();
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(loads!==1||errors||windows!==1||img.naturalHeight!==3||img.currentSrc!==location.origin+'/two.ppm')throw Error('stale parser delivery');");
    assert_eq!(app.images[&image(&app)].pixels, [0xff00ff00; 3]);
}

#[test]
fn connected_images_fail_honestly_recover_and_preserve_policy_boundaries() {
    let site = Site::new();
    let mut app = open(&site, "/start");
    wait(&mut app, |app| !app.is_loading());
    for (index, source) in ["/missing.ppm", "/bad.ppm"].iter().enumerate() {
        eval(&mut app, &format!("img.src='{source}';"));
        wait(&mut app, |app| !app.is_loading());
        assert!(!app.images.contains_key(&image(&app)));
        eval(&mut app, &format!("if(errors!=={}||loads!==1||windows!==1||!img.complete||img.naturalWidth!==0||img.currentSrc!==location.origin+'{source}')throw Error('real failure');", index + 1));
    }
    eval(&mut app, "var marker={},caught=false;try{img.src={toString:function(){throw marker;}};}catch(e){caught=e===marker;}if(!caught||img.getAttribute('src')!=='/bad.ppm')throw Error('coercion');img.src='/two.ppm';");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(loads!==2||errors!==2||windows!==1||img.naturalHeight!==3)throw Error('recovery');");
    eval(&mut app, "img.src='data:image/x-portable-pixmap,P3%0A1%201%0A255%0A12%2034%2056';");
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(app.images[&image(&app)].pixels, [0xff0c2238]);
    eval(&mut app, "if(loads!==3||errors!==2||img.naturalWidth!==1||img.naturalHeight!==1||img.currentSrc!==img.getAttribute('src'))throw Error('embedded image');");
    for path in ["/blocked", "/meta", "/redirect", "/disabled"] {
        let mut app = App::new();
        app.images_enabled = path != "/disabled";
        app.navigate_location(site.location(path), true);
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(app.document.title, "error-1-window-1", "{path}\n{:?}", app.events);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
    }
    assert!(!site.requested("/forbidden.ppm"));
    let mut app = open(&site, "/base");
    wait(&mut app, |app| !app.is_loading());
    assert!(site.requested("/assets/one.ppm"));
    eval(&mut app, "if(img.src!==location.origin+'/assets/one.ppm'||img.currentSrc!==img.src)throw Error('base URL');");
}

#[test]
fn connected_images_keep_detached_identity_and_cancel_on_stop_or_navigation() {
    let site = Site::new();
    let mut app = open(&site, "/start");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "img.src='/held.ppm';document.body.removeChild(img);if(img.isConnected||img.ownerDocument!==document)throw Error('detached owner');");
    wait(&mut app, |_| site.requested("/held.ppm"));
    site.release();
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(loads!==2||errors||img.naturalWidth!==4||!img.complete||img.isConnected||img.getBoundingClientRect().width!==0)throw Error('detached completion');document.body.appendChild(img);if(img.naturalWidth!==4)throw Error('reattach');");
    assert!(site.requests.lock().unwrap().iter().filter(|path| *path == "/held.ppm").count() == 1);
    for stop in [false, true] {
        let site = Site::new();
        let mut app = open(&site, "/start");
        wait(&mut app, |app| !app.is_loading());
        eval(&mut app, "img.src='/held.ppm';");
        wait(&mut app, |_| site.requested("/held.ppm"));
        if stop { app.stop_loading(); assert!(!app.is_loading()); }
        app.navigate_location(site.location("/fresh"), true);
        site.release();
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(app.document.title, "Fresh document");
        assert!(app.images.is_empty() && app.pending_images.is_empty());
    }
}

#[test]
fn resource_startup_connecting_fragment_fetches_stylesheets_and_delivers_load_events() {
    let site = Site::new();
    let mut app = open(&site, "/fresh");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, r#"
var batch = document.createDocumentFragment(), loaded = 0;
for (var name of ['one', 'two']) {
    var link = document.createElement('link');
    link.rel = 'stylesheet';
    link.href = '/sheet-' + name + '.css';
    link.onload = function () { if (++loaded === 2) document.title = 'Styled'; };
    batch.appendChild(link);
}
"#);
    assert!(!site.requested("/sheet-one.css") && !site.requested("/sheet-two.css"));
    eval(&mut app, "document.head.appendChild(batch);");
    wait(&mut app, |app| app.document.title == "Styled");
    assert!(site.requested("/sheet-one.css") && site.requested("/sheet-two.css"));
}

#[test]
fn resource_startup_strict_dynamic_keeps_parser_requests_separate_through_redirects() {
    let site = Site::new();
    let mut app = open(&site, "/strict-start");
    wait(&mut app, |app| !app.is_loading());
    assert!(site.requested("/dependency.js"), "{:?}", app.events);
    assert!(site.requested("/loaded.js"));
    assert!(site.requested("/two.ppm"));
    assert!(!site.requested("/refused.js"));
    assert_eq!(app.document.title, "Ready", "{}", app.scripting.as_ref().unwrap().report());
}

#[test]
fn connected_images_start_created_elements_without_fake_detached_loads() {
    let site = Site::new();
    let mut app = open(&site, "/fresh");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "var img=new Image(),loaded=0;img.src='/two.ppm';if(img.complete||img.currentSrc!=='')throw Error('detached boundary');img.onload=function(){loaded++;document.title='created-loaded';};document.body.appendChild(img);");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(loaded!==1||!img.complete||img.naturalHeight!==3||!img.isConnected)throw Error('created image');");
    assert!(site.requested("/two.ppm"));
}

#[test]
fn connected_images_stop_flushes_source_removal_and_geometry() {
    let site = Site::new();
    let mut app = open(&site, "/start");
    wait(&mut app, |app| !app.is_loading());
    let node = image(&app);
    let outcome = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, "img.removeAttribute('src');if(img.naturalWidth!==0||img.currentSrc!==''||!img.complete)throw Error('immediate removal');");
    assert_eq!(outcome.errors, 0);
    assert!(outcome.layout_changed && app.images.contains_key(&node));
    app.reflow(); // A native input job may reflow before the resource queue drains.
    let outcome = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, "if(img.naturalWidth!==0)throw Error('resurrected geometry');");
    assert_eq!(outcome.errors, 0, "{}", app.scripting.as_ref().unwrap().report());
    app.stop_loading();
    assert!(!app.is_loading() && !app.images.contains_key(&node));
    eval(&mut app, "if(img.naturalWidth!==0||img.naturalHeight!==0||loads!==1||errors)throw Error('stopped removal');");
}

#[test]
fn connected_images_shared_pixels_do_not_consume_the_document_budget_twice() {
    let mut app = App::new();
    for node in 1..=4 {
        app.images.insert(node, Arc::new(Bitmap { width: 2048, height: 2048, pixels: vec![0xff123456; 2048 * 2048] }));
    }
    let mut reused = crate::image::DecodedImage { bitmap: app.images[&1].clone(), animation: None, notice: None };
    app.fit_document_image(5, &mut reused).unwrap();
    assert!(Arc::ptr_eq(&reused.bitmap, &app.images[&1]));
    let mut extra = crate::image::DecodedImage::still(Bitmap { width: 1, height: 1, pixels: vec![0xff123456] });
    assert!(app.fit_document_image(5, &mut extra).is_err());
}

#[test]
fn inner_html_images_use_real_resources_and_detached_old_requests_keep_ownership() {
    let site = Site::new();
    let mut app = open(&site, "/fresh");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "var holder=document.createElement('div');document.body.appendChild(holder);var loads=0;holder.innerHTML='<img id=old src=\"/held.ppm\"><script id=inert src=\"/must-not-fetch.js\">document.title=\"WRONG\";</script>';var old=document.getElementById('old'),inert=document.getElementById('inert');old.onload=function(){if(old.isConnected||old.ownerDocument!==document||old.naturalWidth!==4||!old.complete)throw Error('old resource owner');loads++;};");
    wait(&mut app, |_| site.requested("/held.ppm"));
    eval(&mut app, "var saved=old.getBoundingClientRect();holder.innerHTML='<p id=caption>Replacement image</p><img id=picture src=\"/two.ppm\">';var img=document.getElementById('picture');img.onload=function(){if(!img.complete||img.naturalHeight!==3||img.getBoundingClientRect().height!==3||old.parentNode!==null||old.isConnected)throw Error('fragment image');loads++;document.title='fragment-loaded';};inert.src='/still-must-not-fetch.js';document.body.appendChild(inert);");
    site.release();
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(app.document.title, "fragment-loaded");
    assert!(!site.requested("/must-not-fetch.js") && !site.requested("/still-must-not-fetch.js"));
    assert!(site.requested("/two.ppm"));
    eval(&mut app, "if(loads!==2||old.naturalWidth!==4||img.naturalHeight!==3||document.getElementById('old')!==null||inert.parentNode!==document.body||document.getElementById('caption').textContent!=='Replacement image')throw Error('fragment result');");
    let pixels = app.images[&image(&app)].clone();
    assert_eq!(pixels.pixels, [0xff00ff00; 3]);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
}

fn assert_history_length(app: &mut App, startup: bool) {
    let length = app.history.len();
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
    eval(app, &format!("if(history.length!=={length}||typeof history.length!=='number'||!('length' in history))throw Error('actual session count');{}",
        if startup { format!("if(startupHistoryLength!=={length})throw Error('startup count');") } else { String::new() }));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
    if startup && app.location.url.is_some() {
        assert_eq!(app.document.title, "History count ready", "Startup Promise must have completed");
    }
}

#[test]
fn history_length_tracks_startup_forward_entries_branching_reloads_and_readonly_writes() {
    let site = Site::new();
    let mut app = open(&site, "/history-length-a");
    wait(&mut app, |app| !app.is_loading());
    assert_history_length(&mut app, true);
    let initial = app.history.len();
    eval(&mut app, "var countBefore=history.length,coercions=0;history.length={valueOf:function(){coercions++;return 99;}};if(history.length!==countBefore||coercions)throw Error('sloppy readonly');var caught=false;(function(){'use strict';try{history.length=19;}catch(e){caught=e.name==='TypeError';}})();if(!caught||history.length!==countBefore||coercions)throw Error('strict readonly');");
    let requests = site.requests.lock().unwrap().len();
    let epoch = app.script_epoch;
    for fragment in ["one", "two", "three"] {
        app.navigate_location(site.location(&format!("/history-length-a#{fragment}")), true);
        assert_history_length(&mut app, false);
    }
    assert_eq!(app.history.len(), initial + 3);
    app.history_move(-2);
    assert_eq!(app.history.len(), initial + 3, "Back keeps forward entries");
    assert_history_length(&mut app, false);
    app.history_move(1);
    assert_history_length(&mut app, false);
    app.history_move(-1);
    app.navigate_location(site.location("/history-length-a#branch"), true);
    assert_eq!(app.history.len(), initial + 2, "New branch removes the forward suffix");
    assert_history_length(&mut app, false);
    assert_eq!(app.script_epoch, epoch);
    assert_eq!(site.requests.lock().unwrap().len(), requests, "Fragment changes do not fetch");
    app.history_move(-1);
    app.navigate_location(site.location("/history-length-b"), true);
    wait(&mut app, |app| !app.is_loading());
    assert_history_length(&mut app, true);
    assert_eq!(app.history.len(), initial + 2);
    let length = app.history.len();
    app.reload();
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(app.history.len(), length);
    assert_history_length(&mut app, true);
    eval(&mut app, "location.replace('/history-length-c');");
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(app.history.len(), length);
    assert_history_length(&mut app, true);
    app.history_move(-1);
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(app.history.len(), length);
    assert_history_length(&mut app, true);
}

#[test]
fn history_length_redirects_retention_and_cancelled_navigation_use_real_entries() {
    for cross_origin in [false, true] {
        let site = Site::new();
        let remote = Site::new();
        let mut app = open(&site, "/history-length-a");
        wait(&mut app, |app| !app.is_loading());
        let initial = app.history.len();
        let destination = if cross_origin { remote.location("/history-length-redirected") }
            else { site.location("/history-length-redirected") };
        *site.redirect.lock().unwrap() = Some(destination.display());
        app.navigate_location(site.location("/history-redirect-new"), true);
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(app.location, destination);
        assert_eq!(app.history.len(), initial + 1, "Redirect adds only its committed entry");
        assert_history_length(&mut app, true);
        app.history_move(-1);
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(app.history.len(), initial + 1);
        assert_history_length(&mut app, true);
    }
    let site = Site::new();
    let mut app = open(&site, "/history-length-a");
    wait(&mut app, |app| !app.is_loading());
    let requests = site.requests.lock().unwrap().len();
    let before=app.history.len();
    let additions=131;
    for index in 0..additions {
        app.navigate_location(site.location(&format!("/history-length-a#entry-{index}")), true);
    }
    assert_eq!(app.history.len(), before+additions);
    assert_history_length(&mut app, false);
    assert_eq!(site.requests.lock().unwrap().len(), requests);
    let site = Site::new();
    let mut app = open(&site, "/history-length-a");
    wait(&mut app, |app| !app.is_loading());
    let length = app.history.len();
    let previous_location = app.location.clone();
    app.navigate_location(site.location("/history-length-cancelled"), true);
    app.stop_loading();
    assert_eq!(app.history.len(), length);
    assert_eq!(app.location, previous_location);
    assert_history_length(&mut app, false);
    app.navigate_location(site.location("/history-length-failure"), true);
    wait(&mut app, |app| !app.is_loading());
    assert!(app.failed);
    assert!(site.requested("/history-length-failure"));
    assert_eq!(app.history.len(), length);
    assert_eq!(app.location, previous_location);
    assert_history_length(&mut app, false);
}

#[test]
fn history_length_local_startup_and_home_reset_publish_correct_count_before_scripts() {
    let directory = std::env::temp_dir().join(format!("chezcat-history-length-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&directory).unwrap();
    struct LocalHistory(std::path::PathBuf);
    impl Drop for LocalHistory {
        fn drop(&mut self) {
            for name in ["one.html", "two.html"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let fixture = LocalHistory(directory);
    for name in ["one.html", "two.html"] {
        std::fs::write(fixture.0.join(name), "<html><body><p>Original local History count</p><script>var startupHistoryLength=history.length;</script></body></html>").unwrap();
    }
    let mut app = App::new();
    app.use_home_file(fixture.0.join("one.html"));
    assert_eq!(app.history.len(), 1);
    assert_history_length(&mut app, true);
    app.open(&fixture.0.join("two.html"));
    assert_eq!(app.history.len(), 2);
    assert_history_length(&mut app, true);
    app.use_home_file(fixture.0.join("one.html"));
    assert_eq!(app.history.len(), 1);
    assert_history_length(&mut app, true);
}

#[test]
fn history_replace_state_updates_real_entries_without_fetch_and_preserves_document_group() {
    let site = Site::new();
    let mut app = open(&site, "/history?temporary=1&keep=2#one");
    wait(&mut app, |app| !app.is_loading());
    let epoch = app.script_epoch;
    let nodes = app.document.nodes.as_ptr();
    eval(&mut app, "if(history!==window.history||!('history' in window)||history.state!==null||history.replaceState.length!==2||history.replaceState!==history.replaceState)throw Error('History surface '+[history===window.history,history.state,history.replaceState.length,history.replaceState===history.replaceState].join(','));var marker={value:17},field=document.getElementById('entry');field.value='edited';");
    app.navigate_location(site.location("/history?temporary=1&keep=2#two"), true);
    let (length, index) = (app.history.len(), app.history_index);
    app.set_scroll(180);
    let scroll = app.scroll;
    let requests = site.requests.lock().unwrap().len();
    eval(&mut app, "var order='';var result=history.replaceState(history.state,{toString:function(){order+='unused';return '';}},{toString:function(){order+='url';return '/history?keep=2#two';}});if(result!==undefined||order!=='unusedurl'||history.state!==null||location.href!==location.origin+'/history?keep=2#two'||document.URL!==location.href||document.documentURI!==location.href||field.value!=='edited'||marker.value!==17||windows!==1)throw Error('synchronous rewrite');");
    assert_eq!((app.history.len(), app.history_index), (length, index));
    assert_eq!(app.location, site.location("/history?keep=2#two"));
    assert_eq!(app.history.borrow().entry(index).unwrap().location, app.location);
    assert_eq!(app.base_location, app.location);
    assert_eq!((app.script_epoch, app.document.nodes.as_ptr(), app.scroll), (epoch, nodes, scroll));
    app.history_move(-1);
    assert_eq!(app.location, site.location("/history?temporary=1&keep=2#one"));
    eval(&mut app, "if(marker.value!==17||field!==document.getElementById('entry')||field.value!=='edited'||history.state!==null)throw Error('back realm');");
    app.history_move(1);
    assert_eq!(app.location, site.location("/history?keep=2#two"));
    eval(&mut app, "history.replaceState(7,'');if(history.state!==7||location.href!==location.origin+'/history?keep=2#two')throw Error('primitive state');");
    app.history_move(-1);
    eval(&mut app, "if(history.state!==null||marker.value!==17)throw Error('entry-specific state');");
    app.history_move(1);
    eval(&mut app, "if(history.state!==7||marker.value!==17)throw Error('forward state');var saved=location.href,caught=false;try{history.replaceState(null,'','http://localhost:1/forbidden');}catch(e){caught=e.name==='SecurityError';}if(!caught||location.href!==saved||history.state!==7)throw Error('security atomicity');var bad=0;try{history.replaceState.call({},null,'');}catch(e){if(e.name==='TypeError')bad++;}try{history.replaceState(null);}catch(e){if(e.name==='TypeError')bad++;}try{history.replaceState(function(){},'');}catch(e){if(e.name==='DataCloneError')bad++;}if(bad!==3)throw Error('brand/arity/clone');");
    assert_eq!(site.requests.lock().unwrap().len(), requests);
    assert_eq!(app.script_epoch, epoch);
    eval(&mut app, "if(history.valueOf()!==history||history.absent!==undefined||('absent' in history))throw Error('ordinary History tail');");
    app.navigate_location(site.location("/history?keep=2#three"), true);
    eval(&mut app, "if(history.state!==null||marker.value!==17)throw Error('native fragment starts null state');");
    app.history_move(-1);
    eval(&mut app, "if(history.state!==7||marker.value!==17)throw Error('fragment predecessor state');");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
}

#[test]
fn history_replace_state_survives_real_reload_and_rejoins_fragment_document_group() {
    let site = Site::new();
    let mut app = open(&site, "/history?temporary=1#one");
    wait(&mut app, |app| !app.is_loading());
    app.navigate_location(site.location("/history?temporary=1#two"), true);
    eval(&mut app, "history.replaceState('kept café','','/history?clean=1#two');var oldRealm=1;");
    app.navigate_location(site.location("/fresh"), true);
    wait(&mut app, |app| !app.is_loading());
    app.history_move(-1);
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(history.state!=='kept café'||typeof oldRealm!=='undefined')throw Error('reload session data');var revived=27;");
    let epoch = app.script_epoch;
    let requests = site.requests.lock().unwrap().len();
    app.history_move(-1);
    eval(&mut app, "if(revived!==27||history.state!==null||location.search!=='?temporary=1')throw Error('revived group back');");
    app.history_move(1);
    eval(&mut app, "if(revived!==27||history.state!=='kept café'||location.search!=='?clean=1')throw Error('revived group forward');");
    assert_eq!(site.requests.lock().unwrap().len(), requests);
    assert_eq!(app.script_epoch, epoch);
    app.reload();
    wait(&mut app, |app| !app.is_loading());
    assert!(app.script_epoch > epoch);
    eval(&mut app, "if(history.state!=='kept café'||typeof revived!=='undefined')throw Error('real reload');var afterReload=39;");
    let requests = site.requests.lock().unwrap().len();
    app.history_move(-1);
    eval(&mut app, "if(afterReload!==39||history.state!==null)throw Error('reload group');");
    assert_eq!(site.requests.lock().unwrap().len(), requests);
}

#[test]
fn history_replace_state_redirects_clear_data_and_do_not_revive_sibling_entries() {
    for cross_origin in [false, true] {
        let site = Site::new();
        let remote = Site::new();
        let mut app = open(&site, "/history-redirect?first=1#one");
        wait(&mut app, |app| !app.is_loading());
        app.navigate_location(site.location("/history-redirect?first=1#two"), true);
        eval(&mut app, "history.replaceState('private-state','');");
        app.navigate_location(site.location("/fresh"), true);
        wait(&mut app, |app| !app.is_loading());
        let redirect_target = if cross_origin { remote.location("/fresh#two") } else { site.location("/history-after-redirect?first=1#two") };
        *site.redirect.lock().unwrap() = Some(redirect_target.display());
        let before_redirect = app.script_epoch;
        app.history_move(-1);
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(app.location, redirect_target);
        assert!(app.script_epoch > before_redirect);
        eval(&mut app, "if(history.state!==null)throw Error('redirect state leak');var redirectRealm=57;");
        let epoch = app.script_epoch;
        let requests = site.requests.lock().unwrap().len();
        app.history_move(-1);
        wait(&mut app, |app| !app.is_loading());
        assert!(app.script_epoch > epoch, "redirected entry must not alias an unloaded sibling");
        assert!(site.requests.lock().unwrap().len() > requests);
        assert_eq!(app.location, site.location("/history-redirect?first=1#one"));
        eval(&mut app, "if(typeof redirectRealm!=='undefined'||history.state!==null)throw Error('redirected sibling realm');");
    }
}

#[test]
fn history_replace_state_commits_before_real_form_default_or_cancellation() {
    for cancel in [false, true] {
        let site = Site::new();
        let mut app = open(&site, "/history-form/start");
        wait(&mut app, |app| !app.is_loading());
        eval(&mut app, &format!("document.getElementById('history-form').onsubmit=function(event){{history.replaceState(null,'','/folder/history-submit');{} }};", if cancel { "event.preventDefault();" } else { "" }));
        let epoch = app.script_epoch;
        let requests = site.requests.lock().unwrap().len();
        let submit = (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some("go")).unwrap();
        app.activate_control(submit);
        if cancel {
            assert_eq!(app.location, site.location("/folder/history-submit"));
            assert_eq!(app.script_epoch, epoch);
            assert_eq!(site.requests.lock().unwrap().len(), requests);
            assert!(!app.is_loading());
        } else {
            wait(&mut app, |app| !app.is_loading());
            assert!(site.requested("/folder/history-submit?q=original&send="), "{:?}", site.requests.lock().unwrap());
            assert!(app.script_epoch > epoch);
        }
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
    }
}

#[test]
fn history_replace_state_startup_uses_new_entry_and_stop_keeps_committed_mutation() {
    let site = Site::new();
    let mut app = App::new();
    let home = app.history.borrow().entry(0).unwrap().location.clone();
    app.navigate_location(site.location("/history-startup"), true);
    wait(&mut app, |app| !app.is_loading());
    assert_eq!(app.location, site.location("/history-startup-clean?keep=2#ready"));
    assert_eq!(app.history.len(), 2);
    assert_eq!(app.history.borrow().entry(0).unwrap().location, home);
    assert_eq!(app.history.borrow().entry(1).unwrap().location, app.location);
    eval(&mut app, "if(startupMarker!==61||history.state!=='startup')throw Error('startup entry state');");
    assert_eq!(site.requests.lock().unwrap().as_slice(), ["/history-startup"]);
    let epoch = app.script_epoch;
    let outcome = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, "history.replaceState('stopped','','/history-stopped');");
    assert_eq!(outcome.errors, 0);
    assert!(app.is_loading());
    app.stop_loading();
    assert!(!app.is_loading());
    assert_eq!(app.location, site.location("/history-stopped"));
    assert_eq!(app.history.borrow().entry(1).unwrap().location, app.location);
    assert_eq!(app.script_epoch, epoch);
    eval(&mut app, "if(history.state!=='stopped'||startupMarker!==61||document.URL!==location.href)throw Error('Stop dropped committed History');");
    assert_eq!(site.requests.lock().unwrap().as_slice(), ["/history-startup"]);
}

#[test]
fn history_replace_state_keeps_explicit_base_and_updates_fallback_base_for_real_images() {
    for (path, expected, document_base) in [("/history-explicit-base", "/assets/one.ppm", false), ("/history-blocked-base", "/folder/one.ppm", true)] {
        let site = Site::new();
        let mut app = open(&site, path);
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(app.base_is_document_url, document_base);
        let requests = site.requests.lock().unwrap().len();
        eval(&mut app, "history.replaceState(null,'','/folder/history-clean?keep=2');if(document.URL!==location.origin+'/folder/history-clean?keep=2')throw Error('base rewrite');");
        assert_eq!(site.requests.lock().unwrap().len(), requests);
        eval(&mut app, "img.src='one.ppm';");
        wait(&mut app, |app| !app.is_loading());
        assert!(site.requested(expected), "{path}\n{:?}", site.requests.lock().unwrap());
        assert_eq!(app.images[&image(&app)].pixels, [0xffff0000; 2]);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
    }
}

#[test]
fn node_base_uri_actual_app_admitted_csp_base_history_resources_editor_pixels_and_link() {
    for (path,expected,explicit) in [("/history-explicit-base","/assets/one.ppm",true),("/history-blocked-base","/folder/one.ppm",false)] {
        let site=Site::new();let mut app=open(&site,path);wait(&mut app,|app|!app.is_loading());
        let entry=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some("entry")).unwrap();
        let rect=app.page.controls.iter().find(|r|r.node==entry).unwrap();
        let (x,y)=(rect.x+8,app.content_top()+rect.y+8-app.scroll);
        app.pointer_down(x,y,false);app.pointer_up(x,y);app.paste("edited");
        let v=&app.forms.controls[&entry].value;let editor=(v.text(),v.cursor,v.anchor,v.offset);
        assert!(editor.0.contains("edited"),"trusted native editing must occur");
        let before=site.requests.lock().unwrap().len();
        let initial=if explicit {site.location("/assets/").display()}else{site.location(path).display()};
        eval(&mut app,&format!("if(document.baseURI!=={}||document.body.baseURI!==document.baseURI||img.baseURI!==document.baseURI)throw 'actual admitted base';var getBase=Object.getOwnPropertyDescriptor(Node.prototype,'baseURI').get;",format!("{initial:?}")));
        eval(&mut app,"history.replaceState(null,'','/folder/uri-ready.html?keep=2');img.style.cssText='position:absolute;left:10px;top:100px;width:40px;height:20px';var projected=new URL('one.ppm',getBase.call(img)).href;img.src=projected;");
        wait(&mut app,|app|!app.is_loading());
        assert!(site.requested(expected),"{path}: {:?}",site.requests.lock().unwrap());
        assert_eq!(site.requests.lock().unwrap().len(),before+1,"URI reads and History must not fetch");
        assert_eq!(app.images[&image(&app)].pixels,[0xffff0000;2]);
        let v=&app.forms.controls[&entry].value;assert_eq!((v.text(),v.cursor,v.anchor,v.offset),editor);
        let canvas=app.draw();assert_eq!(canvas.pixels[(app.content_top()+110-app.scroll) as usize*canvas.width+20]&0xffffff,0xff0000);
        eval(&mut app,"var uriLink=document.createElement('a');uriLink.id='uri-link';uriLink.href=location.href+'#destination';uriLink.textContent='Continue';uriLink.style.cssText='position:absolute;left:260px;top:10px;width:120px;height:30px;display:block;background-color:#2040e0';document.body.appendChild(uriLink);if(getBase.call(document)!==img.baseURI||new URL('one.ppm',document.baseURI).href!==projected)throw 'same authority';");
        let link=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some("uri-link")).unwrap();
        assert_eq!(app.page.link_node_at(280,20),Some(link));
        let y=app.content_top()+20-app.scroll;app.pointer_down(280,y,false);app.pointer_up(280,y);
        assert_eq!(app.location.fragment.as_deref(), Some("destination"));
        let v=&app.forms.controls[&entry].value;assert_eq!((v.text(),v.cursor,v.anchor,v.offset),editor);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    }
}

// Worker-slot controls only: real loopback bytes and the normal decoder, with
// no claim of background cascade/layout/paint or element-event acceptance.
/// A picture ends the process of its tab. The tab says so and shows the next
/// picture, and two other tabs do not notice it.
#[test]
fn a_picture_that_ends_its_decoder_leaves_the_window_and_the_other_tabs() {
    use crate::loader::page_process::tests::running;
    let site = Site::new();
    let mut tabs: Vec<App> = (0..3).map(|_| {
        let mut app = App::new();
        app.resize(640, 480);
        app.navigate_location(site.location("/fresh"), true);
        wait(&mut app, |app| !app.is_loading() && app.title().contains("Fresh document"));
        app
    }).collect();
    let show = |app: &mut App, path: &str, title: &str| {
        eval(app, &format!("var picture = new Image(); picture.onload = function () {{ document.title = 'shown ' + picture.naturalHeight; }}; \
            picture.onerror = function () {{ document.title = 'failed'; }}; document.body.appendChild(picture); picture.src = '{path}';"));
        wait(app, |app| app.title().contains(title));
        eval(app, "document.title = 'next';");
    };
    for app in &mut tabs { show(app, "/two.ppm", "shown 3"); }
    let numbers: Vec<_> = tabs.iter().map(|app| running(app.page_side).unwrap()).collect();
    assert_eq!(numbers.iter().collect::<std::collections::BTreeSet<_>>().len(), 3, "each tab has a process");
    show(&mut tabs[1], "/ends.ppm", "failed");
    assert!(tabs[1].events.iter().any(|event| event.ends_with(": The page process has ended.")), "{:?}", tabs[1].events);
    for at in [0, 2] {
        show(&mut tabs[at], "/one.ppm", "shown 1");
        assert_eq!(running(tabs[at].page_side), Some(numbers[at]));
    }
    // The page has not loaded this one before.
    show(&mut tabs[1], "/one.ppm", "shown 1");
    assert!(running(tabs[1].page_side).is_some_and(|number| number != numbers[1]));
    let side = tabs[0].page_side;
    drop(tabs);
    assert_eq!(running(side), None, "a tab that closes takes its process along");
}

fn image_slot_job(app: &App, site: &Site, background: bool, generation: u64, source: &str) -> Job {
    let origin = site.location("/start");
    Job {
        side: app.page_side,
        epoch: 19,
        slot: if background { Slot::Background } else { Slot::ScriptImage },
        request: DynamicImage { outside: false, available: false, marks: crate::http::image_request::ImageMarks::PLAIN, node: 7, generation, source: source.into(), density: 1.0, base: origin.clone(),
            policy: crate::csp::PolicySet::new(&origin), origin },
        blocking: Arc::new(crate::blocking::Policy::new(&app.profile.data().settings.blocking)),
        network: app.network.clone(), cancel: Arc::new(AtomicBool::new(false)), enabled: true,
    }
}

#[test]
fn the_thread_that_fetches_a_picture_does_not_decode_it() {
    let site = Site::new();
    let app = App::new();
    let load = |slot, source: &str| {
        let job = Job { slot, ..image_slot_job(&app, &site, false, 1, source) };
        let result = fetch(&job, &app.trust, app.cookies.clone(), &mut Vec::new());
        (result, loader::page_decode::tests::seen())
    };
    for slot in [Slot::ScriptImage, Slot::Background, Slot::ResponsiveImage] {
        let (result, seen) = load(slot, "/two.ppm");
        assert!(result.unwrap().as_image().is_some());
        assert_eq!(seen, ["Picture on page-decode"]);
    }
    let (result, seen) = load(Slot::ScriptImage, "data:image/x-portable-pixmap,P3%201%201%20255%20255%200%200");
    assert_eq!(result.unwrap().as_image().unwrap().bitmap.pixels, [0xffff0000]);
    assert_eq!(seen, ["DataAddress on page-decode", "Picture on page-decode"]);
    for (slot, seen) in [(Slot::SvgFile, "SvgFile on page-decode"), (Slot::SvgPicture, "SvgPicture on page-decode")] {
        let (result, ran) = load(slot, "/shape.svg");
        assert!(matches!(result.unwrap(), Loaded::Svg(_)));
        assert_eq!(ran, [seen]);
    }
    // A damaged picture is refused. The body of an error can be a picture, and
    // if it is none, the error is reported.
    let (result, seen) = load(Slot::ScriptImage, "/bad.ppm");
    assert!(result.is_err());
    assert_eq!(seen, ["Picture on page-decode"]);
    let (result, seen) = load(Slot::ScriptImage, "/missing.ppm");
    assert!(result.err().unwrap().contains("HTTP 404"));
    assert_eq!(seen, ["Picture on page-decode"]);
}

fn image_slot_wait(condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(6);
    while !condition() {
        assert!(Instant::now() < deadline, "Owned image worker did not reach the requested state.");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn image_worker_slot_cancellation_preserves_other_active_decode_and_removes_only_queued_slot() {
    for canceled_background in [false, true] {
        let site = Site::new();
        let app = App::new();
        let worker = Worker::new(app.wake.clone(), app.trust.clone(), app.cookies.clone()).unwrap();
        let active = image_slot_job(&app, &site, !canceled_background, 1, "/held.ppm");
        let active_cancel = active.cancel.clone();
        worker.submit(active).unwrap();
        image_slot_wait(|| site.requested("/held.ppm"));
        worker.submit(image_slot_job(&app, &site, canceled_background, 2, "/two.ppm")).unwrap();
        worker.cancel_node(7, if canceled_background { Slot::Background } else { Slot::ScriptImage });
        assert!(!active_cancel.load(Ordering::Relaxed), "Other slot's active decode was canceled.");
        assert!(worker.state.0.lock().unwrap().queue.is_empty());
        site.release();
        image_slot_wait(|| worker.state.0.lock().unwrap().completed.len() == 1);
        let completion = worker.poll(false).unwrap();
        assert_eq!(completion.slot == Slot::Background, !canceled_background);
        assert_eq!((completion.epoch, completion.request.node, completion.request.generation), (19, 7, 1));
        let asset = completion.result.as_ref().ok().and_then(Loaded::as_image).unwrap();
        assert_eq!((asset.bitmap.width, asset.bitmap.height), (4, 2));
        assert_eq!(asset.bitmap.pixels, [0xff0000ff; 8]);
        let label = if completion.slot == Slot::Background { "BACKGROUND IMAGE node 7: decoded 4 x 2 pixels" }
            else { "DYNAMIC IMAGE node 7: decoded 4 x 2 pixels" };
        assert!(completion.events.iter().any(|event| event == label));
        assert!(!site.requested("/two.ppm"));
        assert!(worker.poll(false).is_none());
    }
}

#[test]
fn image_worker_slot_cancellation_aborts_selected_active_and_preserves_other_queued_request() {
    for canceled_background in [false, true] {
        let site = Site::new();
        let app = App::new();
        let worker = Worker::new(app.wake.clone(), app.trust.clone(), app.cookies.clone()).unwrap();
        let active = image_slot_job(&app, &site, canceled_background, 1, "/held.ppm");
        let active_cancel = active.cancel.clone();
        worker.submit(active).unwrap();
        image_slot_wait(|| site.requested("/held.ppm"));
        worker.submit(image_slot_job(&app, &site, !canceled_background, 2, "/two.ppm")).unwrap();
        worker.cancel_node(7, if canceled_background { Slot::Background } else { Slot::ScriptImage });
        assert!(active_cancel.load(Ordering::Relaxed));
        {
            let state = worker.state.0.lock().unwrap();
            assert_eq!(state.queue.len(), 1);
            assert_eq!(state.queue[0].slot == Slot::Background, !canceled_background);
        }
        site.release();
        image_slot_wait(|| worker.state.0.lock().unwrap().completed.len() == 1);
        let completion = worker.poll(false).unwrap();
        assert_eq!((completion.slot == Slot::Background, completion.request.generation), (!canceled_background, 2));
        let asset = completion.result.as_ref().ok().and_then(Loaded::as_image).unwrap();
        assert_eq!((asset.bitmap.width, asset.bitmap.height), (1, 3));
        assert_eq!(asset.bitmap.pixels, [0xff00ff00; 3]);
        assert!(site.requested("/two.ppm"));
        assert!(worker.poll(false).is_none());
    }
}

#[test]
fn image_worker_slot_cancellation_keeps_other_completed_pixels() {
    for canceled_background in [false, true] {
        let site = Site::new();
        let app = App::new();
        let worker = Worker::new(app.wake.clone(), app.trust.clone(), app.cookies.clone()).unwrap();
        worker.submit(image_slot_job(&app, &site, false, 1, "/one.ppm")).unwrap();
        worker.submit(image_slot_job(&app, &site, true, 2, "/two.ppm")).unwrap();
        image_slot_wait(|| worker.state.0.lock().unwrap().completed.len() == 2);
        worker.cancel_node(7, if canceled_background { Slot::Background } else { Slot::ScriptImage });
        let completion = worker.poll(false).unwrap();
        assert_eq!(completion.slot == Slot::Background, !canceled_background);
        let asset = completion.result.as_ref().ok().and_then(Loaded::as_image).unwrap();
        let expected: &[u32] = if completion.slot == Slot::Background { &[0xff00ff00; 3] } else { &[0xffff0000; 2] };
        assert_eq!(asset.bitmap.pixels.as_slice(), expected);
        assert!(worker.poll(false).is_none());
    }
}

#[test]
fn image_worker_background_only_poll_leaves_element_fifo_and_pixels_intact() {
    let site = Site::new();
    let app = App::new();
    let worker = Worker::new(app.wake.clone(), app.trust.clone(), app.cookies.clone()).unwrap();
    worker.submit(image_slot_job(&app, &site, false, 1, "/one.ppm")).unwrap();
    worker.submit(image_slot_job(&app, &site, true, 2, "/two.ppm")).unwrap();
    worker.submit(image_slot_job(&app, &site, false, 3, "/one.ppm")).unwrap();
    image_slot_wait(|| worker.state.0.lock().unwrap().completed.len() == 3);
    let background = worker.poll(true).unwrap();
    assert_eq!(background.slot, Slot::Background);
    assert_eq!(background.request.generation, 2);
    assert_eq!(background.result.unwrap().image().unwrap().bitmap.pixels, [0xff00ff00; 3]);
    assert!(worker.poll(true).is_none(), "Paused script's element completions must remain queued.");
    assert_eq!(worker.state.0.lock().unwrap().completed.len(), 2);
    for generation in [1, 3] {
        let element = worker.poll(false).unwrap();
        assert_eq!(element.slot, Slot::ScriptImage);
        assert_eq!(element.request.generation, generation);
        assert_eq!(element.result.unwrap().image().unwrap().bitmap.pixels, [0xffff0000; 2]);
    }
    assert!(worker.poll(false).is_none());
}

#[test]
fn history_push_state_startup_order_branching_and_native_back_preserve_live_document(){
    let site=Site::new();let mut app=open(&site,"/history-push-startup");wait(&mut app,|app|!app.is_loading());
    assert_eq!(app.history.len(),4);assert_eq!(app.history_index,3);assert_eq!(app.location,site.location("/history-push-startup?p=3#third"));
    let epoch=app.script_epoch;let nodes=app.document.nodes.as_ptr();let requests=site.requests.lock().unwrap().len();
    eval(&mut app,"var kept=document.getElementById('entry');kept.value='edited';if(historyRuns!==1||history.state!=='third')throw 'real startup entries';");
    let control=app.document.nodes.iter().enumerate().find_map(|(node,_)|(app.document.attr(node,"id")==Some("entry")).then_some(node)).unwrap();
    {let editor=&mut app.forms.controls.get_mut(&control).unwrap().value;editor.cursor=4;editor.anchor=1;editor.offset=2;}
    app.history_move(-1);assert_eq!(app.location,site.location("/history-push-startup?p=2#second"));
    eval(&mut app,"if(history.state!=='replaced'||historyRuns!==1||document.getElementById('entry')!==kept||kept.value!=='edited')throw 'real Back state and document';");
    app.history_move(-1);eval(&mut app,"if(history.state!==null||history.length!==historyStart+2||historyRuns!==1)throw 'real predecessor entry';");
    app.history_move(1);eval(&mut app,"history.pushState('branch','','?branch=4');if(history.state!=='branch'||history.length!==historyStart+2)throw 'real forward branch truncation';");
    assert_eq!(app.history.len(),4);assert_eq!(app.history_index,3);assert_eq!(app.location,site.location("/history-push-startup?branch=4"));
    assert_eq!(app.script_epoch,epoch);assert_eq!(app.document.nodes.as_ptr(),nodes);assert_eq!(site.requests.lock().unwrap().len(),requests);
    let editor=&app.forms.controls[&control].value;assert_eq!((editor.text(),editor.cursor,editor.anchor,editor.offset),("edited".into(),4,1,2));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
}
#[test]
fn history_push_state_reentrant_conversion_origin_guards_and_scroll_restoration_are_real(){
    let site=Site::new();let mut app=open(&site,"/history");wait(&mut app,|app|!app.is_loading());
    let requests=site.requests.lock().unwrap().len();let length=app.history.len();let epoch=app.script_epoch;
    eval(&mut app,r#"
var push=history.pushState,startLength=history.length,touched=0;
if(typeof push!=='function'||push.length!==2||push!==history.pushState)throw 'real saved pushState';
try{push.call({},null,'',{toString:function(){touched++;return '/bad';}});throw 'fake History receiver';}catch(e){if(e.name!=='TypeError')throw e;}
if(touched)throw 'brand converted URL';
var title={toString:function(){touched++;history.pushState('inner','','/folder/inner');return 'unused';}};
push.call(history,'outer',title,'../outer#ready');
if(touched!==1||history.length!==startLength+2||history.state!=='outer'||location.pathname!=='/outer'||document.URL!==location.href)throw 'reentrant ordered pushes';
var before=location.href,count=history.length,caught=0;
try{history.pushState('bad','','https://other-history.test/');}catch(e){if(e.name==='SecurityError')caught++;}
try{history.pushState(function(){},'','https://other-history.test/');}catch(e){if(e.name==='DataCloneError')caught++;}
try{history.pushState(null);}catch(e){if(e.name==='TypeError')caught++;}
var marker={},url={toString:function(){throw marker;}};try{history.pushState(null,'',url);}catch(e){if(e===marker)caught++;}
if(caught!==4||location.href!==before||history.length!==count||history.state!=='outer')throw 'push refusal changed current entry';
"#);
    assert_eq!(app.history.len(),length+2);app.set_scroll(120);
    eval(&mut app,"history.pushState('scrolled','','#scroll');");assert_eq!(app.scroll,120);
    app.set_scroll(240);eval(&mut app,"history.replaceState('positioned','');");
    app.history_move(-1);assert_eq!(app.scroll,120);eval(&mut app,"if(history.state!=='outer')throw 'scroll predecessor state';");
    app.history_move(1);assert_eq!(app.scroll,240);eval(&mut app,"if(history.state!=='positioned')throw 'scroll successor state';");
    assert_eq!(site.requests.lock().unwrap().len(),requests);assert_eq!(app.script_epoch,epoch);
}

#[test]
fn inline_history_scroll_restoration_respects_manual_traversal_and_reload() {
    let site = Site::new();
    let mut app = open(&site, "/history");
    wait(&mut app, |app| !app.is_loading());
    app.set_scroll(120);
    eval(&mut app, "history.pushState('second','','#second');history.scrollRestoration='manual';");
    app.set_scroll(300);

    app.history_move(-1);
    assert_eq!(app.scroll, 120);
    app.set_scroll(210);
    app.history_move(1);
    assert_eq!(app.scroll, 210, "manual entry restored a saved offset");
    eval(&mut app, r#"
        if(history.scrollRestoration!=='manual'||history.state!=='second')throw 'forward entry';
        window.onpopstate=function(e){
            if(!e.isTrusted||e.state!==null)throw 'wrong traversal';
            history.scrollRestoration='manual';
            history.replaceState('rewritten','','#updated');
            document.title='Stopped automatic scroll';
        };
    "#);
    app.history_move(-1);
    assert_eq!(app.document.title, "Stopped automatic scroll");
    assert_eq!(app.scroll, 210, "listener's manual mode applied too late");
    assert_eq!(app.location.fragment.as_deref(), Some("updated"));

    app.set_scroll(420);
    app.navigate_location(site.location("/fresh"), false);
    wait(&mut app, |app| !app.is_loading());
    let fresh = app.script_epoch;
    app.history_move(-1);
    wait(&mut app, |app| app.script_epoch != fresh && !app.is_loading());
    assert_eq!(app.scroll, 0, "manual mode restored scroll across documents");
    eval(&mut app, "if(history.scrollRestoration!=='manual')throw 'cross-document history lost mode';");
    app.set_scroll(250);
    let epoch = app.script_epoch;
    eval(&mut app, "history.replaceState('kept','');history.go();");
    wait(&mut app, |app| app.script_epoch != epoch && !app.is_loading());
    assert_eq!(app.scroll, 0, "manual mode restored scroll on reload");
    eval(&mut app, r#"
        if(history.scrollRestoration!=='manual'||history.state!=='kept')throw 'reload lost entry metadata';
        history.scrollRestoration='auto';
    "#);
    app.set_scroll(170);
    let epoch = app.script_epoch;
    eval(&mut app, "location.reload();");
    wait(&mut app, |app| app.script_epoch != epoch && !app.is_loading());
    assert_eq!(app.scroll, 170);
    eval(&mut app, "if(history.scrollRestoration!=='auto'||history.state!=='kept')throw 'Location reload lost entry metadata';");
}

#[test]
fn native_history_reload_reconciles_stale_viewport_mode_before_and_after_loader_tail() {
    use crate::app::page_worker::{Command, InspectorCommand, PageWorkers};
    use crate::app::session::{Limits, Session};
    use crate::session_history::ScrollRestoration::{Auto, Manual};

    let site = Site::new();
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, err)| err).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    let mut app = App::new();
    let location = site.location("/history");
    app.resize(640, 480);
    app.attach_native_page_owner(tab, PageWorkers::new(1).unwrap());
    app.navigate_location(location.clone(), true);
    let settled = |app: &App| !app.is_loading() && !app.native_page_busy() && app.native_page_frame().is_some();
    wait(&mut app, settled);
    for (source, mode, stale, expected) in [("manual", Manual, Auto, 0), ("auto", Auto, Manual, 175)] {
        app.set_scroll(175);
        wait(&mut app, |app| settled(app) && app.native_page_frame().unwrap().scroll == 175);
        let page_key = app.native_page_key().unwrap();
        let command = InspectorCommand::Evaluate(format!("history.scrollRestoration='{source}';"));
        app.try_native_page_command(Command::Inspector(page_key, command)).map_err(|(err, _)| err).unwrap();
        wait(&mut app, |app| settled(app) && app.history_controls().scroll_restoration() == mode);

        // Supply the stale mode collected before this worker turn, through the
        // same streaming reload path used by Location.reload().
        app.start_network(
            location.clone(),
            NavigationKind::Reload { viewport: 175, mode: stale },
            crate::http::FetchMode::FullReload,
        );
        wait(&mut app, |app| {
            settled(app) && app.native_page_key().is_some_and(|next| next.document != page_key.document)
        });
        assert!(!app.failed, "{}", app.status);
        assert_eq!(app.history_controls().scroll_restoration(), mode);
        assert_eq!(app.scroll, expected);
        assert_eq!(app.native_page_frame().unwrap().scroll, expected);
    }
}

#[test]
fn history_replacement_retires_only_the_admitted_outgoing_realm() {
    use crate::app::page_worker::PageWorkers;
    use crate::app::session::{Limits, Session};

    for native in [false, true] {
        let site = Site::new();
        let mut app = App::new();
        if native {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, err)| err).unwrap();
            let window = session.window_ids().next().unwrap();
            let tab = session.active(window).unwrap().unwrap();
            app.attach_native_page_owner(tab, PageWorkers::new(1).unwrap());
        }
        let location = site.location("/history-retire");
        let url = location.url.as_ref().unwrap();
        app.resize(640, 480);
        app.navigate_location(location.clone(), true);
        let settled = |app: &App| !app.is_loading() && !app.native_page_busy();
        wait(&mut app, |app| settled(app) && app.document.title == "Original realm");
        let original = app.script_epoch;
        app.navigate_location(site.location("/history-length-failure"), false);
        wait(&mut app, |app| settled(app) && app.failed);
        assert_eq!(app.script_epoch, original);
        assert_eq!(app.document.title, "Original realm");
        assert_eq!(app.cookies.document(url), "", "refused loader retired the old realm");

        app.set_scroll(175);
        if native {
            wait(&mut app, |app| settled(app) && app.native_page_frame().is_some_and(|frame| frame.scroll == 175));
        }
        app.reload();
        wait(&mut app, |app| settled(app) && app.script_epoch != original);
        assert_eq!(app.document.title, "Retirement complete");
        assert_eq!(app.location, location);
        assert_eq!(app.scroll, 0, "retiring handler's manual mode did not reach reload");
        assert_eq!(app.cookies.document(url), "retired=unload");
        for _ in 0..4 {
            app.poll_script_timer();
            app.poll_load();
        }
        assert_eq!(app.cookies.document(url), "retired=unload");
        assert!(!site.requested("/fresh"));
    }
}

#[test]
fn history_closing_tabs_and_windows_retires_only_the_removed_document() {
    use crate::app::session::{Limits, Session};

    for native in [false, true] {
        let site = Site::new();
        let location = site.location("/history-close");
        let mut app = App::new();
        let displayed = |app: &App| !app.is_loading() && app.document.title == "Close fixture";
        if !native {
            app.navigate_location(location.clone(), false);
            wait(&mut app, displayed);
            let cancelled = crate::javascript::ExecutionInterrupt::new();
            cancelled.cancel();
            app.scripting.as_mut().unwrap().set_execution_interrupt(cancelled);
        }
        let cookies = app.cookies.clone();
        let mut session = Session::adopt(Box::new(app), Limits::default()).map_err(|(_, err)| err).unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        if native {
            session.with_tab(tab, |app| {
                app.navigate_location(location.clone(), false);
                wait(app, displayed);
                assert!(app.native_page_active());
            }).unwrap();
        }

        let (survivor_window, survivor) = session.new_window(640, 480).unwrap();
        if native {
            session.close_window(window).unwrap();
        } else {
            session.close_tab(tab).unwrap();
        }
        assert!(session.observe_tab(tab, |_| ()).is_err());
        let deadline = Instant::now() + Duration::from_secs(10);
        while session.poll_closed_pages() {
            assert!(Instant::now() < deadline, "The closed worker did not retire.");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(session.active(survivor_window).unwrap(), Some(survivor));
        assert_eq!(cookies.document(location.url.as_ref().unwrap()), "closing=done");
        assert!(!site.requested("/fresh"));
    }
}

#[test]
fn beforeunload_navigation_checks_before_fetch_and_refuses_stale_answers() {
    for native in [false, true] {
        let site = Site::new();
        let source = site.location("/beforeunload-start");
        let mut app = beforeunload_app(native);
        app.navigate_location(source.clone(), false);
        wait(&mut app, |app| !app.is_loading() && app.document.title == "Beforeunload ready");
        activate_beforeunload_app(&mut app, native);
        let original = app.script_epoch;
        let original_index = app.history_index;
        let url = source.url.as_ref().unwrap();
        app.navigate_location(site.location("/beforeunload-denied"), false);
        let denied = wait_beforeunload_prompt(&mut app);
        assert_eq!(app.cookies.document(url), "checked=1");
        assert!(!site.requested("/beforeunload-denied"));
        assert!(app.take_beforeunload_prompt().is_none());
        app.confirm_beforeunload(denied, false);
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(app.script_epoch, original);
        assert_eq!(app.history_index, original_index);
        assert_eq!(app.location, source);
        assert!(!site.requested("/reentrant-form"));

        app.navigate_location(site.location("/fresh"), false);
        app.confirm_beforeunload(denied, true);
        let accepted = wait_beforeunload_prompt(&mut app);
        assert_ne!(accepted, denied);
        assert_eq!(app.cookies.document(url), "checked=2");
        assert!(!site.requested("/fresh"));
        app.confirm_beforeunload(accepted, true);
        wait(&mut app, |app| !app.is_loading() && app.document.title == "Fresh document");
        assert_ne!(app.script_epoch, original);
        assert!(app.cookies.document(url).contains("retired=yes"));
        assert!(!site.requested("/beforeunload-denied"));
        assert!(!site.requested("/reentrant"));
        assert!(!site.requested("/reentrant-form"));
    }
}

fn beforeunload_app(native: bool) -> App {
    use crate::app::page_worker::PageWorkers;
    use crate::app::session::{Limits, Session};
    let mut app = App::new();
    if native {
        let session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        app.attach_native_page_owner(tab, PageWorkers::new(1).unwrap());
    }
    app.resize(640, 480);
    app
}

fn activate_beforeunload_app(app: &mut App, native: bool) {
    if native {
        app.native_key_event(crate::scripting::KeyboardInput {
            key_code: 0x41, key: "a".into(), code: "KeyA".into(), down: true, ..Default::default()
        });
        wait(app, |app| !app.is_loading());
    } else {
        app.scripting.as_mut().unwrap().notify_user_activation();
    }
}

fn wait_beforeunload_prompt(app: &mut App) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        if let Some(id) = app.take_beforeunload_prompt() { return id; }
        assert!(Instant::now() < deadline, "The live navigation prompt did not arrive.");
        app.poll_load();
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn beforeunload_history_revalidates_the_selected_destination_before_fetch() {
    for native in [false, true] {
        let site = Site::new();
        let destination = site.location("/fresh");
        let source = site.location("/beforeunload-history");
        let mut app = beforeunload_app(native);
        app.navigate_location(destination, false);
        wait(&mut app, |app| !app.is_loading() && app.document.title == "Fresh document");
        app.navigate_location(source.clone(), false);
        wait(&mut app, |app| !app.is_loading() && app.document.title == "History preflight ready");
        activate_beforeunload_app(&mut app, native);
        let epoch = app.script_epoch;
        app.history_move(-1);
        if native {
            let id = wait_beforeunload_prompt(&mut app);
            app.confirm_beforeunload(id, true);
        }
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(app.script_epoch, epoch);
        assert_eq!(app.location, site.location("/beforeunload-history?changed"));
        assert_eq!(app.cookies.document(source.url.as_ref().unwrap()), "traversal=checked");
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| path.as_str() == "/fresh").count(), 1);
    }
}

#[test]
fn beforeunload_newer_address_supersedes_a_queued_back_selection() {
    for stopped in [false, true] {
        let site = Site::new();
        let mut app = beforeunload_app(true);
        let older = site.location("/older-entry");
        app.navigate_location(older.clone(), false);
        wait(&mut app, |app| !app.is_loading() && app.location == older);
        let source = site.location("/beforeunload-start");
        app.navigate_location(source.clone(), false);
        wait(&mut app, |app| !app.is_loading() && app.document.title == "Beforeunload ready");
        activate_beforeunload_app(&mut app, true);
        if stopped { app.stop_loading(); }
        app.history_move(-1);
        if stopped {
            wait(&mut app, |app| !app.native_page_stopped() && app.history_selection_restores_stop());
        }
        app.open_address(&site.location("/fresh").display());
        let id = wait_beforeunload_prompt(&mut app);
        app.confirm_beforeunload(id, !stopped);
        if stopped {
            assert!(app.native_page_stopped());
            assert_eq!(app.location, source);
            assert!(!site.requested("/fresh"));
        } else {
            wait(&mut app, |app| !app.is_loading() && app.document.title == "Fresh document");
        }
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| path.as_str() == "/older-entry").count(), 1);
    }
}

#[test]
fn beforeunload_denying_back_preserves_the_preexisting_native_stop() {
    let site = Site::new();
    let mut app = beforeunload_app(true);
    let older = site.location("/fresh");
    app.navigate_location(older, false);
    wait(&mut app, |app| !app.is_loading() && app.document.title == "Fresh document");
    let source = site.location("/beforeunload-start");
    app.navigate_location(source.clone(), false);
    wait(&mut app, |app| !app.is_loading() && app.document.title == "Beforeunload ready");
    activate_beforeunload_app(&mut app, true);
    app.stop_loading();
    assert!(app.native_page_stopped());
    app.history_move(-1);
    let id = wait_beforeunload_prompt(&mut app);
    app.confirm_beforeunload(id, false);
    assert!(app.native_page_stopped());
    assert_eq!(app.location, source);
    assert_eq!(site.requests.lock().unwrap().iter().filter(|path| path.as_str() == "/fresh").count(), 1);
}

fn wait_for_session_close(
    session: &mut crate::app::session::Session,
    window: crate::app::session::WindowId,
) -> crate::app::session::CloseProgress {
    use crate::app::session::CloseProgress;
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        session.poll(4).unwrap();
        let progress = session.poll_requested_close(window, true).unwrap();
        if !matches!(progress, CloseProgress::Pending) { return progress; }
        assert!(Instant::now() < deadline, "Tab close preflight did not finish.");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn beforeunload_window_close_waits_for_every_tab_and_denial_preserves_them_all() {
    use crate::app::session::{CloseProgress, Limits, Session};
    let site = Site::new();
    let source = site.location("/beforeunload-start");
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let first = session.active(window).unwrap().unwrap();
    let second = session.new_tab(window).unwrap();
    for tab in [first, second] {
        session.switch_tab(window, tab).unwrap();
        session.with_tab(tab, |app| {
            app.navigate_location(source.clone(), false);
            wait(app, |app| !app.is_loading() && app.document.title == "Beforeunload ready");
            activate_beforeunload_app(app, true);
        }).unwrap();
    }
    session.request_close(window, None).unwrap();
    let CloseProgress::Prompt(foreground) = wait_for_session_close(&mut session, window) else { panic!("Missing active tab close prompt") };
    assert_eq!(foreground.tab, second);
    session.answer_close(window, foreground, true).unwrap();
    let CloseProgress::Prompt(background) = wait_for_session_close(&mut session, window) else { panic!("Missing background tab close prompt") };
    assert_eq!(background.tab, first);
    assert_eq!(session.tab_count(), 2);
    session.answer_close(window, background, false).unwrap();
    assert!(matches!(wait_for_session_close(&mut session, window), CloseProgress::Idle));
    assert_eq!(session.tab_count(), 2);
    assert_eq!(session.active(window).unwrap(), Some(second));
    assert!(!session.observe_tab(second, |app| app.cookies.document(source.url.as_ref().unwrap())).unwrap().contains("retired=yes"));

    session.request_close(window, None).unwrap();
    let CloseProgress::Prompt(stale_membership) = wait_for_session_close(&mut session, window) else { panic!("Missing close prompt before tab addition") };
    let added = session.new_tab(window).unwrap();
    session.answer_close(window, stale_membership, true).unwrap();
    assert!(matches!(wait_for_session_close(&mut session, window), CloseProgress::Idle));
    assert_eq!(session.tab_count(), 3);
    session.close_tab(added).unwrap();

    session.request_close(window, Some(first)).unwrap();
    let CloseProgress::Prompt(old_tab) = wait_for_session_close(&mut session, window) else { panic!("Missing initial tab close prompt") };
    session.request_close(window, Some(second)).unwrap();
    session.answer_close(window, old_tab, true).unwrap();
    let CloseProgress::Prompt(foreground) = wait_for_session_close(&mut session, window) else { panic!("Distinct tab request was lost") };
    assert_eq!(foreground.tab, second);
    session.request_close(window, Some(second)).unwrap();
    session.request_close(window, None).unwrap();
    assert!(session.close_question_current(window, foreground));
    session.answer_close(window, background, true).unwrap();
    session.answer_close(window, foreground, true).unwrap();
    assert_eq!(session.tab_count(), 2, "Accepting the tab check cannot complete the newer window request");
    let CloseProgress::Prompt(background) = wait_for_session_close(&mut session, window) else { panic!("Missing retried background tab close prompt") };
    session.answer_close(window, background, true).unwrap();
    assert!(matches!(wait_for_session_close(&mut session, window), CloseProgress::ClosedWindow));
    assert_eq!(session.tab_count(), 0);
    assert_eq!(session.window_count(), 0);
}

#[test]
fn beforeunload_tab_close_keeps_its_window_and_retires_only_the_confirmed_tab() {
    use crate::app::session::{CloseProgress, Limits, Session};
    let site = Site::new();
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let active = session.active(window).unwrap().unwrap();
    let survivor = session.new_tab(window).unwrap();
    session.with_tab(active, |app| {
        app.navigate_location(site.location("/beforeunload-start"), false);
        wait(app, |app| !app.is_loading() && app.document.title == "Beforeunload ready");
        activate_beforeunload_app(app, true);
    }).unwrap();
    session.request_close(window, Some(active)).unwrap();
    let CloseProgress::Prompt(old_question) = wait_for_session_close(&mut session, window) else { panic!("Missing initial tab close prompt") };
    session.answer_close(window, old_question, false).unwrap();
    session.request_close(window, Some(active)).unwrap();
    let CloseProgress::Prompt(question) = wait_for_session_close(&mut session, window) else { panic!("Missing tab close prompt") };
    session.answer_close(window, old_question, true).unwrap();
    assert!(session.close_question_current(window, question));
    session.answer_close(window, question, true).unwrap();
    assert!(matches!(wait_for_session_close(&mut session, window), CloseProgress::ClosedTab));
    assert_eq!(session.window_tabs(window).unwrap(), &[survivor]);
    assert_eq!(session.active(window).unwrap(), Some(survivor));
    assert!(session.observe_tab(active, |_| ()).is_err());
}

#[test]
fn history_push_state_roundtrips_serializable_primitives_without_reusing_realm_identities(){
    let site=Site::new();let mut app=open(&site,"/history");wait(&mut app,|app|!app.is_loading());let requests=site.requests.lock().unwrap().len();
    eval(&mut app,r#"
var big=BigInt('123456789012345678901234567890'),units='\uD800x';
history.pushState(big,'','#big');if(history.state!==big||typeof history.state!=='bigint')throw 'real BigInt history primitive';
history.pushState(units,'','#units');if(history.state!==units||history.state.charCodeAt(0)!==55296)throw 'real exact UTF16 history primitive';
history.pushState(NaN,'','#nan');if(!Number.isNaN(history.state))throw 'real NaN history primitive';
history.replaceState(-0,'');if(1/history.state!==-Infinity)throw 'real signed-zero history primitive';
history.pushState(undefined,'','#undefined');if(history.state!==undefined)throw 'real undefined history primitive';
"#);
    app.history_move(-1);eval(&mut app,"if(1/history.state!==-Infinity)throw 'real signed-zero restored';");
    app.history_move(-1);eval(&mut app,"if(history.state!==units||history.state.length!==2)throw 'real UTF16 restored';");
    app.history_move(-1);eval(&mut app,"if(history.state!==big)throw 'real BigInt restored';");
    assert_eq!(site.requests.lock().unwrap().len(),requests);
}

#[test]
fn history_state_plain_graph_roundtrips_identity_cycles_and_native_popstate() {
    let site = Site::new();
    let mut app = open(&site, "/history");
    wait(&mut app, |app| !app.is_loading());
    let requests = site.requests.lock().unwrap().len();
    let epoch = app.script_epoch;
    eval(&mut app, r#"
var part={count:7}, graph={left:part,right:part,values:[,undefined,-0]};
graph.self=graph;
graph.values.push(graph);
graph['\ud800']='code units';
Object.defineProperty(graph,'__proto__',{value:part,enumerable:true});
Object.defineProperty(graph,'privateBit',{value:'ignored'});
var order='';
Object.defineProperty(part,'nested',{enumerable:true,get:function(){order+='inner;';return graph;}});
Object.defineProperty(graph,'addedLast',{enumerable:true,get:function(){order+='outer;';return 4;}});
history.pushState(graph,'','#graph');
if(order!=='inner;outer;')throw 'serialization getter order';
var first=history.state;
if(first===graph || history.state!==first || first.self!==first ||
   first.left!==first.right || first.left.nested!==first || first.__proto__!==first.left ||
   Object.getPrototypeOf(first)!==Object.prototype || 'privateBit' in first ||
   first['\ud800']!=='code units'||0 in first.values||!(1 in first.values)||
   1/first.values[2]!==-Infinity||first.values[3]!==first)
    throw 'graph identity, raw keys, holes or properties';
part.count=8;
first.left.count=9;
if(history.state.left.count!==9)throw 'live current state identity';
history.pushState({next:true},'','#next');
var eventState, savedPop;
window.addEventListener('popstate',function(event){
    if(!event.isTrusted || event.state!==history.state)throw 'native active state identity';
    eventState=event.state;
    if(!savedPop){savedPop=event;event.state.live=function(){return 42;};}
});
"#);
    app.history_move(-1);
    eval(&mut app, r#"
if(eventState!==history.state || eventState===first || eventState.left.count!==7 ||
   eventState.left!==eventState.right || eventState.self!==eventState || location.hash!=='#graph')
    throw 'saved graph was not reconstructed from the original entry';
"#);
    app.history_move(1);
    eval(&mut app, "if(!history.state.next||eventState!==history.state||location.hash!=='#next'||savedPop.state.live()!==42||savedPop.state===history.state)throw 'forward and retained event state';");
    assert_eq!(app.script_epoch, epoch);
    assert_eq!(site.requests.lock().unwrap().len(), requests);
}

#[test]
fn history_state_graph_refusal_keeps_entry_and_preserves_getter_side_effects() {
    let site = Site::new();
    let mut app = open(&site, "/history");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, r#"
history.replaceState({kept:7},'');
var kept=history.state, original=location.href, length=history.length, count=0;
var marker={}, abrupt={};
Object.defineProperty(abrupt,'a',{enumerable:true,get:function(){count++;throw marker;}});
var rejected=0;
try{history.pushState(abrupt,'','https://outside.test/');}catch(e){if(e===marker)rejected++;}
try{history.pushState({nested:[function(){}]},'','https://outside.test/');}catch(e){if(e.name==='DataCloneError')rejected++;}
try{history.replaceState(document,'');}catch(e){if(e.name==='DataCloneError')rejected++;}
try{history.pushState({plain:true},'','https://outside.test/');}catch(e){if(e.name==='SecurityError')rejected++;}
if(rejected!==4||count!==1||history.state!==kept||history.state.kept!==7||
   history.length!==length||location.href!==original)throw 'refused graph mutated the entry';
history.replaceState({next:8},'');
if(history.state.next!==8||history.state===kept)throw 'fresh state after refusal';
"#);
}

#[test]
fn history_state_retains_date_and_boxed_values_without_running_their_properties() {
    let site = Site::new();
    let mut app = open(&site, "/history");
    wait(&mut app, |app| !app.is_loading());
    let epoch = app.script_epoch;
    eval(&mut app, r#"
var date=new Date(123456789), invalid=new Date(NaN), number=Object(-0);
var bool=Object(false), big=Object(BigInt('9007199254740993')), text=Object('\uD800x');
var reads=0;
for(var value of [date,invalid,number,bool,big,text]){
    Object.defineProperty(value,'getter',{enumerable:true,get:function(){reads++;throw 'unexpected getter';}});
}
history.pushState({date:date,again:date,number:number,bool:bool,big:big,text:text,invalid:invalid},'','#values');
var saved=history.state;
function checkSlots(state){
    if(state.date!==state.again||Date.prototype.getTime.call(state.date)!==123456789||
       !Number.isNaN(Date.prototype.getTime.call(state.invalid))||
       1/Number.prototype.valueOf.call(state.number)!==-Infinity||
       Boolean.prototype.valueOf.call(state.bool)!==false||
       BigInt.prototype.valueOf.call(state.big)!==BigInt('9007199254740993')||
       String.prototype.valueOf.call(state.text).charCodeAt(0)!==55296||
       state.text.length!==2||'getter' in state.date||'getter' in state.text||reads!==0)
        throw 'lost built-in internal slots';
}
checkSlots(saved);
if(saved.date===date||saved.number===number||saved.text===text)throw 'retained author wrappers';
var refused=false;
try{history.replaceState({nested:Object(Symbol('refuse'))},'','#invalid');}
catch(e){refused=e.name==='DataCloneError';}
if(!refused||history.state!==saved||location.hash!=='#values')throw 'Symbol wrapper accepted';
date.setTime(1);saved.date.setTime(2);
history.pushState(new Date(7),'','#next');
if(Date.prototype.getTime.call(history.state)!==7)throw 'root Date not restored';
var restored;
window.addEventListener('popstate',function(event){
    if(event.isTrusted&&event.state===history.state)restored=event.state;
});
"#);
    app.history_move(-1);
    eval(&mut app, "checkSlots(restored);if(restored===saved||restored.date===saved.date)throw 'history activation reused old object';");
    assert_eq!(app.script_epoch, epoch);
}

#[test]
fn history_state_strong_collections_snapshot_order_and_rebuild_shared_entries() {
    let site = Site::new();
    let mut app = open(&site, "/history");
    wait(&mut app, |app| !app.is_loading());
    let epoch = app.script_epoch;
    eval(&mut app, r#"
var key={}, map=new Map(), set=new Set(), setter=Map.prototype.set, adder=Set.prototype.add;
var probe={}, calls=0;
Object.defineProperty(probe,'run',{enumerable:true,get:function(){
    calls++;
    map.delete(key);
    setter.call(map,'late',7);
    return map;
}});
map.set('first',probe);map.set(key,set);map.set('self',map);
set.add(key);set.add(map);set.add(set);set.add(-0);
Object.defineProperty(map,'entries',{enumerable:true,get:function(){throw 'author entries';}});
Object.defineProperty(set,'values',{enumerable:true,get:function(){throw 'author values';}});
history.pushState({map:map,set:set,key:key},'','#collections');
Map.prototype.set=function(){throw 'author set';};
Set.prototype.add=function(){throw 'author add';};
var first=history.state;
function checkState(state){
    var keys=Array.from(state.map.keys()), values=Array.from(state.set.values());
    if(keys.length!==3||keys[0]!=='first'||keys[1]!==state.key||keys[2]!=='self'||
       state.map.get(state.key)!==state.set||state.map.get('first').run!==state.map||
       state.map.get('self')!==state.map||state.map.has('late')||
       values[0]!==state.key||values[1]!==state.map||values[2]!==state.set||1/values[3]!==Infinity)
        throw 'native collection order and identity';
}
checkState(first);
if(calls!==1||map.has(key)||!map.has('late')||first.key===key)throw 'unexpected collection snapshot';
var refused=0;
try{history.replaceState(new WeakMap(),'','#weak');}catch(e){if(e.name==='DataCloneError')refused++;}
try{history.replaceState(new WeakSet(),'','#weak');}catch(e){if(e.name==='DataCloneError')refused++;}
if(refused!==2||history.state!==first||location.hash!=='#collections')throw 'weak collection refusal';
history.pushState(null,'','#next');
var restored;
window.addEventListener('popstate',function(event){
    if(event.isTrusted&&event.state===history.state)restored=event.state;
});
"#);
    app.history_move(-1);
    eval(&mut app, "checkState(restored);if(restored===first||restored.map===first.map)throw 'old Map reused';Map.prototype.set=setter;Set.prototype.add=adder;");
    assert_eq!(app.script_epoch, epoch);
}

#[test]
fn history_entry_admission_refuses_network_commit_and_late_images_then_recovers(){
    let site=Site::new();let mut app=open(&site,"/start");wait(&mut app,|app|!app.is_loading());
    let location=app.location.clone();let raw=app.raw.clone();let epoch=app.script_epoch;let nodes=app.document.nodes.as_ptr();let bitmap=app.images[&image(&app)].clone();
    let length=app.history.len();let index=app.history_index;let bytes=app.history.borrow().storage_bytes();
    app.history.borrow_mut().set_limit_for_test(bytes);
    app.navigate_location(site.location("/parser-held"),false);wait(&mut app,|app|app.failed&&!app.is_loading());
    assert!(app.status.contains("Session retained"),"{}",app.status);assert_eq!(app.location,location);assert_eq!(app.address.text(),location.display());
    assert_eq!(app.raw,raw);assert_eq!(app.script_epoch,epoch);assert_eq!(app.document.nodes.as_ptr(),nodes);assert_eq!(app.history.len(),length);assert_eq!(app.history_index,index);
    assert_eq!(app.history.borrow().storage_bytes(),bytes);assert!(Arc::ptr_eq(&app.images[&image(&app)],&bitmap));
    site.release();for _ in 0..8{app.poll_load();std::thread::sleep(Duration::from_millis(2));}
    assert_eq!(app.script_epoch,epoch);assert_eq!(app.raw,raw);assert!(Arc::ptr_eq(&app.images[&image(&app)],&bitmap));
    app.history.borrow_mut().set_limit_for_test(crate::session_history::BYTE_ALLOWANCE);app.navigate_location(site.location("/fresh"),false);wait(&mut app,|app|!app.is_loading());
    assert!(!app.failed,"{}",app.status);assert_eq!(app.document.title,"Fresh document");assert_eq!(app.history.len(),length+1);
}


#[test]
fn image_import_actual_app_decodes_clones_and_paints_without_losing_editor_or_link(){
 let site=Site::new();let mut app=open(&site,"/");wait(&mut app,|app|!app.is_loading());
 eval(&mut app,r##"
var sheet=document.createElement('style');sheet.textContent='#picture{display:none}#import-first{position:absolute;left:20px;top:90px;width:30px;height:20px}#import-second{position:absolute;left:80px;top:90px;width:20px;height:30px}#neighbor{position:absolute;left:20px;top:160px;width:180px;height:32px}#safe{display:block;position:absolute;left:20px;top:240px;width:180px;height:36px;background:#204060}';document.head.appendChild(sheet);
var t=document.createElement('template');t.innerHTML='<original-images><img id="import-first" src="/one.ppm" width="30" height="20"><img id="import-second" src="/two.ppm" width="20" height="30"><input id="neighbor" value="seed"><a id="safe" href="#destination">Real link</a><div id="destination"></div></original-images>';var source=t.content,fragment=document.importNode(source,true),first=fragment.querySelector('#import-first'),second=fragment.querySelector('#import-second'),importLoads=0;
function importedLoaded(e){if(!e.isTrusted||e.target!==this||!this.complete||this.naturalWidth===0)throw 'real decoded image event';importLoads++;document.title='imported-images-'+importLoads;}first.onload=importedLoaded;second.onload=importedLoaded;
if(first.complete||second.complete||first.naturalWidth||second.naturalWidth)throw 'detached fake image data';
"##);
 assert!(!site.requested("/one.ppm")&&!site.requested("/two.ppm"));eval(&mut app,"document.body.appendChild(fragment);");
 let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(name)).unwrap();let neighbor=id(&app,"neighbor");let c=app.page.controls.iter().find(|c|c.node==neighbor).unwrap();let(x,y)=(c.x+12,app.content_top()+c.y+12-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);app.paste("neighbor edit");let value=&app.forms.controls[&neighbor].value;let saved=(value.text(),value.cursor,value.anchor,value.offset);
 wait(&mut app,|app|app.document.title=="imported-images-2");let one=id(&app,"import-first");let two=id(&app,"import-second");assert_eq!(app.images[&one].pixels,[0xffff0000;2]);assert_eq!(app.images[&two].pixels,[0xff00ff00;3]);
 eval(&mut app,"var cloned=first.cloneNode(true),cloneLoads=0;cloned.id='cloned';if(cloned.complete||cloned.naturalWidth||cloned.currentSrc!=='')throw 'loaded data aliased into clone';cloned.onload=function(e){if(e.target!==cloned||cloned.naturalWidth!==2||!cloned.complete)throw 'real clone decode';cloneLoads++;document.title='imported-image-cloned';};document.body.appendChild(cloned);");
 wait(&mut app,|app|app.document.title=="imported-image-cloned");let clone=id(&app,"cloned");assert_eq!(app.images[&clone].pixels,[0xffff0000;2]);let value=&app.forms.controls[&neighbor].value;assert_eq!((value.text(),value.cursor,value.anchor,value.offset),saved);
 let canvas=app.draw();let pixel=|x:usize,y:i32|canvas.pixels[(app.content_top()+y-app.scroll) as usize*canvas.width+x]&0xffffff;assert_eq!(pixel(30,100),0xff0000);assert_eq!(pixel(90,100),0x00ff00);let link=id(&app,"safe");assert_eq!(app.page.link_node_at(40,255),Some(link));assert_eq!(app.page.link_at(40,255),Some("#destination"));let y=app.content_top()+255-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);assert_eq!(app.location.fragment.as_deref(), Some("destination"));assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
}

#[test]
fn history_state_regexp_matchers_and_error_data_survive_traversal() {
    let site = Site::new();
    let mut app = open(&site, "/history");
    wait(&mut app, |app| !app.is_loading());
    let epoch = app.script_epoch;
    eval(&mut app, r#"
var unit=String.fromCharCode(55296), pattern=new RegExp(unit,'gy');
pattern.lastIndex=7;
Object.defineProperty(pattern,'source',{get:function(){throw 'author RegExp source';}});
Object.defineProperty(pattern,'flags',{get:function(){throw 'author RegExp flags';}});
var named=new Error('old'), accessor=new Error('ignored'), effects='';
Object.defineProperty(named,'name',{get:function(){
    effects+='N';
    named.message={toString:function(){effects+='M';return unit;}};
    return 'TypeError';
}});
Object.defineProperty(accessor,'message',{get:function(){throw 'message accessor';}});
accessor.name={toString:function(){throw 'name coercion';}};
history.pushState([pattern,pattern,named,named,accessor],'','#built-ins');
pattern.compile('changed','g');
function checkState(state){
    var regex=state[0], error=state[2], empty=state[4];
    if(regex!==state[1]||regex===pattern||regex.source!==unit||regex.flags!=='gy'||
       regex.lastIndex!==0||!regex.test(unit)||regex.lastIndex!==1)throw 'RegExp state';
    var desc=Object.getOwnPropertyDescriptor(error,'message');
    if(error!==state[3]||error===named||Object.getPrototypeOf(error)!==TypeError.prototype||
       desc.value!==unit||desc.enumerable||!desc.writable||!desc.configurable||
       Object.getPrototypeOf(empty)!==Error.prototype||
       Object.getOwnPropertyDescriptor(empty,'message')!==undefined)throw 'Error state';
}
var first=history.state;
checkState(first);
var refusing=new Error();
refusing.message={toString:function(){throw 'conversion failed';}};
try{history.replaceState(refusing,'','#refused');throw 'accepted refusal';}
catch(e){if(e!=='conversion failed')throw e;}
if(effects!=='NM'||history.state!==first||location.hash!=='#built-ins')throw 'History transaction';
history.pushState(null,'','#next');
var returned;
window.addEventListener('popstate',function(event){
    if(event.isTrusted&&event.state===history.state)returned=event.state;
});
"#);
    app.history_move(-1);
    eval(&mut app, "checkState(returned);if(returned===first||effects!=='NM')throw 'unexpected reserialization';");
    assert_eq!(app.script_epoch, epoch);
}

#[test]
fn history_state_binary_views_preserve_snapshot_and_shared_backing() {
    let site = Site::new();
    let mut app = open(&site, "/history");
    wait(&mut app, |app| !app.is_loading());
    let epoch = app.script_epoch;
    eval(&mut app, r#"
var buffer=new ArrayBuffer(12), bytes=new Uint8Array(buffer);
var words=new Uint16Array(buffer,2,3), view=new DataView(buffer,3,4);
bytes[2]=22;bytes[3]=33;bytes[6]=66;
Object.defineProperty(words,'buffer',{get:function(){throw 'author typed buffer';}});
Object.defineProperty(view,'byteOffset',{get:function(){throw 'author view offset';}});
var input={words:words}, calls=0;
Object.defineProperty(input,'mutate',{enumerable:true,get:function(){
    calls++;
    bytes[3]=99;
    return null;
}});
input.view=view;input.bytes=bytes;input.buffer=buffer;input.again=words;
history.pushState(input,'','#binary');
function checkState(state) {
    if(state.words!==state.again||state.words===words||state.buffer===buffer||
       state.words.buffer!==state.buffer||state.bytes.buffer!==state.buffer||
       state.view.buffer!==state.buffer||state.buffer.byteLength!==12||
       state.words.byteOffset!==2||state.words.length!==3||
       state.view.byteOffset!==3||state.view.byteLength!==4||
       state.bytes[2]!==22||state.view.getUint8(0)!==33||state.view.getUint8(3)!==66)
        throw 'History binary snapshot or shared backing';
    state.view.setUint8(0,44);
    if(state.bytes[3]!==44||bytes[3]!==99)throw 'History buffer alias or isolation';
}
var first=history.state;
checkState(first);
if(calls!==1||history.state!==first)throw 'History cached binary state';
history.pushState(null,'','#next');
var returned;
window.addEventListener('popstate',function(event){
    if(event.isTrusted&&event.state===history.state)returned=event.state;
});
"#);
    app.history_move(-1);
    eval(&mut app, "checkState(returned);if(returned===first||calls!==1)throw 'unexpected binary reserialization';");
    assert_eq!(app.script_epoch, epoch);
}

#[test]
fn history_state_native_domexception_and_imagedata_restore_internal_slots() {
    let site = Site::new();
    let mut app = open(&site, "/history");
    wait(&mut app, |app| !app.is_loading());
    let epoch = app.script_epoch;
    eval(&mut app, r#"
var unit=String.fromCharCode(55296);
var exception=new DOMException('failure'+unit,'AbortError');
var unknown=new DOMException(unit,unit);
if(exception.message!=='failure'+unit||unknown.name!==unit||unknown.code!==0)throw 'native DOMString';
Object.defineProperty(exception,'name',{get:function(){throw 'author exception name';}});
Object.defineProperty(exception,'message',{get:function(){throw 'author exception message';}});
var buffer=new ArrayBuffer(16), pixels=new Uint8ClampedArray(buffer,4,8);
pixels[0]=31;pixels[4]=63;
var image=new ImageData(pixels,2,1);
Object.defineProperty(image,'data',{get:function(){throw 'author pixel data';}});
Object.defineProperty(image,'width',{get:function(){throw 'author image width';}});
history.pushState({issue:exception,again:exception,custom:unknown,image:image,pixels:pixels,buffer:buffer},'','#platform');
pixels[0]=75;
function checkState(state) {
    if(state.issue!==state.again||state.issue===exception||
       Object.getPrototypeOf(state.issue)!==DOMException.prototype||
       state.issue.name!=='AbortError'||state.issue.code!==20||state.issue.message!=='failure'+unit||
       state.custom.name!==unit||state.custom.message!==unit||state.custom.code!==0)
        throw 'DOMException brand or data';
    var restored=state.image;
    if(restored===image||Object.getPrototypeOf(restored)!==ImageData.prototype||
       restored.width!==2||restored.height!==1||restored.colorSpace!=='srgb'||
       restored.pixelFormat!=='rgba-unorm8'||restored.data!==state.pixels||
       restored.data.buffer!==state.buffer||restored.data.byteOffset!==4||
       restored.data.length!==8||restored.data[0]!==31||restored.data[4]!==63)
        throw 'ImageData brand or view';
    restored.data[0]=50;
    if(state.pixels[0]!==50||pixels[0]!==75)throw 'ImageData isolation';
}
var first=history.state;
checkState(first);
history.pushState(null,'','#next');
var returned;
window.addEventListener('popstate',function(event){
    if(event.isTrusted&&event.state===history.state)returned=event.state;
});
"#);
    app.history_move(-1);
    eval(&mut app, "checkState(returned);if(returned===first)throw 'unexpected platform state reuse';");
    assert_eq!(app.script_epoch, epoch);
}

// Original image-card consumer, frozen before production edits.
#[test]
fn combined_object_fit_original_app_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_FIT_CASE").unwrap_or_else(|_| "contain-small".into());
    let (authored, reference, width, height) = match case.as_str() {
        "contain-small" => ("contain scale-down", "none", 160, 128),
        "cover-small" => ("cover scale-down", "none", 160, 128),
        "reverse-contain-small" => ("scale-down contain", "none", 160, 128),
        "reverse-cover-small" => ("scale-down cover", "none", 160, 128),
        "contain-large" => ("contain scale-down", "contain", 48, 48),
        "cover-large" => ("cover scale-down", "cover", 48, 48),
        "reverse-contain-large" => ("scale-down contain", "contain", 48, 48),
        "reverse-cover-large" => ("scale-down cover", "cover", 48, 48),
        "none-control" => ("none", "none", 160, 128),
        "contain-control" => ("contain", "contain", 48, 48),
        "cover-control" => ("cover", "cover", 48, 48),
        _ => panic!("unknown original fit workload"),
    };
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-fit-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:90px;width:{width}px;height:{height}px;background:#e0e0e0;image-rendering:pixelated}}
#actual{{left:20px;object-fit:{authored}}}#reference{{left:220px;object-fit:{reference}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual src=fit.ppm><img id=reference src=fit.ppm>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("combined fit witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual", "reference"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+90+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("combined fit witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        (different,canvas.pixels)
    };
    let (mut differences, expected)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected);
    }
    times.sort_unstable();println!("combined fit witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("combined fit witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        differences+=check(&app).0;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("combined fit witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    assert_eq!(differences,0,"combined fit must match the smaller natural or aspect-preserving constraint rectangle");
}

// Original script-driven image preview, frozen before production edits.
#[test]
fn computed_object_fit_original_app_preview_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_COMPUTED_FIT_CASE").unwrap_or_else(|_| "contain-small".into());
    let (authored, reference, width, height) = match case.as_str() {
        "contain-small" => ("contain scale-down", "none", 160, 128),
        "cover-small" => ("cover scale-down", "none", 160, 128),
        "reverse-contain-small" => ("scale-down contain", "none", 160, 128),
        "reverse-cover-small" => ("scale-down cover", "none", 160, 128),
        "contain-large" => ("contain scale-down", "contain", 48, 48),
        "cover-large" => ("cover scale-down", "cover", 48, 48),
        "reverse-contain-large" => ("scale-down contain", "contain", 48, 48),
        "reverse-cover-large" => ("scale-down cover", "cover", 48, 48),
        "none-control" => ("none", "none", 160, 128),
        "contain-control" => ("contain", "contain", 48, 48),
        "cover-control" => ("cover", "cover", 48, 48),
        _ => panic!("unknown original fit workload"),
    };
    let copied = !case.ends_with("control");
    let initial = if copied { "fill" } else { authored };
    let expected = if !copied { "control" } else { match authored { "scale-down contain" => "contain scale-down", "scale-down cover" => "cover scale-down", value => value } };
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-computed-fit-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:90px;width:{width}px;height:{height}px;background:#e0e0e0;image-rendering:pixelated}}
#actual{{left:20px;object-fit:{initial}}}#reference{{left:220px;object-fit:{reference}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual src=fit.ppm><img id=reference src=fit.ppm>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>if({copied}){{
var fitSource=document.createElement('div');fitSource.style.objectFit='{authored}';document.body.appendChild(fitSource);
var fitComputed=getComputedStyle(fitSource),fitCard=document.getElementById('actual');
fitCard.setAttribute('data-fit-method',fitComputed.getPropertyValue('OBJECT-FIT'));
fitCard.setAttribute('data-fit-member',String(fitComputed.objectFit));
fitCard.style.objectFit=fitCard.getAttribute('data-fit-method');
}}document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("computed fit witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual", "reference"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+90+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("computed fit witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        (different,canvas.pixels)
    };
    let (mut differences, expected_pixels)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("computed fit witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("computed fit witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        differences+=check(&app).0;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("computed fit witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("computed fit witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member),(0,expected,expected),"computed image fit must match live canonical readback and preview pixels");
}

// Original script-driven image preview, frozen before production edits.
#[test]
fn computed_object_position_original_app_preview_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_COMPUTED_POSITION_CASE").unwrap_or_else(|_| "right-bottom".into());
    let (authored, expected) = match case.as_str() {
        "left-top" => ("left top", "0% 0%"),
        "right-bottom" => ("right bottom", "100% 100%"),
        "percent" => ("25% 75%", "25% 75%"),
        "pixels" => ("7px 11px", "7px 11px"),
        "edge-offset" => ("right 7px bottom 11px", "calc(100% - 7px) calc(100% - 11px)"),
        "center-control" => ("50% 50%", "control"),
        _ => panic!("unknown original position workload"),
    };
    let copied = !case.ends_with("control");
    let initial = if copied { "50% 50%" } else { authored };
    let reference = authored;
    let (width, height) = (48,48);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-computed-position-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:90px;width:{width}px;height:{height}px;background:#e0e0e0;image-rendering:pixelated}}
#actual{{left:20px;object-fit:cover;object-position:{initial}}}#reference{{left:220px;object-fit:cover;object-position:{reference}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual src=fit.ppm><img id=reference src=fit.ppm>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>if({copied}){{
var fitSource=document.createElement('div');fitSource.style.objectPosition='{authored}';document.body.appendChild(fitSource);
var fitComputed=getComputedStyle(fitSource),fitCard=document.getElementById('actual');
fitCard.setAttribute('data-fit-method',fitComputed.getPropertyValue('OBJECT-POSITION'));
fitCard.setAttribute('data-fit-member',String(fitComputed.objectPosition));
fitCard.style.objectPosition=fitCard.getAttribute('data-fit-method');
}}document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("computed position witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual", "reference"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+90+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("computed position witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        (different,canvas.pixels)
    };
    let (mut differences, expected_pixels)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("computed position witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("computed position witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        differences+=check(&app).0;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("computed position witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("computed position witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member),(0,expected,expected),"computed image position must match live canonical readback and preview pixels");
}

// Original script-driven image preview, frozen before production edits.
#[test]
fn computed_line_height_original_app_caption_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_COMPUTED_LINE_HEIGHT_CASE").unwrap_or_else(|_| "number".into());
    let (authored, expected) = match case.as_str() {
        "number" => ("1.5", "24px"),
        "pixels" => ("32px", "32px"),
        "percentage" => ("150%", "24px"),
        "em" => ("2em", "32px"),
        "normal" => ("normal", "normal"),
        "normal-control" => ("normal", "control"),
        _ => panic!("unknown original caption workload"),
    };
    let copied = !case.ends_with("control");
    let initial = "normal";
    let reference = authored;
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-computed-caption-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;line-height:{initial}}}#reference{{left:220px;line-height:{reference}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>if({copied}){{
var fitSource=document.createElement('div');fitSource.style.fontSize='16px';fitSource.style.lineHeight='{authored}';document.body.appendChild(fitSource);
var fitComputed=getComputedStyle(fitSource),fitCard=document.getElementById('actual');
fitCard.setAttribute('data-fit-method',fitComputed.getPropertyValue('LINE-HEIGHT'));
fitCard.setAttribute('data-fit-member',String(fitComputed.lineHeight));
fitCard.style.lineHeight=fitCard.getAttribute('data-fit-method');
}}document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("computed caption witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("computed caption witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        (different,canvas.pixels)
    };
    let (mut differences, expected_pixels)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("computed caption witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("computed caption witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        differences+=check(&app).0;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("computed caption witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("computed caption witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member),(0,expected,expected),"computed caption line height must match live canonical readback and preview pixels");
}

// Original script-driven image preview, frozen before production edits.
#[test]
fn computed_text_indent_original_app_paragraph_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_COMPUTED_TEXT_INDENT_CASE").unwrap_or_else(|_| "pixels".into());
    let (authored, expected) = match case.as_str() {
        "pixels" => ("24px", "24px"),
        "percentage" => ("15%", "15%"),
        "em" => ("1.5em", "24px"),
        "calc" => ("calc(10% + 8px)", "calc(10% + 8px)"),
        "hanging" => ("24px hanging", "24px hanging"),
        "each-line" => ("24px each-line", "24px each-line"),
        "hanging-each-line" => ("24px hanging each-line", "24px hanging each-line"),
        "zero-control" => ("0px", "control"),
        _ => panic!("unknown original paragraph workload"),
    };
    let copied = !case.ends_with("control");
    let initial = "0px";
    let reference = authored;
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-computed-indent-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;text-indent:{initial}}}#reference{{left:220px;text-indent:{reference}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>if({copied}){{
var fitSource=document.createElement('div');fitSource.style.fontSize='16px';fitSource.style.textIndent='{authored}';document.body.appendChild(fitSource);
var fitComputed=getComputedStyle(fitSource),fitCard=document.getElementById('actual');
fitCard.setAttribute('data-fit-method',fitComputed.getPropertyValue('TEXT-INDENT'));
fitCard.setAttribute('data-fit-member',String(fitComputed.textIndent));
fitCard.style.textIndent=fitCard.getAttribute('data-fit-method');
}}document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("computed indentation witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("computed indentation witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        (different,canvas.pixels)
    };
    let (mut differences, expected_pixels)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("computed indentation witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("computed indentation witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        differences+=check(&app).0;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("computed indentation witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("computed indentation witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member),(0,expected,expected),"computed paragraph indentation must match live canonical readback and preview pixels");
}

// Original script-driven image preview, frozen before production edits.
#[test]
fn computed_image_rendering_original_app_preview_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_COMPUTED_IMAGE_RENDERING_CASE").unwrap_or_else(|_| "auto".into());
    let (authored, expected) = match case.as_str() {
        "auto" => ("auto", "auto"),
        "smooth" => ("smooth", "smooth"),
        "high-quality" => ("high-quality", "high-quality"),
        "pixelated" => ("pixelated", "pixelated"),
        "crisp-edges" => ("crisp-edges", "crisp-edges"),
        "pixelated-control" => ("pixelated", "control"),
        _ => panic!("unknown original image rendering workload"),
    };
    let copied = !case.ends_with("control");
    let initial = if copied { "auto" } else { "pixelated" };
    let reference = authored;
    let (width,height)=(160,128);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-computed-image-rendering-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:130px;width:160px;height:128px;object-fit:fill}}
#actual{{left:20px;image-rendering:{initial}}}#reference{{left:220px;image-rendering:{reference}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:280px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:330px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual src=fit.ppm><img id=reference src=fit.ppm>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>if({copied}){{
var fitSource=document.getElementById('reference');fitSource.style.imageRendering='{authored}';
var fitComputed=getComputedStyle(fitSource),fitCard=document.getElementById('actual');
fitCard.setAttribute('data-fit-method',fitComputed.getPropertyValue('IMAGE-RENDERING'));
fitCard.setAttribute('data-fit-member',String(fitComputed.imageRendering));
fitCard.style.imageRendering=fitCard.getAttribute('data-fit-method');
}}document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("computed image rendering witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual", "reference"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("computed image rendering witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        (different,canvas.pixels)
    };
    let (mut differences, expected_pixels)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("computed image rendering witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("computed image rendering witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        differences+=check(&app).0;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,345),Some(id(&app,"link")));
    let y=app.content_top()+345-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("computed image rendering witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("computed image rendering witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member),(0,expected,expected),"computed image rendering must match live canonical readback and preview pixels");
}

// Original script-driven image preview, frozen before production edits.
#[test]
fn computed_font_weight_original_app_paragraph_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_COMPUTED_FONT_WEIGHT_CASE").unwrap_or_else(|_| "bold".into());
    let (authored, expected) = match case.as_str() {
        "normal" => ("normal", "400"),
        "bold" => ("bold", "700"),
        "600" => ("600", "600"),
        "900" => ("900", "900"),
        "100" => ("100", "100"),
        "bold-control" => ("700", "control"),
        _ => panic!("unknown original font weight workload"),
    };
    let copied = !case.ends_with("control");
    let initial = if copied { "400" } else { "700" };
    let reference = authored;
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-computed-font-weight-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;font-weight:{initial}}}#reference{{left:220px;font-weight:{reference}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>if({copied}){{
var fitSource=document.createElement('div');fitSource.style.fontSize='16px';fitSource.style.fontWeight='{authored}';document.body.appendChild(fitSource);
var fitComputed=getComputedStyle(fitSource),fitCard=document.getElementById('actual');
fitCard.setAttribute('data-fit-method',fitComputed.getPropertyValue('FONT-WEIGHT'));
fitCard.setAttribute('data-fit-member',String(fitComputed.fontWeight));
fitCard.style.fontWeight=fitCard.getAttribute('data-fit-method');
}}document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("computed font weight witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("computed font weight witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(220);
        println!("computed font weight witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("computed font weight witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("computed font weight witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("computed font weight witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("computed font weight witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member,geometry_equal),(0,expected,expected,true),"computed paragraph font weight must match live canonical readback and preview pixels");
}

// Original script-driven text update observer, frozen before production edits.
#[test]
fn inline_font_update_original_app_paragraph_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_FONT_UPDATE_CASE").unwrap_or_else(|_| "weight-change".into());
    let (property, member, initial, value) = match case.as_str() {
        "weight-change" => ("font-weight", "fontWeight", "400", "700"),
        "weight-same" => ("font-weight", "fontWeight", "700", "700"),
        "size-change" => ("font-size", "fontSize", "20px", "24px"),
        "size-same" => ("font-size", "fontSize", "24px", "24px"),
        "line-height" => ("line-height", "lineHeight", "2", "2"),
        "literal-control" => ("font-weight", "fontWeight", "700", "700"),
        _ => panic!("unknown original font update workload"),
    };
    let copied = case != "literal-control";
    let control = if copied { "" } else { "font-weight:700;" };
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-font-update-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:220px;font:16px serif;{property}:{value}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
if({copied}){{
fitCard.style.setProperty('{property}','{initial}','');fitCard.style.font='16px serif';
if('{case}'==='weight-same'||'{case}'==='size-same')fitCard.style['{member}']='{value}';
else fitCard.style.setProperty('{property}','{value}','');
}}
var fitComputed=getComputedStyle(fitCard);
fitCard.setAttribute('data-fit-method',fitComputed.getPropertyValue('{property}'));
fitCard.setAttribute('data-fit-member',String(fitComputed['{member}']));
fitReference.setAttribute('data-fit-reference',getComputedStyle(fitReference).getPropertyValue('{property}'));
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline font update witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline font update witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(220);
        println!("inline font update witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline font update witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline font update witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline font update witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("inline font update witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member,geometry_equal),(0,expected,expected,true),"font longhand update after shorthand must match literal reference pixels, geometry and readback");
}

// Original script-driven text update observer, frozen before production edits.
#[test]
fn inline_font_readback_original_app_paragraph_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_FONT_READBACK_CASE").unwrap_or_else(|_| "weight-method".into());
    let (property, member, value) = match case.as_str() {
        "weight-method" | "weight-member" => ("font-weight", "fontWeight", "700"),
        "size-method" | "size-member" => ("font-size", "fontSize", "24px"),
        "line-method" | "line-member" => ("line-height", "lineHeight", "32px"),
        "literal-control" => ("font-weight", "fontWeight", "700"),
        _ => panic!("unknown original font readback workload"),
    };
    let copied = case != "literal-control";
    let control = if copied { "" } else { "font-weight:700;" };
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-font-readback-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:220px;font:16px serif;{property}:{value}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var fontSource=document.createElement('span');fontSource.setAttribute('style','font:italic 700 24px/32px serif');
var fontMethod=fontSource.style.getPropertyValue('{property}'),fontMember=String(fontSource.style['{member}']);
if({copied}){{fitCard.style.setProperty('{property}','{case}'.indexOf('-member')>=0?fontMember:fontMethod,'');}}
fitCard.setAttribute('data-fit-method',{copied}?fontMethod:'{value}');
fitCard.setAttribute('data-fit-member',{copied}?fontMember:'{value}');
fitReference.setAttribute('data-fit-reference','{value}');
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline font readback witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline font readback witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(220);
        println!("inline font readback witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline font readback witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline font readback witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline font readback witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("inline font readback witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member,geometry_equal),(0,expected,expected,true),"font component copy from shorthand must match literal reference pixels, geometry and readback");
}

// Original paragraph clear-format observer, frozen before production edits.
#[test]
fn inline_font_removal_original_app_paragraph_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_FONT_REMOVAL_CASE").unwrap_or_else(|_| "weight-method".into());
    let (property, member, value) = match case.as_str() {
        "weight-method" | "weight-member" => ("font-weight", "fontWeight", "700"),
        "size-method" | "size-member" => ("font-size", "fontSize", "24px"),
        "line-method" | "line-member" => ("line-height", "lineHeight", "48px"),
        "literal-control" => ("font-weight", "fontWeight", "700"),
        _ => panic!("unknown original font readback workload"),
    };
    let copied = case != "literal-control";
    let remaining = match property {
        "font-weight" => "font-style:italic;font-size:24px;line-height:48px;font-family:serif;",
        "font-size" => "font-style:italic;font-weight:700;line-height:48px;font-family:serif;",
        "line-height" => "font-style:italic;font-weight:700;font-size:24px;font-family:serif;",
        _ => unreachable!(),
    };
    let control = if copied { "" } else { remaining };
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-font-removal-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:220px;font:16px serif;{remaining}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var fontMethod='',fontMember='';
if({copied}){{
 fitCard.setAttribute('style','font:italic 700 24px/48px serif');
 fontMethod=fitCard.style.getPropertyValue('{property}');
 if('{case}'.indexOf('-member')>=0){{fitCard.style['{member}']='';}}
 else{{fontMethod=fitCard.style.removeProperty('{property}');}}
 fontMember=String(fitCard.style['{member}']);
}}
fitCard.setAttribute('data-fit-method',{copied}?fontMethod:'{value}');
fitCard.setAttribute('data-fit-member',fontMember);
fitReference.setAttribute('data-fit-reference','{value}');
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline font removal witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline font removal witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(220);
        println!("inline font removal witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline font removal witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline font removal witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline font removal witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    println!("inline font removal witness: case={case} copied_method={method:?} copied_member={member:?} expected={expected:?}");
    assert_eq!((differences,method,member,geometry_equal),(0,expected,"",true),"font component removal must match literal remaining-format pixels, geometry, returned value and empty readback");
}

#[test]
fn inline_font_replacement_original_app_paragraph_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_FONT_REPLACEMENT_CASE").unwrap_or_else(|_| "weight-method".into());
    let (property, member, value) = match case.as_str() {
        "weight-method" | "weight-member" => ("font-weight", "fontWeight", "400"),
        "size-method" | "size-member" => ("font-size", "fontSize", "16px"),
        "line-method" | "line-member" => ("line-height", "lineHeight", "normal"),
        "literal-control" => ("font-weight", "fontWeight", "400"),
        _ => panic!("unknown original font readback workload"),
    };
    let copied = case != "literal-control";
    let remaining = match property {
        "font-weight" => "font-style:italic!important;font-size:24px!important;line-height:48px!important;font-family:serif!important;font-weight:400;",
        "font-size" => "font-style:italic!important;font-weight:700!important;line-height:48px!important;font-family:serif!important;font-size:16px;",
        "line-height" => "font-style:italic!important;font-weight:700!important;font-size:24px!important;font-family:serif!important;line-height:normal;",
        _ => unreachable!(),
    };
    let control = if copied { "" } else { remaining };
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-font-replacement-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:220px;font:16px serif;{remaining}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var fontMethod='',fontMember='',fontPriority='';
if({copied}){{
 fitCard.setAttribute('style','font:italic 700 24px/48px serif!important');
 if('{case}'.indexOf('-member')>=0){{fitCard.style['{member}']='{value}';}}
 else{{fitCard.style.setProperty('{property}','{value}','');}}
 fontMethod=fitCard.style.getPropertyValue('{property}');
 fontMember=String(fitCard.style['{member}']);
 fontPriority=fitCard.style.getPropertyPriority('{property}');
}}
fitCard.setAttribute('data-fit-method',{copied}?fontMethod:'{value}');
fitCard.setAttribute('data-fit-member',{copied}?fontMember:'{value}');
fitCard.setAttribute('data-fit-priority',fontPriority);
fitReference.setAttribute('data-fit-reference','{value}');
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline font replacement witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline font replacement witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(220);
        println!("inline font replacement witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline font replacement witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline font replacement witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline font replacement witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline font replacement witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    assert_eq!((differences,method,member,priority,geometry_equal),(0,expected,expected,"",true),"font component replacement must match literal target-format pixels, geometry, specified values and normal priority");
}

#[test]
fn inline_font_shorthand_replacement_original_app_paragraph_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_FONT_SHORTHAND_CASE").unwrap_or_else(|_| "normal-method".into());
    assert!(matches!(case.as_str(), "normal-method" | "normal-member" | "important-method" | "same-method" | "same-member" | "literal-control"));
    let requested_priority = if case == "important-method" { "important" } else { "" };
    let expected_priority = if requested_priority.is_empty() { "||||" } else { "important|important|important|important|important" };
    let expected = "normal|normal|16px|normal|serif";
    let components = "font-style:italic!important;font-weight:700!important;font-size:24px!important;line-height:48px!important;font-family:serif!important;";
    let prior = if case.starts_with("same-") { format!("font:16px serif;{components}") }
        else if case == "important-method" { format!("font:italic 700 24px/48px serif;{components}") }
        else { components.to_owned() };
    let copied = case != "literal-control";
    let remaining = format!("font:16px serif{};", if requested_priority.is_empty() { "" } else { "!important" });
    let control = if copied { "" } else { remaining.as_str() };
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-font-shorthand-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:220px;font:16px serif;{remaining}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var fontMethod='',fontMember='',fontPriority='{expected_priority}';
if({copied}){{
 fitCard.setAttribute('style','{prior}');
 if('{case}'.indexOf('-member')>=0){{fitCard.style.font='16px serif';}}
 else{{fitCard.style.setProperty('font','16px serif','{requested_priority}');}}
 var names=['font-style','font-weight','font-size','line-height','font-family'];
 var values=[],priorities=[];for(var name of names){{values.push(fitCard.style.getPropertyValue(name));priorities.push(fitCard.style.getPropertyPriority(name));}}
 fontMethod=values.join('|');fontPriority=priorities.join('|');
 fontMember=[fitCard.style.fontStyle,fitCard.style.fontWeight,fitCard.style.fontSize,fitCard.style.lineHeight,fitCard.style.fontFamily].join('|');
}}
fitCard.setAttribute('data-fit-method',{copied}?fontMethod:'{expected}');
fitCard.setAttribute('data-fit-member',{copied}?fontMember:'{expected}');
fitCard.setAttribute('data-fit-priority',fontPriority);
fitReference.setAttribute('data-fit-reference','{expected}');
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline font shorthand witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline font shorthand witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(220);
        println!("inline font shorthand witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline font shorthand witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline font shorthand witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline font shorthand witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline font shorthand witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    assert_eq!((differences,method,member,priority,geometry_equal),(0,expected,expected,expected_priority,true),"font shorthand replacement must match literal target-format pixels, geometry, specified components and requested priority");
}

#[test]
fn inline_font_shorthand_clearing_original_app_paragraph_pixels_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_FONT_CLEARING_CASE").unwrap_or_else(|_| "empty-method".into());
    assert!(matches!(case.as_str(), "empty-method" | "empty-invalid-priority" | "empty-member" | "remove-longhands" | "remove-shorthand" | "literal-control"));
    let expected_priority = "||||";
    let expected = "||||";
    let components = "font-style:italic!important;font-weight:700!important;font-size:24px!important;line-height:48px!important;font-family:serif!important;";
    let prior = if case == "remove-shorthand" { format!("font:italic 700 24px/48px serif;{components}--kept:yes;opacity:1;") }
        else { format!("{components}--kept:yes;opacity:1;") };
    let copied = case != "literal-control";
    let remaining = "";
    let control = "";
    let (width,height)=(160,110);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-font-clearing-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:220px}}
#actual,#reference{{position:absolute;top:130px;width:160px;font-size:16px;background:#e0e0e0;border-bottom:3px solid #406080}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:220px;font:16px serif;{remaining}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:250px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:300px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var fontMethod='',fontMember='',fontPriority='{expected_priority}';
if({copied}){{
 fitCard.setAttribute('style','{prior}');
 var previous=fitCard.style.getPropertyValue('font'),returned='';
 if('{case}'.indexOf('remove-')===0){{returned=fitCard.style.removeProperty('font');if(returned!==previous)throw 'font clearing return value';}}
 else if('{case}'==='empty-member'){{fitCard.style.font='';}}
 else{{fitCard.style.setProperty('font','','{case}'==='empty-invalid-priority'?'urgent':'');}}
 if(fitCard.style.getPropertyValue('--kept').trim()!=='yes'||fitCard.style.opacity!=='1')throw 'font clearing unrelated declarations';
 var names=['font-style','font-weight','font-size','line-height','font-family'];
 var values=[],priorities=[];for(var name of names){{values.push(fitCard.style.getPropertyValue(name));priorities.push(fitCard.style.getPropertyPriority(name));}}
 fontMethod=values.join('|');fontPriority=priorities.join('|');
 fontMember=[fitCard.style.fontStyle,fitCard.style.fontWeight,fitCard.style.fontSize,fitCard.style.lineHeight,fitCard.style.fontFamily].join('|');
}}
fitCard.setAttribute('data-fit-method',{copied}?fontMethod:'{expected}');
fitCard.setAttribute('data-fit-member',{copied}?fontMember:'{expected}');
fitCard.setAttribute('data-fit-priority',fontPriority);
fitReference.setAttribute('data-fit-reference','{expected}');
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(640, 480); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline font clearing witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(220+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline font clearing witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(220);
        println!("inline font clearing witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline font clearing witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline font clearing witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(700,520),(640,480)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,315),Some(id(&app,"link")));
    let y=app.content_top()+315-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline font clearing witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline font clearing witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    assert_eq!((differences,method,member,priority,geometry_equal),(0,expected,expected,expected_priority,true),"font shorthand clearing must match literal inherited-format pixels, geometry, specified components and priorities");
}

#[test]
fn inline_box_spacing_reset_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_BOX_SPACING_CASE").unwrap_or_else(|_| "set-method".into());
    assert!(matches!(case.as_str(), "set-method" | "set-important" | "set-member" | "empty-method" | "empty-invalid-priority" | "empty-member" | "remove-longhands" | "remove-shorthand" | "literal-control"));
    let assigning = case.starts_with("set-") || case == "literal-control";
    let desired = if assigning { "6px 10px" } else { "" };
    let expected_priority = if case == "set-important" { "important|important" } else { "|" };
    let expected = format!("{desired}|{desired}");
    let components = "margin-top:16px!important;margin-right:16px!important;margin-bottom:16px!important;margin-left:16px!important;padding-top:20px!important;padding-right:20px!important;padding-bottom:20px!important;padding-left:20px!important;";
    let prior = if case == "remove-shorthand" { format!("margin:33px;padding:21px;{components}--kept:yes;opacity:1;") }
        else { format!("{components}--kept:yes;opacity:1;") };
    let copied = case != "literal-control";
    let remaining = if assigning { "margin:6px 10px;padding:6px 10px;" } else { "margin:0;padding:0;" };
    let control = remaining;
    let (width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-box-spacing-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:400px}}
#actual,#reference{{position:absolute;top:130px;width:200px;height:110px;box-sizing:border-box;margin:0;padding:0;font-size:16px;background:#e0e0e0;border:3px solid #406080}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:400px;font:16px serif;{remaining}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:370px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:420px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var spacingMethod='',spacingMember='',spacingPriority='{expected_priority}',explicitSides=0;
if({copied}){{
 fitCard.setAttribute('style','{prior}');
 for(var family of ['margin','padding']){{
  var previous=fitCard.style.getPropertyValue(family),returned='';
  if('{case}'.indexOf('remove-')===0){{returned=fitCard.style.removeProperty(family);if(returned!==previous)throw 'spacing clearing prior return value';}}
  else if('{case}'==='empty-member'){{fitCard.style[family]='';}}
  else if('{case}'==='set-member'){{fitCard.style[family]='{desired}';}}
  else{{fitCard.style.setProperty(family,'{desired}','{case}'==='empty-invalid-priority'?'urgent':('{case}'==='set-important'?'important':''));}}
 }}
 if(fitCard.style.getPropertyValue('--kept').trim()!=='yes'||fitCard.style.opacity!=='1')throw 'spacing unrelated declarations';
 spacingMethod=fitCard.style.getPropertyValue('margin')+'|'+fitCard.style.getPropertyValue('padding');
 spacingMember=fitCard.style.margin+'|'+fitCard.style.padding;
 spacingPriority=fitCard.style.getPropertyPriority('margin')+'|'+fitCard.style.getPropertyPriority('padding');
 for(var family of ['margin','padding'])for(var side of ['top','right','bottom','left']){{
  if(fitCard.style.getPropertyValue(family+'-'+side)!=='')explicitSides++;
 }}
}}
fitCard.setAttribute('data-fit-method',{copied}?spacingMethod:'{expected}');
fitCard.setAttribute('data-fit-member',{copied}?spacingMember:'{expected}');
fitCard.setAttribute('data-fit-priority',spacingPriority);
fitCard.setAttribute('data-fit-explicit-sides',String(explicitSides));
fitReference.setAttribute('data-fit-reference','{expected}');
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(900, 620); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline box spacing witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline box spacing witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);
        println!("inline box spacing witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline box spacing witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline box spacing witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(960,660),(900,620)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,435),Some(id(&app,"link")));
    let y=app.content_top()+435-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline box spacing witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline box spacing witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    let explicit_sides = app.document.attr(actual,"data-fit-explicit-sides").unwrap();
    println!("inline box spacing witness: case={case} explicit_sides={explicit_sides}");
    assert_eq!((differences,method,member,priority,geometry_equal,explicit_sides),(0,expected,expected,expected_priority,true,if copied && assigning {"8"} else {"0"}),"box spacing shorthand reset must match literal pixels, geometry, specified shorthand priorities and the sides that the shorthand sets or removes");
}

#[test]
fn inline_full_border_reset_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_FULL_BORDER_CASE").unwrap_or_else(|_| "set-method".into());
    assert!(matches!(case.as_str(), "set-method" | "set-important" | "set-member" | "empty-method" | "empty-invalid-priority" | "empty-member" | "remove-longhands" | "remove-shorthand" | "literal-control"));
    let assigning = case.starts_with("set-") || case == "literal-control";
    let desired = if assigning { "6px solid #305070" } else { "" };
    let expected_priority = if case == "set-important" { "important" } else { "" };
    let expected = desired;
    let components = "border-width:12px!important;border-style:solid!important;border-color:#d03020!important;border-left:18px dashed #208040!important;border-top-width:24px!important;border-right-color:#8040c0!important;";
    let prior = if case == "remove-shorthand" { format!("border:33px solid #406080;{components}--kept:yes;opacity:1;") }
        else { format!("{components}--kept:yes;opacity:1;") };
    let copied = case != "literal-control";
    let remaining = if assigning { "border:6px solid #305070;" } else { "" };
    let control = remaining;
    let (width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-full-border-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:70px;width:80px;height:48px;object-fit:cover;image-rendering:pixelated}}
#actual-image{{left:20px}}#reference-image{{left:400px}}
#actual,#reference{{position:absolute;top:130px;width:200px;height:110px;box-sizing:border-box;margin:0;padding:0;font-size:16px;background:#e0e0e0;border:3px solid #406080}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:400px;font:16px serif;{remaining}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:370px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:420px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><img id=actual-image src=fit.ppm><img id=reference-image src=fit.ppm><div id=actual>Harbor<br>Morning<br>Walk</div><div id=reference>Harbor<br>Morning<br>Walk</div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var borderMethod='',borderMember='',borderPriority='{expected_priority}',explicitSides=0;
if({copied}){{
 fitCard.setAttribute('style','{prior}');
 var previous=fitCard.style.getPropertyValue('border'),returned='';
 if('{case}'.indexOf('remove-')===0){{returned=fitCard.style.removeProperty('border');if(returned!==previous)throw 'border clearing prior return value';}}
 else if('{case}'==='empty-member'){{fitCard.style.border='';}}
 else if('{case}'==='set-member'){{fitCard.style.border='{desired}';}}
 else{{fitCard.style.setProperty('border','{desired}','{case}'==='empty-invalid-priority'?'urgent':('{case}'==='set-important'?'important':''));}}
 if(fitCard.style.getPropertyValue('--kept').trim()!=='yes'||fitCard.style.opacity!=='1')throw 'border unrelated declarations';
 borderMethod=fitCard.style.getPropertyValue('border');
 borderMember=fitCard.style.border;
 borderPriority=fitCard.style.getPropertyPriority('border');
 for(var item of fitCard.getAttribute('style').split(';')){{
  var key=item.split(':')[0].trim().toLowerCase();
  if(['border-width','border-style','border-color','border-left','border-top-width','border-right-color'].indexOf(key)!==-1)explicitSides++;
 }}
}}
fitCard.setAttribute('data-fit-method',{copied}?borderMethod:'{expected}');
fitCard.setAttribute('data-fit-member',{copied}?borderMember:'{expected}');
fitCard.setAttribute('data-fit-priority',borderPriority);
fitCard.setAttribute('data-fit-explicit-sides',String(explicitSides));
fitReference.setAttribute('data-fit-reference','{expected}');
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(900, 620); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline full border witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline full border witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);
        println!("inline full border witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline full border witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline full border witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(960,660),(900,620)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,435),Some(id(&app,"link")));
    let y=app.content_top()+435-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline full border witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline full border witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    let explicit_sides = app.document.attr(actual,"data-fit-explicit-sides").unwrap();
    println!("inline full border witness: case={case} explicit_sides={explicit_sides}");
    assert_eq!((differences,method,member,priority,geometry_equal,explicit_sides),(0,expected,expected,expected_priority,true,"0"),"whole border shorthand reset must match literal pixels, geometry, specified shorthand priorities and removal of explicit sides");
}

#[test]
fn inline_radius_reset_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_RADIUS_CASE").unwrap_or_else(|_| "set-method".into());
    assert!(matches!(case.as_str(), "set-method" | "set-important" | "set-member" | "empty-method" | "empty-invalid-priority" | "empty-member" | "remove-longhands" | "remove-shorthand" | "literal-control"));
    let assigning = case.starts_with("set-") || case == "literal-control";
    let desired = if assigning { "24px" } else { "" };
    let expected_priority = if case == "set-important" { "important" } else { "" };
    let expected = desired;
    let components = "border-top-left-radius:54px!important;border-top-right-radius:48px!important;border-bottom-right-radius:44px!important;border-bottom-left-radius:40px!important;";
    let prior = if case == "remove-shorthand" { format!("border-radius:33px;{components}--kept:yes;opacity:1;") }
        else { format!("{components}--kept:yes;opacity:1;") };
    let copied = case != "literal-control";
    let remaining = if assigning { "border-radius:24px;" } else { "" };
    let control = remaining;
    let (width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-radius-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:0;left:0;width:200px;height:68px;object-fit:cover;image-rendering:pixelated}}
#actual-image,#reference-image{{left:0}}
#actual,#reference{{position:absolute;top:130px;width:200px;height:110px;box-sizing:border-box;margin:0;padding:0;font-size:16px;background:#e0e0e0;border:3px solid #406080;border-radius:8px;overflow:hidden}}
#actual{{left:20px;font:16px serif;{control}}}#reference{{left:400px;font:16px serif;{remaining}}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:370px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:420px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><div id=actual><img id=actual-image src=fit.ppm><span style='position:absolute;top:74px;left:6px'>Harbor<br>Morning<br>Walk</span></div><div id=reference><img id=reference-image src=fit.ppm><span style='position:absolute;top:74px;left:6px'>Harbor<br>Morning<br>Walk</span></div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var radiusMethod='',radiusMember='',radiusPriority='{expected_priority}',explicitCorners=0;
if({copied}){{
 fitCard.setAttribute('style','{prior}');
 var previous=fitCard.style.getPropertyValue('border-radius'),returned='';
 if('{case}'.indexOf('remove-')===0){{returned=fitCard.style.removeProperty('border-radius');if(returned!==previous)throw 'radius clearing prior return value';}}
 else if('{case}'==='empty-member'){{fitCard.style.borderRadius='';}}
 else if('{case}'==='set-member'){{fitCard.style.borderRadius='{desired}';}}
 else{{fitCard.style.setProperty('border-radius','{desired}','{case}'==='empty-invalid-priority'?'urgent':('{case}'==='set-important'?'important':''));}}
 if(fitCard.style.getPropertyValue('--kept').trim()!=='yes'||fitCard.style.opacity!=='1')throw 'radius unrelated declarations';
 radiusMethod=fitCard.style.getPropertyValue('border-radius');
 radiusMember=fitCard.style.borderRadius;
 radiusPriority=fitCard.style.getPropertyPriority('border-radius');
 for(var item of fitCard.getAttribute('style').split(';')){{
  var key=item.split(':')[0].trim().toLowerCase();
  if(['border-top-left-radius','border-top-right-radius','border-bottom-right-radius','border-bottom-left-radius'].indexOf(key)!==-1)explicitCorners++;
 }}
}}
fitCard.setAttribute('data-fit-method',{copied}?radiusMethod:'{expected}');
fitCard.setAttribute('data-fit-member',{copied}?radiusMember:'{expected}');
fitCard.setAttribute('data-fit-priority',radiusPriority);
fitCard.setAttribute('data-fit-explicit-corners',String(explicitCorners));
fitReference.setAttribute('data-fit-reference','{expected}');
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(900, 620); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline radius witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline radius witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);
        println!("inline radius witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");
        (different,canvas.pixels,actual_geometry==reference_geometry)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline radius witness: case={case} median_us={} draws=3",times[3]);
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline radius witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    for (width,height) in [(960,660),(900,620)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,435),Some(id(&app,"link")));
    let y=app.content_top()+435-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline radius witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline radius witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    let explicit_corners = app.document.attr(actual,"data-fit-explicit-corners").unwrap();
    println!("inline radius witness: case={case} explicit_corners={explicit_corners}");
    assert_eq!((differences,method,member,priority,geometry_equal,explicit_corners),(0,expected,expected,expected_priority,true,"0"),"whole radius shorthand reset must match literal pixels, geometry, specified shorthand priorities and removal of explicit corners");
}

#[test]
fn inline_inset_reset_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_INSET_CASE").unwrap_or_else(|_| "set-method".into());
    assert!(matches!(case.as_str(), "set-method" | "set-important" | "set-member" | "empty-method" | "empty-invalid-priority" | "empty-member" | "remove-longhands" | "remove-shorthand" | "literal-control"));
    let assigning = case.starts_with("set-") || case == "literal-control";
    let desired = if assigning { "24px auto auto 28px" } else { "" };
    let expected_priority = if case == "set-important" { "important" } else { "" };
    let expected = desired;
    let components = "top:60px!important;right:50px!important;bottom:40px!important;left:70px!important;";
    let prior = if case == "remove-shorthand" { format!("inset:33px;{components}--kept:yes;opacity:1;") }
        else { format!("{components}--kept:yes;opacity:1;") };
    let copied = case != "literal-control";
    let remaining = if assigning { "inset:24px auto auto 28px;" } else { "" };
    let control = remaining;
    let (width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-inset-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:0;left:0;width:200px;height:68px;object-fit:cover;image-rendering:pixelated}}
.panel{{position:absolute;top:130px;width:280px;height:180px;background:#f0f0f0;margin:0;padding:0;border:0}}
#actual-panel{{left:20px}}#reference-panel{{left:400px}}
#actual,#reference{{position:absolute;top:10px;right:auto;bottom:auto;left:12px;width:200px;height:110px;box-sizing:border-box;margin:0;padding:0;font:16px serif;background:#e0e0e0;border:3px solid #406080;overflow:hidden}}
#actual{{{control}}}#reference{{{remaining}}}
.card-link{{position:absolute;left:100px;top:80px;width:60px;height:20px;background:#b02040}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:370px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:420px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><div id=actual-panel class=panel><div id=actual><img id=actual-image src=fit.ppm><span style='position:absolute;top:74px;left:6px'>Harbor</span><a id=card-link class=card-link href='#destination'></a></div></div><div id=reference-panel class=panel><div id=reference><img id=reference-image src=fit.ppm><span style='position:absolute;top:74px;left:6px'>Harbor</span><a class=card-link href='#destination'></a></div></div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference');
var insetMethod='',insetMember='',insetPriority='{expected_priority}',explicitSides=0;
function applyInset(){{
if({copied}){{
 fitCard.setAttribute('style','{prior}');
 var previous=fitCard.style.getPropertyValue('inset'),returned='';
 if('{case}'.indexOf('remove-')===0){{returned=fitCard.style.removeProperty('inset');if(returned!==previous)throw 'inset clearing prior return value';}}
 else if('{case}'==='empty-member'){{fitCard.style.inset='';}}
 else if('{case}'==='set-member'){{fitCard.style.inset='{desired}';}}
 else{{fitCard.style.setProperty('inset','{desired}','{case}'==='empty-invalid-priority'?'urgent':('{case}'==='set-important'?'important':''));}}
 if(fitCard.style.getPropertyValue('--kept').trim()!=='yes'||fitCard.style.opacity!=='1')throw 'inset unrelated declarations';
 insetMethod=fitCard.style.getPropertyValue('inset');
 insetMember=fitCard.style.inset;
 insetPriority=fitCard.style.getPropertyPriority('inset');
 for(var item of fitCard.getAttribute('style').split(';')){{
  var key=item.split(':')[0].trim().toLowerCase();
  if(['top','right','bottom','left'].indexOf(key)!==-1)explicitSides++;
 }}
}}
fitCard.setAttribute('data-fit-method',{copied}?insetMethod:'{expected}');
fitCard.setAttribute('data-fit-member',{copied}?insetMember:'{expected}');
fitCard.setAttribute('data-fit-priority',insetPriority);
fitCard.setAttribute('data-fit-explicit-sides',String(explicitSides));
fitReference.setAttribute('data-fit-reference','{expected}');
}}
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';applyInset();document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(900, 620); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline inset witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline inset witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline inset witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);
        println!("inline inset witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");

        let rects = |card: &str, image: &str, left: i32| {
            [card,image].map(|name| { let r=app.page.border_rects[id(app,name)].unwrap();(r.x-left,r.y-130,r.width,r.height) })
        };
        let actual_rects=rects("actual","actual-image",20);let reference_rects=rects("reference","reference-image",400);
        println!("inline inset witness: case={case} actual_rects={actual_rects:?} reference_rects={reference_rects:?}");
        let r=app.page.border_rects[id(app,"actual")].unwrap();
        assert_eq!(app.page.link_node_at(r.x+110,r.y+90),Some(id(app,"card-link")),"moved card link geometry");
        (different,canvas.pixels,actual_geometry==reference_geometry && actual_rects==reference_rects)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline inset witness: case={case} median_us={} draws=3",times[3]);
    for (width,height) in [(960,660),(900,620)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,435),Some(id(&app,"link")));
    let y=app.content_top()+435-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline inset witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline inset witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    let explicit_sides = app.document.attr(actual,"data-fit-explicit-sides").unwrap();
    println!("inline inset witness: case={case} explicit_sides={explicit_sides}");
    assert_eq!((differences,method,member,priority,geometry_equal,explicit_sides),(0,expected,expected,expected_priority,true,"0"),"whole inset shorthand reset must match literal pixels, geometry, specified shorthand priorities and removal of explicit sides");
}

#[test]
fn inline_spacing_readback_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_SPACING_CASE").unwrap_or_else(|_| "both-member".into());
    let (prior, margin, padding, expected_flags): (&str,[i32;4],[i32;4],[bool;8]) = match case.as_str() {
        "margin-method" => ("margin:0px;padding:0px;",[8,12,10,14],[0,0,0,0],[false;8]),
        "padding-method" => ("margin:0px;padding:0px;",[0,0,0,0],[6,10,8,12],[false;8]),
        "both-member" | "literal-control" => ("margin:0px;padding:0px;",[8,12,10,14],[6,10,8,12],[false;8]),
        "important" => ("margin-left:40px;margin:8px 12px 10px 14px!important;padding-top:32px!important;padding:6px 10px 8px 12px;",[8,12,10,14],[32,10,8,12],[true,true,true,true,true,false,false,false]),
        "later-side" => ("margin:8px 12px 10px 14px;margin-left:20px!important;padding:6px 10px 8px 12px;padding-top:16px;",[8,12,10,20],[16,10,8,12],[false,false,false,true,false,false,false,false]),
        _ => panic!("Unsupported spacing consumer case"),
    };
    let copied = case != "literal-control";
    let expected=margin.into_iter().chain(padding).map(|v|format!("{v}px")).collect::<Vec<_>>().join("|");
    let expected_priority=expected_flags.map(|v|if v{"important"}else{""}).join("|");
    let top=margin[0]+padding[0];let right=margin[1]+padding[1];let bottom=margin[2]+padding[2];let left=margin[3]+padding[3];
    let image_width=200-left-right;let image_height=110-top-bottom;
    let (width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-spacing-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:0;left:0;width:200px;height:110px;object-fit:cover;image-rendering:pixelated}}
.panel{{position:absolute;top:130px;width:280px;height:180px;background:#f0f0f0;margin:0;padding:0;border:0}}
#actual-panel{{left:20px}}#reference-panel{{left:400px}}
#actual,#reference{{position:absolute;top:10px;left:12px;width:240px;height:140px;box-sizing:border-box;margin:0;padding:0;font:16px serif;background:#e0e0e0;border:3px solid #406080;overflow:hidden}}
#reference-image{{left:{left}px;top:{top}px;width:{image_width}px;height:{image_height}px}}
.card-link{{position:absolute;left:100px;top:80px;width:60px;height:20px;background:#b02040}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:370px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:420px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><div id=source style='display:none;opacity:1;--kept:yes'></div><div id=actual-panel class=panel><div id=actual><img id=actual-image src=fit.ppm><a id=card-link class=card-link href='#destination'></a></div></div><div id=reference-panel class=panel><div id=reference><img id=reference-image src=fit.ppm><a class=card-link href='#destination'></a></div></div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference'),fitImage=document.getElementById('actual-image'),fitSource=document.getElementById('source');
function applySpacing(){{
 var methods='{expected}',members='{expected}',priority='{expected_priority}',records=0;
 var offsets=[{top},{right},{bottom},{left}];
 if({copied}){{
  fitSource.setAttribute('style','display:none;{prior}--kept:yes;opacity:1;');var s=fitSource.style;
  if('{case}'==='margin-method')s.setProperty('margin','8px 12px 10px 14px','');
  if('{case}'==='padding-method')s.setProperty('padding','6px 10px 8px 12px','');
  if('{case}'==='both-member'){{s.margin='8px 12px 10px 14px';s.padding='6px 10px 8px 12px';}}
  var o=new MutationObserver(function(){{}});o.observe(fitSource,{{attributes:true}});
  var names=['margin-top','margin-right','margin-bottom','margin-left','padding-top','padding-right','padding-bottom','padding-left'];
  var camel=['marginTop','marginRight','marginBottom','marginLeft','paddingTop','paddingRight','paddingBottom','paddingLeft'];
  var methodValues=[],memberValues=[],priorities=[];
  for(var i=0;i<8;i++){{methodValues.push(s.getPropertyValue(names[i]));memberValues.push(s[camel[i]]);priorities.push(s.getPropertyPriority(names[i]));}}
  methods=methodValues.join('|');members=memberValues.join('|');priority=priorities.join('|');
  for(var side=0;side<4;side++)offsets[side]=Number(methodValues[side].slice(0,-2))+Number(memberValues[side+4].slice(0,-2));
  records=o.takeRecords().length;o.disconnect();
  if(s.getPropertyValue('--kept').trim()!=='yes'||s.opacity!=='1')throw 'spacing readback unrelated declarations';
 }}
 fitImage.style.left=offsets[3]+'px';fitImage.style.top=offsets[0]+'px';fitImage.style.width=(200-offsets[1]-offsets[3])+'px';fitImage.style.height=(110-offsets[0]-offsets[2])+'px';
 fitCard.setAttribute('data-fit-method',methods);fitCard.setAttribute('data-fit-member',members);fitCard.setAttribute('data-fit-priority',priority);fitCard.setAttribute('data-fit-getter-mutations',String(records));
 fitReference.setAttribute('data-fit-reference','{expected}');
}}
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';applySpacing();document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(900, 620); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline spacing readback witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline spacing readback witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline spacing readback witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);
        println!("inline spacing readback witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");

        let rects = |card: &str, image: &str, left: i32| {
            [card,image].map(|name| { let r=app.page.border_rects[id(app,name)].unwrap();(r.x-left,r.y-130,r.width,r.height) })
        };
        let actual_rects=rects("actual","actual-image",20);let reference_rects=rects("reference","reference-image",400);
        println!("inline spacing readback witness: case={case} actual_rects={actual_rects:?} reference_rects={reference_rects:?}");
        let r=app.page.border_rects[id(app,"actual")].unwrap();
        assert_eq!(app.page.link_node_at(r.x+110,r.y+90),Some(id(app,"card-link")),"moved card link geometry");
        (different,canvas.pixels,actual_geometry==reference_geometry && actual_rects==reference_rects)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline spacing readback witness: case={case} median_us={} draws=3",times[3]);
    for (width,height) in [(960,660),(900,620)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,435),Some(id(&app,"link")));
    let y=app.content_top()+435-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline spacing readback witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline spacing readback witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    let getter_mutations = app.document.attr(actual,"data-fit-getter-mutations").unwrap();
    println!("inline spacing readback witness: case={case} getter_mutations={getter_mutations}");
    assert_eq!((differences,method,member,priority,geometry_equal,getter_mutations),(0,expected,expected,expected_priority.as_str(),true,"0"),"physical margin/padding readback consumer must match literal image pixels, geometry, values, priorities and zero getter mutations");
}

#[test]
fn inline_radius_readback_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case = std::env::var("CHEZCAT_INLINE_RADIUS_CASE").unwrap_or_else(|_| "four-member".into());
    let (prior, x, y, expected_flags): (&str,[i32;4],[i32;4],[bool;4]) = match case.as_str() {
        "uniform-method" => ("",[24;4],[24;4],[false;4]),
        "four-member" | "literal-control" => ("",[8,12,16,20],[8,12,16,20],[false;4]),
        "elliptical" => ("border-radius:8px 12px 16px 20px / 4px 6px 8px 10px;",[8,12,16,20],[4,6,8,10],[false;4]),
        "important" => ("border-top-left-radius:32px;border-radius:8px 12px 16px 20px!important;",[8,12,16,20],[8,12,16,20],[true;4]),
        "later-corner" => ("border-radius:8px 12px 16px 20px;border-top-right-radius:28px 14px!important;",[8,28,16,20],[8,14,16,20],[false,true,false,false]),
        _ => panic!("Unsupported radius consumer case"),
    };
    let copied = case != "literal-control";
    let expected=(0..4).map(|i|if x[i]==y[i]{format!("{}px",x[i])}else{format!("{}px {}px",x[i],y[i])}).collect::<Vec<_>>().join("|");
    let expected_priority=expected_flags.map(|v|if v{"important"}else{""}).join("|");
    // A conservative image-safe rectangle stays inside all four corner arcs.
    let top=y[0].max(y[1]);let right=x[1].max(x[2]);let bottom=y[2].max(y[3]);let left=x[0].max(x[3]);
    let image_width=200-left-right;let image_height=110-top-bottom;
    let (width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            for name in ["index.html", "fit.ppm"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files = Files(std::env::temp_dir().join(format!("chezcat-original-inline-radius-{}-{unique}", std::process::id())));
    std::fs::create_dir(&files.0).unwrap();
    let mut bitmap = b"P6\n80 64\n255\n".to_vec();
    for y in 0..64 { for x in 0..80 {
        bitmap.extend_from_slice(if y % 16 < 8 { if x < 40 { &[220, 30, 60] } else { &[20, 160, 80] } }
            else if x < 40 { &[30, 80, 210] } else { &[220, 170, 30] });
    }}
    std::fs::write(files.0.join("fit.ppm"), bitmap).unwrap();
    std::fs::write(files.0.join("index.html"), format!(r#"<!doctype html><title>Image_card_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}
img{{position:absolute;top:0;left:0;width:200px;height:110px;object-fit:cover;image-rendering:pixelated}}
.panel{{position:absolute;top:130px;width:280px;height:180px;background:#f0f0f0;margin:0;padding:0;border:0}}
#actual-panel{{left:20px}}#reference-panel{{left:400px}}
#actual,#reference{{position:absolute;top:10px;left:12px;width:240px;height:140px;box-sizing:border-box;margin:0;padding:0;font:16px serif;background:#e0e0e0;border:3px solid #406080;overflow:hidden}}
#reference-image{{left:{left}px;top:{top}px;width:{image_width}px;height:{image_height}px}}
.card-link{{position:absolute;left:100px;top:80px;width:60px;height:20px;background:#b02040}}
#neighbor{{position:absolute;left:20px;top:20px;width:180px;height:28px;margin:0}}
#activate{{position:absolute;left:20px;top:370px;width:180px;height:30px;margin:0}}
#link{{display:block;position:absolute;left:20px;top:420px;width:180px;height:30px;background:#204060}}
#destination{{position:absolute;left:20px;top:1000px;width:180px;height:30px}}
</style><input id=neighbor value=seed><div id=source style='display:none;opacity:1;--kept:yes'></div><div id=actual-panel class=panel><div id=actual><img id=actual-image src=fit.ppm><a id=card-link class=card-link href='#destination'></a></div></div><div id=reference-panel class=panel><div id=reference><img id=reference-image src=fit.ppm><a class=card-link href='#destination'></a></div></div>
<button id=activate type=button>Activate image card</button><a id=link href='#destination'>Image destination</a><div id=destination></div>
<script>var fitCard=document.getElementById('actual'),fitReference=document.getElementById('reference'),fitImage=document.getElementById('actual-image'),fitSource=document.getElementById('source');
function applyRadius(){{
 var methods='{expected}',members='{expected}',priority='{expected_priority}',records=0;
 var offsets=[{top},{right},{bottom},{left}];
 if({copied}){{
  fitSource.setAttribute('style','display:none;{prior}--kept:yes;opacity:1;');var s=fitSource.style;
  if('{case}'==='uniform-method')s.setProperty('border-radius','24px','');
  if('{case}'==='four-member')s.borderRadius='8px 12px 16px 20px';
  var o=new MutationObserver(function(){{}});o.observe(fitSource,{{attributes:true}});
  var names=['border-top-left-radius','border-top-right-radius','border-bottom-right-radius','border-bottom-left-radius'];
  var camel=['borderTopLeftRadius','borderTopRightRadius','borderBottomRightRadius','borderBottomLeftRadius'];
  var methodValues=[],memberValues=[],priorities=[],xs=[],ys=[];
  for(var i=0;i<4;i++){{methodValues.push(s.getPropertyValue(names[i]));memberValues.push(s[camel[i]]);priorities.push(s.getPropertyPriority(names[i]));var parts=methodValues[i].split(' ');xs.push(Number(parts[0].replace('px','')));ys.push(Number((parts.length>1?parts[1]:parts[0]).replace('px','')));}}
  methods=methodValues.join('|');members=memberValues.join('|');priority=priorities.join('|');
  offsets=[Math.max(ys[0],ys[1]),Math.max(xs[1],xs[2]),Math.max(ys[2],ys[3]),Math.max(xs[0],xs[3])];
  records=o.takeRecords().length;o.disconnect();
  if(s.getPropertyValue('--kept').trim()!=='yes'||s.opacity!=='1')throw 'radius readback unrelated declarations';
 }}
 fitImage.style.left=offsets[3]+'px';fitImage.style.top=offsets[0]+'px';fitImage.style.width=(200-offsets[1]-offsets[3])+'px';fitImage.style.height=(110-offsets[0]-offsets[2])+'px';
 fitCard.setAttribute('data-fit-method',methods);fitCard.setAttribute('data-fit-member',members);fitCard.setAttribute('data-fit-priority',priority);fitCard.setAttribute('data-fit-getter-mutations',String(records));
 fitReference.setAttribute('data-fit-reference','{expected}');
}}
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted image-card action';applyRadius();document.title='Image_card_activated';}};</script>"#)).unwrap();
    let mut app = App::new(); app.resize(900, 620); app.set_javascript_enabled(true);
    let start = Instant::now(); app.open(&files.0.join("index.html"));
    wait(&mut app, |app| !app.is_loading());
    println!("inline radius readback witness: case={case} load_us={}", start.elapsed().as_micros());
    let id = |app: &App, name: &str| (0..app.document.nodes.len()).find(|&node| app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image", "reference-image"] {
        let image = &app.images[&id(&app, name)]; assert_eq!((image.width,image.height),(80,64));
    }
    let click=|app:&mut App,name:&str| {
        let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();
        let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);
        assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;
        app.pointer_down(x,y,false);app.pointer_up(x,y);
    };
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("image neighbor kept");
    let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");
    assert_eq!(app.document.title,"Image_card_activated");
    println!("inline radius readback witness: case={case} activation_us={}",action_start.elapsed().as_micros());
    let check = |app: &App| {
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
        let canvas = app.draw(); let mut different=0; let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height { for dx in 0..width {
            let row=(app.content_top()+130+dy-app.scroll)as usize*canvas.width;
            let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];
            different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);
        }}
        println!("inline radius readback witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry = |left: i32| app.page.runs.iter().filter(|run| run.x >= left && run.x < left+width && run.y >= 130 && run.y < 130+height).map(|run| (run.x-left,run.y-130,run.width(),run.height())).collect::<Vec<_>>();
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);
        println!("inline radius readback witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?}");

        let rects = |card: &str, image: &str, left: i32| {
            [card,image].map(|name| { let r=app.page.border_rects[id(app,name)].unwrap();(r.x-left,r.y-130,r.width,r.height) })
        };
        let actual_rects=rects("actual","actual-image",20);let reference_rects=rects("reference","reference-image",400);
        println!("inline radius readback witness: case={case} actual_rects={actual_rects:?} reference_rects={reference_rects:?}");
        let r=app.page.border_rects[id(app,"actual")].unwrap();
        assert_eq!(app.page.link_node_at(r.x+110,r.y+90),Some(id(app,"card-link")),"moved card link geometry");
        (different,canvas.pixels,actual_geometry==reference_geometry && actual_rects==reference_rects)
    };
    let (mut differences, expected_pixels, mut geometry_equal)=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=Instant::now();let mut last=None;
        for _ in 0..3 { last=Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);
    }
    times.sort_unstable();println!("inline radius readback witness: case={case} median_us={} draws=3",times[3]);
    for (width,height) in [(960,660),(900,620)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let observed=check(&app);differences+=observed.0;geometry_equal &= observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    }
    assert_eq!(app.page.link_node_at(40,435),Some(id(&app,"link")));
    let y=app.content_top()+435-app.scroll;app.pointer_down(40,y,false);app.pointer_up(40,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));
    assert_eq!(app.forms.controls[&neighbor].value.text(),"image neighbor kept");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline radius readback witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual = id(&app,"actual");
    let expected = app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();
    let method = app.document.attr(actual,"data-fit-method").unwrap_or("control");
    let member = app.document.attr(actual,"data-fit-member").unwrap_or("control");
    let priority = app.document.attr(actual,"data-fit-priority").unwrap();
    println!("inline radius readback witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?}");
    let getter_mutations = app.document.attr(actual,"data-fit-getter-mutations").unwrap();
    println!("inline radius readback witness: case={case} getter_mutations={getter_mutations}");
    assert_eq!((differences,method,member,priority,geometry_equal,getter_mutations),(0,expected,expected,expected_priority.as_str(),true,"0"),"physical corner-radius readback consumer must match literal image pixels, geometry, values, priorities and zero getter mutations");
}

#[test]
fn inline_scroll_spacing_readback_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case=std::env::var("CHEZCAT_INLINE_SCROLL_SPACING_CASE").unwrap_or_else(|_|"four-member".into());
    let (padding,margin,pad_raw,margin_raw,pad_flags,margin_flags):([i32;4],[i32;4],&str,&str,[bool;4],[bool;4])=match case.as_str(){
        "uniform-method"=>([32;4],[12;4],"","",[false;4],[false;4]),
        "four-member"|"literal-control"=>([32,12,16,20],[8,6,8,10],"scroll-padding:32px 12px 16px 20px;","scroll-margin:8px 6px 8px 10px;",[false;4],[false;4]),
        "negative-margin"=>([32,12,16,20],[8,-6,8,-10],"scroll-padding:32px 12px 16px 20px;","scroll-margin:8px -6px 8px -10px;",[false;4],[false;4]),
        "important"=>([32,12,16,20],[8,6,8,10],"scroll-padding-top:20px;scroll-padding:32px 12px 16px 20px!important;","scroll-margin-top:30px;scroll-margin:8px 6px 8px 10px!important;",[true;4],[true;4]),
        "later-side"=>([48,12,16,20],[8,6,8,10],"scroll-padding:32px 12px 16px 20px;scroll-padding-top:48px!important;","scroll-margin:8px 6px 8px 10px;",[true,false,false,false],[false;4]),
        _=>panic!("Unsupported original scroll-spacing case"),
    };
    let copied=case!="literal-control";
    let expected=padding.into_iter().chain(margin).map(|v|format!("{v}px")).collect::<Vec<_>>().join("|");
    let expected_priority=pad_flags.into_iter().chain(margin_flags).map(|v|if v{"important"}else{""}).collect::<Vec<_>>().join("|");
    let offsets=std::array::from_fn::<_,4,_>(|i|padding[i]+margin[i]);
    let [top,right,bottom,left]=offsets;
    let image_width=200-left-right;let image_height=110-top-bottom;
    let expected_scroll=900-top;let(width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files{fn drop(&mut self){for name in ["index.html","fit.ppm"]{let _=std::fs::remove_file(self.0.join(name));}let _=std::fs::remove_dir(&self.0);}}
    let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files=Files(std::env::temp_dir().join(format!("chezcat-original-inline-scroll-spacing-{}-{unique}",std::process::id())));
    std::fs::create_dir(&files.0).unwrap();let mut bitmap=b"P6\n80 64\n255\n".to_vec();
    for y in 0..64{for x in 0..80{bitmap.extend_from_slice(if y%16<8{if x<40{&[220,30,60]}else{&[20,160,80]}}else if x<40{&[30,80,210]}else{&[220,170,30]});}}
    std::fs::write(files.0.join("fit.ppm"),bitmap).unwrap();
    std::fs::write(files.0.join("index.html"),format!(r#"<!doctype html><title>Scroll_preview_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}body{{height:1900px}}
#header{{position:fixed;left:0;top:0;width:900px;height:18px;background:#304060}}
#neighbor{{position:fixed;left:20px;top:26px;width:180px;height:28px;margin:0}}
#activate{{position:fixed;left:20px;top:70px;width:180px;height:30px;margin:0}}
#subject{{position:absolute;left:260px;top:900px;width:180px;height:30px;background:#b02040}}
.panel{{position:absolute;top:1040px;width:280px;height:180px;background:#f0f0f0;margin:0;padding:0;border:0}}
#actual-panel{{left:20px}}#reference-panel{{left:400px}}
#actual,#reference{{position:absolute;top:10px;left:12px;width:240px;height:140px;box-sizing:border-box;margin:0;padding:0;font:16px serif;background:#e0e0e0;border:3px solid #406080;overflow:hidden}}
img{{position:absolute;top:0;left:0;width:200px;height:110px;object-fit:cover;image-rendering:pixelated}}
#reference-image{{left:{left}px;top:{top}px;width:{image_width}px;height:{image_height}px}}
.card-link{{position:absolute;left:100px;top:80px;width:60px;height:20px;background:#b02040}}
#destination{{position:absolute;left:20px;top:1600px;width:180px;height:30px}}
</style><div id=header></div><input id=neighbor value=seed><button id=activate type=button>Navigate to image</button><div id=subject></div><div id=actual-panel class=panel><div id=actual><img id=actual-image src=fit.ppm><a id=card-link class=card-link href='#destination'></a></div></div><div id=reference-panel class=panel><div id=reference><img id=reference-image src=fit.ppm><a class=card-link href='#destination'></a></div></div><div id=destination></div>
<script>var scrollRoot=document.documentElement,scrollSubject=document.getElementById('subject'),fitCard=document.getElementById('actual'),fitImage=document.getElementById('actual-image');
function navigatePreview(){{
 scrollRoot.setAttribute('style','{pad_raw}--kept:yes;');scrollSubject.setAttribute('style','{margin_raw}--kept:yes;');
 if('{case}'==='uniform-method'){{scrollRoot.style.setProperty('scroll-padding','32px','');scrollSubject.style.setProperty('scroll-margin','12px','');}}
 if('{case}'==='four-member'){{scrollRoot.style.scrollPadding='32px 12px 16px 20px';scrollSubject.style.scrollMargin='8px 6px 8px 10px';}}
 var methods='{expected}',members='{expected}',priority='{expected_priority}',records=0,offsets=[{top},{right},{bottom},{left}];
 if({copied}){{
  var o=new MutationObserver(function(){{}});o.observe(scrollRoot,{{attributes:true}});o.observe(scrollSubject,{{attributes:true}});
  var sources=[scrollRoot,scrollSubject],families=['scroll-padding','scroll-margin'],camel=['scrollPadding','scrollMargin'],sides=['top','right','bottom','left'],ends=['Top','Right','Bottom','Left'];
  var methodValues=[],memberValues=[],priorities=[],numbers=[];
  for(var f=0;f<2;f++){{var s=sources[f].style;var raw=sources[f].getAttribute('style'),count=s.length,first=s[0];
   for(var i=0;i<4;i++){{var v=s.getPropertyValue(families[f]+'-'+sides[i]);methodValues.push(v);memberValues.push(s[camel[f]+ends[i]]);priorities.push(s.getPropertyPriority(families[f]+'-'+sides[i]));numbers.push(Number(v.replace('px','')));}}
   if(sources[f].getAttribute('style')!==raw||s.length!==count||s[0]!==first||s.getPropertyValue('--kept').trim()!=='yes')throw 'readback changed declarations';
  }}
  for(var i=0;i<4;i++)offsets[i]=numbers[i]+numbers[4+i];
  methods=methodValues.join('|');members=memberValues.join('|');priority=priorities.join('|');records=o.takeRecords().length;o.disconnect();
 }}
 fitImage.style.left=offsets[3]+'px';fitImage.style.top=offsets[0]+'px';fitImage.style.width=(200-offsets[1]-offsets[3])+'px';fitImage.style.height=(110-offsets[0]-offsets[2])+'px';
 fitCard.setAttribute('data-fit-method',methods);fitCard.setAttribute('data-fit-member',members);fitCard.setAttribute('data-fit-priority',priority);fitCard.setAttribute('data-fit-getter-mutations',String(records));
 document.getElementById('reference').setAttribute('data-fit-reference','{expected}');
 scrollRoot.scrollTop=900-offsets[0];
}}
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted scroll navigation';navigatePreview();document.title='Scroll_preview_activated';}};</script>"#)).unwrap();
    let mut app=App::new();app.resize(900,620);app.set_javascript_enabled(true);let start=Instant::now();app.open(&files.0.join("index.html"));wait(&mut app,|app|!app.is_loading());
    println!("inline scroll spacing readback witness: case={case} load_us={}",start.elapsed().as_micros());
    let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image","reference-image"]{let image=&app.images[&id(&app,name)];assert_eq!((image.width,image.height),(80,64));}
    let click=|app:&mut App,name:&str|{let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;assert!(y>=app.content_top()&&y<app.content_bottom());app.pointer_down(x,y,false);app.pointer_up(x,y);};
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("scroll neighbor kept");let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");assert_eq!(app.document.title,"Scroll_preview_activated");
    let navigation_scroll=app.scroll;println!("inline scroll spacing readback witness: case={case} activation_us={} navigation_scroll={navigation_scroll} expected_scroll={expected_scroll}",action_start.elapsed().as_micros());
    let check=|app:&App|{
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
        let canvas=app.draw();let mut different=0;let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height{for dx in 0..width{let screen=app.content_top()+1040+dy-app.scroll;assert!(screen>=app.content_top()&&screen<app.content_bottom());let row=screen as usize*canvas.width;let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);}}
        println!("inline scroll spacing readback witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry=|left:i32|app.page.runs.iter().filter(|run|run.x>=left&&run.x<left+width&&run.y>=1040&&run.y<1040+height).map(|run|(run.x-left,run.y-1040,run.width(),run.height())).collect::<Vec<_>>();
        let rects=|card:&str,image:&str,left:i32|{[card,image].map(|name|{let r=app.page.border_rects[id(app,name)].unwrap();(r.x-left,r.y-1040,r.width,r.height)})};
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);let actual_rects=rects("actual","actual-image",20);let reference_rects=rects("reference","reference-image",400);
        println!("inline scroll spacing readback witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?} actual_rects={actual_rects:?} reference_rects={reference_rects:?}");
        let r=app.page.border_rects[id(app,"actual")].unwrap();assert_eq!(app.page.link_node_at(r.x+110,r.y+90),Some(id(app,"card-link")),"scroll preview link hit");
        (different,canvas.pixels,actual_geometry==reference_geometry&&actual_rects==reference_rects)
    };
    let(mut differences,expected_pixels,mut geometry_equal)=check(&app);let mut times=Vec::new();
    for _ in 0..7{let start=Instant::now();let mut last=None;for _ in 0..3{last=Some(std::hint::black_box(app.draw()));}times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);}
    times.sort_unstable();println!("inline scroll spacing readback witness: case={case} median_us={} draws=3",times[3]);
    for(width,height)in [(960,660),(900,620)]{app.resize(width,height);app.set_scroll(navigation_scroll+30);assert_eq!(app.scroll,navigation_scroll+30);let observed=check(&app);differences+=observed.0;geometry_equal&=observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");}
    let r=app.page.border_rects[id(&app,"actual")].unwrap();let(x,y)=(r.x+110,app.content_top()+r.y+90-app.scroll);assert!(y>=app.content_top()&&y<app.content_bottom());app.pointer_down(x,y,false);app.pointer_up(x,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline scroll spacing readback witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual=id(&app,"actual");let expected=app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();let method=app.document.attr(actual,"data-fit-method").unwrap();let member=app.document.attr(actual,"data-fit-member").unwrap();let priority=app.document.attr(actual,"data-fit-priority").unwrap();let getter_mutations=app.document.attr(actual,"data-fit-getter-mutations").unwrap();
    println!("inline scroll spacing readback witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?} getter_mutations={getter_mutations}");
    assert_eq!((differences,method,member,priority,geometry_equal,getter_mutations,navigation_scroll),(0,expected,expected,expected_priority.as_str(),true,"0",expected_scroll),"physical scroll-spacing readback consumer must match literal pixels, geometry, values, priorities, zero getter mutation and native navigation offset");
}

#[test]
fn inline_scroll_spacing_reset_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case=std::env::var("CHEZCAT_INLINE_SCROLL_RESET_CASE").unwrap_or_else(|_|"set-method".into());
    let old_padding="scroll-padding:6px;scroll-padding-top:20px!important;scroll-padding-right:4px!important;scroll-padding-bottom:8px!important;scroll-padding-left:12px!important;";
    let old_margin="scroll-margin:2px;scroll-margin-top:4px!important;scroll-margin-right:2px!important;scroll-margin-bottom:6px!important;scroll-margin-left:8px!important;";
    let (padding,margin,pad_raw,margin_raw,pad_flags,margin_flags):([i32;4],[i32;4],&str,&str,[bool;4],[bool;4])=match case.as_str(){
        "set-method"|"set-member"=>([32,12,16,20],[8,6,8,10],old_padding,old_margin,[false;4],[false;4]),
        "set-important"=>([32,12,16,20],[8,6,8,10],old_padding,old_margin,[true;4],[true;4]),
        "remove"=>([0;4],[0;4],"scroll-padding-top:20px!important;scroll-padding-right:4px!important;scroll-padding-bottom:8px!important;scroll-padding-left:12px!important;","scroll-margin-top:4px!important;scroll-margin-right:2px!important;scroll-margin-bottom:6px!important;scroll-margin-left:8px!important;",[false;4],[false;4]),
        "empty"=>([0;4],[0;4],old_padding,old_margin,[false;4],[false;4]),
        "literal-control"=>([32,12,16,20],[8,6,8,10],"scroll-padding:32px 12px 16px 20px;","scroll-margin:8px 6px 8px 10px;",[false;4],[false;4]),
        _=>panic!("Unsupported original scroll-spacing reset case"),
    };
    let copied=case!="literal-control";
    let cleared=matches!(case.as_str(),"remove"|"empty");
    let expected=padding.into_iter().chain(margin).map(|v|if cleared{String::new()}else{format!("{v}px")}).collect::<Vec<_>>().join("|");
    let expected_priority=pad_flags.into_iter().chain(margin_flags).map(|v|if v{"important"}else{""}).collect::<Vec<_>>().join("|");
    let offsets=std::array::from_fn::<_,4,_>(|i|padding[i]+margin[i]);
    let [top,right,bottom,left]=offsets;
    let image_width=200-left-right;let image_height=110-top-bottom;
    let expected_scroll=900-top;let(width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files{fn drop(&mut self){for name in ["index.html","fit.ppm"]{let _=std::fs::remove_file(self.0.join(name));}let _=std::fs::remove_dir(&self.0);}}
    let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files=Files(std::env::temp_dir().join(format!("chezcat-original-inline-scroll-reset-{}-{unique}",std::process::id())));
    std::fs::create_dir(&files.0).unwrap();let mut bitmap=b"P6\n80 64\n255\n".to_vec();
    for y in 0..64{for x in 0..80{bitmap.extend_from_slice(if y%16<8{if x<40{&[220,30,60]}else{&[20,160,80]}}else if x<40{&[30,80,210]}else{&[220,170,30]});}}
    std::fs::write(files.0.join("fit.ppm"),bitmap).unwrap();
    std::fs::write(files.0.join("index.html"),format!(r#"<!doctype html><title>Scroll_preview_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}body{{height:1900px}}
#header{{position:fixed;left:0;top:0;width:900px;height:18px;background:#304060}}
#neighbor{{position:fixed;left:20px;top:26px;width:180px;height:28px;margin:0}}
#activate{{position:fixed;left:20px;top:70px;width:180px;height:30px;margin:0}}
#subject{{position:absolute;left:260px;top:900px;width:180px;height:30px;background:#b02040}}
.panel{{position:absolute;top:1040px;width:280px;height:180px;background:#f0f0f0;margin:0;padding:0;border:0}}
#actual-panel{{left:20px}}#reference-panel{{left:400px}}
#actual,#reference{{position:absolute;top:10px;left:12px;width:240px;height:140px;box-sizing:border-box;margin:0;padding:0;font:16px serif;background:#e0e0e0;border:3px solid #406080;overflow:hidden}}
img{{position:absolute;top:0;left:0;width:200px;height:110px;object-fit:cover;image-rendering:pixelated}}
#reference-image{{left:{left}px;top:{top}px;width:{image_width}px;height:{image_height}px}}
.card-link{{position:absolute;left:100px;top:80px;width:60px;height:20px;background:#b02040}}
#destination{{position:absolute;left:20px;top:1600px;width:180px;height:30px}}
</style><div id=header></div><input id=neighbor value=seed><button id=activate type=button>Navigate to image</button><div id=subject></div><div id=actual-panel class=panel><div id=actual><img id=actual-image src=fit.ppm><a id=card-link class=card-link href='#destination'></a></div></div><div id=reference-panel class=panel><div id=reference><img id=reference-image src=fit.ppm><a class=card-link href='#destination'></a></div></div><div id=destination></div>
<script>var scrollRoot=document.documentElement,scrollSubject=document.getElementById('subject'),fitCard=document.getElementById('actual'),fitImage=document.getElementById('actual-image');
function navigatePreview(){{
 scrollRoot.setAttribute('style','{pad_raw}--kept:yes;');scrollSubject.setAttribute('style','{margin_raw}--kept:yes;');
 var resetObserver=new MutationObserver(function(){{}});resetObserver.observe(scrollRoot,{{attributes:true}});resetObserver.observe(scrollSubject,{{attributes:true}});
 if('{case}'==='set-method'){{scrollRoot.style.setProperty('scroll-padding','32px 12px 16px 20px','');scrollSubject.style.setProperty('scroll-margin','8px 6px 8px 10px','');}}
 if('{case}'==='set-member'){{scrollRoot.style.scrollPadding='32px 12px 16px 20px';scrollSubject.style.scrollMargin='8px 6px 8px 10px';}}
 if('{case}'==='set-important'){{scrollRoot.style.setProperty('scroll-padding','32px 12px 16px 20px','important');scrollSubject.style.setProperty('scroll-margin','8px 6px 8px 10px','important');}}
 if('{case}'==='remove'){{scrollRoot.style.removeProperty('scroll-padding');scrollSubject.style.removeProperty('scroll-margin');}}
 if('{case}'==='empty'){{scrollRoot.style.setProperty('scroll-padding','','');scrollSubject.style.scrollMargin='';}}
 fitCard.setAttribute('data-fit-reset-mutations',String(resetObserver.takeRecords().length));resetObserver.disconnect();
 var methods='{expected}',members='{expected}',priority='{expected_priority}',records=0,offsets=[{top},{right},{bottom},{left}];
 if({copied}){{
  var o=new MutationObserver(function(){{}});o.observe(scrollRoot,{{attributes:true}});o.observe(scrollSubject,{{attributes:true}});
  var sources=[scrollRoot,scrollSubject],families=['scroll-padding','scroll-margin'],camel=['scrollPadding','scrollMargin'],sides=['top','right','bottom','left'],ends=['Top','Right','Bottom','Left'];
  var methodValues=[],memberValues=[],priorities=[],numbers=[];
  for(var f=0;f<2;f++){{var s=sources[f].style;var raw=sources[f].getAttribute('style'),count=s.length,first=s[0];
   for(var i=0;i<4;i++){{var v=s.getPropertyValue(families[f]+'-'+sides[i]);methodValues.push(v);memberValues.push(s[camel[f]+ends[i]]);priorities.push(s.getPropertyPriority(families[f]+'-'+sides[i]));numbers.push(Number(v.replace('px','')));}}
   if(sources[f].getAttribute('style')!==raw||s.length!==count||s[0]!==first||s.getPropertyValue('--kept').trim()!=='yes')throw 'readback changed declarations';
  }}
  for(var i=0;i<4;i++)offsets[i]=numbers[i]+numbers[4+i];
  methods=methodValues.join('|');members=memberValues.join('|');priority=priorities.join('|');records=o.takeRecords().length;o.disconnect();
 }}
 fitImage.style.left=offsets[3]+'px';fitImage.style.top=offsets[0]+'px';fitImage.style.width=(200-offsets[1]-offsets[3])+'px';fitImage.style.height=(110-offsets[0]-offsets[2])+'px';
 fitCard.setAttribute('data-fit-method',methods);fitCard.setAttribute('data-fit-member',members);fitCard.setAttribute('data-fit-priority',priority);fitCard.setAttribute('data-fit-getter-mutations',String(records));
 document.getElementById('reference').setAttribute('data-fit-reference','{expected}');
 scrollRoot.scrollTop=900-offsets[0];
}}
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted scroll navigation';navigatePreview();document.title='Scroll_preview_activated';}};</script>"#)).unwrap();
    let mut app=App::new();app.resize(900,620);app.set_javascript_enabled(true);let start=Instant::now();app.open(&files.0.join("index.html"));wait(&mut app,|app|!app.is_loading());
    println!("inline scroll spacing reset witness: case={case} load_us={}",start.elapsed().as_micros());
    let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image","reference-image"]{let image=&app.images[&id(&app,name)];assert_eq!((image.width,image.height),(80,64));}
    let click=|app:&mut App,name:&str|{let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;assert!(y>=app.content_top()&&y<app.content_bottom());app.pointer_down(x,y,false);app.pointer_up(x,y);};
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("scroll neighbor kept");let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");assert_eq!(app.document.title,"Scroll_preview_activated");
    let navigation_scroll=app.scroll;println!("inline scroll spacing reset witness: case={case} activation_us={} navigation_scroll={navigation_scroll} expected_scroll={expected_scroll}",action_start.elapsed().as_micros());
    let check=|app:&App|{
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
        let canvas=app.draw();let mut different=0;let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height{for dx in 0..width{let screen=app.content_top()+1040+dy-app.scroll;assert!(screen>=app.content_top()&&screen<app.content_bottom());let row=screen as usize*canvas.width;let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);}}
        println!("inline scroll spacing reset witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry=|left:i32|app.page.runs.iter().filter(|run|run.x>=left&&run.x<left+width&&run.y>=1040&&run.y<1040+height).map(|run|(run.x-left,run.y-1040,run.width(),run.height())).collect::<Vec<_>>();
        let rects=|card:&str,image:&str,left:i32|{[card,image].map(|name|{let r=app.page.border_rects[id(app,name)].unwrap();(r.x-left,r.y-1040,r.width,r.height)})};
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);let actual_rects=rects("actual","actual-image",20);let reference_rects=rects("reference","reference-image",400);
        println!("inline scroll spacing reset witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?} actual_rects={actual_rects:?} reference_rects={reference_rects:?}");
        let r=app.page.border_rects[id(app,"actual")].unwrap();assert_eq!(app.page.link_node_at(r.x+110,r.y+90),Some(id(app,"card-link")),"scroll preview link hit");
        (different,canvas.pixels,actual_geometry==reference_geometry&&actual_rects==reference_rects)
    };
    let(mut differences,expected_pixels,mut geometry_equal)=check(&app);let mut times=Vec::new();
    for _ in 0..7{let start=Instant::now();let mut last=None;for _ in 0..3{last=Some(std::hint::black_box(app.draw()));}times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);}
    times.sort_unstable();println!("inline scroll spacing reset witness: case={case} median_us={} draws=3",times[3]);
    for(width,height)in [(960,660),(900,620)]{app.resize(width,height);app.set_scroll(navigation_scroll+30);assert_eq!(app.scroll,navigation_scroll+30);let observed=check(&app);differences+=observed.0;geometry_equal&=observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");}
    let r=app.page.border_rects[id(&app,"actual")].unwrap();let(x,y)=(r.x+110,app.content_top()+r.y+90-app.scroll);assert!(y>=app.content_top()&&y<app.content_bottom());app.pointer_down(x,y,false);app.pointer_up(x,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline scroll spacing reset witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual=id(&app,"actual");let expected=app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();let method=app.document.attr(actual,"data-fit-method").unwrap();let member=app.document.attr(actual,"data-fit-member").unwrap();let priority=app.document.attr(actual,"data-fit-priority").unwrap();let getter_mutations=app.document.attr(actual,"data-fit-getter-mutations").unwrap();let reset_mutations=app.document.attr(actual,"data-fit-reset-mutations").unwrap();
    println!("inline scroll spacing reset witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?} getter_mutations={getter_mutations} reset_mutations={reset_mutations}");
    assert_eq!((differences,method,member,priority,geometry_equal,getter_mutations,navigation_scroll,reset_mutations),(0,expected,expected,expected_priority.as_str(),true,"0",expected_scroll,if copied{"2"}else{"0"}),"physical scroll-spacing reset consumer must match literal pixels, geometry, values, priorities, atomic reset notifications, zero getter mutation and native navigation offset");
}

#[test]
fn inline_scroll_spacing_side_original_app_pixels_geometry_input_scroll_resize_and_draw_cost() {
    let case=std::env::var("CHEZCAT_INLINE_SCROLL_SIDE_CASE").unwrap_or_else(|_|"set-method".into());
    let old_padding="scroll-padding:20px 4px 8px 12px!important;";
    let old_margin="scroll-margin:4px 2px 6px 8px!important;";
    let (padding,margin,pad_raw,margin_raw,pad_flags,margin_flags):([i32;4],[i32;4],&str,&str,[bool;4],[bool;4])=match case.as_str(){
        "set-method"|"set-member"=>([32,4,8,12],[8,2,6,8],old_padding,old_margin,[false,true,true,true],[false,true,true,true]),
        "set-important"=>([32,4,8,12],[8,2,6,8],old_padding,old_margin,[true;4],[true;4]),
        "remove"|"empty"=>([0,4,8,12],[0,2,6,8],old_padding,old_margin,[false,true,true,true],[false,true,true,true]),
        "literal-control"=>([32,4,8,12],[8,2,6,8],"scroll-padding:32px 4px 8px 12px;","scroll-margin:8px 2px 6px 8px;",[false;4],[false;4]),
        _=>panic!("Unsupported original scroll-spacing side case"),
    };
    let copied=case!="literal-control";
    let cleared=matches!(case.as_str(),"remove"|"empty");
    let expected=padding.into_iter().chain(margin).enumerate().map(|(i,v)|if cleared&&i%4==0{String::new()}else{format!("{v}px")}).collect::<Vec<_>>().join("|");
    let expected_priority=pad_flags.into_iter().chain(margin_flags).map(|v|if v{"important"}else{""}).collect::<Vec<_>>().join("|");
    let offsets=std::array::from_fn::<_,4,_>(|i|padding[i]+margin[i]);
    let [top,right,bottom,left]=offsets;
    let image_width=200-left-right;let image_height=110-top-bottom;
    let expected_scroll=900-top;let(width,height)=(280,180);
    struct Files(std::path::PathBuf);
    impl Drop for Files{fn drop(&mut self){for name in ["index.html","fit.ppm"]{let _=std::fs::remove_file(self.0.join(name));}let _=std::fs::remove_dir(&self.0);}}
    let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let files=Files(std::env::temp_dir().join(format!("chezcat-original-inline-scroll-side-{}-{unique}",std::process::id())));
    std::fs::create_dir(&files.0).unwrap();let mut bitmap=b"P6\n80 64\n255\n".to_vec();
    for y in 0..64{for x in 0..80{bitmap.extend_from_slice(if y%16<8{if x<40{&[220,30,60]}else{&[20,160,80]}}else if x<40{&[30,80,210]}else{&[220,170,30]});}}
    std::fs::write(files.0.join("fit.ppm"),bitmap).unwrap();
    std::fs::write(files.0.join("index.html"),format!(r#"<!doctype html><title>Scroll_preview_ready</title>
<style>html,body{{margin:0;padding:0;background:#ffffff;color:#010101}}body{{height:1900px}}
#header{{position:fixed;left:0;top:0;width:900px;height:18px;background:#304060}}
#neighbor{{position:fixed;left:20px;top:26px;width:180px;height:28px;margin:0}}
#activate{{position:fixed;left:20px;top:70px;width:180px;height:30px;margin:0}}
#subject{{position:absolute;left:260px;top:900px;width:180px;height:30px;background:#b02040}}
.panel{{position:absolute;top:1040px;width:280px;height:180px;background:#f0f0f0;margin:0;padding:0;border:0}}
#actual-panel{{left:20px}}#reference-panel{{left:400px}}
#actual,#reference{{position:absolute;top:10px;left:12px;width:240px;height:140px;box-sizing:border-box;margin:0;padding:0;font:16px serif;background:#e0e0e0;border:3px solid #406080;overflow:hidden}}
img{{position:absolute;top:0;left:0;width:200px;height:110px;object-fit:cover;image-rendering:pixelated}}
#reference-image{{left:{left}px;top:{top}px;width:{image_width}px;height:{image_height}px}}
.card-link{{position:absolute;left:100px;top:80px;width:60px;height:20px;background:#b02040}}
#destination{{position:absolute;left:20px;top:1600px;width:180px;height:30px}}
</style><div id=header></div><input id=neighbor value=seed><button id=activate type=button>Navigate to image</button><div id=subject></div><div id=actual-panel class=panel><div id=actual><img id=actual-image src=fit.ppm><a id=card-link class=card-link href='#destination'></a></div></div><div id=reference-panel class=panel><div id=reference><img id=reference-image src=fit.ppm><a class=card-link href='#destination'></a></div></div><div id=destination></div>
<script>var scrollRoot=document.documentElement,scrollSubject=document.getElementById('subject'),fitCard=document.getElementById('actual'),fitImage=document.getElementById('actual-image');
function navigatePreview(){{
 scrollRoot.setAttribute('style','{pad_raw}--kept:yes;');scrollSubject.setAttribute('style','{margin_raw}--kept:yes;');
 var resetObserver=new MutationObserver(function(){{}});resetObserver.observe(scrollRoot,{{attributes:true}});resetObserver.observe(scrollSubject,{{attributes:true}});
 if('{case}'==='set-method'){{scrollRoot.style.setProperty('scroll-padding-top','32px','');scrollSubject.style.setProperty('scroll-margin-top','8px','');}}
 if('{case}'==='set-member'){{scrollRoot.style.scrollPaddingTop='32px';scrollSubject.style.scrollMarginTop='8px';}}
 if('{case}'==='set-important'){{scrollRoot.style.setProperty('scroll-padding-top','32px','important');scrollSubject.style.setProperty('scroll-margin-top','8px','important');}}
 if('{case}'==='remove'){{scrollRoot.style.removeProperty('scroll-padding-top');scrollSubject.style.removeProperty('scroll-margin-top');}}
 if('{case}'==='empty'){{scrollRoot.style.setProperty('scroll-padding-top','','');scrollSubject.style.scrollMarginTop='';}}
 fitCard.setAttribute('data-fit-reset-mutations',String(resetObserver.takeRecords().length));resetObserver.disconnect();
 var methods='{expected}',members='{expected}',priority='{expected_priority}',records=0,offsets=[{top},{right},{bottom},{left}];
 if({copied}){{
  var o=new MutationObserver(function(){{}});o.observe(scrollRoot,{{attributes:true}});o.observe(scrollSubject,{{attributes:true}});
  var sources=[scrollRoot,scrollSubject],families=['scroll-padding','scroll-margin'],camel=['scrollPadding','scrollMargin'],sides=['top','right','bottom','left'],ends=['Top','Right','Bottom','Left'];
  var methodValues=[],memberValues=[],priorities=[],numbers=[];
  for(var f=0;f<2;f++){{var s=sources[f].style;var raw=sources[f].getAttribute('style'),count=s.length,first=s[0];
   for(var i=0;i<4;i++){{var v=s.getPropertyValue(families[f]+'-'+sides[i]);methodValues.push(v);memberValues.push(s[camel[f]+ends[i]]);priorities.push(s.getPropertyPriority(families[f]+'-'+sides[i]));numbers.push(Number(v.replace('px','')));}}
   if(sources[f].getAttribute('style')!==raw||s.length!==count||s[0]!==first||s.getPropertyValue('--kept').trim()!=='yes')throw 'readback changed declarations';
  }}
  for(var i=0;i<4;i++)offsets[i]=numbers[i]+numbers[4+i];
  methods=methodValues.join('|');members=memberValues.join('|');priority=priorities.join('|');records=o.takeRecords().length;o.disconnect();
 }}
 fitImage.style.left=offsets[3]+'px';fitImage.style.top=offsets[0]+'px';fitImage.style.width=(200-offsets[1]-offsets[3])+'px';fitImage.style.height=(110-offsets[0]-offsets[2])+'px';
 fitCard.setAttribute('data-fit-method',methods);fitCard.setAttribute('data-fit-member',members);fitCard.setAttribute('data-fit-priority',priority);fitCard.setAttribute('data-fit-getter-mutations',String(records));
 document.getElementById('reference').setAttribute('data-fit-reference','{expected}');
 scrollRoot.scrollTop=900-offsets[0];
}}
document.getElementById('activate').onclick=function(e){{if(!e.isTrusted||e.currentTarget!==this)throw 'trusted scroll navigation';navigatePreview();document.title='Scroll_preview_activated';}};</script>"#)).unwrap();
    let mut app=App::new();app.resize(900,620);app.set_javascript_enabled(true);let start=Instant::now();app.open(&files.0.join("index.html"));wait(&mut app,|app|!app.is_loading());
    println!("inline scroll spacing side witness: case={case} load_us={}",start.elapsed().as_micros());
    let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some(name)).unwrap();
    for name in ["actual-image","reference-image"]{let image=&app.images[&id(&app,name)];assert_eq!((image.width,image.height),(80,64));}
    let click=|app:&mut App,name:&str|{let node=id(app,name);let rect=app.page.controls.iter().find(|r|r.node==node).unwrap();let(x,y)=(rect.x+rect.width/2,rect.y+rect.height/2);assert_eq!(app.page.control_at(x,y),Some(node));let y=y+app.content_top()-app.scroll;assert!(y>=app.content_top()&&y<app.content_bottom());app.pointer_down(x,y,false);app.pointer_up(x,y);};
    click(&mut app,"neighbor");app.key(0x41,true,false,false);app.paste("scroll neighbor kept");let neighbor=id(&app,"neighbor");assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");
    let action_start=Instant::now();click(&mut app,"activate");assert_eq!(app.document.title,"Scroll_preview_activated");
    let navigation_scroll=app.scroll;println!("inline scroll spacing side witness: case={case} activation_us={} navigation_scroll={navigation_scroll} expected_scroll={expected_scroll}",action_start.elapsed().as_micros());
    let check=|app:&App|{
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
        let canvas=app.draw();let mut different=0;let mut hash=0xcbf29ce484222325u64;
        for dy in 0..height{for dx in 0..width{let screen=app.content_top()+1040+dy-app.scroll;assert!(screen>=app.content_top()&&screen<app.content_bottom());let row=screen as usize*canvas.width;let actual=canvas.pixels[row+(20+dx)as usize];let expected=canvas.pixels[row+(400+dx)as usize];different+=usize::from(actual!=expected);hash=(hash^u64::from(actual)).wrapping_mul(0x100000001b3);}}
        println!("inline scroll spacing side witness: case={case} viewport={}x{} scroll={} differing_pixels={different} region_hash={hash:016x}",app.width,app.height,app.scroll);
        let geometry=|left:i32|app.page.runs.iter().filter(|run|run.x>=left&&run.x<left+width&&run.y>=1040&&run.y<1040+height).map(|run|(run.x-left,run.y-1040,run.width(),run.height())).collect::<Vec<_>>();
        let rects=|card:&str,image:&str,left:i32|{[card,image].map(|name|{let r=app.page.border_rects[id(app,name)].unwrap();(r.x-left,r.y-1040,r.width,r.height)})};
        let actual_geometry=geometry(20);let reference_geometry=geometry(400);let actual_rects=rects("actual","actual-image",20);let reference_rects=rects("reference","reference-image",400);
        println!("inline scroll spacing side witness: case={case} actual_geometry={actual_geometry:?} reference_geometry={reference_geometry:?} actual_rects={actual_rects:?} reference_rects={reference_rects:?}");
        let r=app.page.border_rects[id(app,"actual")].unwrap();assert_eq!(app.page.link_node_at(r.x+110,r.y+90),Some(id(app,"card-link")),"scroll preview link hit");
        (different,canvas.pixels,actual_geometry==reference_geometry&&actual_rects==reference_rects)
    };
    let(mut differences,expected_pixels,mut geometry_equal)=check(&app);let mut times=Vec::new();
    for _ in 0..7{let start=Instant::now();let mut last=None;for _ in 0..3{last=Some(std::hint::black_box(app.draw()));}times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,expected_pixels);}
    times.sort_unstable();println!("inline scroll spacing side witness: case={case} median_us={} draws=3",times[3]);
    for(width,height)in [(960,660),(900,620)]{app.resize(width,height);app.set_scroll(navigation_scroll+30);assert_eq!(app.scroll,navigation_scroll+30);let observed=check(&app);differences+=observed.0;geometry_equal&=observed.2;assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");}
    let r=app.page.border_rects[id(&app,"actual")].unwrap();let(x,y)=(r.x+110,app.content_top()+r.y+90-app.scroll);assert!(y>=app.content_top()&&y<app.content_bottom());app.pointer_down(x,y,false);app.pointer_up(x,y);
    assert_eq!(app.location.fragment.as_deref(),Some("destination"));assert_eq!(app.forms.controls[&neighbor].value.text(),"scroll neighbor kept");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    println!("inline scroll spacing side witness: case={case} trusted_action=PASS input=PASS scroll_resize=PASS link=PASS total_differing_pixels={differences}");
    let actual=id(&app,"actual");let expected=app.document.attr(id(&app,"reference"),"data-fit-reference").unwrap();let method=app.document.attr(actual,"data-fit-method").unwrap();let member=app.document.attr(actual,"data-fit-member").unwrap();let priority=app.document.attr(actual,"data-fit-priority").unwrap();let getter_mutations=app.document.attr(actual,"data-fit-getter-mutations").unwrap();let reset_mutations=app.document.attr(actual,"data-fit-reset-mutations").unwrap();
    println!("inline scroll spacing side witness: case={case} copied_method={method:?} copied_member={member:?} priority={priority:?} expected={expected:?} getter_mutations={getter_mutations} reset_mutations={reset_mutations}");
    assert_eq!((differences,method,member,priority,geometry_equal,getter_mutations,navigation_scroll,reset_mutations),(0,expected,expected,expected_priority.as_str(),true,"0",expected_scroll,if copied{"2"}else{"0"}),"physical scroll-spacing side consumer must match literal pixels, geometry, values, priorities, atomic reset notifications, zero getter mutation and native navigation offset");
}

#[test]
fn files_outside_of_the_document_have_an_allowance_of_their_own() {
    let app = App::new();
    let worker = Worker::new(app.wake.clone(), app.trust.clone(), app.cookies.clone()).unwrap();
    // Sixteen mebibytes each, of which four fit.
    let picture = || crate::image::DecodedImage::still(Bitmap { width: 2048, height: 2048, pixels: vec![0xff123456; 2048 * 2048] });
    for node in 1..=4 { worker.keep(1, node, 1.0, picture()); }
    assert_eq!(worker.kept(), [1, 2, 3, 4]);
    worker.keep(1, 5, 1.0, picture());
    assert_eq!(worker.kept(), [2, 3, 4, 5]);
    // A new file of the same image takes the place of the old one.
    worker.keep(1, 3, 2.0, picture());
    assert_eq!(worker.kept(), [2, 4, 5, 3]);
    assert_eq!(worker.take_kept(1, 3).map(|kept| kept.density), Some(2.0));
    assert!(worker.take_kept(1, 3).is_none() && worker.take_kept(2, 4).is_none());
    worker.release_others(2);
    assert!(worker.kept().is_empty());
}

#[test]
fn an_image_outside_of_the_document_loads_beside_a_document_full_of_pictures() {
    let site = Site::new();
    let mut app = open(&site, "/fresh");
    wait(&mut app, |app| !app.is_loading());
    for node in 100_001..=100_004 {
        app.images.insert(node, Arc::new(Bitmap { width: 2048, height: 2048, pixels: vec![0xff123456; 2048 * 2048] }));
    }
    eval(&mut app, "var img=new Image(),seen='';img.onload=img.onerror=function(event){seen+=event.type+img.naturalWidth};img.src='/two.ppm';");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(!/^load[1-9]/.test(seen)||!img.complete)throw Error(seen);");
    assert_eq!(app.images.len(), 4);
}

#[test]
fn a_png_refused_for_its_size_leaves_its_request_the_page_and_earlier_images_usable() {
    let refusal = crate::image::decode_asset_checked(&oversized_png(), &|| Ok(())).unwrap_err();
    assert!(refusal.contains("dimension limit"), "{refusal}");
    let site = Site::new();
    let mut app = open(&site, "/start");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "img.src='/small.png';");
    wait(&mut app, |app| !app.is_loading());
    let earlier = app.images[&image(&app)].pixels.clone();
    assert!(!earlier.is_empty());
    eval(&mut app, "if(loads!==2||errors!==0||!img.naturalWidth)throw Error('first image');\
var width=img.naturalWidth,otherLoads=0,otherErrors=0,other=document.createElement('img');\
other.onload=function(){otherLoads++;};other.onerror=function(){otherErrors++;};\
document.body.appendChild(other);other.src='/over.png';");
    wait(&mut app, |app| !app.is_loading());
    assert!(site.requested("/over.png"));
    // The refused image fails once and is finished; the first one keeps its pixels and its events.
    eval(&mut app, "if(otherErrors!==1||otherLoads!==0||!other.complete||other.naturalWidth!==0)throw Error('refusal '+otherErrors+' '+otherLoads);\
if(loads!==2||errors!==0||windows!==1||!img.complete||img.naturalWidth!==width)throw Error('earlier image');");
    assert_eq!(app.images[&image(&app)].pixels, earlier);
    // The same element asks again and is answered, and so does the first.
    eval(&mut app, "other.src='/small.png';");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(otherLoads!==1||otherErrors!==1||other.naturalWidth!==width)throw Error('recovery');img.src='/two.ppm';");
    wait(&mut app, |app| !app.is_loading());
    eval(&mut app, "if(loads!==3||errors!==0||img.naturalHeight!==3)throw Error('later request');");
}
