//! The cookies of one document, reached by number. The session with the
//! cookies of all sites stays with the window. A page holds the number of a
//! door, which opens for addresses of the document's own origin only.

use super::Session;
use crate::url::{HttpUrl, Origin};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

struct Behind {
    session: Arc<Session>,
    /// There is none for a local document, which has no cookies.
    origin: Option<Origin>,
    /// Of the time when the document came. A document that is older than the
    /// last clearing of its site has no cookies any more.
    generation: u64,
}

struct Doors { last: u64, open: BTreeMap<u64, Arc<Behind>> }
static DOORS: Mutex<Doors> = Mutex::new(Doors { last: 0, open: BTreeMap::new() });

fn doors() -> MutexGuard<'static, Doors> { DOORS.lock().unwrap_or_else(PoisonError::into_inner) }

/// The number of a door. It closes with its last owner, and no number is used
/// twice.
#[derive(Debug)]
pub(crate) struct Door(u64);

impl Session {
    /// Open a door for a document that comes from this address.
    pub(crate) fn door(self: &Arc<Self>, document: Option<&HttpUrl>) -> Door {
        let behind = Arc::new(Behind {
            session: self.clone(),
            origin: document.map(HttpUrl::origin),
            generation: document.and_then(|url| self.context_generation(url).ok()).unwrap_or(0),
        });
        let mut doors = doors();
        doors.last += 1;
        let number = doors.last;
        doors.open.insert(number, behind);
        Door(number)
    }
}

impl Door {
    fn behind(&self, url: &HttpUrl) -> Option<Arc<Behind>> {
        let behind = doors().open.get(&self.0).cloned()?;
        behind.origin.as_ref().is_some_and(|origin| origin.owns(url)).then_some(behind)
    }

    /// What `document.cookie` gives at this address of the document.
    pub(crate) fn read(&self, url: &HttpUrl) -> String {
        self.behind(url).map_or_else(String::new, |behind|
            behind.session.document_at_context_generation(url, behind.generation))
    }

    pub(crate) fn write(&self, url: &HttpUrl, text: &str) -> Result<(), String> {
        let behind = self.behind(url).ok_or("The address is not of the document.")?;
        behind.session.set_document_at_context_generation(url, text, behind.generation)
    }
}

impl Drop for Door {
    // The session can go with its last door, after the lock is free again.
    fn drop(&mut self) {
        let behind = doors().open.remove(&self.0);
        drop(behind);
    }
}

#[cfg(test)]
#[path = "page_cookies_tests.rs"]
mod tests;
