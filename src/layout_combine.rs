//! Which texts of a page share the room of one letter in vertical lines.
//! https://www.w3.org/TR/css-writing-modes-4/#text-combine-runs
use super::*;
use crate::css::Combine;
use crate::text::{APART, CUT};
use std::collections::HashSet;

/// The last text before a place, and how many of the open elements have been
/// around both since.
#[derive(Clone, Copy)]
struct Before { node: usize, character: char, around: usize }

/// Texts with nothing between them, so that the page shows them as one.
#[derive(Default)]
struct Chains { all: Vec<Vec<usize>>, of: HashMap<usize, usize> }

impl Chains {
    fn join(&mut self, before: usize, node: usize) {
        let chain = *self.of.entry(before).or_insert_with(|| { self.all.push(vec![before]); self.all.len() - 1 });
        self.all[chain].push(node);
        self.of.insert(node, chain);
    }
    fn joined(&self, one: usize, other: usize) -> bool { self.of.get(&one).is_some_and(|chain| self.of.get(&other) == Some(chain)) }
}

const LONG: usize = 64;

/// A text with marks in its long rows of digits, and at both ends of them.
fn marked(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    for row in characters.chunk_by(|one, other| one.is_ascii_digit() == other.is_ascii_digit()) {
        if row.len() <= LONG || !row[0].is_ascii_digit() { out.extend(row); continue; }
        for part in row.chunks(LONG) { out.push(APART); out.extend(part); }
        out.push(APART);
    }
    out
}

fn space(character: char) -> bool { matches!(character, ' ' | '\t' | '\n' | '\r') }
fn combines(one: char, other: char, combine: Combine) -> bool {
    match combine { Combine::None => false, Combine::All => true, Combine::Digits(_) => one.is_ascii_digit() && other.is_ascii_digit() }
}

fn visible(mut letters: impl Iterator<Item = char>) -> bool { letters.any(|character| !character.is_whitespace() && !crate::text::unseen(character)) }

/// The letters of a text, or of several, whose space is that of one letter.
fn in_one_room(letters: impl Iterator<Item = (char, usize)>, mode: WhiteSpace) -> Vec<(char, usize)> {
    if matches!(mode, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap) {
        return letters.filter(|(character, _)| !matches!(character, '\n' | '\r')).map(|(character, node)| (if space(character) { '\u{a0}' } else { character }, node)).collect();
    }
    let (mut out, mut gap) = (Vec::new(), None);
    for (character, node) in letters {
        if space(character) { if gap.is_none() { gap = Some(node); } continue; }
        if let Some(node) = gap.take().filter(|_| !out.is_empty()) { out.push(('\u{a0}', node)); }
        out.push((character, node));
    }
    out
}

impl Engine<'_> {
    /// Prepare the texts that combine. Characters on both sides of the edge of
    /// an inline element that would combine without it do not do so.
    pub(super) fn find_combined(&mut self) {
        let texts: Vec<usize> = (0..self.doc.nodes.len().min(self.styles.len())).filter(|&node| self.styles[node].writing.combining() != Combine::None
            && matches!(self.doc.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_))).collect();
        if texts.is_empty() { return; }
        self.breaks.needed = true;
        let mut held: HashMap<usize, [bool; 2]> = HashMap::new();
        let (mut seen, mut chains) = (HashSet::new(), Chains::default());
        for &node in &texts {
            let container = self.line_container(node);
            if seen.insert(container) { self.find_held(container, &mut held, &mut chains); }
        }
        let mut shared = HashSet::new();
        for chain in &chains.all { self.join_texts(chain, &mut held, &mut shared); }
        for node in texts {
            if shared.contains(&node) { continue; }
            let Some(text) = self.laid_text(node) else { continue };
            let held = held.get(&node).copied().unwrap_or_default();
            if self.styles[node].writing.combine != Combine::All {
                // The font reads long rows of digits in parts, which must not
                // look like short rows.
                let long = text.as_bytes().chunk_by(|one, other| one.is_ascii_digit() == other.is_ascii_digit()).any(|row| row.len() > LONG && row[0].is_ascii_digit());
                if held == [false; 2] && !long { continue; }
                let mark = |held: bool| held.then_some(APART);
                let inside = if long { marked(&text) } else { text.to_string() };
                let text: String = mark(held[0]).into_iter().chain(inside.chars()).chain(mark(held[1])).collect();
                self.spaces.nodes.insert(node, text.into());
                continue;
            }
            let shown: String = in_one_room(text.chars().map(|character| (character, node)), self.styles[node].white_space).into_iter().map(|(character, _)| character).collect();
            self.share_room(node, (held == [false; 2]).then_some(shown));
        }
    }

    /// Give all of a text the room of one letter, or let it stand as others do.
    fn share_room(&mut self, node: usize, shown: Option<String>) {
        let style = std::sync::Arc::make_mut(&mut self.styles[node]);
        let Some(shown) = shown.filter(|shown| visible(shown.chars())) else {
            style.writing.combine = Combine::None;
            return;
        };
        // No line divides the text, and its spaces are those of a letter.
        style.white_space = if matches!(style.white_space, WhiteSpace::Normal | WhiteSpace::PreLine | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces) { WhiteSpace::Normal } else { WhiteSpace::NoWrap };
        style.overflow_wrap = css::OverflowWrap::Normal;
        if style.word_break == css::WordBreak::BreakWord { style.word_break = css::WordBreak::Normal; }
        style.word_spacing = Length::Px(0.0);
        self.spaces.hanging.remove(&node);
        self.spaces.nodes.insert(node, shown.into());
    }

    /// Nothing is left of a text whose letters another one holds.
    fn leave_empty(&mut self, node: usize) {
        self.spaces.nodes.insert(node, "".into());
        std::sync::Arc::make_mut(&mut self.styles[node]).display = Display::None;
    }

    /// Characters that share a room can come from several texts. The first of
    /// them holds all, and the layout keeps in mind whose they are.
    fn join_texts(&mut self, chain: &[usize], held: &mut HashMap<usize, [bool; 2]>, shared: &mut HashSet<usize>) {
        let Some(&first) = chain.first() else { return };
        let mut letters: Vec<(char, usize)> = Vec::new();
        for &node in chain { if let Some(text) = self.laid_text(node) { letters.extend(text.chars().map(|character| (character, node))); } }
        // How many letters of each text go to the end of an earlier one.
        let mut lent: Vec<(usize, usize, usize)> = Vec::new();
        let mut lend = |host: usize, letters: &[(char, usize)]| for own in letters.chunk_by(|one, other| one.1 == other.1) {
            if own[0].1 != host { lent.push((host, own[0].1, own.len())); }
        };
        match self.styles[first].writing.combining() {
            Combine::None => {}
            Combine::All => {
                if chain.iter().any(|node| held.get(node).is_some_and(|held| *held != [false; 2])) {
                    for node in chain { held.insert(*node, [true; 2]); }
                    return;
                }
                let shown = in_one_room(letters.into_iter(), self.styles[first].white_space);
                if !visible(shown.iter().map(|letter| letter.0)) { return; }
                let host = shown[0].1;
                lend(host, &shown);
                shared.extend(chain);
                for &node in chain.iter().filter(|&&node| node != host) { self.leave_empty(node); }
                self.share_room(host, Some(shown.into_iter().map(|(character, _)| character).collect()));
            }
            Combine::Digits(most) => {
                let (mut at, mut moved) = (0, HashMap::<usize, String>::new());
                while at < letters.len() {
                    let count = letters[at..].iter().take_while(|(character, _)| character.is_ascii_digit()).count();
                    let (row, begin) = (at..at + count, at);
                    at += count.max(1);
                    if count < 2 || letters[row.start].1 == letters[row.end - 1].1 { continue; }
                    let (host, last) = (letters[row.start].1, letters[row.end - 1].1);
                    let outside = |node: usize, side: usize| held.get(&node).is_some_and(|held| held[side]);
                    let interrupted = (begin == 0 || letters[begin - 1].1 != host) && outside(host, 0) || letters.get(row.end).is_none_or(|next| next.1 != last) && outside(last, 1);
                    if count > usize::from(most) || interrupted {
                        for pair in letters[row].windows(2).filter(|pair| pair[0].1 != pair[1].1) {
                            held.entry(pair[0].1).or_default()[1] = true;
                            held.entry(pair[1].1).or_default()[0] = true;
                        }
                        continue;
                    }
                    lend(host, &letters[row.clone()]);
                    for letter in &mut letters[row] { moved.entry(letter.1).or_default(); letter.1 = host; }
                }
                for (character, node) in letters { if let Some(text) = moved.get_mut(&node) { text.push(character); } }
                for (node, text) in moved { if text.is_empty() { self.leave_empty(node); } else { self.spaces.nodes.insert(node, text.into()); } }
            }
        }
        self.layout.lent.extend(lent);
    }

    fn find_held(&self, container: usize, held: &mut HashMap<usize, [bool; 2]>, chains: &mut Chains) {
        let mut around = vec![container];
        // The text that ends where the next thing begins.
        let mut last: Option<usize> = None;
        // For digits, and for all characters, which have their spaces removed.
        let mut before: [Option<Before>; 2] = [None; 2];
        let mut steps: Vec<(usize, bool)> = self.layout_children(container).iter().rev().map(|&child| (child, true)).collect();
        while let Some((node, enter)) = steps.pop() {
            if !enter {
                last = None;
                around.pop();
                for before in before.iter_mut().flatten() { before.around = before.around.min(around.len()); }
                continue;
            }
            let Some(style) = self.styles.get(node) else { continue };
            match &self.doc.nodes[node].kind {
                NodeKind::Text(_) | NodeKind::Cdata(_) => {
                    let Some(text) = self.laid_text(node) else { continue };
                    if let Some(last) = last.filter(|_| style.writing.combining() != Combine::None) { chains.join(last, node); }
                    last = Some(node);
                    for (all, before) in before.iter_mut().enumerate() {
                        let kept = if all == 1 { text.trim_matches(space) } else { &*text };
                        let (Some(first), Some(last)) = (kept.chars().next(), kept.chars().next_back()) else { continue };
                        if let Some(before) = before.filter(|before| !chains.joined(before.node, node)) {
                            let shared = self.styles[around[before.around - 1]].writing.combining();
                            if combines(before.character, first, shared) && (shared == Combine::All) == (all == 1) {
                                if self.styles[before.node].writing.combining() == shared { held.entry(before.node).or_default()[1] = true; }
                                if style.writing.combining() == shared { held.entry(node).or_default()[0] = true; }
                            }
                        }
                        *before = Some(Before { node, character: last, around: around.len() });
                    }
                }
                NodeKind::Element { .. } => {
                    let tag = self.html_tag(node);
                    if style.display == Display::None { continue; }
                    last = None;
                    if style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) { continue; }
                    if tag == "br" || style.display.block_level() || style.display.atomic_inline() || style.skip_contents || self.replaced(node, tag) {
                        before = [None; 2];
                    } else {
                        around.push(node);
                        steps.push((node, false));
                        steps.extend(self.layout_children(node).iter().rev().map(|&child| (child, true)));
                    }
                }
                _ => {}
            }
        }
    }

    /// Store a text as the page has it.
    pub(super) fn tidy_combined(&mut self, run: usize) {
        let run = &mut self.leaves.runs[run];
        match self.styles[run.node].writing.combining() {
            Combine::None => {}
            Combine::Digits(_) => {
                if !run.text.contains([APART, CUT]) { return; }
                run.text.retain(|character| !matches!(character, APART | CUT));
                run.shaped = run.shaped.take().map(Shape::without_marks);
            }
            Combine::All => {
                let own = matches!(&self.doc.nodes[run.node].kind, NodeKind::Text(text) | NodeKind::Cdata(text) if text.contains('\u{a0}'));
                if !own { run.text = run.text.replace('\u{a0}', " "); }
            }
        }
    }
}

/// A part of a text. If a number is divided that is too long to combine, its
/// parts do not do so either.
pub(super) fn part(characters: &[char], range: std::ops::Range<usize>, style: &Style) -> String {
    let divided = |at: usize| at > 0 && at < characters.len() && matches!(style.writing.combining(), Combine::Digits(_))
        && characters[at - 1].is_ascii_digit() && characters[at].is_ascii_digit();
    let mark = |at: usize| divided(at).then_some(CUT);
    mark(range.start).into_iter().chain(characters[range.clone()].iter().copied()).chain(mark(range.end)).collect()
}

/// The end of the letters at a place that share their room.
pub(super) fn after(characters: &[char], at: usize, style: &Style) -> usize {
    if at == 0 || at >= characters.len() { return at; }
    match style.writing.combining() {
        Combine::None => at,
        Combine::All => characters.len(),
        combine @ Combine::Digits(most) => {
            // A longer row than can combine shows with one digit more.
            let reach = usize::from(most) + 1;
            let first = at - characters[..at].iter().rev().take(reach).take_while(|character| character.is_ascii_digit()).count();
            let end = at + characters[at..].iter().take(reach).take_while(|character| character.is_ascii_digit()).count();
            let around = first.saturating_sub(1)..(end + 1).min(characters.len());
            let start = around.start;
            combine.parts(&characters[around]).into_iter().find(|part| part.start + start < at && at < part.end + start).map_or(at, |part| part.end + start)
        }
    }
}

/// What a line that is as short as possible has from this place on. The later
/// letters of a shared room have nothing of their own.
pub(super) fn unit(characters: &[char], at: usize, style: &Style) -> Option<String> {
    if after(characters, at, style) != at { return None; }
    Some(part(characters, at..after(characters, at + 1, style), style))
}

#[cfg(test)]
#[path = "layout_combine_tests.rs"]
mod tests;
