//! Original ErrorEvent construction, coercion, owner and storage checks.
use super::*;
fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(
        "<html><body><div id=outer><div id=target>Original</div></div></body></html>",
    );
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_location(
        &crate::navigation::address(
            "https://error-event-owned.test/source",
            &crate::navigation::Location::home(),
        )
        .unwrap(),
    );
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}
fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let out = page.console_eval(doc, forms, source);
    assert_eq!(out.errors, 0, "{source}\n{}", page.report());
}

#[test]
fn native_inline_exception_reports_a_trusted_window_error_and_preserves_the_value() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var marker = new TypeError('original error');
var script = document.createElement('script');
var seen, trace = '';
addEventListener('error', function(event) {
    if (!(event instanceof ErrorEvent) || !event.isTrusted || !event.cancelable || event.bubbles)
        throw 'trusted error event';
    if (event.error !== marker || event.target !== window || event.currentTarget !== window)
        throw 'error identity or target';
    if (event.message !== 'TypeError: original error') throw 'original error message';
    if (event.filename !== '' || event.lineno !== 2 || event.colno < 1 || document.currentScript !== script)
        throw 'attribution';
    event.preventDefault();
    seen = event;
    trace += 'E';
});
script.text = "trace += 'B';\nthrow marker;";
document.body.appendChild(script);
trace += 'A';
if (trace !== 'BEA' || seen.currentTarget !== null || seen.error !== marker || !seen.defaultPrevented)
    throw 'event survival or synchrony';
if (document.currentScript !== null) throw 'currentScript restoration';
"#);
}

#[test]
fn native_window_onerror_uses_five_arguments_and_only_true_cancels() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var marker = new Error('legacy failure');
var count = 0, nested = 0, shouldCancel = true;
function appendThrowingScript(source) {
    var script = document.createElement('script');
    script.text = source;
    document.body.appendChild(script);
}
window.onerror = function(message, filename, line, column, error) {
    if (this !== window || arguments.length !== 5 || message !== 'Error: legacy failure'
        || typeof filename !== 'string' || line !== 1 || column < 1 || error !== marker)
        throw 'legacy error arguments';
    count++;
    return shouldCancel;
};
appendThrowingScript('throw marker;');
if (count !== 1) throw 'window handler did not run';
window.onerror = 0;
if (window.onerror !== null) throw 'primitive did not clear the callback';
window.onerror = function(message, filename, line, column, error) {
    if (arguments.length !== 5 || error !== marker) throw 'reinstalled handler';
    count++;
    return shouldCancel;
};
"#);
    let outcome = page.console_eval(&mut doc, &mut forms, r#"
shouldCancel = false;
appendThrowingScript('throw marker;');
if (count !== 2) throw 'uncanceled error aborted caller';
"#);
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert!(page.report().contains("Uncaught exception:"), "{}", page.report());
    run(&mut doc, &mut forms, &mut page, r#"
window.onerror = function(message, filename, line, column, error) {
    if (error !== marker) throw 'nested report is recursive';
    count++;
    appendThrowingScript('nested++; throw 77;');
    return true;
};
"#);
    let outcome = page.console_eval(&mut doc, &mut forms, r#"
appendThrowingScript('throw marker;');
if (count !== 3 || nested !== 1) throw 'nested error dispatch';
window.onerror = function() { count++; return true; };
appendThrowingScript('throw marker;');
if (count !== 4 || document.currentScript !== null) throw 'reporting guard did not reset';
"#);
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert!(page.report().contains("Uncaught exception: 77"), "{}", page.report());
}

#[test]
fn native_inline_error_report_refusal_preserves_the_caller_and_later_candidates() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var trace = '', reports = 0;
function appendScripts() {
    var container = document.createElement('div');
    var failing = document.createElement('script');
    var later = document.createElement('script');
    failing.text = "trace += 'F'; throw new Error('original failure');";
    later.text = "trace += 'L';";
    container.appendChild(failing);
    container.appendChild(later);
    document.body.appendChild(container);
    trace += 'A';
}

window.onerror = function() { reports++; return true; };
"#);
    let previous = page.state.limits;
    let count = page.state.created_events.len();
    page.state.limits.test_entry_arenas = true;
    page.state.limits.host.created_events = count;
    let outcome = page.console_eval(&mut doc, &mut forms, r#"
appendScripts();
if (trace !== 'FLA' || reports !== 0 || document.currentScript !== null) throw 'refusal interrupted insertion';
"#);
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert!(page.report().contains("Uncaught exception: Error: original failure"), "{}", page.report());
    assert_eq!(page.state.created_events.len(), count);
    assert!(page.state.synthetic_dispatches.is_empty());
    page.state.limits = previous;
    run(&mut doc, &mut forms, &mut page, r#"
appendScripts();
if (trace !== 'FLAFLA' || reports !== 1 || document.currentScript !== null) throw 'reporting did not recover';
"#);
}

#[test]
fn native_inline_error_snapshot_refusal_discards_the_unobserved_event() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var captures = 0;
addEventListener('error', function(event) { captures++; event.preventDefault(); }, true);
"#);
    let limit = page.state.retained_limit;
    let count = page.state.created_events.len();
    page.begin_job();
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    let token = bridge.begin_main_window_error(&Value::Null, "test refusal", "", 1, 1).unwrap().unwrap();
    assert_eq!(bridge.state.created_events.len(), count + 1);
    bridge.state.retained_limit = bridge.state.retained;
    assert!(bridge.next_synthetic_callback(token).is_err());
    assert!(bridge.finish_tracked_window_dispatch(token, false).unwrap());
    assert_eq!(bridge.state.created_events.len(), count);
    assert!(bridge.state.synthetic_dispatches.is_empty());
    bridge.state.retained_limit = limit;
    run(&mut doc, &mut forms, &mut page, r#"
var script = document.createElement('script');
script.text = 'throw null;';
document.body.appendChild(script);
if (captures !== 1) throw 'capture did not recover';
"#);
}

#[test]
fn native_listener_errors_preserve_callback_checkpoints_and_default_actions() {
    use crate::javascript::ClassicErrorVisibility::{Muted, Report};

    let mut doc = crate::html::parse(
        "<html><body><button id=button type=button>Click</button><details id=details></details></body></html>",
    );
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let button = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("button")).unwrap();
    run(&mut doc, &mut forms, &mut page, r#"
var button = document.getElementById('button'), details = document.getElementById('details');
var trace = '', reason = new Error('native click failure'), activeClick;
window.addEventListener('error', function(event) {
    if (!event.isTrusted || event.currentTarget !== window) throw 'invalid native ErrorEvent';
    if (event.error === reason) {
        if (activeClick.currentTarget !== button || activeClick.defaultPrevented) throw 'native click state';
        trace += 'E';
        event.preventDefault();
    } else if (event.error === null && event.message === 'Script error.'
        && event.filename === '' && event.lineno === 0 && event.colno === 0) {
        trace += 'R';
    } else {
        throw 'unexpected native listener error';
    }
});
"#);
    for (source, visibility) in [
        (r#"
button.addEventListener('click', function(event) {
    if (!event.isTrusted || event.currentTarget !== button) throw 'native click callback';
    activeClick = event;
    trace += 'A';
    Promise.resolve().then(function() { trace += 'M'; });
    throw reason;
});
"#, Report),
        (r#"
details.addEventListener('toggle', { handleEvent: function(event) {
    if (!event.isTrusted || event.currentTarget !== details) throw 'retained toggle callback';
    trace += 'T';
    Promise.resolve().then(function() { trace += 'U'; });
    throw new Error('hidden native toggle detail');
}});
"#, Muted),
    ] {
        page.begin_job();
        page.runtime.execute_owned_classic(
            source, visibility, None,
            &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state },
        ).unwrap();
    }
    run(&mut doc, &mut forms, &mut page, r#"
button.addEventListener('click', function(event) {
    if (event !== activeClick || event.defaultPrevented) throw 'outer click canceled';
    trace += 'B';
    document.title = trace;
});
details.addEventListener('toggle', function(event) {
    if (event.defaultPrevented) throw 'outer toggle canceled';
    trace += 'C';
    document.title = trace;
});
"#);

    page.begin_job();
    let click = page.dispatch(&mut doc, &mut forms, button, "click", true);
    assert_eq!(click.errors, 0, "{}", page.report());
    assert!(!click.prevented);
    assert_eq!(doc.title, "AEMB", "{}", page.report());

    run(&mut doc, &mut forms, &mut page, "details.open = true;");
    let toggle = page.poll_timer(&mut doc, &mut forms).expect("owned toggle task");
    assert_eq!(toggle.errors, 1, "{}", page.report());
    assert_eq!(doc.title, "AEMBTRUC", "{}", page.report());
    assert!(page.report().contains("Script error."));
    assert!(!page.report().contains("hidden native toggle detail"));
    assert!(page.state.synthetic_dispatches.is_empty());
    assert!(page.state.details_toggles.deadline().is_none());
}

#[test]
fn synchronous_listener_errors_report_in_order_without_canceling_dispatch() {
    use crate::javascript::ClassicErrorVisibility::{Muted, Report};

    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var target = document.getElementById('target'), trace = '', reports = 0;
var reason = new Error('visible listener failure');
window.addEventListener('error', function(event) {
    reports++;
    if (!event.isTrusted || !event.cancelable || event.currentTarget !== window)
        throw 'error event shape';
    if (event.error === reason && event.message === 'Error: visible listener failure') {
        trace += 'E';
        target.dispatchEvent(new Event('nested'));
    } else if (event.error === null && event.message === 'Script error.'
        && event.filename === '' && event.lineno === 0 && event.colno === 0) {
        trace += 'R';
    } else {
        throw 'unexpected listener exception';
    }
    event.preventDefault();
});
"#);
    for (source, visibility) in [
        (r#"
target.addEventListener('sample', function() {
    trace += 'A';
    throw reason;
});
target.addEventListener('nested', function() {
    trace += 'N';
    throw 'recursive listener diagnostic';
});
"#, Report),
        (r#"
var listener = { handleEvent: function(event) {
    if (this !== listener || event.currentTarget !== target) throw 'incorrect object invocation';
    trace += 'M';
    throw new Error('hidden listener detail');
}};
target.addEventListener('sample', listener);
"#, Muted),
    ] {
        page.begin_job();
        page.runtime.execute_owned_classic(
            source, visibility, None,
            &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state },
        ).unwrap();
    }
    let result = page.console_eval(&mut doc, &mut forms, r#"
target.addEventListener('sample', function(event) {
    if (event.currentTarget !== target || event.defaultPrevented) throw 'outer dispatch state';
    trace += 'B';
});
var event = new Event('sample', {cancelable: true});
if (!target.dispatchEvent(event) || event.defaultPrevented || event.currentTarget !== null)
    throw 'dispatch completion';
if (reports !== 2) throw 'wrong number of error reports';
document.title = trace;
"#);
    assert_eq!(result.errors, 1, "{}", page.report());
    assert_eq!(doc.title, "AENMRB", "{}", page.report());
    assert!(page.report().contains("recursive listener diagnostic"));
    assert!(!page.report().contains("hidden listener detail"));
}

#[test]
fn native_mutation_callback_errors_report_at_the_owning_checkpoint() {
    use crate::javascript::ClassicErrorVisibility::{Muted, Report};

    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var target = document.getElementById('target'), further = document.getElementById('outer');
var visibleReason = new Error('visible observer failure'), trace = '';
window.addEventListener('error', function(event) {
    if (!event.isTrusted || !event.cancelable || event.target !== window) throw 'error shape';
    if (event.error === visibleReason) {
        if (event.message !== 'Error: visible observer failure' || event.lineno < 1 || event.filename !== '')
            throw 'visible observer detail';
        trace += 'E';
        further.setAttribute('data-report', 'queued');
    } else if (event.error === null && event.message === 'Script error.'
        && event.filename === '' && event.lineno === 0 && event.colno === 0) {
        trace += 'R';
    } else {
        throw 'unexpected observer exception';
    }
    event.preventDefault();
});
"#);
    for (source, visibility) in [
        (r#"
var first = new MutationObserver(function(records) {
    if (records.length !== 1 || records[0].target !== target) throw 'first batch';
    trace += 'A';
    throw visibleReason;
});
first.observe(target, {attributes: true});
"#, Report),
        (r#"
var hidden = new MutationObserver(function() {
    trace += 'M';
    throw new Error('hidden observer detail');
});
hidden.observe(target, {attributes: true});
"#, Muted),
    ] {
        page.begin_job();
        page.runtime.execute_owned_classic(
            source, visibility, None,
            &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state },
        ).unwrap();
    }
    run(&mut doc, &mut forms, &mut page, r#"
var tail = new MutationObserver(function() { trace += 'B'; });
tail.observe(target, {attributes: true});
var later = new MutationObserver(function(records) {
    if (records.length !== 1 || records[0].attributeName !== 'data-report') throw 'next batch';
    trace += 'C';
    document.title = trace;
});
later.observe(further, {attributes: true});
target.setAttribute('data-main', 'one');
if (trace !== '') throw 'observer ran inside the mutation';
"#);
    assert_eq!(doc.title, "AEMRBC", "{}", page.report());
    assert!(!page.report().contains("hidden observer detail"));

    let unclassified = page.console_eval(&mut doc, &mut forms, r#"
var diagnostic = new MutationObserver(function() { throw 'unclassified observer failure'; });
diagnostic.observe(document.body, {attributes: true});
document.body.setAttribute('data-diagnostic', 'one');
"#);
    assert_eq!(unclassified.errors, 1, "{}", page.report());
    assert_eq!(doc.title, "AEMRBC", "{}", page.report());
    assert!(page.report().contains("unclassified observer failure"));
}

#[test]
fn error_event_fields_defaults_brands_usv_filename_and_saved_roots() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var C=ErrorEvent,marker={message:'real'},e=new C('error',{message:'broken',filename:'source.js',lineno:-1,colno:4294967297,error:marker,bubbles:true,cancelable:true,composed:true});
if(Object.getPrototypeOf(C)!==Event||Object.getPrototypeOf(C.prototype)!==Event.prototype||Object.getPrototypeOf(e)!==C.prototype||!(e instanceof C)||!(e instanceof Event)||e instanceof UIEvent||e instanceof CustomEvent||Object.prototype.toString.call(e)!=='[object ErrorEvent]')throw 'genuine ancestry';
if(e.message!=='broken'||e.filename!=='source.js'||e.lineno!==4294967295||e.colno!==1||e.error!==marker||!e.bubbles||!e.cancelable||!e.composed||e.isTrusted)throw 'real fields';
var d=new C('error');if(d.message!==''||d.filename!==''||d.lineno!==0||d.colno!==0||d.error!==undefined||d.bubbles||d.cancelable||d.composed||d.isTrusted)throw 'defaults';
var u=new C('error',{message:'\ud800',filename:'\ud800\udc00\ud800'});if(u.message.charCodeAt(0)!==0xd800||u.filename!=='\ud800\udc00\ufffd')throw 'DOMString versus USVString';
var g=Object.getOwnPropertyDescriptor(C.prototype,'error'),pd=Object.getOwnPropertyDescriptor(C,'prototype');if(g.set!==undefined||!g.enumerable||!g.configurable||g.get.name!=='get error'||g.get.length!==0||C.length!==1||pd.writable||pd.configurable||pd.enumerable)throw 'descriptors';
var bad=0;for(var f of [function(){C('x');},function(){new C();},function(){g.get.call({});},function(){g.get.call(new Event('x'));},function(){new C('x',3);},function(){document.createEvent('ErrorEvent');},function(){(function(){'use strict';e.error=17;})();}]){try{f();}catch(x){bad++;}}if(bad!==7||e.error!==marker)throw 'readonly brand and factory refusal';
e.initEvent('reset',false,false);if(e.message!=='broken'||e.filename!=='source.js'||e.error!==marker||e.lineno!==4294967295)throw 'base initializer preserved fields';
delete window.ErrorEvent;if(typeof ErrorEvent!=='undefined'||g.get.call(e)!==marker||!(e instanceof C))throw 'saved roots';window.ErrorEvent=17;if(!(d instanceof C))throw 'saved constructor';
"#,
    );
}
#[test]
fn error_event_dictionary_order_any_identity_and_unsigned_numeric_conversion() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var order='',marker={toString:function(){throw 'any was coerced';}},init={get bubbles(){order+='b';return false;},get cancelable(){order+='c';return true;},get composed(){order+='o';return false;},get colno(){order+='C';return {valueOf:function(){order+='N';return -1;}};},get error(){order+='e';return marker;},get filename(){order+='f';return {toString:function(){order+='F';return 'path';}};},get lineno(){order+='l';return 2;},get message(){order+='m';return {toString:function(){order+='M';return 'broken';}};}};
var e=new ErrorEvent({toString:function(){order+='T';return 'error';}},init);if(order!=='TbcoCNefFlmM'||e.error!==marker||e.colno!==4294967295||e.lineno!==2)throw 'ordered dictionary';
for(var v of [NaN,Infinity,-Infinity,4294967296])if(new ErrorEvent('x',{lineno:v,colno:v}).lineno!==0)throw 'uint32';
var later=0,bad=0;for(var v of [Symbol('s'),BigInt(1)]){try{new ErrorEvent('x',{colno:v,get error(){later++;return marker;}});}catch(x){if(!(x instanceof TypeError))throw x;bad++;}}if(bad!==2||later!==0)throw 'numeric conversion before next getter';
var exact={},caught=false;try{new ErrorEvent('x',{filename:{toString:function(){throw exact;}}});}catch(x){caught=x===exact;}if(!caught)throw 'conversion exception identity';
for(var value of [undefined,null,true,17,'text',Symbol('s'),BigInt(2),function(){return 9;}]){var n=new ErrorEvent('error',{error:value});if(n.error!==value)throw 'uncoerced any';}
"#,
    );
}
#[test]
fn error_event_synthetic_dispatch_reports_original_payload_and_cancels_normally() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var target=document.getElementById('target'),outer=document.getElementById('outer'),marker=new TypeError('real'),order='';
outer.addEventListener('error',function(e){if(!(e instanceof ErrorEvent)||e.error!==marker||e.target!==target||e.currentTarget!==outer||e.eventPhase!==3||e.isTrusted)throw 'actual propagation';order+='outer';});
target.addEventListener('error',function(e){if(e.message!=='failed'||e.filename!=='source'||e.lineno!==4||e.colno!==7||e.error!==marker)throw 'retained failure';order+='target;';e.preventDefault();});
var e=new ErrorEvent('error',{message:'failed',filename:'source',lineno:4,colno:7,error:marker,bubbles:true,cancelable:true});if(target.dispatchEvent(e)!==false||order!=='target;outer'||!e.defaultPrevented||e.currentTarget!==null||e.target!==target||e.eventPhase!==0)throw 'dispatch state';
var count=0;window.addEventListener('customerror',function(e){if(e.error!==marker||e.currentTarget!==window)throw 'window callback';count++;});if(!window.dispatchEvent(new ErrorEvent('customerror',{error:marker}))||count!==1)throw 'real window event';
"#,
    );
}
#[test]
fn error_event_child_owner_and_origin_guards() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,C=w.ErrorEvent,marker={},e=new C('error',{error:marker,message:'child'}),get=Object.getOwnPropertyDescriptor(C.prototype,'error').get;
if(C===ErrorEvent||e instanceof ErrorEvent||!(e instanceof C)||!(e instanceof w.Event)||get.call(e)!==marker||e.message!=='child')throw 'real child owner';
"#,
    );
    page.set_location(
        &crate::navigation::address(
            "https://foreign.test/",
            &crate::navigation::Location::home(),
        )
        .unwrap(),
    );
    let out = page.console_eval(&mut doc, &mut forms, "get.call(e);");
    assert_eq!(out.errors, 1, "{}", page.report());
    assert!(page.report().contains("origin") || page.report().contains("Security"));
}
#[test]
fn error_event_payload_and_backing_failures_refund_and_recover() {
    let (mut doc, mut forms, mut page) = fixture();
    let before = page.state.retained;
    let count = page.state.created_events.len();
    let limit = page.state.retained_limit;
    let copies = page.state.copy_work;
    let fields = [
        ("message", Value::String("real".into())),
        ("filename", Value::StringUnits(vec![0xd800])),
        ("error", Value::String("failure".into())),
    ];
    for allowance in [0, 256] {
        page.state.retained_limit = before + allowance;
        let result = Bridge {
            doc: &mut doc,
            forms: &mut forms,
            state: &mut page.state,
        }
        .construct_error_event(WINDOW, &[Value::String("error".into())], Some(&fields));
        assert!(result.is_err());
        assert_eq!(page.state.retained, before);
        assert_eq!(page.state.created_events.len(), count);
    }
    page.state.retained_limit = limit;
    page.state.copy_work = 0;
    assert!(Bridge {
        doc: &mut doc,
        forms: &mut forms,
        state: &mut page.state
    }
    .construct_error_event(WINDOW, &[Value::String("error".into())], Some(&fields))
    .is_err());
    assert_eq!(page.state.retained, before);
    assert_eq!(page.state.created_events.len(), count);
    page.state.copy_work = copies;
    run(&mut doc,&mut forms,&mut page,"var e=new ErrorEvent('error',{message:'recovered',error:17});if(e.error!==17||e.message!=='recovered')throw 'recovery';");
}
