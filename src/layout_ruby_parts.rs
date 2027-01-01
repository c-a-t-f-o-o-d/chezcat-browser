//! Annotated texts on several lines. A group of bases under shared annotations
//! has a part for each base, and a base whose text and annotations can wrap has
//! one for each of their pieces. Each line gets as many parts as fit, with
//! their own pieces of the annotations, and widths of its own.
//! https://www.w3.org/TR/css-ruby-1/#break-between
//! https://www.w3.org/TR/css-ruby-1/#break-within
use super::*;
use std::ops::Range;

/// The parts of something that one line holds if it has the room.
#[derive(Clone, Debug)]
pub(in super::super) struct Division {
    /// The node with the parts, and the first child of each.
    pub(in super::super) holder: usize,
    pub(in super::super) starts: Vec<usize>,
    /// The annotations over several parts, and what stands over each.
    pub(in super::super) notes: Vec<(usize, Vec<Option<usize>>)>,
}

/// What the layout knows of these parts.
#[derive(Debug)]
pub(super) struct Parts {
    unit: usize,
    holder: usize,
    segment: usize,
    columns: Range<usize>,
    starts: Vec<usize>,
    /// The children of each part, and what is behind it.
    own: Vec<Range<usize>>,
    /// The children of the annotations over each part.
    notes: Vec<(usize, Vec<Option<usize>>)>,
    /// The parts that a line can end before.
    ends: Vec<(usize, Break)>,
    /// The styles and widths before they get their room.
    styles: Vec<Vec<(usize, Arc<Style>)>>,
    bases: Vec<(i32, i32)>,
    beside: [bool; 2],
    depth: usize,
}

impl Tree<'_> {
    /// The text that is all of a content.
    pub(super) fn lone_text(&self, nodes: &[usize]) -> Option<usize> {
        let mut own = nodes.iter().copied().filter(|&node| self.flows(node));
        own.next().filter(|&node| own.next().is_none() && self.text(node).is_some())
    }

    /// The places where a line can end in a text, with their share of it.
    fn places(&self, node: usize) -> Vec<(usize, f32)> {
        let Some(text) = self.text(node) else { return Vec::new() };
        let style = &self.styles[node];
        let letters: Vec<char> = text.chars().map(|character| if text_breaks::blank(character) { ' ' } else { character }).collect();
        let breaks = text_breaks::breaks(&letters, &[(0, line_breaks::manner(style))]);
        let wide = |character: char| if text_breaks::blank(character) { 0.0 } else if text_breaks::wide(character) { 1.0 } else { 0.55 };
        let all: f32 = letters.iter().map(|&character| wide(character)).sum();
        let (mut out, mut before) = (Vec::new(), 0.0);
        for (at, (byte, _)) in text.char_indices().enumerate() {
            if before > 0.0 && before < all && breaks[at] == Break::Allowed { out.push((byte, before / all)); }
            before += wide(letters[at]);
        }
        out
    }

    /// Divide a base and its annotations into as many parts as all of them
    /// have. Each part has about the same share of every text.
    pub(super) fn divide(&mut self, container: usize, base: &mut Vec<usize>, own: Option<usize>, notes: &[usize]) -> Option<(Vec<usize>, Vec<(usize, Vec<Option<usize>>)>)> {
        let content = |tree: &Self, node: usize| tree.nodes[node].children.clone();
        let mut texts = vec![self.lone_text(&own.map_or_else(|| base.clone(), |own| content(self, own)))?];
        for &note in notes { texts.push(self.lone_text(&content(self, note))?); }
        let places: Vec<Vec<(usize, f32)>> = texts.iter().map(|&text| self.places(text)).collect();
        let fewest = places.iter().min_by_key(|places| places.len()).filter(|places| !places.is_empty())?.clone();
        let mut parts = Vec::new();
        for (at, (text, places)) in texts.iter().zip(&places).enumerate() {
            let (mut first, mut cuts) = (0, Vec::new());
            for (done, &(_, share)) in fewest.iter().enumerate() {
                // The ones behind this need a place too.
                let open = &places[first..places.len() - (fewest.len() - done - 1)];
                let near = open.iter().enumerate().min_by(|one, other| (one.1.1 - share).abs().total_cmp(&(other.1.1 - share).abs())).map_or(0, |found| found.0);
                cuts.push(open[near].0);
                first += near + 1;
            }
            let parent = match at.checked_sub(1) { Some(at) => notes[at], None => own.unwrap_or(container) };
            let (mut pieces, mut before) = (vec![*text], 0);
            for cut in cuts {
                let last = pieces[pieces.len() - 1];
                pieces.push(self.split(parent, last, cut - before));
                before = cut;
            }
            let children = if at == 0 && own.is_none() { &mut *base } else { &mut self.nodes[parent].children };
            let place = children.iter().position(|child| child == text)?;
            children.splice(place..=place, pieces.iter().copied());
            parts.push(pieces);
        }
        let mut parts = parts.into_iter();
        let starts = parts.next()?;
        Some((starts, notes.iter().copied().zip(parts.map(|pieces| pieces.into_iter().map(Some).collect())).collect()))
    }
}

impl Found {
    pub(in super::super) fn division(&self, unit: usize) -> Option<&Division> { self.divisions.get(&unit) }

    /// Lines do not divide this any more.
    pub(in super::super) fn keep_whole(&mut self, unit: usize) { self.divisions.remove(&unit); }

    /// A first line ends before one of the parts, and `other` has the rest.
    /// `notes` has each annotation over them, whether the line keeps some of
    /// it, and the node with the rest.
    pub(in super::super) fn halve(&mut self, unit: usize, other: usize, part: usize, own: Option<usize>, notes: &[(usize, bool, Option<usize>)]) {
        let (Some(&segment), Some(mut first)) = (self.units.get(&unit), self.divisions.remove(&unit)) else { return };
        let mut second = Division { holder: own.unwrap_or(other), starts: first.starts.split_off(part), notes: Vec::new() };
        for (note, starts) in &mut first.notes {
            let rest = starts.split_off(part);
            if let Some(&(_, _, Some(made))) = notes.iter().find(|half| half.0 == *note) { second.notes.push((made, rest)); }
        }
        let kept = |note: &usize| !notes.iter().any(|half| half.0 == *note && !half.1);
        let made: Vec<usize> = notes.iter().filter_map(|half| half.2).collect();
        first.notes.retain(|(note, _)| kept(note));
        let mut at = segment;
        let column = if self.segments[segment].group.as_ref().is_some_and(|group| group.node == unit) {
            at += 1;
            let old = &mut self.segments[segment];
            let from = old.columns.start + part;
            let columns = from..old.columns.end;
            old.columns.end = from;
            if let Some(group) = &mut old.group { group.notes.retain(kept); }
            let behind = |note: &Note| note.segment > segment || note.segment == segment && note.column.is_some_and(|column| column >= from);
            let mut own = made.clone();
            old.notes.retain(|note| { let goes = self.notes.get(note).is_some_and(behind); if goes { own.push(*note); } !goes && kept(note) });
            let new = Segment { notes: own, units: vec![other], depth: old.depth, columns, group: Some(Group { node: other, notes: made.clone() }), overhangs: old.overhangs };
            for note in self.notes.values_mut() { if behind(note) { note.segment += 1; } }
            for unit in self.units.values_mut() { if *unit > segment { *unit += 1; } }
            self.segments.insert(at, new);
            None
        } else {
            let Some(column) = self.columns.iter().position(|column| column.node == unit) else { return };
            let old = &mut self.columns[column];
            let new = Column { node: other, own, spread: old.spread, notes: made.clone(), space: old.space.take() };
            old.notes.retain(kept);
            self.columns.insert(column + 1, new);
            for note in self.notes.values_mut() { if let Some(at) = note.column.as_mut().filter(|at| **at > column) { *at += 1; } }
            for (place, segments) in self.segments.iter_mut().enumerate() {
                if place == segment { segments.columns.end += 1; } else if segments.columns.start > column { segments.columns.start += 1; segments.columns.end += 1; }
            }
            let old = &mut self.segments[segment];
            old.notes.retain(kept);
            old.notes.extend(&made);
            let place = old.units.iter().position(|node| *node == unit).map_or(old.units.len(), |place| place + 1);
            old.units.insert(place, other);
            Some(column + 1)
        };
        for &(note, keeps, made) in notes {
            let Some(old) = self.notes.get(&note).copied() else { continue };
            if let Some(made) = made { self.notes.insert(made, Note { segment: at, column, ..old }); }
            if !keeps { self.notes.remove(&note); }
        }
        self.units.insert(other, at);
        if first.starts.len() > 1 { self.divisions.insert(unit, first); }
        if second.starts.len() > 1 { self.divisions.insert(other, second); }
    }
}

impl Engine<'_> {
    /// Find the parts that lines can end between.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn find_parts(&mut self, found: &Found, segment: usize, unit: usize, columns: Range<usize>, bases: &[(i32, i32)], beside: [bool; 2], depth: usize) -> Option<Parts> {
        let division = found.divisions.get(&unit)?;
        let group = found.segments[segment].group.is_some();
        if group && !wraps(self.styles[self.parents[unit]?].white_space) { return None; }
        let known = self.known_unit(unit)?;
        let (mut ends, mut next) = (Vec::new(), 1);
        for &(at, piece) in &known.lines.pieces[known.lines.pieces.partition_point(|piece| piece.0 < known.start)..] {
            match piece {
                Piece::Leave(node) if node == unit => break,
                Piece::Enter(node) | Piece::Text(node) if division.starts.get(next) == Some(&node) => {
                    if let Some(&place) = known.lines.breaks.get(at).filter(|place| place.soft()) { ends.push((next, place)); }
                    next += 1;
                }
                _ => {}
            }
        }
        if ends.is_empty() { return None; }
        let places = |node: usize| -> HashMap<usize, usize> { self.doc.nodes[node].children.iter().enumerate().map(|(at, &child)| (child, at)).collect() };
        let inside = places(division.holder);
        let mut at: Vec<usize> = division.starts.iter().map(|start| inside.get(start).copied()).collect::<Option<_>>()?;
        at[0] = 0;
        let all = self.doc.nodes[division.holder].children.iter().position(|child| found.notes.contains_key(child)).unwrap_or(inside.len());
        let own = (0..at.len()).map(|part| {
            let next = at.get(part + 1).copied().unwrap_or(all);
            at[part]..if group { inside[&division.starts[part]] + 1 } else { next }
        }).collect();
        let notes = division.notes.iter().map(|(note, starts)| { let inside = places(*note); (*note, starts.iter().map(|start| start.and_then(|start| inside.get(&start).copied())).collect()) }).collect();
        let styles = columns.clone().map(|at| {
            let column = &found.columns[at];
            [Some(column.node), column.own].into_iter().flatten().map(|node| (node, self.styles[node].clone())).collect()
        }).collect();
        Some(Parts { unit, holder: division.holder, segment, columns, starts: division.starts.clone(), own, notes, ends, styles, bases: bases.to_vec(), beside, depth })
    }

    /// The room of the first and of the last part that no line divides, with
    /// the widest one between them.
    pub(super) fn least_parts(&mut self, parts: &Parts) -> [i32; 3] {
        let mut from = 0;
        let mut out: Option<[i32; 3]> = None;
        for to in parts.ends.iter().map(|end| end.0).chain([parts.starts.len()]) {
            if self.finished() { break; }
            let (width, over) = self.settle_parts(parts, from..to);
            let width = width.saturating_add(over[0]).saturating_add(over[1]).max(0);
            out = Some(out.map_or([width; 3], |out| [out[0], out[1].max(width), width]));
            from = to;
        }
        self.settle_parts(parts, 0..parts.starts.len());
        out.unwrap_or_default()
    }

    /// Give some of the parts the widths that they have on a line of their own.
    fn settle_parts(&mut self, parts: &Parts, range: Range<usize>) -> (i32, [i32; 2]) {
        let found = self.ruby.found.clone();
        let segment = &found.segments[parts.segment];
        let group = segment.group.is_some();
        let [begins, ends] = [range.start == 0, range.end == parts.starts.len()];
        let columns = if group { range.clone() } else { 0..1 };
        for (node, style) in parts.styles[columns.clone()].iter().flatten() {
            self.styles[*node] = style.clone();
            self.forget(*node);
        }
        for at in columns.clone() { self.ruby.rooms[parts.columns.start + at] = Room::default(); }
        let column = &found.columns[parts.columns.start];
        let whole = begins && ends;
        if whole { self.ruby.cuts.clear(); } else {
            self.ruby.cuts.insert(parts.holder, parts.own[range.start].start..parts.own[range.end - 1].end);
            if let Some(own) = column.own.filter(|_| !group) {
                self.ruby.cuts.insert(column.node, 0..1);
                // The element goes on without an edge.
                let sides = self.inline_sides(own);
                let style = Arc::make_mut(&mut self.styles[own]);
                for side in [(!begins).then_some(sides[0]), (!ends).then_some(sides[1])].into_iter().flatten() {
                    style.margin[side] = Length::Px(0.0);
                    style.padding[side] = Length::Px(0.0);
                    style.border_width[side] = Length::Px(0.0);
                }
            }
            for (note, starts) in &parts.notes {
                let children = &self.doc.nodes[*note].children;
                let blank = |at: usize| matches!(&self.doc.nodes[children[at]].kind, NodeKind::Text(text) | NodeKind::Cdata(text) if super::blank(text));
                let from = starts[range.clone()].iter().flatten().next().copied();
                let to = starts[range.end..].iter().flatten().next().copied().unwrap_or(children.len());
                let mut own = from.map_or(0..0, |from| from..to);
                while !own.is_empty() && blank(own.start) { own.start += 1; }
                while !own.is_empty() && blank(own.end - 1) { own.end -= 1; }
                self.ruby.cuts.insert(*note, own);
            }
        }
        for (note, _) in &parts.notes { self.forget(*note); }
        let mut bases = if group { parts.bases[range.clone()].to_vec() } else { vec![self.column_widths(column, parts.depth)] };
        let columns = parts.columns.start + columns.start..parts.columns.start + columns.end;
        let beside = [parts.beside[0] && begins, parts.beside[1] && ends];
        let known = self.settle_unit(&found, segment, parts.unit, columns, &mut bases, beside, ends, parts.depth);
        // Its annotations come behind the edge of the column then.
        if !whole && !group { self.ruby.rooms[parts.columns.start].tail = known.1[1]; }
        known
    }

    /// Lay out what does not fit on its line in parts. False if it is none of
    /// these, or fits.
    #[inline(never)]
    pub(super) fn ruby_parts(&mut self, unit: usize, link: Option<usize>, depth: usize) -> bool {
        let Some(parts) = self.ruby.parts.get(&unit).map(|parts| parts.0.clone()) else { return false };
        let Some((known, end)) = self.unit_places(unit) else { return false };
        let (width, over) = self.ruby.units[&unit];
        let ahead = self.ahead_of(&known.lines, end, false, Some(unit));
        let gap = |engine: &Self| if engine.flow.space_pending && !engine.flow.atoms.is_empty() { engine.flow.pending_space_width } else { 0 };
        let room = |engine: &Self| engine.flow.line_end().saturating_sub(engine.flow.x).saturating_sub(gap(engine));
        let fits = |engine: &Self| width.saturating_add(over[1].max(ahead)).saturating_add(if engine.flow.atoms.is_empty() { over[0] } else { 0 }) <= room(engine);
        if fits(self) { return false; }
        let count = parts.starts.len();
        let place = known.lines.breaks.get(known.start).copied().unwrap_or(Break::Never);
        let open = place.soft() && wraps(self.styles[self.parents[unit].unwrap_or(unit)].white_space);
        let need = |engine: &mut Self, from: usize, to: usize| {
            let (width, over) = engine.settle_parts(&parts, from..to);
            width.saturating_add(if engine.flow.atoms.is_empty() { over[0] } else { 0 }).saturating_add(if to == count { over[1].max(ahead) } else { 0 })
        };
        let mut from = 0;
        while from < count && !self.finished() {
            let ends = &parts.ends[parts.ends.partition_point(|end| end.0 <= from)..];
            let to = |at: usize| ends.get(at).map_or(count, |end| end.0);
            let least = need(self, from, to(0));
            if least > room(self) {
                if from == 0 && open && !self.flow.atoms.is_empty() {
                    self.end_line_at(place);
                    self.flow.space_pending = false;
                    if !fits(self) { continue; }
                    self.settle_parts(&parts, 0..count);
                    return false;
                }
                self.make_room(least.saturating_add(gap(self)));
            }
            // As many as fit, and at least one.
            let room = room(self);
            let (mut fit, mut step) = (0, 1);
            while fit + step <= ends.len() && need(self, from, to(fit + step)) <= room { fit += step; step *= 2; }
            let mut over = (fit + step).min(ends.len() + 1);
            while over - fit > 1 {
                let middle = fit + (over - fit) / 2;
                if need(self, from, to(middle)) <= room { fit = middle; } else { over = middle; }
            }
            let next = to(fit);
            self.settle_parts(&parts, from..next);
            self.place_parts(&parts, from..next, link, depth);
            if let Some(end) = ends.get(fit).filter(|_| !self.finished()) {
                self.current_node = parts.starts[end.0];
                self.end_line_at(end.1);
                self.flow.space_pending = false;
            }
            from = next;
        }
        self.settle_parts(&parts, 0..count);
        self.last_inline_unforced = None;
        true
    }

    /// Lay out the parts of one line, and their annotations behind them.
    fn place_parts(&mut self, parts: &Parts, range: Range<usize>, link: Option<usize>, depth: usize) {
        let whole = range == (0..parts.starts.len());
        let style = self.styles[parts.unit].clone();
        let column = self.ruby.columns.get(&parts.unit).copied();
        let from = self.atoms.len();
        let own = column.and_then(|at| self.ruby.found.columns[at].own);
        let before = own.and_then(|own| self.spans[own]).filter(|_| range.start > 0);
        match column { Some(at) => self.place_column(parts.unit, at, &style, link, depth), None => self.inline(parts.unit, &style, link, depth) }
        if let (Some(own), Some(before)) = (own, before) {
            // The element reaches from its first line to this one.
            if let Some(span) = &mut self.spans[own] { span.start = before.start; }
            let mut boxes: Vec<_> = self.text_inline_boxes.iter_mut().rev().filter(|item| item.node == own).take(2).collect();
            if let [last, first] = &mut boxes[..] {
                for side in 0..4 { last.edges[side] = last.edges[side].max(first.edges[side]); }
                first.edges = last.edges;
            }
        }
        if !whole {
            for &(note, _) in &parts.notes {
                if self.ruby.cuts.get(&note).is_none_or(|own| own.is_empty()) { continue; }
                // It has a box on each line, and the first one stands for it.
                let first = self.boxes.detach(note);
                self.walk(note, link, depth + 1);
                if let Some(first) = first { self.boxes.add_other(note, first); }
            }
        }
        if let Some(column) = column {
            let over = self.ruby.rooms[column].over[1];
            self.ruby.line.rows.push(Row { segment: parts.segment, column, from, to: self.atoms.len(), over });
        } else if range.end < parts.starts.len() {
            // White space and boxes outside of the flow.
            let mode = std::mem::replace(&mut self.flow.white_space, style.white_space);
            let doc = self.doc;
            for &child in &doc.nodes[parts.holder].children[parts.own[range.end - 1].end..parts.own[range.end].start] { self.walk(child, link, depth + 1); }
            self.flow.white_space = mode;
        }
    }
}
