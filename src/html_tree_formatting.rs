//! Active formatting elements and the repair of misnested formatting.
//! https://html.spec.whatwg.org/multipage/parsing.html#the-list-of-active-formatting-elements
use super::*;

/// Formatting elements in the order they were opened. A marker keeps formatting
/// from entering a cell, caption, template or embedded object.
#[derive(Clone, Default)]
pub(super) struct Formatting {
    entries: Vec<Option<usize>>,
    /// Storage of attributes that reopened elements repeat.
    copied: usize,
}

impl Formatting {
    fn push(&mut self, at: usize, entry: Option<usize>) -> Result<(), String> {
        self.entries.try_reserve(1).map_err(|_| "Cannot reserve active formatting entry.")?;
        self.entries.insert(at, entry);
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn fill_storage(&mut self) { self.copied = crate::javascript::limits::BROWSER.host.retained_bytes; }

    pub(super) fn mark(&mut self) -> Result<(), String> { self.push(self.entries.len(), None) }

    /// The first entry after the last marker.
    fn start(&self) -> usize { self.entries.iter().rposition(Option::is_none).map_or(0, |marker| marker + 1) }

    pub(super) fn clear_to_marker(&mut self) { self.entries.truncate(self.start().saturating_sub(1)); }

    fn index(&self, node: usize) -> Option<usize> { self.entries.iter().rposition(|&entry| entry == Some(node)) }

    pub(super) fn remove(&mut self, node: usize) {
        if let Some(at) = self.index(node) { self.entries.remove(at); }
    }
}

fn attributes(doc: &Document, node: usize) -> &[Attribute] {
    match &doc.nodes[node].kind { NodeKind::Element { attrs, .. } => attrs, _ => &[] }
}

/// Whether two start tags had the same attributes in any order.
fn same_attributes(left: &[Attribute], right: &[Attribute], index: &mut Option<std::collections::HashMap<String, usize>>) -> Result<bool, String> {
    if left.len() != right.len() { return Ok(false); }
    if left.len() <= 8 {
        return Ok(left.iter().all(|attr| right.iter().any(|other| other.name.qualified == attr.name.qualified && other.value == attr.value)));
    }
    // Long lists reuse one name table for all three comparisons.
    if index.is_none() {
        let mut names = std::collections::HashMap::new();
        names.try_reserve(right.len()).map_err(|_| "Cannot index formatting attributes.")?;
        for (at, attr) in right.iter().enumerate() { names.insert(tokenizer::copy(attr.name.qualified.as_str())?, at); }
        *index = Some(names);
    }
    let Some(names) = index else { return Ok(false) };
    Ok(left.iter().all(|attr| names.get(attr.name.qualified.as_str()).is_some_and(|&at| right[at].value == attr.value)))
}

impl Builder<'_> {
    /// The latest open or reopenable formatting element with this name.
    pub(super) fn active_formatting(&self, name: &str) -> Option<usize> {
        self.formatting.entries[self.formatting.start()..].iter().rev().flatten().copied().find(|&node| self.html(node) == name)
    }

    /// Remember a formatting element, but keep at most three equal ones.
    pub(super) fn push_formatting(&mut self, node: usize) -> Result<(), String> {
        let mut matching = 0;
        let mut index = None;
        for at in (self.formatting.start()..self.formatting.entries.len()).rev() {
            let Some(other) = self.formatting.entries[at] else { continue };
            if self.html(other) != self.html(node)
                || !same_attributes(attributes(&self.doc, other), attributes(&self.doc, node), &mut index)? { continue; }
            matching += 1;
            if matching == 3 { self.formatting.entries.remove(at); break; }
        }
        self.formatting.push(self.formatting.entries.len(), Some(node))
    }

    /// Reopen the formatting elements that surrounding markup closed.
    pub(super) fn reconstruct_formatting(&mut self) -> Result<(), String> {
        let mut first = self.formatting.entries.len();
        while let Some(at) = first.checked_sub(1) {
            match self.formatting.entries[at] {
                Some(node) if !self.stack.contains(&node) => first = at,
                _ => break,
            }
        }
        for at in first..self.formatting.entries.len() {
            let Some(entry) = self.formatting.entries[at] else { continue };
            self.check_depth()?;
            let node = self.copy_formatting(entry)?;
            let place = self.place(None);
            self.doc.insert(node, place)?;
            self.push_open(node)?;
            self.formatting.entries[at] = Some(node);
        }
        Ok(())
    }

    /// Create another element for the token that created this one.
    fn copy_formatting(&mut self, source: usize) -> Result<usize, String> {
        if self.doc.nodes.len() >= self.options.nodes && !self.known.has_spare() { return self.node_limit(); }
        let NodeKind::Element { tag, attrs, id, href, .. } = &self.doc.nodes[source].kind else { return Err("Invalid HTML formatting element.".into()) };
        // Reopening can repeat one large attribute many times from a small
        // input. Charge the storage that each copy keeps before making it.
        let bytes = tag.len() + id.as_ref().map_or(0, String::len) + href.as_ref().map_or(0, String::len)
            + std::mem::size_of_val(attrs.as_slice()) + attrs.iter().map(Attribute::bytes).sum::<usize>();
        self.formatting.copied = self.formatting.copied.checked_add(bytes)
            .filter(|&copied| copied <= crate::javascript::limits::BROWSER.host.retained_bytes)
            .ok_or("HTML formatting reconstruction storage limit reached.")?;
        let mut copies = Vec::new();
        copies.try_reserve_exact(attrs.len()).map_err(|_| "Cannot reserve reconstructed attributes.")?;
        for attr in attrs { copies.push(Attribute { name: attr.name.copy()?, value: attr.value.try_clone()? }); }
        let kind = NodeKind::Element {
            tag: tokenizer::copy(tag)?, expanded_name: Vec::new(), attrs: copies,
            id: id.as_deref().map(tokenizer::copy).transpose()?, href: href.as_deref().map(tokenizer::copy).transpose()?,
        };
        self.allocate(kind, Namespace::Html)
    }

    /// The adoption agency algorithm for a formatting element's end tag.
    /// https://html.spec.whatwg.org/multipage/parsing.html#adoption-agency-algorithm
    pub(super) fn adopt(&mut self, name: &str) -> Result<(), String> {
        if self.current_html() == name && self.formatting.index(self.current()).is_none() { self.pop(); return Ok(()); }
        for _ in 0..8 {
            let Some(element) = self.active_formatting(name) else { return self.end_other(name) };
            let Some(depth) = self.stack.iter().rposition(|&node| node == element) else {
                self.formatting.remove(element);
                return self.error("formatting-end-tag-without-open-element");
            };
            if !self.in_scope_where(Scope::Element, |node, _| node == element) { return self.error("formatting-end-tag-out-of-scope"); }
            if depth + 1 != self.stack.len() { self.error("misnested-formatting-end-tag")?; }
            let Some(block) = (depth + 1..self.stack.len()).find(|&at| self.special(self.stack[at])) else {
                self.stack.truncate(depth);
                self.formatting.remove(element);
                return Ok(());
            };
            self.adopt_block(element, depth, block)?;
        }
        Ok(())
    }

    /// Move a block out of the formatting element at `depth` and put a copy of
    /// that element around the block's content instead.
    fn adopt_block(&mut self, element: usize, depth: usize, block_at: usize) -> Result<(), String> {
        (self.options.check)()?;
        self.moved = true;
        let block = self.stack[block_at];
        let ancestor = self.stack[depth.checked_sub(1).ok_or("Missing HTML formatting ancestor.")?];
        let mut bookmark = self.formatting.index(element).ok_or("Missing HTML formatting entry.")?;
        let mut bookmark_moved = false;
        let mut last = block;
        for (count, at) in (depth + 1..block_at).rev().enumerate() {
            let node = self.stack[at];
            let mut entry = self.formatting.index(node);
            if let Some(index) = entry.filter(|_| count >= 3) {
                self.formatting.entries.remove(index);
                if index < bookmark { bookmark -= 1; }
                entry = None;
            }
            let Some(index) = entry else { self.stack.remove(at); continue; };
            let copy = self.copy_formatting(node)?;
            self.formatting.entries[index] = Some(copy);
            self.stack[at] = copy;
            if !bookmark_moved { bookmark = index + 1; bookmark_moved = true; }
            self.doc.remove(last)?;
            self.doc.insert(last, (copy, None))?;
            last = copy;
        }
        self.doc.remove(last)?;
        let place = self.place(Some(ancestor));
        if self.doc.contains(last, place.0)? { self.dropped = true; } else { self.doc.insert(last, place)?; }
        let copy = self.copy_formatting(element)?;
        self.doc.move_children(block, copy, self.options.check)?;
        self.doc.insert(copy, (block, None))?;
        let index = self.formatting.index(element).ok_or("Missing HTML formatting entry.")?;
        self.formatting.entries.remove(index);
        if index < bookmark { bookmark -= 1; }
        self.formatting.push(bookmark, Some(copy))?;
        self.stack.retain(|&node| node != element);
        let at = self.stack.iter().position(|&node| node == block).ok_or("Missing adopted HTML block.")?;
        self.stack.try_reserve(1).map_err(|_| "Cannot reserve HTML element stack.")?;
        self.stack.insert(at + 1, copy);
        Ok(())
    }
}
