//! Boxes of the elements inside of a formula. The page treats a formula as one
//! picture. Scripts and the pointer still find each element of it.
//! https://www.w3.org/TR/mathml-core/#box-model
use super::*;

impl Engine<'_> {
    pub(super) fn formula(&self, node: usize) -> std::sync::Arc<crate::mathml::Picture> {
        if let Some(formula) = self.formulas.borrow().get(&node) { return formula.clone(); }
        let formula = std::sync::Arc::new(crate::mathml::layout(self.doc, &self.styles, self.fonts, self.zoom, node, &self.formula_content));
        let known = |node: &usize| self.formula_content.contains_key(node);
        if crate::mathml::left_to_page(self.doc, &self.styles, node).boxes.iter().all(known) { self.formulas.borrow_mut().insert(node, formula.clone()); }
        formula
    }

    /// Find the sizes of all content of a formula that the page lays out. They
    /// do not depend on the place of the formula.
    pub(super) fn measure_formula(&mut self, root: usize, depth: usize) {
        if self.formulas.borrow().contains_key(&root) { return; }
        for node in crate::mathml::left_to_page(self.doc, &self.styles, root).boxes {
            // A grid that measures its items spends no layout work on them.
            if self.formula_content.contains_key(&node) || self.grid_budget.measuring || self.finished() { continue; }
            let Some((nodes, cost)) = self.relayout_nodes(vec![node]) else {
                self.reached(LayoutLimit::FlexRepeat, node);
                let size = self.formula_box_estimate(node, depth);
                self.formula_content.insert(node, size);
                continue;
            };
            self.flex_relayout -= cost;
            let checkpoint = self.checkpoint();
            let size = self.formula_box(node, None, depth);
            let complete = !self.finished();
            self.rewind(&checkpoint, &nodes, &mut []);
            if complete { self.formula_content.insert(node, size); }
        }
    }

    /// The width of a formula. A grid that measures its items needs it before
    /// the heights of the content are known.
    pub(super) fn formula_width(&mut self, root: usize, depth: usize) -> i32 {
        self.measure_formula(root, depth);
        let unknown: Vec<usize> = crate::mathml::left_to_page(self.doc, &self.styles, root).boxes.into_iter()
            .filter(|node| !self.formula_content.contains_key(node)).collect();
        if unknown.is_empty() { return self.formula(root).width; }
        for &node in &unknown {
            let size = self.formula_box_estimate(node, depth);
            self.formula_content.insert(node, size);
        }
        let width = crate::mathml::layout(self.doc, &self.styles, self.fonts, self.zoom, root, &self.formula_content).width;
        for node in &unknown { self.formula_content.remove(node); }
        width
    }

    /// The size of one line without a layout pass.
    fn formula_box_estimate(&mut self, node: usize, depth: usize) -> crate::mathml::PageBox {
        let style = self.styles[node].clone();
        let (ascent, descent) = self.line_metrics(&style);
        crate::mathml::PageBox { width: f64::from(self.formula_box_width(node, depth)), ascent: f64::from(ascent), descent: f64::from(descent) }
    }

    fn formula_box_width(&mut self, node: usize, depth: usize) -> i32 {
        let style = self.styles[node].clone();
        let margin = self.edges(style.margin.clone(), 0, &style, true);
        self.intrinsic(node, depth + 1).preferred.saturating_add(margin[1] + margin[3]).clamp(0, MAX_WIDTH)
    }

    /// Lay out one element of a formula at the origin, as wide as its content.
    fn formula_box(&mut self, node: usize, link: Option<usize>, depth: usize) -> crate::mathml::PageBox {
        let style = self.styles[node].clone();
        let width = self.formula_box_width(node, depth);
        let flow = std::mem::replace(&mut self.flow, Flow::new(0, width.max(1), 0, Align::Left, style.white_space, (0, 0)));
        let context = self.inline_context.replace(node);
        let (separator, unforced) = (self.pending_separator, self.last_inline_unforced);
        let start = self.mark();
        if crate::mathml::element(self.doc, node).is_some() && !crate::mathml::plain_box(self.doc, &self.styles, node) {
            let used = Style { display: Display::Block, legacy_align: None, ..(*style).clone() };
            self.block(node, &used, link, depth + 1);
            self.spans[node] = Some(Span { start, end: self.mark() });
        } else {
            self.walk(node, link, depth + 1);
        }
        self.finish_line(false, 0);
        let height = self.flow.y.max(0);
        let baseline = self.atoms[start.atoms..].iter().filter(|atom| atom.context == Some(node))
            .min_by_key(|atom| atom.line).map_or(height, Atom::baseline);
        self.pending_separator = separator;
        if let Some(first) = self.leaves.runs.get_mut(start.leaves.runs) {
            first.separator_before = if start.leaves.runs == 0 { "" } else { separator };
            self.pending_separator = "";
        }
        self.last_inline_unforced = unforced;
        self.inline_context = context;
        self.flow = flow;
        crate::mathml::PageBox { width: f64::from(width), ascent: f64::from(baseline), descent: f64::from(height - baseline) }
    }

    /// Places in the display list for the text of a formula.
    pub(super) fn formula_text_places(&mut self, node: usize) -> std::ops::Range<usize> {
        let count = self.formula(node).words.iter().filter(|word| !word.page).count()
            .min(limits::budget().runs.saturating_sub(self.leaves.runs.len())).min(limits::budget().items.saturating_sub(self.drawn));
        let first = self.keep_places(count);
        first..first + count
    }

    /// Put the text of a formula, so that find, selection and copy reach it,
    /// and the content that the page lays out where the formula wants it.
    pub(super) fn lay_out_formula_content(&mut self, root: usize, [x, y]: [i32; 2], mut places: std::ops::Range<usize>, style: &Style, link: Option<usize>, depth: usize) -> Span {
        let formula = self.formula(root);
        let start = self.mark();
        for word in &formula.words {
            if word.page {
                if self.finished() { continue; }
                let start = self.mark();
                self.formula_box(word.node, link, depth);
                let end = self.mark();
                self.move_span(Span { start, end }, x + word.x, y + word.y);
                continue;
            }
            let Some(place) = places.next() else { continue };
            let shape = Shape::placed(word.places.clone(), word.right_to_left, word.ascent, word.descent);
            self.text_leaf_at(TextRun {
                node: word.node, x: x + word.x, y: y + word.y, text: word.text.clone(), scale: 1, color: style.color,
                bold: false, italic: false, lines: None, marks: None, shadows: None,
                separator_before: "",
                link, pixel_width: shape.width(), quarters: 0, shaped: Some(shape),
            }, place);
        }
        self.formula_placed(root, [x, y], link, depth);
        Span { start, end: self.mark() }
    }

    /// Note the positioned elements of a formula. Without insets they stay at
    /// the start of their parent.
    pub(super) fn formula_placed(&mut self, root: usize, [x, y]: [i32; 2], link: Option<usize>, depth: usize) {
        let placed = crate::mathml::left_to_page(self.doc, &self.styles, root).placed;
        if placed.is_empty() { return; }
        let formula = self.formula(root);
        let pen = (self.flow.x, self.flow.y);
        // The places are inside of the picture, and no margin of the page
        // around it belongs to them.
        let (strut, top) = (std::mem::take(&mut self.flow.strut), self.flow.top.replace(0));
        for node in placed {
            let parent = self.parents[node].and_then(|parent| formula.parts.iter().find(|part| part.node == parent));
            let [left, top] = parent.map_or([0.0; 2], |part| [part.x + part.border[3] + part.padding[3], part.y + part.border[0] + part.padding[0]]);
            (self.flow.x, self.flow.y) = (x + left.round() as i32, y + top.round() as i32);
            self.walk(node, link, depth + 1);
        }
        (self.flow.x, self.flow.y) = pen;
        (self.flow.strut, self.flow.top) = (strut, top);
    }

    /// The padding box of a part of a formula, for the positioned boxes in it.
    pub(super) fn formula_part_box(&self, node: usize) -> Option<ContainingBlock> {
        crate::mathml::element(self.doc, node)?;
        let root = std::iter::successors(Some(node), |&node| self.parents[node]).find(|&node| self.math(node))?;
        if root == node { return None; }
        let formula = self.formulas.borrow().get(&root)?.clone();
        let part = formula.parts.iter().find(|part| part.node == node)?;
        let span = self.spans[root]?;
        let atom = self.atoms[span.start.atoms..span.end.atoms].iter().find(|atom| matches!(atom.kind, AtomKind::Image { node, .. } if node == root))?;
        let edge = |at: f64| at.round() as i32;
        let [top, right, bottom, left] = part.border;
        Some(ContainingBlock {
            x: atom.x + edge(part.x + left), y: atom.y + edge(part.y + top),
            width: edge((part.width - left - right).max(0.0)), height: edge((part.height - top - bottom).max(0.0)),
            definite_height: true,
            rtl: self.styles[node].spacing_rtl,
            up: false, vertical: false,
        })
    }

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
