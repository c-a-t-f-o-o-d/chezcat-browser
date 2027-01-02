//! The elements of a finished layout that take the focus, and their outline.
use super::*;

/// Parts of a drawing that are used by reference and never shown themselves.
const REFERENCED: [&str; 8] = ["defs", "symbol", "clipPath", "mask", "marker", "pattern", "linearGradient", "radialGradient"];

impl ViewportLayout {
    /// Keep the visible elements with a tab index, in document storage order.
    pub(super) fn collect_focus_areas(&mut self, doc: &Document, styles: &[std::sync::Arc<Style>]) {
        self.focus_areas = (0..doc.nodes.len())
            .filter(|&node| crate::focusable::tab_index(doc, node).is_some() && self.shows(doc, styles, node)).collect();
    }

    fn shows(&self, doc: &Document, styles: &[std::sync::Arc<Style>], node: usize) -> bool {
        if !styles[node].visible { return false; }
        if self.border_rects[node].is_some() { return true; }
        // Without a box of its own an element shows through its children.
        if styles[node].display == Display::Contents { return doc.nodes.ancestors(node).all(|node| styles[node].display != Display::None); }
        if self.formula_part(doc, node).is_some() { return true; }
        // The parts of a drawing have no boxes of their own.
        let Some(root) = doc.drawing_root(node).filter(|&root| root != node && self.border_rects[root].is_some()) else { return false };
        doc.nodes.ancestors(node).take_while(|&node| node != root).all(|node| styles[node].display != Display::None
            && !matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if REFERENCED.contains(&tag.as_str())))
    }

    /// The place of an element in a formula, in document pixels, and whether
    /// it stays in the window.
    fn formula_part(&self, doc: &Document, node: usize) -> Option<(ClipRect, bool)> {
        crate::mathml::element(doc, node)?;
        let (root, [left, top, width, height]) = doc.nodes.ancestors(node).filter(|root| *root != node).find_map(|root| {
            self.formulas.get(&root)?.targets().find(|part| part.0 == node).map(|part| (root, part.1))
        })?;
        let (x, y) = self.hits.iter().filter(|hit| hit.node == root).find_map(|hit| hit.drawing)?;
        let (right, bottom) = ((left + width).ceil() as i32, (top + height).ceil() as i32);
        let (left, top) = (left.floor() as i32, top.floor() as i32);
        let fixed = self.border_rects.get(root).copied().flatten().is_some_and(|rect| rect.fixed);
        (right > left && bottom > top).then(|| (ClipRect::new(x.saturating_add(left), y.saturating_add(top), right - left, bottom - top), fixed))
    }

    /// The vertical place of an element for scrolling: top, height and
    /// whether it stays in the window.
    pub(crate) fn focus_place(&self, doc: &Document, node: usize) -> Option<(i32, i32, bool)> {
        if let Some((rect, fixed)) = self.formula_part(doc, node) { return Some((rect.top, rect.bottom - rect.top, fixed)); }
        let rect = self.border_rects.get(node).copied().flatten()
            .or_else(|| self.border_rects.get(doc.drawing_root(node)?).copied().flatten())?;
        Some((rect.y, rect.height, rect.fixed))
    }

    /// What an outline goes around, in document pixels: one rectangle for a
    /// box, and one for each line of inline content.
    pub(crate) fn focus_outline(&self, doc: &Document, node: usize) -> Vec<ClipRect> {
        if node >= doc.nodes.len() || node >= self.border_rects.len() { return Vec::new(); }
        if let Some((rect, _)) = self.formula_part(doc, node) { return vec![rect]; }
        let boxed = self.client_boxes.get(node).is_some_and(Option::is_some);
        let mut lines: Vec<ClipRect> = Vec::new();
        for hit in self.hits.iter().filter(|hit| hit.width > 0 && hit.height > 0) {
            if if boxed { hit.node != node } else { !doc.nodes.ancestors(hit.node).any(|above| above == node) } { continue; }
            let rect = ClipRect::new(hit.x, hit.y, hit.width, hit.height);
            match lines.iter_mut().find(|line| rect.top < line.bottom && rect.bottom > line.top) {
                Some(line) => *line = ClipRect {
                    left: line.left.min(rect.left), top: line.top.min(rect.top),
                    right: line.right.max(rect.right), bottom: line.bottom.max(rect.bottom),
                },
                None => lines.push(rect),
            }
        }
        if lines.is_empty() {
            let root = doc.drawing_root(node).and_then(|root| self.border_rects[root]);
            lines.extend(root.map(|rect| ClipRect::new(rect.x, rect.y + if rect.fixed { self.scroll } else { 0 }, rect.width, rect.height)));
        }
        lines
    }
}
