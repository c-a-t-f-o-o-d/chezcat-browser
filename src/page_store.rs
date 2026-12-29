//! The parsed documents that wait on the page side for their start. The window
//! gets the number of a document and the facts it needs, and never the tree.
use super::numbered::{reach, Numbered, Owned, Records, Side};
use super::Loaded;
use crate::embedded_video::AuthoredVideo;
use crate::html::Document;
use std::sync::Mutex;

/// A document until the page side takes it.
struct Tree(Option<Box<Document>>);

impl Numbered for Tree {
    fn records() -> &'static Mutex<Records<Self>> {
        static WAITING: Mutex<Records<Tree>> = Mutex::new(Records::new());
        &WAITING
    }
    #[cfg(test)]
    fn elsewhere(side: Side) -> Option<Option<super::page_process::lines::Link>> { super::page_process::lines::to_page(side) }
    #[cfg(test)]
    fn sample() -> Self { Self(None) }
}

/// Names one document that waits, and does not keep it. No number is used twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DocumentNumber(u64);

#[cfg(test)]
crate::wire::wire!(struct DocumentNumber(number));

impl DocumentNumber {
    /// The page side takes each of its documents once.
    pub(crate) fn take(self, side: Side) -> Result<Box<Document>, String> {
        reach(side, self.0, |tree: &mut Tree| tree.0.take()).flatten().ok_or_else(|| "The loaded document is no longer available.".into())
    }

    /// The window does not want this document any more.
    #[cfg(test)]
    pub(crate) fn let_go(side: Side, number: u64) { super::numbered::let_go::<Tree>(side, number); }

    #[cfg(test)]
    pub(crate) fn count(side: Side) -> usize { super::numbered::count::<Tree>(side) }

    #[cfg(test)]
    pub(crate) fn is_waiting(self, side: Side) -> bool { reach(side, self.0, |tree: &mut Tree| tree.0.is_some()) == Some(true) }
}

/// What the window knows about a document that waits. A document that nobody
/// took goes away with this.
#[derive(Debug)]
pub(crate) struct WaitingDocument {
    tree: Owned<Tree>,
    pub(crate) title: String,
    pub(crate) content_type: String,
    /// The first player in the markup.
    pub(crate) video: Option<AuthoredVideo>,
}
#[cfg(test)]
crate::wire::wire!(struct WaitingDocument { tree, title, content_type, video });

impl WaitingDocument {
    pub(crate) fn new(side: Side, document: Document) -> Self {
        Self {
            title: document.title.clone(),
            content_type: document.content_type.clone(),
            video: AuthoredVideo::find(&document),
            tree: Owned::keep(side, Tree(Some(Box::new(document)))),
        }
    }

    pub(crate) fn number(&self) -> DocumentNumber { DocumentNumber(self.tree.number()) }
    pub(crate) fn side(&self) -> Side { self.tree.side() }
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
            allowance: self.allowance,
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
    pub(crate) fn wait(self, side: Side) -> Loaded<WaitingDocument> { self.with_document(|document| WaitingDocument::new(side, document)) }
}

impl Loaded<WaitingDocument> {
    /// The whole load, for a caller that has no window.
    pub(crate) fn with_tree(self) -> Result<Loaded, String> {
        let document = self.document.number().take(self.document.side())?;
        Ok(self.with_document(|_| *document))
    }
}

/// A load for a window, whose document waits on the page side of its tab.
pub(crate) trait Waits { fn waits(self, side: Side) -> Loaded<WaitingDocument>; }
impl Waits for Loaded { fn waits(self, side: Side) -> Loaded<WaitingDocument> { self.wait(side) } }
impl Waits for Loaded<WaitingDocument> { fn waits(self, _: Side) -> Self { self } }

#[cfg(test)]
mod tests {
    use super::*;

    fn document(markup: &str) -> Document {
        crate::html::parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap()
    }

    #[test]
    fn a_waiting_document_is_taken_once_by_its_number() {
        let first = WaitingDocument::new(Side::TEST, document("<title>First</title><p id=a>text"));
        let second = WaitingDocument::new(Side::TEST, document("<title>Second</title>"));
        assert_ne!(first.number(), second.number());
        assert_eq!((first.title.as_str(), first.content_type.as_str()), ("First", "text/html"));
        let tree = first.number().take(Side::TEST).unwrap();
        assert!((0..tree.nodes.len()).any(|node| tree.attr(node, "id") == Some("a")));
        assert_eq!(first.number().take(Side::TEST).err().as_deref(), Some("The loaded document is no longer available."));
        assert!(second.number().is_waiting(Side::TEST));
    }

    #[test]
    fn another_page_side_cannot_take_a_document() {
        let (own, other) = (Side::new(), Side::new());
        let waiting = WaitingDocument::new(own, document("<title>Own</title>"));
        assert_eq!(waiting.side(), own);
        let number = waiting.number();
        assert!(!number.is_waiting(other));
        assert_eq!(number.take(other).err().as_deref(), Some("The loaded document is no longer available."));
        assert_eq!(number.take(own).unwrap().title, "Own");
    }

    #[test]
    fn a_document_that_nobody_takes_goes_with_its_facts() {
        let waiting = WaitingDocument::new(Side::TEST, document("<title>Left</title>"));
        let number = waiting.number();
        assert!(number.is_waiting(Side::TEST));
        drop(waiting);
        assert!(!number.is_waiting(Side::TEST));
        assert!(number.take(Side::TEST).is_err());
    }

    #[test]
    fn a_document_waits_while_its_facts_cross() {
        let waiting = crate::wire::across_line(Side::TEST, WaitingDocument::new(Side::TEST, document("<title>Sent</title><video src=a>")));
        assert_eq!((waiting.title.as_str(), waiting.content_type.as_str()), ("Sent", "text/html"));
        assert_eq!(waiting.video.as_ref().unwrap().source.as_deref(), Some("a"));
        let number = waiting.number();
        assert!(number.is_waiting(Side::TEST));
        assert_eq!(number.take(Side::TEST).unwrap().title, "Sent");
        assert!(!number.is_waiting(Side::TEST));
    }

    #[test]
    fn the_window_learns_the_first_player_of_the_markup() {
        let video = |markup: &str| WaitingDocument::new(Side::TEST, document(markup)).video.take();
        assert!(video("<p>none").is_none());
        assert!(video("<template><video src=a></video></template><noscript><video src=b></video></noscript>").is_none());
        let found = video("<p><video src='one.ivf' muted></video><video src='two.ivf'></video>").unwrap();
        assert_eq!(found.source.as_deref(), Some("one.ivf"));
        assert_eq!(video("<video></video>").unwrap().source, None);
    }
}
