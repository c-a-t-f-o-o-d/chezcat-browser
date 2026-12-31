use super::{App, Command, Refusal, Ticket};
use crate::app::page_worker_history::{Navigation, PendingNavigation};
use crate::app::NavigationKind;
use crate::loader::{Loaded, Poll, WaitingDocument};
use crate::session_history::{ScrollRestoration, TraversalView};

#[derive(Clone, Copy)]
enum Stage { Begin, Starting(Ticket), Selected(PendingNavigation), Admitting(Ticket) }

pub(super) struct Replacement {
    request: u64,
    network_request: Option<u64>,
    action: Navigation,
    stage: Stage,
    kind: NavigationKind,
    loaded: Box<Loaded<WaitingDocument>>,
    images_pending: bool,
    prior_scroll: i32,
    // Once admitted to the worker a history commit can already have happened.
    // Retain its document until that ticket resolves, with at most one replacement.
    successor: Option<Box<Replacement>>,
    retired: bool,
    stop_retired: bool,
}

impl App {
    pub(crate) fn native_navigation_pending(&self) -> bool { self.native_page.navigation.is_some() }

    pub(in crate::app) fn prepare_navigation_for_close(&mut self) -> Option<Ticket> {
        // Once admitted the worker may already have committed a new entry.
        // Never apply the old document's close decision to that entry.
        let next = self.native_page.navigation.as_ref()?;
        if let Stage::Admitting(ticket) = next.stage { return Some(ticket); }
        let provisional = self.pending.as_ref().is_some_and(|p| !p.committed);
        self.cancel_provisional_navigation();
        if provisional {
            self.address.set(&self.location.display());
            self.status.clear();
            self.failed = false;
        }
        None
    }

    pub(super) fn abandon_native_navigation(&mut self) -> Option<String> {
        let staged = self.native_page.navigation.take();
        let request = staged.as_ref().and_then(|next| next.network_request);
        let successor = staged.as_ref().and_then(|next| next.successor.as_ref())
            .and_then(|next| next.network_request);
        if self.pending.as_ref().is_some_and(|p| p.committed || Some(p.id) == request || Some(p.id) == successor) {
            self.cancel_pending();
        }
        staged.map(|next| next.loaded.location.display())
    }
    pub(crate) fn hold_native_loader_tail(&mut self, tail: Poll) { self.native_page.loader_tail = Some(tail); }
    pub(crate) fn take_native_loader_tail(&mut self) -> Option<Poll> { self.native_page.loader_tail.take() }

    pub(crate) fn retire_staged_navigation(&mut self) {
        let Some(next)=self.native_page.navigation.as_mut() else {return};
        self.native_page.loader_tail=None;
        if matches!(next.stage,Stage::Admitting(_)) {
            next.retired=true;
            next.stop_retired |= self.native_page.stopped;
            next.successor=None;
        } else {
            let stage=next.stage;
            self.native_page.navigation=None;
            if let Stage::Selected(token)=stage { self.cancel_selected_navigation(token); }
        }
    }

    fn cancel_selected_navigation(&mut self,token:PendingNavigation){
        if self.native_page_key()==Some(token.page_key) && !self.native_page.stopped {
            self.queue_native_completion(Command::CancelNavigation(token));
        }
    }

    pub(crate) fn stage_native_navigation(&mut self, kind: NavigationKind, loaded: Loaded<WaitingDocument>, images_pending: bool) -> bool {
        let Some(action) = self.native_history_navigation(kind) else {
            self.error("The history selection no longer belongs to this navigation.".into());
            return false;
        };
        let network_request = self.pending.as_ref().filter(|_| images_pending || loaded.assembled_local).map(|p| p.id);
        let request = match network_request {
            Some(id) => id,
            None => {
                let Some(id) = self.next_request.checked_add(1) else {
                    self.error("Navigation request identity exhausted.".into());
                    return false;
                };
                self.next_request = id;
                id
            }
        };
        let replacement=Replacement { request, network_request, action, stage: Stage::Begin,
            kind, loaded: Box::new(loaded), images_pending, prior_scroll: self.scroll, successor:None,retired:false,stop_retired:false };
        if let Some(current)=self.native_page.navigation.as_mut().filter(|r|matches!(r.stage,Stage::Admitting(_))){
            current.retired=true;
            current.successor=Some(Box::new(replacement));
        }else{
            self.retire_staged_navigation();
            self.native_page.navigation=Some(replacement);
        }
        (self.wake)();
        true
    }

    pub(super) fn advance_native_navigation(&mut self) -> bool {
        let Some(current) = self.native_page_key() else { return false };
        let Some(next) = self.native_page.navigation.as_ref() else { return false };
        if next.network_request.is_some_and(|id| self.pending.as_ref().is_none_or(|p| p.id != id))
            && !matches!(next.stage, Stage::Admitting(_)) {
            self.retire_staged_navigation();
            return true;
        }
        if matches!(next.stage,Stage::Admitting(_) | Stage::Starting(_)){return false;}
        if self.native_page.stopped {
            if self.native_page.resuming {return false;}
            if self.native_committed_recovery_pending() { return self.poll_native_recovery(); }
            return match self.submit_native_resume(current,false){
                Ok(_)=>true,
                Err(Refusal::Busy)=>false,
                Err(Refusal::AlreadyRunning)=>{self.native_page.stopped=false;true}
                Err(reason)=>{self.refuse_native_navigation(format!("Cannot resume document to navigate: {reason:?}"));true}
            };
        }
        let stage = next.stage;
        let command = match stage {
            Stage::Begin => Command::BeginNavigation(current, next.request, next.action),
            Stage::Selected(pending) => {
                // Changing the active generation filters retired events. Consume
                // every already-admitted source completion first so its exact
                // resource, timer and request tickets cannot remain stranded.
                if self.native_page.worker.as_ref().is_some_and(|worker| worker.busy()) {
                    return false;
                }
                if self.native_page.revision == u64::MAX {
                    self.cancel_selected_navigation(pending);
                    self.refuse_native_navigation("Page viewport revision exhausted.".into());
                    return true;
                }
                let Some(document_epoch) = self.script_epoch.checked_add(1) else {
                    self.cancel_selected_navigation(pending);
                    self.refuse_native_navigation("Document identity exhausted.".into());
                    return true;
                };
                let request = match crate::session_history::copy_request(&next.loaded.request) {
                    Ok(request) => request,
                    Err(error) => { self.refuse_native_navigation(error); return true; }
                };
                Command::AdmitNavigation { pending, document_epoch, location: next.loaded.location.clone(),
                    request, redirected: next.loaded.document_redirected, prior_scroll: next.prior_scroll }
            }
            Stage::Starting(_) | Stage::Admitting(_) => return false,
        };
        match self.try_native_page_command(command) {
            Ok(ticket) => {
                let next = self.native_page.navigation.as_mut().unwrap();
                next.stage = match stage { Stage::Begin => Stage::Starting(ticket), _ => Stage::Admitting(ticket) };
                true
            }
            Err((Refusal::Busy, _)) => false,
            Err((error, _)) => { self.refuse_native_navigation(format!("Cannot admit navigation: {error:?}")); true }
        }
    }

    pub(super) fn accept_native_navigation_token(
        &mut self, ticket: Ticket, pending: PendingNavigation, controls: TraversalView,
    ) {
        if let Some(next)=self.native_page.navigation.as_mut().filter(|next|
            matches!(next.stage, Stage::Starting(expected) if expected == ticket)
            && pending.page_key == ticket.page_key && pending.request() == next.request) {
            // The exact worker selection can see mode changes that have not
            // reached the projected App view. Keep the initiating viewport.
            if let NavigationKind::Reload { ref mut mode, .. } = next.kind {
                *mode = controls.scroll_restoration();
            }
            next.stage = Stage::Selected(pending);
        }else{self.cancel_selected_navigation(pending);}
    }

    pub(super) fn native_navigation_ticket(&self, ticket: Ticket) -> bool {
        self.native_page.navigation.as_ref().is_some_and(|next| matches!(next.stage,
            Stage::Admitting(expected) | Stage::Starting(expected) if expected == ticket))
    }

    pub(super) fn refuse_native_navigation(&mut self, error: String) {
        if let Some(mut next) = self.native_page.navigation.take() {
            let close = match next.stage {
                Stage::Admitting(ticket) if next.successor.is_none() =>
                    self.take_close_after_rejected_admission(ticket),
                _ => None,
            };
            if next.network_request.is_some_and(|id| self.pending.as_ref().is_some_and(|p| p.id == id)) {
                self.cancel_pending();
            }
            if let Some(check) = close { self.beforeunload = Some(check); }
            if next.successor.is_none(){self.native_page.loader_tail = None;}
            if matches!(next.stage,Stage::Admitting(_)) {
                // Admission replaces/cancels the former turn. Its rejection
                // restores that cancelled owner; Resume obtains a fresh signal.
                if !next.stop_retired {
                    self.resume_rejected_navigation();
                } else {
                    self.native_page.stopped = true;
                    self.native_page.resuming = false;
                }
            }
            self.native_page.navigation=next.successor.take().map(|later|*later);
            if next.retired{return;}
        }
        self.error(error);
    }

    pub(super) fn commit_admitted_native_page(&mut self, ticket: Ticket, reload_mode: Option<ScrollRestoration>) {
        if !self.native_navigation_ticket(ticket) { return }
        self.clear_native_recovery();
        let mut next = self.native_page.navigation.take().unwrap();
        if let (NavigationKind::Reload { mode, .. }, Some(terminal_mode)) = (&mut next.kind, reload_mode) {
            *mode = terminal_mode;
        }
        let successor=next.successor.take();
        let newer_address=self.pending.as_ref().filter(|p|Some(p.id)!=next.network_request)
            .map(|p|p.location.display());
        let stopped=self.native_page.stopped && next.retired;
        let location = next.loaded.location.clone();
        if !self.commit(location.clone(), *next.loaded, next.images_pending && !next.retired) {
            // The owner already committed this stack entry. A disconnected
            // startup cannot claim a successful load, visit, or former page.
            let successor_request = successor.as_ref().and_then(|stage| stage.network_request);
            if self.pending.as_ref().is_some_and(|p| Some(p.id) == next.network_request || Some(p.id) == successor_request) {
                self.reject_loaded_navigation(&location.display(), false);
            } else {
                self.last_failed_navigation = Some(format!("{}\n{}", location.display(), self.status));
                if let Some(address) = newer_address { self.address.set(&address); }
            }
            return;
        }
        if let Some(id) = next.network_request {
            if let Some(pending) = self.pending.as_mut().filter(|p| p.id == id) {
                pending.committed = true;
                if matches!(next.kind, NavigationKind::Reload { .. }) {
                    pending.kind = next.kind;
                    pending.scroll_target = next.kind.restored_scroll().map(crate::app::LoadingScroll::Offset);
                }
                self.committed_request = Some(id);
            }
        }
        self.record_browsing_visit();
        if let Some(address)=newer_address{self.address.set(&address);}
        if stopped {
            self.native_page.finish=false;
            self.native_page.requests=false;
            self.native_page.present=false;
            self.status="Loading stopped.".into();
            self.failed=false;
        }
        self.native_page.navigation=successor.map(|later|*later);
        if next.retired{return;}
        self.apply_loading_scroll(next.kind.restored_scroll().map(crate::app::LoadingScroll::Offset));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::session::{Limits,Session};
    use crate::navigation::Location;
    use std::time::{Duration,Instant};

    fn loaded(name:&str)->Loaded {
        // The bundled document supplies a normal loader result without network I/O.
        let mut page=crate::loader::local_with_scripts(&Location::home(),true).unwrap();
        let markup=format!("<!doctype html><title>{name}</title><p>{name}</p>");
        page.document=crate::html::parse_loaded_document_with_scripting(&markup,true,&||Ok(())).unwrap();
        page.raw=markup;
        page.scripts.clear();
        page.initial_viewport=None;
        page.location=crate::navigation::address(&format!("https://example.test/{name}"),&Location::home()).unwrap();
        page.base=page.location.clone();
        page
    }

    fn drive(app:&mut App,until:impl Fn(&App)->bool) {
        let deadline=Instant::now()+Duration::from_secs(15);
        while !until(app){
            assert!(Instant::now()<deadline,"Navigation stalled at {}: {}",app.location.display(),app.status);
            if !app.poll_native_page(){std::thread::sleep(Duration::from_millis(1));}
        }
    }

    #[test]
    fn native_page_superseding_admission_keeps_irrevocable_history_and_only_latest_successor(){
        let mut session=Session::adopt(Box::new(App::new()),Limits::default()).map_err(|(_,err)|err).unwrap();
        let window=session.window_ids().next().unwrap();
        session.with_active(window,|app|{
            app.scripts_enabled=true;
            assert!(app.finish_navigation(NavigationKind::New,loaded("first"),false));
            drive(app,|a|a.native_page_frame().is_some_and(|frame|frame.title=="first"));
            let start=app.script_epoch;
            assert!(app.finish_navigation(NavigationKind::New,loaded("admitted"),false));
            drive(app,|a|a.native_page.navigation.as_ref().is_some_and(|n|matches!(n.stage,Stage::Admitting(_))));
            assert!(app.finish_navigation(NavigationKind::New,loaded("superseded"),false));
            assert!(app.finish_navigation(NavigationKind::New,loaded("latest"),false));
            drive(app,|a|a.native_page_frame().is_some_and(|frame|frame.title=="latest"));
            assert_eq!(app.script_epoch,start+2);
            assert_eq!(app.location.display(),"https://example.test/latest");
            assert!(app.history_controls().select(-1).is_some());
        }).unwrap();
    }

    fn waiting(app: &App, name: &str) -> (Loaded<WaitingDocument>, crate::loader::DocumentNumber) {
        let page: Loaded<WaitingDocument> = loaded(name).wait(app.page_side);
        let number = page.document.number();
        (page, number)
    }

    #[test]
    fn the_window_gets_the_facts_of_a_page_and_never_its_tree() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            let empty = crate::html::parse("").nodes.len();
            for name in ["first", "second"] {
                let markup = format!("<!doctype html><title>{name}</title><div id=here>{}</div>", "<p>text</p>".repeat(500));
                let mut page = loaded(name);
                page.document = crate::html::parse_loaded_document_with_scripting(&markup, true, &|| Ok(())).unwrap();
                let page: Loaded<WaitingDocument> = page.wait(app.page_side);
                let number = page.document.number();
                assert!(app.finish_navigation(NavigationKind::New, page, false));
                drive(app, |app| app.location.display().ends_with(name));
                assert_eq!((app.document.title.as_str(), app.document.nodes.len()), (name, empty));
                drive(app, |app| app.native_page_frame().is_some_and(|frame| frame.title == name));
                assert!(!number.is_waiting(app.page_side), "the page thread took {name}");
                assert_eq!(app.document.nodes.len(), empty);
                assert!(app.test_page_read(|document, _, _| (0..document.nodes.len()).any(|node| document.attr(node, "id") == Some("here"))));
            }
        }).unwrap();
    }

    #[test]
    fn a_page_that_does_not_start_leaves_no_document_behind() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            assert!(app.finish_navigation(NavigationKind::New, loaded("source"), false));
            app.test_wait_for_native_page();
            // A later navigation replaces one that has not been admitted.
            let (page, replaced) = waiting(app, "replaced");
            assert!(app.finish_navigation(NavigationKind::New, page, false));
            assert!(replaced.is_waiting(app.page_side));
            let (page, stopped) = waiting(app, "stopped");
            assert!(app.finish_navigation(NavigationKind::New, page, false));
            assert!(!replaced.is_waiting(app.page_side) && stopped.is_waiting(app.page_side));
            app.retire_staged_navigation();
            assert!(!stopped.is_waiting(app.page_side));
            // The page thread finds no document under its number.
            let (page, lost) = waiting(app, "lost");
            assert!(app.finish_navigation(NavigationKind::New, page, false));
            drop(lost.take(app.page_side).unwrap());
            drive(app, |app| app.failed);
            assert!(app.status.contains("The loaded document is no longer available."), "{}", app.status);
            // The tab is usable once its history is back.
            drive(app, |app| !app.waiting_for_native_history());
            assert!(app.finish_navigation(NavigationKind::New, loaded("after"), false));
            drive(app, |app| app.native_page_frame().is_some_and(|frame| frame.title == "after"));
        }).unwrap();
    }

    #[test]
    fn native_stop_discards_unsent_fragment_in_a_saturated_queue() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            assert!(app.finish_navigation(NavigationKind::New, loaded("original"), false));
            app.test_wait_for_native_page();
            let owner = app.native_page_key().unwrap();
            // Even completed operations occupy a slot until the UI polls.
            loop {
                match app.try_native_page_command(Command::ObserveDocument(owner, Box::new(|_| {}))) {
                    Ok(_) => continue,
                    Err((Refusal::Busy, _)) => break,
                    Err((reason, _)) => panic!("unexpected queue refusal: {reason:?}"),
                }
            }
            let mut fragment = app.location.clone();
            fragment.fragment = Some("abandoned".into());
            assert!(app.route_native_fragment(&fragment, false));
            app.stop_loading();
            drive(app, |a| !a.native_page_busy());
            assert_eq!(app.native_page_key(), Some(owner));
            assert!(app.native_page_stopped());
            assert_eq!(app.location.display(), "https://example.test/original");
        }).unwrap();
    }

    #[test]
    fn native_hover_burst_retires_obsolete_receipts_in_one_poll_and_preserves_the_next_ticket() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            app.resize(620, 540);
            let page = loaded("pointer");
            let node = page.document.nodes.iter().position(|entry| {
                matches!(&entry.kind, crate::html::NodeKind::Element { tag, .. } if tag == "p")
            }).unwrap();
            assert!(app.finish_navigation(NavigationKind::New, page, false));
            app.test_wait_for_native_page();
            let page_key = app.native_page_key().unwrap();
            let (release, wait) = std::sync::mpsc::channel();
            app.try_native_page_command(Command::ObserveDocument(page_key, Box::new(move |_| {
                wait.recv_timeout(Duration::from_secs(10)).unwrap();
            }))).map_err(|(reason, _)| reason).unwrap();
            for index in 0..12 {
                assert!(app.native_content_hover((index % 2 == 0).then_some(node)));
            }
            release.send(()).unwrap();
            // This read runs after every hover receipt has been sent.
            assert_eq!(app.test_page_read(|doc, _, _| doc.native_hover.get()), None);
            // The receipt of that read follows its value. It is there once the
            // page has begun another command.
            app.test_page_read(|_, _, _| ());
            let outstanding = |app: &App| app.native_page.worker.as_ref().unwrap().outstanding();
            assert_eq!(outstanding(app), 15);
            assert!(app.poll_native_page());
            assert_eq!(outstanding(app), 14, "the first observation is a separate turn");
            assert!(app.poll_native_page());
            assert_eq!(outstanding(app), 1, "the first read is the turn after all receipts");
            drive(app, |app| app.native_page.worker.as_ref().unwrap().outstanding() == 0);
            assert!(!app.poll_native_page());
            app.test_wait_for_native_page();
        }).unwrap();
    }

    #[test]
    fn native_wheel_burst_reuses_pending_paint_while_owner_is_busy() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(620, 540);
            let mut page = loaded("scroll");
            page.raw = "<!doctype html><style>html,body{margin:0}#band{display:block;height:48px;background:#45ac32}#gap{height:160px}#tail{height:2400px}</style><body><div id=gap></div><a id=band href=#tail>Go</a><div id=tail></div>".into();
            page.document = crate::html::parse_loaded_document_with_scripting(
                &page.raw, true, &|| Ok(()),
            ).unwrap();
            assert!(app.finish_navigation(NavigationKind::New, page, false));
            app.test_wait_for_native_page();
            let page_key = app.native_page_key().unwrap();
            let top = app.content_top() as usize;
            let pixel = |app: &App, y: usize| {
                let paint = app.raster_current_document();
                paint.canvas.pixels[(top + y) * paint.canvas.width + 180] & 0xffffff
            };
            assert_eq!(pixel(app, 184), 0x45ac32);
            let page_menu = |app: &App, y| app.page_context_from_origin(
                app.anchor_context_origin(), 180, y, false,
            ).is_some();
            let old = app.content_top() + 184;
            assert_eq!(app.content_hover_link(180, old), Some("#tail"));
            assert!(app.point_at(5, old - 15).is_some());
            let (entered, running) = std::sync::mpsc::channel();
            let (release, wait) = std::sync::mpsc::channel();
            app.try_native_page_command(Command::ObserveDocument(page_key, Box::new(move |_| {
                entered.send(()).unwrap();
                let _ = wait.recv_timeout(Duration::from_secs(10));
            }))).map_err(|(reason, _)| reason).unwrap();
            running.recv_timeout(Duration::from_secs(10)).unwrap();
            app.wheel(-120, false);
            app.poll_native_page();
            let first = app.native_page.paint_in_flight.unwrap();
            assert_eq!(app.scroll, 72);
            assert_eq!(pixel(app, 112), 0x45ac32);
            assert_eq!(app.native_page_frame().unwrap().scroll, 0);
            assert!(app.native_input_frame().is_none());
            let preview = old - 72;
            assert_eq!(app.content_hover_link(180, old), None);
            assert_eq!(app.content_hover_link(180, preview), Some("#tail"));
            assert!(app.anchor_context(180, preview).is_none());
            assert!(app.point_at(5, preview - 15).is_none());
            assert!(!page_menu(app, old) && !page_menu(app, preview));
            assert!(page_menu(app, app.content_top() + 23));
            assert!(!page_menu(app, app.content_bottom() - 1));
            for _ in 0..24 {
                app.scroll_by(1);
                app.poll_native_page();
                assert_eq!(app.native_page.paint_in_flight, Some(first));
                assert!(!app.native_page.present, "a queued paint already covers this scroll");
            }
            assert_eq!(pixel(app, 88), 0x45ac32);
            release.send(()).unwrap();
            app.test_wait_for_native_page();
            assert_eq!(app.native_input_frame().unwrap().scroll, 96);
            assert_eq!(pixel(app, 88), 0x45ac32);
            let current = old - 96;
            assert!(app.anchor_context(180, current).is_some());
            assert!(app.point_at(5, current - 15).is_some());
            assert!(app.native_page.paint_in_flight.is_none());
            app.scroll_by(-72);
            assert_eq!(app.content_hover_link(180, current + 72), Some("#tail"));
            assert!(!page_menu(app, app.content_top() + 1));
            app.test_wait_for_native_page();
            assert_eq!(app.native_input_frame().unwrap().scroll, 24);
        }).unwrap();
    }

    /// The wheel turns after the page thread has taken the view that it draws.
    #[test]
    fn a_scroll_reaches_a_page_that_is_drawing_already() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(620, 540);
            let mut page = loaded("scroll");
            page.raw = "<!doctype html><style>html,body{margin:0}#gap{height:200px}#band{height:48px;background:#45ac32}#tail{height:2400px}</style><body><div id=gap></div><div id=band></div><div id=tail></div>".into();
            page.document = crate::html::parse_loaded_document_with_scripting(&page.raw, true, &|| Ok(())).unwrap();
            assert!(app.finish_navigation(NavigationKind::New, page, false));
            app.test_wait_for_native_page();
            let (drawing, go_on) = app.native_page.views.as_ref().unwrap().pause.next();
            assert!(app.request_visual_update());
            app.poll_native_page();
            let first = app.native_page.paint_in_flight.unwrap();
            drawing.recv_timeout(Duration::from_secs(10)).unwrap();
            for _ in 0..5 {
                app.scroll_by(20);
                app.poll_native_page();
            }
            assert_eq!((app.scroll, app.native_page.paint_in_flight, app.native_page.present), (100, Some(first), false));
            assert_eq!(app.native_page_frame().unwrap().scroll, 0);
            go_on.send(()).unwrap();
            app.test_wait_for_native_page();
            let frame = app.native_input_frame().unwrap();
            assert_eq!((frame.scroll, frame.revision), (100, app.native_page.revision));
            assert!(app.native_page.paint_in_flight.is_none() && !app.native_page.scrolled);
            let paint = app.raster_current_document();
            let row = |y: i32| paint.canvas.pixels[(app.content_top() + y) as usize * paint.canvas.width + 180] & 0xffffff;
            assert_eq!([row(99), row(100), row(147), row(148)].map(|color| color == 0x45ac32), [false, true, true, false]);
        }).unwrap();
    }

    #[test]
    fn native_stopped_scroll_and_view_source_do_not_resume_script_or_network() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(620, 540);
            app.scripts_enabled = true;
            let mut page = loaded("halt");
            page.raw = "<!doctype html><title>Retained</title><body><div style='height:2400px'>source marker</div>".into();
            page.document = crate::html::parse_loaded_document_with_scripting(
                &page.raw, true, &|| Ok(()),
            ).unwrap();
            page.scripts.push(crate::loader::Script {
                node: 0, label: "pending timer".into(),
                source: "setTimeout(function(){document.title='unexpected';},0);".into(),
            });
            app.native_page.test_hold = true;
            assert!(app.finish_navigation(NavigationKind::New, page, false));
            drive(app, |a| !a.native_page_busy() && a.native_page.test_deadline().is_some()
                && a.native_page_frame().is_some_and(|f| f.title == "Retained"));
            app.stop_loading();
            app.native_page.test_hold = false;
            let owner = app.native_page_key().unwrap();
            let network = app.network.revision();
            app.wheel(-120, false);
            drive(app, |a| !a.native_page_busy() && a.native_page_frame().is_some_and(|f| f.scroll == 72));
            assert_eq!(app.scroll, 72);
            app.show_source();
            // The original text is available before another worker poll.
            assert!(app.native_page_frame().is_none());
            let preview = app.raster_current_document().canvas;
            let first = (app.content_top() + 36) as usize * preview.width;
            assert!(preview.pixels[first..first + 16 * preview.width].windows(2).any(|p| p[0] != p[1]));
            drive(app, |a| !a.native_page_busy() && a.native_page_frame().is_some());
            app.search("source marker");
            drive(app, |a| !a.native_page_busy() && a.matches.len() == 1);
            app.show_source();
            drive(app, |a| !a.native_page_busy() && a.native_page_frame().is_some_and(|f| f.scroll == 72));
            assert_eq!(app.native_page_key(), Some(owner));
            assert!(app.native_page_stopped() && app.native_page.test_deadline().is_none());
            assert_eq!(app.document.title, "Retained");
            assert_eq!(app.status, "Loading stopped.");
            assert_eq!(app.network.revision(), network);
            assert!(app.try_native_page_command(Command::Present(owner)).is_err());
        }).unwrap();
    }

    #[test]
    fn native_address_preempts_running_turn_before_beforeunload_and_honors_refusal() {
        fn prompt(app: &mut App) -> u64 {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                app.poll_native_page();
                if let Some(id) = app.take_beforeunload_prompt() { return id; }
                assert!(Instant::now() < deadline, "Missing beforeunload prompt: {}", app.status);
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            let mut source = loaded("busy");
            source.scripts.push(crate::loader::Script {
                node: 0,
                label: "Navigation preflight".into(),
                source: "var calls=0; window.onbeforeunload=function(){document.title='check '+(++calls);return 'confirm';};".into(),
            });
            assert!(app.finish_navigation(NavigationKind::New, source, false));
            app.test_wait_for_native_page();
            app.key(0x41, false, false, false);
            app.test_wait_for_native_page();
            let page_key = app.native_page_key().unwrap();
            let history = app.history_controls();

            // Hold a real worker turn across the address submission. The worker
            // cannot have started beforeunload when we inspect the interrupt.
            let (entered, running) = std::sync::mpsc::channel();
            let (release, wait) = std::sync::mpsc::channel();
            app.try_native_page_command(Command::ObserveDocument(page_key, Box::new(move |_| {
                entered.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(10)).unwrap();
            }))).map_err(|(reason, _)| reason).unwrap();
            running.recv_timeout(Duration::from_secs(10)).unwrap();
            app.submit_address_bar("about:home");
            let second_interrupt = app.native_page.worker.as_ref().unwrap().interrupt_turn();
            release.send(()).unwrap();
            assert!(!second_interrupt, "Address submission left the running turn uninterrupted");
            assert!(app.beforeunload.is_some() && app.pending.is_none());
            let denied = prompt(app);
            assert!(app.pending.is_none());
            app.confirm_beforeunload(denied, false);
            app.test_wait_for_native_page();
            assert_eq!(app.native_page_key(), Some(page_key));
            assert_eq!(app.history_controls(), history);
            assert_eq!(app.test_page_read(|doc, _, _| doc.title.clone()), "check 1");

            app.submit_address_bar("about:home");
            let accepted = prompt(app);
            app.confirm_beforeunload(accepted, true);
            app.test_wait_for_native_page();
            assert_eq!(app.location, Location::home());
            assert_ne!(app.native_page_key(), Some(page_key));
        }).unwrap();
    }

    #[test]
    fn native_back_and_reload_preempt_busy_work_and_preserve_leave_confirmation() {
        for back in [true, false] {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default())
                .map_err(|(_, error)| error).unwrap();
            let window = session.window_ids().next().unwrap();
            session.with_active(window, |app| {
                app.scripts_enabled = true;
                assert!(app.finish_navigation(NavigationKind::New, loaded("prior"), false));
                app.test_wait_for_native_page();
                let mut current = loaded("current");
                current.scripts.push(crate::loader::Script {
                    node: 0, label: "Leave check".into(),
                    source: "window.onbeforeunload=function(){document.title='asked';return 'confirm';};".into(),
                });
                assert!(app.finish_navigation(NavigationKind::New, current, false));
                app.test_wait_for_native_page();
                app.key(0x41, false, false, false);
                app.test_wait_for_native_page();
                let shown = app.native_page.frame.as_ref().unwrap().0;
                let history = app.history_controls();
                let (entered, running) = std::sync::mpsc::channel();
                let (release, wait) = std::sync::mpsc::channel();
                app.try_native_page_command(Command::ObserveDocument(shown.page_key, Box::new(move |_| {
                    entered.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(10)).unwrap();
                }))).map_err(|(reason, _)| reason).unwrap();
                running.recv_timeout(Duration::from_secs(10)).unwrap();
                if back { app.history_move(-1); } else { app.reload(); }
                let interrupted_again = app.native_page.worker.as_ref().unwrap().interrupt_turn();
                assert!(app.script_jobs_paused());
                release.send(()).unwrap();
                assert!(!interrupted_again, "the navigation did not interrupt the busy turn");
                let deadline = Instant::now() + Duration::from_secs(10);
                let question = loop {
                    app.poll_native_page();
                    assert!(app.pending.is_none());
                    assert_eq!(app.native_page.frame.as_ref().unwrap().0, shown);
                    if let Some(id) = app.take_beforeunload_prompt() { break id; }
                    assert!(Instant::now() < deadline, "Missing leave check: {}", app.status);
                    std::thread::sleep(Duration::from_millis(1));
                };
                app.confirm_beforeunload(question, false);
                app.test_wait_for_native_page();
                assert_eq!(app.native_page_key(), Some(shown.page_key));
                assert_eq!(app.history_controls(), history);
                assert_eq!(app.location.display(), "https://example.test/current");
                assert_eq!(app.native_page_frame().unwrap().title, "asked");
                assert!(!app.script_jobs_paused());
            }).unwrap();
        }
    }

    #[test]
    fn native_back_after_stop_selects_target_without_an_outgoing_repaint() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            let home = crate::loader::local_with_scripts(&Location::home(), true).unwrap();
            assert!(app.finish_navigation(NavigationKind::New, home, false));
            app.test_wait_for_native_page();
            assert!(app.finish_navigation(NavigationKind::New, loaded("outgoing"), false));
            app.test_wait_for_native_page();
            let shown = app.native_page.frame.as_ref().unwrap().0;
            app.stop_loading();
            app.history_move(-1);
            drive(app, |a| a.pending.is_some());
            assert_eq!(app.native_page.frame.as_ref().unwrap().0, shown);
            assert_eq!(app.address.text(), Location::home().display());
            app.test_wait_for_native_page();
            assert_eq!(app.location, Location::home());
            assert!(!app.failed, "{}", app.status);
        }).unwrap();
    }

    #[test]
    fn native_window_close_preempts_busy_turn_and_honors_beforeunload() {
        use crate::app::session::CloseProgress;
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let (entered, running) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let page_key = session.with_active(window, |app| {
            app.scripts_enabled = true;
            let mut source = loaded("busy-close");
            source.scripts.push(crate::loader::Script {
                node: 0,
                label: "Close preflight".into(),
                source: "var calls=0;window.onbeforeunload=function(){document.title='check '+(++calls);return 'confirm';};".into(),
            });
            assert!(app.finish_navigation(NavigationKind::New, source, false));
            app.test_wait_for_native_page();
            app.key(0x41, false, false, false);
            app.test_wait_for_native_page();
            let page_key = app.native_page_key().unwrap();
            app.try_native_page_command(Command::ObserveDocument(page_key, Box::new(move |_| {
                entered.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(10)).unwrap();
            }))).map_err(|(reason, _)| reason).unwrap();
            page_key
        }).unwrap();
        running.recv_timeout(Duration::from_secs(10)).unwrap();
        session.request_close(window, None).unwrap();
        let second_interrupt = session.observe_active(window, |app|
            app.native_page.worker.as_ref().unwrap().interrupt_turn()).unwrap();
        release.send(()).unwrap();
        assert!(!second_interrupt, "Close left the running turn uninterrupted");

        let deadline = Instant::now() + Duration::from_secs(10);
        let question = loop {
            session.poll(4).unwrap();
            match session.poll_requested_close(window, true).unwrap() {
                CloseProgress::Prompt(question) => break question,
                CloseProgress::Pending => assert!(Instant::now() < deadline, "Missing close prompt"),
                _ => panic!("Window close lost its beforeunload check"),
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        session.answer_close(window, question, false).unwrap();
        assert!(matches!(session.poll_requested_close(window, true).unwrap(), CloseProgress::Idle));
        session.with_active(window, |app| {
            app.test_wait_for_native_page();
            assert_eq!(app.native_page_key(), Some(page_key));
            assert_eq!(app.test_page_read(|doc, _, _| doc.title.clone()), "check 1");
        }).unwrap();
    }

    #[test]
    fn native_window_close_cancels_selected_load_before_beforeunload() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            assert!(app.finish_navigation(NavigationKind::New, loaded("original"), false));
            app.test_wait_for_native_page();
            let page_key = app.native_page_key().unwrap();
            let original = app.location.clone();
            app.home();
            drive(app, |a| a.pending.is_some());
            let request = app.pending.as_ref().unwrap().id;
            assert!(app.apply_loader_poll(Poll {
                download: None, progress: None, images: None, completed: None,
                document: Some((request, loaded("replacement").wait(app.page_side))),
            }));
            assert!(app.advance_native_navigation());
            app.try_native_page_command(Command::Present(page_key))
                .map_err(|(reason, _)| reason).unwrap();
            drive(app, |a| a.native_page.navigation.as_ref()
                .is_some_and(|n| matches!(n.stage, Stage::Selected(_))));
            let check = app.start_close_preflight().unwrap();
            assert!(!app.native_navigation_pending() && app.pending.is_none());
            assert_eq!(app.address.text(), original.display());
            drive(app, |a| matches!(a.close_preflight_state(check),
                crate::app::beforeunload::CloseCheck::Allowed));
            // Another tab may veto the window close.
            app.release_close_preflight(check);
            app.test_wait_for_native_page();
            assert_eq!(app.native_page_key(), Some(page_key));
            assert_eq!(app.location, original);
        }).unwrap();
    }

    #[test]
    fn native_window_close_during_admission_checks_the_new_document() {
        use crate::app::beforeunload::CloseCheck;
        for scripts in [false, true] {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default())
                .map_err(|(_, error)| error).unwrap();
            let window = session.window_ids().next().unwrap();
            session.with_active(window, |app| {
                app.scripts_enabled = scripts;
                assert!(app.finish_navigation(NavigationKind::New, loaded("original"), false));
                app.test_wait_for_native_page();
                let mut incoming = loaded("incoming");
                incoming.scripts.push(crate::loader::Script {
                    node: 0,
                    label: "Incoming close check".into(),
                    source: "window.onbeforeunload=function(){document.title='checked';};".into(),
                });
                assert!(app.finish_navigation(NavigationKind::New, incoming, false));
                drive(app, |a| a.native_page.navigation.as_ref()
                    .is_some_and(|n| matches!(n.stage, Stage::Admitting(_))));
                let incoming = app.native_page_key().unwrap();
                let check = app.start_close_preflight().unwrap();
                assert!(app.close_preflight_state(check) == CloseCheck::Pending);
                drive(app, |a| a.close_preflight_state(check) != CloseCheck::Pending);
                assert!(app.close_preflight_state(check) == CloseCheck::Allowed);
                assert_eq!(app.native_page_key(), Some(incoming));
                assert_eq!(app.script_epoch, incoming.document);
                app.release_close_preflight(check);
                app.test_wait_for_native_page();
                assert_eq!(app.test_page_read(|doc, _, _| doc.title.clone()),
                    if scripts { "checked" } else { "incoming" });
            }).unwrap();
        }
    }

    #[test]
    fn native_window_close_during_rejected_admission_rechecks_the_restored_document() {
        use crate::app::beforeunload::CloseCheck;
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            let mut initial = loaded("original");
            initial.location = Location::home();
            initial.base = initial.location.clone();
            initial.scripts.push(crate::loader::Script {
                node: 0, label: "Original close check".into(),
                source: "var calls=0;window.onbeforeunload=function(){document.title='check '+(++calls);return 'confirm';};".into(),
            });
            assert!(app.finish_navigation(NavigationKind::New, initial, false));
            app.test_wait_for_native_page();
            app.key(0x41, false, false, false);
            app.test_wait_for_native_page();
            let source = app.native_page_key().unwrap();
            app.reload();
            let deadline = Instant::now() + Duration::from_secs(10);
            let reload = loop {
                app.poll_native_page();
                if let Some(id) = app.take_beforeunload_prompt() { break id; }
                assert!(Instant::now() < deadline, "Missing reload prompt");
                std::thread::sleep(Duration::from_millis(1));
            };
            app.confirm_beforeunload(reload, true);
            let request = app.pending.as_ref().unwrap().id;
            let wrong = loaded("wrong-reload-destination");
            assert!(!wrong.document_redirected);
            assert!(app.apply_loader_poll(Poll {
                download: None, progress: None, images: None, completed: None,
                document: Some((request, wrong.wait(app.page_side))),
            }));
            drive(app, |a| a.native_page.navigation.as_ref()
                .is_some_and(|n| matches!(n.stage, Stage::Admitting(_))));
            let close = app.start_close_preflight().unwrap();
            assert!(app.close_preflight_state(close) == CloseCheck::Pending);
            let deadline = Instant::now() + Duration::from_secs(10);
            while !app.take_close_preflight_prompt(close) {
                assert!(app.close_preflight_state(close) == CloseCheck::Pending);
                assert!(Instant::now() < deadline, "No fresh close prompt after rejection");
                app.poll_native_page();
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(app.pending.is_none());
            let restored = app.native_page_key().unwrap();
            assert_eq!((restored.tab, restored.document), (source.tab, source.document));
            assert_ne!(restored.generation, source.generation);
            app.confirm_beforeunload(reload, true);
            assert!(app.close_preflight_prompt_current(close));
            app.confirm_beforeunload(close, false);
            app.test_wait_for_native_page();
            assert_eq!(app.test_page_read(|doc, _, _| doc.title.clone()), "check 2");
            assert_eq!(app.location, Location::home());
        }).unwrap();
    }

    #[test]
    fn native_home_survives_an_earlier_same_document_traversal() {
        use super::super::ScriptHistoryWork;
        use crate::app::page_worker::InspectorCommand;
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            let mut source = loaded("history");
            source.scripts.push(crate::loader::Script {
                node: 0,
                label: "History before navigation".into(),
                source: "history.pushState(1,'','#one');window.onbeforeunload=function(){return 'confirm';};".into(),
            });
            assert!(app.finish_navigation(NavigationKind::New, source, false));
            app.test_wait_for_native_page();
            app.key(0x41, false, false, false);
            app.test_wait_for_native_page();
            assert_eq!(app.location.fragment.as_deref(), Some("one"));
            let page_key = app.native_page_key().unwrap();
            app.try_native_page_command(Command::Inspector(page_key,
                InspectorCommand::Evaluate("history.back();".into())))
                .map_err(|(reason, _)| reason).unwrap();
            // Submit Home between admission and receipt of the traversal.
            // The owner processes both in order, even if the UI is faster.
            drive(app, |a| matches!(a.native_page.script_history, Some(ScriptHistoryWork::InFlight(_))));
            app.home();
            drive(app, |a| a.native_page.script_history.is_none());
            assert_eq!(app.location.fragment, None);
            assert!(app.beforeunload.is_some(), "The earlier traversal cancelled Home");
            let deadline = Instant::now() + Duration::from_secs(10);
            let prompt = loop {
                app.poll_native_page();
                if let Some(id) = app.take_beforeunload_prompt() { break id; }
                assert!(Instant::now() < deadline, "Missing beforeunload prompt: {}", app.status);
                std::thread::sleep(Duration::from_millis(1));
            };
            app.confirm_beforeunload(prompt, true);
            app.test_wait_for_native_page();
            assert_eq!(app.location, Location::home());
            assert_ne!(app.native_page_key().unwrap().document, page_key.document);
        }).unwrap();
    }

    #[test]
    fn native_back_supersedes_an_older_selected_replacement() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = false;
            assert!(app.finish_navigation(NavigationKind::New, loaded("original"), false));
            app.test_wait_for_native_page();
            let original = app.location.clone();
            let mut fragment = original.clone();
            fragment.fragment = Some("one".into());
            app.navigate(fragment);
            app.test_wait_for_native_page();
            assert_eq!(app.location.fragment.as_deref(), Some("one"));
            let page_key = app.native_page_key().unwrap();
            assert!(app.finish_navigation(NavigationKind::New, loaded("replacement"), false));
            assert!(app.advance_native_navigation());
            // Keep the owner busy until Back observes the pending token.
            app.try_native_page_command(Command::Present(page_key))
                .map_err(|(reason, _)| reason).unwrap();
            drive(app, |a| a.native_page.navigation.as_ref()
                .is_some_and(|n| matches!(n.stage, Stage::Selected(_))));
            app.history_move(-1);
            app.test_wait_for_native_page();
            assert_eq!(app.location, original);
            assert_eq!(app.native_page_key(), Some(page_key));
            assert!(!app.native_navigation_pending());
        }).unwrap();
    }

    #[test]
    fn native_home_survives_back_in_flight_without_scripts() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = false;
            assert!(app.finish_navigation(NavigationKind::New, loaded("no-script"), false));
            app.test_wait_for_native_page();
            let mut fragment = app.location.clone();
            fragment.fragment = Some("one".into());
            app.navigate(fragment);
            app.test_wait_for_native_page();
            assert_eq!(app.location.fragment.as_deref(), Some("one"));
            let page_key = app.native_page_key().unwrap();
            let back = app.history_controls().select(-1).unwrap();
            app.try_native_page_command(Command::TraverseSameDocument(page_key, back, app.scroll))
                .map_err(|(reason, _)| reason).unwrap();
            app.home();
            let request = app.pending.as_ref().unwrap().id;
            let progress = app.status.clone();
            drive(app, |a| a.location.fragment.is_none());
            assert_eq!(app.pending.as_ref().map(|p| p.id), Some(request));
            assert_eq!(app.address.text(), Location::home().display());
            assert_eq!(app.status, progress);
            app.test_wait_for_native_page();
            assert_eq!(app.location, Location::home());
        }).unwrap();
    }

    #[test]
    fn a_late_move_to_a_missing_fragment_leaves_the_status_of_a_new_load() {
        for framed in [false, true] {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default())
                .map_err(|(_, error)| error).unwrap();
            let window = session.window_ids().next().unwrap();
            session.with_active(window, |app| {
                app.scripts_enabled = false;
                assert!(app.finish_navigation(NavigationKind::New, loaded("page"), false));
                app.test_wait_for_native_page();
                let mut fragment = app.location.clone();
                fragment.fragment = Some("one".into());
                // Without another load the message is there.
                app.navigate(fragment.clone());
                drive(app, |app| app.status == "No anchor named one");
                app.test_wait_for_native_page();
                fragment.fragment = Some("two".into());
                app.navigate(fragment);
                // The old page has moved already and only its frame is late,
                // or its whole answer is.
                if framed {
                    drive(app, |app| app.location.fragment.as_deref() == Some("two") && !app.native_page.present);
                    std::thread::sleep(Duration::from_millis(200));
                }
                app.home();
                let progress = app.status.clone();
                assert!(progress.starts_with("Loading"), "{progress}");
                if framed { drive(app, |app| app.native_scroll_fragment().is_none()); }
                else { drive(app, |app| app.location.fragment.as_deref() == Some("two")); }
                assert!(app.pending.is_some());
                assert_eq!((app.status.as_str(), app.address.text()), (progress.as_str(), Location::home().display()), "framed {framed}");
                app.test_wait_for_native_page();
                assert_eq!(app.location, Location::home());
            }).unwrap();
        }
    }

    #[test]
    fn native_home_keeps_pending_address_across_outgoing_page_frames() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            let mut outgoing = loaded("outgoing");
            // The values cost more than an element may spend, so the picture is refused.
            let many = crate::css::overflowing_map();
            outgoing.raw.push_str(&format!("<svg width='16' height='16'><rect width='9' height='9' style='{many}fill:var(--large)'></rect></svg>"));
            outgoing.document = crate::html::parse_loaded_document_with_scripting(
                &outgoing.raw, true, &|| Ok(()),
            ).unwrap();
            assert!(app.finish_navigation(NavigationKind::New, outgoing, false));
            app.test_wait_for_native_page();
            assert!(app.status.contains("computed paint is unavailable"), "{}", app.status);
            let source = app.location.clone();
            let page_key = app.native_page_key().unwrap();
            app.home();
            // Drive only the page worker. The bundled Home load cannot commit
            // until the App polls its loader, so a late source frame is repeatable.
            drive(app, |a| a.pending.as_ref().is_some_and(|p| !p.committed));
            assert_eq!(app.address.text(), Location::home().display());
            let progress = app.status.clone();
            assert!(progress.contains("Esc stops"));
            let ticket = app.try_native_page_command(Command::Present(page_key))
                .map_err(|(reason, _)| reason).unwrap();
            drive(app, |a| a.native_page.frame.as_ref().is_some_and(|(shown, _)| *shown == ticket));
            assert!(app.native_page_frame().unwrap().inline_notice.contains("computed paint is unavailable"));
            assert_eq!(app.location, source);
            assert_eq!(app.address.text(), Location::home().display());
            assert_eq!(app.status, progress);
            app.stop_loading();
            assert_eq!(app.address.text(), source.display());

            // A second Home after Stop must survive the outgoing owner's
            // Resume and beforeunload work and reach a real document commit.
            app.home();
            app.test_wait_for_native_page();
            assert_eq!(app.location, Location::home());
            assert_eq!(app.address.text(), Location::home().display());
            assert_ne!(app.native_page_key().unwrap().document, page_key.document);
            assert!(!app.failed, "{}", app.status);
        }).unwrap();
    }

    #[test]
    fn content_input_during_navigation_neither_runs_on_source_nor_retargets_replacement() {
        fn listening(name: &str) -> Loaded {
            let mut page = loaded(name);
            page.scripts.push(crate::loader::Script {
                node: 0,
                label: "Page key listener".into(),
                source: "document.addEventListener('keydown',function(e){document.title=e.key;});".into(),
            });
            page
        }

        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            assert!(app.finish_navigation(NavigationKind::New, listening("source"), false));
            app.test_wait_for_native_page();
            app.key(0x41, false, false, false);
            assert_eq!(app.test_page_read(|doc, _, _| doc.title.clone()), "a");
            app.test_wait_for_native_page();
            let source = app.native_page_key().unwrap();

            assert!(app.finish_navigation(NavigationKind::New, listening("replacement"), false));
            assert!(app.advance_native_navigation());
            assert!(app.native_navigation_pending() && app.native_page_key() == Some(source));
            app.key(0x42, false, false, false);
            // Read from the old owner after the physical key. An incorrectly
            // submitted key would already have changed its title at this point.
            assert_eq!(app.test_page_read(|doc, _, _| doc.title.clone()), "a");
            app.test_wait_for_native_page();
            assert_ne!(app.native_page_key().unwrap().document, source.document);
            assert_eq!(app.location.display(), "https://example.test/replacement");
            assert_eq!(app.test_page_read(|doc, _, _| doc.title.clone()), "replacement");

            app.key(0x43, false, false, false);
            assert_eq!(app.test_page_read(|doc, _, _| doc.title.clone()), "c");
        }).unwrap();
    }

    #[test]
    fn first_document_rejected_by_retiring_worker_slot_keeps_previous_page_and_history() {
        use crate::app::page_worker::PageWorkers;
        use std::sync::{mpsc, Arc};

        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let old_tab = session.active(window).unwrap().unwrap();
        let fresh_tab = session.new_tab(window).unwrap();
        let pool = PageWorkers::new(1).unwrap();
        let (notify, retired) = mpsc::channel();
        let (closing, handoff) = pool.reserve_with_history(old_tab, 1,
            Arc::new(move || { let _ = notify.send(()); }), |_, _| Ok(())).unwrap();
        // Dropping the front end does not join the owner. Its thread holds the
        // pool permit until the real, still-open history handoff is released.
        drop(closing);
        session.with_tab(fresh_tab, |app| {
            app.attach_native_page_owner(fresh_tab, pool);
            let old_location = app.location.clone();
            let old_epoch = app.script_epoch;
            let old_history = app.history_controls();
            let old_document = (app.document.title.clone(), app.document.nodes.len());
            app.start_network(Location::home(), NavigationKind::New, crate::http::FetchMode::Normal);
            app.test_wait_for_native_page();
            assert!(app.failed && app.last_failed_navigation.as_ref()
                .is_some_and(|error| error.contains("worker slot is occupied")));
            assert_eq!(app.location, old_location);
            assert_eq!(app.script_epoch, old_epoch);
            assert_eq!(app.history_controls(), old_history);
            assert!(app.committed_request.is_none() && !app.native_page_active());
            app.set_zoom(1.25);
            assert_eq!((app.document.title.clone(), app.document.nodes.len()), old_document);

            drop(handoff);
            retired.recv_timeout(Duration::from_secs(10)).unwrap();
            assert!(app.finish_navigation(NavigationKind::New, loaded("available"), false));
            app.test_wait_for_native_page();
            assert_eq!(app.script_epoch, old_epoch + 1);
            assert!(app.native_page_frame().is_some_and(|frame| frame.title == "available"));
        }).unwrap();
    }

    #[test]
    fn first_worker_preflight_preserves_inline_realm_and_rejects_only_additional_history_owners() {
        let mut app = App::new();
        app.scripts_enabled = true;
        assert!(app.finish_navigation(NavigationKind::New, loaded("inline"), false));
        assert!(app.scripting.is_some());
        let extra = app.history.local().unwrap().clone();
        let mut session = Session::adopt(Box::new(app), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            let old_history = app.history_controls();
            let old_epoch = app.script_epoch;
            let old_location = app.location.clone();
            assert!(!app.finish_navigation(NavigationKind::New, loaded("refused"), false));
            assert!(app.status.contains("additional owner"));
            assert_eq!(app.script_epoch, old_epoch);
            assert_eq!(app.history_controls(), old_history);
            assert_eq!(app.location, old_location);
            assert_eq!(app.document.title, "inline");
            assert!(app.scripting.is_some());
            drop(extra);
            assert!(app.finish_navigation(NavigationKind::New, loaded("accepted"), false));
            app.test_wait_for_native_page();
            assert!(app.native_page_frame().is_some_and(|f| f.title == "accepted"));
        }).unwrap();
    }

    fn clickable_inline_page() -> (App, (i32, i32)) {
        let mut initial = App::new();
        let mut inline = loaded("adopted");
        inline.raw = "<title>Adopted</title><a href='/retired'>FormerLink</a>".into();
        inline.document = crate::html::parse(&inline.raw);
        assert!(initial.finish_navigation(NavigationKind::New, inline, false));
        let run = initial.page.runs.iter().find(|run| run.text == "FormerLink").unwrap();
        let point = (run.x + 2, run.y + 2);
        assert_eq!(initial.page.link_at(point.0, point.1), Some("/retired"));
        (initial, point)
    }

    #[test]
    fn failure_after_history_admission_retires_loader_without_claiming_visit_or_previous_page() {
        let (initial, point) = clickable_inline_page();
        let mut session = Session::adopt(Box::new(initial), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            assert!(app.finish_navigation(NavigationKind::New, loaded("previous"), false));
            app.test_wait_for_native_page();
            let visits = app.browsing_history.data().entries.len();
            app.start_network(Location::home(), NavigationKind::New, crate::http::FetchMode::Normal);
            drive(app, |app| app.pending.is_some());
            let id = app.pending.as_ref().unwrap().id;
            let mut next = loaded("failed-install");
            next.styles.insert(0, "p { color: red }".into());
            next.events.push("uninstalled resource".into());
            let destination = next.location.clone();
            assert!(app.apply_loader_poll(crate::loader::Poll {
                download: None, progress: None, images: None, completed: None, document: Some((id, next.wait(app.page_side))),
            }));
            drive(app, |a| a.native_page.navigation.as_ref().is_some_and(|n| matches!(n.stage, Stage::Admitting(_))));
            // Admission is now irrevocable. Force the next UI revision to fail
            // only after that boundary, before StartAdmitted can be enqueued.
            app.native_page.revision = u64::MAX;
            drive(app, |a| a.failed && !a.native_navigation_pending() && a.history.local().is_some());
            assert!(app.status.contains("could not start"));
            assert!(app.last_failed_navigation.as_ref().is_some_and(|r| r.contains("could not start")
                && !r.contains("previous page is still displayed")));
            assert!(app.pending.is_none() && app.committed_request.is_none());
            assert_eq!(app.browsing_history.data().entries.len(), visits);
            assert!(!app.visited.contains(crate::app::appearance::visit_key(&destination.display())));
            assert_eq!(app.history.local().unwrap().borrow().current().unwrap().location, destination);
            assert!(!app.native_page_active());
            assert_ne!(app.document.title, "previous");
            assert!(app.page.runs.is_empty());
            assert_eq!(app.page.link_targets().count(), 0);
            assert_eq!(app.page.link_at(point.0, point.1), None);
            assert!(app.selection.is_none() && app.matches.is_empty());
            assert!(app.document_source().is_empty() && app.styles.is_empty());
            assert!(app.events.is_empty() && app.forms.controls.is_empty());
            assert_eq!(app.draw().width, app.width as usize);
        }).unwrap();
    }

    #[cfg(panic = "unwind")]
    #[test]
    fn worker_disconnect_during_replacement_clears_stale_surface_and_allows_fresh_navigation() {
        use std::sync::mpsc;
        let (initial, point) = clickable_inline_page();
        let mut session = Session::adopt(Box::new(initial), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            assert!(app.finish_navigation(NavigationKind::New, loaded("source"), false));
            app.test_wait_for_native_page();
            let source = app.native_page_key().unwrap();
            let history = app.history_controls();
            app.start_network(Location::home(), NavigationKind::New, crate::http::FetchMode::Normal);
            // Hold the worker after preflight so the injected loader result
            // exercises disconnect during replacement admission.
            drive(app, |app| app.pending.is_some());
            let id = app.pending.as_ref().unwrap().id;
            let (entered, running) = mpsc::channel();
            let (release, gate) = mpsc::channel();
            app.try_native_page_command(Command::ObserveDocument(source, Box::new(move |_| {
                entered.send(()).unwrap();
                gate.recv_timeout(Duration::from_secs(10)).unwrap();
                panic!("deliberate isolated document worker disconnect");
            }))).map_err(|(reason, _)| reason).unwrap();
            running.recv_timeout(Duration::from_secs(10)).unwrap();

            assert!(app.apply_loader_poll(crate::loader::Poll {
                document: Some((id, loaded("abandoned").wait(app.page_side))), download: None, progress: None,
                images: None, completed: None,
            }));
            assert!(app.native_navigation_pending());
            app.key(0x41, false, false, false);
            assert!(app.native_input_pending());
            release.send(()).unwrap();
            drive(app, |a| !a.native_page_active() && a.history.local().is_some());
            assert!(app.status.contains("ended unexpectedly. Reload"));
            assert!(app.pending.is_none() && !app.native_page_busy());
            assert_eq!(app.history_controls(), history);
            assert_eq!(app.script_epoch, source.document);
            assert_eq!(app.address.text(), "https://example.test/source");
            assert!(app.document_source().is_empty() && app.page.runs.is_empty());
            assert_eq!(app.page.link_at(point.0, point.1), None);

            app.home();
            app.test_wait_for_native_page();
            assert!(app.native_page_frame().is_some_and(|f| !f.title.is_empty()));
            assert_eq!(app.location, Location::home());
            assert_eq!(app.script_epoch, source.document + 1);
            assert!(app.history_controls().select(-1).is_some());
        }).unwrap();
    }

    #[test]
    fn superseded_rejected_reload_resumes_the_committed_realm_and_due_timer() {
        rejected_reload(false);
    }

    #[test]
    fn explicitly_stopped_rejected_reload_keeps_the_committed_timer_dormant() {
        rejected_reload(true);
    }

    fn rejected_reload(stop: bool) {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            let mut initial = loaded("original");
            initial.scripts.push(crate::loader::Script {
                node: 0, label: "Original document".into(),
                source: "var count=0;setTimeout(function(){document.title='original '+(++count);},0);".into(),
            });
            assert!(app.finish_navigation(NavigationKind::New, initial, false));
            // Drive the document/admission mailbox. The due timer gets no leave.
            app.native_page.test_hold = true;
            drive(app, |a| !a.native_page_busy() && a.native_page.test_deadline().is_some()
                && a.native_page_frame().is_some_and(|f| f.title == "original" && f.script_errors == 0));
            let source = app.native_page_key().unwrap();
            app.native_page.test_hold = false;
            let history = app.history_controls();
            let location = app.location.clone();

            let wrong = loaded("wrong-reload-destination");
            assert_ne!(wrong.location, location);
            assert!(!wrong.document_redirected);
            assert!(app.finish_navigation(NavigationKind::Reload { viewport: 0, mode: Default::default() }, wrong, false));
            drive(app, |a| a.native_page.navigation.as_ref().is_some_and(|n| matches!(n.stage, Stage::Admitting(_))));
            assert_ne!(app.native_page_key().unwrap().document, source.document);
            if stop {
                app.stop_loading();
            } else {
                // Supersede the admitted reload with an address rejected before any I/O.
                app.open_address("http://[");
            }
            let staged = app.native_page.navigation.as_ref().unwrap();
            assert!(staged.retired && staged.successor.is_none());
            assert_eq!(staged.stop_retired, stop);
            drive(app, |a| !a.native_navigation_pending() && !a.native_page.resuming && !a.native_page_busy());
            assert_eq!(app.location, location);
            assert_eq!(app.script_epoch, source.document);
            assert_eq!(app.native_page.stopped, stop);
            if stop {
                assert_eq!(app.native_page_key(), Some(source));
                assert!(app.native_page.test_deadline().is_none());
                app.test_wait_for_native_page();
                assert_eq!(app.document.title, "original");
            } else {
                let recovered = app.native_page_key().unwrap();
                assert_eq!((recovered.tab, recovered.document), (source.tab, source.document));
                assert_ne!(recovered.generation, source.generation);
                assert_eq!(app.history_controls(), history);
                drive(app, |a| a.native_page_frame().is_some_and(|f| f.title == "original 1" && f.script_errors == 0));
            }
        }).unwrap();
    }

    #[test]
    fn native_page_stop_before_navigation_admission_retires_request_and_next_navigation_resumes(){
        let mut session=Session::adopt(Box::new(App::new()),Limits::default()).map_err(|(_,err)|err).unwrap();
        let window=session.window_ids().next().unwrap();
        session.with_active(window,|app|{
            app.scripts_enabled=true;
            assert!(app.finish_navigation(NavigationKind::New,loaded("first"),false));
            drive(app,|a|a.native_page_frame().is_some_and(|frame|frame.title=="first"));
            let start=app.script_epoch;
            assert!(app.finish_navigation(NavigationKind::New,loaded("cancelled"),false));
            assert!(app.advance_native_navigation());
            app.stop_loading();
            assert!(!app.native_navigation_pending());
            assert!(app.finish_navigation(NavigationKind::New,loaded("replacement"),false));
            drive(app,|a|a.native_page_frame().is_some_and(|frame|frame.title=="replacement"));
            assert_eq!(app.script_epoch,start+1);
            assert_eq!(app.address.text(),"https://example.test/replacement");
        }).unwrap();
    }
// Proposed insertion in app_native_page_navigation.rs::tests. Uses the existing exercised
// loaded()/drive() wrappers. This test produces the queued/issued split without timing a thread.
#[test]
fn rejected_reload_drains_admitted_resource_and_requests_then_restores_only_unsent_deliveries() {
    use crate::app::page_resource_events::Delivery;
    fn delivery(label: &str) -> Delivery {
        Delivery::Initial(crate::loader::ImageUpdate {
            images: Default::default(), files: Default::default(), animations: Default::default(),
            outcomes: Vec::new(), events: vec![label.to_owned()], skipped: 0,
        })
    }
    let mut session = Session::adopt(Box::new(App::new()), Limits::default())
        .map_err(|(_,error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        app.scripts_enabled = true;
        assert!(app.finish_navigation(NavigationKind::New,loaded("resource-owner"),false));
        drive(app, |a| a.native_page_frame().is_some() && !a.native_page_busy());
        let source = app.native_page_key().unwrap();
        let first = "First resource delivered exactly once";
        let second = "Parked resource delivered exactly once";
        let seen = |a:&App,label:&str| a.events.iter().filter(|e| e.as_str()==label).count();
        // The page sends what its script wants before it hears of the reload.
        app.try_native_page_command(Command::Inspector(source, crate::app::page_worker::InspectorCommand::Evaluate(
            "new Image().src='data:image/x-portable-pixmap,P3%201%201%20255%2012%2034%2056';".into(),
        ))).map_err(|(reason,_)|reason).unwrap();
        let (sent, all_sent) = std::sync::mpsc::channel();
        app.try_native_page_command(Command::ObserveDocument(source, Box::new(move |_| sent.send(()).unwrap())))
            .map_err(|(reason,_)|reason).unwrap();
        all_sent.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(app.finish_navigation(NavigationKind::Reload { viewport: 0, mode: Default::default() },loaded("wrong-resource-reload"),false));
        assert!(app.advance_native_navigation()); // BeginNavigation is enqueued first.
        app.enqueue_native_resource(delivery(first));
        assert!(app.poll_native_resources());     // A real assigned broker credit.
        app.enqueue_native_resource(delivery(second)); // Still unsent on the source.
        drive(app, |a| a.native_page.navigation.as_ref().is_some_and(|n| matches!(n.stage,Stage::Admitting(_))));
        assert_eq!(seen(app,first),1, "The submitted resource must finish before admission");
        assert_eq!(seen(app,second),0);
        assert_eq!(app.native_page.paused_requests.as_ref().map(|p|p.0),Some(source));
        assert!(app.native_resources_pending());
        app.open_address("http://[");
        drive(app, |a| !a.native_page_busy() && !a.native_page.resuming && !a.native_page.stopped);
        let resumed = app.native_page_key().unwrap();
        assert_eq!((resumed.tab,resumed.document),(source.tab,source.document));
        assert_ne!(resumed.generation,source.generation);
        assert!(!app.native_resources_pending());
        assert!(app.native_page.paused_requests.is_none());
        assert_eq!((seen(app,first),seen(app,second)),(1,1));
    }).unwrap();
}

}
