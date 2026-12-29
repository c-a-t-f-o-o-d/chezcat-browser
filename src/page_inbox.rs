//! A line in one direction between a page and its window. One side can only
//! send, and the other side can only take. A new message meets one that still
//! waits in the inbox of the receiver, so the sender never sees it again and
//! nobody waits for a slow receiver.
use crate::loader::numbered::Side;
use std::sync::{Arc, Mutex, MutexGuard};

pub(crate) trait Message: Sized {
    /// This message comes while an older one waits: what waits from now on,
    /// and what nobody will read.
    fn meet(self, waiting: Self) -> (Self, Option<Self>) { (self, Some(waiting)) }

    /// What the other side gets of it on a line of this page side.
    #[cfg(test)]
    fn across(self, side: Side) -> Self;
}

type Slot<T> = Arc<Mutex<Option<T>>>;

fn open<T>(slot: &Slot<T>) -> MutexGuard<'_, Option<T>> {
    // Every change is complete before its lock ends.
    slot.lock().unwrap_or_else(|failed| failed.into_inner())
}

pub(crate) struct Sender<T> {
    slot: Slot<T>,
    #[cfg_attr(not(test), allow(dead_code))]
    side: Side,
    /// The way to an inbox in another process.
    #[cfg(test)]
    there: Option<Box<dyn Fn(T) + Send>>,
}
pub(crate) struct Inbox<T>(Slot<T>);

pub(crate) fn line<T: Message>(side: Side) -> (Sender<T>, Inbox<T>) {
    let slot = Slot::default();
    (Sender { slot: slot.clone(), side, #[cfg(test)] there: None }, Inbox(slot))
}

impl<T: Message> Sender<T> {
    #[cfg(test)]
    pub(crate) fn there(side: Side, send: impl Fn(T) + Send + 'static) -> Self { Self { slot: Slot::default(), side, there: Some(Box::new(send)) } }

    pub(crate) fn send(&self, message: T) {
        #[cfg(test)]
        if let Some(there) = &self.there { return there(message); }
        #[cfg(test)]
        let message = message.across(self.side);
        let mut slot = open(&self.slot);
        let (message, old) = match slot.take() {
            Some(waiting) => message.meet(waiting),
            None => (message, None),
        };
        *slot = Some(message);
        drop(slot);
        // Nobody waits while the old message goes.
        drop(old);
    }
}

impl<T> Inbox<T> {
    pub(crate) fn take(&self) -> Option<T> { open(&self.0).take() }
}

#[cfg(test)]
#[path = "page_inbox_tests.rs"]
mod tests;
