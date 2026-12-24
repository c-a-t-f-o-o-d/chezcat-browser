//! Original actual App/network/state/pixel checks over owned loopback servers.
use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
struct Route {
    path: String,
    status: u16,
    headers: String,
    body: Vec<u8>,
    delay: Duration,
    headers_gate: Option<Arc<AtomicBool>>,
    body_gate: Option<(Arc<AtomicBool>, usize)>,
}
struct Site {
    base: String,
    routes: Arc<Mutex<Vec<Route>>>,
    seen: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Site {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let routes = Arc::new(Mutex::new(Vec::<Route>::new()));
        let served = routes.clone();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = seen.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let ending = stop.clone();
        let thread = std::thread::spawn(move || {
            while !ending.load(Ordering::Acquire) {
                let (mut stream, _) = match listener.accept() {
                    Ok(pair) => pair,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    Err(error) => panic!("owned App XHR listener: {error}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read_exact(&mut byte).is_err() {
                        break;
                    }
                    head.push(byte[0]);
                    assert!(head.len() < 65536);
                }
                let head = String::from_utf8(head).unwrap();
                let length = head
                    .lines()
                    .find_map(|line| {
                        line.split_once(':')
                            .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                            .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                assert!(length < 1024 * 1024);
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                recorded.lock().unwrap().push((head, body));
                let routes = served.lock().unwrap();
                let (status, headers, body, delay, headers_gate, body_gate) = routes
                    .iter()
                    .find(|route| route.path == path)
                    .map(|route| {
                        (
                            route.status,
                            route.headers.as_str(),
                            route.body.as_slice(),
                            route.delay,
                            route.headers_gate.as_deref(),
                            route.body_gate.as_ref().map(|(gate, split)| (gate.as_ref(), *split)),
                        )
                    })
                    .unwrap_or((404, "", b"Missing", Duration::ZERO, None, None));
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
                let wait = |gate: Option<&AtomicBool>| {
                    let Some(gate) = gate else { return true; };
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while !gate.load(Ordering::Acquire) && !ending.load(Ordering::Acquire) && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    gate.load(Ordering::Acquire)
                };
                if !wait(headers_gate) {
                    continue;
                }
                // A 204 response has no content and declares no length.
                let length=if status==204{String::new()}else{format!("Content-Length: {}\r\n",body.len())};
                let head=format!("HTTP/1.1 {status} Native\r\n{headers}{length}Connection: close\r\n\r\n");
                let _ = stream.write_all(head.as_bytes());
                let split = body_gate.map_or(0, |(_, split)| split);
                let _ = stream.write_all(&body[..split]);
                if !wait(body_gate.map(|(gate, _)| gate)) {
                    continue;
                }
                let _ = stream.write_all(&body[split..]);
            }
        });
        Self {
            base,
            routes,
            seen,
            stop,
            thread: Some(thread),
        }
    }
    fn put(&self, path: &str, status: u16, headers: &str, body: &[u8]) {
        self.routes.lock().unwrap().push(Route {
            path: path.into(),
            status,
            headers: headers.into(),
            body: body.to_vec(),
            delay: Duration::ZERO,
            headers_gate: None,
            body_gate: None,
        });
    }
    fn delayed(&self, path: &str, body: &[u8]) {
        self.routes.lock().unwrap().push(Route {
            path: path.into(),
            status: 200,
            headers: "Content-Type: text/plain\r\n".into(),
            body: body.to_vec(),
            delay: Duration::from_millis(70),
            headers_gate: None,
            body_gate: None,
        });
    }
    fn gate_body(&self, path: &str, headers: &str, body: &[u8], split: usize) -> Arc<AtomicBool> {
        assert!(split <= body.len());
        let gate = Arc::new(AtomicBool::new(false));
        self.routes.lock().unwrap().push(Route {
            path: path.into(),
            status: 200,
            headers: headers.into(),
            body: body.to_vec(),
            delay: Duration::ZERO,
            headers_gate: None,
            body_gate: Some((gate.clone(), split)),
        });
        gate
    }
    fn gate_headers(&self, path: &str, status: u16, headers: &str, body: &[u8]) -> Arc<AtomicBool> {
        let gate = Arc::new(AtomicBool::new(false));
        self.routes.lock().unwrap().push(Route {
            path: path.into(), status, headers: headers.into(), body: body.to_vec(),
            delay: Duration::ZERO, headers_gate: Some(gate.clone()), body_gate: None,
        });
        gate
    }
    fn page(&self, path: &str, script: &str, headers: &str) {
        let body=format!("<!doctype html><html><head></head><body><p id=out>original</p><script>{script}</script></body></html>");
        self.put(
            path,
            200,
            &format!("Content-Type: text/html;charset=utf-8\r\n{headers}"),
            body.as_bytes(),
        );
    }
    fn open(&self, app: &mut App, path: &str) {
        app.open_address(&format!("{}{path}", self.base));
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
    }
    fn count(&self, path: &str) -> usize {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(head, _)| head.split_whitespace().nth(1) == Some(path))
            .count()
    }
}
impl Drop for Site {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            if let Err(error) = thread.join() {
                if !std::thread::panicking() {
                    std::panic::resume_unwind(error);
                }
            }
        }
    }
}
fn until(app: &mut App, mut ready: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(4);
    while !ready(app) {
        app.poll_load();
        app.poll_page_timer();
        assert!(
            Instant::now() < deadline,
            "{}",
            app.scripting
                .as_ref()
                .map(|page| page.report())
                .unwrap_or_else(|| app.status.clone())
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn clean(app: &App) {
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        0,
        "{}",
        app.scripting.as_ref().unwrap().report()
    );
}
fn node(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len())
        .find(|&node| app.document.attr(node, "id") == Some(name))
        .unwrap()
}
#[test]
fn xhr_delivers_approved_final_headers_before_the_body_and_aborts_the_current_generation() {
    let site = Site::new();
    let script = r#"
var request=new XMLHttpRequest(), trace='';
request.onreadystatechange=function(event){
    trace+=request.readyState+';';
    if(request.readyState!==2)return;
    if(!event.isTrusted||request.status!==200||request.statusText!=='Native'||
       !request.responseURL.endsWith('/held-body')||request.getResponseHeader('X-Final')!=='ready'||
       request.getResponseHeader('X-Redirect')!==null||request.getResponseHeader('Set-Cookie')!==null||
       request.responseText!==''||document.cookie.indexOf('headcookie=ready')<0)throw 'wrong final snapshot';
    Promise.resolve().then(function(){
        request.abort();
        if(request.readyState!==0||request.status!==0||request.getResponseHeader('X-Final')!==null)
            throw 'abort retained the header snapshot';
        document.title='Aborted before response body';
    });
};
request.onabort=function(){trace+='abort;';};
request.onloadend=function(){trace+='end;';};
request.onload=function(){throw 'aborted body delivered';};
request.onerror=function(){throw 'unexpected error after abort';};
request.open('GET','/header-jump');request.send();
"#;
    site.page("/headers", script, "Content-Security-Policy: connect-src 'self'\r\n");
    site.put("/header-jump", 302, "Location: /held-body\r\nX-Redirect: hidden\r\n", b"");
    let gate = site.gate_body("/held-body", "Content-Type: text/plain\r\nX-Final: ready\r\nSet-Cookie: headcookie=ready; Path=/\r\n", b"retired body", 0);
    site.put("/after", 200, "Content-Type: text/plain\r\n", b"next request");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/headers");
    until(&mut app, |app| app.document.title == "Aborted before response body");
    assert!(!gate.swap(true, Ordering::AcqRel));
    let page = app.scripting.as_mut().unwrap();
    let outcome = page.console_eval(&mut app.document, &mut app.forms, r#"
        if(trace!=='1;2;4;abort;end;')throw trace;
        request.onreadystatechange=null;request.onabort=null;request.onloadend=null;
        request.onload=function(){
            if(request.responseText!=='next request')throw 'stale response crossed generations';
            document.title='Fresh request completed';
        };
        request.open('GET','/after');request.send();
    "#);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    until(&mut app, |app| app.document.title == "Fresh request completed");
    assert_eq!(site.count("/held-body"), 1);
    assert_eq!(site.count("/after"), 1);
    clean(&app);
}

#[test]
fn xhr_exposes_partial_text_and_progress_before_the_body_finishes() {
    let site = Site::new();
    site.page("/progress", r#"
var xhr = new XMLHttpRequest(), states = [], counts = [];
xhr.open('GET', '/split-text');
xhr.onreadystatechange = function() {
    states.push(xhr.readyState);
    if (xhr.readyState === 2) {
        if (xhr.responseText !== '') throw 'premature response';
        xhr.overrideMimeType('text/plain;charset=UTF-8');
    }
};
xhr.onprogress = function(event) {
    counts.push(event.loaded);
    if (!event.lengthComputable || event.total !== 6 || xhr.readyState !== 3 ||
        xhr.status !== 200 || xhr.response !== xhr.responseText) throw 'body progress metadata';
    if (event.loaded === 2) {
        if (xhr.responseText !== 'A\uFFFD') throw 'missing partial split-code-point text';
        document.title = 'Partial text visible';
    } else if (event.loaded !== 6 || xhr.responseText !== 'A\uD83D\uDE00B') {
        throw 'bad final progress text';
    }
};
xhr.onloadend = function() {
    if (xhr.readyState !== 4 || xhr.responseText !== 'A\uD83D\uDE00B' ||
        states.join(',') !== '2,3,3,4' || counts.join(',') !== '2,6') throw 'bad body event order';
    document.title = 'Complete text visible';
};
xhr.send();
"#, "");
    let gate = site.gate_body("/split-text", "Content-Type: text/plain;charset=windows-1252\r\n",
        "A😀B".as_bytes(), 2);
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/progress");
    until(&mut app, |app| app.document.title == "Partial text visible"
        || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
    assert_eq!(app.document.title, "Partial text visible");
    gate.store(true, Ordering::Release);
    until(&mut app, |app| app.document.title == "Complete text visible"
        || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
    clean(&app);
    assert_eq!(app.document.title, "Complete text visible");
}

#[test]
fn xhr_download_progress_microtask_can_abort_and_reuse_the_request() {
    let site = Site::new();
    site.page("/progress-reuse", r#"
var xhr = new XMLHttpRequest(), aborts = 0;
xhr.open('GET', '/old');
xhr.responseType = 'arraybuffer';
xhr.onload = function() { throw 'retired response completed'; };
xhr.onabort = function() { aborts++; };
xhr.onprogress = function(event) {
    if (xhr.readyState !== 3 || xhr.response !== null || event.loaded !== 3) throw 'bad partial bytes';
    Promise.resolve().then(function() {
        xhr.abort();
        xhr.open('GET', '/fresh');
        xhr.responseType = 'text';
        xhr.onprogress = null;
        xhr.onload = function() {
            if (aborts !== 1 || xhr.responseText !== 'fresh') throw 'stale response';
            document.title = 'Replacement received';
        };
        xhr.send();
        document.title = 'Retired from download progress';
    });
};
xhr.send();
"#, "");
    let gate = site.gate_body("/old", "Content-Type: application/octet-stream\r\n", b"old body", 3);
    site.put("/fresh", 200, "Content-Type: text/plain\r\n", b"fresh");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/progress-reuse");
    until(&mut app, |app| app.document.title == "Retired from download progress"
        || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
    assert_eq!(app.document.title, "Retired from download progress");
    gate.store(true, Ordering::Release);
    until(&mut app, |app| app.document.title == "Replacement received"
        || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
    clean(&app);
    assert_eq!(app.document.title, "Replacement received");
    assert_eq!(site.count("/fresh"), 1);
}

#[test]
fn xhr_actual_app_request_paints_real_response_and_preserves_editor_and_link_targets() {
    let site = Site::new();
    let html = r#"<!doctype html><html><head><style>
html,body{margin:0;background:white}#neighbor{position:absolute;left:20px;top:20px;width:200px;height:32px}#go{position:absolute;left:260px;top:20px;width:120px;height:32px}#out{position:absolute;left:20px;top:100px;width:300px;height:40px;margin:0;color:#123456;background:white;font-size:24px}#stable{display:block;position:absolute;left:20px;top:180px;width:100px;height:24px;background:#336699;color:white}
</style></head><body><input id=neighbor value=seed><button id=go>Request</button><p id=out>Fallback</p><a id=stable href=#destination>Go</a><div id=destination></div><script>
var xhr,states='';document.getElementById('go').onclick=function(e){if(!e.isTrusted)throw 'real activation';xhr=new XMLHttpRequest();xhr.onreadystatechange=function(e){if(!e.isTrusted||e.target!==xhr||this!==xhr)throw 'native ready';states+=xhr.readyState+';';if(xhr.readyState===2&&(xhr.status!==200||xhr.getResponseHeader('X-Original')!=='live'))throw 'real headers';if(xhr.readyState===3&&xhr.response!==xhr.responseText)throw 'live text response';};xhr.onload=function(e){if(!(e instanceof ProgressEvent)||!e.isTrusted||xhr.status!==200||xhr.statusText!=='Native'||xhr.responseURL.indexOf('/actual')<0||xhr.responseText!=='Actual network')throw 'real completion';document.getElementById('out').textContent=xhr.responseText;document.title='Native XHR painted';};xhr.open('GET','/jump');xhr.send();};
</script></body></html>"#;
    site.put(
        "/home",
        200,
        "Content-Type: text/html;charset=utf-8\r\nContent-Security-Policy: connect-src 'self'\r\n",
        html.as_bytes(),
    );
    site.put("/jump", 303, "Location: /actual\r\n", b"");
    site.put(
        "/actual",
        200,
        "Content-Type: text/plain;charset=utf-8\r\nX-Original: live\r\n",
        b"Actual network",
    );
    let mut app = App::new();
    app.resize(640, 480);
    app.set_javascript_enabled(true);
    site.open(&mut app, "/home");
    clean(&app);
    let neighbor = node(&app, "neighbor");
    app.forms
        .script_set_value(neighbor, "edited neighbor")
        .unwrap();
    {
        let editor = &mut app.forms.controls.get_mut(&neighbor).unwrap().value;
        editor.cursor = 5;
        editor.anchor = 2;
        editor.offset = 1;
    }
    let before = app.draw().pixels;
    let go = node(&app, "go");
    let rect = app
        .page
        .controls
        .iter()
        .find(|rect| rect.node == go)
        .unwrap();
    let (x, y) = (
        rect.x + rect.width / 2,
        app.content_top() + rect.y + rect.height / 2 - app.scroll,
    );
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    until(&mut app, |app| app.document.title == "Native XHR painted");
    clean(&app);
    let page = app.scripting.as_mut().unwrap();
    assert_eq!(
        page.console_eval(
            &mut app.document,
            &mut app.forms,
            "if(states!=='1;2;3;4;'||document.getElementById('out').textContent!=='Actual network')throw states;"
        )
        .errors,
        0,
        "{}",
        page.report()
    );
    let text: String = app
        .page
        .runs
        .iter()
        .filter(|run| run.x >= 20 && run.x < 320 && run.y >= 100 && run.y < 140)
        .map(|run| run.text.as_str())
        .collect();
    assert_eq!(text, "Actualnetwork");
    let first = app
        .page
        .runs
        .iter()
        .find(|run| run.text == "Actual")
        .unwrap();
    let second = app
        .page
        .runs
        .iter()
        .find(|run| run.text == "network")
        .unwrap();
    assert!(
        second.x > first.x + first.width(),
        "The rendered words retain their real space gap."
    );
    let after = app.draw();
    assert_ne!(before, after.pixels);
    let top = (app.content_top() + 100 - app.scroll) as usize;
    assert!((top..top + 40)
        .any(|y| after.pixels[y * after.width + 20..y * after.width + 320].contains(&0x123456)));
    let editor = &app.forms.controls[&neighbor].value;
    assert_eq!(
        (editor.text(), editor.cursor, editor.anchor, editor.offset),
        ("edited neighbor".into(), 5, 2, 1)
    );
    assert_eq!(app.page.link_node_at(70, 192), Some(node(&app, "stable")));
    assert_eq!(app.page.link_at(70, 192), Some("#destination"));
    assert_eq!(site.count("/jump"), 1);
    assert_eq!(site.count("/actual"), 1);
}
#[test]
fn xhr_actual_app_post_cookie_headers_progress_and_non_success_status_are_real() {
    let site = Site::new();
    site.page("/home",r#"
var r=new XMLHttpRequest(),uploaded=false;r.upload.onload=function(e){if(!e.isTrusted||!(e instanceof ProgressEvent)||e.loaded!==3||e.total!==3)throw 'upload bytes';uploaded=true;};r.onload=function(e){if(!uploaded||r.status!==418||r.statusText!=='Native'||r.responseText!=='{\"actual\":true}'||r.getResponseHeader('Set-Cookie')!==null||r.getAllResponseHeaders().indexOf('set-cookie')>=0||e.loaded!==15||e.total!==15)throw 'real POST result';document.title='Native POST complete';};r.open('POST','/post');r.withCredentials=true;r.setRequestHeader('X-Original','live');r.setRequestHeader('Cookie','script=forbidden');r.send(new Uint8Array([65,0,66]));
"#,"");
    site.put(
        "/post",
        418,
        "Content-Type: application/json\r\nSet-Cookie: server_http=real; Path=/; HttpOnly\r\n",
        b"{\"actual\":true}",
    );
    let mut app = App::new();
    app.set_javascript_enabled(true);
    let url = crate::url::parse(&format!("{}/home", site.base)).unwrap().0;
    app.cookies
        .set_http(&url, "browser_cookie=kept; Path=/; SameSite=Strict")
        .unwrap();
    site.open(&mut app, "/home");
    until(&mut app, |app| app.document.title == "Native POST complete");
    clean(&app);
    let seen = site.seen.lock().unwrap();
    let (head, body) = seen
        .iter()
        .find(|(head, _)| head.starts_with("POST /post"))
        .unwrap();
    assert_eq!(body, b"A\0B");
    assert!(head.contains("Cookie: browser_cookie=kept"));
    assert!(!head.contains("script=forbidden"));
    assert!(head.contains("X-Original: live"));
    drop(seen);
    assert!(app
        .cookies
        .request_header(&url, true, false)
        .contains("server_http=real"));
    assert!(!app.cookies.document(&url).contains("server_http="));
}
#[test]
fn xhr_actual_app_csp_denial_is_async_real_error_without_contact() {
    let site = Site::new();
    site.page("/home",r#"
var r=new XMLHttpRequest(),returned=false;r.onerror=function(e){if(!returned||!e.isTrusted||!(e instanceof ProgressEvent)||r.readyState!==4||r.status!==0||r.responseText!==''||r.responseURL!=='')throw 'native request failure';document.title='CSP request blocked';};r.open('GET','/never');r.send();returned=true;
"#,"Content-Security-Policy: connect-src 'none'\r\n");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/home");
    app.wait_for_script_timers(Duration::from_millis(500));
    assert_eq!(app.document.title, "CSP request blocked");
    clean(&app);
    assert_eq!(site.count("/never"), 0);
}
#[test]
fn xhr_actual_app_reopen_during_headers_cancels_old_delivery_and_loads_only_new_generation() {
    let site = Site::new();
    site.page("/home",r#"
var r=new XMLHttpRequest(),switched=false,loads=0;r.onreadystatechange=function(){if(r.readyState===2&&!switched){switched=true;r.open('GET','/second');r.send();}};r.onload=function(e){loads++;if(r.responseText!=='SECOND'||r.responseURL.indexOf('/second')<0||loads!==1)throw 'old generation delivered';document.title='Current generation only';};r.open('GET','/first');r.send();
"#,"");
    site.put("/first", 200, "Content-Type: text/plain\r\n", b"FIRST");
    site.put("/second", 200, "Content-Type: text/plain\r\n", b"SECOND");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/home");
    until(&mut app, |app| {
        app.document.title == "Current generation only"
    });
    clean(&app);
    assert_eq!(site.count("/first"), 1);
    assert_eq!(site.count("/second"), 1);
}
#[test]
fn xhr_actual_app_navigation_cancels_old_document_request_and_new_document_keeps_its_completion() {
    let site = Site::new();
    site.page("/old",r#"var r=new XMLHttpRequest();r.onload=function(){document.title='OLD escaped';};r.open('GET','/slow');r.send();"#,"");
    site.delayed("/slow", b"OLD");
    site.page("/new",r#"var r=new XMLHttpRequest();r.onload=function(){if(this.responseText!=='NEW')throw 'wrong document data';document.title='NEW native';};r.open('GET','/new-data');r.send();"#,"");
    site.put("/new-data", 200, "Content-Type: text/plain\r\n", b"NEW");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/old");
    until(&mut app, |_| site.count("/slow") == 1);
    site.open(&mut app, "/new");
    until(&mut app, |app| app.document.title == "NEW native");
    app.wait_for_script_timers(Duration::from_millis(100));
    assert_eq!(app.document.title, "NEW native");
    clean(&app);
    assert_eq!(site.count("/new-data"), 1);
}

#[test]
fn xhr_actual_app_timeout_is_not_success_and_head_never_enters_loading() {
    let site = Site::new();
    site.page("/timeout",r#"var r=new XMLHttpRequest();r.ontimeout=function(e){if(!e.isTrusted||r.readyState!==4||r.status!==0||r.responseText!=='')throw 'real timeout';document.title='Native timeout';};r.onload=function(){throw 'timeout fabricated success';};r.open('GET','/slow');r.timeout=1;r.send();"#,"");
    site.delayed("/slow", b"late");
    site.page("/head",r#"var r=new XMLHttpRequest(),states='';r.onreadystatechange=function(){states+=r.readyState+';';};r.onload=function(e){if(r.responseText!==''||r.status!==204||states!=='1;2;4;'||e.loaded!==0)throw 'real HEAD state';document.title='Native HEAD';};r.open('HEAD','/head-data');r.send('ignored');"#,"");
    site.put("/head-data", 204, "Content-Type: text/plain\r\n", b"");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/timeout");
    until(&mut app, |app| app.document.title == "Native timeout");
    clean(&app);
    site.open(&mut app, "/head");
    until(&mut app, |app| app.document.title == "Native HEAD");
    clean(&app);
}
#[test]
fn xhr_active_timeout_shortens_and_recovers_on_the_same_object() {
    let site = Site::new();
    let gate = site.gate_body("/held", "Content-Type: text/plain\r\n", b"late", 0);
    site.put("/fresh", 200, "Content-Type: text/plain\r\n", b"fresh after timeout");
    site.page("/short-timeout", r#"
var r=new XMLHttpRequest(), timeouts=0, ends=0, recovered=false;
r.onreadystatechange=function(){
    if(r.readyState===2 && !recovered) {
        Promise.resolve().then(function(){
            r.timeout=1;
            if(r.timeout!==1) throw 'timeout setter';
        });
    }
};
r.ontimeout=function(e){
    if(!e.isTrusted||r.readyState!==4||r.status!==0||r.responseText!==''||e.loaded!==0||e.total!==0)
        throw 'timeout completion';
    timeouts++;
};
r.onerror=function(){throw 'timeout became network error';};
r.onload=function(){
    if(!recovered||r.responseText!=='fresh after timeout') throw 'stale load';
    document.title='Native timeout recovered';
};
r.onloadend=function(){
    ends++;
    if(ends===1){
        if(timeouts!==1) throw 'first request did not time out';
        document.title='Native timeout shortened';
    }
};
r.open('GET','/held');
r.timeout=10000;
r.send();
"#, "");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/short-timeout");
    until(&mut app, |app| app.document.title == "Native timeout shortened");
    clean(&app);
    gate.store(true, Ordering::Release);
    let page = app.scripting.as_mut().unwrap();
    assert_eq!(page.console_eval(
        &mut app.document, &mut app.forms,
        "recovered=true;r.open('GET','/fresh');r.timeout=0;r.send();",
    ).errors, 0, "{}", page.report());
    until(&mut app, |app| app.document.title == "Native timeout recovered");
    clean(&app);
    assert_eq!(site.count("/held"), 1);
    assert_eq!(site.count("/fresh"), 1);
}

#[test]
fn xhr_active_timeout_extends_or_clears_before_the_old_deadline() {
    for replacement in [6000, 0] {
        let site = Site::new();
        let gate = site.gate_body("/held", "Content-Type: text/plain\r\n", b"complete after original deadline", 0);
        site.page("/timeout-change", &format!(r#"
var r=new XMLHttpRequest();
r.onreadystatechange=function(){{
    if(r.readyState===2){{
        r.timeout={replacement};
        if(r.timeout!=={replacement}) throw 'timeout setter';
        document.title='Native timeout updated';
    }}
}};
r.ontimeout=function(){{throw 'old timeout fired';}};
r.onerror=function(){{throw 'unexpected network error';}};
r.onload=function(){{
    if(r.readyState!==4||r.status!==200||r.responseText!=='complete after original deadline')
        throw 'incomplete body';
    document.title='Native reply after update';
}};
r.open('GET','/held');r.timeout=1200;r.send();
"#), "");
        let mut app = App::new();
        app.set_javascript_enabled(true);
        site.open(&mut app, "/timeout-change");
        until(&mut app, |app| app.document.title == "Native timeout updated");
        app.wait_for_script_timers(Duration::from_millis(1400));
        clean(&app);
        assert_eq!(app.document.title, "Native timeout updated");
        gate.store(true, Ordering::Release);
        until(&mut app, |app| app.document.title == "Native reply after update");
        clean(&app);
        assert_eq!(site.count("/held"), 1);
    }
}

#[test]
fn xhr_actual_app_mime_override_before_open_decodes_native_bytes() {
    let site = Site::new();
    site.page("/home",r#"var r=new XMLHttpRequest();r.overrideMimeType('text/plain; charset="windows-1252"');r.open('GET','/text');r.onload=function(){if(r.responseText!=='A\u20ac')throw 'real charset override';document.getElementById('out').textContent=r.responseText;document.title='Native charset';};r.send();"#,"");
    site.put(
        "/text",
        200,
        "Content-Type: text/plain;charset=utf-8\r\n",
        &[b'A', 0x80],
    );
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/home");
    until(&mut app, |app| app.document.title == "Native charset");
    clean(&app);
}

#[test]
fn xhr_final_valid_response_mime_controls_text_charset_and_document_type() {
    let site = Site::new();
    site.put("/mime-charset", 200,
        "Content-Type: text/plain;charset=windows-1252\r\nContent-Type: text/plain;charset=utf-8\r\n",
        b"caf\xc3\xa9");
    site.put("/mime-final-plain", 200,
        "Content-Type: text/html;charset=utf-8\r\nContent-Type: text/plain;charset=utf-8\r\n",
        b"<title>Should not parse</title>");
    site.put("/mime-final-html", 200,
        "Content-Type: text/plain;charset=utf-8\r\nContent-Type: text/html;charset=utf-8\r\n",
        b"<title>Selected HTML</title>");
    site.page("/mime-home", r#"
        var text = new XMLHttpRequest();
        text.open('GET', '/mime-charset'); text.responseType = 'text';
        text.onload = function() {
            if (text.responseText !== 'caf\u00e9') throw 'first charset selected';
            var plain = new XMLHttpRequest();
            plain.open('GET', '/mime-final-plain'); plain.responseType = 'document';
            plain.onload = function() {
                if (plain.response !== null || plain.responseXML !== null) throw 'first HTML selected';
                var html = new XMLHttpRequest();
                html.open('GET', '/mime-final-html'); html.responseType = 'document';
                html.onload = function() {
                    if (!(html.response instanceof Document) || html.response.title !== 'Selected HTML') throw 'final HTML refused';
                    document.title = 'Final XHR MIME applied';
                };
                html.send();
            };
            plain.send();
        };
        text.send();
    "#, "Content-Security-Policy: connect-src 'self'\r\n");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/mime-home");
    until(&mut app, |app| app.document.title == "Final XHR MIME applied"
        || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
    clean(&app);
    assert_eq!(app.document.title, "Final XHR MIME applied");
    for path in ["/mime-charset", "/mime-final-plain", "/mime-final-html"] {
        assert_eq!(site.count(path), 1);
    }
}

#[test]
fn xhr_actual_app_charset_selection_fallback_replacement_and_bom_use_network_bytes() {
    let site = Site::new();
    // These requests explicitly use responseType text; default XML sniffing is separate.
    let cases: &[(&str, Option<&str>, &[u8], &str)] = &[
        ("text/plain;charset=windows-1252", None, &[65, 0x80], r#"'A\u20ac'"#),
        ("text/plain;charset=windows-1252", Some("text/plain"), &[65, 0x80], r#"'A\u20ac'"#),
        ("text/plain;charset=windows-1252", Some("text/plain;charset=unknown"), &[0xc3, 0xa9], r#"'\u00e9'"#),
        ("text/plain;charset=windows-1252", Some("text/plain;charset=\"\""), &[0xc3, 0xa9], r#"'\u00e9'"#),
        ("text/plain;charset=windows-1252", Some("text/plain;charset=replacement"), b"no source text", r#"'\ufffd'"#),
        ("text/plain;charset=unknown", None, &[0x80, 65], r#"'\ufffdA'"#),
        ("text/plain;charset=replacement", None, b"no source text", r#"'\ufffd'"#),
        ("text/plain;charset=iso-2022-cn", None, &[0xef, 0xbb, 0xbf, 0xc3, 0xa9], r#"'\u00e9'"#),
        ("text/plain;charset=iso-2022-kr", None, &[0xff, 0xfe, 65, 0], "'A'"),
        ("text/plain;charset=hz-gb-2312", None, &[0xfe, 0xff, 0, 65], "'A'"),
        ("text/plain;charset=replacement", None, b"", "''"),
        ("text/plain;charset=utf-8", Some("text/plain;charset=\" \tSHIFT_JIS \""), &[0x82, 0xa0], r#"'\u3042'"#),
        ("application/xml;charset=unknown", None, &[0xc3, 0xa9], r#"'\u00e9'"#),
    ];
    let mut app = App::new();
    app.set_javascript_enabled(true);
    for (index, &(content_type, override_mime, bytes, expected_source)) in cases.iter().enumerate() {
        let path = format!("/charset-{index}");
        let home = format!("/charset-home-{index}");
        let title = format!("Native charset matrix {index}");
        let override_source = override_mime
            .map(|mime| format!("r.overrideMimeType({mime:?});"))
            .unwrap_or_default();
        let states = if bytes.is_empty() { "1;2;4;" } else { "1;2;3;4;" };
        let script = format!(r#"
var r=new XMLHttpRequest(),states='',loads=0,errors=0;
r.onreadystatechange=function(e){{if(!e.isTrusted||e.target!==r)throw 'real charset state';states+=r.readyState+';';}};
r.onload=function(e){{if(!e.isTrusted||!(e instanceof ProgressEvent)||e.target!==r||r.readyState!==4||r.status!==200||r.statusText!=='Native'||r.responseText!=={expected_source}||r.response!==r.responseText||r.responseURL.indexOf({path:?})<0)throw 'real charset text';if(r.getResponseHeader('Content-Type')!=={content_type:?}||e.loaded!=={length}||e.total!=={length}||e.lengthComputable!=={computable})throw 'real charset headers and bytes';loads++;document.getElementById('out').textContent=r.responseText;}};
r.onerror=function(){{errors++;}};
r.onloadend=function(e){{if(!e.isTrusted||loads!==1||errors!==0||states!=={states:?}||e.loaded!=={length})throw 'real charset terminal events';document.title={title:?};}};
r.open('GET',{path:?});r.responseType='text';{override_source}r.send();
"#, length=bytes.len(), computable=!bytes.is_empty());
        site.put(&path, 200, &format!("Content-Type: {content_type}\r\n"), bytes);
        site.page(&home, &script, "Content-Security-Policy: connect-src 'self'\r\n");
        site.open(&mut app, &home);
        until(&mut app, |app| app.document.title == title || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
        clean(&app);
        assert_eq!(app.document.title, title, "{content_type}, {override_mime:?}");
        let page = app.scripting.as_mut().unwrap();
        assert_eq!(page.console_eval(&mut app.document, &mut app.forms, &format!(
            "if(document.getElementById('out').textContent!=={expected_source}||loads!==1||errors!==0)throw 'charset actual document consumer';"
        )).errors, 0, "{}", page.report());
        assert_eq!(page.native_request_pending_count(), 0);
        assert_eq!(site.count(&path), 1);
    }
}

#[test]
fn xhr_xml_default_actual_app_decodes_declaration_and_paints_text() {
    let site = Site::new();
    let bytes = b"<?xml version='1.0' encoding='Shift_JIS'?><r>\x82\xa0</r>";
    site.put("/xml-text", 200, "Content-Type: application/xml\r\n", bytes);
    let html=r#"<!doctype html><style>html,body{margin:0;background:white}#out{position:absolute;left:20px;top:100px;width:300px;height:40px;margin:0;color:#123456;font-size:24px}#neighbor{position:absolute;left:20px;top:20px;width:200px;height:32px}#stable{position:absolute;left:20px;top:180px;width:100px;height:24px}</style><body><input id=neighbor value=seed><p id=out>waiting</p><a id=stable href=#destination>Go</a><div id=destination></div><script>
var r=new XMLHttpRequest(),loads=0;
r.onload=function(e){if(!e.isTrusted||e.loaded!==51||r.responseText!=="<?xml version='1.0' encoding='Shift_JIS'?><r>\u3042</r>"||r.response!==r.responseText||r.status!==200)throw 'XML network response';loads++;document.getElementById('out').textContent='XML '+r.responseText.slice(-5,-4);document.title='XML default decoded';};
r.open('GET','/xml-text');r.send();
</script></body>"#;
    site.put("/xml-home",200,"Content-Type: text/html;charset=utf-8\r\nContent-Security-Policy: connect-src 'self'\r\n",html.as_bytes());
    assert_eq!(bytes.len(), 51);
    let mut app=App::new(); app.resize(640,480); app.set_javascript_enabled(true);
    site.open(&mut app,"/xml-home");
    let neighbor=node(&app,"neighbor");
    app.forms.script_set_value(neighbor,"edited neighbor").unwrap();
    { let editor=&mut app.forms.controls.get_mut(&neighbor).unwrap().value;editor.cursor=5;editor.anchor=2;editor.offset=1; }
    let before=app.draw().pixels;
    until(&mut app, |app| app.document.title=="XML default decoded" || app.scripting.as_ref().is_some_and(|page| page.error_count()!=0));
    clean(&app); assert_eq!(app.document.title,"XML default decoded");
    let page=app.scripting.as_mut().unwrap();
    assert_eq!(page.console_eval(&mut app.document,&mut app.forms,"if(document.getElementById('out').textContent!=='XML \\u3042'||loads!==1)throw 'XML painted consumer';").errors,0);
    assert!(app.page.runs.iter().any(|run|run.text.contains('あ')));
    let after=app.draw();assert_ne!(before,after.pixels);
    let top=(app.content_top()+100-app.scroll) as usize;
    assert!((top..top+40).any(|y|after.pixels[y*after.width+20..y*after.width+320].contains(&0x123456)));
    let editor=&app.forms.controls[&neighbor].value;
    assert_eq!((editor.text(),editor.cursor,editor.anchor,editor.offset),("edited neighbor".into(),5,2,1));
    assert_eq!(app.page.link_node_at(70,192),Some(node(&app,"stable")));
    assert_eq!(app.page.link_at(70,192),Some("#destination"));
    assert_eq!(site.count("/xml-text"),1);
}

#[test]
fn xhr_actual_app_charset_replacement_response_paints_and_preserves_editor_and_link_targets() {
    let site = Site::new();
    let bytes = b"<script>source must not appear</script>";
    let html = r#"<!doctype html><html><head><style>
html,body{margin:0;background:white}#neighbor{position:absolute;left:20px;top:20px;width:200px;height:32px}#go{position:absolute;left:260px;top:20px;width:120px;height:32px}#out{position:absolute;left:20px;top:100px;width:300px;height:40px;margin:0;color:#123456;background:white;font-size:24px}#stable{display:block;position:absolute;left:20px;top:180px;width:100px;height:24px;background:#336699;color:white}
</style></head><body><input id=neighbor value=seed><button id=go>Request</button><p id=out>Fallback</p><a id=stable href=#destination>Go</a><div id=destination></div><script>
var xhr,states='',loads=0,errors=0,loaded=-1,total=-1;
document.getElementById('go').onclick=function(e){if(!e.isTrusted)throw 'real charset activation';xhr=new XMLHttpRequest();xhr.onreadystatechange=function(e){if(!e.isTrusted||e.target!==xhr)throw 'real replacement state';states+=xhr.readyState+';';};xhr.onload=function(e){if(!e.isTrusted||!(e instanceof ProgressEvent)||xhr.status!==200||xhr.statusText!=='Native'||xhr.responseText!=='\ufffd'||xhr.response!==xhr.responseText)throw 'real replacement result';loads++;loaded=e.loaded;total=e.total;document.getElementById('out').textContent='Decoded '+xhr.responseText;};xhr.onerror=function(){errors++;};xhr.onloadend=function(e){if(!e.isTrusted||loads!==1||errors!==0||states!=='1;2;3;4;')throw 'real replacement completion';document.title='Native replacement painted';};xhr.open('GET','/replacement');xhr.responseType='text';xhr.send();};
</script></body></html>"#;
    site.put(
        "/replacement-home",
        200,
        "Content-Type: text/html;charset=utf-8\r\nContent-Security-Policy: connect-src 'self'\r\n",
        html.as_bytes(),
    );
    site.put(
        "/replacement",
        200,
        "Content-Type: text/plain;charset=iso-2022-cn-ext\r\n",
        bytes,
    );
    let mut app = App::new();
    app.resize(640, 480);
    app.set_javascript_enabled(true);
    site.open(&mut app, "/replacement-home");
    clean(&app);
    let neighbor = node(&app, "neighbor");
    app.forms.script_set_value(neighbor, "edited neighbor").unwrap();
    {
        let editor = &mut app.forms.controls.get_mut(&neighbor).unwrap().value;
        editor.cursor = 5;
        editor.anchor = 2;
        editor.offset = 1;
    }
    let before = app.draw().pixels;
    let go = node(&app, "go");
    let rect = app.page.controls.iter().find(|rect| rect.node == go).unwrap();
    let (x, y) = (
        rect.x + rect.width / 2,
        app.content_top() + rect.y + rect.height / 2 - app.scroll,
    );
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    until(&mut app, |app| app.document.title == "Native replacement painted" || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
    clean(&app);
    assert_eq!(app.document.title, "Native replacement painted");
    let page = app.scripting.as_mut().unwrap();
    assert_eq!(page.console_eval(&mut app.document, &mut app.forms, &format!(
        "if(document.getElementById('out').textContent!=='Decoded \\ufffd'||loads!==1||errors!==0||loaded!=={length}||total!=={length})throw 'replacement painted actual bytes';",
        length=bytes.len(),
    )).errors, 0, "{}", page.report());
    let text: String = app.page.runs.iter()
        .filter(|run| run.x >= 20 && run.x < 320 && run.y >= 100 && run.y < 140)
        .map(|run| run.text.as_str())
        .collect();
    assert_eq!(text, "Decoded\u{fffd}");
    let after = app.draw();
    assert_ne!(before, after.pixels);
    let top = (app.content_top() + 100 - app.scroll) as usize;
    assert!((top..top + 40)
        .any(|y| after.pixels[y * after.width + 20..y * after.width + 320].contains(&0x123456)));
    let editor = &app.forms.controls[&neighbor].value;
    assert_eq!(
        (editor.text(), editor.cursor, editor.anchor, editor.offset),
        ("edited neighbor".into(), 5, 2, 1)
    );
    assert_eq!(app.page.link_node_at(70, 192), Some(node(&app, "stable")));
    assert_eq!(app.page.link_at(70, 192), Some("#destination"));
    assert_eq!(site.count("/replacement"), 1);
}

#[test]
fn xhr_actual_app_done_callback_resend_keeps_new_upload_and_terminal_events() {
    let site = Site::new();
    site.page("/home",r#"
var r=new XMLHttpRequest(),second=false,uploads=0,loads=0;
r.upload.onload=function(e){if(e.loaded!==3||e.total!==3)throw 'upload byte count';uploads++;};
r.onreadystatechange=function(){if(r.readyState===4&&!second){second=true;r.open('POST','/second');r.send('NEW');}};
r.onload=function(){loads++;if(r.responseText!=='SECOND'||uploads!==1||loads!==1)throw 'new generation upload lost';document.title='Resent upload complete';};
r.open('GET','/first');r.send();
"#,"");
    site.put("/first", 200, "Content-Type: text/plain\r\n", b"FIRST");
    site.put("/second", 200, "Content-Type: text/plain\r\n", b"SECOND");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/home");
    until(&mut app, |app| {
        app.document.title == "Resent upload complete"
    });
    clean(&app);
    assert_eq!(site.count("/second"), 1);
    assert!(site
        .seen
        .lock()
        .unwrap()
        .iter()
        .any(|(head, body)| head.starts_with("POST /second ") && body == b"NEW"));
}

#[test]
fn fetch_headers_actual_app_shared_xhr_boundary_preserves_transport_and_cookie_guards() {
    let site=Site::new();
    site.page("/headers-home",r#"
var h=new Headers([['X-Original','one'],['x-original','two'],['Content-Type','application/json'],['Cookie','author=forbidden'],['Host','forbidden.test']]);
var r=new XMLHttpRequest();r.onload=function(){if(r.status!==201||r.responseText!=='header-response'||r.getResponseHeader('Set-Cookie')!==null)throw 'real filtered response';document.getElementById('out').textContent=r.responseText;document.title='Headers transport complete';};
r.open('POST','/headers-post');h.forEach(function(value,name){r.setRequestHeader(name,value);});r.send('{"real":true}');
"#,"");
    site.put("/headers-post",201,"Content-Type: text/plain\r\nSet-Cookie: private_http=server; Path=/; HttpOnly\r\n",b"header-response");
    let mut app=App::new();app.set_javascript_enabled(true);
    let url=crate::url::parse(&format!("{}/headers-home",site.base)).unwrap().0;
    app.cookies.set_http(&url,"browser_cookie=kept; Path=/; SameSite=Strict").unwrap();
    site.open(&mut app,"/headers-home");until(&mut app,|app|app.document.title=="Headers transport complete");clean(&app);
    let seen=site.seen.lock().unwrap();let (head,body)=seen.iter().find(|(head,_)|head.starts_with("POST /headers-post")).unwrap();let lower=head.to_ascii_lowercase();
    assert_eq!(body,b"{\"real\":true}");assert!(lower.contains("x-original: one, two"));assert!(lower.contains("content-type: application/json"));assert!(lower.contains("cookie: browser_cookie=kept"));assert!(!lower.contains("author=forbidden")&&!lower.contains("forbidden.test"));drop(seen);
    assert!(app.page.runs.iter().any(|run|run.text=="header-response"));
    assert!(!app.cookies.document(&url).contains("private_http"));
}

#[test]
fn fetch_response_actual_app_consumes_real_xhr_json_in_queued_native_body_promise() {
    let site=Site::new();site.page("/response-home",r#"
var out=document.getElementById('out');out.style.cssText='position:absolute;left:10px;top:10px;width:200px;height:30px;color:#123456';var neighbor=document.createElement('input');neighbor.id='body-neighbor';neighbor.value='seed';neighbor.style.cssText='position:absolute;left:10px;top:50px;width:180px;height:30px';document.body.appendChild(neighbor);var stable=document.createElement('a');stable.id='body-stable';stable.href='#destination';stable.style.cssText='position:absolute;display:block;left:10px;top:100px;width:100px;height:24px;background-color:#2040e0';document.body.appendChild(stable);var request=new XMLHttpRequest();request.onload=function(){var response=new Response(request.responseText,{status:request.status,headers:{'Content-Type':request.getResponseHeader('Content-Type')}}),copy=response.clone();if(response.headers.get('content-type')!=='application/json'||response.bodyUsed||copy.bodyUsed)throw 'real response before consumption';var promise=response.json();if(!response.bodyUsed||copy.bodyUsed)throw 'independent native use';promise.then(function(data){if(data.actual!==true)throw 'real response JSON';document.getElementById('out').textContent=data.title;document.title='Response body complete';});};request.open('GET','/response-json');request.send();
"#,"");
    site.put("/response-json",200,"Content-Type: application/json\r\n",b"{\"actual\":true,\"title\":\"NativeBody\"}");
    site.routes.lock().unwrap().iter_mut().find(|route|route.path=="/response-json").unwrap().delay=Duration::from_millis(100);
    let mut app=App::new();app.set_javascript_enabled(true);site.open(&mut app,"/response-home");
    let neighbor=node(&app,"body-neighbor");let stable=node(&app,"body-stable");let r=app.page.controls.iter().find(|r|r.node==neighbor).unwrap();let(x,y)=(r.x+10,app.content_top()+r.y+10-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);app.paste("edited");
    let v=&app.forms.controls[&neighbor].value;let editor=(v.text(),v.cursor,v.anchor,v.offset);
    until(&mut app,|app|app.document.title=="Response body complete");clean(&app);
    assert_eq!(site.count("/response-json"),1);assert!(app.page.runs.iter().any(|run|run.text=="NativeBody"));
    let v=&app.forms.controls[&neighbor].value;assert_eq!((v.text(),v.cursor,v.anchor,v.offset),editor);
    assert_eq!(app.page.link_node_at(25,110),Some(stable));let canvas=app.draw();let top=(app.content_top()+10-app.scroll) as usize;
    assert!((top..top+30).any(|y|canvas.pixels[y*canvas.width+10..y*canvas.width+210].contains(&0x123456)));
    assert_eq!(canvas.pixels[(app.content_top()+110-app.scroll) as usize*canvas.width+25]&0xffffff,0x2040e0);
    let y=app.content_top()+110-app.scroll;app.pointer_down(25,y,false);app.pointer_up(25,y);assert_eq!(app.location.fragment.as_deref(), Some("destination"));
}

#[test]
fn xhr_headers_decoding_actual_app_callback_selects_text_and_native_paint() {
    let site = Site::new();
    let bytes = b"<?xml version='1.0' encoding='Shift_JIS'?><r>\x82\xa0</r>";
    site.put("/xml-text", 200, "Content-Type: text/plain;charset=utf-8\r\n", bytes);
    let html=r#"<!doctype html><style>html,body{margin:0;background:white}#out{position:absolute;left:20px;top:100px;width:300px;height:40px;margin:0;color:#123456;font-size:24px}#neighbor{position:absolute;left:20px;top:20px;width:200px;height:32px}#stable{position:absolute;left:20px;top:180px;width:100px;height:24px}</style><body><input id=neighbor value=seed><p id=out>waiting</p><a id=stable href=#destination>Go</a><div id=destination></div><script>
var r=new XMLHttpRequest(),loads=0;
r.onload=function(e){if(!e.isTrusted||e.loaded!==51||r.responseText!=="<?xml version='1.0' encoding='Shift_JIS'?><r>\u3042</r>"||r.response!==r.responseText||r.status!==200)throw 'XML network response';loads++;document.getElementById('out').textContent='XML '+r.responseText.slice(-5,-4);document.title='XML default decoded';};
r.onreadystatechange=function(){if(r.readyState===2){if(r.responseText!==''||r.getResponseHeader('Content-Type')!=='text/plain;charset=utf-8')throw 'headers before body';r.overrideMimeType('text/plain;charset=Shift_JIS');}};r.open('GET','/xml-text');r.send();
</script></body>"#;
    site.put("/xml-home",200,"Content-Type: text/html;charset=utf-8\r\nContent-Security-Policy: connect-src 'self'\r\n",html.as_bytes());
    assert_eq!(bytes.len(), 51);
    let mut app=App::new(); app.resize(640,480); app.set_javascript_enabled(true);
    site.open(&mut app,"/xml-home");
    let neighbor=node(&app,"neighbor");
    app.forms.script_set_value(neighbor,"edited neighbor").unwrap();
    { let editor=&mut app.forms.controls.get_mut(&neighbor).unwrap().value;editor.cursor=5;editor.anchor=2;editor.offset=1; }
    let before=app.draw().pixels;
    until(&mut app, |app| app.document.title=="XML default decoded" || app.scripting.as_ref().is_some_and(|page| page.error_count()!=0));
    clean(&app); assert_eq!(app.document.title,"XML default decoded");
    let page=app.scripting.as_mut().unwrap();
    assert_eq!(page.console_eval(&mut app.document,&mut app.forms,"if(document.getElementById('out').textContent!=='XML \\u3042'||loads!==1)throw 'XML painted consumer';").errors,0);
    assert!(app.page.runs.iter().any(|run|run.text.contains('あ')));
    let after=app.draw();assert_ne!(before,after.pixels);
    let top=(app.content_top()+100-app.scroll) as usize;
    assert!((top..top+40).any(|y|after.pixels[y*after.width+20..y*after.width+320].contains(&0x123456)));
    let editor=&app.forms.controls[&neighbor].value;
    assert_eq!((editor.text(),editor.cursor,editor.anchor,editor.offset),("edited neighbor".into(),5,2,1));
    assert_eq!(app.page.link_node_at(70,192),Some(node(&app,"stable")));
    assert_eq!(app.page.link_at(70,192),Some("#destination"));
    assert_eq!(site.count("/xml-text"),1);
}

#[test]
fn xhr_actual_app_json_and_binary_data_drive_visible_page_from_pointer_activation() {
    let site=Site::new();
    let html=r#"<!doctype html><style>
html,body{margin:0;background:white}#go{position:absolute;left:20px;top:20px;width:140px;height:32px}#out{position:absolute;left:20px;top:100px;width:400px;height:40px;color:#123456;font-size:24px;margin:0}
</style><body><button id=go>Load data</button><p id=out>Waiting</p><script>
var info,binary,loaded=0;document.getElementById('go').onclick=function(e){
if(!e.isTrusted)throw 'real data activation';info=new XMLHttpRequest();info.open('GET','/information');info.responseType='json';info.overrideMimeType('text/plain;charset=utf-16le');
info.onload=function(){if(info.status!==404||info.response.title!=='Loaded'||info.getResponseHeader('Set-Cookie')!==null)throw 'HTTP data/error status';var data=info.response;if(info.response!==data)throw 'JSON identity';loaded++;binary=new XMLHttpRequest();binary.open('GET','/redirect-bytes');binary.responseType='arraybuffer';binary.onload=function(e){var bytes=new Uint8Array(binary.response);if(binary.response.byteLength!==4||Array.from(bytes).join(',')!=='0,255,128,65'||e.loaded!==4||binary.responseURL.indexOf('/bytes')<0)throw 'real downloaded bytes';loaded++;document.getElementById('out').textContent=data.title+' '+bytes.length+' bytes';document.title='Typed data painted';};binary.send();};info.send();};
</script>"#;
    site.put("/home",200,"Content-Type: text/html;charset=utf-8\r\nContent-Security-Policy: connect-src 'self'\r\n",html.as_bytes());
    site.put("/information",404,"Content-Type: application/json;charset=windows-1252\r\nSet-Cookie: retained=private; HttpOnly; Path=/\r\n",b"{\"title\":\"Loaded\"}");
    site.put("/redirect-bytes",302,"Location: /bytes\r\n",b"");
    site.put("/bytes",200,"Content-Type: application/octet-stream\r\n",&[0,255,128,65]);
    let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);
    site.open(&mut app,"/home");clean(&app);
    let before=app.draw().pixels;
    let go=node(&app,"go");
    let rect=app.page.controls.iter().find(|rect|rect.node==go).unwrap();
    let (x,y)=(rect.x+rect.width/2,app.content_top()+rect.y+rect.height/2-app.scroll);
    app.pointer_down(x,y,false);app.pointer_up(x,y);
    until(&mut app,|app|app.document.title=="Typed data painted"||app.scripting.as_ref().is_some_and(|page|page.error_count()!=0));
    clean(&app);assert_eq!(app.document.title,"Typed data painted");
    let page=app.scripting.as_mut().unwrap();
    assert_eq!(page.console_eval(&mut app.document,&mut app.forms,"if(loaded!==2||document.getElementById('out').textContent!=='Loaded 4 bytes')throw 'real data consumer';").errors,0,"{}",page.report());
    let text:String=app.page.runs.iter().filter(|run|run.x>=20&&run.x<420&&run.y>=100&&run.y<140).map(|run|run.text.as_str()).collect();
    assert_eq!(text,"Loaded4bytes");
    let after=app.draw();assert_ne!(before,after.pixels);
    let top=(app.content_top()+100-app.scroll) as usize;
    assert!((top..top+40).any(|y|after.pixels[y*after.width+20..y*after.width+420].contains(&0x123456)));
    for path in ["/information","/redirect-bytes","/bytes"]{assert_eq!(site.count(path),1);}
}

#[test]
fn xhr_actual_app_typed_responses_keep_csp_cors_and_filtered_header_authority() {
    let site=Site::new();let foreign=Site::new();
    site.page("/blocked",r#"var r=new XMLHttpRequest();r.open('GET','/never');r.responseType='json';r.onerror=function(){if(r.response!==null||r.status!==0)throw 'blocked response escaped';document.title='Typed CSP denied';};r.onload=function(){throw 'CSP bypass';};r.send();"#,"Content-Security-Policy: connect-src 'none'\r\n");
    foreign.put("/private",200,"Content-Type: application/json\r\n",b"{\"secret\":true}");
    foreign.put("/allowed",200,"Access-Control-Allow-Origin: *\r\nAccess-Control-Expose-Headers: X-Allowed\r\nContent-Type: application/octet-stream\r\nSet-Cookie: hidden=secret; Path=/\r\nX-Private: secret\r\nX-Allowed: visible\r\n",&[9,128,255]);
    site.page("/denied-cors",&format!(r#"var r=new XMLHttpRequest();r.open('GET','{}/private');r.responseType='json';r.onreadystatechange=function(){{if(r.readyState===2)throw 'denied CORS headers escaped';}};r.onerror=function(){{if(r.response!==null||r.status!==0||r.getAllResponseHeaders()!=='')throw 'CORS data leak';document.title='Typed CORS denied';}};r.onload=function(){{throw 'CORS bypass';}};r.send();"#,foreign.base),"");
    site.page("/allowed-cors",&format!(r#"var r=new XMLHttpRequest(),heads=0;r.open('GET','{}/allowed');r.responseType='arraybuffer';r.onreadystatechange=function(){{if(r.readyState===2){{heads++;if(r.status!==200||r.response!==null||r.getResponseHeader('X-Allowed')!=='visible'||r.getResponseHeader('Set-Cookie')!==null||r.getResponseHeader('X-Private')!==null)throw 'CORS early response filtering';}}}};r.onload=function(){{if(heads!==1||r.status!==200||Array.from(new Uint8Array(r.response)).join(',')!=='9,128,255'||r.getResponseHeader('Set-Cookie')!==null||r.getResponseHeader('X-Private')!==null)throw 'CORS response filtering';document.title='Typed CORS permitted';}};r.send();"#,foreign.base),"");
    let mut app=App::new();app.set_javascript_enabled(true);
    for (path,title) in [("/blocked","Typed CSP denied"),("/denied-cors","Typed CORS denied"),("/allowed-cors","Typed CORS permitted")] {
        site.open(&mut app,path);
        until(&mut app,|app|app.document.title==title||app.scripting.as_ref().is_some_and(|page|page.error_count()!=0));
        clean(&app);assert_eq!(app.document.title,title);
    }
    assert_eq!(site.count("/never"),0);assert_eq!(foreign.count("/private"),1);assert_eq!(foreign.count("/allowed"),1);
}

#[test]
fn xhr_delivers_native_upload_end_before_headers_and_only_once_across_redirect() {
    let site = Site::new();
    let gate = site.gate_headers("/upload-held", 307, "Location: /upload-final\r\n", b"");
    site.put("/upload-final", 200, "Content-Type: text/plain\r\n", b"done");
    site.page("/watch-upload", r#"
        var r = new XMLHttpRequest(), events = '';
        r.open('POST', '/upload-held');
        function didUpload(e) {
            if (!(e instanceof ProgressEvent) || !e.isTrusted || e.target !== r.upload ||
                !e.lengthComputable || e.loaded !== 7 || e.total !== 7 ||
                r.readyState !== 1 || r.status !== 0) throw 'upload metadata or ordering';
            events += e.type + ';';
            if (e.type === 'loadend') {
                if (events !== 'progress;load;loadend;') throw 'upload order';
                document.title = 'Upload before headers';
            }
        }
        r.upload.onprogress = r.upload.onload = r.upload.onloadend = didUpload;
        r.onload = function() {
            if (events !== 'progress;load;loadend;' || r.responseText !== 'done') throw 'redirect replay';
            document.title = 'Redirect completed';
        };
        r.onerror = function() { throw 'upload failed'; };
        r.send('payload');
    "#, "");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/watch-upload");
    until(&mut app, |app| app.document.title == "Upload before headers" && site.count("/upload-held") == 1);
    assert_eq!(site.count("/upload-final"), 0);
    gate.store(true, Ordering::Release);
    until(&mut app, |app| app.document.title == "Redirect completed");
    clean(&app);
    let seen = site.seen.lock().unwrap();
    let uploads: Vec<_> = seen.iter().filter(|(head, _)| head.starts_with("POST ")).collect();
    assert_eq!(uploads.len(), 2);
    assert!(uploads.iter().all(|(_, body)| body == b"payload"));
}

#[test]
fn xhr_upload_microtask_abort_retires_response_and_allows_reuse() {
    let site = Site::new();
    let gate = site.gate_headers("/old-upload", 200, "Content-Type: text/plain\r\n", b"old response");
    site.put("/fresh-upload", 200, "Content-Type: text/plain\r\n", b"fresh response");
    site.page("/upload-restart", r#"
        var r = new XMLHttpRequest(), aborted = 0;
        r.open('POST', '/old-upload');
        r.upload.onprogress = function() {
            queueMicrotask(function() {
                r.abort();
                r.open('GET', '/fresh-upload');
                r.onload = function() {
                    if (aborted !== 1 || r.responseText !== 'fresh response') throw 'stale upload result';
                    document.title = 'Upload reuse finished';
                };
                document.title = 'Old upload aborted';
                r.send();
            });
        };
        r.upload.onload = r.upload.onloadend = r.upload.onabort = function() { throw 'stale upload callback'; };
        r.onabort = function() { aborted++; };
        r.onload = function() { throw 'old response escaped'; };
        r.send('old');
    "#, "");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/upload-restart");
    until(&mut app, |app| app.document.title == "Old upload aborted" && site.count("/old-upload") == 1);
    gate.store(true, Ordering::Release);
    until(&mut app, |app| app.document.title == "Upload reuse finished");
    clean(&app);
    assert_eq!(site.count("/fresh-upload"), 1);
}

#[test]
fn xhr_upload_listener_forces_cross_origin_preflight_and_keeps_options_invisible() {
    let site = Site::new();
    let foreign = Site::new();
    foreign.put("/simple", 200, "Access-Control-Allow-Origin: *\r\n", b"actual");
    foreign.put("/forced", 200, "Access-Control-Allow-Origin: *\r\n", b"actual");
    site.page("/upload", &format!(r#"
        function upload(path, listen, finish) {{
            var r = new XMLHttpRequest(), heads = 0;
            r.open('POST', '{}'+path);
            if (listen) r.upload.addEventListener('progress', function() {{}});
            r.onreadystatechange = function() {{ if (r.readyState === 2) heads++; }};
            r.onload = function() {{
                if (heads !== 1 || r.status !== 200 || r.responseText !== 'actual') throw 'preflight escaped';
                finish();
            }};
            r.onerror = function() {{ throw 'unexpected network error'; }};
            r.send('payload');
        }}
        upload('/simple', false, function() {{
            upload('/forced', true, function() {{ document.title = 'upload done'; }});
        }});
    "#, foreign.base), "");
    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/upload");
    until(&mut app, |app| app.document.title == "upload done"
        || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
    clean(&app);
    assert_eq!(app.document.title, "upload done");
    let requests = foreign.seen.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].0.starts_with("POST /simple "));
    assert!(requests[1].0.starts_with("OPTIONS /forced "));
    assert!(requests[1].0.contains("Access-Control-Request-Method: POST\r\n"));
    assert!(!requests[1].0.contains("Access-Control-Request-Headers"));
    assert!(requests[1].1.is_empty());
    assert!(requests[2].0.starts_with("POST /forced "));
    assert_eq!(requests[0].1, b"payload");
    assert_eq!(requests[2].1, b"payload");
}

#[test]
fn xhr_cross_origin_single_range_sends_directly_and_combined_ranges_preflight() {
    let site = Site::new();
    let foreign = Site::new();
    let headers = "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: range\r\n";
    foreign.put("/single", 206, headers, b"part");
    foreign.put("/combined", 206, headers, b"part");
    site.page("/range", &format!(r#"
        function request(path, combined, finish) {{
            var xhr = new XMLHttpRequest();
            xhr.open('GET', '{}'+path);
            xhr.setRequestHeader('Range', 'bytes=0-3');
            if (combined) xhr.setRequestHeader('range', 'bytes=8-10');
            xhr.onload = function() {{
                if (xhr.status !== 206 || xhr.responseText !== 'part') throw 'wrong range response';
                finish();
            }};
            xhr.onerror = function() {{ throw 'unexpected range error'; }};
            xhr.send();
        }}
        request('/single', false, function() {{
            request('/combined', true, function() {{ document.title = 'range delivered'; }});
        }});
    "#, foreign.base), "");

    let mut app = App::new();
    app.set_javascript_enabled(true);
    site.open(&mut app, "/range");
    until(&mut app, |app| app.document.title == "range delivered"
        || app.scripting.as_ref().is_some_and(|page| page.error_count() != 0));
    clean(&app);
    assert_eq!(app.document.title, "range delivered");

    let requests = foreign.seen.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].0.starts_with("GET /single "));
    assert!(requests[1].0.starts_with("OPTIONS /combined "));
    assert!(requests[1].0.contains("Access-Control-Request-Headers: range\r\n"));
    assert!(requests[2].0.starts_with("GET /combined "));
    let combined = requests[2].0.to_ascii_lowercase();
    assert!(combined.contains("\r\nrange: bytes=0-3, bytes=8-10\r\n"), "{combined}");
}

#[test]
fn xhr_actual_app_navigation_retires_binary_request_before_new_json_completion() {
    let site=Site::new();
    site.page("/old",r#"var r=new XMLHttpRequest();r.open('GET','/old-bytes');r.responseType='arraybuffer';r.onload=function(){document.title='OLD binary escaped';};r.send();"#,"");
    site.delayed("/old-bytes",&[0,255,128,65]);
    site.page("/new",r#"var r=new XMLHttpRequest();r.open('GET','/new-json');r.responseType='json';r.onload=function(){if(r.response.document!=='new')throw 'wrong typed document';document.title='New JSON retained';};r.send();"#,"");
    site.put("/new-json",200,"Content-Type: application/json\r\n",b"{\"document\":\"new\"}");
    let mut app=App::new();app.set_javascript_enabled(true);
    site.open(&mut app,"/old");until(&mut app,|_|site.count("/old-bytes")==1);
    site.open(&mut app,"/new");
    until(&mut app,|app|app.document.title=="New JSON retained"||app.scripting.as_ref().is_some_and(|page|page.error_count()!=0));
    clean(&app);app.wait_for_script_timers(Duration::from_millis(100));
    assert_eq!(app.document.title,"New JSON retained");assert_eq!(site.count("/new-json"),1);
}

#[test]
fn xhr_html_document_preserves_final_url_charset_identity_and_inert_resources() {
    let site = Site::new();
    let script = r#"
var req=new XMLHttpRequest(),loaded=0;
req.open('GET','/jump-to-html');req.responseType='document';
req.onreadystatechange=function(){
    if(req.readyState<4&&(req.response!==null||req.responseXML!==null))throw 'premature document';
};
req.onload=function(){
    loaded++;
    var parsed=req.response,copy=parsed.cloneNode(false);
    if(!(parsed instanceof Document)||parsed===document||parsed!==req.responseXML||parsed!==req.response||
       parsed.URL!==req.responseURL+'#hidden'||!req.responseURL.endsWith('/source/inert.html')||
       !parsed.baseURI.endsWith('/source/assets/')||parsed.characterSet!=='windows-1252'||
       parsed.charset!==parsed.characterSet||parsed.inputEncoding!==parsed.characterSet||
       copy.characterSet!==parsed.characterSet||parsed.contentType!=='text/html'||parsed.defaultView!==null)
        throw 'incorrect document metadata';
    var found=parsed.getElementById('payload');
    if(found.textContent!=='cart \u00e9 \u20ac'||found.ownerDocument!==parsed||window.unexpectedScript)
        throw 'incorrect inert content';
    var tmpl=parsed.getElementById('saved');
    if(tmpl.content.firstChild.ownerDocument===parsed||tmpl.content.firstChild.nodeName!=='EM')
        throw 'incorrect inert template ownership';
    req.open('GET','/plain');req.responseType='document';
    if(req.response!==null||req.responseXML!==null||found.ownerDocument!==parsed)throw 'reopen identity';
    req.onload=function(){
        if(req.response!==null||req.responseXML!==null||window.unexpectedScript||loaded!==1)
            throw 'disallowed document body';
        document.title='Inert XHR HTML document verified';
    };
    req.send();
};
req.send();
"#;
    site.page("/html-xhr", script, "Content-Security-Policy: connect-src 'self'\r\n");
    site.put("/jump-to-html", 302, "Location: /source/inert.html#hidden\r\n", b"");
    site.put("/source/inert.html", 200, "Content-Type: text/html\r\n",
        b"<!doctype html><meta charset=windows-1252><base href=assets/><script>window.unexpectedScript=true;</script><script src=/forbidden-script></script><link rel=stylesheet href=/forbidden-style><img src=/forbidden-image><p id=payload>cart \xe9 \x80</p><template id=saved><em>kept</em></template>");
    site.put("/plain", 200, "Content-Type: text/plain\r\n", b"<title>Must not parse</title>");
    let mut app = App::new();
    site.open(&mut app, "/html-xhr");
    until(&mut app, |app| app.document.title == "Inert XHR HTML document verified");
    clean(&app);
    assert_eq!(site.count("/source/inert.html"), 1);
    for path in ["/forbidden-script","/forbidden-style","/forbidden-image"] {
        assert_eq!(site.count(path), 0, "inert XHR attempted to load {path}");
    }
}
