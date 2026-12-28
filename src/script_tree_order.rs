//! What lookups in the page can find, and in which order. Everything here
//! follows from the node store, so a change of the tree leaves nothing stale.
use super::*;
use crate::dom_string::DomStringRef;
use crate::html::Charge;

impl Document {
    /// Whether an element that keeps its children apart can itself be found.
    fn found_apart(&self, node: usize) -> bool {
        !self.inert_children(node) || dom_tree::exposes_query_host(tag(self, node), self.nodes[node].namespace)
    }

    /// Whether lookups find this node: it is in the tree of the document and
    /// no ancestor keeps its children apart, as a template does.
    pub(super) fn active(&self, node: usize) -> bool {
        if node >= self.nodes.len() || !self.found_apart(node) { return false; }
        // The bound only matters for a cycle, which the store never makes.
        for ancestor in self.nodes.ancestors(node).take(self.nodes.len()) {
            if ancestor == 0 { return true; }
            if ancestor != node && self.inert_children(ancestor) { return false; }
        }
        false
    }

    /// The next node in document order that lookups find. A walk over all of
    /// them starts at node 0 and visits each node at most twice.
    pub(super) fn next_active(&self, node: usize) -> Option<usize> {
        let mut at = node;
        let mut next = if self.inert_children(node) { None } else { self.nodes[node].children.first().copied() };
        loop {
            if let Some(found) = next {
                if self.found_apart(found) { return Some(found); }
                at = found;
            }
            loop {
                if at == 0 { return None; }
                next = self.nodes.next_sibling(at);
                if next.is_some() { break; }
                at = self.nodes.parent(at)?;
            }
        }
    }

    /// The first node in document order with this id.
    pub(super) fn element_by_id(&self, id: DomStringRef, charge: Charge) -> Result<Option<usize>, String> {
        charge(id.logical_bytes().saturating_add(1))?;
        if id.is_empty() { return Ok(None); }
        let has_id = |node: usize, charge: Charge| {
            let NodeKind::Element { attrs, .. } = &self.nodes[node].kind else { charge(1)?; return Ok::<_, String>(false) };
            charge(attrs.len().saturating_add(1))?;
            let Some(value) = self.dom_attr(node, "id") else { return Ok(false) };
            charge(value.used_bytes().min(id.logical_bytes()).saturating_add(1))?;
            Ok(value.view().same_units(id))
        };
        let mut first = None;
        // Only a page that runs scripts from its start has an index.
        if self.nodes.id_links().is_none() {
            let mut next = Some(0);
            while let Some(node) = next {
                if has_id(node, &mut *charge)? { return Ok(Some(node)); }
                next = self.next_active(node);
            }
        }
        for node in self.nodes.id_candidates(id) {
            if !has_id(node, &mut *charge)? || !self.active(node) { continue; }
            if match first { Some(first) => self.nodes.compare(node, first, charge)? == Some(std::cmp::Ordering::Less), None => true } { first = Some(node); }
        }
        Ok(first)
    }

    /// `document.documentElement`.
    pub(super) fn root_element(&self) -> Option<usize> {
        self.nodes.first()?.children.iter().copied().find(|&node| matches!(self.nodes[node].kind, NodeKind::Element { .. }) && self.found_apart(node))
    }

    /// The document element, if it is an outermost `svg` element.
    pub(super) fn drawing(&self) -> Option<usize> {
        self.root_element().filter(|&root| self.nodes[root].namespace == crate::html::Namespace::Svg && tag(self, root) == "svg")
    }

    /// The first HTML child of the root with one of these names. Without an
    /// HTML root, as in an embedded fragment, it can be a child of the document.
    fn child_of_root(&self, names: &[&str]) -> Option<usize> {
        let is = |node: usize, name: &str| self.nodes[node].namespace == crate::html::Namespace::Html && tag(self, node) == name;
        let parent = self.root_element().filter(|&root| is(root, "html")).unwrap_or(0);
        self.nodes[parent].children.iter().copied().find(|&node| names.iter().any(|name| is(node, name)))
    }

    /// `document.body`.
    pub(super) fn body(&self) -> Option<usize> { self.child_of_root(&["body", "frameset"]) }

    /// `document.head`.
    pub(super) fn head(&self) -> Option<usize> { self.child_of_root(&["head"]) }

    /// The element that names the document. In a drawing it is the first title
    /// below the outermost element, and else the first HTML title.
    /// https://html.spec.whatwg.org/multipage/dom.html#document.title
    pub(crate) fn title_element(&self, charge: Charge) -> Result<Option<usize>, String> {
        if let Some(root) = self.drawing() {
            charge(self.nodes[root].children.len())?;
            return Ok(self.nodes[root].children.iter().copied().find(|&node| self.nodes[node].namespace == crate::html::Namespace::Svg && tag(self, node) == "title"));
        }
        let mut next = Some(0);
        while let Some(node) = next {
            charge(1)?;
            if self.nodes[node].namespace == crate::html::Namespace::Html && tag(self, node) == "title" { return Ok(Some(node)); }
            next = self.next_active(node);
        }
        Ok(None)
    }
}

impl State {
    /// The first node in document order with this id.
    pub(super) fn document_id(&mut self, doc: &Document, id: DomStringRef) -> Result<Option<usize>, String> {
        doc.element_by_id(id, &mut |amount| self.work(amount))
    }

    pub(super) fn title_element(&mut self, doc: &Document) -> Result<Option<usize>, String> { doc.title_element(&mut |amount| self.work(amount)) }

    /// Follow up on changes of the tree since the last call: an element that
    /// left the document loses the focus and the pointer.
    pub(super) fn rebuild(&mut self, doc: &Document) -> Result<(), String> {
        self.ensure_node_sets(doc.nodes.len())?;
        if !std::mem::take(&mut self.dirty) { return Ok(()); }
        if doc.native_hover.get().is_some_and(|node| !doc.nodes.connected(node)) { doc.native_hover.set(None); self.layout_changed(); }
        if doc.follow_pressed() { self.layout_changed(); }
        if doc.native_focus.get().is_some_and(|node| !doc.nodes.connected(node)) {
            self.drop_focus(doc);
            self.layout_changed();
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn tree_storage_bytes(&self) -> usize { self.node_sets_storage_bytes() }
}
