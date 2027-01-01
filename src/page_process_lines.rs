//! The lines between a window and the page that runs in the page process of
//! its tab. Each line has a number, and one end hears what the other one says
//! there. Whoever speaks on a line ends it, so whatever was said is read.
//!
//! A message that its line cannot read ends the page process, like a result
//! that no order can have.
use super::*;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

/// The first message of all: who the page is, and which time it is.
pub(crate) const SETUP: u64 = 1;
/// What starts a page thread and the load of a document.
pub(crate) const PAGES: u64 = 2;
pub(crate) const LOADS: u64 = 3;
/// The media players, the owners of records and the cookies of documents.
pub(crate) const PLAYERS: u64 = 4;
pub(crate) const RECORDS: u64 = 5;
pub(crate) const COOKIES: u64 = 6;
/// Files that a page needs from the disk.
pub(crate) const FILES: u64 = 7;
/// The window numbers all other lines from here on.
const FIRST: u64 = 16;

type Hear = Box<dyn FnMut(&mut Input<'_>) -> Result<(), Broken> + Send>;

/// Who hears the lines of this end. A line that is speaking has no entry here.
pub(super) struct Lines(Mutex<Open>);
struct Open { last: u64, ended: bool, hears: BTreeMap<u64, Option<Hear>> }

impl Default for Lines { fn default() -> Self { Self(Mutex::new(Open { last: FIRST - 1, ended: false, hears: BTreeMap::new() })) } }

impl Lines {
    /// The first of so many new lines.
    pub(super) fn number(&self, count: u64) -> u64 {
        let mut open = held(&self.0);
        let first = open.last + 1;
        open.last += count;
        first
    }

    pub(super) fn hear(&self, line: u64, hear: Hear) {
        let mut open = held(&self.0);
        open.last = open.last.max(line);
        let old = if open.ended { Some(Some(hear)) } else { open.hears.insert(line, Some(hear)) };
        drop(open);
        // It can own other ends.
        drop(old);
    }

    /// Whether somebody has read the message. A line that has ended can still
    /// get one, but nobody speaks on a line that never was.
    pub(super) fn arrive(&self, line: u64, mut input: Input<'_>) -> Result<bool, Broken> {
        let hear = {
            let mut open = held(&self.0);
            let last = open.last;
            match open.hears.get_mut(&line) { Some(hear) => hear.take(), None if line <= last => return Ok(false), None => return Err(Broken::Value) }
        };
        let mut hear = hear.ok_or(Broken::Value)?;
        hear(&mut input)?;
        input.end()?;
        let mut open = held(&self.0);
        let left = match open.hears.get_mut(&line) { Some(place) if place.is_none() => { *place = Some(hear); None } _ => Some(hear) };
        drop(open);
        drop(left);
        Ok(true)
    }

    /// The other end says nothing more on this line.
    pub(super) fn shut(&self, line: u64) -> Result<(), Broken> {
        let mut open = held(&self.0);
        if line > open.last { return Err(Broken::Value); }
        let hear = open.hears.remove(&line);
        drop(open);
        drop(hear);
        Ok(())
    }

    /// The other side has gone.
    pub(super) fn end(&self) {
        let mut open = held(&self.0);
        open.ended = true;
        let hears = std::mem::take(&mut open.hears);
        drop(open);
        drop(hears);
    }
}

/// The way to the other side.
#[derive(Clone)]
pub(crate) struct Link { side: Side, to: To }
#[derive(Clone)]
enum To { Page(Weak<Process>), Window(Shared) }

impl Link {
    /// The page side whose lines these are.
    pub(crate) fn side(&self) -> Side { self.side }

    fn with_lines<R>(&self, work: impl FnOnce(&Lines) -> R) -> Option<R> {
        match &self.to { To::Page(process) => process.upgrade().map(|process| work(&process.lines)), To::Window(shared) => Some(work(&shared.lines)) }
    }

    /// The first of so many new lines. Only the window gives numbers.
    pub(crate) fn number(&self, count: u64) -> u64 { self.with_lines(|lines| lines.number(count)).unwrap_or(FIRST) }

    /// What hears a line goes when the line ends, or with the other side.
    pub(crate) fn hear(&self, line: u64, hear: impl FnMut(&mut Input<'_>) -> Result<(), Broken> + Send + 'static) {
        self.with_lines(|lines| lines.hear(line, Box::new(hear)));
    }

    /// Whether the message is on its way.
    pub(crate) fn post(&self, line: u64, write: impl FnOnce(&mut Output)) -> bool {
        match &self.to {
            To::Page(process) => process.upgrade().is_some_and(|process| process.post(line, write)),
            To::Window(shared) => { shared.post(line, write); true }
        }
    }

    /// This end speaks on a line until the result is dropped.
    pub(crate) fn speak(&self, line: u64) -> Speaker { Speaker { link: self.clone(), line } }

    /// The process stays while the result does, also without its tab.
    pub(crate) fn hold(&self) -> impl Send + Sync + use<> { match &self.to { To::Page(process) => process.upgrade(), To::Window(_) => None } }

    /// The window does not wait for this page process any longer.
    pub(crate) fn give_up(&self) { if let To::Page(process) = &self.to { if let Some(process) = process.upgrade() { process.end(ENDED); } } }

    /// The page said something that no page process of this program says.
    pub(crate) fn refuse(&self) { if let To::Page(process) = &self.to { if let Some(process) = process.upgrade() { process.end(BROKEN); } } }

    /// A document of this folder is loaded there.
    pub(crate) fn give_folder(&self, folder: &std::path::Path) {
        if let To::Page(process) = &self.to { if let Some(process) = process.upgrade() { held(&process.folders).insert(folder.into()); } }
    }

    /// Whether the page process has had a document of this folder.
    pub(crate) fn owns_folder(&self, folder: &std::path::Path) -> bool {
        matches!(&self.to, To::Page(process) if process.upgrade().is_some_and(|process| held(&process.folders).contains(folder)))
    }

    /// Why a page process has ended.
    pub(crate) fn reason(&self) -> &'static str {
        match &self.to { To::Page(process) => process.upgrade().and_then(|process| process.ended()).unwrap_or(ENDED), To::Window(_) => ENDED }
    }
}

/// The only one that speaks on a line.
pub(crate) struct Speaker { link: Link, line: u64 }

impl Speaker {
    pub(crate) fn say<T: Wire>(&self, value: &T) -> bool { self.write(|out| value.write(out)) }
    pub(crate) fn write(&self, write: impl FnOnce(&mut Output)) -> bool { self.link.post(self.line, write) }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        match &self.link.to {
            To::Page(process) => if let Some(process) = process.upgrade() { let _ = process.send(&mut framed(|out| Ask::Shut { line: self.line }.write(out)), false); },
            To::Window(shared) => shared.send(&framed(|out| (self.line, Said::Shut).write(out))),
        }
    }
}

impl Process {
    fn post(&self, line: u64, write: impl FnOnce(&mut Output)) -> bool {
        let number = {
            let mut waiting = held(&self.waiting);
            if waiting.ended.is_some() { return false; }
            waiting.last += 1;
            waiting.last
        };
        if let Some(gone) = self.large.gone() { let _ = self.send(&mut framed(|out| Ask::Gone(gone).write(out)), false); }
        let mut message = framed_in(Output::on(On::order(&self.large, number)), |out| { Ask::Line { line, number }.write(out); write(out); });
        // It can hold a password.
        let sent = self.send(&mut message, true).is_ok();
        if sent { message.settle(); }
        sent
    }
}

impl Shared {
    fn post(&self, line: u64, write: impl FnOnce(&mut Output)) {
        // Orders and their results have the lower numbers.
        static LAST: AtomicU64 = AtomicU64::new(1 << 63);
        let number = LAST.fetch_add(1, Ordering::Relaxed);
        let message = framed_in(Output::on(On::result(&self.large, number)), |out| { (line, Said::Line).write(out); number.write(out); write(out); });
        message.settle();
        self.send(&message);
    }
}

/// The page sides whose pages run in their page process.
static THERE: Mutex<BTreeSet<Side>> = Mutex::new(BTreeSet::new());

/// From now on the pages of this side run in its page process. That has to
/// hear of it first. A process that runs already ends after its orders, and
/// whoever needs one next starts another.
pub(crate) fn move_pages(side: Side) {
    let mut processes = held(&PROCESSES);
    held(&THERE).insert(side);
    let old = processes.get_mut(&side).and_then(|entry| { entry.running = Weak::new(); entry.kept.take() });
    drop(processes);
    drop(old);
}

/// The tab of this side has closed.
pub(super) fn forget(side: Side) { held(&THERE).remove(&side); }

/// For the window: the way to the pages of this side, if they are not here.
/// There is none while they have no process.
pub(crate) fn to_page(side: Side) -> Option<Option<Link>> {
    if !held(&THERE).contains(&side) { return None; }
    let process = held(&PROCESSES).get(&side).and_then(|entry| entry.running.upgrade()).filter(|process| process.ended().is_none());
    Some(process.map(|process| Link { side, to: To::Page(Arc::downgrade(&process)) }))
}

/// The same for whoever needs a process now.
pub(crate) fn start(side: Side) -> Option<Result<Link, String>> {
    if !held(&THERE).contains(&side) { return None; }
    Some(process(side).map(|process| Link { side, to: To::Page(Arc::downgrade(&process)) }))
}

static WINDOW: OnceLock<Link> = OnceLock::new();

/// For the page: the way to its window, if that is another process.
pub(crate) fn to_window() -> Option<Link> { WINDOW.get().cloned() }

/// What the numbers of this process begin after. No page process of a window
/// gives a number that its window or another one gives too.
static BEFORE: OnceLock<u64> = OnceLock::new();
pub(crate) fn before() -> u64 { BEFORE.get().copied().unwrap_or(0) }

pub(super) struct Setup { side: Side, clock: crate::wire::Clock, before: u64 }
crate::wire::wire!(struct Setup { side, clock, before });

/// The window prepares a new process for its pages.
pub(super) fn prepare(side: Side, process: &Arc<Process>) {
    if !held(&THERE).contains(&side) { return; }
    static PROCESS: AtomicU64 = AtomicU64::new(0);
    let link = Link { side, to: To::Page(Arc::downgrade(process)) };
    process.large.belongs_to(side);
    crate::media_tasks::there::hear(&link);
    link.hear(RECORDS, move |input| { crate::cookies::let_go(side, u64::read(input)?); Ok(()) });
    crate::cookies::hear(&link);
    super::super::page_files::hear(&link);
    let before = (PROCESS.fetch_add(1, Ordering::Relaxed) + 1) << 32;
    link.post(SETUP, |out| Setup { side, clock: crate::wire::Clock::now(), before }.write(out));
}

/// The process has ended, and with it everything that its pages had.
pub(super) fn ended(side: Side, lines: &Lines) {
    lines.end();
    crate::media_tasks::there::page_has_gone(side);
}

/// The page process waits for its first message.
pub(super) fn listen_for_window(shared: &Shared) {
    let own = shared.clone();
    shared.lines.hear(SETUP, Box::new(move |input| {
        let Setup { side, clock, before } = Setup::read(input)?;
        clock.set()?;
        let link = Link { side, to: To::Window(own.clone()) };
        own.large.belongs_to(side);
        // There is one window, and it says this once.
        if WINDOW.set(link.clone()).is_err() || BEFORE.set(before).is_err() { return Err(Broken::Value); }
        crate::media_tasks::there::hear(&link);
        link.hear(RECORDS, move |input| { crate::loader::DocumentNumber::let_go(side, u64::read(input)?); Ok(()) });
        crate::cookies::hear(&link);
        super::super::page_files::hear(&link);
        let pages = link.clone();
        link.hear(PAGES, move |input| crate::app::page_worker::begin_there(&pages, input));
        let loads = link.clone();
        link.hear(LOADS, move |input| super::super::page_port::begin_there(&loads, input));
        Ok(())
    }));
}

