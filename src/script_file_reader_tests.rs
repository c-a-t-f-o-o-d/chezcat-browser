use super::*;

fn inspect(page: &mut Page, doc: &mut Document, forms: &mut Forms, source: &str) {
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{}", page.report());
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
    inspect(&mut page, &mut doc, &mut forms, "if(seen!==1)throw 'child result not delivered';");
}
