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

/// The smallest rectangle around the others, given as x, y, width and height.
/// One without any size counts only if there is nothing else.
fn united(parts: &[[i32; 4]]) -> Option<[i32; 4]> {
    let mut sized = parts.iter().filter(|part| part[2] != 0 || part[3] != 0);
    let Some(&[x, y, width, height]) = sized.next() else { return parts.first().copied() };
    let (mut left, mut top, mut right, mut bottom) = (x, y, x + width, y + height);
    for &[x, y, width, height] in sized {
        (left, top) = (left.min(x), top.min(y));
        (right, bottom) = (right.max(x + width), bottom.max(y + height));
    }
    Some([left, top, right - left, bottom - top])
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
    /// The page starts at its right side and goes on to the left.
    pub(crate) viewport_from_right: bool,
    /// For each node whether its scrolling area starts at the right side and at
    /// the bottom. It is empty if none does.
    pub(crate) scroll_from_end: Vec<[bool; 2]>,
    pub viewport_scroll_unavailable: bool,
    pub(crate) page_overflow: page_overflow::PageOverflow,
    pub(crate) incomplete_grid_nodes: Vec<bool>,
    pub border_rects: Vec<Option<BorderRect>>,
    /// The parts of inline elements that consist of more than one, relative to
    /// the corner of the border rectangle, which surrounds them.
    pub(crate) inline_fragments: HashMap<usize, Vec<[i32; 4]>>,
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

    /// An inline element has the parts of another one too.
    pub(super) fn join(&mut self, node: usize, other: usize) {
        let Some(second) = self.border_rects[other] else { return };
        let parts = self.inline_fragments.remove(&other);
        if !self.join_rect(node, second, parts) { return; }
        if self.visual_border_rects.is_empty() { return; }
        if let (Some(one), Some(two)) = (self.visual_border_rects[node], self.visual_border_rects[other]) {
            let (x, y) = (one.x.min(two.x), one.y.min(two.y));
            let (right, bottom) = ((one.x + one.width).max(two.x + two.width), (one.y + one.height).max(two.y + two.height));
            self.visual_border_rects[node] = Some(VisualBorderRect { x, y, width: right - x, height: bottom - y, fixed: one.fixed });
        }
        if self.visual_unavailable.get(other) == Some(&true) { self.visual_unavailable[node] = true; }
    }

    /// The same for a rectangle and its parts. False if it is the first one.
    fn join_rect(&mut self, node: usize, second: BorderRect, others: Option<Vec<[i32; 4]>>) -> bool {
        let Some(first) = self.border_rects[node] else {
            self.border_rects[node] = Some(second);
            if let Some(parts) = others { self.inline_fragments.insert(node, parts); }
            return false;
        };
        let mut parts = Vec::new();
        for (own, rect) in [(self.inline_fragments.remove(&node), first), (others, second)] {
            let own = own.unwrap_or_else(|| vec![[0, 0, rect.width, rect.height]]);
            parts.extend(own.into_iter().map(|[x, y, width, height]| [x + rect.x, y + rect.y, width, height]));
        }
        let Some([x, y, width, height]) = united(&parts) else { return false };
        self.border_rects[node] = Some(BorderRect { x, y, width, height, fixed: first.fixed });
        self.inline_fragments.insert(node, parts.into_iter().map(|[left, top, width, height]| [left - x, top - y, width, height]).collect());
        true
    }

    /// An element has one rectangle around its parts on each line.
    pub(super) fn surround(&mut self, node: usize, parts: &[usize], down: bool) {
        let mut lines: Vec<[i32; 4]> = Vec::new();
        let mut fixed = false;
        for &part in parts {
            let Some(rect) = self.border_rects[part] else { continue };
            fixed = rect.fixed;
            let own = self.inline_fragments.get(&part).cloned().unwrap_or_else(|| vec![[0, 0, rect.width, rect.height]]);
            for [x, y, width, height] in own {
                let next = [x + rect.x, y + rect.y, width, height];
                let side = usize::from(!down);
                match lines.last_mut() {
                    Some(last) if last[side] < next[side] + next[side + 2] && next[side] < last[side] + last[side + 2] => *last = united(&[*last, next]).unwrap_or(next),
                    _ => lines.push(next),
                }
            }
        }
        let Some([x, y, width, height]) = united(&lines) else { self.offset_unavailable[node] = false; return };
        self.border_rects[node] = Some(BorderRect { x, y, width, height, fixed });
        if lines.len() > 1 { self.inline_fragments.insert(node, lines.into_iter().map(|[left, top, width, height]| [left - x, top - y, width, height]).collect()); }
        if self.visual_border_rects.is_empty() { return; }
        let seen = parts.iter().filter_map(|&part| self.visual_border_rects[part]).reduce(|one, two| {
            let (x, y) = (one.x.min(two.x), one.y.min(two.y));
            VisualBorderRect { x, y, width: (one.x + one.width).max(two.x + two.width) - x, height: (one.y + one.height).max(two.y + two.height) - y, fixed: one.fixed }
        });
        self.visual_border_rects[node] = seen;
        if parts.iter().any(|&part| self.visual_unavailable.get(part) == Some(&true)) { self.visual_unavailable[node] = true; }
    }

    /// Keep what is known about the first nodes.
    pub(super) fn keep_nodes(&mut self, nodes: usize) {
        self.client_boxes.truncate(nodes);
        self.scroll_heights.truncate(nodes);
        self.scroll_widths.truncate(nodes);
        self.scroll_from_end.truncate(nodes);
        self.incomplete_grid_nodes.truncate(nodes);
        self.border_rects.truncate(nodes);
        self.inline_fragments.retain(|&node, _| node < nodes);
        self.visual_border_rects.truncate(nodes);
        self.visual_unavailable.truncate(nodes);
        self.transform_translations.truncate(nodes);
        self.offset_unavailable.truncate(nodes);
        self.offset_parents.truncate(nodes);
    }

    /// The least and the greatest scroll offset of a box. An offset is 0 at the
    /// start of the area, and negative to the left of it or above it.
    /// https://drafts.csswg.org/cssom-view/#dom-element-scroll
    pub(crate) fn scroll_range(&self, node: usize, horizontal: bool) -> Option<(i32, i32)> {
        let client = self.client_boxes.get(node).copied().flatten()?;
        let (extents, size) = if horizontal { (&self.scroll_widths, client.width) } else { (&self.scroll_heights, client.height) };
        let hidden = extents.get(node).copied().flatten()?.saturating_sub(size).max(0);
        let from_end = self.scroll_from_end.get(node).copied().unwrap_or_default()[usize::from(!horizontal)];
        Some(if from_end { (-hidden, 0) } else { (0, hidden) })
    }

    /// The same for the page, sideways, in a window of this width.
    pub(crate) fn viewport_scroll_range(&self, width: i32) -> (i32, i32) {
        Self::sideways_range(self.viewport_scroll_width, width, self.viewport_from_right)
    }

    /// The range of a page of a width in a window of another one.
    pub(crate) fn sideways_range(page: i32, window: i32, from_right: bool) -> (i32, i32) {
        let hidden = page.saturating_sub(window).max(0);
        if from_right { (-hidden, 0) } else { (0, hidden) }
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
        for (node, record) in self.boxes.others() {
            let second = BorderRect {
                x: record.x, y: record.y,
                width: record.width + record.padding[1] + record.padding[3] + record.border[1] + record.border[3], height: record.outer_height(),
                fixed: fixed_boxes.get(node).copied().unwrap_or(false),
            };
            self.geometry.join_rect(node, second, None);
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
        if self.doc.scripting_enabled {
            self.finish_table_rects(fixed_boxes);
            self.finish_button_rects();
        }
    }

    /// The border boxes of an inline element: one for each line that it
    /// reaches, and those of the blocks that interrupt it.
    pub(super) fn inline_fragments(&self, node: usize, span: Span, edges: [i32; 4], own: line_boxes::Own, rtl: bool) -> Vec<[i32; 4]> {
        // Lines that run down are read as if they were turned back.
        let reading = self.turns.reading(node);
        let level = |place: [i32; 4]| reading.map_or(place, |reading| reading.there.place(place, [0; 2]));
        let [top, right, bottom, left] = reading.map_or(edges, |reading| reading.sides.sides(&edges));
        let turned: Vec<Atom> = reading.map_or_else(Vec::new, |reading| self.atoms[span.start.atoms..span.end.atoms].iter()
            .map(|atom| atom.turned(reading.there, [0; 2])).collect());
        let read = |index: usize| if reading.is_some() { &turned[index - span.start.atoms] } else { &self.atoms[index] };
        // What an inline block or a formula holds stands before its own atom.
        let mut line_atoms = Vec::new();
        let mut covered = Vec::new();
        let mut next = span.end.atoms;
        while next > span.start.atoms {
            next -= 1;
            line_atoms.push(next);
            if let AtomKind::InlineBlock(inner) | AtomKind::Image { content: Some(inner), .. } = self.atoms[next].kind {
                covered.push(inner.start.boxes..inner.end.boxes);
                next = next.min(inner.start.atoms).max(span.start.atoms);
            }
        }
        line_atoms.reverse();
        covered.reverse();
        let mut covered = covered.into_iter().peekable();
        let mut blocks = Vec::new();
        for (index, item) in self.boxes.all().iter().enumerate().take(span.end.boxes).skip(span.start.boxes) {
            while covered.next_if(|range| range.end <= index).is_some() {}
            let inner = item.parent.is_some_and(|parent| parent.index() < span.end.boxes);
            if inner || item.kind == BoxKind::Place || covered.peek().is_some_and(|range| range.contains(&index)) { continue; }
            let Some(within) = item.node.and_then(|node| self.spans[node]) else { continue };
            let record = &item.record;
            blocks.push((within, level([record.x, record.y,
                record.width + record.padding[1] + record.padding[3] + record.border[1] + record.border[3], record.outer_height()])));
        }
        // Inline decoration and hit testing use these same final line
        // positions. Horizontal edges belong to the first and last line.
        let mut fragments = Vec::new();
        let mut blocks = blocks.into_iter().peekable();
        let mut line = None;
        // The fragments of the first and of the last line.
        let (mut first, mut last) = (None, None);
        let mut reordered: Vec<&Atom> = Vec::new();
        let sides = own.lines(line_atoms.iter().map(|&index| read(index)));
        for (at, &index) in line_atoms.iter().enumerate() {
            while let Some((_, bounds)) = blocks.next_if(|(within, _)| within.end.atoms <= index) {
                fragments.push(bounds);
                line = None;
            }
            if blocks.peek().is_some_and(|(within, _)| within.start.atoms <= index) { continue; }
            let atom = read(index);
            let beside = inline_edges::Beside { parents: &self.parents, inline: &self.inline_boxes, edges: &self.inner_edges };
        let area = |atom: &Atom| { let [over, under] = own.edges(atom, &sides); let [before, after] = beside.reach(node, atom); [atom.x - before, over - top, before + atom.width + after, top + (under - over) + bottom] };
            let bounds = area(atom);
            if atom.order.place.is_some() {
                // The parts on this line follow with its last box.
                reordered.push(atom);
                let more = line_atoms.get(at + 1).is_some_and(|&next| self.atoms[next].line == atom.line && blocks.peek().is_none_or(|(within, _)| within.start.atoms > next));
                if more { continue; }
                let start = fragments.len();
                fragments.extend(bidi_order::neighbors(reordered.drain(..)).iter().filter_map(|group| united(&group.iter()
                    .map(|&atom| area(atom)).collect::<Vec<_>>())));
                first.get_or_insert([start, fragments.len() - 1]);
                last = Some([start, fragments.len() - 1]);
                line = None;
            } else if line == Some(atom.line) {
                let fragment = fragments.last_mut().expect("the line has a fragment");
                *fragment = united(&[*fragment, bounds]).unwrap_or(*fragment);
            } else {
                line = Some(atom.line);
                first.get_or_insert([fragments.len(); 2]);
                last = Some([fragments.len(); 2]);
                fragments.push(bounds);
            }
        }
        fragments.extend(blocks.map(|(_, bounds)| bounds));
        let [left_side, right_side] = if rtl { [last, first] } else { [first, last] };
        if let Some([part, _]) = left_side { fragments[part][0] -= left; fragments[part][2] += left; }
        if let Some([_, part]) = right_side { fragments[part][2] += right; }
        if let Some(reading) = reading { for fragment in &mut fragments { *fragment = reading.back.place(*fragment, [0; 2]); } }
        fragments
    }

    /// A button paints its content as one label. Until the content has boxes of
    /// its own, each element in it has the area of that label.
    fn finish_button_rects(&mut self) {
        for control in &self.layout.controls {
            if !matches!(&self.doc.nodes[control.node].kind, NodeKind::Element { tag, .. } if tag == "button") { continue; }
            let (Some(rect), Some(client)) = (self.geometry.border_rects[control.node], self.geometry.client_boxes[control.node]) else { continue };
            let label = BorderRect {
                x: rect.x + client.left + client.padding[3],
                y: rect.y + client.top + client.padding[0],
                width: (client.width - client.padding[1] - client.padding[3]).max(0),
                height: (client.height - client.padding[0] - client.padding[2]).max(0),
                fixed: rect.fixed,
            };
            let mut inside = self.layout_children(control.node).to_vec();
            while let Some(node) = inside.pop() {
                if !matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) || self.styles[node].display == Display::None { continue; }
                self.geometry.border_rects[node].get_or_insert(label);
                inside.extend(self.layout_children(node));
            }
        }
    }

    /// Rows, row groups and columns stand where their cells stand.
    fn finish_table_rects(&mut self, fixed_boxes: &[bool]) {
        for table in self.boxes.all().iter().filter(|item| item.kind == BoxKind::Table) {
            let Some(root) = table.node.filter(|_| table.record.grid_complete()) else { continue };
            let fixed = fixed_boxes.get(root).copied().unwrap_or(false);
            let rows: Vec<_> = table.children.iter().map(|&id| self.boxes.at(id)).filter(|item| item.kind == BoxKind::TableRow).collect();
            let place = |[x, y, width, height]: [i32; 4]| BorderRect { x, y, width, height, fixed };
            let mut groups: BTreeMap<usize, [i32; 4]> = BTreeMap::new();
            let mut columns: Vec<(i32, i32)> = Vec::new();
            let mut all: Option<[i32; 4]> = None;
            for row in &rows {
                let bounds = [row.record.x, row.record.y, row.record.width, row.record.height];
                if let Some(node) = row.node { self.geometry.border_rects[node] = Some(place(bounds)); }
                all = Some(all.map_or(bounds, |all| united(&[all, bounds]).unwrap_or(all)));
                let cells = row.children.iter().map(|&id| self.boxes.at(id)).filter(|item| item.kind == BoxKind::TableCell);
                for (column, cell) in cells.enumerate().skip(columns.len()) {
                    debug_assert_eq!(column, columns.len());
                    let edges = cell.record.padding[1] + cell.record.padding[3] + cell.record.border[1] + cell.record.border[3];
                    columns.push((cell.record.x, cell.record.width + edges));
                }
                let mut parent = row.node.or_else(|| row.children.first().and_then(|&id| self.boxes.at(id).node)).and_then(|node| self.parents[node]);
                for _ in 0..self.parents.len() {
                    let Some(group) = parent.filter(|&node| node != root) else { break };
                    if self.styles[group].display == Display::TableRowGroup {
                        groups.entry(group).and_modify(|known| *known = united(&[*known, bounds]).unwrap_or(*known)).or_insert(bounds);
                    }
                    parent = self.parents[group];
                }
            }
            for (group, bounds) in groups { self.geometry.border_rects[group] = Some(place(bounds)); }
            let [left, top, width, height] = all.unwrap_or([table.record.x + table.record.border[3] + table.record.padding[3],
                table.record.y + table.record.border[0] + table.record.padding[0], 0, 0]);
            // A column without cells is at the end of the table.
            let end = columns.last().map_or(left + width, |&(x, width)| x + width);
            let mut column = 0;
            let mut parts: Vec<_> = self.layout_children(root).iter().rev().map(|&node| (node, false)).collect();
            while let Some((node, inner)) = parts.pop() {
                let NodeKind::Element { tag, .. } = &self.doc.nodes[node].kind else { continue };
                if self.styles[node].display == Display::None { continue; }
                if matches!(self.styles[node].display, Display::TableRowGroup | Display::TableRow) {
                    // Without cells there is nothing to see of it.
                    if self.geometry.border_rects[node].is_none() { self.geometry.border_rects[node] = Some(place([left, top, 0, 0])); }
                    if self.styles[node].display == Display::TableRowGroup {
                        parts.extend(self.layout_children(node).iter().rev().map(|&node| (node, true)));
                    }
                    continue;
                }
                if inner && tag != "col" || !matches!(tag.as_str(), "col" | "colgroup") { continue; }
                let inside: Vec<_> = if tag == "col" { Vec::new() } else {
                    self.layout_children(node).iter().copied()
                        .filter(|&child| matches!(&self.doc.nodes[child].kind, NodeKind::Element { tag, .. } if tag == "col")).collect()
                };
                let span = |node: usize| self.doc.attr(node, "span").and_then(|text| text.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 1000);
                let mut covers = |node: usize, count: usize| {
                    let known = columns.get(column..).unwrap_or(&[]);
                    let (x, stop) = known.first().map_or((end, end), |&(x, _)| {
                        let &(last, width) = &known[count.min(known.len()) - 1];
                        (x, last + width)
                    });
                    self.geometry.border_rects[node] = Some(place([x, top, stop - x, height]));
                };
                if inside.is_empty() {
                    covers(node, span(node));
                    column += span(node);
                    continue;
                }
                covers(node, inside.iter().map(|&child| span(child)).sum());
                parts.extend(inside.into_iter().rev().map(|node| (node, true)));
            }
        }
    }

    pub(super) fn measure_text_inline_rects(
        &mut self, mut budget: Option<&mut css::CssBudget<'_>>,
    ) -> Result<HashMap<usize, BorderRect>, String> {
        // Only scripts ask for the boxes of inline elements.
        let asked = if self.doc.scripting_enabled { &self.text_inline_boxes[..] } else { &[] };
        let count = asked.len();
        if let Some(meter) = budget.as_deref_mut() {
            meter.work(count)?;
            meter.copies(count.saturating_mul(
                std::mem::size_of::<TextInlineBox>() + std::mem::size_of::<(usize, BorderRect)>() * 2,
            ))?;
        }
        let mut rects = HashMap::new();
        rects.try_reserve(count).map_err(|_| "Could not reserve inline client rectangles.")?;
        for &TextInlineBox { node, edges, own } in asked {
            if self.geometry.incomplete_grid_nodes.get(node) == Some(&true) { continue; }
            let Some(span) = self.spans[node] else { continue; };
            if span.start.atoms == span.end.atoms { continue; }
            if let Some(meter) = budget.as_deref_mut() {
                meter.work(span.end.atoms - span.start.atoms + span.end.boxes - span.start.boxes)?;
            }
            let fragments = self.inline_fragments(node, span, edges, own, self.begins_right(node));
            let Some([x, y, width, height]) = united(&fragments) else { continue };
            rects.insert(node, BorderRect { x, y, width, height, fixed: self.layout.fixed_hits[span.start.atoms] });
            if fragments.len() > 1 {
                if let Some(meter) = budget.as_deref_mut() { meter.copies(size_of_val(&fragments[..]))?; }
                self.geometry.inline_fragments.insert(node, fragments.into_iter()
                    .map(|[left, top, width, height]| [left - x, top - y, width, height]).collect());
            }
        }
        let places = self.boxes.all().iter().filter(|item| item.kind == BoxKind::Place);
        for (node, record) in places.filter_map(|item| Some((item.node?, &item.record))) {
            if self.geometry.incomplete_grid_nodes.get(node) == Some(&true) { continue; }
            if let Some(meter) = budget.as_deref_mut() { meter.work(self.room.steps())?; }
            let fixed = self.viewport_fixed(node);
            rects.entry(node).or_insert(BorderRect { x: record.x, y: record.y, width: record.width, height: record.height, fixed });
        }
        Ok(rects)
    }


    pub(super) fn finish_client_boxes(&mut self) {
        // Read the final sizes, after flex stretching and positioned layout.
        for item in self.boxes.all() {
            let (Some(node), record) = (item.node, &item.record) else { continue };
            if !record.grid_complete() || item.kind == BoxKind::Place { continue; }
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
        let hidden = depth::from_ancestors(self.parents.len(), |node| self.parents[node], |node, parent: Option<(usize, bool)>| {
            self.styles[node].display.boxless()
                || parent.is_some_and(|(parent, hidden)| hidden
                    || self.styles[parent].skip_contents
                    || self.closed_details.contains_key(&parent) && self.layout_children(parent).first().copied() != Some(node)
                    || forms::kind(self.doc, parent) == Some(Kind::Select))
                || forms::kind(self.doc, node) == Some(Kind::Hidden)
        });
        let own = self.start.map_or(0..self.doc.nodes.len(), |start| 0..start.inside().len());
        for node in own.map(|at| self.start.map_or(at, |start| start.inside()[at])) {
            if self.geometry.client_boxes[node].is_none() && hidden[node] { self.geometry.offset_unavailable[node] = false; }
        }
    }
}
