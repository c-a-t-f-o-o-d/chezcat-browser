//! What the user does with a page, as far as selectors can ask for it: which
//! element is pressed, and whether the place of the focus is to be shown.
//! https://html.spec.whatwg.org/multipage/semantics-other.html#selector-active
//! https://www.w3.org/TR/selectors-4/#the-focus-visible-pseudo
use super::{Document, NativeNode};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

/// The state that selectors have asked for. What nobody asked for is `None`,
/// so its changes need no new styles.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Followed { pressed: Option<Option<usize>>, shown: Option<bool> }

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum By { Pointer, Key }

#[derive(Debug, Default)]
pub(crate) struct UserAction {
    pressed: NativeNode,
    /// The pressed element and all that hold it, from the inside out. When a
    /// script takes the inner ones away, the others stay pressed.
    held: Mutex<Vec<usize>>,
    /// A key presses the element, so the press ends with the focus.
    by_key: AtomicBool,
    shown: AtomicBool,
    /// The user has pointed since the last key. A new page counts as one that
    /// is used with the keyboard.
    points: AtomicBool,
    asked: Arc<Asked>,
}

/// Copies of a document share this, because their styles come back to it.
#[derive(Debug, Default)]
struct Asked { pressed: AtomicBool, shown: AtomicBool }

impl UserAction {
    pub(crate) fn pressed(&self) -> Option<usize> { self.pressed.get() }
    /// Whether an element with the focus is to look like it.
    pub(crate) fn focus_shown(&self) -> bool { self.shown.load(Relaxed) }
    pub(crate) fn points(&self) -> bool { self.points.load(Relaxed) }

    /// The pressed element, for a selector.
    pub(crate) fn ask_pressed(&self) -> Option<usize> { self.asked.pressed.store(true, Relaxed); self.pressed() }
    /// Whether the focus is to be shown, for a selector.
    pub(crate) fn ask_shown(&self) -> bool { self.asked.shown.store(true, Relaxed); self.focus_shown() }

    pub(crate) fn followed(&self) -> Followed {
        Followed {
            pressed: self.asked.pressed.load(Relaxed).then(|| self.pressed()),
            shown: self.asked.shown.load(Relaxed).then(|| self.focus_shown()),
        }
    }

    /// The same state for a copy of the document.
    pub(crate) fn copy(&self) -> Self {
        let copy = Self { asked: self.asked.clone(), ..Self::default() };
        copy.pressed.set(self.pressed());
        copy.shown.store(self.focus_shown(), Relaxed);
        copy.points.store(self.points(), Relaxed);
        copy
    }

    /// Show or hide the place of the focus. Tells whether styles can change.
    pub(crate) fn show_focus(&self, shown: bool) -> bool {
        self.shown.swap(shown, Relaxed) != shown && self.asked.shown.load(Relaxed)
    }

    /// The user points, or uses the keyboard.
    pub(crate) fn note_pointing(&self, points: bool) { self.points.store(points, Relaxed); }
}

impl Document {
    /// The user presses an element, or lets go. Tells whether styles can change.
    pub(crate) fn press(&self, node: Option<usize>, by: By) -> bool {
        let action = &self.user_action;
        let mut held = action.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.clear();
        held.extend(node.into_iter().flat_map(|node| self.nodes.ancestors(node)));
        action.by_key.store(node.is_some() && by == By::Key, Relaxed);
        self.set_pressed(node)
    }

    fn set_pressed(&self, node: Option<usize>) -> bool {
        let action = &self.user_action;
        let before = action.pressed();
        action.pressed.set(node);
        before != node && action.asked.pressed.load(Relaxed)
    }

    /// The focus moves, which ends a press with a key.
    pub(crate) fn release_key(&self) -> bool { self.user_action.by_key.load(Relaxed) && self.press(None, By::Key) }

    /// Elements have left the document.
    pub(crate) fn follow_pressed(&self) -> bool {
        let action = &self.user_action;
        if action.pressed().is_none_or(|node| self.nodes.connected(node)) { return false; }
        let mut held = action.held.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = held.iter().position(|&node| self.nodes.connected(node)).unwrap_or(held.len());
        held.drain(..kept);
        self.set_pressed(held.first().copied().filter(|&node| node != 0))
    }
}

#[cfg(test)]
#[path = "html_user_action_tests.rs"]
mod tests;
