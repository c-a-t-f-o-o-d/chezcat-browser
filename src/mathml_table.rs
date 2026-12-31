//! Tables. Columns take the width of their widest cell, rows align their
//! baselines, and the table is centered on the math axis.
use super::{Formula, Frame, Stretch};
use crate::css::{Align, Display};

const MAX_COLUMNS: usize = 1_000;

struct Cell { frame: Frame, node: Option<usize>, row: usize, column: usize, rows: usize, columns: usize, align: Align, padding: [f64; 4], border: [f64; 4] }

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

    /// The alignment list of older documents, from the cell, row or table.
    fn column_align(&self, nodes: [Option<usize>; 3], column: usize) -> Option<Align> {
        nodes.into_iter().flatten().find_map(|node| {
            let list = self.doc.attr(node, "columnalign")?;
            let word = list.split_ascii_whitespace().take(column + 1).last()?;
            Some(match word { "left" => Align::Left, "right" => Align::Right, _ => Align::Center })
        })
    }

    pub(super) fn table(&mut self, node: usize) -> Frame {
        let rows = self.children(node);
        let mut cells: Vec<Cell> = Vec::new();
        // Rows still covered in each column by a cell from above.
        let mut covered: Vec<usize> = Vec::new();
        for (row, &line) in rows.iter().enumerate() {
            let is_row = matches!(self.tag(line), "mtr" | "mlabeledtr");
            let mut list = if is_row { self.children(line) } else { vec![line] };
            if self.tag(line) == "mlabeledtr" && !list.is_empty() { list.remove(0); }
            let mut column = 0;
            for cell in list {
                while covered.get(column).is_some_and(|rows| *rows > 0) { column += 1; }
                if column >= MAX_COLUMNS { break; }
                let real = self.tag(cell) == "mtd";
                let (rows_wide, columns) = if real {
                    (self.row_span(cell, rows.len() - row), self.column_span(cell).min(MAX_COLUMNS - column))
                } else { (1, 1) };
                let style = self.style(cell);
                let frame = if real {
                    let children = self.children(cell);
                    self.row(cell, &children, Stretch::None)
                } else { self.frame(cell, Stretch::None) };
                let [_, border, padding] = if real { self.edges(style) } else { [[0.0; 4]; 3] };
                let align = self.column_align([Some(cell), is_row.then_some(line), Some(node)], column).unwrap_or(style.align);
                if covered.len() < column + columns { covered.resize(column + columns, 0); }
                for left in &mut covered[column..column + columns] { *left = rows_wide; }
                cells.push(Cell { frame, node: real.then_some(cell), row, column, rows: rows_wide, columns, align, padding, border });
                column += columns;
            }
            for left in &mut covered { *left = left.saturating_sub(1); }
        }
        let inner = |cell: &Cell, side: usize| cell.padding[side] + cell.border[side];
        let style = self.style(node);
        let gap = style.border_spacing.clone().map(|value| value.resolve(0.0, style.font_size, style.root_font_size).map_or(0.0, |value| f64::from(value.max(0.0)) * self.zoom));
        // The size that rules ask of a cell or row. Content is never cut.
        let asked = |node: Option<usize>, vertical: bool, natural: f64| node.map_or(natural, |node| self.fixed(self.style(node), vertical, natural).max(natural));
        let mut widths = vec![0.0f64; covered.len()];
        let mut lines = vec![[0.0f64; 2]; rows.len()];
        cells.sort_by_key(|cell| cell.columns);
        for cell in &cells {
            let need = asked(cell.node, false, cell.frame.width) + inner(cell, 1) + inner(cell, 3);
            let span = &mut widths[cell.column..cell.column + cell.columns];
            let missing = (need - span.iter().sum::<f64>() - gap[0] * (cell.columns - 1) as f64).max(0.0) / cell.columns as f64;
            for width in span { *width += missing; }
            let line = &mut lines[cell.row];
            line[0] = line[0].max(cell.frame.ascent + inner(cell, 0));
            if cell.rows == 1 {
                let natural = cell.frame.ascent + cell.frame.descent;
                line[1] = line[1].max(cell.frame.descent + inner(cell, 2) + asked(cell.node, true, natural) - natural);
            }
        }
        for (line, &row) in lines.iter_mut().zip(&rows) {
            if self.tag(row) == "mtr" { line[1] = asked(Some(row), true, line[0] + line[1]) - line[0]; }
        }
        for cell in cells.iter().filter(|cell| cell.rows > 1) {
            let end = cell.row + cell.rows;
            let height = lines[cell.row..end].iter().flatten().sum::<f64>() + gap[1] * (cell.rows - 1) as f64;
            let natural = cell.frame.ascent + cell.frame.descent;
            let need = lines[cell.row][0] + cell.frame.descent + inner(cell, 2) + asked(cell.node, true, natural) - natural;
            lines[end - 1][1] += (need - height).max(0.0);
        }
        let around = |count: usize, gap: f64| if count > 0 { gap * (count + 1) as f64 } else { 0.0 };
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
            let mut at = gap;
            let mut starts = vec![at];
            for size in sizes { at += size + gap; starts.push(at); }
            starts
        };
        let columns = starts(&mut widths.iter().copied(), gap[0]);
        let tops = starts(&mut lines.iter().map(|line| line[0] + line[1]), gap[1]);
        let width = if widths.is_empty() { self.fixed(style, false, 0.0) } else { columns[widths.len()] };
        let height = if rows.is_empty() { 0.0 } else { tops[rows.len()] };
        let axis = self.metrics(style).axis();
        let top = -(height / 2.0 + axis);
        let rtl = self.rtl(node);
        let mut items = Vec::new();
        for (row, &line) in rows.iter().enumerate() {
            let style = self.style(line);
            if self.tag(line) == "mtr" && style.display != Display::None {
                let (width, height) = (width - 2.0 * gap[0], lines[row][0] + lines[row][1]);
                let mut frame = self.decoration(style, [0.0; 4], width, 0.0, height);
                frame.marks.insert(0, self.part(line, [0.0; 4], [0.0; 4], width, 0.0, height));
                self.movable(line, &mut frame);
                items.push((frame, gap[0], top + tops[row]));
            }
        }
        for mut cell in cells {
            // The cells of a moved row go with it.
            let moved = [cell.node, Some(rows[cell.row]).filter(|&row| matches!(self.tag(row), "mtr" | "mlabeledtr"))];
            for node in moved.into_iter().flatten() { self.movable(node, &mut cell.frame); }
            let (left, right) = (columns[cell.column], columns[cell.column + cell.columns] - gap[0]);
            let y = top + tops[cell.row] + lines[cell.row][0];
            if let Some(node) = cell.node {
                let full = tops[cell.row + cell.rows] - tops[cell.row] - gap[1];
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
        let mut frame = Frame::compose(items, width, rtl);
        frame.ascent = -top;
        frame.descent = height + top;
        frame.ink = Some([frame.ascent, frame.descent]);
        frame
    }
}
