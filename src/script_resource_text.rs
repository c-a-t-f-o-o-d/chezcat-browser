//! The text of style and script elements. A change of it gives a style sheet
//! its new rules and lets a script run that had nothing to run before.
//! https://html.spec.whatwg.org/multipage/semantics.html#update-a-style-block
use super::*;

impl Bridge<'_> {
    /// A style element of HTML or of a drawing.
    pub(super) fn style_block(&self, node: usize) -> bool {
        self.doc.nodes.get(node).is_some_and(|entry| crate::html::resource_name(entry) == "style")
    }

    /// An element whose text is a style sheet or a script.
    pub(super) fn text_resource(&self, node: usize) -> bool {
        self.doc.nodes.get(node).is_some_and(|entry| matches!(crate::html::resource_name(entry), "style" | "script"))
    }

    /// A parent whose texts can be joined, split and added to.
    pub(super) fn keeps_text(&self, node: usize) -> bool {
        matches!(self.doc.nodes[node].kind, NodeKind::DocumentFragment) || crate::html::is_mathml(&self.doc.nodes[node])
            || matches!(self.doc.nodes[node].namespace, crate::html::Namespace::Html | crate::html::Namespace::Svg)
    }

    /// Whether markup for the inside of this element is only text.
    pub(super) fn takes_markup_as_text(&self, node: usize) -> bool {
        self.owned_native_textarea(node) || self.title_receiver(node_handle(node))
            || self.text_resource(node) && self.doc.nodes[node].namespace == crate::html::Namespace::Html
    }

    /// Nothing inside of a style or script element is shown or loaded.
    pub(super) fn validate_resource_children(&mut self, parent: usize, nodes: &[usize]) -> Result<(), String> {
        if !self.text_resource(parent) { return Ok(()); }
        self.state.work(nodes.len())?;
        if nodes.iter().any(|&node| matches!(self.doc.nodes[node].kind, NodeKind::Element { .. })) {
            return Err(self.state.exception("NotSupportedError", "An element inside of a style or script element is not implemented; no tree was changed.".into()));
        }
        Ok(())
    }

    /// The style elements that lose or get one of these nodes. An element
    /// that moves with its text is not among them.
    pub(super) fn prepare_style_updates(&mut self, nodes: &[usize], parent: Option<usize>) -> Result<Vec<usize>, String> {
        let mut styles = Vec::new();
        for owner in nodes.iter().filter_map(|&node| self.doc.nodes.parent(node)).chain(parent) {
            if self.style_block(owner) && styles.last() != Some(&owner) {
                styles.try_reserve(1).map_err(|_| "Cannot reserve the changed style elements.")?;
                styles.push(owner);
            }
        }
        if styles.is_empty() { return Ok(styles); }
        styles.sort_unstable();
        styles.dedup();
        self.state.work(nodes.len().saturating_mul(styles.len()))?;
        styles.retain(|style| !nodes.contains(style));
        self.reserve_style_updates(styles.len())?;
        Ok(styles)
    }

    /// Makes room for the rules of this many changed or new style elements.
    pub(super) fn reserve_style_updates(&mut self, count: usize) -> Result<(), String> {
        if count == 0 { return Ok(()); }
        self.state.reserve_stylesheet_source_slots(count)?;
        self.reserve_inline_withheld(count)
    }

    /// Gives the elements the rules of their new text. A sheet that a limit
    /// refuses has no rules, and the change of the text stays.
    pub(super) fn commit_style_updates(&mut self, styles: Vec<usize>) {
        for style in styles {
            let connected = self.doc.nodes.connected(style);
            match self.prepare_inline_sheet_batch(vec![(style, connected)]) {
                Ok(sheet) => self.commit_inline_sheet_batch(sheet),
                Err(error) => {
                    self.state.stylesheets.retire_source(style);
                    self.doc.withheld_inline_styles.insert(style);
                    self.state.log(&format!("Style sheet skipped: {error}"));
                }
            }
            if connected { self.state.layout_changed(); }
        }
    }
}

#[cfg(test)]
#[path = "script_resource_text_tests.rs"]
mod tests;
