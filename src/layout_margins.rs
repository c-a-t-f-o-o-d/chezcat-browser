//! Vertical margins that meet become one margin.
//! https://www.w3.org/TR/2011/REC-CSS2-20110607/box.html#collapsing-margins
//!
//! A margin stays open in its flow until a line, a border, padding or a box
//! with a flow of its own stands behind it. Until then the place of a box
//! without anything in it is open too, and what stands there waits.
use super::*;
use super::box_tree::BoxId;

/// The largest margin of each sign among those that have met.
#[derive(Clone, Copy, Default)]
pub(super) struct Strut { plus: i32, minus: i32 }

impl Strut {
    pub(super) fn with(self, margin: i32) -> Self {
        Self { plus: self.plus.max(margin), minus: self.minus.min(margin) }
    }
    pub(super) fn sum(self) -> i32 { self.plus.saturating_add(self.minus) }
}

/// Something in a box whose own place is still open.
pub(super) enum Waiting {
    Box(BoxId),
    Anchor(usize),
    Positioned(usize),
    Marker(std::ops::Range<usize>),
    Float(usize),
}

impl Engine<'_> {
    /// Whether the margins of this box do not meet those of its children. A
    /// flow that no block opened holds one box, which has a flow of its own.
    pub(super) fn own_flow(&self, index: usize, style: &Style) -> bool {
        self.flow.fresh || self.parents[index] == Some(0) || self.turns.holds(index) || Self::holds_floats(style)
    }

    /// Whether the style alone gives a block a flow of its own.
    pub(super) fn holds_floats(style: &Style) -> bool {
        style.display != Display::Block || style.flow_root() || [style.overflow.x, style.overflow.y].iter().any(|value| !matches!(value, css::OverflowValue::Visible | css::OverflowValue::Clip))
    }

    /// Where the next line would begin.
    pub(super) fn here(&self) -> i32 {
        self.flow.y.saturating_add(self.flow.strut.sum()).max(self.flow.floor).clamp(-MAX_HEIGHT, MAX_HEIGHT)
    }

    /// End the open margins, because something stands behind them.
    pub(super) fn settle(&mut self) {
        self.flow.y = self.here();
        self.flow.strut = Strut::default();
        (self.flow.floor, self.flow.cleared) = (i32::MIN, false);
        if self.flow.top.is_none() {
            self.flow.top = Some(self.flow.y);
            self.place_waiting(self.flow.waiting, self.flow.y);
        }
    }

    /// Keep what has just been placed for the time when the box has its place.
    pub(super) fn wait(&mut self, what: Waiting) {
        if self.flow.top.is_none() { self.waiting.push(what); }
    }

    /// All that waits in a box stands at its top.
    pub(super) fn place_waiting(&mut self, from: usize, y: i32) {
        for what in self.waiting.split_off(from.min(self.waiting.len())) {
            match what {
                Waiting::Box(id) => self.boxes.record_mut(id).y = y,
                Waiting::Anchor(anchor) => if let Some(anchor) = self.leaves.anchors.get_mut(anchor) { anchor.y = y; },
                Waiting::Positioned(entry) => if let Some(entry) = self.pending.get_mut(entry) { entry.y = y; },
                Waiting::Float(float) => self.settle_float(float, y),
                Waiting::Marker(runs) => for run in runs {
                    if let Some(run) = self.leaves.runs.get_mut(run) { run.y = y; }
                },
            }
        }
    }

    /// Open the place of a picture or control that is a block. Its line adds
    /// its margins again, so the upper one is taken back.
    pub(super) fn begin_block_line(&mut self, style: &Style) -> [i32; 2] {
        self.finish_line(false, 0);
        let available = (self.flow.right - self.flow.left).max(1);
        let [top, _, bottom, _] = self.edges(style.margin.clone(), available, style, true);
        if !self.clearance(style.clear, top) { self.flow.strut = self.flow.strut.with(top); }
        self.settle();
        self.flow.y = self.flow.y.saturating_sub(top);
        self.narrow();
        [top, bottom]
    }

    pub(super) fn end_block_line(&mut self, [top, bottom]: [i32; 2]) {
        let lines = self.flow.completed_lines;
        self.finish_line(false, 0);
        if self.flow.completed_lines == lines {
            // Nothing was placed.
            self.flow.y = self.flow.y.saturating_add(top);
            return;
        }
        self.flow.y = self.flow.y.saturating_sub(bottom);
        self.flow.strut = Strut::default().with(bottom);
        if self.flow.fresh { self.settle(); }
    }
}
