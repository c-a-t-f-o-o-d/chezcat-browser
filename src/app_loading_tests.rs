//! Real App navigation against a peer that withholds image bytes until released.
use super::*;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const MARKUP: &str = r##"<!doctype html><html><head><title>Before startup</title>
<link rel="stylesheet" href="/style.css"></head><body onpageshow="inlinePageShow(event)">
<h1>Styled and interactive</h1><input id="entry" value="original">
<button id="change" type="button">Change counter</button>
<p id="state">not ready</p><p id="timer">not run</p><p id="loaded">not loaded</p><p id="shown">not shown</p>
<a href="#tail">Tail</a><img id="image" src="/held.ppm"><p id="tail">Tail anchor</p>
<script>
var count=1; var loads=0; var interactive=0; var interactiveCheckpoint=false; var completed=0; var completionCheckpoint=false; var loadCheckpoint=false; var shows=0; var inlineShows=0; var showCheckpoint=false; var savedShow;
document.title='Interactive page';
document.getElementById('change').onclick=function(){count+=5;};
document.addEventListener('DOMContentLoaded',function(){
  if(interactive!==1||!interactiveCheckpoint)throw 'interactive readiness must precede DOMContentLoaded';
  document.getElementById('state').textContent=document.readyState;
});
setTimeout(function(){document.getElementById('timer').textContent='timer-'+count;},0);
document.addEventListener('readystatechange',function(event){
  if(this!==document||event.target!==document||
     event.currentTarget!==document||event.bubbles||event.cancelable||!event.isTrusted)
     throw 'native document readiness identity';
  if(document.readyState==='interactive'){
    interactive+=1;
    queueMicrotask(function(){interactiveCheckpoint=document.readyState==='interactive';});
    return;
  }
  if(document.readyState!=='complete')throw 'unexpected readiness';
  completed+=1;
  queueMicrotask(function(){completionCheckpoint=document.readyState==='complete';});
});
document.addEventListener('pageshow',function(){throw 'wrong dispatch path';});
function inlinePageShow(event){
  if (event.target!==document||event.currentTarget!==window)throw 'inline body alias';
  inlineShows++;
}
window.addEventListener('load',function(){
  if(completed!==1||!completionCheckpoint)throw 'readiness event and its checkpoint must precede load';
  loads+=1;
  queueMicrotask(function(){
    loadCheckpoint=true;
    window.addEventListener('pageshow',function(event){
      if(!showCheckpoint||event!==savedShow||!event.defaultPrevented)throw 'pageshow listener checkpoint';
      document.getElementById('shown').textContent='shown-'+shows+'-'+inlineShows;
    });
  });
  document.title='Loaded '+count;
  document.getElementById('loaded').textContent=document.readyState+'-'+loads+'-'+document.getElementById('entry').value;
});
window.addEventListener('pageshow',function(event){
  if(!loadCheckpoint||loads!==1||document.readyState!=='complete'||this!==window||
     !(event instanceof PageTransitionEvent)||!event.isTrusted||event.persisted!==false||
     event.target!==document||event.currentTarget!==window||event.eventPhase!==2||
     !event.bubbles||!event.cancelable||event.composed||event.composedPath().length!==1||
     event.composedPath()[0]!==window)throw 'native initial pageshow';
  shows++;
  savedShow=event;
  event.preventDefault();
  queueMicrotask(function(){showCheckpoint=true;});
  setTimeout(function(){
    if(savedShow.currentTarget!==null||savedShow.eventPhase!==0||savedShow.composedPath().length||
       savedShow.target!==document||!savedShow.isTrusted||savedShow.persisted)
      throw 'retained pageshow dispatch state';
    document.getElementById('shown').textContent+='-retained';
  },0);
}, {capture:true});
</script></body></html>"##;

const DEFERRED_MARKUP: &str = r#"<!doctype html><title>Deferred pending</title>
<script defer src="/deferred-first.js"></script>
<script>
if(document.readyState!=='loading')throw 'ordinary readiness';
var order='ordinary';
queueMicrotask(function(){order+='-ordinaryMicro';});
document.addEventListener('readystatechange',function(event){
  if(event.target!==document||!event.isTrusted)throw 'readiness event';
  order+='-'+document.readyState;
  if(document.readyState==='interactive')queueMicrotask(function(){order+='-interactiveMicro';});
});
document.addEventListener('DOMContentLoaded',function(){
  if(document.readyState!=='interactive'||order!=='ordinary-ordinaryMicro-inline-interactive-interactiveMicro-first-firstMicro-second')throw order;
  order+='-dom';
  queueMicrotask(function(){order+='-domMicro';});
});
window.addEventListener('load',function(){
  if(document.readyState!=='complete'||order!=='ordinary-ordinaryMicro-inline-interactive-interactiveMicro-first-firstMicro-second-dom-domMicro-complete')throw order;
  document.title='Deferred order passed';
});
</script>
<script defer src="/deferred-second.js"></script>
<script defer>
if(document.readyState!=='loading')throw 'inline defer must not delay';
order+='-inline';
</script>"#;

const PARSER_RESULTS_MARKUP: &str = r#"<!doctype html><title>Parser results pending</title>
<script>
var results=[];
function result(event) {
  if(event.target===document) return;
  if(!event.isTrusted||event.cancelable||event.bubbles||document.currentScript!==null)
    throw 'invalid parser script result event';
  results.push(event.type+'-'+event.target.id+'-'+document.readyState);
  queueMicrotask(function(){results.push('micro-'+event.target.id);});
}
window.addEventListener('load',result,true);
window.addEventListener('error',result,true);
function direct(event) {
  if(this!==event.target||this!==event.currentTarget||event.eventPhase!==2)throw 'invalid direct result';
  results.push('target-'+this.id);
}
// No script runs between the start tag of a later script and its result, so
// the listeners go on when the result is on its way to the element.
function attach(event) {
  if(event.target.id==='ordinary'||event.target.id==='wrong-type')event.target.addEventListener(event.type,direct);
}
document.addEventListener('load',attach,true);
document.addEventListener('error',attach,true);
document.addEventListener('DOMContentLoaded',function(){results.push('dom');});
window.addEventListener('load',function(){
  document.title=results.join('|');
});
</script>
<script id="missing" src="/parser-missing.js"></script>
<script id="ordinary" src="/parser-ordinary.js"></script>
<script id="wrong-type" defer src="/parser-wrong-type.js"></script>
<script id="deferred" defer src="/parser-deferred.js"></script>
<script id="refused" nomodule src="/parser-refused.js"></script>"#;

const PARSER_RESULT_HANDLERS: &str = r#"<!doctype html><title>Parser handlers pending</title>
<body onload="document.title=results.join('|')">
<script>
var results=[];
function record(event, element, expected) {
  if (!event.isTrusted || event.target!==element || event.currentTarget!==element ||
      event.eventPhase!==2 || document.currentScript!==null || event.type!==expected)
    throw 'invalid script handler event';
  results.push('handler-'+element.id+'-'+document.readyState);
  queueMicrotask(function(){results.push('micro-'+element.id);});
}
document.addEventListener('error',function(event){
  if (event.target.id==='failed' && typeof event.target.onerror!=='function') throw 'incorrect failed handler property';
},true);
document.addEventListener('load',function(event){
  var ordinary=event.target;
  if (ordinary.id!=='ordinary') return;
  if (!('onload' in ordinary) || !('onerror' in ordinary) || typeof ordinary.onload!=='function' || ordinary.onerror!==null)
    throw 'incorrect script handler property';
  ordinary.addEventListener('load',function(){results.push('listener-ordinary');});
  function replacement(event){record(event,this,'load');}
  ordinary.onload=replacement;
  if (ordinary.onload!==replacement) throw 'incorrect replacement identity';
},true);
document.addEventListener('DOMContentLoaded',function(){results.push('dom');});
</script>
<script id="failed" onerror="record(event,this,'error')" src="/parser-missing.js"></script>
<script id="ordinary" onload="throw 'old load handler ran'" src="/parser-ordinary.js"></script>
<script id="cleared" onerror="throw 'cleared error handler ran'" defer src="/parser-wrong-type.js"></script>
<script id="deferred" defer src="/parser-deferred.js"></script>
<script>
var deferred=document.getElementById('deferred');
var cleared=document.getElementById('cleared');
if (typeof cleared.onerror!=='function') throw 'incorrect deferred handler property';
cleared.onerror=null;
if (cleared.onerror!==null) throw 'cleared handler remains';
cleared.addEventListener('error',function(){results.push('listener-cleared');});
deferred.onload=function(event){record(event,this,'load');};
</script>"#;

const PARSER_RESULT_HANDLERS_CSP: &str = r#"<!doctype html><title>Parser handler CSP pending</title>
<meta http-equiv="Content-Security-Policy" content="script-src-attr 'none'">
<script>
var results=[];
document.addEventListener('error',function(event){
  var target=event.target;
  if (target.id!=='failed' || target.onerror!==null) throw 'blocked content handler is active';
  target.onerror=function(event){
    if (!event.isTrusted || event.target!==target || this!==target) throw 'wrong CSP test event';
    results.push('idl-error');
  };
},true);
window.onload=function(){document.title=results.join('|');};
</script>
<script id="failed" onerror="throw 'blocked content handler ran'" src="/parser-missing.js"></script>"#;

const NAVIGATION_PENDING_CLASSIC: &str = r#"<!doctype html><title>Original pending</title>
<script>
var trace='original';
window.onload=function(){document.title=trace+'-load';};
var script=document.createElement('script');
script.src='/navigation-owned-classic.js';
document.head.appendChild(script);
location.href='NAVIGATION_TARGET';
</script>"#;

const ACTIVE_CLASSIC_DURING_NAVIGATION: &str = r#"<!doctype html><title>Classic pending</title>
<script>
var trace='active';
window.onload=function(){document.title=trace+'-load';};
var script=document.createElement('script');
script.src='/classic-fetch-held.js';
document.head.appendChild(script);
</script>"#;

const CLASSIC_SCRIPT_CLONES: &str = r#"<!doctype html><title>Waiting for classic copies</title>
<body><script>
var results=[];
var holder=document.createElement('div');
document.body.appendChild(holder);
var original=document.createElement('script');
original.async=false;
original.id='original';
original.src='/started-original.js';
holder.appendChild(original);
var started=original.cloneNode();
if(started===original || started.parentNode!==null || !started.async)
  throw 'invalid started script copy';
started.src='/started-clone.js';
document.body.appendChild(started);
var subtree=holder.cloneNode(true);
subtree.firstChild.src='/started-deep-clone.js';
document.body.appendChild(subtree);
var fresh=document.createElement('script');
fresh.async=true;
fresh.src='/fresh-clone.js';
var copy=fresh.cloneNode();
copy.removeAttribute('async');
if(copy.async || !fresh.async) throw 'wrong clone force async state';
copy.id='fresh-copy';
document.body.appendChild(copy);
window.onload=function(){document.title=results.join('|');};
</script>"#;

const PARSER_POLICY_REFUSALS: &str = r#"<!doctype html><title>Waiting for policy results</title>
<meta http-equiv="Content-Security-Policy" content="script-src 'nonce-Script'">
<script nonce="Script">
var results=[];
function result(event) {
  var element=event.currentTarget;
  if(!event.isTrusted || event.type!=='error' || event.target!==element || event.bubbles ||
     event.cancelable || event.eventPhase!==2 || event.message!==undefined ||
     document.currentScript!==null) throw 'invalid policy refusal event';
  results.push(element.id+'-'+document.readyState);
  queueMicrotask(function(){results.push('micro-'+element.id);});
}
document.addEventListener('error',function(event){
  if (['ordinary','cors','deferred','async','unsupported'].indexOf(event.target.id)>=0) event.target.addEventListener('error',result);
},true);
document.addEventListener('DOMContentLoaded',function(){results.push('dom');});
window.addEventListener('load',function(){document.title=results.join('|');});
</script>
<script id="ordinary" src="/csp-ordinary.js"></script>
<script id="cors" nonce="Script" crossorigin src="http://localhost:1/cors-refused.js"></script>
<script id="deferred" defer src="/csp-deferred.js"></script>
<script id="async" async src="/csp-async.js"></script>
<script id="unsupported" nomodule src="/nomodule-refused.js"></script>"#;

const PARSER_BAD_SOURCES: &str = r#"<!doctype html><title>Waiting for preparation errors</title>
<script>
var results=[];
function preparationError(event, element){
  if(!event.isTrusted || event.bubbles || event.cancelable || event.target!==element ||
     event.currentTarget!==element || event.eventPhase!==2 || document.currentScript!==null ||
     document.readyState!=='interactive') throw 'bad preparation event';
  results.push(element.id);
  queueMicrotask(function(){results.push('micro-'+element.id);});
}
document.addEventListener('DOMContentLoaded',function(){results.push('content');});
window.onload=function(){results.push('window');document.title=results.join('|');};
</script>
<script id="empty" src="" onerror="preparationError(event,this)">throw 'inline fallback ran';</script>
<script id="invalid" src="http://[" defer onerror="preparationError(event,this)"></script>
<script id="unsupported" src="javascript:document.title='wrong'" onerror="preparationError(event,this)"></script>
<script src="/parser-ordinary.js"></script>
<script src="/parser-deferred.js" defer></script>
<script src="/parser-refused.js" nomodule onerror="throw 'nomodule error ran'"></script>
<script src="" type="application/json" onerror="throw 'data block error ran'"></script>"#;

const PARSER_ASYNC: &str = r#"<title>Start</title>
<script>
var log='';function record(value){log+=value+'|';document.title=log;}
function result(event,name){
  if(!event.isTrusted||event.target!==event.currentTarget||document.currentScript!==null)throw 'bad result';
  record(name);queueMicrotask(function(){record('micro-'+name);});
}
document.addEventListener('DOMContentLoaded',function(){record('content-'+document.readyState);});
window.addEventListener('load',function(){record('window-'+document.readyState);});
</script>
<script id=held async defer src="/async-held.js" onload="result(event,'load')"></script>
<script async src="/async-fast.js" onload="result(event,'fast-load')"></script>
<script async src="/parser-missing.js" onerror="result(event,'error')"></script>
<script async src="/unfetched.js" type="application/json" onerror="throw 'data block error ran'"></script>
<script defer src="/async-deferred.js"></script>"#;

const ORDERED_CLASSIC: &str = r#"<title>Ready</title><script>
function record(value){document.title+='|'+value;}
document.addEventListener('DOMContentLoaded',function(){record('content');});
window.addEventListener('load',function(){record('window');});
var first=document.createElement('script'),second=document.createElement('script');
first.async=false;second.async=false;
first.src='/ordered-held.js';second.src='/ordered-fast.js';
document.head.appendChild(first);document.head.appendChild(second);
</script>"#;

struct Peer {
    address: SocketAddr,
    gate: Arc<(Mutex<bool>, Condvar)>,
    classic_gate: Arc<(Mutex<bool>, Condvar)>,
    stopped: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<(String, String)>>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Peer {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let classic_gate = Arc::new((Mutex::new(false), Condvar::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (server_gate, server_stopped, server_requests) =
            (gate.clone(), stopped.clone(), requests.clone());
        let server_classic_gate = classic_gate.clone();
        let worker = std::thread::spawn(move || {
            let mut workers = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                if server_stopped.load(Ordering::Relaxed) {
                    break;
                }
                let gate = server_gate.clone();
                let classic_gate = server_classic_gate.clone();
                let requests = server_requests.clone();
                workers.push(std::thread::spawn(move || {
                    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    let mut bytes = Vec::new();
                    let mut byte = [0u8; 1];
                    while !bytes.ends_with(b"\r\n\r\n") && bytes.len() < 32768 {
                        if stream.read_exact(&mut byte).is_err() { return; }
                        bytes.push(byte[0]);
                    }
                    let request = String::from_utf8_lossy(&bytes);
                    let first = request.lines().next().unwrap_or("");
                    let mut words = first.split_whitespace();
                    let method = words.next().unwrap_or("").to_owned();
                    let path = words.next().unwrap_or("").to_owned();
                    let length = request.lines().filter_map(|line| line.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("Content-Length"))
                        .and_then(|(_, value)| value.trim().parse::<usize>().ok()).unwrap_or(0);
                    if length > crate::http::MAX_FORM_BYTES { return; }
                    let mut body = vec![0; length];
                    if stream.read_exact(&mut body).is_err() { return; }
                    requests.lock().unwrap().push((method, path.clone()));
                    if path == "/post-redirect" {
                        let _ = stream.write_all(b"HTTP/1.1 303 See Other\r\nLocation: /page\r\nContent-Length: 0\r\n\r\n");
                        return;
                    }
                    if path == "/moved" || path == "/moved-twice" {
                        let _ = stream.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\n\r\n", if path == "/moved" { "/records?at=end" } else { "/moved" }).as_bytes());
                        return;
                    }
                    if path == "/parser-missing.js" {
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Type: text/javascript\r\nContent-Length: 0\r\n\r\n");
                        return;
                    }
                    if path == "/classic-navigation-fails" {
                        let open = gate.0.lock().unwrap();
                        let _ = gate.1.wait_timeout_while(open, Duration::from_secs(5), |open| !*open).unwrap();
                        return;
                    }
                    let (content_type, body) = if path == "/held.ppm" {
                        let open = gate.0.lock().unwrap();
                        let _ = gate.1.wait_timeout_while(open, Duration::from_secs(5), |open| !*open).unwrap();
                        let mut image = b"P6\n1 1800\n255\n".to_vec();
                        image.extend(std::iter::repeat_n([32, 96, 224], 1800).flatten());
                        ("image/x-portable-pixmap", image)
                    } else if path == "/style.css" {
                        ("text/css", b"body { background:#eafbee; } h1 { color:#123456; }".to_vec())
                    } else if path == "/deferred" {
                        ("text/html", DEFERRED_MARKUP.as_bytes().to_vec())
                    } else if path == "/deferred-first.js" {
                        let open = gate.0.lock().unwrap();
                        let _ = gate.1.wait_timeout_while(open, Duration::from_secs(5), |open| !*open).unwrap();
                        ("text/javascript", b"if(document.readyState!=='interactive')throw 'deferred readiness';order+='-first';queueMicrotask(function(){order+='-firstMicro';});".to_vec())
                    } else if path == "/deferred-second.js" {
                        ("text/javascript", b"if(document.readyState!=='interactive')throw 'deferred readiness';order+='-second';".to_vec())
                    } else if path == "/parser-results" {
                        ("text/html", PARSER_RESULTS_MARKUP.as_bytes().to_vec())
                    } else if path == "/parser-result-handlers" {
                        ("text/html", PARSER_RESULT_HANDLERS.as_bytes().to_vec())
                    } else if path == "/parser-result-handlers-csp" {
                        ("text/html", PARSER_RESULT_HANDLERS_CSP.as_bytes().to_vec())
                    } else if path == "/parser-bad-sources" {
                        ("text/html", PARSER_BAD_SOURCES.as_bytes().to_vec())
                    } else if path == "/parser-policy-refusals" {
                        ("text/html", PARSER_POLICY_REFUSALS.as_bytes().to_vec())
                    } else if path == "/classic-script-clones" {
                        ("text/html", CLASSIC_SCRIPT_CLONES.as_bytes().to_vec())
                    } else if path == "/original-classic-failure" || path == "/original-classic-replacement" {
                        let target = if path == "/original-classic-failure" {
                            "/classic-navigation-fails"
                        } else {
                            "/classic-navigation-replaces"
                        };
                        ("text/html", NAVIGATION_PENDING_CLASSIC.replace("NAVIGATION_TARGET", target).into_bytes())
                    } else if path == "/classic-navigation-replaces" {
                        let open = gate.0.lock().unwrap();
                        let _ = gate.1.wait_timeout_while(open, Duration::from_secs(5), |open| !*open).unwrap();
                        ("text/html", b"<!doctype html><title>Replacement</title>".to_vec())
                    } else if path == "/navigation-owned-classic.js" {
                        ("text/javascript", b"trace+='-script';".to_vec())
                    } else if path == "/active-classic-page" {
                        ("text/html", ACTIVE_CLASSIC_DURING_NAVIGATION.as_bytes().to_vec())
                    } else if path == "/classic-fetch-held.js" {
                        let open = classic_gate.0.lock().unwrap();
                        let _ = classic_gate.1.wait_timeout_while(open, Duration::from_secs(5), |open| !*open).unwrap();
                        ("text/javascript", b"trace+='-script';".to_vec())
                    } else if matches!(path.as_str(), "/started-original.js" | "/fresh-clone.js") {
                        ("text/javascript", b"results.push(document.currentScript.id);".to_vec())
                    } else if path == "/parser-async" {
                        ("text/html", PARSER_ASYNC.as_bytes().to_vec())
                    } else if path == "/parser-async-stop" {
                        ("text/html", PARSER_ASYNC.replace("/async-fast.js", "/async-held-extra.js").into_bytes())
                    } else if path == "/parser-async-refusal" {
                        ("text/html", PARSER_ASYNC.replace("var log=", "location.href='/unfetched-navigation';var log=").into_bytes())
                    } else if path == "/async-deferred.js" {
                        ("text/javascript", b"record('defer-'+document.readyState);".to_vec())
                    } else if path == "/async-held.js" {
                        let open = gate.0.lock().unwrap();
                        let _ = gate.1.wait_timeout_while(open, Duration::from_secs(5), |open| !*open).unwrap();
                        ("text/javascript", b"if(document.currentScript.id!=='held')throw 'wrong script';record('async-'+document.readyState);queueMicrotask(function(){record('micro-async');});".to_vec())
                    } else if path == "/async-fast.js" {
                        ("text/javascript", b"record('fast');".to_vec())
                    } else if path == "/async-held-extra.js" || path == "/ordered-held.js" {
                        let open = gate.0.lock().unwrap();
                        let _ = gate.1.wait_timeout_while(open, Duration::from_secs(5), |open| !*open).unwrap();
                        let source = if path == "/ordered-held.js" { "record('first');" } else { "record('late');" };
                        ("text/javascript", source.as_bytes().to_vec())
                    } else if path == "/ordered-classic" {
                        ("text/html", ORDERED_CLASSIC.as_bytes().to_vec())
                    } else if path == "/ordered-fast.js" {
                        ("text/javascript", b"record('second');".to_vec())
                    } else if path == "/parser-ordinary.js" {
                        ("text/javascript", b"results.push('ordinary');queueMicrotask(function(){results.push('ordinary-checkpoint');});".to_vec())
                    } else if path == "/parser-wrong-type.js" {
                        ("text/plain", b"throw 'non-JavaScript response ran';".to_vec())
                    } else if path == "/parser-deferred.js" {
                        ("text/javascript", b"results.push('deferred');".to_vec())
                    } else if path == "/fresh" {
                        ("text/html", b"<title>Fresh document</title><p id='fresh'>Replacement</p>".to_vec())
                    } else if path == "/records?at=end" {
                        ("text/html; charset=windows-1252", b"<!doctype html><p id=p>\xe9</p><script>document.title=[document.cloneNode(true),document].map(function(d){return [d.URL,d.documentURI,d.baseURI,d.characterSet,d.getElementById('p').textContent].join(' ');}).join('|');</script>".to_vec())
                    } else if path == "/hide" {
                        ("text/html", MARKUP.replace("loads+=1;", "loads+=1;document.getElementById('entry').style.display='none';").into_bytes())
                    } else if path == "/geometry" {
                        ("text/html", b"<html><body><img id='picture' src='/held.ppm'><script>var first=document.getElementById('picture').clientHeight;window.onload=function(){document.title=document.getElementById('picture').clientHeight+','+document.documentElement.clientWidth;};</script></body></html>".to_vec())
                    } else if path == "/location" {
                        ("text/html", b"<html><body><img src='/held.ppm'><script>var saved=location,stringify=location.toString;document.title=saved.href;window.onload=function(){if(saved!==document.location || stringify!==location.toString)throw Error('location identity');document.title=stringify.call(saved)+'|'+document.URL+'|'+document.documentURI;};</script></body></html>".to_vec())
                    } else {
                        ("text/html", MARKUP.as_bytes().to_vec())
                    };
                    let headers = format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n", body.len());
                    let _ = stream.write_all(headers.as_bytes()).and_then(|_| stream.write_all(&body));
                }));
            }
            for worker in workers {
                worker.join().unwrap();
            }
        });
        Self {
            address,
            gate,
            classic_gate,
            stopped,
            requests,
            worker: Some(worker),
        }
    }
    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }
    fn release(&self) {
        *self.gate.0.lock().unwrap() = true;
        self.gate.1.notify_all();
    }
    fn release_classic(&self) {
        *self.classic_gate.0.lock().unwrap() = true;
        self.classic_gate.1.notify_all();
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.release();
        self.release_classic();
        self.stopped.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.address);
        self.worker.take().unwrap().join().unwrap();
    }
}

fn until(app: &mut App, condition: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !condition(app) {
        app.poll_load();
        if !condition(app) && app.next_page_timer().is_some_and(|due| due <= Instant::now()) { app.poll_page_timer(); }
        assert!(Instant::now() < deadline, "{}", app.status);
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn id(app: &App, value: &str) -> usize {
    app.document
        .nodes
        .iter()
        .enumerate()
        .find_map(|(node, _)| (app.document.attr(node, "id") == Some(value)).then_some(node))
        .unwrap()
}
fn text(app: &App, value: &str) -> String {
    let mut stack = vec![id(app, value)];
    let mut result = String::new();
    while let Some(node) = stack.pop() {
        if let html::NodeKind::Text(value) = &app.document.nodes[node].kind {
            result.push_str(value);
        }
        stack.extend(app.document.nodes[node].children.iter().rev().copied());
    }
    result
}
fn displayed(app: &App) -> bool {
    app.pending
        .as_ref()
        .is_some_and(|pending| pending.committed)
}

/// The document is there and its scripts have run. They wait for the sheet.
fn started(app: &App) -> bool {
    displayed(app) && app.document.title == "Interactive page"
}

#[test]
fn navigation_loading_stays_visible_through_initial_resources_and_load_completion() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.open_address(&peer.url("/page"));
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.native_page_frame().is_none_or(|frame| frame.ready != Some("interactive"))
            || !peer.requests.lock().unwrap().iter().any(|(_, path)| path == "/held.ppm")
        {
            assert!(app.is_navigation_loading(), "initial navigation cannot flash Refresh");
            app.poll_load();
            app.poll_page_timer();
            assert!(Instant::now() < deadline, "{}", app.status);
            std::thread::yield_now();
        }
        assert!(displayed(app));
        assert!(app.is_navigation_loading());
        // Resource waiting can outlive the last input/startup turn. Readiness
        // keeps the navigation indicator continuous across those idle gaps.
        while app.native_page_busy() {
            assert!(app.is_navigation_loading());
            app.poll_load();
            app.poll_page_timer();
            assert!(Instant::now() < deadline, "{}", app.status);
            std::thread::yield_now();
        }
        assert!(app.is_navigation_loading());
        peer.release();
        while app.native_page_frame().is_none_or(|frame| frame.ready != Some("complete")) {
            assert!(app.is_navigation_loading(), "load delivery cannot flash Refresh");
            app.poll_load();
            app.poll_page_timer();
            assert!(Instant::now() < deadline, "{}", app.status);
            std::thread::yield_now();
        }
        app.test_wait_for_native_page();
        assert!(!app.is_navigation_loading());
        assert_eq!(app.document.title, "Loaded 1");
        assert!(!app.failed);
    }).unwrap();
}

#[test]
fn navigation_loading_stays_cancelled_when_input_resumes_a_stopped_document() {
    for complete in [false, true] {
        let peer = Peer::new();
        let mut session = crate::app::session::Session::adopt(
            Box::new(App::new()), crate::app::session::Limits::default(),
        ).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.open_address(&peer.url("/page"));
            until(app, |app| app.native_page_frame().is_some_and(|frame|
                frame.ready == Some("interactive"))
                && peer.requests.lock().unwrap().iter().any(|(_, path)| path == "/held.ppm"));
            if complete {
                peer.release();
                app.test_wait_for_native_page();
            }
            let ready = if complete { "complete" } else { "interactive" };
            assert_eq!(app.native_page_frame().unwrap().ready, Some(ready));
            let stopped_owner = app.native_page_key().unwrap();
            app.stop_loading();
            app.test_wait_for_native_page();
            assert!(!app.is_navigation_loading());
            let run = app.native_page_frame().unwrap().viewport.runs.iter()
                .find(|run| run.text.contains("Styled")).unwrap();
            let point = (run.x + 2, app.content_top() + run.y + 2);
            app.pointer_down(point.0, point.1, false);
            assert!(!app.is_navigation_loading(), "input resume must keep Refresh before the fresh frame");
            app.pointer_up(point.0, point.1);
            let deadline = Instant::now() + Duration::from_secs(10);
            while app.is_loading() {
                assert!(!app.is_navigation_loading(), "resuming input must not restart the cancelled load indicator");
                app.poll_load();
                app.poll_page_timer();
                assert!(Instant::now() < deadline, "{}", app.status);
                std::thread::yield_now();
            }
            assert_ne!(app.native_page_key().unwrap(), stopped_owner, "real input obtains a new worker generation");
            assert!(!app.native_page_stopped());
            assert_eq!(app.native_page_frame().unwrap().ready, Some(ready), "input must not fake load completion");
            assert!(!app.is_navigation_loading());
            peer.release();
            app.open_address(&peer.url("/fresh"));
            assert!(app.is_navigation_loading(), "a new navigation remains visible after Stop and input resume");
            app.test_wait_for_native_page();
            assert_eq!(app.document.title, "Fresh document");
            assert!(!app.is_navigation_loading());
            assert!(!app.failed);
        }).unwrap();
    }
}

#[test]
fn deferred_classic_scripts_run_in_order_between_interactive_readiness_and_dom_content_loaded() {
    check_deferred_classic_order(&mut App::new());

    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()),
        crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        check_deferred_classic_order(app);
        assert!(app.native_page_active());
    }).unwrap();
}

fn check_deferred_classic_order(app: &mut App) {
    let peer = Peer::new();
    app.open_address(&peer.url("/deferred"));
    until(app, |_| peer.requests.lock().unwrap().iter().any(|(_, path)| path == "/deferred-first.js"));
    assert!(app.is_loading());
    assert_ne!(app.document.title, "Deferred order passed");
    peer.release();
    app.test_wait_for_native_page();
    app.test_page_read(|doc, _, page| {
        let page = page.unwrap();
        assert_eq!(doc.title, "Deferred order passed", "{}", page.report());
        assert_eq!(page.error_count(), 0, "{}", page.report());
    });
}

#[test]
fn parser_classic_results_keep_execution_checkpoints_and_readiness_order() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.open_address(&peer.url("/parser-results"));
        until(app, |app| app.native_page_active() && !app.is_loading());
        assert!(app.native_page_active());
        app.test_page_read(|doc, _, page| {
            let page = page.unwrap();
            assert_eq!(page.error_count(), 0, "{}", page.report());
            assert_eq!(doc.title, concat!(
                "error-missing-loading|micro-missing|ordinary|ordinary-checkpoint|",
                "load-ordinary-loading|micro-ordinary|target-ordinary|error-wrong-type-interactive|",
                "micro-wrong-type|target-wrong-type|deferred|load-deferred-interactive|micro-deferred|dom"
            ));
        });
    }).unwrap();
    let requests = peer.requests.lock().unwrap();
    assert!(requests.iter().any(|(_, path)| path == "/parser-missing.js"));
    assert!(requests.iter().any(|(_, path)| path == "/parser-wrong-type.js"));
    assert!(!requests.iter().any(|(_, path)| path == "/parser-refused.js"));
}

#[test]
fn parser_classic_result_handlers_share_one_property_slot_and_keep_listener_order() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.open_address(&peer.url("/parser-result-handlers"));
        app.test_wait_for_native_page();
        app.test_page_read(|doc, _, page| {
            let page = page.unwrap();
            assert_eq!(page.error_count(), 0, "{}", page.report());
            assert_eq!(doc.title, concat!(
                "handler-failed-loading|micro-failed|ordinary|ordinary-checkpoint|",
                "handler-ordinary-loading|micro-ordinary|listener-ordinary|listener-cleared|",
                "deferred|handler-deferred-interactive|micro-deferred|dom"
            ));
        });
    }).unwrap();
}

#[test]
fn parser_classic_result_content_handler_obeys_csp_without_blocking_idl_registration() {
    let peer = Peer::new();
    let mut app = App::new();
    app.open_address(&peer.url("/parser-result-handlers-csp"));
    app.test_wait_for_native_page();
    app.test_page_read(|doc, _, page| {
        let page = page.unwrap();
        assert_eq!(doc.title, "idl-error", "{}", page.report());
        assert_eq!(page.error_count(), 1, "{}", page.report());
        assert!(page.report().contains("Content Security Policy blocked an inline event handler."));
    });
}

#[test]
fn parser_classic_preparation_error_tasks_run_before_content_ready_without_fetching() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.open_address(&peer.url("/parser-bad-sources"));
        until(app, |app| app.native_page_active() && !app.is_loading());
        app.test_page_read(|doc, _, page| {
            let page = page.unwrap();
            assert_eq!(page.error_count(), 0, "{}", page.report());
            assert_eq!(doc.title, "ordinary|ordinary-checkpoint|deferred|empty|micro-empty|invalid|micro-invalid|unsupported|micro-unsupported|content|window");
        });
    }).unwrap();
    let requests = peer.requests.lock().unwrap();
    let mut paths: Vec<_> = requests.iter().map(|(_, path)| path.as_str()).collect();
    assert_eq!(paths[0], "/parser-bad-sources");
    // The scripts of the markup are fetched together.
    paths.sort();
    assert_eq!(paths, ["/parser-bad-sources", "/parser-deferred.js", "/parser-ordinary.js"]);
}

#[test]
fn native_active_classic_survives_failed_navigation_and_retires_on_replacement_or_stop() {
    for (target, title, remains, stop) in [
        ("/classic-navigation-fails", "active-script-load", true, false),
        ("/classic-navigation-replaces", "Replacement", false, false),
        ("/classic-navigation-replaces", "Classic pending", true, true),
    ] {
        let peer = Peer::new();
        let mut session = crate::app::session::Session::adopt(
            Box::new(App::new()), crate::app::session::Limits::default(),
        ).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        session.with_tab(tab, |app| {
            app.open_address(&peer.url("/active-classic-page"));
            until(app, |app| app.dynamic_pending == 1 && peer.requests.lock().unwrap().iter()
                .any(|(_, path)| path == "/classic-fetch-held.js"));
            app.open_address(&peer.url(target));
            until(app, |_| peer.requests.lock().unwrap().iter().any(|(_, path)| path == target));
            assert_eq!(app.dynamic_pending, 1);
            assert!(app.script_jobs_paused());
            if stop {
                app.stop_loading();
                assert_eq!(app.dynamic_pending, 0);
            }
            if remains {
                peer.release_classic();
            }
            peer.release();
            until(app, |app| !app.is_loading());
            if !remains {
                peer.release_classic();
            }
            assert_eq!(app.dynamic_pending, 0);
            assert_eq!(app.native_page_frame().unwrap().title, title);
            assert_eq!(app.location.display(), peer.url(if remains { "/active-classic-page" } else { target }));
        }).unwrap();
        assert_eq!(peer.requests.lock().unwrap().iter()
            .filter(|(_, path)| path == "/classic-fetch-held.js").count(), 1);
    }
}

#[test]
fn native_classic_waits_for_provisional_navigation_to_fail_or_replace_its_owner() {
    for (initial, target, title, resumed) in [
        ("/original-classic-failure", "/classic-navigation-fails", "original-script-load", true),
        ("/original-classic-replacement", "/classic-navigation-replaces", "Replacement", false),
    ] {
        let peer = Peer::new();
        let mut session = crate::app::session::Session::adopt(
            Box::new(App::new()), crate::app::session::Limits::default(),
        ).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        session.with_tab(tab, |app| {
            app.open_address(&peer.url(initial));
            until(app, |_| peer.requests.lock().unwrap().iter().any(|(_, path)| path == target));
            assert!(app.native_page_active());
            assert_eq!(app.native_page_frame().unwrap().title, "Original pending");
            assert!(!peer.requests.lock().unwrap().iter()
                .any(|(_, path)| path == "/navigation-owned-classic.js"));
            peer.release();
            until(app, |app| !app.is_loading());
            assert_eq!(app.native_page_frame().unwrap().title, title);
            assert_eq!(app.location.display(), peer.url(if resumed { initial } else { target }));
        }).unwrap();
        let requests = peer.requests.lock().unwrap();
        assert_eq!(requests.iter().filter(|(_, path)| path == "/navigation-owned-classic.js").count(),
            usize::from(resumed));
    }
}

#[test]
fn classic_script_clones_preserve_started_state_and_admit_fresh_copies() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.open_address(&peer.url("/classic-script-clones"));
        until(app, |app| app.native_page_active() && !app.is_loading());
        app.test_page_read(|doc, _, page| {
            let page = page.unwrap();
            assert_eq!(page.error_count(), 0, "{}", page.report());
            assert_eq!(doc.title, "original|fresh-copy", "{}", page.report());
        });
    }).unwrap();
    let requests = peer.requests.lock().unwrap();
    let mut paths: Vec<_> = requests.iter().map(|(_, path)| path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["/classic-script-clones", "/fresh-clone.js", "/started-original.js"]);
}

#[test]
fn parser_classic_policy_refusals_use_selected_execution_order_without_network_requests() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.open_address(&peer.url("/parser-policy-refusals"));
        until(app, |app| app.native_page_active() && !app.is_loading());
        app.test_page_read(|doc, _, page| {
            let page = page.unwrap();
            assert_eq!(doc.title, concat!(
                "ordinary-loading|micro-ordinary|cors-loading|micro-cors|",
                "deferred-interactive|micro-deferred|dom|async-interactive|micro-async"
            ), "{}", page.report());
        });
    }).unwrap();
    let requests = peer.requests.lock().unwrap();
    let paths: Vec<_> = requests.iter().map(|(_, path)| path.as_str()).collect();
    assert_eq!(paths, ["/parser-policy-refusals"]);
}

#[test]
fn parser_async_classics_leave_content_ready_unblocked_and_delay_window_load() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.open_address(&peer.url("/parser-async"));
        until(app, |app| app.native_page_frame().is_some_and(|frame| {
            frame.title.contains("content-interactive|") && frame.title.contains("fast|fast-load|micro-fast-load|")
                && frame.title.contains("error|micro-error|")
        })
            && peer.requests.lock().unwrap().iter().any(|(_, path)| path == "/async-held.js"));
        assert!(app.is_loading());
        assert!(!app.title().contains("window-complete|"));
        peer.release();
        until(app, |app| !app.is_loading());
        app.test_page_read(|doc, _, page| {
            let page = page.unwrap();
            assert_eq!(page.error_count(), 1, "{}", page.report());
            // An async script runs whenever it arrives, a deferred one before the event.
            assert!(doc.title.find("defer-interactive|").unwrap() < doc.title.find("content-interactive|").unwrap(), "{}", doc.title);
            assert!(doc.title.ends_with("async-interactive|micro-async|load|micro-load|window-complete|"), "{}", doc.title);
        });
    }).unwrap();
    let requests = peer.requests.lock().unwrap();
    let mut paths: Vec<_> = requests.iter().map(|(_, path)| path.as_str()).collect();
    // The script files are asked for at the same time.
    assert_eq!(paths[0], "/parser-async");
    paths[1..].sort_unstable();
    assert_eq!(&paths[1..], ["/async-deferred.js", "/async-fast.js", "/async-held.js", "/parser-missing.js"]);
}

#[test]
fn parser_async_completion_is_retired_with_the_stopped_native_document() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.open_address(&peer.url("/parser-async-stop"));
        until(app, |app| app.native_page_frame().is_some_and(|frame| {
            frame.title.contains("content-interactive|") && frame.title.contains("error|micro-error|")
        }) && peer.requests.lock().unwrap().iter().filter(|(_, path)| path.starts_with("/async-held")).count() == 2);
        let displayed = app.native_page_frame().unwrap().title.clone();
        app.stop_loading();
        peer.release();
        until(app, |app| !app.is_loading());
        assert_eq!(app.native_page_frame().unwrap().title, displayed);
        app.open_address(&peer.url("/fresh"));
        until(app, |app| !app.is_loading());
        app.poll_load();
        assert_eq!(app.native_page_frame().unwrap().title, "Fresh document");
    }).unwrap();
    let requests = peer.requests.lock().unwrap();
    let mut paths: Vec<_> = requests.iter().map(|(_, path)| path.as_str()).collect();
    // The script files are asked for at the same time.
    assert_eq!(paths[0], "/parser-async-stop");
    assert_eq!(paths.pop(), Some("/fresh"));
    paths[1..].sort_unstable();
    assert_eq!(&paths[1..], ["/async-deferred.js", "/async-held-extra.js", "/async-held.js", "/parser-missing.js"]);
}

#[test]
fn parser_async_requests_stay_with_the_document_when_startup_navigation_is_refused() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.script_navigation_count = 8;
        app.script_navigation_since = Instant::now();
        peer.release();
        app.open_address(&peer.url("/parser-async-refusal"));
        until(app, |app| !app.is_loading());
        assert_eq!(app.script_navigation_count, 8);
        assert!(app.title().contains("window-complete|"));
        assert!(app.title().contains("micro-load|"));
        assert!(app.title().contains("error|micro-error|"));
        assert!(app.title().contains("fast|fast-load|micro-fast-load|"));
    }).unwrap();
    let requests = peer.requests.lock().unwrap();
    let mut paths: Vec<_> = requests.iter().map(|(_, path)| path.as_str()).collect();
    // The script files are asked for at the same time.
    assert_eq!(paths[0], "/parser-async-refusal");
    paths[1..].sort_unstable();
    assert_eq!(&paths[1..], ["/async-deferred.js", "/async-fast.js", "/async-held.js", "/parser-missing.js"]);
}

#[test]
fn script_created_ordered_classics_execute_in_order_after_out_of_order_acquisition() {
    let peer = Peer::new();
    let mut session = crate::app::session::Session::adopt(
        Box::new(App::new()), crate::app::session::Limits::default(),
    ).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.open_address(&peer.url("/ordered-classic"));
        until(app, |app| app.dynamic_pending == 1 && app.native_page_frame().is_some_and(|frame| frame.title == "Ready|content")
            && peer.requests.lock().unwrap().iter().filter(|(_, path)| path.starts_with("/ordered-") && path.ends_with(".js")).count() == 2);
        assert!(app.is_loading());
        peer.release();
        until(app, |app| !app.is_loading());
        app.test_page_read(|doc, _, page| {
            let page = page.unwrap();
            assert_eq!(page.error_count(), 0, "{}", page.report());
            assert_eq!(doc.title, "Ready|content|first|second|window");
        });
    }).unwrap();
}

#[test]
fn load_event_location_keeps_fragment_history_changes_while_images_finish() {
    let peer = Peer::new();
    let mut app = App::new();
    let first = peer.url("/location#first");
    let next = peer.url("/location#next%20part");
    app.open_address(&first);
    until(&mut app, displayed);
    assert_eq!(
        app.document.title,
        first,
        "{}",
        app.scripting.as_ref().unwrap().report()
    );
    app.open_address(&next);
    assert!(displayed(&app));
    app.history_move(-1);
    assert!(displayed(&app));
    app.history_move(1);
    assert!(displayed(&app));
    app.show_resources();
    peer.release();
    until(&mut app, |app| !app.is_loading());
    assert_eq!(app.location.display(), next);
    assert_eq!(app.document.title, vec![next; 3].join("|"));
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        0,
        "{}",
        app.scripting.as_ref().unwrap().report()
    );
}

#[test]
fn load_handler_geometry_uses_finished_images_while_resource_report_is_open() {
    let peer = Peer::new();
    let mut app = App::new();
    app.open_address(&peer.url("/geometry"));
    until(&mut app, displayed);
    assert!(app.images.is_empty());
    app.show_resources();
    app.resize(900, 600);
    peer.release();
    until(&mut app, |app| !app.is_loading());
    assert_eq!(app.document.title, "1800,888");
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        0,
        "{}",
        app.scripting.as_ref().unwrap().report()
    );
}

#[test]
fn styled_document_accepts_input_and_timers_before_images_then_fires_load_once() {
    let peer = Peer::new();
    let mut app = App::new();
    app.configure_browsing_history(&app.browsing_history.policy_token(),
            crate::history::Policy {
                enabled: true,
                ..Default::default()
            },
            crate::history::now(),
        )
        .unwrap();
    app.open_address(&peer.url("/page"));
    until(&mut app, started);
    assert!(app.is_loading() && app.images.is_empty());
    assert_eq!(app.document.title, "Interactive page");
    assert_eq!(app.browsing_history.data().entries.len(), 1);
    assert_eq!(
        app.browsing_history.data().entries[0].url,
        peer.url("/page")
    );
    assert_eq!(text(&app, "state"), "interactive");
    assert_eq!(text(&app, "loaded"), "not loaded");
    assert_eq!(text(&app, "shown"), "not shown");
    assert_eq!(app.history.len(), 2);
    assert!(
        app.draw()
            .pixels
            .iter()
            .filter(|pixel| **pixel & 0x00ffffff == 0xeafbee)
            .count()
            > 1000
    );
    app.activate_control(id(&app, "change"));
    let entry = id(&app, "entry");
    app.focus_control(entry);
    app.key(0x41, true, false, false);
    app.paste("edited while loading");
    assert!(app.poll_script_timer());
    assert_eq!(text(&app, "timer"), "timer-6");
    peer.release();
    until(&mut app, |app| !app.is_loading());
    assert_eq!(app.images.len(), 1);
    assert_eq!(app.document.title, "Loaded 6");
    assert_eq!(text(&app, "loaded"), "complete-1-edited while loading");
    assert_eq!(text(&app, "shown"), "shown-1-1");
    assert_eq!(text(&app, "timer"), "timer-6");
    assert!(app.focus == Focus::Control(entry));
    assert_eq!(
        app.forms.controls[&entry].value.text(),
        "edited while loading"
    );
    assert_eq!(app.history.len(), 2);
    assert!(app.poll_script_timer());
    app.poll_load();
    assert_eq!(text(&app, "loaded"), "complete-1-edited while loading");
    assert_eq!(text(&app, "shown"), "shown-1-1-retained");
    assert!(app
        .scripting
        .as_ref()
        .unwrap()
        .report()
        .contains("1 script(s)"));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0);
    assert_eq!(app.browsing_history.data().entries.len(), 1);
}

#[test]
fn fragment_and_history_navigation_keep_the_loading_document_and_restore_the_target() {
    let peer = Peer::new();
    let mut app = App::new();
    app.open_address(&peer.url("/page"));
    until(&mut app, displayed);
    let request = app.pending.as_ref().unwrap().id;
    app.open_address(&peer.url("/page#tail"));
    assert_eq!(app.pending.as_ref().unwrap().id, request);
    assert_eq!(app.location.fragment.as_deref(), Some("tail"));
    app.history_move(-1);
    assert!(app.location.fragment.is_none());
    assert_eq!(app.pending.as_ref().unwrap().id, request);
    app.history_move(1);
    assert_eq!(app.location.fragment.as_deref(), Some("tail"));
    app.follow("#tail");
    peer.release();
    until(&mut app, |app| !app.is_loading());
    assert!(
        app.scroll > 1000,
        "fragment was left at its pre-image position: {}",
        app.scroll
    );
    assert_eq!(app.history.len(), 3);
    assert_eq!(app.images.len(), 1);
    let docs = peer
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, path)| path == "/page")
        .count();
    assert_eq!(docs, 1);
}

#[test]
fn stop_retains_the_interactive_page_and_replacement_discards_late_images() {
    let peer = Peer::new();
    let mut app = App::new();
    app.open_address(&peer.url("/page"));
    until(&mut app, started);
    app.stop_loading();
    assert!(!app.is_loading());
    assert_eq!(app.document.title, "Interactive page");
    assert!(app.poll_script_timer());
    assert_eq!(text(&app, "loaded"), "not loaded");
    assert_eq!(text(&app, "shown"), "not shown");
    app.open_address(&peer.url("/fresh"));
    until(&mut app, |app| !app.is_loading());
    peer.release();
    assert_eq!(app.document.title, "Fresh document");
    assert!(app.images.is_empty());
    assert_eq!(app.history.len(), 3);
    app.poll_load();
    assert_eq!(app.document.title, "Fresh document");
    assert!(app.images.is_empty() && app.next_script_timer().is_none());
}

#[test]
fn a_redirected_document_has_the_address_of_its_answer_and_so_has_a_copy() {
    let peer = Peer::new();
    for start in ["/moved-twice", "/moved-twice#part"] {
        let mut app = App::new();
        app.start_network(navigation::resolve(&peer.url(start), &Location::home()).unwrap(), NavigationKind::New, crate::http::FetchMode::Normal);
        until(&mut app, |app| !app.is_loading());
        // The fragment of the request stays when no answer names another one.
        let fragment = start.strip_prefix("/moved-twice").unwrap();
        let address = peer.url(&format!("/records?at=end{fragment}"));
        let record = format!("{address} {address} {address} windows-1252 \u{e9}");
        assert_eq!(app.document.title, format!("{record}|{record}"), "{}", app.status);
    }
}

#[test]
fn reload_of_a_displayed_post_redirect_uses_the_final_get_without_resubmission() {
    let peer = Peer::new();
    let mut app = App::new();
    app.configure_browsing_history(&app.browsing_history.policy_token(),
            crate::history::Policy {
                enabled: true,
                ..Default::default()
            },
            crate::history::now(),
        )
        .unwrap();
    let location = navigation::resolve(&peer.url("/post-redirect"), &Location::home()).unwrap();
    app.start_network_request(
        location,
        NavigationKind::New,
        crate::http::FetchMode::Normal,
        crate::http::Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: b"q=one".to_vec(),
            origin: None,
        },
    );
    until(&mut app, displayed);
    assert_eq!(app.browsing_history.data().entries.len(), 1);
    assert_eq!(
        app.browsing_history.data().entries[0].url,
        peer.url("/page")
    );
    assert!(!app.current_request.is_post());
    assert!(!app.pending.as_ref().unwrap().request.is_post());
    app.reload();
    assert!(app.resubmission.is_none());
    peer.release();
    until(&mut app, |app| !app.is_loading());
    assert_eq!(app.history.len(), 2);
    assert_eq!(app.browsing_history.data().entries.len(), 2);
    assert!(app
        .browsing_history
        .data()
        .entries
        .iter()
        .all(|entry| entry.url == peer.url("/page")));
    assert!(peer
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, path)| path == "/post-redirect")
        .all(|(method, _)| method == "POST"));
    assert_eq!(
        peer.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, _)| method == "POST")
            .count(),
        1
    );
}

#[test]
fn resource_updates_preserve_address_and_find_editing() {
    let peer = Peer::new();
    let mut app = App::new();
    app.open_address(&peer.url("/page"));
    until(&mut app, started);
    app.show_resources();
    assert!(app.view == View::Resources);
    app.key(0x46, true, false, false);
    app.paste("DISPLAY READY");
    assert!(app.focus == Focus::Find);
    assert!(app.poll_script_timer());
    assert!(app.focus == Focus::Find);
    assert_eq!(app.find.text(), "DISPLAY READY");
    app.key(0x4c, true, false, false);
    app.paste("https://typing.example/path");
    let page_scroll = app.page_scroll;
    app.scroll_by(100);
    let report_scroll = app.scroll;
    peer.release();
    until(&mut app, |app| !app.is_loading());
    assert!(app.view == View::Resources && app.focus == Focus::Address);
    assert_eq!(app.address.text(), "https://typing.example/path");
    assert_eq!(app.find.text(), "DISPLAY READY");
    assert_eq!(app.page_scroll, page_scroll);
    assert_eq!(app.scroll, report_scroll);
}

#[test]
fn deferred_load_cannot_leave_keyboard_focus_in_a_hidden_control() {
    let peer = Peer::new();
    let mut app = App::new();
    app.open_address(&peer.url("/hide"));
    until(&mut app, started);
    let entry = id(&app, "entry");
    app.focus_control(entry);
    assert!(app.focus == Focus::Control(entry));
    peer.release();
    until(&mut app, |app| !app.is_loading());
    assert!(app.focus == Focus::Page);
    assert!(!app
        .page
        .controls
        .iter()
        .any(|control| control.node == entry));
    app.text_input('x');
    assert_eq!(app.forms.controls[&entry].value.text(), "original");
}
