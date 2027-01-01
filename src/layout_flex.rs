//! Flex containers: item sizes, lines, placement, baselines and the second pass
//! of wrapping columns.
use super::*;

impl Engine<'_> {
    /// Intrinsic widths are cached once per node. This is a bounded approximation
    /// to CSS min/max-content using the renderer's fonts and supported boxes.
    /// The block style that carries an item's assigned sizes into its layout.
    #[inline(never)]
    pub(super) fn flex_item_style(&self, old: &Style, item: &FlexItem, width: i32, height: Option<i32>, assigned: Option<i32>) -> std::sync::Arc<Style> {
        let mut used = old.clone();
        used.margin = [const { Length::Px(0.0) }; 4];
        used.width = Length::Px(item.width as f32 / self.zoom);
        used.min_width = Length::Px(0.0);
        used.max_width = None;
        used.border_box = false;
        used.padding = self
            .edges(old.padding.clone(), width, old, false)
            .map(|n| Length::Px(n as f32 / self.zoom));
        used.border_width = self
            .border(old, width)
            .map(|n| Length::Px(n as f32 / self.zoom));
        // The assigned content width must not change the original height's box model.
        if let Some(h) =
            self.dimension(item.style.height.clone(), height, &item.style, item.edges[1])
        {
            used.height = Length::Px(h as f32 / self.zoom);
        }
        (_, used.min_height, used.max_height) = self.used_heights(old, height, item.edges[1]);
        if let Some(h) = assigned {
            used.height = Length::Px(h as f32 / self.zoom);
            used.min_height = Length::Auto;
            used.max_height = None;
        }
        used.display = used.display.blockified();
        std::sync::Arc::new(used)
    }

    /// The nodes that can hold output of `roots`, and the cost of laying them
    /// out again: every node and byte of text that another pass would read.
    /// `None` when the page's remaining budget cannot pay for it.
    pub(super) fn relayout_nodes(&self, roots: Vec<usize>) -> Option<(Vec<usize>, usize)> {
        let limit = self.flex_relayout;
        let (mut nodes, mut next) = (roots, 0);
        let mut cost = nodes.len();
        while let Some(&node) = nodes.get(next) {
            next += 1;
            let node_data = &self.doc.nodes[node];
            let bytes = match &node_data.kind {
                NodeKind::Text(text) | NodeKind::Cdata(text) => text.len(),
                NodeKind::Element { attrs, .. } => attrs.iter().map(|attr| attr.value.render_projection().len()).sum(),
                _ => 0,
            };
            cost += bytes / RELAYOUT_BYTES_PER_UNIT;
            // Hidden subtrees are skipped by layout and never hold output.
            let children: &[usize] = if self.styles[node].display == Display::None { &[] } else { &node_data.children };
            cost += children.len();
            if cost > limit {
                return None;
            }
            nodes.extend(children.iter().copied().filter(|&child| child < self.doc.nodes.len()));
        }
        (cost <= limit).then_some((nodes, cost))
    }

    /// Discard everything laid out since `checkpoint`. Every record that can
    /// index the released storage is released with it: those of `nodes`, which
    /// own all of that output, and of the container's own items. Whatever stops
    /// a later pass early then finds no output instead of stale output. Work,
    /// grid and interruption budgets stay spent.
    pub(super) fn rewind(&mut self, checkpoint: &Checkpoint, nodes: &[usize], items: &mut [FlexItem]) {
        let mark = checkpoint.mark;
        self.leaves.truncate(mark.leaves, checkpoint.links);
        self.drawn = mark.items;
        self.atoms.truncate(mark.atoms);
        self.boxes.truncate(mark.boxes);
        self.pending.truncate(mark.pending);
        self.decorations.truncate(mark.decorations);
        self.relatives.truncate(checkpoint.relatives);
        self.text_inline_boxes.truncate(checkpoint.inline_texts);
        self.inner_edges.truncate(checkpoint.inner_edges);
        self.line_number = checkpoint.line_number;
        self.line_completions = checkpoint.line_completions;
        self.visits = checkpoint.visits;
        self.pending_separator = checkpoint.separator;
        self.last_inline_unforced = checkpoint.inline_unforced;
        self.lists.clone_from(&checkpoint.lists);
        for item in items {
            (item.x, item.y, item.span) = (0, 0, None);
        }
        for &node in nodes {
            debug_assert!(self.boxes.get(node).is_none());
            self.spans[node] = None;
            self.inline_boxes[node] = false;
            self.used_margins.remove(&node);
        }
    }

    // Flex line admission and length distribution use fractional main sizes.
    // Round only when the line's cumulative sizes become physical rectangles;
    // rounding each 50% item early makes two halves overflow an odd-sized row.
    pub(super) fn flex_dimension(&self, length: Length, reference: Option<i32>, style: &Style, edges: i32) -> Option<f64> {
        let physical=if let Length::Calc(value)=length{
            let reference=if length.has_percentage(){reference? as f32/self.zoom}else{0.0};
            Some(value.resolve(reference,style.font_size,style.root_font_size)?*f64::from(self.zoom))
        }else if let Length::Math(value)=&length{
            let reference=if value.has_percentage(){reference? as f32/self.zoom}else{0.0};
            Some(value.resolve(reference,style.font_size,style.root_font_size)?*f64::from(self.zoom))
        }else if let Length::Percent(percent)=length {
            // Avoid a lossy CSS/physical round trip: two exact halves must not
            // exceed their reference because of division by fractional zoom.
            let css_limit=100_000.0*f64::from(self.zoom);
            Some((f64::from(reference?)*f64::from(percent)/100.0).clamp(-css_limit,css_limit))
        } else {
            length.resolve(0.0,style.font_size,style.root_font_size)
                .map(|value| f64::from(value)*f64::from(self.zoom))
        };
        physical.map(|value| {
            (value.clamp(-100_000.0,100_000.0)-if style.border_box {f64::from(edges)}else{0.0}).max(0.0)
        })
    }

    pub(super) fn flex_main_limits(&self,style:&Style,edges:i32,natural:i32,automatic_min:i32,row:bool,reference:Option<i32>)->(f64,f64,f64){
        let specified = self.flex_dimension(
            if row { style.width.clone() } else { style.height.clone() },
            reference,
            style,
            edges,
        );
        // The smallest height of the content is all of it.
        let content = f64::from(if row { natural } else { automatic_min });
        let base = if style.flex_basis.keyword().is_some() { content } else {
            self.flex_dimension(style.flex_basis.clone(), reference, style, edges)
                .or(specified)
                .unwrap_or(f64::from(natural))
        };
        let by_content = f64::from(automatic_min);
        // Scrollable computed overflow removes the content-based automatic
        // minimum, even before the item has overflowed at its final size.
        let overflow = if row { style.overflow.x } else { style.overflow.y };
        let automatic_min = if overflow.scrollable() { 0 } else { automatic_min };
        let automatic_min = specified.map_or(f64::from(automatic_min), |n| f64::from(automatic_min).min(n));
        let maximum = (if row {
            style.max_width.clone()
        } else {
            style.max_height.clone()
        })
        .and_then(|v| if !row && v.by_content() { Some(by_content) } else { self.flex_dimension(v, reference, style, edges) });
        let automatic_min = maximum.map_or(automatic_min, |n| automatic_min.min(n));
        let least = if row { &style.min_width } else { &style.min_height };
        let minimum = if least.by_content() { by_content } else {
            self.flex_dimension(least.clone(), reference, style, edges).unwrap_or(automatic_min)
        };
        let maximum = maximum.unwrap_or(f64::from(if row { MAX_WIDTH } else { MAX_HEIGHT }))
            .max(minimum);
        (base,minimum,maximum)
    }

    pub(super) fn flex_parameters(&self,item:&mut FlexItem,row:bool,reference:Option<i32>){
        let edges=item.edges[usize::from(!row)];
        let natural=(if row {item.intrinsic.preferred}else{item.natural_height}-edges).max(0);
        let automatic_min=(if row {item.intrinsic.minimum}else{item.minimum_height}-edges).max(0);
        let(base,minimum,maximum)=self.flex_main_limits(&item.style,edges,natural,automatic_min,row,reference);
        item.base=base;item.minimum=minimum;item.maximum=maximum;item.main=base.clamp(minimum,maximum);
    }

    /// Resolve flex lengths with the specification's freezing/violation loop.
    /// Each iteration freezes an item; a shared work budget also bounds hostile
    /// collections of nested containers and min/max constraints.
    pub(super) fn flex_sizes(&mut self, items: &mut [FlexItem], available: i32, gap: i32, row: bool) {
        if items.is_empty() {
            return;
        }
        let edges = |item: &FlexItem| {
            f64::from(if row {
                item.edges[0] + item.margin[1] + item.margin[3]
            } else {
                item.edges[1] + item.margin[0] + item.margin[2]
            })
        };
        let room = f64::from(available)
            - f64::from(gap) * (items.len() - 1) as f64
            - items.iter().map(edges).sum::<f64>();
        let grow = items.iter().map(|item| item.main).sum::<f64>() < room;
        let mut frozen: Vec<bool> = items
            .iter()
            .map(|item| {
                let factor = if grow {
                    item.style.flex_grow
                } else {
                    item.style.flex_shrink
                };
                factor == 0.0 || (grow && item.base > item.main) || (!grow && item.base < item.main)
            })
            .collect();
        let initial = room
            - items
                .iter()
                .zip(&frozen)
                .map(|(item, frozen)| if *frozen { item.main } else { item.base })
                .sum::<f64>();
        for _ in 0..=items.len() {
            if frozen.iter().all(|value| *value) {
                break;
            }
            if self.flex_work < items.len() {
                self.reached(LayoutLimit::FlexWork, self.current_node);
                break;
            }
            self.flex_work -= items.len();
            let mut remaining = room
                - items
                    .iter()
                    .zip(&frozen)
                    .map(|(item, frozen)| if *frozen { item.main } else { item.base })
                    .sum::<f64>();
            let factors = items
                .iter()
                .zip(&frozen)
                .filter(|(_, frozen)| !**frozen)
                .map(|(item, _)| {
                    f64::from(if grow {
                        item.style.flex_grow
                    } else {
                        item.style.flex_shrink
                    })
                })
                .sum::<f64>();
            if factors < 1.0 && (initial * factors).abs() < remaining.abs() {
                remaining = initial * factors;
            }
            let weight = items
                .iter()
                .zip(&frozen)
                .filter(|(_, frozen)| !**frozen)
                .map(|(item, _)| {
                    if grow {
                        f64::from(item.style.flex_grow)
                    } else {
                        f64::from(item.style.flex_shrink) * item.base
                    }
                })
                .sum::<f64>();
            let mut violations = vec![0.0; items.len()];
            let mut total = 0.0;
            for (index, item) in items.iter_mut().enumerate() {
                if frozen[index] {
                    continue;
                }
                let factor = if grow {
                    f64::from(item.style.flex_grow)
                } else {
                    f64::from(item.style.flex_shrink) * item.base
                };
                let target = item.base
                    + if weight > 0.0 {
                        remaining * factor / weight
                    } else {
                        0.0
                    };
                item.main = target.clamp(item.minimum, item.maximum);
                violations[index] = item.main - target;
                total += violations[index];
            }
            for index in 0..items.len() {
                if total.abs() < 0.000_01
                    || (total > 0.0 && violations[index] > 0.0)
                    || (total < 0.0 && violations[index] < 0.0)
                {
                    frozen[index] = true;
                }
            }
        }
    }

    /// Collect items into lines by their hypothetical outer main sizes. An
    /// indefinite main size (`None`) always produces a single line.
    pub(super) fn flex_lines(items: &[FlexItem], available: Option<i32>, gap: i32, row: bool) -> Vec<std::ops::Range<usize>> {
        let mut lines = Vec::new();
        let (mut start, mut used) = (0, 0.0);
        for (index, item) in items.iter().enumerate() {
            let outer = item.main + f64::from(if row {
                item.edges[0] + item.margin[1] + item.margin[3]
            } else {
                item.edges[1] + item.margin[0] + item.margin[2]
            });
            if index > start && available.is_some_and(|available|
                used + f64::from(gap) + outer > f64::from(available))
            {
                lines.push(start..index);
                start = index;
                used = 0.0;
            }
            if index > start {
                used += f64::from(gap);
            }
            used += outer;
        }
        if start < items.len() {
            lines.push(start..items.len());
        }
        lines
    }

    /// Outer cross sizes of wrapped columns, before line stretching.
    pub(super) fn flex_column_widths<'g>(group: &'g FlexGroup) -> impl Iterator<Item = i32> + 'g {
        group.lines.iter().map(|line| group.items[line.clone()].iter()
            .map(|item| item.unstretched_width + item.edges[0] + item.margin[1] + item.margin[3])
            .max().unwrap_or(0).max(0))
    }

    /// Whether the container of flex or grid item `node` sets its height after
    /// laying it out: by flexing or stretching it, or as a grid area does.
    /// https://drafts.csswg.org/css-flexbox-1/#definite-sizes
    pub(super) fn height_assigned(&self, node: usize) -> bool {
        if self.assigned_item == Some(node) {
            return true;
        }
        let style = &self.styles[node];
        !matches!(style.position, Position::Absolute | Position::Fixed)
            && self.parents[node].is_some_and(|parent| self.styles[parent].display.grid()
                && (style.height.has_percentage() || Self::stretches_height(style, &self.styles[parent])))
    }

    /// Whether an item with an automatic height stretches vertically.
    pub(super) fn stretches_height(style: &Style, parent: &Style) -> bool {
        style.height == Length::Auto
            && style.margin[0] != Length::Auto && style.margin[2] != Length::Auto
            && style.align_self.unwrap_or(parent.align_items).unpack().0 == FlexAlign::Stretch
    }

    /// The content height of `node` and its minimum and maximum, as far as they
    /// are known before layout. Percentages follow the containing blocks up to
    /// the first height that does not depend on another.
    pub(super) fn known_height(&self, node: usize) -> (Option<i32>, [i32; 2]) {
        let mut open = vec![node];
        let mut basis = loop {
            match self.height_basis(open[open.len() - 1]) {
                Ok(basis) => break basis,
                Err(parent) => open.push(parent),
            }
        };
        let mut known = (None, [0, MAX_HEIGHT]);
        while let Some(node) = open.pop() {
            known = self.height_on(node, basis);
            basis = known.0;
        }
        known
    }

    /// Whether a single-line row stretches this item to its own definite height.
    pub(super) fn stretched_height(&self, node: usize) -> bool {
        let style = &self.styles[node];
        !matches!(style.position, Position::Absolute | Position::Fixed) && self.containing_parent(node).is_some_and(|parent| {
            let container = &self.styles[parent];
            container.display.flex_container() && !container.flex_wrap
                && matches!(container.flex_direction, FlexDirection::Row | FlexDirection::RowReverse)
                && Self::stretches_height(style, container)
        })
    }

    /// The height that percentages of `node` refer to, or the ancestor whose
    /// known height it is.
    fn height_basis(&self, node: usize) -> Result<Option<i32>, usize> {
        let style = &self.styles[node];
        if matches!(style.position, Position::Absolute | Position::Fixed) {
            return Ok(Some(self.containing_block(node, true).height));
        }
        let part = |length: &Length| length.has_percentage() || length.keyword() == Some(css::SizeKeyword::Stretch);
        let percentages = part(&style.height) || part(&style.min_height) || style.max_height.as_ref().is_some_and(part);
        if !percentages && !self.stretched_height(node) { return Ok(None); }
        match self.containing_parent(node) {
            Some(parent) if self.parents[parent].is_some() => Err(parent),
            // The root element refers to the initial containing block.
            _ => Ok(Some(self.viewport.height)),
        }
    }

    fn height_on(&self, node: usize, basis: Option<i32>) -> (Option<i32>, [i32; 2]) {
        let style = &self.styles[node];
        let border = self.border(style, 0);
        let padding = self.edges(style.padding.clone(), 0, style, false);
        let vertical = padding[0] + padding[2] + border[0] + border[2];
        let margin = self.edges(style.margin.clone(), 0, style, true);
        let positioned = matches!(style.position, Position::Absolute | Position::Fixed);
        let limits = [0, MAX_HEIGHT].map(|height| self.constrained(
            height, style.min_height.clone(), style.max_height.clone(), basis, style, vertical));
        let height = self.dimension(style.height.clone(), basis, style, vertical).or_else(|| {
            let outer = margin[0] + margin[2] + vertical;
            if style.height.keyword() == Some(css::SizeKeyword::Stretch) || self.stretched_height(node) {
                basis.map(|basis| (basis - outer).max(0))
            } else if positioned && style.height == Length::Auto {
                let inset = |side: usize| self.length(style.inset[side].clone(), basis.unwrap_or(0), style);
                Some((basis? - inset(0)? - inset(2)? - outer).max(0))
            } else {
                None
            }
        });
        (height.map(|height| height.clamp(limits[0], limits[1])), limits)
    }

    /// The nearest ancestor that is not an inline box.
    pub(super) fn containing_parent(&self, node: usize) -> Option<usize> {
        std::iter::successors(self.parents[node], |&parent| self.parents[parent])
            .find(|&parent| self.styles[parent].display != Display::Inline || self.parents[parent].is_none())
    }

    /// The maximum intrinsic width of a wrapping column container: the sum of
    /// its lines when every item is given the largest item contribution. Its
    /// minimum is the largest minimum contribution, as for a single line.
    /// https://drafts.csswg.org/css-flexbox-1/#intrinsic-cross-sizes
    pub(super) fn column_wrap_intrinsic(&mut self, node: usize, style: &Style, preferred: i32, depth: usize) -> Option<i32> {
        if self.boxes.get(node).is_some() || self.grid_budget.measuring || self.finished() {
            return None;
        }
        let (height, limits) = self.known_height(node);
        if height.is_none() && limits[1] == MAX_HEIGHT {
            return None;
        }
        let Some((nodes, cost)) = self.relayout_nodes(self.layout_children(node).to_vec()) else {
            self.reached(LayoutLimit::FlexRepeat, node);
            return None;
        };
        self.flex_relayout -= cost;
        let gap = self.length(style.gap[1].clone(), 0, style).unwrap_or(0).clamp(0, MAX_WIDTH);
        let width = preferred.clamp(0, MAX_WIDTH);
        let flow = std::mem::replace(
            &mut self.flow, Flow::new(0, width, 0, style.align, style.white_space, (0, 0)));
        let checkpoint = self.checkpoint();
        let mut group = self.flex_group(node, style, None, depth, width, height, limits, true);
        // Percentage edges contribute nothing to the width being measured.
        self.flex_items(&mut group, None, depth, 0, height, false);
        self.settle_flex(&mut group, width, height, limits, depth);
        let gaps = gap.saturating_mul(group.lines.len().saturating_sub(1) as i32);
        let total = Self::flex_column_widths(&group).fold(gaps, i32::saturating_add);
        let measured = (!self.finished()).then_some(total.clamp(0, MAX_WIDTH));
        self.rewind(&checkpoint, &nodes, &mut group.items);
        self.flow = flow;
        measured
    }

    /// Lay out a flex container, repeating the items when wrapped columns only
    /// settle their widths after the first pass has measured item heights.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn flex(
        &mut self, node: usize, style: &Style, link: Option<usize>, depth: usize,
        width: i32, height: Option<i32>, limits: [i32; 2],
    ) -> FlexGroup {
        let mut group = self.flex_group(node, style, link, depth, width, height, limits, false);
        let checkpoint = self.checkpoint();
        self.flex_items(&mut group, link, depth, width, height, false);
        let repeat = if group.wraps_columns && !self.finished() {
            self.relayout_nodes(group.items.iter().flat_map(|item| item.nodes.iter().copied()).collect())
        } else {
            None
        };
        let outer = std::mem::replace(&mut self.columns_final, repeat.is_none());
        let (used_height, settled) = self.settle_flex(&mut group, width, height, limits, depth);
        let (left, top) = (self.flow.left, self.flow.y);
        if group.wraps_columns && self.flex_stale && repeat.is_none() && !self.finished() {
            self.reached(LayoutLimit::FlexRepeat, node);
        }
        #[cfg(test)]
        if group.wraps_columns && self.flex_stale && repeat.is_none() {
            flex_column_wrap_tests::probe::repeat_denied();
        }
        if let Some((nodes, cost)) = repeat.filter(|_| self.flex_stale && !self.finished()) {
            #[cfg(test)]
            let repeat = flex_column_wrap_tests::probe::repeat_started();
            self.flex_relayout -= cost;
            self.rewind(&checkpoint, &nodes, &mut group.items);
            drop(nodes);
            self.flex_items(&mut group, link, depth, width, height, true);
            self.columns_final = true;
            self.position_flex(&mut group, left, top, width, settled, depth);
            #[cfg(test)]
            flex_column_wrap_tests::probe::repeat_finished(repeat);
        }
        self.columns_final = outer;
        self.flow.y = top.saturating_add(used_height).min(MAX_HEIGHT);
        self.flow.x = left;
        self.flow.space_pending = false;
        group
    }

    /// Position measured items, applying minimum and maximum heights to an
    /// automatic main size before wrapped lines are final, here and in nested
    /// containers. Returns the unbounded height and the settled height.
    pub(super) fn settle_flex(
        &mut self, group: &mut FlexGroup, width: i32, height: Option<i32>, limits: [i32; 2], depth: usize,
    ) -> (i32, Option<i32>) {
        let (left, top) = (self.flow.left, self.flow.y);
        self.flex_stale = false;
        let used_height = self.position_flex(group, left, top, width, height, depth);
        let settled = used_height.clamp(limits[0], limits[1]);
        let resolves_percentages = height.is_none() && group.height_assigned && group.has_height_percentages();
        if height.is_none() && !group.height_assigned && settled != used_height {
            group.bounded_height = Some(settled);
        }
        if !group.wraps_columns || settled == used_height && !resolves_percentages {
            return (used_height, height);
        }
        self.position_flex(group, left, top, width, Some(settled), depth);
        (used_height, Some(settled))
    }

    /// Collect a container's in-flow items and assign their widths. This stays
    /// off the native stack while the items themselves are laid out.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn flex_group(
        &mut self,
        node: usize,
        style: &Style,
        link: Option<usize>,
        depth: usize,
        width: i32,
        height: Option<i32>,
        // Content-height bounds that still apply when `height` is indefinite.
        limits: [i32; 2],
        // Measuring an intrinsic width: item percentages of it have no basis.
        measuring: bool,
    ) -> FlexGroup {
        let row = matches!(
            style.flex_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        );
        let basis = (!measuring).then_some(width);
        let mut group = FlexGroup {
            context: self.inline_context,
            style: std::sync::Arc::new(style.clone()),
            items: Vec::new(),
            lines: Vec::new(),
            wraps_columns: !row && style.flex_wrap,
            bounded_height: None,
            lines_kept: false,
            height_assigned: self.height_assigned(node),
        };
        for &child in self.layout_children(node) {
            if self.doc.nodes[child].kind.is_nonrendered_node() { continue; }
            if group.items.len() >= limits::budget().entries {
                if !self.has_box(child) { continue; }
                self.reached(LayoutLimit::FlexItems, child);
                break;
            }
            if self.styles[child].display == Display::None
                || forms::kind(self.doc, child) == Some(Kind::Hidden)
            {
                continue;
            }
            if matches!(
                self.styles[child].position,
                Position::Absolute | Position::Fixed
            ) && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. })
            {
                self.walk(child, link, depth + 1);
                continue;
            }
            let anonymous = matches!(self.doc.nodes[child].kind, NodeKind::Text(_) | NodeKind::Cdata(_));
            if let NodeKind::Text(text) | NodeKind::Cdata(text) = &self.doc.nodes[child].kind {
                if text
                    .chars()
                    .all(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{000c}'))
                {
                    continue;
                }
            }
            let child_style = if anonymous {
                std::sync::Arc::new(Style::inherited(style))
            } else {
                self.styles[child].clone()
            };
            let image = self.replaced_image(child);
            let margin = self.edges(child_style.margin.clone(), basis.unwrap_or(0), &child_style, true);
            let padding = self.edges(child_style.padding.clone(), basis.unwrap_or(0), &child_style, false);
            let border = self.border(&child_style, width);
            let control = forms::kind(self.doc, child).is_some();
            let replaced = control || image;
            let edges = if control && !image {
                if native_button_padding(forms::kind(self.doc,child)) {
                    [padding[1] + padding[3],padding[0] + padding[2]]
                } else {[0, 0]}
            } else {
                [
                    padding[1] + padding[3] + border[1] + border[3],
                    padding[0] + padding[2] + border[0] + border[2],
                ]
            };
            let mut intrinsic = self.intrinsic(child, depth + 1);
            // A row of one line and a known height stretches its items to that
            // height, which gives a picture its width.
            // https://www.w3.org/TR/css-flexbox-1/#definite-sizes
            let shaped = image && !self.math(child);
            let stretched = height.filter(|_| shaped && row && !style.flex_wrap && child_style.width == Length::Auto
                && Self::stretches_height(&child_style, style))
                .map(|height| (height - margin[0] - margin[2] - edges[1]).max(0));
            // Percentages have a reference here, so a picture is no narrower
            // than they make it.
            if let Some(height) = stretched {
                let width = self.picture_width(child, &child_style, basis.unwrap_or(width), height).saturating_add(edges[0]).min(MAX_WIDTH);
                intrinsic = Intrinsic { preferred: width, minimum: width };
            } else if image && matches!(self.drawing_size(child), super::size_hints::DrawingSize::Shape(..)) && child_style.width == Length::Auto {
                // It fills the container and can shrink from there.
                let room = basis.unwrap_or(width).saturating_sub(margin[1] + margin[3]).max(intrinsic.minimum);
                intrinsic.preferred = intrinsic.preferred.min(room);
            } else if image {
                intrinsic.minimum = intrinsic.preferred;
                // The width that is asked for does not count as that of the content.
                // https://www.w3.org/TR/css-flexbox-1/#content-size-suggestion
                if shaped && row && child_style.width.keyword().is_none() && child_style.width != Length::Auto
                    && !matches!(self.drawing_size(child), super::size_hints::DrawingSize::Shape(..)) {
                    let mut free = (*child_style).clone();
                    free.width = Length::Auto;
                    if free.max_width.as_ref().is_some_and(Length::has_percentage) { free.max_width = None; }
                    let content = self.image_dimensions(child, &free, basis.unwrap_or(width), height).0;
                    intrinsic.minimum = intrinsic.minimum.min(content.saturating_add(edges[0]));
                }
            }
            let child_style = if anonymous { child_style } else {
                let whole = basis.unwrap_or(width);
                let room = [
                    Some((whole - margin[1] - margin[3] - edges[0]).max(0)),
                    height.map(|height| (height - margin[0] - margin[2] - edges[1]).max(0)),
                ];
                let settled = self.settled(child, &child_style, whole, room, edges, depth + 1).unwrap_or(child_style);
                self.settled_basis(child, settled, row, room, edges, depth + 1)
            };
            group.items.push(FlexItem {
                nodes: vec![child],
                style: child_style,
                margin,
                edges,
                intrinsic,
                base: 0.0,
                minimum: 0.0,
                maximum: 0.0,
                main: 0.0,
                width: 0,
                unstretched_width: 0,
                line_width: 0,
                height: 0,
                natural_height: 0,
                minimum_height: 0,
                span: None,
                x: 0,
                y: 0,
                replaced,
                anonymous,
            });
        }
        if self.item_order.reorders(node) {
            group.items.sort_unstable_by_key(|item| self.item_order.visual_rank(item.nodes[0]));
        }
        let column_gap = self
            .length(style.gap[1].clone(), width, style)
            .unwrap_or(0)
            .clamp(0, MAX_WIDTH);
        if row {
            for item in &mut group.items {
                self.flex_parameters(item, true, Some(width));
            }
            group.lines = Self::flex_lines(&group.items, style.flex_wrap.then_some(width), column_gap, true);
            for line in &group.lines {
                self.flex_sizes(&mut group.items[line.clone()], width, column_gap, true);
                // The items of one line can be wider than an i32 together.
                let (mut exact, mut assigned) = (0.0, 0i64);
                for item in &mut group.items[line.clone()] {
                    exact += item.main;
                    item.width = (exact.round() as i64 - assigned).clamp(0, i64::from(MAX_WIDTH)) as i32;
                    assigned += i64::from(item.width);
                }
            }
        } else {
            if !group.items.is_empty() {
                group.lines.push(0..group.items.len());
            }
            // An unbounded automatic height has exactly one line, which already
            // spans the container when lines stretch.
            let fills = !style.flex_wrap || height.is_none() && limits[1] == MAX_HEIGHT
                && style.align_content == FlexPack::Stretch;
            for item in &mut group.items {
                let explicit =
                    self.dimension(item.style.width.clone(), basis, &item.style, item.edges[0]);
                let (align, _) = item.style.align_self.unwrap_or(style.align_items).unpack();
                let available = (width - item.edges[0] - item.margin[1] - item.margin[3]).max(0);
                let auto_margin =
                    item.style.margin[1] == Length::Auto || item.style.margin[3] == Length::Auto;
                let stretches = align == FlexAlign::Stretch && !auto_margin && explicit.is_none();
                let constrain = |desired| self.constrained(
                    desired,
                    item.style.min_width.clone(),
                    item.style.max_width.clone(),
                    basis,
                    &item.style,
                    item.edges[0],
                ).min(MAX_WIDTH);
                // A picture is no narrower than its own width.
                let floor = if style.flex_wrap || self.replaced_image(item.nodes[0]) { (item.intrinsic.minimum - item.edges[0]).max(0) } else { 0 };
                let unstretched = constrain(explicit.unwrap_or_else(||
                    (item.intrinsic.preferred - item.edges[0]).min(available.max(floor)).max(0)));
                // A stretched image keeps the height of its unstretched width.
                let fills = fills && !(style.flex_wrap && self.replaced_image(item.nodes[0]));
                item.width = if stretches && fills { constrain(available) } else { unstretched };
                item.unstretched_width = unstretched;
            }
        }
        group
    }

    /// Lay out every item at its assigned width. A repeated pass adopts final
    /// line widths and assigned heights but keeps the first pass's content
    /// measurements, which determined those sizes.
    pub(super) fn flex_items(
        &mut self, group: &mut FlexGroup, link: Option<usize>, depth: usize,
        width: i32, height: Option<i32>, repeated: bool,
    ) {
        let (left, top) = (self.flow.left, self.flow.y);
        let row = matches!(group.style.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
        let wrapped = group.style.flex_wrap && !row;
        let definite = height.is_some() || group.height_assigned;
        for item in &mut group.items {
            // Stretched row items, and column items of a definite main size,
            // keep the height that the container gives them.
            let sized = if row {
                Self::stretches_height(&item.style, &group.style)
            } else {
                definite
            };
            let assigned = (repeated && !item.replaced && !item.anonymous && item.height != item.natural_height)
                .then(|| (item.height - item.edges[1]).max(0));
            if repeated && wrapped { item.width = item.line_width; }
            if self.finished() {
                break;
            }
            let start = self.mark();
            let minimum_line_height = if item.anonymous {
                self.root_strut(&item.style)
            } else {
                // A direct flex item is blockified below. Its synthetic outer
                // flow must not add a font descent to a replaced/control box.
                (0, 0)
            };
            let prior = self.begin_flex_item(item, left, top, minimum_line_height);
            self.separate("\n");
            for &child in &item.nodes {
                let old = self.styles[child].clone();
                if !item.anonymous {
                    self.styles[child] = self.flex_item_style(&item.style, item, width, height, assigned);
                }
                self.assigned_item = sized.then_some(child);
                self.walk(child, link, depth + 1);
                self.styles[child] = old;
            }
            self.finish_line(false, 0);
            item.height = (self.flow.y - top).max(0);
            let record = self.boxes.get(item.nodes[0]);
            if !repeated {
                item.natural_height = item.height;
                item.minimum_height = record
                    .map_or(item.height, |record| record.natural_height + item.edges[1]);
            }
            group.wraps_columns |= record.is_some_and(|record|
                matches!(&record.formatting, Some(FormattingContext::Flex(nested)) if nested.wraps_columns));
            item.span = Some(Span {
                start,
                end: self.mark(),
            });
            self.flow = *prior;
        }
    }

    /// Begin the lines of an item, and return those around it. They are in a
    /// box so that items in items do not fill the stack.
    #[inline(never)]
    fn begin_flex_item(&mut self, item: &FlexItem, left: i32, top: i32, minimum: (i32, i32)) -> Box<Flow> {
        let mut flow = Flow::new(left, left + (item.width + item.edges[0]).max(1), top, item.style.align, item.style.white_space, minimum);
        if item.anonymous {
            // Anonymous text establishes its own block-container line flow.
            // Element items establish theirs in block(), so indent only here.
            let indent = self.length(item.style.text_indent.length.clone(), item.width, &item.style).unwrap_or(0);
            flow = flow.with_indent(indent, item.style.text_indent.hanging, item.style.text_indent.each_line);
        }
        Box::new(std::mem::replace(&mut self.flow, flow))
    }

    pub(super) fn resize_flex_item(&mut self, item: &mut FlexItem, outer_height: i32, depth: usize) {
        let outer_height = outer_height.max(item.edges[1]);
        if outer_height == item.height {
            return;
        }
        let content_height = outer_height - item.edges[1];
        if !item.anonymous && self.boxes.get(item.nodes[0]).is_some() {
            self.resize_box(item.nodes[0], content_height, depth + 1);
        } else if item.replaced {
            if let Some(span) = item.span {
                for atom in &mut self.atoms[span.start.atoms..span.end.atoms] {
                    atom.height = content_height;
                    atom.ascent = content_height;
                    match atom.kind {
                        AtomKind::Image { image, .. } => self.leaves.images[image].height = content_height,
                        AtomKind::Control(index) => {
                            let control = &mut self.leaves.controls[index];
                            if let Some(image) = &mut control.image {
                                image.height = content_height;
                                control.height = outer_height;
                                atom.height = outer_height;
                                atom.ascent = outer_height;
                            } else {
                                control.height = content_height;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        item.height = outer_height;
    }

    /// A picture in a column has the width that belongs to its used height,
    /// unless it has a width of its own or is stretched.
    /// https://www.w3.org/TR/css-flexbox-1/#algo-cross-item
    fn shape_column_picture(&mut self, item: &mut FlexItem, container: &Style, width: i32, reference: Option<i32>) {
        let node = item.nodes[0];
        let style = &item.style;
        let stretches = style.margin[1] != Length::Auto && style.margin[3] != Length::Auto
            && style.align_self.unwrap_or(container.align_items).unpack().0 == FlexAlign::Stretch;
        if item.anonymous || stretches || style.width != Length::Auto || !self.replaced_image(node) || self.math(node) { return; }
        let own = if item.height == item.natural_height { self.image_dimensions(node, style, width, reference).0 }
            else { self.picture_width(node, style, width, (item.height - item.edges[1]).max(0)) };
        if own == item.width { return; }
        if let Some(span) = item.span { self.resize_picture(node, span, Some(own), None); }
        (item.width, item.unstretched_width) = (own, own);
    }

    pub(super) fn pack(pack: FlexPack, free: f64, count: usize, reverse: bool, across: Option<bool>) -> (f64, f64) {
        match pack.for_axis(reverse, free, across) {
            FlexPack::End | FlexPack::LogicalEnd => (free, 0.0),
            FlexPack::Center => (free / 2.0, 0.0),
            FlexPack::Between if free > 0.0 && count > 1 => (0.0, free / (count - 1) as f64),
            FlexPack::Around if free > 0.0 && count > 0 => {
                (free / (2 * count) as f64, free / count as f64)
            }
            FlexPack::Evenly if free > 0.0 => {
                (free / (count + 1) as f64, free / (count + 1) as f64)
            }
            // Without space to share, distributed values fall back to the flex
            // container's start side: `space-between` as `safe flow-start` and
            // the others as `safe center`.
            // https://drafts.csswg.org/css-align-3/#distribution-values
            _ => (0.0, 0.0),
        }
    }

    pub(super) fn position_flex(
        &mut self,
        group: &mut FlexGroup,
        _left: i32,
        _top: i32,
        width: i32,
        height: Option<i32>,
        depth: usize,
    ) -> i32 {
        let row = matches!(
            group.style.flex_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        );
        let backward = matches!(
            group.style.flex_direction,
            FlexDirection::RowReverse | FlexDirection::ColumnReverse
        );
        // Whether the main axis runs to the left or up.
        let rtl = group.style.spacing_rtl;
        let reverse = backward != (row && rtl);
        // `height` limits the lines, but one that results from the content is no
        // percentage basis: gaps then count percentages as zero.
        // https://drafts.csswg.org/css-gaps-1/#gap-percent
        let definite_height = height.filter(|_| height != group.bounded_height);
        let row_gap = self
            .length(group.style.gap[0].clone(), definite_height.unwrap_or(0), &group.style)
            .unwrap_or(0)
            .clamp(0, MAX_WIDTH);
        let column_gap = self
            .length(group.style.gap[1].clone(), width, &group.style)
            .unwrap_or(0)
            .clamp(0, MAX_WIDTH);
        if !row {
            let percentage_basis = if group.style.flex_wrap { definite_height } else { height };
            for item in &mut group.items {
                self.flex_parameters(item, false, percentage_basis);
            }
            if group.style.flex_wrap && !group.lines_kept {
                group.lines = Self::flex_lines(&group.items, height, row_gap, false);
            }
            for line in &group.lines {
                let items = &mut group.items[line.clone()];
                if let Some(height) = height {
                    self.flex_sizes(items, height, row_gap, false);
                }
                let (mut exact, mut assigned) = (0.0, 0i64);
                for item in items {
                    exact += item.main;
                    let content = (exact.round() as i64 - assigned).clamp(0, i64::from(MAX_HEIGHT)) as i32;
                    assigned += i64::from(content);
                    self.resize_flex_item(item, content + item.edges[1], depth);
                    self.shape_column_picture(item, &group.style, width, height);
                }
            }
        }
        // Baseline participants use their constrained hypothetical geometry before line sizing.
        if row {
            for item in &mut group.items {
                if Self::flex_baseline_participant(item, &group.style) {
                    let specified = self.dimension(item.style.height.clone(), height, &item.style, item.edges[1]);
                    let desired = self.constrained_height(specified.unwrap_or((item.natural_height-item.edges[1]).max(0)),
                        (item.minimum_height - item.edges[1]).max(0), &item.style, height, item.edges[1]);
                    self.resize_flex_item(item, desired + item.edges[1], depth);
                }
            }
        }
        let mut cross_sizes = Vec::new();
        let mut line_baselines = Vec::new();
        for line in &group.lines {
            let mut cross = 0;
            let mut above: Option<i32> = None;
            let mut below: Option<i32> = None;
            for item in &group.items[line.clone()] {
                let value = if row {
                    let specified =
                        self.dimension(item.style.height.clone(), height, &item.style, item.edges[1]);
                    self.constrained_height(
                        specified.unwrap_or((item.natural_height - item.edges[1]).max(0)),
                        (item.minimum_height - item.edges[1]).max(0),
                        &item.style,
                        height,
                        item.edges[1],
                    ) + item.edges[1]
                        + item.margin[0]
                        + item.margin[2]
                } else {
                    width
                };
                if row && Self::flex_baseline_participant(item, &group.style) {
                    let baseline = self.flex_item_first_baseline(item, group.context, _top + item.y) - (_top + item.y);
                    let start = baseline + item.margin[0];
                    let end = value - start;
                    above = Some(above.map_or(start, |v| v.max(start)));
                    below = Some(below.map_or(end, |v| v.max(end)));
                } else { cross = cross.max(value); }
            }
            if let (Some(a), Some(b)) = (above, below) { cross = cross.max(a.saturating_add(b)); }
            line_baselines.push(above);
            cross_sizes.push(cross.max(0));
        }
        let wrap = group.style.flex_wrap;
        if !row && wrap {
            cross_sizes = Self::flex_column_widths(group).collect();
        }
        let cross_gap = if row { row_gap } else { column_gap };
        let natural_cross = cross_sizes.iter().map(|&n| i64::from(n)).sum::<i64>()
            + i64::from(cross_gap) * cross_sizes.len().saturating_sub(1) as i64;
        let natural_cross = natural_cross.clamp(0, i64::from(MAX_HEIGHT)) as i32;
        let natural_height = if row {
            i64::from(natural_cross)
        } else {
            group
                .items
                .iter()
                .map(|i| i64::from(i.height) + i64::from(i.margin[0]) + i64::from(i.margin[2]))
                .sum::<i64>()
                + i64::from(row_gap) * group.items.len().saturating_sub(1) as i64
        };
        let natural_height = natural_height.clamp(0, i64::from(MAX_HEIGHT)) as i32;
        let height_reference = height;
        let height = height.unwrap_or(natural_height).clamp(0, MAX_HEIGHT);
        let container_cross = if row { height } else { width };
        let wrap_reverse = group.style.flex_wrap_reverse;
        // Whether the cross axis runs to the left or up.
        let reverse_cross = wrap_reverse != (!row && rtl);
        let mut cross_offset = 0.0;
        let mut cross_extra = 0.0;
        if !wrap {
            if let Some(first) = cross_sizes.first_mut() {
                *first = container_cross;
            }
        } else {
            let spare = container_cross - natural_cross;
            if group.style.align_content == FlexPack::Stretch
                && spare > 0
                && !cross_sizes.is_empty()
            {
                let count = cross_sizes.len() as i32;
                for (i, value) in cross_sizes.iter_mut().enumerate() {
                    *value += spare / count + i32::from((i as i32) < spare % count);
                }
            } else {
                (cross_offset, cross_extra) = Self::pack(
                    group.style.align_content,
                    f64::from(spare),
                    cross_sizes.len(),
                    wrap_reverse,
                    (!row).then_some(rtl),
                );
            }
        }
        for (line_index, line) in group.lines.iter().enumerate() {
            let main_size = if row { width } else { height };
            let main_gap = if row { column_gap } else { row_gap };
            let count = line.len();
            let used = group.items[line.clone()]
                .iter()
                .map(|item| {
                    i64::from(if row {
                        item.width + item.edges[0] + item.margin[1] + item.margin[3]
                    } else {
                        item.height + item.margin[0] + item.margin[2]
                    })
                })
                .sum::<i64>()
                + i64::from(main_gap) * count.saturating_sub(1) as i64;
            let used = used.clamp(-i64::from(MAX_HEIGHT), i64::from(MAX_HEIGHT)) as i32;
            let free = main_size - used;
            let (start_side, end_side) = if row {
                if reverse {
                    (1, 3)
                } else {
                    (3, 1)
                }
            } else if reverse {
                (2, 0)
            } else {
                (0, 2)
            };
            let auto_count = group.items[line.clone()]
                .iter()
                .map(|item| {
                    usize::from(item.style.margin[start_side] == Length::Auto)
                        + usize::from(item.style.margin[end_side] == Length::Auto)
                })
                .sum::<usize>();
            let auto_margin = if free > 0 && auto_count > 0 {
                f64::from(free) / auto_count as f64
            } else {
                0.0
            };
            let pack = group.style.justify_content;
            let (mut main_offset, main_extra) = Self::pack(
                pack,
                if auto_margin > 0.0 {
                    0.0
                } else {
                    f64::from(free)
                },
                count,
                backward,
                row.then_some(rtl),
            );
            for item in &mut group.items[line.clone()] {
                let (align, safe) = item.style.align_self.unwrap_or(group.style.align_items).unpack();
                // Whether the side that the value names is the end of the line.
                let turned = match align {
                    FlexAlign::SelfStart | FlexAlign::SelfEnd if !row => item.style.spacing_rtl != reverse_cross,
                    _ => wrap_reverse,
                };
                let align = match align {
                    FlexAlign::LogicalStart | FlexAlign::SelfStart if turned => FlexAlign::End,
                    FlexAlign::LogicalEnd | FlexAlign::SelfEnd if turned => FlexAlign::Start,
                    FlexAlign::LogicalStart | FlexAlign::SelfStart => FlexAlign::Start,
                    FlexAlign::LogicalEnd | FlexAlign::SelfEnd => FlexAlign::End,
                    other => other,
                };
                let (cross_start, cross_end) = match (row, reverse_cross) {
                    (true, false) => (0, 2),
                    (true, true) => (2, 0),
                    (false, false) => (3, 1),
                    (false, true) => (1, 3),
                };
                let cross_size = cross_sizes[line_index];
                if row {
                    let specified = self.dimension(
                        item.style.height.clone(),
                        height_reference,
                        &item.style,
                        item.edges[1],
                    );
                    let auto_cross_margins = item.style.margin[0] == Length::Auto
                        || item.style.margin[2] == Length::Auto;
                    let desired = if align == FlexAlign::Stretch
                        && specified.is_none() && !item.style.height.by_content()
                        && !auto_cross_margins
                    {
                        cross_size - item.margin[0] - item.margin[2] - item.edges[1]
                    } else {
                        specified.unwrap_or((item.natural_height - item.edges[1]).max(0))
                    };
                    let desired = self.constrained_height(
                        desired.max(0),
                        (item.minimum_height - item.edges[1]).max(0),
                        &item.style,
                        height_reference,
                        item.edges[1],
                    );
                    self.resize_flex_item(item, desired + item.edges[1], depth);
                } else if wrap {
                    let stretches = align == FlexAlign::Stretch
                        && item.style.margin[1] != Length::Auto && item.style.margin[3] != Length::Auto
                        && self.dimension(item.style.width.clone(), Some(width), &item.style, item.edges[0]).is_none();
                    item.line_width = if stretches {
                        self.constrained(
                            (cross_size - item.margin[1] - item.margin[3] - item.edges[0]).max(0),
                            item.style.min_width.clone(), item.style.max_width.clone(), Some(width), &item.style, item.edges[0],
                        ).min(MAX_WIDTH)
                    } else {
                        item.unstretched_width
                    };
                    self.flex_stale |= item.line_width != item.width;
                }
                let outer_cross = if row {
                    item.height
                } else {
                    item.width + item.edges[0]
                };
                let spare =
                    cross_size - outer_cross - item.margin[cross_start] - item.margin[cross_end];
                let auto_start = item.style.margin[cross_start] == Length::Auto;
                let auto_end = item.style.margin[cross_end] == Length::Auto;
                let align_offset = if auto_start || auto_end {
                    if auto_start && spare > 0 {
                        if auto_end {
                            spare / 2
                        } else {
                            spare
                        }
                    } else if wrap_reverse && spare < 0 {
                        // Overflowing cross auto margins retain the start edge
                        // of the container.
                        spare
                    } else {
                        0
                    }
                } else if safe && spare < 0 {
                    // Explicit safe alignment falls back to flex-start, including
                    // the reversed cross-start; auto margins retain precedence.
                    0
                } else {
                    match align {
                        FlexAlign::End => spare,
                        FlexAlign::Center => spare / 2,
                        FlexAlign::Baseline if row => line_baselines[line_index].map_or(0, |shared| {
                            let baseline = self.flex_item_first_baseline(item, group.context, _top + item.y) - (_top + item.y);
                            if reverse_cross {
                                // First-baseline groups use physical self-start, even
                                // when wrap-reverse swaps the line's cross-start.
                                cross_size - shared + baseline - outer_cross - item.margin[2]
                            } else {
                                shared - item.margin[0] - baseline
                            }
                        }),
                        _ => 0,
                    }
                };
                main_offset += f64::from(item.margin[start_side])
                    + if item.style.margin[start_side] == Length::Auto {
                        auto_margin
                    } else {
                        0.0
                    };
                let outer_main = if row {
                    item.width + item.edges[0]
                } else {
                    item.height
                };
                let main = if reverse {
                    f64::from(main_size - outer_main) - main_offset
                } else {
                    main_offset
                };
                let cross = if reverse_cross {
                    (f64::from(container_cross) - cross_offset.round() - f64::from(outer_cross)
                        - f64::from(item.margin[cross_start]) - f64::from(align_offset))
                        .clamp(-f64::from(MAX_HEIGHT), f64::from(MAX_HEIGHT)) as i32
                } else {
                    cross_offset.round() as i32 + item.margin[cross_start] + align_offset
                };
                let (x, y) = if row {
                    (main.round() as i32, cross)
                } else {
                    (cross, main.round() as i32)
                };
                if let Some(span) = item.span {
                    self.move_span(span, x.saturating_sub(item.x), y.saturating_sub(item.y));
                }
                item.x = x;
                item.y = y;
                if let Some(&node)=item.nodes.first() {
                    let mut used=item.margin;
                    if item.style.margin[start_side]==Length::Auto {used[start_side]=(main_offset.round()-(main_offset-auto_margin).round()) as i32;}
                    if item.style.margin[end_side]==Length::Auto {let boundary=main_offset+f64::from(outer_main);used[end_side]=((boundary+auto_margin).round()-boundary.round()) as i32;}
                    if spare>0 {
                        if auto_start {used[cross_start]=used[cross_start].saturating_add(if auto_end{spare/2}else{spare});}
                        if auto_end {used[cross_end]=used[cross_end].saturating_add(if auto_start{spare-spare/2}else{spare});}
                    }
                    self.used_margins.insert(node,used);
                }
                main_offset += f64::from(outer_main + item.margin[end_side] + main_gap)
                    + main_extra
                    + if item.style.margin[end_side] == Length::Auto {
                        auto_margin
                    } else {
                        0.0
                    };
            }
            cross_offset += f64::from(cross_sizes[line_index] + cross_gap) + cross_extra;
        }
        height
    }

    pub(super) fn flex_item_first_baseline(&self, item: &FlexItem, context: Option<usize>, origin: i32) -> i32 {
        let (mut item, mut context, mut origin) = (item, context, origin);
        // A box that scrolls keeps the baseline of its content inside of itself.
        let mut scrolling = Vec::new();
        let mut baseline = loop {
            if item.style.overflow.y.scrollable() && !item.anonymous {
                if let Some(b) = item.nodes.first().and_then(|&node| self.boxes.get(node)) {
                    let height = b.height + b.padding[0] + b.padding[2] + b.border[0] + b.border[2];
                    scrolling.push((b.y, b.y.saturating_add(height)));
                }
            }
            if !item.replaced && !item.anonymous {
                if let Some(&node) = item.nodes.first() {
                    if self.boxes.get(node).is_some_and(|b| matches!(b.formatting, Some(FormattingContext::Flex(_)))) {
                        let Some(inner) = self.first_baseline_item(node) else { break origin.saturating_add(item.height) };
                        (item, context, origin) = inner;
                        continue;
                    }
                }
                if let Some(baseline) = item.nodes.first().and_then(|&node| self.boxes.get(node))
                    .and_then(|b| b.first_empty_baseline.map(|offset| b.y + offset)) { break baseline; }
            }
            if let Some(span) = item.span {
                if let Some(atom) = self.atoms[span.start.atoms..span.end.atoms].iter().filter(|a| a.context == context && (
                    matches!(a.kind, AtomKind::Text(_) | AtomKind::Control(_) | AtomKind::InlineBlock(_))
                    || !item.replaced && matches!(a.kind, AtomKind::Image{node,..} if self.doc.nodes[node].namespace == crate::html::Namespace::Html
                        && matches!(&self.doc.nodes[node].kind,NodeKind::Element{tag,..} if tag=="img") && !self.styles[node].display.block_level())
                )).min_by_key(|a| a.line) { break self.finished_baseline(atom); }
            }
            break origin.saturating_add(item.height);
        };
        while let Some((top, bottom)) = scrolling.pop() { baseline = baseline.clamp(top, bottom); }
        baseline
    }

    pub(super) fn flex_baseline_participant(item: &FlexItem, style: &Style) -> bool {
        item.style.align_self.unwrap_or(style.align_items) == FlexAlign::Baseline
            && item.style.margin[0] != Length::Auto && item.style.margin[2] != Length::Auto
    }

    pub(super) fn inline_flex_baseline(&self,index:usize,fallback:i32)->i32{
        self.first_baseline_item(index).map_or(fallback, |(item, context, origin)| self.flex_item_first_baseline(item, context, origin))
    }

    /// The item that gives a flex container its first baseline, with the inline
    /// context and the place of the item.
    fn first_baseline_item(&self, index: usize) -> Option<(&FlexItem, Option<usize>, i32)> {
        let record = self.boxes.get(index)?;
        let Some(FormattingContext::Flex(group)) = record.formatting.as_ref() else { return None };
        let items = &group.items[group.lines.first()?.clone()];
        let shared = matches!(group.style.flex_direction, FlexDirection::Row | FlexDirection::RowReverse)
            .then(|| items.iter().find(|item| Self::flex_baseline_participant(item, &group.style))).flatten();
        let item = shared.or_else(|| items.first())?;
        Some((item, group.context, record.y + record.border[0] + record.padding[0] + item.y))
    }
}
