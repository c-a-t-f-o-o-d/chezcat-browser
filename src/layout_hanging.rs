//! Signs that hang over the edges of a line: quotes and brackets at the start
//! of the first line and at the end of the last one, stops and commas at the
//! end of any line. They take no room when a line is measured and aligned.
//! https://www.w3.org/TR/css-text-4/#hanging-punctuation-property
use super::line_breaks::{keeps_spaces, wraps, Known, Lines, Piece};
use super::*;
use crate::css::{HangingPunctuation, HangingStops};
use crate::text_breaks::{self, Break, SEPARATORS};

/// The characters of the Unicode class Ps.
fn open(character: char) -> bool {
    matches!(character, '\u{28}' | '\u{5b}' | '\u{7b}' | '\u{f3a}' | '\u{f3c}' | '\u{169b}' | '\u{201a}' | '\u{201e}' | '\u{2045}'
        | '\u{207d}' | '\u{208d}' | '\u{2308}' | '\u{230a}' | '\u{2329}' | '\u{2768}' | '\u{276a}' | '\u{276c}' | '\u{276e}'
        | '\u{2770}' | '\u{2772}' | '\u{2774}' | '\u{27c5}' | '\u{27e6}' | '\u{27e8}' | '\u{27ea}' | '\u{27ec}' | '\u{27ee}'
        | '\u{2983}' | '\u{2985}' | '\u{2987}' | '\u{2989}' | '\u{298b}' | '\u{298d}' | '\u{298f}' | '\u{2991}' | '\u{2993}'
        | '\u{2995}' | '\u{2997}' | '\u{29d8}' | '\u{29da}' | '\u{29fc}' | '\u{2e22}' | '\u{2e24}' | '\u{2e26}' | '\u{2e28}'
        | '\u{2e42}' | '\u{2e55}' | '\u{2e57}' | '\u{2e59}' | '\u{2e5b}' | '\u{2e62}' | '\u{3008}' | '\u{300a}' | '\u{300c}'
        | '\u{300e}' | '\u{3010}' | '\u{3014}' | '\u{3016}' | '\u{3018}' | '\u{301a}' | '\u{301d}' | '\u{fd3f}' | '\u{fe17}'
        | '\u{fe35}' | '\u{fe37}' | '\u{fe39}' | '\u{fe3b}' | '\u{fe3d}' | '\u{fe3f}' | '\u{fe41}' | '\u{fe43}' | '\u{fe47}'
        | '\u{fe59}' | '\u{fe5b}' | '\u{fe5d}' | '\u{ff08}' | '\u{ff3b}' | '\u{ff5b}' | '\u{ff5f}' | '\u{ff62}')
}

/// The characters of the Unicode class Pe.
fn close(character: char) -> bool {
    matches!(character, '\u{29}' | '\u{5d}' | '\u{7d}' | '\u{f3b}' | '\u{f3d}' | '\u{169c}' | '\u{2046}' | '\u{207e}' | '\u{208e}'
        | '\u{2309}' | '\u{230b}' | '\u{232a}' | '\u{2769}' | '\u{276b}' | '\u{276d}' | '\u{276f}' | '\u{2771}' | '\u{2773}'
        | '\u{2775}' | '\u{27c6}' | '\u{27e7}' | '\u{27e9}' | '\u{27eb}' | '\u{27ed}' | '\u{27ef}' | '\u{2984}' | '\u{2986}'
        | '\u{2988}' | '\u{298a}' | '\u{298c}' | '\u{298e}' | '\u{2990}' | '\u{2992}' | '\u{2994}' | '\u{2996}' | '\u{2998}'
        | '\u{29d9}' | '\u{29db}' | '\u{29fd}' | '\u{2e23}' | '\u{2e25}' | '\u{2e27}' | '\u{2e29}' | '\u{2e56}' | '\u{2e58}'
        | '\u{2e5a}' | '\u{2e5c}' | '\u{2e63}' | '\u{3009}' | '\u{300b}' | '\u{300d}' | '\u{300f}' | '\u{3011}' | '\u{3015}'
        | '\u{3017}' | '\u{3019}' | '\u{301b}' | '\u{301e}'..='\u{301f}' | '\u{fd3e}' | '\u{fe18}' | '\u{fe36}' | '\u{fe38}' | '\u{fe3a}'
        | '\u{fe3c}' | '\u{fe3e}' | '\u{fe40}' | '\u{fe42}' | '\u{fe44}' | '\u{fe48}' | '\u{fe5a}' | '\u{fe5c}' | '\u{fe5e}'
        | '\u{ff09}' | '\u{ff3d}' | '\u{ff5d}' | '\u{ff60}' | '\u{ff63}')
}

/// Those of the classes Pi and Pf, and the two that stand on both sides.
fn quote(character: char) -> bool {
    matches!(character, '\u{22}' | '\u{27}' | '\u{ab}' | '\u{bb}' | '\u{2018}'..='\u{2019}' | '\u{201b}'..='\u{201d}' | '\u{201f}' | '\u{2039}'..='\u{203a}' | '\u{2e02}'..='\u{2e05}'
        | '\u{2e09}'..='\u{2e0a}' | '\u{2e0c}'..='\u{2e0d}' | '\u{2e1c}'..='\u{2e1d}' | '\u{2e20}'..='\u{2e21}')
}

fn stop(character: char) -> bool {
    matches!(character, ',' | '.' | '\u{60c}' | '\u{6d4}' | '\u{3001}' | '\u{3002}' | '\u{ff0c}' | '\u{ff0e}' | '\u{fe50}'..='\u{fe52}' | '\u{ff61}' | '\u{ff64}')
}

/// The signs that hang over the start of the first line of a control, over
/// the end of its last one, and over the end of any.
pub(crate) fn opening_sign(character: char) -> bool { open(character) || quote(character) || character == '\u{3000}' }
pub(crate) fn closing_sign(character: char) -> bool { close(character) || quote(character) }
pub(crate) fn stop_sign(character: char) -> bool { stop(character) }

/// How many characters beside a sign are enough to find its room.
pub(super) const NEAR: usize = 32;

/// A sign of a block that can hang.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sign {
    Opening,
    /// It stands where a line can end. `always` if the line has to end there
    /// and the sign hangs even where it fits.
    End { always: bool },
}

/// What comes behind a character that can be the last one of its line.
struct Behind { forced: bool, kept: bool }

impl Lines {
    /// The text that a character belongs to.
    fn owner(&self, at: usize) -> Option<usize> {
        self.pieces[..self.pieces.partition_point(|piece| piece.0 <= at)].iter().rev().find_map(|piece| match piece.1 { Piece::Text(node) => Some(node), _ => None })
    }

    pub(super) fn ends_in_sign(&self, at: usize) -> bool {
        !self.signs.is_empty() && self.signs.binary_search_by_key(&at, |sign| sign.0).is_ok_and(|found| self.signs[found].1 != Sign::Opening)
    }
}

impl Engine<'_> {
    /// Whether padding or a border keeps a sign away from the edge of a line.
    fn edged(&self, node: usize, begins: bool) -> bool {
        let style = &self.styles[node];
        let side = if self.begins_right(node) == begins { 1 } else { 3 };
        self.edges(style.padding.clone(), 1_000, style, false)[side] != 0 || self.border(style, 1_000)[side] != 0
    }

    fn behind(&self, lines: &Lines, at: usize) -> Option<Behind> {
        let mode = |at: usize| lines.owner(at).map_or(WhiteSpace::Normal, |node| self.styles[node].white_space);
        let mut pieces = lines.pieces[lines.pieces.partition_point(|piece| piece.0 <= at)..].iter().peekable();
        let (mut spaces, mut kept) = (false, false);
        for next in at + 1..=lines.text.len() {
            while let Some(piece) = pieces.next_if(|piece| piece.0 <= next) {
                if matches!(piece.1, Piece::Leave(node) if self.edged(node, false)) { return None; }
            }
            let Some(&character) = lines.text.get(next) else { break };
            if matches!(character, '\n' | '\r') || SEPARATORS.contains(&character) { break; }
            if text_breaks::blank(character) {
                match mode(next) {
                    WhiteSpace::PreWrap => kept = true,
                    mode if keeps_spaces(mode) => return None,
                    _ => {}
                }
                spaces = true;
                continue;
            }
            return (wraps(mode(next)) && (spaces || lines.breaks[next] != Break::Never)).then_some(Behind { forced: false, kept });
        }
        Some(Behind { forced: true, kept })
    }

    /// Find the signs of a block once the places are known where lines can end.
    pub(super) fn find_signs(&self, lines: &mut Lines) {
        let asks = |at: usize| lines.owner(at).map_or(HangingPunctuation::NONE, |node| self.styles[node].hanging);
        let mut signs = Vec::new();
        let opening = lines.text.iter().position(|&character| !text_breaks::blank(character)).filter(|&at| {
            let sign = lines.text[at];
            (open(sign) || quote(sign) || sign == '\u{3000}') && asks(at).first
                && (0..at).all(|before| lines.text[before] == ' ' && lines.owner(before).is_some_and(|node| !keeps_spaces(self.styles[node].white_space)))
                && !lines.pieces.iter().take_while(|piece| piece.0 <= at).any(|piece| matches!(piece.1, Piece::Enter(node) if self.edged(node, true)))
        });
        // One line break at the end does not begin another line.
        let closing = lines.text.iter().rposition(|&character| !text_breaks::blank(character)).filter(|&at| {
            let sign = lines.text[at];
            (close(sign) || quote(sign)) && opening != Some(at) && asks(at).last && lines.block.is_none_or(|block| block < at)
                && lines.text[at..].iter().filter(|&&character| matches!(character, '\n' | '\r')).count() < 2
        });
        for (at, &character) in lines.text.iter().enumerate() {
            if opening == Some(at) { signs.push((at, Sign::Opening)); }
            let stops = if stop(character) { asks(at).stops } else { HangingStops::None };
            if closing != Some(at) && stops == HangingStops::None || lines.combined.get(lines.combined.partition_point(|part| part.end <= at)).is_some_and(|part| part.contains(&at)) { continue; }
            let Some(behind) = self.behind(lines, at) else { continue };
            signs.push((at, Sign::End { always: behind.forced && !behind.kept && stops != HangingStops::Allow }));
        }
        lines.closing = closing.filter(|&at| signs.last().is_some_and(|sign| sign.0 == at));
        lines.signs = signs;
    }

    /// Whether text of this level is on the side of the line where it stands in
    /// the order of reading. Elements around it can turn it to another place.
    fn at_edge(&self, node: usize, level: u8, base: u8) -> bool {
        if level == base { return true; }
        let container = self.line_container(node);
        level % 2 == base % 2 && std::iter::successors(self.parents[node], |&parent| self.parents[parent]).take_while(|&parent| parent != container)
            .all(|parent| self.styles[parent].spacing_rtl == (base == 1))
    }

    /// The room that the first character of a text takes.
    pub(super) fn first_advance(&self, text: &str, style: &Style) -> i32 {
        // The letters far behind it change nothing.
        let text = text.char_indices().nth(NEAR).map_or(text, |(end, _)| &text[..end]);
        self.spaced_shape(text, style, self.preserved_word_spacing(text, style)).map_or_else(|| self.space_width(style), |shape| shape.along(1))
    }

    /// Text begins here. A sign at the start of the first line hangs like
    /// with a negative margin.
    pub(super) fn hang_first(&mut self, known: &Lines, at: usize, text: &str, style: &Style) {
        if known.signs.first() != Some(&(at, Sign::Opening)) || self.flow.completed_lines > 0 || self.flow.hung_start != 0 || self.previous_content().is_some()
            || self.text_level.is_some_and(|[level, base]| !self.at_edge(self.current_node, level, base)) { return; }
        self.flow.hung_start = self.first_advance(text, style);
        self.flow.x = self.flow.x.saturating_sub(self.flow.hung_start);
    }

    /// So many characters of a text have their place now.
    pub(super) fn note_closing(&mut self, known: Option<&Known>, count: usize) {
        if let Some(known) = known {
            self.flow.closing |= known.lines.closing.is_some_and(|closing| closing < known.start + self.text_at + count);
        }
    }

    /// How much of the sign at the end of the line hangs, when so much white
    /// space behind it does.
    pub(super) fn hang_last(&mut self, spaces: i32) -> i32 {
        if !self.breaks.needed { return 0; }
        let first = self.flow.hung_start;
        if first != 0 {
            if let Some(&atom) = self.flow.atoms.iter().find(|&&atom| self.atoms[atom].width > 0) {
                let atom = &mut self.atoms[atom];
                atom.overhang[usize::from(atom.order.base == 1)] = first;
            }
        }
        for &index in self.flow.atoms.iter().rev() {
            let atom = &self.atoms[index];
            // Padding and borders do this. A margin leaves the sign at the edge.
            if atom.hanging_barrier_after { return 0; }
            let AtomKind::Text(run) = atom.kind else { return 0 };
            let run = &self.leaves.runs[run];
            let Some(style) = self.styles.get(run.node) else { return 0 };
            let shown = run.text.trim_end_matches(|character| white_space::hangs(style.white_space, character).is_some());
            let Some(sign) = shown.chars().next_back() else { continue };
            let closes = self.flow.closing && style.hanging.last && (close(sign) || quote(sign));
            let stops = if stop(sign) { style.hanging.stops } else { HangingStops::None };
            if !closes && stops == HangingStops::None || !self.at_edge(run.node, atom.order.level, atom.order.base) { return 0; }
            let characters: Vec<char> = shown.chars().collect();
            let count = characters.len();
            if style.writing.combining().parts(&characters).iter().any(|part| part.contains(&(count - 1))) { return 0; }
            let mut width = run.advance_to(count).saturating_sub(run.advance_to(count - 1)).max(0);
            if stops == HangingStops::Allow {
                width = width.min(self.flow.x.saturating_sub(spaces).saturating_sub(self.flow.line_end()).max(0));
            }
            let right = atom.order.base == 0;
            self.atoms[index].overhang[usize::from(right)] = width;
            return width;
        }
        0
    }
}

#[cfg(test)]
#[path = "layout_hanging_tests.rs"]
mod tests;
