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

    /// Takes the address of this base element, or the page's own without one.
    pub(super) fn follow_base(&mut self, base: Option<usize>) {
        let Some(own) = self.state.location.as_ref().map(|location| location.source.clone()) else { return };
        let named = base.and_then(|node| {
            let address = self.doc.base_address(node)?;
            let target = crate::navigation::resolve(address, &own)
                .and_then(|target| self.state.dynamic.policy.allows_base(usize::MAX, &target).map(|()| target));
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
