//! Single-writer page execution. Native messages and completions retain the
//! originating tab, document, and work generation across asynchronous delivery.
#[path = "page_stops.rs"]
mod page_stops;
use page_stops::{Leave, Stop, StopSender, Stops};
pub(super) use page_stops::Turns;
#[path = "page_inbox.rs"]
pub(super) mod page_inbox;
use page_inbox::{line, Inbox, Message};
use crate::script_request_core::{Changes, Transfers};
use super::page_document::PageDocument;
use super::page_input::{InputResult, InputState, Request as InputRequest, ShownView};
use super::page_resource_events::ResourceResult;
use super::page_startup::{DocumentStart, PageStartup};
use super::page_worker_history::{Navigation, PendingNavigation, WorkerHistory};
use crate::session_history::{HistoryPresentation, Shared, Stack, Traversal, TraversalTarget, TraversalView};
use super::session::TabId;
use crate::csp::PolicySet;
use crate::html::Document;
use crate::javascript::ExecutionInterrupt;
use crate::loader::numbered::Side;
use crate::loader::{Script, Wake};
use crate::navigation::IndicatedPart;
use crate::scripting::session_broadcast::{PageEnd, PageMail, Registry};
use crate::scripting::{KeyboardInput, Outcome, Page};
use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SendError, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

/// Which document of which tab a command or a result is for. This is not the
/// origin of the document, which decides what its scripts may reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PageKey {
    pub(crate) tab: TabId,
    pub(crate) document: u64,
    pub(crate) generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ticket {
    pub(crate) page_key: PageKey,
    pub(crate) sequence: u64,
}

/// Commands count from one. What a page does of its own accord counts from
/// here, so that no two results have the same number.
const OWN: u64 = 1 << 63;
/// Turns that a loaded page may start before its window has taken their
/// results.
const OWN_TURNS: u64 = 8;

impl Ticket {
    /// Whether the page did this without a command.
    fn own(self) -> bool { self.sequence & OWN != 0 }
}

/// C is the embedding's trusted startup configuration, fixed when the worker is
/// created. Neither document markup nor author script can supply a host operation.
pub(crate) enum Command<C> {
    Install {
        document_epoch: u64,
        document: DocumentStart,
        sources: Vec<Script>,
        policy: PolicySet,
        context: C,
    },
    FinishLoading(PageKey),
    Visibility(PageKey, bool),
    BeforeUnload(PageKey),
    ValidateBeforeUnloadHistory(PageKey, Traversal),
    Present(PageKey),
    // Explicit visual input on a stopped page. This has its own paint
    // cancellation token and never changes the document's stopped token.
    PaintStopped(PageKey),
    /// Paint only the moving pictures of the last frame again.
    Animate(PageKey, Box<super::page_motion::Request>),
    SelectHistory(PageKey, Traversal),
    ScriptHistory(PageKey, i32, i32),
    TraverseSameDocument(PageKey, Traversal, i32),
    Fragment(PageKey, TraversalView, crate::navigation::Location, bool, i32),
    InitialFragment(PageKey, crate::navigation::Location),
    FocusFragment(PageKey, FragmentFocusRequest),
    BeginNavigation(PageKey, u64, Navigation),
    CancelNavigation(PendingNavigation),
    AdmitNavigation {
        pending: PendingNavigation,
        document_epoch: u64,
        location: crate::navigation::Location,
        request: crate::http::Request,
        redirected: bool,
        prior_scroll: i32,
    },
    StartAdmitted {
        page_key: PageKey,
        document: DocumentStart,
        sources: Vec<Script>,
        policy: PolicySet,
        context: C,
    },
    InstallNavigation(Box<NavigationInstall<C>>),
    Background(Ticket, bool),
    Media(PageKey, super::media_ui::PageMediaCommand),
    Resource(PageKey, Box<super::page_resource_events::ResourceCommand>),
    NetworkResult(PageKey, crate::script_request_core::TransferNews),
    FetchBodyReadResult(PageKey, u64),
    DynamicScript {
        page_key: PageKey,
        /// The number of the request that this answers.
        number: u64,
        result: Result<Script, String>,
    },
    Keyboard(PageKey, KeyboardInput),
    Inspector(PageKey, InspectorCommand),
    NativeInput(PageKey, InputRequest),
    PasswordFill(PageKey, Box<super::browser_ui::password_ui::native_fill::AuthorizedFill>, Box<super::page_presentation::ViewportRequest>),
    Resume(PageKey),
    // A stopped document must be able to run its leave check without first
    // painting a viewport the user may never see.
    ResumeForNavigation(PageKey),
    ResumeCommitted(PageKey),
    #[cfg(test)]
    ObserveDocument(PageKey, Box<dyn FnOnce(&PageDocument) + Send>),
}

pub(crate) struct FragmentFocusRequest {
    pub(super) location: crate::navigation::Location,
    pub(super) entry_revision: u64,
    pub(super) node: usize,
    pub(super) focusable: bool,
    pub(super) previous_focus: Option<usize>,
    pub(super) dom_generation: Option<u64>,
}

pub(crate) enum InspectorCommand { Evaluate(String), Clear }

/// What starts a page has a byte form too.
pub(crate) use crate::wire::Wire as Crosses;

#[cfg(test)]
impl<C> Command<C> {
    fn trace_label(&self) -> &'static str {
        use Command::*;
        match self {
            Install { .. } => "send Install", FinishLoading(_) => "send FinishLoading",
            Visibility(..) => "send Visibility", Present(_) => "send Present",
            PaintStopped(_) => "send PaintStopped", Animate(..) => "send Animate",
            BeforeUnload(..) => "send BeforeUnload",
            ValidateBeforeUnloadHistory(..) => "send ValidateBeforeUnloadHistory",
            ScriptHistory(..) => "send ScriptHistory", SelectHistory(..) => "send SelectHistory", TraverseSameDocument(..) => "send Traverse",
            Fragment(..) => "send Fragment", InitialFragment(..) => "send InitialFragment",
            FocusFragment(..) => "send FocusFragment",
            BeginNavigation(..) => "send BeginNavigation",
            CancelNavigation(_) => "send CancelNavigation", AdmitNavigation { .. } => "send AdmitNavigation",
            StartAdmitted { .. } => "send StartAdmitted", InstallNavigation(_) => "send InstallNavigation",
            Background(..) => "send Background",
            Media(..) => "send Media", Resource(..) => "send Resource", NetworkResult(..) => "send NetworkResult",
            FetchBodyReadResult(..) => "send FetchBodyReadResult",
            DynamicScript { .. } => "send DynamicScript", Keyboard(..) => "send Keyboard",
            Inspector(..) => "send Inspector", NativeInput(..) => "send NativeInput", PasswordFill(..) => "send PasswordFill", Resume(_) => "send Resume",
            ResumeForNavigation(_) => "send ResumeForNavigation",
            ResumeCommitted(_) => "send ResumeCommitted", ObserveDocument(..) => "send ObserveDocument",
        }
    }
}

#[cfg(test)]
impl Completion {
    fn trace_label(&self) -> &'static str {
        use Completion::*;
        match self {
            Installed(_) => "recv Installed", Finished(_) => "recv Finished", Timer(_) => "recv Timer",
            Visibility => "recv Visibility",
            BeforeUnload(..) => "recv BeforeUnload",
            BeforeUnloadHistory(_) => "recv BeforeUnloadHistory",
            ScriptHistory(_) => "recv ScriptHistory", Presented { .. } => "recv Presented", Moved(_) => "recv Moved", HistorySelection(_) => "recv Selection",
            HistoryTraversed(_) => "recv Traverse", HistoryFragment(_) => "recv Fragment",
            InitialFragment(_) => "recv InitialFragment", FocusedFragment(_) => "recv FocusFragment",
            NavigationPending(..) => "recv NavigationPending", NavigationAdmitted(_) => "recv NavigationAdmitted",
            NavigationCancelled(..) => "recv NavigationCancelled", NavigationRejected(_) => "recv NavigationRejected",
            Requests(..) => "recv Requests", Resource(_) => "recv Resource", Media(_) => "recv Media",
            DynamicScript(_) => "recv DynamicScript", NetworkResult(_) => "recv NetworkResult",
            Keyboard(_) => "recv Keyboard", Inspector { .. } => "recv Inspector",
            NativeInput(_) => "recv NativeInput", PasswordFilled(_) => "recv PasswordFilled", Hover => "recv Hover", Resumed => "recv Resumed",
            Failed(_) => "recv Failed", Retired => "recv Retired",
        }
    }
}

pub(crate) struct NavigationInstall<C> {
    pending: PendingNavigation,
    epoch: u64,
    location: crate::navigation::Location,
    request: crate::http::Request,
    redirected: bool,
    prior_scroll: i32,
    document: DocumentStart,
    sources: Vec<Script>,
    policy: PolicySet,
    context: C,
}

impl Command<PageStartup<'static>> {
    pub(crate) fn install_navigation(
        pending: PendingNavigation, context: PageStartup<'static>, document: DocumentStart,
        sources: Vec<Script>, policy: PolicySet, request: crate::http::Request,
        redirected: bool, prior_scroll: i32,
    ) -> Self {
        Self::InstallNavigation(Box::new(NavigationInstall {
            pending, epoch: context.document_epoch(), location: context.document_location().clone(),
            request, redirected, prior_scroll, document, sources, policy, context,
        }))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Busy,
    Closed,
    Stale,
    Stopped,
    AlreadyRunning,
    Exhausted,
}

#[derive(Debug)]
pub(crate) struct HistoryCommit {
    pub(crate) target: TraversalTarget,
    pub(crate) controls: TraversalView,
    pub(crate) updated: Option<HistoryPresentation>,
    pub(crate) fragment_target: Result<Option<IndicatedPart>, String>,
    /// The page has scrolled and placed the focus itself.
    pub(crate) moved: bool,
}

#[derive(Debug)]
pub(crate) struct InitialFragmentCommit {
    pub(crate) target: Result<IndicatedPart, String>,
    pub(crate) history: HistoryPresentation,
    pub(crate) selection_entry_revision: u64,
    /// The page has scrolled and placed the focus itself.
    pub(crate) moved: bool,
}

#[derive(Debug)]
pub(crate) enum ScriptHistoryResult {
    Noop,
    Reload(HistoryPresentation),
    SameDocument(HistoryCommit),
    CrossDocument(TraversalTarget, TraversalView),
}

#[derive(Debug)]
pub(crate) enum Completion {
    Installed(Option<Outcome>),
    Finished(Option<Outcome>),
    /// A turn that the page has started itself.
    Timer(Option<Outcome>),
    Visibility,
    BeforeUnload(Result<bool, String>, Option<HistoryPresentation>),
    BeforeUnloadHistory(Option<TraversalTarget>),
    Presented { projected: bool },
    Moved(super::page_motion::Moved),
    HistorySelection(Option<TraversalTarget>),
    ScriptHistory(ScriptHistoryResult),
    HistoryTraversed(Option<HistoryCommit>),
    HistoryFragment(Option<HistoryCommit>),
    InitialFragment(Option<InitialFragmentCommit>),
    FocusedFragment(bool),
    NavigationPending(PendingNavigation, TraversalView),
    NavigationAdmitted(Option<crate::session_history::ScrollRestoration>),
    NavigationCancelled(bool, Option<TraversalView>),
    NavigationRejected(String),
    /// What scripts want from the browser. The page sends it when the window
    /// can take it.
    Requests(crate::scripting::BrowserRequests, Option<HistoryPresentation>),
    Resource(super::page_resource_events::ResourceResult),
    Media(super::media_ui::PageMediaResult),
    DynamicScript(Option<Outcome>),
    NetworkResult(Option<Outcome>),
    Keyboard(Outcome),
    Inspector { evaluated: bool, available: bool },
    NativeInput(InputResult),
    PasswordFilled(Result<(),String>),
    Hover,
    Resumed,
    Failed(String),
    /// The worker has returned or skipped this command. Its effects are retired.
    Retired,
}

#[cfg(test)]
std::thread_local! {
    /// How long each result waited for the thread of its window, while a test measures it.
    pub(crate) static TEST_WAITS: std::cell::RefCell<Option<Vec<std::time::Duration>>> = const { std::cell::RefCell::new(None) };
}

pub(crate) struct Event {
    pub(crate) ticket: Ticket,
    pub(crate) completion: Completion,
    pub(crate) presentation_error: Option<String>,
    pub(crate) startup_task_pending: bool,
    /// Whether scripts may want something that the window does not know yet.
    pub(crate) requests_wait: bool,
    /// What the turn found out about the next task, if it looked: the outer
    /// option tells no look from an empty queue.
    #[cfg(test)]
    pub(crate) timer_update: Option<Option<Instant>>,
    #[cfg(test)]
    sent: std::time::Instant,
}

pub(crate) struct Presentation<P> {
    pub(crate) ticket: Ticket,
    pub(crate) value: P,
}

impl<P: Crosses> Message for Presentation<P> {
    #[cfg(test)]
    fn across(self, side: Side) -> Self { Presentation::across(self, side) }
}

pub(crate) struct PageView<P> {
    pub(crate) page: P,
    /// The base address, and whether it is the address of the page.
    pub(crate) base: Option<(crate::navigation::Location, bool)>,
    pub(crate) history: Option<HistoryPresentation>,
}

pub(crate) type TabPageWorker<P> = PageWorker<PageStartup<'static>, PageView<P>>;

pub(super) struct HistoryHandoff {
    tab: TabId,
    number: u64,
    sender: To<Stack>,
    returned: Receiver<Stack>,
}

impl HistoryHandoff {
    /// The stack that comes back has to have this number.
    pub(super) fn number(&self) -> u64 { self.number }

    pub(super) fn transfer(self, stack: Stack) -> Result<HistoryReturn, Stack> {
        let handover = stack.handover();
        #[cfg(test)]
        let stack = if self.sender.is_here() { crate::wire::across(stack) } else { stack };
        match self.sender.send(stack) {
            Ok(()) => Ok(HistoryReturn { tab: self.tab, handover, returned: self.returned }),
            Err(SendError(stack)) => Err(stack),
        }
    }
}

/// Keep this receiver across asynchronous retirement when the tab remains live.
/// Closing it explicitly discards the tab's returned history.
#[must_use]
pub(crate) struct HistoryReturn {
    tab: TabId,
    handover: u64,
    returned: Receiver<Stack>,
}

impl HistoryReturn {
    pub(super) fn owns(&self, tab: TabId, handover: u64) -> bool {
        self.tab == tab && self.handover == handover
    }
    pub(crate) fn try_take(&self) -> Result<Option<Stack>, TryRecvError> {
        match self.returned.try_recv() {
            Ok(stack) => Ok(Some(stack)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// What the window counts for the page threads of all its tabs. No page
/// thread reaches it.
struct Pool {
    limit: usize,
    running: RefCell<Vec<Running>>,
    generation: Cell<u64>,
    handover: Cell<u64>,
    view: Cell<u64>,
    fill: Cell<u64>,
}

/// A page thread, until its end of this line is gone.
struct Running { tab: TabId, alive: Receiver<()> }

fn count(number: &Cell<u64>) -> Option<u64> {
    let next = number.get().checked_add(1)?;
    number.set(next);
    Some(next)
}

impl Pool {
    fn next_generation(&self) -> Result<u64, Refusal> { count(&self.generation).ok_or(Refusal::Exhausted) }

    /// A place for the page thread of a tab, which has it until it ends.
    fn admit(&self, tab: TabId, wake: Wake) -> io::Result<Permit> {
        let mut running = self.running.borrow_mut();
        running.retain(|page| page.alive.try_recv() != Err(TryRecvError::Disconnected));
        if running.len() >= self.limit || running.iter().any(|page| page.tab == tab) {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "The page worker slot is occupied."));
        }
        let (line, alive) = mpsc::channel();
        running.push(Running { tab, alive });
        Ok(Permit { line: Some(line), wake })
    }
}

#[derive(Clone)]
pub(crate) struct PageWorkers {
    pool: Rc<Pool>,
    /// The page side that the next page threads belong to.
    side: Side,
    /// The channels of all pages. No page thread reaches this list.
    broadcasts: Rc<RefCell<Registry>>,
}

/// The end of the page thread. Nothing is ever sent.
struct Permit { line: Option<Sender<()>>, wake: Wake }

impl Drop for Permit {
    fn drop(&mut self) {
        // The place is free before the window hears of it.
        self.line = None;
        (self.wake)();
    }
}

impl PageWorkers {
    /// The owning Session supplies its active tab limit and shares this pool
    /// across all of its page workers, including workers still retiring.
    pub(crate) fn new(max_live_workers: usize) -> io::Result<Self> {
        if max_live_workers == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "The page worker limit is zero."));
        }
        let mut running = Vec::new();
        running.try_reserve_exact(max_live_workers).map_err(io::Error::other)?;
        let pool = Pool {
            limit: max_live_workers, running: RefCell::new(running),
            generation: Cell::new(0), handover: Cell::new(0), view: Cell::new(0), fill: Cell::new(0),
        };
        Ok(Self { pool: Rc::new(pool), side: Side::new(), broadcasts: Rc::default() })
    }

    /// The same workers for the pages of one tab.
    pub(crate) fn of(self, side: Side) -> Self { Self { side, ..self } }

    pub(crate) fn spawn<C: Send + 'static, P: Crosses + Send + 'static>(
        &self,
        tab: TabId,
        queue_capacity: usize,
        wake: Wake,
        mut configure: impl FnMut(C, &mut Page, &Document) -> Result<(), String> + Send + 'static,
        mut present: impl FnMut(&PageDocument, &ExecutionInterrupt) -> Result<P, String> + Send + 'static,
    ) -> io::Result<PageWorker<C, P>> {
        self.spawn_local(tab, queue_capacity, wake, |_, _, _| {}, move || Some((
            move |context: C, page: &mut Page, document: &Document, _: PageKey| configure(context, page, document),
            move |doc: &mut PageDocument, signal: &ExecutionInterrupt, _: PageKey| present(doc, signal),
            None,
        )))
    }

    /// Hands on what pages have sent to the channels of other tabs.
    pub(super) fn pass_broadcasts(&self) { self.broadcasts.borrow_mut().pass_on(); }
    pub(super) fn broadcasts_left(&self) -> bool { self.broadcasts.borrow().has_more() }
    /// Since when the page has a message that no turn of it has looked for.
    pub(super) fn broadcast_waits(&self, tab: TabId) -> Option<Instant> { self.broadcasts.borrow().waits(tab) }
    pub(super) fn page_looks(&self, tab: TabId) { self.broadcasts.borrow_mut().looks(tab); }

    /// Starts a persistent per-tab history authority on the page thread. A
    /// rejected launch returns the original stack. The GUI never waits for it.
    #[allow(dead_code)] // Direct users can still launch and transfer a ready stack together.
    pub(crate) fn spawn_with_history<P: Crosses + Send + 'static>(
        &self, tab: TabId, queue_capacity: usize, wake: Wake, stack: Stack,
        present: impl FnMut(&mut PageDocument, &ExecutionInterrupt) -> Result<P, String> + Send + 'static,
    ) -> Result<(TabPageWorker<P>, HistoryReturn), (io::Error, Stack)> {
        let (worker, handoff) = match self.reserve_with_history(tab, queue_capacity, wake, present) {
            Ok(pair) => pair,
            Err(error) => return Err((error, stack)),
        };
        handoff.transfer(stack).map(|returned| (worker, returned))
            .map_err(|stack| (io::Error::other("Page worker could not receive the tab history."), stack))
    }

    pub(super) fn reserve_with_history<P: Crosses + Send + 'static>(
        &self, tab: TabId, queue_capacity: usize, wake: Wake,
        present: impl FnMut(&mut PageDocument, &ExecutionInterrupt) -> Result<P, String> + Send + 'static,
    ) -> io::Result<(TabPageWorker<P>, HistoryHandoff)> {
        self.reserve_with_pointer_view(tab, queue_capacity, wake, present, |_, _, _| {})
    }

    pub(super) fn reserve_with_pointer_view<P: Crosses + Send + 'static>(
        &self, tab: TabId, queue_capacity: usize, wake: Wake,
        present: impl FnMut(&mut PageDocument, &ExecutionInterrupt) -> Result<P, String> + Send + 'static,
        look: impl Fn(&mut super::page_input::Request, &mut InputState, Option<u64>) + Send + 'static,
    ) -> io::Result<(TabPageWorker<P>, HistoryHandoff)> {
        let number = self.number_handover()?;
        let (handoff, incoming) = mpsc::channel::<Stack>();
        let (release, returned) = mpsc::sync_channel(1);
        let history_wake = wake.clone();
        let mail = self.broadcasts.borrow_mut().connect(tab, wake.clone());
        let launch = self.spawn_local(tab, queue_capacity, wake, look, with_history(incoming, move |stack| {
            #[cfg(test)]
            let stack = crate::wire::across(stack);
            // Exactly one last-owner callback and one reserved return slot.
            let _ = release.try_send(stack);
            history_wake();
        }, mail, present));
        Ok((launch?, HistoryHandoff { tab, number, sender: To::Here(handoff), returned }))
    }

    fn number_handover(&self) -> io::Result<u64> {
        count(&self.pool.handover).ok_or_else(|| io::Error::other("The numbers of history handovers are used up."))
    }

    fn spawn_local<C, P, F, G>(
        &self, tab: TabId, queue_capacity: usize, wake: Wake,
        look: impl Fn(&mut super::page_input::Request, &mut InputState, Option<u64>) + Send + 'static,
        initialize: impl FnOnce() -> Option<(F, G, Option<WorkerHistory>)> + Send + 'static,
    ) -> io::Result<PageWorker<C, P>>
    where
        C: Send + 'static,
        P: Crosses + Send + 'static,
        F: FnMut(C, &mut Page, &Document, PageKey) -> Result<(), String> + 'static,
        G: FnMut(&mut PageDocument, &ExecutionInterrupt, PageKey) -> Result<P, String> + 'static,
    {
        if queue_capacity == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "The page command capacity is zero."));
        }
        let permit = self.pool.admit(tab, wake.clone())?;
        let side = self.side;
        // The window counts what it has sent, and the page counts what it may
        // do itself, so neither line grows without end.
        let (commands, incoming) = mpsc::channel::<Incoming<C>>();
        let (completed, events) = mpsc::channel();
        let (close, close_requested) = mpsc::channel::<CloseDocument>();
        let (finished, frames) = line(side);
        let (stops, page_stops) = Stops::line();
        let transfers = Arc::new(Transfers::default());
        let page = PageLines {
            incoming, completed: To::Here(completed), close_requested, finished, stops: page_stops, transfers: Changes::to(&transfers), history: None, wake,
        };
        start_page(side, page, permit, look, initialize)?;
        Ok(self.hold(tab, queue_capacity, WindowLines { commands: To::Here(commands), events, close: To::Here(close), frames, stops, transfers }))
    }

    fn hold<C, P>(&self, tab: TabId, capacity: usize, lines: WindowLines<C, P>) -> PageWorker<C, P> {
        let WindowLines { commands, events, close, frames, stops, transfers } = lines;
        PageWorker {
            #[cfg(test)]
            recent: [(0, ""); 12],
            stops, transfers, skipped_paints: Cell::new(0), stopped_paint: None,
            tab, #[cfg(test)] side: self.side, pool: self.pool.clone(), commands, events, next: RefCell::default(), close, frames, capacity,
            leave: Cell::default(), own_turns: 0, batches: 0, taken: 0,
            outstanding: 0, deferred_resume: None, pending_install: None, prior_document: None, starting_admitted: None, sequence: 0, active: None,
            initial_generation: None,
        }
    }
}

/// One end that sends. The other one is on a thread of this process, or in the
/// page process of the tab.
enum To<T> {
    Here(Sender<T>),
    There(Box<dyn Fn(T) -> Result<(), SendError<T>> + Send>),
}

impl<T> To<T> {
    fn send(&self, message: T) -> Result<(), SendError<T>> {
        match self {
            Self::Here(line) => line.send(message),
            Self::There(send) => send(message),
        }
    }

    #[cfg(test)]
    fn is_here(&self) -> bool { matches!(self, Self::Here(_)) }
}

/// The ends of the window.
struct WindowLines<C, P> {
    commands: To<Incoming<C>>,
    events: Receiver<Event>,
    close: To<CloseDocument>,
    frames: Inbox<Presentation<P>>,
    stops: StopSender,
    transfers: Arc<Transfers>,
}

/// The ends of the page thread.
struct PageLines<C, P> {
    incoming: Receiver<Incoming<C>>,
    completed: To<Event>,
    close_requested: Receiver<CloseDocument>,
    finished: page_inbox::Sender<Presentation<P>>,
    stops: Arc<Stops>,
    transfers: Changes,
    /// Where the window hears of the history, if it is in another process.
    history: Option<Arc<crate::loader::page_process::lines::Speaker>>,
    /// Says that there is something new for the window.
    wake: Wake,
}

/// Page scripts moved off the executable entry thread. Match its already
/// qualified eight-MiB reservation instead of Rust's smaller default.
/// Native measured headroom, work/cancellation guards and the bounded
/// worker pool still apply; reserve is virtual, committed on demand.
fn start_page<C, P, F, G>(
    side: Side, lines: PageLines<C, P>, end: impl Send + 'static,
    look: impl Fn(&mut super::page_input::Request, &mut InputState, Option<u64>) + Send + 'static,
    initialize: impl FnOnce() -> Option<(F, G, Option<WorkerHistory>)> + Send + 'static,
) -> io::Result<()>
where
    C: Send + 'static,
    P: Crosses + Send + 'static,
    F: FnMut(C, &mut Page, &Document, PageKey) -> Result<(), String> + 'static,
    G: FnMut(&mut PageDocument, &ExecutionInterrupt, PageKey) -> Result<P, String> + 'static,
{
    thread::Builder::new().name("chezcat-page".into()).stack_size(8 * 1024 * 1024).spawn(move || {
        // Everything else of the page has gone before it.
        let _end = end;
        run_page(side, lines, look, initialize);
    }).map(drop)
}

/// The whole work of a page thread.
fn run_page<C, P, F, G>(
    side: Side, lines: PageLines<C, P>,
    look: impl Fn(&mut super::page_input::Request, &mut InputState, Option<u64>),
    initialize: impl FnOnce() -> Option<(F, G, Option<WorkerHistory>)>,
)
where
    P: Crosses,
    F: FnMut(C, &mut Page, &Document, PageKey) -> Result<(), String>,
    G: FnMut(&mut PageDocument, &ExecutionInterrupt, PageKey) -> Result<P, String>,
{
    let PageLines { incoming, completed, close_requested, finished, stops, transfers: page_transfers, history: window, wake } = lines;
    let Some((mut configure, mut present, history)) = initialize() else { return };
    let mut live: Option<(u64, PageDocument)> = None;
    let mut admitted = None;
    let mut input_state = InputState::default();
    let mut last_frame: Option<Ticket> = None;
    let mut closing = None;
    let mut pending = None;
    let mut own = OwnWork::default();
    let mut turns = 0;
    while let Some((ticket, mut order)) = own.next(&mut pending, &incoming, &stops, &live) {
        if let Ok(request) = close_requested.try_recv() {
            closing = Some(request);
            break;
        }
        if matches!(order, Order::Offer) {
            if let Some(event) = own.offer(&mut live, ticket.page_key, &stops, history.as_ref()) {
                if completed.send(own.batch(event, ticket.page_key, &live, &stops, side)).is_err() { break }
                wake();
            }
            continue;
        }
        turns += 1;
        // A provisional navigation may fail. It cannot interrupt
        // author notification after visibility or a fragment commits.
        let committed_event = matches!(&order, Order::Sent(
            Command::Visibility(..) | Command::Fragment(..) | Command::InitialFragment(..) | Command::FocusFragment(..)));
        if !committed_event {
            stops.run(turns, own.last_command);
        }
        // From here on a stop finds this turn. One that came before it has taken
        // the leave away.
        if let Order::Turn { start } = order {
            if !OwnWork::may_begin(ticket.page_key, start, &stops) {
                own.take_back();
                stops.rest();
                continue;
            }
        }
        let stopped_paint = matches!(&order, Order::Sent(Command::PaintStopped(_)));
        // The window can withdraw a command by its number.
        let wanted = if ticket.own() { ExecutionInterrupt::new() } else { stops.command(ticket.sequence) };
        let signal = if stopped_paint { wanted.clone() } else { stops.document(ticket.page_key.generation) };
        let turn = stops.turn(&signal, turns);
        let turn = if matches!(&order, Order::Sent(Command::BeforeUnload(_))) { turn.with_request(&wanted) } else { turn };
        if let Some(page) = live.as_mut().filter(|(epoch, _)| !stopped_paint && *epoch == ticket.page_key.document)
            .and_then(|(_, doc)| doc.scripting.as_mut()) {
            // A committed event still observes generation Stop.
            page.set_execution_interrupt(if committed_event { signal.clone() } else { turn.clone() });
        }
        let mut bind = |context, page: &mut Page, document: &Document, page_key| {
            configure(context, page, document, page_key)?;
            page.connect_transfers(&page_transfers);
            page.set_execution_interrupt(turn.clone());
            Ok(())
        };
        let valid_basis = !matches!(&order, Order::Sent(Command::Background(basis, _)) if Some(*basis) != last_frame);
        #[cfg(test)]
        let observation = matches!(&order, Order::Sent(Command::ObserveDocument(..)));
        #[cfg(not(test))]
        let observation = false;
        let preflight = matches!(&order, Order::Sent(Command::BeforeUnload(..) | Command::ResumeForNavigation(_)));
        // A report walks the JavaScript heap. Only purely visual turns
        // can reuse it. Invalidate even for commands that may fail,
        // be interrupted or dispatch events without painting.
        let visual_only = matches!(&order, Order::Sent(Command::Present(_) | Command::PaintStopped(_) | Command::Animate(..)))
            || matches!(&order, Order::Sent(Command::NativeInput(_, input)) if input.is_hover());
        let may_ask = !observation && (!visual_only || matches!(&order, Order::Sent(Command::Present(_))));
        if !visual_only && !observation {
            if let Some((_, doc)) = live.as_mut() { doc.script_report = None; }
        }
        // Passive hover only records selector state. Run and acknowledge
        // every input, but paint only the last adjacent target on the
        // same displayed view. Never look past a click, script or other
        // command, and never wait for another move before painting.
        input_state.leave_views(stops.views_left());
        let obsolete_hover = if let Order::Sent(Command::NativeInput(_, input)) = &order {
            input.hover_basis().is_some_and(|(generation, view)| {
                if !input_state.shows(view) { return true; }
                pending = next_command(&incoming);
                pending.as_ref().is_some_and(|next| match &next.command {
                    Command::NativeInput(page_key, input) if *page_key == ticket.page_key =>
                        input.hover_basis().is_some_and(|(next_generation, next_view)|
                            generation == next_generation && view == next_view),
                    _ => false,
                })
            })
        } else { false };
        let needs_presentation = !obsolete_hover && !observation && valid_basis && !preflight && !matches!(&order, Order::Sent(
            Command::Animate(..) | Command::Resource(..) | Command::SelectHistory(..)
            | Command::ValidateBeforeUnloadHistory(..) | Command::BeginNavigation(..) | Command::CancelNavigation(_)));
        let key_for_text = match &order {
            Order::Sent(Command::NativeInput(_, input)) => input.key_down_for_text(),
            _ => None,
        };
        if let Order::Sent(Command::NativeInput(page_key, input)) = &mut order {
            // The same gesture stays in FIFO order. The latest frame
            // of this worker can supply a current hit without another
            // layout or a round trip, also after the window took the
            // frame. The ordinary input view and DOM checks follow.
            let generation = live.as_ref().filter(|(epoch, _)| *epoch == ticket.page_key.document)
                .and_then(|(_, doc)| doc.scripting.as_ref())
                .filter(|page| !page.has_navigation_request())
                .and_then(Page::dom_commit_generation);
            if *page_key == ticket.page_key && !turn.is_cancelled() && last_frame.is_some_and(|frame| frame.page_key == ticket.page_key) {
                look(input, &mut input_state, generation);
            }
        }
        let result = match order {
            Order::Offer => Ok(Completion::Retired),
            Order::Turn { start } => own_turn(&mut live, ticket.page_key, &signal, start),
            Order::Sent(Command::PasswordFill(_, fill, _)) if Some(fill.basis()) != last_frame =>
                Ok(Completion::PasswordFilled(Err("The sign-in page changed. Choose the saved password again.".into()))),
            Order::Sent(command) if valid_basis => {
            let execution = if matches!(&command, Command::BeforeUnload(..) | Command::PasswordFill(..) | Command::AdmitNavigation { .. } | Command::InstallNavigation(_)) {
                &turn
            } else { &signal };
            // The window can have left more views since then.
            input_state.leave_views(stops.views_left());
            run(side, &mut live, &mut admitted, ticket, execution, &wanted, command, &mut bind, history.as_ref(), &mut input_state, &stops)
            }
            Order::Sent(_) => Ok(Completion::Retired),
        };
        let mut completion = result.unwrap_or_else(Completion::Failed);
        if committed_event {
            // Navigation can still preempt this task's frame projection.
            stops.run(turns, own.last_command);
            if let Some(page) = live.as_mut().filter(|(epoch, _)| *epoch == ticket.page_key.document)
                .and_then(|(_, doc)| doc.scripting.as_mut()) {
                page.set_execution_interrupt(turn.clone());
            }
        }
        let mut presentation_error = None;
        let mut timer_update = None;
        // A navigation may arrive while several viewport requests
        // wait behind a busy callback. Retire only explicit repaints,
        // never a command's input, history, script or resource effect.
        let skipped_paint = matches!(completion, Completion::Presented { .. })
            && stops.paint_is_obsolete(ticket.sequence);
        // Keep both trusted commands in order. Text already queued for
        // this unchanged keydown can publish the next frame itself.
        let project_with_text = key_for_text.is_some_and(|key| {
            if !needs_presentation || turn.is_cancelled()
                || last_frame.is_none_or(|frame| frame.page_key != ticket.page_key)
                || !matches!(&completion, Completion::NativeInput(result)
                    if !result.outcome.prevented && !result.outcome.layout_changed
                        && result.outcome.errors == 0 && result.effect.is_none())
                || live.as_ref().and_then(|(_, doc)| doc.scripting.as_ref())
                    .is_some_and(Page::has_navigation_request)
            {
                return false;
            }
            pending = next_command(&incoming);
            pending.as_ref().is_some_and(|next| {
                !stops.document_stopped(next.ticket.page_key.generation) && matches!(&next.command,
                    Command::NativeInput(page_key, input) if *page_key == ticket.page_key
                        && input.is_text_for_key(key))
            })
        });
        if project_with_text {
            timer_update = live.as_ref().map(|(_, doc)| {
                doc.scripting.as_ref().and_then(Page::next_queued_timer_deadline)
            });
        } else if needs_presentation && !skipped_paint && !turn.is_cancelled() {
            if let Some((_, doc)) = live.as_mut().filter(|(epoch, _)| *epoch == ticket.page_key.document) {
                match present(doc, &turn, ticket.page_key) {
                    Ok(value) if !turn.is_cancelled() => {
                        timer_update = Some(doc.scripting.as_ref().and_then(Page::next_queued_timer_deadline));
                        // The window shows the entry that this frame belongs
                        // to, so it has to have the entry first.
                        if let (Some(window), Some(history)) = (&window, &history) { history.tell(window); }
                        finished.send(Presentation { ticket, value });
                        #[cfg(test)]
                        if window.is_some() && doc.document.title == "ends after this frame" { std::process::exit(9); }
                        #[cfg(test)]
                        if window.is_some() && doc.document.title == "hangs after this frame" { loop { thread::park(); } }
                        last_frame = Some(ticket);
                    }
                    Err(error) if !turn.is_cancelled() => {
                        presentation_error = Some(error);
                        timer_update = Some(doc.scripting.as_ref().and_then(Page::next_queued_timer_deadline));
                    }
                    Err(_) => {}
                    Ok(_) => {}
                }
            }
        } else if preflight || skipped_paint || matches!(&completion, Completion::Resource(
            ResourceResult::Stylesheet { .. } | ResourceResult::Images { .. } | ResourceResult::Fonts
        )) {
            // Handlers may schedule or cancel callbacks. A deferred
            // projection must not lose a timer on the retained page.
            if let Some((_, doc)) = live.as_ref().filter(|(epoch, _)| *epoch == ticket.page_key.document) {
                timer_update = Some(doc.scripting.as_ref().and_then(Page::next_queued_timer_deadline));
            }
        }
        if signal.is_cancelled() && !matches!(completion, Completion::NavigationRejected(_) | Completion::NavigationAdmitted(_)) {
            completion = Completion::Retired;
            presentation_error = None;
        }
        if let Completion::Presented { projected } = &mut completion {
            *projected = last_frame == Some(ticket);
        }
        if turn.is_cancelled() {
            timer_update = None;
            // A navigation gesture may only interrupt this turn. If
            // it is refused, the same owner can resume unstarted work.
            if !signal.is_cancelled() {
                timer_update = live.as_ref().filter(|(epoch, _)| *epoch == ticket.page_key.document)
                    .and_then(|(_, doc)| doc.scripting.as_ref())
                    .and_then(|page| {
                        if committed_event {
                            Some(page.next_queued_timer_deadline())
                        } else {
                            page.interrupted_task_deadline().map(Some)
                        }
                    });
            }
        }
        stops.rest();
        // A turn without a frame can change the history too.
        if let (Some(window), Some(history)) = (&window, &history) { history.tell(window); }
        match &completion {
            Completion::Resource(ResourceResult::Stylesheet { .. } | ResourceResult::Images { .. } | ResourceResult::Outside(_)) =>
                own.awaits_frame = Some(ticket.sequence),
            // The window repeats a paint that a navigation has cut off.
            Completion::Presented { projected } if (*projected || presentation_error.is_some())
                && own.awaits_frame.is_some_and(|result| result <= own.taken) =>
                own.awaits_frame = None,
            _ => {}
        }
        if let Some(next) = timer_update { own.due = next.map(|due| (ticket.page_key, due)); }
        // What the scripts want goes right after the result of the turn.
        own.unsent |= may_ask;
        let batch = own.offer(&mut live, ticket.page_key, &stops, history.as_ref());
        let startup_task_pending = !signal.is_cancelled() && startup_waits(&live, ticket.page_key);
        #[cfg(test)]
        let completion = if crate::loader::page_process::lines::to_window().is_none() { completion.across(side) } else { completion };
        if completed.send(Event { ticket, completion, presentation_error, startup_task_pending,
            requests_wait: own.tell() || batch.is_some(), #[cfg(test)] timer_update,
            #[cfg(test)] sent: std::time::Instant::now() }).is_err() { break }
        wake();
        if let Some(batch) = batch {
            if completed.send(own.batch(batch, ticket.page_key, &live, &stops, side)).is_err() { break }
            wake();
        }
    }
    if let Some(request) = closing.or_else(|| close_requested.try_recv().ok()) {
        if let Some((_, mut doc)) = live.take().filter(|(epoch, _)| *epoch == request.document) {
            #[cfg(test)]
            if window.is_some() && doc.document.title == "never answers" { loop { thread::park(); } }
            if let Some(page) = &mut doc.scripting {
                // Close consumes the old command generation. Its terminal
                // job runs once on the owning thread with fresh bounded
                // work and without an App to collect requests or paint.
                page.retire_closed_document(&mut doc.document, &mut doc.forms);
            }
        }
        drop(history);
        drop(request);
    }
}

type Bind = Box<dyn FnMut(PageStartup<'static>, &mut Page, &Document, PageKey) -> Result<(), String>>;
type Draw<P> = Box<dyn FnMut(&mut PageDocument, &ExecutionInterrupt, PageKey) -> Result<PageView<P>, String>>;

/// What a page thread does first: it waits for the history of its tab, and
/// gives it back at its end.
fn with_history<P: Crosses + Send + 'static>(
    incoming: Receiver<Stack>, give_back: impl FnOnce(Stack) + Send + 'static, mail: PageEnd,
    mut present: impl FnMut(&mut PageDocument, &ExecutionInterrupt) -> Result<P, String> + Send + 'static,
) -> impl FnOnce() -> Option<(Bind, Draw<P>, Option<WorkerHistory>)> + Send + 'static {
    move || {
        // Only the new worker receives here. The constructor retains the
        // original authority until spawn has succeeded.
        let stack = incoming.recv().ok()?;
        let shared = Shared::from_stack_with_return(stack, give_back);
        let page_history = shared.clone();
        let mail = PageMail::new(mail);
        let history = WorkerHistory::new(shared);
        let traversal_history = history.clone();
        Some((
            Box::new(move |context: PageStartup<'static>, page: &mut Page, doc: &Document, page_key: PageKey| {
                if context.document_epoch() != page_key.document {
                    return Err("Startup context belongs to another document.".into());
                }
                if !page_history.borrow().current().is_some_and(|entry| entry.document == page_key.document) {
                    return Err("Page history has no committed entry for this document.".into());
                }
                context.bind(page, doc, &page_history);
                page.attach_session_broadcast(mail.document());
                Ok(())
            }),
            Box::new(move |doc: &mut PageDocument, signal: &ExecutionInterrupt, page_key: PageKey| {
                let page = present(doc, signal)?;
                let history = history.presentation(page_key);
                if history.is_some() {
                    // This owner has projected the committed stack. Leaving
                    // the inline host-change flag set invents a due Timer
                    // forever even when the document has no timer tasks.
                    if let Some(realm) = &mut doc.scripting { realm.take_history_change(); }
                }
                let base = doc.scripting.as_ref().and_then(Page::document_base);
                Ok(PageView { page, base, history })
            }),
            Some(traversal_history),
        ))
    }
}

struct Envelope<C> {
    ticket: Ticket,
    command: Command<C>,
    /// The last command whose result the window had taken by then.
    taken: u64,
}

/// What reaches the page thread.
enum Incoming<C> {
    Command(Envelope<C>),
    /// The page may do more than before, or has mail.
    Look,
}

/// What the page thread does next.
enum Order<C> {
    Sent(Command<C>),
    /// A task of the document is due.
    Turn { start: bool },
    /// The window takes requests again.
    Offer,
}

/// The next command that has already arrived. A look needs no answer here: the
/// page looks at everything before it rests.
fn next_command<C>(incoming: &Receiver<Incoming<C>>) -> Option<Envelope<C>> {
    loop {
        match incoming.try_recv() {
            Ok(Incoming::Command(command)) => return Some(command),
            Ok(Incoming::Look) => {}
            Err(_) => return None,
        }
    }
}

type Live = Option<(u64, PageDocument)>;

fn realm(live: &Live, page_key: PageKey) -> Option<&Page> {
    live.as_ref().filter(|(epoch, _)| *epoch == page_key.document)?.1.scripting.as_ref()
}

fn startup_waits(live: &Live, page_key: PageKey) -> bool {
    realm(live, page_key).is_some_and(Page::native_startup_task_pending)
}

fn own_turn(live: &mut Live, page_key: PageKey, signal: &ExecutionInterrupt, start: bool) -> Result<Completion, String> {
    if signal.is_cancelled() { return Ok(Completion::Retired); }
    let (_, doc) = live.as_mut().filter(|(epoch, _)| *epoch == page_key.document).ok_or("The page did not finish installing.")?;
    Ok(Completion::Timer(if start { doc.turn().poll_native_startup() } else { doc.turn().poll_timer() }))
}

/// The time of a page thread: which task is due, and what the window lets it
/// do without a command.
#[derive(Default)]
struct OwnWork {
    /// The document that the last command was for.
    page_key: Option<PageKey>,
    last_command: u64,
    /// The last result that the window had when it sent this command.
    taken: u64,
    /// The command that has changed what only the window can lay out: it keeps
    /// the style sheets and the pictures. No task comes before a frame with
    /// them, or a script would measure the old layout.
    awaits_frame: Option<u64>,
    /// The next task that the last turn of a document has found.
    due: Option<(PageKey, Instant)>,
    /// The last thing was a turn of the page, so a command goes first.
    yields: bool,
    turns: u64,
    batches: u64,
    /// Turns and batches together.
    sent: u64,
    /// Scripts may want something that has not been looked for.
    unsent: bool,
    /// The window has heard that more may follow.
    told: bool,
    /// Whether the window has to answer a batch before the next turn, which
    /// must not run ahead of a navigation or a move in the history.
    asked: bool,
}

impl OwnWork {
    /// Waits for the next thing to do. There is none when the window has gone.
    fn next<C>(
        &mut self, pending: &mut Option<Envelope<C>>, incoming: &Receiver<Incoming<C>>, stops: &Stops, live: &Live,
    ) -> Option<(Ticket, Order<C>)> {
        if let Some(command) = pending.take() { return Some(self.command(command)); }
        loop {
            let turn = self.turn(stops, live);
            let ready = turn.filter(|(_, _, due)| *due <= Instant::now()).map(|(page_key, start, _)| (page_key, start));
            if let Some((page_key, start)) = ready.filter(|_| !self.yields) { return Some(self.begin(page_key, start)); }
            match incoming.try_recv() {
                Ok(Incoming::Command(command)) => return Some(self.command(command)),
                Ok(Incoming::Look) => continue,
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {}
            }
            if let Some(page_key) = self.page_key.filter(|page_key| self.unsent && self.may_offer(*page_key, stops)) {
                return Some((Ticket { page_key, sequence: OWN }, Order::Offer));
            }
            if let Some((page_key, start)) = ready { return Some(self.begin(page_key, start)); }
            let arrived = match turn {
                Some((_, _, due)) => incoming.recv_timeout(due.saturating_duration_since(Instant::now())),
                None => incoming.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match arrived {
                Ok(Incoming::Command(command)) => return Some(self.command(command)),
                Ok(Incoming::Look) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn command<C>(&mut self, Envelope { ticket, command, taken }: Envelope<C>) -> (Ticket, Order<C>) {
        self.taken = taken;
        if self.page_key.is_none_or(|old| old.document != ticket.page_key.document) { self.awaits_frame = None; }
        if self.page_key != Some(ticket.page_key) {
            self.page_key = Some(ticket.page_key);
            self.asked = false;
        }
        self.last_command = ticket.sequence;
        self.yields = false;
        (ticket, Order::Sent(command))
    }

    fn begin<C>(&mut self, page_key: PageKey, start: bool) -> (Ticket, Order<C>) {
        self.turns += 1;
        self.yields = true;
        (self.ticket(page_key), Order::Turn { start })
    }

    /// Whether the window still allows a turn that was chosen before.
    fn may_begin(page_key: PageKey, start: bool, stops: &Stops) -> bool {
        let leave = stops.leave();
        leave.generation == page_key.generation && leave.turns >= if start { Turns::Start } else { Turns::All }
    }

    /// The turn that was chosen last does not begin.
    fn take_back(&mut self) {
        self.turns -= 1;
        self.sent -= 1;
    }

    fn ticket(&mut self, page_key: PageKey) -> Ticket {
        self.sent += 1;
        Ticket { page_key, sequence: OWN | self.sent }
    }

    /// The next turn that the window allows, whether it belongs to the start of
    /// the document, and its time.
    fn turn(&self, stops: &Stops, live: &Live) -> Option<(PageKey, bool, Instant)> {
        let page_key = self.page_key?;
        if self.awaits_frame.is_some() { return None; }
        let leave = stops.leave();
        if leave.generation != page_key.generation || leave.turns == Turns::None || self.turns >= leave.last_turn
            || self.asked && self.batches >= leave.last_batch || stops.document_stopped(page_key.generation) { return None; }
        let page = realm(live, page_key)?;
        let start = page.native_startup_task_pending();
        if !start && leave.turns != Turns::All { return None; }
        let due = self.due.filter(|(of, _)| *of == page_key).map(|(_, due)| due);
        let due = due.into_iter().chain(page.mail_deadline()).min()?;
        Some((page_key, start, due))
    }

    fn may_offer(&self, page_key: PageKey, stops: &Stops) -> bool {
        let leave = stops.leave();
        leave.generation == page_key.generation && self.batches < leave.last_batch && !stops.document_stopped(page_key.generation)
    }

    /// Takes from the scripts what they want, if the window can take it.
    /// Otherwise it stays with the document, which may have to give it up.
    fn offer(&mut self, live: &mut Live, page_key: PageKey, stops: &Stops, history: Option<&WorkerHistory>) -> Option<Completion> {
        if !self.unsent || !self.may_offer(page_key, stops) { return None; }
        let page = live.as_mut().filter(|(epoch, _)| *epoch == page_key.document).and_then(|(_, doc)| doc.scripting.as_mut());
        // Scripts that could not start want nothing, which the window has to
        // hear as well.
        let requests = page.map(Page::take_worker_browser_requests).unwrap_or_default();
        #[cfg(test)]
        let requests = match live.as_ref().map(|(_, doc)| doc.document.title.as_str()) {
            Some("asks as another site") => crate::app::native_page::process_tests::as_another_site(requests),
            Some("refers to another site") => crate::app::native_page::process_tests::refers_to_another_site(requests),
            Some("refers to itself") => crate::app::native_page::process_tests::refers_to_itself(requests),
            Some("asks without its policies") => crate::app::native_page::process_tests::without_policies(requests),
            Some("posts without a policy") => crate::app::native_page::process_tests::without_a_form_policy(requests),
            Some("asks as a sandbox") => crate::app::native_page::process_tests::as_a_sandbox(requests),
            Some("asks as a local page") => crate::app::native_page::process_tests::as_a_local_page(requests),
            _ => requests,
        };
        let empty = requests.is_empty();
        let more = requests.more();
        self.unsent = more;
        // An empty batch only tells that nothing follows after all.
        if empty && !more && !std::mem::take(&mut self.told) { return None; }
        self.told = more;
        self.batches += 1;
        self.asked = requests.moves_the_page();
        // Author navigation can follow a synchronous history mutation even
        // when the viewport cannot publish a new frame.
        let committed = history.filter(|_| requests.navigation.is_some() || requests.fragment.is_some())
            .and_then(|owner| owner.presentation(page_key));
        Some(Completion::Requests(requests, committed))
    }

    /// Whether more may follow. The window waits for it from now on, so it
    /// also has to hear when there is nothing after all.
    fn tell(&mut self) -> bool {
        self.told |= self.unsent;
        self.told
    }

    #[cfg_attr(not(test), allow(unused_variables))]
    fn batch(&mut self, completion: Completion, page_key: PageKey, live: &Live, stops: &Stops, side: Side) -> Event {
        #[cfg(test)]
        let completion = if crate::loader::page_process::lines::to_window().is_none() { completion.across(side) } else { completion };
        Event {
            ticket: self.ticket(page_key), completion, presentation_error: None,
            startup_task_pending: !stops.document_stopped(page_key.generation) && startup_waits(live, page_key),
            requests_wait: self.tell(),
            #[cfg(test)] timer_update: None,
            #[cfg(test)] sent: std::time::Instant::now(),
        }
    }
}

struct CloseDocument {
    document: u64,
    // Its disconnect acknowledges that the terminal job and document drop ended.
    _done: Box<dyn Send>,
}

/// A generation of a document as the window knows it.
struct Owner { page_key: PageKey, stopped: Cell<bool> }

/// A repaint of a stopped page, which has a stop of its own.
struct StoppedPaint { ticket: Ticket, stopped: Cell<bool> }

/// Names one permission to fill in a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FillNumber(u64);
crate::wire::wire!(struct FillNumber(number));

/// The permission as the window has it. The page can use it while this lives.
pub(crate) struct FillPermission { stops: StopSender, number: FillNumber }

impl Drop for FillPermission {
    fn drop(&mut self) { self.stops.send(Stop::Fills(self.number.0)); }
}

pub(crate) struct PageWorker<C, P> {
    #[cfg(test)]
    recent: [(u64, &'static str); 12],
    stops: StopSender,
    transfers: Arc<Transfers>,
    /// The last repaint that this window has left out.
    skipped_paints: Cell<u64>,
    stopped_paint: Option<StoppedPaint>,
    tab: TabId,
    #[cfg(test)]
    side: Side,
    pool: Rc<Pool>,
    commands: To<Incoming<C>>,
    events: Receiver<Event>,
    /// A result that has arrived and that nobody has taken.
    next: RefCell<Option<Event>>,
    close: To<CloseDocument>,
    frames: Inbox<Presentation<P>>,
    capacity: usize,
    outstanding: usize,
    /// What the page may do itself, as the window has told it last.
    leave: Cell<Leave>,
    /// The turns and the batches of the page whose results have been taken.
    own_turns: u64,
    batches: u64,
    /// The last command whose result has been taken.
    taken: u64,
    // One validated resume may own the next generation while all transport
    // credits still belong to cancelled work. Payloads remain in the input FIFO.
    deferred_resume: Option<Envelope<C>>,
    pending_install: Option<Ticket>,
    prior_document: Option<Owner>,
    starting_admitted: Option<PageKey>,
    sequence: u64,
    initial_generation: Option<u64>,
    active: Option<Owner>,
}

impl<C, P> PageWorker<C, P> {
    pub(super) fn retire_on_close(self, document: u64) -> Option<Receiver<()>> {
        let owns_document = self.active_page_key().is_some_and(|page_key| page_key.document == document)
            || self.prior_document.as_ref().is_some_and(|prior| prior.page_key.document == document);
        if !owns_document {
            return None;
        }
        let (done, completion) = mpsc::sync_channel(1);
        // Signal the exact committed document outside the ordinary work
        // credits. Consuming this sender prevents further commands and wakes
        // an idle receiver so it can run the terminal job on that document.
        self.close.send(CloseDocument { document, _done: Box::new(done) }).ok()?;
        if let Some(prior) = &self.prior_document { self.stop_owner(prior); }
        Some(completion)
    }
    pub(super) fn reserve_initial_generation(&mut self) -> Result<(), Refusal> {
        if self.active.is_some() || self.sequence != 0 || self.initial_generation.is_some() {
            return Err(Refusal::AlreadyRunning);
        }
        self.initial_generation = Some(self.pool.next_generation()?);
        Ok(())
    }
    #[cfg(test)]
    fn trace_operation(&mut self, ticket: Ticket, op: &'static str) {
        self.recent.rotate_left(1);
        self.recent[11] = (ticket.sequence, op);
    }

    #[cfg(test)]
    pub(crate) fn test_busy_state(&self) -> String {
        format!("outstanding={}, seq={}, executing={}, deferred={:?}, install={:?}, starting={:?}, prior={}, recent={:?}",
            self.outstanding, self.sequence, self.stops.page().running(),
            self.deferred_resume.as_ref().map(|e| e.ticket.sequence), self.pending_install.map(|t|t.sequence),
            self.starting_admitted.map(|o|o.generation), self.prior_document.is_some(), self.recent)
    }
    /// Interrupt the running callback/layout only. A later turn still owns
    /// the same VM, pending browser operations, timers and session history.
    fn stop_running_turn(&self) { self.stops.send(Stop::Running(self.sequence)); }

    /// The same, and whether a turn ran that nothing had stopped.
    #[cfg(test)]
    pub(super) fn interrupt_turn(&self) -> bool {
        let runs = self.stops.page().runs_on();
        self.stop_running_turn();
        runs
    }
    /// Queue order and credits are unchanged. The caller schedules a fresh
    /// presentation if the requested replacement does not commit.
    pub(super) fn interrupt_for_navigation(&self) -> bool {
        // The window does not hear when the page starts a turn of its own.
        let own_turn = self.leave.get().turns != Turns::None;
        let through = self.sequence;
        let previous = self.skipped_paints.replace(through);
        self.stops.send(Stop::Paints(through));
        // First, so that no turn begins behind the stop.
        self.withdraw_leave();
        self.stop_running_turn();
        own_turn || self.busy() && previous < through
    }
    pub(crate) fn busy(&self) -> bool { self.busy_besides(0) }
    /// Whether it has more to do than a number of commands that nothing waits for.
    pub(super) fn busy_besides(&self, idle: usize) -> bool { self.outstanding > idle || self.deferred_resume.is_some() }
    pub(super) fn result_waits(&self) -> bool {
        let mut next = self.next.borrow_mut();
        if next.is_none() { *next = self.events.try_recv().ok(); }
        next.is_some()
    }
    pub(super) fn outstanding(&self) -> usize { self.outstanding }
    pub(crate) fn active_page_key(&self) -> Option<PageKey> {
        self.active.as_ref().map(|owner| owner.page_key)
    }

    pub(crate) fn stop(&self, page_key: PageKey) -> bool {
        if let Some(owner) = self.active.as_ref().filter(|owner| owner.page_key == page_key) {
            self.stop_owner(owner);
            self.stop_paint();
            return true;
        }
        false
    }

    fn stop_owner(&self, owner: &Owner) {
        if !owner.stopped.replace(true) { self.stops.send(Stop::Document(owner.page_key.generation)); }
    }

    /// The number of the view that the window shows from now on. No other page
    /// thread gets it, so a late end of an old view reaches no newer one.
    pub(super) fn show_view(&self) -> Option<ShownView> { count(&self.pool.view).map(ShownView) }

    /// The window has left this view and all before it.
    pub(super) fn leave_view(&self, view: ShownView) { self.stops.send(Stop::Views(view.0)); }

    pub(crate) fn number_fill(&self) -> Option<FillNumber> { count(&self.pool.fill).map(FillNumber) }

    /// Has to be kept while the user still wants this password to be filled in.
    pub(crate) fn allow_fill(&self, number: FillNumber) -> FillPermission {
        FillPermission { stops: self.stops.clone(), number }
    }

    fn stop_paint(&self) {
        if let Some(paint) = &self.stopped_paint {
            if !paint.stopped.replace(true) { self.stops.send(Stop::Command(paint.ticket.sequence)); }
        }
    }

    pub(super) fn transfers(&self) -> Arc<Transfers> { self.transfers.clone() }

    /// Ends one command, before or while it runs. The result still comes.
    pub(super) fn withdraw(&self, ticket: Ticket) {
        let known = |owner: &Option<Owner>| owner.as_ref().is_some_and(|owner| owner.page_key == ticket.page_key);
        if ticket.sequence <= self.sequence && (known(&self.active) || known(&self.prior_document)) {
            self.stops.send(Stop::Command(ticket.sequence));
        }
    }

    pub(crate) fn try_submit(&mut self, command: Command<C>) -> Result<Ticket, (Refusal, Command<C>)> where C: Crosses {
        let stopped_paint = matches!(command, Command::PaintStopped(_));
        let admitting = matches!(&command, Command::AdmitNavigation { .. });
        let starting = matches!(&command, Command::StartAdmitted { .. });
        // The install receipt tells the App whether parser readiness work
        // still needs a turn before admission of the initial fragment.
        if self.pending_install.is_some() && matches!(&command, Command::InitialFragment(..)) {
            return Err((Refusal::Busy, command));
        }
        if let Some(page_key) = self.starting_admitted {
            if self.pending_install.is_some() || !matches!(&command, Command::StartAdmitted { page_key: next, .. } if *next == page_key) {
                return Err((Refusal::Busy, command));
            }
        } else if starting { return Err((Refusal::Stale, command)); }
        let navigation = admitting || matches!(&command, Command::InstallNavigation(_));
        let installed = navigation || matches!(&command, Command::Install { .. });
        let resume = matches!(&command, Command::Resume(_) | Command::ResumeForNavigation(_) | Command::ResumeCommitted(_));
        let replacing = installed || resume;
        let document = match &command {
            Command::AdmitNavigation { pending, document_epoch, .. } => {
                if self.active_page_key() != Some(pending.page_key) || *document_epoch <= pending.page_key.document {
                    return Err((Refusal::Stale, command));
                }
                if self.pending_install.is_some() { return Err((Refusal::Busy, command)); }
                *document_epoch
            }
            Command::StartAdmitted { page_key, .. } => page_key.document,
            #[cfg(test)]
            Command::ObserveDocument(page_key, _) => {
                if self.active_page_key() != Some(*page_key) { return Err((Refusal::Stale, command)); }
                page_key.document
            }
            Command::InstallNavigation(next) => {
                if self.active_page_key() != Some(next.pending.page_key) || next.epoch <= next.pending.page_key.document {
                    return Err((Refusal::Stale, command));
                }
                if self.pending_install.is_some() { return Err((Refusal::Busy, command)); }
                next.epoch
            }
            Command::Install { document_epoch, .. } => {
                if self.active_page_key().is_some_and(|page_key| *document_epoch <= page_key.document) {
                    return Err((Refusal::Stale, command));
                }
                // A parsed document can be large. Admit only one pending installation per tab.
                if self.pending_install.is_some() { return Err((Refusal::Busy, command)) }
                *document_epoch
            }
            Command::FinishLoading(page_key) | Command::Visibility(page_key, _)
            | Command::Present(page_key) | Command::PaintStopped(page_key) | Command::Animate(page_key, _) | Command::BeforeUnload(page_key)
            | Command::ValidateBeforeUnloadHistory(page_key, _)
            | Command::NetworkResult(page_key, _) | Command::FetchBodyReadResult(page_key, _)
            | Command::DynamicScript { page_key, .. } | Command::SelectHistory(page_key, _)
            | Command::Background(Ticket { page_key, .. }, _) | Command::Resource(page_key, _) | Command::Media(page_key, _)
            | Command::ScriptHistory(page_key, _, _) | Command::TraverseSameDocument(page_key, _, _)
            | Command::Fragment(page_key, ..) | Command::InitialFragment(page_key, ..) | Command::FocusFragment(page_key, ..)
            | Command::BeginNavigation(page_key, _, _) | Command::CancelNavigation(PendingNavigation { page_key, .. })
            | Command::Keyboard(page_key, _) | Command::Inspector(page_key, _) | Command::NativeInput(page_key, _) | Command::PasswordFill(page_key, _, _)
            | Command::Resume(page_key) | Command::ResumeForNavigation(page_key) | Command::ResumeCommitted(page_key) => {
                if replacing && self.prior_document.is_some() {
                    return Err((Refusal::Busy, command));
                }
                let Some(owner) = self.active.as_ref().filter(|owner| owner.page_key == *page_key) else {
                    return Err((Refusal::Stale, command));
                };
                let stopped = owner.stopped.get();
                if (replacing || stopped_paint) && !stopped { return Err((Refusal::AlreadyRunning, command)) }
                if !replacing && !stopped_paint && stopped { return Err((Refusal::Stopped, command)) }
                page_key.document
            }
        };
        // Only a fresh resume of the stopped owner may replace an unsent,
        // subsequently stopped resume. Nothing can overtake a live reservation.
        if self.deferred_resume.as_ref().is_some_and(|prior| !resume || !self.active.as_ref()
            .is_some_and(|owner| owner.page_key == prior.ticket.page_key && owner.stopped.get()))
        {
            return Err((Refusal::Busy, command));
        }
        let defer = self.outstanding == self.capacity || self.deferred_resume.is_some();
        if defer && (!resume || self.pending_install.is_some()) { return Err((Refusal::Busy, command)) }
        let Some(sequence) = self.sequence.checked_add(1) else { return Err((Refusal::Exhausted, command)) };
        let page_key = if replacing {
            let generation = match self.initial_generation.take().map_or_else(|| self.pool.next_generation(), Ok) {
                Ok(id) => id, Err(reason) => return Err((reason, command)),
            };
            PageKey { tab: self.tab, document, generation }
        } else {
            self.active_page_key().expect("Checked active page")
        };
        let ticket = Ticket { page_key, sequence };
        #[cfg(test)]
        let command = if self.commands.is_here() { command.across(self.side) } else { command };
        #[cfg(test)]
        let label = command.trace_label();
        if defer {
            #[cfg(test)]
            self.trace_operation(ticket, label);
            self.deferred_resume = Some(Envelope { ticket, command, taken: self.taken });
            self.stop_paint();
            self.stopped_paint = None;
            // Resume's source was already stopped and its generation
            // validated. Subsequent fresh input can now use its real successor.
            self.active = Some(Owner { page_key, stopped: Cell::new(false) });
            self.sequence = sequence;
            return Ok(ticket);
        }
        match self.commands.send(Incoming::Command(Envelope { ticket, command, taken: self.taken })) {
            Ok(()) => {
                #[cfg(test)]
                self.trace_operation(ticket, label);
                if replacing || stopped_paint {
                    self.stop_paint();
                    self.stopped_paint = None;
                }
                if stopped_paint {
                    self.stopped_paint = Some(StoppedPaint { ticket, stopped: Cell::new(false) });
                }
                if replacing {
                    if let Some(previous) = self.active.replace(Owner { page_key, stopped: Cell::new(false) }) {
                        self.stop_owner(&previous);
                        if installed { self.prior_document = Some(previous); }
                    }
                }
                if installed || starting { self.pending_install = Some(ticket) }
                if admitting { self.starting_admitted = Some(page_key); }
                if starting { self.starting_admitted = None; }
                self.sequence = sequence;
                self.outstanding += 1;
                Ok(ticket)
            }
            Err(SendError(Incoming::Command(message))) => Err((Refusal::Closed, message.command)),
            Err(SendError(Incoming::Look)) => unreachable!("only a command was sent"),
        }
    }

    /// Lets the page run its own turns, and send one batch of requests to the
    /// browser if the window can work on it. Holds both back otherwise. A page
    /// that loads waits for the answer of the window after each turn: the
    /// window says for one frame whether its fonts and pictures are there.
    pub(super) fn give_leave(&self, page_key: PageKey, turns: Turns, requests: bool, loaded: bool) {
        let old = self.leave.get();
        // A page that has enough left hears nothing.
        let last_turn = if !loaded { self.own_turns + 1 }
            else if old.last_turn > self.own_turns + OWN_TURNS / 2 { old.last_turn } else { self.own_turns + OWN_TURNS };
        self.change_leave(Leave { generation: page_key.generation, turns, last_turn, last_batch: self.batches + u64::from(requests) });
    }

    /// The page starts nothing itself before the window gives leave again.
    pub(super) fn withdraw_leave(&self) {
        let old = self.leave.get();
        self.change_leave(Leave { turns: Turns::None, last_batch: self.batches, ..old });
    }

    /// The page runs none of its own timers before the window gives leave.
    pub(super) fn hold_timers(&self) {
        let old = self.leave.get();
        self.change_leave(Leave { turns: old.turns.min(Turns::Start), ..old });
    }

    fn change_leave(&self, new: Leave) {
        let old = self.leave.replace(new);
        if old == new { return; }
        self.stops.send(Stop::Leave(new));
        if new.generation != old.generation || new.turns > old.turns || new.last_turn > old.last_turn || new.last_batch > old.last_batch { self.look(); }
    }

    /// Wakes the page thread, so that it looks for work.
    pub(super) fn look(&self) { let _ = self.commands.send(Incoming::Look); }

    /// The page may start one turn and nothing after it.
    #[cfg(test)]
    pub(crate) fn allow_turn(&self, page_key: PageKey, turns: Turns) {
        self.change_leave(Leave { generation: page_key.generation, turns, last_turn: self.own_turns + 1, last_batch: self.leave.get().last_batch });
    }

    /// The page may send one batch of requests.
    #[cfg(test)]
    pub(crate) fn allow_batch(&self, page_key: PageKey) {
        self.change_leave(Leave { generation: page_key.generation, last_batch: self.batches + 1, ..self.leave.get() });
    }

    pub(crate) fn try_event(&mut self) -> Result<Option<Event>, TryRecvError> {
        loop {
            if self.outstanding < self.capacity {
                if let Some(resume) = self.deferred_resume.take() {
                    if self.commands.send(Incoming::Command(resume)).is_err() { return Err(TryRecvError::Disconnected); }
                    self.outstanding += 1;
                }
            }
            let mut event = match self.next.take().map_or_else(|| self.events.try_recv(), Ok) {
                Ok(event) => event,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(error) => return Err(error),
            };
            match &event.completion {
                _ if !event.ticket.own() => {
                    self.outstanding -= 1;
                    self.taken = event.ticket.sequence;
                }
                Completion::Requests(..) => self.batches += 1,
                _ => self.own_turns += 1,
            }
            #[cfg(test)]
            TEST_WAITS.with_borrow_mut(|waits| if let Some(waits) = waits { waits.push(event.sent.elapsed()) });
            #[cfg(test)]
            self.trace_operation(event.ticket, event.completion.trace_label());
            if self.pending_install == Some(event.ticket) {
                self.pending_install = None;
                let prior = self.prior_document.take();
                if matches!(event.completion, Completion::NavigationRejected(_))
                    && self.active_page_key() == Some(event.ticket.page_key) {
                    self.starting_admitted = None;
                    self.active = prior;
                    return Ok(Some(event));
                }
            }
            if let Some(owner) = self.active.as_ref().filter(|owner| owner.page_key == event.ticket.page_key) {
                if owner.stopped.get() && !matches!(&event.completion, Completion::NavigationAdmitted(_)) {
                    // An explicit redraw has its own cancellation token. Keep
                    // its result (including rendering errors), never its jobs.
                    if !self.paints_while_stopped(event.ticket) {
                        event.completion = Completion::Retired;
                        event.presentation_error = None;
                    }
                    #[cfg(test)]
                    { event.timer_update = None; }
                    event.startup_task_pending = false;
                    event.requests_wait = false;
                }
                return Ok(Some(event));
            }
        }
    }

    pub(crate) fn take_presentation(&self) -> Option<Presentation<P>> {
        let owner = self.active.as_ref()?;
        self.frames.take()
            .filter(|view| view.ticket.page_key == owner.page_key
                && (!owner.stopped.get() || self.paints_while_stopped(view.ticket)))
    }

    fn paints_while_stopped(&self, ticket: Ticket) -> bool {
        self.stopped_paint.as_ref().is_some_and(|paint| paint.ticket == ticket && !paint.stopped.get())
    }
}

impl<C, P> Drop for PageWorker<C, P> {
    fn drop(&mut self) {
        self.stop_paint();
        if let Some(owner) = &self.active { self.stop_owner(owner); }
    }
}

fn commit_history_location(
    doc: &mut PageDocument, history: &WorkerHistory, page_key: PageKey, mut target: TraversalTarget,
    controls: TraversalView, changed: bool, fragment_navigation: bool, signal: &ExecutionInterrupt,
) -> HistoryCommit {
    if let Some(page) = &mut doc.scripting {
        page.commit_same_document_location(
            &mut doc.document, &mut doc.forms, &target.location, changed,
        );
        if !fragment_navigation {
            target.restored_scroll = history.scroll_after_popstate(&target);
            if let Some(scroll) = target.restored_scroll { page.set_geometry_scroll(scroll); }
        }
    }
    // The Tab key goes on from the target. A fragment without one leaves it.
    if !fragment_navigation { doc.document.fragment_focus_start.set(None); }
    let fragment = target.location.fragment.as_deref();
    let fragment_target = if fragment_navigation {
        reveal_fragment(doc, fragment, signal).map(Some)
    } else if changed {
        // Traversal uses its persisted scroll policy. Refresh selector state
        // without re-running the scroll or ancestor-revealing operation.
        doc.turn().select_fragment_target(fragment, || check_fragment_interest(signal)).map(|_| None)
    } else {
        Ok(None)
    };
    // A handler can mutate the active entry before App sees this completion,
    // even when the separate viewport projection fails.
    let updated = history.presentation(page_key)
        .filter(|view| view.controls.revision() > controls.revision());
    HistoryCommit { target, controls, updated, fragment_target, moved: false }
}

fn reveal_fragment(doc: &mut PageDocument, fragment: Option<&str>, signal: &ExecutionInterrupt) -> Result<IndicatedPart, String> {
    doc.turn().reveal_fragment(fragment, || check_fragment_interest(signal)).map(|(part, _)| part)
}

fn check_fragment_interest(signal: &ExecutionInterrupt) -> Result<(), String> {
    if signal.is_cancelled() { Err("Document fragment targeting cancelled.".into()) } else { Ok(()) }
}

fn retire_replaced_document(
    (_, doc): &mut (u64, PageDocument),
    mode: crate::session_history::ScrollRestoration,
) -> crate::session_history::ScrollRestoration {
    doc.scripting.as_mut().map_or(mode, |page| {
        // This terminal turn addresses the outgoing realm after its ordinary
        // generation has been retired. It never collects its browser effects.
        page.begin_document_retirement(&mut doc.document, &mut doc.forms, mode)
    })
}

fn run<C>(
    side: Side,
    live: &mut Option<(u64, PageDocument)>,
    admitted: &mut Option<(PageKey, Option<u64>)>,
    ticket: Ticket,
    signal: &ExecutionInterrupt,
    // Whether the window still wants this one command.
    wanted: &ExecutionInterrupt,
    command: Command<C>,
    configure: &mut impl FnMut(C, &mut Page, &Document, PageKey) -> Result<(), String>,
    history: Option<&WorkerHistory>,
    input_state: &mut InputState,
    stops: &Stops,
) -> Result<Completion, String> {
    let page_key = ticket.page_key;
    let (command, retag, history_committed) = match command {
        Command::AdmitNavigation { pending, location, request, redirected, prior_scroll, .. } => {
            if signal.is_cancelled() || !live.as_ref().is_some_and(|(epoch, _)| *epoch == pending.page_key.document) {
                return Ok(Completion::NavigationRejected("The source document retired before navigation admission.".into()));
            }
            let Some(history) = history else { return Ok(Completion::NavigationRejected("This tab has no worker-owned session history.".into())); };
            let committed = match history.commit(pending, page_key, &location, &request, redirected, prior_scroll, |mode| {
                retire_replaced_document(live.as_mut().unwrap(), mode)
            }) {
                Ok(committed) => committed,
                Err(error) => return Ok(Completion::NavigationRejected(error)),
            };
            *live = None;
            *admitted = Some((page_key, committed.previous_document));
            return Ok(Completion::NavigationAdmitted(committed.reload_mode));
        }
        Command::StartAdmitted { page_key: expected, document, sources, policy, context } => {
            if !admitted.as_ref().is_some_and(|(identity, _)| *identity == expected && expected == page_key) {
                return Err("The startup belongs to another admitted navigation.".into());
            }
            let (_, previous) = admitted.take().expect("checked admitted page");
            (Command::Install { document_epoch: page_key.document, document, sources, policy, context }, previous, true)
        }
        Command::InstallNavigation(next) => {
            if signal.is_cancelled() || !live.as_ref().is_some_and(|(epoch, _)| *epoch == next.pending.page_key.document) {
                return Ok(Completion::NavigationRejected("The source document retired before navigation commit.".into()));
            }
            let Some(history) = history else {
                return Ok(Completion::NavigationRejected("This tab has no worker-owned session history.".into()));
            };
            let committed = match history.commit(next.pending, page_key, &next.location, &next.request, next.redirected, next.prior_scroll, |mode| {
                retire_replaced_document(live.as_mut().unwrap(), mode)
            }) {
                Ok(committed) => committed,
                Err(error) => return Ok(Completion::NavigationRejected(error)),
            };
            (Command::Install { document_epoch: next.epoch, document: next.document, sources: next.sources,
                policy: next.policy, context: next.context }, committed.previous_document, true)
        }
        command => (command, None, false),
    };
    if signal.is_cancelled() && !history_committed && !matches!(&command, Command::Install { .. }) { return Ok(Completion::Retired) }
    if let Command::Install { document, sources, policy, context, .. } = command {
        if history.is_some() && live.is_some() && !history_committed {
            return Ok(Completion::NavigationRejected("Replacing this document requires its pending navigation.".into()));
        }
        *live = None;
        let mut next = PageDocument::new(*document.open(side)?);
        let scripting = if next.document.scripting_enabled { next.start_scripting() } else { None };
        let outcome = if let Some(mut page) = scripting {
            page.set_execution_interrupt(signal.clone());
            configure(context, &mut page, &next.document, page_key)?;
            if signal.is_cancelled() {
                next.scripting = Some(page);
                None
            } else {
                Some(next.turn().start_native_page(page, &sources, &policy))
            }
        } else {
            next.autofocus = policy.check_script_sandbox().is_ok();
            None
        };
        *live = Some((page_key.document, next));
        if let (Some(previous), Some(history)) = (retag, history) { history.finish(previous, page_key.document)?; }
        if signal.is_cancelled() { return Ok(Completion::Retired); }
        return Ok(Completion::Installed(outcome));
    }
    let (_, doc) = live.as_mut().filter(|(epoch, _)| *epoch == page_key.document)
        .ok_or("The page did not finish installing.")?;
    match command {
        Command::Resume(_) | Command::ResumeForNavigation(_) | Command::ResumeCommitted(_) => {
            if let Some(page) = &mut doc.scripting {
                if !matches!(command, Command::ResumeCommitted(_)) {
                    page.clear_host_requests();
                    page.clear_details_toggles();
                    page.cancel_media_selection();
                }
                page.set_execution_interrupt(signal.clone());
            }
            Ok(Completion::Resumed)
        }
        Command::Background(_, pending) => {
            let outcome = doc.scripting.as_mut().map(|page| {
                page.set_background_pending(pending);
                page.finish_background_loading(&mut doc.document, &mut doc.forms)
            });
            Ok(Completion::Finished(outcome))
        }
        Command::FinishLoading(_) => Ok(Completion::Finished(doc.turn().finish_loading())),
        Command::Visibility(_, visible) => {
            if let Some(page) = &mut doc.scripting {
                page.update_document_visibility(&mut doc.document, &mut doc.forms, visible);
            }
            Ok(Completion::Visibility)
        }
        Command::BeforeUnload(_) => {
            if signal.is_cancelled() {
                return Ok(Completion::Retired);
            }
            let result = doc.scripting.as_mut().map_or(Ok(false), |page|
                page.dispatch_beforeunload(&mut doc.document, &mut doc.forms));
            if wanted.is_cancelled() { return Ok(Completion::Retired); }
            // A handler can change same-document history. Supply the exact
            // committed view for revalidation independently of layout.
            let view = history.and_then(|history| history.presentation(page_key));
            Ok(Completion::BeforeUnload(result, view))
        }
        Command::Present(_) | Command::PaintStopped(_) => Ok(Completion::Presented { projected: false }),
        Command::Animate(_, request) => Ok(Completion::Moved(doc.move_pictures(*request, signal))),
        #[cfg(test)]
        Command::ObserveDocument(_, read) => {
            read(doc);
            Ok(Completion::Presented { projected: false })
        }
        Command::ScriptHistory(_, delta, scroll) => {
            let history = history.ok_or("This page worker has no session history authority.")?;
            let result = if delta == 0 {
                history.presentation(page_key).map_or(ScriptHistoryResult::Noop, ScriptHistoryResult::Reload)
            } else {
                match history.select_delta(page_key, delta)? {
                    Some((target, _, true)) => {
                        let commit = history.traverse_same_document(page_key, target.selection, scroll)?
                            .map(|(target, controls, changed)| {
                                commit_history_location(doc, history, page_key, target, controls, changed, false, signal)
                            });
                        commit.map_or(ScriptHistoryResult::Noop, ScriptHistoryResult::SameDocument)
                    }
                    Some((target, controls, false)) => ScriptHistoryResult::CrossDocument(target, controls),
                    None => ScriptHistoryResult::Noop,
                }
            };
            Ok(Completion::ScriptHistory(result))
        }
        Command::SelectHistory(_, selection) => {
            let history = history.ok_or("This page worker has no session history authority.")?;
            let target = history.select(page_key, selection)?;
            Ok(Completion::HistorySelection(target))
        }
        Command::ValidateBeforeUnloadHistory(_, selection) => {
            let history = history.ok_or("This page worker has no session history authority.")?;
            Ok(Completion::BeforeUnloadHistory(history.select(page_key, selection)?))
        }
        Command::TraverseSameDocument(_, selection, scroll) => {
            let history = history.ok_or("This page worker has no session history authority.")?;
            let target = history.traverse_same_document(page_key, selection, scroll)?;
            Ok(Completion::HistoryTraversed(target.map(|(target, controls, changed)| {
                commit_history_location(doc, history, page_key, target, controls, changed, false, signal)
            })))
        }
        Command::Fragment(_, observed, location, replace, scroll) => {
            let history = history.ok_or("This page worker has no session history authority.")?;
            if let Some(page) = doc.scripting.as_mut().filter(|page| page.makes_moves(&doc.document)) {
                if !history.admits_move(page_key, observed, &location) { return Ok(Completion::HistoryFragment(None)); }
                page.begin_user_move(&mut doc.document, &mut doc.forms, &location, replace, scroll)?;
                // The listeners of the page can make further entries.
                let entered = history.entered(page_key)?;
                let (_, part) = page.finish_user_move(&mut doc.document, &mut doc.forms);
                return Ok(Completion::HistoryFragment(entered.map(|(target, controls)| {
                    let updated = history.presentation(page_key).filter(|view| view.controls.revision() > controls.revision());
                    HistoryCommit { target, controls, updated, fragment_target: Ok(part), moved: true }
                })));
            }
            let target = history.fragment(page_key, observed, location, replace, scroll)?;
            Ok(Completion::HistoryFragment(target.map(|(target, controls, changed)| {
                commit_history_location(doc, history, page_key, target, controls, changed, true, signal)
            })))
        }
        Command::FocusFragment(_, request) => {
            let history = history.ok_or("This page worker has no session history authority.")?;
            if signal.is_cancelled() || wanted.is_cancelled()
                || history.active_entry_revision(page_key, &request.location) != Some(request.entry_revision)
                || doc.document.fragment_target.get() != Some(request.node)
                || doc.document.native_focus.get() != request.previous_focus
                || doc.scripting.as_ref().and_then(Page::dom_commit_generation) != request.dom_generation
            {
                return Ok(Completion::FocusedFragment(false));
            }
            if !doc.document.connected_fragment_element(request.node, || {
                check_fragment_interest(signal)?;
                check_fragment_interest(wanted)
            }).unwrap_or(false) || signal.is_cancelled() || wanted.is_cancelled() {
                return Ok(Completion::FocusedFragment(false));
            }
            let previous = doc.document.native_focus.get();
            let next = (request.focusable && doc.forms.controls.get(&request.node).is_some_and(|control| control.focusable()))
                .then_some(request.node);
            if let Some(page) = &mut doc.scripting {
                page.begin_job();
                page.focus_transition(&mut doc.document, &mut doc.forms, previous, next);
            } else {
                crate::focusable::move_to(&doc.document, &mut doc.forms, next);
            }
            doc.document.fragment_focus_start.set(Some(request.node));
            Ok(Completion::FocusedFragment(true))
        }
        Command::InitialFragment(_, location) => {
            // Explicit scrolling can withdraw a queued initial attempt. Once
            // admitted, only document Stop can interrupt the event itself.
            let history = history.ok_or("This page worker has no session history authority.")?;
            let Some(fragment) = location.fragment.as_deref() else { return Ok(Completion::InitialFragment(None)); };
            if wanted.is_cancelled() { return Ok(Completion::InitialFragment(None)); }
            let Some(selection_entry_revision) = history.active_entry_revision(page_key, &location) else {
                return Ok(Completion::InitialFragment(None));
            };
            let page = doc.scripting.as_mut().filter(|page| page.makes_moves(&doc.document));
            let moved = page.is_some();
            let target = if let Some(page) = page {
                page.begin_first_move(&doc.document)?;
                let (_, part) = page.finish_user_move(&mut doc.document, &mut doc.forms);
                part.ok_or_else(|| "Document fragment targeting cancelled.".into())
            } else {
                reveal_fragment(doc, Some(fragment), signal)
            };
            let commit = history.presentation(page_key).map(|history| InitialFragmentCommit { target, history, selection_entry_revision, moved });
            Ok(Completion::InitialFragment(commit))
        }
        Command::BeginNavigation(_, request, action) => {
            let history = history.ok_or("This page worker has no session history authority.")?;
            let (token, controls) = history.begin(page_key, request, action)?;
            Ok(Completion::NavigationPending(token, controls))
        }
        Command::Media(_, command) => Ok(Completion::Media(super::media_ui::run_page_media(doc, command))),
        Command::Resource(_, command) => Ok(Completion::Resource(command.deliver_checked(doc, signal))),
        Command::CancelNavigation(token) => {
            let history = history.ok_or("This page worker has no session history authority.")?;
            let cancelled = history.cancel(token);
            Ok(Completion::NavigationCancelled(cancelled, history.presentation(page_key).map(|view| view.controls)))
        }
        Command::NetworkResult(_, result) => {
            let outcome = doc.scripting.as_mut().map(|page| page.complete_transfer(&mut doc.document, &mut doc.forms, result));
            Ok(Completion::NetworkResult(outcome))
        }
        Command::FetchBodyReadResult(_, generation) => {
            let outcome = doc.scripting.as_mut().and_then(|page|
                page.complete_fetch_body_read(&mut doc.document, &mut doc.forms, generation));
            Ok(Completion::NetworkResult(outcome))
        }
        Command::DynamicScript { number, result, .. } => {
            let outcome = doc.scripting.as_mut().map(|page|
                page.complete_script_order(&mut doc.document, &mut doc.forms, number, result));
            Ok(Completion::DynamicScript(outcome))
        }
        Command::PasswordFill(source, fill, view) => {
            let committed = history.and_then(|owner| owner.presentation(source));
            let result = if committed.is_some_and(|p| p.address == fill.current().display()) {
                fill.apply(page_key, doc, view, signal, &|number| stops.fill_is_allowed(number.0))
            } else {
                Err("The sign-in page has changed.".into())
            };
            Ok(Completion::PasswordFilled(result))
        }
        Command::NativeInput(_, input) => {
            let hover = input.is_hover();
            let result = input_state.run(doc, ticket, input);
            // Hover records CSS/query state and runs no author or host defaults.
            Ok(if hover { Completion::Hover } else { Completion::NativeInput(result) })
        }
        Command::Inspector(_, action) => {
            let evaluated = matches!(&action, InspectorCommand::Evaluate(_));
            let available = if let Some(page) = doc.scripting.as_mut() {
                match action {
                    InspectorCommand::Evaluate(source) => {
                        if source.len() > crate::scripting::MAX_CONSOLE_SOURCE {
                            return Err("Inspector command exceeds its source limit.".into())
                        }
                        page.console_eval(&mut doc.document, &mut doc.forms, &source);
                    }
                    InspectorCommand::Clear => page.clear_console(),
                }
                true
            } else { false };
            Ok(Completion::Inspector { evaluated, available })
        }
        Command::Keyboard(_, input) => {
            let outcome = if let Some(page) = &mut doc.scripting {
                page.begin_job();
                page.keyboard(&mut doc.document, &mut doc.forms, input)
            } else { Outcome::default() };
            Ok(Completion::Keyboard(outcome))
        }
        Command::Install { .. } | Command::InstallNavigation(_) | Command::AdmitNavigation { .. }
        | Command::StartAdmitted { .. } => unreachable!(),
    }
}

#[cfg(test)]
#[path = "app_page_worker_tests.rs"]
mod tests;

#[path = "app_page_worker_bytes.rs"]
mod bytes;
pub(crate) use bytes::begin_there;
#[cfg(test)]
#[path = "page_messages_tests.rs"]
mod message_tests;

#[cfg(test)]
#[path = "app_xml_page_tests.rs"]
mod xml_page_tests;
