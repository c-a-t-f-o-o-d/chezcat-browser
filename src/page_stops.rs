//! Stops cross from the window to the page as numbers. The page side keeps
//! the signals that its scripts and layouts look at, and finds them by number.
use crate::javascript::ExecutionInterrupt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// What the window ends. A stop does not wait behind the commands: it can
/// reach the page before the command that it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    /// Everything of one generation of a document.
    Document(u64),
    /// The turn that runs when this comes, unless the window sent it after
    /// this sequence. Later turns go on.
    Running(u64),
    /// One command that the window no longer wants.
    Command(u64),
    /// Repaints up to this sequence that nobody will see.
    Paints(u64),
    /// Views up to this number, which the window shows no more. Inputs that
    /// were for one of them have lost their target.
    Views(u64),
    /// Permissions up to this number to fill in a password.
    Fills(u64),
    /// What the page may do from now on without a command.
    Leave(Leave),
}

/// The turns that a page starts itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Turns {
    /// The page waits, for example while its replacement loads.
    #[default]
    None,
    /// The events that end the start of a document, but no timer yet.
    Start,
    All,
}

/// What one generation of a document may do of its own accord. The numbers
/// count since the start of the page thread, so a window that takes no results
/// gets no more than a few of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Leave {
    pub generation: u64,
    pub turns: Turns,
    /// The last turn that it may start.
    pub last_turn: u64,
    /// The last batch of requests to the browser that it may send.
    pub last_batch: u64,
}

#[cfg(test)]
crate::wire::wire!(enum Stop { Document(generation), Running(through), Command(sequence), Paints(through), Views(through), Fills(through), Leave(leave) });
#[cfg(test)]
crate::wire::wire!(enum Turns { None, Start, All });
#[cfg(test)]
crate::wire::wire!(struct Leave { generation, turns, last_turn, last_batch });

/// The signals of one page thread.
#[derive(Default)]
pub(super) struct Stops {
    /// The turn that a stop would reach now, and the last command that the
    /// page had when it began. Both are zero between two turns.
    running: Mutex<(u64, u64)>,
    leave: Mutex<Leave>,
    /// How often the page thread has looked for something to do.
    #[cfg(test)]
    looks: AtomicU64,
    turns: Arc<AtomicU64>,
    paints: AtomicU64,
    views: AtomicU64,
    fills: AtomicU64,
    documents: Mutex<Signals>,
    commands: Mutex<Signals>,
}

/// Numbers only grow, so one signal is current and the older ones have ended.
#[derive(Default)]
struct Signals {
    current: Option<(u64, ExecutionInterrupt)>,
    /// Stops of numbers that have not arrived yet.
    early: Vec<u64>,
}

impl Signals {
    fn stop(&mut self, number: u64) {
        match &self.current {
            Some((current, signal)) if *current == number => signal.cancel(),
            Some((current, _)) if *current > number => {}
            _ => if !self.early.contains(&number) { self.early.push(number) },
        }
    }

    /// The signal of a number. A new number ends the one before it.
    fn signal(&mut self, number: u64) -> ExecutionInterrupt {
        if let Some((current, signal)) = &self.current {
            if *current == number { return signal.clone(); }
            if *current > number {
                let ended = ExecutionInterrupt::new();
                ended.cancel();
                return ended;
            }
            signal.cancel();
        }
        let signal = ExecutionInterrupt::new();
        if self.early.contains(&number) { signal.cancel(); }
        self.early.retain(|early| *early > number);
        self.current = Some((number, signal.clone()));
        signal
    }

    fn stopped(&self, number: u64) -> bool {
        match &self.current {
            Some((current, signal)) if *current == number => signal.is_cancelled(),
            Some((current, _)) if *current > number => true,
            _ => self.early.contains(&number),
        }
    }
}

fn held<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is complete before its lock ends.
    slot.lock().unwrap_or_else(|failed| failed.into_inner())
}

/// The end of the window, which can only send.
#[derive(Clone)]
pub(super) struct StopSender {
    page: Arc<Stops>,
    /// The way to a page in another process. What `page` shows is empty then.
    #[cfg(test)]
    there: Option<Arc<crate::loader::page_process::lines::Speaker>>,
}

impl StopSender {
    pub(super) fn send(&self, stop: Stop) {
        #[cfg(test)]
        if let Some(there) = &self.there {
            there.say(&stop);
            return;
        }
        #[cfg(test)]
        let stop = crate::wire::across(stop);
        self.page.arrive(stop);
    }

    /// The page side, for tests that look at it or prepare it.
    #[cfg(test)]
    pub(super) fn page(&self) -> &Stops { &self.page }

    #[cfg(test)]
    pub(super) fn there(page: crate::loader::page_process::lines::Speaker) -> Self { Self { page: Arc::default(), there: Some(Arc::new(page)) } }
}

/// For the page thread.
impl Stops {
    pub(super) fn line() -> (StopSender, Arc<Self>) {
        let page = Arc::new(Self::default());
        (StopSender { page: page.clone(), #[cfg(test)] there: None }, page)
    }

    fn arrive(&self, stop: Stop) {
        match stop {
            Stop::Document(generation) => held(&self.documents).stop(generation),
            Stop::Command(sequence) => held(&self.commands).stop(sequence),
            Stop::Running(through) => {
                let (turn, command) = *held(&self.running);
                if command <= through { self.stop_turns(turn); }
            }
            Stop::Paints(through) => { self.paints.fetch_max(through, Ordering::AcqRel); }
            Stop::Views(through) => { self.views.fetch_max(through, Ordering::AcqRel); }
            Stop::Fills(through) => { self.fills.fetch_max(through, Ordering::AcqRel); }
            Stop::Leave(leave) => *held(&self.leave) = leave,
        }
    }

    pub(super) fn leave(&self) -> Leave {
        #[cfg(test)]
        self.looks.fetch_add(1, Ordering::Relaxed);
        *held(&self.leave)
    }

    #[cfg(test)]
    pub(super) fn looks(&self) -> u64 { self.looks.load(Ordering::Relaxed) }

    /// End the turns up to this one.
    pub(super) fn stop_turns(&self, through: u64) { self.turns.fetch_max(through, Ordering::AcqRel); }

    #[cfg(test)]
    pub(super) fn running(&self) -> u64 { held(&self.running).0 }

    /// Whether a turn runs that nothing has stopped.
    #[cfg(test)]
    pub(super) fn runs_on(&self) -> bool { self.running() > self.turns.load(Ordering::Acquire) }

    /// A turn begins that comes after this command.
    pub(super) fn run(&self, turn: u64, command: u64) { *held(&self.running) = (turn, command); }

    pub(super) fn rest(&self) { self.run(0, 0); }

    pub(super) fn document(&self, generation: u64) -> ExecutionInterrupt { held(&self.documents).signal(generation) }

    pub(super) fn document_stopped(&self, generation: u64) -> bool { held(&self.documents).stopped(generation) }

    /// The signal of a command, to be asked for once its turn has come.
    pub(super) fn command(&self, sequence: u64) -> ExecutionInterrupt { held(&self.commands).signal(sequence) }

    pub(super) fn turn(&self, signal: &ExecutionInterrupt, turn: u64) -> ExecutionInterrupt {
        signal.for_turn(&self.turns, turn)
    }

    pub(super) fn views_left(&self) -> u64 { self.views.load(Ordering::Acquire) }

    pub(super) fn fill_is_allowed(&self, number: u64) -> bool { number > self.fills.load(Ordering::Acquire) }

    pub(super) fn paint_is_obsolete(&self, sequence: u64) -> bool { sequence <= self.paints.load(Ordering::Acquire) }
}

#[cfg(test)]
#[path = "page_stops_tests.rs"]
mod tests;
