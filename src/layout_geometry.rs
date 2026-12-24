//! Size and place of every element, derived from the finished boxes. Painting,
//! pointer hits and script geometry read this one result.
use super::*;

/// The padding box and the leading borders actually used by the renderer.
/// Ordinary inline text has no client box; replaced elements do.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClientBox {
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub padding: [i32; 4],
}

/// Final unclipped border box in build coordinates. Fixed y is viewport-relative;
/// ordinary y is document-relative. Painting may translate fixed items on scroll,
/// while this canonical measurement remains unchanged for CSSOM snapshots.
#[derive(Clone, Copy, Debug)]
pub struct BorderRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub fixed: bool,
}

/// Border box as it is seen, after transforms and scrolling.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VisualBorderRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fixed: bool,
}

/// Geometry of a finished layout, by node. It is shared, not copied. A holder
/// that scrolls its view changes a copy of its own.
#[derive(Clone, Default)]
pub struct NodeGeometry {
    pub client_boxes: Vec<Option<ClientBox>>,
    pub scroll_heights: Vec<Option<i32>>,
    pub scroll_widths: Vec<Option<i32>>,
    pub viewport_scroll_height: i32,
    pub viewport_scroll_width: i32,
    pub viewport_scroll_unavailable: bool,
    pub(crate) incomplete_grid_nodes: Vec<bool>,
    pub border_rects: Vec<Option<BorderRect>>,
    /// Empty vectors mean the raw rectangles are also the visual geometry.
    pub(crate) visual_border_rects: Vec<Option<VisualBorderRect>>,
    pub(crate) visual_unavailable: Vec<bool>,
    pub(crate) transform_translations: Vec<Option<[f64; 2]>>,
    /// No padding-box record is insufficient to prove no inline CSS box.
    pub offset_unavailable: Vec<bool>,
    pub(crate) offset_parents: Vec<OffsetParent>,
}

impl NodeGeometry {
    /// Nothing is known about any of the nodes yet.
    pub(super) fn unmeasured(nodes: usize) -> Self {
        Self {
            client_boxes: vec![None; nodes],
            scroll_heights: vec![None; nodes],
            scroll_widths: vec![None; nodes],
            border_rects: vec![None; nodes],
            offset_unavailable: vec![true; nodes],
            offset_parents: vec![OffsetParent::Unavailable; nodes],
            ..Self::default()
        }
    }

    /// Move what is seen of the nodes that `moves` selects. Fixed boxes stay.
    pub(crate) fn shift_visual_rects(&mut self, delta: [f64; 2], moves: impl Fn(usize) -> bool) {
        if self.visual_border_rects.is_empty() {
            self.visual_border_rects = self.border_rects.iter().map(|raw| raw.map(|rect|
                VisualBorderRect {
                    x: f64::from(rect.x), y: f64::from(rect.y),
                    width: f64::from(rect.width), height: f64::from(rect.height),
                    fixed: rect.fixed,
                }
            )).collect();
            self.visual_unavailable = self.border_rects.iter().enumerate()
                .map(|(index, raw)| raw.is_none() && self.offset_unavailable[index]).collect();
        }
        for (index, rect) in self.visual_border_rects.iter_mut().enumerate() {
            if let Some(rect) = rect.as_mut().filter(|rect| !rect.fixed && moves(index)) {
                rect.x += delta[0];
                rect.y += delta[1];
            }
        }
    }
}

impl std::ops::Deref for ViewportLayout {
    type Target = NodeGeometry;

    fn deref(&self) -> &NodeGeometry {
        &self.geometry
    }
}

impl ViewportLayout {
    /// The geometry of this layout, for a holder that outlives it.
    pub(crate) fn shared_geometry(&self) -> std::sync::Arc<NodeGeometry> {
        self.geometry.clone()
    }
}

impl Engine<'_> {
    pub(super) fn finish_border_rects(&mut self, fixed_boxes: &[bool]) {
        for (node, record) in self.boxes.by_node() {
            if !record.grid_complete() { continue; }
            self.geometry.border_rects[node] = Some(BorderRect {
                x: record.x, y: record.y,
                width: record.width + record.padding[1] + record.padding[3] + record.border[1] + record.border[3],
                height: record.height + record.padding[0] + record.padding[2] + record.border[0] + record.border[2],
                fixed: fixed_boxes.get(node).copied().unwrap_or(false),
            });
        }
        for (index, item) in self.layout.items.iter().enumerate() {
            if let PaintItem::Image { node, x, y, .. } = item {
                if let Some(client) = self.geometry.client_boxes[*node] {
                    self.geometry.border_rects[*node] = Some(BorderRect {
                        x: *x - client.padding[3] - client.left,
                        y: *y - client.padding[0] - client.top,
                        width: client.width + client.left + client.right,
                        height: client.height + client.top + client.bottom,
                        fixed: self.layout.fixed_items.get(index).copied().unwrap_or(false),
                    });
                }
            }
        }
        for (index, control) in self.layout.controls.iter().enumerate() {
            self.geometry.border_rects[control.node] = Some(BorderRect {
                x: control.x, y: control.y, width: control.width, height: control.height,
                fixed: self.layout.fixed_controls.get(index).copied().unwrap_or(false),
            });
        }
    }


    pub(super) fn measure_text_inline_rects(
        &self, mut budget: Option<&mut css::CssBudget<'_>>,
    ) -> Result<HashMap<usize, BorderRect>, String> {
        let count = self.text_inline_boxes.len();
        if let Some(meter) = budget.as_deref_mut() {
            meter.work(count)?;
            meter.copies(count.saturating_mul(
                std::mem::size_of::<TextInlineBox>() + std::mem::size_of::<(usize, BorderRect)>() * 2,
            ))?;
        }
        let mut rects = HashMap::new();
        rects.try_reserve(count).map_err(|_| "Could not reserve inline client rectangles.")?;
        for &TextInlineBox { node, edges: [top, right, bottom, left] } in &self.text_inline_boxes {
            if self.geometry.incomplete_grid_nodes.get(node) == Some(&true) { continue; }
            let Some(span) = self.spans[node] else { continue; };
            let atoms = &self.atoms[span.start.atoms..span.end.atoms];
            let Some(first) = atoms.first() else { continue; };
            let last = atoms.last().unwrap();
            if let Some(meter) = budget.as_deref_mut() { meter.work(atoms.len())?; }
            // Inline decoration and hit testing use these same final line
            // positions. Horizontal edges belong to the first and last line.
            let mut bounds = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for atom in atoms {
                bounds.0 = bounds.0.min(atom.x - if atom.line == first.line { left } else { 0 });
                bounds.1 = bounds.1.min(atom.y - top);
                bounds.2 = bounds.2.max(atom.x + atom.width + if atom.line == last.line { right } else { 0 });
                bounds.3 = bounds.3.max(atom.y + atom.height + bottom);
            }
            rects.insert(node, BorderRect {
                x: bounds.0, y: bounds.1, width: bounds.2 - bounds.0, height: bounds.3 - bounds.1,
                fixed: self.layout.fixed_hits[span.start.atoms],
            });
        }
        Ok(rects)
    }


    pub(super) fn finish_client_boxes(&mut self) {
        // Read the final sizes, after flex stretching and positioned layout.
        for item in self.boxes.all() {
            let (Some(node), record) = (item.node, &item.record) else { continue };
            if !record.grid_complete() { continue; }
            if let Some(FormattingContext::Table(groups)) = &record.formatting {
                for &(group, client) in groups { self.geometry.client_boxes[group] = Some(client); }
            }
            self.geometry.client_boxes[node] = Some(ClientBox {
                width: record.width + record.padding[3] + record.padding[1],
                height: record.height + record.padding[0] + record.padding[2],
                left: record.border[3],
                top: record.border[0],
                right: record.border[1],
                bottom: record.border[2],
                padding: record.padding,
            });
        }
        for image in self.leaves.images.iter() {
            self.geometry.client_boxes[image.node] = Some(image.client_box());
        }
        for control in self.leaves.controls.iter() {
            let border = control.image.as_ref().map_or([1; 4], |image| image.border);
            self.geometry.client_boxes[control.node] = Some(ClientBox {
                width: (control.width - border[1] - border[3]).max(0),
                height: (control.height - border[0] - border[2]).max(0),
                left: border[3],
                top: border[0],
                right: border[1],
                bottom: border[2],
                padding: control.padding,
            });
        }
        // Confirm only genuine no-box cases. Unmeasured inline fragments or
        // truncated/unsupported layout retain an explicit unavailable result.
        let own = self.start.map_or(0..self.doc.nodes.len(), |start| 0..start.inside().len());
        for node in own.map(|at| self.start.map_or(at, |start| start.inside()[at])) {
            if self.geometry.client_boxes[node].is_some() { continue; }
            let mut current=Some(node);
            let mut child=None;
            for _ in 0..MAX_DEPTH {
                let Some(parent)=current else {break;};
                if self.styles[parent].display == Display::None
                    || forms::kind(self.doc, parent) == Some(Kind::Hidden)
                    || child.is_some() && (self.styles[parent].skip_contents
                        || self.closed_details.contains_key(&parent)
                            && self.layout_children(parent).first().copied() != child)
                {
                    self.geometry.offset_unavailable[node] = false;
                    break;
                }
                child=Some(parent);
                current=self.parents[parent];
            }
        }
    }
}
