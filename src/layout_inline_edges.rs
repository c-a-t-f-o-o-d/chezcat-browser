//! The room for the edges of inline elements. An edge takes its room in the
//! order of the text, like a letter. In the complete line it stands beside
//! the outermost box of its element, whatever order the boxes have there.
//! https://www.w3.org/TR/css-writing-modes-4/#bidi-box-model
use super::*;

/// The margin, border and padding of an element on one side.
#[derive(Clone, Debug)]
pub(super) struct Rim {
    node: usize,
    /// Whether it is on the right side.
    right: bool,
    /// Whether the element begins here, in the order of the text.
    begins: bool,
    width: i32,
    /// The boxes of the element. Without an end more can follow.
    from: usize,
    to: Option<usize>,
}

/// The edge of an element that stands in another inline element.
#[derive(Clone, Copy)]
pub(super) struct Inner { node: usize, right: bool, width: i32 }

impl Engine<'_> {
    /// Whether the lines of an inline element begin on its right side. The
    /// element around it says so.
    pub(super) fn begins_right(&self, node: usize) -> bool {
        self.styles[self.parents[node].unwrap_or(node)].spacing_rtl
    }

    pub(super) fn begin_edge(&mut self, node: usize, right: bool, width: i32) {
        if width == 0 { return; }
        self.flow.lead = self.flow.lead.saturating_add(width);
        self.flow.rims.push(Rim { node, right, begins: true, width, from: self.atoms.len(), to: None });
    }

    /// The element ends, whose boxes begin at a place.
    pub(super) fn end_edge(&mut self, node: usize, start: usize, right: bool, width: i32) {
        let to = Some(self.atoms.len());
        // Only elements inside of this one stand behind it.
        if let Some(rim) = self.flow.rims.iter_mut().rev().find(|rim| rim.begins && rim.node == node) { rim.to = to; }
        if width == 0 { return; }
        let Some(&last) = self.flow.atoms.last().filter(|&&last| last >= start) else { return };
        let room = &mut self.atoms[last].order.room[1];
        *room = room.saturating_add(width);
        self.flow.rims.push(Rim { node, right, begins: false, width, from: start, to });
    }

    /// End the line because the next content does not fit. The edges of the
    /// elements that begin with this content go to the next line with it.
    pub(super) fn wrap_line(&mut self) {
        if let Some(line) = self.flow.first_line.take() { self.note_first_line(line); }
        self.flow.soft = true;
        let lead = std::mem::take(&mut self.flow.lead);
        if lead == 0 { return self.finish_line(false, 0); }
        self.flow.x = self.flow.x.saturating_sub(lead);
        let last = self.flow.atoms.last().copied();
        let (next, own): (Vec<Rim>, Vec<Rim>) = std::mem::take(&mut self.flow.rims).into_iter()
            .partition(|rim| rim.begins && last.is_none_or(|last| rim.from > last));
        if let Some(last) = last {
            // White space can reach the end of the line now, unless an
            // element ends behind it.
            self.atoms[last].hanging_barrier_after &= own.iter().any(|rim| !rim.begins && rim.to == Some(last + 1));
        }
        self.flow.rims = own;
        self.finish_line(false, 0);
        self.flow.rims = next;
        self.flow.lead = lead;
        self.flow.x = self.flow.x.saturating_add(lead).clamp(-MAX_HEIGHT, MAX_HEIGHT);
    }

    /// Whether an edge of the line is not on the side where its text is.
    pub(super) fn turned_edges(&self) -> bool { self.flow.rims.iter().any(|rim| rim.right == rim.begins) }

    /// Find the room on the left and on the right side of each box of the
    /// line, if there is any. `places` has the place of each box in the order
    /// from the left side, if that is not the order of the text.
    pub(super) fn edge_room(&mut self, atoms: &[usize], places: Option<&[usize]>) -> Vec<[i32; 2]> {
        let rims = std::mem::take(&mut self.flow.rims);
        if rims.is_empty() { return Vec::new(); }
        let mut room = vec![[0i32; 2]; atoms.len()];
        let mut inner = Vec::new();
        for rim in &rims {
            let from = atoms.partition_point(|&atom| atom < rim.from);
            let to = rim.to.map_or(atoms.len(), |to| atoms.partition_point(|&atom| atom < to));
            // The edge of an element without a box belongs to the next one.
            let boxes = from..to.max(from + usize::from(from < atoms.len()));
            let outer = match places {
                Some(places) if rim.right => boxes.max_by_key(|&at| places[at]),
                Some(places) => boxes.min_by_key(|&at| places[at]),
                None if rim.right => boxes.last(),
                None => boxes.min(),
            };
            if let Some(at) = outer {
                let side = &mut room[at][usize::from(rim.right)];
                *side = side.saturating_add(rim.width);
                if self.parents[rim.node].is_some_and(|parent| self.inline_boxes[parent]) {
                    inner.push((at, Inner { node: rim.node, right: rim.right, width: rim.width }));
                }
            }
        }
        inner.sort_by_key(|edge| edge.0);
        for part in inner.chunk_by(|one, other| one.0 == other.0) {
            let start = self.inner_edges.len();
            self.inner_edges.extend(part.iter().map(|edge| edge.1));
            self.atoms[atoms[part[0].0]].order.inner = [start, self.inner_edges.len()].map(|at| at as u32);
        }
        room
    }
}

/// What says which elements stand in another one.
#[derive(Clone, Copy)]
pub(super) struct Beside<'a> {
    pub(super) parents: &'a [Option<usize>],
    pub(super) inline: &'a [bool],
    pub(super) edges: &'a [Inner],
}

impl Beside<'_> {
    /// How far an inline element reaches on the left and on the right side of
    /// a box in it: over its margins and the edges of elements between them.
    pub(super) fn reach(self, node: usize, atom: &Atom) -> [i32; 2] {
        let mut reach = atom.order.margin;
        let [start, end] = atom.order.inner.map(|at| at as usize);
        for edge in &self.edges[start..end] {
            let mut around = std::iter::successors(self.parents[edge.node], |&parent| self.parents[parent]).take_while(|&parent| self.inline[parent]);
            if around.any(|parent| parent == node) {
                let side = &mut reach[usize::from(edge.right)];
                *side = side.saturating_add(edge.width);
            }
        }
        reach
    }
}

#[cfg(test)]
#[path = "layout_inline_edges_tests.rs"]
mod tests;
