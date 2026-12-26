//! Form controls of a document whose parser has not reached its end.
//!
//! The controls of the markup are known from the complete document. A script
//! must see the state that the markup before it gives, so later elements join
//! their forms, groups and lists when the parser puts them into the document.
use super::*;

impl Forms {
    /// Take back what elements after the end tag of `script` did.
    pub(crate) fn rewind(&mut self, doc: &Document, script: usize) {
        for control in self.controls.values_mut() {
            if control.owner.is_some_and(|owner| !doc.nodes.connected(owner)) { control.owner = None; }
        }
        self.check_placed(&self.controls.keys().copied().filter(|&node| doc.nodes.connected(node)).collect::<Vec<_>>());
        for node in doc.nodes.ancestors(script) { self.refresh_content(doc, node, true); }
    }

    /// The parser put these nodes into the document, or moved them. The first
    /// value of each is true for a node that had no place before.
    pub(crate) fn follow_parser(&mut self, doc: &Document, nodes: &[(bool, usize)]) {
        let mut placed = Vec::new();
        for &(new, node) in nodes {
            if new && self.controls.contains_key(&node) && doc.nodes.connected(node) { placed.push(node); }
        }
        let moved = nodes.iter().any(|&(new, node)| !new && !matches!(doc.nodes[node].kind, crate::html::NodeKind::Text(_)));
        let changed = if moved { self.controls.keys().copied().collect() } else { placed.clone() };
        for node in changed {
            // Those with a form attribute follow the identifiers of the page.
            if doc.attr(node, "form").is_some() || !doc.nodes.connected(node) { continue; }
            let owner = doc.nodes.ancestors(node).skip(1).find(|&at| tag(doc, at) == "form");
            let control = self.controls.get_mut(&node).expect("known control");
            let left = std::mem::replace(&mut control.owner, owner) != owner;
            if left && control.kind == Kind::Radio && control.checked && !placed.contains(&node) { self.check_radio(node); }
        }
        self.check_placed(&placed);
        let mut lists: Vec<_> = nodes.iter().filter_map(|&(_, node)| doc.nodes.ancestors(node).find(|at| self.controls.contains_key(at))).collect();
        lists.sort_unstable();
        lists.dedup();
        for node in lists { self.refresh_content(doc, node, placed.contains(&node)); }
    }

    /// A radio button that comes into the document checked takes its group.
    fn check_placed(&mut self, nodes: &[usize]) {
        for node in nodes {
            let control = self.controls.get_mut(node).expect("known control");
            if control.kind == Kind::Radio && !control.dirty_checked { control.checked = control.initially_checked; }
        }
        for &node in nodes {
            if self.controls.get(&node).is_some_and(|control| control.kind == Kind::Radio && control.checked) { self.check_radio(node); }
        }
    }

    /// Read the options of a select element, or the text of a button, again.
    /// A select that was in the document keeps its choice until the parser adds
    /// a selected option.
    fn refresh_content(&mut self, doc: &Document, node: usize, fresh: bool) {
        let Some(control) = self.controls.get_mut(&node) else { return };
        if control.button_element { control.caption = caption(doc, node, control.kind); }
        let Some(old) = control.select.take() else { return };
        let (mut state, limited, _) = select_state(doc, node);
        if !fresh {
            let mut chosen = old.selected.map(|index| old.options[index].node);
            for option in &mut state.options {
                match old.options.iter().find(|known| known.node == option.node) {
                    Some(known) => option.dirty_selected = known.dirty_selected,
                    None if option.default_selected => chosen = Some(option.node),
                    None => {}
                }
            }
            state.selected = state.options.iter().position(|option| Some(option.node) == chosen)
                .or_else(|| state.options.iter().position(|option| !option.disabled));
        }
        let selected = state.selected;
        control.select = Some(state);
        control.set_selection(selected);
        self.limited |= limited;
    }
}
