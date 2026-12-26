//! The parsed documents that wait on the page side for their start. The window
//! gets the number of a document and the facts it needs, and never the tree.
use super::Loaded;
use crate::embedded_video::AuthoredVideo;
use crate::html::Document;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

struct Store { last: u64, waiting: BTreeMap<u64, Box<Document>> }
static STORE: Mutex<Store> = Mutex::new(Store { last: 0, waiting: BTreeMap::new() });

fn store() -> MutexGuard<'static, Store> { STORE.lock().unwrap_or_else(PoisonError::into_inner) }

/// Names one document of the store. No number is used twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DocumentNumber(u64);

#[cfg(test)]
crate::wire::wire!(struct DocumentNumber(number));

impl DocumentNumber {
    fn keep(document: Box<Document>) -> Self {
        let mut store = store();
        store.last += 1;
        let number = store.last;
        store.waiting.insert(number, document);
        Self(number)
    }

    fn remove(self) -> Option<Box<Document>> { store().waiting.remove(&self.0) }

    /// The page side takes each document once.
    pub(crate) fn take(self) -> Result<Box<Document>, String> {
        self.remove().ok_or_else(|| "The loaded document is no longer available.".into())
    }

    #[cfg(test)]
    pub(crate) fn is_waiting(self) -> bool { store().waiting.contains_key(&self.0) }
}

/// What the window knows about a document that waits. A document that nobody
/// took goes away with this.
#[derive(Debug)]
pub(crate) struct WaitingDocument {
    number: DocumentNumber,
    pub(crate) title: String,
    pub(crate) content_type: String,
    /// The first player in the markup.
    pub(crate) video: Option<AuthoredVideo>,
}

impl WaitingDocument {
    pub(crate) fn new(document: Document) -> Self {
        Self {
            title: document.title.clone(),
            content_type: document.content_type.clone(),
            video: AuthoredVideo::find(&document),
            number: DocumentNumber::keep(Box::new(document)),
        }
    }

    pub(crate) fn number(&self) -> DocumentNumber { self.number }
}

impl Drop for WaitingDocument {
    // The tree goes after the lock of the store is free again.
    fn drop(&mut self) { drop(self.number.remove()); }
}

impl<D> Loaded<D> {
    fn with_document<E>(self, document: impl FnOnce(D) -> E) -> Loaded<E> {
        Loaded {
            document: document(self.document),
            assembled_local: self.assembled_local,
            document_timing: self.document_timing,
            document_address_space: self.document_address_space,
            media: self.media,
            media_node: self.media_node,
            audio: self.audio,
            network: self.network,
            location: self.location,
            request: self.request,
            cookie_same_site: self.cookie_same_site,
            document_redirected: self.document_redirected,
            base: self.base,
            base_is_document_url: self.base_is_document_url,
            raw: self.raw,
            styles: self.styles,
            stylesheet_cache: self.stylesheet_cache,
            initial_viewport: self.initial_viewport,
            style_bases: self.style_bases,
            fonts: self.fonts,
            images: self.images,
            image_densities: self.image_densities,
            image_sources: self.image_sources,
            responsive_images: self.responsive_images,
            image_environment: self.image_environment,
            animations: self.animations,
            scripts: self.scripts,
            csp: self.csp,
            scripting_blocked: self.scripting_blocked,
            events: self.events,
            skipped: self.skipped,
            notice: self.notice,
        }
    }
}

impl Loaded {
    /// Leaves the document on the page side and gives the rest to the window.
    pub(crate) fn wait(self) -> Loaded<WaitingDocument> { self.with_document(WaitingDocument::new) }
}

impl Loaded<WaitingDocument> {
    /// The whole load, for a caller that has no window.
    pub(crate) fn with_tree(self) -> Result<Loaded, String> {
        let document = self.document.number().take()?;
        Ok(self.with_document(|_| *document))
    }
}

impl From<Loaded> for Loaded<WaitingDocument> {
    fn from(loaded: Loaded) -> Self { loaded.wait() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(markup: &str) -> Document {
        crate::html::parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap()
    }

    #[test]
    fn a_waiting_document_is_taken_once_by_its_number() {
        let first = WaitingDocument::new(document("<title>First</title><p id=a>text"));
        let second = WaitingDocument::new(document("<title>Second</title>"));
        assert_ne!(first.number(), second.number());
        assert_eq!((first.title.as_str(), first.content_type.as_str()), ("First", "text/html"));
        let tree = first.number().take().unwrap();
        assert!((0..tree.nodes.len()).any(|node| tree.attr(node, "id") == Some("a")));
        assert_eq!(first.number().take().err().as_deref(), Some("The loaded document is no longer available."));
        assert!(second.number().is_waiting());
    }

    #[test]
    fn a_document_that_nobody_takes_goes_with_its_facts() {
        let waiting = WaitingDocument::new(document("<title>Left</title>"));
        let number = waiting.number();
        assert!(number.is_waiting());
        drop(waiting);
        assert!(!number.is_waiting());
        assert!(number.take().is_err());
    }

    #[test]
    fn the_window_learns_the_first_player_of_the_markup() {
        let video = |markup: &str| WaitingDocument::new(document(markup)).video.take();
        assert!(video("<p>none").is_none());
        assert!(video("<template><video src=a></video></template><noscript><video src=b></video></noscript>").is_none());
        let found = video("<p><video src='one.ivf' muted></video><video src='two.ivf'></video>").unwrap();
        assert_eq!(found.source.as_deref(), Some("one.ivf"));
        assert_eq!(video("<video></video>").unwrap().source, None);
    }
}
