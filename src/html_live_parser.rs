//! The parser of a document that scripts are already working on.
//!
//! Most pages never write into their own source, so the loader parses a
//! document at once. When a script does write, the source is read again up to
//! that script to recover the state of the parser. From there the parser goes
//! on in the document as it is, with the written text first and the rest of
//! the source after it. It stops at the end tag of each script.
//! https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-incdata
use super::*;
use crate::html::construction_log::Played;
use std::collections::HashMap;
use std::sync::Arc;

/// The elements that the loader's parse made from the tags after a script. They
/// already have their style sheets, scripts, images and form state. The same
/// tag gets the same element again, whatever a script wrote around it.
#[derive(Default)]
pub(super) struct Known {
    /// Collect elements instead of handing them out.
    collects: bool,
    by_end: HashMap<usize, usize>,
    /// Elements whose tag now makes something else.
    replaced: Vec<usize>,
    /// Text and implied elements of that parse, the first one last. No script
    /// has seen them, so their records can serve for other nodes.
    spare: Vec<usize>,
}

impl Known {
    pub(super) fn note(&mut self, end: Option<usize>, node: usize) -> Result<(), String> {
        let Some(end) = end.filter(|_| self.collects) else { return Ok(()) };
        self.by_end.try_reserve(1).map_err(|_| "Cannot reserve HTML source positions.")?;
        self.by_end.insert(end, node);
        Ok(())
    }

    pub(super) fn spare(&mut self) -> Option<usize> { self.spare.pop() }

    pub(super) fn has_spare(&self) -> bool { !self.spare.is_empty() }

    pub(super) fn take(&mut self, doc: &Document, end: Option<usize>, kind: &NodeKind, namespace: Namespace) -> Option<usize> {
        if self.collects || self.by_end.is_empty() { return None; }
        let node = self.by_end.remove(&end?)?;
        let old = &doc.nodes[node];
        let same = old.namespace == namespace && old.children.is_empty() && doc.nodes.parent(node).is_none() && same_element(&old.kind, kind);
        if !same { self.replaced.push(node); }
        same.then_some(node)
    }
}

fn same_element(old: &NodeKind, new: &NodeKind) -> bool {
    let (NodeKind::Element { tag, attrs, .. }, NodeKind::Element { tag: new_tag, attrs: new_attrs, .. }) = (old, new) else { return false };
    tag == new_tag && attrs.len() == new_attrs.len()
        && attrs.iter().zip(new_attrs).all(|(old, new)| old.name.qualified == new.name.qualified && old.value == new.value)
}

pub(crate) struct LiveParser {
    builder: Builder<'static>,
    source: Arc<str>,
    /// The source before this position is parsed.
    at: usize,
    /// Characters that only have a meaning together with the next ones.
    held: String,
}

impl LiveParser {
    /// Take up the parser at the end tag of a script. `nodes` limits the nodes
    /// of the document.
    pub(crate) fn resume(source: Arc<str>, script: usize, nodes: usize) -> Result<Self, String> {
        let options = |nodes| Options { context: None, scripting: true, nodes, strict: true, details: true, check: &|| Ok(()) };
        let mut reader = Builder::new(options(MAX_LOADED_DOCUMENT_NODES))?;
        (reader.pauses, reader.shift) = (true, Some(0));
        let mut at = 0;
        loop {
            at += reader.run(&source[at..], true)?;
            reader.shift = Some(isize::try_from(at).map_err(|_| "HTML source size overflow.")?);
            match reader.paused.take() {
                Some(node) if node == script => break,
                Some(_) => {}
                None => return Err("The source has no such script.".into()),
            }
        }
        let mut builder = Builder::new(options(nodes))?;
        builder.stack.clone_from(&reader.stack);
        builder.templates.clone_from(&reader.templates);
        builder.formatting = reader.formatting.clone();
        (builder.mode, builder.original) = (reader.mode, reader.original);
        (builder.head, builder.form, builder.doctype) = (reader.head, reader.form, reader.doctype);
        (builder.frameset_ok, builder.titled, builder.named_details) = (reader.frameset_ok, reader.titled, reader.named_details);
        builder.pauses = true;
        builder.doc.report();
        // Only the numbers of the later elements are of interest.
        reader.pauses = false;
        reader.known.collects = true;
        let first = reader.doc.nodes.len();
        reader.run(&source[at..], true)?;
        builder.known.by_end = std::mem::take(&mut reader.known.by_end);
        let mut tagged = vec![false; reader.doc.nodes.len() - first];
        for &node in builder.known.by_end.values() { tagged[node - first] = true; }
        builder.known.spare = (first..reader.doc.nodes.len()).rev().filter(|&node| !tagged[node - first]).collect();
        Ok(Self { builder, source, at, held: String::new() })
    }

    /// A parser for a document that a script has opened. It has no source and
    /// only gets what scripts write.
    /// https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#document-open-steps
    pub(crate) fn open(nodes: usize) -> Result<Self, String> {
        let mut builder = Builder::new(Options { context: None, scripting: true, nodes, strict: true, details: true, check: &|| Ok(()) })?;
        builder.pauses = true;
        builder.doc.report();
        Ok(Self { builder, source: "".into(), at: 0, held: String::new() })
    }

    /// Forget what another parser left in the document.
    pub(crate) fn take_document(&self, doc: &mut Document) {
        doc.mode = DocumentMode::NoQuirks;
        (doc.nodes.log, doc.nodes.cut) = (None, None);
    }

    /// Parse text that a script wrote. At the end tag of a script this stops,
    /// and returns its node and how much of the text is parsed.
    pub(crate) fn write(&mut self, doc: &mut Document, text: &str) -> Result<Option<(usize, usize)>, String> {
        self.feed(doc, text, None)
    }

    /// Parse the source up to the end tag of the next script, or to its end.
    pub(crate) fn advance(&mut self, doc: &mut Document) -> Result<Option<usize>, String> {
        let source = self.source.clone();
        let found = self.feed(doc, &source[self.at..], Some(self.at))?;
        self.at = found.map_or(source.len(), |(_, used)| self.at + used);
        if found.is_none() { self.finish(doc)?; }
        Ok(found.map(|(node, _)| node))
    }

    /// `at` is the place of the text in the source, whose end is the end of
    /// all input.
    fn feed(&mut self, doc: &mut Document, text: &str, at: Option<usize>) -> Result<Option<(usize, usize)>, String> {
        let held = std::mem::take(&mut self.held);
        let joined;
        let input = if held.is_empty() { text } else {
            joined = held.clone() + text;
            &joined
        };
        self.builder.shift = match at {
            Some(at) => at.checked_signed_diff(held.len()),
            None => None,
        };
        // Finished elements ask for their files themselves.
        let pictures = doc.nodes.note_pictures(None);
        self.builder.doc.exchange(doc);
        let consumed = self.builder.run(input, at.is_some());
        self.builder.doc.exchange(doc);
        doc.nodes.note_pictures(pictures);
        let consumed = consumed?;
        let Some(node) = self.builder.paused.take() else {
            self.held.push_str(&input[consumed..]);
            return Ok(None);
        };
        Ok(Some((node, consumed - held.len())))
    }

    fn finish(&mut self, doc: &mut Document) -> Result<(), String> {
        if !self.builder.named_details { return Ok(()); }
        self.builder.doc.exchange(doc);
        let result = self.builder.doc.close_details_groups(true, self.builder.options.check);
        self.builder.doc.exchange(doc);
        doc.initial_details_closed = Vec::new();
        result
    }

    /// What the parser changed since the last call.
    pub(crate) fn changes(&mut self) -> Vec<Played> { self.builder.doc.take_events() }

    /// Whether more content can still go into this element.
    pub(crate) fn is_open(&self, node: usize) -> bool { self.builder.stack.contains(&node) }

    /// Elements of the source that are not part of the document any more.
    pub(crate) fn dropped(&self) -> impl Iterator<Item = usize> + '_ {
        self.builder.known.by_end.values().chain(&self.builder.known.replaced).copied()
    }
}

#[cfg(test)]
#[path = "html_live_parser_tests.rs"]
mod tests;
