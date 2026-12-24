//! The nodes of a tree that the parser is building.
//!
//! Only this file creates, inserts, moves and removes parsed nodes. The tree
//! construction rules read them through a shared reference.
use super::*;

/// The parent record of a node that is not in the tree.
const DETACHED: usize = usize::MAX;

/// A parent and the child in front of which a node goes, or its last place.
pub(super) type Place = (usize, Option<usize>);

pub(super) struct Tree {
    document: Document,
    /// The physical parent of every node.
    parents: Vec<usize>,
    /// Attribute names of the html and body elements, for repeated tags.
    root_names: Option<HashSet<String>>,
    body_names: Option<HashSet<String>>,
    /// Steps spent on moves and searches, which can repeat for one input byte.
    work: usize,
}

impl std::ops::Deref for Tree {
    type Target = Document;
    fn deref(&self) -> &Document { &self.document }
}

impl Tree {
    /// A tree that holds only its root record.
    pub(super) fn new(root: &str, mode: DocumentMode) -> Result<Self, String> {
        Ok(Self { document: empty_document(root, mode)?, parents: vec![DETACHED], root_names: None, body_names: None, work: 0 })
    }

    pub(super) fn into_document(self) -> Document { self.document }

    // Document metadata

    pub(super) fn set_mode(&mut self, mode: DocumentMode) { self.document.mode = mode; }

    pub(super) fn set_title(&mut self, title: String) { self.document.title = title; }

    pub(super) fn mark_unsafe_nonce(&mut self, node: usize) -> Result<(), String> {
        self.document.nonce_unsafe_nodes.try_reserve(1).map_err(|_| "Cannot reserve HTML nonce record.")?;
        self.document.nonce_unsafe_nodes.insert(node);
        Ok(())
    }

    // Positions

    pub(super) fn charge(&mut self, units: usize) -> Result<(), String> {
        self.work = self.work.checked_add(units).filter(|&work| work <= crate::javascript::limits::BROWSER.host_work)
            .ok_or("HTML tree construction work limit reached.")?;
        Ok(())
    }

    pub(super) fn parent(&self, node: usize) -> Option<usize> { self.parents.get(node).copied().filter(|&parent| parent != DETACHED) }

    fn position(&mut self, parent: usize, before: usize) -> Result<usize, String> {
        let children = &self.document.nodes[parent].children;
        // The open table is normally the last child, so this ends at once.
        let at = children.iter().rposition(|&node| node == before).ok_or("Missing native table parent edge.")?;
        let after = children.len() - at;
        self.charge(after)?;
        Ok(at)
    }

    /// Whether `node` is `other` or one of its ancestors.
    pub(super) fn contains(&mut self, node: usize, mut other: usize) -> Result<bool, String> {
        while other != DETACHED {
            self.charge(1)?;
            if other == node { return Ok(true); }
            other = self.parents[other];
        }
        Ok(false)
    }

    // Changes

    /// Create a node that is not in the tree yet.
    pub(super) fn create(&mut self, kind: NodeKind, namespace: Namespace) -> Result<usize, String> {
        self.document.nodes.try_reserve(1).map_err(|_| "Cannot reserve HTML node.")?;
        self.parents.try_reserve(1).map_err(|_| "Cannot reserve HTML parent record.")?;
        self.document.nodes.push(Node { kind, namespace, children: Vec::new() });
        self.parents.push(DETACHED);
        Ok(self.document.nodes.len() - 1)
    }

    /// Put a node that has no parent into the tree.
    pub(super) fn insert(&mut self, node: usize, (parent, before): Place) -> Result<(), String> {
        let at = before.map(|before| self.position(parent, before)).transpose()?;
        let children = &mut self.document.nodes[parent].children;
        children.try_reserve(1).map_err(|_| "Cannot reserve HTML child edge.")?;
        match at { Some(at) => children.insert(at, node), None => children.push(node) }
        self.parents[node] = parent;
        Ok(())
    }

    /// Take a node with its descendants out of the tree.
    pub(super) fn remove(&mut self, node: usize) -> Result<(), String> {
        let parent = std::mem::replace(&mut self.parents[node], DETACHED);
        if parent == DETACHED { return Ok(()); }
        let at = self.position(parent, node)?;
        self.document.nodes[parent].children.remove(at);
        Ok(())
    }

    /// Move all children of `from` to the empty node `to`.
    pub(super) fn move_children(&mut self, from: usize, to: usize, check: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
        let children = std::mem::take(&mut self.document.nodes[from].children);
        self.charge(children.len())?;
        for (index, &child) in children.iter().enumerate() {
            if index % 512 == 0 { check()?; }
            self.parents[child] = to;
        }
        self.document.nodes[to].children = children;
        Ok(())
    }

    /// Add characters to the Text node just before a place. Without one the
    /// result is false and nothing changed.
    pub(super) fn extend_text(&mut self, (parent, before): Place, text: &str) -> Result<bool, String> {
        let at = match before {
            None => self.document.nodes[parent].children.len(),
            Some(before) => self.position(parent, before)?,
        };
        let Some(previous) = at.checked_sub(1).map(|at| self.document.nodes[parent].children[at]) else { return Ok(false) };
        let NodeKind::Text(value) = &mut self.document.nodes[previous].kind else { return Ok(false) };
        value.append_parser_scalar(text)?;
        Ok(true)
    }

    /// Add the attributes of a repeated html or body tag that the element lacks.
    pub(super) fn merge_attributes(&mut self, node: usize, tag: &mut Tag, root: bool, check: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
        if tag.attrs.is_empty() { return Ok(()); }
        let names = if root { &mut self.root_names } else { &mut self.body_names };
        let NodeKind::Element { id, href, attrs, .. } = &mut self.document.nodes[node].kind else { return Err("Invalid HTML document structure.".into()) };
        // The same tag can recur throughout the input. Index the names on the
        // first repetition that has attributes and reuse the index afterwards.
        if names.is_none() {
            let mut known = HashSet::new();
            known.try_reserve(attrs.len()).map_err(|_| "Cannot reserve structural attribute index.")?;
            for (index, attr) in attrs.iter().enumerate() {
                if index % 1024 == 0 { check()?; }
                known.insert(tokenizer::copy(attr.name.qualified.as_str())?);
            }
            *names = Some(known);
        }
        let Some(known) = names else { return Ok(()) };
        for (index, (key, value)) in tag.attrs.drain(..).enumerate() {
            if index % 1024 == 0 { check()?; }
            if known.contains(&key) { continue; }
            known.try_reserve(1).map_err(|_| "Cannot grow structural attribute index.")?;
            known.insert(tokenizer::copy(&key)?);
            attrs.try_reserve(1).map_err(|_| "Cannot reserve additional structural attributes.")?;
            if key == "id" { *id = tag.id.take(); } else if key == "href" { *href = tag.href.take(); }
            attrs.push(Attribute::unqualified(key, value));
        }
        Ok(())
    }

    /// Close every details element after the first open one of its named group.
    pub(super) fn close_details_groups(&mut self, scripting: bool, check: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
        let closed = self.document.initially_closed_details(scripting, check)?;
        for &node in &closed {
            let NodeKind::Element { attrs, .. } = &mut self.document.nodes[node].kind else { unreachable!() };
            attrs.retain(|attr| !attr.name.html_is("open"));
        }
        if scripting { self.document.initial_details_closed = closed; }
        Ok(())
    }

    /// Check the real depth after content moved and remove unlinked nodes.
    /// `ordered` also puts each parent before its children. The new places of
    /// all nodes are returned when any changed. False means the tree is too deep.
    pub(super) fn settle(&mut self, ordered: bool, doctype: &mut Option<usize>, check: &dyn Fn() -> Result<(), String>) -> Result<bool, String> {
        let nodes = &mut self.document.nodes;
        let count = nodes.len();
        let mut order = std::mem::take(&mut self.parents);
        order.fill(DETACHED);
        order[0] = 0;
        let mut path = Vec::new();
        path.try_reserve_exact(MAX_DEPTH + 1).map_err(|_| "Cannot verify HTML tree depth.")?;
        path.push((0usize, 0usize));
        let mut visited = 1;
        while let Some((parent, next)) = path.last_mut() {
            let Some(&child) = nodes[*parent].children.get(*next) else { path.pop(); continue; };
            *next += 1;
            if path.len() > MAX_DEPTH { return Ok(false); }
            if order[child] != DETACHED { return Err("Duplicate native tree edge.".into()); }
            order[child] = visited;
            visited += 1;
            if visited % 512 == 0 { check()?; }
            path.push((child, 0));
        }
        if visited == count && !ordered { return Ok(true); }
        // Unlinked records go last and are removed.
        let mut unlinked = visited;
        for place in &mut order { if *place == DETACHED { *place = unlinked; unlinked += 1; } }
        for node in nodes.iter_mut() { for child in &mut node.children { *child = order[*child]; } }
        let flags = &mut self.document.nonce_unsafe_nodes;
        if !flags.is_empty() {
            let mut kept = HashSet::new();
            kept.try_reserve(flags.len()).map_err(|_| "Cannot remap HTML resource flags.")?;
            kept.extend(flags.iter().map(|&node| order[node]).filter(|&node| node < visited));
            *flags = kept;
        }
        *doctype = doctype.map(|node| order[node]);
        for at in 0..count {
            while order[at] != at {
                let to = order[at];
                nodes.swap(at, to);
                order.swap(at, to);
            }
        }
        nodes.truncate(visited);
        Ok(true)
    }
}

/// The result of parsing characters for a context that holds only text.
pub(in crate::html) fn text_fragment(context: &str, scripting: bool, text: DomString) -> Result<Document, String> {
    let mut tree = Tree::new(context, DocumentMode::NoQuirks)?;
    if !text.is_empty() {
        let node = tree.create(NodeKind::Text(text), Namespace::None)?;
        tree.insert(node, (0, None))?;
    }
    tree.document.scripting_enabled = scripting;
    Ok(tree.document)
}

fn empty_document(root: &str, mode: DocumentMode) -> Result<Document, String> {
    Ok(Document {
        kind: DocumentKind::Html,
        mode,
        stylesheet_limits: crate::css::StylesheetLimits::default(),
        media_environment: None,
        title: String::new(),
        content_type: "text/html".into(),
        encoding: crate::text_codec::Encoding::UTF8,
        response_referrer_policy: None,
        meta_referrer_policy: None,
        scripting_enabled: false,
        nonce_unsafe_nodes: HashSet::new(),
        withheld_inline_styles: HashSet::new(),
        ordinary_templates: HashSet::new(),
        style_policy: crate::csp::PolicySet::default(),
        cssom_style_authorized: HashSet::new(),
        mutated_style_attributes: HashSet::new(),
        pending_scroll_styles: crate::css::pending_scroll::Store::new(),
        parser_script_failures: Vec::new(),
        parser_async_scripts: None,
        initial_details_closed: Vec::new(),
        native_focus: NativeNode::default(),
        native_hover: NativeNode::default(),
        fragment_target: NativeNode::default(),
        fragment_focus_start: NativeNode::default(),
        nodes: vec![Node {
            kind: NodeKind::Element { expanded_name: Vec::new(), tag: tokenizer::copy(root)?, id: None, href: None, attrs: Vec::new() },
            children: Vec::new(),
            namespace: Namespace::None,
        }],
    })
}

#[cfg(test)]
impl Tree {
    /// Continue construction of a finished tree.
    pub(super) fn reopen(document: Document) -> Self {
        let mut parents = vec![DETACHED; document.nodes.len()];
        for (parent, node) in document.nodes.iter().enumerate() { for &child in &node.children { parents[child] = parent; } }
        Self { document, parents, root_names: None, body_names: None, work: 0 }
    }

    /// Finish without the nodes that were added since there were `count`.
    pub(super) fn rewind(mut self, count: usize) -> Document {
        self.document.nodes.truncate(count);
        for node in &mut self.document.nodes { node.children.retain(|&child| child < count); }
        self.document
    }
}
