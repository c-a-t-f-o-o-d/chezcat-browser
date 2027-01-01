//! Bounded control and event order for the one supported authored media player.
//! The page alone keeps the queue. A line carries pause, play and seek to the
//! window at once, and the events of the window and the controls that it has
//! applied to the page. Each side has its own end of the line, which only
//! messages of the other side reach. The page empties its inbox before it
//! looks at the queue, so an event of the window comes before everything that
//! the page does later.
use crate::loader::numbered::Side;
use crate::loader::page_process::lines;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Who has opened a line or named a film.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum By { Window, Page }

/// The name of one source of a player. The next source of a line comes later
/// in this order, whichever side names it, so each side keeps the last film
/// that has ended, and the older ones ended too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Film { turn: u64, number: u64, by: By }

/// The last turn that the page has given or heard of.
static PAGE_TURN: AtomicU64 = AtomicU64::new(0);

impl Film {
    /// The next film that a page names. The page is bound to the film of the
    /// window before it can choose another one.
    pub(crate) fn of_page() -> Self {
        let turn = PAGE_TURN.fetch_add(1, Ordering::Relaxed) + 1;
        Self { turn, number: turn, by: By::Page }
    }
    #[cfg(test)]
    pub(crate) fn new() -> Self { Self::of_page() }

    /// The next film that the window names, after all that its line knows. A
    /// page can name any turn, and changes only its own line with it.
    fn of_window(last: u64) -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self { turn: last.saturating_add(1), number: LAST.fetch_add(1, Ordering::Relaxed) + 1, by: By::Window }
    }

    /// The films that the page names from now on come later than this one.
    pub(crate) fn heard_by_page(self) { PAGE_TURN.fetch_max(self.turn, Ordering::Relaxed); }
}

/// A film as the window has it. The threads of the window that load, decode
/// and play it hold the flag too.
#[derive(Clone, Debug)]
pub(crate) struct Source { film: Film, ended: Arc<AtomicBool> }

impl Source {
    pub(crate) fn film(&self) -> Film { self.film }
    pub(crate) fn retired(&self) -> bool { self.ended.load(Ordering::Acquire) }
    pub(crate) fn flag(&self) -> Arc<AtomicBool> { self.ended.clone() }
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool { self.film == other.film }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub node: usize,
    pub film: Film,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Control {
    Pause { issued: Instant, position: Duration },
    Seek { seconds: f64 },
    Play { issued: Instant, notify_queued: bool },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Task {
    Single(&'static str), Pause,
    Playing(u64), ResolvePlay(u64), PauseReject(u64), RejectPlay(u64),
}

/// What the page tells the window.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    /// The window has to do this and to say so with its number.
    Control(u64, Scope, Control),
    /// The controls of this film that still wait are void.
    Cancel(Film),
    End(Film),
    /// The state of the queue after the page has read this many notes.
    Holds(Holds),
}
/// What the window had done and told when it described its player. The page can
/// have asked for more since then, and newer events can be on their way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Known { applied: u64, told: u64 }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Holds { read: u64, entries: usize, tasks: usize, limit: usize }

/// What the window tells the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Note {
    Event(Scope, &'static str),
    /// The window has done the control with this number.
    Applied(Film, u64),
    /// The player has failed. Nothing of this film is left to tell.
    Cancel(Film),
    End(Film),
}

mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(enum By { Window, Page });
    wire!(struct Film { turn, number, by });
    wire!(struct Scope { node, film });
    wire!(enum Control { Pause { issued, position }, Seek { seconds }, Play { issued, notify_queued } });
    wire!(struct Known { applied, told });
    wire!(struct Holds { read, entries, tasks, limit });
    wire!(enum Order { Control(id, scope, control), Cancel(film), End(film), Holds(state) });
    wire!(enum Note { Event(scope, name), Applied(film, id), Cancel(film), End(film) });

    /// A line belongs to the page side of the messages that name it. So a page
    /// cannot name the line of another tab.
    impl crate::wire::Wire for Line {
        fn write(&self, out: &mut crate::wire::Output) { (self.by, self.number).write(out); }
        fn read(input: &mut crate::wire::Input<'_>) -> Result<Self, crate::wire::Broken> {
            let (by, number) = <(By, u64)>::read(input)?;
            Ok(Self { side: input.side().ok_or(crate::wire::Broken::Value)?, by, number })
        }
        #[cfg(test)]
        fn any(pick: &mut crate::wire::Pick) -> Self { Self { side: Side::TEST, by: By::any(pick), number: u64::any(pick) } }
    }

    impl<T: crate::wire::Wire> crate::wire::Wire for Word<T> {
        fn write(&self, out: &mut crate::wire::Output) {
            match self { Self::Open => 0u8.write(out), Self::Say(said) => { 1u8.write(out); said.write(out); } Self::Close => 2u8.write(out) }
        }
        fn read(input: &mut crate::wire::Input<'_>) -> Result<Self, crate::wire::Broken> {
            Ok(match u8::read(input)? { 0 => Self::Open, 1 => Self::Say(T::read(input)?), 2 => Self::Close, _ => return Err(crate::wire::Broken::Value) })
        }
        #[cfg(test)]
        fn any(pick: &mut crate::wire::Pick) -> Self { match pick.below(3) { 0 => Self::Open, 1 => Self::Say(T::any(pick)), _ => Self::Close } }
    }
}

/// The name of a line, which both sides know. It keeps no end open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Line { side: Side, by: By, number: u64 }

impl Line {
    /// Each side counts the lines that it opens itself.
    fn next(side: Side, by: By) -> Self {
        static WINDOW: AtomicU64 = AtomicU64::new(0);
        static PAGE: AtomicU64 = AtomicU64::new(0);
        let last = match by { By::Window => &WINDOW, By::Page => &PAGE };
        Self { side, by, number: crate::loader::numbered::next(last) }
    }
    pub(crate) fn of_page(side: Side) -> Self { Self::next(side, By::Page) }
    #[cfg(test)]
    pub(crate) fn new() -> Self { Self::next(Side::TEST, By::Window) }
}

/// What one side tells the other on a line.
#[derive(Clone, Debug, PartialEq)]
enum Word<T> {
    /// This side has an owner for its end now.
    Open,
    Say(T),
    /// The last owner on this side has gone. It can come back.
    Close,
}

/// A message on a line.
trait Message: crate::wire::Wire {}
impl Message for Order {}
impl Message for Note {}

/// One side of all lines.
trait Half: Default + Send + 'static {
    type Heard: Message;
    type Other: Half<Other = Self>;
    fn ends() -> &'static Mutex<Ends<Self>>;
    fn arrive(&mut self, heard: Self::Heard);
    /// The way to this side, if it is in another process. There is none when
    /// that has gone.
    fn elsewhere(side: Side) -> Option<Option<lines::Link>>;
}

type Ends<E> = BTreeMap<Line, Kept<E>>;

/// An end stays while either side has an owner, as far as this side has heard.
struct Kept<E> { end: E, owners: usize, other: bool }

fn ends<E: Half>() -> MutexGuard<'static, Ends<E>> { E::ends().lock().unwrap_or_else(PoisonError::into_inner) }

/// Tell the end `E` something. No lock of the side that speaks is held.
fn say<E: Half>(line: Line, word: Word<E::Heard>) {
    #[cfg(test)]
    let (line, word) = crate::wire::across_line(line.side, (line, word));
    #[cfg(test)]
    let Some((line, word)) = tests::late(line, word, hear::<E>) else { return };
    if let Some(way) = E::elsewhere(line.side) {
        if let Some(way) = way { way.post(lines::PLAYERS, |out| crate::wire::Wire::write(&(line, word), out)); }
        return;
    }
    hear::<E>(line, word);
}

fn hear<E: Half>(line: Line, word: Word<E::Heard>) {
    let mut ends = ends::<E>();
    match word {
        Word::Open => ends.entry(line).or_insert_with(|| Kept { end: E::default(), owners: 0, other: true }).other = true,
        // Without an end nobody can ask for it any more.
        Word::Say(heard) => if let Some(kept) = ends.get_mut(&line) { kept.end.arrive(heard); },
        Word::Close => {
            let Some(kept) = ends.get_mut(&line) else { return };
            kept.other = false;
            if kept.owners > 0 { return; }
            ends.remove(&line);
            drop(ends);
            // The other side can have kept its end for an owner here.
            say::<E::Other>(line, Word::Close);
        }
    }
}

/// The lines of players whose page is in its page process.
pub(crate) mod there {
    use super::*;
    use crate::wire::Wire;

    /// Hears the page in the window, and the window in a page process.
    pub(crate) fn hear(link: &lines::Link) {
        if lines::to_window().is_none() { listen::<WindowEnd>(link) } else { listen::<PageEnd>(link) }
    }

    fn listen<E: Half>(link: &lines::Link) {
        link.hear(lines::PLAYERS, |input| {
            let (line, word) = <(Line, Word<E::Heard>)>::read(input)?;
            super::hear::<E>(line, word);
            Ok(())
        });
    }

    /// The lines of a page side with an owner there.
    #[cfg(test)]
    pub(crate) fn open(side: Side) -> usize { ends::<WindowEnd>().iter().filter(|(line, kept)| line.side == side && kept.other).count() }

    /// Nobody on the page side owns an end any more.
    pub(crate) fn page_has_gone(side: Side) {
        let open: Vec<Line> = ends::<WindowEnd>().iter().filter(|(line, kept)| line.side == side && kept.other).map(|(line, _)| *line).collect();
        for line in open { super::hear::<WindowEnd>(line, Word::Close); }
    }
}

/// An owner of the end that its side has of a line.
struct End<E: Half> { line: Line, kind: PhantomData<fn() -> E> }

impl<E: Half> End<E> {
    fn of(line: Line) -> Self {
        let first = {
            let mut ends = ends::<E>();
            let kept = ends.entry(line).or_insert_with(|| Kept { end: E::default(), owners: 0, other: true });
            kept.owners += 1;
            kept.owners == 1
        };
        if first { say::<E::Other>(line, Word::Open); }
        Self { line, kind: PhantomData }
    }

    /// One that the other side never hears of.
    fn alone(line: Line) -> Self {
        ends::<E>().insert(line, Kept { end: E::default(), owners: 1, other: false });
        Self { line, kind: PhantomData }
    }

    /// The other lines of this side wait meanwhile, so the work has to be short.
    fn with<R>(&self, work: impl FnOnce(&mut E) -> R) -> R {
        work(&mut ends::<E>().get_mut(&self.line).expect("an end stays while it has an owner").end)
    }

    fn tell(&self, heard: <E::Other as Half>::Heard) { say::<E::Other>(self.line, Word::Say(heard)); }
}

impl<E: Half> Clone for End<E> {
    fn clone(&self) -> Self {
        ends::<E>().get_mut(&self.line).expect("an end stays while it has an owner").owners += 1;
        Self { line: self.line, kind: PhantomData }
    }
}

impl<E: Half> Drop for End<E> {
    fn drop(&mut self) {
        let mut ends = ends::<E>();
        let Some(kept) = ends.get_mut(&self.line) else { return };
        kept.owners -= 1;
        if kept.owners > 0 { return; }
        if !kept.other { ends.remove(&self.line); }
        drop(ends);
        say::<E::Other>(self.line, Word::Close);
    }
}

#[derive(Default)]
struct PageEnd {
    notes: VecDeque<Note>,
    /// How many of them the page has read.
    read: u64,
}

impl Half for PageEnd {
    type Heard = Note;
    type Other = WindowEnd;
    fn ends() -> &'static Mutex<Ends<Self>> {
        static ENDS: Mutex<Ends<PageEnd>> = Mutex::new(BTreeMap::new());
        &ENDS
    }
    fn arrive(&mut self, note: Note) { self.notes.push_back(note); }
    fn elsewhere(side: Side) -> Option<Option<lines::Link>> { lines::to_page(side) }
}

struct WindowEnd {
    controls: VecDeque<(u64, Scope, Control)>,
    /// The last film that has ended.
    ended: Option<Film>,
    films: Vec<Source>,
    /// The latest turn that this line knows.
    turn: u64,
    holds: Holds,
    /// How many notes were sent, and which of the unread ones are events.
    sent: u64,
    events: VecDeque<u64>,
    /// The note that emptied the queue. An older state does not count.
    cancelled: u64,
    /// The last control that the window has taken.
    applied: u64,
}

impl Default for WindowEnd {
    /// The page tells its limit as soon as it has its end.
    fn default() -> Self {
        let limit = crate::javascript::limits::BROWSER.host.media_tasks;
        Self {
            controls: VecDeque::new(), ended: None, films: Vec::new(), turn: 0, holds: Holds { limit, ..Holds::default() },
            sent: 0, events: VecDeque::new(), cancelled: 0, applied: 0,
        }
    }
}

impl Half for WindowEnd {
    type Heard = Order;
    type Other = PageEnd;
    fn ends() -> &'static Mutex<Ends<Self>> {
        static ENDS: Mutex<Ends<WindowEnd>> = Mutex::new(BTreeMap::new());
        &ENDS
    }
    fn elsewhere(_: Side) -> Option<Option<lines::Link>> { lines::to_window().map(Some) }
    fn arrive(&mut self, order: Order) {
        match order {
            Order::Control(id, scope, control) => self.controls.push_back((id, scope, control)),
            Order::Cancel(film) => self.controls.retain(|(_, scope, _)| scope.film != film),
            Order::End(film) => self.end(film),
            Order::Holds(holds) => {
                while self.events.front().is_some_and(|event| *event <= holds.read) { self.events.pop_front(); }
                self.holds = holds;
            }
        }
    }
}

impl WindowEnd {
    fn end(&mut self, film: Film) {
        self.turn = self.turn.max(film.turn);
        self.ended = self.ended.max(Some(film));
        self.controls.retain(|(_, scope, _)| scope.film > film);
        self.films.retain(|source| {
            let ends = source.film <= film;
            if ends { source.ended.store(true, Ordering::Release); }
            !ends
        });
    }

    fn source(&mut self, film: Film) -> Source {
        self.turn = self.turn.max(film.turn);
        if let Some(source) = self.films.iter().find(|source| source.film == film) { return source.clone(); }
        let source = Source { film, ended: Arc::new(AtomicBool::new(self.ended(film))) };
        if !source.retired() { self.films.push(source.clone()); }
        source
    }

    fn ended(&self, film: Film) -> bool { self.ended >= Some(film) }
    fn entries(&self) -> usize { self.events.len() + if self.holds.read < self.cancelled { 0 } else { self.holds.entries } }
    fn tasks(&self) -> usize { self.events.len() + if self.holds.read < self.cancelled { 0 } else { self.holds.tasks } }
}

/// The end of the window. Two of them are equal if they are of one line.
#[derive(Clone)]
pub(crate) struct WindowTasks(End<WindowEnd>, Page);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page { Listens, HasNoScripts }

impl PartialEq for WindowTasks {
    fn eq(&self, other: &Self) -> bool { self.0.line == other.0.line }
}

impl WindowTasks {
    /// A line that the window opens for the page of this side.
    pub(crate) fn open(side: Side) -> Self { Self::of(Line::next(side, By::Window)) }
    pub(crate) fn of(line: Line) -> Self { Self(End::of(line), Page::Listens) }
    /// For a page without scripts. Nobody would ever take its events.
    pub(crate) fn without_page(side: Side) -> Self { Self(End::alone(Line::next(side, By::Window)), Page::HasNoScripts) }
    pub(crate) fn line(&self) -> Line { self.0.line }

    fn note(&self, note: Note) {
        if self.1 == Page::HasNoScripts { return; }
        self.0.with(|window| window.sent += 1);
        self.0.tell(note);
    }

    /// The record that the window keeps of a film.
    pub(crate) fn source(&self, film: Film) -> Source { self.0.with(|window| window.source(film)) }
    /// A film that the window names itself.
    pub(crate) fn next_source(&self) -> Source {
        self.0.with(|window| { let film = Film::of_window(window.turn); window.source(film) })
    }

    pub(crate) fn enqueue(&self, scope: Scope, event: &'static str) -> Result<(), String> {
        self.0.with(|window| {
            if window.ended(scope.film) { return Err("Media source is retired."); }
            if self.1 == Page::HasNoScripts { return Ok(()); }
            if window.entries() >= window.holds.limit { return Err("Media task allowance reached."); }
            window.events.push_back(window.sent + 1);
            Ok(())
        })?;
        self.note(Note::Event(scope, event));
        Ok(())
    }

    /// The next control to do now. The page hears that it is done.
    pub(crate) fn take_control(&self) -> Option<(u64, Scope, Control)> {
        let (id, scope, control) = self.0.with(|window| {
            let taken = window.controls.pop_front();
            if let Some((id, ..)) = taken { window.applied = id; }
            taken
        })?;
        self.note(Note::Applied(scope.film, id));
        Some((id, scope, control))
    }

    /// For a description of the player that is made right after this.
    pub(crate) fn known(&self) -> Known { self.0.with(|window| Known { applied: window.applied, told: window.sent }) }

    pub(crate) fn has_pending(&self) -> bool { self.0.with(|window| window.entries() > 0) }
    pub(crate) fn count_tasks(&self) -> usize { self.0.with(|window| window.tasks()) }
    /// Whether the page has not read everything.
    pub(crate) fn unread(&self) -> bool { self.0.with(|window| window.holds.read < window.sent) }

    /// The player of this film has failed.
    pub(crate) fn cancel_source(&self, film: Film) {
        self.note(Note::Cancel(film));
        self.0.with(|window| {
            window.controls.retain(|(_, scope, _)| scope.film != film);
            window.events.clear();
            window.cancelled = window.sent;
        });
    }

    pub(crate) fn retire(&self, film: Film) {
        self.0.with(|window| window.end(film));
        self.note(Note::End(film));
    }
}

struct Entry {
    id: u64,
    scope: Scope,
    #[cfg(test)]
    control: Option<Control>,
    control_applied: bool,
    task: Option<Task>,
    /// The note of the window that it came with, or 0.
    note: u64,
}
struct Queue {
    line: End<PageEnd>,
    limit: usize,
    next: u64,
    entries: VecDeque<Entry>,
    /// How many of the entries have a task.
    tasks: usize,
    ended: Option<Film>,
    /// The last control of the page that nothing has made void.
    asked: Option<(Film, u64)>,
    /// What the window has heard last.
    told: Option<Holds>,
}

/// The queue, which only the thread of the page has.
#[derive(Clone)]
pub(crate) struct PageTasks(Rc<RefCell<Queue>>);

impl PageTasks {
    /// The page takes its end of a line. What has ended on an older line of
    /// the document stays so.
    pub(crate) fn open(line: Line, limit: usize, older: Option<&Self>) -> Self {
        let ended = older.and_then(|older| older.0.borrow().ended);
        let mut queue = Queue { line: End::of(line), limit, next: 0, entries: VecDeque::new(), tasks: 0, ended, asked: None, told: None };
        queue.tell();
        Self(Rc::new(RefCell::new(queue)))
    }

    /// For a page whose engine did not start: nobody else reads the inbox.
    pub(crate) fn discard(line: Line) {
        let tasks = Self::open(line, crate::javascript::limits::BROWSER.host.media_tasks, None);
        while tasks.take_task().is_some() {}
    }

    /// Every use reads the inbox first and tells the window what is left.
    fn work<T>(&self, work: impl FnOnce(&mut Queue) -> T) -> T {
        let mut queue = self.0.borrow_mut();
        queue.hear();
        let result = work(&mut queue);
        queue.tell();
        result
    }

    pub(crate) fn is_of(&self, line: Line) -> bool { self.0.borrow().line.line == line }
    pub(crate) fn enqueue(&self, scope: Scope, control: Option<Control>, task: Option<Task>) -> Result<u64, String> {
        self.work(|queue| queue.enqueue(scope, control, task))
    }
    pub(crate) fn enqueue_many(&self, scope: Scope, entries: &[(Option<Control>, Option<Task>)]) -> Result<(), String> {
        self.work(|queue| queue.enqueue_many(scope, entries))
    }
    pub(crate) fn reserve_entries(&self, count: usize) -> Result<(), String> { self.work(|queue| queue.reserve_entries(count)) }
    pub(crate) fn take_task(&self) -> Option<(u64, Scope, Task)> { self.work(|queue| queue.take_task(u64::MAX)) }
    /// A task that is not newer than the state of the player that the page has.
    pub(crate) fn take_known_task(&self, known: Known) -> Option<(u64, Scope, Task)> { self.work(|queue| queue.take_task(known.told)) }
    /// Whether the page has asked for something that the window had not done.
    pub(crate) fn asked_since(&self, film: Film, known: Known) -> bool {
        self.work(|queue| queue.asked.is_some_and(|(asked, id)| asked == film && id > known.applied))
    }
    #[cfg(test)]
    pub(crate) fn peek_pause(&self) -> Option<(u64, Scope, Instant, Duration, bool)> { self.work(|queue| queue.peek_pause()) }
    pub(crate) fn has_pending(&self) -> bool { self.work(|queue| !queue.entries.is_empty()) }
    // Upper bound captured before dispatch: includes stale/unapplied task slots.
    // A callback's later appended tasks cannot expand the caller's initial batch.
    pub(crate) fn count_tasks(&self) -> usize { self.work(|queue| queue.tasks) }
    pub(crate) fn set_limit(&self, limit: usize) { self.work(|queue| queue.limit = limit); }
    pub(crate) fn cancel_source(&self, film: Film) -> usize {
        self.work(|queue| {
            queue.line.tell(Order::Cancel(film));
            queue.cancel_source(film)
        })
    }
    pub(crate) fn ended(&self, film: Film) -> bool { self.work(|queue| queue.ended >= Some(film)) }
    pub(crate) fn retire(&self, film: Film) {
        self.work(|queue| {
            queue.ended = queue.ended.max(Some(film));
            queue.line.tell(Order::End(film));
        });
    }
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize { self.work(|queue| queue.entries.len()) }
    /// What the window would do.
    #[cfg(test)]
    pub(crate) fn take_control(&self) -> Option<(u64, Scope, Control)> { let line = self.0.borrow().line.line; WindowTasks::of(line).take_control() }
}

impl Queue {
    fn hear(&mut self) {
        let notes = self.line.with(|page| {
            let first = page.read + 1;
            page.read += page.notes.len() as u64;
            (first..).zip(std::mem::take(&mut page.notes))
        });
        for (number, note) in notes {
            match note {
                Note::Event(scope, name) => {
                    // The window has checked the limit with what it knew.
                    if self.ended < Some(scope.film) { let _ = self.push(scope, None, Some(Task::Single(name)), number); }
                }
                Note::Applied(film, id) => {
                    let found = self.entries.binary_search_by_key(&id, |entry| entry.id).ok();
                    if let Some(entry) = found.map(|index| &mut self.entries[index]).filter(|entry| entry.scope.film == film) { entry.control_applied = true; }
                }
                Note::Cancel(film) => { self.cancel_source(film); }
                Note::End(film) => self.ended = self.ended.max(Some(film)),
            }
        }
        self.prune_empty_front();
    }

    fn tell(&mut self) {
        self.prune_empty_front();
        // Without another number the queue takes nothing more.
        let entries = if self.next == u64::MAX { self.entries.len().max(self.limit) } else { self.entries.len() };
        let holds = Holds { read: self.line.with(|page| page.read), entries, tasks: self.tasks, limit: self.limit };
        if self.told.replace(holds) != Some(holds) { self.line.tell(Order::Holds(holds)); }
    }

    fn push(&mut self, scope: Scope, control: Option<Control>, task: Option<Task>, note: u64) -> Result<u64, String> {
        let id = self.next.checked_add(1).ok_or("Media control identity exhausted.")?;
        self.entries.try_reserve(1).map_err(|_| "Could not retain the media control/event entry.")?;
        self.entries.push_back(Entry { id, scope, #[cfg(test)] control, control_applied: control.is_none(), task, note });
        if control.is_some() { self.asked = Some((scope.film, id)); }
        self.tasks += usize::from(task.is_some());
        self.next = id;
        if let Some(control) = control { self.line.tell(Order::Control(id, scope, control)); }
        Ok(id)
    }

    fn enqueue(&mut self, scope: Scope, control: Option<Control>, task: Option<Task>) -> Result<u64, String> {
        if control.is_none() && task.is_none() { return Err("Media entry requires a control or event task.".into()); }
        if self.ended >= Some(scope.film) { return Err("Media source is retired.".into()); }
        if self.entries.len() >= self.limit { return Err("Media task allowance reached.".into()); }
        self.push(scope, control, task, 0)
    }

    fn reserve_entries(&mut self,count:usize)->Result<(),String> {
        let total=self.entries.len().checked_add(count).ok_or("Media queue count exhausted.")?;
        if total>self.limit {return Err("Media task allowance reached.".into());}
        self.next.checked_add(u64::try_from(count).map_err(|_|"Media queue count is not representable.")?)
            .ok_or("Media control identity exhausted.")?;
        self.entries.try_reserve(count).map_err(|_|"Could not reserve media operation tasks.".into())
    }

    /// Reserve a fixed operation's separate tasks together before its visible
    /// state changes. Their positions still represent actual enqueue order.
    fn enqueue_many(&mut self,scope:Scope,entries:&[(Option<Control>,Option<Task>)])->Result<(),String> {
        if entries.is_empty() || entries.iter().any(|(control,task)|control.is_none()&&task.is_none()) {
            return Err("Media batch requires nonempty controls or event tasks.".into());
        }
        if self.ended >= Some(scope.film) {return Err("Media source is retired.".into());}
        self.reserve_entries(entries.len())?;
        // The whole sequence was checked before any publication.
        for &(control,task) in entries {self.push(scope,control,task,0)?;}
        Ok(())
    }

    /// A task that the window sent after note `told` waits.
    fn take_task(&mut self, told: u64) -> Option<(u64, Scope, Task)> {
        // Applied entries without a task leave at the front only, so that no
        // repeated removal from the middle can turn seeks quadratic.
        if self.entries.front().is_none_or(|entry| !entry.control_applied || entry.note > told) { return None; }
        let entry = self.pop_front()?;
        let task = entry.task.expect("front pruning retains only a live event task or unapplied control");
        Some((entry.id, entry.scope, task))
    }
    #[cfg(test)]
    fn peek_pause(&self) -> Option<(u64, Scope, Instant, Duration, bool)> {
        self.entries.iter().find_map(|entry| {
            if self.ended >= Some(entry.scope.film) { return None; }
            match entry.control {
                Some(Control::Pause { issued, position }) => Some((entry.id, entry.scope, issued, position, entry.control_applied)),
                _ => None,
            }
        })
    }
    fn cancel_source(&mut self, film: Film) -> usize {
        let before = self.entries.len();
        self.asked = self.asked.filter(|(asked, _)| *asked != film);
        self.entries.retain(|entry| entry.scope.film != film);
        self.tasks = self.entries.iter().filter(|entry| entry.task.is_some()).count();
        before - self.entries.len()
    }
    fn pop_front(&mut self) -> Option<Entry> {
        let entry = self.entries.pop_front()?;
        self.tasks -= usize::from(entry.task.is_some());
        Some(entry)
    }
    fn prune_empty_front(&mut self) {
        while self.entries.front().is_some_and(|entry|
            self.ended >= Some(entry.scope.film) || entry.control_applied && entry.task.is_none()) {
            self.pop_front();
        }
    }
}

#[cfg(test)]
#[path = "media_tasks_tests.rs"]
mod tests;
