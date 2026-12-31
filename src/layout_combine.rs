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

impl Engine<'_> {
    /// Prepare the texts that combine. Characters on both sides of the edge of
    /// an inline element that would combine without it do not do so.
    pub(super) fn find_combined(&mut self) {
        let texts: Vec<usize> = (0..self.doc.nodes.len().min(self.styles.len())).filter(|&node| self.styles[node].writing.combining() != Combine::None
            && matches!(self.doc.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_))).collect();
        if texts.is_empty() { return; }
        self.breaks.needed = true;
        let mut held: HashMap<usize, [bool; 2]> = HashMap::new();
        let mut seen = HashSet::new();
        for &node in &texts {
            let container = self.line_container(node);
            if seen.insert(container) { self.find_held(container, &mut held); }
        }
        for node in texts {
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
            let mode = self.styles[node].white_space;
            let keeps = matches!(mode, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap);
            let shown: String = if keeps { text.chars().filter(|character| !matches!(character, '\n' | '\r')).map(|character| if space(character) { '\u{a0}' } else { character }).collect() }
                else { text.split(space).filter(|word| !word.is_empty()).collect::<Vec<_>>().join("\u{a0}") };
            let style = std::sync::Arc::make_mut(&mut self.styles[node]);
            if held != [false; 2] || shown.chars().all(|character| character.is_whitespace() || crate::text::unseen(character)) {
                style.writing.combine = Combine::None;
                continue;
            }
            // No line divides the text, and its spaces are those of a letter.
            style.white_space = if matches!(mode, WhiteSpace::Normal | WhiteSpace::PreLine | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces) { WhiteSpace::Normal } else { WhiteSpace::NoWrap };
            style.overflow_wrap = css::OverflowWrap::Normal;
            if style.word_break == css::WordBreak::BreakWord { style.word_break = css::WordBreak::Normal; }
            style.word_spacing = Length::Px(0.0);
            self.spaces.hanging.remove(&node);
            self.spaces.nodes.insert(node, shown.into());
        }
    }

    fn find_held(&self, container: usize, held: &mut HashMap<usize, [bool; 2]>) {
        let mut around = vec![container];
        // For digits, and for all characters, which have their spaces removed.
        let mut before: [Option<Before>; 2] = [None; 2];
        let mut steps: Vec<(usize, bool)> = self.layout_children(container).iter().rev().map(|&child| (child, true)).collect();
        while let Some((node, enter)) = steps.pop() {
            if !enter {
                around.pop();
                for before in before.iter_mut().flatten() { before.around = before.around.min(around.len()); }
                continue;
            }
            let Some(style) = self.styles.get(node) else { continue };
            match &self.doc.nodes[node].kind {
                NodeKind::Text(_) | NodeKind::Cdata(_) => {
                    let Some(text) = self.laid_text(node) else { continue };
                    for (all, before) in before.iter_mut().enumerate() {
                        let kept = if all == 1 { text.trim_matches(space) } else { &*text };
                        let (Some(first), Some(last)) = (kept.chars().next(), kept.chars().next_back()) else { continue };
                        if let Some(before) = *before {
                            let shared = self.styles[around[before.around - 1]].writing.combining();
                            if combines(before.character, first, shared) && (shared == Combine::All) == (all == 1) {
                                if self.styles[before.node].writing.combining() == shared { held.entry(before.node).or_default()[1] = true; }
                                if style.writing.combining() == shared { held.entry(node).or_default()[0] = true; }
                            }
                        }
                        *before = Some(Before { node, character: last, around: around.len() });
                    }
                }
                NodeKind::Element { tag, .. } => {
                    if style.display == Display::None || style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) { continue; }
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
