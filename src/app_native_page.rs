//! Native session adapter for the one live document owned by a tab worker.
//! The Windows message thread only admits commands and consumes completed work.
use super::page_presentation::NativePageFrame;
use super::page_document::PageDocument;
use super::page_input::{HitView, InputState};
use super::page_startup::{DocumentStart, PageStartup};
use super::page_worker::page_inbox::Inbox;
use super::page_worker::{Command, Completion, HistoryReturn, PageKey, PageWorkers, Refusal, ScriptHistoryResult, TabPageWorker, Ticket, Turns};
use super::session::TabId;
use super::App;
use super::appearance::LinkMarks;
use crate::javascript::ExecutionInterrupt;
use crate::loader::Script;
use std::sync::{Arc, Mutex};

#[path = "app_page_view_lane.rs"]
mod view_lane;
use view_lane::ViewLane;

type PageCommand = Command<PageStartup<'static>>;
pub(super) struct InitialPageWorker {
    worker: TabPageWorker<NativePageFrame>,
    handoff: super::page_worker::HistoryHandoff,
    views: ViewLane,
}
#[path = "app_native_page_navigation.rs"]
mod navigation;
#[path = "app_native_page_recovery.rs"]
mod recovery;
#[cfg(test)]
#[path = "app_native_page_test_support.rs"]
mod test_support;
#[cfg(test)]
#[path = "page_process_page_tests.rs"]
pub(super) mod process_tests;

/// How long a page may take to answer when its tab wants to leave it.
const LEAVING_TIME: std::time::Duration = std::time::Duration::from_secs(10);
#[cfg(test)]
thread_local! { static TEST_LEAVING_TIME: std::cell::Cell<Option<std::time::Duration>> = const { std::cell::Cell::new(None) }; }

#[derive(PartialEq, Eq)]
enum ScriptHistoryWork {
    Ready(PageKey, i32),
    InFlight(Ticket),
}

#[derive(Default)]
pub(super) struct NativePage {
    owner: Option<(TabId, PageWorkers)>,
    worker: Option<TabPageWorker<NativePageFrame>>,
    history_return: Option<HistoryReturn>,
    views: Option<ViewLane>,
    /// The document that the page thread starts, until it reports the end of
    /// the start. A document that did not start goes with this.
    document: Option<crate::loader::WaitingDocument>,
    revision: u64,
    frame: Option<(Ticket, NativePageFrame)>,
    /// What the page before this one showed, for the time until this one
    /// shows something. Only a page of the same origin gets it.
    kept: Option<crate::paint::Canvas>,
    /// The origin of the page in `frame`.
    shown_origin: Option<crate::url::Origin>,
    pub(super) find_reveal: bool,
    display_area: Option<(super::View, i32, i32)>,
    pub(super) media: super::media_ui::NativeMedia,
    startup_task: Option<PageKey>,
    /// The next task that the page has told about.
    #[cfg(test)]
    next_timer: Option<(PageKey, std::time::Instant)>,
    /// The page may finish its start, but runs no timer.
    #[cfg(test)]
    test_hold: bool,
    finish: bool,
    requests: bool,
    present: bool,
    // Coalesce viewport changes while a paint is queued or executing.
    // Input, history and lifecycle commands retain their own tickets.
    paint_in_flight: Option<Ticket>,
    /// The view was scrolled while that paint could already have taken it.
    scrolled: bool,
    /// The result that the window took last.
    last_result: Option<Ticket>,
    /// The turn that changed the readiness, until its result is here too. A
    /// frame comes before the result of its turn.
    readiness_from: Option<Ticket>,
    stopped: bool,
    /// The page has ended, and the tab has no document until it loads one.
    gone: bool,
    /// Since when the tab wants to leave its page and waits for the page.
    leaving: Option<std::time::Instant>,
    /// The place in the history that the user chose while the page had ended
    /// without an answer.
    chosen: Option<usize>,
    // Input can resume this worker without resuming an abandoned document load.
    load_cancelled: bool,
    pub(super) background: super::backgrounds::NativeBackground,
    scripts: Option<std::vec::IntoIter<crate::scripting::ScriptOrder>>,
    script_history: Option<ScriptHistoryWork>,
    paused_requests: Option<(PageKey, crate::scripting::BrowserRequests)>,
    pending_command: Option<PageCommand>,
    navigation: Option<navigation::Replacement>,
    loader_tail: Option<crate::loader::Poll>,
    fragment_commit: Option<Ticket>,
    fragment_projection: Option<(Ticket, u64)>,
    fragment_scroll_sync: Option<PageKey>,
    /// What the view that was asked for last says about links.
    told_links: Option<LinkMarks>,
    visibility: Option<Ticket>,
    resuming: bool,
    recovery: recovery::Recovery,
    pub(super) motion: super::page_motion::NativeMotion,
}

impl NativePage {
    /// Where the page thread reaches the requests that this window sent for it.
    pub(super) fn transfers(&self) -> Option<std::sync::Arc<crate::script_request_core::Transfers>> {
        self.worker.as_ref().map(TabPageWorker::transfers)
    }

    /// Ends a request of the window that its page thread can still have.
    pub(super) fn withdraw(&self, ticket: Ticket) {
        if let Some(worker) = &self.worker { worker.withdraw(ticket); }
    }

    pub(super) fn shown_frame(&mut self, page_key: PageKey) -> Option<&mut NativePageFrame> {
        self.frame.as_mut().filter(|(ticket, _)| ticket.page_key == page_key).map(|(_, frame)| frame)
    }
    pub(super) fn resources_may_dispatch(&self) -> bool { !self.stopped && !self.resuming }
    pub(super) fn stopped_for_input(&self) -> bool { self.stopped && !self.resuming }
    pub(super) fn enabled(&self) -> bool { self.owner.is_some() }

    /// The next task of the page, if the window lets the page do its work.
    #[cfg(test)]
    pub(super) fn test_deadline(&self) -> Option<std::time::Instant> {
        let current = self.worker.as_ref()?.active_page_key()?;
        self.next_timer.filter(|(owner, _)| *owner == current && !self.stopped).map(|(_, due)| due)
    }
}

#[cfg(test)]
thread_local! {
    /// Every tab of this thread starts its pages as the browser does.
    static PROCESSES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Draws the view that the window asks for, and finds what an input meets in
/// the last one.
fn painter(incoming: Inbox<view_lane::Ask>, #[cfg(test)] pause: view_lane::Pause) -> (
    impl FnMut(&mut PageDocument, &ExecutionInterrupt) -> Result<NativePageFrame, String> + Send + 'static,
    impl Fn(&mut super::page_input::Request, &mut InputState, Option<u64>) + Send + 'static,
) {
    let mut view = None;
    let shown = Arc::new(Mutex::new(None::<HitView>));
    let last = shown.clone();
    (move |doc, signal| {
        if let Some(ask) = incoming.take() { ask.apply(&mut view); }
        #[cfg(test)]
        pause.pass();
        let frame = view.as_ref().ok_or("Missing initial page viewport.")?.render(doc, signal)?;
        *shown.lock().map_err(|_| "The displayed page view is unavailable.")? = Some(HitView::of(&frame, doc.layout.clone()));
        Ok(frame)
    }, move |input, state, generation| {
        if let Some(view) = last.lock().ok().as_deref().and_then(Option::as_ref) {
            input.refresh_background_hit(view, generation);
            state.look(input, view);
        }
    })
}

/// The painter of a page in this page process, whose window asks on this line.
pub(super) fn painter_there(link: &crate::loader::page_process::lines::Link, line: u64) -> (
    impl FnMut(&mut PageDocument, &ExecutionInterrupt) -> Result<NativePageFrame, String> + Send + 'static,
    impl Fn(&mut super::page_input::Request, &mut InputState, Option<u64>) + Send + 'static,
) {
    let (asks, incoming) = super::page_worker::page_inbox::line(link.side());
    link.hear(line, move |input| { asks.send(crate::wire::Wire::read(input)?); Ok(()) });
    painter(incoming, #[cfg(test)] Default::default())
}

impl App {
    /// The pages of this tab run in its page process. Many tests look into the
    /// memory of a page, so they choose it for a tab, or for all of them.
    pub(super) fn attach_native_page_owner(&mut self, tab: TabId, pool: PageWorkers) {
        #[cfg(test)]
        let moves = PROCESSES.get() || std::env::var_os("CHEZCAT_TEST_PAGES").is_some_and(|place| place == "processes");
        #[cfg(not(test))]
        let moves = true;
        if moves { crate::loader::page_process::lines::move_pages(self.page_side); }
        self.native_page.owner = Some((tab, pool.of(self.page_side)));
    }

    pub(crate) fn native_page_active(&self) -> bool { self.native_page.worker.is_some() }
    pub(super) fn native_page_stopped(&self) -> bool { self.native_page.stopped }
    pub(super) fn native_load_cancelled(&self) -> bool { self.native_page.load_cancelled }
    pub(super) fn native_scroll_waiting(&self) -> bool {
        self.native_page.present || self.native_page.paint_in_flight.is_some()
    }

    pub(super) fn detach_native_page_for_close(&mut self) -> Option<std::sync::mpsc::Receiver<()>> {
        self.native_page.worker.take()?.retire_on_close(self.script_epoch)
    }

    pub(crate) fn native_page_key(&self) -> Option<PageKey> {
        self.native_page.worker.as_ref()?.active_page_key()
    }

    pub(crate) fn native_page_frame(&self) -> Option<&NativePageFrame> {
        let current = self.native_page_key()?;
        let (ticket, frame) = self.native_page.frame.as_ref()?;
        (current == ticket.page_key && frame.document_epoch == self.script_epoch
            && self.native_page.display_area == Some((self.view, self.content_top(), self.content_bottom()))
            && frame.canvas.width == self.width as usize && frame.canvas.height == self.height as usize)
            .then_some(frame)
    }

    pub(super) fn pending_input_revision(&self) -> Option<u64> {
        (!self.native_page.stopped && !self.native_page.resuming
            && (self.native_page.present || self.native_page.paint_in_flight.is_some()))
            .then_some(self.native_page.revision)
    }

    /// A resume can rotate the work generation before the replacement
    /// commits. Retain only the last displayed pixels for the same tab,
    /// document and viewport. Hit testing still requires the current owner.
    pub(super) fn native_paint_frame(&self) -> Option<&NativePageFrame> {
        let owner = self.native_page_key()?;
        let (ticket, frame) = self.native_page.frame.as_ref()?;
        (owner.tab == ticket.page_key.tab && owner.document == ticket.page_key.document
            && owner.document == self.script_epoch && frame.document_epoch == self.script_epoch
            && self.native_page.display_area == Some((self.view, self.content_top(), self.content_bottom()))
            && frame.canvas.width == self.width as usize && frame.canvas.height == self.height as usize)
            .then_some(frame)
    }

    /// Docking the inspector changes the viewport. Text already published by
    /// the same document owner remains readable while that viewport is built.
    /// Do not expose old layout, input targets or pixels through this path.
    pub(super) fn native_inspection_text(&self) -> Option<(Option<&super::inspector::InspectionFrame>, Option<&str>)> {
        let owner = self.native_page_key()?;
        let (ticket, frame) = self.native_page.frame.as_ref()?;
        (ticket.page_key == owner && owner.document == self.script_epoch && frame.document_epoch == self.script_epoch)
            .then(|| (frame.inspection.as_ref(), frame.script_report.as_deref()))
    }

    pub(in crate::app) fn password_input_frame(&self) -> Option<(Ticket,&NativePageFrame)> {
        if self.view != super::View::Page || self.native_page.stopped || self.native_page.resuming
            || self.pending.is_some() || self.resubmission.is_some() || self.native_navigation_pending()
            || self.native_resources_pending() { return None; }
        let (ticket, _) = self.native_page.frame.as_ref()?;
        let frame = self.native_input_frame()?;
        (Some(ticket.page_key) == self.native_page_key() && !frame.paint_refused).then_some((*ticket,frame))
    }

    pub(crate) fn try_native_page_command(&mut self, command: PageCommand) -> Result<Ticket,(Refusal,PageCommand)> {
        let fragment = if let Command::Fragment(owner, ..) = &command {
            if self.native_page.fragment_commit.is_some_and(|ticket| ticket.page_key == *owner) {
                return Err((Refusal::Busy, command));
            }
            true
        } else {
            false
        };
        let Some(worker) = &mut self.native_page.worker else { return Err((Refusal::Closed, command)) };
        // No timer may run between such a command and what follows from it.
        match &command {
            Command::BeforeUnload(_) | Command::ValidateBeforeUnloadHistory(..) | Command::SelectHistory(..)
            | Command::BeginNavigation(..) | Command::AdmitNavigation { .. } | Command::InstallNavigation(_)
            | Command::ResumeForNavigation(_) => worker.withdraw_leave(),
            Command::Fragment(..) | Command::TraverseSameDocument(..) | Command::InitialFragment(..)
            | Command::FocusFragment(..) => worker.hold_timers(),
            _ => {}
        }
        let ticket = worker.try_submit(command)?;
        if fragment { self.native_page.fragment_commit = Some(ticket); }
        Ok(ticket)
    }

    pub(super) fn native_page_busy(&self) -> bool {
        self.native_page.worker.as_ref().is_some_and(|worker| worker.busy_besides(usize::from(self.native_page.motion.in_flight())))
            || self.waiting_for_native_history()
            || self.native_page.pending_command.is_some()
            || (self.native_page.requests || self.native_page.finish) && !self.script_jobs_paused()
            || self.pending_native_background_acknowledgement().is_some()
            || self.native_page.script_history.is_some() || self.native_page.scripts.is_some()
            || self.native_resources_block_loader() || self.native_input_pending()
            || self.native_page.present
            || !self.native_page.stopped && (self.initial_fragment_pending() || self.native_fragment_focus_pending())
            || self.scripts_enabled && self.document.scripting_enabled && !self.native_page.stopped
                && self.native_page.startup_task.is_some_and(|owner| self.native_page_key() == Some(owner))
            || self.native_navigation_pending() || self.native_page.loader_tail.is_some()
    }

    /// The readiness that the last frame of the current document tells.
    pub(super) fn native_page_ready(&self) -> Option<Option<&'static str>> {
        let owner = self.native_page_key()?;
        let (ticket, frame) = self.native_page.frame.as_ref()?;
        (ticket.page_key == owner && frame.document_epoch == self.script_epoch).then_some(frame.ready)
    }

    /// Whether the page has shown a readiness and what led to it, for example a
    /// style sheet, is still on its way.
    pub(super) fn native_readiness_is_early(&self) -> bool { self.native_page.readiness_from.is_some() }

    pub(super) fn native_page_navigation_loading(&self) -> bool {
        if self.native_page.stopped || self.native_page.load_cancelled { return false; }
        let Some(owner) = self.native_page_key() else { return false; };
        // Readiness belongs to the document, even while its next viewport is
        // being painted. Geometry-sensitive frame lookup would flash Stop on
        // resize, input, scrolling, and other ordinary presentation work.
        if let Some((ticket, frame)) = &self.native_page.frame {
            if ticket.page_key == owner && frame.document_epoch == self.script_epoch {
                return frame.ready.is_some_and(|ready| ready != "complete");
            }
        }
        // The incoming document has not produced its first readiness snapshot.
        // Explicit loader/navigation work is checked separately by App.
        !self.failed
    }

    /// The page thread keeps the time of its document. The window only says
    /// whether it may start its tasks now, and whether the window can work on
    /// what its scripts want. This has to follow every change of the reasons.
    pub(super) fn settle_page_leave(&self) {
        let (Some(worker), Some(owner)) = (&self.native_page.worker, self.native_page_key()) else { return };
        if let Some((tab, pool)) = &self.native_page.owner {
            // The page has the message. It only has to look.
            if pool.broadcast_waits(*tab).is_some() {
                worker.look();
                pool.page_looks(*tab);
            }
        }
        let page = &self.native_page;
        let runs = owner.document == self.script_epoch && !page.stopped && !self.script_jobs_paused();
        // Hashchange shares the author timer queue. A fragment command may
        // already have queued it before App receives the history commitment.
        // Wait through target selection and installation of any new scroll.
        let moving = page.fragment_commit.is_some_and(|ticket| ticket.page_key == owner)
            || self.native_scroll_fragment().is_some()
            || self.initial_fragment_pending()
            || self.native_fragment_focus_pending()
            || page.fragment_scroll_sync == Some(owner);
        let turns = if !runs { Turns::None } else if moving || self.timers_rest { Turns::Start } else { Turns::All };
        #[cfg(test)]
        let turns = if page.test_hold { turns.min(Turns::Start) } else { turns };
        let requests = runs && page.script_history.is_none() && page.scripts.is_none()
            && page.paused_requests.is_none() && page.pending_command.is_none();
        worker.give_leave(owner, turns, requests, self.native_page_ready() == Some(Some("complete")));
    }

    pub(super) fn stop_native_page(&mut self) -> bool {
        let Some(page_key) = self.native_page_key() else { return false };
        if !self.native_page.worker.as_ref().is_some_and(|w| w.stop(page_key)) { return false }
        self.clear_native_recovery();
        self.discard_deferred_native_scroll();
        self.invalidate_native_input_view();
        self.native_page.stopped = true;
        self.native_page.load_cancelled = true;
        self.native_page.paused_requests = None;
        self.native_page.script_history = None;
        self.native_page.resuming = false;
        self.native_page.scripts = None;
        self.retire_native_resources();
        self.native_page.startup_task = None;
        self.native_page.finish = false;
        self.native_page.fragment_commit = None;
        self.native_page.fragment_projection = None;
        self.native_page.fragment_scroll_sync = None;
        if self.native_page.visibility.take().is_some() {
            self.visibility.resynchronize();
        }
        self.native_page.requests = false;
        self.native_page.present = false;
        self.native_page.paint_in_flight = None;
        self.native_page.scrolled = false;
        self.native_page.readiness_from = None;
        if !matches!(&self.native_page.pending_command, Some(Command::StartAdmitted { .. })) {
            self.native_page.pending_command = None;
        }
        true
    }

    pub(super) fn request_native_scroll(&mut self) {
        // A burst of wheel events can otherwise duplicate every stylesheet,
        // image binding and inspection input before the owner reads any of it.
        let Some(revision) = self.native_page.revision.checked_add(1) else { return };
        if self.native_page.views.as_ref().is_some_and(|views| views.scroll(self, revision)) {
            self.invalidate_native_input_view();
            self.native_page.revision = revision;
            // A queued paint takes the scrolled view. One that runs already
            // needs a follow-up, which its end finds out.
            if self.native_page.paint_in_flight.is_none_or(|t| Some(t.page_key) != self.native_page_key()) {
                self.native_page.present = true;
            } else {
                self.native_page.scrolled = true;
            }
        } else {
            self.request_visual_update();
        }
    }

    pub(super) fn request_native_presentation(&mut self) -> bool {
        !self.native_page.stopped && self.request_visual_update()
    }

    /// Explicit viewport input can redraw an already stopped document. It
    /// must not resume scripts, trigger a network request or restart timers.
    pub(super) fn request_visual_update(&mut self) -> bool {
        if !self.native_page_active() { return false }
        let Some(revision) = self.native_page.revision.checked_add(1) else { return false };
        let Some(request) = self.capture_viewport_request(revision, None) else { return false };
        let Some(views) = &self.native_page.views else { return false };
        self.native_page.told_links = request.link_marks();
        views.ask(request);
        self.invalidate_native_input_view();
        self.native_page.revision = revision;
        self.native_page.present = true;
        true
    }

    pub(super) fn links_of_the_page(&self) -> Option<&Arc<Vec<(usize, String)>>> {
        let (ticket, frame) = self.native_page.frame.as_ref()?;
        (ticket.page_key.document == self.script_epoch).then_some(&frame.shown.aims.links)
    }

    /// Tells the page about its new links. It hears also that none of them was
    /// visited, because a script can notice that the page is drawn again.
    fn answer_new_links(&mut self) {
        let links = self.links_of_the_page().is_some_and(|links| !links.is_empty());
        if links && self.native_page.told_links.is_some() { self.request_visual_update(); }
    }

    /// The links follow what the history loses and gains, and the settings.
    pub(super) fn update_visited_links(&mut self) {
        if self.links_of_the_page().is_some() && self.link_marks() != self.native_page.told_links { self.request_visual_update(); }
    }

    /// Reserve the actual thread and its bounded pool slot before changing
    /// the committed document, session history or loader delivery state.
    pub(super) fn reserve_initial_native_page(&self) -> Result<Option<InitialPageWorker>, String> {
        let Some((tab, pool)) = &self.native_page.owner else { return Ok(None) };
        if self.native_page_active() { return Ok(None); }
        self.script_epoch.checked_add(1).ok_or("Document identity exhausted.")?;
        self.native_page.revision.checked_add(1).ok_or("Page viewport revision exhausted.")?;
        let history = self.history.local().ok_or("The tab's history has not returned from its page worker.")?;
        if !history.transferable_after(self.scripting.as_ref().and_then(|page| page.bound_session_history())) {
            return Err("An additional owner still holds the tab's session history.".into());
        }
        let state = history.try_borrow_mut().map_err(|_| "Session history is busy.")?;
        if state.current().is_none_or(|entry| entry.document != self.script_epoch) {
            return Err("The displayed document does not own the current session entry.".into());
        }
        drop(state);
        if let Some(link) = crate::loader::page_process::lines::start(self.page_side) {
            let (mut worker, handoff, views) = pool.reserve_there(*tab, 16, self.wake.clone(), &link?).map_err(|error| error.to_string())?;
            worker.reserve_initial_generation().map_err(|reason| format!("Cannot reserve document identity: {reason:?}"))?;
            return Ok(Some(InitialPageWorker { worker, handoff, views: ViewLane::there(views, self.page_side) }));
        }
        let (views, incoming) = ViewLane::new(self.page_side);
        let (present, look) = painter(incoming, #[cfg(test)] views.pause.clone());
        let (mut worker, handoff) = pool.reserve_with_pointer_view(*tab, 16, self.wake.clone(), present, look)
            .map_err(|error| error.to_string())?;
        worker.reserve_initial_generation().map_err(|reason| format!("Cannot reserve document identity: {reason:?}"))?;
        Ok(Some(InitialPageWorker { worker, handoff, views }))
    }

    /// Nothing can move inside of a document that has gone.
    pub(super) fn page_has_gone(&self) -> bool { self.native_page.gone }

    pub(super) fn waiting_for_native_history(&self) -> bool {
        self.native_page.worker.is_none() && self.native_page.history_return.is_some()
    }

    pub(super) fn fail_native_install(&mut self, error: String) {
        self.retire_failed_native_page(format!("The admitted document could not start: {error}"));
    }

    fn retire_failed_native_page(&mut self, message: String) {
        self.stop_native_page();
        let abandoned = self.abandon_native_navigation();
        self.cancel_embedded_video();
        self.embedded_video = None;
        self.install_media(None, None, false);
        self.install_audio(None);
        self.cancel_script_requests();
        self.invalidate_native_input_view();
        self.retire_native_resources();
        self.native_page = NativePage {
            owner: self.native_page.owner.take(),
            history_return: self.native_page.history_return.take(),
            revision: self.native_page.revision,
            gone: true,
            ..NativePage::default()
        };
        self.committed_request = None;
        self.viewport_reflow.retire();
        self.native_input = Default::default();
        self.document = crate::html::parse("");
        self.forms = Default::default();
        self.native_page.kept = None;
        self.scripting = None;
        self.alternate = None;
        self.source = None;
        self.raw = String::new();
        self.styles.clear();
        self.stylesheet_cache = None;
        self.style_bases.clear();
        self.fonts = self.base_fonts.clone();
        self.images.clear();
        self.image_densities.clear();
        self.inline_svg_sources.clear();
        self.responsive_images = Default::default();
        self.animations.clear();
        self.backgrounds.clear();
        self.background_animations.clear();
        self.background_requests.clear();
        self.svg_sprites = Default::default();
        self.events.clear();
        self.network = Default::default();
        self.load_network = None;
        self.inspector.navigation(&[]);
        self.page = crate::layout::build_viewport(&self.document, self.width - 12,
            self.viewport_height(), self.zoom, &Default::default(), &Default::default());
        self.scroll = 0;
        self.page_scroll = 0;
        self.anchor_geometry_scope = std::rc::Rc::new(());
        self.link_paint.clear();
        self.hover = None;
        self.drag = super::Drag::None;
        self.select_popup = None;
        self.selection = None;
        self.matches.clear();
        self.match_index = 0;
        if let Some(location) = abandoned {
            self.last_failed_navigation = Some(format!("{location}\n{message}"));
        }
        self.error(message);
    }

    fn reconcile_returned_document(&mut self) {
        // Admission can have committed on the other thread before its event
        // reached the shell. The returned, identity-checked stack owns the URL.
        let Some(history) = self.history.local() else { return };
        let stack = history.borrow();
        let Some(entry) = stack.current() else { return };
        self.script_epoch = entry.document;
        self.location.clone_from(&entry.location);
        self.current_request.clone_from(&entry.request);
        self.base_location.clone_from(&entry.location);
        self.base_is_document_url = true;
        if self.pending.is_none() { self.address.set(&entry.location.display()); }
    }

    pub(super) fn install_native_page(
        &mut self, waiting: crate::loader::WaitingDocument, document: DocumentStart, context: PageStartup<'static>,
        sources: Vec<Script>, policy: crate::csp::PolicySet, images_pending: bool, initial: Option<InitialPageWorker>,
    ) -> Result<(),String> {
        self.native_page.document = Some(waiting);
        self.native_page.gone = false;
        self.retire_native_resources();
        self.native_page.paused_requests = None;
        self.native_page.script_history = None;
        self.native_page.background = Default::default();
        self.native_page.scripts = None;
        let tab = self.native_page.owner.as_ref().ok_or("Missing native page owner.")?.0;
        let revision = self.native_page.revision.checked_add(1).ok_or("Page viewport revision exhausted.")?;
        let view = self.capture_viewport_request(revision, None).ok_or("Missing initial page viewport.")?;
        self.native_page.told_links = view.link_marks();
        if let Some(page_key) = self.native_page_key() {
            if page_key.document != self.script_epoch { return Err("The admitted document has changed.".into()); }
            self.native_page.views.as_ref().ok_or("Missing page viewport line.")?.ask(view);
            self.keep_shown_pixels();
            // StartAdmitted presents the incoming document itself.
            self.native_page.present = false;
            self.native_page.paint_in_flight = None;
            self.native_page.scrolled = false;
            self.native_page.load_cancelled = self.native_page.stopped;
            self.native_page.revision = revision;
            self.native_page.startup_task = None;
            self.native_page.finish = !images_pending;
            let command = Command::StartAdmitted { page_key, document, sources, policy, context };
            self.set_history_worker_key(page_key);
            if self.queue_native_completion(command) { return Ok(()); }
            return Err("The admitted document could not start on its page worker.".into());
        }
        let InitialPageWorker { worker, handoff, views } = initial.ok_or("Missing reserved document worker.")?;
        views.ask(view);
        let history = self.take_history_for_worker(tab, handoff.number())?;
        let returned = match handoff.transfer(history) {
            Ok(returned) => returned,
            Err(stack) => {
                self.restore_worker_history(tab, stack).map_err(|_| "Cannot restore the owning tab's history.")?;
                return Err("Page worker could not receive the tab history.".into());
            }
        };
        self.native_page.worker = Some(worker);
        self.native_page.history_return = Some(returned);
        self.native_page.views = Some(views);
        self.keep_shown_pixels();
        self.native_page.revision = revision;
        self.native_page.stopped = false;
        self.native_page.load_cancelled = false;
        self.native_page.startup_task = None;
        self.native_page.finish = !images_pending;
        let command = Command::Install { document_epoch: self.script_epoch, document, sources, policy, context };
        match self.try_native_page_command(command) {
            Ok(ticket) => { self.set_history_worker_key(ticket.page_key); Ok(()) }
            Err((reason, Command::Install { .. })) => {
                self.native_page.worker.take();
                self.native_page.finish = false;
                Err(format!("Cannot start the native document: {reason:?}"))
            }
            Err(_) => unreachable!("the rejected command is returned intact"),
        }
    }

    /// The number of the last frame that this document has shown, or 0.
    pub(super) fn seen_native_frame(&self) -> u64 {
        self.native_page.frame.as_ref().filter(|(ticket, _)| ticket.page_key.document == self.script_epoch).map_or(0, |(_, frame)| frame.frame_number)
    }

    /// The new document has the window now. Its address must not stand over the
    /// picture of another site.
    fn keep_shown_pixels(&mut self) {
        let same = self.native_page.shown_origin.is_some()
            && self.native_page.shown_origin == self.location.url.as_ref().map(|url| url.origin());
        let shown = self.native_page.frame.take().filter(|(_, frame)| !frame.held && !frame.paint_refused && frame.alternate_document_scroll.is_none())
            .map(|(_, frame)| frame.canvas);
        self.native_page.kept = shown.or(self.native_page.kept.take()).filter(|_| same);
    }

    /// What a stopped page has can be seen now, without what it waited for.
    pub(super) fn show_stopped_page(&mut self) {
        if self.native_page.frame.as_ref().is_none_or(|(_, frame)| frame.held) { self.request_visual_update(); }
    }

    /// The pixels of the page before, while this one has nothing to show.
    pub(super) fn kept_pixels(&self) -> Option<&crate::paint::Canvas> {
        if self.view != super::View::Page || self.native_page.frame.as_ref().is_some_and(|(_, frame)| !frame.held) { return None; }
        self.native_page.kept.as_ref().filter(|canvas| canvas.width == self.width as usize && canvas.height == self.height as usize)
    }

    pub(super) fn finish_native_page(&mut self) {
        if !self.native_page.stopped { self.native_page.finish = true; }
    }

    pub(super) fn queue_native_completion(&mut self, command: PageCommand) -> bool {
        if self.native_page.pending_command.is_some() { return false }
        match self.try_native_page_command(command) {
            Ok(_) => true,
            Err((Refusal::Busy, command)) => { self.native_page.pending_command = Some(command); true }
            Err(_) => false,
        }
    }

    pub(super) fn retire_pending_native_classic(&mut self) {
        if matches!(&self.native_page.pending_command, Some(Command::DynamicScript { .. })) {
            self.native_page.pending_command = None;
        }
    }

    pub(super) fn cancel_native_network_requests(&mut self) {
        if matches!(&self.native_page.pending_command, Some(Command::NetworkResult(..) | Command::FetchBodyReadResult(..))) {
            self.native_page.pending_command = None;
        }
        self.script_requests = None;
    }

    fn retry_pending_native_completion(&mut self) {
        // A result parked before first admission still belongs to the old
        // document. Let navigation drain admitted work without sending it.
        if matches!(&self.native_page.pending_command, Some(Command::DynamicScript { .. } | Command::NetworkResult(..) | Command::FetchBodyReadResult(..)))
            && (self.script_jobs_paused() || self.native_page.stopped) {
            return;
        }
        if let Some(command) = self.native_page.pending_command.take() { self.queue_native_completion(command); }
    }

    pub(super) fn admit_native_scripts(&mut self, batch: Vec<crate::scripting::ScriptOrder>) {
        debug_assert!(self.native_page.scripts.is_none());
        if !batch.is_empty() { self.native_page.scripts = Some(batch.into_iter()); }
    }

    pub(super) fn retire_admitted_native_scripts(&mut self) { self.native_page.scripts = None; }

    pub(super) fn native_page_completion_pending(&self) -> bool {
        self.native_page.pending_command.is_some()
    }

    pub(super) fn queue_native_script_history(&mut self, delta: i32) {
        if let Some(page_key) = self.native_page_key().filter(|page_key| page_key.document == self.script_epoch) {
            debug_assert!(self.native_page.script_history.is_none());
            self.native_page.script_history = Some(ScriptHistoryWork::Ready(page_key, delta));
        }
    }

    fn pump_native_script_history(&mut self, page_key: PageKey) {
        let Some(ScriptHistoryWork::Ready(source, delta)) = self.native_page.script_history else { return };
        if source != page_key {
            self.native_page.script_history = None;
        } else if !self.script_jobs_paused() {
            match self.try_native_page_command(Command::ScriptHistory(page_key, delta, self.scroll)) {
                Ok(ticket) => self.native_page.script_history = Some(ScriptHistoryWork::InFlight(ticket)),
                Err((Refusal::Busy, _)) => {}
                Err(_) => self.native_page.script_history = None,
            }
        }
    }

    /// The first frame and the end of the load come in any order. The later
    /// one shows this.
    pub(super) fn show_start_failure(&mut self) {
        let failed = self.native_page.frame.as_ref().is_some_and(|(ticket, frame)|
            ticket.page_key.document == self.script_epoch && frame.start_failure.is_some());
        if failed { self.status = super::SCRIPTS_NOT_STARTED.into(); }
    }

    pub(super) fn poll_native_presentation(&mut self) -> bool {
        let mut changed = false;
        let view = self.native_page.worker.as_ref().and_then(|worker| worker.take_presentation());
        if let Some(view) = view {
            if view.ticket.page_key.document == self.script_epoch && view.value.page.revision == self.native_page.revision {
                if let Some(history) = view.value.history { self.observe_worker_history(view.ticket.page_key, history); }
                self.observe_document_base(view.value.base);
                self.document.title.clone_from(&view.value.page.title);
                // The frame before this one names other runs.
                let selected = self.native_page.display_area.filter(|area| area.0 == self.view)
                    .and_then(|_| self.native_page.frame.as_ref().filter(|(ticket, _)| ticket.page_key.document == view.ticket.page_key.document))
                    .and_then(|(_, frame)| Some((frame, self.selection?)))
                    .and_then(|(frame, selection)| super::selection_place::Places::of(&frame.shown, selection));
                self.native_page.display_area = Some((self.view, self.content_top(), self.content_bottom()));
                let projected_revision = view.value.page.revision;
                let continued = self.native_page.frame.as_ref().is_some_and(|(ticket, _)| ticket.page_key.document == view.ticket.page_key.document);
                self.native_page.motion.follow(view.value.page.motion_due, view.ticket.page_key, continued);
                if !view.value.page.held { self.native_page.kept = None; }
                self.native_page.shown_origin = self.location.url.as_ref().map(|url| url.origin());
                if !continued || self.native_page.frame.as_ref().is_some_and(|(_, frame)| frame.ready != view.value.page.ready) {
                    self.native_page.readiness_from = Some(view.ticket).filter(|ticket| self.native_page.last_result != Some(*ticket));
                }
                let new_links = self.links_of_the_page() != Some(&view.value.page.shown.aims.links)
                    || self.native_page.told_links.as_ref().is_some_and(|told| told.base != self.base_location);
                self.observe_frame_layout(&view.value.page);
                self.native_page.frame = Some((view.ticket, view.value.page));
                self.selection = selected.and_then(|places| places.find(&self.native_page.frame.as_ref()?.1.shown));
                if let Some(views) = &self.native_page.views { views.arrived(); }
                if !continued { self.show_start_failure(); }
                self.adopt_native_find();
                let moved = self.accept_native_frame_scroll();
                self.native_page.fragment_scroll_sync =
                    (moved && self.native_page.revision != projected_revision).then_some(view.ticket.page_key);
                if self.native_page.stopped {
                    self.scroll = self.native_page.frame.as_ref().unwrap().1.scroll;
                    self.scroll_x = self.native_page.frame.as_ref().unwrap().1.scroll_x;
                } else {
                    self.accept_native_backgrounds(view.ticket);
                }
                if new_links { self.answer_new_links(); }
                self.inspector.page_activity();
                changed = true;
            }
        }
        changed
    }

    pub(super) fn show_page_view(&self) -> Option<super::page_input::ShownView> {
        self.native_page.worker.as_ref().and_then(|worker| worker.show_view())
    }

    pub(super) fn number_page_fill(&self) -> Option<super::page_worker::FillNumber> {
        self.native_page.worker.as_ref().and_then(|worker| worker.number_fill())
    }

    pub(super) fn allow_page_fill(&self, number: super::page_worker::FillNumber) -> Option<super::page_worker::FillPermission> {
        self.native_page.worker.as_ref().map(|worker| worker.allow_fill(number))
    }

    pub(super) fn leave_page_view(&self, view: super::page_input::ShownView) {
        if let Some(worker) = &self.native_page.worker { worker.leave_view(view); }
    }

    /// The page has a result that this tab has not taken yet.
    pub(super) fn page_result_waits(&self) -> bool { self.native_page.worker.as_ref().is_some_and(|worker| worker.result_waits()) }

    pub(super) fn poll_native_page(&mut self) -> bool {
        let changed = self.poll_page_results() | self.leave_ended_page() | self.go_to_chosen_entry();
        self.end_silent_page();
        self.settle_page_leave();
        changed
    }

    fn go_to_chosen_entry(&mut self) -> bool {
        if self.native_page.chosen.is_none() || self.waiting_for_native_history() { return false; }
        let chosen = self.native_page.chosen.take().unwrap();
        // The user may have gone elsewhere since.
        if self.native_page_active() || self.pending.is_some() || self.beforeunload.is_some() { return false; }
        self.go_to_entry(chosen);
        true
    }

    /// No page can keep its tab. A page that runs is interrupted when the tab
    /// wants to leave it, so one that says nothing for this time hangs.
    fn end_silent_page(&mut self) {
        if !self.native_page_active() || !(self.leave_check_waits_for_page() || self.native_navigation_pending() || self.history_choice_waits_for_page().is_some()) {
            self.native_page.leaving = None;
            return;
        }
        #[cfg(not(test))]
        let time = LEAVING_TIME;
        #[cfg(test)]
        let time = TEST_LEAVING_TIME.get().unwrap_or(LEAVING_TIME);
        if self.native_page.leaving.get_or_insert_with(std::time::Instant::now).elapsed() < time { return; }
        // The end arrives like that of any other page process.
        if let Some(process) = crate::loader::page_process::lines::to_page(self.page_side).flatten() { process.give_up(); }
    }

    fn poll_page_results(&mut self) -> bool {
        if self.native_page.worker.is_none() {
            if let (Some((tab,_)), Some(returned)) = (self.native_page.owner.clone(), self.native_page.history_return.take()) {
                match self.poll_history_return(tab, &returned) {
                    Ok(true) => { self.reconcile_returned_document(); return true; }
                    Ok(false) => self.native_page.history_return = Some(returned),
                    Err(error) => self.error(error),
                }
            }
            return false;
        }
        let mut changed = self.poll_native_presentation();
        let worker = self.native_page.worker.as_mut().unwrap();
        let mut event = worker.try_event();
        // Tab wakes coalesce. Retire only redundant hover acknowledgements
        // already available, bounded by the credits outstanding on entry.
        let mut drained = false;
        for _ in 0..worker.outstanding() {
            let Ok(Some(ack)) = &event else { break };
            if !matches!(ack.completion, Completion::Hover)
                || ack.presentation_error.is_some() || ack.ticket.page_key.document != self.script_epoch
                || ack.startup_task_pending.then_some(ack.ticket.page_key) != self.native_page.startup_task
            {
                break;
            }
            drained = true;
            event = worker.try_event();
        }
        if drained {
            // The final frame may have arrived while returning the credits.
            self.poll_native_presentation();
            changed = true;
        }
        match event {
            Err(_) => {
                let leaves = self.take_unanswered_leave_check();
                let chosen = self.history_choice_waits_for_page();
                self.cancel_beforeunload();
                self.retire_failed_native_page("This page has ended unexpectedly. Reload it to open it again.".into());
                self.beforeunload = leaves;
                self.native_page.chosen = chosen;
                return true;
            }
            Ok(Some(event)) => {
                changed = true;
                self.native_page.leaving = None;
                self.native_page.last_result = Some(event.ticket);
                if self.native_page.readiness_from == Some(event.ticket) { self.native_page.readiness_from = None; }
                if self.native_page.paint_in_flight == Some(event.ticket) {
                    self.native_page.paint_in_flight = None;
                    if std::mem::take(&mut self.native_page.scrolled) {
                        // Its frame may have arrived just before this event.
                        self.poll_native_presentation();
                        let revision = self.native_page.revision;
                        self.native_page.present |= self.native_page.frame.as_ref().is_none_or(|(_, frame)| frame.revision != revision);
                    }
                }
                self.retire_native_motion(event.ticket);
                self.complete_native_fragment_focus(event.ticket);
                let fragment_commit = self.native_page.fragment_commit == Some(event.ticket);
                if fragment_commit { self.native_page.fragment_commit = None; }
                if let Some((ticket, revision)) = self.native_page.fragment_projection.filter(|(ticket, _)| *ticket == event.ticket) {
                    self.native_page.fragment_projection = None;
                    if revision == self.native_page.revision && self.native_page_key() == Some(ticket.page_key)
                        && self.beforeunload.is_none() && self.pending.as_ref().is_none_or(|p| p.committed)
                        && !matches!(&event.completion, Completion::Presented { projected: true })
                    {
                        // A terminal failure cannot hold the document's author
                        // queue indefinitely. A newer viewport still owns its work.
                        self.discard_deferred_native_scroll();
                        self.native_page.fragment_scroll_sync = None;
                    }
                }
                if self.native_page.visibility == Some(event.ticket) { self.native_page.visibility = None; }
                let script_history = self.native_page.script_history == Some(ScriptHistoryWork::InFlight(event.ticket));
                if script_history { self.native_page.script_history = None; }
                let owner = event.ticket.page_key;
                // The start is the first command of a document.
                let started = owner.document == self.script_epoch && self.native_page.document.is_some();
                let start_failed = started && matches!(event.completion, Completion::Failed(_));
                if started && !start_failed { self.native_page.document = None; }
                if owner.document == self.script_epoch && self.native_page_key() == Some(owner) {
                    self.native_page.startup_task = event.startup_task_pending.then_some(owner);
                    self.native_page.requests = event.requests_wait && !self.native_page.stopped;
                    #[cfg(test)]
                    if let Some(due) = event.timer_update { self.native_page.next_timer = due.map(|due| (owner, due)); }
                }
                if let Some(error) = event.presentation_error { self.error(error); }
                match event.completion {
                    Completion::Media(result) => self.accept_native_media(event.ticket, result),
                    Completion::Resource(result) => self.accept_native_resource(event.ticket, result),
                    Completion::Moved(moved) => self.accept_native_motion(event.ticket, moved),
                    Completion::PasswordFilled(result) => self.accept_native_password_fill(event.ticket,result),
                    Completion::BeforeUnload(result, history) => {
                        if let Some(view) = history { self.observe_worker_history(owner, view); }
                        // Repaint handler changes only if the document is
                        // retained. The pending replacement parks this work.
                        self.native_page.present = true;
                        self.complete_beforeunload(event.ticket, Some(result));
                    }
                    Completion::BeforeUnloadHistory(target) => {
                        self.complete_beforeunload_history(event.ticket, target);
                    }
                    Completion::NativeInput(result) => {
                        self.apply_native_input_result(event.ticket, result);
                    }
                    Completion::Inspector { evaluated, available } => {
                        self.inspector_command_finished(evaluated, available);
                    }
                    Completion::Requests(requests, history) if owner.document == self.script_epoch
                        && self.native_page_key() == Some(owner) && !self.native_page.stopped => {
                        if let Some(history) = history { self.observe_worker_history(owner, history); }
                        if self.script_jobs_paused() || self.native_navigation_pending() {
                            // A replacement can fail. Keep the old document's leased requests
                            // until its ownership is either restored or definitively retired.
                            self.native_page.paused_requests = Some((owner, requests));
                        } else {
                            self.apply_browser_requests(requests);
                        }
                    }
                    Completion::NavigationPending(pending, controls) => {
                        self.observe_history_controls(pending.page_key, controls);
                        self.accept_native_navigation_token(event.ticket, pending, controls);
                    }
                    Completion::NavigationAdmitted(mode) => self.commit_admitted_native_page(event.ticket, mode),
                    Completion::ScriptHistory(result) if script_history && self.native_page_key() == Some(owner)
                        && owner.document == self.script_epoch && !self.native_page.stopped => {
                        match result {
                            ScriptHistoryResult::Noop => {}
                            ScriptHistoryResult::Reload(view) => {
                                if self.observe_worker_history(owner, view) && !self.script_jobs_paused() {
                                    self.reload_request(crate::http::FetchMode::Normal);
                                }
                            }
                            ScriptHistoryResult::SameDocument(commit) => {
                                self.accept_native_history_traversal(owner, commit);
                            }
                            ScriptHistoryResult::CrossDocument(target, controls) => {
                                if !self.script_jobs_paused() && self.observe_history_controls(owner, controls) {
                                    self.apply_native_history_target(owner, target);
                                }
                            }
                        }
                    }
                    Completion::HistorySelection(target) => self.complete_native_history_selection(event.ticket, target),
                    Completion::HistoryTraversed(Some(commit)) => {
                        self.accept_native_history_traversal(event.ticket.page_key, commit);
                    }
                    Completion::HistoryFragment(Some(commit)) if fragment_commit => {
                        self.accept_native_fragment(event.ticket.page_key, commit);
                    }
                    Completion::InitialFragment(result) if self.native_page_key() == Some(owner)
                        && owner.document == self.script_epoch && !self.native_page.stopped => {
                        self.complete_native_initial_fragment(event.ticket, result);
                    }
                    Completion::Failed(error) if start_failed => self.fail_native_install(error),
                    Completion::Failed(error) | Completion::NavigationRejected(error) => {
                        if !self.complete_beforeunload(event.ticket, Some(Err(error.clone()))) {
                            self.complete_native_history_selection(event.ticket, None);
                            self.finish_native_resume(event.ticket, false);
                            if self.native_navigation_ticket(event.ticket) { self.refuse_native_navigation(error); }
                            else { self.error(error); }
                        }
                    }
                    Completion::Resumed => {
                        if self.finish_native_resume(event.ticket, true) {
                            self.set_history_worker_key(event.ticket.page_key);
                            // The first resumed projection may precede this acknowledgement
                            // and carry history for a generation not accepted until now.
                            // Refresh it after the exact transition, including idle pages.
                            self.native_page.present = true;
                        }
                    }
                    Completion::Retired => {
                        self.complete_beforeunload(event.ticket, None);
                        self.complete_native_history_selection(event.ticket, None);
                        self.finish_native_resume(event.ticket, false);
                    }
                    _ => {}
                }
            }
            Ok(None) => {}
        }
        self.refresh_native_inspection();
        if self.native_page_key().is_none() { return changed; }
        self.retry_pending_native_completion();
        changed |= self.advance_native_navigation();
        changed |= self.poll_native_recovery();
        changed |= self.pump_beforeunload();
        // A replacement drains existing source tickets before admission. Keep
        // unsent source work parked instead of extending that drain indefinitely.
        if self.native_navigation_pending() { return changed; }
        if self.beforeunload.is_some() { return changed; }
        // Keep draining admitted commands above. Give a Back/Forward retry
        // the first available slot and avoid queuing a fresh outgoing paint
        // or script job between target selection and leave confirmation.
        if self.native_history_selection_pending() {
            changed |= self.poll_native_history_input();
            if self.native_history_selection_pending() { return changed; }
        }
        changed |= self.pump_native_input();
        changed |= self.poll_native_resources();
        changed |= self.poll_native_history_input();
        if self.native_page.stopped {
            if self.native_page.present && !self.native_page.resuming
                && self.native_page.paint_in_flight.is_none()
            {
                if let Some(page_key) = self.native_page_key().filter(|o| o.document == self.script_epoch) {
                    match self.try_native_page_command(Command::PaintStopped(page_key)) {
                        Ok(ticket) => {
                            self.native_page.paint_in_flight = Some(ticket);
                            self.native_page.present = false;
                        }
                        Err((Refusal::Busy, _)) => {}
                        Err(_) => self.native_page.present = false,
                    }
                }
            }
            return changed;
        }
        let Some(page_key) = self.native_page_key().filter(|o| o.document == self.script_epoch) else { return changed };
        // The page measures the place of a fragment. A new style sheet or size
        // reaches it with the next paint, so that one goes first.
        if !self.native_page.present && self.native_page.startup_task != Some(page_key) && self.resubmission.is_none()
            && self.pending.as_ref().is_none_or(|pending| pending.committed)
        {
            changed |= self.pump_native_initial_fragment(page_key);
        }
        if self.native_page.fragment_scroll_sync != Some(page_key) {
            changed |= self.pump_native_fragment_focus(page_key);
        }
        if self.native_page.finish && !self.script_jobs_paused() && !self.native_resources_pending()
            && self.try_native_page_command(Command::FinishLoading(page_key)).is_ok()
        {
            self.native_page.finish = false;
        }
        self.acknowledge_native_backgrounds();
        if !self.document.scripting_enabled || !self.scripts_enabled {
            self.native_page.requests = false;
            self.native_page.paused_requests = None;
            self.native_page.script_history = None;
        } else if !self.script_jobs_paused() && !self.native_navigation_pending() {
            if let Some((owner, batch)) = self.native_page.paused_requests.take() {
                if owner == page_key { self.apply_browser_requests(batch); }
                changed = true;
            }
        }
        if self.native_page.pending_command.is_none() && !self.script_jobs_paused() {
            if let Some(scripts) = &mut self.native_page.scripts {
                match scripts.next() {
                    Some(request) => self.submit_dynamic_script(request),
                    None => self.native_page.scripts = None,
                }
                changed = true;
            }
        }
        self.pump_native_script_history(page_key);
        if self.native_page.visibility.is_none()
            && self.native_page.pending_command.is_none() && !self.script_jobs_paused()
        {
            if let Some(visible) = self.visibility.front() {
                if let Ok(ticket) = self.try_native_page_command(Command::Visibility(page_key, visible)) {
                    self.native_page.visibility = Some(ticket);
                    self.visibility.advance();
                }
            }
        }
        if self.native_page.present && !self.native_navigation_pending()
            && self.native_page.paint_in_flight.is_none_or(|ticket| ticket.page_key != page_key)
            && self.pending.as_ref().is_none_or(|p| p.committed) {
            if let Ok(ticket) = self.try_native_page_command(Command::Present(page_key)) {
                self.native_page.paint_in_flight = Some(ticket);
                if self.native_scroll_fragment().is_some() || self.native_page.fragment_scroll_sync == Some(page_key) {
                    self.native_page.fragment_projection = Some((ticket, self.native_page.revision));
                }
                self.native_page.present = false;
            }
        }
        changed
    }
}
