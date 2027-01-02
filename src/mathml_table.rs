//! Tables. Columns take the width of their widest cell, rows align their
//! baselines, and the table is centered on the math axis. Labels of rows stand
//! beside the table.
#[path = "mathml_table_attributes.rs"]
mod attributes;

use attributes::{Aligns, Gaps, Grid, RowAlign, Span};
use super::{Formula, Frame, Stretch};
use crate::css::{Align, Display};

const MAX_COLUMNS: usize = 1_000;

struct Cell { frame: Frame, node: Option<usize>, row: usize, column: usize, rows: usize, columns: usize, align: Align, row_align: RowAlign, drop: f64, padding: [f64; 4], border: [f64; 4] }

impl Cell {
    /// The content with its padding and border above and below the baseline,
    /// for a baseline that is lower than the one of the row by `drop`.
    fn reach(&self) -> [f64; 2] {
        [self.frame.ascent + self.padding[0] + self.border[0] - self.drop, self.frame.descent + self.padding[2] + self.border[2] + self.drop]
    }
    fn on_baseline(&self) -> bool { matches!(self.row_align, RowAlign::Baseline | RowAlign::Axis) }
}

impl Formula<'_> {
    /// The leading digits of a span attribute, as HTML reads them.
    fn span(&self, node: usize, name: &str) -> Option<usize> {
        let text = self.doc.attr(node, name)?.trim_ascii_start();
        let text = text.strip_prefix('+').unwrap_or(text);
        let digits = &text[..text.bytes().take_while(u8::is_ascii_digit).count()];
        if digits.is_empty() { None } else { Some(digits.parse().unwrap_or(usize::MAX)) }
    }

    fn column_span(&self, cell: usize) -> usize {
        self.span(cell, "columnspan").or_else(|| self.span(cell, "colspan")).filter(|span| *span > 0).unwrap_or(1).min(MAX_COLUMNS)
    }

    /// A row span of zero reaches the last row.
    fn row_span(&self, cell: usize, left: usize) -> usize {
        self.span(cell, "rowspan").map_or(1, |span| if span == 0 { left } else { span }).min(left)
    }

    /// Lay out one cell. Its alignments come from the nearest of itself, its
    /// row and its table, which for the columns of a label is no table.
    fn cell(&mut self, cell: usize, [line, columns, rows]: [Option<&Aligns>; 3], [row, column]: [usize; 2], [down, across]: [usize; 2], axis: f64) -> Cell {
        let real = self.tag(cell) == "mtd";
        let style = self.style(cell);
        let frame = if real {
            let children = self.children(cell);
            self.row(cell, &children, Stretch::None)
        } else { self.frame(cell, Stretch::None) };
        let [_, border, padding] = if real { self.edges(style) } else { [[0.0; 4]; 3] };
        let own = self.aligns(cell);
        let align = attributes::column_align([Some(&own), line, columns], column).unwrap_or(style.align);
        let row_align = attributes::row_align([Some(&own), line, rows], row);
        // Equal axes put a cell with larger text lower.
        let drop = if row_align == RowAlign::Axis { self.metrics(style).axis() - axis } else { 0.0 };
        Cell { frame, node: real.then_some(cell), row, column, rows: down, columns: across, align, row_align, drop, padding, border }
    }

    pub(super) fn table(&mut self, node: usize) -> Frame {
        let rows = self.children(node);
        let (gaps, aligns) = (Gaps::new(self, node), self.aligns(node));
        let axis = self.metrics(self.style(node)).axis();
        let (mut cells, mut labels): (Vec<Cell>, Vec<Cell>) = (Vec::new(), Vec::new());
        // Rows still covered in each column by a cell from above.
        let mut covered: Vec<usize> = Vec::new();
        for (row, &line) in rows.iter().enumerate() {
            let is_row = matches!(self.tag(line), "mtr" | "mlabeledtr");
            let mut list = if is_row { self.children(line) } else { vec![line] };
            let row_aligns = is_row.then(|| self.aligns(line));
            if self.tag(line) == "mlabeledtr" && !list.is_empty() {
                // The label is no part of the columns.
                let label = list.remove(0);
                labels.push(self.cell(label, [row_aligns.as_ref(), None, Some(&aligns)], [row, 0], [1, 1], axis));
            }
            let mut column = 0;
            for cell in list {
                while covered.get(column).is_some_and(|rows| *rows > 0) { column += 1; }
                if column >= MAX_COLUMNS { break; }
                let real = self.tag(cell) == "mtd";
                let (rows_wide, columns) = if real {
                    (self.row_span(cell, rows.len() - row), self.column_span(cell).min(MAX_COLUMNS - column))
                } else { (1, 1) };
                if covered.len() < column + columns { covered.resize(column + columns, 0); }
                for left in &mut covered[column..column + columns] { *left = rows_wide; }
                cells.push(self.cell(cell, [row_aligns.as_ref(), Some(&aligns), Some(&aligns)], [row, column], [rows_wide, columns], axis));
                column += columns;
            }
            for left in &mut covered { *left = left.saturating_sub(1); }
        }
        // Older attributes set the space between the cells.
        let size = [rows.len(), covered.len()];
        for cell in &mut cells {
            let Some(node) = cell.node else { continue };
            cell.padding = gaps.padding(self.style(node), cell.padding, [cell.row, cell.row + cell.rows], [cell.column, cell.column + cell.columns], size);
        }
        for label in &mut labels {
            let Some(node) = label.node else { continue };
            label.padding = gaps.padding(self.style(node), label.padding, [label.row, label.row + 1], [usize::MAX, 1], [rows.len(), usize::MAX]);
            if attributes::plain_sides(&self.style(node).padding) { (label.padding[1], label.padding[3]) = (0.0, 0.0); }
        }
        let inner = |cell: &Cell, side: usize| cell.padding[side] + cell.border[side];
        let style = self.style(node);
        let gap = style.border_spacing.clone().map(|value| value.resolve(0.0, style.font_size, style.root_font_size).map_or(0.0, |value| f64::from(value.max(0.0)) * self.zoom));
        // The size that rules ask of a cell or row. Content is never cut.
        let asked = |node: Option<usize>, vertical: bool, natural: f64| node.map_or(natural, |node| self.fixed(self.style(node), vertical, natural).max(natural));
        let mut widths = vec![0.0f64; covered.len()];
        let mut lines = vec![[0.0f64; 2]; rows.len()];
        let spans: Vec<Span> = cells.iter().filter(|cell| cell.rows > 1 || cell.columns > 1)
            .map(|cell| Span { row: cell.row, column: cell.column, rows: cell.rows, columns: cell.columns }).collect();
        cells.sort_by_key(|cell| cell.columns);
        for cell in &cells {
            let need = asked(cell.node, false, cell.frame.width) + inner(cell, 1) + inner(cell, 3);
            let span = &mut widths[cell.column..cell.column + cell.columns];
            let missing = (need - span.iter().sum::<f64>() - gap[0] * (cell.columns - 1) as f64).max(0.0) / cell.columns as f64;
            for width in span { *width += missing; }
        }
        // First the cells that stand on the baseline of their row, then the
        // others, which add their height below it.
        for cell in cells.iter().chain(&labels).filter(|cell| cell.on_baseline()) {
            let (line, [above, below]) = (&mut lines[cell.row], cell.reach());
            line[0] = line[0].max(above);
            if cell.rows == 1 {
                let natural = cell.frame.ascent + cell.frame.descent;
                line[1] = line[1].max(below + asked(cell.node, true, natural) - natural);
            }
        }
        for cell in cells.iter().chain(&labels).filter(|cell| !cell.on_baseline() && cell.rows == 1) {
            let line = &mut lines[cell.row];
            line[1] = line[1].max(asked(cell.node, true, cell.frame.ascent + cell.frame.descent) + inner(cell, 0) + inner(cell, 2) - line[0]);
        }
        for (line, &row) in lines.iter_mut().zip(&rows) {
            if matches!(self.tag(row), "mtr" | "mlabeledtr") { line[1] = asked(Some(row), true, line[0] + line[1]) - line[0]; }
        }
        for cell in cells.iter().filter(|cell| cell.rows > 1) {
            let end = cell.row + cell.rows;
            let height = lines[cell.row..end].iter().flatten().sum::<f64>() + gap[1] * (cell.rows - 1) as f64;
            let natural = cell.frame.ascent + cell.frame.descent;
            let need = asked(cell.node, true, natural) - natural
                + if cell.on_baseline() { lines[cell.row][0] + cell.reach()[1] } else { natural + inner(cell, 0) + inner(cell, 2) };
            lines[end - 1][1] += (need - height).max(0.0);
        }
        let rim = gaps.rim();
        let around = |count: usize, gap: f64| if count > 0 { gap * (count + 1) as f64 + 2.0 * rim } else { 0.0 };
        // Extra width goes to the columns by their size, extra height to all rows.
        let natural = widths.iter().sum::<f64>() + around(widths.len(), gap[0]);
        let extra = asked(Some(node), false, natural) - natural;
        let sum: f64 = widths.iter().sum();
        let count = widths.len() as f64;
        for width in &mut widths { *width += extra * if sum > 0.0 { *width / sum } else { 1.0 / count }; }
        let natural = lines.iter().flatten().sum::<f64>() + around(lines.len(), gap[1]);
        let extra = asked(Some(node), true, natural) - natural;
        let count = lines.len() as f64;
        for line in &mut lines { line[1] += extra / count; }
        // Each start is one gap after the end of the item before it.
        let starts = |sizes: &mut dyn Iterator<Item = f64>, gap: f64| {
            let mut at = gap + rim;
            let mut starts = vec![at];
            for size in sizes { at += size + gap; starts.push(at); }
            starts
        };
        let columns = starts(&mut widths.iter().copied(), gap[0]);
        let tops = starts(&mut lines.iter().map(|line| line[0] + line[1]), gap[1]);
        let width = if widths.is_empty() { self.fixed(style, false, 0.0) } else { columns[widths.len()] + rim };
        let height = if rows.is_empty() { 0.0 } else { tops[rows.len()] + rim };
        let top = -(height / 2.0 + axis);
        let rtl = self.rtl(node);
        let mut items = Vec::new();
        for (row, &line) in rows.iter().enumerate() {
            let style = self.style(line);
            if matches!(self.tag(line), "mtr" | "mlabeledtr") && style.display != Display::None {
                let (width, height) = (width - 2.0 * (gap[0] + rim), lines[row][0] + lines[row][1]);
                let mut frame = self.decoration(style, [0.0; 4], width, 0.0, height);
                frame.marks.insert(0, self.part(line, [0.0; 4], [0.0; 4], width, 0.0, height));
                self.movable(line, &mut frame);
                items.push((frame, gap[0] + rim, top + tops[row]));
            }
        }
        let (before, space) = self.labels(node);
        let label_width = labels.iter().map(|label| asked(label.node, false, label.frame.width) + inner(label, 1) + inner(label, 3)).fold(0.0, f64::max);
        let label_left = if before { -space - label_width } else { width + space };
        let labeled = !labels.is_empty();
        // The text keeps the order of the document, where a label comes first.
        let mut all: Vec<_> = labels.into_iter().map(|label| (label_left, label_left + label_width, label)).collect();
        all.extend(cells.into_iter().map(|cell| (columns[cell.column], columns[cell.column + cell.columns] - gap[0], cell)));
        all.sort_by_key(|(_, _, cell)| (cell.row, cell.column));
        for (left, right, mut cell) in all {
            // The cells of a moved row go with it.
            let moved = [cell.node, Some(rows[cell.row]).filter(|&row| matches!(self.tag(row), "mtr" | "mlabeledtr"))];
            for node in moved.into_iter().flatten() { self.movable(node, &mut cell.frame); }
            let full = tops[cell.row + cell.rows] - tops[cell.row] - gap[1];
            let spare = full - cell.frame.ascent - cell.frame.descent - inner(&cell, 0) - inner(&cell, 2);
            let y = top + tops[cell.row] + match cell.row_align {
                RowAlign::Baseline | RowAlign::Axis => lines[cell.row][0] + cell.drop,
                RowAlign::Top => inner(&cell, 0) + cell.frame.ascent,
                RowAlign::Center => inner(&cell, 0) + cell.frame.ascent + spare / 2.0,
                RowAlign::Bottom => inner(&cell, 0) + cell.frame.ascent + spare,
            };
            if let Some(node) = cell.node {
                let mut frame = self.decoration(self.style(node), cell.border, right - left, 0.0, full);
                frame.marks.insert(0, self.part(node, cell.border, cell.padding, right - left, 0.0, full));
                for node in moved.into_iter().flatten() { self.movable(node, &mut frame); }
                items.push((frame, left, top + tops[cell.row]));
            }
            let spare = (right - left - cell.frame.width - inner(&cell, 1) - inner(&cell, 3)).max(0.0);
            let shift = match cell.align { Align::Left | Align::Justify => 0.0, Align::Center => spare / 2.0, Align::Right => spare };
            // Physical sides swap when the columns run from right to left.
            let x = if rtl { spare - shift + inner(&cell, 1) } else { shift + inner(&cell, 3) };
            items.push((cell.frame, left + x, y));
        }
        let grid = Grid { columns: &columns, rows: &tops, gap, width, height };
        let marks = self.table_lines(node, &gaps, &grid, &spans);
        if !marks.is_empty() {
            let mut frame = Frame { width, marks, ..Frame::default() };
            if rtl { frame.flip(); }
            items.push((frame, 0.0, top));
        }
        let width = if labeled {
            if before { for item in &mut items { item.1 += space + label_width; } }
            width + space + label_width
        } else { width };
        let mut frame = Frame::compose(items, width, rtl);
        frame.ascent = -top;
        frame.descent = height + top;
        frame.ink = Some([frame.ascent, frame.descent]);
        frame
    }
}
