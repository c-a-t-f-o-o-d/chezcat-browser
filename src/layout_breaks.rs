//! Where the lines of a block can end. The rules look at the characters of a
//! block once for all inline elements in it, because a place between two
//! elements depends on the text on both sides.
//! https://www.w3.org/TR/css-text-3/#line-breaking
use super::*;
use crate::text_breaks::{self, SEPARATORS, Break, Manner, SOFT_HYPHEN};
use std::rc::Rc;

/// What stands between the characters of a block.
#[derive(Clone, Copy, Debug)]
pub(super) enum Piece { Text(usize), Enter(usize), Leave(usize), Box }

/// The characters of a block with the places where lines can end before them.
pub(super) struct Lines {
    pub(super) text: Vec<char>,
    manners: Vec<(usize, Manner)>,
    pub(super) breaks: Vec<Break>,
    pub(super) pieces: Vec<(usize, Piece)>,
    /// Whether some text can combine, and the parts that do.
    combining: bool,
    pub(super) combined: Vec<std::ops::Range<usize>>,
    /// The letters that stand for the same one as the letter before them.
    inner: Vec<usize>,
    /// Whether some text asks for hanging signs, those that can hang, and the
    /// one that ends the block.
    hangs: bool,
    pub(super) signs: Vec<(usize, hanging::Sign)>,
    pub(super) closing: Option<usize>,
    /// It has parts that no line divides.
    units: bool,
    /// Where the last block in it stands.
    pub(super) block: Option<usize>,
}

/// The place of a text among the characters of its block.
#[derive(Clone)]
pub(super) struct Known { pub(super) lines: Rc<Lines>, pub(super) start: usize }

#[derive(Default)]
pub(super) struct LineBreaks {
    /// Whether any text has places other than those after its spaces.
    pub(super) needed: bool,
    nodes: HashMap<usize, Option<Known>>,
}

/// Lines end only at the spaces between these characters, and marks of
/// quotation look over spaces.
fn plain(character: char) -> bool {
    text_breaks::blank(character) || collapsed_word_character(character) && !matches!(character, '\u{2018}'..='\u{201d}')
}

/// What an element asks for the lines of its text.
pub(super) fn manner(style: &Style) -> Manner {
    Manner { word: style.word_break, line: style.line_break, east: style.language.is_some_and(crate::text_language::chinese_or_japanese),
        whole: style.hyphens == css::Hyphens::None }
}

impl LineBreaks {
    pub(super) fn new(doc: &Document, styles: &[std::sync::Arc<Style>]) -> Self {
        let needed = doc.nodes.iter().any(|node| matches!(&node.kind, NodeKind::Text(text) | NodeKind::Cdata(text) if !text.chars().all(plain)))
            || styles.iter().any(|style| manner(style).divides() || style.hanging != css::HangingPunctuation::NONE);
        Self { needed, nodes: HashMap::new() }
    }
}

impl Lines {
    fn combine(&mut self, text: &[char], style: &Style) {
        let combine = style.writing.combining();
        if combine == css::Combine::None { return; }
        self.combining = true;
        let start = self.text.len();
        self.combined.extend(combine.parts(text).into_iter().map(|part| part.start + start..part.end + start));
    }

    /// From here on the text has this manner.
    fn follow(&mut self, manner: Manner) {
        if self.manners.last().map_or(Manner::default(), |last| last.1) != manner { self.manners.push((self.text.len(), manner)); }
    }

    fn manner(&self, at: usize) -> Manner {
        self.manners[..self.manners.partition_point(|change| change.0 <= at)].last().map_or(Manner::default(), |change| change.1)
    }

    /// Whether lines end only after spaces.
    fn plain(&self) -> bool {
        !self.units && !self.combining && self.inner.is_empty() && self.text.iter().all(|&character| plain(character) || character == '\u{fffc}') && !self.manners.iter().any(|change| change.1.divides())
    }

    /// Find the places once all characters are there.
    fn find(&mut self) {
        self.breaks = text_breaks::breaks(&self.text, &self.manners);
        for at in 0..self.text.len() {
            // The start of a line that ended here is a place like others.
            if at.checked_sub(1).is_none_or(|before| matches!(self.text[before], '\n' | '\r') || SEPARATORS.contains(&self.text[before])) && self.text[at] != '\n' { self.breaks[at] = Break::Allowed; }
        }
        for part in &self.combined { self.breaks[part.start + 1..part.end].fill(Break::Never); }
        for &at in &self.inner { self.breaks[at] = Break::Inside; }
        // Lines can end on both sides of a box, whatever stands there.
        for &(at, piece) in &self.pieces {
            if !matches!(piece, Piece::Box) { continue; }
            if let Some(&next) = self.text.get(at + 1).filter(|next| !text_breaks::blank(**next)) {
                self.breaks[at + 1] = if text_breaks::holds_boxes(next) && self.manner(at).line != css::LineBreak::Anywhere { Break::Never } else { Break::Allowed };
            }
        }
    }
}

pub(super) fn keeps_spaces(mode: WhiteSpace) -> bool { matches!(mode, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap) }
fn keeps_lines(mode: WhiteSpace) -> bool { keeps_spaces(mode) || matches!(mode, WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap) }
pub(super) fn wraps(mode: WhiteSpace) -> bool { matches!(mode, WhiteSpace::Normal | WhiteSpace::PreLine | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces) }

/// A place that is not between letters that stand for one: before them if it is
/// behind the start, and behind them otherwise.
fn undivided(breaks: &[Break], start: usize, at: usize) -> usize {
    let inside = |at: usize| breaks.get(at) == Some(&Break::Inside);
    let before = (start..=at).rev().find(|&at| !inside(at)).unwrap_or(start);
    if before > start { before } else { (at..).find(|&at| !inside(at)).unwrap_or(at) }
}

/// The places of a text on its own.
pub(super) fn own_breaks(text: &str, style: &Style) -> Option<Vec<Break>> {
    let (manner, combine) = (manner(style), style.writing.combining());
    if !manner.divides() && combine == css::Combine::None && text.chars().all(plain) { return None; }
    let characters: Vec<char> = text.chars().collect();
    let mut breaks = text_breaks::breaks(&characters, &[(0, manner)]);
    for part in combine.parts(&characters) { breaks[part.start + 1..part.end].fill(Break::Never); }
    Some(breaks)
}

impl Engine<'_> {
    /// Begin with a text, whose characters are placed one after the other.
    pub(super) fn begin_breaks(&mut self, text: &str) {
        self.text_at = 0;
        self.text_breaks = self.known_breaks(self.current_node, text);
    }

    /// The places of the characters of a node, and the place behind them.
    pub(super) fn node_breaks(&mut self, node: usize, text: &str) -> Option<Vec<Break>> {
        let known = self.known_breaks(node, text)?;
        let end = (known.start + text.chars().count() + 1).min(known.lines.breaks.len());
        Some(known.lines.breaks[known.start..end].to_vec())
    }

    /// The signs of a node that can hang, by their place in its text.
    pub(super) fn node_signs(&mut self, node: usize, text: &str) -> Vec<(usize, hanging::Sign)> {
        let Some(known) = self.known_breaks(node, text) else { return Vec::new() };
        let signs = &known.lines.signs;
        if signs.is_empty() { return Vec::new(); }
        let place = |at: usize| signs.partition_point(|sign| sign.0 < at);
        signs[place(known.start)..place(known.start + text.chars().count())].iter().map(|sign| (sign.0 - known.start, sign.1)).collect()
    }

    fn known_breaks(&mut self, node: usize, text: &str) -> Option<Known> {
        if !self.breaks.needed { return own_lines(text, &self.styles[node]); }
        if !self.breaks.nodes.contains_key(&node) {
            self.find_breaks(self.line_container(node));
            self.breaks.nodes.entry(node).or_insert(None);
        }
        let own = self.laid_text(node).is_some_and(|own| own.len() == text.len());
        if own { self.breaks.nodes[&node].clone() } else { own_lines(text, &self.styles[node]) }
    }

    /// The places around a part that no line divides.
    pub(super) fn known_unit(&mut self, unit: usize) -> Option<Known> {
        if !self.breaks.nodes.contains_key(&unit) {
            self.find_breaks(self.line_container(unit));
            self.breaks.nodes.entry(unit).or_insert(None);
        }
        self.breaks.nodes[&unit].clone()
    }

    fn find_breaks(&mut self, container: usize) {
        let mut lines = Lines { text: Vec::new(), manners: Vec::new(), breaks: Vec::new(), pieces: Vec::new(), combining: false, combined: Vec::new(), inner: Vec::new(), hangs: false, signs: Vec::new(), closing: None, units: false, block: None };
        let mut starts = Vec::new();
        // The elements around the next character.
        let mut around = vec![container];
        let mut steps: Vec<(usize, bool)> = self.layout_children(container).iter().rev().map(|&child| (child, true)).collect();
        while let Some((node, enter)) = steps.pop() {
            let at = lines.text.len();
            if !enter {
                lines.pieces.push((at, Piece::Leave(node)));
                around.pop();
                continue;
            }
            let Some(style) = self.styles.get(node) else { continue };
            match &self.doc.nodes[node].kind {
                NodeKind::Text(_) | NodeKind::Cdata(_) => {
                    let Some(text) = self.laid_text(node) else { continue };
                    starts.push((node, at));
                    lines.pieces.push((at, Piece::Text(node)));
                    let mode = style.white_space;
                    lines.follow(manner(style));
                    if let Some(own) = self.spaces.changed.get(&node) { lines.inner.extend(own.inner(&text).into_iter().map(|inner| at + inner)); }
                    lines.hangs |= style.hanging != css::HangingPunctuation::NONE;
                    if style.writing.combining() != css::Combine::None { lines.combine(&text.chars().collect::<Vec<_>>(), style); }
                    lines.text.extend(text.chars().map(|character| match character {
                        '\n' | '\r' if keeps_lines(mode) => character,
                        ' ' | '\t' | '\n' | '\r' if !keeps_spaces(mode) => ' ',
                        _ => character,
                    }));
                }
                NodeKind::Element { .. } => {
                    let tag = self.html_tag(node);
                    if style.display == Display::None || style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) || self.ruby.note(node) { continue; }
                    if self.ruby.unit(node) {
                        starts.push((node, at));
                        lines.units = true;
                    }
                    if tag == "br" || style.display.block_level() {
                        if tag != "br" { lines.block = Some(at); }
                        lines.text.push('\n');
                    } else if style.display.atomic_inline() || style.skip_contents || self.replaced(node, tag) {
                        lines.pieces.push((at, Piece::Box));
                        lines.follow(around.last().and_then(|&node| self.styles.get(node)).map_or(Manner::default(), |style| manner(style)));
                        lines.text.push('\u{fffc}');
                    } else {
                        lines.pieces.push((at, Piece::Enter(node)));
                        around.push(node);
                        steps.push((node, false));
                        steps.extend(self.layout_children(node).iter().rev().map(|&child| (child, true)));
                    }
                }
                _ => {}
            }
        }
        let plain = lines.plain();
        if !plain || lines.hangs { lines.find(); }
        if lines.hangs { self.find_signs(&mut lines); }
        if plain && lines.signs.is_empty() {
            self.breaks.nodes.extend(starts.into_iter().map(|(node, _)| (node, None)));
            return;
        }
        let lines = Rc::new(lines);
        self.breaks.nodes.extend(starts.into_iter().map(|(node, start)| (node, Some(Known { lines: lines.clone(), start }))));
    }

    /// The room on the left or right side of an inline element.
    fn edge_width(&self, node: usize, side: usize) -> i32 {
        let style = &self.styles[node];
        // An element that goes over the end of a first line has no edge there.
        match self.lines.of(node) {
            Some(first_line::Mark::First) if (side == 1) != self.begins_right(node) => return 0,
            Some(first_line::Mark::Second(_)) if (side == 3) != self.begins_right(node) => return 0,
            _ => {}
        }
        let available = (self.flow.right - self.flow.left).max(1);
        self.edges(style.margin.clone(), available, style, true)[side].saturating_add(self.edges(style.padding.clone(), available, style, false)[side])
            .saturating_add(self.border(style, available)[side])
    }

    /// How much room the text behind a place takes until a line can end. Past
    /// the width of a line the exact number does not matter.
    /// `over` passes the place at the start, although a line can end there.
    fn ahead(&self, lines: &Lines, from: usize, over: bool) -> i32 { self.ahead_of(lines, from, over, None) }

    /// The same behind a part that ends at the place.
    pub(super) fn ahead_of(&self, lines: &Lines, from: usize, over: bool, unit: Option<usize>) -> i32 {
        const MOST: usize = 4_096;
        const PART: usize = 256;
        let mut pieces = &lines.pieces[lines.pieces.partition_point(|piece| piece.0 < from)..];
        if let Some(at) = unit.and_then(|unit| pieces.iter().position(|piece| matches!(piece.1, Piece::Leave(node) if node == unit))) { pieces = &pieces[at + 1..]; }
        // Mostly a space comes next, and then a line can end.
        if pieces.first().is_none_or(|piece| piece.0 > from + 1) && lines.text.get(from) == Some(&' ') && lines.breaks.get(from + 1) == Some(&Break::Allowed) { return 0; }
        if !over && lines.breaks.get(from) == Some(&Break::Hyphen) {
            // The line ends here with a hyphen, or it goes on.
            return self.hyphen_width(&self.styles[self.current_node]).min(self.ahead(lines, from, true));
        }
        let available = self.flow.right.saturating_sub(self.flow.left).max(0);
        let mut node = self.current_node;
        let mut last = node;
        let hyphen = |at: usize, last: usize| if at > from && lines.breaks.get(at) == Some(&Break::Hyphen) { self.hyphen_width(&self.styles[last]) } else { 0 };
        let (mut width, mut opening, mut space) = (0i32, 0i32, false);
        let mut letter = from.checked_sub(1).and_then(|last| self.last_edge(lines.text[..=last].iter().copied(), &self.styles[node]));
        let mut part = String::new();
        // The last character of the part, and the room of a sign that hangs
        // where the line ends.
        let mut seen = from;
        let less = std::cell::Cell::new(0);
        let mut pieces = pieces.iter().peekable();
        let flush = |part: &mut String, node: usize, seen: usize, width: &mut i32, letter: &mut Option<Edge>| {
            if part.is_empty() { return; }
            let style = &self.styles[node];
            let spacing = self.preserved_word_spacing(part, style);
            let measure = |part: &str| self.shape_from(part, style, spacing, false, [false; 2]).map_or_else(|| self.text_width(part, style), |shape| shape.width());
            let own = measure(part);
            less.set(if lines.ends_in_sign(seen) { own.saturating_sub(measure(&part[..part.len() - part.chars().next_back().map_or(0, char::len_utf8)])) } else { 0 });
            *width = width.saturating_add(Edge::between(*letter, self.first_edge(part, style))).saturating_add(own);
            *letter = self.last_edge(part.chars(), style);
            part.clear();
        };
        let mut behind = from;
        for at in from..=lines.text.len().min(from + MOST) {
            if at < behind { continue; }
            while let Some(&(_, piece)) = pieces.next_if(|piece| piece.0 == at) {
                flush(&mut part, node, seen, &mut width, &mut letter);
                match piece {
                    Piece::Text(next) => node = next,
                    Piece::Enter(next) if self.ruby.unit_width(next).is_some() => {
                        // It stands on the line as a whole, or a line ends before it.
                        let parent = self.parents[next].unwrap_or(next);
                        if lines.breaks.get(at).is_some_and(|place| place.soft()) && !(over && at == from) && (wraps(self.styles[parent].white_space) || space) {
                            return width.saturating_sub(less.get()).saturating_add(hyphen(at, last));
                        }
                        width = width.saturating_add(std::mem::take(&mut opening)).saturating_add(if std::mem::take(&mut space) { self.collapsed_space_width(&self.styles[next]) } else { 0 })
                            .saturating_add(self.ruby.least(next).map_or_else(|| self.ruby.unit_width(next).unwrap_or(0), |least| least[0]));
                        if self.ruby.least(next).is_some() { return width; }
                        letter = None;
                        for piece in pieces.by_ref() { if matches!(piece.1, Piece::Leave(node) if node == next) { behind = piece.0; break; } }
                        if behind > at { break; }
                    }
                    Piece::Enter(next) => opening = opening.saturating_add(self.edge_width(next, if self.begins_right(next) { 1 } else { 3 })),
                    Piece::Leave(next) => width = width.saturating_add(self.edge_width(next, if self.begins_right(next) { 3 } else { 1 })),
                    Piece::Box if over && at == from => return MAX_WIDTH,
                    Piece::Box => return width.saturating_sub(less.get()).saturating_add(hyphen(at, last)),
                }
            }
            if at < behind { continue; }
            let Some(&character) = lines.text.get(at) else { break };
            let style = &self.styles[node];
            if character == '\n' || character == '\r' || width > available { break; }
            if text_breaks::blank(character) {
                if keeps_spaces(style.white_space) { break; }
                space = true;
                continue;
            }
            if !matches!(lines.breaks[at], Break::Never | Break::Inside) && !(over && at == from) && (wraps(style.white_space) || space) {
                flush(&mut part, node, seen, &mut width, &mut letter);
                return width.saturating_sub(less.get()).saturating_add(hyphen(at, last));
            }
            if opening != 0 || space {
                flush(&mut part, node, seen, &mut width, &mut letter);
                width = width.saturating_add(std::mem::take(&mut opening)).saturating_add(if std::mem::take(&mut space) { self.collapsed_space_width(style) } else { 0 });
            }
            part.push(character);
            seen = at;
            if SEPARATORS.contains(&character) { break; }
            last = node;
            if part.chars().count() >= PART { flush(&mut part, node, seen, &mut width, &mut letter); }
        }
        flush(&mut part, node, seen, &mut width, &mut letter);
        width.saturating_sub(less.get())
    }

    /// Place a word, or a part of it that has one direction. A separator of
    /// lines can only be its last character.
    pub(super) fn broken_word(&mut self, word: &str, style: &Style, link: Option<usize>, known: &Known) {
        let characters: Vec<char> = word.chars().collect();
        let from = known.start + self.text_at;
        self.text_at += characters.len();
        let previous = self.previous_content();
        let content = previous.is_some() || self.flow.space_pending || self.flow.preserved_break_after;
        self.flow.preserved_break_after = false;
        let space_letter = (self.flow.space_pending && !self.flow.atoms.is_empty()).then_some(Edge::space(self.flow.pending_space_letter));
        let gap = if space_letter.is_some() {
            self.flow.pending_space_width.saturating_add(Edge::between(self.previous_edge(), space_letter))
        } else { 0 };
        self.flow.space_pending = false;
        self.place_broken(word, &characters, &known.lines, from, style, link, (gap, space_letter), content);
    }

    /// Place preserved text without tabs and ends of lines.
    pub(super) fn broken_pre_text(&mut self, text: &str, style: &Style, link: Option<usize>, known: &Known) {
        let characters: Vec<char> = text.chars().collect();
        let from = known.start + self.text_at;
        self.text_at += characters.len();
        let content = self.previous_content().is_some();
        self.place_broken(text, &characters, &known.lines, from, style, link, (0, None), content);
        self.flow.preserved_break_after = characters.last() == Some(&' ');
    }

    /// The last box of the line, without the marks of empty elements.
    pub(super) fn previous_content(&self) -> Option<usize> {
        self.flow.atoms.last().copied().and_then(|index| match self.atoms[index].kind {
            AtomKind::Text(run) if self.leaves.runs[run].text.is_empty() => self.flow.empty_inline_predecessor,
            _ => Some(index),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn place_broken(&mut self, text: &str, characters: &[char], lines: &Lines, from: usize, style: &Style, link: Option<usize>, (gap, space_letter): (i32, Option<Edge>), content: bool) {
        let count = characters.len();
        if count == 0 || self.finished() { return; }
        self.hang_first(lines, from, text, style);
        let breaks = &lines.breaks[from..from + count];
        let wraps = wraps(style.white_space);
        let every = style.white_space == WhiteSpace::BreakSpaces;
        // A line can end before a character. In `break-spaces` it can also end
        // between two spaces.
        let ends = |at: usize| wraps && (breaks[at].soft() || every && at > 0 && characters[at - 1] == ' ');
        let end = |at: usize| (at + 1..count).find(|&at| ends(at)).unwrap_or(count);
        // White space at the end of a line can hang, and a sign before it.
        let solid = |start: usize, end: usize| characters[start..end].iter().rposition(|&character| white_space::hangs(style.white_space, character).is_none())
            .map_or(0, |last| last + usize::from(!lines.ends_in_sign(from + start + last)));
        let advance = self.space_width(style);
        let shaped = self.spaced_shape(text, style, self.preserved_word_spacing(text, style));
        let fitting = |start: usize, available: i32| shaped.as_ref().map_or_else(|| (available.max(0) / advance) as usize, |shape| shape.fitting_count(start, available));
        let ahead = if wraps { self.ahead(lines, from + count, false) } else { 0 };
        let boundary = Edge::between(space_letter.or_else(|| self.previous_edge()), self.first_edge(text, style));
        self.deepen_for(style);
        let room = self.flow.line_end().saturating_sub(self.flow.x).saturating_sub(gap).saturating_sub(boundary);
        // No line divides a text that fits, so no hyphen shows in it.
        let hyphen = if characters.contains(&SOFT_HYPHEN) && count > fitting(0, room.saturating_sub(ahead)) { self.hyphen_width(style) } else { 0 };
        let fits = |start: usize, end: usize, available: i32| {
            let behind = if end == count { if solid(start, end) == end - start { ahead } else { 0 } } else if breaks[end] == Break::Hyphen { hyphen } else { 0 };
            solid(start, end) <= fitting(start, available.saturating_sub(behind))
        };
        // Whether anything fits up to a place. A hyphen can need more room
        // than the letters behind it.
        let some_fits = |start: usize, available: i32| {
            let mut at = end(start);
            while !fits(start, at, available) {
                if at == count || breaks[at] != Break::Hyphen || solid(start, at) > fitting(start, available) { return false; }
                at = end(at);
            }
            true
        };
        // A long text is stored in parts. Each of them has whole pixels, and
        // together they decide whether it fits.
        let near = room.saturating_add((text.len() / 4_096 + 1) as i32);
        let parts_width = (keeps_spaces(style.white_space) && text.len() > 4_096 && !fits(0, count, room) && fits(0, count, near)).then(|| {
            word_storage_chunks(text).fold(ahead, |width, part| {
                width.saturating_add(self.spaced_shape(part, style, self.preserved_word_spacing(part, style)).map_or(MAX_WIDTH, |shape| shape.width()))
            })
        });
        let emergency = style.dividing().enabled(style.white_space);
        let begins = !self.flow.atoms.is_empty() && content;
        if begins && wraps && (breaks[0].soft() || every && characters[0] == ' ' && self.flow.preserved_break_after) && !some_fits(0, room) {
            self.end_line_at(breaks[0]);
        } else {
            self.flow.x = self.flow.x.saturating_add(gap);
            self.flow.letter_after_space = space_letter;
        }
        let mut start = 0;
        while start < count && !self.finished() {
            self.deepen_for(style);
            let edge = if start == 0 { self.letter_boundary(text, style) } else { 0 };
            let available = self.flow.line_end().saturating_sub(self.flow.x).saturating_sub(edge);
            let room = fitting(start, available);
            let mut cut = (!wraps || fits(start, count, available) || start == 0 && parts_width.is_some_and(|width| width <= available)).then_some(count);
            if cut.is_none() {
                let mut at = end(start);
                while at < count && solid(start, at) <= room {
                    if breaks[at] != Break::Hyphen || fits(start, at, available) { cut = Some(at); }
                    at = end(at);
                }
            }
            // Beside floats an empty line moves down until something fits.
            if cut.is_none() && self.step_down() { continue; }
            let next = match cut {
                Some(cut) => cut,
                None if emergency => {
                    let last = end(start);
                    if room == 0 && !self.flow.atoms.is_empty() && !(start == 0 && self.goes_on(self.previous_content(), characters[0])) {
                        self.end_line_at(breaks[start]);
                        continue;
                    }
                    // No line divides a character of the reader.
                    let whole = crate::text_graphemes::floor(characters, (start + room.max(1)).min(count));
                    let whole = if whole > start { whole } else { crate::text_graphemes::after(characters, start) }.min(last);
                    let whole = combine::after(characters, whole, style);
                    let whole = undivided(breaks, start, whole);
                    // A letter more in the next line leaves room for the hyphen.
                    let fewer = if characters[last - 1] == SOFT_HYPHEN { crate::text_graphemes::floor(characters, last.saturating_sub(2)) } else { start };
                    if whole == last && fewer > start && !fits(start, last, available) { fewer } else { whole }
                }
                None => end(start),
            };
            self.flow.closing |= lines.closing.is_some_and(|closing| closing < from + next);
            self.flow.sign_fits = lines.ends_in_sign(from + next - 1);
            let line = if next - start == count { text.to_owned() } else { combine::part(characters, start..next, style) };
            if keeps_spaces(style.white_space) {
                for chunk in word_storage_chunks(&line) { self.place_text(chunk.to_owned(), style, link); }
            } else { self.place_text(line, style, link); }
            start = next;
            if start < count { self.end_line_at(breaks[start]); }
        }
    }

    /// The widths of the parts of a word that no line divides, with the hyphens
    /// that show between them.
    pub(super) fn unbroken_widths(&self, word: &str, breaks: &[Break], signs: &[(usize, hanging::Sign)], at: usize, style: &Style) -> Vec<i32> {
        let mut widths = Vec::new();
        let mut part = String::new();
        let emergency = style.dividing() == css::OverflowWrap::Anywhere && style.dividing().enabled(style.white_space);
        let measure = |part: &str| self.shape_from(part, style, self.preserved_word_spacing(part, style), false, [false; 2])
            .map_or_else(|| self.text_width(part, style), |shape| shape.width());
        let hyphen = if breaks.contains(&Break::Hyphen) { self.hyphen_width(style) } else { 0 };
        let characters: Vec<char> = word.chars().collect();
        // A sign at the end of a line takes no room.
        let end = |start: usize, end: usize| end - usize::from(end > start && signs.binary_search_by_key(&(at + end - 1), |sign| sign.0).is_ok_and(|found| signs[found].1 != hanging::Sign::Opening));
        let mut start = 0;
        for (index, (&character, &at)) in characters.iter().zip(breaks).enumerate() {
            let ends = at != Break::Inside && if emergency { at == Break::Hyphen || character != SOFT_HYPHEN && !crate::text_graphemes::goes_on(&part, character) && combine::after(&characters, index, style) == index } else { at != Break::Never };
            if !part.is_empty() && ends {
                let marked = combine::part(&characters, start..end(start, index), style);
                let shown = marked.trim_end_matches(|character| white_space::other_space(character) && white_space::hangs(style.white_space, character).is_some());
                widths.push(measure(shown).saturating_add(if at == Break::Hyphen { hyphen } else { 0 }));
                part.clear();
                start = index;
            }
            part.push(character);
        }
        if !part.is_empty() { widths.push(measure(&combine::part(&characters, start..end(start, characters.len()), style))); }
        widths
    }
}

/// What the style of a text area asks for its rows. It keeps every space.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RowRules { manner: Manner, pub(crate) wraps: bool, every: bool, divides: bool }

impl RowRules {
    pub(super) fn of(style: &Style) -> Self {
        let wraps = wraps(style.white_space);
        Self { manner: manner(style), wraps, every: style.white_space == WhiteSpace::BreakSpaces, divides: wraps && style.dividing() != css::OverflowWrap::Normal }
    }

    /// Whether every row fits into the box.
    pub(crate) fn fits(self) -> bool { self.wraps && self.divides }

    /// Whether spaces between two rows hang behind the first one.
    pub(crate) fn hangs(self) -> bool { self.wraps && !self.every }

    /// Whether a row that ends before this character shows a hyphen.
    pub(crate) fn hyphenates(self, row: &[char], next: Option<&char>) -> bool {
        row.len() > 1 && row.last() == Some(&SOFT_HYPHEN) && self.wraps && self.manner.hyphenates() && next.is_some_and(|next| !text_breaks::blank(*next))
    }

    /// The rows of a paragraph. `advances` holds the room before each of its
    /// characters and before its end, and `available` the room for a row.
    pub(crate) fn rows(self, characters: &[char], advances: &[i32], available: impl Fn(std::ops::Range<usize>) -> i32, hyphen: i32) -> Vec<std::ops::Range<usize>> {
        let count = characters.len();
        if count == 0 { return vec![0..0]; }
        let available = |row: std::ops::Range<usize>| if self.wraps { available(row) } else { i32::MAX };
        let breaks = text_breaks::breaks(characters, &[(0, self.manner)]);
        let mut rows = Vec::new();
        // The last place where this row can end, and the last character that
        // needs room.
        let (mut start, mut cut, mut solid) = (0, None, 0);
        for at in 1..=count {
            if self.every || characters[at - 1] != ' ' { solid = at; }
            let place = if at < count { breaks[at] } else { Break::Forced };
            if place == Break::Never && !(self.every && characters[at - 1] == ' ') { continue; }
            loop {
                let width = advances[solid.max(start)] - advances[start];
                let available = available(start..at);
                if width.saturating_add(if place == Break::Hyphen { hyphen } else { 0 }) <= available {
                    cut = Some(at);
                    break;
                }
                // The letters behind it can need less room than the hyphen.
                if place == Break::Hyphen && width <= available { break; }
                if let Some(cut) = cut.take() {
                    rows.push(start..cut);
                    start = cut;
                    continue;
                }
                let fitting = start + advances[start + 1..=solid].partition_point(|&advance| advance - advances[start] <= available);
                let whole = crate::text_graphemes::floor(characters, fitting);
                let end = if whole > start { whole } else { crate::text_graphemes::after(characters, start) };
                if !self.divides || end >= at {
                    cut = Some(at);
                    break;
                }
                rows.push(start..end);
                start = end;
            }
            if place == Break::Forced {
                rows.push(start..at);
                (start, cut) = (at, None);
            }
        }
        // Behind a separator at the end the next row has begun.
        if text_breaks::SEPARATORS.contains(&characters[count - 1]) { rows.push(count..count); }
        rows
    }
}

fn own_lines(text: &str, style: &Style) -> Option<Known> {
    let mut lines = Lines { text: Vec::new(), manners: vec![(0, manner(style))], breaks: Vec::new(), pieces: Vec::new(), combining: false, combined: Vec::new(), inner: Vec::new(), hangs: false, signs: Vec::new(), closing: None, units: false, block: None };
    let characters: Vec<char> = text.chars().collect();
    lines.combine(&characters, style);
    lines.text = characters;
    if lines.plain() { return None; }
    lines.find();
    Some(Known { lines: Rc::new(lines), start: 0 })
}
