//! Bounded control and event order for the one supported authored media player.
//! The page alone keeps the queue. A line with an inbox for each side carries
//! pause, play and seek to the window at once, and the events of the window
//! and the controls that it has applied to the page. The page empties its
//! inbox before it looks at the queue, so an event of the window comes before
//! everything that the page does later.
use crate::loader::numbered::{Number, Numbered, Records, Side};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc, Mutex};
use std::time::{Duration, Instant};

/// The number of one source of a player. The next source has a higher one, so
/// each side keeps the last film that has ended, and the older ones ended too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Film(u64);

impl Film {
    pub(crate) fn new() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed) + 1)
    }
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

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct Film(number));
    wire!(struct Scope { node, film });
    wire!(enum Control { Pause { issued, position }, Seek { seconds }, Play { issued, notify_queued } });
    wire!(struct Holds { read, entries, tasks, limit });
    wire!(enum Order { Control(id, scope, control), Cancel(film), End(film), Holds(state) });
    wire!(enum Note { Event(scope, name), Applied(film, id), Cancel(film), End(film) });
}

/// The two ends of a line. The page writes only what a message to the window
/// brings, and the window only what a message to the page brings.
pub(crate) struct Ends {
    window: WindowEnd,
    page: PageEnd,
}

#[derive(Default)]
struct PageEnd {
    notes: VecDeque<Note>,
    /// How many of them the page has read.
    read: u64,
}

#[derive(Default)]
struct WindowEnd {
    controls: VecDeque<(u64, Scope, Control)>,
    /// The last film that has ended.
    ended: Option<Film>,
    films: Vec<Source>,
    holds: Holds,
    /// How many notes were sent, and which of the unread ones are events.
    sent: u64,
    events: VecDeque<u64>,
    /// The note that emptied the queue. An older state does not count.
    cancelled: u64,
}

impl WindowEnd {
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

    fn end(&mut self, film: Film) {
        self.ended = self.ended.max(Some(film));
        self.controls.retain(|(_, scope, _)| scope.film > film);
        self.films.retain(|source| {
            let ends = source.film <= film;
            if ends { source.ended.store(true, Ordering::Release); }
            !ends
        });
    }

    fn ended(&self, film: Film) -> bool { self.ended >= Some(film) }
    fn entries(&self) -> usize { self.events.len() + if self.holds.read < self.cancelled { 0 } else { self.holds.entries } }
    fn tasks(&self) -> usize { self.events.len() + if self.holds.read < self.cancelled { 0 } else { self.holds.tasks } }
}

impl Ends {
    fn new(limit: usize) -> Self {
        Self { window: WindowEnd { holds: Holds { limit, ..Holds::default() }, ..WindowEnd::default() }, page: PageEnd::default() }
    }

    fn order(&mut self, order: Order) {
        #[cfg(test)]
        let order = crate::wire::across(order);
        self.window.arrive(order);
    }

    fn note(&mut self, note: Note) {
        #[cfg(test)]
        let note = crate::wire::across(note);
        self.window.sent += 1;
        self.page.notes.push_back(note);
    }
}

impl Numbered for Ends {
    fn records() -> &'static Mutex<Records<Self>> {
        static LINES: Mutex<Records<Ends>> = Mutex::new(Records::new());
        &LINES
    }
    #[cfg(test)]
    fn sample() -> Self { Self::new(1) }
}

/// The number of a line, by which the other side finds its end.
pub(crate) type Tasks = Number<Ends>;

impl Number<Ends> {
    #[cfg(test)]
    pub(crate) fn new(limit: usize) -> Self { Self::of_page(Side::TEST, limit) }
    pub(crate) fn of_page(side: Side, limit: usize) -> Self { Self::keep(side, Ends::new(limit)) }
}

/// The end of the window.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct WindowTasks(Tasks, Page);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page { Listens, HasNoScripts }

impl WindowTasks {
    pub(crate) fn of(line: Tasks) -> Self { Self(line, Page::Listens) }
    /// For a page without scripts. Nobody would ever take its events.
    pub(crate) fn without_page(side: Side) -> Self { Self(Tasks::of_page(side, 0), Page::HasNoScripts) }
    pub(crate) fn line(&self) -> &Tasks { &self.0 }

    /// The record that the window keeps of a film.
    pub(crate) fn source(&self, film: Film) -> Source {
        self.0.with(|ends| {
            let window = &mut ends.window;
            if let Some(source) = window.films.iter().find(|source| source.film == film) { return source.clone(); }
            let source = Source { film, ended: Arc::new(AtomicBool::new(window.ended(film))) };
            if !source.retired() { window.films.push(source.clone()); }
            source
        })
    }

    pub(crate) fn enqueue(&self, scope: Scope, event: &'static str) -> Result<(), String> {
        self.0.with(|ends| {
            let window = &mut ends.window;
            if window.ended(scope.film) { return Err("Media source is retired.".into()); }
            if self.1 == Page::HasNoScripts { return Ok(()); }
            if window.entries() >= window.holds.limit { return Err("Media task allowance reached.".into()); }
            window.events.push_back(window.sent + 1);
            ends.note(Note::Event(scope, event));
            Ok(())
        })
    }

    /// The next control to do now. The page hears that it is done.
    pub(crate) fn take_control(&self) -> Option<(u64, Scope, Control)> {
        self.0.with(|ends| {
            let (id, scope, control) = ends.window.controls.pop_front()?;
            ends.note(Note::Applied(scope.film, id));
            Some((id, scope, control))
        })
    }

    pub(crate) fn has_pending(&self) -> bool { self.0.with(|ends| ends.window.entries() > 0) }
    pub(crate) fn count_tasks(&self) -> usize { self.0.with(|ends| ends.window.tasks()) }
    /// Whether the page has not read everything.
    pub(crate) fn unread(&self) -> bool { self.0.with(|ends| ends.window.holds.read < ends.window.sent) }

    /// The player of this film has failed.
    pub(crate) fn cancel_source(&self, film: Film) {
        self.0.with(|ends| {
            ends.note(Note::Cancel(film));
            let window = &mut ends.window;
            window.controls.retain(|(_, scope, _)| scope.film != film);
            window.events.clear();
            window.cancelled = window.sent;
        });
    }

    pub(crate) fn retire(&self, film: Film) {
        self.0.with(|ends| {
            ends.window.end(film);
            ends.note(Note::End(film));
        });
    }
}

struct Entry {
    id: u64,
    scope: Scope,
    #[cfg(test)]
    control: Option<Control>,
    control_applied: bool,
    task: Option<Task>,
}
struct Queue {
    line: Tasks,
    limit: usize,
    next: u64,
    entries: VecDeque<Entry>,
    /// How many of the entries have a task.
    tasks: usize,
    ended: Option<Film>,
    /// What the window has heard last.
    told: Option<Holds>,
}

/// The queue, which only the thread of the page has.
#[derive(Clone)]
pub(crate) struct PageTasks(Rc<RefCell<Queue>>);

impl PageTasks {
    /// The page takes its end of a line. What has ended on an older line of
    /// the document stays so.
    pub(crate) fn open(line: Tasks, limit: usize, older: Option<&Self>) -> Self {
        let ended = older.and_then(|older| older.0.borrow().ended);
        Self(Rc::new(RefCell::new(Queue { line, limit, next: 0, entries: VecDeque::new(), tasks: 0, ended, told: None })))
    }

    /// For a page whose engine did not start: nobody else reads the inbox.
    pub(crate) fn discard(line: Tasks) {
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

    pub(crate) fn is_of(&self, line: &Tasks) -> bool { self.0.borrow().line == *line }
    pub(crate) fn enqueue(&self, scope: Scope, control: Option<Control>, task: Option<Task>) -> Result<u64, String> {
        self.work(|queue| queue.enqueue(scope, control, task))
    }
    pub(crate) fn enqueue_many(&self, scope: Scope, entries: &[(Option<Control>, Option<Task>)]) -> Result<(), String> {
        self.work(|queue| queue.enqueue_many(scope, entries))
    }
    pub(crate) fn reserve_entries(&self, count: usize) -> Result<(), String> { self.work(|queue| queue.reserve_entries(count)) }
    pub(crate) fn take_task(&self) -> Option<(u64, Scope, Task)> { self.work(Queue::take_task) }
    #[cfg(test)]
    pub(crate) fn peek_pause(&self) -> Option<(u64, Scope, Instant, Duration, bool)> { self.work(|queue| queue.peek_pause()) }
    pub(crate) fn has_pending(&self) -> bool { self.work(|queue| !queue.entries.is_empty()) }
    // Upper bound captured before dispatch: includes stale/unapplied task slots.
    // A callback's later appended tasks cannot expand the caller's initial batch.
    pub(crate) fn count_tasks(&self) -> usize { self.work(|queue| queue.tasks) }
    pub(crate) fn set_limit(&self, limit: usize) { self.work(|queue| queue.limit = limit); }
    pub(crate) fn cancel_source(&self, film: Film) -> usize {
        self.work(|queue| {
            queue.line.with(|ends| ends.order(Order::Cancel(film)));
            queue.cancel_source(film)
        })
    }
    pub(crate) fn ended(&self, film: Film) -> bool { self.work(|queue| queue.ended >= Some(film)) }
    pub(crate) fn retire(&self, film: Film) {
        self.work(|queue| {
            queue.ended = queue.ended.max(Some(film));
            queue.line.with(|ends| ends.order(Order::End(film)));
        });
    }
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize { self.work(|queue| queue.entries.len()) }
    /// What the window would do.
    #[cfg(test)]
    pub(crate) fn take_control(&self) -> Option<(u64, Scope, Control)> { WindowTasks::of(self.0.borrow().line.clone()).take_control() }
}

impl Queue {
    fn hear(&mut self) {
        let notes = self.line.with(|ends| {
            ends.page.read += ends.page.notes.len() as u64;
            std::mem::take(&mut ends.page.notes)
        });
        for note in notes {
            match note {
                Note::Event(scope, name) => {
                    // The window has checked the limit with what it knew.
                    if self.ended < Some(scope.film) { let _ = self.push(scope, None, Some(Task::Single(name))); }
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
        let (tasks, limit, told) = (self.tasks, self.limit, self.told);
        self.told = self.line.with(|ends| {
            let holds = Holds { read: ends.page.read, entries, tasks, limit };
            if told != Some(holds) { ends.order(Order::Holds(holds)); }
            Some(holds)
        });
    }

    fn push(&mut self, scope: Scope, control: Option<Control>, task: Option<Task>) -> Result<u64, String> {
        let id = self.next.checked_add(1).ok_or("Media control identity exhausted.")?;
        self.entries.try_reserve(1).map_err(|_| "Could not retain the media control/event entry.")?;
        self.entries.push_back(Entry { id, scope, #[cfg(test)] control, control_applied: control.is_none(), task });
        self.tasks += usize::from(task.is_some());
        self.next = id;
        if let Some(control) = control { self.line.with(|ends| ends.order(Order::Control(id, scope, control))); }
        Ok(id)
    }

    fn enqueue(&mut self, scope: Scope, control: Option<Control>, task: Option<Task>) -> Result<u64, String> {
        if control.is_none() && task.is_none() { return Err("Media entry requires a control or event task.".into()); }
        if self.ended >= Some(scope.film) { return Err("Media source is retired.".into()); }
        if self.entries.len() >= self.limit { return Err("Media task allowance reached.".into()); }
        self.push(scope, control, task)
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
        for &(control,task) in entries {self.push(scope,control,task)?;}
        Ok(())
    }

    fn take_task(&mut self) -> Option<(u64, Scope, Task)> {
        // Applied entries without a task leave at the front only, so that no
        // repeated removal from the middle can turn seeks quadratic.
        if !self.entries.front()?.control_applied { return None; }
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
