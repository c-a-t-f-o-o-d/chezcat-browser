//! Room for pages whose elements are nested deeply. Layout calls itself for
//! each level. A page with more levels than every caller has stack for is laid
//! out on a thread whose stack grows with its levels. Memory is taken from the
//! system only for what is used. Where even that stack ends, layout leaves the
//! content out and reports the limit.
use super::*;

/// Levels that fit on the stack of every thread that lays pages out.
pub(super) const ORDINARY: usize = 120;
/// More than one level takes in a build without optimization.
const LEVEL: usize = 16 * 1024;
/// Kept at the end of a stack, for the content of the last level.
const RESERVE: usize = 1024 * 1024;
const LARGEST: usize = 256 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(super) struct Room {
    /// Levels of the document, for the price of walks through ancestors.
    levels: usize,
    /// Levels to place, and the lowest address that the stack may reach.
    allowed: usize,
    floor: usize,
}

impl Room {
    /// The place on the stack that the caller has reached.
    fn here() -> usize {
        let at = 0u8;
        std::hint::black_box(&raw const at).addr()
    }

    /// Steps from a node to the document at most.
    pub(super) fn steps(&self) -> usize { self.levels.max(128) }
}

impl Engine<'_> {
    pub(super) fn too_deep(&self, depth: usize) -> bool {
        depth > self.room.allowed || Room::here() < self.room.floor
    }
}

/// What each node takes from the ancestors around it, found once for each. The
/// value of a node follows from its parent and the value of the parent.
pub(super) fn from_ancestors<T: Copy>(count: usize, parent: impl Fn(usize) -> Option<usize>, own: impl Fn(usize, Option<(usize, T)>) -> T) -> Vec<T> {
    let mut known: Vec<Option<T>> = vec![None; count];
    let mut open = Vec::new();
    for node in 0..count {
        let mut next = Some(node);
        while let Some(node) = next.filter(|&node| known[node].is_none() && open.len() <= count) {
            next = parent(node);
            open.push((node, next));
        }
        while let Some((node, parent)) = open.pop() {
            known[node] = Some(own(node, parent.and_then(|parent| Some((parent, known[parent]?)))));
        }
    }
    known.into_iter().map(|value| value.expect("Every node was visited.")).collect()
}

/// The positioned box around each node, and whether it stays with the window.
#[derive(Clone, Copy)]
pub(super) struct Around {
    pub(super) layer: usize,
    pub(super) fixed: bool,
}

impl Engine<'_> {
    /// Known for deep pages, so that not every box walks to the root.
    pub(super) fn find_surroundings(&mut self) {
        if self.room.levels <= ORDINARY { return; }
        let transforms = self.layout.computed_properties.has_transform_geometry();
        let found = from_ancestors(self.parents.len(), |node| self.parents[node], |node, parent: Option<(usize, (usize, Option<bool>))>| {
            let (layer, fixed) = parent.map_or((0, None), |(_, around)| around);
            let position = self.styles[node].position;
            // The outermost box that fixes or holds its content decides.
            let own = if position == Position::Fixed { Some(true) }
                else if transforms && self.transform_establishes_cb(node) { Some(false) } else { None };
            (if position == Position::Static { layer } else { node + 1 }, fixed.or(own))
        });
        self.around = found.into_iter().map(|(layer, fixed)| Around { layer, fixed: fixed.unwrap_or(false) }).collect();
    }
}

/// How many levels to place, and how large a stack may be.
fn most() -> (usize, usize) {
    #[cfg(test)]
    return tests::LESS.get();
    #[cfg(not(test))]
    (usize::MAX, LARGEST)
}

/// The number of levels of a document, without its root.
fn levels(doc: &Document) -> usize {
    if doc.nodes.len() <= ORDINARY { return doc.nodes.len(); }
    let mut seen = vec![false; doc.nodes.len()];
    let (mut open, mut deepest) = (vec![(0, 0)], 0);
    while let Some((node, level)) = open.pop() {
        if std::mem::replace(&mut seen[node], true) { continue; }
        deepest = deepest.max(level);
        open.extend(doc.nodes[node].children.iter().filter(|&&child| child < seen.len()).map(|&child| (child, level + 1)));
    }
    deepest
}

/// Run a layout with a stack that has room for all levels of the document.
pub(super) fn with_room<J: Send, T: Send>(doc: &Document, job: J, work: impl FnOnce(J, Room) -> T + Send + Copy) -> T {
    let levels = levels(doc);
    if levels <= ORDINARY { return work(job, Room { levels, allowed: usize::MAX, floor: 0 }); }
    let (allowed, largest) = most();
    let size = levels.saturating_mul(LEVEL).saturating_add(2 * RESERVE).min(largest);
    let mut job = Some(job);
    let borrowed = &mut job;
    #[cfg(test)]
    let limits = tests::Carried::of_this_thread();
    let result = std::thread::scope(|scope| {
        let run = move || {
            #[cfg(test)]
            limits.take_over();
            let start = Room::here();
            let result = work(borrowed.take().expect("A layout runs once."), Room { levels, allowed, floor: start.saturating_sub(size - RESERVE) });
            #[cfg(test)]
            tests::used_from(start);
            #[cfg(test)]
            let result = (result, tests::Carried::of_this_thread());
            result
        };
        match std::thread::Builder::new().name("deep-page".into()).stack_size(size).spawn_scoped(scope, run) {
            Ok(thread) => Some(thread.join().unwrap_or_else(|reason| std::panic::resume_unwind(reason))),
            Err(_) => None,
        }
    });
    #[cfg(test)]
    let result = result.map(|(result, limits)| { limits.take_over(); result });
    // Without a thread, the levels that fit here are shown.
    result.unwrap_or_else(|| work(job.take().expect("The thread did not start."), Room { levels, allowed: ORDINARY, floor: 0 }))
}

#[cfg(test)]
#[path = "layout_depth_tests.rs"]
pub(super) mod tests;
