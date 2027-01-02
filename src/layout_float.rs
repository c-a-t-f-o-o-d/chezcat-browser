//! Floats: boxes at the left or right edge, with the lines beside them.
//! https://www.w3.org/TR/2011/REC-CSS2-20110607/visuren.html#floats
//!
//! The floats of a block formatting context stand in one list, in the order of
//! the document. None of them begins above the one before it, so a search from
//! the end can stop early. A float whose block has no place yet stands where
//! the block would begin, and moves with it.
use super::*;
use super::margins::Waiting;
use crate::text_breaks::Break;

/// A float with its margins, in the coordinates of the flow around it.
pub(super) struct Float {
    span: Span,
    /// Where its margin box stands now.
    at: (i32, i32),
    size: [i32; 2],
    /// The edges of its containing block.
    room: [i32; 2],
    right: bool,
    clear: [bool; 2],
    /// The highest place it was given.
    asked: i32,
    /// Its block has no place yet.
    waits: bool,
    /// The lowest edge on each side, up to this float.
    reach: [i32; 2],
    /// The last float before this one that reaches further down.
    taller: Option<usize>,
    /// The last float before this one that takes room beside itself.
    before: Option<usize>,
    /// It is a letter at the beginning of a block, which stands in the line.
    letter: bool,
    /// How much room it takes from each row of pixels beside it, if not the
    /// same from all.
    rows: Vec<i32>,
    /// The lowest edge of letters on each side, up to this float.
    letters: [i32; 2],
}

impl Float {
    pub(super) fn letter(span: Span, size: [i32; 2], room: [i32; 2], right: bool, rows: Vec<i32>) -> Self {
        Self { span, at: (0, 0), size, room, right, clear: [false; 2], asked: 0, waits: false, reach: [i32::MIN; 2], taller: None, before: None, letter: true, rows, letters: [i32::MIN; 2] }
    }

    /// The edge that the lines between two heights have beside it.
    fn edge(&self, y: i32, bottom: i32) -> i32 {
        let width = if self.rows.is_empty() { self.size[0] } else {
            let row = |y: i32| (y.saturating_sub(self.at.1).max(0) as usize).min(self.rows.len());
            self.rows[row(y)..row(bottom).max(row(y))].iter().copied().max().unwrap_or(0)
        };
        if self.right { self.at.0.saturating_add(self.size[0]).saturating_sub(width) } else { self.at.0.saturating_add(width) }
    }

    /// Whether it takes any room from the lines beside it.
    fn solid(&self) -> bool { self.size.iter().all(|&size| size > 0) }

    fn bottom(&self) -> i32 { self.at.1.saturating_add(self.size[1].max(0)) }
}

/// The flow around a float whose content is being laid out.
pub(super) struct OpenFloat {
    style: std::sync::Arc<Style>,
    margin: [i32; 4],
    /// The edges of a picture or control beside its content.
    sized: Option<[i32; 2]>,
    width: i32,
    context: Option<usize>,
    start: Mark,
    previous: Flow,
}

/// A float whose content has its places, from the corner of its box.
pub(super) struct EndedFloat {
    pub(super) style: std::sync::Arc<Style>,
    pub(super) margin: [i32; 4],
    pub(super) sized: Option<[i32; 2]>,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) span: Span,
}

/// A box with a flow of its own that has been placed beside floats before its
/// height was known.
pub(super) struct Beside {
    checkpoint: Checkpoint,
    margin: [i32; 4],
    needed: i32,
    /// Where it would stand without floats, and where it stands.
    from: i32,
    y: i32,
    pub(super) edges: [i32; 2],
    empty_lines: [Option<(usize, i32)>; 2],
    /// It stands below floats that it clears.
    pub(super) cleared: bool,
}

impl Flow {
    /// The end of the current line.
    pub(super) fn line_end(&self) -> i32 { self.right.saturating_sub(self.aside[1]).saturating_sub(self.pushed) }

    /// The left edge of the current line, without its indentation.
    pub(super) fn line_left(&self) -> i32 { self.left.saturating_add(self.aside[0]) }

    /// The height in which floats stand beside the current line.
    fn band(&self) -> i32 { self.tall.max(self.minimum_line_height).max(1) }

    /// Whether the line is empty and could be longer further down.
    fn crowded(&self) -> bool { self.aside != [0; 2] && self.atoms.is_empty() }
}

impl Engine<'_> {
    /// Whether the current flow has floats. A flow that no block opened takes
    /// none: its box is an item, a cell or a float itself.
    pub(super) fn has_floats(&self) -> bool { self.floats.len() > self.flow.floats }

    /// The edges that floats leave free between two heights, and where the
    /// next one of them ends.
    fn free_between(&self, end: usize, y: i32, bottom: i32) -> ([i32; 2], Option<i32>) {
        let (mut edges, mut next) = ([i32::MIN, i32::MAX], None);
        let start = self.flow.floats.min(end);
        // Floats that begin below this band cannot reach it.
        let above = start + self.floats[start..end].partition_point(|float| float.at.1 < bottom);
        let mut at = above.checked_sub(1);
        while let Some(index) = at.filter(|&index| index >= start) {
            #[cfg(test)]
            tests::STEPS.set(tests::STEPS.get() + 1);
            let float = &self.floats[index];
            if float.bottom() <= y { at = float.taller; continue; }
            if float.solid() {
                if float.right { edges[1] = edges[1].min(float.edge(y, bottom)); }
                else { edges[0] = edges[0].max(float.edge(y, bottom)); }
                next = Some(next.map_or(float.bottom(), |next: i32| next.min(float.bottom())));
            }
            at = float.before;
        }
        (edges, next)
    }

    /// Put a float as high as it can stand, and then as far to its side.
    fn place_float(&mut self, index: usize, asked: i32) {
        let start = self.flow.floats;
        let Float { size, room, right, clear, letter, .. } = self.floats[index];
        let previous = index.checked_sub(1).filter(|&previous| previous >= start).map(|previous| &self.floats[previous]);
        let mut reach = previous.map_or([i32::MIN; 2], |previous| previous.reach);
        let mut y = previous.map_or(asked, |previous| asked.max(previous.at.1));
        for side in 0..2 { if clear[side] { y = y.max(reach[side]); } }
        // Beside a letter there is only room for a float of its first line.
        let mut letters = previous.map_or([i32::MIN; 2], |previous| previous.letters);
        if !letter { y = y.max(letters[usize::from(right)]); }
        let x = loop {
            let (edges, next) = self.free_between(index, y, y.saturating_add(1));
            let (left, end) = (room[0].max(edges[0]), room[1].min(edges[1]));
            match next {
                Some(next) if left.saturating_add(size[0]) > end => y = next,
                _ => break if right { end.saturating_sub(size[0]) } else { left },
            }
        };
        let float = &mut self.floats[index];
        let (span, dx, dy) = (float.span, x.saturating_sub(float.at.0), y.saturating_sub(float.at.1));
        (float.at, float.asked) = ((x, y), asked);
        let bottom = float.bottom();
        let lowest = if letter { &mut letters } else { &mut reach };
        lowest[usize::from(right)] = lowest[usize::from(right)].max(bottom);
        let mut taller = index.checked_sub(1);
        while let Some(at) = taller {
            if at < start { taller = None; }
            else if self.floats[at].bottom() <= bottom { taller = self.floats[at].taller; }
            else { break; }
        }
        let before = index.checked_sub(1).filter(|&before| before >= start)
            .and_then(|before| if self.floats[before].solid() { Some(before) } else { self.floats[before].before });
        let float = &mut self.floats[index];
        (float.reach, float.taller, float.before, float.letters) = (reach, taller, before, letters);
        if (dx, dy) != (0, 0) { self.move_span(span, dx, dy); }
    }

    /// The block of a waiting float has its place now.
    pub(super) fn settle_float(&mut self, index: usize, y: i32) {
        if self.floats[index].asked != y { self.place_float(index, y); }
        self.floats[index].waits = false;
    }

    /// Let the waiting floats stand where their block would begin now.
    fn hang(&mut self, y: i32) {
        if self.floats.last().is_none_or(|last| !last.waits || last.asked == y) { return; }
        let first = (self.flow.floats..self.floats.len()).rev().take_while(|&index| self.floats[index].waits).last();
        for index in first.unwrap_or(self.floats.len())..self.floats.len() { self.place_float(index, y); }
    }

    fn stand(&mut self, float: Float, y: i32) {
        self.floats.push(float);
        self.place_float(self.floats.len() - 1, y);
    }

    /// Place a letter at the beginning of the line, and say how far down it
    /// went to find its room.
    pub(super) fn stand_letter(&mut self, float: Float, y: i32) -> i32 {
        self.stand(float, y);
        self.flow.letter = true;
        self.floats[self.floats.len() - 1].at.1.saturating_sub(y)
    }

    /// A float on the line of a letter goes to the edge, and the letter moves
    /// away from it. One that would have to begin below the letter stays
    /// beside it.
    fn stand_before_letter(&mut self, float: Float, y: i32) -> Result<(), Float> {
        let Some(letter) = self.floats.last().filter(|last| self.flow.letter && last.letter && last.right == float.right && last.at.1 >= y && float.clear == [false; 2]) else { return Err(float) };
        if float.size[0].saturating_add(letter.size[0]) > self.flow.right.saturating_sub(self.flow.left) { return Err(float); }
        let asked = letter.at.1;
        let Some(letter) = self.floats.pop() else { return Err(float) };
        self.stand(float, y);
        self.stand(letter, asked);
        Ok(())
    }

    /// The line of a letter is complete. The letter is a part of it, so it
    /// moves with it.
    pub(super) fn align_letter(&mut self, align: Align, spare: i32) {
        self.flow.letter = false;
        let Some(at) = (self.flow.floats..self.floats.len()).rev().find(|&at| self.floats[at].letter) else { return };
        let float = &mut self.floats[at];
        let moved = match align { Align::Center => spare / 2, Align::Right => spare, _ => 0 };
        let moved = if float.right { moved - spare } else { moved };
        if moved == 0 { return; }
        float.at.0 = float.at.0.saturating_add(moved);
        let span = float.span;
        self.move_span(span, moved, 0);
    }

    /// Fit the current line between the floats beside it.
    pub(super) fn narrow(&mut self) {
        if !self.has_floats() { return; }
        let y = self.here();
        self.hang(y);
        let (edges, _) = self.free_between(self.floats.len(), y, y.saturating_add(self.flow.band()));
        let aside = [edges[0].saturating_sub(self.flow.left).max(0), self.flow.right.saturating_sub(edges[1]).max(0)];
        if self.flow.atoms.is_empty() {
            let shift = aside[0] - self.flow.aside[0];
            self.flow.x = self.flow.x.saturating_add(shift);
            if shift != 0 { self.boxes.shift_places(self.inline_context, i32::MIN, shift); }
            (self.flow.aside, self.flow.pushed) = (aside, 0);
        } else {
            // The boxes of the line move when it is complete.
            self.flow.pushed = aside[0] - self.flow.aside[0];
            self.flow.aside[1] = aside[1];
        }
    }

    /// Move an empty line down to the end of the next float beside it.
    pub(super) fn step_down(&mut self) -> bool {
        if !self.flow.crowded() { return false; }
        self.settle();
        let y = self.flow.y;
        let (_, next) = self.free_between(self.floats.len(), y, y.saturating_add(self.flow.band()));
        // No line begins below the end of the page.
        let Some(next) = next.map(|next| next.min(MAX_HEIGHT)).filter(|&next| next > y) else { return false };
        self.flow.y = next;
        self.narrow();
        true
    }

    /// Move an empty line down until this width fits beside the floats.
    pub(super) fn make_room(&mut self, width: i32) {
        while self.flow.crowded() && self.flow.x.saturating_add(width) > self.flow.line_end() && self.step_down() {}
    }

    /// Something with this height above and below the baseline joins the line.
    pub(super) fn deepen(&mut self, [ascent, descent]: [i32; 2]) {
        if !self.has_floats() { return; }
        let tall = self.flow.ascent.max(ascent).saturating_add(self.flow.descent.max(descent));
        if tall > self.flow.band() { self.flow.tall = tall; self.narrow(); }
    }

    /// Text with this style joins the line.
    pub(super) fn deepen_for(&mut self, style: &Style) {
        if self.has_floats() { let (ascent, descent) = self.line_metrics(style); self.deepen(self.reach(self.standing(), [ascent, descent])); }
    }

    /// The line is complete. What went to the next one no longer counts.
    pub(super) fn measure_line(&mut self) {
        if self.flow.tall == 0 || self.flow.atoms.is_empty() { return; }
        self.flow.tall = self.flow.ascent.saturating_add(self.flow.descent);
        self.narrow();
    }

    /// Find room in the lines for a picture, a control or an inline block, and
    /// return the space that stands before it.
    pub(super) fn enter_line(&mut self, width: i32, depths: [i32; 2]) -> i32 {
        let gap = if self.flow.space_pending && !self.flow.atoms.is_empty() { self.flow.pending_space_width } else { 0 };
        self.fit_line(gap, width, depths)
    }

    pub(super) fn fit_line(&mut self, gap: i32, width: i32, depths: [i32; 2]) -> i32 {
        self.deepen(depths);
        let ends = !matches!(self.flow.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap | WhiteSpace::Pre)
            && !self.flow.atoms.is_empty() && self.flow.x + gap + width > self.flow.line_end();
        let gap = if ends { 0 } else { gap };
        if ends {
            self.end_line_at(Break::Hyphen);
            self.deepen(depths);
        } else {
            self.flow.x += gap;
        }
        self.make_room(width);
        gap
    }

    /// Place the floats that found no room beside the line that has ended.
    pub(super) fn begin_line(&mut self) {
        for float in std::mem::take(&mut self.flow.late) { self.stand(float, self.flow.y); }
        self.narrow();
    }

    /// `clear` of a line break.
    pub(super) fn clear_line(&mut self, sides: css::FloatSide) {
        let sides = sides.sides(self.flow.rtl);
        if sides == [false; 2] || !self.has_floats() { return; }
        self.settle();
        self.flow.y = self.flow.y.max(self.lowest(sides));
        self.narrow();
    }

    /// The lowest edge of the floats on these sides.
    fn lowest(&self, sides: [bool; 2]) -> i32 {
        self.floats.get(self.flow.floats..).and_then(<[Float]>::last).map_or(i32::MIN, |last| {
            (0..2).filter(|&side| sides[side]).map(|side| last.reach[side].max(last.letters[side])).max().unwrap_or(i32::MIN)
        })
    }

    /// Where a block can begin that does not stand beside letters: one with a
    /// letter of its own, or with a flow of its own.
    /// https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#short-para-initial-letter
    fn below_letters(&self) -> i32 {
        self.floats.get(self.flow.floats..).and_then(<[Float]>::last).map_or(i32::MIN, |last| last.letters[0].max(last.letters[1]))
    }

    /// Take the floats of a flow away that ends, and say how far down they reach.
    pub(super) fn end_floats(&mut self) -> i32 {
        let lowest = self.lowest([true; 2]);
        self.floats.truncate(self.flow.floats);
        lowest
    }

    /// The clearance of a block with this upper margin. With it the border
    /// does not begin above the floats, whatever its margins ask for.
    /// https://www.w3.org/TR/2011/REC-CSS2-20110607/visuren.html#flow-control
    pub(super) fn clearance(&mut self, sides: css::FloatSide, margin: i32) -> bool {
        self.clear_to(sides, margin, false)
    }

    /// The clearance of the block that begins now.
    pub(super) fn block_clearance(&mut self, block: usize, sides: css::FloatSide, margin: i32) -> bool {
        let beyond = !self.initials.none() && (self.initials.begins(block) || Self::holds_floats(&self.styles[block]));
        self.clear_to(sides, margin, beyond)
    }

    fn clear_to(&mut self, sides: css::FloatSide, margin: i32, beyond_letters: bool) -> bool {
        let sides = sides.sides(self.flow.rtl);
        if sides == [false; 2] && !beyond_letters || !self.has_floats() { return false; }
        let (y, before) = (self.flow.y, self.flow.strut);
        self.flow.strut = before.with(margin);
        let place = self.here();
        self.hang(place);
        let lowest = |engine: &Self| engine.lowest(sides).max(if beyond_letters { engine.below_letters() } else { i32::MIN });
        let cleared = place < lowest(self);
        self.flow.strut = before;
        if !cleared { return false; }
        // The blocks around it do not move with this margin any more.
        self.settle();
        (self.flow.y, self.flow.strut, self.flow.floor) = (y, before.with(margin), lowest(self));
        true
    }

    /// An empty block with `clear` at the end of a box.
    pub(super) fn clear_end(&mut self, sides: css::FloatSide) {
        self.finish_line(false, 0);
        if self.clearance(sides, 0) {
            (self.flow.y, self.flow.strut, self.flow.floor) = (self.here(), Default::default(), i32::MIN);
            self.flow.cleared = true;
        }
    }

    /// The edges for a box with a flow of its own, which stands beside floats
    /// and not under them. Its content needs the given width.
    pub(super) fn beside(&mut self, margin: [i32; 4], needed: i32, height: i32) -> [i32; 2] {
        loop {
            let y = self.flow.y;
            let (free, next) = self.free_between(self.floats.len(), y, y.saturating_add(height.max(1)));
            // Its margins can lie under a float.
            let left = self.flow.left.max(free[0].saturating_sub(margin[3].max(0)));
            let right = self.flow.right.min(free[1].saturating_add(margin[1].max(0)));
            match next {
                Some(next) if (left, right) != (self.flow.left, self.flow.right)
                    && right.saturating_sub(left) < needed.saturating_add(margin[1]).saturating_add(margin[3]) => self.flow.y = next,
                _ => return [left, right],
            }
        }
    }

    /// The edges for such a box, and what it takes to try others when its
    /// height is known, if floats stand further down.
    pub(super) fn stand_beside(&mut self, margin: [i32; 4], needed: i32) -> ([i32; 2], Option<Box<Beside>>) {
        let from = self.flow.y;
        let edges = self.beside(margin, needed, 1);
        let y = self.flow.y;
        let more = self.lowest([true; 2]) > y.saturating_add(1);
        (edges, more.then(|| Box::new(Beside {
            checkpoint: self.checkpoint(), margin, needed, from, y, edges,
            empty_lines: [self.flow.first_empty_line, self.flow.last_empty_line], cleared: false,
        })))
    }

    /// The box has its height now, and floats beside its lower part can leave
    /// it less room. Then it is taken back and gets the edges for its height.
    pub(super) fn try_again(&mut self, index: usize, tried: &mut Beside, tall: &mut i32) -> bool {
        let below = self.flow.y;
        let height = below.saturating_sub(tried.y);
        if height <= *tall || self.finished() { return false; }
        self.flow.y = tried.from;
        let edges = self.beside(tried.margin, tried.needed, height);
        let y = std::mem::replace(&mut self.flow.y, below);
        if (edges, y) == (tried.edges, tried.y) { return false; }
        let Some((nodes, cost)) = self.relayout_nodes(vec![index]) else {
            self.reached(LayoutLimit::FlexRepeat, index);
            return false;
        };
        self.flex_relayout -= cost;
        self.rewind(&tried.checkpoint, &nodes, &mut []);
        (self.flow.y, self.flow.strut) = (y, Default::default());
        [self.flow.first_empty_line, self.flow.last_empty_line] = tried.empty_lines;
        (tried.edges, tried.y, *tall) = (edges, y, height);
        true
    }

    /// Whether an element is laid out as a picture or control of its own size.
    fn sized_content(&self, index: usize, style: &Style) -> bool {
        let NodeKind::Element { tag, .. } = &self.doc.nodes[index].kind else { return false };
        !style.skip_contents && (tag == "img" || self.video(index) || self.canvas(index) || self.vector(index)
            || forms::kind(self.doc, index).is_some())
    }

    /// Lay out a floating box on its own and find its place. Only this short
    /// driver stays on the stack while the content is laid out.
    pub(super) fn float(&mut self, index: usize, link: Option<usize>, depth: usize) {
        if self.outside_marker(index) { return self.walk_marker(index, link, depth); }
        let letter = self.initials.holds(index);
        let separator = self.pending_separator;
        if letter { self.settle(); }
        let open = self.open_float(index, depth);
        // A letter is a part of the text around it.
        if letter { self.pending_separator = separator; }
        self.walk(index, link, depth);
        if letter { self.close_letter(index, open); } else { self.close_float(index, open); }
    }

    #[inline(never)]
    pub(super) fn open_float(&mut self, index: usize, depth: usize) -> Box<OpenFloat> {
        let style = self.styles[index].clone();
        let available = (self.flow.right - self.flow.left).max(1);
        let margin = self.edges(style.margin.clone(), available, &style, true);
        let padding = self.edges(style.padding.clone(), available, &style, false);
        let border = self.border(&style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let sized = self.sized_content(index, &style);
        let mut used = if sized { style.clone() } else {
            // https://www.w3.org/TR/2011/REC-CSS2-20110607/visudet.html#float-width
            let room = (available - margin[1] - margin[3] - horizontal).max(0);
            let width = self.dimension(style.width.clone(), Some(available), &style, horizontal).unwrap_or_else(|| {
                let intrinsic = self.intrinsic(index, depth);
                room.max((intrinsic.minimum - horizontal).max(0)).min((intrinsic.preferred - horizontal).max(0))
            });
            let width = self.constrained(width, style.min_width.clone(), style.max_width.clone(), Some(available), &style, horizontal)
                .min(MAX_WIDTH);
            self.inline_block_style(&style, padding, border, width, self.flow.definite_height)
        };
        let own = std::sync::Arc::make_mut(&mut used);
        own.margin = [const { Length::Px(0.0) }; 4];
        own.legacy_align = None;
        own.display = style.display;
        let width = if sized { available } else {
            self.dimension(own.width.clone(), None, own, 0).unwrap_or(0) + horizontal
        };
        self.separate("\n");
        let mut flow = Flow::new(0, width.max(1), 0, Align::Left, style.white_space, (0, 0));
        if sized { flow.definite_height = self.flow.definite_height; }
        let previous = std::mem::replace(&mut self.flow, flow);
        self.styles[index] = used;
        Box::new(OpenFloat {
            style, margin, sized: sized.then_some([border[3] + padding[3], padding[1] + border[1]]), width,
            context: self.inline_context.replace(index), start: self.mark(), previous,
        })
    }

    /// Return to the flow around a float, and give back what its box needs.
    pub(super) fn end_float_flow(&mut self, index: usize, open: Box<OpenFloat>) -> EndedFloat {
        let OpenFloat { style, margin, sized, width, context, start, previous } = *open;
        self.finish_line(false, 0);
        let height = self.flow.y.max(0);
        let span = Span { start, end: self.mark() };
        (self.flow, self.inline_context) = (previous, context);
        self.styles[index] = style.clone();
        EndedFloat { style, margin, sized, width, height, span }
    }

    #[inline(never)]
    fn close_float(&mut self, index: usize, open: Box<OpenFloat>) {
        let EndedFloat { style, margin, sized, width, height, span } = self.end_float_flow(index, open);
        // Pictures and controls find their width while they are placed.
        let [left, right] = sized.map_or([0, width], |edges| {
            self.atoms[span.start.atoms..].last().map_or([0; 2], |atom| match atom.kind {
                AtomKind::Image { .. } => [atom.x - edges[0], atom.x + atom.width + edges[1]],
                _ => [atom.x, atom.x + atom.width],
            })
        });
        // The rest of its word follows a first letter.
        if self.first_letter(index) { self.pending_separator = ""; } else { self.separate("\n"); }
        self.used_margins.insert(index, margin);
        self.floated = true;
        self.move_span(span, margin[3] - left, margin[0]);
        let size = [right - left + margin[1] + margin[3], height + margin[0] + margin[2]];
        let float = Float {
            span, at: (0, 0), size, room: [self.flow.left, self.flow.right], right: style.float.sides(self.flow.rtl)[1],
            clear: style.clear.sides(self.flow.rtl), asked: 0, waits: false, reach: [i32::MIN; 2], taller: None, before: None,
            letter: false, rows: Vec::new(), letters: [i32::MIN; 2],
        };
        let y = self.here();
        // Beside a line that has begun it needs the room that is left there.
        let next = !self.flow.atoms.is_empty() && (!self.flow.late.is_empty()
            || size[0] > self.flow.line_end().saturating_sub(self.flow.x)
            || self.has_floats() && (self.floats[self.floats.len() - 1].at.1 > y || self.lowest(float.clear) > y));
        if next {
            self.flow.late.push(float);
        } else {
            if let Err(float) = self.stand_before_letter(float, y) { self.stand(float, y); }
            if self.flow.top.is_none() {
                let index = self.floats.len() - 1;
                self.floats[index].waits = true;
                self.wait(Waiting::Float(index));
            }
            self.narrow();
        }
        // It leaves nothing in the line itself.
        self.last_inline_unforced = Some((index, true));
    }
}

#[cfg(test)]
#[path = "layout_float_tests.rs"]
mod tests;
