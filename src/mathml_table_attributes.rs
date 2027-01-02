//! Attributes of tables that MathML Core leaves out and older documents use.
//! https://www.w3.org/TR/MathML3/chapter3.html#presm.tabmat
use super::super::font::Constant;
use super::super::{Formula, Ink, Mark, MAX_MARKS};
use crate::css::{Align, Length};

/// How a cell stands in its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowAlign { Top, Bottom, Center, Baseline, Axis }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line { None, Solid, Dashed }

/// A list with one word for each row, column or gap. The last one repeats.
struct Words<'a>(Vec<&'a str>);

impl<'a> Words<'a> {
    fn new(text: Option<&'a str>) -> Option<Self> {
        let words: Vec<_> = text?.split_ascii_whitespace().collect();
        (!words.is_empty()).then_some(Self(words))
    }
    fn at(&self, index: usize) -> &'a str { self.0[index.min(self.0.len() - 1)] }
}

fn line(word: &str) -> Line {
    match word { "solid" => Line::Solid, "dashed" => Line::Dashed, _ => Line::None }
}

/// The alignments that one element lists. The lists of a table and a row are
/// read once for all of their cells.
pub(super) struct Aligns<'a> { columns: Option<Words<'a>>, rows: Option<Words<'a>> }

/// How a cell or label is aligned in its column. The nearest element with a
/// list wins, and an unknown word is the usual value.
pub(super) fn column_align(nearest: [Option<&Aligns>; 3], column: usize) -> Option<Align> {
    nearest.into_iter().flatten().find_map(|aligns| aligns.columns.as_ref()).map(|words| match words.at(column) {
        "left" => Align::Left,
        "right" => Align::Right,
        _ => Align::Center,
    })
}

pub(super) fn row_align(nearest: [Option<&Aligns>; 3], row: usize) -> RowAlign {
    nearest.into_iter().flatten().find_map(|aligns| aligns.rows.as_ref()).map_or(RowAlign::Baseline, |words| match words.at(row) {
        "top" => RowAlign::Top,
        "bottom" => RowAlign::Bottom,
        "center" => RowAlign::Center,
        "axis" => RowAlign::Axis,
        _ => RowAlign::Baseline,
    })
}

/// What the attributes of one table say about its gaps and lines.
pub(super) struct Gaps<'a> {
    rows: Option<Vec<Option<f64>>>,
    columns: Option<Vec<Option<f64>>>,
    row_lines: Option<Words<'a>>,
    column_lines: Option<Words<'a>>,
    frame: Line,
    /// Between the cells and the frame, on the sides and above and below.
    around: [Option<f64>; 2],
    /// The thickness of every line.
    pub(super) line: f64,
}

/// A named space of older documents, in parts of an em.
fn named_space(word: &str) -> Option<f64> {
    let (sign, word) = word.strip_prefix("negative").map_or((1.0, word), |rest| (-1.0, rest));
    let size = ["veryverythin", "verythin", "thin", "medium", "thick", "verythick", "veryverythick"]
        .iter().position(|name| word.strip_suffix("mathspace") == Some(name))?;
    Some(sign * (size + 1) as f64 / 18.0)
}

impl<'a> Gaps<'a> {
    pub(super) fn new(formula: &Formula<'a>, table: usize) -> Self {
        let doc = formula.doc;
        let length = |word: &str| formula.list_length(table, word);
        // A word that is no length leaves the usual space.
        let lengths = |name| Words::new(doc.attr(table, name)).map(|words| words.0.into_iter().map(length).collect::<Vec<_>>());
        let frame = doc.attr(table, "frame").map_or(Line::None, |word| line(word.trim_ascii()));
        let around = if frame == Line::None { None } else { lengths("framespacing") };
        Self { rows: lengths("rowspacing"), columns: lengths("columnspacing"), frame,
            row_lines: Words::new(doc.attr(table, "rowlines")), column_lines: Words::new(doc.attr(table, "columnlines")),
            around: around.map_or([None; 2], |around| [around[0], around[around.len().min(2) - 1]]),
            line: formula.metrics(formula.style(table)).px(Constant::FractionRuleThickness).max(formula.zoom).round() }
    }

    /// The room that the frame takes on each side.
    pub(super) fn rim(&self) -> f64 { if self.frame == Line::None { 0.0 } else { self.line } }

    /// The padding of a cell at these rows and columns. Attributes replace only
    /// the space that a cell has without style rules.
    pub(super) fn padding(&self, style: &crate::css::Style, usual: [f64; 4], [top, bottom]: [usize; 2], [left, right]: [usize; 2], [rows, columns]: [usize; 2]) -> [f64; 4] {
        let between = |gaps: &Option<Vec<Option<f64>>>, gap: usize| gaps.as_ref().and_then(|gaps| gaps[gap.min(gaps.len() - 1)]).map(|gap| gap.max(0.0) / 2.0);
        let wanted = [
            if top == 0 { self.around[1] } else { between(&self.rows, top - 1) },
            if right >= columns { self.around[0] } else { between(&self.columns, right - 1) },
            if bottom >= rows { self.around[1] } else { between(&self.rows, bottom - 1) },
            if left == 0 { self.around[0] } else { between(&self.columns, left - 1) },
        ];
        let plain = crate::css::MATH_CELL_PADDING;
        std::array::from_fn(|side| wanted[side].filter(|_| style.padding[side] == plain[side]).unwrap_or(usual[side]))
    }

    pub(super) fn has_lines(&self) -> bool { self.frame != Line::None || self.row_lines.is_some() || self.column_lines.is_some() }
}

/// The places of the rows and columns of a laid out table.
pub(super) struct Grid<'a> {
    /// The start of each column and row, and one after the last.
    pub(super) columns: &'a [f64],
    pub(super) rows: &'a [f64],
    pub(super) gap: [f64; 2],
    pub(super) width: f64,
    pub(super) height: f64,
}

/// A cell that covers more than one row or column.
pub(super) struct Span { pub(super) row: usize, pub(super) column: usize, pub(super) rows: usize, pub(super) columns: usize }

impl<'a> Formula<'a> {
    /// A length of a list in an attribute of a table.
    fn list_length(&self, table: usize, word: &str) -> Option<f64> {
        let word = word.to_ascii_lowercase();
        if let Some(part) = named_space(&word) { return Some(part * self.metrics(self.style(table)).size); }
        self.measured(table, &word).filter(|value| value.percent.is_none()).map(|value| value.px)
    }

    pub(super) fn aligns(&self, node: usize) -> Aligns<'a> {
        Aligns { columns: Words::new(self.doc.attr(node, "columnalign")), rows: Words::new(self.doc.attr(node, "rowalign")) }
    }

    /// Whether labels stand before the first column, and their distance.
    pub(super) fn labels(&self, table: usize) -> (bool, f64) {
        let left = self.doc.attr(table, "side").is_some_and(|side| matches!(side.trim_ascii(), "left" | "leftoverlap"));
        let space = self.doc.attr(table, "minlabelspacing").and_then(|word| self.list_length(table, word.trim_ascii()));
        (left != self.rtl(table), space.map_or(0.8 * self.metrics(self.style(table)).size, |space| space.max(0.0)))
    }

    /// The lines between rows and columns, which stop at cells that cover both
    /// sides, and the frame. Places count from the top left corner.
    pub(super) fn table_lines(&mut self, table: usize, gaps: &Gaps, grid: &Grid, spans: &[Span]) -> Vec<Mark> {
        let mut marks = Vec::new();
        let Some(color) = self.color(self.style(table)).filter(|_| gaps.has_lines()) else { return marks };
        let (rows, columns) = (grid.rows.len() - 1, grid.columns.len() - 1);
        if rows == 0 || columns == 0 { return marks; }
        let size = gaps.line;
        let mut budget = MAX_MARKS.saturating_sub(self.marks);
        let mut put = |kind: Line, x: f64, y: f64, width: f64, height: f64| {
            let length = width.max(height);
            if kind == Line::None || length <= 0.0 { return; }
            // Dashes are three times as long as the line is thick. There is one
            // at each end, and the gaps between them share what is left.
            let dash = 3.0 * size;
            let count = if kind == Line::Solid || length <= dash { 1.0 } else { (((length - dash) / (2.0 * dash)).round() + 1.0).clamp(2.0, 500.0) };
            if count as usize > budget { return; }
            budget -= count as usize;
            let dash = if count == 1.0 { length } else { dash };
            for index in 0..count as usize {
                let at = if count == 1.0 { 0.0 } else { (length - dash) * index as f64 / (count - 1.0) };
                let (x, y, width, height) = if width >= height { (x + at, y, dash, height) } else { (x, y + at, width, dash) };
                marks.push(Mark { ink: Ink::Rule { width, height }, x, y, color });
            }
        };
        // A boundary lies in the middle of the gap before a row or column, and
        // at the rim for the first and last one.
        let rim = gaps.rim();
        let across = |index: usize| if index == 0 { rim } else if index >= columns { grid.width - rim } else { grid.columns[index] - grid.gap[0] / 2.0 };
        let down = |index: usize| if index == 0 { rim } else if index >= rows { grid.height - rim } else { grid.rows[index] - grid.gap[1] / 2.0 };
        let mut next = spans.iter().peekable();
        // For each column, how many more rows a cell covers below this one,
        // and for each boundary after a column, how many rows cross it.
        let (mut below, mut crossed) = (vec![0usize; columns], vec![0usize; columns]);
        let mut starts = vec![0usize; columns];
        for row in 0..rows {
            while let Some(span) = next.next_if(|span| span.row == row) {
                let end = (span.column + span.columns).min(columns);
                for left in &mut below[span.column..end] { *left = span.rows; }
                for left in &mut crossed[span.column..end.max(span.column + 1) - 1] { *left = span.rows; }
            }
            if let Some(words) = &gaps.column_lines {
                for column in 0..columns.saturating_sub(1) {
                    let (open, more) = (crossed[column] > 0, row + 1 < rows);
                    if open || !more {
                        let (from, to) = (starts[column], if open { row } else { rows });
                        if to > from { put(line(words.at(column)), across(column + 1) - size / 2.0, down(from), size, down(to) - down(from)); }
                        starts[column] = row + 1;
                    }
                }
            }
            for left in below.iter_mut().chain(&mut crossed) { *left = left.saturating_sub(1); }
            if let Some(words) = gaps.row_lines.as_ref().filter(|_| row + 1 < rows) {
                let kind = line(words.at(row));
                let mut from = 0;
                while kind != Line::None && from < columns {
                    if below[from] > 0 { from += 1; continue; }
                    let to = (from..columns).find(|&column| below[column] > 0).unwrap_or(columns);
                    put(kind, across(from), down(row + 1) - size / 2.0, across(to) - across(from), size);
                    from = to;
                }
            }
        }
        for (x, y, width, height) in [(0.0, 0.0, grid.width, size), (0.0, grid.height - size, grid.width, size),
            (0.0, 0.0, size, grid.height), (grid.width - size, 0.0, size, grid.height)] { put(gaps.frame, x, y, width, height); }
        self.marks += marks.len();
        marks
    }
}

/// Whether the padding is the usual one of a cell, on the left and right.
pub(super) fn plain_sides(padding: &[Length; 4]) -> bool {
    let plain = crate::css::MATH_CELL_PADDING;
    padding[1] == plain[1] && padding[3] == plain[3]
}
