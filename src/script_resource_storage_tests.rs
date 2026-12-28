//! Original dynamic request ownership, admission, execution and cancellation.
use super::*;
fn page()->(Document,Forms,Page) {
    let mut doc=crate::html::parse("<html><head></head><body>Original script storage</body></html>");doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_location(&crate::navigation::Location{url:Some(crate::url::parse("https://example.test/page").unwrap().0),path:None,root:None,fragment:None});
    let result=page.start(&mut doc,&mut forms,&[]);assert_eq!(result.errors,0,"{}",page.report());(doc,forms,page)
}
fn execute(page:&mut Page,doc:&mut Document,forms:&mut Forms,source:&str) {
    let result=page.console_eval(doc,forms,source);assert_eq!(result.errors,0,"{}",page.report());
}

#[test]
fn connected_inline_classic_runs_synchronously_with_nested_identity_and_microtask_order() {
    let (mut doc, mut forms, mut page) = page();
    execute(&mut page, &mut doc, &mut forms, r#"
var trace = '';
var outer = document.createElement('script');
var deferred = document.createElement('script');
var inner = document.createElement('script');
var sibling = document.createElement('script');
var external = document.createElement('script');
var batch = document.createElement('div');
var observer = new MutationObserver(function(records) {
    if (records.length !== 2 || records[0].addedNodes[0] !== batch || records[1].addedNodes[0] !== inner)
        throw 'insertion observation order';
    trace += 'O';
});
outer.defer = true;
outer.onload = function() { throw 'unexpected inline load'; };
outer.text = "if (document.currentScript !== outer || sibling.parentNode !== batch) throw 'outer identity';"
    + "trace += 'A'; document.body.appendChild(inner);"
    + "if (document.currentScript !== outer) throw 'restored outer identity';"
    + "batch.removeChild(sibling); batch.removeChild(external); trace += 'C';";
inner.text = "if (document.currentScript !== inner) throw 'inner identity';"
    + "trace += 'B'; queueMicrotask(function() {"
    + "if (document.currentScript !== null) throw 'microtask identity'; trace += 'M'; });";
sibling.text = "trace += 'S';";
batch.appendChild(outer);
batch.appendChild(sibling);
external.src = '/removed-before-preparation.js';
batch.appendChild(external);
if (trace !== '') throw 'detached execution';
observer.observe(document.body, { childList: true });
document.body.appendChild(batch);
if (document.currentScript !== null || trace !== 'ABC') throw 'synchronous: ' + trace;
document.head.appendChild(deferred);
deferred.textContent = "if (document.currentScript !== deferred) throw 'late text identity'; trace += 'D';";
document.head.removeChild(deferred);
document.head.appendChild(deferred);
deferred.text = "trace += 'repeat';";
if (trace !== 'ABCD') throw 'prepared twice';
"#);
    execute(&mut page, &mut doc, &mut forms, "if (trace !== 'ABCDOM') throw trace;");
    assert!(page.take_dynamic_scripts().is_empty());
    assert!(page.state.dynamic.mutation_candidates.is_none());
}

#[test]
fn connected_inline_classic_uses_inline_csp_and_keeps_refused_scripts_started() {
    let (mut doc, mut forms, mut page) = page();
    let mut policy = crate::csp::PolicySet::default();
    policy.add_header("script-src 'nonce-allowed' 'unsafe-eval'");
    page.state.dynamic.policy = policy;
    let outcome = page.console_eval(&mut doc, &mut forms, r#"
var inlineHits = 0;
var blocked = document.createElement('script');
blocked.text = "inlineHits += 100;";
document.head.appendChild(blocked);
blocked.setAttribute('nonce', 'allowed');
document.head.removeChild(blocked);
document.head.appendChild(blocked);
var allowed = document.createElement('script');
allowed.setAttribute('nonce', 'allowed');
allowed.text = "inlineHits += 1;";
document.head.appendChild(allowed);
var inert = document.createElement('script');
inert.type = "application/json";
inert.text = "inlineHits += 1000;";
document.head.appendChild(inert);
if (inlineHits !== 1) throw 'incorrect inline CSP or inert execution';
"#);
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert!(page.report().contains("Content Security Policy blocked an inline script"));
    assert!(page.take_dynamic_scripts().is_empty());
    execute(&mut page, &mut doc, &mut forms, "if (inlineHits !== 1) throw inlineHits;");
}

#[test]
fn connected_inline_classic_restores_the_outer_identity_after_a_script_exception() {
    let (mut doc, mut forms, mut page) = page();
    let outcome = page.console_eval(&mut doc, &mut forms, r#"
var result = '';
var script = document.createElement('script');
var text = document.createTextNode('');
script.appendChild(text);
document.body.appendChild(script);
text.data = "result += 'start'; document.body.removeChild(script);"
    + "if (document.currentScript !== script) throw 'removed identity';"
    + "throw 'inline exception';";
if (document.currentScript !== null || result !== 'start') throw 'outer caller aborted';
document.body.appendChild(script);
if (result !== 'start') throw 'duplicate attempt';
"#);
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert!(page.report().contains("Uncaught exception: inline exception"), "{}", page.report());
    assert_eq!(page.state.current_script, None);
    assert!(page.take_dynamic_scripts().is_empty());
    execute(&mut page, &mut doc, &mut forms, "if (result !== 'start') throw result;");
}

#[test]
fn removing_script_src_leaves_inline_preparation_to_a_qualifying_mutation() {
    let (mut doc, mut forms, mut page) = page();
    execute(&mut page, &mut doc, &mut forms, r#"
var hits = 0;
var script = document.createElement('script');
script.type = 'application/json';
script.src = '/inert.js';
script.text = 'hits += 100;';
document.head.appendChild(script);
script.type = 'text/javascript';
script.removeAttribute('src');
if (hits !== 0) throw 'type change or src removal prepared a script';
script.text = 'hits += 1;';
if (hits !== 1) throw hits;
"#);
    assert!(page.take_dynamic_scripts().is_empty());
}

#[test]
fn connected_script_batch_storage_refusal_precedes_insertion_and_recovers() {
    let (mut doc, mut forms, mut page) = page();
    execute(&mut page, &mut doc, &mut forms, r#"
var hits = '';
var batch = document.createElement('div');
batch.id = 'script-batch';
var first = document.createElement('script'), second = document.createElement('script');
first.text = "hits += 'A';";
second.text = "hits += 'B';";
batch.appendChild(first);
batch.appendChild(second);
"#);
    let used = page.state.dynamic.pending.used.clone();
    let limit = page.state.limits.host.retained_bytes;
    page.state.limits.host.retained_bytes = used.load(Ordering::Acquire);
    let outcome = page.console_eval(&mut doc, &mut forms, "document.body.appendChild(batch);");
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert!(page.report().contains("Script retained storage allowance exhausted."), "{}", page.report());
    assert!(page.state.dynamic.mutation_candidates.is_none());
    assert!(page.state.dynamic.started.is_empty());
    assert_eq!(used.load(Ordering::Acquire), 0);
    page.state.limits.host.retained_bytes = limit;
    execute(&mut page, &mut doc, &mut forms, r#"
if (batch.parentNode !== null || hits !== '') throw 'failed insertion changed the tree';
document.body.appendChild(batch);
if (hits !== 'AB') throw hits;
"#);
    assert_eq!(used.load(Ordering::Acquire), page.state.dynamic.started.capacity() * size_of::<u64>());
    assert!(page.take_dynamic_scripts().is_empty());
}

#[test]
fn connected_inline_source_storage_refusal_keeps_committed_tree_and_restores_current_script() {
    let (mut doc, mut forms, mut page) = page();
    execute(&mut page, &mut doc, &mut forms, r#"
var hits = 0;
var warm = document.createElement('script'), denied = document.createElement('script');
warm.text = "hits += 1;";
denied.text = "hits += 100;";
document.head.appendChild(warm);
"#);
    assert!(doc.nodes.len() <= 64, "fixture must reuse the already charged started bitmap");
    let used = page.state.dynamic.pending.used.clone();
    let before = used.load(Ordering::Acquire);
    let limit = page.state.limits.host.retained_bytes;
    page.state.limits.host.retained_bytes = before;
    let outcome = page.console_eval(&mut doc, &mut forms, r#"
document.head.appendChild(denied);
if (denied.parentNode !== document.head || hits !== 1 || document.currentScript !== null)
    throw 'source refusal changed committed state';
"#);
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert!(page.report().contains("Script retained storage allowance exhausted."), "{}", page.report());
    assert_eq!(used.load(Ordering::Acquire), before);
    page.state.limits.host.retained_bytes = limit;
    execute(&mut page, &mut doc, &mut forms, r#"
document.head.removeChild(denied);
document.head.appendChild(denied);
var retry = document.createElement('script');
retry.text = "hits += 1;";
document.head.appendChild(retry);
if (hits !== 2) throw hits;
"#);
    assert_eq!(used.load(Ordering::Acquire), before);
}
#[test]
fn browser_dynamic_scripts_exceed_former_count_and_lifetime_bytes_with_real_execution_and_transferred_ownership() {
    let(mut doc,mut forms,mut page)=page();page.state.dynamic.script_count=usize::MAX;page.state.dynamic.source_bytes=usize::MAX;
    execute(&mut page,&mut doc,&mut forms,"var hits=0;for(var i=0;i<6000;i++){var script=document.createElement('script');script.src='/original.js';document.head.appendChild(script);}");
    let used=page.state.dynamic.pending.used.clone();let mut batch=page.take_dynamic_scripts();assert_eq!(batch.len(),6000);
    let queue_bytes=batch.capacity()*size_of::<DynamicScript>();assert!(used.load(Ordering::Acquire)>=queue_bytes);
    assert!(Arc::ptr_eq(&batch[0].policy,&batch[5999].policy));let saved=batch[0].clone();
    for request in batch.iter(){assert!(request.error.is_none());assert_eq!(request.source_limit,page.state.limits.capacity.source_bytes);}
    while let Some(request)=batch.pop_front(){let result=page.complete_dynamic_script(&mut doc,&mut forms,&request,Ok(Script{node:request.node,source:"hits++;".into(),label:"Original completed script".into()}));assert_eq!(result.errors,0,"{}",page.report());}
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
fn native_navigation_keeps_resource_leases_on_the_page_until_recollection() {
    let (mut doc, mut forms, mut page) = page();
    page.set_history_context(HistoryData::Null, true, 1);
    execute(&mut page, &mut doc, &mut forms, r#"
var script=document.createElement('script');
script.src='/retained.js';
document.head.appendChild(script);
var link=document.createElement('link');
link.rel='stylesheet';
link.href='/retained.css';
document.head.appendChild(link);
var image=document.createElement('img');
image.src='/retained.png';
document.body.appendChild(image);
var xhr=new XMLHttpRequest();
xhr.open('GET','/retained-xhr');
xhr.send();
history.replaceState(null,'','/page-updated');
location.href='/page-next#new';
"#);
    let script = page.state.dynamic.pending[0].clone();
    let stylesheet = page.state.stylesheets.pending[0].clone();
    let batch = page.take_worker_browser_requests();
    assert_eq!(batch.navigation.unwrap().target.display(), "https://example.test/page-next#new");
    assert!(batch.recollect_document_work);
    assert!(batch.scripts.is_empty());
    assert!(batch.stylesheets.is_none());
    assert!(batch.images.is_none());
    assert!(batch.native.is_none());
    assert!(Arc::ptr_eq(&page.state.dynamic.pending[0], &script));
    assert!(Arc::ptr_eq(&page.state.stylesheets.pending[0], &stylesheet));
    assert_eq!(page.native_request_pending_count(), 1);

    let mut batch = page.take_worker_browser_requests();
    assert!(!batch.recollect_document_work);
    let order = batch.scripts.pop().unwrap();
    assert!(batch.scripts.is_empty());
    assert_eq!(order.number, script.number);
    assert_eq!(order.target.display(), "https://example.test/retained.js");
    assert_eq!(page.state.dynamic.asked.len(), 1);
    let (_, sheets) = batch.stylesheets.unwrap();
    assert_eq!(sheets.len(), 1);
    assert_eq!(sheets[0].target.display(), stylesheet.target.display());
    assert!(Arc::ptr_eq(&page.answered_sheet(sheets[0].number).unwrap(), &stylesheet));
    let (_, _, images) = batch.images.unwrap();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].source, "/retained.png");
    assert!(page.current_image_request(&images[0]));
    assert_eq!(batch.native.unwrap().target.display(), "https://example.test/retained-xhr");
    let empty = page.take_worker_browser_requests();
    assert!(empty.scripts.is_empty());
    assert!(empty.stylesheets.unwrap().1.is_empty());
    assert!(empty.images.unwrap().2.is_empty());
    assert!(empty.native.is_none());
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
    let charged = page.state.dynamic.answers.clone();
    let outcome = page.complete_dynamic_script(&mut doc, &mut forms, &requests[1],
        script(&requests[1], "if(document.currentScript!==second)throw 'prepared identity';trace+=' second';queueMicrotask(function(){trace+=' checkpoint';});"));
    assert_eq!(outcome.errors, 0);
    assert!(charged.load(Ordering::Acquire) >= 128);
    assert_eq!(page.state.dynamic.in_flight, 3);
    execute(&mut page, &mut doc, &mut forms, "if(trace!=='')throw trace;");

    let outcome = page.complete_dynamic_script(&mut doc, &mut forms, &requests[2],
        script(&requests[2], "trace+=' third';"));
    assert_eq!(outcome.errors, 0, "{}", page.report());
    execute(&mut page, &mut doc, &mut forms, "if(trace!==' third third-load')throw trace;");

    let outcome = page.complete_dynamic_script(&mut doc, &mut forms, &requests[0],
        Err("Original ordered fetch failure".into()));
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert_eq!(charged.load(Ordering::Acquire), 0);
    assert_eq!(page.state.dynamic.in_flight, 0);
    page.complete_dynamic_script(&mut doc, &mut forms, &requests[1],
        script(&requests[1], "trace+=' duplicate';"));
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
    let charged = page.state.dynamic.answers.clone();
    let script = |request: &DynamicScript, source: &str| Ok(Script {
        node: request.node, source: source.into(), label: "Original retirement fixture".into(),
    });
    page.complete_dynamic_script(&mut doc, &mut forms, &old[1],
        script(&old[1], "document.title='stale second';"));
    assert!(charged.load(Ordering::Acquire) >= "document.title='stale second';".len());
    page.clear_host_requests();
    assert_eq!(charged.load(Ordering::Acquire), 0);

    execute(&mut page, &mut doc, &mut forms, "add('fresh');");
    let fresh = page.take_dynamic_scripts();
    assert_eq!(page.state.dynamic.in_flight, 1);
    page.complete_dynamic_script(&mut doc, &mut forms, &old[0],
        script(&old[0], "document.title='stale first';"));
    assert_eq!(page.state.dynamic.in_flight, 1);
    assert_ne!(doc.title, "stale first");
    assert_ne!(doc.title, "stale second");
    let outcome = page.complete_dynamic_script(&mut doc, &mut forms, &fresh[0],
        script(&fresh[0], "document.title='fresh';"));
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert_eq!(page.state.dynamic.in_flight, 0);
    assert_eq!(doc.title, "fresh");
}
