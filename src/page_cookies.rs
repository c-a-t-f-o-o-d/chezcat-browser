//! The cookies of one document, reached by number. The session with the
//! cookies of all sites stays with the window. A page holds the number of a
//! door, which opens for addresses of the document's own origin only.
//! It closes with the last owner of its number. The page sends a question
//! through its door, and a function of the window answers. Scripts wait for
//! the answer, so it does not go through the thread that draws the window.

use super::Session;
use crate::loader::numbered::{reach, Number, Numbered, Records, Side};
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
    /// Open a door of this page side for a document that comes from this address.
    pub(crate) fn door(self: &Arc<Self>, side: Side, document: Option<&HttpUrl>) -> Door {
        Door(Number::keep(side, Arc::new(Behind {
            session: self.clone(),
            origin: document.map(HttpUrl::origin),
            generation: document.and_then(|url| self.context_generation(url).ok()).unwrap_or(0),
        })))
    }
}

struct Question {
    door: u64,
    /// The address that the document has now.
    url: HttpUrl,
    /// The text of `document.cookie = text`. Without it this is a reading.
    write: Option<String>,
}

/// The cookies of a reading, or nothing after a writing.
type Answer = Result<String, String>;

#[cfg(test)]
crate::wire::wire!(struct Question { door, url, write });

/// The window side. It believes no address that a page names, and no number of
/// a door that it has opened for another one.
fn answer(side: Side, question: Question) -> Answer {
    // The cookies are read and written when the records are free again.
    let behind = reach(side, question.door, |behind: &mut Arc<Behind>| behind.clone()).ok_or("The document has no cookies any more.")?;
    let url = &question.url;
    if !behind.origin.as_ref().is_some_and(|origin| origin.owns(url)) { return Err("The address is not of the document.".into()); }
    match question.write {
        None => Ok(behind.session.document_at_context_generation(url, behind.generation)),
        Some(text) => behind.session.set_document_at_context_generation(url, &text, behind.generation).map(|()| String::new()),
    }
}

/// The page side.
fn ask(side: Side, question: Question) -> Answer {
    #[cfg(test)]
    let question = crate::wire::across(question);
    let answer = answer(side, question);
    #[cfg(test)]
    let answer = crate::wire::across(answer);
    answer
}

impl Door {
    /// The page side that this document belongs to.
    pub(crate) fn side(&self) -> Side { self.0.side() }

    /// What `document.cookie` gives at this address of the document.
    pub(crate) fn read(&self, url: &HttpUrl) -> String {
        ask(self.side(), Question { door: self.0.number(), url: url.clone(), write: None }).unwrap_or_default()
    }

    pub(crate) fn write(&self, url: &HttpUrl, text: &str) -> Result<(), String> {
        ask(self.side(), Question { door: self.0.number(), url: url.clone(), write: Some(text.into()) }).map(drop)
    }
}

#[cfg(test)]
#[path = "page_cookies_tests.rs"]
mod tests;
