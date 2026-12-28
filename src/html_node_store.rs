//! The nodes of one document, with the parent and the position of each.
//!
//! Only the operations here change the node list, a child list, or the kind,
//! text and attributes of a node. Other code reads the nodes as a list. Each
//! operation keeps the parents and positions in step with the child lists, so
//! they are never out of date and no change visits a whole subtree. Whether a
//! node is connected, and which of two nodes comes first, follow from them.
//! The index of element ids is kept in step in the same way.
//!
//! The first group of operations checks its arguments and charges its work to
//! the caller. The second group is for script code that has already admitted
//! all work and storage of a larger change, and cannot fail.
use super::node_ids::Ids;
use super::{Attribute, Node, NodeKind, Namespace};
use crate::dom_string::{DomString, DomStringRef};
use std::cmp::Ordering;
use std::mem::{replace, size_of, take};
use std::ops::Deref;

/// Counts steps against the allowance of the caller, who can refuse them.
pub(crate) type Charge<'a> = &'a mut dyn FnMut(usize) -> Result<(), String>;

#[derive(Default)]
pub struct NodeStore {
    nodes: Vec<Node>,
    facts: Facts,
    /// Whether an animation element was ever made.
    animated: bool,
    /// Whether a `selectedcontent` element was ever made.
    copies_options: bool,
    /// What the parser did after the first script, until all of it is seen.
    pub(super) log: Option<Box<super::construction_log::ConstructionLog>>,
    /// The script that the end of the source cut off.
    pub(super) cut: Option<usize>,
    /// Images whose choice of a file scripts may have changed since this was
    /// read. There is no list while nothing asks for it.
    pub(super) pictures: Option<Vec<usize>>,
    /// Each `picture` whose sources changed while there was such a list, and
    /// the images that came into one while there was none. The parser puts them
    /// there, and the loader has not chosen for the new sources.
    changed_pictures: std::collections::HashSet<usize>,
    late_images: Vec<usize>,
    /// Whether the `loading` attribute of an image has changed.
    pub(super) loading_changed: bool,
    #[cfg(test)]
    written: tests::Written,
}

/// For every node its parent, and where the parent lists it.
#[derive(Default)]
struct Facts {
    parents: Vec<Option<usize>>,
    positions: Vec<usize>,
    ids: Ids,
}

/// The attributes of images and sources that take part in the choice of a file.
const PICTURE_ATTRIBUTES: [&str; 7] = ["srcset", "sizes", "media", "type", "crossorigin", "referrerpolicy", "loading"];

fn copies_option(kind: &NodeKind) -> bool { matches!(kind, NodeKind::Element { tag, .. } if tag == "selectedcontent") }

/// The position record of a node without a parent.
const DETACHED: usize = usize::MAX;

impl Facts {
    #[inline]
    fn push(&mut self) { self.parents.push(None); self.positions.push(DETACHED); }

    #[inline]
    fn set(&mut self, node: usize, parent: usize, position: usize) { self.parents[node] = Some(parent); self.positions[node] = position; }

    #[inline]
    fn clear(&mut self, node: usize) { self.parents[node] = None; self.positions[node] = DETACHED; }

    /// Derive all facts from the child lists.
    fn derive(&mut self, nodes: &[Node]) {
        self.parents.clear();
        self.positions.clear();
        self.parents.resize(nodes.len(), None);
        self.positions.resize(nodes.len(), DETACHED);
        for (parent, node) in nodes.iter().enumerate() {
            for (position, &child) in node.children.iter().enumerate() {
                if self.parents.get(child) == Some(&None) { self.set(child, parent, position); }
            }
        }
        self.ids.fill(nodes);
    }
}

/// Larger buffers for the node list and the facts, or none to keep the old.
#[derive(Default)]
pub(crate) struct Backing {
    pub(crate) nodes: Option<Vec<Node>>,
    pub(crate) parents: Option<Vec<Option<usize>>>,
    pub(crate) positions: Option<Vec<usize>>,
    pub(crate) id_links: Option<Vec<[u32; 2]>>,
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

/// Take over the nodes of a finished tree, in which each has one parent.
impl From<Vec<Node>> for NodeStore {
    fn from(nodes: Vec<Node>) -> Self {
        let animated = nodes.iter().any(|node| super::animation_record(&node.kind, node.namespace));
        let copies_options = nodes.iter().any(|node| copies_option(&node.kind));
        let mut store = Self { nodes, animated, copies_options, ..Self::default() };
        store.facts.derive(&store.nodes);
        store
    }
}

impl Deref for NodeStore {
    type Target = Vec<Node>;
    #[inline]
    fn deref(&self) -> &Vec<Node> { &self.nodes }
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

/// Facts
impl NodeStore {
    /// False means that no node is an animation element.
    pub(crate) fn animated(&self) -> bool { self.animated }
    pub(crate) fn copies_options(&self) -> bool { self.copies_options }

    /// The script without an end tag that the source ended in. It never runs.
    pub(crate) fn cut_script(&self) -> Option<usize> { self.cut }

    /// The size of the facts about one node.
    pub(crate) const FACT_BYTES: usize = size_of::<Option<usize>>() + size_of::<usize>();

    #[cfg(not(test))]
    #[inline]
    fn facts(&self) -> &Facts { &self.facts }

    #[cfg(not(test))]
    #[inline]
    fn update(&mut self) {}

    pub(crate) fn fact_bytes(&self) -> usize {
        self.facts.parents.capacity() * size_of::<Option<usize>>() + self.facts.positions.capacity() * size_of::<usize>() + self.facts.ids.bytes()
    }

    /// Start to index element ids, for a document of up to `limit` nodes.
    pub(crate) fn index_ids(&mut self, limit: usize) -> Result<(), String> {
        self.update();
        self.facts.ids = Ids::new(&self.nodes, limit)?;
        Ok(())
    }

    /// The storage of the id index that grows with the node list, if any.
    pub(crate) fn id_links(&self) -> Option<&Vec<[u32; 2]>> { Some(&self.facts().ids).filter(|ids| ids.built()).map(|ids| &ids.links) }

    /// All nodes with this id, in no particular order, and maybe others.
    pub(crate) fn id_candidates(&self, id: DomStringRef) -> impl Iterator<Item = usize> + '_ { self.facts().ids.candidates(id) }

    /// The parent of every node.
    #[inline]
    pub(crate) fn parents(&self) -> &Vec<Option<usize>> { &self.facts().parents }

    /// Where the parent of every node lists it. The entry of a node without a
    /// parent is no position.
    #[inline]
    pub(crate) fn positions(&self) -> &Vec<usize> { &self.facts().positions }

    #[inline]
    pub(crate) fn parent(&self, node: usize) -> Option<usize> { self.parents().get(node).copied().flatten() }

    #[inline]
    pub(crate) fn position(&self, node: usize) -> Option<usize> { self.positions().get(node).copied().filter(|&position| position != DETACHED) }

    /// The node and its ancestors, from the inside out.
    pub(crate) fn ancestors(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(node), |&node| self.parent(node))
    }

    /// Whether the node belongs to the tree of the document.
    #[inline]
    pub(crate) fn connected(&self, node: usize) -> bool { node < self.nodes.len() && self.ancestors(node).any(|node| node == 0) }

    /// Whether `node` is `other` or one of its ancestors.
    pub(crate) fn contains(&self, node: usize, other: usize, charge: Charge) -> Result<bool, String> {
        for ancestor in self.ancestors(other) {
            charge(1)?;
            if ancestor == node { return Ok(true); }
        }
        Ok(false)
    }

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
            (Some(&one), Some(&two)) => self.position(one).cmp(&self.position(two)),
            (one, two) => one.is_some().cmp(&two.is_some()),
        }))
    }

    #[inline]
    fn place(&self, parent: usize, position: usize, next: usize) -> Place {
        let children = &self.nodes[parent].children;
        Place { parent, position, previous: position.checked_sub(1).map(|at| children[at]), next: children.get(next).copied() }
    }

    /// Record the new positions of the children of `parent` from one on.
    #[inline]
    fn renumber(&mut self, parent: usize, from: usize) {
        for (position, &child) in self.nodes[parent].children.iter().enumerate().skip(from) { self.facts.positions[child] = position; }
    }
}

/// Checked operations
impl NodeStore {
    /// Create a node without a parent.
    #[inline]
    pub(crate) fn create(&mut self, kind: NodeKind, namespace: Namespace) -> Result<usize, String> {
        self.update();
        self.nodes.try_reserve(1).map_err(|_| "Cannot reserve HTML node.")?;
        self.facts.parents.try_reserve(1).map_err(|_| "Cannot reserve HTML parent record.")?;
        self.facts.positions.try_reserve(1).map_err(|_| "Cannot reserve HTML parent record.")?;
        Ok(self.add(kind, namespace))
    }

    /// Put a node in front of a child of `parent`, or after its last child.
    /// The node leaves its old place. Nothing changes on an error.
    #[inline]
    pub(crate) fn insert(&mut self, node: usize, parent: usize, before: Option<usize>, charge: Charge) -> Result<Moved, String> {
        self.update();
        if before.is_some_and(|before| self.parent(before) != Some(parent)) {
            return Err("NotFoundError: The reference node is not a child of this parent.".into());
        }
        // A node without children contains only itself.
        if node == parent || !self.nodes[node].children.is_empty() && self.contains(node, parent, charge)? {
            return Err("HierarchyRequestError: Insertion would create a DOM cycle.".into());
        }
        charge(1 + self.following(before) + self.following(Some(node)))?;
        self.nodes[parent].children.try_reserve(1).map_err(|_| "Cannot reserve HTML child edge.")?;
        Ok(self.place_before(node, parent, before))
    }

    /// The number of children from this one to the last of the same parent.
    #[inline]
    fn following(&self, child: Option<usize>) -> usize {
        let Some((parent, at)) = child.and_then(|child| self.parent(child).zip(self.position(child))) else { return 0 };
        self.nodes[parent].children.len() - at
    }

    /// Take a node with its descendants out of its parent.
    #[inline]
    pub(crate) fn remove(&mut self, node: usize, charge: Charge) -> Result<Moved, String> {
        self.update();
        charge(1 + self.following(Some(node)))?;
        Ok(self.take_out(node))
    }

    /// Move all children of `from` to the end of `to`. Returns their first
    /// position there and their number.
    pub(super) fn move_children(&mut self, from: usize, to: usize, charge: Charge) -> Result<(usize, usize), String> {
        self.update();
        let (start, count) = (self.nodes[to].children.len(), self.nodes[from].children.len());
        if count == 0 { return Ok((start, 0)); }
        if self.contains(from, to, charge)? { return Err("HierarchyRequestError: Insertion would create a DOM cycle.".into()); }
        charge(count)?;
        self.nodes[to].children.try_reserve(count).map_err(|_| "Cannot reserve HTML child edge.")?;
        let mut moved = take(&mut self.nodes[from].children);
        for (offset, &child) in moved.iter().enumerate() { self.facts.set(child, to, start + offset); }
        self.nodes[to].children.append(&mut moved);
        Ok((start, count))
    }

    /// Put each parent before its children if `ordered`, and drop all nodes
    /// outside the tree of node 0. `renumber` gets the new number of every
    /// old node and the count of those that stay, unless all keep theirs.
    pub(super) fn settle(&mut self, ordered: bool, check: &dyn Fn() -> Result<(), String>,
        renumber: impl FnOnce(&[usize], usize) -> Result<(), String>) -> Result<(), String> {
        const UNSEEN: usize = usize::MAX;
        self.update();
        let count = self.nodes.len();
        let mut numbers = Vec::new();
        numbers.try_reserve_exact(count).map_err(|_| "Cannot verify HTML tree order.")?;
        numbers.resize(count, UNSEEN);
        numbers[0] = 0;
        let mut path = Vec::new();
        path.push((0usize, 0usize));
        let mut visited = 1;
        while let Some((parent, next)) = path.last_mut() {
            let Some(&child) = self.nodes[*parent].children.get(*next) else { path.pop(); continue; };
            *next += 1;
            if numbers[child] != UNSEEN { return Err("Duplicate native tree edge.".into()); }
            numbers[child] = visited;
            visited += 1;
            if visited % 512 == 0 { check()?; }
            path.try_reserve(1).map_err(|_| "Cannot verify HTML tree order.")?;
            path.push((child, 0));
        }
        if visited == count && !ordered { return Ok(()); }
        // Nodes outside the tree go last and are dropped.
        let mut outside = visited;
        for number in &mut numbers { if *number == UNSEEN { *number = outside; outside += 1; } }
        renumber(&numbers, visited)?;
        for (node, parent) in self.nodes.iter_mut().zip(&mut self.facts.parents) {
            for child in &mut node.children { *child = numbers[*child]; }
            if let Some(parent) = parent { *parent = numbers[*parent]; }
        }
        for at in 0..count {
            while numbers[at] != at {
                let to = numbers[at];
                self.nodes.swap(at, to);
                self.facts.parents.swap(at, to);
                self.facts.positions.swap(at, to);
                numbers.swap(at, to);
            }
        }
        self.truncate(visited);
        self.facts.ids.fill(&self.nodes);
        Ok(())
    }
}

/// Operations of an admitted change
impl NodeStore {
    /// Use larger buffers that the caller reserved and charged.
    pub(crate) fn grow(&mut self, backing: Backing) {
        self.update();
        fn grow<T>(values: &mut Vec<T>, next: Option<Vec<T>>) { if let Some(mut next) = next { next.append(values); *values = next; } }
        grow(&mut self.nodes, backing.nodes);
        grow(&mut self.facts.parents, backing.parents);
        grow(&mut self.facts.positions, backing.positions);
        grow(&mut self.facts.ids.links, backing.id_links);
    }

    pub(crate) fn grow_children(&mut self, parent: usize, next: Option<Vec<usize>>) {
        if let Some(mut next) = next { next.append(&mut self.nodes[parent].children); self.nodes[parent].children = next; }
    }

    /// Create a node without a parent.
    #[inline]
    pub(crate) fn add(&mut self, kind: NodeKind, namespace: Namespace) -> usize {
        self.update();
        self.animated |= super::animation_record(&kind, namespace);
        self.copies_options |= copies_option(&kind);
        let node = Node { kind, namespace, children: Vec::new() };
        self.facts.push();
        self.facts.ids.push(&node);
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// Exchange a whole record. Its children change as in `replace_children`.
    pub(crate) fn swap_record(&mut self, node: usize, record: &mut Node) {
        self.update();
        for &child in &self.nodes[node].children { self.facts.clear(child); }
        for &child in &record.children { self.take_out(child); }
        for (position, &child) in record.children.iter().enumerate() { self.facts.set(child, node, position); }
        self.animated |= super::animation_record(&record.kind, record.namespace);
        self.copies_options |= copies_option(&record.kind);
        std::mem::swap(&mut self.nodes[node], record);
        self.id_changed(node);
    }

    /// Note the images that depend on this child of a `picture`: itself, or
    /// all images next to a `source`.
    fn picture_child(&mut self, parent: usize, child: usize) {
        if self.pictures.is_none() && self.changed_pictures.is_empty() || !self.is_html(parent, "picture") { return; }
        self.picture_member(parent, child);
    }

    #[cold]
    fn picture_member(&mut self, parent: usize, child: usize) {
        if self.pictures.is_none() {
            if self.is_html(child, "img") && self.changed_pictures.contains(&parent) { self.late_images.push(child); }
            return;
        }
        let mut found = Vec::new();
        if self.is_html(child, "img") { found.push(child); }
        else if self.is_html(child, "source") {
            self.changed_pictures.insert(parent);
            found.extend(self.nodes[parent].children.iter().copied().filter(|&child| self.is_html(child, "img")));
        }
        if let Some(pictures) = &mut self.pictures { pictures.extend(found); }
    }

    /// Note a changed attribute that takes part in the choice of a file. A new
    /// `src` is a request of its own. Two attributes count only when they mean
    /// something else than with their old value.
    fn picture_attribute(&mut self, element: usize, name: &str, old: Option<&DomString>) {
        if name == "loading" { self.loading_changed |= self.is_html(element, "img"); return; }
        let Some(pictures) = &mut self.pictures else { return };
        let node = &self.nodes[element];
        let NodeKind::Element { tag, .. } = &node.kind else { return };
        if node.namespace != Namespace::Html { return; }
        if tag == "img" && matches!(name, "crossorigin" | "referrerpolicy") {
            let NodeKind::Element { attrs, .. } = &node.kind else { return };
            let new = attrs.iter().find(|attribute| attribute.name.html_is(name)).map(|attribute| &attribute.value);
            // Text that is no Unicode is an unknown keyword.
            let marks = |value: Option<&DomString>| {
                let value = value.map(|value| value.scalar().unwrap_or("?"));
                let (cors, policy) = if name == "crossorigin" { (value, None) } else { (None, value) };
                crate::http::image_request::ImageMarks::new(cors, policy, None)
            };
            if marks(old) == marks(new) { return; }
        }
        match (tag.as_str(), name) {
            ("img", "srcset" | "sizes" | "crossorigin" | "referrerpolicy") => pictures.push(element),
            ("source", "srcset" | "sizes" | "media" | "type") => if let Some(parent) = self.parent(element) { self.picture_child(parent, element); },
            _ => {}
        }
    }

    fn is_html(&self, node: usize, name: &str) -> bool {
        let node = &self.nodes[node];
        node.namespace == Namespace::Html && matches!(&node.kind, NodeKind::Element { tag, .. } if tag == name)
    }

    /// Begin to note such images, or end it. Returns the old list.
    pub(crate) fn note_pictures(&mut self, mut list: Option<Vec<usize>>) -> Option<Vec<usize>> {
        if let Some(list) = &mut list { list.append(&mut self.late_images); }
        replace(&mut self.pictures, list)
    }

    pub(crate) fn pictures_changed(&self) -> bool { self.pictures.as_ref().is_some_and(|pictures| !pictures.is_empty()) }

    pub(crate) fn picture_changed(&self, node: usize) -> bool { self.pictures.as_ref().is_some_and(|pictures| pictures.contains(&node)) }

    /// How many such changes wait, and whether one after them was of this image.
    pub(crate) fn picture_changes(&self) -> usize { self.pictures.as_ref().map_or(0, Vec::len) }

    pub(crate) fn picture_changed_since(&self, node: usize, changes: usize) -> bool {
        self.pictures.as_ref().and_then(|pictures| pictures.get(changes..)).is_some_and(|later| later.contains(&node))
    }

    /// Whether a script has changed how an image loads since the last call.
    pub(crate) fn take_loading_changed(&mut self) -> bool { take(&mut self.loading_changed) }

    pub(crate) fn take_changed_pictures(&mut self) -> Vec<usize> { self.pictures.as_mut().map(take).unwrap_or_default() }

    /// Put a node in front of a child of `parent`, or after its last child.
    /// The node leaves its old place, and does not contain the new parent.
    #[inline]
    pub(crate) fn place_before(&mut self, node: usize, parent: usize, before: Option<usize>) -> Moved {
        self.update();
        if before.is_none() && self.facts.parents[node].is_none() {
            // The usual case in the parser: a new node becomes the last child.
            let children = &mut self.nodes[parent].children;
            let to = Place { parent, position: children.len(), previous: children.last().copied(), next: None };
            children.push(node);
            self.facts.set(node, parent, to.position);
            self.picture_child(parent, node);
            return Moved { node, from: None, to: Some(to) };
        }
        // In front of itself means where it is.
        let next = before.and_then(|before| if before == node { self.next_sibling(node) } else { Some(before) });
        let from = self.take_out(node).from;
        let at = next.and_then(|next| self.position(next)).unwrap_or(self.nodes[parent].children.len());
        let to = self.place(parent, at, at);
        self.facts.set(node, parent, at);
        let children = &mut self.nodes[parent].children;
        if at == children.len() { children.push(node); } else { children.insert(at, node); self.renumber(parent, at + 1); }
        self.picture_child(parent, node);
        Moved { node, from, to: Some(to) }
    }

    pub(crate) fn next_sibling(&self, node: usize) -> Option<usize> {
        self.nodes[self.parent(node)?].children.get(self.position(node)? + 1).copied()
    }

    /// Take a node with its descendants out of its parent.
    #[inline]
    pub(crate) fn take_out(&mut self, node: usize) -> Moved {
        self.update();
        let Some((parent, at)) = self.parent(node).zip(self.position(node)) else { return Moved { node, from: None, to: None } };
        let from = self.place(parent, at, at + 1);
        self.nodes[parent].children.remove(at);
        self.facts.clear(node);
        self.renumber(parent, at);
        self.picture_child(parent, node);
        Moved { node, from: Some(from), to: None }
    }

    /// Give a node this list of children and return the old one. Nodes that
    /// are only in the old list lose their parent. New ones leave theirs.
    pub(crate) fn replace_children(&mut self, parent: usize, children: Vec<usize>) -> Vec<usize> {
        self.update();
        let old = take(&mut self.nodes[parent].children);
        for &child in &old { self.facts.clear(child); }
        for &child in &children { self.take_out(child); }
        for (position, &child) in children.iter().enumerate() { self.facts.set(child, parent, position); }
        self.nodes[parent].children = children;
        if self.pictures.is_some() && self.is_html(parent, "picture") {
            for child in old.iter().copied().chain(self.nodes[parent].children.clone()) { self.picture_member(parent, child); }
        }
        old
    }

    /// Take all children out. The list keeps its storage.
    pub(crate) fn clear_children(&mut self, parent: usize) {
        self.update();
        if self.pictures.is_some() && self.is_html(parent, "picture") {
            for child in self.nodes[parent].children.clone() { self.picture_member(parent, child); }
        }
        for child in self.nodes[parent].children.drain(..) { self.facts.clear(child); }
    }

    /// Put these nodes in front of a child of `parent`, or
    /// after its last child. They leave their old places.
    pub(crate) fn place_all_before(&mut self, nodes: &[usize], parent: usize, before: Option<usize>) {
        self.update();
        for &node in nodes { self.take_out(node); }
        let at = before.and_then(|before| self.position(before)).unwrap_or(self.nodes[parent].children.len());
        self.nodes[parent].children.splice(at..at, nodes.iter().copied());
        for &node in nodes { self.facts.parents[node] = Some(parent); }
        self.renumber(parent, at);
        for &node in nodes { self.picture_child(parent, node); }
    }

    /// Drop the last nodes, to which no other node refers.
    pub(crate) fn truncate(&mut self, count: usize) {
        self.update();
        debug_assert!(self.facts.parents.iter().enumerate().all(|(node, parent)| parent.is_none_or(|parent| (parent < count) == (node < count))));
        self.nodes.truncate(count);
        self.facts.parents.truncate(count);
        self.facts.positions.truncate(count);
        self.facts.ids.truncate(count);
    }

    // Changes of one node

    /// Enter the node in the index again after its `id` attribute changed.
    #[inline]
    fn id_changed(&mut self, node: usize) {
        self.update();
        self.facts.ids.leave(node);
        self.facts.ids.join(node, &self.nodes[node]);
    }

    fn attributes(&mut self, node: usize) -> Option<&mut Vec<Attribute>> {
        match &mut self.nodes[node].kind { NodeKind::Element { attrs, .. } => Some(attrs), _ => None }
    }

    /// Add an attribute that the element does not have. The parser keeps the
    /// `id` and `href` of HTML elements apart as well.
    pub(super) fn add_attribute(&mut self, node: usize, attribute: Attribute, id: Option<String>, href: Option<String>) -> Result<(), String> {
        let NodeKind::Element { id: known_id, href: known_href, attrs, .. } = &mut self.nodes[node].kind else { return Err("Invalid HTML document structure.".into()) };
        attrs.try_reserve(1).map_err(|_| "Cannot reserve additional structural attributes.")?;
        if id.is_some() { *known_id = id; }
        if href.is_some() { *known_href = href; }
        let is_id = attribute.name.html_is("id");
        attrs.push(attribute);
        if is_id { self.id_changed(node); }
        Ok(())
    }

    pub(crate) fn grow_attributes(&mut self, element: usize, next: Option<Vec<Attribute>>) {
        if let (Some(mut next), Some(attributes)) = (next, self.attributes(element)) { next.append(attributes); *attributes = next; }
    }

    /// Set the value of the attribute at `slot`, which keeps its name, and
    /// return the old value. Without a slot the attribute is added.
    pub(crate) fn set_attribute(&mut self, element: usize, slot: Option<usize>, attribute: Attribute) -> Option<DomString> {
        let attributes = self.attributes(element)?;
        let name = &slot.map_or(&attribute, |slot| &attributes[slot]).name;
        let is_id = name.html_is("id");
        let picture = PICTURE_ATTRIBUTES.iter().find(|known| name.html_is(known)).copied();
        let old = match slot {
            Some(slot) => Some(replace(&mut attributes[slot].value, attribute.value)),
            None => { attributes.push(attribute); None }
        };
        if is_id { self.id_changed(element); }
        if let Some(name) = picture { self.picture_attribute(element, name, old.as_ref()); }
        old
    }

    /// Give an attribute another prefix, as an attribute node with one does.
    pub(crate) fn rename_attribute(&mut self, element: usize, slot: usize, name: super::AttributeName) {
        if let Some(attributes) = self.attributes(element) { attributes[slot].name = name; }
        self.id_changed(element);
    }

    pub(crate) fn take_attribute(&mut self, element: usize, slot: usize) -> Option<Attribute> {
        let attribute = self.attributes(element)?.remove(slot);
        if attribute.name.html_is("id") { self.id_changed(element); }
        if let Some(name) = PICTURE_ATTRIBUTES.iter().find(|known| attribute.name.html_is(known)) { self.picture_attribute(element, name, Some(&attribute.value)); }
        Some(attribute)
    }

    /// Remove an HTML attribute and return it.
    pub(crate) fn remove_attribute(&mut self, node: usize, name: &str) -> Option<Attribute> {
        let slot = self.attributes(node)?.iter().position(|attribute| attribute.name.html_is(name))?;
        self.take_attribute(node, slot)
    }

    /// Keep the parsed form of the `id` attribute in step.
    pub(crate) fn set_id(&mut self, element: usize, value: Option<String>) {
        if let NodeKind::Element { id, .. } = &mut self.nodes[element].kind { *id = value; }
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
            NodeKind::Text(data) | NodeKind::Cdata(data) | NodeKind::Comment(data) | NodeKind::ProcessingInstruction { data, .. } => Some(replace(data, text)),
            NodeKind::Element { .. } | NodeKind::DocumentFragment | NodeKind::DocumentType(_) => None,
        }
    }
}

#[cfg(test)]
#[path = "html_node_store_tests.rs"]
mod tests;
