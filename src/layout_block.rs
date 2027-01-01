//! Block boxes in four phases: measure the outer box, open it, lay out its
//! content and close it. Only the short driver stays on the stack while the
//! children are laid out, so nesting costs little stack at every level.
use super::*;

/// Used outer geometry before the content height is known.
struct BlockGeometry {
    margin: [i32; 4],
    padding: [i32; 4],
    border: [i32; 4],
    width: i32,
    outer_width: i32,
    x: i32,
    y: i32,
    /// The margins of the children stay inside, as in a box of its own flow.
    own: bool,
    /// Nothing separates the upper margin from that of the first child.
    open: bool,
    /// It stands below floats that it clears.
    cleared: bool,
}

/// Drawing and the interrupted parent flow of a box whose children are
/// being laid out.
struct OpenBlock {
    vertical: i32,
    reference: Option<i32>,
    specified_height: Option<i32>,
    drawing: Drawing,
    marker: std::ops::Range<usize>,
    list: bool,
    atom_start: usize,
    first_box: usize,
    first_line_completion: usize,
    previous: Flow,
}

impl Engine<'_> {
    pub(super) fn block(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) {
        if self.turns.holds(index) {
            self.turned_block(index, style, link, depth);
        } else {
            let (geometry, beside) = self.measure_block(index, style, depth);
            self.block_at(index, style, link, depth, geometry);
            if let Some(beside) = beside { self.block_beside(index, style, link, depth, beside); }
        }
        if self.flow.fresh { self.settle(); }
        // Following anonymous inline content is not the first child line.
        self.flow.indent_first = false;
        self.flow.x = self.flow.line_start();
        self.flow.space_pending = false;
        self.separate("\n");
    }

    /// Find the place of a block with a flow of its own whose content is laid
    /// out already, at 0. The style has numbers for the width and the edges.
    #[inline(never)]
    pub(super) fn place_block(&mut self, index: usize, style: &Style, span: Span, height: i32, depth: usize) {
        let available = (self.flow.right - self.flow.left).max(1);
        let margin = self.edges(style.margin.clone(), available, style, true);
        let cleared = self.block_clearance(index, style.clear, margin[0]);
        if !cleared { self.flow.strut = self.flow.strut.with(margin[0]); }
        self.settle();
        let edges = if self.has_floats() {
            let padding = self.edges(style.padding.clone(), available, style, false);
            let border = self.border(style, available);
            let width = self.dimension(style.width.clone(), None, style, 0).unwrap_or(0);
            self.beside(margin, width + padding[1] + padding[3] + border[1] + border[3], height)
        } else { [self.flow.left, self.flow.right] };
        let BlockGeometry { margin, x, y, .. } = self.block_geometry(index, style, depth, edges, cleared);
        self.move_span(span, x, y);
        self.used_margins.insert(index, margin);
        self.flow.y = y.saturating_add(height).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.flow.strut = margins::Strut::default().with(margin[2]);
    }

    /// Lay the block out again while floats leave it less room for its height.
    #[inline(never)]
    fn block_beside(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize, mut beside: Box<float::Beside>) {
        let mut tall = 1;
        while self.try_again(index, &mut beside, &mut tall) {
            let geometry = self.block_geometry(index, style, depth, beside.edges, beside.cleared);
            self.block_at(index, style, link, depth, geometry);
        }
    }

    /// Lay out the block at its place.
    fn block_at(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize, mut geometry: BlockGeometry) {
        let BlockGeometry { x, outer_width, width, .. } = geometry;
        // Top captions precede the decorated grid in the table wrapper.
        if style.display.table() {
            geometry.y = self.table_captions(index, style, link, depth, x, geometry.y, outer_width, false);
        }
        let open = self.open_block(index, style, link, &geometry);
        let formatting = self.block_content(index, style, link, depth, width, &open);
        self.close_block(index, style, depth, geometry, open, formatting);
        // Bottom captions extend wrapper flow, never the grid border/scroll box.
        if style.display.table() {
            self.flow.y = self.table_captions(index, style, link, depth, x, self.flow.y, outer_width, true);
        }
    }

    #[inline(never)]
    fn measure_block(&mut self, index: usize, style: &Style, depth: usize) -> (BlockGeometry, Option<Box<float::Beside>>) {
        self.finish_line(false, 0);
        self.separate("\n");
        let available = (self.flow.right - self.flow.left).max(1);
        let margin = self.edges(style.margin.clone(), available, style, true);
        let padding = self.edges(style.padding.clone(), available, style, false);
        let border = self.border(style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let own = self.own_flow(index, style);
        let open = !own && padding[0] == 0 && border[0] == 0;
        let cleared = self.block_clearance(index, style.clear, margin[0]);
        if !cleared { self.flow.strut = self.flow.strut.with(margin[0]); }
        if !open { self.settle(); }
        let (edges, mut beside) = if own && self.has_floats() {
            let needed = self.dimension(style.width.clone(), Some(available), style, horizontal)
                .map(|width| self.constrained(width, style.min_width.clone(), style.max_width.clone(), Some(available), style, horizontal).saturating_add(horizontal))
                .unwrap_or_else(|| self.intrinsic(index, depth).minimum);
            self.stand_beside(margin, needed)
        } else { ([self.flow.left, self.flow.right], None) };
        if let Some(beside) = &mut beside { beside.cleared = cleared; }
        (self.block_geometry(index, style, depth, edges, cleared), beside)
    }

    /// The sizes and the place of a block between these edges.
    #[inline(never)]
    fn block_geometry(&mut self, index: usize, style: &Style, depth: usize, edges: [i32; 2], cleared: bool) -> BlockGeometry {
        let available = (self.flow.right - self.flow.left).max(1);
        let mut margin = self.edges(style.margin.clone(), available, style, true);
        let padding = self.edges(style.padding.clone(), available, style, false);
        let border = self.border(style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let own = self.own_flow(index, style);
        let open = !own && padding[0] == 0 && border[0] == 0;
        let room = (edges[1] - edges[0]).max(1);
        // Cells are already admitted at their column minima. Keep the outer
        // table and its clip wide enough to contain those same columns.
        let table_minimum = if style.display.table() {
            let rows = self.table_rows(index);
            let columns = self.table_columns(&rows, depth);
            if columns.is_empty() {
                0
            } else {
                let spacing = self.length(style.border_spacing[0].clone(), 0, style)
                    .unwrap_or(0).max(0);
                let gaps = spacing.saturating_mul(
                    columns.len().saturating_add(1).min(129) as i32);
                columns.iter().fold(0i32, |width, column| {
                    width.saturating_add(column.0)
                }).saturating_add(gaps).min(MAX_WIDTH)
            }
        } else {
            0
        };
        let caption_minimum = if style.display.table() {
            self.table_caption_minimum(index, depth)
        } else { 0 };
        let width = self
            .dimension(style.width.clone(), Some(available), style, horizontal)
            .unwrap_or_else(|| {
                if style.display.table() {
                    let intrinsic = self.intrinsic(index, depth);
                    room
                        .max((intrinsic.minimum - horizontal).max(0))
                        .min((intrinsic.preferred - horizontal).max(0))
                } else {
                    room.saturating_sub(margin[1] + margin[3] + horizontal)
                }
            })
            .clamp(0, MAX_WIDTH);
        let width = self
            .constrained(
                width,
                style.min_width.clone(),
                style.max_width.clone(),
                Some(available),
                style,
                horizontal,
            )
            .max(table_minimum)
            // Caption contributions include their own edges and margins.
            // The grid border edge is the wrapper width: subtract grid edges
            // here because block sizing adds them once to its content width.
            .max(caption_minimum.saturating_sub(horizontal).max(0))
            .min(MAX_WIDTH);
        let free = room - width - horizontal - margin[1] - margin[3];
        let spare = free.max(0);
        // In a container from right to left the left margin takes up the rest.
        // https://www.w3.org/TR/CSS22/visudet.html#blockwidth
        let mut aside = if self.flow.rtl { free.min(0) } else { 0 };
        match (
            style.margin[3] == Length::Auto,
            style.margin[1] == Length::Auto,
        ) {
            (true, true) => {
                margin[3] = spare / 2;
                margin[1] = spare - margin[3];
            }
            (true, false) => margin[3] = spare,
            (false, true) => margin[1] = spare,
            _ if self.doc.attr(index, "align").is_none() => {
                // HTML's legacy center/align behavior also aligns fixed-width
                // descendants. CSS text-align alone never centers block boxes.
                match style.legacy_align {
                    Some(Align::Center) => margin[3] += spare / 2,
                    Some(Align::Right) => margin[3] += spare,
                    None if self.flow.rtl => aside = free,
                    _ => {}
                }
            }
            _ => {}
        }
        let x = (edges[0] + margin[3]).saturating_add(aside).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        let y = self.here();
        let outer_width = (width + horizontal).max(0);
        BlockGeometry { margin, padding, border, width, outer_width, x, y, own, open, cleared }
    }

    /// Settle the drawing below the content and start the inner flow.
    #[inline(never)]
    fn open_block(&mut self, index: usize, style: &Style, link: Option<usize>, geometry: &BlockGeometry) -> OpenBlock {
        let BlockGeometry { padding, border, width, x, y, .. } = *geometry;
        let top = y + border[0] + padding[0];
        let left = x + border[3] + padding[3];
        let drawing = self.block_drawing(index, style, link, padding, border);
        let tag = match &self.doc.nodes[index].kind {
            NodeKind::Element { tag, .. } => {
                tag.clone()
            }
            _ => String::new(),
        };
        let minimum_line_height = self.root_strut(style);
        let indent = self.length(style.text_indent.length.clone(),width,style).unwrap_or(0);
        let previous = std::mem::replace(
            &mut self.flow,
            Flow::new(
                left,
                left + width.max(1),
                top,
                style.align,
                style.white_space,
                minimum_line_height,
            ).with_indent(indent,style.text_indent.hanging,style.text_indent.each_line).with_direction_of(style),
        );
        self.flow.fresh = false;
        if geometry.open {
            self.flow.y = previous.y;
            self.flow.strut = previous.strut;
            self.flow.top = None;
            self.flow.floor = previous.floor;
        }
        self.flow.floats = if geometry.own { self.floats.len() } else { previous.floats };
        self.flow.waiting = if previous.top.is_none() { previous.waiting } else { self.waiting.len() };
        if let Some(id) = self.anchor_label(index) { self.anchor(index, id, y); }
        let list = matches!(tag.as_str(), "ul" | "ol");
        if list {
            let start = self
                .doc
                .attr(index, "start")
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(1)
                .clamp(-1_000_000, 1_000_000);
            self.lists.push(start);
        }
        let marker = if style.list_item() {
            let count = if let Some(counter) = self.lists.last_mut() {
                if let Some(value) = self
                    .doc
                    .attr(index, "value")
                    .filter(|_| tag == "li")
                    .and_then(|value| value.parse::<i32>().ok())
                {
                    *counter = value.clamp(-1_000_000, 1_000_000);
                }
                let value = *counter;
                *counter = counter.saturating_add(1);
                value
            } else {
                1
            };
            let text = counter_style::marker(style.list_style, count);
            text.map(|text| self.marker_runs(text, [left, left + width.max(1)], top, style))
        } else {
            None
        }.unwrap_or_default();
        if !marker.is_empty() {
            self.wait(margins::Waiting::Marker(marker.clone()));
            self.separate(" ");
        }
        let atom_start = self.atoms.len();
        // An earlier descendant flow must keep its first-baseline priority.
        let first_line_completion = self.line_completions;
        let vertical = border[0] + padding[0] + padding[2] + border[2];
        // The actual HTML document element uses the initial containing block.
        // An auto-height root still leaves its descendants' basis unresolved.
        let reference = if self.parents[index] == Some(0)
            && self.doc.nodes[index].namespace == crate::html::Namespace::Html
            && matches!(&self.doc.nodes[index].kind, NodeKind::Element { tag, .. } if tag == "html")
            && matches!(&self.doc.nodes[0].kind, NodeKind::Element { tag, .. } if tag == "#document")
        {
            Some(if self.turns.mode(index).vertical() { self.viewport.width } else { self.viewport.height })
        } else {
            previous.definite_height
        };
        let specified_height = self.dimension(style.height.clone(), reference, style, vertical)
            .map(|height| self.constrained(height, style.min_height.clone(), style.max_height.clone(),
                reference, style, vertical));
        self.flow.definite_height = specified_height;
        OpenBlock { vertical, reference, specified_height, drawing,
            marker, list, atom_start, first_box: self.boxes.len(), first_line_completion, previous }
    }

    #[inline(never)]
    fn block_content(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize, width: i32, open: &OpenBlock) -> Option<FormattingContext> {
        let OpenBlock { specified_height, reference, vertical, .. } = *open;
        if style.skip_contents {
            None
        } else if style.display.flex_container() {
            // The limits of a height that follow the content come after it.
            let specified_height = specified_height.filter(|_| !sizing_keywords::content_limits(style));
            let limits = [0, MAX_HEIGHT].map(|height| self.constrained(
                height, style.min_height.clone(), style.max_height.clone(), reference, style, vertical));
            Some(FormattingContext::Flex(self.flex(index, style, link, depth, width, specified_height, limits)))
        } else if style.display.grid() {
            let specified_height = specified_height.filter(|_| !sizing_keywords::content_limits(style));
            let group = self.grid(index, style, link, depth, width, specified_height);
            self.grid_budget.incomplete |= !group.complete;
            Some(FormattingContext::Grid(group))
        } else if style.display.table() {
            Some(FormattingContext::Table(self.table(index, style, link, depth, width)))
        } else {
            self.block_children(index, style, link, depth, width);
            None
        }
    }

    /// The children of a block, one after the other.
    #[inline(never)]
    fn block_children(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize, width: i32) {
        // An empty generated block can still establish intrinsic height
        // through percentage padding. Its percentage basis is the host's
        // content width, as for an ordinary in-flow block child.
        if let Some(padding_top)=style.before_block_padding_top.clone() {
            let generated_height=self.length(padding_top,width,style).unwrap_or(0).max(0);
            if generated_height>0 {self.settle();}
            self.flow.y=self.flow.y.saturating_add(generated_height).min(MAX_HEIGHT);
        }
        for &child in self.layout_children(index) {
            self.walk(child, link, depth + 1);
            if self.finished() {
                break;
            }
        }
        if style.after_clear != css::FloatSide::None { self.clear_end(style.after_clear); }
    }

    /// Give the box its final height and return to the parent flow, which goes
    /// on below the box.
    #[inline(never)]
    fn close_block(&mut self, index: usize, style: &Style, depth: usize, geometry: BlockGeometry, open: OpenBlock, formatting: Option<FormattingContext>) {
        let BlockGeometry { margin, padding, border, width, x, y, own, cleared, .. } = geometry;
        let OpenBlock { vertical, reference, specified_height, drawing,
            marker, list, atom_start, first_box, first_line_completion, previous } = open;
        self.finish_line(false, 0);
        // The lower margin meets that of the last child when neither the edges
        // nor a height of the box stand between them.
        let plain = !own && padding[2] == 0 && border[2] == 0
            && self.dimension(style.min_height.clone(), reference, style, vertical).unwrap_or(0) == 0;
        let shared = plain && specified_height.is_none() && !self.flow.cleared;
        // Without anything inside, the upper and the lower margin meet too.
        let through = self.flow.top.is_none() && plain && specified_height.unwrap_or(0) == 0;
        if !through && (!shared || self.flow.top.is_none()) { self.settle(); }
        let y = if through { self.here() } else { self.flow.top.map_or(y, |top| top - border[0] - padding[0]) };
        let top = if through { self.flow.y } else { y + border[0] + padding[0] };
        // It belongs to the line beside a large letter and not to the letter.
        if let Some(first) = self.atoms[atom_start..].iter().find(|atom| atom.context.is_none_or(|context| !self.initials.holds(context))) {
            for run in marker { self.leaves.runs[run].y = first.y; }
        }
        if list {
            self.lists.pop();
        }
        // A box with a flow of its own holds its floats.
        // https://www.w3.org/TR/2011/REC-CSS2-20110607/visudet.html#root-height
        let end = if own { self.flow.y.max(self.end_floats()) } else { self.flow.y };
        let natural_height = (end - top).max(0);
        let content_height = self.constrained_height(
            specified_height.unwrap_or(natural_height), natural_height, style, reference, vertical);
        let outer_height =
            (border[0] + padding[0] + content_height + padding[2] + border[2]).clamp(0, MAX_HEIGHT);
        self.boxes.push(BoxKind::of(style.display), Some(index), first_box, BoxRecord {
            x,
            y,
            width,
            height: content_height,
            natural_height,
            definite_height: specified_height.is_some(),
            first_empty_baseline: self.flow.first_empty_line.filter(|(line,_)|*line==first_line_completion.saturating_add(1)).map(|(_,baseline)|baseline-y),
            last_empty_baseline: self.flow.last_empty_line.filter(|(line,_)|*line==self.line_completions).map(|(_,baseline)|baseline-y),
            padding,
            border,
            formatting,
        }, drawing);
        self.used_margins.insert(index,margin);
        // A min/max-height constraint can establish a different final flex size.
        if style.display.holds_items() && content_height != natural_height {
            self.resize_box(index, content_height, depth);
        }
        // Ordinary block descendants contribute their real in-flow baselines.
        let first_empty_line = (style.display==Display::Block && !style.overflow.y.scrollable())
            .then_some(self.flow.first_empty_line).flatten()
            .filter(|(line,_)|*line==first_line_completion.saturating_add(1));
        let last_empty_line = (style.display==Display::Block && !style.overflow.y.scrollable())
            .then_some(self.flow.last_empty_line).flatten()
            .filter(|(line,_)|*line==self.line_completions);
        let mut inner = std::mem::replace(&mut self.flow, previous);
        if through {
            if cleared {
                // Margins before the clearance do not meet those after it.
                inner.strut = margins::Strut::default().with(margin[0]);
                (self.flow.y, self.flow.floor) = (y.saturating_sub(inner.strut.sum()), i32::MIN);
            }
            if self.flow.top.is_some() { self.place_waiting(inner.waiting, y); }
            else if let Some(id) = self.boxes.principal(index) { self.wait(margins::Waiting::Box(id)); }
        } else {
            self.flow.floor = i32::MIN;
            self.flow.top.get_or_insert(y);
            self.flow.y = y.saturating_add(outer_height).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        }
        self.flow.strut = if through || shared { inner.strut } else { margins::Strut::default() }.with(margin[2]);
        self.flow.cleared = through && (cleared || inner.cleared || self.flow.cleared);
        if self.flow.first_empty_line.is_none() { self.flow.first_empty_line=first_empty_line; }
        if let Some(line)=last_empty_line { self.flow.last_empty_line=Some(line); }
    }

    pub(super) fn resize_box(&mut self, node: usize, height: i32, depth: usize) {
        let Some(id) = self.boxes.detach(node) else {
            return;
        };
        if self.turns.holds(node) && self.styles[node].display != Display::TableCell {
            let natural = self.boxes.record_mut(id).natural_height;
            self.turns.stretch(node, natural, height.clamp(0, MAX_HEIGHT));
        }
        // The context lays out the box's content, so it is out of the tree
        // meanwhile.
        let record = self.boxes.record_mut(id);
        let mut formatting = record.formatting.take();
        record.height = height.clamp(0, MAX_HEIGHT);
        let BoxRecord { x: left, y: top, width: content_width, height: content_height, padding, border, .. } = *record;
        if self.too_deep(depth + 1) {
            self.reached(LayoutLimit::Depth, node);
        } else {
            if let Some(formatting) = &mut formatting {
                match formatting {
                    FormattingContext::Flex(group) => {
                        let (left, top) = (left + border[3] + padding[3], top + border[0] + padding[0]);
                        // Grid rows are sized after their items were laid out, and
                        // nothing repeats those items.
                        let outer = self.columns_final;
                        self.columns_final |= self.parents[node]
                            .is_some_and(|parent| self.styles[parent].display.grid());
                        // Columns that need other item widths would overlap when
                        // the items cannot be repeated; keep the measured lines.
                        let measured = (self.columns_final && group.wraps_columns && !group.lines_kept)
                            .then(|| (group.lines.clone(), std::mem::take(&mut self.flex_stale)));
                        self.position_flex(group, left, top, content_width, Some(content_height), depth + 1);
                        if let Some((lines, stale)) = measured {
                            if self.flex_stale && group.lines != lines && group.lines.len() >= lines.len() {
                                #[cfg(test)]
                                flex_column_wrap_tests::probe::repeat_denied();
                                (group.lines, group.lines_kept) = (lines, true);
                                self.position_flex(group, left, top, content_width, Some(content_height), depth + 1);
                            }
                            self.flex_stale = stale;
                        }
                        self.columns_final = outer;
                    }
                    FormattingContext::Grid(group) => {
                        self.position_grid(group, node, Some(content_height), depth + 1);
                        self.grid_budget.incomplete |= !group.complete;
                    }
                    FormattingContext::Table(_) => {}
                }
            }
        }
        self.boxes.record_mut(id).formatting = formatting;
        self.boxes.attach(node, id);
    }
}
