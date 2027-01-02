//! Elements with `display: contents`. They make no box, and their children
//! stand in their place, in the lists of children and as children of the box
//! around them. Events, links and labels go on by the document.
//! https://www.w3.org/TR/2026/CRD-css-display-3-20260605/#valdef-display-contents
use super::*;

/// The link and the label that stand between a node and the box around it.
#[derive(Clone, Copy, Default, PartialEq)]
struct Around { link: Option<usize>, label: Option<usize> }

#[derive(Default)]
pub(super) struct Contents {
    /// The children of each box that holds such elements.
    lists: HashMap<usize, Vec<usize>>,
    around: HashMap<usize, Around>,
}

/// Elements that never show their content.
fn silent(doc: &Document, tag: &str) -> bool {
    matches!(tag, "head" | "title" | "script" | "style" | "link" | "meta" | "base" | "template" | "datalist")
        || tag == "noscript" && doc.scripting_enabled
}

impl Contents {
    /// Find the lists, and give the nodes in them the box around them as their
    /// parent and the next of them as their sibling.
    pub(super) fn prepare(doc: &Document, styles: &mut [std::sync::Arc<Style>], parents: &mut [Option<usize>], next_siblings: &mut [usize],
        closed_details: &HashMap<usize, Option<usize>>, budget: Option<&mut css::CssBudget<'_>>) -> Result<Self, String> {
        let mut made = Self::default();
        let mut open = Vec::new();
        for (node, style) in styles.iter_mut().enumerate() {
            let NodeKind::Element { tag, .. } = &doc.nodes[node].kind else { continue };
            // The elements of a drawing belong to its painter.
            if style.display != Display::Contents || doc.nodes[node].namespace == crate::html::Namespace::Svg { continue; }
            if silent(doc, if doc.nodes[node].namespace == crate::html::Namespace::Other { "" } else { tag }) { std::sync::Arc::make_mut(style).display = Display::None; } else { open.push(node); }
        }
        if open.is_empty() { return Ok(made); }
        if let Some(meter) = budget {
            meter.work(doc.nodes.len().saturating_mul(2))?;
            meter.copies(doc.nodes.len().saturating_mul(4 * std::mem::size_of::<usize>()))?;
        }
        let mut inside = vec![false; doc.nodes.len()];
        for &node in &open { inside[node] = true; }
        let shown = |node: usize| {
            let children = &doc.nodes[node].children[..];
            closed_details.get(&node).map_or(children, |summary| summary.map_or(&[], |slot| &children[slot..=slot]))
        };
        for node in open {
            let Some(outer) = parents[node].filter(|&parent| !inside[parent] && !made.lists.contains_key(&parent)) else { continue };
            let mut list = Vec::new();
            let mut stack: Vec<(usize, Around)> = shown(outer).iter().rev().map(|&child| (child, Around::default())).collect();
            while let Some((node, mut around)) = stack.pop() {
                if parents[node].is_none() { continue; }
                parents[node] = Some(outer);
                if !inside[node] {
                    if around != Around::default() { made.around.insert(node, around); }
                    list.push(node);
                    continue;
                }
                if doc.nodes[node].namespace == crate::html::Namespace::Html {
                    if let NodeKind::Element { tag, .. } = &doc.nodes[node].kind {
                        if tag == "a" && doc.attr(node, "href").is_some() { around.link = Some(node); }
                        if tag == "label" { around.label = Some(node); }
                    }
                }
                stack.extend(shown(node).iter().rev().map(|&child| (child, around)));
            }
            if !next_siblings.is_empty() {
                for (at, &node) in list.iter().enumerate() { next_siblings[node] = list.get(at + 1).copied().unwrap_or(usize::MAX); }
            }
            made.lists.insert(outer, list);
        }
        Ok(made)
    }

    pub(super) fn children(&self, node: usize) -> Option<&[usize]> {
        if self.lists.is_empty() { None } else { self.lists.get(&node).map(Vec::as_slice) }
    }
}

impl Engine<'_> {
    /// Lay out a node with the link and the label that the lists left out.
    pub(super) fn walk(&mut self, index: usize, link: Option<usize>, depth: usize) {
        let around = if self.contents.around.is_empty() { None } else { self.contents.around.get(&index).copied() };
        let Some(around) = around else { return self.walk_box(index, link, depth) };
        let link = around.link.and_then(|node| Some(self.link(node, self.doc.attr(node, "href")?))).or(link);
        let label = self.active_label;
        if let Some(node) = around.label { self.active_label = self.labels.get(&node).copied(); }
        self.walk_box(index, link, depth);
        self.active_label = label;
    }

    /// The first baseline of a table or grid in a line, below its upper edge.
    pub(super) fn first_row_baseline(&self, index: usize, atoms: std::ops::Range<usize>, fallback: i32) -> i32 {
        let captions: Vec<_> = self.layout_children(index).iter()
            .filter(|&&child| self.styles[child].display_alias == Some("table-caption"))
            .filter_map(|&child| self.spans[child]).map(|span| span.start.atoms..span.end.atoms).collect();
        // A large letter at the beginning stands beside the line.
        let letter = |at: usize| self.atoms[at].context.is_some_and(|context| self.initials.holds(context));
        let Some(first) = atoms.clone().find(|at| !captions.iter().any(|caption| caption.contains(at)) && !letter(*at)) else { return fallback };
        // An inline block stands in its line as a whole.
        let whole = atoms.rev().find(|&at| matches!(self.atoms[at].kind, AtomKind::InlineBlock(span) if (span.start.atoms..span.end.atoms).contains(&first)));
        let atom = &self.atoms[whole.unwrap_or(first)];
        self.finished_baseline(atom)
    }

    /// The same for the last baseline.
    pub(super) fn last_row_baseline(&self, index: usize, atoms: std::ops::Range<usize>, fallback: i32) -> i32 {
        let captions: Vec<_> = self.layout_children(index).iter()
            .filter(|&&child| self.styles[child].display_alias == Some("table-caption"))
            .filter_map(|&child| self.spans[child]).map(|span| span.start.atoms..span.end.atoms).collect();
        // What an inline block holds stands before it.
        atoms.rev().find(|at| !captions.iter().any(|caption| caption.contains(at))).map_or(fallback, |at| self.finished_baseline(&self.atoms[at]))
    }
}

#[cfg(test)]
#[path = "layout_contents_tests.rs"]
mod tests;
