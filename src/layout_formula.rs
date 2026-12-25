//! Boxes of the elements inside of a formula. The page treats a formula as one
//! picture. Scripts and the pointer still find each element of it.
//! https://www.w3.org/TR/mathml-core/#box-model
use super::*;

impl Engine<'_> {
    /// Give the elements of every shown formula their place in the page.
    pub(super) fn place_formula_parts(&mut self, mut budget: Option<&mut css::CssBudget<'_>>) -> Result<(), String> {
        if self.layout.formulas.is_empty() { return Ok(()); }
        let shown: Vec<(usize, [i32; 2], bool)> = self.layout.items.iter().enumerate().filter_map(|(index, item)| match *item {
            PaintItem::Image { node, x, y, .. } if self.layout.formulas.contains_key(&node) =>
                Some((node, [x, y], self.layout.fixed_items.get(index).copied().unwrap_or(false))),
            _ => None,
        }).collect();
        for (root, origin, fixed) in shown {
            let formula = self.layout.formulas[&root].clone();
            if let Some(meter) = budget.as_deref_mut() { meter.work(formula.parts.len())?; }
            // Transforms move what is seen, but not the box of the layout.
            let shift = match (self.geometry.border_rects[root], self.geometry.visual_border_rects.get(root).copied().flatten()) {
                (Some(raw), Some(seen)) => [seen.x - f64::from(raw.x), seen.y - f64::from(raw.y)],
                _ => [0.0; 2],
            };
            self.confirm_missing_parts(root);
            for part in &formula.parts {
                let node = part.node;
                let (x, y) = (f64::from(origin[0]) + part.x, f64::from(origin[1]) + part.y);
                let edge = |value: f64| value.round() as i32;
                // Neighbors that touch still touch after rounding.
                let place = |at: f64, size: f64| (edge(at), edge(at + size) - edge(at));
                let ((left, width), (top, height)) = (place(x - shift[0], part.width), place(y - shift[1], part.height));
                let (border, padding) = (part.border.map(edge), part.padding.map(edge));
                self.geometry.offset_unavailable[node] = false;
                self.geometry.client_boxes[node] = Some(ClientBox {
                    width: (width - border[1] - border[3]).max(0), height: (height - border[0] - border[2]).max(0),
                    left: border[3], top: border[0], right: border[1], bottom: border[2], padding,
                });
                self.geometry.border_rects[node] = Some(BorderRect { x: left, y: top, width, height, fixed });
                if !self.geometry.visual_border_rects.is_empty() {
                    self.geometry.visual_border_rects[node] = Some(VisualBorderRect { x, y, width: part.width, height: part.height, fixed });
                    self.geometry.visual_unavailable[node] = false;
                }
            }
        }
        Ok(())
    }

    /// Elements that a formula leaves out, such as `mprescripts`, have no box.
    fn confirm_missing_parts(&mut self, root: usize) {
        let mut stack = self.doc.nodes[root].children.clone();
        while let Some(node) = stack.pop() {
            if !crate::html::is_mathml(&self.doc.nodes[node]) { continue; }
            self.geometry.offset_unavailable[node] = false;
            if let Some(unknown) = self.geometry.visual_unavailable.get_mut(node) { *unknown = false; }
            stack.extend(&self.doc.nodes[node].children);
        }
    }
}
