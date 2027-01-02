//! Markers of list items outside of their item: beside its border, on the
//! baseline of its first line.
//! https://www.w3.org/TR/css-lists-3/#list-style-position-outside
//!
//! A marker with a box is laid out like a float. One that no rule changes is a
//! text alone. Both get their place when the item is complete.
use super::*;
use std::sync::Arc;

/// A marker that stands beside its item, or waits for the item to be complete.
pub(super) enum Outside {
    Text { runs: std::ops::Range<usize>, width: i32, ascent: i32, height: i32, line: (i32, i32) },
    Box { span: Span, width: i32, height: i32, baseline: i32 },
}

/// Markers stand in the order of the items that are open.
#[derive(Default)]
pub(super) struct Markers {
    open: Vec<(usize, Outside)>,
    /// The last style of an item, and that of its marker. Items of a list
    /// share theirs.
    style: Option<(Arc<Style>, Arc<Style>)>,
}

impl Engine<'_> {
    /// Whether a node is a marker that stands beside its item.
    pub(super) fn outside_marker(&self, node: usize) -> bool {
        self.styles[node].float != css::FloatSide::None && css::generated_content::is_marker(&self.doc.nodes[node])
    }

    /// The item of a marker that stands beside it.
    pub(super) fn marked_item(&self, node: usize) -> Option<usize> {
        if self.outside_marker(node) { self.parents[node] } else { None }
    }

    /// Set the text of a marker that has no box. The space at its end keeps it
    /// away from the item.
    #[inline(never)]
    pub(super) fn open_marker(&mut self, item: usize, style: &Style) {
        if style.marker_inside() || self.layout_children(item).first().is_some_and(|&first| css::generated_content::is_marker(&self.doc.nodes[first])) { return; }
        let Some(text) = self.layout.computed_properties.counter_styles().marker_of(style, || self.layout.computed_properties.ordinal(item)) else { return };
        let shared = self.styles[item].clone();
        let style = match &self.markers.style {
            Some((known, style)) if Arc::ptr_eq(known, &shared) => style.clone(),
            _ => {
                let mut own = Style::clone(&shared);
                css::marker_defaults(&mut own);
                let own = Arc::new(own);
                self.markers.style = Some((shared, own.clone()));
                own
            }
        };
        let (runs, width) = self.marker_runs(&text, &style);
        let Some(run) = self.leaves.runs.get(runs.start) else { return };
        let (ascent, height) = (run.ascent() - self.central(&style), run.thickness());
        let line = self.line_metrics(&style);
        self.markers.open.push((item, Outside::Text { runs, width, ascent, height, line }));
        self.separate(" ");
    }

    /// Lay out a marker with a box.
    pub(super) fn walk_marker(&mut self, node: usize, link: Option<usize>, depth: usize) {
        let separator = self.pending_separator;
        let lines = self.line_completions;
        let open = self.open_float(node, depth);
        self.walk(node, link, depth);
        let float::EndedFloat { width, height, span, .. } = self.end_float_flow(node, open);
        let first = self.atoms[span.start.atoms..span.end.atoms].iter().find(|atom| atom.context == Some(node));
        let baseline = first.map_or(height, |atom| self.finished_baseline(atom));
        if first.is_some() { self.separate(" "); } else { self.pending_separator = separator; }
        // Its lines are not those of the item.
        self.line_completions = lines;
        let Some(item) = self.marked_item(node) else { return };
        self.markers.open.push((item, Outside::Box { span, width, height, baseline }));
        // It leaves nothing in the line itself.
        self.last_inline_unforced = Some((node, true));
    }

    /// The marker of an item whose content is complete.
    pub(super) fn close_marker(&mut self, item: usize) -> Option<Outside> {
        if self.markers.open.last().is_none_or(|last| last.0 != item) { return None; }
        self.markers.open.pop().map(|marker| marker.1)
    }

    /// Put a marker beside the border box `whole` of its item, as x, y, width
    /// and height. `edges` are the border and the padding of each side, and
    /// `before` the atoms and the complete lines before the item. The height of
    /// the item never depends on the marker.
    #[inline(never)]
    pub(super) fn place_marker(&mut self, item: usize, style: &Style, marker: &Outside, before: [usize; 2], whole: [i32; 4], edges: [i32; 4]) {
        let [x, y, wide, _] = whole;
        let mut right = style.spacing_rtl;
        if let Some(list) = self.parents[item].filter(|_| style.marker_by_parent) {
            let turn = turn::Turn::between(self.turns.mode(item), self.turns.mode(list));
            if turn.crosses(false) { return self.place_across(item, list, style, marker, whole, edges, turn); }
            right = self.styles[list].spacing_rtl != turn.flips();
        }
        let top = y.saturating_add(edges[0]);
        let atoms = match marker { Outside::Box { span, .. } => span.end.atoms, Outside::Text { .. } => before[0] };
        let empty = self.flow.first_empty_line.filter(|(line, _)| *line == before[1].saturating_add(1)).map(|(_, baseline)| baseline);
        let baseline = empty.or_else(|| self.atoms[atoms..].iter().find(|atom| self.in_lines_of(item, atom.context)).map(|atom| self.finished_baseline(atom)))
            .unwrap_or_else(|| {
                // Without a line it stands where the first one would be.
                let (ascent, descent) = self.line_metrics(style);
                top.saturating_add(if self.mirrored { descent } else { ascent })
            });
        let (width, own) = match marker {
            Outside::Text { width, ascent, height, .. } => (*width, if self.mirrored { *height - *ascent } else { *ascent }),
            Outside::Box { width, baseline, .. } => (*width, *baseline),
        };
        self.move_marker(marker, if right { x.saturating_add(wide) } else { x.saturating_sub(width) }, baseline.saturating_sub(own));
    }

    /// The lines of the list cross those of its item, and the marker stands
    /// where a line of the list begins. Its own baseline runs another way, so
    /// its edges and its middle stand for the baselines.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn place_across(&mut self, item: usize, list: usize, style: &Style, marker: &Outside, whole: [i32; 4], edges: [i32; 4], turn: turn::Turn) {
        use css::vertical_align::AlignmentBaseline::*;
        let (width, height) = match marker {
            Outside::Text { width, line, .. } => (*width, line.0.saturating_add(line.1)),
            Outside::Box { width, height, .. } => (*width, *height),
        };
        let (size, own) = (turn.size([whole[2], whole[3]]), turn.size([width, height]));
        // A line of the list with the font of the item.
        let line = Style { writing: self.styles[list].writing, ..style.clone() };
        let (ascent, descent) = self.line_metrics(&line);
        let kind = style.dominant_baseline;
        let middle = own[1] / 2;
        // How far the edge or the middle that meets the baseline is from the
        // side under the letters.
        let met = match kind {
            Baseline if Self::meets_in_the_middle(&line) => middle,
            Baseline | Alphabetic | TextBottom | Ideographic => 0,
            Central | Mathematical | Middle | MiddleOnBaseline => middle,
            TextTop | Hanging => own[1],
        };
        let up = self.height_of(&line, kind).round() as i32;
        let top = turn.sides(&edges)[0];
        let below = self.turns.mode(list) == css::writing_mode::WritingMode::VerticalLr;
        let y = if below { top + descent + up - met } else { top + ascent - up + met - own[1] };
        let x = if self.styles[list].spacing_rtl { size[0] } else { -own[0] };
        let [x, y, ..] = turn.inverse().place([x, y, own[0], own[1]], size);
        let inside = match marker {
            Outside::Text { ascent, height, line, .. } => if self.mirrored { line.1 - (*height - *ascent) } else { line.0 - *ascent },
            Outside::Box { .. } => 0,
        };
        self.move_marker(marker, whole[0].saturating_add(x), whole[1].saturating_add(y).saturating_add(inside));
    }

    pub(super) fn move_marker(&mut self, marker: &Outside, dx: i32, dy: i32) {
        match marker {
            Outside::Text { runs, .. } => for run in &mut self.leaves.runs[runs.clone()] { (run.x, run.y) = (run.x.saturating_add(dx), run.y.saturating_add(dy)); },
            Outside::Box { span, .. } => self.move_span(*span, dx, dy),
        }
    }

    /// Whether the lines of a context belong to an item, and not to something
    /// that floats in it or stands in one of its lines.
    fn in_lines_of(&self, item: usize, context: Option<usize>) -> bool {
        let mut at = context;
        while let Some(node) = at.filter(|&node| node != item && Some(node) != self.inline_context) {
            let style = &self.styles[node];
            if self.initials.holds(node) || style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) || style.display.atomic_inline() { return false; }
            at = self.parents[node];
        }
        true
    }
}

#[cfg(test)]
#[path = "layout_marker_tests.rs"]
mod tests;
