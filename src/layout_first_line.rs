//! The first lines of blocks that have a style of their own. Nobody knows where
//! such a line ends before it is laid out. So the page is laid out with all of
//! the text on the first line, and again with a box that ends where the line
//! did. A line whose room is another one than before begins anew.
//! https://www.w3.org/TR/css-pseudo-4/#first-line-pseudo
use super::*;
use super::line_breaks::keeps_spaces;
use crate::text_breaks::{self, Break};

/// Where the first line of a block ends: before a node, or before one of the
/// characters of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cut { pub(super) node: usize, pub(super) at: usize }

/// What a node has to do with a first line.
#[derive(Clone, Copy, Debug)]
pub(super) enum Mark {
    /// The block of the line.
    Holder(usize),
    /// The box of the line, and a box around it that an outer block gives.
    Line(usize),
    Around,
    /// The text or the element that ends where the line does.
    Ends(usize),
    /// An element goes over the end of the line: its part there, and the other
    /// one with the node that it belongs to.
    First,
    Second(usize),
}

#[derive(Default)]
struct Line {
    cut: Option<Cut>,
    /// The room in the line where it begins and where it ends, for which the
    /// end was found.
    room: [i32; 2],
    /// What the current layout says.
    found: Option<Cut>,
    seen: Option<[i32; 2]>,
    /// The height and the baseline of the other lines.
    other: [i32; 3],
}

#[derive(Default)]
pub(super) struct Lines {
    marks: HashMap<usize, Mark>,
    lines: Vec<Line>,
    /// The widths of blocks whose text is all on the first line, which has no
    /// end when they are measured.
    widths: HashMap<usize, Intrinsic>,
    rounds: usize,
    done: bool,
    /// The annotated texts of the same tree.
    pub(super) ruby: std::sync::Arc<ruby::Found>,
}

impl Lines {
    /// How often lines begin anew. Each time settles at least the first that
    /// was not.
    const MOST: usize = 8;

    pub(super) fn with(lines: usize, ruby: std::sync::Arc<ruby::Found>) -> Self { Self { ruby, lines: (0..lines).map(|_| Line::default()).collect(), ..Self::default() } }

    pub(super) fn cut(&self, line: usize) -> Option<Cut> { self.lines[line].cut }

    pub(super) fn mark(&mut self, marks: HashMap<usize, Mark>) { self.marks = marks; }

    pub(super) fn done(&self) -> bool { self.done }

    pub(super) fn of(&self, node: usize) -> Option<Mark> { if self.marks.is_empty() { None } else { self.marks.get(&node).copied() } }

    /// The node whose first part is on a first line, for the other part.
    pub(super) fn whole(&self, node: usize) -> usize { if let Some(Mark::Second(own)) = self.of(node) { own } else { node } }

    /// Whether the text ends with this node.
    pub(super) fn closes(&self, node: usize) -> bool { matches!(self.of(node), Some(Mark::Line(_) | Mark::Around)) }

    /// Forget what another layout with the same boxes has seen.
    pub(super) fn begin(&mut self) { for line in &mut self.lines { (line.found, line.seen) = (None, None); } }

    /// Whether all lines end where the last layout has them.
    pub(super) fn settle(&mut self) -> bool {
        self.rounds += 1;
        let again = self.rounds < Self::MOST;
        self.done = true;
        for line in &mut self.lines {
            let Some(seen) = line.seen else { continue };
            if line.cut.is_some() && !again { continue; }
            if let Some(found) = line.found {
                (line.cut, line.room, self.done) = (Some(found), seen, false);
            } else if line.cut.is_some() && line.room != seen {
                (line.cut, self.done) = (None, false);
            }
        }
        self.done
    }

    /// The width of the content of a block, or the one with all of its text on
    /// the first line, if that was measured before.
    pub(super) fn width(&mut self, node: usize, width: Intrinsic) -> Intrinsic {
        let Some(Mark::Holder(line)) = self.of(node) else { return width };
        if self.lines[line].cut.is_some() { return self.widths.get(&node).copied().unwrap_or(width); }
        self.widths.insert(node, width);
        width
    }
}

impl Engine<'_> {
    /// Begin the first line of a block. Its lines are as high as its own text,
    /// not as that of the block.
    #[inline(never)]
    pub(super) fn begin_first_line(&mut self, line: usize, style: &Style) {
        let (ascent, descent) = self.root_strut(style);
        let flow = &mut self.flow;
        let own = [ascent.saturating_add(descent), ascent, descent];
        let other = [&mut flow.minimum_line_height, &mut flow.minimum_ascent, &mut flow.minimum_descent].into_iter().zip(own).map(|(old, new)| std::mem::replace(old, new)).collect::<Vec<_>>();
        if flow.atoms.is_empty() { (flow.line_height, flow.ascent, flow.descent) = (own[0], own[1], own[2]); }
        flow.first_line = Some(line);
        let room = flow.line_end().saturating_sub(flow.x);
        let line = &mut self.lines.lines[line];
        (line.other, line.seen, line.found) = ([other[0], other[1], other[2]], Some([room, room]), None);
    }

    /// The box of the first line ends here, and the line too, if it goes on in
    /// another style.
    #[inline(never)]
    pub(super) fn end_first_line(&mut self, line: usize) {
        let open = self.flow.first_line.take().is_some();
        if open { self.see_room(line); }
        let [height, ascent, descent] = self.lines.lines[line].other;
        let flow = &mut self.flow;
        (flow.minimum_line_height, flow.minimum_ascent, flow.minimum_descent) = (height, ascent, descent);
        if open && self.lines.lines[line].cut.is_some() {
            self.end_line_at(Break::Hyphen);
            self.flow.space_pending = false;
        } else if flow.atoms.is_empty() { (flow.line_height, flow.ascent, flow.descent) = (height, ascent, descent); }
    }

    fn see_room(&mut self, line: usize) {
        let room = self.flow.line_end().saturating_sub(self.flow.line_left());
        if let Some(seen) = &mut self.lines.lines[line].seen { seen[1] = room; }
    }

    /// The first line has no room for what comes next.
    #[inline(never)]
    pub(super) fn note_first_line(&mut self, line: usize) {
        self.see_room(line);
        let node = self.current_node;
        let at = if matches!(self.doc.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_)) { self.placed(node) } else { 0 };
        self.lines.lines[line].found = Some(Cut { node, at });
    }

    /// How many characters of a text are on the current line, which is the
    /// first one. Nothing if all of them are spaces that do not show.
    fn placed(&self, node: usize) -> usize {
        let Some(laid) = self.laid_text(node) else { return 0 };
        let blank = |character: char| matches!(character, ' ' | '\t' | '\n' | '\r' | '\u{c}' | '\u{a0}');
        let text: Vec<char> = laid.chars().collect();
        // An earlier text can hold the first ones.
        let mut at = self.layout.lent.iter().filter(|lent| lent.1 == node).map(|lent| lent.2).sum::<usize>().min(text.len());
        for &atom in &self.flow.atoms {
            let AtomKind::Text(run) = self.atoms[atom].kind else { continue };
            let run = &self.leaves.runs[run];
            if run.node != node { continue; }
            for character in run.text.chars() {
                let same = |&own: &char| own == character || blank(own) && blank(character);
                let next = at + text[at..].iter().take_while(|own| !same(own) && blank(**own)).count();
                // A letter that the run holds for another text is not here.
                if text.get(next).is_some_and(same) { at = next + 1; }
            }
        }
        if !keeps_spaces(self.styles[node].white_space) {
            at += text[at..].iter().take_while(|&&character| text_breaks::blank(character)).count();
            if text[..at].iter().all(|&character| text_breaks::blank(character)) { return 0; }
        }
        // The same place in the text of the document, which can have other
        // letters and more spaces.
        let source: Vec<char>;
        let (kept, at) = match self.spaces.changed.get(&node) {
            Some(changed) => { source = changed.source().to_vec(); (&source, changed.place(at)) }
            None => (&text, at),
        };
        let (NodeKind::Text(own) | NodeKind::Cdata(own)) = &self.doc.nodes[node].kind else { return 0 };
        let mut kept = kept.iter().copied().take(at).peekable();
        let mut count = 0;
        for character in own.chars() {
            let Some(&next) = kept.peek() else { break };
            if next == character || blank(next) && blank(character) { kept.next(); }
            count += 1;
        }
        // Spaces that the page leaves out stay on the line.
        if keeps_spaces(self.styles[node].white_space) { count } else { count + own.chars().skip(count).take_while(|&character| text_breaks::blank(character)).count() }
    }

    /// The control of a label reaches all parts of it.
    #[inline(never)]
    pub(super) fn join_labels(&mut self) {
        for (&node, mark) in &self.lines.marks {
            let Mark::Second(own) = *mark else { continue };
            let Some(&control) = self.labels.get(&own).or_else(|| self.labels.get(&node)) else { continue };
            self.labels.insert(own, control);
            self.labels.insert(node, control);
        }
    }
}

#[cfg(test)]
#[path = "layout_first_line_tests.rs"]
mod tests;
