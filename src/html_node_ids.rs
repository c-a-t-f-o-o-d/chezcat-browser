//! Finds nodes by the value of their `id` attribute.
//!
//! A hash table with a fixed number of lists. Each list runs through the nodes
//! that belong to it, so that a node joins or leaves its list in one step and
//! needs no storage beyond its own two links.
use super::{Node, NodeKind};
use crate::dom_string::DomStringRef;

const NONE: u32 = u32::MAX;
/// Marks a link that names a list instead of a node.
const LIST: u32 = 1 << 31;

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct Ids {
    /// The first node of each list. There are none until ids are looked up.
    lists: Vec<u32>,
    /// For every node the one before it, or its list, and the one after it.
    pub(super) links: Vec<[u32; 2]>,
}

/// The value of the `id` attribute, unless it is empty.
pub(super) fn id(node: &Node) -> Option<DomStringRef<'_>> {
    let NodeKind::Element { attrs, .. } = &node.kind else { return None };
    attrs.iter().find(|attribute| attribute.name.html_is("id")).map(|attribute| attribute.value.view()).filter(|id| !id.is_empty())
}

impl Ids {
    /// An index for up to about `limit` nodes. It does not grow beyond that.
    pub(super) fn new(nodes: &[Node], limit: usize) -> Result<Self, String> {
        let mut ids = Self::default();
        let count = (limit.max(nodes.len()) / 4).max(1).next_power_of_two();
        ids.lists.try_reserve_exact(count).map_err(|_| "Cannot reserve the element id index.")?;
        ids.lists.resize(count, NONE);
        ids.links.try_reserve_exact(nodes.len()).map_err(|_| "Cannot reserve the element id index.")?;
        ids.fill(nodes);
        Ok(ids)
    }

    pub(super) fn built(&self) -> bool { !self.lists.is_empty() }

    pub(super) fn bytes(&self) -> usize { self.lists.capacity() * size_of::<u32>() + self.links.capacity() * size_of::<[u32; 2]>() }

    /// Start again with these nodes.
    pub(super) fn fill(&mut self, nodes: &[Node]) {
        if !self.built() { return; }
        self.lists.fill(NONE);
        self.links.clear();
        for node in nodes { self.push(node); }
    }

    fn list(&self, id: DomStringRef) -> usize {
        let hash = id.code_units().fold(0xcbf2_9ce4_8422_2325_u64, |hash, unit| (hash ^ u64::from(unit)).wrapping_mul(0x0100_0000_01b3));
        (hash ^ hash >> 32) as usize & (self.lists.len() - 1)
    }

    /// Add the next node of the document.
    pub(super) fn push(&mut self, node: &Node) {
        if !self.built() { return; }
        self.links.push([NONE; 2]);
        self.join(self.links.len() - 1, node);
    }

    /// Enter a node that is in no list, if it has an id.
    pub(super) fn join(&mut self, at: usize, node: &Node) {
        if !self.built() { return; }
        let Some(id) = id(node) else { return };
        let list = self.list(id);
        let next = std::mem::replace(&mut self.lists[list], at as u32);
        self.links[at] = [LIST | list as u32, next];
        if next != NONE { self.links[next as usize][0] = at as u32; }
    }

    pub(super) fn leave(&mut self, at: usize) {
        let Some([previous, next]) = self.links.get_mut(at).map(|links| std::mem::replace(links, [NONE; 2])) else { return };
        if previous == NONE { return; }
        if previous & LIST != 0 { self.lists[(previous & !LIST) as usize] = next; } else { self.links[previous as usize][1] = next; }
        if next != NONE { self.links[next as usize][0] = previous; }
    }

    /// Drop the last nodes.
    pub(super) fn truncate(&mut self, count: usize) {
        for at in count..self.links.len() { self.leave(at); }
        self.links.truncate(count);
    }

    /// The nodes in the list for this id, in no particular order. Other ids
    /// can share the list.
    pub(super) fn candidates(&self, id: DomStringRef) -> impl Iterator<Item = usize> + '_ {
        let first = if self.built() { self.lists[self.list(id)] } else { NONE };
        let node = |at: u32| (at != NONE).then_some(at as usize);
        std::iter::successors(node(first), move |&at| node(self.links[at][1]))
    }
}
