//! Whole pixels for the glyphs of a line.
//!
//! The pen of a line has fractions of pixels, and the picture of a glyph starts
//! on a whole one. A program of the font can also make a glyph wider or
//! narrower than its place. Rounding each pen on its own lets some letters
//! touch and closes the space between some words. Here all glyphs of a line get
//! their pixels together, so that the gaps come as near to those of the font as
//! they can.

/// What a glyph needs to get its place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ink {
    /// From the left side of the line, in pixels.
    pub pen: f32,
    /// The left and the right edge from the pen, as the font describes them.
    /// A glyph without ink has none.
    pub ideal: Option<[f32; 2]>,
    /// The same edges in the picture.
    pub drawn: [f32; 2],
    /// It belongs to a column, which has the same place in every line.
    pub column: bool,
}

/// How much the place of a glyph counts next to its gaps.
const OWN: f32 = 0.2;
/// How much the two edges of a text count. Pages place each word on its own, and
/// a space next to it has no letters that could make room.
const EDGE: f32 = 4.0;
/// The pixels that are tried, from the nearest one.
const TRIES: [f32; 3] = [0.0, -1.0, 1.0];

impl Ink {
    /// The pixel where the middle of the ink is nearest to its place.
    fn nearest(&self) -> f32 {
        let [left, right] = self.ideal.unwrap_or_default();
        if self.column { self.pen.round() } else { (self.pen - (self.drawn[0] - left + self.drawn[1] - right) / 2.0).round() }
    }

    /// How far the two edges are from their places.
    fn errors(&self, place: f32) -> [f32; 2] {
        let [left, right] = self.ideal.unwrap_or_default();
        [place - self.pen + self.drawn[0] - left, place - self.pen + self.drawn[1] - right]
    }

    /// What it costs to stand at a place, as the first or last glyph or as
    /// one between others.
    fn own(&self, place: f32, [first, last]: [bool; 2]) -> f32 {
        let [left, right] = self.errors(place);
        let edge = |is: bool, error: f32| if is { EDGE * error * error } else { 0.0 };
        OWN * ((left + right) / 2.0).powi(2) + edge(first, left) + edge(last, right)
    }

    /// An accent or another part has its middle within the letter before it.
    fn within(&self, letter: &Ink) -> bool {
        let (Some([left, right]), Some(outer)) = (self.ideal, letter.ideal) else { return false };
        let middle = self.pen + (left + right) / 2.0 - letter.pen;
        outer[0] < middle && middle < outer[1]
    }
}

/// The first pixel of each glyph. They are in the order of their pens.
pub(crate) fn places(all: &[Ink]) -> Vec<i32> {
    // The letters that have gaps.
    let mut letters: Vec<usize> = Vec::with_capacity(all.len());
    for (at, ink) in all.iter().enumerate() {
        if ink.ideal.is_some() && letters.last().is_none_or(|&last| !ink.within(&all[last])) { letters.push(at); }
    }
    // The sums for each pixel that is tried, with the pixel of the letter before.
    let mut chain: Vec<(usize, [(f32, usize); 3])> = Vec::with_capacity(letters.len());
    for (index, &at) in letters.iter().enumerate() {
        let ink = &all[at];
        let sums = TRIES.map(|step| {
            if ink.column && step != 0.0 { return (f32::INFINITY, 0); }
            let place = ink.nearest() + step;
            let (own, left) = (ink.own(place, [index == 0, index + 1 == letters.len()]), ink.errors(place)[0]);
            let Some((before, sums)) = chain.last() else { return (own, 0) };
            let before = &all[*before];
            let mut best = (f32::INFINITY, 0);
            for (index, step) in TRIES.iter().enumerate() {
                let gap = left - before.errors(before.nearest() + step)[1];
                let sum = sums[index].0 + own + gap * gap;
                if sum < best.0 { best = (sum, index); }
            }
            best
        });
        // Only the differences count, so that long lines keep their fractions.
        let least = sums.iter().map(|sum| sum.0).fold(f32::INFINITY, f32::min);
        chain.push((at, sums.map(|(sum, from)| (sum - least, from))));
    }
    let mut places: Vec<i32> = all.iter().map(|ink| ink.nearest() as i32).collect();
    let mut choice = chain.last().map_or(0, |last| least(&last.1));
    for (at, sums) in chain.iter().rev() {
        places[*at] = (all[*at].nearest() + TRIES[choice]) as i32;
        choice = sums[choice].1;
    }
    // Parts move with their letter.
    let mut letters = letters.into_iter().peekable();
    let mut letter = None;
    for (at, ink) in all.iter().enumerate() {
        if letters.next_if_eq(&at).is_some() { letter = Some(at); continue; }
        let Some(letter) = letter.filter(|&letter| ink.within(&all[letter])) else { continue };
        let [left, right] = all[letter].errors(places[letter] as f32);
        places[at] = (Ink { pen: ink.pen + (left + right) / 2.0, ..*ink }).nearest() as i32;
    }
    places
}

fn least(sums: &[(f32, usize); 3]) -> usize {
    (0..3).fold(0, |best, at| if sums[at].0 < sums[best].0 { at } else { best })
}

#[cfg(test)]
#[path = "text_places_tests.rs"]
mod tests;
