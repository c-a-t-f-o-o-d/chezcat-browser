//! The cookies of one document, reached by number. The session with the
//! cookies of all sites stays with the window. A page holds the number of a
//! door, which opens for addresses of the document's own origin only.
//! It closes with the last owner of its number.

use super::Session;
use crate::loader::numbered::{Number, Numbered, Records};
use crate::url::{HttpUrl, Origin};
use std::sync::{Arc, Mutex};

struct Behind {
    session: Arc<Session>,
    /// There is none for a local document, which has no cookies.
    origin: Option<Origin>,
    /// Of the time when the document came. A document that is older than the
    /// last clearing of its site has no cookies any more.
    generation: u64,
}

impl Numbered for Arc<Behind> {
    fn records() -> &'static Mutex<Records<Self>> {
        static DOORS: Mutex<Records<Arc<Behind>>> = Mutex::new(Records::new());
        &DOORS
    }
    #[cfg(test)]
    fn sample() -> Self { Self::new(Behind { session: Arc::default(), origin: None, generation: 0 }) }
}

/// The number of a door.
#[derive(Debug)]
pub(crate) struct Door(Number<Arc<Behind>>);
#[cfg(test)]
crate::wire::wire!(struct Door(number));

impl Session {
    /// Open a door for a document that comes from this address.
    pub(crate) fn door(self: &Arc<Self>, document: Option<&HttpUrl>) -> Door {
        Door(Number::keep(Arc::new(Behind {
            session: self.clone(),
            origin: document.map(HttpUrl::origin),
            generation: document.and_then(|url| self.context_generation(url).ok()).unwrap_or(0),
        })))
    }
}

impl Door {
    fn behind(&self, url: &HttpUrl) -> Option<Arc<Behind>> {
        // The cookies are read and written when the records are free again.
        let behind = self.0.with(|behind| behind.clone());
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

#[cfg(test)]
#[path = "page_cookies_tests.rs"]
mod tests;
