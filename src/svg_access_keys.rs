//! Keys that begin and end the animations of a page, with and without scripts.
//! https://www.w3.org/TR/SMIL3/smil-timing.html#Timing-AccesskeyValueSyntax
use super::*;
use crate::image::svg_timing::{Schedule, Timing};
use crate::scripting::KeyboardInput;
use std::collections::BTreeMap;

/// The character that a pressed key types. A command of the browser or the
/// page types none.
fn typed(input: &KeyboardInput) -> Option<char> {
    if !input.down || input.meta || (input.ctrl || input.alt) && !input.alt_graph { return None; }
    let mut text = input.key.chars();
    text.next().filter(|_| text.as_str().is_empty())
}

impl Document {
    /// Begin and end the animations that wait for a key, wherever the focus is.
    /// Returns whether any did.
    pub(crate) fn press_animation_key(&self, input: &KeyboardInput) -> bool {
        let Some(key) = typed(input).filter(|_| self.nodes.animated()) else { return false };
        let timing = |node: usize| Timing::read(|name| self.svg_attr(node, name));
        let mut drawings: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for node in (0..self.nodes.len()).filter(|&node| self.is_animation(node) && self.nodes.connected(node)) {
            if let Some(root) = self.drawing_root(node) { drawings.entry(root).or_default().push(node); }
        }
        let mut changed = false;
        for (root, elements) in drawings {
            let waiting: Vec<_> = elements.iter().enumerate().flat_map(|(at, &node)| timing(node).keys(key).map(move |(offset, ends)| (at, offset, ends))).collect();
            if waiting.is_empty() { continue; }
            let mut ids: HashMap<&str, usize> = HashMap::new();
            for (at, &node) in elements.iter().enumerate() {
                if let Some(id) = self.attr(node, "id") { ids.entry(id).or_insert(at); }
            }
            let clock = self.svg_times.clock(root);
            let now = clock.at(Instant::now());
            let mut schedule = Schedule::new(elements.iter().map(|&node| (timing(node), self.svg_times.given(node))), &|id| ids.get(id).copied(), clock.begun());
            // A drawing with too many intervals has stopped, and says so where it is drawn.
            if schedule.advance(now, &mut || Ok(())).is_err() { continue; }
            for (at, offset, ends) in waiting {
                let Some(time) = schedule.time_from(at, ends, now, offset) else { continue };
                if !schedule.give(at, ends, time) { continue; }
                self.svg_times.give(elements[at], ends, time);
                changed = true;
                if schedule.advance(now, &mut || Ok(())).is_err() { break; }
            }
        }
        changed
    }
}
