//! Parts of formulas that stand for markup without being in the document: the
//! fences and separators of mfenced, and the text that someone typed into a
//! formula. Scripts do not see them.
//! https://w3c.github.io/mathml/#presm_mfenced
use super::{element, Formula};
use crate::html::Document;
use std::collections::HashMap;

/// What a place for text shows while it is empty.
const EMPTY: &str = "\u{25a1}";

/// A row or a sign, in the style of the element that it is made for.
struct Made { owner: usize, tag: &'static str, text: String, children: Vec<usize> }

#[derive(Default)]
pub(super) struct Parts {
    /// The number of the first part. The elements of the document come before.
    first: usize,
    made: Vec<Made>,
    /// What an element has in the layout instead of its own children.
    children: HashMap<usize, Vec<usize>>,
}

impl Parts {
    fn get(&self, node: usize) -> Option<&Made> { self.made.get(node.checked_sub(self.first)?) }
    pub(super) fn holds(&self, node: usize) -> bool { self.get(node).is_some() }
    pub(super) fn owner(&self, node: usize) -> usize { self.get(node).map_or(node, |made| made.owner) }
    pub(super) fn tag(&self, node: usize) -> Option<&'static str> { self.get(node).map(|made| made.tag) }
    pub(super) fn text(&self, node: usize) -> Option<&str> { self.get(node).map(|made| made.text.as_str()) }
    pub(super) fn children(&self, node: usize) -> Option<&[usize]> {
        self.get(node).map(|made| &made.children[..]).or_else(|| self.children.get(&node).map(Vec::as_slice))
    }

    fn add(&mut self, owner: usize, tag: &'static str, text: String, children: Vec<usize>) -> usize {
        self.made.push(Made { owner, tag, text, children });
        self.first + self.made.len() - 1
    }

    /// The row that an mfenced element stands for.
    fn fence(&mut self, doc: &Document, node: usize, content: Vec<usize>) {
        let sign = |name: &str, usual: &str| doc.attr(node, name).map_or_else(|| usual.to_string(),
            |text| text.split_ascii_whitespace().collect::<Vec<_>>().join(" ").chars().take(super::MAX_TEXT).collect());
        let (open, close) = (sign("open", "("), sign("close", ")"));
        let mut row = Vec::with_capacity(3);
        if !open.is_empty() { row.push(self.add(node, "mo", open, Vec::new())); }
        if content.len() > 1 {
            let mut signs = doc.attr(node, "separators").unwrap_or(",").chars().filter(|sign| !sign.is_ascii_whitespace());
            let (mut inner, mut last, count) = (Vec::with_capacity(2 * content.len()), None, content.len());
            for (index, child) in content.into_iter().enumerate() {
                inner.push(child);
                if index + 1 == count { break; }
                // The last one repeats, and more than are needed are ignored.
                last = signs.next().or(last);
                if let Some(sign) = last { inner.push(self.add(node, "mo", sign.to_string(), Vec::new())); }
            }
            row.push(self.add(node, "mrow", String::new(), inner));
        } else { row.extend(content); }
        if !close.is_empty() { row.push(self.add(node, "mo", close, Vec::new())); }
        self.children.insert(node, row);
    }
}

impl Formula<'_> {
    /// Make the parts for every element of the formula that needs some.
    pub(super) fn make_parts(&mut self, root: usize) {
        self.parts.first = self.doc.nodes.len();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if element(self.doc, node) == Some("mfenced") {
                let content = self.children(node);
                self.parts.fence(self.doc, node, content);
            }
            if super::action::takes_text(self.doc, node) {
                let content = self.children(node);
                // Text that replaced the parts stands in the element itself.
                let text = match content[..] {
                    [] => Some(node),
                    [only] => Some(only).filter(|_| super::action::text_place(self.doc, node) == only),
                    _ => None,
                }.map(|place| super::action::message_text(self.doc, place));
                if let Some(text) = text.filter(|text| text.is_empty() || content.is_empty()) {
                    let text = if text.is_empty() { EMPTY.into() } else { text };
                    let part = self.parts.add(node, "mtext", text, Vec::new());
                    self.parts.children.insert(node, vec![part]);
                }
            }
            stack.extend(&self.doc.nodes[node].children);
        }
    }
}
