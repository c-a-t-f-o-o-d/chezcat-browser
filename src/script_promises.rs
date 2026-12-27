//! Promise jobs belong to the displayed document and drain only when the host
//! has returned from an ordinary script or callback. A checkpoint never resets
//! execution, retained-value, copy, host-work or startup aggregate allowances.

use super::*;

impl Page {
    pub(super) fn microtask_checkpoint(&mut self, doc: &mut Document, forms: &mut Forms) -> bool {
        // Fatal execute/invoke exits may already have discarded the VM queue.
        // A host selection must never outlive its missing stable-state job.
        if self.state.media_changes.pending.is_some() && !self.runtime.has_queued_microtasks(){self.cancel_media_selection();}
        if !self.state.enabled || !doc.scripting_enabled {
            self.runtime.discard_microtasks();
            self.runtime.clear_rejection_notifications();
            self.cancel_media_selection();
            return false;
        }
        self.choose_images(doc, forms);
        match self.runtime.microtask_checkpoint(&mut Bridge {
            doc,
            forms,
            state: &mut self.state,
        }) {
            Ok(diagnostics) => {
                for diagnostic in diagnostics {
                    self.state.error("Microtask", &diagnostic);
                }
                self.choose_images(doc, forms);
                self.schedule_time_events(doc, forms);
                self.schedule_fonts();
                true
            }
            Err(error) => {self.cancel_media_selection();self.state.error("Microtask checkpoint", &error);false},
        }
    }

    /// Run what an interruption has left, before other tasks.
    pub(super) fn poll_interrupted_microtasks(&mut self, doc: &mut Document, forms: &mut Forms, now: Instant) -> Option<Outcome> {
        self.runtime.interrupted_microtasks().filter(|due| *due <= now && !self.execution_interrupted())?;
        self.begin_job();
        let before = self.state.errors;
        self.microtask_checkpoint(doc, forms);
        Some(Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        })
    }

    pub(super) fn poll_rejection_notification(
        &mut self, doc: &mut Document, forms: &mut Forms, now: Instant,
    ) -> Option<Outcome> {
        if self.state.retiring {
            self.runtime.clear_rejection_notifications();
            return None;
        }
        self.runtime.rejection_notification_deadline().filter(|due| *due <= now)?;
        self.begin_job();
        let mut task = self.runtime.take_rejection_notification(now)?;
        let before = self.state.errors;
        loop {
            if let Err(error) = self.state.work(1) {
                self.state.error(task.name(), &error);
                self.discard_rejection_batch_tail(task.ends_task, now);
                break;
            }
            let event = self.runtime.rejection_notification_reason(task).map(|reason| {
                Bridge { doc, forms, state: &mut self.state }.begin_main_window_rejection_event(
                    task.name(), !task.handled, task.promise, reason,
                )
            });
            match event {
                Some(Ok(Some(token))) => {
                    match self.run_retained_event_with_payload(
                        doc, forms, task.name(), token, Some(Value::Object(task.promise)),
                    ) {
                        Ok(default_allowed) if !task.handled => {
                            if default_allowed {
                                let message = self.runtime.rejection_notification_diagnostic(task.promise);
                                self.state.error(task.name(), &message);
                            }
                            self.runtime.retain_outstanding_rejection(task.promise);
                        }
                        Ok(_) => {}
                        Err(error) => self.state.error(task.name(), &error),
                    }
                }
                Some(Err(error)) => self.state.error(task.name(), &error),
                Some(Ok(None)) | None => {}
            }
            if self.runtime.invocation_failed_fatally() {
                self.discard_rejection_batch_tail(task.ends_task, now);
                break;
            }
            if task.ends_task {
                break;
            }
            let Some(next) = self.runtime.take_rejection_notification(now) else {
                break;
            };
            task = next;
        }
        Some(Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        })
    }

    fn discard_rejection_batch_tail(&mut self, mut end: bool, now: Instant) {
        while !end {
            let Some(task) = self.runtime.take_rejection_notification(now) else { break };
            end = task.ends_task;
        }
    }
}

#[cfg(test)]
#[path = "script_interrupted_microtasks_tests.rs"]
mod interrupted_microtasks_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_runtime_diagnostic_report_reserves_space_with_full_logs_and_unicode_errors() {
        let (mut doc,mut forms,mut page,outcome)=make_page("<p></p>",&[]);
        assert_eq!(outcome.errors,0);
        page.runtime.define_global("diagnosticMessage",Value::String("\u{10ffff}".repeat(1000))).unwrap();
        let outcome=page.console_eval(&mut doc,&mut forms,"for(var i=0;i<12;i++){try{throw Error(diagnosticMessage);}catch(e){}}for(var j=0;j<6;j++)Promise.reject(Error(diagnosticMessage)).catch(function(){});");
        assert_eq!(outcome.errors,0,"{}",page.report());
        for _ in 0..MAX_LOG_LINES { page.state.log(&"x".repeat(MAX_LOG_LINE)); }
        let errors=page.error_count();
        let report=page.report();
        assert!(report.len()<=MAX_LOG_BYTES+1024,"{} bytes",report.len());
        assert!(report.contains("Further caught native Error samples omitted: 4"));
        assert!(report.contains("rejected=6 (handled=6, reported=0)"));
        assert_eq!(report,page.report());
        assert_eq!(page.error_count(),errors);
    }

    fn make_page(markup: &str, sources: &[&str]) -> (Document, Forms, Page, Outcome) {
        let mut doc = crate::html::parse(markup);
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let scripts: Vec<_> = sources
            .iter()
            .enumerate()
            .map(|(node, source)| Script {
                node,
                source: (*source).into(),
                label: format!("promise fixture {node}").into(),
            })
            .collect();
        let mut page = Page::for_test();
        let location = crate::navigation::address(
            "http://127.0.0.1:1/promise-fixture",
            &crate::navigation::Location::home(),
        )
        .unwrap();
        page.set_location(&location);
        page.set_resource_base(&location);
        let outcome = page.start(&mut doc, &mut forms, &scripts);
        (doc, forms, page, outcome)
    }

    fn run_classified_promise_script(
        page: &mut Page, doc: &mut Document, forms: &mut Forms, source: &str,
        visibility: crate::javascript::ClassicErrorVisibility,
    ) {
        page.begin_job();
        page.runtime.execute_owned_classic(
            source, visibility, None, &mut Bridge { doc, forms, state: &mut page.state },
        ).unwrap();
        assert!(page.microtask_checkpoint(doc, forms), "{}", page.report());
    }

    fn poll_next_promise_task(page: &mut Page, doc: &mut Document, forms: &mut Forms) -> Outcome {
        let deadline = page.next_queued_timer_deadline().expect("an owning document task");
        page.poll_timer_at(doc, forms, deadline).expect("poll the exact next deadline")
    }

    #[test]
    fn main_window_rejection_notifications_preserve_batch_order_identity_and_late_handling() {
        use crate::javascript::ClassicErrorVisibility::Report;
        let (mut doc, mut forms, mut page, _) = make_page("<p></p>", &[]);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var trace = '', rejectA, rejectB, reasonA = new Error('A'), reasonB = {};
var b = new Promise(function(resolve, reject) { rejectB = reject; });
var a = new Promise(function(resolve, reject) { rejectA = reject; });
var handled = function(event) {
    if (!(event instanceof PromiseRejectionEvent) || event.target !== window || !event.isTrusted
        || event.cancelable || event.promise !== a || event.reason !== reasonA) throw 'late event fields';
    event.preventDefault();
    if (event.defaultPrevented) throw 'late event was canceled';
    document.title = trace + 'H';
};
window.onrejectionhandled = handled;
if (window.onrejectionhandled !== handled || !('onunhandledrejection' in window)) throw 'Window event handlers';
window.onunhandledrejection = function(event) {
    if (!(event instanceof PromiseRejectionEvent) || event.target !== window || event.currentTarget !== window
        || !event.isTrusted || !event.cancelable || event.bubbles) throw 'unhandled event fields';
    if (event.promise === a && event.reason === reasonA) {
        trace += 'A';
        queueMicrotask(function() { trace += 'm'; });
        setTimeout(function() { a.catch(function() {}); }, 0);
    } else if (event.promise === b && event.reason === reasonB) {
        trace += 'B';
        b.catch(function() {});
    } else throw 'unexpected rejection or changed identity';
    event.preventDefault();
    document.title = trace;
};
rejectA(reasonA);
rejectB(reasonB);
var early = Promise.reject('handled by a microtask');
queueMicrotask(function() { early.catch(function() {}); trace += 'Q'; });
var beforeDispatch = Promise.reject('handled after the checkpoint');
document.title = 'script';
"#, Report);
        assert_eq!(doc.title, "script");
        run_classified_promise_script(
            &mut page, &mut doc, &mut forms, "beforeDispatch.catch(function() {});", Report,
        );
        assert_eq!(poll_next_promise_task(&mut page, &mut doc, &mut forms).errors, 0, "{}", page.report());
        assert_eq!(doc.title, "QAmB");
        assert_eq!(poll_next_promise_task(&mut page, &mut doc, &mut forms).errors, 0, "{}", page.report());
        assert_eq!(doc.title, "QAmB");
        assert_eq!(poll_next_promise_task(&mut page, &mut doc, &mut forms).errors, 0, "{}", page.report());
        assert_eq!(doc.title, "QAmBH");
        assert!(page.next_queued_timer_deadline().is_none());
    }

    #[test]
    fn main_window_rejection_notifications_refuse_muted_and_retire_before_unload() {
        use crate::javascript::ClassicErrorVisibility::{Muted, Report};
        let (mut doc, mut forms, mut page, _) = make_page("<p></p>", &[]);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
window.addEventListener('unhandledrejection', function() { document.title = 'unexpected'; });
window.addEventListener('unload', function() { Promise.reject('retiring'); });
document.title = 'original';
"#, Report);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, "Promise.reject('muted secret');", Muted);
        assert!(page.next_queued_timer_deadline().is_none());
        let report = page.report();
        assert!(!report.contains("muted secret"), "{report}");
        assert!(report.contains("reason=[muted]"), "{report}");

        run_classified_promise_script(&mut page, &mut doc, &mut forms, "Promise.reject('outgoing');", Report);
        let deadline = page.next_queued_timer_deadline().unwrap();
        page.retire_closed_document(&mut doc, &mut forms);
        assert_eq!(doc.title, "original");
        assert!(page.poll_timer_at(&mut doc, &mut forms, deadline).is_none());
        assert!(page.next_queued_timer_deadline().is_none());
        assert!(!page.report().contains("Unhandled Promise rejection: outgoing"));
    }

    #[test]
    fn main_window_rejection_notifications_recover_after_host_event_storage_refusal() {
        use crate::javascript::ClassicErrorVisibility::Report;
        let (mut doc, mut forms, mut page, _) = make_page("<p></p>", &[]);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
window.addEventListener('unhandledrejection', function(event) { document.title = event.reason; });
Promise.reject('refused');
"#, Report);
        let limit = page.state.retained_limit;
        page.state.retained_limit = page.state.retained;
        assert_eq!(poll_next_promise_task(&mut page, &mut doc, &mut forms).errors, 1, "{}", page.report());
        assert_ne!(doc.title, "refused");
        assert!(page.next_queued_timer_deadline().is_none());

        page.state.retained_limit = limit;
        run_classified_promise_script(&mut page, &mut doc, &mut forms, "Promise.reject('recovered');", Report);
        assert_eq!(poll_next_promise_task(&mut page, &mut doc, &mut forms).errors, 1, "{}", page.report());
        assert_eq!(doc.title, "recovered");
        assert!(page.report().contains("Unhandled Promise rejection: recovered"));
        assert!(page.next_queued_timer_deadline().is_none());
    }

    #[test]
    fn main_window_rejection_notifications_keep_muting_through_implicit_exception_forwarding() {
        use crate::javascript::ClassicErrorVisibility::{Muted, Report};
        let (mut doc, mut forms, mut page, _) = make_page("<p></p>", &[]);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var original = new Error('restricted executor reason');
function mutedExecutor() { throw original; }
"#, Muted);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var forbidden = 0;
window.addEventListener('unhandledrejection', function() { forbidden++; });
var direct = new Promise(mutedExecutor);
var forwarded = new Promise(mutedExecutor).then();
var finallyForwarded = new Promise(mutedExecutor).finally(function() {});
var awaited = (async function() { await new Promise(mutedExecutor); })();
var nativeForwarded = Promise.all([new Promise(mutedExecutor)]);
"#, Report);
        assert!(page.next_queued_timer_deadline().is_none(), "{}", page.report());
        let report = page.report();
        assert!(report.contains("reason=[muted]"), "{report}");
        assert!(!report.contains("restricted executor reason"), "{report}");
        assert!(!report.contains("Unhandled Promise rejection"), "{report}");

        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var caught = 0;
function record(reason) {
    if (reason !== original) throw 'muted rejection identity changed';
    document.title = ++caught + ':' + forbidden;
}
direct.catch(record);
forwarded.catch(record);
finallyForwarded.catch(record);
awaited.catch(record);
nativeForwarded.catch(record);
"#, Report);
        assert_eq!(doc.title, "5:0", "{}", page.report());
        assert!(page.next_queued_timer_deadline().is_none());
    }

    #[test]
    fn main_window_rejection_notifications_use_the_derived_rejection_source() {
        use crate::javascript::ClassicErrorVisibility::{DiagnosticOnly, Report};
        let (mut doc, mut forms, mut page, _) = make_page("<p></p>", &[]);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var rejectOutside, outsideReason = new Error('unclassified');
var outside = new Promise(function(resolve, reject) { rejectOutside = reject; });
function outsideThrow() { throw outsideReason; }
"#, DiagnosticOnly);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var original = new Error('classified'), seen = '';
window.addEventListener('unhandledrejection', function(event) {
    if (event.reason !== original || !event.isTrusted) throw 'rejection gained or lost source authority';
    if (event.promise === callback) seen += 'C';
    else if (event.promise === forwarded) seen += 'F';
    else if (event.promise === awaited) seen += 'A';
    else if (event.promise === thenable) seen += 'T';
    else throw 'unexpected Promise identity';
    event.preventDefault();
    document.title = seen;
});
var callback = Promise.resolve().then(function() { throw original; });
var forwarded = Promise.reject(original).then().finally(function() {});
var awaited = (async function() { await Promise.reject(original); })();
var thenable = Promise.resolve({then: function() { throw original; }});
var classifiedConsumer = (async function() { await outside; })();
var unclassifiedCallback = Promise.resolve().then(outsideThrow);
var unclassifiedDefault = outside.then();
"#, Report);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, "rejectOutside(outsideReason);", DiagnosticOnly);
        assert!(page.next_queued_timer_deadline().is_some());
        for _ in 0..4 {
            if page.next_queued_timer_deadline().is_none() {
                break;
            }
            let outcome = poll_next_promise_task(&mut page, &mut doc, &mut forms);
            assert_eq!(outcome.errors, 0, "{}", page.report());
        }
        let mut observed: Vec<_> = doc.title.chars().collect();
        observed.sort_unstable();
        assert_eq!(observed, ['A', 'C', 'F', 'T'], "{}", page.report());
        assert!(page.next_queued_timer_deadline().is_none());
    }

    #[test]
    fn promise_any_rejection_uses_the_most_restrictive_input_source() {
        use crate::javascript::ClassicErrorVisibility::{DiagnosticOnly, Muted, Report};
        let (mut doc, mut forms, mut page, _) = make_page("<p></p>", &[]);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var mutedReason = new Error('muted');
var muted = Promise.reject(mutedReason);
"#, Muted);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var unknownReason = new Error('unknown');
var unknown = Promise.reject(unknownReason);
"#, DiagnosticOnly);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var lastReject, visible = new Error('visible');
var last = new Promise(function(resolve, reject) { lastReject = reject; });
var mixed = Promise.any([muted, unknown, last]);
window.addEventListener('unhandledrejection', function(event) {
    if (event.promise !== classified || event.reason.name !== 'AggregateError'
        || event.reason.errors[0] !== visible || event.reason.errors[1] !== visible)
        throw 'aggregate source or reasons';
    event.preventDefault();
    document.title = 'visible';
});
lastReject(visible);
"#, Report);
        assert!(page.next_queued_timer_deadline().is_none());
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
mixed.catch(function(error) {
    if (error.name === 'AggregateError' && error.errors[0] === mutedReason
        && error.errors[1] === unknownReason && error.errors[2] === visible)
        document.title = 'originals';
});
var classified = Promise.any([Promise.reject(visible), Promise.reject(visible)]);
"#, Report);
        assert_eq!(doc.title, "originals", "{}", page.report());
        let outcome = poll_next_promise_task(&mut page, &mut doc, &mut forms);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "visible", "{}", page.report());
        assert!(page.next_queued_timer_deadline().is_none());
    }

    #[test]
    fn native_thenable_resolution_retains_the_initiating_source_restriction() {
        use crate::javascript::ClassicErrorVisibility::{DiagnosticOnly, Muted, Report};
        let (mut doc, mut forms, mut page, _) = make_page("<p></p>", &[]);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var original = new Error('from a trusted helper'), delayedReject, nativeReject;
var throwing = {then: function() { throw original; }};
var delayed = {then: function(resolve, reject) { delayedReject = reject; }};
var pending = new Promise(function(resolve, reject) { nativeReject = reject; });
window.addEventListener('unhandledrejection', function(event) {
    if (event.promise !== positive || event.reason !== original) throw 'assimilation source';
    event.preventDefault();
    document.title = 'visible';
});
"#, Report);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var immediate = Promise.resolve(throwing);
var adopted = new Promise(function(resolve) { resolve(pending); });
"#, Muted);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var later = Promise.resolve(delayed);
var savedUnclassified, savedBound;
function unknownThen(resolve, reject) { savedUnclassified = reject; }
function unknownBoundThen(resolve, reject) { savedBound = reject; }
"#, DiagnosticOnly);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var unknown = Promise.resolve({then: unknownThen});
var bound = Promise.resolve({then: unknownBoundThen.bind(null)});
delayedReject(original);
nativeReject(original);
"#, Report);
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
savedUnclassified(original);
savedBound(original);
"#, Report);
        assert!(page.next_queued_timer_deadline().is_none());
        run_classified_promise_script(&mut page, &mut doc, &mut forms, r#"
var caught = '';
immediate.catch(function(error) { if (error === original) { caught += 'I'; document.title = caught; } });
later.catch(function(error) { if (error === original) { caught += 'L'; document.title = caught; } });
adopted.catch(function(error) { if (error === original) { caught += 'A'; document.title = caught; } });
unknown.catch(function(error) { if (error === original) { caught += 'U'; document.title = caught; } });
bound.catch(function(error) { if (error === original) { caught += 'B'; document.title = caught; } });
var positive = Promise.resolve({then: throwing.then.bind(null)});
"#, Report);
        assert_eq!(doc.title, "ILAUB", "{}", page.report());
        let outcome = poll_next_promise_task(&mut page, &mut doc, &mut forms);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "visible", "{}", page.report());
        assert!(page.next_queued_timer_deadline().is_none());
    }

    #[test]
    fn promise_jobs_drain_before_the_next_classic_script_and_lifecycle_event() {
        let (doc, _, page, outcome) = make_page(
            "<p id=out></p>",
            &[
                r#"
var order='script';
if(window.Promise!==Promise||window.queueMicrotask!==queueMicrotask)throw 'global identity';
Promise.resolve(7).then(function(value){order+=':promise'+value;queueMicrotask(function(){order+=':nested';});});
queueMicrotask(function(){order+=':queued';});
document.addEventListener('DOMContentLoaded',function(){
    order+=':dom';Promise.resolve().then(function(){order+=':domjob';});
});
window.addEventListener('load',function(){
    if(order!=='script:promise7:queued:nested:second:dom:domjob')throw order;
    Promise.resolve('complete').then(function(value){document.title=value;});
});
"#,
                "if(order!=='script:promise7:queued:nested')throw order;order+=':second';",
            ],
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "complete");
        assert!(!page.runtime.has_microtasks());
    }

    #[test]
    fn promise_jobs_run_after_catchable_script_errors_but_not_fatal_faults() {
        let (doc, _, page, outcome) = make_page(
            "<p></p>",
            &[
                "Promise.resolve().then(function(){document.title='kept';});throw Error('ordinary failure');",
                "if(document.title!=='kept')throw 'lost job';",
            ],
        );
        assert_eq!(outcome.errors, 1, "{}", page.report());
        assert_eq!(doc.title, "kept");
        let (doc, _, page, outcome) = make_page(
            "<p></p>",
            &[
                "Promise.resolve().then(function(){document.title='forbidden';});while(true){}",
                "if(document.title==='forbidden')throw 'revived fatal job';document.title='recovered';",
            ],
        );
        assert_eq!(outcome.errors, 1, "{}", page.report());
        assert_eq!(doc.title, "recovered");
        assert!(!page.runtime.has_microtasks());
    }

    #[test]
    fn promise_event_callbacks_checkpoint_before_next_listener_and_default_action() {
        let (mut doc, mut forms, mut page, outcome) = make_page(
            "<form id=f><button id=go type=submit>Go</button></form>",
            &[r#"
var button=document.getElementById('go'),order='';
button.addEventListener('click',function(event){
    order+='first';Promise.resolve().then(function(){order+=':job';event.preventDefault();});
});
button.addEventListener('click',function(event){
    if(order!=='first:job'||!event.defaultPrevented)throw 'listener ordering';
    document.title='event complete';
});
"#],
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let target = doc
            .nodes
            .iter()
            .enumerate()
            .find_map(|(id, _)| (doc.attr(id, "id") == Some("go")).then_some(id))
            .unwrap();
        page.begin_job();
        let outcome = page.dispatch(&mut doc, &mut forms, target, "click", true);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert!(outcome.prevented);
        assert_eq!(doc.title, "event complete");
    }

    #[test]
    fn native_event_fatal_listener_cancels_later_callbacks_and_stale_jobs_but_keeps_timers() {
        native_event_fatal_tail("window.document=9;");
    }

    #[test]
    fn native_event_fatal_checkpoint_cancels_later_callbacks_and_stale_jobs_but_keeps_timers() {
        native_event_fatal_tail("queueMicrotask(function(){window.document=9;});");
    }

    fn native_event_fatal_tail(failure: &str) {
        let source=format!(r#"
var order='',button=document.getElementById('go');
setTimeout(function(){{document.title='independent timer';}},0);
button.addEventListener('click',function(event){{order+='first';event.preventDefault();{failure}}});
button.addEventListener('click',function(){{order+=':second';queueMicrotask(function(){{order+=':stale';document.title='stale callback';}});}});
document.addEventListener('click',function(){{order+=':ancestor';queueMicrotask(function(){{document.title='stale ancestor';}});}});
"#);
        let(mut doc,mut forms,mut page,start)=make_page("<form><button id=go type=submit>Go</button></form>",&[&source]);
        assert_eq!(start.errors,0,"{}",page.report());
        let target=doc.nodes.iter().enumerate().find_map(|(id,_)|(doc.attr(id,"id")==Some("go")).then_some(id)).unwrap();
        page.begin_job();let outcome=page.dispatch(&mut doc,&mut forms,target,"click",true);
        assert_eq!(outcome.errors,1,"{}",page.report());assert!(outcome.prevented);assert!(page.state.event.is_none());
        let stale_jobs=page.runtime.has_microtasks();
        assert!(page.runtime.job_usage().0<page.state.limits.steps/2,"host capability failure must leave interpreter work");
        let fresh=page.console_eval(&mut doc,&mut forms,"document.title=order+':fresh';");
        assert_eq!(fresh.errors,0,"{}",page.report());
        assert_eq!(doc.title,"first:fresh","stale listener work crossed the native event job boundary; pending before fresh job={stale_jobs}");
        assert!(!stale_jobs);assert!(!page.runtime.has_microtasks());assert_eq!(page.state.timers.len(),1);
        let timer=page.poll_timer_at(&mut doc,&mut forms,Instant::now()+Duration::from_secs(1)).unwrap();
        assert_eq!(timer.errors,0,"{}",page.report());assert_eq!(doc.title,"independent timer");
    }

    #[test]
    fn native_event_ordinary_listener_error_keeps_checkpoints_cancellation_and_later_listeners() {
        let(mut doc,mut forms,mut page,start)=make_page("<form><button id=go type=submit>Go</button></form>",&[r#"
var order='',button=document.getElementById('go');
button.addEventListener('click',function(event){order+='first';queueMicrotask(function(){order+=':firstjob';event.preventDefault();});throw Error('ordinary listener failure');});
button.addEventListener('click',function(event){if(!event.defaultPrevented)throw 'lost cancellation';order+=':second';queueMicrotask(function(){order+=':secondjob';document.title=order;});});
"#]);assert_eq!(start.errors,0,"{}",page.report());
        let target=doc.nodes.iter().enumerate().find_map(|(id,_)|(doc.attr(id,"id")==Some("go")).then_some(id)).unwrap();
        page.begin_job();let outcome=page.dispatch(&mut doc,&mut forms,target,"click",true);
        assert_eq!(outcome.errors,1,"{}",page.report());assert!(outcome.prevented);
        assert_eq!(doc.title,"first:firstjob:second:secondjob");assert!(!page.runtime.has_microtasks());assert!(page.state.event.is_none());
    }

    #[test]
    fn native_event_dynamic_script_fatal_job_cannot_run_same_job_load_tail() {
        let(mut doc,mut forms,mut page,start)=make_page("<html><head></head><body></body></html>",&[r#"
var tails=0,child=document.createElement('script');child.src='/fatal-child.js';
child.onload=function(){tails++;queueMicrotask(function(){document.title='stale dynamic tail';});};
document.head.appendChild(child);
"#]);assert_eq!(start.errors,0,"{}",page.report());
        let request=page.take_dynamic_scripts().pop_front().unwrap();assert!(request.error.is_none());
        let outcome=page.complete_dynamic_script(&mut doc,&mut forms,&request,Ok(Script {
            node:request.node,source:"window.document=9;".into(),label:"Original fatal dynamic-script tail".into(),
        }));assert_eq!(outcome.errors,1,"{}",page.report());
        let fresh=page.console_eval(&mut doc,&mut forms,"document.title='fresh dynamic control '+tails;");
        assert_eq!(fresh.errors,0,"{}",page.report());assert_eq!(doc.title,"fresh dynamic control 0");assert!(!page.runtime.has_microtasks());
    }

    #[test]
    fn promise_timer_and_animation_callbacks_checkpoint_individually() {
        let (mut doc, mut forms, mut page, outcome) = make_page(
            "<p></p>",
            &[r#"
var order='';
setTimeout(function(){
    order+='timer';Promise.resolve().then(function(){order+=':timerjob';document.title=order;});
},0);
requestAnimationFrame(function(){
    order+=':frame1';Promise.resolve().then(function(){order+=':framejob';});
});
requestAnimationFrame(function(){
    if(order!=='timer:timerjob:frame1:framejob')throw order;
    Promise.resolve().then(function(){document.title=order+':frame2job';});
});
"#],
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let now = Instant::now() + Duration::from_secs(1);
        let outcome = page.poll_timer_at(&mut doc, &mut forms, now).unwrap();
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "timer:timerjob");
        let outcome = page.poll_timer_at(&mut doc, &mut forms, now).unwrap();
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "timer:timerjob:frame1:framejob:frame2job");
    }

    #[test]
    fn promise_console_diagnostics_and_cancelled_document_jobs_are_bounded() {
        let (mut doc, mut forms, mut page, outcome) = make_page("<p></p>", &[]);
        assert_eq!(outcome.errors, 0);
        let outcome = page.console_eval(
            &mut doc,
            &mut forms,
            "Promise.resolve(3).then(function(value){document.title='console '+value;});",
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "console 3");
        let outcome = page.console_eval(&mut doc, &mut forms,
            "queueMicrotask(function(){throw Error('queued failure');});Promise.resolve().then(function(){document.title='continued';});");
        assert_eq!(outcome.errors, 1, "{}", page.report());
        assert_eq!(doc.title, "continued");
        page.begin_job();
        page.runtime.execute("var finish;var held=new Promise(function(resolve){finish=resolve;});held.then(function(){document.title='stale';});",
            &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).unwrap();
        page.stop_timers("Cancelled document callback work.");
        let outcome = page.console_eval(&mut doc, &mut forms, "finish('discarded');");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "continued");
        page.runtime
            .execute(
                "Promise.resolve().then(function(){document.title='disabled job';});",
                &mut Bridge {
                    doc: &mut doc,
                    forms: &mut forms,
                    state: &mut page.state,
                },
            )
            .unwrap();
        doc.scripting_enabled = false;
        page.microtask_checkpoint(&mut doc, &mut forms);
        doc.scripting_enabled = true;
        page.begin_job();
        page.microtask_checkpoint(&mut doc, &mut forms);
        assert_eq!(doc.title, "continued");
        assert!(!page.runtime.has_microtasks());
    }

    #[test]
    fn promise_dynamic_script_jobs_precede_element_and_window_load_handlers() {
        let (mut doc, mut forms, mut page, outcome) = make_page(
            "<html><head></head><body></body></html>",
            &[r#"
var order='created',child=document.createElement('script');child.src='/child.js';
child.onload=function(){
    if(order!=='created:scriptjob')throw order;
    Promise.resolve().then(function(){order+=':loadjob';});
};
window.addEventListener('load',function(){
    if(order!=='created:scriptjob:loadjob')throw order;
    Promise.resolve().then(function(){document.title=order+':windowjob';});
});
document.head.appendChild(child);
"#],
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let request = page.take_dynamic_scripts().pop_front().unwrap();
        assert!(request.error.is_none(), "{:?}", request.error);
        let outcome = page.complete_dynamic_script(
            &mut doc,
            &mut forms,
            &request,
            Ok(Script {
                node: request.node,
                source: "Promise.resolve().then(function(){order+=':scriptjob';});".into(),
                label: "original dynamic Promise fixture".into(),
            }),
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "created:scriptjob:loadjob:windowjob");
    }

    #[test]
    fn promise_reactions_keep_document_eval_policy_and_rejection_diagnostics() {
        let mut doc = crate::html::parse("<p></p>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        let mut policy = crate::csp::PolicySet::default();
        policy.add_header("script-src 'nonce-original-fixture'");
        // As with the loader, these sources have already been selected for
        // execution. The runtime must still apply the document's eval policy.
        let scripts = [Script {
            node: 0,
            label: "CSP Promise fixture".into(),
            source: r#"
Promise.resolve().then(function(){return eval("document.title='forbidden'");})
.catch(function(error){if(error.name!=='EvalError')throw error;document.title='CSP retained';});
"#
            .into(),
        }];
        let outcome = page.start_with_policy(&mut doc, &mut forms, &scripts, &policy);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "CSP retained");
        let (mut doc, mut forms, mut page, outcome) = make_page("<p></p>", &[
            "Promise.reject('visible rejection');Promise.reject('handled').catch(function(){});"
        ]);
        assert_eq!(outcome.errors, 1, "{}", page.report());
        assert!(page.report().contains("visible rejection"));
        let outcome = page.console_eval(&mut doc, &mut forms, "'next job';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn promise_resolution_explicitly_accepts_current_document_nodes_and_globals() {
        let (doc, _, page, outcome) = make_page(
            "<p id=out></p>",
            &[r#"
var node=document.getElementById('out'),order='';
Promise.resolve(node).then(function(value){if(value!==node)throw 'node identity';order+='node;';});
Promise.resolve(document).then(function(value){if(value!==document)throw 'document identity';order+='document;';});
Promise.resolve(window).then(function(value){if(value!==window)throw 'window identity';order+='window;';});
queueMicrotask(function(){if(order!=='node;document;window;')throw order;document.title='native resolution passed';});
"#],
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "native resolution passed");
        let (doc, _, page, outcome) = make_page(
            "<p></p>",
            &[r#"
var called=0;window.then=function(resolve){
    if(this!==window)throw 'native then receiver';called++;resolve('native thenable passed');
};
Promise.resolve(window).then(function(value){
    if(called!==1)throw 'duplicate native call';document.title=value;
});
if(called!==0)throw 'synchronous native then call';
"#],
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "native thenable passed");
    }

    #[test]
    fn string_work_snapshot_survives_checkpoint_recovery_and_full_logs() {
        let (mut doc, mut forms, mut page, outcome) = make_page("<p></p>", &[]);
        assert_eq!(outcome.errors, 0);
        page.runtime.define_global(
            "payload", Value::String("PRIVATE_ATTRIBUTE_MARKER".repeat(256)),
        ).unwrap();
        page.runtime.execute(
            "var tail=0,sentinel=0;function burn(){var i=0;while(i<64){payload.length;i++;}tail=1;}",
            &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state },
        ).unwrap();
        page.begin_job();
        page.runtime.constrain_job(
            250_000, 16384, 2_000_000, Instant::now() + Duration::from_secs(1),
        );
        page.runtime.execute(
            "Promise.resolve().then(burn);Promise.resolve().then(function(){sentinel=1;});",
            &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state },
        ).unwrap();
        page.microtask_checkpoint(&mut doc, &mut forms);
        assert_eq!(page.error_count(), 1);
        assert!(!page.runtime.has_microtasks());
        let snapshot = page.runtime.string_work_failure_report().unwrap();
        assert!(snapshot.len() <= 2048);
        assert!(!snapshot.contains("PRIVATE_ATTRIBUTE_MARKER"));
        assert!(!snapshot.contains("Promise.resolve"));
        assert!(snapshot.contains("effective=16384;"));
        let report = page.report();
        assert!(report.contains("Microtask checkpoint: JavaScript error"), "{report}");
        assert_eq!(report.matches("String/copy work attribution:").count(), 1);
        let outcome = page.console_eval(&mut doc, &mut forms, "tail+sentinel;");
        assert_eq!(outcome.errors, 0);
        assert_eq!(page.runtime.string_work_failure_report().as_deref(), Some(snapshot.as_str()));
        let usage = page.runtime.job_usage();
        for _ in 0..MAX_LOG_LINES + 1 {
            page.state.log(&"full-log witness".repeat(200));
        }
        for _ in 0..2 {
            let report = page.report();
            assert!(report.contains(&snapshot));
            assert!(report.len() <= MAX_LOG_BYTES + 1024);
            assert_eq!(report.matches("String/copy work attribution:").count(), 1);
            assert_eq!(page.runtime.job_usage(), usage);
        }
        page.clear_console();
        assert_eq!(page.runtime.string_work_failure_report().as_deref(), Some(snapshot.as_str()));
        assert_eq!(page.error_count(), 1);
        assert_eq!(page.runtime.job_usage(), usage);
        // A replacement document, unlike a fresh job, owns a new runtime.
        page.start(&mut doc, &mut forms, &[]);
        assert!(page.runtime.string_work_failure_report().is_none());
    }

}
