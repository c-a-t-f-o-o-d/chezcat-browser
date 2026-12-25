//! The options of a list, the text of a text area and the title of the page
//! follow their content. Every change of the tree or of a text runs these
//! steps, whatever method makes it.
//! https://html.spec.whatwg.org/multipage/form-elements.html#the-select-element
use super::*;

impl Bridge<'_> {
    /// Runs before a change. It checks every limit, so nothing after it fails.
    pub(super) fn prepare_form_content(&mut self, change: &forms::ContentChange) -> Result<Option<forms::ContentPlan>, String> {
        if !self.forms.concerns_content(self.doc, change) { return Ok(None); }
        let text = change.text.map_or(0, DomString::used_bytes);
        self.state.work(self.forms.default_scan_work().saturating_mul(2).saturating_add(change.nodes.len()).saturating_add(text))?;
        self.state.copies(text)?;
        // The old and the new content exist together for a moment.
        let scratch = self.forms.content_bytes(self.doc, change).saturating_add(text);
        if scratch > self.state.retained_limit.saturating_sub(self.state.retained) { return Err("Storage allowance for the content of a list or a text area exhausted; nothing was changed.".into()); }
        let plan = self.forms.prepare_content(self.doc, change).map_err(|error| self.state.exception("NotSupportedError", error))?;
        script_text_content::deadline(self.state)?;
        Ok(Some(plan))
    }

    pub(super) fn commit_form_content(&mut self, plan: forms::ContentPlan) {
        if !self.forms.commit_content(self.doc, plan) { self.state.log("A list exceeds the limits for its options and is not shown."); }
    }

    /// Whether the change is one of the text that names the page.
    pub(super) fn renames_page(&self, change: &forms::ContentChange) -> bool {
        change.ends().any(|end| self.names_page(end))
            || change.staged.is_some_and(|staged| (1..staged.nodes.len()).any(|node| tag(staged, node) == "title"))
    }

    /// The first legend of a fieldset decides which controls stay enabled.
    pub(super) fn moves_legend(&self, change: &forms::ContentChange) -> bool {
        let legend = |doc: &Document, node: usize| tag(doc, node) == "legend";
        !self.forms.controls.is_empty() && (change.nodes.iter().any(|&node| legend(self.doc, node))
            || change.staged.is_some_and(|staged| (1..staged.nodes.len()).any(|node| legend(staged, node))))
    }

    /// The image of a picture and the media of a player depend on their
    /// sources, so a new source has to come before those start.
    pub(super) fn validate_source_parent(&mut self, parent: usize, roots: &[usize]) -> Result<(), String> {
        if !roots.iter().any(|&node| tag(self.doc, node) == "source") { return Ok(()); }
        self.state.work(self.doc.nodes[parent].children.len())?;
        let used = match tag(self.doc, parent) {
            "picture" => self.doc.nodes[parent].children.iter().chain(roots).any(|&child| tag(self.doc, child) == "img"),
            "video" | "audio" => true,
            _ => false,
        };
        if used { return Err(self.state.exception("NotSupportedError", "Adding a \"source\" element to a picture with an image or to a player is not implemented; no tree was changed.".into())); }
        Ok(())
    }
}

#[cfg(test)]
#[path = "script_form_content_tests.rs"]
mod tests;
