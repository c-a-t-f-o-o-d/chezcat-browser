//! Keeps the copies in `selectedcontent` elements in step with their list.
//!
//! The form controls note each list whose choice was set. The copies follow
//! right after the operation that set it, or in a microtask if options left or
//! moved. The parser makes the copies of the markup itself.
//! https://html.spec.whatwg.org/multipage/form-elements.html#update-a-select's-descendant-selectedcontent-elements
use super::*;
use crate::html::{content_list, left_out};
use crate::javascript::NativeChildListChange;

/// The `selectedcontent` elements that a change of the tree brings.
#[derive(Default)]
pub(super) struct NewContents {
    /// Each with the list whose choice it shows now, if it moves.
    known: Vec<(usize, Option<usize>)>,
    /// Markup becomes nodes from this index on.
    staged: Option<usize>,
    /// The elements move without leaving the document.
    moved: bool,
}

fn is_content(doc: &Document, node: usize) -> bool {
    doc.nodes[node].namespace == crate::html::Namespace::Html && tag(doc, node) == "selectedcontent"
}

impl Bridge<'_> {
    pub(super) fn new_contents(&self, change: &forms::ContentChange) -> NewContents {
        let entering = if change.at_once { change.nodes } else { &change.nodes[change.leaving..] };
        NewContents {
            known: entering.iter().copied().filter(|&node| is_content(self.doc, node))
                .map(|node| (node, content_list(self.doc, node).filter(|_| change.at_once))).collect(),
            staged: change.staged.filter(|staged| (1..staged.nodes.len()).any(|node| is_content(staged, node))).map(|_| self.doc.nodes.len()),
            moved: change.at_once,
        }
    }

    /// https://html.spec.whatwg.org/multipage/form-elements.html#the-selectedcontent-element:html-element-insertion-steps
    pub(super) fn connect_contents(&mut self, contents: NewContents) {
        let staged = contents.staged.map_or(0..0, |first| first..self.doc.nodes.len()).filter(|&node| is_content(self.doc, node)).map(|node| (node, None)).collect::<Vec<_>>();
        for (node, before) in contents.known.into_iter().chain(staged) {
            if !self.doc.nodes.connected(node) { continue; }
            if let Some(list) = content_list(self.doc, node).filter(|&list| before != Some(list)) { self.forms.note_choice(list, !contents.moved); }
        }
    }

    /// The parser finished these elements of written text.
    /// https://html.spec.whatwg.org/multipage/form-elements.html#the-option-element:children-parsed-steps
    pub(super) fn finish_written_options(&mut self, nodes: &[usize]) {
        if !self.doc.nodes.copies_options() { return; }
        for &node in nodes {
            if self.doc.nodes[node].namespace != crate::html::Namespace::Html { continue; }
            match tag(self.doc, node) {
                "option" if self.forms.option_state(self.doc, node).0 => {
                    if let Some(list) = forms::option_list(self.doc, node) { self.forms.note_choice(list, true); }
                }
                // The parser made the control only now.
                "select" => self.forms.note_choice(node, true),
                _ => {}
            }
        }
    }

    /// Copies the chosen options of the noted lists, or only of those that do
    /// not wait for a microtask. Returns what observers have to hear of.
    pub(super) fn update_contents(&mut self, all: bool) -> Vec<NativeChildListChange> {
        let mut changes = Vec::new();
        let lists = self.forms.take_choices(all);
        if !self.doc.nodes.copies_options() { return changes; }
        for list in lists {
            if let Err(error) = self.update_list_contents(list, &mut changes) { self.state.error("selectedcontent", &error); }
        }
        changes
    }

    fn update_list_contents(&mut self, list: usize, changes: &mut Vec<NativeChildListChange>) -> Result<(), String> {
        if self.doc.dom_attr(list, "multiple").is_some() { return Ok(()); }
        let Some(state) = self.forms.controls.get(&list).and_then(|control| control.select.as_ref()) else { return Ok(()) };
        let option = state.selected.map(|at| state.options[at].node);
        let mut contents = Vec::new();
        let mut pending = vec![list];
        while let Some(node) = pending.pop() {
            self.state.work(1)?;
            if is_content(self.doc, node) && content_list(self.doc, node) == Some(list) { contents.push(node); }
            pending.extend(self.doc.nodes[node].children.iter().rev());
        }
        for content in contents {
            // An earlier copy can have taken this element out.
            if content_list(self.doc, content) != Some(list) { continue; }
            let Value::Host(fragment) = self.create_dom_node(NodeKind::DocumentFragment)? else { unreachable!("a new node has a handle") };
            let place = self.dom_node(fragment)?;
            for child in option.map_or_else(Vec::new, |option| self.doc.nodes[option].children.clone()) {
                if left_out(&self.doc.nodes[child]) { continue; }
                let copy = self.clone_node(node_handle(child), true)?;
                let Value::Host(handle) = copy else { unreachable!("a new node has a handle") };
                let root = self.dom_node(handle)?;
                self.leave_out(root)?;
                self.mutate_dom_tree(place, "appendChild", &[copy])?;
            }
            let arguments = [Value::Host(fragment)];
            let records = self.parent_replace_all_changes(node_handle(content), &arguments)?;
            self.parent_replace_all(node_handle(content), &arguments)?;
            // Nobody has seen the fragment.
            changes.extend(records.into_iter().filter(|change| change.target != fragment));
        }
        Ok(())
    }

    /// Takes scripts and frames out of a copy that is in no document yet.
    fn leave_out(&mut self, root: usize) -> Result<(), String> {
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            self.state.work(1)?;
            for child in self.doc.nodes[node].children.clone() {
                if left_out(&self.doc.nodes[child]) { self.mutate_dom_tree(node, "removeChild", &[Value::Host(node_handle(child))])?; }
                else { pending.push(child); }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "script_selected_content_tests.rs"]
mod tests;
