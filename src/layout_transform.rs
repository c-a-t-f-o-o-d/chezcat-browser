//! Texts that show other letters than they have. The layout measures and breaks
//! the letters that it shows. At its end each text on the page gets its own
//! letters back, and the picture stays, so that selection, search and copies
//! have the text of the document.
//! https://www.w3.org/TR/css-text-4/#text-transform-order
use super::*;
use crate::css::{Combine, TextTransform};
use crate::text::transform::{changed, Part};
use std::collections::HashSet;

/// The letters that a text had, and those that it shows, each with the place
/// of the one that it stands for.
pub(super) struct Changed { source: Vec<char>, letters: Vec<(char, usize)> }

impl Changed {
    /// The letters of the document.
    pub(super) fn source(&self) -> &[char] { &self.source }

    /// The place among them of a shown letter, or the end.
    pub(super) fn place(&self, at: usize) -> usize { self.letters.get(at).map_or(self.source.len(), |letter| letter.1) }

    /// The letters of a laid text that stand for the same one as the letter
    /// before them. Letters in one room can have signs between them there.
    pub(super) fn inner(&self, laid: &str) -> Vec<usize> {
        let (mut next, mut found) = (0, Vec::new());
        for (at, character) in laid.chars().enumerate() {
            if self.letters.get(next).is_none_or(|letter| letter.0 != character) { continue; }
            if next > 0 && self.letters[next].1 == self.letters[next - 1].1 { found.push(at); }
            next += 1;
        }
        found
    }

    /// The places that a shown letter stands for. A mark that shows nowhere
    /// belongs to the letter before it.
    fn sources(&self, at: usize) -> std::ops::Range<usize> {
        let own = self.letters[at].1;
        own..self.letters.get(at + 1).map_or(self.source.len(), |next| next.1).max(own + 1)
    }
}

impl Engine<'_> {
    /// Change the texts whose style asks for it, after their white space.
    pub(super) fn find_transformed(&mut self) {
        let texts: Vec<usize> = (0..self.doc.nodes.len().min(self.styles.len())).filter(|&node| self.styles[node].math.transform != TextTransform::NONE
            && matches!(self.doc.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_))).collect();
        let mut seen = HashSet::new();
        for node in texts {
            let container = self.word_container(node);
            if seen.insert(container) { self.transform_lines(container); }
        }
    }

    /// The texts of a block, with the borders of its elements left out.
    fn transform_lines(&mut self, container: usize) {
        let (mut text, mut nodes, mut parts) = (Vec::new(), Vec::new(), Vec::new());
        let mut combining = false;
        let mut steps: Vec<usize> = self.layout_children(container).iter().rev().copied().collect();
        while let Some(node) = steps.pop() {
            let Some(style) = self.styles.get(node) else { continue };
            match &self.doc.nodes[node].kind {
                NodeKind::Text(_) | NodeKind::Cdata(_) => {
                    let Some(own) = self.laid_text(node) else { continue };
                    let start = text.len();
                    text.extend(own.chars());
                    nodes.push(node);
                    combining |= style.writing.combining() != Combine::None;
                    parts.push(Part {
                        range: start..text.len(), change: style.math.transform, tongue: crate::font_shaping::capitals::Tongue::of(style.language),
                        spaces: line_breaks::keeps_spaces(style.white_space),
                        digits: if let Combine::Digits(most) = style.writing.combining() { most } else { 0 },
                    });
                }
                NodeKind::Element { .. } => {
                    let tag = self.html_tag(node);
                    // What floats or has a place of its own is not between them.
                    if self.first_letter(node) { steps.extend(self.layout_children(node).iter().rev()); continue; }
                    if style.display == Display::None || style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) { continue; }
                    if tag == "br" || style.display.block_level() { text.push('\n'); }
                    else if style.display.atomic_inline() || style.skip_contents || self.replaced(node, tag) { text.push('\u{fffc}'); }
                    else { steps.extend(self.layout_children(node).iter().rev()); }
                }
                _ => {}
            }
        }
        let letters = changed(&text, &parts);
        let mut rest = letters.as_slice();
        let mut found = Vec::new();
        for (node, part) in nodes.into_iter().zip(&parts) {
            let (own, next) = rest.split_at(rest.partition_point(|letter| letter.1 < part.range.end));
            rest = next;
            let source = &text[part.range.clone()];
            let same = own.len() == source.len() && own.iter().zip(source).all(|(letter, character)| letter.0 == *character);
            found.push((node, same, Changed { source: source.to_vec(), letters: own.iter().map(|&(letter, at)| (letter, at - part.range.start)).collect() }));
        }
        if found.iter().all(|found| found.1) { return; }
        self.breaks.needed = true;
        // Texts that share a room need to know the letters of each other.
        for (node, same, own) in found.into_iter().filter(|found| combining || !found.1) {
            if !same { self.spaces.nodes.insert(node, own.letters.iter().map(|letter| letter.0).collect::<String>().into()); }
            self.spaces.changed.insert(node, own);
        }
    }

    /// Give the texts on the page the letters that they have in the document.
    pub(super) fn give_letters_back(&mut self) {
        if self.spaces.changed.is_empty() { return; }
        let changed = std::mem::take(&mut self.spaces.changed);
        let mut guests: HashMap<usize, Vec<usize>> = HashMap::new();
        for &(host, own, _) in &self.layout.lent {
            let guests = guests.entry(host).or_default();
            if !guests.contains(&own) { guests.push(own); }
        }
        let mut next: HashMap<usize, usize> = HashMap::new();
        for at in 0..self.leaves.runs.len() {
            let run = &self.leaves.runs[at];
            if !changed.contains_key(&run.node) { continue; }
            let held = std::iter::once(run.node).chain(guests.get(&run.node).into_iter().flatten().copied());
            let Some(found) = held_letters(&run.text, held, &changed, &next) else { continue };
            // Each letter of the document, and where the shown ones have theirs.
            let (mut text, mut places) = (Vec::new(), Vec::with_capacity(found.len()));
            let mut last: Option<(usize, usize)> = None;
            for (shown, &(node, place)) in run.text.chars().zip(&found) {
                let own = &changed[&node];
                let sources = own.sources(place);
                if last != Some((node, sources.start)) {
                    places.push(text.len());
                    // A letter that shows as it is can have another space.
                    text.push(if own.letters[place].0 == own.source[sources.start] { shown } else { own.source[sources.start] });
                } else { places.push(text.len().saturating_sub(1)); }
                last = Some((node, sources.start));
                text.extend(&own.source[sources.start + 1..sources.end]);
                next.insert(node, place + 1);
            }
            for (host, own, count) in self.layout.lent.iter_mut().filter(|lent| lent.0 == run.node) {
                debug_assert_ne!(host, own);
                let lent = found.iter().filter(|found| found.0 == *own).count();
                if lent != *count { continue; }
                let mut sources: Vec<usize> = found.iter().filter(|found| found.0 == *own).flat_map(|&(_, place)| changed[own].sources(place)).collect();
                sources.dedup();
                *count = sources.len();
            }
            if text.len() == found.len() && run.text.chars().eq(text.iter().copied()) { continue; }
            let run = &mut self.leaves.runs[at];
            let shape = run.shaped.take().unwrap_or_else(|| Shape::bitmap_word_spaced(&run.text, run.scale, 0, run.bold, run.italic));
            run.shaped = Some(shape.standing_for(&text, &places));
            run.text = text.into_iter().collect();
        }
    }
}

/// Where the characters of a text on the page come from: the node, and the
/// place among the letters that it shows. Nothing if they are not its own.
fn held_letters(text: &str, held: impl Iterator<Item = usize>, changed: &HashMap<usize, Changed>, next: &HashMap<usize, usize>) -> Option<Vec<(usize, usize)>> {
    let blank = |character: char| matches!(character, ' ' | '\u{a0}');
    let mut all = held.filter_map(|node| Some((node, changed.get(&node)?)))
        .flat_map(|(node, own)| (next.get(&node).copied().unwrap_or(0)..own.letters.len()).map(move |at| (node, at, own.letters[at].0)));
    let mut found = Vec::new();
    for character in text.chars() {
        loop {
            let (node, at, letter) = all.next()?;
            if letter == character || blank(letter) && blank(character) { found.push((node, at)); break; }
            // The page leaves out white space, and the ends of lines.
            if !letter.is_whitespace() { return None; }
        }
    }
    (!found.is_empty()).then_some(found)
}

#[cfg(test)]
#[path = "layout_transform_tests.rs"]
mod tests;
