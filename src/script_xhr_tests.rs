//! Original real request state, native notifications, conversions and owners.
use super::*;
fn fixture(source: &str) -> (Document, Forms, Page) {
    fixture_with_markup("<html><head></head><body><p id=out>original</p></body></html>", source)
}
fn fixture_with_markup(markup: &str, source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_location(
        &crate::navigation::address(
            "https://xhr-owned.test/source",
            &crate::navigation::Location::home(),
        )
        .unwrap(),
    );
    assert_eq!(
        page.start(
            &mut doc,
            &mut forms,
            &[Script {
                node: 0,
                label: "Original native XMLHttpRequest".into(),
                source: source.into()
            }]
        )
        .errors,
        0,
        "{}",
        page.report()
    );
    (doc, forms, page)
}
fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    assert_eq!(
        page.console_eval(doc, forms, source).errors,
        0,
        "{}",
        page.report()
    );
}
#[test]
fn xhr_constructor_real_native_state_upload_descriptors_and_saved_roots() {
    fixture(
        r#"
var C=XMLHttpRequest,P=C.prototype,r=new C(),u=r.upload;
if(C.name!=='XMLHttpRequest'||C.length!==0||Object.getPrototypeOf(C)!==XMLHttpRequestEventTarget||Object.getPrototypeOf(P)!==XMLHttpRequestEventTarget.prototype||Object.getPrototypeOf(XMLHttpRequestEventTarget.prototype)!==EventTarget.prototype||Object.getPrototypeOf(r)!==P||r.constructor!==C||!(r instanceof EventTarget)||!(u instanceof XMLHttpRequestUpload)||!(u instanceof XMLHttpRequestEventTarget)||u instanceof C||r.upload!==u)throw 'genuine request ancestry';
if(Object.prototype.toString.call(r)!=='[object XMLHttpRequest]'||Object.prototype.toString.call(u)!=='[object XMLHttpRequestUpload]'||'fetch' in P||r.fetch!==undefined)throw 'real class/optional member';
if(r.readyState!==0||r.status!==0||r.statusText!==''||r.responseURL!==''||r.response!==''||r.responseText!==''||r.responseXML!==null||r.timeout!==0||r.withCredentials||r.responseType!==''||r.onload!==null)throw 'real request defaults';
for(var name of ['readyState','status','statusText','responseURL','responseText','response','upload']){var d=Object.getOwnPropertyDescriptor(P,name);if(!d||typeof d.get!=='function'||d.get.length!==0||d.set!==undefined||!d.enumerable||!d.configurable||Object.hasOwn(r,name))throw 'request readonly descriptor '+name;}
for(var pair of [['UNSENT',0],['OPENED',1],['HEADERS_RECEIVED',2],['LOADING',3],['DONE',4]]){var d=Object.getOwnPropertyDescriptor(P,pair[0]);if(C[pair[0]]!==pair[1]||r[pair[0]]!==pair[1]||d.writable||d.configurable)throw 'request constants';}
var open=P.open;r.note='ordinary';if(r.note!=='ordinary'||Object.keys(r).join(',')!=='note')throw 'request expando';delete P.open;if(r.open!==undefined||'open' in r)throw 'request ghost operation';P.open=open;
try{C();throw 'request constructor without new';}catch(e){if(e.name!=='TypeError')throw e;}for(var B of [XMLHttpRequestEventTarget,XMLHttpRequestUpload]){try{new B();throw 'illegal base constructor';}catch(e){if(e.name!=='TypeError')throw e;}}
delete window.XMLHttpRequest;var saved=new C();if(saved.constructor!==C||saved.readyState!==0)throw 'saved request constructor';
"#,
    );
}
#[test]
fn xhr_open_is_synchronous_branded_reentrant_and_preserves_actual_final_generation() {
    let (_, _, page) = fixture(
        r#"
var r=new XMLHttpRequest(),trace='',events=0;
r.onreadystatechange=function(e){events++;if(!(e instanceof Event)||e instanceof ProgressEvent||e instanceof UIEvent||!e.isTrusted||e.target!==r||e.currentTarget!==r||e.eventPhase!==2||r.readyState!==1)throw 'native open event';trace+='E';};
r.open({toString:function(){trace+='M';return 'POST';}},{toString:function(){trace+='U';return '/native#fragment';}},true);if(trace!=='MUE'||events!==1||r.readyState!==1)throw 'synchronous open conversion/event';
var untouched=0,arg={toString:function(){untouched++;return 'GET';}};try{r.open.call({},arg,arg);throw 'bad receiver';}catch(e){if(e.name!=='TypeError')throw e;}if(untouched)throw 'brand before conversion';
r.open('GET','/again');if(events!==1)throw 'duplicate OPENED event';r=new XMLHttpRequest();var reentered=false;r.onreadystatechange=function(){if(!reentered){reentered=true;r.open('GET','/inner');}};r.open('POST','/outer');if(!reentered||r.readyState!==1)throw 'native reentrant open';
var prior=r.readyState;try{r.open('TRACE','/never');throw 'forbidden method';}catch(e){if(!(e instanceof DOMException)||e.name!=='SecurityError')throw e;}if(r.readyState!==prior)throw 'open refusal changed state';
try{r.open('GET','/never',false);throw 'synchronous unsupported';}catch(e){if(!(e instanceof DOMException)||e.name!=='NotSupportedError')throw e;}
"#,
    );
    assert_eq!(
        page.state.xhr.records[1].url.as_ref().unwrap().path,
        "/inner"
    );
    assert_eq!(
        page.state.xhr.records[1].outgoing.method,
        crate::http::ScriptMethod::Get
    );
    assert!(page.state.synthetic_dispatches.is_empty());
}
#[test]
fn xhr_send_native_progress_binary_snapshot_and_abort_do_not_resurrect_queued_work() {
    let (mut doc, mut forms, mut page) = fixture(
        r#"
var r=new XMLHttpRequest(),saved,log='',bytes=new Uint8Array([9,65,66,8]),view=new Uint8Array(bytes.buffer,1,2);
r.onloadstart=function(e){saved=e;log+='start;';if(!(e instanceof ProgressEvent)||e instanceof UIEvent||!e.isTrusted||e.target!==r||e.loaded||e.total||e.lengthComputable||r.readyState!==1)throw 'native loadstart';};
r.upload.onloadstart=function(e){log+='upload;';if(!(e instanceof ProgressEvent)||!e.isTrusted||e.target!==r.upload)throw 'native upload';};
r.open('POST','/bytes');r.send(view);bytes[1]=90;if(log!=='start;upload;'||r.readyState!==1)throw 'send queues real work';
"#,
    );
    assert_eq!(page.state.xhr.pending.len(), 1);
    let request = page.state.xhr.pending.front().unwrap().clone();
    assert_eq!(request.outgoing.body, b"AB");
    assert!(request.force_preflight);
    assert!(!request
        .outgoing
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-type")));
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
r.onreadystatechange=function(e){if(r.readyState===4){if(!e.isTrusted||r.status!==0)throw 'native abort ready';log+='ready;';}};
r.onabort=function(e){if(!(e instanceof ProgressEvent)||!e.isTrusted||r.readyState!==4)throw 'native abort';log+='abort;';};r.onloadend=function(e){log+='end;';};r.abort();if(r.readyState!==0||log!=='start;upload;ready;abort;end;')throw log;
r.onloadstart=null;var got=false;r.addEventListener('loadstart',function(e){if(e===saved){got=true;if(e.isTrusted)throw 'redispatch trust';}});r.dispatchEvent(saved);if(!got)throw 'saved native event identity';
"#,
    );
    assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire));
    assert!(!page.state.xhr.records[0].sent);
    assert!(page.state.synthetic_dispatches.is_empty());
}
#[test]
fn xhr_html_document_request_serializes_native_markup_and_rewrites_charset() {
    let (_, _, page) = fixture(
        r#"
var p=document.getElementById('out');p.setAttribute('data-x','"&<>');
p.textContent='a&<>é\ud800z';
Object.defineProperty(document,'toString',{value:function(){throw 'author coercion';}});
var a=new XMLHttpRequest();a.open('POST','/first');a.send(document);
p.textContent='changed';
var b=new XMLHttpRequest();b.open('POST','/second');
b.setRequestHeader('Content-Type','text/example;charset=iso-8859-1;tag=kept');b.send(document);
"#,
    );
    let mut requests = page.state.xhr.pending.iter();
    let first = &requests.next().unwrap().outgoing;
    let second = &requests.next().unwrap().outgoing;
    assert!(requests.next().is_none());
    assert_eq!(
        first.body,
        "<html><head></head><body><p id=\"out\" data-x=\"&quot;&amp;&lt;&gt;\">a&amp;&lt;&gt;é\u{fffd}z</p></body></html>".as_bytes()
    );
    assert_eq!(
        second.body,
        b"<html><head></head><body><p id=\"out\" data-x=\"&quot;&amp;&lt;&gt;\">changed</p></body></html>"
    );
    let first_type = first.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case("content-type")).unwrap();
    let second_type = second.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case("content-type")).unwrap();
    assert_eq!(first_type.1, "text/html;charset=UTF-8");
    assert_eq!(second_type.1, "text/example;charset=UTF-8;tag=kept");
}

#[test]
fn xhr_html_document_request_admits_state_before_serialization_and_recovers() {
    let (_, _, page) = fixture(
        r#"
var xml=new Document(),r=new XMLHttpRequest(),starts=0;
try{r.send(xml);throw 'unexpected send';}catch(e){if(e.name!=='InvalidStateError')throw e;}
r.open('POST','/retry');r.onloadstart=function(){starts++;};
try{r.send(xml);throw 'unexpected XML';}catch(e){if(e.name!=='NotSupportedError')throw e;}
if(r.readyState!==1||starts!==0)throw 'refusal changed native state';
r.send(document);if(starts!==1)throw 'opened request did not recover';
for(var method of ['GET','HEAD']){
  var skip=new XMLHttpRequest();skip.open(method,'/skip');skip.send(xml);
}
"#,
    );
    let pending = &page.state.xhr.pending;
    assert_eq!(pending.len(), 3);
    assert!(!pending[0].outgoing.body.is_empty());
    for request in pending.iter().skip(1) {
        assert!(request.outgoing.body.is_empty());
        assert!(!request.outgoing.headers.iter().any(|(key, _)| key.eq_ignore_ascii_case("content-type")));
    }
}

#[test]
fn xhr_html_document_request_size_refusal_leaves_the_request_open() {
    let (mut doc, mut forms, mut page) = fixture(
        "var r=new XMLHttpRequest();r.open('POST','/retry');",
    );
    let limit = page.state.limits.host.string_bytes;
    page.begin_job();
    page.state.limits.host.string_bytes = 20;
    let error = page.runtime.execute("r.send(document);", &mut Bridge {
        doc: &mut doc, forms: &mut forms, state: &mut page.state,
    }).unwrap_err();
    assert!(error.contains("HTML request serialization exceeds"), "{error}");
    assert!(page.state.xhr.pending.is_empty());
    assert_eq!(page.state.xhr.records[0].ready, 1);
    assert!(!page.state.xhr.records[0].sent);
    page.state.limits.host.string_bytes = limit;
    run(&mut doc, &mut forms, &mut page, "r.send(document);");
    assert_eq!(page.state.xhr.pending.len(), 1);
}

#[test]
fn xhr_html_document_request_defers_template_and_svg_without_sending() {
    for markup in [
        "<html><body><template><p>cold content</p></template></body></html>",
        "<html><body><svg><circle r='1'/></svg></body></html>",
    ] {
        let (_, _, page) = fixture_with_markup(markup, r#"
var r=new XMLHttpRequest(),starts=0;r.open('POST','/retry');
r.onloadstart=function(){starts++;};
try{r.send(document);throw 'unsupported markup sent';}catch(e){if(e.name!=='NotSupportedError')throw e;}
if(r.readyState!==1||starts!==0)throw 'refusal changed request';
r.send('fresh');if(starts!==1)throw 'opened request did not recover';
"#);
        assert_eq!(page.state.xhr.pending.len(), 1);
        assert_eq!(page.state.xhr.pending[0].outgoing.body, b"fresh");
    }
}

#[test]
fn xhr_native_body_brands_snapshot_bytes_and_select_content_type() {
    let (_, _, page) = fixture(
        r#"
function post(path,body,type){
    var request=new XMLHttpRequest();
    request.open('POST',path);
    if(type)request.setRequestHeader('Content-Type',type);
    request.send(body);
}
var file=new File([new Uint8Array([0,255,13,10])],'data.bin',{type:'APPLICATION/X-FILE'});
file.toString=function(){throw 'File was coerced';};
post('/file',file);post('/blob',new Blob(['x']));
var params=new URLSearchParams('key=%E2%82%AC&key=hello+world');
params.toString=function(){throw 'URLSearchParams was coerced';};
post('/params',params);post('/override',params,'application/json; charset=latin1');
params.set('key','changed');
var form=new FormData();
form.append('item','one');form.append('item',file);
form.entries=function(){throw 'author entries';};
form.toString=function(){throw 'FormData was coerced';};
post('/form',form);
post('/custom',form,'application/custom; charset=latin1');
form.set('item','changed');
"#,
    );
    let requests = &page.state.xhr.pending;
    assert_eq!(requests.len(), 6);
    let content_type = |index: usize| {
        requests[index].outgoing.headers.iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(requests[0].outgoing.body, [0, 255, 13, 10]);
    assert_eq!(content_type(0), Some("application/x-file"));
    assert_eq!(requests[1].outgoing.body, b"x");
    assert_eq!(content_type(1), None);
    assert_eq!(requests[2].outgoing.body, b"key=%E2%82%AC&key=hello+world");
    assert_eq!(content_type(2), Some("application/x-www-form-urlencoded;charset=UTF-8"));
    assert_eq!(requests[3].outgoing.body, requests[2].outgoing.body);
    assert_eq!(content_type(3), Some("application/json;charset=UTF-8"));
    let boundary = content_type(4).unwrap().strip_prefix("multipart/form-data; boundary=").unwrap();
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"item\"\r\n\r\none\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"item\"; filename=\"data.bin\"\r\n\
         Content-Type: application/x-file\r\n\r\n"
    ).into_bytes();
    body.extend_from_slice(&[0, 255, 13, 10]);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    assert_eq!(requests[4].outgoing.body, body);
    assert_eq!(content_type(5), Some("application/custom; charset=latin1"));
}

#[test]
fn xhr_ignores_native_body_for_get_and_head_without_running_author_methods() {
    let (_, _, page) = fixture(
        r#"
var form=new FormData();
form.append('value','ignored');
form.toString=function(){throw 'FormData was coerced';};
var inactive=new XMLHttpRequest();
try { inactive.send(form); throw 'accepted an unopened request'; }
catch (error) { if(error.name!=='InvalidStateError')throw error; }
for(var method of ['GET','HEAD']){
    var request=new XMLHttpRequest();
    request.upload.onloadstart=function(){throw 'reported ignored upload';};
    request.open(method,'/ignored');
    request.send(form);
}
"#,
    );
    assert_eq!(page.state.xhr.pending.len(), 2);
    for request in &page.state.xhr.pending {
        assert!(request.outgoing.body.is_empty());
        assert!(request.outgoing.headers.is_empty());
        assert!(!request.observe_upload);
    }
}

#[test]
fn xhr_header_body_and_setter_conversion_failures_leave_native_request_state_real() {
    let (mut doc, mut forms, mut page) = fixture(
        r#"
var r=new XMLHttpRequest(),converted=0;r.open('POST','/text');r.setRequestHeader('X-Original',' first ');r.setRequestHeader('x-original',{toString:function(){converted++;return 'second';}});r.setRequestHeader('Cookie','forbidden=not-sent');
try{r.setRequestHeader('bad name','value');throw 'invalid header';}catch(e){if(!(e instanceof DOMException)||e.name!=='SyntaxError')throw e;}
r.timeout={valueOf:function(){converted++;return 4294967297;}};r.withCredentials=true;if(r.timeout!==1||!r.withCredentials)throw 'typed setters';
try{r.responseType='invalid';throw 'invalid response type';}catch(e){if(e.name!=='TypeError')throw e;}if(r.responseType!=='')throw 'refused response type changed';
r.timeout=0;r.send({toString:function(){converted++;return 'a\uD800b';}});if(converted!==3||r.readyState!==1)throw 'body conversion';
"#,
    );
    let request = page.state.xhr.pending.front().unwrap();
    assert_eq!(
        request.outgoing.body,
        "a\u{fffd}b".replace("\\u{fffd}", "\u{fffd}").as_bytes()
    );
    assert_eq!(request.credentials, crate::http::ScriptCredentials::Include);
    assert_eq!(
        request
            .outgoing
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("x-original"))
            .unwrap()
            .1,
        "first, second"
    );
    assert!(!request
        .outgoing
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("cookie")));
    run(&mut doc,&mut forms,&mut page,"try{r.setRequestHeader('X-Late','denied');throw 'late header';}catch(e){if(!(e instanceof DOMException)||e.name!=='InvalidStateError')throw e;}r.abort();");
}
#[test]
fn progress_event_genuine_constructor_defaults_brand_and_unsigned_fields() {
    fixture(
        r#"
var C=ProgressEvent,P=C.prototype,e=new C('progress',{lengthComputable:true,loaded:4294967297,total:18446744073709551616,bubbles:true});
if(Object.getPrototypeOf(C)!==Event||Object.getPrototypeOf(P)!==Event.prototype||!(e instanceof Event)||e instanceof UIEvent||e.isTrusted||!e.lengthComputable||e.loaded!==4294967297||e.total!==0||!e.bubbles||Object.prototype.toString.call(e)!=='[object ProgressEvent]')throw 'genuine progress';
var get=Object.getOwnPropertyDescriptor(P,'loaded').get;for(var value of [{},new Event('base'),new UIEvent('ui'),Object.create(P)]){try{get.call(value);throw 'progress fake';}catch(e){if(e.name!=='TypeError')throw e;}}
var zero=new C('z');if(zero.loaded||zero.total||zero.lengthComputable)throw 'progress defaults';var negative=new C('n',{loaded:-1,total:Infinity});if(negative.loaded!==18446744073709551616||negative.total)throw 'progress unsigned conversion';
"#,
    );
}

#[test]
fn xhr_owner_realms_saved_getters_and_child_network_refusal_are_genuine() {
    let (mut doc, mut forms, mut page) = fixture(
        r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,C=w.XMLHttpRequest,r=new C(),main=new XMLHttpRequest();
if(C===XMLHttpRequest||Object.getPrototypeOf(C)!==w.XMLHttpRequestEventTarget||Object.getPrototypeOf(r)!==C.prototype||r instanceof XMLHttpRequest||!(r instanceof w.EventTarget)||!(r.upload instanceof w.XMLHttpRequestUpload)||r.readyState!==0)throw 'genuine owner realm';
var get=Object.getOwnPropertyDescriptor(C.prototype,'readyState').get;if(get.call(main)!==0)throw 'same origin borrowed brand';
r.open('GET','/child');try{r.send();throw 'unimplemented child request fabricated';}catch(e){if(!(e instanceof w.DOMException)||e.name!=='NotSupportedError')throw e;}if(r.readyState!==1||r.status)throw 'refused child request changed';
"#,
    );
    assert!(page.state.xhr.pending.is_empty());
    page.set_location(
        &crate::navigation::address(
            "https://other-xhr.test/",
            &crate::navigation::Location::home(),
        )
        .unwrap(),
    );
    assert!(page
        .runtime
        .execute(
            "new C();",
            &mut Bridge {
                doc: &mut doc,
                forms: &mut forms,
                state: &mut page.state
            }
        )
        .unwrap_err()
        .contains("Foreign Window access"));
}
#[test]
fn xhr_native_copy_and_snapshot_storage_refusal_preserve_old_state_and_recover() {
    let (mut doc, mut forms, mut page) = fixture(
        "var r=new XMLHttpRequest();r.open('POST','/old');r.setRequestHeader('X-Original','kept');",
    );
    let baseline = page.state.retained;
    let generation = page.state.xhr.records[0].generation;
    let url = page.state.xhr.records[0].url.clone();
    let limit = page.state.limits.capacity.script_storage_bytes;
    page.begin_job();
    page.state.copy_work = 0;
    let mut bridge = Bridge {
        doc: &mut doc,
        forms: &mut forms,
        state: &mut page.state,
    };
    assert!(bridge
        .xhr_call(
            0x8e000000,
            "\0XHR.call.open",
            &[
                Value::String("GET".into()),
                Value::String("/refused".into())
            ],
            None
        )
        .is_err());
    assert_eq!(
        (
            page.state.retained,
            page.state.xhr.records[0].generation,
            page.state.xhr.records[0].url.clone()
        ),
        (baseline, generation, url)
    );
    assert_eq!(page.state.xhr.records[0].ready, 1);
    assert!(page.state.synthetic_dispatches.is_empty());
    page.begin_job();
    page.state.limits.capacity.script_storage_bytes = 0;
    assert!(Bridge {
        doc: &mut doc,
        forms: &mut forms,
        state: &mut page.state
    }
    .xhr_call(
        0x8e000000,
        "\0XHR.call.send",
        &[Value::String("native body".into())],
        None
    )
    .is_err());
    assert!(!page.state.xhr.records[0].sent);
    assert!(page.state.xhr.pending.is_empty());
    assert_eq!(
        page.state
            .xhr
            .used
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
    assert_eq!(page.state.retained, baseline);
    page.state.limits.capacity.script_storage_bytes = limit;
    run(
        &mut doc,
        &mut forms,
        &mut page,
        "r.send('recovered');if(r.readyState!==1)throw 'request recovery';",
    );
    assert_eq!(
        page.state.xhr.pending.front().unwrap().outgoing.body,
        b"recovered"
    );
}
#[test]
fn xhr_reentrant_body_conversion_and_mime_charset_use_the_actual_current_request() {
    let (_, _, page) = fixture(
        r#"
var r=new XMLHttpRequest(),calls=0;r.overrideMimeType('text/plain; charset="windows-1252"');r.open('POST','/outer');r.send({toString:function(){calls++;r.open('POST','/inner');r.setRequestHeader('Content-Type','application/json; charset="windows-1252"');return 'actual';}});if(calls!==1)throw 'body conversion count';
"#,
    );
    let request = page.state.xhr.pending.front().unwrap();
    assert_eq!(request.target.path, "/inner");
    assert_eq!(request.outgoing.body, b"actual");
    assert_eq!(
        request
            .outgoing
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .unwrap()
            .1,
        "application/json;charset=UTF-8"
    );
    assert_eq!(
        page.state.xhr.records[0].mime,
        "text/plain;charset=windows-1252"
    );
}

fn charset_js_string(value: &str) -> String {
    use std::fmt::Write;
    let mut source = String::from("\"");
    for unit in value.encode_utf16() {
        write!(&mut source, "\\u{unit:04x}").unwrap();
    }
    source.push('"');
    source
}

fn start_charset_request(
    doc: &mut Document,
    forms: &mut Forms,
    page: &mut Page,
    override_mime: Option<&str>,
) {
    let override_source = override_mime
        .map(|mime| format!("r.overrideMimeType({});", charset_js_string(mime)))
        .unwrap_or_default();
    run(doc, forms, page, &format!(r#"
var r=new XMLHttpRequest(),charsetTrace='',charsetLoads=0,charsetErrors=0,charsetEnds=0,charsetLoaded=-1,charsetTotal=-1,charsetComputable=false;
r.onreadystatechange=function(e){{if(!e.isTrusted||e.target!==r)throw 'native charset state event';charsetTrace+=r.readyState+';';}};
r.onload=function(e){{if(!e.isTrusted||!(e instanceof ProgressEvent))throw 'native charset load';charsetLoads++;charsetLoaded=e.loaded;charsetTotal=e.total;charsetComputable=e.lengthComputable;charsetTrace+='load;';}};
r.onerror=function(){{charsetErrors++;charsetTrace+='error;';}};
r.onloadend=function(){{charsetEnds++;charsetTrace+='end;';}};
r.open('GET','/charset');r.responseType='text';{override_source}r.send();
"#));
}

fn complete_charset_response(
    doc: &mut Document,
    forms: &mut Forms,
    page: &mut Page,
    content_type: &str,
    bytes: &[u8],
) -> Outcome {
    let request = page.take_native_request().expect("real queued charset request");
    complete_owned_response(doc, forms, page, request, content_type, bytes)
}

fn complete_owned_response(
    doc: &mut Document,
    forms: &mut Forms,
    page: &mut Page,
    request: std::sync::Arc<crate::script_request_core::Request>,
    content_type: &str,
    bytes: &[u8],
) -> Outcome {
    let response = crate::http::Response {
        document_timing: None, kind: crate::http::ResponseKind::Basic, hops: Vec::new(),
        url: request.target.clone(),
        redirected: false,
        fragment: None,
        status: 200,
        status_text: "Original".into(),
        encoded_body_bytes: bytes.len(),
        protocol: Some("HTTP/1.1"),
        request_is_post: false,
        cookie_same_site: true,
        headers: vec![
            ("Content-Type".into(), content_type.into()),
            ("Content-Length".into(), bytes.len().to_string()),
        ],
        body: bytes.to_vec(),
        events: Vec::new(),
    };
    let (used, limit) = page.native_request_storage();
    let (response, storage) = crate::script_request_core::Reply::finish(
        response, None, None, used, limit,
    ).unwrap();
    page.complete_native_request(doc, forms, crate::script_request_core::Completion {
        epoch: 0,
        request,
        delivery: crate::script_request_core::Delivery::Finished(Ok(response), Some(storage)),
    })
}

#[test]
fn xhr_html_document_selects_override_charset_and_respects_body_eligibility() {
    let (mut doc, mut forms, mut page) = fixture("");
    run(&mut doc, &mut forms, &mut page, r#"
var r=new XMLHttpRequest(),loads=0;
r.open('GET','/markup#original');
r.responseType='document';
r.onreadystatechange=function(){
    if(r.readyState===2)r.overrideMimeType('text/html; charset=windows-1252');
};
r.onload=function(){loads++;};
r.send();
"#);
    assert_eq!(complete_charset_response(&mut doc, &mut forms, &mut page,
        "application/octet-stream; charset=utf-8", b"<!doctype html><title>\x80</title>").errors, 0);
    run(&mut doc, &mut forms, &mut page, r#"
var oldDocument=r.responseXML;
if(oldDocument!==r.response||oldDocument.title!=='\u20ac'||oldDocument.characterSet!=='windows-1252'||
   oldDocument.URL!==r.responseURL+'#original'||loads!==1)throw 'MIME override after headers';
r.onreadystatechange=null;
r.open('HEAD','/empty-html');r.responseType='document';r.send();
"#);
    assert_eq!(complete_charset_response(&mut doc, &mut forms, &mut page,
        "text/html", b"").errors, 0);
    run(&mut doc, &mut forms, &mut page, r#"
if(r.response!==null||r.responseXML!==null||oldDocument.title!=='\u20ac'||loads!==2)throw 'null body';
r.open('GET','/text-html');r.responseType='';r.send();
"#);
    assert_eq!(complete_charset_response(&mut doc, &mut forms, &mut page,
        "text/html", b"<!doctype html><title>Legacy text</title>").errors, 0);
    run(&mut doc, &mut forms, &mut page, r#"
if(r.responseXML!==null||r.responseText.indexOf('Legacy text')<0||loads!==3)throw 'legacy text was parsed';
"#);
}

#[test]
fn xhr_charset_response_and_override_precedence_reach_native_completion() {
    let (mut doc, mut forms, mut page) = fixture("");
    let cases: &[(&str, Option<&str>, &[u8], &str)] = &[
        ("text/plain;charset=windows-1252", None, &[65, 0x80], "A€"),
        ("text/plain;charset=windows-1252", Some("text/plain"), &[65, 0x80], "A€"),
        ("text/plain;charset=windows-1252", Some("not a MIME type"), &[65, 0x80], "A€"),
        ("text/plain;charset=utf-8", Some("text/plain;charset=windows-1252"), &[65, 0x80], "A€"),
        ("text/plain;charset=windows-1252", Some("text/plain;charset=utf-8"), &[0xc3, 0xa9], "é"),
        ("text/plain;charset=windows-1252", Some("text/plain;charset=replacement"), b"no source text", "\u{fffd}"),
        ("text/plain;charset=utf-8", Some("text/plain;charset=\" \tSHIFT_JIS \""), &[0x82, 0xa0], "あ"),
        ("text/plain;charset=windows-1252", Some("text/plain;charset=unknown"), &[0xc3, 0xa9], "é"),
        ("text/plain;charset=windows-1252", Some("text/plain;charset=\"\""), &[0xc3, 0xa9], "é"),
        ("text/plain;charset=unknown", None, &[0xc3, 0xa9], "é"),
        ("text/plain;charset=unknown", None, &[0x80, 65], "\u{fffd}A"),
        ("text/plain;charset=\"\u{a0}windows-1252\"", None, &[0xc3, 0xa9], "é"),
        ("not a MIME type", None, &[0xc3, 0xa9], "é"),
        ("application/xml;charset=unknown", None, &[0xc3, 0xa9], "é"),
    ];
    for &(content_type, override_mime, bytes, expected) in cases {
        start_charset_request(&mut doc, &mut forms, &mut page, override_mime);
        let outcome = complete_charset_response(&mut doc, &mut forms, &mut page, content_type, bytes);
        assert_eq!(outcome.errors, 0, "{content_type}, {override_mime:?}: {}", page.report());
        run(&mut doc, &mut forms, &mut page, &format!(r#"
if(r.responseText!=={expected}||r.response!==r.responseText||r.status!==200||r.statusText!=='Original'||r.readyState!==4)throw 'charset native response';
if(r.getResponseHeader('Content-Type')!=={content_type})throw 'override changed response header';
if(charsetTrace!=='1;2;3;4;load;end;'||charsetLoads!==1||charsetErrors!==0||charsetEnds!==1)throw charsetTrace;
if(charsetLoaded!=={length}||charsetTotal!=={length}||!charsetComputable)throw 'charset byte progress';
"#, expected=charset_js_string(expected), content_type=charset_js_string(content_type), length=bytes.len()));
        assert_eq!(page.native_request_pending_count(), 0);
    }
}

#[test]
fn xhr_charset_replacement_and_bom_preserve_response_bytes_events_and_empty_body() {
    let (mut doc, mut forms, mut page) = fixture("");
    for label in ["csiso2022kr", "hz-gb-2312", "iso-2022-cn", "iso-2022-cn-ext", "iso-2022-kr", "replacement"] {
        for &(bytes, expected) in &[
            (&b"<script>not decoded</script>"[..], "\u{fffd}"),
            (&b""[..], ""),
            (&[0xef, 0xbb, 0xbf, 0xc3, 0xa9][..], "é"),
            (&[0xff, 0xfe, 65, 0][..], "A"),
            (&[0xfe, 0xff, 0, 65][..], "A"),
        ] {
            start_charset_request(&mut doc, &mut forms, &mut page, None);
            let content_type = format!("text/plain;charset={label}");
            let outcome = complete_charset_response(&mut doc, &mut forms, &mut page, &content_type, bytes);
            assert_eq!(outcome.errors, 0, "{label}: {}", page.report());
            let trace = if bytes.is_empty() { "1;2;4;load;end;" } else { "1;2;3;4;load;end;" };
            run(&mut doc, &mut forms, &mut page, &format!(r#"
if(r.responseText!=={expected}||r.response!==r.responseText||r.status!==200)throw 'replacement native response';
if(charsetTrace!=={trace:?}||charsetLoads!==1||charsetErrors!==0||charsetEnds!==1)throw charsetTrace;
if(charsetLoaded!=={length}||charsetTotal!=={length}||charsetComputable!=={computable})throw 'replacement progress counts bytes';
"#, expected=charset_js_string(expected), length=bytes.len(), computable=!bytes.is_empty()));
            let received = page.state.xhr.records.last().unwrap().response.as_ref().unwrap();
            assert_eq!(received.received_bytes, bytes.len() as u64);
            assert_eq!(received.text, expected);
            assert!(received.response.body.is_empty());
        }
    }
}

#[test]
fn xhr_charset_output_refusal_never_delivers_success_and_fresh_request_recovers() {
    let (mut doc, mut forms, mut page) = fixture("");
    start_charset_request(&mut doc, &mut forms, &mut page, None);
    let limit = page.state.limits.host.string_bytes;
    // Headers now precede decoding. Admit their native event strings while
    // refusing the independently expanding 192-byte decoded response.
    page.state.limits.host.string_bytes = 128;
    let outcome = complete_charset_response(&mut doc, &mut forms, &mut page, "text/plain;charset=windows-1252", &[0x80;64]);
    page.state.limits.host.string_bytes = limit;
    assert!(outcome.errors > 0, "output refusal must remain recorded");
    assert!(page.report().contains("Native request response storage was refused."));
    assert!(page.state.xhr.records.last().unwrap().response.is_none());
    run(&mut doc, &mut forms, &mut page, "if(charsetLoads!==0||r.status!==0||r.responseText!==''||r.readyState!==4)throw 'refused charset published success';");
    start_charset_request(&mut doc, &mut forms, &mut page, Some("text/plain"));
    let outcome = complete_charset_response(&mut doc, &mut forms, &mut page, "text/plain;charset=windows-1252", &[65, 0x80]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    run(&mut doc, &mut forms, &mut page, "if(r.responseText!=='A\\u20ac'||charsetLoads!==1||charsetErrors!==0||charsetEnds!==1)throw 'fresh charset recovery';");
}

#[test]
fn xhr_xml_default_declaration_selection_obeys_final_mime_and_encoding() {
    let (mut doc, mut forms, mut page) = fixture("");
    let bytes = b"<?xml version='1.0' encoding='Shift_JIS'?><r>\x82\xa0</r>";
    let decoded = "<?xml version='1.0' encoding='Shift_JIS'?><r>あ</r>";
    let utf8 = "<?xml version='1.0' encoding='Shift_JIS'?><r>\u{fffd}\u{fffd}</r>";
    for (content_type, override_mime, kind, expected) in [
        ("application/xml", None, "", decoded),
        ("text/xml", None, "", decoded),
        ("image/svg+xml", None, "", decoded),
        ("not a mime", None, "", decoded),
        ("application/xml;charset=unknown", None, "", decoded),
        ("text/plain", Some("application/xml"), "", decoded),
        ("application/xml;charset=utf-8", Some("text/xml;charset=unknown"), "", decoded),
        ("application/xml", None, "text", utf8),
        ("text/plain", None, "", utf8),
        ("application/xml", Some("text/plain"), "", utf8),
        ("application/xml", Some("not a mime"), "", utf8),
        ("application/xml;charset=utf-8", None, "", utf8),
        ("text/plain;charset=utf-8", Some("application/xml"), "", utf8),
    ] {
        start_charset_request(&mut doc, &mut forms, &mut page, override_mime);
        run(&mut doc, &mut forms, &mut page, &format!("r.responseType={kind:?};"));
        let outcome = complete_charset_response(&mut doc, &mut forms, &mut page, content_type, bytes);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        run(&mut doc, &mut forms, &mut page, &format!(
            "if(r.responseText!=={}||r.response!==r.responseText||r.status!==200||charsetLoads!==1||charsetLoaded!=={}||charsetTrace!=='1;2;3;4;load;end;')throw 'XML native selection';",
            charset_js_string(expected), bytes.len()));
    }
}

#[test]
fn xhr_xml_default_utf16_signatures_and_bom_use_exact_response_bytes() {
    let (mut doc, mut forms, mut page) = fixture("");
    let source = "<?xml version='1.0' encoding='UTF-16'?><r>あ</r>";
    for big in [false, true] {
        for bom in [false, true] {
            let mut bytes = Vec::new();
            if bom { bytes.extend_from_slice(if big { &[0xfe,0xff] } else { &[0xff,0xfe] }); }
            for unit in source.encode_utf16() {
                bytes.extend_from_slice(&if big { unit.to_be_bytes() } else { unit.to_le_bytes() });
            }
            start_charset_request(&mut doc, &mut forms, &mut page, None);
            run(&mut doc, &mut forms, &mut page, "r.responseType='';");
            assert_eq!(complete_charset_response(&mut doc, &mut forms, &mut page, "application/xml", &bytes).errors, 0);
            run(&mut doc, &mut forms, &mut page, &format!("if(r.responseText!=={}||charsetLoaded!=={})throw 'XML UTF16 response';", charset_js_string(source), bytes.len()));
        }
    }
}

#[test]
fn xhr_xml_default_output_refusal_preserves_failure_and_next_request_recovers() {
    let (mut doc, mut forms, mut page) = fixture("");
    let bytes=b"<?xml version='1.0' encoding='windows-1252'?><r>\x81</r>";
    start_charset_request(&mut doc,&mut forms,&mut page,None);
    run(&mut doc,&mut forms,&mut page,"r.responseType='';");
    let limit=page.state.limits.host.string_bytes;
    page.state.limits.host.string_bytes=bytes.len();
    assert!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/xml",bytes).errors>0);
    page.state.limits.host.string_bytes=limit;
    assert!(page.state.xhr.records.last().unwrap().response.is_none());
    run(&mut doc,&mut forms,&mut page,"if(r.status!==0||r.responseText!==''||charsetLoads!==0)throw 'XML refused success';");
    start_charset_request(&mut doc,&mut forms,&mut page,None);
    run(&mut doc,&mut forms,&mut page,"r.responseType='';");
    assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/xml",bytes).errors,0);
    run(&mut doc,&mut forms,&mut page,&format!("if(r.responseText!=={}||charsetLoads!==1||charsetLoaded!=={})throw 'XML recovered actual bytes';",charset_js_string("<?xml version='1.0' encoding='windows-1252'?><r>\u{81}</r>"),bytes.len()));
}

#[test]
fn xhr_headers_decoding_uses_callback_mime_and_response_type_before_text_visibility() {
    let (mut doc,mut forms,mut page)=fixture("");
    let bytes=b"<?xml version='1.0' encoding='Shift_JIS'?><r>\x82\xa0</r>";
    for (initial,kind,override_mime,expected) in [
        ("text/plain", "text", "text/plain;charset=Shift_JIS", "<?xml version='1.0' encoding='Shift_JIS'?><r>あ</r>"),
        ("text/plain", "", "application/xml", "<?xml version='1.0' encoding='Shift_JIS'?><r>あ</r>"),
        ("application/xml", "text", "application/xml", "<?xml version='1.0' encoding='Shift_JIS'?><r>\u{fffd}\u{fffd}</r>"),
        ("text/plain;charset=windows-1252", "text", "application/xml", "<?xml version='1.0' encoding='Shift_JIS'?><r>‚\u{a0}</r>"),
        ("text/plain;charset=windows-1252", "", "application/xml;charset=unknown", "<?xml version='1.0' encoding='Shift_JIS'?><r>あ</r>"),
    ] {
        start_charset_request(&mut doc,&mut forms,&mut page,None);
        run(&mut doc,&mut forms,&mut page,&format!(r#"
var headerCalls=0;
r.onreadystatechange=function(e){{if(!e.isTrusted||e.target!==r)throw 'native headers state';charsetTrace+=r.readyState+';';if(r.readyState===2){{headerCalls++;if(r.status!==200||r.getResponseHeader('Content-Type')!=={initial:?}||r.responseText!==''||r.response!=='')throw 'real headers before text';r.responseType={kind:?};r.overrideMimeType({override_mime:?});}}}};
"#));
        let outcome=complete_charset_response(&mut doc,&mut forms,&mut page,initial,bytes);
        assert_eq!(outcome.errors,0,"{}",page.report());
        run(&mut doc,&mut forms,&mut page,&format!("if(r.responseText!=={}||headerCalls!==1||charsetLoads!==1||charsetLoaded!=={}||charsetTrace!=='1;2;3;4;load;end;')throw 'headers selected actual text';",charset_js_string(expected),bytes.len()));
        assert!(page.state.xhr.records.last().unwrap().response.as_ref().unwrap().response.body.is_empty());
    }
}

#[test]
fn xhr_headers_decoding_admits_shrinking_utf16_only_after_callback_selection() {
    let (mut doc,mut forms,mut page)=fixture("");
    start_charset_request(&mut doc,&mut forms,&mut page,None);
    run(&mut doc,&mut forms,&mut page,r#"
var headerCalls=0;r.onreadystatechange=function(e){if(!e.isTrusted)throw 'native state';if(r.readyState===2){headerCalls++;r.overrideMimeType('text/plain;charset=utf-16le');}};
"#);
    let bytes:Vec<u8>=(0..500).flat_map(|_|[65,0]).collect();
    let limit=page.state.limits.host.string_bytes;page.state.limits.host.string_bytes=600;
    let outcome=complete_charset_response(&mut doc,&mut forms,&mut page,"text/plain;charset=windows-1252",&bytes);
    page.state.limits.host.string_bytes=limit;
    assert_eq!(outcome.errors,0,"{}",page.report());
    let received=page.state.xhr.records.last().unwrap().response.as_ref().unwrap();
    assert_eq!(received.text,"A".repeat(500));assert_eq!(received.received_bytes,1000);
    assert!(received.response.body.is_empty());
    run(&mut doc,&mut forms,&mut page,"if(headerCalls!==1||charsetLoads!==1||charsetLoaded!==1000)throw 'late shrinking decoder';");
}

#[test]
fn xhr_headers_decoding_reopen_or_abort_discards_body_before_decode() {
    for action in ["r.abort();", "r.open('GET','/new-generation');r.send();"] {
        let (mut doc,mut forms,mut page)=fixture("");
        start_charset_request(&mut doc,&mut forms,&mut page,None);
        run(&mut doc,&mut forms,&mut page,&format!("var switched=false;r.onreadystatechange=function(){{if(r.readyState===2&&!switched){{switched=true;{action}}}}};"));
        let limit=page.state.limits.host.string_bytes;page.state.limits.host.string_bytes=600;
        let bytes=vec![0x80;1000];
        let outcome=complete_charset_response(&mut doc,&mut forms,&mut page,"text/plain;charset=windows-1252",&bytes);
        page.state.limits.host.string_bytes=limit;
        assert_eq!(outcome.errors,0,"canceled bytes must not decode: {}",page.report());
        assert!(page.state.xhr.records[0].response.is_none());
        run(&mut doc,&mut forms,&mut page,"if(!switched||charsetLoads!==0)throw 'old generation delivery';");
        if action.contains("open") {
            assert_eq!(page.native_request_pending_count(),1);
            assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"text/plain",b"NEW").errors,0);
            run(&mut doc,&mut forms,&mut page,"if(r.responseText!=='NEW'||charsetLoads!==1)throw 'new generation recovery';");
        } else { assert_eq!(page.native_request_pending_count(),0); }
    }
}

#[test]
fn xhr_headers_decoding_microtasks_select_or_retire_before_output_admission() {
    for abort in [false,true] {
        let (mut doc,mut forms,mut page)=fixture("");
        start_charset_request(&mut doc,&mut forms,&mut page,None);
        let action=if abort { "r.abort();" } else { "r.overrideMimeType('text/plain;charset=utf-16le');" };
        run(&mut doc,&mut forms,&mut page,&format!("var selected=0;r.onreadystatechange=function(){{if(r.readyState===2)Promise.resolve().then(function(){{selected++;{action}}});}};"));
        let bytes:Vec<u8>=(0..500).flat_map(|_|[65,0]).collect();
        let limit=page.state.limits.host.string_bytes;page.state.limits.host.string_bytes=600;
        let outcome=complete_charset_response(&mut doc,&mut forms,&mut page,"text/plain;charset=windows-1252",&bytes);
        page.state.limits.host.string_bytes=limit;
        assert_eq!(outcome.errors,0,"{}",page.report());
        run(&mut doc,&mut forms,&mut page,"if(selected!==1)throw 'headers microtask count';");
        if abort {
            assert!(page.state.xhr.records[0].response.is_none());
            run(&mut doc,&mut forms,&mut page,"if(charsetLoads!==0||r.status!==0)throw 'microtask retired bytes';");
        } else {
            assert_eq!(page.state.xhr.records[0].response.as_ref().unwrap().text,"A".repeat(500));
            run(&mut doc,&mut forms,&mut page,"if(charsetLoads!==1||charsetLoaded!==1000)throw 'microtask decoder result';");
        }
    }
}


#[test]
fn xhr_binary_response_is_lazy_exact_cached_and_uses_its_receiver_realm() {
    let (mut doc, mut forms, mut page) = fixture(r#"
var r=new XMLHttpRequest(),A=ArrayBuffer,states='',loads=0;
r.responseType={toString:function(){return 'arraybuffer';}};
if(r.response!==null)throw 'nontext UNSENT value';
for(var name of ['responseText','responseXML']){try{r[name];throw 'wrong response getter '+name;}catch(e){if(!(e instanceof DOMException)||e.name!=='InvalidStateError')throw e;}}
r.onreadystatechange=function(){states+=r.readyState+';';if(r.readyState<4&&r.response!==null)throw 'early binary data';};
r.onload=function(e){loads++;if(e.loaded!==6||r.status!==200||r.readyState!==4)throw 'binary completion';};
r.open('GET','/binary');r.send();
"#);
    assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"text/plain;charset=utf-16le",&[0,255,128,65,13,10]).errors,0,"{}",page.report());
    assert!(page.state.xhr.records[0].cached_response.is_none(),"No body object is allocated until its getter is used.");
    assert!(page.state.xhr.records[0].response.as_ref().unwrap().text.is_empty());
    run(&mut doc,&mut forms,&mut page,r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow;
var borrowed=Object.getOwnPropertyDescriptor(w.XMLHttpRequest.prototype,'response').get;
var response=borrowed.call(r);if(!(response instanceof A)||Object.getPrototypeOf(response)!==A.prototype||response.byteLength!==6||response===null)throw 'genuine response buffer/realm';
var bytes=new Uint8Array(response);if(Array.from(bytes).join(',')!=='0,255,128,65,13,10')throw 'raw binary byte preservation';
bytes[1]=17;if(r.response!==response||new Uint8Array(r.response)[1]!==17)throw 'cached binary identity';
if(loads!==1||states!=='1;2;3;4;')throw 'binary native events';
var conversions=0;try{r.responseType={toString:function(){conversions++;return 'json';}};throw 'DONE setter';}catch(e){if(!(e instanceof DOMException)||e.name!=='InvalidStateError')throw e;}
try{r.responseType={toString:function(){conversions++;return 'invalid';}};throw 'invalid enum';}catch(e){if(e.name!=='TypeError')throw e;}
if(conversions!==2||r.responseType!=='arraybuffer')throw 'conversion order/state retention';
try{borrowed.call({});throw 'unbranded response';}catch(e){if(e.name!=='TypeError')throw e;}
"#);
    assert!(page.state.xhr.records[0].cached_response.is_some());
}

#[test]
fn xhr_blob_response_is_lazy_and_keeps_exact_identity_and_owner_realm() {
    let (mut doc, mut forms, mut page) = fixture(r#"
var r=new XMLHttpRequest(), NativeBlob=Blob, states='';
r.responseType='blob';
if(r.response!==null)throw 'UNSENT Blob response';
r.onreadystatechange=function(){
    states+=r.readyState+';';
    if(r.readyState<4 && r.response!==null)throw 'premature Blob response';
    if(r.readyState===2){
        r.overrideMimeType('Application/X-Final; Charset=UTF-16LE');
    }
};
Blob=function(){throw 'called user Blob';};
r.open('GET','/blob');r.send();
"#);
    let bytes = [0, 255, 128, 65, 13, 10];
    let report = complete_charset_response(
        &mut doc, &mut forms, &mut page, "text/plain;charset=utf-8", &bytes,
    );
    assert_eq!(report.errors, 0, "{}", page.report());
    let record = &page.state.xhr.records[0];
    assert!(record.cached_response.is_none());
    let received = record.response.as_ref().unwrap();
    assert_eq!(received.response.body, bytes);
    assert!(received.text.is_empty());
    run(&mut doc, &mut forms, &mut page, r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);
var getter=Object.getOwnPropertyDescriptor(frame.contentWindow.XMLHttpRequest.prototype,'response').get;
var data=getter.call(r);
if(!(data instanceof NativeBlob)||Object.getPrototypeOf(data)!==NativeBlob.prototype||
   data!==r.response||data.size!==6||data.type!=='application/x-final;charset=utf-16le')
    throw 'native identity, MIME, or realm';
if(states!=='1;2;3;4;')throw states;
try{r.responseText;throw 'read Blob as responseText';}catch(e){if(e.name!=='InvalidStateError')throw e;}
r.open('GET','/replacement');
if(r.response!==null||data.size!==6||data.type!=='application/x-final;charset=utf-16le')
    throw 'generation did not retire its cache';
"#);
    assert!(page.state.xhr.records[0].cached_response.is_none());
}

#[test]
fn xhr_blob_mime_override_copy_honors_stop_and_recovers() {
    let (mut doc, mut forms, mut page) = fixture(
        "var r=new XMLHttpRequest();r.open('GET','/blob');r.responseType='blob';r.overrideMimeType('application/x-large; tag='+'A'.repeat(9000));r.send();",
    );
    let object = page.state.xhr.pending.front().unwrap().id.receiver;
    let report = complete_charset_response(
        &mut doc, &mut forms, &mut page, "text/plain", b"response",
    );
    assert_eq!(report.errors, 0, "{}", page.report());

    let stop = crate::javascript::ExecutionInterrupt::new();
    stop.cancel();
    page.state.execution_interrupt = Some(stop);
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    let error = bridge.xhr_blob_media_type(object, 65536).unwrap_err();
    assert!(error.contains("cancelled"), "{error}");
    assert!(bridge.state.xhr.records[0].cached_response.is_none());
    bridge.state.execution_interrupt = None;
    let result = bridge.xhr_blob_media_type(object, 65536).unwrap();
    assert_eq!(result, format!("application/x-large;tag={}", "A".repeat(9000)));
    run(&mut doc, &mut forms, &mut page, "if(r.response.type!=='application/x-large;tag='+'a'.repeat(9000)||r.response.size!==8)throw 'large MIME recovery';");
}

#[test]
fn xhr_blob_retains_header_fallback_and_distinguishes_empty_from_pending() {
    for (header, expected) in [
        ("application/x-response; Charset=UTF-8", "application/x-response;charset=utf-8"),
        ("not a mime type", "text/xml"),
    ] {
        let (mut doc, mut forms, mut page) = fixture(
            "var r=new XMLHttpRequest();r.open('GET','/empty');r.responseType='blob';r.send();",
        );
        let report = complete_charset_response(&mut doc, &mut forms, &mut page, header, b"");
        assert_eq!(report.errors, 0, "{}", page.report());
        run(&mut doc, &mut forms, &mut page, &format!(
            "var data=r.response;if(!(data instanceof Blob)||data.size!==0||data!==r.response||data.type!=={expected:?})throw 'empty Blob';"
        ));
    }
}

#[test]
fn xhr_json_response_uses_intrinsic_utf8_parsing_and_retains_native_value_identity() {
    let (mut doc, mut forms, mut page)=fixture(r#"
var r=new XMLHttpRequest(),states='',loads=0,errors=0;
r.responseType='json';r.overrideMimeType('text/plain;charset=utf-16le');
r.onreadystatechange=function(){states+=r.readyState+';';if(r.readyState<4&&r.response!==null)throw 'premature JSON';};
r.onload=function(){loads++;};r.onerror=function(){errors++;};r.open('GET','/data');r.send();
JSON.parse=function(){throw 'mutable global parse invoked';};
"#);
    let bytes=b"\xef\xbb\xbf{\"name\":\"caf\xc3\xa9\",\"units\":\"\\ud800\",\"items\":[1,true,null],\"__proto__\":{\"kept\":7}}";
    assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/json;charset=windows-1252",bytes).errors,0,"{}",page.report());
    assert!(page.state.xhr.records[0].cached_response.is_none());
    run(&mut doc,&mut forms,&mut page,r#"
var value=r.response;if(value.name!=='café'||value.units.charCodeAt(0)!==55296||!Array.isArray(value.items)||value.items.length!==3||value.items[1]!==true||value.items[2]!==null)throw 'native JSON values';
if(Object.getPrototypeOf(value)!==Object.prototype||!Object.hasOwn(value,'__proto__')||value.__proto__.kept!==7)throw 'JSON own data/prototype';
value.items.push('retained');value.name='edited';if(r.response!==value||r.response.name!=='edited'||r.response.items[3]!=='retained')throw 'JSON identity retention';
if(states!=='1;2;3;4;'||loads!==1||errors!==0)throw 'JSON real request success';
try{r.responseText;throw 'JSON text access';}catch(e){if(!(e instanceof DOMException)||e.name!=='InvalidStateError')throw e;}
"#);
}

#[test]
fn xhr_json_invalid_empty_and_primitive_bodies_keep_successful_http_completion() {
    let cases: &[(&[u8], &str)] = &[
        (b"", "null"),
        (b"{not-json}", "null"),
        (b"null", "null"),
        (b"true", "true"),
        (b"false", "false"),
        (b"123.5", "123.5"),
        (b"\"scalar\"", "'scalar'"),
        (b"\"\xff\"", "'\u{fffd}'"),
        (b"\xff\xfe{\x00}\x00", "null"),
        (b"[1,]", "null"),
    ];
    for &(bytes,expected) in cases {
        let(mut doc,mut forms,mut page)=fixture(r#"
var r=new XMLHttpRequest(),loads=0,errors=0,ends=0;r.open('GET','/json');r.responseType='json';
r.onload=function(){loads++;};r.onerror=function(){errors++;};r.onloadend=function(){ends++;};r.send();
"#);
        assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/octet-stream;charset=windows-1252",bytes).errors,0,"{}",page.report());
        run(&mut doc,&mut forms,&mut page,&format!("if(r.response!=={expected}||r.response!=={expected}||r.status!==200||r.readyState!==4||loads!==1||errors!==0||ends!==1)throw 'JSON body result';"));
    }
}

#[test]
fn xhr_response_type_selected_by_headers_callback_controls_actual_byte_consumer() {
    for &(initial, selected) in &[("text","json"),("json","arraybuffer"),("arraybuffer","text")] {
        let (mut doc,mut forms,mut page)=fixture(&format!(r#"
var r=new XMLHttpRequest();r.open('GET','/switch');r.responseType={initial:?};
r.onreadystatechange=function(){{if(r.readyState===2)r.responseType={selected:?};}};r.send();
"#));
        assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/json",b"[7]").errors,0,"{}",page.report());
        let check=match selected {"json"=>"Array.isArray(r.response)&&r.response[0]===7", "arraybuffer"=>"r.response instanceof ArrayBuffer&&new Uint8Array(r.response)[0]===91",_=>"r.response==='[7]'&&r.responseText==='[7]'"};
        run(&mut doc,&mut forms,&mut page,&format!("if(!({check}))throw 'selected actual response consumer';"));
    }
}

#[test]
fn xhr_zero_length_arraybuffer_is_real_and_distinct_from_pending_or_json_null() {
    let(mut doc,mut forms,mut page)=fixture("var r=new XMLHttpRequest();r.open('GET','/empty');r.responseType='arraybuffer';r.send();");
    assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/octet-stream",b"").errors,0,"{}",page.report());
    run(&mut doc,&mut forms,&mut page,"var empty=r.response;if(!(empty instanceof ArrayBuffer)||empty.byteLength!==0||empty!==r.response)throw 'empty actual binary response';");
}

#[test]
fn xhr_arraybuffer_network_failure_keeps_error_status_and_cached_empty_body_until_reset() {
    for abort in [false,true] {
        let(mut doc,mut forms,mut page)=fixture(r#"
var r=new XMLHttpRequest(),failedBuffer,trace='',errors=0,loads=0,ends=0,aborts=0;
r.responseType='arraybuffer';r.onreadystatechange=function(){trace+=r.readyState+';';if(r.readyState<4&&r.response!==null)throw 'premature failed response';};
r.onerror=function(e){errors++;trace+='error;';if(!e.isTrusted||!(e instanceof ProgressEvent)||e.loaded!==0||e.total!==0||e.lengthComputable||r.readyState!==4||r.status!==0||r.statusText!==''||r.responseURL!==''||r.getAllResponseHeaders()!=='')throw 'network failure metadata';failedBuffer=r.response;if(!(failedBuffer instanceof ArrayBuffer)||failedBuffer.byteLength!==0||new Uint8Array(failedBuffer).length!==0||r.response!==failedBuffer)throw 'failed empty buffer identity';};
r.onload=function(){loads++;};r.onloadend=function(){ends++;trace+='end;';};r.onabort=function(){aborts++;};r.open('GET','/unavailable');r.send();
"#);
        let request=page.take_native_request().expect("Actual queued binary request");
        let outcome=page.complete_native_request(&mut doc,&mut forms,crate::script_request_core::Completion {
            epoch:0,request,delivery:crate::script_request_core::Delivery::Finished(
                Err(crate::script_request_core::Failure::Network("Owned transport failure witness".into())),None),
        });
        assert_eq!(outcome.errors,0,"{}",page.report());
        assert!(page.state.xhr.records[0].response.is_none());
        assert!(page.state.xhr.records[0].cached_response.is_some());
        run(&mut doc,&mut forms,&mut page,"if(errors!==1||loads!==0||ends!==1||aborts!==0||trace!=='1;4;error;end;'||r.response!==failedBuffer)throw 'failure is not HTTP success';");
        if abort {
            run(&mut doc,&mut forms,&mut page,"r.abort();if(r.readyState!==0||r.response!==null||aborts!==0||ends!==1)throw 'DONE abort clears failed response';");
            assert!(page.state.xhr.records[0].cached_response.is_none());
        }
        run(&mut doc,&mut forms,&mut page,"r.open('GET','/recovered');if(r.readyState!==1||r.response!==null||failedBuffer.byteLength!==0||errors!==1||ends!==1)throw 'reopen clears failed response';r.send();");
        assert!(page.state.xhr.records[0].cached_response.is_none());
        assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/octet-stream",&[5,128]).errors,0,"{}",page.report());
        run(&mut doc,&mut forms,&mut page,"if(r.status!==200||r.response===failedBuffer||Array.from(new Uint8Array(r.response)).join(',')!=='5,128'||errors!==1||loads!==1||ends!==2||aborts!==0)throw 'real recovery replaces empty failure body';");
    }
}

#[test]
fn xhr_reopen_abort_and_stale_completion_cannot_restore_old_typed_response() {
    let(mut doc,mut forms,mut page)=fixture("var r=new XMLHttpRequest();r.open('GET','/first');r.responseType='json';r.send();");
    let stale=page.take_native_request().unwrap();
    run(&mut doc,&mut forms,&mut page,"r.open('GET','/second');if(r.response!==null)throw 'reopen data';r.send();");
    assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/json",b"{\"current\":2}").errors,0,"{}",page.report());
    run(&mut doc,&mut forms,&mut page,"var current=r.response;if(current.current!==2)throw 'current JSON';");
    assert_eq!(complete_owned_response(&mut doc,&mut forms,&mut page,stale,"application/json",b"{\"stale\":1}").errors,0);
    run(&mut doc,&mut forms,&mut page,r#"
if(r.response!==current||r.response.current!==2||r.response.stale!==undefined)throw 'stale response replaced current';
r.open('GET','/third');if(r.response!==null||current.current!==2)throw 'reopen cache/retained old identity';r.responseType='arraybuffer';r.send();
"#);
    assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/octet-stream",b"new").errors,0,"{}",page.report());
    run(&mut doc,&mut forms,&mut page,"var binary=r.response;r.abort();if(r.readyState!==0||r.response!==null||new Uint8Array(binary)[0]!==110||current.current!==2)throw 'abort cache isolation';");
    assert!(page.state.xhr.records[0].cached_response.is_none());
}

#[test]
fn xhr_json_abort_during_headers_discards_body_and_refuses_late_object_publication() {
    let(mut doc,mut forms,mut page)=fixture(r#"
var r=new XMLHttpRequest(),loads=0,aborts=0;r.open('GET','/cancel');r.responseType='json';
r.onreadystatechange=function(){if(r.readyState===2){if(r.response!==null)throw 'early private data';r.abort();}};
r.onload=function(){loads++;};r.onabort=function(){aborts++;if(r.response!==null)throw 'aborted JSON data';};r.send();
"#);
    assert_eq!(complete_charset_response(&mut doc,&mut forms,&mut page,"application/json",b"{\"private\":true}").errors,0,"{}",page.report());
    run(&mut doc,&mut forms,&mut page,"if(r.readyState!==0||r.response!==null||loads!==0||aborts!==1)throw 'aborted JSON state';");
    assert!(page.state.xhr.records[0].response.is_none());
    assert!(page.state.xhr.records[0].cached_response.is_none());
}
