//! Hints of CFF outlines. Horizontal stems and the heights that letters share
//! move to whole pixels. The rest of an outline follows between them, and
//! nothing moves sideways, so that the distances of letters stay as they are.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/cff2#privatedict-hinting-operators
use super::*;

const BLUE_VALUES: u16 = 6;
const OTHER_BLUES: u16 = 7;
const FAMILY_BLUES: u16 = 8;
const FAMILY_OTHER_BLUES: u16 = 9;
const STANDARD_WIDTH: u16 = 10;
const BLUE_SCALE: u16 = 12 << 8 | 9;
const BLUE_SHIFT: u16 = 12 << 8 | 10;
const BLUE_FUZZ: u16 = 12 << 8 | 11;
const STEM_SNAP: u16 = 12 << 8 | 12;
const EXPANSION_FACTOR: u16 = 12 << 8 | 18;

/// A height that letters share, from its flat position to where round shapes
/// end.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Zone { low: f64, high: f64, flat: f64, top: bool }

/// What the glyphs of a part have in common.
#[derive(Clone, Debug)]
pub(super) struct Values {
    zones: Vec<Zone>,
    family: Vec<Zone>,
    /// Pixels for a unit from which on round shapes go beyond the flat ones.
    overshoot: f64,
    shift: f64,
    fuzz: f64,
    /// The most common width of stems, and other common ones.
    width: Option<f64>,
    widths: Vec<f64>,
    growth: f64,
}

impl Values {
    pub(super) fn read(dict: &Dict) -> Self {
        // Lists have the difference to the number before. No list has more than
        // fourteen numbers.
        let list = |operator: u16| -> Vec<f64> { dict.get(operator).unwrap_or_default().iter().take(14).scan(0.0, |sum, step| { *sum += step; Some(*sum) }).collect() };
        let number = |operator: u16, or: f64| dict.get(operator).and_then(<[f64]>::last).copied().unwrap_or(or);
        let zones = |all: u16, bottoms: u16| -> Vec<Zone> {
            let pairs = |list: Vec<f64>, bottoms: usize| -> Vec<Zone> {
                list.as_chunks::<2>().0.iter().enumerate().filter(|(_, [low, high])| low <= high).map(|(index, &[low, high])| {
                    let top = index >= bottoms;
                    Zone { low, high, flat: if top { low } else { high }, top }
                }).collect()
            };
            // The first pair is the baseline.
            [pairs(list(all), 1), pairs(list(bottoms), usize::MAX)].concat()
        };
        Self {
            zones: zones(BLUE_VALUES, OTHER_BLUES), family: zones(FAMILY_BLUES, FAMILY_OTHER_BLUES), overshoot: number(BLUE_SCALE, 0.039625),
            shift: number(BLUE_SHIFT, 7.0), fuzz: number(BLUE_FUZZ, 1.0).max(0.0), width: dict.get(STANDARD_WIDTH).and_then(<[f64]>::last).copied(), widths: list(STEM_SNAP), growth: number(EXPANSION_FACTOR, 0.06).max(0.0),
        }
    }

    /// Where an edge comes to lie, in pixels, if it is at a shared height.
    fn aligned(&self, edge: f64, top: bool, scale: f64) -> Option<f64> {
        let zone = self.zones.iter().find(|zone| zone.top == top && edge >= zone.low - self.fuzz && edge <= zone.high + self.fuzz)?;
        // The fonts of a family share a height that is less than a pixel away.
        let flat = self.family.iter().filter(|other| other.top == top).map(|other| other.flat).filter(|flat| ((flat - zone.flat) * scale).abs() < 1.0)
            .min_by(|a, b| (a - zone.flat).abs().total_cmp(&(b - zone.flat).abs())).unwrap_or(zone.flat);
        let beyond = if top { edge - zone.flat } else { zone.flat - edge }.max(0.0);
        let shown = scale >= self.overshoot && (beyond >= self.shift || beyond * scale >= 0.5);
        let beyond = if shown { beyond * scale } else { 0.0 };
        Some((flat * scale).round() + if top { beyond } else { -beyond })
    }

    /// Whole pixels for the width of a stem. Widths close to a common one are
    /// the same.
    fn width(&self, width: f64, scale: f64) -> f64 {
        let near = |common: &&f64| ((*common - width) * scale).abs() < 0.5;
        let common = self.width.as_ref().filter(near).or_else(|| self.widths.iter().filter(near).min_by(|a, b| (*a - width).abs().total_cmp(&(*b - width).abs())));
        (common.copied().unwrap_or(width) * scale).round().max(1.0)
    }
}

/// A stem or one edge of it, from below, with its place in pixels, and the
/// place that it would have alone.
#[derive(Clone, Copy, Debug)]
struct Stem { low: Option<f64>, high: Option<f64>, place: f64, own: f64, width: f64, fixed: bool }

impl Stem {
    fn bottom(&self) -> f64 { self.low.or(self.high).unwrap_or(0.0) }
    fn top(&self) -> f64 { self.high.or(self.low).unwrap_or(0.0) }
    fn end(&self) -> f64 { self.place + self.width }
    /// How far other stems have moved it from its own place, in pixels.
    fn moved(&self) -> f64 { (self.place - self.own).abs() }
}

/// The hints of one glyph while it is drawn.
#[derive(Debug)]
pub(super) struct Hints {
    values: Values,
    scale: f64,
    /// How far up the glyph is as a part of another one.
    from: f64,
    /// First edge and height of each horizontal stem.
    stems: Vec<[f64; 2]>,
    active: Option<Vec<bool>>,
    /// Stems with counters that belong together.
    counters: Vec<Vec<usize>>,
    /// Heights in units with their place in pixels, from below.
    edges: Option<Vec<[f64; 2]>>,
    /// The edges that any stems have had, in the order of their fitting. An
    /// edge has one place in the whole glyph.
    known: Vec<[f64; 2]>,
}

impl Hints {
    pub(super) fn new(values: Values, scale: f64, from: f64) -> Self {
        Self { values, scale, from, stems: Vec::new(), active: None, counters: Vec::new(), edges: None, known: Vec::new() }
    }

    /// The numbers of a stem operator, each relative to the one before.
    pub(super) fn stems(&mut self, numbers: &[f64]) {
        let mut at = 0.0;
        for &[step, height] in numbers.as_chunks::<2>().0 {
            self.stems.push([at + step, height]);
            at += step + height;
        }
        self.edges = None;
    }

    /// One bit for each stem, the horizontal ones first.
    pub(super) fn mask(&mut self, bits: &[u8], counters: bool) {
        let set = |index: usize| bits.get(index / 8).is_some_and(|byte| byte & 0x80 >> (index % 8) != 0);
        if counters {
            self.counters.push((0..self.stems.len()).filter(|index| set(*index)).collect());
        } else {
            self.active = Some((0..self.stems.len()).map(set).collect());
        }
        self.edges = None;
    }

    /// Steps for fitting the stems, if the next point needs it.
    pub(super) fn cost(&self) -> usize { if self.edges.is_none() { self.stems.len() * (self.stems.len() + 1) * (self.counters.len() + 1) } else { 0 } }

    /// The height of a point with the stems that count now.
    pub(super) fn height(&mut self, y: f64) -> f64 {
        let edges = self.edges.take().unwrap_or_else(|| {
            let edges = self.fit();
            for edge in &edges { if self.place(edge[0]).is_none() { self.known.push(*edge); } }
            edges
        });
        if edges.is_empty() {
            self.edges = Some(edges);
            return y;
        }
        let own = y - self.from;
        let after = edges.partition_point(|edge| edge[0] <= own);
        let moved = match (after.checked_sub(1).map(|at| edges[at]), edges.get(after)) {
            (Some([a, to_a]), Some(&[b, to_b])) => to_a + (own - a) * (to_b - to_a) / (b - a),
            (Some([edge, to]), None) | (None, Some(&[edge, to])) => to + (own - edge) * self.scale,
            (None, None) => own * self.scale,
        };
        self.edges = Some(edges);
        // A part moves by whole pixels, or its stems would lie between them.
        (moved + (self.from * self.scale).round()) / self.scale
    }

    /// The place that an edge has from other stems.
    fn place(&self, edge: f64) -> Option<f64> { self.known.iter().find(|known| (known[0] - edge).abs() < 1e-3).map(|known| known[1]) }

    fn fit(&self) -> Vec<[f64; 2]> {
        let mut chosen: Vec<(usize, Stem)> = self.stems.iter().enumerate().filter(|(index, _)| self.active.as_ref().is_none_or(|active| active.get(*index) == Some(&true)))
            .filter_map(|(index, stem)| Some((index, self.stem(*stem)?))).collect();
        chosen.sort_by(|a, b| a.1.bottom().total_cmp(&b.1.bottom()));
        // Stems must not overlap. Of those that do, the first one counts.
        let mut end = f64::NEG_INFINITY;
        chosen.retain(|(_, stem)| { let apart = stem.bottom() > end; if apart { end = stem.top(); } apart });
        for group in &self.counters { self.counter(&mut chosen, group); }
        let mut stems: Vec<Stem> = chosen.into_iter().map(|(_, stem)| stem).collect();
        // Shared heights come first.
        let mut last: Option<Stem> = None;
        stems.retain(|stem| {
            let fits = !stem.fixed || last.is_none_or(|last| stem.place >= last.end() + self.gap(&last, stem));
            if fits && stem.fixed { last = Some(*stem); }
            fits
        });
        // The outer stems hold their places too, so that a glyph with many
        // strokes does not grow.
        if let Some(next) = stems.iter().position(|stem| stem.fixed) {
            let end = stems.iter().rposition(|stem| stem.fixed).unwrap_or(next);
            stems[0].fixed |= stems[0].end() + self.gap(&stems[0], &stems[next]) <= stems[next].place;
            let top = stems.len() - 1;
            stems[top].fixed |= stems[end].end() + self.gap(&stems[end], &stems[top]) <= stems[top].place;
        } else if let [first, .., last] = &mut stems[..] {
            first.fixed = true;
            last.fixed = first.end() + self.gap(first, last) <= last.place;
        }
        let (mut out, mut at) = (stems, 0);
        while at < out.len() {
            if out[at].fixed { at += 1; continue; }
            let end = at + out[at..].iter().take_while(|stem| !stem.fixed).count();
            match self.between(&mut out, at, end) { None => at = end, Some(worst) => { out.remove(worst); } }
        }
        out.iter().flat_map(|stem| [stem.low.map(|low| [low, stem.place]), stem.high.map(|high| [high, stem.end()])]).flatten().collect()
    }

    /// Give stems places between the ones around them, near to their own.
    /// Returns the one that is farthest from its place if not all have room, or
    /// if it is more than a pixel, so that no glyph grows by its strokes.
    fn between(&self, stems: &mut [Stem], start: usize, end: usize) -> Option<usize> {
        for stem in &mut stems[start..end] { stem.place = stem.own; }
        let mut low = f64::NEG_INFINITY;
        for at in start..end {
            if at > 0 { low = stems[at - 1].end() + self.gap(&stems[at - 1], &stems[at]); }
            stems[at].place = stems[at].place.max(low);
        }
        for at in (start..end).rev() {
            let Some(next) = stems.get(at + 1) else { break };
            stems[at].place = stems[at].place.min(next.place - self.gap(&stems[at], next) - stems[at].width);
        }
        let room = start == 0 || stems[start].place >= stems[start - 1].end() + self.gap(&stems[start - 1], &stems[start]);
        (start..end).max_by(|a, b| stems[*a].moved().total_cmp(&stems[*b].moved())).filter(|worst| !room || stems[*worst].moved() > 1.0)
    }

    /// Space between two stems keeps a pixel when it is large enough to see.
    /// Strokes that touch would make a dark spot.
    fn gap(&self, below: &Stem, above: &Stem) -> f64 { if (above.bottom() - below.top()) * self.scale >= 0.25 { 1.0 } else { 0.0 } }

    fn stem(&self, [first, height]: [f64; 2]) -> Option<Stem> {
        let (values, scale) = (&self.values, self.scale);
        // Two heights stand for one edge, a lower and an upper one.
        if height == -21.0 || height == -20.0 {
            let top = height == -20.0;
            let edge = if top { first } else { first + height };
            let own = (edge * scale).round();
            let aligned = values.aligned(edge, top, scale).or_else(|| self.place(edge).filter(|place| (place - own).abs() <= 1.0));
            let place = aligned.unwrap_or(own);
            let (low, high) = if top { (None, Some(edge)) } else { (Some(edge), None) };
            return Some(Stem { low, high, place, own: place, width: 0.0, fixed: aligned.is_some() });
        }
        if height <= 0.0 { return None; }
        let (low, high, mut width) = (first, first + height, values.width(height, scale));
        if let (Some(low), Some(high)) = (self.place(low), self.place(high)) { width = (high - low).max(0.0); }
        let own = ((low + high) / 2.0 * scale - width / 2.0).round();
        let shared = values.aligned(low, false, scale).or_else(|| values.aligned(high, true, scale).map(|place| place - width));
        let known = || self.place(low).or_else(|| self.place(high).map(|place| place - width)).filter(|place| (place - own).abs() <= 1.0);
        let aligned = shared.or_else(known);
        let place = aligned.unwrap_or(own);
        Some(Stem { low: Some(low), high: Some(high), place, own: place, width, fixed: aligned.is_some() })
    }

    /// Counters that are equal in the font get equal pixels, if the glyph does
    /// not grow or shrink too much for it.
    fn counter(&self, chosen: &mut [(usize, Stem)], group: &[usize]) {
        let places: Vec<usize> = group.iter().filter_map(|index| chosen.iter().position(|(own, _)| own == index)).collect();
        // Nothing else may stand between them.
        if places.len() < 3 || places.windows(2).any(|pair| pair[1] != pair[0] + 1) { return; }
        let stems = &mut chosen[places[0]..=places[places.len() - 1]];
        let count = stems.len();
        let wanted: Vec<f64> = stems.windows(2).map(|pair| ((pair[1].1.bottom() - pair[0].1.top()) * self.scale).round().max(self.gap(&pair[0].1, &pair[1].1))).collect();
        let (low, high) = (stems[0].1, stems[count - 1].1);
        let whole = wanted.iter().sum::<f64>() + stems.iter().map(|stem| stem.1.width).sum::<f64>();
        let own = (high.top() - low.bottom()) * self.scale;
        let start = match (low.fixed, high.fixed) {
            (true, true) if whole != high.end() - low.place => return,
            (true, _) => low.place,
            (false, true) => high.end() - whole,
            (false, false) => ((low.bottom() + high.top()) / 2.0 * self.scale - whole / 2.0).round(),
        };
        if stems[1..count - 1].iter().any(|stem| stem.1.fixed) || (whole - own).abs() > (self.values.growth * own).max(0.5) { return; }
        let mut at = start;
        for (index, (_, stem)) in stems.iter_mut().enumerate() {
            (stem.place, stem.own) = (at, at);
            at += stem.width + wanted.get(index).copied().unwrap_or(0.0);
        }
    }
}

#[cfg(test)]
#[path = "font_cff_hints_tests.rs"]
mod tests;
