//! Numeric column placement and track sizing for row-flow grids.
//! Track bases, growth limits and flexible fractions remain distinct phases.
use super::*;
use super::grid::GridEntry;
use crate::css::grid_tracks::{Breadth, Track};

#[derive(Clone, Copy)]
pub(super) struct Column {
    pub(super) left: i32,
    pub(super) width: i32,
}

#[derive(Clone, Copy, Default)]
struct Contribution {
    minimum: f64,
    min_content: f64,
    limited_min_content: f64,
    max_content: f64,
}

#[derive(Clone, Copy)]
struct Size {
    base: f64,
    limit: f64,
    flex: f64,
    auto: bool,
    preferred: f64,
    frozen: bool,
}

// Resolve numeric lines within the explicit grid. A negative line counts
// back from the final edge. Out-of-grid placements still use auto flow.
fn placement(lines: [css::grid_tracks::GridLine; 2], count: usize) -> Option<(Option<usize>, usize)> {
    use css::grid_tracks::GridLine::{Auto, Line, Span};
    let edge = |line: i32| {
        let index = if line > 0 { i64::from(line) - 1 } else { count as i64 + 1 + i64::from(line) };
        usize::try_from(index).ok().filter(|&n| n <= count)
    };
    let (start, span) = match lines {
        [Line(a), Line(b)] => {
            let (a, b) = (edge(a)?, edge(b)?);
            (Some(a.min(b)), a.abs_diff(b).max(1))
        }
        [Line(a), Span(n)] => (Some(edge(a)?), n),
        [Line(a), Auto] => (Some(edge(a)?), 1),
        [Span(n), Line(b)] => (Some(edge(b)?.checked_sub(n)?), n),
        [Auto, Line(b)] => (Some(edge(b)?.checked_sub(1)?), 1),
        [Span(n), _] | [Auto, Span(n)] => (None, n),
        [Auto, Auto] => (None, 1),
    };
    (span > 0 && start.unwrap_or(0).checked_add(span)? <= count).then_some((start, span))
}

impl Engine<'_> {
    pub(super) fn grid_entries(&mut self, node: usize) -> Option<Vec<GridEntry>> {
        let children = self.layout_children(node);
        if !self.grid_work(children.len())
            || !self.grid_budget.charge(0, children.len().checked_mul(std::mem::size_of::<GridEntry>())?) {
            return None;
        }
        let mut entries = Vec::new();
        entries.try_reserve_exact(children.len()).ok()?;
        let mut cursor = 0;
        while cursor < children.len() {
            let start = cursor;
            let child = children[cursor];
            if self.grid_skips(child)
                || matches!(self.doc.nodes[child].kind, NodeKind::DocumentFragment | NodeKind::DocumentType(_)) {
                cursor += 1;
                continue;
            }
            let element = matches!(self.doc.nodes[child].kind, NodeKind::Element { .. });
            let positioned = element && matches!(self.styles[child].position, Position::Absolute | Position::Fixed);
            if element { cursor += 1; }
            else {
                let mut has_text = false;
                while cursor < children.len() {
                    match &self.doc.nodes[children[cursor]].kind {
                        NodeKind::Text(text) | NodeKind::Cdata(text) => {
                            if !self.grid_work(text.len().saturating_add(1)) { return None; }
                            has_text |= !text.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{000c}'));
                        }
                        NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } => {}
                        _ => break,
                    }
                    cursor += 1;
                }
                if !has_text { continue; }
            }
            entries.push(GridEntry { nodes: start..cursor, element, positioned, columns: 0..1, row: 0 });
        }
        if self.item_order.reorders(node) {
            if !self.grid_work(entries.len().saturating_mul(entries.len().max(1).ilog2() as usize + 2)) { return None; }
            entries.sort_unstable_by_key(|entry| self.item_order.visual_rank(children[entry.nodes.start]));
        }
        // Retain the same placement for intrinsic sizing and final layout.
        // Positioned children do not consume cells in the sparse row cursor.
        let count = self.styles[node].grid_columns.tracks().map_or(1, |tracks| tracks.len());
        let mut row = 0;
        let mut cursor = 0;
        for entry in &mut entries {
            if entry.positioned { continue; }
            let (start, span) = if entry.element && count > 1 {
                placement(self.styles[children[entry.nodes.start]].grid_column, count).unwrap_or((None, 1))
            } else { (None, 1) };
            let mut column = start.unwrap_or(cursor);
            if column < cursor || column + span > count {
                row += 1;
                column = start.unwrap_or(0);
            }
            cursor = column + span;
            entry.columns = column..cursor;
            entry.row = row;
        }
        Some(entries)
    }

    fn grid_contribution(&mut self, node: usize, entry: &GridEntry, maximum: Option<i32>, depth: usize) -> Option<Contribution> {
        let children = self.layout_children(node);
        if !entry.element {
            let size = self.grid_anonymous_intrinsic(&children[entry.nodes.clone()], &self.styles[node].clone())?;
            let minimum = maximum.map_or(size.minimum, |maximum| size.minimum.min(maximum));
            return Some(Contribution {
                minimum: f64::from(minimum), min_content: f64::from(size.minimum),
                limited_min_content: f64::from(minimum), max_content: f64::from(size.preferred),
            });
        }
        let child = children[entry.nodes.start];
        let mut intrinsic = self.grid_intrinsic_size(child, depth + 1)?;
        let style = self.styles[child].clone();
        // An item with a width counts with it, however little is inside.
        if self.fixed_width(&style) && !self.replaced_image(child) { intrinsic.minimum = intrinsic.preferred; }
        let margin = self.edges(style.margin.clone(), 0, &style, true);
        let padding = self.edges(style.padding.clone(), 0, &style, false);
        let border = self.border(&style, 0);
        let kind = forms::kind(self.doc, child);
        let edges = if kind.is_some() && !self.loaded_image_control(child) {
            if native_button_padding(kind) { padding[1] + padding[3] } else { 0 }
        } else { padding[1] + padding[3] + border[1] + border[3] };
        let outside = margin[1] + margin[3];
        let minimum = if style.width == Length::Auto || style.width.has_percentage() {
            if let Some(value) = self.dimension(style.min_width.clone(), None, &style, edges) {
                value.saturating_add(edges)
            } else if style.overflow.x.scrollable() && !style.min_width.by_content() { edges }
            else {
                // An automatic minimum is limited by the fixed maximum of its
                // single track. Explicit min-width and definite width keep
                // their own contribution, even when larger than that maximum.
                maximum.map_or(intrinsic.minimum, |maximum|
                    intrinsic.minimum.min(maximum.saturating_sub(outside).max(edges)))
            }
        } else { intrinsic.minimum };
        let minimum = f64::from(minimum.saturating_add(outside).max(0));
        let min_content = f64::from(intrinsic.minimum.saturating_add(outside).max(0));
        Some(Contribution {
            minimum, min_content,
            limited_min_content: maximum.map_or(min_content, |maximum| min_content.min(f64::from(maximum))).max(minimum),
            max_content: f64::from(intrinsic.preferred.saturating_add(outside).max(0)),
        })
    }

    pub(super) fn grid_anonymous_intrinsic(&mut self, nodes: &[usize], style: &Style) -> Option<Intrinsic> {
        let bytes = nodes.iter().try_fold(0usize, |n, &node| n.checked_add(match &self.doc.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => text.len(), _ => 0,
        }))?;
        if !self.grid_work(nodes.len().saturating_add(bytes)) || !self.grid_budget.charge(0, bytes) { return None; }
        let mut text = String::new();
        text.try_reserve_exact(bytes).ok()?;
        for &node in nodes {
            if let NodeKind::Text(value) | NodeKind::Cdata(value) = &self.doc.nodes[node].kind { text.push_str(value); }
        }
        Some(self.collapsed_text_intrinsic(&text, style))
    }

    fn grid_track_sizes(&mut self, node: usize, style: &Style, tracks: &[Track], entries: &[GridEntry], width: Option<i32>, minimum: bool, depth: usize) -> Option<Vec<Size>> {
        let count = tracks.len();
        if count == 0 || !self.grid_work(count)
            || !self.grid_budget.charge(0, count.checked_mul(std::mem::size_of::<Contribution>() + std::mem::size_of::<Size>())?) {
            return None;
        }
        let mut contributions = Vec::new();
        contributions.try_reserve_exact(count).ok()?;
        contributions.resize(count, Contribution::default());
        let gap = if width.is_none() && style.gap[1].has_percentage() { 0 }
            else { self.length(style.gap[1].clone(), width.unwrap_or(0), style).unwrap_or(0).max(0) };
        for entry in entries {
            if entry.positioned { continue; }
            let column = entry.columns.start;
            let span = entry.columns.len();
            if span > 1 {
                if !self.grid_work(span) { return None; }
                let value = self.grid_contribution(node, entry, None, depth)?;
                let gaps = f64::from(gap) * (span - 1) as f64;
                let share = |value: f64| (value - gaps).max(0.0) / span as f64;
                // A multi-track item crossing a flexible track does not
                // impose its automatic minimum separately on each track.
                let flexible = tracks[entry.columns.clone()].iter().any(|t| matches!(t.max, Breadth::Flex(_)));
                for track in &mut contributions[entry.columns.clone()] {
                    if !flexible {
                        track.minimum = track.minimum.max(share(value.minimum));
                    }
                    track.min_content = track.min_content.max(share(value.min_content));
                    track.limited_min_content = track.limited_min_content.max(share(value.limited_min_content));
                    track.max_content = track.max_content.max(share(value.max_content));
                }
                continue;
            }
            let maximum = match tracks[column].max.clone() {
                Breadth::Length(length) if width.is_some() || !length.has_percentage() =>
                    self.length(length, width.unwrap_or(0), style).map(|value| value.max(0)),
                _ => None,
            };
            let contribution = self.grid_contribution(node, entry, maximum, depth)?;
            let value = &mut contributions[column];
            value.minimum = value.minimum.max(contribution.minimum);
            value.min_content = value.min_content.max(contribution.min_content);
            value.limited_min_content = value.limited_min_content.max(contribution.limited_min_content);
            value.max_content = value.max_content.max(contribution.max_content);
        }
        let mut sizes = Vec::new();
        sizes.try_reserve_exact(count).ok()?;
        let definite = |breadth| match breadth {
            Breadth::Length(length) if width.is_some() || !length.has_percentage() =>
                self.length(length, width.unwrap_or(0), style).map(|value| f64::from(value.max(0))),
            _ => None,
        };
        for (track, contribution) in tracks.iter().zip(&contributions) {
            let base = definite(track.min.clone()).unwrap_or_else(|| match track.min {
                Breadth::MinContent => contribution.min_content,
                Breadth::MaxContent => contribution.max_content,
                // Indefinite percentage tracks have auto sizing for this pass.
                _ if width.is_none() => contribution.limited_min_content,
                _ => contribution.minimum,
            });
            let limit = definite(track.max.clone()).unwrap_or_else(|| match track.max {
                Breadth::MinContent => contribution.min_content,
                Breadth::Flex(_) => base,
                _ => contribution.max_content,
            }).max(base);
            sizes.push(Size { base, limit, flex: match track.max { Breadth::Flex(value) => f64::from(value), _ => 0.0 },
                auto: track.max == Breadth::Auto || matches!(&track.max, Breadth::Length(value) if value.has_percentage() && width.is_none()),
                preferred: contribution.max_content, frozen: !matches!(track.max, Breadth::Flex(value) if value > 0.0) });
        }
        let gaps = f64::from(gap) * count.saturating_sub(1) as f64;
        if minimum { return Some(sizes); }
        if let Some(width) = width {
            // Maximize finite tracks without changing the flexible tracks' bases.
            let mut free = (f64::from(width) - gaps - sizes.iter().map(|s| s.base).sum::<f64>()).max(0.0);
            loop {
                if !self.grid_work(count) { return None; }
                let growing = sizes.iter().filter(|s| s.limit > s.base).count();
                if free < 0.000_001 || growing == 0 { break; }
                let share = free / growing as f64;
                let mut used = 0.0;
                for size in &mut sizes {
                    let addition = share.min((size.limit - size.base).max(0.0));
                    size.base += addition; used += addition;
                }
                free = (free - used).max(0.0);
            }
            // Freeze any flex track whose base exceeds its proposed share, and
            // find the fraction again. Factors below one may leave unused space.
            loop {
                if !self.grid_work(count) { return None; }
                let fixed = sizes.iter().filter(|s| s.frozen).map(|s| s.base).sum::<f64>();
                let factor = sizes.iter().filter(|s| !s.frozen).map(|s| s.flex).sum::<f64>().max(1.0);
                let fraction = ((f64::from(width) - gaps - fixed) / factor).max(0.0);
                let mut changed = false;
                for size in &mut sizes {
                    if !size.frozen && fraction * size.flex < size.base { size.frozen = true; changed = true; }
                }
                if changed { continue; }
                for size in &mut sizes {
                    if !size.frozen { size.base = size.base.max(fraction * size.flex); }
                }
                break;
            }
            if style.grid_auto_stretch {
                let autos = sizes.iter().filter(|s| s.auto).count();
                if autos != 0 {
                    let free = (f64::from(width) - gaps - sizes.iter().map(|s| s.base).sum::<f64>()).max(0.0);
                    for size in &mut sizes { if size.auto { size.base += free / autos as f64; } }
                }
            }
        } else {
            for size in &mut sizes { size.base = size.limit; }
            let fraction = sizes.iter().filter(|s| s.flex > 0.0)
                .map(|s| s.base.max(s.preferred) / s.flex.max(1.0)).fold(0.0, f64::max);
            for size in &mut sizes { if size.flex > 0.0 { size.base = size.base.max(fraction * size.flex); } }
        }
        Some(sizes)
    }

    pub(super) fn explicit_grid_columns(&mut self, node: usize, style: &Style, entries: &[GridEntry], width: i32, depth: usize) -> Option<Vec<Column>> {
        let tracks = style.grid_columns.tracks()?;
        let sizes = self.grid_track_sizes(node, style, tracks, entries, Some(width), false, depth)?;
        if !self.grid_budget.charge(0, sizes.len().checked_mul(std::mem::size_of::<Column>())?) { return None; }
        let mut columns = Vec::new();
        columns.try_reserve_exact(sizes.len()).ok()?;
        let gap = self.length(style.gap[1].clone(), width, style).unwrap_or(0).max(0);
        let used = sizes.iter().map(|s| s.base).sum::<f64>() + f64::from(gap) * sizes.len().saturating_sub(1) as f64;
        let free = f64::from(width) - used;
        let free = if style.justify_content.explicit_overflow() { free } else { free.max(0.0) };
        let (start, extra) = Self::pack(style.justify_content, free, sizes.len(), false, Some(style.spacing_rtl));
        let mut offset = start;
        for size in sizes {
            let left = offset.round().clamp(-f64::from(MAX_HEIGHT), f64::from(MAX_HEIGHT)) as i32;
            let right = (offset + size.base).round().clamp(-f64::from(MAX_HEIGHT), f64::from(MAX_HEIGHT)) as i32;
            let left = if style.spacing_rtl { width.saturating_sub(right) } else { left };
            let right = if style.spacing_rtl { width.saturating_sub(offset.round().clamp(-f64::from(MAX_HEIGHT), f64::from(MAX_HEIGHT)) as i32) } else { right };
            columns.push(Column { left, width: (right - left).clamp(0, MAX_WIDTH) });
            offset += size.base + f64::from(gap) + extra;
        }
        Some(columns)
    }

    pub(super) fn explicit_grid_intrinsic(&mut self, node: usize, style: &Style, depth: usize) -> Option<Intrinsic> {
        let tracks = style.grid_columns.tracks()?;
        let entries = self.grid_entries(node)?;
        let minimum = self.grid_track_sizes(node, style, tracks, &entries, None, true, depth)?;
        let preferred = self.grid_track_sizes(node, style, tracks, &entries, None, false, depth)?;
        let gap = if style.gap[1].has_percentage() { 0 } else { self.length(style.gap[1].clone(), 0, style).unwrap_or(0).max(0) };
        let gaps = f64::from(gap) * tracks.len().saturating_sub(1) as f64;
        Some(Intrinsic {
            minimum: (minimum.iter().map(|s| s.base).sum::<f64>() + gaps).ceil().clamp(0.0, f64::from(MAX_WIDTH)) as i32,
            preferred: (preferred.iter().map(|s| s.base).sum::<f64>() + gaps).ceil().clamp(0.0, f64::from(MAX_WIDTH)) as i32,
        })
    }
}
