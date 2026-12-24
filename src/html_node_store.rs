//! The nodes of one document, with the parent and the position of each.
//!
//! The operations here keep the child lists and these facts in step, and each
//! returns a record of what it changed. Whether a node is connected and which
//! of two nodes comes first follow from the parents and positions, so no
//! change has to visit a subtree or renumber the document.
//!
//! Most script code still writes the list directly. Such a write only marks
//! the facts as out of date, and `refresh` derives them again.
use super::{Attribute, Node, NodeKind, Namespace};
use crate::dom_string::DomString;
use std::cmp::Ordering;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The parent record of a node that has none.
const DETACHED: u32 = u32::MAX;

/// Counts steps against the allowance of the caller, who can refuse them.
pub(crate) type Charge<'a> = &'a mut dyn FnMut(usize) -> Result<(), String>;

#[derive(Default)]
pub struct NodeStore {
    nodes: Vec<Node>,
    facts: Vec<Fact>,
    /// A direct write may have changed a child list since the last operation.
    stale: bool,
}

struct Fact {
    parent: u32,
    /// Where the parent listed the node when it was last looked up. Other
    /// children can move it, so every use compares it with the list.
    position: AtomicU32,
}

impl Fact {
    #[inline]
    fn new(parent: u32, position: usize) -> Self { Self { parent, position: AtomicU32::new(position as u32) } }
}

/// One place in a child list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) parent: usize,
    pub(crate) position: usize,
    pub(crate) previous: Option<usize>,
    pub(crate) next: Option<usize>,
}

/// A node that left one place, took another, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Moved {
    pub(crate) node: usize,
    pub(crate) from: Option<Place>,
    pub(crate) to: Option<Place>,
}

impl From<Vec<Node>> for NodeStore {
    fn from(nodes: Vec<Node>) -> Self { Self { nodes, facts: Vec::new(), stale: true } }
}

impl Deref for NodeStore {
    type Target = Vec<Node>;
    #[inline]
    fn deref(&self) -> &Vec<Node> { &self.nodes }
}

impl DerefMut for NodeStore {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<Node> { self.stale = true; &mut self.nodes }
}

impl std::fmt::Debug for NodeStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { self.nodes.fmt(f) }
}

impl IntoIterator for NodeStore {
    type Item = Node;
    type IntoIter = std::vec::IntoIter<Node>;
    fn into_iter(self) -> Self::IntoIter { self.nodes.into_iter() }
}

impl<'a> IntoIterator for &'a NodeStore {
    type Item = &'a Node;
    type IntoIter = std::slice::Iter<'a, Node>;
    fn into_iter(self) -> Self::IntoIter { self.nodes.iter() }
}

impl<'a> IntoIterator for &'a mut NodeStore {
    type Item = &'a mut Node;
    type IntoIter = std::slice::IterMut<'a, Node>;
    fn into_iter(self) -> Self::IntoIter { self.deref_mut().iter_mut() }
}

// The script code does not use every operation yet.
#[allow(dead_code)]
impl NodeStore {
    pub(crate) fn fact_bytes(&self) -> usize { self.facts.capacity() * std::mem::size_of::<Fact>() }

    // Facts

    /// Derive the facts from the child lists if a direct write made them stale.
    #[inline]
    pub(crate) fn refresh(&mut self) -> Result<(), String> {
        if self.stale { self.derive() } else { Ok(()) }
    }

    fn derive(&mut self) -> Result<(), String> {
        let count = self.nodes.len();
        self.facts.clear();
        self.facts.try_reserve(count).map_err(|_| "Cannot reserve node facts.")?;
        self.facts.resize_with(count, || Fact::new(DETACHED, 0));
        for (parent, node) in self.nodes.iter().enumerate() {
            for (position, &child) in node.children.iter().enumerate() {
                let fact = self.facts.get_mut(child).filter(|fact| fact.parent == DETACHED).ok_or("The document tree has an invalid child or repeated parent.")?;
                *fact = Fact::new(parent as u32, position);
            }
        }
        self.stale = false;
        Ok(())
    }

    #[inline]
    fn parent_fact(&self, node: usize) -> u32 { self.facts.get(node).map_or(DETACHED, |fact| fact.parent) }

    #[inline]
    pub(crate) fn parent(&self, node: usize) -> Option<usize> {
        debug_assert!(!self.stale, "a direct write made the node facts stale");
        Some(self.parent_fact(node)).filter(|&parent| parent != DETACHED).map(|parent| parent as usize)
    }

    /// Where the parent lists the node.
    #[inline]
    pub(crate) fn position(&self, node: usize, charge: Charge) -> Result<Option<usize>, String> {
        let Some(parent) = self.parent(node) else { return Ok(None) };
        let children = &self.nodes[parent].children;
        let fact = &self.facts[node];
        let known = fact.position.load(Relaxed) as usize;
        charge(1)?;
        if children.get(known) == Some(&node) { return Ok(Some(known)); }
        // Insertions and removals before the node move it by a few places, so
        // look on both sides of the old one.
        let start = known.min(children.len());
        for distance in 0..=start.max(children.len() - start) {
            if distance % 256 == 0 { charge(children.len().min(256))?; }
            for at in [start.checked_add(distance), start.checked_sub(distance)].into_iter().flatten() {
                if children.get(at) == Some(&node) { fact.position.store(at as u32, Relaxed); return Ok(Some(at)); }
            }
        }
        Err("A parent does not list its child.".into())
    }

    /// The node and its ancestors, from the inside out.
    pub(crate) fn ancestors(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(node), |&node| self.parent(node))
    }

    /// Whether `node` is `other` or one of its ancestors.
    pub(crate) fn contains(&self, node: usize, other: usize, charge: Charge) -> Result<bool, String> {
        for ancestor in self.ancestors(other) {
            charge(1)?;
            if ancestor == node { return Ok(true); }
        }
        Ok(false)
    }

    /// Whether the node belongs to the tree of the document.
    pub(crate) fn connected(&self, node: usize, charge: Charge) -> Result<bool, String> { self.contains(0, node, charge) }

    /// Which of two nodes of one tree comes first. A parent comes before its
    /// children. Nodes of different trees have no order.
    pub(crate) fn compare(&self, one: usize, two: usize, charge: Charge) -> Result<Option<Ordering>, String> {
        let mut paths = [Vec::new(), Vec::new()];
        for (path, node) in paths.iter_mut().zip([one, two]) {
            for ancestor in self.ancestors(node) {
                charge(1)?;
                path.try_reserve(1).map_err(|_| "Cannot reserve a node path.")?;
                path.push(ancestor);
            }
            path.reverse();
        }
        let [one, two] = &paths;
        if one[0] != two[0] { return Ok(None); }
        let shared = one.iter().zip(two).take_while(|(one, two)| one == two).count();
        Ok(Some(match (one.get(shared), two.get(shared)) {
            (Some(&one), Some(&two)) => self.position(one, charge)?.cmp(&self.position(two, charge)?),
            (one, two) => one.is_some().cmp(&two.is_some()),
        }))
    }

    #[inline]
    fn place(&self, parent: usize, position: usize, next: usize) -> Place {
        let children = &self.nodes[parent].children;
        Place { parent, position, previous: position.checked_sub(1).map(|at| children[at]), next: children.get(next).copied() }
    }

    // Changes of the tree

    /// Create a node without a parent.
    #[inline]
    pub(crate) fn create(&mut self, kind: NodeKind, namespace: Namespace) -> Result<usize, String> {
        self.refresh()?;
        let node = self.nodes.len();
        if node >= DETACHED as usize { return Err("Cannot number another node.".into()); }
        self.nodes.try_reserve(1).map_err(|_| "Cannot reserve HTML node.")?;
        self.facts.try_reserve(1).map_err(|_| "Cannot reserve HTML parent record.")?;
        self.nodes.push(Node { kind, namespace, children: Vec::new() });
        self.facts.push(Fact::new(DETACHED, 0));
        Ok(node)
    }

    /// Put a node in front of a child of `parent`, or after its last child.
    /// The node leaves its old place. Nothing changes on an error.
    #[inline]
    pub(crate) fn insert(&mut self, node: usize, parent: usize, before: Option<usize>, charge: Charge) -> Result<Moved, String> {
        self.refresh()?;
        if before.is_some_and(|before| self.parent(before) != Some(parent)) {
            return Err("NotFoundError: The reference node is not a child of this parent.".into());
        }
        // A node without children contains only itself.
        if node == parent || !self.nodes[node].children.is_empty() && self.contains(node, parent, charge)? {
            return Err("HierarchyRequestError: Insertion would create a DOM cycle.".into());
        }
        let before = if before == Some(node) { self.following(node, charge)? } else { before };
        let mut at = match before { Some(before) => self.position(before, charge)?.unwrap_or(0), None => self.nodes[parent].children.len() };
        charge(self.nodes[parent].children.len() - at)?;
        self.nodes[parent].children.try_reserve(1).map_err(|_| "Cannot reserve HTML child edge.")?;
        let from = if self.parent_fact(node) == DETACHED { None } else { self.remove(node, charge)?.from };
        if from.is_some_and(|from| from.parent == parent && from.position < at) { at -= 1; }
        let to = self.place(parent, at, at);
        let children = &mut self.nodes[parent].children;
        if at == children.len() { children.push(node) } else { children.insert(at, node) }
        self.facts[node] = Fact::new(parent as u32, at);
        Ok(Moved { node, from, to: Some(to) })
    }

    fn following(&self, node: usize, charge: Charge) -> Result<Option<usize>, String> {
        let Some((parent, at)) = self.parent(node).zip(self.position(node, charge)?) else { return Ok(None) };
        Ok(self.nodes[parent].children.get(at + 1).copied())
    }

    /// Take a node with its descendants out of its parent.
    #[inline]
    pub(crate) fn remove(&mut self, node: usize, charge: Charge) -> Result<Moved, String> {
        self.refresh()?;
        let Some((parent, at)) = self.parent(node).zip(self.position(node, charge)?) else { return Ok(Moved { node, from: None, to: None }) };
        charge(self.nodes[parent].children.len() - at)?;
        let from = self.place(parent, at, at + 1);
        self.nodes[parent].children.remove(at);
        self.facts[node].parent = DETACHED;
        Ok(Moved { node, from: Some(from), to: None })
    }

    /// Move all children of `from` to the end of `to`. Returns their first
    /// position there and their number.
    pub(crate) fn move_children(&mut self, from: usize, to: usize, charge: Charge) -> Result<(usize, usize), String> {
        self.refresh()?;
        let (start, count) = (self.nodes[to].children.len(), self.nodes[from].children.len());
        if count == 0 { return Ok((start, 0)); }
        if self.contains(from, to, charge)? { return Err("HierarchyRequestError: Insertion would create a DOM cycle.".into()); }
        charge(count)?;
        self.nodes[to].children.try_reserve(count).map_err(|_| "Cannot reserve HTML child edge.")?;
        let mut moved = std::mem::take(&mut self.nodes[from].children);
        for (offset, &child) in moved.iter().enumerate() { self.facts[child] = Fact::new(to as u32, start + offset); }
        self.nodes[to].children.append(&mut moved);
        Ok((start, count))
    }

    /// Put each parent before its children if `ordered`, and drop all nodes
    /// outside the tree of node 0. `renumber` gets the new number of every
    /// old node and the count of those that stay, unless all keep theirs. A
    /// tree deeper than `depth` gives false and is left as it is.
    pub(super) fn settle(&mut self, ordered: bool, depth: usize, check: &dyn Fn() -> Result<(), String>,
        renumber: impl FnOnce(&[usize], usize) -> Result<(), String>) -> Result<bool, String> {
        const UNSEEN: usize = usize::MAX;
        self.refresh()?;
        let count = self.nodes.len();
        let mut numbers = Vec::new();
        numbers.try_reserve_exact(count).map_err(|_| "Cannot verify HTML tree order.")?;
        numbers.resize(count, UNSEEN);
        numbers[0] = 0;
        let mut path = Vec::new();
        path.try_reserve_exact(depth + 1).map_err(|_| "Cannot verify HTML tree depth.")?;
        path.push((0usize, 0usize));
        let mut visited = 1;
        while let Some((parent, next)) = path.last_mut() {
            let Some(&child) = self.nodes[*parent].children.get(*next) else { path.pop(); continue; };
            *next += 1;
            if path.len() > depth { return Ok(false); }
            if numbers[child] != UNSEEN { return Err("Duplicate native tree edge.".into()); }
            numbers[child] = visited;
            visited += 1;
            if visited % 512 == 0 { check()?; }
            path.push((child, 0));
        }
        if visited == count && !ordered { return Ok(true); }
        // Nodes outside the tree go last and are dropped.
        let mut outside = visited;
        for number in &mut numbers { if *number == UNSEEN { *number = outside; outside += 1; } }
        renumber(&numbers, visited)?;
        for (node, fact) in self.nodes.iter_mut().zip(&mut self.facts) {
            for child in &mut node.children { *child = numbers[*child]; }
            if fact.parent != DETACHED { fact.parent = numbers[fact.parent as usize] as u32; }
        }
        for at in 0..count {
            while numbers[at] != at {
                let to = numbers[at];
                self.nodes.swap(at, to);
                self.facts.swap(at, to);
                numbers.swap(at, to);
            }
        }
        self.nodes.truncate(visited);
        self.facts.truncate(visited);
        Ok(true)
    }

    // Changes of one node

    fn attributes_mut(&mut self, node: usize) -> Option<&mut Vec<Attribute>> {
        match &mut self.nodes[node].kind { NodeKind::Element { attrs, .. } => Some(attrs), _ => None }
    }

    /// Add an attribute that the element does not have. The parser keeps the
    /// `id` and `href` of HTML elements apart as well.
    pub(super) fn add_attribute(&mut self, node: usize, attribute: Attribute, id: Option<String>, href: Option<String>) -> Result<(), String> {
        let NodeKind::Element { id: known_id, href: known_href, attrs, .. } = &mut self.nodes[node].kind else { return Err("Invalid HTML document structure.".into()) };
        attrs.try_reserve(1).map_err(|_| "Cannot reserve additional structural attributes.")?;
        if id.is_some() { *known_id = id; }
        if href.is_some() { *known_href = href; }
        attrs.push(attribute);
        Ok(())
    }

    /// Remove an HTML attribute and return it.
    pub(crate) fn remove_attribute(&mut self, node: usize, name: &str) -> Option<Attribute> {
        let attributes = self.attributes_mut(node)?;
        let at = attributes.iter().position(|attribute| attribute.name.html_is(name))?;
        Some(attributes.remove(at))
    }

    /// Add parsed characters to a Text node. False means it is another node.
    #[inline]
    pub(super) fn append_text(&mut self, node: usize, text: &str) -> Result<bool, String> {
        let NodeKind::Text(value) = &mut self.nodes[node].kind else { return Ok(false) };
        value.append_parser_scalar(text)?;
        Ok(true)
    }

    /// Replace the data of a Text, comment or similar node and return the old.
    pub(crate) fn set_text(&mut self, node: usize, text: DomString) -> Option<DomString> {
        match &mut self.nodes[node].kind {
            NodeKind::Text(data) | NodeKind::Cdata(data) | NodeKind::Comment(data) | NodeKind::ProcessingInstruction { data, .. } => Some(std::mem::replace(data, text)),
            NodeKind::Element { .. } | NodeKind::DocumentFragment | NodeKind::DocumentType(_) => None,
        }
    }
}

#[cfg(test)]
#[path = "html_node_store_tests.rs"]
mod tests;
