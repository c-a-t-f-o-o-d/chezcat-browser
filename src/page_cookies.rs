//! The cookies of one document, reached by number. The session with the
//! cookies of all sites stays with the window. A page holds the number of a
//! door, which opens for addresses of the document's own origin only.
//! It closes with the owner of its number. The page sends a question
//! through its door, and a function of the window answers. Scripts wait for
//! the answer, so it does not go through the thread that draws the window.

use super::Session;
use crate::loader::numbered::{reach, Numbered, Owned, Records, Side};
use crate::url::{HttpUrl, Origin};
use std::sync::{Arc, Mutex};
#[cfg(test)]
use crate::loader::page_process::lines::{self, Link};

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
    fn elsewhere(_: Side) -> Option<Option<Link>> { lines::to_window().map(Some) }
    #[cfg(test)]
    fn sample() -> Self { Self::new(Behind { session: Arc::default(), origin: None, generation: 0 }) }
}

/// The number of a door.
#[derive(Debug)]
pub(crate) struct Door(Owned<Arc<Behind>>);
#[cfg(test)]
crate::wire::wire!(struct Door(number));

impl Session {
    /// Open a door of this page side for a document that comes from this address.
    pub(crate) fn door(self: &Arc<Self>, side: Side, document: Option<&HttpUrl>) -> Door {
        Door(Owned::keep(side, Arc::new(Behind {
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
    if let Some(window) = lines::to_window() { return there::ask(&window, &question); }
    #[cfg(test)]
    let question = crate::wire::across(question);
    let answer = answer(side, question);
    #[cfg(test)]
    let answer = crate::wire::across(answer);
    answer
}

/// The questions of a page in its page process.
#[cfg(test)]
pub(super) mod there {
    use super::*;
    use crate::wire::Wire;
    use std::collections::BTreeMap;
    use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, PoisonError};

    /// Who waits for the answer with a number.
    static WAITING: Mutex<BTreeMap<u64, mpsc::Sender<Answer>>> = Mutex::new(BTreeMap::new());

    pub(super) fn ask(window: &Link, question: &Question) -> Answer {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let number = LAST.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = mpsc::channel();
        WAITING.lock().unwrap_or_else(PoisonError::into_inner).insert(number, answer);
        window.post(lines::COOKIES, |out| { number.write(out); question.write(out); });
        // Without its window this process ends.
        answered.recv().unwrap_or_else(|_| Err("The window has gone.".into()))
    }

    /// Hears the questions in the window, and the answers in a page process.
    pub(crate) fn hear(link: &Link) {
        let (way, side) = (link.clone(), link.side());
        if lines::to_window().is_none() {
            link.hear(lines::COOKIES, move |input| {
                let (number, question) = (u64::read(input)?, Question::read(input)?);
                let answer = answer(side, question);
                way.post(lines::COOKIES, |out| { number.write(out); answer.write(out); });
                Ok(())
            });
        } else {
            link.hear(lines::COOKIES, |input| {
                let (number, answer) = (u64::read(input)?, Answer::read(input)?);
                if let Some(waits) = WAITING.lock().unwrap_or_else(PoisonError::into_inner).remove(&number) { let _ = waits.send(answer); }
                Ok(())
            });
        }
    }

    pub(crate) fn doors(side: Side) -> usize { crate::loader::numbered::count::<Arc<Behind>>(side) }

    /// No document has this door any more.
    pub(crate) fn let_go(side: Side, door: u64) { crate::loader::numbered::let_go::<Arc<Behind>>(side, door); }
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
