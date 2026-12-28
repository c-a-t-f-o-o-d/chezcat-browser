//! The nodes of a tree that the parser is building.
//!
//! Only this file changes parsed nodes, through the operations of the node
//! store. The tree construction rules read them through a shared reference.
use super::*;
use crate::html::construction_log::{ConstructionLog, Played};

/// A parent and the child in front of which a node goes, or its last place.
pub(super) type Place = (usize, Option<usize>);

pub(super) struct Tree {
    document: Document,
    /// Attribute names of the html and body elements, for repeated tags.
    root_names: Option<HashSet<String>>,
    body_names: Option<HashSet<String>>,
    /// Steps spent on moves and searches, which can repeat for one input byte.
    work: usize,
    /// What changed, for a document that scripts already see.
    events: Option<Vec<Played>>,
}

impl std::ops::Deref for Tree {
    type Target = Document;
    fn deref(&self) -> &Document { &self.document }
}

impl Tree {
    /// A tree that holds only its root record.
    pub(super) fn new(root: &str, mode: DocumentMode) -> Result<Self, String> {
        let document = empty_document(root, mode)?;
        Ok(Self { document, root_names: None, body_names: None, work: 0, events: None })
    }

    pub(super) fn into_document(self) -> Document { self.document }

    /// Report changes from here on instead of writing them down.
    pub(super) fn report(&mut self) { self.events = Some(Vec::new()); }

    pub(super) fn take_events(&mut self) -> Vec<Played> { self.events.as_mut().map(std::mem::take).unwrap_or_default() }

    /// Work on this document, or give it back. Scripts may have changed it.
    pub(super) fn exchange(&mut self, document: &mut Document) {
        std::mem::swap(&mut self.document, document);
        (self.root_names, self.body_names) = (None, None);
    }

    fn event(&mut self, event: Played) -> Result<bool, String> {
        let Some(events) = &mut self.events else { return Ok(false) };
        events.try_reserve(1).map_err(|_| "Cannot reserve HTML parser changes.")?;
        events.push(event);
        Ok(true)
    }

    // Document metadata

    pub(super) fn set_mode(&mut self, mode: DocumentMode) { self.document.mode = mode; }

    pub(super) fn set_title(&mut self, title: String) { self.document.title = title; }

    pub(super) fn mark_unsafe_nonce(&mut self, node: usize) -> Result<(), String> {
        self.document.nonce_unsafe_nodes.try_reserve(1).map_err(|_| "Cannot reserve HTML nonce record.")?;
        self.document.nonce_unsafe_nodes.insert(node);
        Ok(())
    }

    // Positions

    /// The nodes, and the function that charges their operations.
    fn store(&mut self) -> (&mut NodeStore, impl FnMut(usize) -> Result<(), String> + '_) {
        let Self { document, work, .. } = self;
        (&mut document.nodes, move |units| {
            *work = work.checked_add(units).filter(|&work| work <= crate::javascript::limits::BROWSER.host_work)
                .ok_or("HTML tree construction work limit reached.")?;
            Ok(())
        })
    }

    /// Count this much work, which can repeat for one input byte.
    pub(super) fn charge(&mut self, units: usize) -> Result<(), String> { self.store().1(units) }

    /// Whether scripts see each change as it happens.
    pub(super) fn reports(&self) -> bool { self.events.is_some() }

    pub(super) fn parent(&self, node: usize) -> Option<usize> { self.document.nodes.parent(node) }

    /// Whether `node` is `other` or one of its ancestors.
    pub(super) fn contains(&mut self, node: usize, other: usize) -> Result<bool, String> {
        let (nodes, mut charge) = self.store();
        nodes.contains(node, other, &mut charge)
    }

    // Changes

    /// Write a change down once there was a script.
    fn log(&mut self, change: impl FnOnce(&mut ConstructionLog) -> Result<(), String>) -> Result<(), String> {
        self.document.nodes.log.as_mut().map_or(Ok(()), |log| change(log))
    }

    /// Write down the end tag of a script, which starts the log.
    pub(super) fn log_script(&mut self, node: usize) -> Result<(), String> {
        self.document.nodes.log.get_or_insert_default().script(node)
    }

    /// The script that the input ended in.
    pub(super) fn cut_script(&mut self, node: usize) { self.document.nodes.cut = Some(node); }

    /// Create a node that is not in the tree yet.
    pub(super) fn create(&mut self, kind: NodeKind, namespace: Namespace) -> Result<usize, String> {
        self.document.nodes.create(kind, namespace)
    }

    /// Use the record of a node that was never in the document for another.
    pub(super) fn renew(&mut self, node: usize, kind: NodeKind, namespace: Namespace) {
        self.document.nonce_unsafe_nodes.remove(&node);
        self.document.nodes.swap_record(node, &mut Node { kind, namespace, children: Vec::new() });
    }

    pub(super) fn report_new(&mut self, node: usize) -> Result<(), String> { self.event(Played::New(node)).map(|_| ()) }

    /// Put a node into the tree. It leaves its old place.
    pub(super) fn insert(&mut self, node: usize, (parent, before): Place) -> Result<(), String> {
        let moved = {
            let (nodes, mut charge) = self.store();
            nodes.insert(node, parent, before, &mut charge)?
        };
        if self.event(Played::Move(moved))? { return Ok(()); }
        self.log(|log| log.moved(moved))
    }

    /// Take a node with its descendants out of the tree.
    pub(super) fn remove(&mut self, node: usize) -> Result<(), String> {
        let moved = {
            let (nodes, mut charge) = self.store();
            nodes.remove(node, &mut charge)?
        };
        if self.event(Played::Move(moved))? { return Ok(()); }
        self.log(|log| log.moved(moved))
    }

    /// Move all children of `from` to the empty node `to`.
    pub(super) fn move_children(&mut self, from: usize, to: usize, check: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
        check()?;
        if self.events.is_some() {
            while let Some(&child) = self.document.nodes[from].children.first() { self.insert(child, (to, None))?; }
            return Ok(());
        }
        {
            let (nodes, mut charge) = self.store();
            nodes.move_children(from, to, &mut charge)?;
        }
        self.log(|log| log.children(from, to))
    }

    /// Add characters to the Text node just before a place. Without one the
    /// result is false and nothing changed.
    pub(super) fn extend_text(&mut self, (parent, before): Place, text: &str) -> Result<bool, String> {
        let nodes = &mut self.document.nodes;
        let at = match before {
            None => nodes[parent].children.len(),
            Some(before) => nodes.position(before).ok_or("Missing native table parent edge.")?,
        };
        let Some(previous) = at.checked_sub(1).map(|at| nodes[parent].children[at]) else { return Ok(false) };
        let NodeKind::Text(known) = &nodes[previous].kind else { return Ok(false) };
        // A script can write characters that the parser cannot continue.
        if known.raw_units().is_some() { return Ok(false); }
        let length = known.as_str().len();
        nodes.append_text(previous, text)?;
        if let Some(events) = &self.events {
            if !matches!(events.last(), Some(Played::Text(last, _)) if *last == previous) { self.event(Played::Text(previous, length))?; }
            return Ok(true);
        }
        self.log(|log| log.text(previous, length))?;
        Ok(true)
    }

    /// Add the attributes of a repeated html or body tag that the element lacks.
    pub(super) fn merge_attributes(&mut self, node: usize, tag: &mut Tag, root: bool, check: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
        if tag.attrs.is_empty() { return Ok(()); }
        let names = if root { &mut self.root_names } else { &mut self.body_names };
        let NodeKind::Element { attrs, .. } = &(*self.document.nodes)[node].kind else { return Err("Invalid HTML document structure.".into()) };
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
        let mut added = 0;
        for (index, (key, value)) in tag.attrs.drain(..).enumerate() {
            if index % 1024 == 0 { check()?; }
            if known.contains(&key) { continue; }
            known.try_reserve(1).map_err(|_| "Cannot grow structural attribute index.")?;
            known.insert(tokenizer::copy(&key)?);
            if let Some(events) = &mut self.events { events.push(Played::Attribute(node, tokenizer::copy(&key)?)); }
            let (id, href) = (if key == "id" { tag.id.take() } else { None }, if key == "href" { tag.href.take() } else { None });
            self.document.nodes.add_attribute(node, Attribute::unqualified(key, value), id, href)?;
            added += 1;
        }
        self.log(|log| log.attributes(node, added))
    }

    /// Close every details element after the first open one of its named group.
    pub(super) fn close_details_groups(&mut self, scripting: bool, check: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
        close_details_groups(&mut self.document, scripting, check)
    }

    /// Remove unlinked nodes after content moved.
    /// `ordered` also puts each parent before its children.
    pub(super) fn settle(&mut self, ordered: bool, doctype: &mut Option<usize>, check: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
        let Document { nodes, nonce_unsafe_nodes: flags, .. } = &mut self.document;
        let mut renumbered = false;
        let mut cut = nodes.cut;
        nodes.settle(ordered, check, |numbers, count| {
            renumbered = true;
            if !flags.is_empty() {
                let mut kept = HashSet::new();
                kept.try_reserve(flags.len()).map_err(|_| "Cannot remap HTML resource flags.")?;
                kept.extend(flags.iter().map(|&node| numbers[node]).filter(|&node| node < count));
                *flags = kept;
            }
            *doctype = doctype.map(|node| numbers[node]);
            cut = cut.map(|node| numbers[node]).filter(|&node| node < count);
            Ok(())
        })?;
        // The log has the old numbers.
        if renumbered { nodes.log = None; }
        nodes.cut = cut;
        Ok(())
    }
}

pub(in crate::html) fn close_details_groups(document: &mut Document, scripting: bool, check: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
    let closed = document.initially_closed_details(scripting, check)?;
    for &node in &closed { document.nodes.remove_attribute(node, "open"); }
    if scripting { document.initial_details_closed = closed; }
    Ok(())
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

pub(in crate::html) fn empty_document(root: &str, mode: DocumentMode) -> Result<Document, String> {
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
        sheet_choice: Default::default(),
        response_language: String::new(),
        ordinary_templates: HashSet::new(),
        style_policy: crate::csp::PolicySet::default(),
        cssom_style_authorized: HashSet::new(),
        mutated_style_attributes: HashSet::new(),
        pending_scroll_styles: crate::css::pending_scroll::Store::new(),
        svg_times: Default::default(),
        parser_script_failures: Vec::new(),
        parser_async_scripts: None,
        initial_details_closed: Vec::new(),
        styles_missing_imports: Vec::new(),
        native_focus: NativeNode::default(),
        native_hover: NativeNode::default(),
        user_action: Default::default(),
        fragment_target: NativeNode::default(),
        fragment_focus_start: NativeNode::default(),
        nodes: NodeStore::from(vec![Node {
            kind: NodeKind::Element { expanded_name: Vec::new(), tag: tokenizer::copy(root)?, id: None, href: None, attrs: Vec::new() },
            children: Vec::new(),
            namespace: Namespace::None,
        }]),
    })
}

#[cfg(test)]
impl Tree {
    /// Continue construction of a finished tree.
    pub(super) fn reopen(document: Document) -> Self {
        Self { document, root_names: None, body_names: None, work: 0, events: None }
    }

    /// Finish without the nodes that were added since there were `count`.
    pub(super) fn rewind(mut self, count: usize) -> Document {
        for (node, record) in self.document.nodes.iter_mut().enumerate() { record.children.retain(|&child| child < count && node < count); }
        self.document.nodes.truncate(count);
        self.document
    }
}
