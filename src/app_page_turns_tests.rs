//! What a page does without a command: its own timers and tasks, and what its
//! scripts want from the browser.
use super::*;

/// Counts its turns in the title.
const COUNTER: &str = "var n=0;setInterval(function(){document.title=String(++n);},0);";

fn counter(queue: usize, script: &str) -> (PageWorker<(), String>, Receiver<()>, PageKey) {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let mut worker = workers(1).spawn(tab, queue, Arc::new(move || { let _ = notify.send(()); }),
        |(), page, _| {
            let location = crate::navigation::address("https://example.test/start", &crate::navigation::Location::home())?;
            page.set_location(&location);
            page.set_resource_base(&location);
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let page_key = submit(&mut worker, install(1, "Start", Some(script))).page_key;
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Installed(Some(Outcome { errors: 0, .. }))));
    deliver_content_ready(&mut worker, &wake, page_key);
    // It has told that requests may follow, and there are none.
    assert!(batch(&mut worker, &wake, page_key).is_empty());
    worker.take_presentation();
    (worker, wake, page_key)
}

/// The newest frame, once this one is there.
fn shown(worker: &PageWorker<(), String>, title: &str) {
    let deadline = Instant::now() + WATCHDOG;
    let mut last = None;
    while last.as_deref() != Some(title) {
        assert!(Instant::now() < deadline, "{last:?} instead of {title}");
        if let Some(frame) = worker.take_presentation() { last = Some(frame.value); }
        thread::sleep(Duration::from_millis(1));
    }
}

fn still(worker: &PageWorker<(), String>) {
    thread::sleep(Duration::from_millis(80));
    assert!(worker.take_presentation().is_none());
}

#[test]
fn a_page_runs_its_timers_while_its_window_does_not_look() {
    let (mut worker, wake, page_key) = counter(1, COUNTER);
    still(&worker);
    // Nothing takes a result from here on, so the page stops after a few.
    worker.give_leave(page_key, Turns::All, true, true);
    shown(&worker, "8");
    still(&worker);
    assert!(!worker.busy(), "its turns take no place of a command");
    for _ in 0..8 {
        let event = next(&mut worker, &wake);
        assert!(event.ticket.own() && matches!(event.completion, Completion::Timer(Some(Outcome { errors: 0, .. }))));
    }
    assert!(worker.try_event().unwrap().is_none());
    worker.give_leave(page_key, Turns::All, true, true);
    shown(&worker, "16");
}

#[test]
fn a_page_that_loads_waits_for_its_window_after_each_turn() {
    let (mut worker, wake, page_key) = counter(1, COUNTER);
    for turn in ["1", "2", "3"] {
        worker.give_leave(page_key, Turns::All, true, false);
        shown(&worker, turn);
        still(&worker);
        assert!(next(&mut worker, &wake).ticket.own());
        still(&worker);
    }
}

#[test]
fn a_page_without_leave_keeps_its_timers_until_it_gets_some() {
    let (mut worker, wake, page_key) = counter(1, COUNTER);
    worker.give_leave(page_key, Turns::Start, true, true);
    still(&worker);
    worker.give_leave(page_key, Turns::All, true, false);
    shown(&worker, "1");
    next(&mut worker, &wake);
    worker.hold_timers();
    worker.give_leave(page_key, Turns::None, false, true);
    still(&worker);
    // A document that is stopped has no turns, whatever leave there is.
    assert!(worker.stop(page_key));
    worker.give_leave(page_key, Turns::All, true, true);
    still(&worker);
}

#[test]
fn a_command_waits_for_one_turn_of_the_page_at_most() {
    let (mut worker, wake, page_key) = counter(2, COUNTER);
    let (entered, running) = channel();
    let (release, wait) = channel();
    submit(&mut worker, Command::ObserveDocument(page_key, Box::new(move |_| {
        entered.send(()).unwrap();
        wait.recv_timeout(WATCHDOG).unwrap();
    })));
    running.recv_timeout(WATCHDOG).unwrap();
    let key = submit(&mut worker, Command::Keyboard(page_key, KeyboardInput::default()));
    worker.give_leave(page_key, Turns::All, true, true);
    release.send(()).unwrap();
    next(&mut worker, &wake);
    let order: Vec<_> = (0..4).map(|_| next(&mut worker, &wake).ticket).collect();
    assert_eq!(order.iter().position(|ticket| *ticket == key), Some(1), "{order:?}");
    assert!(order.iter().filter(|ticket| **ticket != key).all(|ticket| ticket.own()));
}

#[test]
fn a_stop_of_one_turn_leaves_the_later_ones_alone() {
    let location = crate::navigation::address("https://example.test/start", &crate::navigation::Location::home()).unwrap();
    let cookies = Arc::new(crate::cookies::Session::default());
    let page_cookies = cookies.clone();
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let mut worker = workers(1).spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        move |(), page, _| {
            page.set_location(&crate::navigation::address("https://example.test/start", &crate::navigation::Location::home())?);
            page.set_cookie_session(page_cookies.clone());
            Ok(())
        }, |doc, _| Ok(doc.document.title.clone())).unwrap();
    let page_key = submit(&mut worker, install(1, "Start", Some(
        "setTimeout(function(){document.cookie='entered=yes';while(true){}},0);setTimeout(function(){document.title='later';},0);"
    ))).page_key;
    next(&mut worker, &wake);
    deliver_content_ready(&mut worker, &wake, page_key);
    worker.give_leave(page_key, Turns::All, true, true);
    let deadline = Instant::now() + WATCHDOG;
    while cookies.document(location.url.as_ref().unwrap()) != "entered=yes" {
        assert!(Instant::now() < deadline, "The first callback never started");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(worker.interrupt_turn());
    shown(&worker, "later");
}

#[test]
fn a_page_keeps_its_requests_until_the_window_can_take_them() {
    let (mut worker, wake, page_key) = counter(1,
        "var n=0;function add(){var s=document.createElement('script');s.src='/'+(++n)+'.js';document.body.appendChild(s);document.title=String(n);}\
         setTimeout(add,0);setTimeout(add,0);setTimeout(add,0);");
    let names = |requests: &crate::scripting::BrowserRequests| requests.scripts.iter().map(|script| script.target.display()).collect::<Vec<_>>();
    worker.give_leave(page_key, Turns::All, false, true);
    for _ in 0..3 { assert!(next(&mut worker, &wake).requests_wait, "the window knows that something waits"); }
    worker.take_presentation();
    still(&worker);
    assert!(worker.try_event().unwrap().is_none());

    worker.give_leave(page_key, Turns::All, true, true);
    let event = next(&mut worker, &wake);
    let Completion::Requests(requests, _) = event.completion else { panic!("Expected a request batch") };
    assert_eq!(names(&requests), ["https://example.test/1.js", "https://example.test/2.js", "https://example.test/3.js"]);
    assert!(!event.requests_wait);
    // One leave is for one batch, also when the page has more.
    submit(&mut worker, Command::Inspector(page_key, InspectorCommand::Evaluate("add();".into())));
    assert!(next(&mut worker, &wake).requests_wait);
    still(&{ worker.take_presentation(); worker });
}

#[test]
fn a_page_that_reported_requests_also_tells_when_there_are_none() {
    let (mut worker, wake, page_key) = counter(1, "");
    worker.give_leave(page_key, Turns::All, false, true);
    submit(&mut worker, Command::Inspector(page_key, InspectorCommand::Evaluate("1".into())));
    assert!(next(&mut worker, &wake).requests_wait);
    worker.give_leave(page_key, Turns::All, true, true);
    let event = next(&mut worker, &wake);
    assert!(matches!(&event.completion, Completion::Requests(requests, None) if requests.is_empty()));
    assert!(!event.requests_wait);
}

/// For example when the scripts of the page could not start.
#[test]
fn a_page_without_a_script_runtime_tells_that_it_wants_nothing() {
    let (_session, tab, _) = session_tabs();
    let (notify, wake) = channel();
    let mut worker = workers(1).spawn(tab, 1, Arc::new(move || { let _ = notify.send(()); }),
        |(), _, _| Ok(()), |doc, _| Ok(doc.scripting.is_none())).unwrap();
    let page_key = submit(&mut worker, install(1, "Start", None)).page_key;
    assert!(next(&mut worker, &wake).requests_wait);
    assert!(worker.take_presentation().unwrap().value);
    assert!(batch(&mut worker, &wake, page_key).is_empty());
}

#[test]
fn no_timer_comes_between_a_picture_and_the_frame_that_shows_it() {
    use crate::app::page_resource_events::ResourceCommand;
    let (mut worker, wake, page_key) = counter(2, COUNTER);
    let picture = ResourceCommand::Initial { pictures: Default::default(), outcomes: Vec::new(), budget: Default::default(), dispatch_events: true };
    submit(&mut worker, Command::Resource(page_key, Box::new(picture)));
    // The window has sent this frame before it knew of the picture.
    submit(&mut worker, Command::Present(page_key));
    worker.give_leave(page_key, Turns::All, true, true);
    let first = next(&mut worker, &wake);
    // The leave can be there before the picture.
    let first = if first.ticket.own() { next(&mut worker, &wake) } else { first };
    assert!(matches!(first.completion, Completion::Resource(ResourceResult::Images { .. })));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Presented { projected: true }));
    worker.take_presentation();
    still(&worker);
    submit(&mut worker, Command::Present(page_key));
    assert!(matches!(next(&mut worker, &wake).completion, Completion::Presented { projected: true }));
    assert!(next(&mut worker, &wake).ticket.own());
}

#[test]
fn a_page_with_nothing_to_do_sleeps() {
    let (worker, _wake, page_key) = counter(1, "setTimeout(function(){document.title='late';},400);");
    worker.give_leave(page_key, Turns::All, true, true);
    thread::sleep(Duration::from_millis(50));
    let before = worker.stops.page().looks();
    thread::sleep(Duration::from_millis(200));
    assert_eq!(worker.stops.page().looks(), before);
    shown(&worker, "late");
}

/// The same through the App, whose window is busy with something else.
#[test]
fn the_timers_of_a_page_go_on_while_the_window_is_busy() {
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let folder = std::env::temp_dir().join(format!("chezcat-turns-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("page.html");
    std::fs::write(&file, "<!doctype html><title>Start</title><script>onload=function(){document.title='0';};\
        function go(){setTimeout(function(){document.title=String(+document.title+1);go();},0);}</script>").unwrap();
    session.with_active(window, |app| {
        app.scripts_enabled = true;
        app.open(&file);
        app.test_wait_for_native_page();
        assert_eq!(app.document.title, "0");
        let page_key = app.native_page_key().unwrap();
        app.try_native_page_command(Command::Inspector(page_key, InspectorCommand::Evaluate("go()".into()))).map_err(|(reason, _)| reason).unwrap();
        thread::sleep(Duration::from_millis(500));
        // The first look shows the newest frame.
        app.poll_native_page();
        assert_eq!(app.document.title, "8");
    }).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
}

/// Runs with a page that the App owns and that has loaded.
fn with_page(name: &str, markup: &str, test: impl FnOnce(&mut App)) {
    let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let folder = std::env::temp_dir().join(format!("chezcat-turns-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("page.html");
    std::fs::write(&file, markup).unwrap();
    session.with_active(window, |app| {
        app.scripts_enabled = true;
        app.open(&file);
        test(app);
    }).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn no_timer_runs_between_a_question_or_a_move_and_what_follows_from_it() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Sent { Nothing, Question, Move }
    for sent in [Sent::Nothing, Sent::Question, Sent::Move] {
        with_page("holds", "<!doctype html><title>0</title><p id=place>place</p><script>onbeforeunload=function(){};\
            function go(){setTimeout(function(){document.title=String(+document.title+1);go();},0);}</script>", |app| {
            app.test_wait_for_native_page();
            let page_key = app.native_page_key().unwrap();
            let (report, titles) = channel();
            let send = |app: &mut App, command| { app.try_native_page_command(command).map_err(|(reason, _)| reason).unwrap(); };
            // The page is busy while its timer comes due and the window sends.
            let (entered, running) = channel();
            let (release, wait) = channel();
            send(app, Command::ObserveDocument(page_key, Box::new(move |_| {
                entered.send(()).unwrap();
                wait.recv_timeout(WATCHDOG).unwrap();
            })));
            running.recv_timeout(WATCHDOG).unwrap();
            send(app, Command::Inspector(page_key, InspectorCommand::Evaluate("go()".into())));
            match sent {
                Sent::Nothing => {}
                Sent::Question => { app.start_close_preflight().unwrap(); }
                Sent::Move => send(app, Command::InitialFragment(page_key, app.location.clone())),
            }
            release.send(()).unwrap();
            // The window takes no answer meanwhile.
            thread::sleep(Duration::from_millis(100));
            send(app, Command::ObserveDocument(page_key, Box::new(move |doc| report.send(doc.document.title.clone()).unwrap())));
            let title = titles.recv_timeout(WATCHDOG).unwrap();
            assert_eq!(title == "0", sent != Sent::Nothing, "{sent:?}: {title}");
        });
    }
}

#[test]
fn a_new_readiness_is_early_until_the_result_of_its_turn_is_here() {
    with_page("readiness", "<!doctype html><title>Page</title><p>text</p><script>onload=function(){document.title='loaded'}</script>", |app| {
        let deadline = Instant::now() + WATCHDOG;
        let (mut before, mut seen) = (app.native_page_ready(), Vec::new());
        while app.document.title != "loaded" || app.native_page_busy() {
            assert!(Instant::now() < deadline, "{seen:?}");
            // Long enough for a frame and for its result.
            thread::sleep(Duration::from_millis(20));
            app.poll_native_presentation();
            let ready = app.native_page_ready();
            if ready != before {
                assert!(app.native_readiness_is_early(), "{ready:?}");
                before = ready;
                seen.push(ready);
            }
            app.poll_load();
            app.poll_page_timer();
        }
        assert_eq!(seen.last(), Some(&Some(Some("complete"))));
        assert!(!app.native_readiness_is_early());
    });
}
