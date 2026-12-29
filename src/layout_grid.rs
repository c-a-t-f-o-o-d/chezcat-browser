//! Row-flow grids with explicit columns or one implicit auto column.
//! Each item keeps independent formatting; all items in a row share its track.
//! https://www.w3.org/TR/css-grid-1/#grid-items
use super::*;

pub(super) struct GridRow {
    node: Option<usize>,
    span: Span,
    natural_height: i32,
    offset: i32,
    row: usize,
}

pub(super) struct GridEntry {
    pub(super) nodes: std::ops::Range<usize>,
    pub(super) element: bool,
    pub(super) positioned: bool,
    pub(super) columns: std::ops::Range<usize>,
    pub(super) row: usize,
}

pub(super) struct GridGroup {
    rows: Vec<GridRow>,
    row_heights: Vec<i32>,
    natural_height: i32,
    pub(super) track_end: i32,
    pub(super) complete: bool,
}

// Borrowed CSS counters are also needed by the transform pass after layout.
// Keep this pass's remaining allowance locally, then settle every debit before
// another pass can draw from the same job. Refused work consumes the remainder.
pub(super) struct GridBudget {
    work: usize,
    copies: usize,
    refused: bool,
    pub(super) measuring: bool,
    pub(super) measurement_complete: bool,
    pub(super) incomplete: bool,
}

impl GridBudget {
    pub(super) fn new(meter: Option<&css::CssBudget<'_>>) -> Self {
        Self {
            work: meter.map_or(usize::MAX, |m| m.remaining_work()),
            copies: meter.map_or(usize::MAX, |m| m.remaining_copies()),
            refused: false,
            measuring: false,
            measurement_complete: true,
            incomplete: false,
        }
    }

    pub(super) fn charge(&mut self, work: usize, copies: usize) -> bool {
        if self.refused {
            return false;
        }
        if work > self.work {
            self.work = 0;
            self.refused = true;
            return false;
        }
        self.work -= work;
        if copies > self.copies {
            self.copies = 0;
            self.refused = true;
            return false;
        }
        self.copies -= copies;
        true
    }

    pub(super) fn settle(&self, meter: &mut css::CssBudget<'_>) -> Result<(), String> {
        meter.work(meter.remaining_work() - self.work)?;
        meter.copies(meter.remaining_copies() - self.copies)?;
        if self.refused {
            return Err("CSS grid layout work or copy limit reached.".into());
        }
        Ok(())
    }
}

/// An item of a grid and the part of the grid that it gets.
struct GridPlace { child: usize, element: bool, left: i32, top: i32, width: i32, item_width: i32, offset: i32, row: usize }

/// What comes back when an item is laid out.
struct OpenGridItem { prior: Box<Flow>, start: Mark, original_width: Length }

impl Engine<'_> {
    pub(super) fn withhold_incomplete_grid_geometry(
        &mut self,
        mut meter: Option<&mut css::CssBudget<'_>>,
    ) -> Result<(), String> {
        // Rows painted before a cap was reached have not necessarily received
        // their final track sizes. This includes native and positioned children.
        let count = self.doc.nodes.len();
        if let Some(meter) = meter.as_deref_mut() {
            meter.work(count)?;
            meter.copies(count.saturating_mul(2 + std::mem::size_of::<usize>()))?;
        }
        let mut affected = vec![false; count];
        let mut scroll_affected = vec![false; count];
        let mut pending = Vec::with_capacity(count);
        for (node, record) in self.boxes.by_node() {
            if !record.grid_complete() {
                affected[node] = true;
                pending.push(node);
                let mut parent = self.parents[node];
                while let Some(ancestor) = parent {
                    if scroll_affected[ancestor] {
                        break;
                    }
                    if let Some(meter) = meter.as_deref_mut() {
                        meter.work(1)?;
                    }
                    scroll_affected[ancestor] = true;
                    self.geometry.scroll_heights[ancestor] = None;
                    parent = self.parents[ancestor];
                }
            }
        }
        while let Some(node) = pending.pop() {
            let children = self.layout_children(node);
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(children.len() + 1)?;
            }
            self.geometry.client_boxes[node] = None;
            self.geometry.border_rects[node] = None;
            self.geometry.scroll_heights[node] = None;
            self.geometry.offset_unavailable[node] = true;
            self.geometry.offset_parents[node] = OffsetParent::Unavailable;
            for &child in children {
                if self.parents.get(child) == Some(&Some(node))
                    && !affected[child]
                    && !self.grid_skips(child)
                {
                    affected[child] = true;
                    pending.push(child);
                }
            }
        }
        self.geometry.incomplete_grid_nodes = affected;
        self.geometry.viewport_scroll_unavailable = true;
        Ok(())
    }

    pub(super) fn grid_work(&mut self, work: usize) -> bool {
        if !self.grid_budget.charge(work.min(self.flex_work), 0) {
            return false;
        }
        if work > self.flex_work {
            self.flex_work = 0;
            return false;
        }
        self.flex_work -= work;
        true
    }

    pub(super) fn grid_intrinsic_cost(&mut self, node: usize) -> bool {
        let children = self.layout_children(node).len();
        let bytes = match &self.doc.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => text.len(),
            _ => 0,
        };
        let work = children.saturating_add(bytes).saturating_add(1);
        self.grid_work(work)
            && self
                .grid_budget
                .charge(0, children.saturating_mul(std::mem::size_of::<usize>()))
    }

    pub(super) fn grid_intrinsic_size(&mut self, child: usize, depth: usize) -> Option<Intrinsic> {
        let outer = self.grid_budget.measuring;
        let prior_complete = self.grid_budget.measurement_complete;
        self.grid_budget.measuring = true;
        self.grid_budget.measurement_complete = true;
        let intrinsic = self.intrinsic(child, depth);
        let complete = self.grid_budget.measurement_complete;
        self.grid_budget.measuring = outer;
        self.grid_budget.measurement_complete = complete && (!outer || prior_complete);
        complete.then_some(intrinsic)
    }

    pub(super) fn grid_skips(&self, node: usize) -> bool {
        self.styles[node].display == Display::None
            || forms::kind(self.doc, node) == Some(Kind::Hidden)
            || matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. }
                if matches!(tag.as_str(), "head" | "title" | "script" | "style" | "link"
                    | "meta" | "base" | "template" | "iframe" | "object" | "datalist")
                    || self.doc.scripting_enabled && tag == "noscript")
    }

    fn grid_column_width(&mut self, node: usize, width: i32, depth: usize) -> Option<i32> {
        let mut column = width;
        for &child in self.layout_children(node) {
            if !self.grid_work(1) {
                return None;
            }
            if self.grid_skips(child)
                || matches!(
                    self.doc.nodes[child].kind,
                    NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentFragment
                )
                || matches!(self.doc.nodes[child].kind, NodeKind::Element { .. })
                    && matches!(
                        self.styles[child].position,
                        Position::Absolute | Position::Fixed
                    )
            {
                continue;
            }
            let style = &self.styles[child];
            let minimum = if matches!(self.doc.nodes[child].kind, NodeKind::Element { .. }) {
                let margin = self.edges(style.margin.clone(), width, style, true);
                let padding = self.edges(style.padding.clone(), width, style, false);
                let border = self.border(style, width);
                let kind = forms::kind(self.doc, child);
                let edges = if kind.is_some() && !self.loaded_image_control(child) {
                    if native_button_padding(kind) {
                        padding[1] + padding[3]
                    } else {
                        0
                    }
                } else {
                    padding[1] + padding[3] + border[1] + border[3]
                };
                let specified = self
                    .dimension(style.width.clone(), None, style, edges)
                    .or_else(|| self.dimension(style.min_width.clone(), None, style, edges));
                let minimum = if let Some(content) = specified {
                    self.constrained(
                        content,
                        style.min_width.clone(),
                        style.max_width.clone(),
                        Some(width),
                        style,
                        edges,
                    )
                    .saturating_add(edges)
                } else if style.min_width == Length::Auto && style.width.keyword().is_none() && style.overflow.x.scrollable() {
                    edges
                } else {
                    self.grid_intrinsic_size(child, depth + 1)?.minimum
                };
                minimum.saturating_add(margin[1] + margin[3])
            } else {
                self.grid_intrinsic_size(child, depth + 1)?.minimum
            };
            column = column.max(minimum).min(MAX_WIDTH);
        }
        Some(column)
    }

    fn grid_item_justify(&self, child: usize, parent: &Style) -> css::Justify {
        match self.styles[child].justify_self {
            css::Justify::Auto => parent.justify_items,
            value => value,
        }
    }

    fn grid_anonymous_width(
        &mut self,
        nodes: &[usize],
        style: &Style,
        width: i32,
    ) -> Result<i32, ()> {
        use css::Justify;
        if matches!(style.justify_items.base(), Justify::Normal | Justify::Stretch) {
            return Ok(width);
        }
        if !matches!(
            style.justify_items.base(),
            Justify::Start | Justify::Center | Justify::End | Justify::Left | Justify::Right
                | Justify::SelfStart | Justify::SelfEnd | Justify::FlexStart | Justify::FlexEnd
        ) || !matches!(style.white_space, WhiteSpace::Normal | WhiteSpace::NoWrap)
        {
            return Err(());
        }
        if !self.grid_work(nodes.len()) {
            return Err(());
        }
        let bytes = nodes
            .iter()
            .try_fold(0usize, |bytes, &node| {
                bytes.checked_add(match &self.doc.nodes[node].kind {
                    NodeKind::Text(text) | NodeKind::Cdata(text) => text.len(),
                    _ => 0,
                })
            })
            .ok_or(())?;
        if !self.grid_work(bytes) || !self.grid_budget.charge(0, bytes) {
            return Err(());
        }
        let mut text = String::new();
        text.try_reserve_exact(bytes).map_err(|_| ())?;
        for &node in nodes {
            if let NodeKind::Text(value) | NodeKind::Cdata(value) = &self.doc.nodes[node].kind {
                text.push_str(value);
            }
        }
        let size = self.collapsed_text_intrinsic(&text, style);
        Ok(width
            .max(size.minimum)
            .min(size.preferred)
            .clamp(0, MAX_WIDTH))
    }

    // Compute only the used width. Retain the author's box-sizing, height and
    // percentage edge references while the ordinary renderer builds the item.
    fn grid_item_width(
        &mut self,
        child: usize,
        parent: &Style,
        width: i32,
        depth: usize,
    ) -> Result<Option<Length>, ()> {
        use css::Justify;
        let align = self.grid_item_justify(child, parent).base();
        if align == Justify::Unavailable {
            return Err(());
        }
        let style = &self.styles[child];
        if style.width != Length::Auto {
            return Ok(None);
        }
        let auto_margin = style.margin[1] == Length::Auto || style.margin[3] == Length::Auto;
        let replaced = self.replaced_image(child) || forms::kind(self.doc, child).is_some();
        let stretch = matches!(align, Justify::Stretch) || align == Justify::Normal && !replaced;
        if replaced && (align != Justify::Stretch || auto_margin) {
            return Ok(None);
        }
        if stretch && !auto_margin && !replaced && align != Justify::Stretch
            && parent.grid_columns.tracks().is_none() {
            return Ok(None);
        }
        if !self.grid_work(1) {
            return Err(());
        }
        let intrinsic = if stretch && !auto_margin {
            None
        } else {
            Some(self.grid_intrinsic_size(child, depth + 1).ok_or(())?)
        };
        let style = &self.styles[child];
        let padding = self.edges(style.padding.clone(), width, style, false);
        let border = self.border(style, width);
        let kind = forms::kind(self.doc, child);
        let edges = if kind.is_some() && !self.loaded_image_control(child) {
            if native_button_padding(kind) {
                padding[1] + padding[3]
            } else {
                0
            }
        } else {
            padding[1] + padding[3] + border[1] + border[3]
        };
        let margin = self.edges(style.margin.clone(), width, style, true);
        let room = width.saturating_sub(margin[1] + margin[3] + edges).max(0);
        let desired = intrinsic.map_or(room, |size| {
            room.max((size.minimum - edges).max(0))
                .min((size.preferred - edges).max(0))
        });
        let desired = self
            .constrained(
                desired,
                style.min_width.clone(),
                style.max_width.clone(),
                Some(width),
                style,
                edges,
            )
            .min(MAX_WIDTH);
        Ok(Some(Length::Px(
            (desired + if style.border_box { edges } else { 0 }) as f32 / self.zoom,
        )))
    }

    fn grid_span_work(span: Span) -> usize {
        let (a, b) = (span.start, span.end);
        (b.leaves.runs - a.leaves.runs)
            .saturating_add(b.items - a.items)
            .saturating_add(b.atoms - a.atoms)
            .saturating_add(b.leaves.controls - a.leaves.controls)
            .saturating_add(b.leaves.anchors - a.leaves.anchors)
            .saturating_add(b.boxes - a.boxes)
            .saturating_add(b.pending - a.pending)
            .saturating_add(b.decorations - a.decorations)
    }

    fn grid_item_inline_position(
        &mut self,
        child: usize,
        parent: &Style,
        left: i32,
        width: i32,
        span: Span,
    ) -> bool {
        use css::Justify;
        let align = self.grid_item_justify(child, parent);
        if align == Justify::Unavailable {
            return false;
        }
        let style = &self.styles[child];
        let auto_left = style.margin[3] == Length::Auto;
        let auto_right = style.margin[1] == Length::Auto;
        if align == Justify::Normal
            && style.justify_self == Justify::Auto
            && parent.justify_items == Justify::Normal
            && !auto_left
            && !auto_right
            && !parent.spacing_rtl
        {
            return true;
        }
        if !self.grid_work(
            Self::grid_span_work(span)
                .saturating_mul(2)
                .saturating_add(1),
        ) {
            return false;
        }
        let bounds = if let Some(record) = self.boxes.get(child) {
            Some((
                record.x,
                record.width
                    + record.padding[1]
                    + record.padding[3]
                    + record.border[1]
                    + record.border[3],
            ))
        } else if let Some(control) = self.leaves.controls[span.start.leaves.controls..span.end.leaves.controls]
            .iter()
            .find(|c| c.node == child)
        {
            Some((control.x, control.width))
        } else {
            self.leaves.images[span.start.leaves.images..span.end.leaves.images].iter()
                .find(|image| image.node == child)
                .map(|image| (image.x - image.padding[3] - image.border[3], image.outer_width()))
        };
        let Some((actual_left, border_width)) = bounds else {
            // A zero-sized replaced item has no paint box. Other unknown boxes
            // retain their bounded fallback and decline complete grid geometry.
            return self.replaced_image(child) || forms::kind(self.doc, child).is_some();
        };
        let style = &self.styles[child];
        let mut margin = self.edges(style.margin.clone(), width, style, true);
        let spare = width
            .saturating_sub(border_width)
            .saturating_sub(margin[1] + margin[3]);
        let offset = if (auto_left || auto_right) && spare > 0 {
            if auto_left {
                margin[3] = if auto_right { spare / 2 } else { spare };
            }
            if auto_right {
                margin[1] = if auto_left { spare - margin[3] } else { spare };
            }
            0
        } else {
            align.offset(spare, parent.spacing_rtl, style.spacing_rtl)
        };
        let desired = left
            .saturating_add(margin[3])
            .saturating_add(offset)
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        if desired != actual_left {
            self.move_span(span, desired.saturating_sub(actual_left), 0);
        }
        self.used_margins.insert(child, margin);
        true
    }

    pub(super) fn grid(
        &mut self, node: usize, style: &Style, link: Option<usize>, depth: usize,
        width: i32, height: Option<i32>,
    ) -> GridGroup {
        let mut group = GridGroup { rows: Vec::new(), row_heights: Vec::new(), natural_height: 0, track_end: 0, complete: true };
        if self.too_deep(depth + 1) && !self.layout_children(node).is_empty() {
            group.complete = false; return group;
        }
        let Some(entries) = self.grid_entries(node) else { group.complete = false; return group; };
        let Some(columns) = self.used_grid_columns(node, style, &entries, width, depth) else { group.complete = false; return group; };
        let capacity = entries.len().min(limits::budget().entries);
        if !self.grid_budget.charge(0, capacity.saturating_mul(std::mem::size_of::<GridRow>() + std::mem::size_of::<i32>()))
            || group.rows.try_reserve_exact(capacity).is_err()
            || group.row_heights.try_reserve_exact(capacity).is_err() {
            group.complete = false; return group;
        }
        let (left, top) = (self.flow.left, self.flow.y);
        let gap = self.length(style.gap[0].clone(), height.unwrap_or(0), style).unwrap_or(0).max(0);
        for entry in entries {
            if self.finished() || !self.grid_work(1) { group.complete = false; break; }
            let children = self.layout_children(node);
            let child = children[entry.nodes.start];
            if entry.positioned {
                // The containing grid content box is the static-position area.
                self.walk(child, link, depth + 1); continue;
            }
            if group.rows.len() >= limits::budget().entries { group.complete = false; break; }
            // From right to left the first column is the rightmost one.
            let (column, last) = (&columns[entry.columns.start], &columns[entry.columns.end - 1]);
            let (column, last) = if style.spacing_rtl { (last, column) } else { (column, last) };
            let row = entry.row;
            if row == group.row_heights.len() {
                if row > 0 {
                    group.natural_height = group.natural_height.saturating_add(group.row_heights[row - 1]).saturating_add(gap).min(MAX_HEIGHT);
                }
                group.row_heights.push(0);
            }
            let offset = group.natural_height;
            let item_top = top.saturating_add(offset).clamp(-MAX_HEIGHT, MAX_HEIGHT);
            let item_left = left.saturating_add(column.left).clamp(-MAX_HEIGHT, MAX_HEIGHT);
            // Both edges use the same rounded track positions as single items.
            let width = last.left.saturating_add(last.width).saturating_sub(column.left).clamp(0, MAX_WIDTH);
            let item_width = if entry.element { width } else {
                match self.grid_anonymous_width(&children[entry.nodes.clone()], style, width) {
                    Ok(value) => value,
                    Err(()) => { group.complete = false; width }
                }
            };
            let place = GridPlace { child, element: entry.element, left: item_left, top: item_top, width, item_width, offset, row };
            let open = self.open_grid_item(&place, style, depth, &mut group);
            for &child in &children[entry.nodes.clone()] { self.walk(child, link, depth + 1); }
            let natural_height = self.close_grid_item(&place, style, open, &mut group);
            if self.finished() || item_top.saturating_add(natural_height) >= MAX_HEIGHT { group.complete = false; break; }
        }
        group.natural_height = group.natural_height.saturating_add(group.row_heights.last().copied().unwrap_or(0)).min(MAX_HEIGHT);
        self.position_grid(&mut group, node, height, depth);
        self.flow.y = top.saturating_add(group.natural_height).min(MAX_HEIGHT);
        self.flow.x = left;
        self.flow.space_pending = false;
        group
    }

    #[inline(never)]
    fn used_grid_columns(&mut self, node: usize, style: &Style, entries: &[GridEntry], width: i32, depth: usize) -> Option<Vec<super::grid_tracks::Column>> {
        if style.grid_columns.tracks().is_some() { return self.explicit_grid_columns(node, style, entries, width, depth); }
        let width = self.grid_column_width(node, width, depth)?;
        if !self.grid_budget.charge(0, std::mem::size_of::<super::grid_tracks::Column>()) { return None; }
        let mut columns = Vec::new();
        columns.try_reserve_exact(1).ok()?;
        columns.push(super::grid_tracks::Column { left: 0, width });
        Some(columns)
    }

    /// Start the flow of an item with its used width.
    #[inline(never)]
    fn open_grid_item(&mut self, place: &GridPlace, style: &Style, depth: usize, group: &mut GridGroup) -> OpenGridItem {
        let GridPlace { child, element, left, top, width, item_width, .. } = *place;
        let minimum_line_height = if element
            && !self.styles[child].skip_contents
            && (self.replaced_image(child) || forms::kind(self.doc, child).is_some())
        {
            // A direct replaced item has no inline root of its own.
            (0, 0)
        } else {
            self.line_metrics(style)
        };
        let mut flow = Flow::new(left, left.saturating_add(item_width.max(1)), top, style.align, style.white_space, minimum_line_height);
        if !element {
            // Percentage indentation belongs to this anonymous item's actual
            // inner width, including a fixed track or non-stretched item.
            let indent = self.length(style.text_indent.length.clone(), item_width, style).unwrap_or(0);
            flow = flow.with_indent(indent, style.text_indent.hanging, style.text_indent.each_line);
        }
        let prior = Box::new(std::mem::replace(&mut self.flow, flow));
        self.separate("\n");
        let start = self.mark();
        let original_width = self.styles[child].width.clone();
        if element {
            match self.grid_item_width(child, style, width, depth) {
                Ok(Some(value)) => std::sync::Arc::make_mut(&mut self.styles[child]).width = value,
                Ok(None) => {}
                Err(()) => group.complete = false,
            }
        }
        OpenGridItem { prior, start, original_width }
    }

    /// Put the item at its place in the column and return its height.
    #[inline(never)]
    fn close_grid_item(&mut self, place: &GridPlace, style: &Style, open: OpenGridItem, group: &mut GridGroup) -> i32 {
        let GridPlace { child, element, left, top, width, item_width, offset, row } = *place;
        std::sync::Arc::make_mut(&mut self.styles[child]).width = open.original_width;
        self.finish_line(false, 0);
        let natural_height = self.flow.y.saturating_sub(top).max(0);
        let span = Span { start: open.start, end: self.mark() };
        if element && !self.grid_item_inline_position(child, style, left, width, span) { group.complete = false; }
        else if !element && item_width != width {
            let spare = width.saturating_sub(item_width);
            let dx = style.justify_items.offset(spare, style.spacing_rtl, style.spacing_rtl);
            if dx != 0 {
                if self.grid_work(Self::grid_span_work(span)) { self.move_span(span, dx, 0); }
                else { group.complete = false; }
            }
        }
        if element && self.boxes.get(child).is_some_and(|record| !record.grid_complete()) { group.complete = false; }
        self.flow = *open.prior;
        group.rows.push(GridRow { node: element.then_some(child), span, natural_height, offset, row });
        group.row_heights[row] = group.row_heights[row].max(natural_height);
        natural_height
    }

    /// Height of the content of a picture or control, the same without its
    /// row, and the edges above and below it.
    fn grid_leaf(&self, node: usize, span: Span) -> Option<(i32, i32, i32)> {
        self.atoms[span.start.atoms..span.end.atoms].iter().find_map(|atom| match atom.kind {
            AtomKind::Image { image, node: own, .. } if own == node => {
                let image = &self.leaves.images[image];
                Some((image.height, image.height, image.padding[0] + image.padding[2] + image.border[0] + image.border[2]))
            }
            AtomKind::Control(index) if self.leaves.controls[index].node == node => {
                let control = &self.leaves.controls[index];
                let height = control.image.as_ref().map_or(control.height, |image| image.height);
                Some((height, height, control.height - height))
            }
            _ => None,
        })
    }

    /// Give a picture this height, and the width that belongs to it unless it
    /// has one of its own. Its place in the column follows.
    #[inline(never)]
    fn resize_grid_picture(&mut self, node: usize, style: &Style, parent: &Style, span: Span, height: i32) {
        let align = self.grid_item_justify(node, parent);
        let (left, right) = (style.margin[3] == Length::Auto, style.margin[1] == Length::Auto);
        let old = self.atoms[span.start.atoms..span.end.atoms].iter().find_map(|atom| match atom.kind {
            AtomKind::Image { node: own, .. } if own == node => Some(atom.width),
            AtomKind::Control(index) if self.leaves.controls[index].node == node => self.leaves.controls[index].image.as_ref().map(|image| image.width),
            _ => None,
        });
        let width = old.filter(|_| style.width == Length::Auto && (left || right || align.base() != css::Justify::Stretch))
            .map(|_| self.picture_width(node, style, 0, height));
        self.resize_picture(node, span, width, Some(height));
        let wider = width.zip(old).map_or(0, |(new, old)| new - old);
        let shift = if left && right { -wider / 2 } else if left { -wider } else if right { 0 }
            else { align.offset(-wider, parent.spacing_rtl, style.spacing_rtl) };
        if shift != 0 { self.move_span(span, shift, 0); }
    }

    pub(super) fn position_grid(
        &mut self,
        group: &mut GridGroup,
        node: usize,
        height: Option<i32>,
        depth: usize,
    ) {
        if group.rows.is_empty() || !group.complete {
            return;
        }
        if self.too_deep(depth) || !self.grid_work(group.rows.len()) {
            group.complete = false;
            return;
        }
        let work = group.rows.iter().fold(0usize, |work, row| {
            let (a, b) = (row.span.start, row.span.end);
            work.saturating_add(b.leaves.runs - a.leaves.runs)
                .saturating_add(b.items - a.items)
                .saturating_add(b.atoms - a.atoms)
                .saturating_add(b.leaves.controls - a.leaves.controls)
                .saturating_add(b.leaves.anchors - a.leaves.anchors)
                .saturating_add(b.boxes - a.boxes)
                .saturating_add(b.pending - a.pending)
                .saturating_add(b.decorations - a.decorations)
        });
        if !self.grid_work(work) {
            group.complete = false;
            return;
        }
        let style = self.styles[node].clone();
        let gap = self
            .length(style.gap[0].clone(), height.unwrap_or(group.natural_height), &style)
            .unwrap_or(0)
            .max(0);
        let used = group.row_heights.iter().map(|&height| i64::from(height)).sum::<i64>()
            + i64::from(gap) * group.row_heights.len().saturating_sub(1) as i64;
        let free = height.map_or(0, |height| (i64::from(height) - used).max(0)) as i32;
        let stretch = style.align_content == FlexPack::Stretch;
        let (start, extra_gap) = if stretch {
            (0.0, 0.0)
        } else {
            // Explicit overflow modes distribute against signed track space;
            // existing bare/default overflow policy retains its separate path.
            let alignment_free = if style.align_content.explicit_overflow() {
                height.map_or(0, |height| i64::from(height) - used) as f64
            } else {
                f64::from(free)
            };
            Self::pack(style.align_content, alignment_free, group.row_heights.len(), false, None)
        };
        let mut offset = start;
        let count = group.row_heights.len() as i64;
        let mut prior_row = 0;
        let mut prior_height = 0;
        for row in &mut group.rows {
            let index = row.row;
            if index != prior_row {
                offset += f64::from(prior_height + gap) + extra_gap;
                prior_row = index;
            }
            let extra = if stretch {
                (i64::from(free) * (index as i64 + 1) / count
                    - i64::from(free) * index as i64 / count) as i32
            } else {
                0
            };
            let track_height = group.row_heights[index].saturating_add(extra).min(MAX_HEIGHT);
            prior_height = track_height;
            let mut alignment_offset = 0;
            if let Some(child) = row.node {
                let record = self.boxes.get(child).map(|record| (record.height, record.natural_height,
                    record.padding[0] + record.padding[2] + record.border[0] + record.border[2]));
                // Pictures and controls keep no record of a box.
                let leaf = if record.is_none() { self.grid_leaf(child, row.span) } else { None };
                if let Some((record_height, content, vertical)) = record.or(leaf) {
                    let margin = self.used_margins.get(&child).copied().unwrap_or([0; 4]);
                    let room = Some((track_height - margin[0] - margin[2] - vertical).max(0));
                    let child_style = self.styles[child].clone();
                    let child_style = self.settled(child, &child_style, 0, [None, room], [0, vertical], depth + 1).unwrap_or(child_style);
                    let auto_top = child_style.margin[0] == Length::Auto;
                    let auto_bottom = child_style.margin[2] == Length::Auto;
                    let value = child_style.align_self.unwrap_or(style.align_items);
                    let (align, safe) = value.unpack();
                    // https://www.w3.org/TR/css-grid-1/#grid-item-sizing
                    let stretches = align == FlexAlign::Stretch && !(leaf.is_some() && value.normal());
                    let natural = (row.natural_height - margin[0] - margin[2] - vertical).max(0);
                    let specified = self.dimension(
                        child_style.height.clone(),
                        Some(track_height),
                        &child_style,
                        vertical,
                    );
                    let desired = specified.unwrap_or_else(|| {
                        if stretches && !auto_top && !auto_bottom && !child_style.height.by_content() {
                            (track_height - margin[0] - margin[2] - vertical).max(0)
                        } else {
                            natural
                        }
                    });
                    let desired = self.constrained_height(desired, content, &child_style, Some(track_height), vertical);
                    let desired = if leaf.is_some() && (!self.replaced_image(child) || self.math(child)) { record_height } else { desired };
                    if desired != record_height {
                        if leaf.is_some() { self.resize_grid_picture(child, &child_style, &style, row.span, desired); }
                        else { self.resize_box(child, desired, depth + 1); }
                    }
                    let spare = track_height - desired - vertical - margin[0] - margin[2];
                    alignment_offset = if auto_top || auto_bottom {
                        if auto_top && spare > 0 {
                            if auto_bottom {
                                spare / 2
                            } else {
                                spare
                            }
                        } else {
                            0
                        }
                    } else if safe && spare < 0 {
                        0
                    } else {
                        match align {
                            FlexAlign::End | FlexAlign::LogicalEnd | FlexAlign::SelfEnd => spare,
                            FlexAlign::Center => spare / 2,
                            _ => 0,
                        }
                    };
                }
            }
            let next = (offset.round() as i32)
                .saturating_add(alignment_offset)
                .clamp(-MAX_HEIGHT, MAX_HEIGHT);
            if next != row.offset {
                self.move_span(row.span, 0, next.saturating_sub(row.offset));
            }
            row.offset = next;
            group.track_end = (offset.round() as i32).saturating_add(track_height);
        }
    }
}
