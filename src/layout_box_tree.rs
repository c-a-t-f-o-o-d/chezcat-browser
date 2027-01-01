//! The boxes that layout produces. A box has its own identity, a kind, a place
//! in the tree and, if one made it, an element. Boxes are numbered in the
//! order in which they are finished, so every box follows its descendants,
//! and laying something out again discards the boxes from a number on.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct BoxId(usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BoxKind {
    Block,
    Flex,
    Grid,
    Table,
    TableCell,
    /// A row has no element when consecutive cells made it.
    TableRow,
    /// Where an inline element without content or a line break stands. It
    /// takes no part in the layout.
    Place,
}

impl BoxId {
    pub(super) fn index(self) -> usize { self.0 }
}

impl BoxKind {
    pub(super) fn of(display: Display) -> Self {
        match display {
            Display::Flex | Display::InlineFlex => Self::Flex,
            Display::Grid | Display::InlineGrid => Self::Grid,
            Display::Table | Display::InlineTable => Self::Table,
            _ => Self::Block,
        }
    }
}

/// Position and size of a finished box.
#[derive(Default)]
pub(super) struct BoxRecord {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) natural_height: i32,
    pub(super) definite_height: bool,
    pub(super) first_empty_baseline: Option<i32>, // Relative to this box's border top.
    pub(super) last_empty_baseline: Option<i32>,
    pub(super) padding: [i32; 4],
    pub(super) border: [i32; 4],
    pub(super) formatting: Option<FormattingContext>,
}

impl BoxRecord {
    pub(super) fn grid_complete(&self) -> bool {
        !matches!(&self.formatting, Some(FormattingContext::Grid(group)) if !group.complete)
    }

    pub(super) fn outer_height(&self) -> i32 {
        self.height + self.padding[0] + self.padding[2] + self.border[0] + self.border[2]
    }
}

pub(super) struct LayoutBox {
    pub(super) kind: BoxKind,
    pub(super) node: Option<usize>,
    pub(super) parent: Option<BoxId>,
    pub(super) children: Vec<BoxId>,
    pub(super) record: BoxRecord,
    pub(super) drawing: Drawing,
}

pub(super) struct BoxTree {
    boxes: Vec<LayoutBox>,
    /// Boxes without a parent so far, in ascending order.
    roots: Vec<BoxId>,
    /// The principal box of each node. Rows are left out, because sizes and
    /// containing blocks that are looked up by node never come from a row.
    /// Places are left out as well.
    principal: Vec<Option<BoxId>>,
    /// The further boxes of nodes with several.
    others: Vec<BoxId>,
    /// Places on lines that are not complete.
    open_places: Vec<OpenPlace>,
}

struct OpenPlace {
    id: BoxId,
    /// The box whose lines hold the place.
    context: Option<usize>,
    ascent: i32,
    stand: line_boxes::Stand,
}

impl BoxTree {
    pub(super) fn new(nodes: usize) -> Self {
        Self { boxes: Vec::new(), roots: Vec::new(), principal: vec![None; nodes], others: Vec::new(), open_places: Vec::new() }
    }

    /// The number of finished boxes, which the next box will have.
    pub(super) fn len(&self) -> usize {
        self.boxes.len()
    }

    /// Finish a box. It becomes the parent of every box without one that was
    /// finished since `start`.
    pub(super) fn push(&mut self, kind: BoxKind, node: Option<usize>, start: usize, record: BoxRecord, drawing: Drawing) -> BoxId {
        let id = BoxId(self.boxes.len());
        let first = self.roots.partition_point(|root| root.0 < start);
        let children = self.roots.split_off(first);
        for &child in &children {
            self.boxes[child.0].parent = Some(id);
            // A cell is laid out as a block. Its row makes it a cell.
            if kind == BoxKind::TableRow && self.boxes[child.0].kind != BoxKind::Place {
                self.boxes[child.0].kind = BoxKind::TableCell;
            }
        }
        self.boxes.push(LayoutBox { kind, node, parent: None, children, record, drawing });
        self.roots.push(id);
        if let Some(node) = node.filter(|_| !matches!(kind, BoxKind::TableRow | BoxKind::Place)) {
            debug_assert!(self.principal[node].is_none(), "node {node} already has a box");
            self.principal[node] = Some(id);
        }
        id
    }

    /// Give the boxes without a parent that were finished since `start` to a
    /// box that was finished before them.
    pub(super) fn adopt(&mut self, parent: BoxId, start: usize) {
        debug_assert!(parent.0 < start);
        let first = self.roots.partition_point(|root| root.0 < start);
        for child in self.roots.split_off(first) {
            self.boxes[child.0].parent = Some(parent);
            self.boxes[parent.0].children.push(child);
        }
    }

    /// Discard every box finished since there were `len`.
    pub(super) fn truncate(&mut self, len: usize) {
        for (index, discarded) in self.boxes.drain(len..).enumerate() {
            if let Some(node) = discarded.node {
                if self.principal[node] == Some(BoxId(len + index)) {
                    self.principal[node] = None;
                }
            }
        }
        self.roots.truncate(self.roots.partition_point(|root| root.0 < len));
        self.open_places.retain(|place| place.id.0 < len);
        self.others.truncate(self.others.partition_point(|other| other.0 < len));
    }

    /// The last box of a node stands beside its first one.
    pub(super) fn add_other(&mut self, node: usize, first: BoxId) {
        if let Some(other) = self.principal[node].replace(first).filter(|other| *other != first) { self.others.push(other); }
    }

    pub(super) fn others(&self) -> impl Iterator<Item = (usize, &BoxRecord)> {
        self.others.iter().map(|id| &self.boxes[id.0]).filter_map(|item| Some((item.node?, &item.record)))
    }

    /// Finish a place. Its line gives it a height above the base line later.
    pub(super) fn push_place(&mut self, node: usize, record: BoxRecord, ascent: i32, stand: line_boxes::Stand, context: Option<usize>, drawing: Drawing) {
        let id = self.push(BoxKind::Place, Some(node), self.boxes.len(), record, drawing);
        self.open_places.push(OpenPlace { id, context, ascent, stand });
    }

    /// Put the places of a finished line on its base line. `shift` is the
    /// alignment of the line and `end` the end of its content before that.
    /// `mirror` is the sum of the upper and the lower edge of a line whose
    /// letters stand on their upper side.
    pub(super) fn close_places(&mut self, context: Option<usize>, baseline: i32, shift: i32, end: i32, sides: Option<i32>, mirror: Option<i32>, line: &[line_boxes::Side]) {
        let boxes = &mut self.boxes;
        self.open_places.retain(|place| {
            if place.context != context { return true; }
            let record = &mut boxes[place.id.0].record;
            // A space at the end of a line takes no room.
            record.x = record.x.min(end.saturating_sub(record.width));
            // On a line from the right side, `sides` is the sum of both ends.
            if let Some(sides) = sides { record.x = sides.saturating_sub(record.x).saturating_sub(record.width); }
            record.x = record.x.saturating_add(shift);
            record.y = baseline.saturating_sub(place.ascent).saturating_sub(place.stand.raise).saturating_sub(Engine::above(line, place.stand.apart));
            if let Some(sum) = mirror { record.y = sum.saturating_sub(record.y).saturating_sub(record.height); }
            false
        });
    }

    /// Make room at `from` in a line that is not complete.
    pub(super) fn shift_places(&mut self, context: Option<usize>, from: i32, width: i32) {
        for place in self.open_places.iter().filter(|place| place.context == context) {
            let record = &mut self.boxes[place.id.0].record;
            if record.x >= from { record.x = record.x.saturating_add(width); }
        }
    }

    /// The same for a complete line. Each step says how far what stands from
    /// a place on has gone.
    pub(super) fn stretch_places(&mut self, context: Option<usize>, steps: &[(i32, i32)]) {
        for place in self.open_places.iter().filter(|place| place.context == context) {
            let record = &mut self.boxes[place.id.0].record;
            let step = steps.partition_point(|step| step.0 <= record.x);
            if step > 0 { record.x = record.x.saturating_add(steps[step - 1].1); }
        }
    }

    pub(super) fn has_open_places(&self) -> bool { !self.open_places.is_empty() }

    pub(super) fn principal(&self, node: usize) -> Option<BoxId> {
        self.principal.get(node).copied().flatten()
    }

    pub(super) fn get(&self, node: usize) -> Option<&BoxRecord> {
        self.principal(node).map(|id| &self.boxes[id.0].record)
    }

    /// Hide a box from lookups by node while it is being changed.
    pub(super) fn detach(&mut self, node: usize) -> Option<BoxId> {
        self.principal[node].take()
    }

    pub(super) fn attach(&mut self, node: usize, id: BoxId) {
        self.principal[node] = Some(id);
    }

    pub(super) fn record_mut(&mut self, id: BoxId) -> &mut BoxRecord {
        &mut self.boxes[id.0].record
    }

    /// Principal boxes in the order of their nodes.
    pub(super) fn by_node(&self) -> impl Iterator<Item = (usize, &BoxRecord)> {
        self.principal.iter().enumerate()
            .filter_map(|(node, id)| id.map(|id| (node, &self.boxes[id.0].record)))
    }

    pub(super) fn all(&self) -> &[LayoutBox] {
        &self.boxes
    }

    pub(super) fn at(&self, id: BoxId) -> &LayoutBox {
        &self.boxes[id.0]
    }

    pub(super) fn range_mut(&mut self, range: std::ops::Range<usize>) -> impl Iterator<Item = &mut BoxRecord> {
        self.boxes[range].iter_mut().map(|item| &mut item.record)
    }

    pub(super) fn items_mut(&mut self, range: std::ops::Range<usize>) -> &mut [LayoutBox] { &mut self.boxes[range] }

    /// The node of a box, or of the nearest box around it that has one.
    pub(super) fn owner(&self, index: usize) -> Option<usize> {
        let mut item = &self.boxes[index];
        while item.node.is_none() {
            item = &self.boxes[item.parent?.0];
        }
        item.node
    }
}

#[cfg(test)]
thread_local! {
    /// The boxes of the last finished layout, for tests of the tree.
    pub(super) static FINISHED: std::cell::RefCell<Vec<FinishedBox>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
#[derive(Clone, Debug)]
pub(super) struct FinishedBox {
    pub(super) kind: BoxKind,
    pub(super) node: Option<usize>,
    pub(super) parent: Option<usize>,
    pub(super) children: Vec<usize>,
    pub(super) bounds: [i32; 4],
}

#[cfg(test)]
impl BoxTree {
    pub(super) fn publish(&self) {
        FINISHED.set(self.boxes.iter().map(|item| FinishedBox {
            kind: item.kind,
            node: item.node,
            parent: item.parent.map(|id| id.0),
            children: item.children.iter().map(|id| id.0).collect(),
            bounds: [item.record.x, item.record.y, item.record.width, item.record.height],
        }).collect());
    }
}
