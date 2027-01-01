//! The byte form of the messages between the window and a page.
//! A page in its page process gets and sends them as bytes. In tests a page on
//! a thread of the window does too, so nothing in them can depend on memory
//! that both sides share.
use super::*;
use crate::csp::ScriptInsertion;
use crate::html::MetaReferrerPolicy;
use crate::http::script_referrer::Policy;
use crate::http::{CorsSettingsMode, FetchMode, FormPostEncoding, Request, ScriptCredentials, ScriptMethod, ScriptOriginHeader, ScriptRedirect, ScriptRequest};
use crate::http::script_request::ScriptResponseKind;
use crate::app::page_presentation::frame_changes::Follows;
use crate::app::{svg_animation::Layer, Focus, SelectPopup, Selection, TextPoint, View};
use crate::css::{Hover, MediaEnvironment};
use crate::javascript::ClassicErrorVisibility;
use crate::navigation::Location;
use crate::url::Origin;
use crate::paint::ClipRect;
use crate::script_request_core::{Consumer, Failure, TargetScope, TransferNews};
use crate::scripting::{DynamicImage, Navigation as PageNavigation};
use crate::session_history::ScrollRestoration;
use crate::loader::page_process::lines::{Link, Speaker, PAGES};
use std::sync::{Mutex, MutexGuard, PoisonError};
use crate::wire::{wire, Broken, Input, Output, Wire};
#[cfg(test)]
use crate::wire::read_whole;
#[cfg(test)]
use crate::wire::Pick;

wire!(struct PageKey { tab, document, generation });
wire!(struct Ticket { page_key, sequence });
wire!(struct Presentation<P> { ticket, value });
wire!(struct PageView<P> { page, base, history });
wire!(struct FragmentFocusRequest { location, entry_revision, node, focusable, previous_focus, dom_generation });
wire!(enum InspectorCommand { Evaluate(source), Clear });
wire!(struct HistoryCommit { target, controls, updated, fragment_target, moved });
wire!(struct InitialFragmentCommit { target, history, selection_entry_revision, moved });
wire!(enum ScriptHistoryResult { Noop, Reload(history), SameDocument(commit), CrossDocument(target, controls) });
wire!(enum Navigation { New, Replace, Reload, Traverse(target) });
wire!(struct KeyboardInput { down, target, key, code, ctrl, shift, alt, meta, repeat, location, key_code, caps_lock, num_lock, scroll_lock, alt_graph });
wire!(struct Outcome { prevented, layout_changed, errors });
wire!(enum IndicatedPart { Top, Element(node), Missing });
wire!(enum ScrollRestoration { Auto, Manual });
wire!(enum Request { Get, Script { request, origin, origin_header }, FormPost { body, origin, encoding } });
wire!(struct ScriptRequest { method, headers, body });
wire!(enum ScriptMethod { Get, Head, Post, Put, Patch, Delete, Options, Extension(name) });
wire!(enum ScriptOriginHeader { Owner, Null });
wire!(enum FormPostEncoding { UrlEncoded, PlainText, Multipart(boundary) });

wire!(struct Script { node, source, label });
wire!(enum ClassicErrorVisibility { DiagnosticOnly, Report, Muted });
wire!(enum MetaReferrerPolicy { Parsed { node, policy }, Changed(policy) });
wire!(enum Policy { NoReferrer, NoReferrerWhenDowngrade, Origin, OriginWhenCrossOrigin, SameOrigin, StrictOrigin, StrictOriginWhenCrossOrigin, UnsafeUrl });
wire!(struct TransferNews { number, news });
wire!(enum Failure { Network(reason), Timeout, Storage });
wire!(enum ScriptResponseKind { Basic, Cors, Opaque, OpaqueRedirect });
wire!(enum Consumer { XmlHttpRequest, Fetch });
wire!(enum TargetScope { Cors, NoCors, SameOrigin });
wire!(enum ScriptCredentials { Omit, SameOrigin, Include });
wire!(enum ScriptRedirect { Follow, Error, Manual });
wire!(enum FetchMode { Normal, NoStore, FullReload });
wire!(enum CorsSettingsMode { NoCors, Anonymous, UseCredentials });
wire!(struct ImageKey { address, cors });
wire!(enum ScriptInsertion { Parser, Created });
use crate::http::image_request::{ImageKey, ImageMarks, Priority};
wire!(enum Priority { Low, Auto, High });
wire!(struct ImageMarks { cors, referrer, priority });
wire!(struct DynamicImage { marks, node, generation, source, density, base, origin, policy, outside, available });
wire!(struct PageNavigation { target, request, form_policy, replace, reload, fragment_navigation });
wire!(enum Layer { Image, Background });
wire!(struct MediaEnvironment { width, height, hover });
wire!(enum Hover { Unknown, None, Hover });
wire!(enum Focus { Page, Address, Find, Control(node) });
wire!(enum View { Page, Source, Resources });
wire!(struct Selection { start, end });
wire!(struct TextPoint { run, offset });
wire!(struct SelectPopup { node, highlighted, first, wheel_remainder });
wire!(struct ClipRect { left, top, right, bottom });

wire!(struct NavigationInstall<C> { pending, epoch, location, request, redirected, prior_scroll, document, sources, policy, context });

wire!(some of Command<C> {
    Install { document_epoch, document, sources, policy, context }, InstallNavigation(install),
    StartAdmitted { page_key, document, sources, policy, context },
    FinishLoading(page_key), Visibility(page_key, visible),
    BeforeUnload(page_key), ValidateBeforeUnloadHistory(page_key, target), Present(page_key), PaintStopped(page_key), Animate(page_key, request),
    SelectHistory(page_key, target), ScriptHistory(page_key, delta, scroll), TraverseSameDocument(page_key, target, scroll),
    Fragment(page_key, controls, location, replace, scroll), InitialFragment(page_key, location),
    FocusFragment(page_key, request), BeginNavigation(page_key, request, kind), CancelNavigation(pending),
    AdmitNavigation { pending, document_epoch, location, request, redirected, prior_scroll },
    Background(ticket, active), NetworkResult(page_key, news), FetchBodyReadResult(page_key, number),
    Resource(page_key, command), DynamicScript { page_key, number, result },
    Keyboard(page_key, input), NativeInput(page_key, input), PasswordFill(page_key, fill, view), Inspector(page_key, command), Media(page_key, command),
    Resume(page_key), ResumeForNavigation(page_key), ResumeCommitted(page_key),
});

wire!(some of Completion {
    Installed(outcome), Finished(outcome), Timer(outcome), Visibility,
    BeforeUnload(leave, history), BeforeUnloadHistory(target), Presented { projected }, Moved(areas),
    HistorySelection(target), ScriptHistory(result), HistoryTraversed(commit), HistoryFragment(commit),
    InitialFragment(commit), FocusedFragment(found), NavigationPending(pending, controls), NavigationAdmitted(restoration),
    NavigationCancelled(cancelled, controls), NavigationRejected(reason),
    Requests(requests, history), Resource(result), DynamicScript(outcome), NetworkResult(outcome), Media(result), Keyboard(outcome), NativeInput(result), Inspector { evaluated, available },
    PasswordFilled(result), Hover, Resumed, Failed(reason), Retired,
});

wire!(struct Envelope<C> { ticket, command, taken });
wire!(struct Event { ticket, completion, presentation_error, startup_task_pending, requests_wait, #[cfg(test)] timer_update, #[cfg(test)] sent });

impl<C: Wire> Wire for Command<C> {
    fn write(&self, out: &mut Output) { assert!(self.write_some(out), "a closure stays here"); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Self::read_some(input) }
    #[cfg(test)]
    fn any(pick: &mut Pick) -> Self { Self::any_some(pick) }
}
impl Wire for Completion {
    fn write(&self, out: &mut Output) { assert!(self.write_some(out)); }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> { Self::read_some(input) }
    #[cfg(test)]
    fn any(pick: &mut Pick) -> Self { Self::any_some(pick) }
}

/// The lines of one page in its page process, counted from the first one. The
/// window speaks on these.
const COMMANDS: u64 = 0;
const CLOSE: u64 = 1;
const STOPS: u64 = 2;
const VIEWS: u64 = 3;
const HISTORY: u64 = 4;
const NOTICES: u64 = 5;
/// The page speaks on these.
const EVENTS: u64 = 0;
const FRAMES: u64 = 1;
const CHANGES: u64 = 2;
const HISTORY_BACK: u64 = 3;
const REPORTS: u64 = 4;
/// Nothing is said on these two. They end with the document, and with the page.
const CLOSED: u64 = 5;
const LIFE: u64 = 6;
const LINES: u64 = 7;

fn nothing(_: &mut Input<'_>) -> Result<(), Broken> { Err(Broken::Value) }

/// The documents that the window has opened in one page process. What the page
/// says about its own address is compared with them. The window asks before a
/// document is there, so the page never knows of one first.
#[derive(Clone, Default)]
struct Opened(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    sources: Vec<Location>,
    /// Where each document came from, and whether a sandbox took its origin.
    origins: Vec<(Location, bool)>,
}

impl Opened {
    fn known(&self) -> MutexGuard<'_, Known> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }

    fn add(&self, location: &Location) {
        let list = &mut self.known().sources;
        if !list.iter().any(|known| known.same_source(location)) { list.push(location.clone()); }
    }

    fn add_origin(&self, location: &Location, policy: &PolicySet) {
        let (list, sandboxed) = (&mut self.known().origins, policy.takes_origin());
        if !list.iter().any(|(known, taken)| *taken == sandboxed && known.same_source(location)) { list.push((location.clone(), sandboxed)); }
    }

    fn follow(&self, command: &Command<PageStartup<'static>>) {
        match command {
            Command::AdmitNavigation { location, .. } => self.add(location),
            Command::InstallNavigation(next) => { self.add(&next.location); self.add_origin(&next.location, &next.policy); }
            Command::Install { policy, context, .. } | Command::StartAdmitted { policy, context, .. } => self.add_origin(context.document_location(), policy),
            _ => {}
        }
    }

    fn has(&self, location: &Location) -> bool { self.known().sources.iter().any(|known| known.same_source(location)) }
    fn has_origin(&self, origin: &Origin) -> bool { self.known().origins.iter().any(|(known, sandboxed)| origin.may_be_of(known, *sandboxed)) }
}

#[cfg(test)]
#[test]
fn a_sandboxed_document_has_no_channel_of_its_server() {
    let page = crate::navigation::address("https://example.test/a", &Location::home()).unwrap();
    let sandbox = PolicySet::of_answer(&page, &["sandbox allow-scripts".into()], &[]);
    let opened = Opened::default();
    opened.add_origin(&page, &sandbox);
    assert!(opened.has_origin(&Origin::sandboxed(&page)) && !opened.has_origin(&Origin::of(&page)));
    opened.add_origin(&page, &PolicySet::new(&page));
    assert!(opened.has_origin(&Origin::of(&page)));
}

/// The history of a tab as its page has told it. The page has the one that
/// counts, for as long as it lives.
struct Copy { stack: Option<Stack>, ended: bool }

fn held(copy: &Mutex<Copy>) -> MutexGuard<'_, Copy> { copy.lock().unwrap_or_else(PoisonError::into_inner) }

/// Hears the page. When the page has gone, in its own time or not, the history
/// goes back to the tab.
struct Keeper { copy: Arc<Mutex<Copy>>, release: mpsc::SyncSender<Stack>, wake: Wake }

impl Drop for Keeper {
    fn drop(&mut self) {
        let mut copy = held(&self.copy);
        copy.ended = true;
        if let Some(stack) = copy.stack.take() { let _ = self.release.try_send(stack); }
        drop(copy);
        (self.wake)();
    }
}

impl PageWorkers {
    /// A page thread in the page process of the tab. The last value asks for
    /// its views.
    pub(in crate::app) fn reserve_there<P: Follows + Send + 'static>(
        &self, tab: TabId, queue_capacity: usize, wake: Wake, link: &Link,
    ) -> io::Result<(TabPageWorker<P>, HistoryHandoff, Speaker)> {
        let number = self.number_handover()?;
        let permit = self.pool.admit(tab, wake.clone())?;
        let first = link.number(LINES);
        let (completed, events) = mpsc::channel();
        let woken = wake.clone();
        link.hear(first + EVENTS, move |input| {
            let _ = completed.send(Event::read(input)?);
            woken();
            Ok(())
        });
        let (finished, frames) = line(self.side);
        let mut last = P::Last::default();
        link.hear(first + FRAMES, move |input| { finished.send(Presentation::<PageView<P>>::read_after(&mut last, input)?); Ok(()) });
        let transfers = Arc::new(Transfers::default());
        let changed = transfers.clone();
        link.hear(first + CHANGES, move |input| changed.hear(input));
        let (release, returned) = mpsc::sync_channel(1);
        let copy = Arc::new(Mutex::new(Copy { stack: None, ended: false }));
        let keeper = Keeper { copy: copy.clone(), release, wake: wake.clone() };
        let opened = Opened::default();
        let known = opened.clone();
        link.hear(first + HISTORY_BACK, move |input| held(&keeper.copy).stack.as_mut().ok_or(Broken::Value)?.hear_news(input, |location| known.has(location)));
        let notices = link.speak(first + NOTICES);
        link.hear(first + REPORTS, self.broadcasts.borrow_mut().connect_there(tab, wake, notices, { let opened = opened.clone(); Box::new(move |origin| opened.has_origin(origin)) }));
        link.hear(first + LIFE, move |input| { let _ = &permit; nothing(input) });
        link.post(PAGES, |out| { first.write(out); tab.write(out); });

        let speaker = link.speak(first + COMMANDS);
        let first_document = opened.clone();
        let commands = To::There(Box::new(move |command: Incoming<PageStartup<'static>>| {
            if let Incoming::Command(command) = &command { opened.follow(&command.command); }
            let written = match &command {
                Incoming::Look => speaker.say(&None::<Envelope<PageStartup<'static>>>),
                Incoming::Command(command) => speaker.write(|out| { true.write(out); command.write(out); }),
            };
            if written { Ok(()) } else { Err(SendError(command)) }
        }));
        let (speaker, way) = (link.speak(first + CLOSE), link.clone());
        let close = To::There(Box::new(move |request: CloseDocument| {
            // The tab can be gone before its document is.
            let owners = (request._done, way.hold());
            way.hear(first + CLOSED, move |input| { let _ = &owners; nothing(input) });
            speaker.say(&request.document);
            Ok(())
        }));
        let speaker = link.speak(first + HISTORY);
        let sender = To::There(Box::new(move |stack: Stack| {
            if let Some(entry) = stack.current() { first_document.add(&entry.location); }
            let mut copy = held(&copy);
            if copy.ended || !speaker.say(&stack) { return Err(SendError(stack)); }
            copy.stack = Some(stack);
            Ok(())
        }));
        let stops = StopSender::there(link.speak(first + STOPS));
        let worker = self.hold(tab, queue_capacity, WindowLines { commands, events, close, frames, stops, transfers });
        Ok((worker, HistoryHandoff { tab, number, sender, returned }, link.speak(first + VIEWS)))
    }
}

/// Starts a page thread in this page process.
pub(crate) fn begin_there(link: &Link, input: &mut Input<'_>) -> Result<(), Broken> {
    let first = u64::read(input)?;
    TabId::read(input)?;
    let life = link.speak(first + LIFE);
    let (commands, incoming) = mpsc::channel();
    link.hear(first + COMMANDS, move |input| {
        let command = Option::<Envelope<PageStartup<'static>>>::read(input)?;
        // The page can have ended meanwhile.
        let _ = commands.send(command.map_or(Incoming::Look, Incoming::Command));
        Ok(())
    });
    let (close, close_requested) = mpsc::channel();
    let way = link.clone();
    link.hear(first + CLOSE, move |input| {
        let _ = close.send(CloseDocument { document: u64::read(input)?, _done: Box::new(way.speak(first + CLOSED)) });
        Ok(())
    });
    let (window, stops) = Stops::line();
    link.hear(first + STOPS, move |input| { window.send(Stop::read(input)?); Ok(()) });
    let (present, look) = super::super::native_page::painter_there(link, first + VIEWS);
    let (history, stack) = mpsc::channel();
    link.hear(first + HISTORY, move |input| { let _ = history.send(Stack::read(input)?); Ok(()) });
    let (mail, notices) = PageEnd::there(link.speak(first + REPORTS));
    link.hear(first + NOTICES, notices);
    let window = Arc::new(link.speak(first + HISTORY_BACK));
    let last = window.clone();
    let events = link.speak(first + EVENTS);
    let (views, shown) = (link.speak(first + FRAMES), Mutex::default());
    let lines = PageLines {
        incoming, close_requested, stops,
        completed: To::There(Box::new(move |event: Event| if events.say(&event) { Ok(()) } else { Err(SendError(event)) })),
        finished: page_inbox::Sender::there(link.side(), move |view: Presentation<_>| { views.write(|out| view.write_after(&mut *shown.lock().unwrap_or_else(PoisonError::into_inner), out)); }),
        transfers: Changes::there(link.speak(first + CHANGES)),
        history: Some(window),
        // Each message wakes the window itself.
        wake: Arc::new(|| {}),
    };
    start_page(link.side(), lines, life, look, with_history(stack, move |mut stack| if stack.has_news() { last.write(|out| stack.write_news(out)); }, mail, present)).map_err(|_| Broken::Value)
}

#[cfg(test)]
impl<C: Wire> Command<C> {
    /// What the other side gets of this command.
    pub(super) fn across(self, side: Side) -> Self {
        let mut bytes = Output::of(side);
        if self.write_some(&mut bytes) { read_whole(bytes, Self::read_some) } else { self }
    }
}

#[cfg(test)]
impl<P: Wire> Presentation<P> {
    /// What the window gets of a finished frame. All of it is on the screen or
    /// for the window, so nothing has to be erased here.
    pub(super) fn across(self, side: Side) -> Self {
        let mut bytes = Output::of(side);
        self.write(&mut bytes);
        let mut input = Input::of(side, &bytes);
        let view = Self::read(&mut input).expect("a frame can be read");
        input.end().expect("a frame is read whole");
        view
    }
}

#[cfg(test)]
impl Completion {
    /// What the other side gets of this result.
    pub(super) fn across(self, side: Side) -> Self {
        let mut bytes = Output::of(side);
        if self.write_some(&mut bytes) { read_whole(bytes, Self::read_some) } else { self }
    }
}
