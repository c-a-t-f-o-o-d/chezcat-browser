//! Images with `loading=lazy`. Such an image chooses its file like any other,
//! and asks for it once its box comes near the view, or once the attribute
//! says something else. The load event does not wait for it.
//! https://html.spec.whatwg.org/multipage/urls-and-fetching.html#lazy-loading-attributes
use super::*;
use crate::image_selection::{choices, Selector};
use std::collections::BTreeSet;

#[path = "script_auto_sizes.rs"]
pub(super) mod auto_sizes;

/// How far from the view an image asks for its file, in CSS pixels. The
/// distance is the same on every device, so it tells a server nothing.
const MARGIN: f64 = 1250.0;

/// How many lazy images of a page may be on their way. The queue of the window
/// has a limit, and small images can come near the view by the thousands.
const TOGETHER: usize = 1024;

/// Whether the attribute lets this image wait.
pub(crate) fn is_lazy(doc: &Document, node: usize) -> bool {
    doc.nodes[node].namespace == crate::html::Namespace::Html && tag(doc, node) == "img"
        && doc.attr(node, "loading").is_some_and(|value| value.eq_ignore_ascii_case("lazy"))
}

/// Whether images can wait in a page. Without scripts none does, because its
/// server could follow the reader by the requests.
pub(crate) fn may_wait(scripting: bool, images: bool, policy: &crate::csp::PolicySet) -> bool {
    scripting && images && policy.check_script_sandbox().is_ok()
}

#[derive(Default)]
pub(super) struct Lazy {
    on: bool,
    /// The user has switched images off.
    pub(super) refused: bool,
    /// Images of the markup that have not chosen their file yet.
    unreached: Vec<usize>,
    /// Images of the markup do not count as requests of scripts.
    markup: HashSet<usize>,
    waiting: BTreeSet<usize>,
    /// Images near the view wait for others that are on their way.
    crowded: bool,
}

impl Lazy {
    pub(super) fn waits(&self, node: usize) -> bool { self.waiting.contains(&node) }
    /// Whether the parser has left images that have not chosen yet.
    pub(super) fn reaching(&self) -> bool { !self.unreached.is_empty() }
    pub(super) fn is_crowded(&self) -> bool { self.crowded }
    pub(super) fn wait(&mut self, node: usize) { self.waiting.insert(node); }
    pub(super) fn leave(&mut self, node: usize) { self.waiting.remove(&node); }
    pub(super) fn holds(&self, doc: &Document, node: usize) -> bool { self.on && is_lazy(doc, node) }
}

impl Page {
    /// The loader leaves the lazy images of the markup to the page.
    pub(super) fn begin_lazy_images(&mut self, doc: &Document) {
        let lazy = &mut self.state.images.lazy;
        lazy.on = may_wait(doc.scripting_enabled, !lazy.refused, &self.state.dynamic.policy);
        if !lazy.on { return; }
        lazy.unreached = (0..doc.nodes.len()).filter(|&node| is_lazy(doc, node)).collect();
        lazy.markup = lazy.unreached.iter().copied().collect();
    }

    /// Images that the parser has reached choose their files, and changes of
    /// the attribute count at the end of the script that made them.
    pub(super) fn follow_lazy_images(&mut self, doc: &mut Document) {
        let images = &mut self.state.images;
        if !images.lazy.unreached.is_empty() {
            let parsing = self.state.ready == "loading";
            let (reached, later): (Vec<_>, Vec<_>) = std::mem::take(&mut images.lazy.unreached).into_iter().partition(|&node| doc.nodes.connected(node));
            // A script may have chosen for an image already.
            let reached: Vec<_> = reached.into_iter().filter(|node| !images.entries.contains_key(node)).collect();
            if parsing { images.lazy.unreached = later; }
            if let Err(error) = images.undecided.reserve(reached.len()) { self.state.error("Lazy images", &error); return; }
            for node in reached { self.state.images.undecided.push(node); }
        }
        if !doc.nodes.take_loading_changed() || !self.state.images.lazy.on { return; }
        self.state.images.hold_lazy_requests(doc);
        let eager: Vec<_> = self.state.images.lazy.waiting.iter().copied().filter(|&node| !is_lazy(doc, node)).collect();
        for node in eager { self.request_lazy_image(doc, node); }
    }

    /// Ask for the images that have come near the view. True if requests of
    /// images wait for the window.
    pub(crate) fn reach_lazy_images(&mut self, doc: &Document) -> bool {
        self.follow_auto_sizes(doc);
        let images = &self.state.images;
        if let Some(geometry) = self.state.geometry.as_ref().filter(|_| !images.lazy.waiting.is_empty()) {
            let near: Vec<_> = images.lazy.waiting.iter().copied().filter(|&node| {
                doc.nodes.connected(node) && !images.undecided.contains(node) && !doc.nodes.picture_changed(node) && geometry.near_view(doc, node, MARGIN)
            }).collect();
            let room = if near.is_empty() { 0 } else { TOGETHER.saturating_sub(images.lazy_requests()) };
            let crowded = near.len() > room;
            if !near.is_empty() {
                let environment = images.choices.environment().unwrap_or_else(|| geometry.image_environment());
                let selector = Selector::new(doc, environment).with_widths(&images.choices.widths);
                // The window may have changed since the images have chosen.
                let near: Vec<_> = near.into_iter().take(room).map(|node| (node, selector.environment_sensitive(node).then(|| selector.select(node).image).flatten())).collect();
                for (node, chosen) in near {
                    if let Some(chosen) = chosen { self.choose_waiting_image(node, &chosen.url, chosen.density); }
                    self.request_lazy_image(doc, node);
                }
            }
            self.state.images.lazy.crowded = crowded;
        }
        self.state.images.has_requests()
    }

    fn choose_waiting_image(&mut self, node: usize, source: &str, density: f64) {
        let home = crate::navigation::Location::home();
        let base = self.state.dynamic.base.as_ref().or(self.state.location.as_ref().map(|location| &location.source)).unwrap_or(&home);
        let address = choices::address(source, base);
        self.state.images.choose_waiting(node, address, density);
    }

    fn request_lazy_image(&mut self, doc: &Document, node: usize) {
        let images = &mut self.state.images;
        images.lazy.leave(node);
        let counted = !images.lazy.markup.remove(&node);
        if let Err(error) = images.count_lazy_request(node, counted) { self.state.error("Lazy image", &error); return; }
        let Some(request) = self.state.waiting_image_request(node) else { return };
        self.state.images.ask(DynamicImage { outside: !doc.nodes.connected(node), ..request });
    }
}

#[cfg(test)]
#[path = "script_lazy_images_tests.rs"]
mod tests;
