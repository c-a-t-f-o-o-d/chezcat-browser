//! The address that relative addresses of the page start from. The first
//! `base` element with an address decides it, and else the page's own address.
//! https://html.spec.whatwg.org/multipage/urls-and-fetching.html#document-base-url
use super::*;

impl Document {
    /// The address that an HTML `base` element names.
    pub(super) fn base_address(&self, node: usize) -> Option<&str> {
        if self.nodes[node].namespace != crate::html::Namespace::Html || tag(self, node) != "base" { return None; }
        self.attr(node, "href")
    }

    /// The first `base` element of the document that names an address.
    pub(crate) fn first_base(&self) -> Option<usize> {
        let mut next = Some(0);
        while let Some(node) = next {
            if self.base_address(node).is_some() { return Some(node); }
            next = self.next_active(node);
        }
        None
    }

    /// Base elements of the markup that are not in the document yet.
    pub(super) fn unreached_bases(&self) -> Vec<usize> {
        (0..self.nodes.len()).filter(|&node| self.base_address(node).is_some() && !self.nodes.connected(node)).collect()
    }
}

/// The addresses that the pictures of the markup start from. An image settles
/// its address before the next script runs. A `base` element that comes later
/// has no effect on it.
/// https://html.spec.whatwg.org/multipage/images.html#update-the-image-data
pub(crate) struct PictureBases {
    page: crate::navigation::Location,
    base: crate::navigation::Location,
    /// The last script before the base element. Images before it start from
    /// the address of the page.
    script: Option<usize>,
}

impl PictureBases {
    pub(crate) fn new(doc: &Document, page: &crate::navigation::Location, base: &crate::navigation::Location) -> Self {
        let first = doc.first_base().filter(|_| page.url.is_some() || page.path.is_some());
        let script = first.and_then(|first| (0..first).rev().find(|&node| crate::html::html_name(&doc.nodes[node]) == "script"));
        Self { page: page.clone(), base: base.clone(), script }
    }

    pub(crate) fn of(&self, image: usize) -> &crate::navigation::Location {
        if self.script.is_some_and(|script| image < script) { &self.page } else { &self.base }
    }
}

impl Bridge<'_> {
    /// Admits the walks before and after the change, and the new address.
    pub(super) fn prepare_base_change(&mut self) -> Result<Option<usize>, String> {
        self.state.work(self.doc.nodes.len().saturating_mul(3))?;
        let longest = (0..self.doc.nodes.len()).filter_map(|node| self.doc.base_address(node)).max_by_key(|address| address.len()).unwrap_or("");
        let cost = dom_compat::url_copy_cost(longest, self.state.location.as_ref().map(|location| &location.source))?;
        self.state.work(cost)?;
        self.state.copies(cost.saturating_mul(2))?;
        Ok(self.doc.first_base())
    }

    /// Follows a change of the elements in `changed`. An element that stays in
    /// charge keeps the address it had, also after the page changed its own.
    pub(super) fn commit_base_change(&mut self, old: Option<usize>, changed: &[usize]) {
        let new = self.doc.first_base();
        if new != old || new.is_some_and(|node| changed.contains(&node)) { self.follow_base(new); }
    }

    /// The parser has gone on. A base element that it reached counts from here.
    pub(super) fn follow_parsed_bases(&mut self) {
        let Some(rest) = &mut self.state.writing.rest else { return };
        let doc = &*self.doc;
        let reached: Vec<_> = rest.bases.extract_if(.., |node| doc.nodes.connected(*node)).collect();
        if reached.is_empty() { return; }
        if let Some(first) = self.doc.first_base().filter(|first| reached.contains(first)) { self.follow_parsed_base(Some(first), first); }
    }

    /// The same for a base element of the markup. Only the policies before
    /// `node` count for it.
    pub(super) fn follow_parsed_base(&mut self, base: Option<usize>, node: usize) {
        // A document without an address of its own keeps the one that it got.
        if self.state.location.as_ref().is_some_and(|location| location.source.url.is_some() || location.source.path.is_some()) {
            self.take_base(base, node);
        }
    }

    /// Takes the address of this base element, or the page's own without one.
    pub(super) fn follow_base(&mut self, base: Option<usize>) { self.take_base(base, usize::MAX); }

    fn take_base(&mut self, base: Option<usize>, policy_node: usize) {
        let Some(own) = self.state.location.as_ref().map(|location| location.source.clone()) else { return };
        let named = base.and_then(|node| {
            let address = self.doc.base_address(node)?;
            let target = crate::navigation::resolve(address, &own)
                .and_then(|target| self.state.dynamic.policy.allows_base(policy_node, &target).map(|()| target));
            match target {
                Ok(target) => Some(target),
                Err(error) => { self.state.log(&format!("BASE skipped: {error}")); None }
            }
        });
        self.state.history.document_base = named.is_none();
        self.state.dynamic.base = Some(named.unwrap_or(own));
        self.state.dynamic.base_changed = true;
        self.state.layout_changed();
    }
}

impl Page {
    /// The address that relative addresses start from, and whether it is the
    /// address of the page itself.
    pub(crate) fn document_base(&self) -> Option<(crate::navigation::Location, bool)> {
        self.state.dynamic.base.clone().map(|base| (base, self.state.history.document_base))
    }

    /// Whether a script changed the base since the last call.
    pub(crate) fn take_base_change(&mut self) -> bool { std::mem::take(&mut self.state.dynamic.base_changed) }
}

#[cfg(test)]
#[path = "script_document_base_tests.rs"]
mod tests;
