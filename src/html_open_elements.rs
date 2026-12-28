//! The stack of open elements.
//! https://html.spec.whatwg.org/multipage/parsing.html#the-stack-of-open-elements
//!
//! Almost every start tag asks whether a paragraph is in button scope, and
//! some ask for an open template. The stack remembers both for each of its
//! entries, so the answer does not depend on how deeply a page is nested.
use super::*;

const PARAGRAPH: u8 = 1;
const TEMPLATE: u8 = 2;

#[derive(Clone, Default)]
pub(super) struct OpenElements {
    nodes: Vec<usize>,
    /// What each entry and those below it say. Entries above a change have none.
    facts: Vec<u8>,
}

impl std::ops::Deref for OpenElements {
    type Target = [usize];
    fn deref(&self) -> &[usize] { &self.nodes }
}

impl OpenElements {
    pub(super) fn push(&mut self, node: usize) -> Result<(), String> { self.insert(self.nodes.len(), node) }

    pub(super) fn insert(&mut self, at: usize, node: usize) -> Result<(), String> {
        self.nodes.try_reserve(1).map_err(|_| "Cannot reserve HTML element stack.")?;
        self.nodes.insert(at, node);
        self.facts.truncate(at);
        Ok(())
    }

    pub(super) fn pop(&mut self) -> Option<usize> {
        let node = self.nodes.pop();
        self.facts.truncate(self.nodes.len());
        node
    }

    pub(super) fn truncate(&mut self, count: usize) {
        self.nodes.truncate(count);
        self.facts.truncate(count);
    }

    pub(super) fn remove(&mut self, at: usize) {
        self.nodes.remove(at);
        self.facts.truncate(at);
    }

    pub(super) fn replace(&mut self, at: usize, node: usize) {
        self.nodes[at] = node;
        self.facts.truncate(at);
    }

    pub(super) fn paragraph_in_button_scope(&mut self, doc: &Document) -> Result<bool, String> { self.fact(doc, PARAGRAPH) }

    pub(super) fn template_open(&mut self, doc: &Document) -> Result<bool, String> { self.fact(doc, TEMPLATE) }

    fn fact(&mut self, doc: &Document, wanted: u8) -> Result<bool, String> {
        let known = self.facts.len();
        self.facts.try_reserve(self.nodes.len() - known).map_err(|_| "Cannot reserve HTML element stack.")?;
        let mut facts = self.facts.last().copied().unwrap_or(0);
        for &node in &self.nodes[known..] {
            match html_name(doc, node) {
                "p" => facts |= PARAGRAPH,
                name => {
                    if name == "template" { facts |= TEMPLATE; }
                    if name == "button" || scope_boundary(doc, node) { facts &= !PARAGRAPH; }
                }
            }
            self.facts.push(facts);
        }
        Ok(facts & wanted != 0)
    }

    #[cfg(test)]
    pub(super) fn of(nodes: &[usize]) -> Self { Self { nodes: nodes.to_vec(), facts: Vec::new() } }
}

#[cfg(test)]
#[path = "html_open_elements_tests.rs"]
mod tests;
