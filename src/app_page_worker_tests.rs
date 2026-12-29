use super::*;
use crate::app::{App, session::{Limits, Session}};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

/// The documents of these tests are made for the same page side.
fn workers(limit: usize) -> PageWorkers { PageWorkers::new(limit).unwrap().of(Side::TEST) }

const WATCHDOG: Duration = Duration::from_secs(10);

#[path = "app_page_turns_tests.rs"]
mod turns;

pub(super) fn session_tabs() -> (Session, TabId, TabId) {
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let first = session.active(window).unwrap().unwrap();
    let second = session.new_tab(window).unwrap();
    (session, first, second)
}

fn install(epoch: u64, title: &str, source: Option<&str>) -> Command<()> {
    let html = format!("<!doctype html><title>{title}</title><p>Local fixture</p>");
    let document = crate::html::parse_loaded_document_with_scripting(&html, source.is_some(), &|| Ok(())).unwrap();
    let sources = source.into_iter().map(|text| Script {
        node: 0, source: text.to_owned(), label: "Local inline script".into(),
    }).collect();
    Command::Install {
        document_epoch: epoch, document: DocumentStart::of(Side::TEST, document), sources, policy: PolicySet::default(), context: (),
    }
}

fn submit<C: Crosses, P>(worker: &mut PageWorker<C, P>, command: Command<C>) -> Ticket {
    worker.try_submit(command).map_err(|(reason, _)| reason).unwrap()
}

fn next<C, P>(worker: &mut PageWorker<C, P>, wake: &Receiver<()>) -> Event {
    let deadline = Instant::now() + WATCHDOG;
    loop {
        if let Some(event) = worker.try_event().unwrap() { return event }
        wake.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("Page worker did not signal");
    }
}

fn refused<P>(worker: &mut PageWorker<(), P>, command: Command<()>) -> Refusal {
    worker.try_submit(command).expect_err("Refused command was accepted").0
}

#[test]
fn queued_hover_burst_paints_last_target_without_crossing_keyboard_or_revoked_views() {
    use crate::app::page_input::ShownView;
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let (painted, frames) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 16, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), move |doc, _| {
            let hover = doc.document.native_hover.get();
            painted.send(hover).unwrap();
            Ok(hover)
        }).unwrap();
    let installed = submit(&mut worker, install(1, "Pointer", None));
    assert_eq!(next(&mut worker, &wake).ticket, installed);
    assert_eq!(frames.try_recv().unwrap(), None);
    let page_key = installed.page_key;
    let (release, wait) = channel();
    let barrier = submit(&mut worker, Command::ObserveDocument(page_key, Box::new(move |_| {
        wait.recv_timeout(WATCHDOG).unwrap();
    })));
    let (retired, view) = (worker.show_view().unwrap(), worker.show_view().unwrap());
    let hover = |sequence, node, view: ShownView| Command::NativeInput(page_key,
        InputRequest::hover_for_test(page_key, sequence, node, view));
    let burst: Vec<_> = (0..12).map(|i| submit(&mut worker,
        hover(i, Some(1 + (i % 2) as usize), view))).collect();
    let keyboard = submit(&mut worker, Command::Keyboard(page_key, KeyboardInput::default()));
    let leave = submit(&mut worker, hover(12, None, view));
    let stale = submit(&mut worker, hover(13, Some(1), retired));
    worker.leave_view(retired);
    release.send(()).unwrap();
    assert_eq!(next(&mut worker, &wake).ticket, barrier);
    for ticket in burst {
        let event = next(&mut worker, &wake);
        assert_eq!(event.ticket, ticket);
        assert!(matches!(event.completion, Completion::Hover));
    }
    for ticket in [keyboard, leave, stale] {
        assert_eq!(next(&mut worker, &wake).ticket, ticket);
    }
    assert_eq!(frames.try_iter().collect::<Vec<_>>(), [Some(2), Some(2), None]);
    assert_eq!(worker.take_presentation().unwrap().ticket, leave);
    assert!(!worker.busy());
}

/// The page starts the task that is due, and no other.
fn own_turn<C, P>(worker: &mut PageWorker<C, P>, wake: &Receiver<()>, page_key: PageKey, turns: Turns) -> Event {
    worker.allow_turn(page_key, turns);
    let event = next(worker, wake);
    assert!(event.ticket.own() && event.ticket.page_key == page_key);
    worker.withdraw_leave();
    event
}

/// The page has leave for a turn, and nothing to do with it.
fn nothing_is_due<C: Crosses, P>(worker: &mut PageWorker<C, P>, wake: &Receiver<()>, page_key: PageKey, turns: Turns) {
    worker.allow_turn(page_key, turns);
    let look = submit(worker, Command::ObserveDocument(page_key, Box::new(|_| {})));
    assert_eq!(next(worker, wake).ticket, look);
    worker.withdraw_leave();
}

/// What the scripts of the page want. The page sends it without being asked.
fn batch<C, P>(worker: &mut PageWorker<C, P>, wake: &Receiver<()>, page_key: PageKey) -> crate::scripting::BrowserRequests {
    worker.allow_batch(page_key);
    let event = next(worker, wake);
    assert!(event.ticket.own() && event.ticket.page_key == page_key);
    let Completion::Requests(requests, _) = event.completion else { panic!("Expected a request batch") };
    requests
}

fn deliver_content_ready<C: Crosses, P>(worker: &mut PageWorker<C, P>, wake: &Receiver<()>, page_key: PageKey) {
    let event = own_turn(worker, wake, page_key, Turns::Start);
    assert!(matches!(event.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert!(!event.startup_task_pending);
}

#[test]
fn native_content_ready_runs_after_install_and_before_latched_window_load() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(1, "Before", Some(r#"
document.title='script';
queueMicrotask(function(){document.title+=' checkpoint';});
document.addEventListener('DOMContentLoaded',function(e){
    if (!e.isTrusted || !e.bubbles || e.target!==document || document.readyState!=='interactive')
        throw 'wrong document content readiness';
    document.title+=' content';
    queueMicrotask(function(){document.title+=' content-checkpoint';});
});
window.addEventListener('load',function(){document.title+=' load';});
setTimeout(function(){document.title+=' timer';},0);
"#)));
    assert!(next(&mut worker, &wake).timer_update.flatten().is_some());
    assert_eq!(worker.take_presentation().unwrap().value, "script checkpoint");

    submit(&mut worker, Command::FinishLoading(installed.page_key));
    assert!(next(&mut worker, &wake).timer_update.flatten().is_some());
    assert_eq!(worker.take_presentation().unwrap().value, "script checkpoint");

    let content = own_turn(&mut worker, &wake, installed.page_key, Turns::Start);
    assert!(matches!(content.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert!(content.timer_update.flatten().is_some());
    assert_eq!(worker.take_presentation().unwrap().value, "script checkpoint content content-checkpoint");

    assert!(!own_turn(&mut worker, &wake, installed.page_key, Turns::Start).startup_task_pending);
    assert_eq!(worker.take_presentation().unwrap().value, "script checkpoint content content-checkpoint load");
    nothing_is_due(&mut worker, &wake, installed.page_key, Turns::Start);
    assert!(worker.take_presentation().is_none());
    assert_eq!(own_turn(&mut worker, &wake, installed.page_key, Turns::All).timer_update, Some(None));
    assert_eq!(worker.take_presentation().unwrap().value, "script checkpoint content content-checkpoint load timer");
}

#[test]
fn native_content_ready_survives_committed_document_handback() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(1, "Before", Some(r#"
document.addEventListener('DOMContentLoaded',function(){document.title+=' content';});
window.addEventListener('load',function(){document.title+=' load';});
"#)));
    assert!(next(&mut worker, &wake).startup_task_pending);
    submit(&mut worker, Command::FinishLoading(installed.page_key));
    assert!(next(&mut worker, &wake).startup_task_pending);
    assert_eq!(worker.take_presentation().unwrap().value, "Before");

    // Exercise the same-document handback used after an unsuccessful admission.
    assert!(worker.stop(installed.page_key));
    let resumed = submit(&mut worker, Command::ResumeCommitted(installed.page_key));
    let event = next(&mut worker, &wake);
    assert!(matches!(event.completion, Completion::Resumed));
    assert!(event.startup_task_pending && event.timer_update.flatten().is_some());
    assert_ne!(resumed.page_key, installed.page_key);
    assert_eq!(refused(&mut worker, Command::Present(installed.page_key)), Refusal::Stale);
    for title in ["Before content", "Before content load"] {
        assert!(matches!(own_turn(&mut worker, &wake, resumed.page_key, Turns::Start).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
        assert_eq!(worker.take_presentation().unwrap().value, title);
    }
}

#[test]
fn native_details_toggle_from_parsed_markup_waits_for_document_startup() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let document = crate::html::parse_loaded_document_with_scripting(
        "<!doctype html><title>ready</title><details id=d open></details>", true, &|| Ok(()),
    ).unwrap();
    let sources = vec![Script {
        node: 0,
        label: "Local parsed disclosure".into(),
        source: r#"
document.addEventListener('DOMContentLoaded',function(){document.title+=' content';});
document.getElementById('d').ontoggle=function(e){
    if (!e.isTrusted || e.oldState!=='closed' || e.newState!=='open') throw 'initial toggle';
    document.title+=' toggle';
    queueMicrotask(function(){document.title+=' checkpoint';});
};
"#.into(),
    }];
    let installed = submit(&mut worker, Command::Install {
        document_epoch: 1, document: DocumentStart::of(Side::TEST, document), sources,
        policy: PolicySet::default(), context: (),
    });
    let event = next(&mut worker, &wake);
    assert!(matches!(event.completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    assert!(event.timer_update.flatten().is_some());
    assert_eq!(worker.take_presentation().unwrap().value, "ready");
    deliver_content_ready(&mut worker, &wake, installed.page_key);
    assert_eq!(worker.take_presentation().unwrap().value, "ready content");
    let event = own_turn(&mut worker, &wake, installed.page_key, Turns::All);
    assert!(matches!(event.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(event.timer_update, Some(None));
    assert_eq!(worker.take_presentation().unwrap().value, "ready content toggle checkpoint");
}

fn verify_native_details_toggle_handback(committed: bool) {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let document = crate::html::parse_loaded_document_with_scripting(
        "<!doctype html><title>ready</title><details id=d></details>", true, &|| Ok(()),
    ).unwrap();
    let sources = vec![Script {
        node: 0,
        label: "Local disclosure handback".into(),
        source: r#"
var details=document.getElementById('d');
details.ontoggle=function(e){
    if (!(e instanceof ToggleEvent) || !e.isTrusted || details.open) throw 'wrong toggle';
    document.title+=' '+e.oldState+'>'+e.newState;
};
details.open=true;
document.addEventListener('DOMContentLoaded',function(){
    if (!details.open) throw 'committed change lost';
    details.open=false;
    document.title+=' content';
});
"#.into(),
    }];
    let installed = submit(&mut worker, Command::Install {
        document_epoch: 1, document: DocumentStart::of(Side::TEST, document), sources,
        policy: PolicySet::default(), context: (),
    });
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "ready");
    assert!(worker.stop(installed.page_key));
    let command = if committed { Command::ResumeCommitted(installed.page_key) } else { Command::Resume(installed.page_key) };
    let resumed = submit(&mut worker, command);
    assert_ne!(resumed.page_key, installed.page_key);
    let event = next(&mut worker, &wake);
    assert!(matches!(event.completion, Completion::Resumed));
    assert_eq!(event.timer_update.flatten().is_some(), committed);
    assert_eq!(refused(&mut worker, Command::Present(installed.page_key)), Refusal::Stale);
    if !committed {
        nothing_is_due(&mut worker, &wake, resumed.page_key, Turns::All);
        assert_eq!(worker.take_presentation().unwrap().value, "ready");
        return;
    }
    deliver_content_ready(&mut worker, &wake, resumed.page_key);
    assert_eq!(worker.take_presentation().unwrap().value, "ready content");
    let event = own_turn(&mut worker, &wake, resumed.page_key, Turns::All);
    assert!(matches!(event.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(event.timer_update, Some(None));
    assert_eq!(worker.take_presentation().unwrap().value, "ready content closed>closed");
}

#[test]
fn native_details_toggle_survives_committed_document_handback() {
    verify_native_details_toggle_handback(true);
}

#[test]
fn native_details_toggle_is_discarded_after_explicit_stop() {
    verify_native_details_toggle_handback(false);
}

#[test]
fn stopped_install_receipt_cannot_republish_pending_content_ready() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(1, "Before", Some(
        "document.addEventListener('DOMContentLoaded',function(){document.title='Too late';});"
    )));
    // Wait for the completed install to enter the mailbox, without reading it.
    wake.recv_timeout(WATCHDOG).unwrap();
    assert!(worker.stop(installed.page_key));
    let retired = next(&mut worker, &wake);
    assert_eq!(retired.ticket, installed);
    assert!(matches!(retired.completion, Completion::Retired));
    assert_eq!(retired.timer_update, None);
    assert!(!retired.startup_task_pending);

    let resumed = submit(&mut worker, Command::Resume(installed.page_key));
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, resumed);
    assert!(!event.startup_task_pending);
    assert_eq!(worker.take_presentation().unwrap().value, "Before");
}

#[test]
fn exhausted_credits_reserve_one_resume_before_the_first_new_gesture() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let first = submit(&mut worker, install(1, "Before", Some(
        "var presses=0; document.addEventListener('keydown',function(e){if(e.isTrusted)document.title=e.key+' '+(++presses);});"
    )));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    submit(&mut worker, Command::Present(first.page_key)); // Credit is held until observed.
    assert!(worker.stop(first.page_key));
    let resume = submit(&mut worker, Command::Resume(first.page_key));
    assert_eq!(worker.active_page_key(), Some(resume.page_key));
    assert_eq!(resume.page_key.document, first.page_key.document);
    assert_ne!(resume.page_key.generation, first.page_key.generation);
    assert_eq!(worker.outstanding, 1);
    assert_eq!(refused(&mut worker, Command::Present(first.page_key)), Refusal::Stale);
    let fresh = match worker.try_submit(Command::Keyboard(resume.page_key, KeyboardInput {
        down: true, key: "x".into(), code: "KeyX".into(), key_code: 88, ..Default::default()
    })) {
        Err((Refusal::Busy, intact)) => intact,
        _ => panic!("The new gesture must wait behind its resume"),
    };
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, resume);
    assert!(matches!(event.completion, Completion::Resumed));
    let key = submit(&mut worker, fresh);
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, key);
    assert!(matches!(event.completion, Completion::Keyboard(Outcome { errors: 0, .. })));
    assert_eq!(worker.take_presentation().unwrap().value, "x 1");
    assert!(!worker.busy());
}

#[test]
fn another_stop_retires_the_reserved_generation_without_accepting_its_input() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let first = submit(&mut worker, install(1, "Original", None));
    next(&mut worker, &wake);
    submit(&mut worker, Command::Present(first.page_key));
    assert!(worker.stop(first.page_key));
    let discarded = submit(&mut worker, Command::Resume(first.page_key));
    assert!(worker.stop(discarded.page_key));
    let kept = submit(&mut worker, Command::Resume(discarded.page_key));
    assert_ne!(kept.page_key, discarded.page_key);
    assert_eq!(worker.outstanding, 1);
    assert_eq!(refused(&mut worker, Command::Keyboard(discarded.page_key, KeyboardInput::default())), Refusal::Stale);
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, kept);
    assert!(matches!(event.completion, Completion::Resumed));
    assert_eq!(worker.take_presentation().unwrap().ticket, kept);
    assert!(!worker.busy());

    // With no new gesture, Stop retires the reserved resume without restarting the VM.
    submit(&mut worker, Command::Present(kept.page_key));
    assert!(worker.stop(kept.page_key));
    let cancelled = submit(&mut worker, Command::Resume(kept.page_key));
    assert!(worker.stop(cancelled.page_key));
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, cancelled);
    assert!(matches!(event.completion, Completion::Retired));
    assert!(worker.take_presentation().is_none());
    assert!(!worker.busy());
}

#[test]
fn page_worker_routes_a_dynamic_script_to_its_requesting_document() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        |(), page, _| {
            let location = crate::navigation::address("https://example.test/start", &crate::navigation::Location::home())?;
            page.set_location(&location);
            page.set_resource_base(&location);
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(1, "Initial", Some(
        "var script=document.createElement('script');script.src='/later.js';document.body.appendChild(script);"
    )));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let mut requests = batch(&mut worker, &wake, installed.page_key);
    assert_eq!(requests.scripts.len(), 1);
    let request = requests.scripts.pop().unwrap();
    assert_eq!(request.target.display(), "https://example.test/later.js");
    assert!(request.error.is_none());
    // The page has leave for another batch, and nothing for it.
    worker.allow_batch(installed.page_key);
    let delivery = || Command::DynamicScript {
        page_key: installed.page_key,
        number: request.number,
        result: Ok(Script { node: request.node, label: "Local response".into(), source: "document.title='Executed';".into() }),
    };
    submit(&mut worker, Command::DynamicScript {
        page_key: installed.page_key, number: request.number + 1, result: Err("no such request".into()),
    });
    assert!(matches!(next(&mut worker, &wake).completion, Completion::DynamicScript(Some(Outcome { errors: 0, .. }))),
        "an unknown number changes nothing");
    submit(&mut worker, delivery());
    assert!(matches!(next(&mut worker, &wake).completion, Completion::DynamicScript(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "Executed");
    submit(&mut worker, install(2, "Next", None));
    next(&mut worker, &wake);
    assert_eq!(refused(&mut worker, delivery()), Refusal::Stale);
    assert_eq!(worker.take_presentation().unwrap().value, "Next");
}

#[test]
fn page_worker_runs_ordered_dynamic_classics_before_window_load() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        |(), page, _| {
            let location = crate::navigation::address("https://example.test/start", &crate::navigation::Location::home())?;
            page.set_location(&location);
            page.set_resource_base(&location);
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(1, "Waiting", Some(r#"
var trace='';
for(var n=1;n<=2;n++){
    var script=document.createElement('script');
    script.async=false;
    script.src='/ordered'+n+'.js';
    script.addEventListener('load',function(){trace+=' element';});
    document.body.appendChild(script);
}
window.addEventListener('load',function(){document.title=trace+' window';});
"#)));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let requests = batch(&mut worker, &wake, installed.page_key);
    assert_eq!(requests.scripts.len(), 2);
    deliver_content_ready(&mut worker, &wake, installed.page_key);
    submit(&mut worker, Command::FinishLoading(installed.page_key));
    next(&mut worker, &wake);

    let delivery = |index: usize, source: &str| {
        let request = &requests.scripts[index];
        Command::DynamicScript {
            page_key: installed.page_key,
            result: Ok(Script { node: request.node, label: "Local ordered response".into(), source: source.into() }),
            number: request.number,
        }
    };
    submit(&mut worker, delivery(1, "trace+=' second';"));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::DynamicScript(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "Waiting");
    submit(&mut worker, delivery(0, "trace+=' first';queueMicrotask(function(){trace+=' checkpoint';});"));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::DynamicScript(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "first checkpoint element second element window");

    submit(&mut worker, install(2, "Replacement", None));
    next(&mut worker, &wake);
    assert_eq!(refused(&mut worker, delivery(1, "document.title='Changed';")), Refusal::Stale);
    assert_eq!(worker.take_presentation().unwrap().value, "Replacement");
}

#[test]
fn navigation_interrupt_keeps_the_ready_ordered_dynamic_tail_after_refusal() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let location = crate::navigation::address("https://example.test/start", &crate::navigation::Location::home()).unwrap();
    let url = location.url.clone().unwrap();
    let cookies = Arc::new(crate::cookies::Session::default());
    let page_cookies = cookies.clone();
    let mut worker = pool.spawn(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        move |(), page, _| {
            page.set_location(&location);
            page.set_cookie_session(page_cookies.clone());
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(1, "Waiting", Some(r#"
var trace='';
for(var n=1;n<=2;n++){
    var script=document.createElement('script');
    script.async=false;
    script.src='/pending'+n+'.js';
    document.body.appendChild(script);
}
window.addEventListener('load',function(){document.title=trace+' window';});
"#)));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let requests = batch(&mut worker, &wake, installed.page_key);
    assert_eq!(requests.scripts.len(), 2);
    deliver_content_ready(&mut worker, &wake, installed.page_key);
    submit(&mut worker, Command::FinishLoading(installed.page_key));
    next(&mut worker, &wake);
    let delivery = |index: usize, source: &str| {
        let request = &requests.scripts[index];
        Command::DynamicScript {
            page_key: installed.page_key,
            result: Ok(Script { node: request.node, label: "Local interrupted response".into(), source: source.into() }),
            number: request.number,
        }
    };
    submit(&mut worker, delivery(1, "trace+=' second';"));
    next(&mut worker, &wake);
    let running = submit(&mut worker, delivery(0, "trace+=' first';document.cookie='ordered=entered';while(true){}"));
    let deadline = Instant::now() + WATCHDOG;
    while cookies.document(&url) != "ordered=entered" {
        assert!(Instant::now() < deadline, "The first ordered script never started");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(worker.interrupt_turn());
    submit(&mut worker, Command::BeginNavigation(installed.page_key, 1, Navigation::New));
    let interrupted = next(&mut worker, &wake);
    assert_eq!(interrupted.ticket, running);
    assert!(interrupted.timer_update.flatten().is_some(), "The ready tail must request a fresh turn");
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Failed(_)));
    assert_eq!(worker.active_page_key(), Some(installed.page_key));
    assert_eq!(worker.take_presentation().unwrap().value, "Waiting");

    assert!(matches!(own_turn(&mut worker, &wake, installed.page_key, Turns::All).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "first second window");
}

/// Each end is one way: what the window holds of a page is a sender, an inbox
/// or a value of its own.
#[test]
fn the_window_holds_nothing_that_its_page_changes() {
    for (source, name) in [
        (include_str!("app_page_worker.rs"), "pub(crate) struct PageWorker<C, P> {"),
        (include_str!("app_page_view_lane.rs"), "pub(super) struct ViewLane {"),
        (include_str!("app_page_worker.rs"), "struct Pool {"),
        (include_str!("app_page_worker.rs"), "pub(super) struct HistoryHandoff {"),
        (include_str!("app_page_worker.rs"), "pub(crate) struct HistoryReturn {"),
        (include_str!("app_session_history.rs"), "pub(super) struct RemoteHistory {"),
        (include_str!("session_history.rs"), "pub(crate) struct Stack {"),
        (include_str!("app_page_input.rs"), "pub(crate) struct Request {"),
        (include_str!("app_page_password_fill.rs"), "pub(in crate::app) struct AuthorizedFill {"),
        (include_str!("app_page_password_fill.rs"), "pub(super) struct Pending {"),
        (include_str!("media_tasks.rs"), "enum Order {"),
        (include_str!("media_tasks.rs"), "enum Note {"),
        (include_str!("media_tasks.rs"), "struct Queue {"),
        (include_str!("app_page_media.rs"), "pub(crate) struct PageMediaCommand {"),
        (include_str!("app_page_media.rs"), "pub(crate) struct PageMediaResult {"),
        // A book of fonts is what one side draws with. The other gets it sealed.
        (include_str!("app_page_presentation.rs"), "pub(crate) struct ViewportRequest {"),
        (include_str!("app_page_resource_events.rs"), "pub(crate) enum ResourceCommand {"),
        (include_str!("app_media.rs"), "pub(super) struct EmbeddedBar {"),
        (include_str!("fonts_sides.rs"), "pub(crate) struct SentBook {"),
    ] {
        let fields = source.split_once(name).unwrap().1.split_once("\n}").unwrap().0;
        for shared in ["Mutex", "Atomic", "Arc<Stops>", "RwLock", "Arc<()>", "Arc<Pool>", "Number<", "fonts::Book", "Arc<Face>"] {
            assert!(!fields.contains(shared), "{name} holds {shared}");
        }
    }
    // The pages of all tabs only send to the list of their channels.
    for shared in ["Mutex", "Atomic", "RwLock"] {
        assert!(!include_str!("script_session_broadcast.rs").contains(shared), "the channels of the tabs are behind {shared}");
    }
}

/// A page with fonts of its own and of the system, on its own thread. The text
/// changes, and one font is only needed then.
#[test]
fn a_page_and_its_window_draw_with_fonts_of_their_own() {
    use crate::fonts::Book;
    use std::collections::HashSet;
    let url = |font: Vec<u8>| font.iter().map(|byte| format!("%{byte:02x}")).collect::<String>();
    let fonts = [("Fitted", crate::font::fitted_bars()), ("Axis", crate::font::tests::variable_fixture()),
        ("Colors", crate::font::pictures_only(true)), ("Later", crate::font::tests::fixture_font())];
    let rules: String = fonts.into_iter().map(|(name, font)| format!("@font-face{{font-family:{name};font-weight:100 900;src:url(data:,{})}}", url(font))).collect();
    let path = std::env::temp_dir().join(format!("chezcat-own-fonts-{}.html", std::process::id()));
    std::fs::write(&path, format!("<!doctype html><title>0</title><style>{rules}</style><p style='font:20px Fitted'>ABAB<p style='font:700 20px Axis'>ABAB
        <p style='font:20px Colors'>ABAB<p style='font:20px Arial'>Text &#x1f600; &#x4e2d;<p id=more><input value=Field><script>var turns=0;setInterval(function(){{
        turns++;document.getElementById('more').style.fontFamily='Later';document.getElementById('more').textContent='ABAB '+turns;document.title=turns}},20)</script>")).unwrap();
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| {
        app.base_fonts = Book::system();
        app.fonts = app.base_fonts.clone();
        app.resize(640, 480);
        app.scripts_enabled = true;
        app.open(&path);
        let turns = |app: &mut App, least: u32| {
            let until = Instant::now() + WATCHDOG;
            while app.document.title.parse::<u32>().unwrap_or(0) < least || app.fonts.test_files().len() != app.base_fonts.len() + 4 {
                assert!(Instant::now() < until, "{} {:?}", app.document.title, app.fonts.test_files());
                app.poll_load();
                app.poll_page_timer();
                app.draw();
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let of_page = |app: &mut App| app.test_page_read(|_, _, page| {
            let mut book = Book::system();
            book.adopt(&page.unwrap().page_fonts());
            book
        });
        turns(app, 3);
        assert!(app.native_page_active());
        // The window draws with a font before the page hears of it.
        let until = Instant::now() + WATCHDOG;
        let mut first = of_page(app);
        while first.test_files().len() < app.fonts.test_files().len() && Instant::now() < until {
            app.poll_load();
            std::thread::sleep(Duration::from_millis(1));
            first = of_page(app);
        }
        let mine = app.fonts.clone();
        // The installed fonts are in memory once, and those of the page cross
        // with their files.
        let (theirs, ours) = (first.test_files(), app.fonts.test_files());
        let installed = app.base_fonts.len();
        assert!(theirs.len() == installed + 4 && theirs[..installed] == ours[..installed]);
        assert!(theirs[installed..].iter().zip(&ours[installed..]).all(|(one, two)| one.0 == two.0 && one.1 != two.1));
        let next = app.document.title.parse::<u32>().unwrap() + 5;
        turns(app, next);
        let page = of_page(app);
        // Neither side has got other faces with the frames in between.
        assert!(page.test_faces() == first.test_faces() && app.fonts.test_faces() == mine.test_faces());
        let shared: Vec<HashSet<usize>> = [&app.fonts, &app.base_fonts].map(|book| book.test_caches().intersection(&page.test_caches()).copied().collect()).into();
        assert!(shared.iter().all(HashSet::is_empty), "{shared:?}");
        // The window gets its own faces back.
        let plan = app.test_page_read(|_, _, page| page.unwrap().page_fonts().apart());
        let mut home = Book::system();
        home.adopt(&crate::wire::across_line(app.page_side, plan));
        assert!(home.same_faces(&app.fonts));
    }).unwrap();
    std::fs::remove_file(&path).unwrap();
}

/// A result that waits is found without a counter that the page writes.
#[test]
fn the_window_learns_of_a_waiting_result_and_still_takes_it() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let mut worker = pool.spawn(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    assert!(!worker.result_waits());
    let installed = submit(&mut worker, install(1, "Page", None));
    wake.recv_timeout(WATCHDOG).unwrap();
    assert!(worker.result_waits() && worker.result_waits());
    assert_eq!(worker.outstanding(), 1, "a look takes nothing");
    assert_eq!(worker.try_event().unwrap().unwrap().ticket, installed);
    assert!(!worker.result_waits() && !worker.busy());
}

#[test]
fn terminal_load_events_continue_after_refusal_without_replaying_started_notifications() {
    for phase in ["unadmitted", "ready", "load"] {
        terminal_load_interruption(phase, false);
    }
}

#[test]
fn terminal_load_events_do_not_resume_after_explicit_stop() {
    terminal_load_interruption("ready", true);
}

fn terminal_load_interruption(phase: &str, stop: bool) {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let location = crate::navigation::address("https://example.test/terminal", &crate::navigation::Location::home()).unwrap();
    let url = location.url.clone().unwrap();
    let cookies = Arc::new(crate::cookies::Session::default());
    let page_cookies = cookies.clone();
    let mut worker = pool.spawn(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        move |(), page, _| {
            page.set_location(&location);
            page.set_cookie_session(page_cookies.clone());
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let source = r#"
var ready=0, loads=0, shows=0;
function pause(phase) {
    if(phase==='interrupt-here') {
        document.cookie='terminal='+phase;
        while(true){}
    }
}
document.addEventListener('readystatechange',function(){
    if(document.readyState==='complete'){ready++;pause('ready');}
});
window.addEventListener('load',function(){loads++;pause('load');});
window.addEventListener('pageshow',function(event){
    shows++;
    if(!event.isTrusted||event.persisted||document.readyState!=='complete')throw 'terminal event state';
    document.title=[ready,loads,shows].join('/');
});
"#.replace("interrupt-here", phase);
    let installed = submit(&mut worker, install(1, "Waiting", Some(&source)));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    deliver_content_ready(&mut worker, &wake, installed.page_key);
    if phase == "unadmitted" {
        // Stage interruption before the owner admits the terminal event task.
        // The installation and the content event were the first two turns.
        worker.stops.page().stop_turns(3);
    }
    let finishing = submit(&mut worker, Command::FinishLoading(installed.page_key));
    let deadline = Instant::now() + WATCHDOG;
    let entered = format!("terminal={phase}");
    if phase != "unadmitted" {
        while cookies.document(&url) != entered {
            assert!(Instant::now() < deadline, "Terminal {phase} callback never started");
            thread::sleep(Duration::from_millis(1));
        }
        if !stop { assert!(worker.interrupt_turn()); }
    }
    if stop {
        assert!(worker.stop(installed.page_key));
        let resume = submit(&mut worker, Command::Resume(installed.page_key));
        // try_event drops the old generation's completion before exposing Resume.
        let resumed = next(&mut worker, &wake);
        assert_eq!(resumed.ticket, resume);
        assert!(matches!(resumed.completion, Completion::Resumed));
        assert!(resumed.timer_update.flatten().is_none());
        assert_eq!(refused(&mut worker, Command::Present(installed.page_key)), Refusal::Stale);
        submit(&mut worker, Command::FinishLoading(resume.page_key));
        let finished = next(&mut worker, &wake);
        assert!(finished.timer_update.flatten().is_none());
        assert_eq!(worker.take_presentation().unwrap().value, "Waiting");
        // Inspector evaluation does not grant transient user activation.
        submit(&mut worker, Command::Inspector(resume.page_key,
            InspectorCommand::Evaluate("location.assign('/after-stop');".into())));
        next(&mut worker, &wake);
        let requests = batch(&mut worker, &wake, resume.page_key);
        let navigation = requests.navigation.expect("Expected unactivated navigation after Stop");
        assert_eq!(navigation.target.display(), "https://example.test/after-stop");
        assert!(!navigation.replace);
        return;
    }
    submit(&mut worker, Command::BeginNavigation(installed.page_key, 1, Navigation::New));
    let interrupted = next(&mut worker, &wake);
    assert_eq!(interrupted.ticket, finishing);
    assert!(interrupted.timer_update.flatten().is_some());
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Failed(_)));
    assert_eq!(worker.active_page_key(), Some(installed.page_key));
    assert_eq!(worker.take_presentation().unwrap().value, "Waiting");

    assert!(matches!(own_turn(&mut worker, &wake, installed.page_key, Turns::All).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "1/1/1");
    submit(&mut worker, Command::FinishLoading(installed.page_key));
    let finished = next(&mut worker, &wake);
    assert!(finished.timer_update.flatten().is_none());
    assert_eq!(worker.take_presentation().unwrap().value, "1/1/1");
}

#[test]
fn page_worker_stamps_real_startup_timer_and_keyboard_completions_and_never_retargets_stale_input() {
    let (_session, tab, second) = session_tabs();
    let pool = workers(2);
    let (notify, wake) = channel();
    let gui = thread::current().id();
    let mut worker = pool.spawn(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), move |doc, _| {
            assert_ne!(gui, thread::current().id());
            Ok(doc.document.title.clone())
        }).unwrap();
    let first = submit(&mut worker, install(11, "Original", Some(
        "document.title='Started';setTimeout(function(){document.title='Timer ran';},0);",
    )));
    let arrived = next(&mut worker, &wake);
    assert_eq!(arrived.ticket, first);
    assert!(matches!(arrived.completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let snapshot = worker.take_presentation().unwrap();
    assert_eq!(snapshot.ticket, first);
    assert_eq!(snapshot.value, "Started");
    assert!(arrived.timer_update.flatten().is_some());
    deliver_content_ready(&mut worker, &wake, first.page_key);

    let (release, wait) = channel();
    let barrier = submit(&mut worker, Command::ObserveDocument(first.page_key, Box::new(move |_| wait.recv_timeout(WATCHDOG).unwrap())));
    let finished = submit(&mut worker, Command::FinishLoading(first.page_key));
    let key = submit(&mut worker, Command::Keyboard(first.page_key, KeyboardInput::default()));
    assert_eq!(refused(&mut worker, Command::Present(first.page_key)), Refusal::Busy);
    // The timer is due. Its turn takes no place of a command, and goes
    // between two of them.
    worker.allow_turn(first.page_key, Turns::All);
    release.send(()).unwrap();
    assert_eq!(next(&mut worker, &wake).ticket, barrier);
    let timer_event = next(&mut worker, &wake);
    assert!(timer_event.ticket.own());
    assert!(matches!(timer_event.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    let load_event = next(&mut worker, &wake);
    assert_eq!(load_event.ticket, finished);
    assert!(matches!(load_event.completion, Completion::Finished(Some(_))));
    let key_event = next(&mut worker, &wake);
    assert_eq!(key_event.ticket, key);
    assert!(matches!(key_event.completion, Completion::Keyboard(_)));
    assert_eq!(worker.take_presentation().unwrap().value, "Timer ran");

    let replacement = submit(&mut worker, install(12, "Replacement", None));
    assert_ne!(replacement.page_key, first.page_key);
    assert_eq!(refused(&mut worker, Command::Keyboard(first.page_key, KeyboardInput::default())), Refusal::Stale);
    assert!(!worker.stop(first.page_key));
    let foreign = PageKey { tab: second, ..replacement.page_key };
    assert!(!worker.stop(foreign));
    assert_eq!(refused(&mut worker, Command::FinishLoading(foreign)), Refusal::Stale);
    assert_eq!(next(&mut worker, &wake).ticket, replacement);
    assert_eq!(worker.take_presentation().unwrap().value, "Replacement");
}

#[test]
fn timer_remains_scheduled_when_frame_projection_fails() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let mut worker = pool.spawn(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| {
            let title = &doc.document.title;
            if title == "Original" {
                return Err("Fixture refused frame projection".into());
            }
            Ok(title.clone())
        }).unwrap();
    let first = submit(&mut worker, install(11, "Original", Some(
        "setTimeout(function(){document.title='Timer ran';},0);",
    )));
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, first);
    assert!(event.presentation_error.is_some());
    assert!(event.timer_update.flatten().is_some_and(|due| due <= Instant::now()));
    assert!(worker.take_presentation().is_none());
    deliver_content_ready(&mut worker, &wake, first.page_key);

    let event = own_turn(&mut worker, &wake, first.page_key, Turns::All);
    assert!(matches!(event.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(event.timer_update, Some(None));
    assert_eq!(worker.take_presentation().unwrap().value, "Timer ran");
}

#[test]
fn image_callback_microtasks_publish_timer_before_asset_projection() {
    use super::super::page_resource_events::ResourceCommand;

    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let mut worker = pool.spawn(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        |(), page, doc| {
            let sources = (0..doc.nodes.len()).filter_map(|node|
                doc.attr(node, "src").map(|source| (node, source.to_owned()))
            ).collect();
            page.set_initial_images(sources, &Default::default(), true, true);
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let mut command = install(11, "Original", Some(
        r#"
        document.getElementById('picture').onerror = function () {
            Promise.resolve().then(function () {
                setTimeout(function () { document.title = 'Resource timer ran'; }, 0);
            });
        };
        "#,
    ));
    let pictured = crate::html::parse_loaded_document_with_scripting(
        "<!doctype html><title>Original</title><img id='picture' src='/image'>",
        true, &|| Ok(()),
    ).unwrap();
    let node = (0..pictured.nodes.len()).find(|&node| pictured.attr(node, "id") == Some("picture")).unwrap();
    let Command::Install { document, .. } = &mut command else { unreachable!() };
    *document = DocumentStart::of(Side::TEST, pictured);
    let first = submit(&mut worker, command);
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "Original");
    deliver_content_ready(&mut worker, &wake, first.page_key);
    assert_eq!(worker.take_presentation().unwrap().value, "Original");

    let command = ResourceCommand::Initial {
        pictures: Default::default(), outcomes: vec![(node, false)], budget: Default::default(), dispatch_events: true,
    };
    let delivery = submit(&mut worker, Command::Resource(first.page_key, Box::new(command)));
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, delivery);
    assert!(matches!(event.completion, Completion::Resource(ResourceResult::Images { parser: true, .. })));
    assert!(event.timer_update.flatten().is_some_and(|due| due <= Instant::now()));
    assert!(worker.take_presentation().is_none());

    // The window has the picture. The timer waits for the frame that shows it.
    nothing_is_due(&mut worker, &wake, first.page_key, Turns::All);
    submit(&mut worker, Command::Present(first.page_key));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Presented { projected: true }));
    assert_eq!(worker.take_presentation().unwrap().value, "Original");
    let event = own_turn(&mut worker, &wake, first.page_key, Turns::All);
    assert!(matches!(event.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(event.timer_update, Some(None));
    assert_eq!(worker.take_presentation().unwrap().value, "Resource timer ran");
}

#[test]
fn page_worker_stop_bypasses_exhausted_credits_and_resume_cannot_rebind_queued_input() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let first = submit(&mut worker, install(1, "First", None));
    next(&mut worker, &wake);
    let pending = submit(&mut worker, Command::Keyboard(first.page_key, KeyboardInput::default()));
    let replacement = match worker.try_submit(install(2, "Next", None)) {
        Err((Refusal::Busy, request)) => request,
        _ => panic!("Expected intact installation request while the only credit is occupied"),
    };
    assert!(worker.stop(first.page_key));
    assert!(worker.take_presentation().is_none());
    assert_eq!(refused(&mut worker, Command::Keyboard(first.page_key, KeyboardInput::default())), Refusal::Stopped);
    let retired = next(&mut worker, &wake);
    assert_eq!(retired.ticket, pending);
    assert!(matches!(retired.completion, Completion::Retired));
    let resumed = submit(&mut worker, Command::Resume(first.page_key));
    assert_ne!(first.page_key, resumed.page_key);
    assert!(!worker.stop(first.page_key));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Resumed));
    let last = submit(&mut worker, replacement);
    assert_eq!(next(&mut worker, &wake).ticket, last);
    assert_eq!(worker.take_presentation().unwrap().value, "Next");
}

#[test]
fn navigation_interrupt_retires_only_queued_paints_before_preflight() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let (entered, blocked) = channel();
    let (release, wait) = channel();
    let count = Arc::new(AtomicU64::new(0));
    let paints = count.clone();
    let mut worker = workers(1).spawn(
        tab, 5, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), move |doc, _| {
            paints.fetch_add(1, Ordering::Relaxed);
            Ok(doc.document.title.clone())
        },
    ).unwrap();
    let owner = submit(&mut worker, install(1, "Original", Some(r#"
        setTimeout(function(){document.title='Timer';},60000);
        document.addEventListener('keydown',function(e){document.title='Input '+e.key;});
    "#))).page_key;
    assert!(next(&mut worker, &wake).timer_update.flatten().is_some());
    assert_eq!(worker.take_presentation().unwrap().value, "Original");
    let active = submit(&mut worker, Command::ObserveDocument(owner, Box::new(move |_| {
        entered.send(()).unwrap();
        wait.recv_timeout(WATCHDOG).unwrap();
    })));
    blocked.recv_timeout(WATCHDOG).unwrap();
    let first = submit(&mut worker, Command::Present(owner));
    let key = submit(&mut worker, Command::Keyboard(owner, KeyboardInput {
        down: true, key: "x".into(), code: "KeyX".into(), key_code: 88, ..Default::default()
    }));
    let second = submit(&mut worker, Command::Present(owner));
    assert!(worker.interrupt_for_navigation());
    let check = submit(&mut worker, Command::BeforeUnload(owner));
    release.send(()).unwrap();
    assert_eq!(next(&mut worker, &wake).ticket, active);
    for ticket in [first, key, second, check] {
        let event = next(&mut worker, &wake);
        assert_eq!(event.ticket, ticket);
        assert!(event.timer_update.flatten().is_some());
        if ticket == key {
            assert!(matches!(event.completion, Completion::Keyboard(Outcome { errors: 0, .. })));
        } else if ticket == check {
            assert!(matches!(event.completion, Completion::BeforeUnload(Ok(false), None)));
        } else {
            assert!(matches!(event.completion, Completion::Presented { projected: false }));
        }
    }
    assert_eq!(count.load(Ordering::Relaxed), 2);
    assert_eq!(worker.take_presentation().unwrap().value, "Input x");
    let fresh = submit(&mut worker, Command::Present(owner));
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, fresh);
    assert!(matches!(event.completion, Completion::Presented { projected: true }));
    assert_eq!(worker.take_presentation().unwrap().ticket, fresh);
    assert!(!worker.busy());
}

#[test]
fn navigation_interrupt_keeps_the_committed_document_and_its_next_timer_after_refusal() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let location = crate::navigation::address("https://navigation.example.test/", &crate::navigation::Location::home()).unwrap();
    let url = location.url.clone().unwrap();
    let cookies = Arc::new(crate::cookies::Session::default());
    let page_cookies = cookies.clone();
    let mut worker = pool.spawn(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        move |(), page, _| {
            page.set_location(&location);
            page.set_cookie_session(page_cookies.clone());
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(9, "current", Some(
        "var calls=0;setTimeout(function(){calls++;document.cookie='entered=yes';while(true){}},0);
         setTimeout(function(){document.title='retained '+calls;},0);")));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    deliver_content_ready(&mut worker, &wake, installed.page_key);
    worker.allow_turn(installed.page_key, Turns::All);
    let deadline = Instant::now() + WATCHDOG;
    while cookies.document(&url) != "entered=yes" {
        assert!(Instant::now() < deadline, "The first callback never started");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(worker.interrupt_turn());
    // This fixture has no transferable browser history authority. Its checked
    // navigation must fail and leave the current document installed.
    submit(&mut worker, Command::BeginNavigation(installed.page_key, 1, Navigation::New));
    assert!(next(&mut worker, &wake).ticket.own());
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Failed(_)));
    assert_eq!(worker.active_page_key(), Some(installed.page_key));
    assert!(matches!(own_turn(&mut worker, &wake, installed.page_key, Turns::All).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "retained 1");
}

#[test]
fn microtasks_behind_an_interrupted_one_run_before_the_next_timer() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let location = crate::navigation::address("https://navigation.example.test/", &crate::navigation::Location::home()).unwrap();
    let url = location.url.clone().unwrap();
    let cookies = Arc::new(crate::cookies::Session::default());
    let page_cookies = cookies.clone();
    let mut worker = pool.spawn(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        move |(), page, _| {
            page.set_location(&location);
            page.set_cookie_session(page_cookies.clone());
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(9, "current", Some(
        "var order=[];setTimeout(function(){
            Promise.resolve().then(function(){order.push('cut');document.cookie='entered=yes';while(true){}});
            Promise.resolve().then(function(){order.push('reaction');});
            queueMicrotask(function(){order.push('microtask');});
         },0);
         setTimeout(function(){document.title=order.join(' ');},0);")));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    deliver_content_ready(&mut worker, &wake, installed.page_key);
    worker.allow_turn(installed.page_key, Turns::All);
    let deadline = Instant::now() + WATCHDOG;
    while cookies.document(&url) != "entered=yes" {
        assert!(Instant::now() < deadline, "The first callback never started");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(worker.interrupt_turn());
    // This fixture has no transferable browser history authority. Its checked
    // navigation must fail and leave the current document installed.
    submit(&mut worker, Command::BeginNavigation(installed.page_key, 1, Navigation::New));
    assert!(next(&mut worker, &wake).ticket.own());
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Failed(_)));
    assert_eq!(worker.active_page_key(), Some(installed.page_key));
    for _ in 0..2 {
        assert!(matches!(own_turn(&mut worker, &wake, installed.page_key, Turns::All).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    }
    assert_eq!(worker.take_presentation().unwrap().value, "cut reaction microtask");
}

#[test]
fn page_worker_visibility_delivery_survives_interrupted_projection_and_refused_navigation() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let (projected, projecting) = channel();
    let (release, projection_release) = channel();
    let mut blocked = false;
    let mut worker = pool.spawn(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        |(), page, _| {
            page.set_initial_document_visibility(true);
            Ok(())
        }, move |doc, signal| {
            if !blocked && doc.document.title == "hidden once" {
                blocked = true;
                projected.send(()).unwrap();
                projection_release.recv_timeout(WATCHDOG).unwrap();
                assert!(signal.is_cancelled(), "Presentation must remain preemptible");
            }
            Ok(doc.document.title.clone())
        }).unwrap();
    let installed = submit(&mut worker, install(9, "visible", Some(
        "document.addEventListener('visibilitychange',function(){
           queueMicrotask(function(){document.title=document.visibilityState+' once';});
         },{once:true});")));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let changed = submit(&mut worker, Command::Visibility(installed.page_key, false));
    projecting.recv_timeout(WATCHDOG).unwrap();
    let interrupted = worker.interrupt_turn();
    release.send(()).unwrap();
    assert!(interrupted);
    let refused = submit(&mut worker, Command::BeginNavigation(installed.page_key, 1, Navigation::New));
    let delivered = next(&mut worker, &wake);
    assert_eq!(delivered.ticket, changed);
    assert!(matches!(delivered.completion, Completion::Visibility));
    let rejected = next(&mut worker, &wake);
    assert_eq!(rejected.ticket, refused);
    assert!(matches!(rejected.completion, Completion::Failed(_)));
    assert_eq!(worker.active_page_key(), Some(installed.page_key));
    let observed = submit(&mut worker, Command::Present(installed.page_key));
    assert_eq!(next(&mut worker, &wake).ticket, observed);
    assert_eq!(worker.take_presentation().unwrap().value, "hidden once");
}

#[test]
fn page_worker_drop_returns_before_running_startup_retires_its_tab_slot() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (entered, active) = channel();
    let (release, gate) = channel();
    let (notify, retired) = channel();
    let mut worker = pool.spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        move |(), _, _| {
            entered.send(()).unwrap();
            gate.recv_timeout(WATCHDOG).map_err(|e| e.to_string())?;
            Ok(())
        }, |_, _| Ok(())).unwrap();
    submit(&mut worker, install(1, "First", Some("0;")));
    active.recv_timeout(WATCHDOG).unwrap();
    // The start waits for the gate until the watchdog ends it.
    let begun = Instant::now();
    drop(worker);
    assert!(begun.elapsed() < WATCHDOG, "The caller joined a running page worker");
    let duplicate = pool.spawn(tab, 1, Arc::new(|| {}), |(): (), _, _| Ok(()), |_, _| Ok(()));
    assert!(matches!(duplicate, Err(e) if e.kind() == io::ErrorKind::WouldBlock));
    release.send(()).unwrap();
    retired.recv_timeout(WATCHDOG).expect("The retiring worker never released its slot");
    assert!(pool.spawn(tab, 1, Arc::new(|| {}), |(): (), _, _| Ok(()), |_, _| Ok(())).is_ok());
}

fn history_event_context(location: &crate::navigation::Location, epoch: u64) -> PageStartup<'static> {
    let mut app = App::new();
    app.page_side = Side::TEST;
    app.location = location.clone();
    app.base_location = location.clone();
    app.base_is_document_url = true;
    app.script_epoch = epoch;
    app.page_startup(None, Default::default(), false).into_owned()
}
fn history_event_document(script: bool) -> DocumentStart {
    DocumentStart::of(Side::TEST, crate::html::parse_loaded_document_with_scripting("<title>History</title>", script, &|| Ok(())).unwrap())
}

#[test]
fn beforeunload_after_stop_delivers_prompt_and_history_without_outgoing_paint() {
    use crate::navigation::{self, Location};
    use crate::session_history::{BYTE_ALLOWANCE, Data, Entry};

    let url = navigation::address("https://history.example.test/page", &Location::home()).unwrap();
    let mut stack = Stack::new(BYTE_ALLOWANCE);
    stack.update(Entry {
        scroll_restoration: Default::default(), location: url.clone(), scroll: 0,
        request: crate::http::Request::Get, document: 1, data: Data::Null,
    }, false).unwrap();
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let paints = Arc::new(AtomicU64::new(0));
    let counter = paints.clone();
    let (mut worker, _returned) = workers(1).spawn_with_history(
        tab, 2, Arc::new(move || { let _ = notify.send(()); }), stack, move |doc, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(doc.document.title.clone())
        },
    ).map_err(|(error, _)| error).unwrap();
    let installed = submit(&mut worker, Command::Install {
        document_epoch: 1, document: history_event_document(true),
        sources: vec![Script { node: 0, label: "Leave check".into(), source: r#"
            window.onbeforeunload=function(){
                history.replaceState(42,'','?changed');
                document.title='Retained';
                setTimeout(function(){document.title='Later';},5000);
                return 'confirm';
            };
        "#.into() }],
        policy: PolicySet::default(), context: history_event_context(&url, 1),
    });
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    submit(&mut worker, Command::Keyboard(installed.page_key, KeyboardInput {
        down: true, key: "a".into(), code: "KeyA".into(), key_code: 65, ..Default::default()
    }));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Keyboard(_)));
    assert!(worker.take_presentation().is_some());
    let before = paints.load(Ordering::Relaxed);
    assert!(worker.stop(installed.page_key));
    let resumed = submit(&mut worker, Command::ResumeForNavigation(installed.page_key));
    let check = submit(&mut worker, Command::BeforeUnload(resumed.page_key));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Resumed));
    let result = next(&mut worker, &wake);
    assert_eq!(result.ticket, check);
    let Completion::BeforeUnload(Ok(true), Some(view)) = result.completion else {
        panic!("The activated document must request confirmation and return its history");
    };
    assert!(view.address.ends_with("?changed"));
    assert!(result.timer_update.flatten().is_some());
    assert_eq!(paints.load(Ordering::Relaxed), before);
    assert!(worker.take_presentation().is_none());
    // Declining the navigation lets the retained owner paint its changes.
    let refresh = submit(&mut worker, Command::Present(resumed.page_key));
    assert_eq!(next(&mut worker, &wake).ticket, refresh);
    assert_eq!(worker.take_presentation().unwrap().value.page, "Retained");
    assert_eq!(paints.load(Ordering::Relaxed), before + 1);
}

#[test]
fn worker_commits_later_traversal_restores_script_state_and_retags_same_document_siblings() {
    use crate::http::Request;
    use crate::navigation::{self, Location};
    use crate::session_history::{BYTE_ALLOWANCE, Data, Entry};

    let previous = navigation::address("https://history.example.test/earlier", &Location::home()).unwrap();
    let mut target = previous.clone();
    target.fragment = Some("target".into());
    let current = navigation::address("https://history.example.test/current", &Location::home()).unwrap();
    let post = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: b"kept=once".to_vec(), origin: current.url.clone() };
    let mut stack = Stack::new(BYTE_ALLOWANCE);
    for (location, epoch, request, data) in [
        (previous.clone(), 10, Request::Get, Data::Null),
        (target.clone(), 10, post.clone(), Data::Number(77.0)),
        (current.clone(), 11, Request::Get, Data::Null),
    ] {
        stack.update(Entry { scroll_restoration: Default::default(), location, scroll: 5, request, document: epoch, data }, false).unwrap();
    }
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let (mut worker, returned) = pool.spawn_with_history(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        stack, |doc, _| Ok(doc.document.title.clone())).map_err(|(error, _)| error).unwrap();
    let initial = submit(&mut worker, Command::Install { document_epoch: 11, document: history_event_document(true),
        sources: vec![Script { node: 0, label: "Current".into(), source:
            "var count=10;setTimeout(function(){document.title='original '+(++count);},0);".into() }],
        policy: PolicySet::default(), context: history_event_context(&current, 11) });
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let back = worker.take_presentation().unwrap().value.history.unwrap().controls.select(-1).unwrap();

    submit(&mut worker, Command::BeginNavigation(initial.page_key, 1, Navigation::Traverse(back)));
    let Completion::NavigationPending(first, controls) = next(&mut worker, &wake).completion else { panic!("Back not admitted") };
    submit(&mut worker, Command::BeginNavigation(initial.page_key, 2, Navigation::Traverse(controls.select(1).unwrap())));
    let Completion::NavigationPending(second, _) = next(&mut worker, &wake).completion else { panic!("pending Forward not admitted") };
    submit(&mut worker, Command::CancelNavigation(first));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::NavigationCancelled(false, _)));
    submit(&mut worker, Command::CancelNavigation(second));
    let Completion::NavigationCancelled(true, Some(controls)) = next(&mut worker, &wake).completion else { panic!("pending history not cancelled") };
    submit(&mut worker, Command::BeginNavigation(initial.page_key, 3, Navigation::Traverse(controls.select(-1).unwrap())));
    let Completion::NavigationPending(approved, _) = next(&mut worker, &wake).completion else { panic!("fresh Back not admitted") };

    // An unredirected history completion cannot silently exchange the original POST for a GET.
    submit(&mut worker, Command::install_navigation(approved, history_event_context(&target, 12), history_event_document(false),
        vec![], PolicySet::default(), Request::Get, false, 88));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::NavigationRejected(_)));
    assert_eq!(worker.active_page_key(), Some(initial.page_key));
    let resumed = submit(&mut worker, Command::ResumeCommitted(initial.page_key));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Resumed));
    let view = worker.take_presentation().unwrap().value.history.unwrap();
    assert_eq!(view.address, current.display());
    deliver_content_ready(&mut worker, &wake, resumed.page_key);
    assert!(matches!(own_turn(&mut worker, &wake, resumed.page_key, Turns::All).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value.page, "original 11");
    submit(&mut worker, Command::BeginNavigation(resumed.page_key, 4, Navigation::Traverse(view.controls.select(-1).unwrap())));
    let Completion::NavigationPending(approved, _) = next(&mut worker, &wake).completion else { panic!("fresh navigation not admitted") };

    let sources = vec![Script { node: 0, label: "restored history".into(), source:
        "if(history.state!==77)throw 'restore';history.replaceState(42,'','#landed');document.title='restored';".into() }];
    let admitted = submit(&mut worker, Command::AdmitNavigation { pending: approved, document_epoch: 12,
        location: target.clone(), request: post.clone(), redirected: false, prior_scroll: 88 });
    assert!(matches!(next(&mut worker, &wake).completion, Completion::NavigationAdmitted(_)));
    assert!(matches!(worker.try_submit(Command::Present(admitted.page_key)), Err((Refusal::Busy, _))));
    assert!(worker.take_presentation().is_none());
    let installed = submit(&mut worker, Command::StartAdmitted { page_key: admitted.page_key, document: history_event_document(true),
        sources, policy: PolicySet::default(), context: history_event_context(&target, 12) });
    assert_eq!(installed.page_key, admitted.page_key);
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let view = worker.take_presentation().unwrap();
    assert_eq!(view.ticket, installed);
    assert_eq!(view.value.page, "restored");
    let history = view.value.history.unwrap();
    assert!(history.address.ends_with("#landed"));
    submit(&mut worker, Command::SelectHistory(installed.page_key, history.controls.select(-1).unwrap()));
    let Completion::HistorySelection(Some(sibling)) = next(&mut worker, &wake).completion else { panic!("sibling was lost") };
    assert_eq!(sibling.location, previous);
    assert!(sibling.is_same_document(12, &target));
    submit(&mut worker, Command::TraverseSameDocument(installed.page_key, sibling.selection, 26));
    let Completion::HistoryTraversed(Some(HistoryCommit { target: committed, controls: moved, .. })) = next(&mut worker, &wake).completion else { panic!("same-document Back did not commit") };
    assert_eq!(committed.location, previous);
    submit(&mut worker, Command::TraverseSameDocument(installed.page_key, sibling.selection, 99));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::HistoryTraversed(None)));
    submit(&mut worker, Command::TraverseSameDocument(installed.page_key, moved.select(1).unwrap(), 17));
    let Completion::HistoryTraversed(Some(HistoryCommit { target: committed, .. })) = next(&mut worker, &wake).completion else { panic!("same-document Forward did not commit") };
    assert_eq!(committed.restored_scroll, Some(26));
    assert!(committed.location.display().ends_with("#landed"));
    drop(worker);
    let deadline = Instant::now() + WATCHDOG;
    let stack = loop {
        if let Some(stack) = returned.try_take().unwrap() { break stack; }
        wake.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
    };
    assert_eq!((stack.len(), stack.index()), (3, 1));
    let selected = stack.current().unwrap();
    assert_eq!(selected.request, post);
    assert!(matches!(selected.data, Data::Number(42.0)));
    assert_eq!(stack.entry(2).unwrap().scroll, 88);
}

#[test]
fn initial_fragment_withdrawal_prevents_queued_author_work() {
    use crate::http::Request;
    use crate::navigation::{self, Location};
    use crate::session_history::{Entry, Stack, BYTE_ALLOWANCE};
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let start = navigation::address("https://history.test/initial#target", &Location::home()).unwrap();
    let mut stack = Stack::new(BYTE_ALLOWANCE);
    stack.update(Entry { scroll_restoration: Default::default(), location: start.clone(), document: 9,
        scroll: 0, request: Request::Get, data: Default::default() }, false).unwrap();
    let (mut worker, _) = pool.spawn_with_history(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        stack, |doc, _| Ok(doc.document.title.clone())).map_err(|(error, _)| error).unwrap();
    let document = crate::html::parse_loaded_document_with_scripting(
        "<title>ready</title><p id=target hidden=until-found>Target</p>", true, &|| Ok(()),
    ).unwrap();
    let installed = submit(&mut worker, Command::Install { document_epoch: 9, document: DocumentStart::of(Side::TEST, document),
        sources: vec![Script { node: 0, label: "queued fragment".into(),
            source: "document.addEventListener('beforematch',function(){history.scrollRestoration='manual';document.title+=' revealed';});".into() }],
        policy: PolicySet::default(), context: history_event_context(&start, 9) });
    assert!(matches!(worker.try_submit(Command::InitialFragment(
        installed.page_key, start.clone(),
    )), Err((Refusal::Busy, _))));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    deliver_content_ready(&mut worker, &wake, installed.page_key);

    let (entered, observing) = channel();
    let (release, observation_release) = channel();
    let observed = submit(&mut worker, Command::ObserveDocument(installed.page_key, Box::new(move |_| {
        entered.send(()).unwrap();
        observation_release.recv_timeout(WATCHDOG).unwrap();
    })));
    observing.recv_timeout(WATCHDOG).unwrap();
    let initial = submit(&mut worker, Command::InitialFragment(installed.page_key, start.clone()));
    worker.withdraw(initial);
    release.send(()).unwrap();
    assert_eq!(next(&mut worker, &wake).ticket, observed);
    let skipped = next(&mut worker, &wake);
    assert_eq!(skipped.ticket, initial);
    assert!(matches!(skipped.completion, Completion::InitialFragment(None)));
    assert_eq!(worker.take_presentation().unwrap().value.page, "ready");

    let replace = |worker: &mut _, name| {
        submit(worker, Command::Inspector(installed.page_key, InspectorCommand::Evaluate(
            format!("history.replaceState(null,'','#{name}');"),
        )));
        assert!(matches!(next(worker, &wake).completion, Completion::Inspector { evaluated: true, .. }));
    };
    replace(&mut worker, "elsewhere");
    submit(&mut worker, Command::InitialFragment(installed.page_key, start.clone()));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::InitialFragment(None)));
    assert_eq!(worker.take_presentation().unwrap().value.page, "ready");
    replace(&mut worker, "target");
    submit(&mut worker, Command::InitialFragment(installed.page_key, start.clone()));
    let Completion::InitialFragment(Some(InitialFragmentCommit { target: Ok(IndicatedPart::Element(node)), history, selection_entry_revision: revision, moved: true })) =
        next(&mut worker, &wake).completion else { panic!("Expected selected fragment") };
    assert_eq!(worker.take_presentation().unwrap().value.page, "ready revealed");
    assert!(history.controls.revision() > revision);
    assert_eq!(history.controls.active_entry_revision(), revision);

    let (entered, observing) = channel();
    let (release, observation_release) = channel();
    let observed = submit(&mut worker, Command::ObserveDocument(installed.page_key, Box::new(move |doc| {
        entered.send(doc.scripting.as_ref().and_then(Page::dom_commit_generation)).unwrap();
        observation_release.recv_timeout(WATCHDOG).unwrap();
    })));
    let dom_generation = observing.recv_timeout(WATCHDOG).unwrap();
    let request = |previous_focus, entry_revision| Command::FocusFragment(installed.page_key, FragmentFocusRequest {
        location: start.clone(), entry_revision, node, previous_focus, dom_generation, focusable: false,
    });
    let cancelled = submit(&mut worker, request(None, revision));
    worker.withdraw(cancelled);
    release.send(()).unwrap();
    assert_eq!(next(&mut worker, &wake).ticket, observed);
    let result = next(&mut worker, &wake);
    assert_eq!(result.ticket, cancelled);
    assert!(matches!(result.completion, Completion::FocusedFragment(false)));

    submit(&mut worker, request(Some(node), revision));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::FocusedFragment(false)));
    submit(&mut worker, request(None, revision));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::FocusedFragment(true)));
    submit(&mut worker, Command::Inspector(installed.page_key, InspectorCommand::Evaluate(
        "history.pushState(1,'','#target');".into(),
    )));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Inspector { evaluated: true, .. }));
    let history = worker.take_presentation().unwrap().value.history.unwrap();
    assert!(history.controls.active_entry_revision() > revision);
    let mut current = start.clone();
    assert!(history.update_location(&mut current));
    assert_eq!(current, start);
    submit(&mut worker, request(None, revision));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::FocusedFragment(false)));
}

#[test]
fn fragment_revealing_survives_interrupted_projection_and_refused_navigation() {
    use crate::http::Request;
    use crate::navigation::{self, Location};
    use crate::session_history::{Entry, Stack, BYTE_ALLOWANCE};
    let start = navigation::address("https://history.example.test/reveal", &Location::home()).unwrap();
    let fragment = navigation::resolve("#target", &start).unwrap();
    let mut stack = Stack::new(BYTE_ALLOWANCE);
    stack.update(Entry { scroll_restoration: Default::default(), location: start.clone(), document: 9, scroll: 0,
        request: Request::Get, data: Default::default() }, false).unwrap();
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let (projected, projecting) = channel();
    let (release, projection_release) = channel();
    let mut blocked = false;
    let (mut worker, _) = pool.spawn_with_history(tab, 3, Arc::new(move || { let _ = notify.send(()); }),
        stack, move |doc, signal| {
            if doc.document.title == "ready revealed" && !blocked {
                let target = doc.document.indicated_fragment_element("target", || Ok(())).unwrap().unwrap();
                assert_eq!(doc.document.attr(target, "hidden"), None);
                blocked = true;
                projected.send(()).unwrap();
                projection_release.recv_timeout(WATCHDOG).unwrap();
                assert!(signal.is_cancelled(), "The frame projection must remain preemptible");
            }
            Ok(doc.document.title.clone())
        }).map_err(|(error, _)| error).unwrap();
    let document = crate::html::parse_loaded_document_with_scripting(
        "<title>ready</title><p id=target hidden=until-found>Target</p>", true, &|| Ok(()),
    ).unwrap();
    let installed = submit(&mut worker, Command::Install { document_epoch: 9, document: DocumentStart::of(Side::TEST, document),
        sources: vec![Script { node: 0, label: "fragment notification".into(), source: r#"
document.addEventListener('beforematch',function(){
    queueMicrotask(function(){document.title+=' revealed';});
});
window.onhashchange=function(){document.title+=' hashchange';};
"#.into() }], policy: PolicySet::default(), context: history_event_context(&start, 9) });
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let controls = worker.take_presentation().unwrap().value.history.unwrap().controls;
    deliver_content_ready(&mut worker, &wake, installed.page_key);
    let reveal = submit(&mut worker, Command::Fragment(installed.page_key, controls, fragment.clone(), false, 0));
    projecting.recv_timeout(WATCHDOG).unwrap();
    assert!(worker.interrupt_turn());
    release.send(()).unwrap();
    let refused = submit(&mut worker, Command::BeginNavigation(installed.page_key, 0, Navigation::New));
    let delivered = next(&mut worker, &wake);
    assert_eq!(delivered.ticket, reveal);
    let Completion::HistoryFragment(Some(commit)) = delivered.completion else { panic!("The fragment must stay committed") };
    assert_eq!(commit.target.location, fragment);
    assert!(delivered.timer_update.flatten().is_some(), "An interrupted frame must leave the later hashchange runnable");
    let rejected = next(&mut worker, &wake);
    assert_eq!(rejected.ticket, refused);
    assert!(matches!(rejected.completion, Completion::Failed(_)));
    assert_eq!(worker.active_page_key(), Some(installed.page_key));
    own_turn(&mut worker, &wake, installed.page_key, Turns::All);
    assert_eq!(worker.take_presentation().unwrap().value.page, "ready revealed hashchange");
}

#[test]
fn history_event_worker_uses_commit_state_and_captured_urls_on_separate_turns() {
    use crate::http::Request;
    use crate::navigation::{self, Location};
    use crate::session_history::{Data, Entry, Stack, BYTE_ALLOWANCE};
    let start = navigation::address("https://history.example.test/page", &Location::home()).unwrap();
    let fragment = navigation::address("#next", &start).unwrap();
    let mut stack = Stack::new(BYTE_ALLOWANCE);
    stack.update(Entry { scroll_restoration: Default::default(), location: start.clone(), document: 9, scroll: 0, request: Request::Get,
        data: Data::Number(7.0) }, false).unwrap();
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let (mut worker, _) = pool.spawn_with_history(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        stack, |doc, _| Ok(doc.document.title.clone())).map_err(|(error, _)| error).unwrap();
    let source = r#"
var log='', nativePop;
document.body.onpopstate=function(e){
    if(!(e instanceof PopStateEvent)||!e.isTrusted||e.target!==window||e.currentTarget!==window||
       e.state!==history.state||e.hasUAVisualTransition||e.bubbles||e.cancelable)throw 'committed popstate';
    nativePop=e;
    log+='P'+e.state+location.hash;
    if(e.state===null)history.replaceState(8,'','#updated');
    Promise.resolve().then(function(){log+='m';document.title=log;});
};
var hashHandler=function(e){
    if(!(e instanceof HashChangeEvent)||!e.isTrusted||e.target!==window||e.currentTarget!==window||
       e.bubbles||e.cancelable||nativePop.currentTarget!==null)throw 'queued trusted hashchange';
    log+='H'+e.oldURL.slice('https://history.example.test/page'.length)+'>'+e.newURL.slice('https://history.example.test/page'.length);
    document.title=log;
};
window.onhashchange=hashHandler;
if(window.onpopstate!==document.body.onpopstate||document.body.onhashchange!==hashHandler)throw 'body aliases';
history.replaceState(7,'','');
document.title='ready';
"#;
    let installed = submit(&mut worker, Command::Install { document_epoch: 9, document: history_event_document(true),
        sources: vec![Script { node: 0, label: "history event test".into(), source: source.into() }],
        policy: PolicySet::default(), context: history_event_context(&start, 9) });
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    let view = worker.take_presentation().unwrap().value;
    assert_eq!(view.page, "ready");
    let controls = view.history.unwrap().controls;
    deliver_content_ready(&mut worker, &wake, installed.page_key);

    submit(&mut worker, Command::Fragment(installed.page_key, controls, fragment.clone(), false, 11));
    let event = next(&mut worker, &wake);
    let Completion::HistoryFragment(Some(HistoryCommit { target: committed, controls: pre_handler, updated, .. })) = event.completion else {
        panic!("fragment navigation did not commit");
    };
    assert_eq!(committed.location, fragment);
    assert!(event.timer_update.flatten().is_some());
    let view = worker.take_presentation().unwrap().value;
    assert_eq!(view.page, "Pnull#nextm");
    let history = view.history.unwrap();
    assert!(history.address.ends_with("#updated"));
    assert!(history.controls.revision() > pre_handler.revision());
    assert_eq!(updated.unwrap().controls, history.controls);

    assert!(matches!(own_turn(&mut worker, &wake, installed.page_key, Turns::All).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    let view = worker.take_presentation().unwrap().value;
    assert_eq!(view.page, "Pnull#nextmH>#next");

    submit(&mut worker, Command::TraverseSameDocument(installed.page_key, history.controls.select(-1).unwrap(), 21));
    let event = next(&mut worker, &wake);
    let Completion::HistoryTraversed(Some(HistoryCommit { target, controls, .. })) = event.completion else { panic!("Back did not commit") };
    assert_eq!(target.location, start);
    assert!(event.timer_update.flatten().is_some());
    assert_eq!(worker.take_presentation().unwrap().value.page, "Pnull#nextmH>#nextP7m");
    assert!(matches!(own_turn(&mut worker, &wake, installed.page_key, Turns::All).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    let view = worker.take_presentation().unwrap().value;
    assert_eq!(view.page, "Pnull#nextmH>#nextP7mH#updated>");

    submit(&mut worker, Command::TraverseSameDocument(installed.page_key, controls.select(0).unwrap(), 21));
    let event = next(&mut worker, &wake);
    assert!(matches!(event.completion, Completion::HistoryTraversed(Some(_))));
    assert_eq!(event.timer_update, Some(None));
    assert_eq!(worker.take_presentation().unwrap().value.page, view.page);
}

#[test]
fn page_worker_selects_a_history_target_without_scripting_or_replaying_a_post() {
    use crate::http::Request;
    use crate::navigation::{self, Location};
    use crate::session_history::{BYTE_ALLOWANCE, Data, Entry};

    let (_session, tab, other_tab) = session_tabs();
    let address = navigation::address("https://history.example.test/browse", &Location::home()).unwrap();
    let previous = navigation::address("https://history.example.test/submitted", &Location::home()).unwrap();
    let mut app = App::new();
    app.page_side = Side::TEST;
    app.location = address.clone();
    app.base_location = address.clone();
    app.script_epoch = 9;
    let context = app.page_startup(None, Default::default(), false).into_owned();
    let mut stack = Stack::new(BYTE_ALLOWANCE);
    let post = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: b"original=post".to_vec(), origin: address.url.clone() };
    stack.update(Entry {
        scroll_restoration: Default::default(),
        location: previous.clone(), request: post.clone(), scroll: 12, document: 8, data: Data::Null,
    }, false).unwrap();
    stack.update(Entry {
        scroll_restoration: Default::default(),
        location: address.clone(), request: Request::Get, scroll: 0, document: 9, data: Data::Null,
    }, false).unwrap();
    let pool = workers(1);
    let (notify, wake) = channel();
    let (mut worker, returned) = pool.spawn_with_history(tab, 2,
        Arc::new(move || { let _ = notify.send(()); }), stack, |_, _| Ok(())
    ).map_err(|(error, _)| error).unwrap();
    let document = crate::html::parse_loaded_document_with_scripting("<title>No script</title>", false, &|| Ok(())).unwrap();
    let installed = submit(&mut worker, Command::Install {
        document_epoch: 9, document: DocumentStart::of(Side::TEST, document), policy: PolicySet::default(), context, sources: Vec::new(),
    });
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(None)));
    let view = worker.take_presentation().unwrap().value.history.unwrap();
    let selection = view.controls.select(-1).unwrap();
    let foreign = PageKey { tab: other_tab, ..installed.page_key };
    assert!(matches!(worker.try_submit(Command::SelectHistory(foreign, selection)), Err((Refusal::Stale, _))));
    let ticket = submit(&mut worker, Command::SelectHistory(installed.page_key, selection));
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, ticket);
    let Completion::HistorySelection(Some(target)) = event.completion else { panic!("history target lost") };
    assert!(!target.is_same_document(9, &address));
    assert_eq!((target.location, target.request, target.restored_scroll), (previous, post, Some(12)));
    assert!(worker.take_presentation().is_none(), "selecting a target should not repaint the page");
    drop(worker);
    let deadline = Instant::now() + WATCHDOG;
    let stack = loop {
        if let Some(stack) = returned.try_take().unwrap() { break stack; }
        wake.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
    };
    assert_eq!((stack.index(), &stack.current().unwrap().location), (1, &address));
}

#[test]
fn page_worker_restores_the_same_history_mutated_by_startup_and_preserves_it_on_refused_spawn() {
    use crate::http::Request;
    use crate::navigation::{self, Location};
    use crate::session_history::{BYTE_ALLOWANCE, Data, Entry};

    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let address = navigation::address("https://history.example.test/page", &Location::home()).unwrap();
    let mut app = App::new();
    app.page_side = Side::TEST;
    app.location = address.clone();
    app.base_location = address.clone();
    app.base_is_document_url = true;
    app.script_epoch = 17;
    let context = app.page_startup(None, Default::default(), false).into_owned();

    let mut stack = Stack::new(BYTE_ALLOWANCE);
    stack.update(Entry {
        scroll_restoration: Default::default(),
        location: address.clone(), scroll: 0, request: Request::Get, document: 17, data: Data::Number(19.0),
    }, false).unwrap();
    let (mut worker, returned) = pool.spawn_with_history(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        stack, |doc, _| Ok(doc.document.title.clone())).map_err(|(e, _)| e).unwrap();
    assert!(returned.try_take().unwrap().is_none());
    let document = crate::html::parse_loaded_document_with_scripting("<title>Pending</title>", true, &|| Ok(())).unwrap();
    let installed = submit(&mut worker, Command::Install {
        document_epoch: 17, document: DocumentStart::of(Side::TEST, document), policy: PolicySet::default(), context,
        sources: vec![Script { node: 0, label: "Inline history fixture".into(),
            source: "if(history.state!==19)throw 'wrong authority';history.replaceState(23,'');document.title='Updated';".into() }],
    });
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, installed);
    assert!(matches!(event.completion, Completion::Installed(Some(Outcome { errors: 0, .. }))), "{:?}", event.completion);
    let view = worker.take_presentation().unwrap();
    assert_eq!(view.value.page, "Updated");
    assert_eq!(view.value.history.unwrap().address, address.display());
    assert!(returned.try_take().unwrap().is_none());
    drop(worker);
    let deadline = Instant::now() + WATCHDOG;
    let stack = loop {
        if let Some(stack) = returned.try_take().unwrap() { break stack }
        wake.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
    };
    let current = stack.current().unwrap();
    assert_eq!(current.location, address);
    assert!(matches!(current.data, Data::Number(n) if n == 23.0));
    assert!(matches!(returned.try_take(), Ok(None) | Err(TryRecvError::Disconnected)));

    let refused = pool.spawn_with_history(tab, 0, Arc::new(|| {}), stack, |_, _| Ok(()));
    let (error, original) = match refused {
        Err(failure) => failure,
        Ok(_) => panic!("A zero-capacity page worker was admitted"),
    };
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(original.current().unwrap().location, address);
    assert!(matches!(original.current().unwrap().data, Data::Number(n) if n == 23.0));
}


#[test]
fn native_page_worker_runs_finite_calls_with_desktop_stack_contract() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(1, "Before", Some(r#"
function descend(n){return n===0?1:descend(n-1)+1;}
document.title='calls '+descend(64);
"#)));
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, installed);
    assert!(matches!(event.completion, Completion::Installed(Some(Outcome { errors: 0, .. }))),
        "{:?}", event.completion);
    assert_eq!(worker.take_presentation().unwrap().value, "calls 65");
    submit(&mut worker, Command::ObserveDocument(installed.page_key, Box::new(|doc| {
        assert_eq!(doc.document.title, "calls 65");
    })));
    next(&mut worker, &wake);
}

#[test]
fn native_page_worker_keeps_finite_calls_through_startup_and_timer_turns() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let pool = workers(1);
    let mut worker = pool.spawn(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let installed = submit(&mut worker, install(1, "Before", Some(r#"
function descend(n){return n===0?1:descend(n-1)+1;}
queueMicrotask(function(){document.title='micro '+descend(64);});
document.addEventListener('DOMContentLoaded',function(){document.title='ready '+descend(64);});
setTimeout(function(){document.title='timer '+descend(64);},0);
"#)));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "micro 65");
    submit(&mut worker, Command::FinishLoading(installed.page_key));
    next(&mut worker, &wake);
    worker.take_presentation();
    let content = own_turn(&mut worker, &wake, installed.page_key, Turns::Start);
    assert!(matches!(content.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert!(content.startup_task_pending);
    assert_eq!(worker.take_presentation().unwrap().value, "ready 65");
    let load = own_turn(&mut worker, &wake, installed.page_key, Turns::Start);
    assert!(matches!(load.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert!(!load.startup_task_pending);
    assert_eq!(worker.take_presentation().unwrap().value, "ready 65");
    assert!(matches!(own_turn(&mut worker, &wake, installed.page_key, Turns::All).completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    assert_eq!(worker.take_presentation().unwrap().value, "timer 65");
}

#[test]
fn a_withdrawn_leave_check_ends_alone_and_its_page_goes_on() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let location = crate::navigation::address("https://example.test/leave", &crate::navigation::Location::home()).unwrap();
    let url = location.url.clone().unwrap();
    let cookies = Arc::new(crate::cookies::Session::default());
    let page_cookies = cookies.clone();
    let mut worker = workers(1).spawn(tab, 4, Arc::new(move || { let _ = notify.send(()); }),
        move |_: (), page, _| {
            page.set_location(&location);
            page.set_cookie_session(page_cookies.clone());
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let page = submit(&mut worker, install(1, "Work", Some(
        "var checks=0;window.onbeforeunload=function(){checks++;document.title='Checks '+checks;document.cookie='checks='+checks;while(true){}};"))).page_key;
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    deliver_content_ready(&mut worker, &wake, page);
    // While its handler runs.
    let check = submit(&mut worker, Command::BeforeUnload(page));
    let deadline = Instant::now() + WATCHDOG;
    while cookies.document(&url) != "checks=1" {
        assert!(Instant::now() < deadline, "The leave check never started");
        thread::sleep(Duration::from_millis(1));
    }
    worker.withdraw(check);
    let ended = next(&mut worker, &wake);
    assert_eq!(ended.ticket, check);
    assert!(matches!(ended.completion, Completion::Retired));
    // Before its turn, and a stranger with the same number changes nothing.
    let (entered, observing) = channel();
    let (release, held) = channel::<()>();
    submit(&mut worker, Command::ObserveDocument(page, Box::new(move |_| {
        entered.send(()).unwrap();
        held.recv_timeout(WATCHDOG).unwrap();
    })));
    observing.recv_timeout(WATCHDOG).unwrap();
    let title = |worker: &mut _| submit(worker, Command::Inspector(page, InspectorCommand::Evaluate("document.title+=' done';".into())));
    let check = submit(&mut worker, Command::BeforeUnload(page));
    let after = title(&mut worker);
    worker.withdraw(Ticket { page_key: PageKey { document: 2, ..page }, ..after });
    worker.withdraw(check);
    release.send(()).unwrap();
    next(&mut worker, &wake);
    let ended = next(&mut worker, &wake);
    assert_eq!(ended.ticket, check);
    assert!(matches!(ended.completion, Completion::Retired));
    let done = next(&mut worker, &wake);
    assert_eq!(done.ticket, after);
    assert!(matches!(done.completion, Completion::Inspector { evaluated: true, .. }));
    let title = worker.take_presentation().unwrap().value;
    assert!(title.starts_with("Checks 1") && title.ends_with(" done"), "{title}");
}

#[test]
fn a_permission_to_fill_ends_with_the_window_that_gave_it() {
    let (_session, tab, _) = session_tabs();
    let worker = workers(1).spawn(tab, 1, Arc::new(|| {}), |(): (), _, _| Ok(()), |_, _| Ok(())).unwrap();
    let allowed = |number: FillNumber| worker.stops.page().fill_is_allowed(number.0);
    let (first, second) = (worker.number_fill().unwrap(), worker.number_fill().unwrap());
    let (one, two) = (worker.allow_fill(first), worker.allow_fill(second));
    drop(one);
    assert!(!allowed(first) && allowed(second));
    drop(two);
    assert!(!allowed(second) && allowed(worker.number_fill().unwrap()));
}

/// The window can hear late that an old view is gone. By then the tab may have
/// another page thread, whose views have to stay.
#[test]
fn the_end_of_an_old_view_does_not_reach_the_views_of_the_next_page_thread() {
    let (_session, tab, other) = session_tabs();
    let pool = workers(2);
    let start = |tab| pool.spawn(tab, 1, Arc::new(|| {}), |(): (), _, _| Ok(()), |_, _| Ok(())).unwrap();
    let (old, new) = (start(tab), start(other));
    let (left, shown) = (old.show_view().unwrap(), new.show_view().unwrap());
    new.leave_view(left);
    let mut state = InputState::default();
    state.leave_views(new.stops.page().views_left());
    assert!(!state.shows(left) && state.shows(shown));
    new.leave_view(shown);
    state.leave_views(new.stops.page().views_left());
    assert!(!state.shows(shown));
}

#[test]
fn a_timer_that_is_due_when_a_navigation_begins_does_not_hold_it_up() {
    let (_session, tab, _) = session_tabs();
    let pool = workers(1);
    let (notify, wake) = channel();
    let mut worker = pool.spawn(tab, 2, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.document.title.clone())).unwrap();
    let page = submit(&mut worker, install(1, "Before", Some("setTimeout(function(){for(;;){}},80);"))).page_key;
    next(&mut worker, &wake);
    submit(&mut worker, Command::FinishLoading(page));
    next(&mut worker, &wake);
    while own_turn(&mut worker, &wake, page, Turns::Start).startup_task_pending {}
    // Nothing runs yet that the window could stop.
    worker.allow_turn(page, Turns::All);
    worker.interrupt_for_navigation();
    std::thread::sleep(Duration::from_millis(160));
    let check = submit(&mut worker, Command::BeforeUnload(page));
    let event = next(&mut worker, &wake);
    assert_eq!(event.ticket, check);
    assert!(matches!(event.completion, Completion::BeforeUnload(..)));
}

#[test]
fn a_turn_that_was_chosen_before_the_window_stopped_it_does_not_begin() {
    let (window, stops) = Stops::line();
    let page_key = PageKey { tab: TabId::any(&mut Default::default()), document: 1, generation: 3 };
    let leave = |generation, turns| window.send(Stop::Leave(Leave { generation, turns, last_turn: 9, last_batch: 0 }));
    let may = |start| OwnWork::may_begin(page_key, start, &stops);
    leave(3, Turns::All);
    assert!(may(true) && may(false));
    leave(3, Turns::Start);
    assert!(may(true) && !may(false));
    leave(3, Turns::None);
    assert!(!may(true) && !may(false));
    leave(4, Turns::All);
    assert!(!may(true) && !may(false));
}
