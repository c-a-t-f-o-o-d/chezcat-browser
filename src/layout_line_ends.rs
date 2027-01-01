//! Marks at the ends of lines that go over the edges of their block. They
//! change what is painted and nothing else: places, hits, selection and the
//! areas to scroll stay as they are.
//! https://www.w3.org/TR/css-overflow-4/#text-overflow
//!
//! Layout notes the lines of such blocks with their places. What fits is found
//! again for each picture, so the marks follow the scrolling.
use super::*;
use super::turn::{self, Reading, Turn};
use crate::css::text_overflow::{LineEnd, LineEnds};

/// What stands at one side of a line. Marks are kept once for a block.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End { Clip, Mark(usize), Fade(i32) }

/// A text with its places from the left side of the mark.
struct Mark { runs: Vec<(TextRun, i32)>, width: i32 }

struct Piece {
    /// Both sides in the line, without signs that hang over them.
    sides: [i32; 2],
    /// Its letters, if it is a text that can be seen.
    item: Option<usize>,
    /// The characters of a text that is hidden.
    hidden: Vec<(usize, i32)>,
}

/// A line as it lies when nothing is scrolled, read from its upper side.
struct Line {
    block: usize,
    turn: Option<Reading>,
    /// The sides that the content should not go over.
    sides: [i32; 2],
    rows: [i32; 2],
    baseline: i32,
    rtl: bool,
    ends: [End; 2],
    pieces: Vec<Piece>,
    /// What is painted of it, in the order of the page.
    items: Vec<usize>,
    /// One of the items with the corner where it lies.
    anchor: (usize, [i32; 2]),
    /// The item that the marks are painted after.
    last: usize,
}

#[derive(Default)]
pub(super) struct Lines { lines: Vec<Line>, marks: Vec<Mark> }

/// A mark at its place in the page.
pub(crate) struct SeenMark<'a> {
    pub(crate) after: usize,
    pub(crate) run: &'a TextRun,
    pub(crate) at: [i32; 2],
    /// The texts that it stands for, by their number, with the characters.
    pub(crate) hides: Vec<(usize, [usize; 2])>,
}

/// A part of the page that gets transparent to one side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fade {
    pub(crate) area: ClipRect,
    /// The direction to the side where nothing is left.
    pub(crate) toward: [i32; 2],
}

impl Fade {
    /// How much is left at the middle of a pixel of the area.
    pub(crate) fn left(&self, x: i32, y: i32) -> f32 {
        let ClipRect { left, top, right, bottom } = self.area;
        let (far, length) = match self.toward {
            [0, down] if down > 0 => (bottom - y, bottom - top),
            [0, _] => (y - top + 1, bottom - top),
            [across, _] if across > 0 => (right - x, right - left),
            _ => (x - left + 1, right - left),
        };
        ((far as f32 - 0.5) / length.max(1) as f32).clamp(0.0, 1.0)
    }
}

/// The ends of the lines in one picture.
#[derive(Default)]
pub(crate) struct SeenEnds<'a> {
    clips: HashMap<usize, ClipRect>,
    fades: HashMap<usize, Vec<Fade>>,
    /// In the order of the items.
    pub(crate) marks: Vec<SeenMark<'a>>,
}

impl SeenEnds<'_> {
    /// The part of an item that is left.
    pub(crate) fn clip(&self, item: usize) -> Option<ClipRect> { if self.clips.is_empty() { None } else { self.clips.get(&item).copied() } }
    pub(crate) fn fades(&self, item: usize) -> &[Fade] { if self.fades.is_empty() { &[] } else { self.fades.get(&item).map_or(&[], Vec::as_slice) } }
}

/// Farther than any place of a page.
const FAR: i32 = 1 << 28;

/// What is left of a line between two sides, and where its marks begin.
#[derive(Debug, Default, PartialEq)]
struct Cut { left: [Option<i32>; 2], marks: [Option<i32>; 2], fades: [bool; 2] }

/// Leave out characters and boxes until the marks fit. `units` are their sides
/// in any order, and `widths` those of the marks where there are some.
fn cut(units: &[[i32; 2]], sides: [i32; 2], rtl: bool, widths: [Option<i32>; 2], fades: [bool; 2]) -> Cut {
    let (Some(least), Some(most)) = (units.iter().map(|unit| unit[0]).min(), units.iter().map(|unit| unit[1]).max()) else { return Cut::default() };
    let over = [least < sides[0], most > sides[1]];
    let fades = [over[0] && fades[0], over[1] && fades[1]];
    let widths = [widths[0].filter(|_| over[0]), widths[1].filter(|_| over[1])];
    let mut own = Cut { fades, ..Cut::default() };
    for side in 0..2 { if fades[side] { own.left[side] = Some(sides[side]); } }
    if widths == [None; 2] { return own; }
    let room = [widths[0].map_or(-FAR, |width| sides[0].saturating_add(width)), widths[1].map_or(FAR, |width| sides[1].saturating_sub(width))];
    let seen = || units.iter().filter(|unit| unit[1] > sides[0] && unit[0] < sides[1]);
    let kept = seen().filter(|unit| unit[0] >= room[0] && unit[1] <= room[1]).copied()
        .reduce(|one, other| [one[0].min(other[0]), one[1].max(other[1])])
        // The first one on the line is clipped and not left out.
        .or_else(|| if rtl { seen().max_by_key(|unit| unit[1]) } else { seen().min_by_key(|unit| unit[0]) }.copied())
        .unwrap_or_else(|| [sides[usize::from(rtl)]; 2]);
    if let Some(width) = widths[0] { (own.left[0], own.marks[0]) = (Some(kept[0]), Some(kept[0].saturating_sub(width))); }
    if widths[1].is_some() { (own.left[1], own.marks[1]) = (Some(kept[1]), Some(kept[1])); }
    own
}

/// The characters of a text that a line can end before, with their sides.
fn stops(run: &TextRun, [left, right]: [i32; 2]) -> Vec<(usize, i32)> {
    if run.text == "\t" { return vec![(0, left), (1, right)]; }
    let at = match &run.shaped {
        Some(shape) => shape.stops(),
        None => { let text: Vec<char> = run.text.chars().collect(); crate::text_graphemes::starts(&text).chain([text.len()]).collect() }
    };
    let mut stops: Vec<_> = at.into_iter().map(|at| (at, left.saturating_add(run.character_x(at)).clamp(left, right.max(left)))).collect();
    // Room that a line adds behind the letters goes with the last one.
    if let (Some(first), Some(last)) = (stops.first().copied(), stops.last_mut()) { if first.1 <= last.1 { last.1 = right; } }
    stops
}

fn turned(turn: Option<Turn>, place: [i32; 4]) -> [i32; 4] { turn.map_or(place, |turn| turn.place(place, [0; 2])) }
fn rect([x, y, width, height]: [i32; 4]) -> ClipRect { ClipRect { left: x, top: y, right: x.saturating_add(width), bottom: y.saturating_add(height) } }

impl Engine<'_> {
    /// Note the lines whose ends can get marks. The display list is complete
    /// and in its order by now.
    pub(super) fn find_line_ends(&mut self) {
        if self.styles.iter().any(|style| style.line_ends.is_some()) { self.note_line_ends(); }
    }

    /// The block whose lines hold a node.
    fn block_around(&self, node: usize) -> Option<usize> {
        let mut block = self.parents[node]?;
        while matches!(self.styles[block].display, Display::Inline | Display::Contents) { block = self.parents[block]?; }
        Some(block)
    }

    #[inline(never)]
    fn note_line_ends(&mut self) {
        // An inline block is known by its node, and the atom after its content.
        let mut boxes: HashMap<usize, usize> = HashMap::new();
        for (node, span) in self.spans.iter().enumerate() {
            let Some(span) = span.filter(|span| span.start.atoms < span.end.atoms) else { continue };
            let last = span.end.atoms - 1;
            let AtomKind::InlineBlock(inner) = self.atoms[last].kind else { continue };
            if span.start.atoms > inner.start.atoms { continue; }
            let rank = |node: usize| (self.styles[node].display.atomic_inline(), self.spans[node].map(|span| span.start.atoms));
            let known = boxes.entry(last).or_insert(node);
            if rank(node) >= rank(*known) { *known = node; }
        }
        // The line and the piece of each text, and the line of other content.
        let mut texts: HashMap<usize, (usize, usize)> = HashMap::new();
        let mut owners: HashMap<usize, usize> = HashMap::new();
        for block in 0..self.styles.len() {
            let style = self.styles[block].clone();
            let Some(asked) = style.line_ends.clone() else { continue };
            if !matches!(style.display, Display::Block | Display::InlineBlock | Display::TableCell) { continue; }
            let turn = self.turns.reading(block);
            let overflow = if turn.is_some() { style.overflow.y } else { style.overflow.x };
            if !overflow.clips() { continue; }
            let (Some(mut span), Some(outer), Some(client)) = (self.spans[block], self.geometry.border_rects[block], self.geometry.client_boxes[block]) else { continue };
            if span.start.atoms == span.end.atoms { continue; }
            if let (Some(&own), AtomKind::InlineBlock(inner)) = (boxes.get(&(span.end.atoms - 1)), self.atoms[span.end.atoms - 1].kind) {
                if own == block { span = inner; }
            }
            let moved = self.geometry.visual_border_rects.get(block).copied().flatten()
                .map_or([0; 2], |seen| [(seen.x - f64::from(outer.x)).round() as i32, (seen.y - f64::from(outer.y)).round() as i32]);
            let level = |place| turned(turn.map(|turn| turn.there), place);
            let [x, _, width, _] = level([outer.x + client.left + client.padding[3] + moved[0], outer.y + client.top + client.padding[0] + moved[1],
                client.width - client.padding[1] - client.padding[3], client.height - client.padding[0] - client.padding[2]]);
            let sides = [x, x.saturating_add(width)];
            // What inline blocks hold stands before them.
            let (mut atoms, mut next) = (Vec::new(), span.end.atoms);
            while next > span.start.atoms {
                next -= 1;
                let node = match self.atoms[next].kind {
                    AtomKind::Text(run) => Some(self.layout.runs[run].node),
                    AtomKind::Control(control) => Some(self.layout.controls[control].node),
                    AtomKind::Image { node, .. } => Some(node),
                    AtomKind::InlineBlock(_) => boxes.get(&next).copied(),
                };
                if let Some(node) = node.filter(|&node| self.block_around(node) == Some(block)) { atoms.push((next, node)); }
                if let AtomKind::InlineBlock(inner) | AtomKind::Image { content: Some(inner), .. } = self.atoms[next].kind {
                    next = next.min(inner.start.atoms).max(span.start.atoms);
                }
            }
            atoms.reverse();
            let place = |atom: &Atom| { let [x, y, width, height] = level([atom.x, atom.y, atom.width, atom.height]); [x + atom.overhang[0], y, width - atom.overhang[0] - atom.overhang[1], height] };
            let extent = if turn.is_some() { self.geometry.scroll_heights[block].map(|all| all > client.height) } else { self.geometry.scroll_widths[block].map(|all| all > client.width) };
            let over = |atom: &Atom| { let [x, _, width, _] = place(atom); x < sides[0] || x.saturating_add(width) > sides[1] };
            if extent != Some(true) && !atoms.iter().any(|&(atom, _)| over(&self.atoms[atom])) { continue; }
            let link = atoms.iter().find_map(|&(atom, _)| self.atoms[atom].link.filter(|&link| self.layout.target_nodes.get(link).is_some_and(|&holder| {
                let mut at = Some(block);
                while let Some(node) = at { if node == holder { return true; } at = self.parents[node]; }
                false
            })));
            // The lines of the block go on below its marks.
            let lines = atoms.iter().find_map(|&(atom, node)| match self.atoms[atom].kind {
                AtomKind::Text(run) if self.parents[node] == Some(block) => Some(self.layout.runs[run].lines.clone()), _ => None,
            }).flatten();
            let ends = self.ends(block, &asked, &style, width, link, &lines);
            for line in atoms.chunk_by(|one, other| self.atoms[one.0].line == self.atoms[other.0].line) {
                let at = self.layout.line_ends.lines.len();
                let mut pieces = Vec::with_capacity(line.len());
                for &(atom, node) in line {
                    let [x, _, width, _] = place(&self.atoms[atom]);
                    if let AtomKind::Text(run) = self.atoms[atom].kind { texts.insert(run, (at, pieces.len())); } else { owners.insert(node, at); }
                    let sides = [x, x.saturating_add(width)];
                    let hidden = match self.atoms[atom].kind { AtomKind::Text(run) if !self.styles[node].visible => stops(&self.layout.runs[run], sides), _ => Vec::new() };
                    pieces.push(Piece { sides, item: None, hidden });
                }
                let rows = line.iter().map(|&(atom, _)| { let [_, y, _, height] = place(&self.atoms[atom]); [y, y.saturating_add(height)] })
                    .reduce(|one, other| [one[0].min(other[0]), one[1].max(other[1])]).unwrap_or_default();
                // A text of the block itself is not moved away from its line.
                let first = line.iter().find(|&&(atom, node)| matches!(self.atoms[atom].kind, AtomKind::Text(_)) && self.parents[node] == Some(block)).unwrap_or(&line[0]).0;
                let baseline = turn.map_or_else(|| self.atoms[first].baseline(), |turn| self.atoms[first].turned(turn.there, [0; 2]).baseline());
                self.layout.line_ends.lines.push(Line { block, turn, sides, rows, baseline, rtl: style.spacing_rtl, ends, pieces, items: Vec::new(), anchor: (usize::MAX, [0; 2]), last: 0 });
            }
        }
        if self.layout.line_ends.lines.is_empty() { return; }
        let inside = depth::from_ancestors(self.parents.len(), |node| self.parents[node], |node, parent: Option<(usize, Option<usize>)>| owners.get(&node).copied().or(parent.and_then(|parent| parent.1)));
        let mut direct = vec![false; self.layout.line_ends.lines.len()];
        for index in 0..self.layout.items.len() {
            let item = &self.layout.items[index];
            let text = match item { PaintItem::Text(run) => texts.get(run).copied(), _ => None };
            let owner = self.paint_owner(item);
            for (line, piece) in text.map(|(line, piece)| (line, Some(piece))).into_iter().chain(inside.get(owner).copied().flatten().map(|line| (line, None))) {
                let corner = self.layout.item_corner(index, self.layout.line_ends.lines[line].turn);
                let line_number = line;
                let line = &mut self.layout.line_ends.lines[line];
                line.items.push(index);
                let better = piece.is_some() && !direct[line_number];
                if line.anchor.0 == usize::MAX || better { line.anchor = (index, corner); }
                direct[line_number] |= better;
                if let Some(piece) = piece { line.pieces[piece].item = Some(index); }
            }
        }
        // The marks belong to the block, and not to a transparent part of it.
        let groups = &self.layout.opacity_groups;
        self.layout.line_ends.lines.retain_mut(|line| {
            let around = |item: usize| groups.iter().filter(|group| group.start <= item && item < group.end).count();
            let last = if groups.is_empty() { line.items.last().copied() } else { line.items.iter().copied().rev().min_by_key(|&item| around(item)) };
            line.last = last.unwrap_or(0);
            last.is_some()
        });
    }

    /// The ends that the lines of a block can have.
    fn ends(&mut self, block: usize, asked: &LineEnds, style: &Style, width: i32, link: Option<usize>, lines: &Option<Box<[crate::text::decoration::TextLine]>>) -> [End; 2] {
        let none = LineEnd::Clip;
        let sides = match asked {
            LineEnds::End(end) if style.spacing_rtl => [end, &none],
            LineEnds::End(end) => [&none, end],
            LineEnds::Sides([left, right]) => [left, right],
        };
        sides.map(|side| match side {
            LineEnd::Clip => End::Clip,
            LineEnd::Ellipsis => self.end_mark(block, "\u{2026}", style, link, lines),
            LineEnd::Text(text) => self.end_mark(block, text, style, link, lines),
            LineEnd::Fade(length) => {
                let length = length.as_ref().map_or_else(|| Some((style.font_size * self.zoom).round() as i32), |length| self.length(length.clone(), width, style));
                match length.unwrap_or(0).clamp(0, width.max(0)) { 0 => End::Clip, length => End::Fade(length) }
            }
        })
    }

    fn end_mark(&mut self, block: usize, text: &str, style: &Style, link: Option<usize>, lines: &Option<Box<[crate::text::decoration::TextLine]>>) -> End {
        let node = std::mem::replace(&mut self.current_node, block);
        let width = self.paragraph_runs(text, None, style, link);
        let quarters = turn::quarters(style.writing.mode);
        let middle = self.central(style);
        let shadows = self.casts(style);
        let runs = self.later_texts().into_iter().map(|mut run| {
            let x = std::mem::take(&mut run.x);
            run.y = middle - run.ascent();
            run.quarters = quarters;
            run.shadows = shadows.clone();
            let length = run.length();
            run.lines = lines.clone().map(|mut lines| {
                for line in &mut lines { (line.from, line.to, line.phase) = (0, length, 0); }
                lines
            });
            (run, x)
        }).collect();
        self.current_node = node;
        self.layout.line_ends.marks.push(Mark { runs, width });
        End::Mark(self.layout.line_ends.marks.len() - 1)
    }
}

impl ViewportLayout {
    /// Where something is painted now.
    fn item_area(&self, item: usize) -> [i32; 4] {
        match self.items[item] {
            PaintItem::Text(run) => { let run = &self.runs[run]; [run.x, run.y, run.width(), run.height()] }
            PaintItem::Control(control) => { let control = &self.controls[control]; [control.x, control.y, control.width, control.height] }
            PaintItem::Rect { x, y, width, height, .. } | PaintItem::RoundedRect { x, y, width, height, .. } | PaintItem::Background { x, y, width, height, .. }
            | PaintItem::Image { x, y, width, height, .. } | PaintItem::HitBox { x, y, width, height, .. } => [x, y, width, height],
        }
    }

    fn item_corner(&self, item: usize, turn: Option<Reading>) -> [i32; 2] {
        let [x, y, ..] = turned(turn.map(|turn| turn.there), self.item_area(item));
        [x, y]
    }

    /// The characters and boxes of a line as it was laid out.
    fn units(&self, line: &Line) -> Vec<[i32; 2]> {
        line.pieces.iter().flat_map(|piece| self.stops(piece).windows(2).map(|stops| {
            let (one, other) = (stops[0].1, stops[1].1);
            [one.min(other), one.max(other)]
        }).collect::<Vec<_>>()).collect()
    }

    /// The characters of a piece that the line can end before, with their
    /// sides. Something without letters is one of them.
    fn stops(&self, piece: &Piece) -> Vec<(usize, i32)> {
        let run = piece.item.and_then(|item| match self.items[item] { PaintItem::Text(run) => Some(&self.runs[run]), _ => None });
        match run {
            Some(run) => stops(run, piece.sides),
            None if !piece.hidden.is_empty() => piece.hidden.clone(),
            None => vec![(0, piece.sides[0]), (1, piece.sides[1])],
        }
    }

    /// The ends of the lines that cross some rows of the page.
    pub(crate) fn seen_line_ends(&self, rows: [i32; 2], selecting: bool) -> SeenEnds<'_> {
        let mut seen = SeenEnds::default();
        for line in &self.line_ends.lines {
            let (there, back) = (line.turn.map(|turn| turn.there), line.turn.map(|turn| turn.back));
            let corner = self.item_corner(line.anchor.0, line.turn);
            let moved = [corner[0].saturating_sub(line.anchor.1[0]), corner[1].saturating_sub(line.anchor.1[1])];
            let band = rect(turned(back, [line.sides[0].saturating_add(moved[0]), line.rows[0].saturating_add(moved[1]),
                line.sides[1].saturating_sub(line.sides[0]), line.rows[1].saturating_sub(line.rows[0])]));
            let near = line.rows[1].saturating_sub(line.rows[0]).max(64);
            if band.bottom.saturating_add(near) < rows[0] || band.top.saturating_sub(near) > rows[1] { continue; }
            // The content moves below the sides when its own box scrolls.
            let offset = |offsets: &HashMap<usize, i32>| offsets.get(&line.block).copied().unwrap_or(0);
            let scrolled = turned(there, [offset(&self.nested_scrolls_x), offset(&self.nested_scrolls), 0, 0])[0];
            let sides = line.sides.map(|side| side.saturating_add(scrolled));
            let widths = line.ends.map(|end| match end { End::Mark(mark) => Some(self.line_ends.marks[mark].width), _ => None });
            let units = self.units(line);
            let cut = cut(&units, sides, line.rtl, widths, line.ends.map(|end| matches!(end, End::Fade(_))));
            if cut == Cut::default() { continue; }
            let [left, right] = [cut.left[0].unwrap_or(-FAR), cut.left[1].unwrap_or(FAR)];
            let clip = rect(turned(back, [left.saturating_add(moved[0]), -FAR, right.saturating_sub(left), 2 * FAR]));
            let height = line.rows[1].saturating_sub(line.rows[0]);
            let fades: Vec<Fade> = (0..2).filter(|&side| cut.fades[side]).filter_map(|side| {
                let End::Fade(length) = line.ends[side] else { return None };
                let x = if side == 0 { sides[0] } else { sides[1].saturating_sub(length) };
                let area = rect(turned(back, [x.saturating_add(moved[0]), line.rows[0].saturating_add(moved[1]).saturating_sub(height), length, height.saturating_mul(3)]));
                let [from, to] = [0, if side == 0 { -1 } else { 1 }].map(|x| turned(back, [x, 0, 0, 0]));
                Some(Fade { area, toward: [to[0] - from[0], to[1] - from[1]] })
            }).collect();
            for &item in &line.items {
                let own = seen.clips.get(&item).map_or(clip, |known| known.intersect(clip));
                seen.clips.insert(item, own);
                if !fades.is_empty() { seen.fades.entry(item).or_default().extend(&fades); }
            }
            for side in 0..2 {
                let (End::Mark(mark), Some(x)) = (line.ends[side], cut.marks[side]) else { continue };
                let mut hides = Vec::new();
                if selecting {
                    for piece in &line.pieces {
                        let Some(PaintItem::Text(run)) = piece.item.map(|item| &self.items[item]) else { continue };
                        let hidden = self.stops(piece).windows(2).filter(|stops| {
                            let (one, other) = (stops[0].1.min(stops[1].1), stops[0].1.max(stops[1].1));
                            if side == 0 { one < left } else { other > right }
                        }).map(|stops| [stops[0].0, stops[1].0]).reduce(|one, other| [one[0].min(other[0]), one[1].max(other[1])]);
                        if let Some(part) = hidden { hides.push((*run, part)); }
                    }
                }
                for (run, along) in &self.line_ends.marks[mark].runs {
                    let [x, y, ..] = turned(back, [x.saturating_add(*along).saturating_add(moved[0]), line.baseline.saturating_add(run.y).saturating_add(moved[1]), run.length(), run.thickness()]);
                    seen.marks.push(SeenMark { after: line.last, run, at: [x, y], hides: hides.clone() });
                }
            }
        }
        seen.marks.sort_by_key(|mark| mark.after);
        seen
    }
}

#[cfg(test)]
#[path = "layout_line_ends_tests.rs"]
mod tests;
