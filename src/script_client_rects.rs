//! Rectangles around the content of elements and ranges, for scripts.
//! https://drafts.csswg.org/cssom-view/#extension-to-the-element-interface
//! https://drafts.csswg.org/cssom-view/#extensions-to-the-range-interface
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles};
use super::*;
use crate::interface_description::{Member, Signature, Type};
use crate::javascript::ScriptedOperation;

const NO_LAYOUT: &str = "Client rectangles require the actual document renderer.";

const fn measure(operation: ScriptedOperation) -> Behavior {
    Behavior { child_documents: ChildDocuments::Refused, check: |bridge, object, _| bridge.native_node_access(object), act: Act::Scripted(operation) }
}

/// Members of Element.
pub(super) const CLIENT_RECTS: Member<Handles> = Member::operation("getClientRects",
    &[Signature::new(&[], Type::Interface("DOMRectList"))], measure(ScriptedOperation::CLIENT_RECTS));
pub(super) const BOUNDING_RECT: Member<Handles> = Member::operation("getBoundingClientRect",
    &[Signature::new(&[], Type::Interface("DOMRect"))], measure(ScriptedOperation::BOUNDING_RECT));

/// The part of the document tree that a range covers, in tree order.
struct Covered { first: Option<usize>, behind: Option<usize> }

impl Bridge<'_> {
    pub(super) fn client_rects_of(&mut self, object: u32) -> Result<Vec<[f64; 4]>, String> {
        if self.range_record(object).is_some() { return self.range_rects(object); }
        // Elements of a document without a window have no boxes.
        if self.inert_node_type(object).is_some() { return Ok(Vec::new()); }
        let node = self.node(object)?;
        self.element_rects(node)
    }

    fn element_rects(&mut self, node: usize) -> Result<Vec<[f64; 4]>, String> {
        if !self.doc.nodes.connected(node) { return Ok(Vec::new()); }
        let geometry = self.state.geometry.as_mut().ok_or(NO_LAYOUT)?;
        geometry.client_rects(self.doc, self.forms, node, &mut self.state.host_work, &mut self.state.copy_work)
    }

    /// The next node behind everything inside `node`.
    fn node_behind(&mut self, mut node: usize) -> Result<Option<usize>, String> {
        loop {
            let Some(parent) = self.doc.nodes.parent(node) else { return Ok(None) };
            let children = self.doc.dom_children(parent);
            self.state.work(1 + children.len() / 16)?;
            let Some(at) = children.iter().position(|&child| child == node) else { return Err("The parent of a node does not hold it.".into()) };
            if let Some(&next) = children.get(at + 1) { return Ok(Some(next)); }
            node = parent;
        }
    }

    fn range_covers(&mut self, start: (usize, usize), end: (usize, usize)) -> Result<Covered, String> {
        let boundary = |bridge: &mut Self, (node, offset): (usize, usize), is_end: bool| {
            if bridge.doc.nodes[node].kind.character_dom_string().is_some() && !is_end { return Ok(Some(node)); }
            match bridge.doc.dom_children(node).get(offset) {
                Some(&child) => Ok(Some(child)),
                None => bridge.node_behind(node),
            }
        };
        Ok(Covered { first: boundary(self, start, false)?, behind: boundary(self, end, true)? })
    }

    fn range_rects(&mut self, range: u32) -> Result<Vec<[f64; 4]>, String> {
        let record = *self.range_record(range).ok_or("A genuine Range receiver is required.")?;
        // The content of other documents has no place in the window.
        let shown = |bridge: &Self, handle| bridge.range_attr_document(handle).is_none() && bridge.inert_node_type(handle).is_none();
        if !shown(self, record.start.node) || !shown(self, record.end.node) { return Ok(Vec::new()); }
        let (start, end) = (self.range_node(record.start.node)?, self.range_node(record.end.node)?);
        if !self.doc.nodes.connected(start) { return Ok(Vec::new()); }
        let Covered { first, behind } = self.range_covers((start, record.start.offset), (end, record.end.offset))?;
        let mut rects = Vec::new();
        let mut next = first;
        // While this is set, the walk is inside of an element that the range
        // contains. The rectangles of that element cover its elements.
        let mut contained_until: Option<Option<usize>> = None;
        while let Some(node) = next.filter(|_| next != behind) {
            self.state.work(1)?;
            if contained_until == Some(next) { contained_until = None; }
            match &self.doc.nodes[node].kind {
                NodeKind::Text(_) | NodeKind::Cdata(_) => {
                    let from = if node == start { record.start.offset } else { 0 };
                    let to = if node == end { record.end.offset } else { usize::MAX };
                    let geometry = self.state.geometry.as_mut().ok_or(NO_LAYOUT)?;
                    rects.extend(geometry.text_rects(self.doc, self.forms, node, [from, to], &mut self.state.host_work, &mut self.state.copy_work)?);
                }
                // The end of the range is in an element that it does not contain.
                NodeKind::Element { .. } if contained_until.is_none() && !self.doc.nodes.ancestors(end).any(|around| around == node) => {
                    contained_until = Some(self.node_behind(node)?);
                    rects.extend(self.element_rects(node)?);
                }
                _ => {}
            }
            next = match self.doc.dom_children(node).first() {
                Some(&child) => Some(child),
                None => self.node_behind(node)?,
            };
        }
        self.state.copy_work = self.state.copy_work.checked_sub(size_of_val(&rects[..])).ok_or("DOM copy limit reached while measuring a range.")?;
        Ok(rects)
    }
}

#[cfg(test)]
#[path = "script_client_rects_tests.rs"]
mod tests;
