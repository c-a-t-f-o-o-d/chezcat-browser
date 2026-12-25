//! Counts the memory that one thread holds while a robustness target runs.
//!
//! Test builds route every allocation through this counter. A thread that has
//! not asked for a measurement pays one thread-local read per allocation and
//! nothing else. Memory that a target allocates on other threads is not seen.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static HELD: Cell<usize> = const { Cell::new(0) };
    static MOST: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn taken(bytes: usize) {
    // A thread that is ending has no counters left; it is not being measured.
    let _ = COUNTING.try_with(|counting| {
        if counting.get() {
            let held = HELD.get().saturating_add(bytes);
            HELD.set(held);
            if held > MOST.get() {
                MOST.set(held);
            }
        }
    });
}

fn given_back(bytes: usize) {
    let _ = COUNTING.try_with(|counting| {
        if counting.get() {
            // Memory taken before the measurement began may be given back in it.
            HELD.set(HELD.get().saturating_sub(bytes));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let memory = unsafe { System.alloc(layout) };
        if !memory.is_null() {
            taken(layout.size());
        }
        memory
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let memory = unsafe { System.alloc_zeroed(layout) };
        if !memory.is_null() {
            taken(layout.size());
        }
        memory
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        unsafe { System.dealloc(memory, layout) };
        given_back(layout.size());
    }

    unsafe fn realloc(&self, memory: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let moved = unsafe { System.realloc(memory, layout, size) };
        if !moved.is_null() {
            if size >= layout.size() {
                taken(size - layout.size());
            } else {
                given_back(layout.size() - size);
            }
        }
        moved
    }
}

/// Stops the measurement of this thread, also when the measured code panics.
struct Measuring;

impl Drop for Measuring {
    fn drop(&mut self) {
        COUNTING.set(false);
    }
}

/// Runs `work` and returns its result with the most bytes that this thread
/// held at one time during it, beyond what it held before.
pub(crate) fn measure<Result>(work: impl FnOnce() -> Result) -> (Result, usize) {
    HELD.set(0);
    MOST.set(0);
    COUNTING.set(true);
    let measuring = Measuring;
    let result = work();
    drop(measuring);
    (result, MOST.get())
}
