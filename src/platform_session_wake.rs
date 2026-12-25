//! Results wake their window with a message of their own. A page, a request or
//! a download that has something to show does not wait for a timer.
use super::*;
use std::sync::{Arc, Mutex};

/// Posted to a window when the session has results. At most one is on its way.
pub(super) const RESULT: u32 = 0x8000 + 0x49;
/// Mouse, keyboard and other input, as GetQueueStatus names them.
const INPUT_KINDS: u32 = 0x1c07;

/// The window that gets the message, for the threads that have results.
#[derive(Clone, Default)]
struct Bell(Arc<Mutex<usize>>);

impl Bell {
    fn aim(&self, hwnd: usize) { if let Ok(mut target) = self.0.lock() { *target = hwnd; } }

    /// The window goes. Nothing is posted to its number any more, which
    /// Windows can give to a window of another program.
    fn leave(&self, hwnd: usize) { if let Ok(mut target) = self.0.lock() { if *target == hwnd { *target = 0; } } }

    /// False if no window took the message. The next turn of the window finds
    /// the results then.
    fn ring(&self) -> bool {
        self.0.lock().is_ok_and(|target| *target != 0 && unsafe { PostMessageW(*target as Handle, RESULT, 0, 0) } != 0)
    }
}

std::thread_local! {
    static BELL: Bell = Bell::default();
    /// Input that waits, as Windows would tell, and what was done in which order.
    #[cfg(test)] pub(super) static TEST_INPUT: Cell<bool> = const { Cell::new(false) };
    #[cfg(test)] pub(super) static TEST_ORDER: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn aim(route: Option<Binding>) { BELL.with(|bell| bell.aim(route.map_or(0, |route| route.hwnd))); }
pub(super) fn leave(hwnd: Handle) { BELL.with(|bell| bell.leave(hwnd as usize)); }

/// What a session calls when results come.
pub(super) fn bell() -> crate::app::session::Bell {
    let bell = BELL.with(Bell::clone);
    Arc::new(move || bell.ring())
}

fn input_waits() -> bool {
    #[cfg(test)]
    if TEST_INPUT.with(Cell::get) { return true; }
    unsafe { GetQueueStatus(INPUT_KINDS) >> 16 != 0 }
}

/// Windows hands out posted messages before input and painting. Many results in
/// a row must not hold those up.
pub(super) unsafe fn results(route: Binding) {
    if input_waits() {
        // A timer comes after all input.
        #[cfg(test)]
        TEST_ORDER.with_borrow_mut(|order| order.push("input"));
        arm_scheduler();
        return;
    }
    for host in records().into_iter().filter(|host| matches!(host.owner, Owner::Main(_)) && !host.closing && host.hwnd != 0) {
        // Paints only what is waiting for it.
        if attached(host) { UpdateWindow(host.hwnd as Handle); }
        #[cfg(test)]
        TEST_ORDER.with_borrow_mut(|order| order.push("paint"));
    }
    if !attached(route) { return; }
    #[cfg(test)]
    TEST_ORDER.with_borrow_mut(|order| order.push("results"));
    poll(route);
}
