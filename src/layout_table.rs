//! Tables with separate borders: columns, rows, cells and captions. The rows
//! are collected in `layout_table_rows.rs`.
use super::*;

impl Engine<'_> {
    pub(super) fn table_caption_minimum(&mut self, index: usize, depth: usize) -> i32 {
        let captions: Vec<_> = self.layout_children(index).iter().copied()
            .filter(|&node| self.styles[node].display_alias == Some("table-caption")
                && self.styles[node].display != Display::None
                && !matches!(self.styles[node].position, Position::Absolute | Position::Fixed))
            .collect();
        let mut minimum = 0;
        for node in captions {
            let style = self.styles[node].clone();
            // Intrinsic percentage margins have no definite reference here.
            let margin = self.edges(style.margin.clone(), 0, &style, true);
            let width = self.intrinsic(node, depth + 1).minimum
                .saturating_add(margin[1]).saturating_add(margin[3])
                .clamp(0, MAX_WIDTH);
            minimum = minimum.max(width);
        }
        minimum
    }

    pub(super) fn caption_grid_parent(&self, node: usize) -> Option<usize> {
        if self.styles[node].display_alias != Some("table-caption") { return None; }
        self.parents[node].filter(|&parent| self.styles[parent].display.table())
    }

    pub(super) fn table_captions(
        &mut self, index: usize, style: &Style, link: Option<usize>, depth: usize,
        x: i32, y: i32, width: i32, bottom: bool,
    ) -> i32 {
        // Keep all captions in source order, including ones that occur after
        // rows, without DOM edits.
        let captions: Vec<_> = self.layout_children(index).iter().copied()
            .filter(|&node| self.styles[node].display_alias == Some("table-caption")
                && self.styles[node].caption_bottom == bottom)
            .collect();
        if captions.is_empty() { return y; }
        let metrics = self.line_metrics(style);
        let previous = std::mem::replace(&mut self.flow,
            Flow::new(x, x.saturating_add(width), y, style.align, style.white_space, metrics).with_rtl(style.spacing_rtl));
        for node in captions {
            if self.finished() { break; }
            self.walk(node, link, depth + 1);
            self.finish_line(false, 0);
        }
        let bottom = self.flow.y;
        self.flow = previous;
        bottom
    }

    pub(super) fn table_columns(&mut self, rows: &[TableRow], depth: usize) -> Vec<(i32, i32, f32, bool)> {
        let mut columns =
            vec![(0, 0, 0.0f32, false); rows.iter().map(|row| row.cells.len()).max().unwrap_or(0)];
        for row in rows {
            for (column, &node) in row.cells.iter().enumerate() {
                let intrinsic = self.intrinsic(node, depth + 1);
                columns[column].0 = columns[column].0.max(intrinsic.minimum);
                columns[column].1 = columns[column].1.max(intrinsic.preferred);
                // Constrainedness belongs to the column: any originating
                // non-spanning cell can supply a non-auto, non-percent width.
                columns[column].3 |= !matches!(self.styles[node].width,
                    Length::Auto | Length::Percent(_));
                if let Length::Percent(percent) = self.styles[node].width {
                    columns[column].2 = columns[column].2.max((percent / 100.0).clamp(0.0, 1.0));
                }
            }
        }
        columns
    }

    /// Distribute the room between the columns' admitted minimum and maximum.
    #[inline(never)]
    pub(super) fn table_column_widths(columns: &[(i32, i32, f32, bool)], room: i32) -> Vec<i32> {
        let minimum = columns.iter().fold(0i32, |sum, col| sum.saturating_add(col.0));
        let mut widths: Vec<_> = columns.iter().map(|col| col.0).collect();
        let mut spare = room.saturating_sub(minimum).max(0);
        // Grow through the admitted minimum, percentage, specified and
        // maximum guesses in order. Only adjacent guesses interpolate;
        // automatic preferred content cannot compete with an earlier stage.
        let mut desired = vec![0; columns.len()];
        for stage in 0..3 {
            if spare == 0 { break; }
            for ((want, &(minimum, preferred, percent, constrained)), &used)
                in desired.iter_mut().zip(columns).zip(&widths)
            {
                let target = if percent > 0.0 {
                    minimum.max((room as f32 * percent).round() as i32)
                } else if stage == 2 || (stage == 1 && constrained) {
                    minimum.max(preferred)
                } else { minimum };
                *want = target.saturating_sub(used).max(0);
            }
            let total = desired.iter().map(|&n| i64::from(n)).sum::<i64>();
            if total == 0 { continue; }
            let allot = spare.min(total.min(i64::from(MAX_HEIGHT)) as i32);
            let (mut cumulative, mut assigned) = (0i64, 0i32);
            for (&want, used) in desired.iter().zip(&mut widths) {
                cumulative += i64::from(want);
                let next = (i64::from(allot) * cumulative / total) as i32;
                if want > 0 { *used += next - assigned; }
                assigned = next;
            }
            spare -= assigned;
        }
        if spare > 0 && !widths.is_empty() {
            // This stage starts after admitted preferred demands are met.
            // Every column here has an originating cell; column-box-only
            // tracks and fixed-mode sizing remain outside this subset.
            let class = |col: &(i32, i32, f32, bool)| {
                if !col.3 && col.2 == 0.0 { if col.1 > 0 { 0 } else { 1 } }
                else if col.2 == 0.0 && col.1 > 0 { 2 }
                else if col.2 > 0.0 { 3 } else { 4 }
            };
            let priority = columns.iter().map(class).min().unwrap_or(4);
            let weight = |col: &(i32, i32, f32, bool)| -> f64 {
                if class(col) != priority { 0.0 }
                else { match priority { 0 | 2 => f64::from(col.1),
                    3 => f64::from(col.2), _ => 1.0 } }
            };
            let total: f64 = columns.iter().map(weight).sum();
            let (mut cumulative, mut assigned) = (0.0, 0);
            for (col, used) in columns.iter().zip(&mut widths) {
                let share = weight(col);
                if share == 0.0 { continue; }
                cumulative += share;
                // Cumulative rounding preserves the exact available sum and
                // leaves non-recipients unchanged, including zero-width tracks.
                let next = if cumulative >= total { spare } else {
                    ((f64::from(spare) * cumulative / total).round() as i32)
                        .clamp(assigned, spare)
                };
                *used += next - assigned;
                assigned = next;
            }
        }
        widths
    }

    #[inline(never)]
    pub(super) fn table_cell_style(&self, original: &Style, padding: [i32; 4], border: [i32; 4], width: i32) -> std::sync::Arc<Style> {
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let mut used = original.clone();
        used.display = if used.display.atomic_inline() { used.display.blockified() } else { Display::Block };
        used.margin = [const { Length::Px(0.0) }; 4];
        used.width = Length::Px((width - horizontal).max(0) as f32 / self.zoom);
        used.min_width = Length::Auto;
        used.max_width = None;
        used.border_box = false;
        used.legacy_align = None;
        used.padding = padding.map(|n| Length::Px(n as f32 / self.zoom));
        used.border_width = border.map(|n| Length::Px(n as f32 / self.zoom));
        let vertical = padding[0] + padding[2] + border[0] + border[2];
        (used.height, used.min_height, used.max_height) = self.used_heights(original, None, vertical);
        std::sync::Arc::new(used)
    }

    /// A separate-border table subset: shared non-spanning columns, intrinsic
    /// widths, percentage hints and one paint pass per cell. Consecutive cells
    /// may generate an anonymous row. Span resolution, collapsed borders and
    /// anonymous cells around ordinary non-table children remain unsupported.
    pub(super) fn table(
        &mut self,
        index: usize,
        style: &Style,
        link: Option<usize>,
        depth: usize,
        width: i32,
    ) -> Vec<(usize, ClientBox)> {
        let rows = self.table_rows(index);
        if rows.is_empty() {
            for &child in self.layout_children(index) {
                if self.styles[child].display_alias != Some("table-caption") {
                    self.walk(child, link, depth + 1);
                }
            }
            return Vec::new();
        }
        self.table_with_rows(index, style, link, depth, width, rows)
    }

    /// The rows are laid out apart from the way through elements without rows,
    /// which nest without the stack that rows take.
    #[inline(never)]
    fn table_with_rows(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize, width: i32, rows: Vec<TableRow>) -> Vec<(usize, ClientBox)> {
        let columns = self.table_columns(&rows, depth);
        let gaps = style
            .border_spacing.clone()
            .map(|v| self.length(v, 0, style).unwrap_or(0).max(0));
        let edges = gaps[0].saturating_mul(columns.len() as i32 + 1);
        let room = width.saturating_sub(edges).max(0);
        let widths = Self::table_column_widths(&columns, room);
        let left = self.flow.left;
        self.flow.y = self.flow.y.saturating_add(gaps[1]).min(MAX_HEIGHT);
        let row_width = (width - 2 * gaps[0]).max(0);
        // From right to left the first column is the rightmost one.
        let mut columns_at = Vec::with_capacity(widths.len());
        let mut before = 0_i32;
        for &column in &widths {
            columns_at.push(if style.spacing_rtl { row_width.saturating_sub(before).saturating_sub(column) } else { before });
            before = before.saturating_add(column + gaps[0]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        }
        let mut group_extents: HashMap<usize, (i32, i32)> = HashMap::new();
        for row in rows {
            if self.finished() {
                break;
            }
            self.visits += 1;
            let top = self.flow.y;
            let start = self.mark();
            let row_style = row.node.map(|node| self.styles[node].clone());
            // Internal backgrounds cover originating cells, not the spacing
            // or missing-cell slots. Emit lower layers before any cell paint,
            // then give each fragment the final shared row height.
            let mut layers = Vec::new();
            let mut ancestor = Some(row.parent);
            for _ in 0..self.parents.len() {
                let Some(parent) = ancestor else { break };
                if parent == index { break; }
                if self.styles[parent].display == Display::TableRowGroup {
                    if let Some(color) = self.styles[parent].background {
                        layers.push((parent, color));
                    }
                }
                ancestor = self.parents[parent];
            }
            layers.reverse();
            if let Some(node) = row.node {
                if let Some(color) = self.styles[node].background {
                    layers.push((node, color));
                }
            }
            let cells = columns_at.iter().copied().zip(widths.iter().copied()).take(row.cells.len()).collect();
            let drawing = self.row_drawing(layers, cells);
            if let Some(node) = row.node {
                if let Some(id) = self.anchor_label(node) {
                    self.anchor(node, id, top);
                }
            }
            let mut height = row_style.as_ref()
                .and_then(|style| self.length(style.height.clone(), 0, style))
                .unwrap_or(0)
                .max(0);
            let mut placed = Vec::new();
            for (column, node) in row.cells.into_iter().enumerate() {
                let x = (left + gaps[0]).saturating_add(columns_at[column]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
                let original = self.styles[node].clone();
                let padding = self.edges(original.padding.clone(), width, &original, false);
                let border = self.border(&original, width);
                let vertical = padding[0] + padding[2] + border[0] + border[2];
                let used = self.table_cell_style(&original, padding, border, widths[column]);
                let minimum_line_height = self.line_metrics(&used);
                let prior = std::mem::replace(
                    &mut self.flow,
                    Flow::new(
                        x,
                        x + widths[column].max(1),
                        top,
                        used.align,
                        used.white_space,
                        minimum_line_height,
                    ).with_direction_of(&used),
                );
                self.styles[node] = used;
                self.walk(node, link, depth + 2);
                self.finish_line(false, 0);
                // Cell height is a content minimum, not a clipping block height.
                // Include nested table wrappers (and their bottom captions) in
                // the shared row before stretching cell decorations.
                let natural = self.boxes.get(node)
                    .map_or(0, |b| b.natural_height.saturating_add(vertical));
                let cell_height = (self.flow.y - top).max(natural).max(0);
                // The height property of a cell counts for the row, not for
                // the box that stands in it.
                // https://www.w3.org/TR/CSS22/tables.html#height-layout
                let place = line_boxes::CellPlace::of(&original);
                // Without a line the cell stands on the end of its content.
                let base = if place == line_boxes::CellPlace::Baseline {
                    self.cell_baseline(node, top, natural - padding[2] - border[2])
                } else { 0 };
                self.styles[node] = original;
                self.flow = prior;
                height = height.max(cell_height);
                placed.push((node, natural, vertical, place, base));
            }
            // The first lines of these cells share the baseline of the row.
            let on_baseline = || placed.iter().filter(|cell| cell.3 == line_boxes::CellPlace::Baseline);
            let row_base = on_baseline().map(|cell| cell.4).max().unwrap_or(0);
            let below = on_baseline().map(|cell| cell.1 - cell.4).max().unwrap_or(0);
            height = height.max(row_base.saturating_add(below));
            for (node, natural, vertical, place, base) in placed {
                let extra = (height - natural).max(0);
                let offset = match place {
                    line_boxes::CellPlace::Top => 0,
                    line_boxes::CellPlace::Middle => extra / 2,
                    line_boxes::CellPlace::Bottom => extra,
                    line_boxes::CellPlace::Baseline => row_base - base,
                };
                // Stretch only the cell's border/background; its contents keep
                // their measured height and move together for vertical alignment.
                if let Some(mut content) = self.spans[node] {
                    if self.boxes.get(node).is_some() {
                        content.end.boxes =
                            content.end.boxes.saturating_sub(1).max(content.start.boxes);
                        if self.anchor_label(node).is_some() {
                            content.start.leaves.anchors += 1;
                        }
                        self.move_span(content, 0, offset);
                    }
                    self.resize_box(node, (height - vertical).max(0), depth + 1);
                }
            }
            self.boxes.push(BoxKind::TableRow, row.node, start.boxes, BoxRecord {
                x: left + gaps[0], y: top, width: row_width, height, natural_height: height, ..Default::default()
            }, drawing);
            if let Some(node) = row.node {
                self.spans[node] = Some(Span {
                    start,
                    end: self.mark(),
                });
                if row_style.as_ref().is_some_and(|style| style.position == Position::Relative) {
                    self.relatives.push(node);
                }
            }
            // Group geometry spans its rows, independently of the cell-area
            // background fragments. Include spacing between those rows but not
            // the gaps to adjacent groups. Stop at this table so nested tables
            // cannot contribute their own rows to an outer group's bounds.
            let mut ancestor = Some(row.parent);
            for _ in 0..self.parents.len() {
                let Some(parent) = ancestor else { break };
                if parent == index {
                    break;
                }
                if self.styles[parent].display == Display::TableRowGroup {
                    let extent = group_extents.entry(parent).or_insert((top, top + height));
                    extent.0 = extent.0.min(top);
                    extent.1 = extent.1.max(top + height);
                }
                ancestor = self.parents[parent];
            }
            self.flow.y = top
                .saturating_add(height)
                .saturating_add(gaps[1])
                .min(MAX_HEIGHT);
            self.flow.x = left;
        }
        group_extents.into_iter().map(|(node, (top, bottom))| (node, ClientBox {
            width: row_width,
            height: (bottom - top).max(0),
            ..ClientBox::default()
        })).collect()
    }
}
