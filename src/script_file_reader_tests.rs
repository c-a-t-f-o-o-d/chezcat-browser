use super::*;

fn inspect(page: &mut Page, doc: &mut Document, forms: &mut Forms, source: &str) {
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

#[test]
fn file_reader_packaging_converts_then_admits_and_preserves_exact_bytes() {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, r#"
var reader=new FileReader(), output=[], conversions=0;
var single=new Blob([new Uint8Array([128])],{type:'text/plain;charset=windows-1252'});
var malformed=new Blob([new Uint8Array([128])],{type:'text/plain;charset=no-label'});
var bom=new Blob([new Uint8Array([255,254,65,0])],{type:'text/plain;charset=windows-1252'});
var binary=new File([new Uint8Array([0,128,255])],'sample');
var label={toString:function(){conversions++;return ' UTF-8 ';}};
function expectError(call,name) {
    try {call();} catch(error) {if(error.name===name)return;throw error;}
    throw 'missing '+name;
}
expectError(function(){reader.readAsText({},label);},'TypeError');
if(conversions!==0)throw 'converted label before Blob brand';
reader.readAsBinaryString(binary);
expectError(function(){reader.readAsText(single,label);},'InvalidStateError');
expectError(function(){reader.readAsText(single,Symbol());},'TypeError');
if(conversions!==1||reader.result!==null)throw 'conversion ordering';
var cases=[
    function(){reader.readAsText(single);},
    function(){reader.readAsText(single,label);},
    function(){reader.readAsText(single,'unknown');},
    function(){reader.readAsText(single,'\ud800');},
    function(){reader.readAsText(malformed);},
    function(){reader.readAsText(bom,'utf-8');},
    function(){reader.readAsDataURL(new Blob(['x'],{type:'Text/Plain;charset=utf-8'}));},
    function(){reader.readAsDataURL(new Blob([]));},
    function(){reader.readAsDataURL(binary);},
    function(){reader.readAsDataURL(new Blob(['x'],{type:'text/plain;p="a,b#c"'}));}
];
reader.onload=function(){
    if(typeof reader.result!=='string'||reader.error!==null||reader.readyState!==reader.DONE)
        throw 'invalid completion value';
    output.push(reader.result);
};
reader.onloadend=function(){
    var next=cases.shift();
    if(next){next();if(reader.result!==null)throw 'prior result retained';}
};
"#);
    for _ in 0..32 {
        let Some(ticket) = page.next_fetch_body_read() else { break };
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms, r#"
if(output.length!==11||cases.length!==0||conversions!==2)throw 'incomplete read sequence';
if(output[0].length!==3||output[0].charCodeAt(0)!==0||
   output[0].charCodeAt(1)!==128||output[0].charCodeAt(2)!==255)throw 'binary code units';
if(output.slice(1,7).join()!=='\u20ac,\ufffd,\u20ac,\u20ac,\ufffd,A')throw 'encoding '+output;
if(output[7]!=='data:text/plain;charset=utf-8;base64,eA=='||
   output[8]!=='data:;base64,'||output[9]!=='data:;base64,AID/'||
   output[10]!=='data:text/plain;p=a%2Cb%23c;base64,eA==')throw 'data URL serialization '+output;
reader.abort();
if(reader.readyState!==reader.DONE||reader.result!==null)throw 'completed string still exposed';
"#);
}

#[test]
fn file_reader_data_url_limit_retires_staged_bytes_and_allows_another_read() {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut limits = crate::javascript::limits::BROWSER;
    limits.capacity.string_bytes = 64 * 1024;
    let mut page = Page::with_limits(limits);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, r#"
var reader=new FileReader(), loads=0, ends=0;
reader.onload=function(){loads++;};
reader.onloadend=function(){ends++;};
reader.readAsDataURL(new Blob([new Uint8Array(64*1024)]));
"#);
    let mut faults = 0;
    while let Some(ticket) = page.next_fetch_body_read() {
        faults += page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors;
    }
    assert_eq!(faults, 1, "{}", page.report());
    assert!(page.report().contains("String limit reached (64 KiB)"), "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, r#"
if(reader.readyState!==reader.DONE||reader.result!==null||loads!==0||ends!==0)
    throw 'refused data URL is still active';
reader.readAsText(new Blob(['recovered']));
"#);
    while let Some(ticket) = page.next_fetch_body_read() {
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms,
        "if(reader.result!=='recovered'||loads!==1||ends!==1)throw 'read did not recover';");
}

#[test]
fn file_reader_fatal_callback_cancels_abandoned_microtasks() {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let limits = crate::javascript::limits::Limits {
        copy_bytes: 2 * 1024 * 1024,
        ..crate::javascript::limits::BROWSER
    };
    let mut page = Page::with_limits(limits);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, r#"
var reader=new FileReader(), started=0, abandoned=0;
reader.onloadstart=function(){
    started++;
    Promise.resolve().then(function(){abandoned++;});
    'x'.repeat(4*1024*1024);
};
reader.readAsArrayBuffer(new Blob(['x']));
"#);
    let ticket = page.next_fetch_body_read().unwrap();
    assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 1, "{}", page.report());
    assert!(page.report().contains("String/copy work limit"), "{}", page.report());
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms, r#"
if(started!==1||abandoned!==0||reader.readyState!==reader.DONE||reader.result!==null)
    throw 'abandoned read or callback';
reader.onloadstart=null;
reader.readAsArrayBuffer(new Blob(['ok']));
"#);
    while let Some(ticket) = page.next_fetch_body_read() {
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms, "if(reader.result.byteLength!==2||abandoned!==0)throw 'recovery';");
}

#[test]
fn file_reader_abort_and_document_retirement_keep_other_reads_ordered() {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    let outcome = page.start(&mut doc, &mut forms, &[Script {
        node: 0,
        label: "FileReader retirement fixture".into(),
        source: r#"
var reader=new FileReader(), log=[], input=new Blob([new Uint8Array(4097)]);
reader.onabort=function(e){
    if(this!==reader||!e.isTrusted||reader.readyState!==reader.DONE||reader.result!==null)
        throw 'abort state';
    log.push('abort');
};
reader.onloadend=function(){log.push('end');};
reader.onload=function(){throw 'unexpected load';};
reader.readAsArrayBuffer(input);
input.slice(4096).arrayBuffer().then(function(result){
    if(result.byteLength!==1)throw 'independent read';
    log.push('other');
});
"#.into(),
    }]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    let stale = page.next_fetch_body_read().unwrap();
    inspect(&mut page, &mut doc, &mut forms, "reader.abort();if(log.join()!=='abort,end')throw log.join();");
    let other = page.next_fetch_body_read().unwrap();
    assert_ne!(stale, other);
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, stale).is_none());
    assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, other).unwrap().errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, r#"
if(log.join()!=='abort,end,other')throw log.join();
reader.readAsArrayBuffer(input);
reader.onloadstart=function(){log.push('start');};
reader.onprogress=function(e){
    if(!e.isTrusted||!e.lengthComputable||e.loaded!==4097||e.total!==4097)
        throw 'bounded progress';
    log.push('progress');
};
"#);
    for step in 0..2 {
        if step == 1 { std::thread::sleep(std::time::Duration::from_millis(60)); }
        let ticket = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    let retired = page.next_fetch_body_read().unwrap();
    page.retire_closed_document(&mut doc, &mut forms);
    assert!(page.next_fetch_body_read().is_none());
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, retired).is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(log.join()!=='abort,end,other,start,progress')throw log.join();");
}

#[test]
fn file_reader_unobserved_events_and_disconnected_child_work_retire() {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    let origin = crate::navigation::address(
        "https://example.test/parent/page", &crate::navigation::Location::home(),
    ).unwrap();
    page.set_location(&origin);
    page.set_resource_base(&origin);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    let start_events = page.state.created_events.len();
    inspect(&mut page, &mut doc, &mut forms, r#"
var silent=new FileReader();
silent.readAsArrayBuffer(new Blob(['raw']));
"#);
    for _ in 0..2 {
        let ticket = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    assert!(page.next_fetch_body_read().is_none());
    assert_eq!(page.state.created_events.len(), start_events);
    inspect(&mut page, &mut doc, &mut forms, r#"
if(silent.result.byteLength!==3)throw 'silent result';
var frame=document.createElement('iframe'), gone=document.createElement('iframe'), seen=0;
frame.setAttribute('hidden','');
gone.setAttribute('hidden','');
document.body.appendChild(frame);
document.body.appendChild(gone);
var owner=frame.contentWindow, goneOwner=gone.contentWindow;
var child=new owner.FileReader(), discarded=new goneOwner.FileReader();
child.addEventListener('load',function(e){
    if(!(e instanceof owner.ProgressEvent)||!(this instanceof owner.FileReader)||
       !(child.result instanceof owner.ArrayBuffer)||new Uint8Array(child.result)[0]!==81)
        throw 'child realm';
    seen++;
});
discarded.addEventListener('loadstart',function(){throw 'disconnected owner received loadstart';});
discarded.readAsArrayBuffer(new Blob(['gone']));
child.readAsArrayBuffer(new Blob(['Q']));
document.body.removeChild(gone);
"#);
    for _ in 0..3 {
        let ticket = page.next_fetch_body_read().unwrap();
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms, r#"
if(seen!==1)throw 'child result not delivered';
var saved=new owner.FileReader();
saved.readAsText(new Blob(['saved result']));
"#);
    while let Some(ticket) = page.next_fetch_body_read() {
        assert_eq!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap().errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms, r#"
document.body.removeChild(frame);
if(saved.result!=='saved result')throw 'detachment lost a live reader result';
saved.abort();
if(saved.result!==null)throw 'detached reader abort did not release the result';
"#);
}
