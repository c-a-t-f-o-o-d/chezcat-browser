//! Where boxes stand in their line, and how high the line becomes.
//! https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#line-layout
//!
//! Heights count up from the baseline of the block. An element that follows a
//! side of the line has its own baseline until the line is complete, and so
//! has all that stands in it.
use super::*;
use crate::css::vertical_align::{AlignmentBaseline, BaselineShift, BaselineSource};

/// The side of the line that a box follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edge { Top, Center, Bottom }

/// Where a box stands: the element that follows a side of the line, if it is
/// in one, and its height above that baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Stand { pub(super) apart: Option<(usize, Edge)>, pub(super) raise: i32 }

/// The own box of an inline element around its baseline.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Own { pub(super) stand: Stand, pub(super) ascent: i32, pub(super) descent: i32 }

/// All of a line that follows one of its sides together with one element.
pub(super) struct Side { node: usize, edge: Edge, ascent: i32, descent: i32, above: i32 }

/// The metrics of open inline elements around one that follows a side.
pub(super) type Around = (Stand, Option<(i32, i32)>);

/// Where the content of a table cell stands in its row.
/// https://www.w3.org/TR/CSS22/tables.html#height-layout
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CellPlace { Baseline, Top, Middle, Bottom }

impl CellPlace {
    pub(super) fn of(style: &Style) -> Self {
        match (&style.baseline_shift, style.alignment_baseline) {
            (BaselineShift::Top, _) => Self::Top,
            (BaselineShift::Bottom, _) => Self::Bottom,
            (BaselineShift::Center, _) | (_, AlignmentBaseline::Middle) => Self::Middle,
            _ => Self::Baseline,
        }
    }
}

impl Own {
    /// How far the element is above the baseline of each line, for one that
    /// follows a side. What it holds can follow another one.
    pub(super) fn lines<'a>(&self, atoms: impl Iterator<Item = &'a Atom>) -> Vec<(usize, i32)> {
        let mut lines: Vec<(usize, i32)> = Vec::new();
        if self.stand.apart.is_none() { return lines; }
        for atom in atoms.filter(|atom| atom.stand.apart == self.stand.apart) {
            if lines.last().is_none_or(|(line, _)| *line < atom.line) { lines.push((atom.line, atom.above)); }
        }
        lines
    }

    /// The upper and the lower edge of the element on the line of an atom.
    pub(super) fn edges(&self, atom: &Atom, lines: &[(usize, i32)]) -> [i32; 2] {
        let above = lines.binary_search_by_key(&atom.line, |(line, _)| *line).map_or(0, |at| lines[at].1);
        let baseline = atom.baseline().saturating_sub(above).saturating_sub(self.stand.raise);
        [baseline.saturating_sub(self.ascent), baseline.saturating_add(self.descent)]
    }
}

impl Atom {
    /// The baseline of the line that the atom stands in.
    pub(super) fn baseline(&self) -> i32 {
        self.y.saturating_add(self.ascent).saturating_add(self.stand.raise).saturating_add(self.above)
    }
}

impl Engine<'_> {
    /// The baseline of a line that is complete. In lines with their upper side
    /// at the lower end it is that far from there.
    pub(super) fn finished_baseline(&self, atom: &Atom) -> i32 {
        if self.mirrored { atom.y.saturating_mul(2).saturating_add(atom.height).saturating_sub(atom.baseline()) } else { atom.baseline() }
    }

    /// Whether lines have the height of their content only. The block has no
    /// strut in them, and inline elements count with text or with edges at
    /// their sides.
    /// https://quirks.spec.whatwg.org/#the-line-height-calculation-quirk
    /// https://quirks.spec.whatwg.org/#the-blocks-ignore-line-height-quirk
    pub(super) fn without_struts(&self) -> bool {
        self.doc.kind == crate::html::DocumentKind::Html && self.doc.mode != crate::html::DocumentMode::NoQuirks
    }

    /// The metrics of the block itself, which every line of it holds.
    pub(super) fn root_strut(&self, style: &Style) -> (i32, i32) {
        if self.without_struts() { (0, 0) } else { self.line_metrics(style) }
    }

    /// End a line where the text asks for it. An empty one is as high as text.
    pub(super) fn end_line(&mut self, style: &Style) {
        if self.without_struts() && self.flow.atoms.is_empty() {
            let (ascent, descent) = self.line_metrics(style);
            self.contribute(self.standing(), ascent, descent);
        }
        self.finish_line(true, self.line_height(style));
    }

    /// Where text stands now.
    pub(super) fn standing(&self) -> Stand { Stand { apart: self.flow.apart, raise: self.flow.raise } }

    /// The ascent and the descent of the first font.
    pub(super) fn font_metrics(&self, style: &Style) -> (i32, i32) {
        let (ascent, descent) = self.font_spec(style).as_ref().map_or_else(|| (GLYPH_HEIGHT * self.scale(style), 2 * self.scale(style)), FontSpec::metrics);
        let central = self.central(style);
        (ascent - central, descent + central)
    }

    /// Letters of lines that run down meet in their middle, unless they all
    /// lie. This is how far it is above their baseline.
    /// https://www.w3.org/TR/css-writing-modes-4/#text-baselines
    pub(super) fn central(&self, style: &Style) -> i32 {
        if Self::meets_in_the_middle(style) { self.middle(style) } else { 0 }
    }

    /// How far the middle of the letters is above their baseline.
    fn middle(&self, style: &Style) -> i32 {
        self.font_spec(style).map_or_else(|| (GLYPH_HEIGHT - 2) * self.scale(style) / 2, |font| { let (ascent, descent) = font.metrics(); (ascent - descent) / 2 })
    }

    /// How far the baseline of a text is from the one that lines around it
    /// have, if only one of them has its letters in the middle. The kind that
    /// the parent has counts for both.
    /// https://www.w3.org/TR/css-writing-modes-4/#text-baselines
    pub(super) fn other_baseline(&self, parent: &Style, style: &Style) -> i32 {
        match [parent, style].map(Self::meets_in_the_middle) {
            [true, false] => self.middle(style),
            [false, true] => -self.middle(style),
            _ => 0,
        }
    }

    pub(super) fn meets_in_the_middle(style: &Style) -> bool {
        style.writing.mode.typographic() && style.writing.orientation != css::TextOrientation::Sideways
    }

    /// How high a kind of baseline is in the first font.
    pub(super) fn height_of(&self, style: &Style, line: AlignmentBaseline) -> f32 {
        use AlignmentBaseline::*;
        let letters = || self.font_spec(style).map_or_else(|| [5.0 * self.scale(style) as f32; 2], |font| font.letter_heights());
        let central = || self.central(style) as f32;
        match line {
            Baseline | MiddleOnBaseline => 0.0,
            Alphabetic => -central(),
            // The usual place of it in a font that does not tell.
            Hanging => (self.font_metrics(style).0 as f32 + central()) * 0.8 - central(),
            TextTop => self.font_metrics(style).0 as f32,
            TextBottom | Ideographic => -self.font_metrics(style).1 as f32,
            Central => { let (ascent, descent) = self.font_metrics(style); (ascent - descent) as f32 / 2.0 }
            Middle => letters()[0] / 2.0 - central(),
            Mathematical => letters()[1] / 2.0 - central(),
        }
    }

    /// The element whose box is around this one.
    pub(super) fn around_box(&self, node: usize) -> usize {
        let mut parent = self.parents[node];
        while let Some(at) = parent {
            if self.styles[at].display != Display::Contents { return at; }
            parent = self.parents[at];
        }
        node
    }

    /// Where a box stands whose baseline of the kind that it asks for has a
    /// height above its own.
    fn place_in_line(&self, node: usize, style: &Style, own: impl FnOnce(&Self, AlignmentBaseline) -> f32) -> Stand {
        let around = self.standing();
        let parent = &self.styles[self.around_box(node)];
        let line = if style.alignment_baseline == AlignmentBaseline::Baseline { parent.dominant_baseline } else { style.alignment_baseline };
        let usual = line == AlignmentBaseline::Baseline;
        if usual && style.baseline_shift == BaselineShift::NONE && Self::meets_in_the_middle(parent) == Self::meets_in_the_middle(style) { return around; }
        let edge = match style.baseline_shift {
            BaselineShift::Top => Some(Edge::Top), BaselineShift::Center => Some(Edge::Center), BaselineShift::Bottom => Some(Edge::Bottom),
            _ => None,
        };
        if let Some(edge) = edge { return Stand { apart: Some((node, edge)), raise: 0 }; }
        let met = if usual { 0.0 } else { self.height_of(parent, line) } - own(self, line);
        let size = parent.font_size * self.zoom;
        let moved = match &style.baseline_shift {
            BaselineShift::Sub => -size / 5.0,
            BaselineShift::Super => size / 3.0,
            BaselineShift::Length(length) => self.length(length.clone(), self.line_height(style), style).unwrap_or(0) as f32,
            _ => 0.0,
        };
        let raise = (met + moved).round().clamp(-(MAX_HEIGHT as f32), MAX_HEIGHT as f32) as i32;
        Stand { raise: around.raise.saturating_add(raise).clamp(-MAX_HEIGHT, MAX_HEIGHT), ..around }
    }

    /// The place of an inline element in its line.
    pub(super) fn stand_of_inline(&self, node: usize, style: &Style) -> Stand {
        self.place_in_line(node, style, |engine, line| match line {
            AlignmentBaseline::Baseline => engine.other_baseline(&engine.styles[engine.around_box(node)], style) as f32,
            _ => engine.height_of(style, line),
        })
    }

    /// The place of a box that reaches this far above and below its baseline,
    /// with its margins. Its other baselines are its edges and its middle.
    pub(super) fn stand_of_box(&self, node: usize, style: &Style, [ascent, descent]: [i32; 2]) -> Stand {
        use AlignmentBaseline::*;
        if style.display.block_level() { return Stand::default(); }
        self.place_in_line(node, style, |_, line| match line {
            Baseline | Alphabetic => 0.0,
            TextTop => ascent as f32,
            Hanging => ascent as f32 * 0.8,
            TextBottom | Ideographic => -descent as f32,
            Middle | MiddleOnBaseline | Central | Mathematical => (ascent - descent) as f32 / 2.0,
        })
    }

    /// Something that reaches this far above and below its baseline belongs to
    /// the line.
    pub(super) fn contribute(&mut self, stand: Stand, ascent: i32, descent: i32) {
        if self.flow.weightless { return; }
        let (ascent, descent) = (ascent.saturating_add(stand.raise), descent.saturating_sub(stand.raise));
        let Some((node, edge)) = stand.apart else {
            self.flow.ascent = self.flow.ascent.max(ascent);
            self.flow.descent = self.flow.descent.max(descent);
            self.flow.line_height = self.flow.line_height.max(ascent.saturating_add(descent));
            return;
        };
        // Sorted by the element, which is nearly always the order they come in.
        match self.flow.sides.binary_search_by_key(&node, |side| side.node) {
            Ok(at) => {
                let side = &mut self.flow.sides[at];
                (side.ascent, side.descent) = (side.ascent.max(ascent), side.descent.max(descent));
            }
            Err(at) => self.flow.sides.insert(at, Side { node, edge, ascent, descent, above: 0 }),
        }
    }

    /// The same for what can still move the line below floats.
    pub(super) fn reach(&self, stand: Stand, [ascent, descent]: [i32; 2]) -> [i32; 2] {
        if stand.apart.is_some() { return [ascent.saturating_add(descent).saturating_sub(self.flow.descent), self.flow.descent]; }
        [ascent.saturating_add(stand.raise), descent.saturating_sub(stand.raise)]
    }

    /// Make the line as high as what follows its sides, and find out where
    /// that stands. The standard leaves open which side grows: here it is the
    /// other one, or both for a box in the middle.
    pub(super) fn settle_sides(&mut self) {
        if self.flow.sides.is_empty() { return; }
        for side in &self.flow.sides {
            let more = side.ascent.saturating_add(side.descent).saturating_sub(self.flow.ascent.saturating_add(self.flow.descent)).max(0);
            let above = match side.edge { Edge::Top => 0, Edge::Center => more / 2, Edge::Bottom => more };
            self.flow.ascent = self.flow.ascent.saturating_add(above);
            self.flow.descent = self.flow.descent.saturating_add(more - above);
        }
        let (ascent, descent) = (self.flow.ascent, self.flow.descent);
        self.flow.line_height = self.flow.line_height.max(ascent.saturating_add(descent));
        for side in &mut self.flow.sides {
            side.above = match side.edge {
                Edge::Top => ascent.saturating_sub(side.ascent),
                Edge::Bottom => side.descent.saturating_sub(descent),
                Edge::Center => {
                    let rest = ascent.saturating_add(descent).saturating_sub(side.ascent.saturating_add(side.descent));
                    ascent.saturating_sub(rest / 2).saturating_sub(side.ascent)
                }
            };
        }
    }

    /// How far the baseline of such an element is above that of the line.
    pub(super) fn above(sides: &[Side], apart: Option<(usize, Edge)>) -> i32 {
        apart.and_then(|(node, _)| sides.binary_search_by_key(&node, |side| side.node).ok()).map_or(0, |at| sides[at].above)
    }

    /// The baseline of the first line of a cell below its upper edge.
    pub(super) fn cell_baseline(&self, node: usize, top: i32, fallback: i32) -> i32 {
        // Lines that cross the row have no baseline for it.
        if self.turns.crosses(node) { return fallback; }
        if let Some(offset) = self.boxes.get(node).and_then(|record| record.first_empty_baseline.map(|offset| record.y + offset)) { return offset - top; }
        let atoms = self.spans[node].map_or(0..0, |span| span.start.atoms..span.end.atoms);
        self.first_row_baseline(node, atoms, top.saturating_add(fallback)) - top
    }

    /// Whether the first line of a box gives its baseline, and not the last.
    pub(super) fn first_line_counts(style: &Style) -> bool {
        match style.baseline_source {
            BaselineSource::First => true,
            BaselineSource::Last => false,
            BaselineSource::Auto => style.display != Display::InlineBlock,
        }
    }
}

#[cfg(test)]
#[path = "layout_line_boxes_tests.rs"]
mod tests;
