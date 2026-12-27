//! Which file an image shows after a script or written markup changed it. The
//! choice between `srcset`, `sizes` and the sources of a `picture` is that of
//! the loader. It is made once the running script ends, before its microtasks,
//! and after each step of a parser that goes on without a script.
//! https://html.spec.whatwg.org/multipage/images.html#update-the-image-data
use super::*;
use crate::image_selection::{has_srcset_tokens, Selector};

impl Page {
    /// Choose the files of images whose source set may have changed.
    pub(super) fn choose_images(&mut self, doc: &mut Document, forms: &mut Forms) {
        let decodes = self.begin_image_decodes(doc);
        self.follow_lazy_images(doc);
        self.state.images.prioritize(doc);
        if doc.nodes.pictures_changed() || self.state.images.has_undecided() {
            let chosen = (Bridge { doc: &mut *doc, forms, state: &mut self.state }).choose_images();
            if let Err(error) = chosen { self.state.error("Responsive picture", &error); }
        }
        self.follow_image_decodes(doc, decodes);
    }

    /// The same for what the parser has added since the last script.
    pub(super) fn choose_parsed_images(&mut self, doc: &mut Document, forms: &mut Forms) {
        self.uninterrupted(|page| { page.begin_job(); page.choose_images(doc, forms); });
    }
}

impl Bridge<'_> {
    /// Whether `srcset` or a `picture` chooses the file and not only `src`.
    pub(super) fn chooses_image(&mut self, node: usize) -> Result<bool, String> {
        if let Some(parent) = self.doc.nodes.parent(node).filter(|&parent| tag(self.doc, parent) == "picture") {
            let children = &self.doc.nodes[parent].children;
            self.state.work(children.len())?;
            if children.iter().any(|&child| tag(self.doc, child) == "source") { return Ok(true); }
        }
        let Some(list) = self.doc.attr(node, "srcset") else { return Ok(false) };
        self.state.work(list.len())?;
        Ok(has_srcset_tokens(list))
    }

    fn choose_images(&mut self) -> Result<(), String> {
        let mut nodes = self.doc.nodes.take_changed_pictures();
        nodes.append(&mut self.state.images.undecided.take());
        let mut seen = HashSet::new();
        seen.try_reserve(nodes.len()).map_err(|_| "Cannot reserve changed pictures.")?;
        nodes.retain(|&node| seen.insert(node) && script_images::takes_part(self.doc, &self.state.inert_documents, node));
        if nodes.is_empty() { return Ok(()); }
        // All pictures choose in the same environment, and follow it together.
        let environment = self.state.images.choices.environment()
            .or_else(|| self.state.geometry.as_ref().map(|geometry| geometry.image_environment())).unwrap_or_default();
        let mut choices = Vec::new();
        choices.try_reserve(nodes.len()).map_err(|_| "Cannot reserve chosen pictures.")?;
        for &node in &nodes {
            let responsive = self.chooses_image(node)?;
            self.state.work(self.selection_work(node))?;
            choices.push((node, responsive));
        }
        for &(node, responsive) in &choices { self.state.begin_auto_sizes(self.doc, node, responsive); }
        let selector = Selector::new(self.doc, environment).with_widths(&self.state.images.choices.widths);
        let choices: Vec<_> = choices.into_iter().map(|(node, responsive)| {
            let chosen = selector.select(node).image.map(|image| (image.url, image.density));
            // Without a usable candidate the image fails, and says so.
            let empty = || (responsive || self.doc.attr(node, "src").is_some()).then(|| (String::new(), 1.0));
            (node, chosen.or_else(empty))
        }).filter(|(node, chosen): &(usize, Option<_>)| {
            // An image without a file that never had one has nothing to change.
            chosen.is_some() || self.doc.nodes.connected(*node) || self.state.images.entries.contains_key(node)
        }).collect();
        self.reserve_image_changes(choices.len(), choices.iter().filter(|(node, chosen)| chosen.is_some() && !self.state.images.lazy.holds(self.doc, *node)).count())?;
        for (node, chosen) in choices {
            let marks = crate::http::image_request::ImageMarks::of(self.doc, node);
            let (source, density) = chosen.map_or((None, 1.0), |(source, density)| (Some(source), density));
            let change = self.prepare_image_change(node, source.as_deref(), density, marks)?;
            self.commit_image_change(node, change);
        }
        Ok(())
    }

    /// The attributes that a choice reads, each several times.
    fn selection_work(&self, node: usize) -> usize {
        let of = |node: usize| ["srcset", "sizes", "media", "type"].iter().map(|name| self.doc.attr(node, name).map_or(0, str::len)).sum::<usize>();
        let sources = self.doc.nodes.parent(node).filter(|&parent| tag(self.doc, parent) == "picture").map_or(0, |parent| {
            self.doc.nodes[parent].children.iter().filter(|&&child| tag(self.doc, child) == "source").map(|&child| of(child)).sum()
        });
        sources.saturating_add(of(node)).saturating_mul(4)
    }
}

#[cfg(test)]
#[path = "script_responsive_images_tests.rs"]
mod tests;
