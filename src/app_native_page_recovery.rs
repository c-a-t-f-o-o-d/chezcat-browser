//! Resume the already committed document on a fresh input after toolbar Stop.
use super::{App, Command, NativePageFrame, PageKey, Refusal, Ticket};

#[derive(Default)]
pub(super) struct Recovery {
    input_basis: Option<Ticket>,
    resume_committed: bool,
    transition: Option<ResumeTransition>,
}

struct ResumeTransition {
    source: PageKey,
    accepted: Ticket,
    committed: bool,
}

impl App {
    pub(in crate::app) fn preempt_native_navigation(&mut self) {
        if self.native_page.stopped || self.native_page_key().is_none_or(|o| o.document != self.script_epoch) {
            return;
        }
        if self.native_page.worker.as_ref().is_some_and(|worker| worker.interrupt_for_navigation()) {
            // A cancelled layout cannot publish a deadline/frame. The valid
            // committed document republishes both if the navigation fails.
            self.native_page.present = true;
        }
    }

    pub(crate) fn native_input_frame(&self) -> Option<&NativePageFrame> {
        if let Some(frame) = self.native_page_frame() {
            return (frame.revision == self.native_page.revision && frame.scroll == self.scroll
                && frame.scroll_x == self.scroll_x).then_some(frame);
        }
        let owner = self.native_page_key()?;
        let (ticket, frame) = self.native_page.frame.as_ref()?;
        (self.native_page.recovery.input_basis == Some(*ticket)
            && ticket.page_key.tab == owner.tab && ticket.page_key.document == owner.document
            && owner.document == self.script_epoch && frame.document_epoch == self.script_epoch
            && self.native_page.display_area == Some((self.view, self.content_top(), self.content_bottom()))
            && frame.revision == self.native_page.revision && frame.scroll == self.scroll
            && frame.scroll_x == self.scroll_x
            && frame.canvas.width == self.width as usize && frame.canvas.height == self.height as usize)
            .then_some(frame)
    }

    pub(crate) fn resume_for_native_input(&mut self) -> Option<PageKey> {
        let page_key = self.native_page_key().filter(|o| o.document == self.script_epoch)?;
        if !self.native_page.stopped || self.native_page.resuming { return Some(page_key); }
        let committed = self.native_committed_recovery_pending();
        self.submit_native_resume(page_key, committed).ok().map(|t| t.page_key)
    }

    pub(super) fn native_committed_recovery_pending(&self) -> bool {
        self.native_page.recovery.resume_committed
    }

    pub(super) fn submit_native_resume(&mut self, source: PageKey, committed: bool) -> Result<Ticket, Refusal> {
        if self.native_page_key() != Some(source) || source.document != self.script_epoch {
            return Err(Refusal::Stale);
        }
        // Only a frame actually shown for the cancelled owner can supply a hit
        // for the new physical gesture while its fresh frame is in flight.
        let basis = self.native_input_frame().and_then(|_| self.native_page.frame.as_ref())
            .filter(|(ticket, _)| ticket.page_key == source).map(|(ticket, _)| *ticket);
        let command = if committed {
            Command::ResumeCommitted(source)
        } else if self.beforeunload.is_some() || self.native_history_selection_pending() || self.native_navigation_pending() {
            Command::ResumeForNavigation(source)
        } else {
            Command::Resume(source)
        };
        let ticket = self.try_native_page_command(command).map_err(|(reason, _)| reason)?;
        self.native_page.resuming = true;
        self.native_page.recovery.resume_committed = false;
        self.native_page.recovery.input_basis = basis;
        self.native_page.recovery.transition = Some(ResumeTransition { source, accepted: ticket, committed });
        Ok(ticket)
    }

    /// Only the acknowledgement of the reserved transition can rebind an
    /// already leased batch from a rejected replacement's committed realm.
    pub(super) fn finish_native_resume(&mut self, ticket: Ticket, succeeded: bool) -> bool {
        let transition = &mut self.native_page.recovery.transition;
        if !transition.as_ref().is_some_and(|t| t.accepted == ticket) { return false; }
        let transition = transition.take().expect("checked resume ticket");
        if self.native_page_key() != Some(ticket.page_key) || self.script_epoch != ticket.page_key.document {
            return false;
        }
        self.native_page.resuming = false;
        self.native_page.stopped = !succeeded;
        if succeeded && self.visibility.front().is_some() {
            // Canceled generation work cannot dispatch in the resumed realm.
            // Reconcile the underlying host bit against its live document.
            self.visibility.resynchronize();
        }
        if !succeeded {
            self.native_page.recovery.input_basis = None;
        }
        if transition.committed {
            if succeeded {
                self.resume_native_resources(transition.source, ticket.page_key);
                if let Some(Command::DynamicScript { page_key, .. } | Command::NetworkResult(page_key, _) |
                    Command::FetchBodyReadResult(page_key, _)) = &mut self.native_page.pending_command {
                    if *page_key == transition.source { *page_key = ticket.page_key; }
                }
            } else {
                self.cancel_script_requests();
                self.retire_native_resources();
            }
            if let Some((owner, batch)) = self.native_page.paused_requests.as_mut() {
                if *owner == transition.source {
                    if succeeded {
                        *owner = ticket.page_key;
                        batch.history_delta = None;
                        batch.more_history = false;
                    } else { self.native_page.paused_requests = None; }
                }
            }
        }
        true
    }

    pub(super) fn resume_rejected_navigation(&mut self) {
        self.native_page.stopped = true;
        self.native_page.resuming = false;
        self.native_page.recovery.resume_committed = true;
        (self.wake)();
    }

    pub(super) fn clear_native_recovery(&mut self) {
        self.native_page.recovery = Recovery::default();
    }

    pub(super) fn poll_native_recovery(&mut self) -> bool {
        if !self.native_page.recovery.resume_committed || self.native_page.resuming { return false; }
        let Some(page_key) = self.native_page_key().filter(|o| o.document == self.script_epoch) else {
            self.clear_native_recovery();
            return false;
        };
        match self.submit_native_resume(page_key, true) {
            Ok(_) => {}
            Err(Refusal::Busy) => return false,
            Err(Refusal::AlreadyRunning) => { self.native_page.stopped = false; }
            Err(reason) => {
                self.cancel_script_requests();
                self.retire_native_resources();
                self.error(format!("Could not resume the committed document: {reason:?}"));
            }
        }
        self.native_page.recovery.resume_committed = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::page_worker::{Completion, Event, InspectorCommand};
    use crate::app::session::{Limits, Session};
    use crate::app::NavigationKind;
    use crate::navigation::Location;
    use std::time::{Duration, Instant};

    fn receive(app: &mut App, ticket: Ticket) -> Event {
        let end = Instant::now() + Duration::from_secs(12);
        loop {
            if let Some(event) = app.native_page.worker.as_mut().unwrap().try_event().unwrap() {
                assert_eq!(event.ticket, ticket);
                return event;
            }
            assert!(Instant::now() < end, "The page owner did not return its operation");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn install_committed_page(app: &mut App) -> Location {
        let base = crate::navigation::address("https://recovery.example.test/page", &Location::home()).unwrap();
        install_committed_page_at(app, &base);
        base
    }

    fn install_committed_page_at(app: &mut App, base: &Location) {
        app.scripts_enabled = true;
        let mut loaded = crate::loader::local_with_scripts(&Location::home(), true).unwrap();
        let html = "<!doctype html><title>Committed</title><body>Original document";
        loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
        loaded.raw = html.into();
        loaded.scripts.clear();
        loaded.initial_viewport = None;
        loaded.location = base.clone();
        loaded.base = base.clone();
        assert!(app.finish_navigation(NavigationKind::New, loaded, false));
        app.test_wait_for_native_page();
    }

    #[test]
    fn stopped_home_reaches_loader_before_any_resume_or_beforeunload_frame() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            let original = install_committed_page(app);
            let shown = app.native_page.frame.as_ref().unwrap().0;
            app.stop_loading();
            app.home();
            let deadline = Instant::now() + Duration::from_secs(10);
            // Do not poll the Home loader. The outgoing owner must finish
            // preflight without any full document presentation in between.
            while app.pending.is_none() {
                app.poll_native_page();
                assert!(Instant::now() < deadline, "Home stalled: {}", app.status);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(app.location, original);
            assert_ne!(app.native_page_key().unwrap().generation, shown.page_key.generation);
            assert_eq!(app.native_page.frame.as_ref().unwrap().0, shown);
            assert_eq!(app.address.text(), Location::home().display());
            app.test_wait_for_native_page();
            assert_eq!(app.location, Location::home());
            assert!(!app.failed, "{}", app.status);
        }).unwrap();
    }

    #[test]
    fn author_fragment_uses_committed_history_without_a_new_frame() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = crate::navigation::address(&format!("http://{}/page", listener.local_addr().unwrap()), &Location::home()).unwrap();
        let renamed = crate::navigation::resolve("/renamed", &base).unwrap();
        for same_document in [true, false] {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
            let window = session.window_ids().next().unwrap();
            session.with_active(window, |app| {
                install_committed_page_at(app, &base);
                let owner = app.native_page_key().unwrap();
                let initial_controls = app.history_controls();
                let script = if same_document {
                    "addEventListener('hashchange',()=>document.title='Hash changed');history.replaceState(17,'','/renamed');location.hash='target';"
                } else {
                    "history.replaceState(17,'','/renamed');location.assign('/page#target');"
                };
                let evaluate = app.try_native_page_command(Command::Inspector(owner, InspectorCommand::Evaluate(script.into())))
                    .map_err(|(reason, _)| reason).unwrap();
                let event = receive(app, evaluate);
                assert!(matches!(event.completion, Completion::Inspector { evaluated: true, available: true }));
                // The App would take the next deadline of the page from this event.
                if let Some(Some(deadline)) = event.timer_update { app.native_page.next_timer = Some((owner, deadline)); }
                let unpublished = app.native_page.worker.as_ref().unwrap().take_presentation().unwrap();
                assert_eq!(unpublished.ticket, evaluate);
                assert_eq!(app.location, base);
                assert_eq!(app.history_controls(), initial_controls);

                app.collect_native_page_effects();
                if same_document {
                    app.test_wait_for_native_page();
                    let target = crate::navigation::resolve("#target", &renamed).unwrap();
                    assert!(app.pending.is_none());
                    assert_eq!(app.native_page_key(), Some(owner));
                    assert_eq!(app.location, target);
                    assert_eq!(app.address.text(), target.display());
                    assert_eq!(app.history_controls().index(), initial_controls.index() + 1);
                    // The event is a task of its own.
                    let deadline = Instant::now() + Duration::from_secs(12);
                    while app.test_page_read(|document, _, _| document.title.clone()) != "Hash changed" {
                        app.poll_load();
                        app.poll_page_timer();
                        assert!(Instant::now() < deadline, "The event did not arrive");
                        std::thread::sleep(Duration::from_millis(1));
                    }
                } else {
                    let deadline = Instant::now() + Duration::from_secs(12);
                    while app.pending.is_none() {
                        app.poll_native_page();
                        assert!(Instant::now() < deadline, "The cross-document request was not started: {}", app.status);
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    let pending = app.pending.as_ref().unwrap();
                    assert!(!pending.committed);
                    assert_eq!(pending.location, crate::navigation::resolve("#target", &base).unwrap());
                    assert_eq!(app.location, renamed);
                    assert_eq!(app.native_page_key(), Some(owner));
                    app.stop_loading();
                }
            }).unwrap();
        }
    }

    #[test]
    fn resumed_idle_document_republishes_history_after_its_work_generation_is_accepted() {
        use crate::app::page_worker_history::Navigation;
        use crate::http::Request;
        use std::sync::mpsc;

        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            let base = install_committed_page(app);
            let source = app.native_page_key().unwrap();
            assert!(app.history_controls().select(-2).is_none());
            let script = app.try_native_page_command(Command::Inspector(source, InspectorCommand::Evaluate(
                "history.pushState(1,'','#saved');".into()
            ))).map_err(|(reason, _)| reason).unwrap();
            assert!(matches!(receive(app, script).completion, Completion::Inspector { evaluated: true, available: true }));

            // Chrome has not consumed the author's history projection. The real
            // admission check rejects an unredirected reload of the prior URL.
            let begin = app.try_native_page_command(Command::BeginNavigation(source, app.next_request + 1, Navigation::Reload))
                .map_err(|(reason, _)| reason).unwrap();
            let Completion::NavigationPending(pending, _) = receive(app, begin).completion else { panic!("Reload did not begin") };
            let admit = app.try_native_page_command(Command::AdmitNavigation {
                pending, document_epoch: source.document + 1, location: base.clone(),
                request: Request::Get, redirected: false, prior_scroll: 0,
            }).map_err(|(reason, _)| reason).unwrap();
            assert!(matches!(receive(app, admit).completion, Completion::NavigationRejected(_)));
            assert_eq!(app.native_page_key(), Some(source));
            assert_eq!(app.location, base);
            app.resume_rejected_navigation();
            assert!(app.poll_native_recovery());

            // This FIFO observation runs after the resumed frame was published
            // and its acknowledgement sent. It does not publish another frame.
            let restored = app.native_page_key().unwrap();
            let (send, barrier) = mpsc::channel();
            app.try_native_page_command(Command::ObserveDocument(restored, Box::new(move |_| {
                send.send(()).unwrap();
            }))).map_err(|(reason, _)| reason).unwrap();
            barrier.recv_timeout(Duration::from_secs(12)).unwrap();
            assert_eq!(app.address.text(), base.display());
            assert!(app.history_controls().select(-2).is_none());
            let deadline = Instant::now() + Duration::from_secs(12);
            let mut projection_arrived = false;
            loop {
                app.poll_load();
                app.poll_page_timer();
                projection_arrived |= app.location.fragment.as_deref() == Some("saved")
                    && app.address.text() == format!("{}#saved", base.display())
                    && app.history_controls().select(-2).is_some();
                if !app.is_loading() { break; }
                if Instant::now() >= deadline {
                    let page = &app.native_page;
                    panic!(concat!("Idle history recovery did not settle: status={}, projection={}, address={}, history={:?}, ",
                        "page_key={:?}, stopped={}, resuming={}, worker_busy={}, finish={}, requests={}, collection={:?}, ",
                        "scripts={}, paused_requests={}, command={}, present={}, navigation={}, loader_tail={}, ",
                        "native_resources={}, native_input={}, pending={}, dynamic={}, styles={}, images={}, ",
                        "responsive={}, backgrounds={}, embedded_video={}, page_timer={:?}, actor={:?}"),
                        app.status, projection_arrived, app.address.text(), app.history_controls(),
                        app.native_page_key(), page.stopped, page.resuming, page.worker.as_ref().is_some_and(|w|w.busy()),
                        page.finish, page.requests, page.collection, page.scripts.is_some(), page.paused_requests.is_some(),
                        page.pending_command.is_some(), page.present, app.native_navigation_pending(), page.loader_tail.is_some(),
                        app.native_resources_pending(), app.native_input_pending(), app.pending.is_some(), app.dynamic_pending,
                        app.pending_stylesheets, app.pending_images.len(), app.responsive_images.pending(),
                        app.pending_backgrounds.len(), app.embedded_video_loading(), app.next_page_timer(),
                        page.worker.as_ref().map(|w| w.test_busy_state()));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(app.native_page_key(), Some(restored));
            assert_eq!(restored.document, source.document);
            assert_ne!(restored.generation, source.generation);
            assert_eq!(app.address.text(), format!("{}#saved", base.display()));
            assert_eq!(app.location.fragment.as_deref(), Some("saved"));
            assert!(app.history_controls().select(-2).is_some());
            assert!(app.next_page_timer().is_none());
        }).unwrap();
    }

    #[test]
    fn classic_result_parked_at_a_full_mailbox_waits_for_provisional_navigation() {
        use crate::http::{FetchMode, Request};

        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            let location = install_committed_page(app);
            let page_key = app.native_page_key().unwrap();
            let evaluate = app.try_native_page_command(Command::Inspector(page_key, InspectorCommand::Evaluate(
                "var s=document.createElement('script');s.src='/held.js';document.body.appendChild(s);".into()
            ))).map_err(|(reason, _)| reason).unwrap();
            assert!(matches!(receive(app, evaluate).completion, Completion::Inspector { evaluated: true, available: true }));
            let collect = app.try_native_page_command(Command::CollectRequests(page_key)).map_err(|(reason, _)| reason).unwrap();
            let Completion::Requests(Some(batch), _) = receive(app, collect).completion else { panic!("No lease") };
            let request = batch.scripts[0].clone();

            let mut observations = Vec::new();
            loop {
                match app.try_native_page_command(Command::ObserveDocument(page_key, Box::new(|_| {}))) {
                    Ok(ticket) => observations.push(ticket),
                    Err((Refusal::Busy, _)) => break,
                    Err((reason, _)) => panic!("Cannot fill the Page mailbox: {reason:?}"),
                }
            }
            let result = Ok(crate::loader::Script {
                node: request.node, source: "document.title='Classic result';".into(), label: "held.js".into(),
            });
            assert!(app.queue_native_completion(Command::DynamicScript { page_key, number: request.number, result }));
            assert!(app.native_page_completion_pending());
            for ticket in observations { receive(app, ticket); }

            app.pending = Some(crate::app::Pending {
                id: app.next_request + 1, location, kind: NavigationKind::New, mode: FetchMode::Normal,
                request: Request::Get, attachment_policy: None, committed: false, scroll_target: None,
            });
            app.cancel_provisional_script_requests();
            app.poll_native_page();
            assert!(app.native_page_completion_pending());
            assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "Committed");

            app.pending = None;
            app.test_wait_for_native_page();
            assert!(!app.native_page_completion_pending());
            assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "Classic result");
        }).unwrap();
    }

    #[test]
    fn failed_provisional_load_schedules_already_completed_native_xhr() {
        queued_xhr_after_abandoned_navigation(true);
    }

    #[test]
    fn declined_resubmission_schedules_already_completed_native_xhr() {
        queued_xhr_after_abandoned_navigation(false);
    }

    fn queued_xhr_after_abandoned_navigation(loader_failure: bool) {
        use crate::http::{FetchMode, Request};
        use crate::script_request_core::Worker;
        use std::sync::{Arc, mpsc};

        let (location, server) = serve_xhr();

        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            install_committed_page_at(app, &location);
            let source = app.native_page_key().unwrap();
            let evaluate = app.try_native_page_command(Command::Inspector(source, InspectorCommand::Evaluate(
                "var xhr=new XMLHttpRequest();xhr.open('GET','/owned');xhr.onload=()=>document.title=xhr.responseText;xhr.send();".into(),
            ))).map_err(|(reason, _)| reason).unwrap();
            assert!(matches!(receive(app, evaluate).completion, Completion::Inspector { evaluated: true, available: true }));
            let collect = app.try_native_page_command(Command::CollectRequests(source)).map_err(|(reason, _)| reason).unwrap();
            let Completion::Requests(Some(batch), _) = receive(app, collect).completion else { panic!("No browser requests") };
            let order = batch.native.expect("XHR request was not collected");
            let (worker_wake, worker_done) = mpsc::channel();
            app.script_requests = Some(Worker::new(Arc::new(move || { let _ = worker_wake.send(()); }),
                app.trust.clone(), app.cookies.clone(), Default::default(), order.storage_limit).unwrap());
            assert!(app.submit_page_network_request(order));

            let id = app.next_request + 1;
            app.pending = Some(crate::app::Pending {
                id, location: location.clone(), kind: NavigationKind::New, mode: FetchMode::Normal,
                request: Request::Get, attachment_policy: None, committed: false, scroll_target: None,
            });
            app.cancel_provisional_script_requests();
            worker_done.recv_timeout(Duration::from_secs(5)).expect("XHR completion was not queued");
            assert!(!app.native_script_result_ready());
            assert!(!app.poll_native_script_requests());
            if loader_failure {
                app.hold_native_loader_tail(crate::loader::Poll {
                    download: None, progress: None, document: None, images: None,
                    completed: Some(crate::loader::Completion { id, result: Err("fixture navigation refused".into()) }),
                });
                app.poll_load();
            } else {
                let request = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: Vec::new(), origin: location.url.clone() };
                app.ask_resubmission(location, request, NavigationKind::New, FetchMode::Normal);
                let (token, _) = app.take_resubmission_prompt().unwrap();
                assert!(!app.native_script_result_ready());
                app.confirm_resubmission(token, false);
            }
            assert!(app.pending.is_none());
            assert_eq!(app.native_page_key(), Some(source));
            assert!(app.native_script_result_ready());
            assert_eq!(app.document.title, "Committed");
        }).unwrap();
        assert!(session.next_deadline().is_some_and(|deadline| deadline <= Instant::now()));
        session.with_active(window, |app| {
            app.test_wait_for_native_page();
            assert!(!app.native_script_result_ready());
            assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "owned");
        }).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn admitted_native_stylesheet_and_image_wait_for_the_provisional_load() {
        use crate::http::{FetchMode, Request};
        use std::io::{BufRead, BufReader, Write};
        use std::sync::mpsc;

        for stop in [false, true] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let location = crate::navigation::address(
                &format!("http://{}/page", listener.local_addr().unwrap()), &Location::home(),
            ).unwrap();
            let (release, unblocked) = mpsc::channel();
            let server = std::thread::spawn(move || {
                unblocked.recv_timeout(Duration::from_secs(5)).unwrap();
                let expires = Instant::now() + Duration::from_secs(5);
                for _ in 0..2 {
                    let mut stream = loop {
                        match listener.accept() {
                            Ok((stream, _)) => break stream,
                            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                                assert!(Instant::now() < expires, "Resource request did not reach the server");
                                std::thread::sleep(Duration::from_millis(1));
                            }
                            Err(error) => panic!("{error}"),
                        }
                    };
                    // Windows passes the listener's mode on to the connection.
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let mut headers = BufReader::new(&mut stream);
                    let mut line = String::new();
                    assert_ne!(headers.read_line(&mut line).unwrap(), 0);
                    let (mime, body) = if line.starts_with("GET /owned.css ") {
                        ("text/css", "body { color: green }")
                    } else {
                        assert!(line.starts_with("GET /owned.ppm "));
                        ("image/x-portable-pixmap", "P3\n1 1\n255\n12 34 56\n")
                    };
                    loop {
                        line.clear();
                        assert_ne!(headers.read_line(&mut line).unwrap(), 0);
                        if line == "\r\n" { break; }
                    }
                    write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
                }
            });

            let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
            let window = session.window_ids().next().unwrap();
            session.with_active(window, |app| {
                install_committed_page_at(app, &location);
                let source = app.native_page_key().unwrap();
                let evaluate = app.try_native_page_command(Command::Inspector(source, InspectorCommand::Evaluate(
                    "var loadedResources=0;function loadedResource(){document.title=String(++loadedResources)};                     var sheet=document.createElement('link');sheet.rel='stylesheet';sheet.onload=loadedResource;                     sheet.href='/owned.css';document.head.appendChild(sheet);                     var picture=document.createElement('img');picture.onload=loadedResource;                     picture.src='/owned.ppm';document.body.appendChild(picture);".into(),
                ))).map_err(|(reason, _)| reason).unwrap();
                assert!(matches!(receive(app, evaluate).completion, Completion::Inspector { evaluated: true, available: true }));
                let collect = app.try_native_page_command(Command::CollectRequests(source)).map_err(|(reason, _)| reason).unwrap();
                let Completion::Requests(Some(batch), _) = receive(app, collect).completion else { panic!("No browser requests") };
                app.apply_browser_requests(batch);
                assert_eq!(app.pending_stylesheets, 1);
                assert_eq!(app.pending_images.len(), 1);

                let id = app.next_request + 1;
                app.pending = Some(crate::app::Pending {
                    id, location: location.clone(), kind: NavigationKind::New, mode: FetchMode::Normal,
                    request: Request::Get, attachment_policy: None, committed: false, scroll_target: None,
                });
                app.cancel_provisional_script_requests();
                release.send(()).unwrap();
                let expires = Instant::now() + Duration::from_secs(5);
                while !app.dynamic_stylesheets.as_ref().unwrap().has_completed()
                    || !app.dynamic_images.as_ref().unwrap().has_completed_script_image()
                {
                    assert!(Instant::now() < expires, "Both owned resource results must finish during provisional loading");
                    std::thread::sleep(Duration::from_millis(1));
                }
                assert!(!app.native_stylesheet_result_ready());
                assert!(!app.native_image_result_ready());
                assert!(!app.poll_dynamic_stylesheets());
                assert!(!app.poll_dynamic_images());

                if stop {
                    app.stop_loading();
                    assert_eq!(app.pending_stylesheets, 0);
                    assert!(app.pending_images.is_empty());
                    assert!(!app.dynamic_stylesheets.as_ref().unwrap().has_completed());
                    assert!(!app.dynamic_images.as_ref().unwrap().has_completed_script_image());
                } else {
                    // Release the provisional load through the ordinary failure path.
                    app.hold_native_loader_tail(crate::loader::Poll {
                        download: None, progress: None, document: None, images: None,
                        completed: Some(crate::loader::Completion { id, result: Err("fixture navigation refused".into()) }),
                    });
                    app.poll_load();
                    assert!(app.pending.is_none());
                    assert_eq!(app.native_page_key(), Some(source));
                    assert!(app.native_stylesheet_result_ready());
                    assert!(app.native_image_result_ready());
                }
            }).unwrap();
            if !stop {
                assert!(session.next_deadline().is_some_and(|deadline| deadline <= Instant::now()));
                session.with_active(window, |app| {
                    app.test_wait_for_native_page();
                    assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "2");
                    assert_eq!(app.pending_stylesheets, 0);
                    assert!(app.pending_images.is_empty());
                }).unwrap();
            }
            server.join().unwrap();
        }
    }

    #[test]
    fn queued_native_deliveries_wait_for_the_navigation_decision() {
        use crate::app::page_resource_events::Delivery;
        use crate::http::{FetchMode, Request};

        for resubmission in [false, true] {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
            let window = session.window_ids().next().unwrap();
            let first = "first held native resource";
            let second = "second held native resource";
            let deliveries = |app: &App| app.events.iter().filter_map(|event| match event.as_str() {
                "first held native resource" => Some(first),
                "second held native resource" => Some(second),
                _ => None,
            }).collect::<Vec<_>>();

            session.with_active(window, |app| {
                let location = install_committed_page(app);
                let source = app.native_page_key().unwrap();
                for label in [first, second] {
                    app.enqueue_native_resource(Delivery::Initial(crate::loader::ImageUpdate {
                        images: Default::default(), files: Default::default(), animations: Default::default(),
                        outcomes: Vec::new(), events: vec![label.to_owned()], skipped: 0,
                    }));
                }
                assert!(app.native_resource_delivery_ready());

                if resubmission {
                    let request = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: Vec::new(), origin: location.url.clone() };
                    app.ask_resubmission(location, request, NavigationKind::New, FetchMode::Normal);
                    let (token, _) = app.take_resubmission_prompt().unwrap();
                    assert!(!app.native_resource_delivery_ready());
                    assert!(!app.poll_native_resources());
                    assert!(app.native_resources_pending());
                    app.confirm_resubmission(token, false);
                } else {
                    let id = app.next_request + 1;
                    app.pending = Some(crate::app::Pending {
                        id, location, kind: NavigationKind::New, mode: FetchMode::Normal,
                        request: Request::Get, attachment_policy: None, committed: false, scroll_target: None,
                    });
                    assert!(!app.native_resource_delivery_ready());
                    assert!(!app.poll_native_resources());
                    assert!(app.native_resources_pending());
                    app.hold_native_loader_tail(crate::loader::Poll {
                        download: None, progress: None, document: None, images: None,
                        completed: Some(crate::loader::Completion { id, result: Err("fixture navigation refused".into()) }),
                    });
                    app.poll_load();
                    assert!(app.pending.is_none(), "The held Page work must not block loader failure");
                }
                assert_eq!(app.native_page_key(), Some(source));
                assert!(app.native_resource_delivery_ready());
                assert!(deliveries(app).is_empty(), "No delivery may begin while the navigation is paused");
            }).unwrap();

            assert!(session.next_deadline().is_some_and(|deadline| deadline <= Instant::now()));
            session.with_active(window, |app| {
                app.test_wait_for_native_page();
                assert!(!app.native_resources_pending());
                assert_eq!(deliveries(app), [first, second]);

                app.enqueue_native_resource(Delivery::Initial(crate::loader::ImageUpdate {
                    images: Default::default(), files: Default::default(), animations: Default::default(),
                    outcomes: Vec::new(), events: vec![first.to_owned()], skipped: 0,
                }));
                app.stop_loading();
                assert!(!app.native_resources_pending());
                app.poll_load();
                assert_eq!(deliveries(app), [first, second]);
            }).unwrap();
        }
    }

    #[test]
    fn disabling_javascript_retires_unsent_author_delivery_and_keeps_initial_images() {
        use crate::app::page_resource_events::Delivery;
        use crate::http::Request;

        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            let location = install_committed_page(app);
            let source = app.native_page_key().unwrap();
            let evaluate = app.try_native_page_command(Command::Inspector(source, InspectorCommand::Evaluate(
                "var picture=document.createElement('img');picture.onerror=()=>document.title='retired image callback';\
                 picture.src='/retired.ppm';document.body.appendChild(picture);".into(),
            ))).map_err(|(reason, _)| reason).unwrap();
            assert!(matches!(receive(app, evaluate).completion, Completion::Inspector { evaluated: true, available: true }));
            let collect = app.try_native_page_command(Command::CollectRequests(source)).map_err(|(reason, _)| reason).unwrap();
            let Completion::Requests(Some(batch), _) = receive(app, collect).completion else { panic!("No browser requests") };
            let (_, _, mut requests) = batch.images.expect("Image changes");
            assert_eq!(requests.len(), 1);
            let request = requests.pop_front().unwrap();
            app.enqueue_native_resource(Delivery::Image(request, Err("fixture image refusal".into())));
            let label = "initial parser image update after disabling JavaScript";
            app.enqueue_native_resource(Delivery::Initial(crate::loader::ImageUpdate {
                images: Default::default(), files: Default::default(), animations: Default::default(),
                outcomes: Vec::new(), events: vec![label.to_owned()], skipped: 0,
            }));

            // Decline the reload so the original native document really survives.
            app.current_request = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: Vec::new(), origin: location.url.clone() };
            app.set_javascript_enabled(false);
            let (token, _) = app.take_resubmission_prompt().unwrap();
            app.confirm_resubmission(token, false);
            assert_eq!(app.native_page_key(), Some(source));
            assert!(app.native_resource_delivery_ready());
            app.test_wait_for_native_page();
            assert!(!app.native_resources_pending());
            assert_eq!(app.events.iter().filter(|event| event.as_str() == label).count(), 1);
            assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "Committed");
        }).unwrap();
    }

    fn install_page_waiting_for_load(app: &mut App) -> Location {
        app.scripts_enabled = true;
        let mut loaded = crate::loader::local_with_scripts(&Location::home(), true).unwrap();
        let html = "<!doctype html><title>Waiting</title><body>Original document";
        loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
        loaded.raw = html.into();
        loaded.scripts.clear();
        loaded.image_sources.clear();
        loaded.images.clear();
        loaded.initial_viewport = None;
        let location = crate::navigation::address("https://recovery.example.test/posted", &Location::home()).unwrap();
        loaded.location = location.clone();
        loaded.base = location.clone();
        assert!(app.finish_navigation(NavigationKind::New, loaded, true));
        app.test_wait_for_native_page();

        let source = app.native_page_key().unwrap();
        let evaluate = app.try_native_page_command(Command::Inspector(source, InspectorCommand::Evaluate(
            "window.addEventListener('load',function(){document.title=document.title+' load';});\
             document.title=document.readyState;".into(),
        ))).map_err(|(reason, _)| reason).unwrap();
        assert!(matches!(receive(app, evaluate).completion, Completion::Inspector { evaluated: true, available: true }));
        assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "interactive");
        location
    }

    #[test]
    fn native_load_finish_waits_for_resubmission_to_resolve() {
        use crate::http::{FetchMode, Request};

        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            let location = install_page_waiting_for_load(app);
            let request = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: Vec::new(), origin: location.url.clone() };
            app.ask_resubmission(location, request, NavigationKind::New, FetchMode::Normal);
            let (token, _) = app.take_resubmission_prompt().unwrap();
            app.finish_native_page();
            app.poll_load();
            assert!(app.native_page.finish);
            assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "interactive");

            app.confirm_resubmission(token, false);
            app.test_wait_for_native_page();
            assert!(!app.native_page.finish);
            let (title, loading, background, report) = app.test_page_read(|document, _, page| {
                let page = page.unwrap();
                (document.title.clone(), page.loading_state_for_test(), page.background_pending(), page.report())
            });
            assert_eq!(loading.0, "complete", "pending background={background}, {report}");
            assert_eq!(title, "interactive load", "{report}");
        }).unwrap();
    }

    #[test]
    fn drained_background_acknowledgement_reschedules_load_after_resubmission_denial() {
        use crate::http::{FetchMode, Request};

        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let token = session.with_active(window, |app| {
            let location = install_page_waiting_for_load(app);
            // Stage one selected background, with deterministic completion
            // supplied separately from the image transport.
            app.pending_backgrounds.insert(usize::MAX, 1);
            let end = Instant::now() + Duration::from_secs(5);
            while !app.native_page_frame().is_some_and(|frame| frame.background_pending == Some(true)) {
                app.poll_load();
                assert!(Instant::now() < end, "Native Page did not acknowledge the pending background");
                std::thread::sleep(Duration::from_millis(1));
            }
            app.finish_native_page();
            while app.native_page_busy() {
                app.poll_load();
                assert!(Instant::now() < end, "Native load finish did not hand off to the pending background");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(!app.native_page.finish);
            assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "interactive");

            let request = Request::FormPost { encoding: crate::http::FormPostEncoding::UrlEncoded, body: Vec::new(), origin: location.url.clone() };
            app.ask_resubmission(location, request, NavigationKind::New, FetchMode::Normal);
            let (token, _) = app.take_resubmission_prompt().unwrap();
            app.pending_backgrounds.clear();
            app.request_native_presentation();
            token
        }).unwrap();

        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let report = session.poll(1).unwrap();
            if !report.more && !session.with_active(window, |app| app.native_page_busy()).unwrap() { break; }
            assert!(Instant::now() < end, "Worker notices did not settle while the prompt was open");
            std::thread::sleep(Duration::from_millis(1));
        }
        session.with_active(window, |app| {
            assert!(app.pending_native_background_acknowledgement().is_none());
            assert!(!app.native_page.finish);
            app.confirm_resubmission(token, false);
            assert!(app.pending_native_background_acknowledgement().is_some());
        }).unwrap();
        assert!(session.next_deadline().is_some_and(|deadline| deadline <= Instant::now() + Duration::from_millis(20)));

        let end = Instant::now() + Duration::from_secs(5);
        loop {
            session.poll(1).unwrap();
            if !session.with_active(window, |app| app.native_page_busy()).unwrap() { break; }
            assert!(Instant::now() < end, "Native background wake did not settle");
            std::thread::sleep(Duration::from_millis(1));
        }
        session.with_active(window, |app| {
            let (title, loading, background, report) = app.test_page_read(|document, _, page| {
                let page = page.unwrap();
                (document.title.clone(), page.loading_state_for_test(), page.background_pending(), page.report())
            });
            assert_eq!(loading.0, "complete", "pending background={background}, {report}");
            assert_eq!(title, "interactive load", "{report}");
        }).unwrap();
    }

    fn serve_xhr() -> (Location, std::thread::JoinHandle<()>) {
        use std::io::{BufRead, BufReader, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let location = crate::navigation::address(&format!("http://{}/page", listener.local_addr().unwrap()), &Location::home()).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            assert!(line.starts_with("GET /owned HTTP/1.1"));
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" { break; }
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 5\r\n\r\nowned").unwrap();
        });
        (location, server)
    }

    /// One request of a kind runs at a time. The second one gets its turn only
    /// when the page has ended the transfer of the first.
    fn the_next_request_gets_its_turn(first: &str, second: &str) {
        use std::io::{BufRead, BufReader, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let location = crate::navigation::address(&format!("http://{}/page", listener.local_addr().unwrap()), &Location::home()).unwrap();
        let (arrived, first_arrived) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let mut held = Vec::new();
            for name in ["/held", "/next"] {
                let (stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with(&format!("GET {name} ")), "{line}");
                while line != "\r\n" { line.clear(); assert_ne!(reader.read_line(&mut line).unwrap(), 0); }
                if name == "/next" {
                    reader.get_mut().write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/css\r\nConnection: close\r\nContent-Length: 4\r\n\r\nnext").unwrap();
                }
                held.push(reader);
                arrived.send(()).unwrap();
            }
        });
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            install_committed_page_at(app, &location);
            let page_key = app.native_page_key().unwrap();
            let run = |app: &mut App, source: &str| {
                let ticket = app.try_native_page_command(Command::Inspector(page_key, InspectorCommand::Evaluate(source.into())))
                    .map_err(|(reason, _)| reason).unwrap();
                assert!(matches!(receive(app, ticket).completion, Completion::Inspector { evaluated: true, available: true }));
                app.collect_native_page_effects();
            };
            let settle = |app: &mut App, what: &str, done: &mut dyn FnMut(&mut App) -> bool| {
                let deadline = Instant::now() + Duration::from_secs(10);
                while !done(app) {
                    app.poll_load();
                    assert!(Instant::now() < deadline, "{what} did not come");
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            run(app, first);
            settle(app, "the first request", &mut |_| first_arrived.try_recv().is_ok());
            run(app, second);
            settle(app, "the second reply", &mut |app| app.test_page_read(|document, _, _| document.title == "next"));
        }).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn an_abort_in_the_page_ends_the_transfer_of_the_window() {
        the_next_request_gets_its_turn(
            "var held=new XMLHttpRequest();held.open('GET','/held');held.onload=()=>document.title='held';held.send();",
            "held.abort();var next=new XMLHttpRequest();next.open('GET','/next');next.onload=()=>document.title=next.responseText;next.send();");
    }

    #[test]
    fn a_new_address_in_the_page_ends_the_stylesheet_request_of_the_window() {
        the_next_request_gets_its_turn(
            "var link=document.createElement('link');link.rel='stylesheet';link.href='/held';link.onload=()=>document.title='held';document.head.appendChild(link);",
            "link.onload=()=>document.title='next';link.href='/next';");
    }

    #[test]
    fn a_removed_link_ends_the_stylesheet_request_of_the_window() {
        the_next_request_gets_its_turn(
            "function add(name){var link=document.createElement('link');link.rel='stylesheet';link.href='/'+name;link.onload=()=>document.title=name;document.head.appendChild(link);return link}var held=add('held');",
            "held.remove();add('next');");
    }

    #[test]
    fn xhr_from_the_same_turn_as_fragment_navigation_is_recollected() {
        let (location, server) = serve_xhr();
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            install_committed_page_at(app, &location);
            let source = app.native_page_key().unwrap();
            let evaluate = app.try_native_page_command(Command::Inspector(source, InspectorCommand::Evaluate(
                "var xhr=new XMLHttpRequest();xhr.open('GET','/owned');xhr.onload=()=>document.title=xhr.responseText;xhr.send();location.hash='next';".into(),
            ))).map_err(|(reason, _)| reason).unwrap();
            assert!(matches!(receive(app, evaluate).completion, Completion::Inspector { evaluated: true, available: true }));
            app.collect_native_page_effects();
            let deadline = Instant::now() + Duration::from_secs(10);
            while app.document.title != "owned" {
                app.poll_load();
                app.poll_page_timer();
                assert!(Instant::now() < deadline, "Recollected XHR did not complete");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(app.location, crate::navigation::resolve("#next", &location).unwrap());
            assert_eq!(app.native_page_key(), Some(source));
        }).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn parked_xhr_completion_waits_for_navigation_recovery_and_is_discarded_on_stop() {
        use crate::http::{FetchMode, Request};
        use crate::script_request_core::{TransferNews, Worker};

        for stop in [false, true] {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
            let window = session.window_ids().next().unwrap();
            session.with_active(window, |app| {
                let location = install_committed_page(app);
                let source = app.native_page_key().unwrap();
                let evaluate = app.try_native_page_command(Command::Inspector(source, InspectorCommand::Evaluate(
                    "var xhr=new XMLHttpRequest();xhr.open('GET','/held');xhr.ontimeout=()=>{document.title+=' timed-out';queueMicrotask(()=>document.title+=' checkpoint');};xhr.send();".into(),
                ))).map_err(|(reason, _)| reason).unwrap();
                assert!(matches!(receive(app, evaluate).completion, Completion::Inspector { evaluated: true, available: true }));
                let collect = app.try_native_page_command(Command::CollectRequests(source)).map_err(|(reason, _)| reason).unwrap();
                let Completion::Requests(Some(batch), _) = receive(app, collect).completion else { panic!("No browser requests") };
                let order = batch.native.expect("XHR request was not collected");
                app.script_requests = Some(Worker::new(app.wake.clone(), app.trust.clone(), app.cookies.clone(), Default::default(), order.storage_limit).unwrap());
                app.native_page.pending_command = Some(Command::NetworkResult(source, TransferNews::timed_out(order.number)));
                app.pending = Some(crate::app::Pending {
                    id: app.next_request + 1, location, kind: NavigationKind::New, mode: FetchMode::Normal,
                    request: Request::Get, attachment_policy: None, committed: false, scroll_target: None,
                });
                app.cancel_provisional_script_requests();
                app.retry_pending_native_completion();
                assert!(app.script_requests.is_some());
                assert!(matches!(&app.native_page.pending_command, Some(Command::NetworkResult(page_key, _)) if *page_key == source));
                assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), "Committed");

                if stop {
                    app.stop_loading();
                    assert!(app.script_requests.is_none());
                    assert!(!app.native_page_completion_pending());
                    let accepted = app.submit_native_resume(source, false).unwrap();
                    assert!(matches!(receive(app, accepted).completion, Completion::Resumed));
                    assert!(app.finish_native_resume(accepted, true));
                } else {
                    app.pending = None;
                    assert!(app.native_page.worker.as_ref().unwrap().stop(source));
                    app.resume_rejected_navigation();
                    assert!(app.poll_native_recovery());
                    let accepted = app.native_page.recovery.transition.as_ref().unwrap().accepted;
                    assert_ne!(accepted.page_key, source);
                    app.retry_pending_native_completion();
                    assert!(matches!(&app.native_page.pending_command, Some(Command::NetworkResult(page_key, _)) if *page_key == source));
                    assert!(matches!(receive(app, accepted).completion, Completion::Resumed));
                    assert!(app.finish_native_resume(accepted, true));
                    assert!(matches!(&app.native_page.pending_command, Some(Command::NetworkResult(page_key, held))
                        if *page_key == accepted.page_key && held.number == order.number));
                }
                app.test_wait_for_native_page();
                assert!(!app.native_page_completion_pending());
                let expected = if stop { "Committed" } else { "Committed timed-out checkpoint" };
                assert_eq!(app.test_page_read(|document, _, _| document.title.clone()), expected);
            }).unwrap();
        }
    }

    #[test]
    fn parked_script_lease_moves_only_after_the_matching_committed_resume_acknowledgement() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, e)| e).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            install_committed_page(app);
            let source = app.native_page_key().unwrap();
            let evaluate = app.try_native_page_command(Command::Inspector(source, InspectorCommand::Evaluate(
                "var s=document.createElement('script');s.src='/leased.js';document.body.appendChild(s);history.back();history.forward();".into()
            ))).map_err(|(reason, _)| reason).unwrap();
            assert!(matches!(receive(app, evaluate).completion, Completion::Inspector { evaluated: true, available: true }));
            let collect = app.try_native_page_command(Command::CollectRequests(source)).map_err(|(reason, _)| reason).unwrap();
            let Completion::Requests(Some(original), _) = receive(app, collect).completion else { panic!("No lease") };
            assert_eq!(original.scripts.len(), 1);
            assert_eq!(original.history_delta, Some(-1));
            assert!(original.more_history);
            let request = original.scripts[0].clone();
            app.native_page.paused_requests = Some((source, original));
            app.native_page.pending_command = Some(Command::DynamicScript {
                page_key: source, number: request.number, result: Err("held classic response".into()),
            });

            // A rejected admission restores this cancelled committed owner. No
            // network transfer is started while checking the exact lease identity.
            assert!(app.native_page.worker.as_ref().unwrap().stop(source));
            app.resume_rejected_navigation();
            assert!(app.poll_native_recovery());
            let accepted = app.native_page.recovery.transition.as_ref().unwrap().accepted;
            assert_ne!(accepted.page_key, source);
            assert!(!app.finish_native_resume(Ticket { sequence: collect.sequence, ..accepted }, true));
            assert_eq!(app.native_page.paused_requests.as_ref().unwrap().0, source);
            app.retry_pending_native_completion();
            assert!(matches!(&app.native_page.pending_command, Some(Command::DynamicScript { page_key, .. }) if *page_key == source));
            assert!(matches!(receive(app, accepted).completion, Completion::Resumed));
            assert!(app.finish_native_resume(accepted, true));
            assert!(!app.finish_native_resume(accepted, true));
            let (owner, rebound) = app.native_page.paused_requests.take().unwrap();
            assert_eq!(owner, accepted.page_key);
            assert_eq!(rebound.scripts.iter().map(|script| script.number).collect::<Vec<_>>(), [request.number]);
            assert_eq!(rebound.history_delta, None);
            assert!(!rebound.more_history);
            assert_eq!(request.target.display(), "https://recovery.example.test/leased.js");
            assert!(matches!(&app.native_page.pending_command, Some(Command::DynamicScript { page_key, number, .. })
                if *page_key == owner && *number == request.number));

            app.native_page.paused_requests = Some((owner, rebound));
            assert!(app.stop_native_page());
            assert!(app.native_page.paused_requests.is_none());
            assert!(!app.native_page_completion_pending());
            let fresh = app.submit_native_resume(owner, false).unwrap();
            assert!(matches!(receive(app, fresh).completion, Completion::Resumed));
            assert!(app.finish_native_resume(fresh, true));
            assert!(app.native_page.paused_requests.is_none());

            // Isolate failed recovery from toolbar Stop, which already cancels
            // classics. A retired acknowledgement must also clear queued deliveries.
            app.enqueue_native_resource(crate::app::page_resource_events::Delivery::Initial(crate::loader::ImageUpdate {
                images: Default::default(), files: Default::default(), animations: Default::default(),
                outcomes: Vec::new(), events: Vec::new(), skipped: 0,
            }));
            app.dynamic_pending = 1;
            app.native_page.pending_command = Some(Command::DynamicScript {
                page_key: fresh.page_key, number: request.number, result: Err("held classic response".into()),
            });
            assert!(app.native_page.worker.as_ref().unwrap().stop(fresh.page_key));
            app.resume_rejected_navigation();
            assert!(app.poll_native_recovery());
            let failed = app.native_page.recovery.transition.as_ref().unwrap().accepted;
            assert!(app.native_page.worker.as_ref().unwrap().stop(failed.page_key));
            assert!(matches!(receive(app, failed).completion, Completion::Retired));
            assert!(app.finish_native_resume(failed, false));
            assert!(!app.native_resources_pending());
            assert!(!app.native_resources_block_loader());
            assert!(!app.native_page_completion_pending());
            assert_eq!(app.dynamic_pending, 0);
        }).unwrap();
    }
}
