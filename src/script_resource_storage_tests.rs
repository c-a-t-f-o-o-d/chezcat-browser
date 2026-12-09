//! Original dynamic request ownership, admission, execution and cancellation.
use super::*;
fn page()->(Document,Forms,Page) {
    let mut doc=crate::html::parse("<html><head></head><body>Original script storage</body></html>");doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_location(&crate::navigation::Location{url:Some(crate::url::parse("https://example.test/page").unwrap().0),path:None,root:None,fragment:String::new()});
    let result=page.start(&mut doc,&mut forms,&[]);assert_eq!(result.errors,0,"{}",page.report());(doc,forms,page)
}
fn execute(page:&mut Page,doc:&mut Document,forms:&mut Forms,source:&str) {
    let result=page.console_eval(doc,forms,source);assert_eq!(result.errors,0,"{}",page.report());
}
#[test]
fn browser_dynamic_scripts_exceed_former_count_and_lifetime_bytes_with_real_execution_and_transferred_ownership() {
    let(mut doc,mut forms,mut page)=page();page.state.dynamic.script_count=usize::MAX;page.state.dynamic.source_bytes=usize::MAX;
    execute(&mut page,&mut doc,&mut forms,"var hits=0;for(var i=0;i<6000;i++){var script=document.createElement('script');script.src='/original.js';document.head.appendChild(script);}");
    let used=page.state.dynamic.pending.used.clone();let mut batch=page.take_dynamic_scripts();assert_eq!(batch.len(),6000);
    let queue_bytes=batch.capacity()*size_of::<DynamicScript>();assert!(used.load(Ordering::Acquire)>=queue_bytes);
    assert!(Arc::ptr_eq(&batch[0].policy,&batch[5999].policy));let saved=batch[0].clone();
    for request in batch.iter(){assert!(request.error.is_none());assert_eq!(request.source_limit,page.state.limits.capacity.source_bytes);}
    while let Some(request)=batch.pop_front(){let result=page.complete_dynamic_script(&mut doc,&mut forms,&request,Ok(Script{node:request.node,source:"hits++;".into(),label:"Original completed script".into()}),None);assert_eq!(result.errors,0,"{}",page.report());}
    execute(&mut page,&mut doc,&mut forms,"if(hits!==6000)throw 'real queued execution';");assert_eq!(page.state.dynamic.in_flight,0);
    assert!(used.load(Ordering::Acquire)>queue_bytes);drop(page);assert!(used.load(Ordering::Acquire)>queue_bytes);
    drop(saved);assert_eq!(used.load(Ordering::Acquire),queue_bytes);drop(batch);assert_eq!(used.load(Ordering::Acquire),0);
}
#[test]
fn browser_dynamic_script_quota_and_copy_refusal_publish_no_started_bit_or_request_and_recover() {
    let(mut doc,mut forms,mut page)=page();
    execute(&mut page,&mut doc,&mut forms,"var candidate=document.createElement('script');candidate.id='candidate';candidate.src='/candidate.js';");
    let used=page.state.dynamic.pending.used.clone();let limit=page.state.limits.host.retained_bytes;page.state.limits.host.retained_bytes=0;
    let result=page.console_eval(&mut doc,&mut forms,"document.head.appendChild(candidate);");assert_eq!(result.errors,1);
    assert_eq!(used.load(Ordering::Acquire),0);assert!(page.state.dynamic.pending.is_empty());assert!(page.state.dynamic.started.is_empty());assert_eq!(page.state.dynamic.in_flight,0);
    let node=doc.nodes.iter().position(|node|matches!(&node.kind,NodeKind::Element{id:Some(id),..} if id=="candidate")).unwrap();
    page.state.limits.host.retained_bytes=limit;page.begin_job();page.state.copy_work=0;
    assert!(Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.queue_dynamic_script(node).unwrap_err().contains("string work limit"));
    assert_eq!(used.load(Ordering::Acquire),0);assert!(page.state.dynamic.started.is_empty());assert_eq!(page.state.dynamic.in_flight,0);
    page.begin_job();Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.queue_dynamic_script(node).unwrap();assert_eq!(page.state.dynamic.pending.len(),1);
    let request=page.take_dynamic_scripts().pop_front().unwrap();let held=used.load(Ordering::Acquire);assert!(held>0);
    let clone=request.clone();page.clear_host_requests();assert_eq!(page.state.dynamic.in_flight,0);drop(page);assert!(used.load(Ordering::Acquire)>0);
    drop(request);assert!(used.load(Ordering::Acquire)>0);drop(clone);assert_eq!(used.load(Ordering::Acquire),0);
}

#[test]
fn native_navigation_keeps_classics_on_the_page_when_its_fragment_url_is_unprojected() {
    let (mut doc, mut forms, mut page) = page();
    page.set_history_context(HistoryData::Null, true, 1);
    execute(&mut page, &mut doc, &mut forms, r#"
var script=document.createElement('script');
script.src='/retained.js';
document.head.appendChild(script);
history.replaceState(null,'','/page-updated');
location.hash='new';
"#);
    let script = page.state.dynamic.pending[0].clone();
    let batch = page.take_worker_browser_requests();
    assert_eq!(batch.navigation.unwrap().target.display(), "https://example.test/page-updated#new");
    assert!(batch.recollect_scripts);
    assert!(batch.scripts.is_empty());
    assert!(Arc::ptr_eq(&page.state.dynamic.pending[0], &script));

    let mut batch = page.take_worker_browser_requests();
    assert!(!batch.recollect_scripts);
    assert!(Arc::ptr_eq(&batch.scripts.pop_front().unwrap(), &script));
    assert!(page.take_worker_browser_requests().scripts.is_empty());
}

#[test]
fn classic_script_clone_storage_refusal_is_atomic_and_retry_keeps_the_source_started() {
    let (mut doc, mut forms, mut page) = page();
    execute(&mut page, &mut doc, &mut forms,
        "var original=document.createElement('script');original.src='/original.js';document.head.appendChild(original);");
    let source = page.state.dynamic.pending[0].node;
    let padding = (page.state.dynamic.started.capacity() * 64).saturating_sub(doc.nodes.len());
    execute(&mut page, &mut doc, &mut forms,
        &format!("for(var index=0;index<{padding};index++)document.createElement('div');"));
    let count = doc.nodes.len();
    let before = page.state.dynamic.pending.used.load(Ordering::Acquire);
    let original_limit = page.state.limits.host.retained_bytes;
    page.state.limits.host.retained_bytes = before;
    page.begin_job();
    assert!(Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }
        .clone_node(node_handle(source), false).is_err());
    assert_eq!(doc.nodes.len(), count);
    assert_eq!(page.state.dynamic.pending.len(), 1);
    assert_eq!(page.state.dynamic.pending.used.load(Ordering::Acquire), before);

    page.state.limits.host.retained_bytes = original_limit;
    execute(&mut page, &mut doc, &mut forms,
        "var retry=original.cloneNode();retry.src='/repeat.js';document.head.appendChild(retry);");
    assert_eq!(doc.nodes.len(), count + 1);
    assert_eq!(page.state.dynamic.pending.len(), 1);
    let bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    assert!(bridge.dynamic_script_started(source));
    assert!(bridge.dynamic_script_started(count));
}

#[test]
fn ordered_dynamic_classics_hold_ready_results_until_the_prepared_head_finishes() {
    let (mut doc, mut forms, mut page) = page();
    execute(&mut page, &mut doc, &mut forms, r#"
var trace='';
function add(name, ordered) {
    var script=document.createElement('script');
    if(!script.async) throw 'force async';
    if(ordered) script.async=false;
    script.src='/'+name+'.js';
    script.onload=function(){trace+=' '+name+'-load';};
    script.onerror=function(){trace+=' '+name+'-error';};
    document.head.appendChild(script);
    return script;
}
var first=add('first',true), second=add('second',true), third=add('third',false);
first.async=true;
third.async=false;
document.head.removeChild(second);
"#);
    let requests = page.take_dynamic_scripts();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].order.is_some());
    assert!(requests[1].order.is_some());
    assert_eq!(requests[2].order, None);

    let script = |request: &DynamicScript, source: &str| Ok(Script {
        node: request.node, source: source.into(), label: "Original ordered fixture".into(),
    });
    let charged = Arc::new(AtomicUsize::new(0));
    let storage = Lease::new(charged.clone(), 128, 128).unwrap();
    let outcome = page.complete_dynamic_script(&mut doc, &mut forms, &requests[1],
        script(&requests[1], "if(document.currentScript!==second)throw 'prepared identity';trace+=' second';queueMicrotask(function(){trace+=' checkpoint';});"),
        Some(storage));
    assert_eq!(outcome.errors, 0);
    assert_eq!(charged.load(Ordering::Acquire), 128);
    assert_eq!(page.state.dynamic.in_flight, 3);
    execute(&mut page, &mut doc, &mut forms, "if(trace!=='')throw trace;");

    let outcome = page.complete_dynamic_script(&mut doc, &mut forms, &requests[2],
        script(&requests[2], "trace+=' third';"), None);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    execute(&mut page, &mut doc, &mut forms, "if(trace!==' third third-load')throw trace;");

    let outcome = page.complete_dynamic_script(&mut doc, &mut forms, &requests[0],
        Err("Original ordered fetch failure".into()), None);
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert_eq!(charged.load(Ordering::Acquire), 0);
    assert_eq!(page.state.dynamic.in_flight, 0);
    page.complete_dynamic_script(&mut doc, &mut forms, &requests[1],
        script(&requests[1], "trace+=' duplicate';"), None);
    execute(&mut page, &mut doc, &mut forms,
        "if(trace!==' third third-load first-error second checkpoint second-load')throw trace;");
}

#[test]
fn ordered_dynamic_classics_release_buffered_results_when_host_requests_retire() {
    let (mut doc, mut forms, mut page) = page();
    execute(&mut page, &mut doc, &mut forms, r#"
function add(name) {
    var script=document.createElement('script');
    script.setAttribute('async','');
    script.removeAttribute('async');
    if(script.async)throw 'force async survived attribute addition';
    script.src='/'+name+'.js';
    document.head.appendChild(script);
}
add('old-first');add('old-second');
"#);
    let old = page.take_dynamic_scripts();
    assert!(old[0].order.is_some() && old[1].order.is_some());
    let charged = Arc::new(AtomicUsize::new(0));
    let storage = Lease::new(charged.clone(), 128, 128).unwrap();
    let script = |request: &DynamicScript, source: &str| Ok(Script {
        node: request.node, source: source.into(), label: "Original retirement fixture".into(),
    });
    page.complete_dynamic_script(&mut doc, &mut forms, &old[1],
        script(&old[1], "document.title='stale second';"), Some(storage));
    assert_eq!(charged.load(Ordering::Acquire), 128);
    page.clear_host_requests();
    assert_eq!(charged.load(Ordering::Acquire), 0);

    execute(&mut page, &mut doc, &mut forms, "add('fresh');");
    let fresh = page.take_dynamic_scripts();
    assert_eq!(page.state.dynamic.in_flight, 1);
    page.complete_dynamic_script(&mut doc, &mut forms, &old[0],
        script(&old[0], "document.title='stale first';"), None);
    assert_eq!(page.state.dynamic.in_flight, 1);
    assert_ne!(doc.title, "stale first");
    assert_ne!(doc.title, "stale second");
    let outcome = page.complete_dynamic_script(&mut doc, &mut forms, &fresh[0],
        script(&fresh[0], "document.title='fresh';"), None);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert_eq!(page.state.dynamic.in_flight, 0);
    assert_eq!(doc.title, "fresh");
}
