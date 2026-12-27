//! Lazy images with `sizes=auto`. Such an image chooses its file by the width
//! that it has on the page. Without a width it uses the next size of the list.
//! https://html.spec.whatwg.org/multipage/images.html#parse-a-sizes-attribute
use super::*;
use crate::image_selection::allows_auto_sizes;

/// The images that follow their width. The widths are with the other choices.
#[derive(Default)]
pub(crate) struct Images {
    known: BTreeSet<usize>,
    /// An image has asked for the file of a greater width.
    asked: bool,
}

impl State {
    /// An image is about to choose its file.
    pub(crate) fn begin_auto_sizes(&mut self, doc: &Document, node: usize, responsive: bool) {
        let images = &mut self.images;
        if !responsive || !allows_auto_sizes(doc, node) {
            if images.auto.known.remove(&node) { images.choices.widths.remove(&node); }
            return;
        }
        images.auto.known.insert(node);
        if let Some(width) = self.geometry.as_ref().and_then(|geometry| geometry.content_width(node)) { images.choices.widths.insert(node, width); }
    }
}

impl Page {
    /// The page has been laid out. An image that waits chooses by the width
    /// that it has. One with a file asks for another only when it is wider
    /// than ever, so a width in motion does not ask again and again.
    pub(super) fn follow_auto_sizes(&mut self, doc: &Document) {
        let images = &mut self.state.images;
        let Some(geometry) = self.state.geometry.as_ref().filter(|_| !images.auto.known.is_empty()) else { return };
        let mut waiting = Vec::new();
        let mut failure = None;
        for &node in &images.auto.known {
            if !doc.nodes.connected(node) { images.choices.widths.remove(&node); continue; }
            if images.undecided.contains(node) || doc.nodes.picture_changed(node) || !allows_auto_sizes(doc, node) { continue; }
            let Some(width) = geometry.content_width(node) else { continue };
            if images.lazy.waits(node) {
                if images.choices.widths.insert(node, width) != Some(width) { waiting.push(node); }
                continue;
            }
            let shows = images.entries.get(&node).is_none_or(|entry| entry.available && !entry.pending);
            match images.choices.widen(doc, node, width, shows) {
                Ok(asks) => images.auto.asked |= asks,
                Err(error) => failure = Some(error),
            }
        }
        if !waiting.is_empty() {
            let environment = images.choices.environment().unwrap_or_else(|| geometry.image_environment());
            let selector = Selector::new(doc, environment).with_widths(&images.choices.widths);
            let chosen: Vec<_> = waiting.into_iter().filter_map(|node| Some((node, selector.select(node).image?))).collect();
            for (node, chosen) in chosen { self.choose_waiting_image(node, &chosen.url, chosen.density); }
        }
        if let Some(error) = failure { self.state.error("Responsive picture", &error); }
    }

    /// Whether images have asked for the files of greater widths since the
    /// last call.
    pub(crate) fn take_wider_images(&mut self) -> bool { std::mem::take(&mut self.state.images.auto.asked) }
}

#[cfg(test)]
#[path = "script_auto_sizes_tests.rs"]
mod tests;
