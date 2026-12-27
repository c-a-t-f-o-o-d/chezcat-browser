//! What the parser does to a document after the end tag of its first script.
//!
//! A script must see the document as it was when the parser reached its end
//! tag. The parser runs ahead and writes down each later change. Startup takes
//! the changes back up to a script, and makes them again before it runs the
//! next one. Every node keeps its number, and nothing is parsed twice. A node
//! that is not in place yet has no parent, so no script can reach it.
use super::node_store::{Moved, NodeStore};
use super::{Attribute, NodeKind};
use crate::dom_string::DomString;
use std::collections::HashMap;
use std::sync::Arc;

/// A parent and the child in front of which a node goes.
type Spot = (u32, Option<u32>);

#[derive(Debug)]
enum Change {
    Move { node: u32, from: Option<Spot>, to: Option<Spot> },
    /// All children of `from` went to the empty node `to`.
    Children { from: u32, to: u32 },
    /// Characters after the first `length` bytes of a Text node. The text is
    /// here only while the change is taken back.
    Text { node: u32, length: usize, text: Box<str> },
    /// The last `count` attributes of a repeated html or body tag.
    Attributes { node: u32, count: usize, taken: Vec<Attribute> },
    /// The end tag of a script.
    Script,
}

#[derive(Debug, Default)]
pub(crate) struct ConstructionLog {
    changes: Vec<Change>,
    /// The changes before this one are in place.
    done: usize,
    /// Where the log has the end tag of a script.
    scripts: HashMap<usize, usize>,
    /// The source of the document, for a script that writes into it.
    source: Option<Arc<str>>,
}

/// What the parser did, for those that follow the document.
#[derive(Debug)]
pub(crate) enum Played {
    /// A node that did not exist before.
    New(usize),
    Move(Moved),
    /// An element got this attribute from a repeated tag.
    Attribute(usize, String),
    /// A Text node got more characters. Its data had this length before, in
    /// bytes, or in units if it has a lone surrogate.
    Text(usize, usize),
}

fn small(node: usize) -> Result<u32, String> { u32::try_from(node).map_err(|_| "HTML node number overflow.".into()) }

/// Recording
impl ConstructionLog {
    fn push(&mut self, change: Change) -> Result<(), String> {
        self.changes.try_reserve(1).map_err(|_| "Cannot reserve the HTML construction log.")?;
        self.changes.push(change);
        self.done = self.changes.len();
        Ok(())
    }

    pub(super) fn script(&mut self, node: usize) -> Result<(), String> {
        self.scripts.try_reserve(1).map_err(|_| "Cannot reserve the HTML construction log.")?;
        self.scripts.insert(node, self.changes.len());
        self.push(Change::Script)
    }

    pub(super) fn moved(&mut self, moved: Moved) -> Result<(), String> {
        let spot = |place: Option<super::node_store::Place>| place.map(|place| Ok::<_, String>((small(place.parent)?, place.next.map(small).transpose()?))).transpose();
        let change = Change::Move { node: small(moved.node)?, from: spot(moved.from)?, to: spot(moved.to)? };
        self.push(change)
    }

    pub(super) fn children(&mut self, from: usize, to: usize) -> Result<(), String> {
        self.push(Change::Children { from: small(from)?, to: small(to)? })
    }

    /// The Text node had `length` bytes before more were added.
    pub(super) fn text(&mut self, node: usize, length: usize) -> Result<(), String> {
        let node = small(node)?;
        if matches!(self.changes.last(), Some(Change::Text { node: last, .. }) if *last == node) { return Ok(()); }
        self.push(Change::Text { node, length, text: Box::default() })
    }

    pub(super) fn attributes(&mut self, node: usize, count: usize) -> Result<(), String> {
        if count == 0 { return Ok(()); }
        self.push(Change::Attributes { node: small(node)?, count, taken: Vec::new() })
    }
}

fn spot((parent, before): Spot) -> (usize, Option<usize>) { (parent as usize, before.map(|before| before as usize)) }

/// Playing
impl NodeStore {
    /// Whether the parser wrote down the end tag of this script.
    pub(crate) fn logs_script(&self, script: usize) -> bool {
        self.log.as_ref().is_some_and(|log| log.scripts.contains_key(&script))
    }

    /// Keep the source for as long as there is a log.
    pub(super) fn log_source(&mut self, source: &str) {
        if let Some(log) = &mut self.log { log.source = Some(source.into()); }
    }

    /// End the log at the present state of the document. The nodes after it
    /// stay without a parent. Returns the source, which has to be parsed again
    /// from here on.
    pub(crate) fn end_log(&mut self) -> Option<Arc<str>> { self.log.take()?.source }

    /// Take back what the parser did after the end tag of this script. This is
    /// for a document that nothing but the parser has changed.
    pub(crate) fn rewind_to_script(&mut self, script: usize) {
        let Some(mut log) = self.log.take() else { return };
        let end = log.scripts.get(&script).map_or(log.changes.len(), |at| at + 1);
        while log.done > end {
            log.done -= 1;
            match &mut log.changes[log.done] {
                Change::Move { node, from, .. } => match from.map(spot) {
                    Some((parent, before)) => { self.place_before(*node as usize, parent, before); }
                    None => { self.take_out(*node as usize); }
                },
                Change::Children { from, to } => { self.give_children(*to as usize, *from as usize); }
                Change::Text { node, length, text } => *text = self.split_text(*node as usize, *length),
                Change::Attributes { node, count, taken } => {
                    let node = *node as usize;
                    for _ in 0..*count {
                        let Some(last) = self.attribute_count(node).checked_sub(1) else { break };
                        taken.extend(self.take_attribute(node, last));
                    }
                    taken.reverse();
                }
                Change::Script => {}
            }
        }
        self.log = Some(log);
    }

    /// Make the changes up to the end tag of this script again, or all that
    /// are left. `played` learns of each change of a place or an attribute. True
    /// means that the document changed.
    pub(crate) fn replay_to_script(&mut self, script: Option<usize>, played: &mut dyn FnMut(&Self, Played)) -> bool {
        let Some(mut log) = self.log.take() else { return false };
        // The loader has chosen the files of the markup.
        let pictures = self.note_pictures(None);
        let end = match script {
            Some(script) => log.scripts.get(&script).map_or(log.changes.len(), |at| at + 1),
            None => log.changes.len(),
        };
        let mut changed = false;
        while log.done < end {
            let change = &mut log.changes[log.done];
            log.done += 1;
            changed |= !matches!(change, Change::Script);
            match change {
                Change::Move { node, to, .. } => {
                    let node = *node as usize;
                    let result = match to.map(spot) {
                        // A script may have moved the parent into this node.
                        Some((parent, _)) if self.holds(node, parent) => continue,
                        Some((parent, before)) => {
                            let before = before.filter(|&before| self.parent(before) == Some(parent));
                            self.place_before(node, parent, before)
                        }
                        None => self.take_out(node),
                    };
                    played(self, Played::Move(result));
                }
                Change::Children { from, to } => {
                    let (from, to) = (*from as usize, *to as usize);
                    if self.holds(from, to) { continue; }
                    while let Some(&child) = self[from].children.first() {
                        let result = self.place_before(child, to, None);
                        played(self, Played::Move(result));
                    }
                }
                Change::Text { node, text, .. } => {
                    let (node, text) = (*node as usize, std::mem::take(text));
                    let length = match &self[node].kind { NodeKind::Text(known) => known.raw_units().map_or(known.as_str().len(), <[u16]>::len), _ => 0 };
                    self.join_text(node, &text);
                    played(self, Played::Text(node, length));
                }
                Change::Attributes { node, taken, .. } => {
                    let node = *node as usize;
                    for attribute in taken.drain(..) {
                        // A script may have set the same attribute.
                        if self.has_attribute(node, &attribute) { continue; }
                        let name = attribute.name.qualified.as_str().to_owned();
                        self.set_attribute(node, None, attribute);
                        played(self, Played::Attribute(node, name));
                    }
                }
                Change::Script => {}
            }
        }
        // The log is of no use once everything is in place for good.
        if script.is_some() { self.log = Some(log); }
        self.note_pictures(pictures);
        changed
    }

    fn holds(&self, node: usize, other: usize) -> bool {
        node == other || !self[node].children.is_empty() && self.ancestors(other).any(|ancestor| ancestor == node)
    }

    fn give_children(&mut self, from: usize, to: usize) {
        let children = self.replace_children(from, Vec::new());
        self.place_all_before(&children, to, None);
    }

    /// Keep the first `length` bytes of a Text node and return the others.
    fn split_text(&mut self, node: usize, length: usize) -> Box<str> {
        let Some(text) = self.set_text(node, DomString::new()) else { return Box::default() };
        let mut text = text.into_parts().0;
        let rest = text.split_off(length);
        self.set_text(node, text.into());
        rest.into()
    }

    fn join_text(&mut self, node: usize, more: &str) {
        let Some(text) = self.set_text(node, DomString::new()) else { return };
        let text = if text.raw_units().is_some() {
            let units: Vec<u16> = text.code_units().chain(more.encode_utf16()).collect();
            DomString::from_units(&units, usize::MAX).unwrap_or(text)
        } else {
            let mut text = text.into_parts().0;
            text.push_str(more);
            text.into()
        };
        self.set_text(node, text);
    }

    fn attribute_count(&self, node: usize) -> usize {
        match &self[node].kind { NodeKind::Element { attrs, .. } => attrs.len(), _ => 0 }
    }

    fn has_attribute(&self, node: usize, attribute: &Attribute) -> bool {
        matches!(&self[node].kind, NodeKind::Element { attrs, .. } if attrs.iter().any(|known| known.name.same_expanded_name(&attribute.name)))
    }
}

#[cfg(test)]
#[path = "html_construction_log_tests.rs"]
mod tests;
