//! Give each complete line of text the lines under, over and through it.
//! An element that asks for them has one place and one thickness on a line for
//! all of its text there.
//! https://www.w3.org/TR/css-text-decor-4/#line-decoration
use super::*;
use crate::css::FloatSide;
use crate::css::text_decoration::{self as asked, Near, Pattern, Side, TextDecoration, Thickness};
use crate::css::vertical_align::{AlignmentBaseline, BaselineShift};
use crate::text::decoration::{Kind, TextLine};

/// No line is thicker, and none is further away from its text.
const FAR: i32 = 10_000;

/// What decorates a node: the nearest element that does, if any, and whether
/// an element between them stands higher or lower than the line.
#[derive(Clone, Copy, Default)]
struct Above { element: Option<usize>, moved: bool }

/// An element that decorates its text.
#[derive(Clone)]
struct Element { above: Above, link: Option<usize> }

/// The places that the font of a text gives to lines, down from its baseline.
#[derive(Clone, Copy)]
struct Places {
    /// The edges of its em box.
    ascent: i32,
    descent: i32,
    /// The upper side of an underline and its thickness, and what the font
    /// itself says.
    under: [f32; 2],
    own: [f32; 2],
    /// The middle of a line through the letters, and the thickness that the
    /// font has for it.
    through: [f32; 2],
}

/// A piece of text on the line. Rows count down from the baseline of the line.
struct Piece {
    run: usize,
    x: i32,
    row: i32,
    places: Places,
    /// What of it has lines, from its left side.
    range: [i32; 2],
    /// Something that is not text stands before it.
    apart: bool,
}

#[derive(Default)]
pub(super) struct TextLines {
    /// An element of the page asks for lines.
    asked: bool,
    above: HashMap<usize, (Above, Option<usize>)>,
    elements: HashMap<usize, Element>,
    places: HashMap<usize, Places>,
    count: usize,
}

impl TextLines {
    pub(super) fn prepare(styles: &[std::sync::Arc<Style>]) -> Self {
        Self { asked: styles.iter().any(|style| style.decoration.as_ref().is_some_and(|own| own.lines != 0)), ..Self::default() }
    }
}

/// What a line leaves free at both of its ends.
fn blank(character: char) -> bool { matches!(character, ' ' | '\t' | '\n') }

/// The mean of values for texts, each of which counts as its length.
fn mean(values: impl Iterator<Item = (f32, i32)>) -> f32 {
    let (sum, length) = values.fold((0.0f64, 0.0f64), |all, (value, length)| {
        let length = f64::from(length.max(1));
        (all.0 + f64::from(value) * length, all.1 + length)
    });
    if length > 0.0 { (sum / length) as f32 } else { 0.0 }
}

fn row(value: f32) -> i32 { value.round().clamp(-FAR as f32, FAR as f32) as i32 }

impl Engine<'_> {
    /// Nothing decorates the content of these from outside.
    fn stands_alone(&self, node: usize) -> bool {
        let style = &self.styles[node];
        style.float != FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) || style.display.atomic_inline() || self.ruby.note(node)
    }

    fn decorates(&self, node: usize) -> Option<&TextDecoration> {
        let style = &self.styles[node];
        style.decoration.as_deref().filter(|own| own.lines != 0 && style.display != Display::Contents)
    }

    /// Whether two elements give a text the same lines, so that only the outer
    /// one has to.
    fn same_lines(&self, one: usize, other: usize) -> bool {
        let (one, other) = (&self.styles[one], &self.styles[other]);
        one.decoration == other.decoration && one.color == other.color && one.font_size == other.font_size
            && (one.underlining.near, one.underlining.side) == (other.underlining.near, other.underlining.side) && one.underlining.offset == other.underlining.offset
    }

    /// What decorates a node, which can be the node itself. The way up is
    /// walked once for each node.
    fn decorated_by(&mut self, node: usize) -> Above {
        let mut way = Vec::new();
        let mut next = Some(node);
        let (mut above, mut link) = (Above::default(), None);
        while let Some(at) = next {
            if let Some(&(known, inside)) = self.text_lines.above.get(&at) { (above, link) = (known, inside); break; }
            way.push(at);
            next = self.parents[at];
        }
        for &at in way.iter().rev() {
            // The style of a text can be that of the block around it.
            let NodeKind::Element { tag, .. } = &self.doc.nodes[at].kind else { self.text_lines.above.insert(at, (above, link)); continue };
            if self.stands_alone(at) { above = Above::default(); }
            let style = &self.styles[at];
            above.moved |= style.display == Display::Inline && (style.baseline_shift != BaselineShift::NONE || style.alignment_baseline != AlignmentBaseline::Baseline);
            let linked = tag == "a" && self.doc.attr(at, "href").is_some();
            if linked { link = Some(at); }
            if self.decorates(at).is_some() {
                let known = above.element.is_some_and(|outer| !above.moved && !linked && self.same_lines(outer, at));
                if !known {
                    self.text_lines.elements.insert(at, Element { above, link });
                    above = Above { element: Some(at), moved: false };
                }
            }
            self.text_lines.above.insert(at, (above, link));
        }
        above
    }

    fn text_places(&mut self, node: usize) -> Places {
        if let Some(&known) = self.text_lines.places.get(&node) { return known; }
        let style = &self.styles[node];
        let size = style.font_size * self.zoom;
        let thick = size / 16.0;
        let down = style.writing.mode.typographic();
        let places = match self.font_spec(style) {
            Some(font) => {
                let (ascent, descent) = font.metrics();
                let [[under, under_thick], [strike, strike_thick]] = font.line_places();
                let auto = [under.unwrap_or(size / 10.0).max(2.0), under_thick.unwrap_or(thick)];
                let strike_thick = strike_thick.unwrap_or(auto[1]);
                let middle = if down { (ascent - descent) as f32 / 2.0 } else { strike.map_or(size * 0.28, |strike| strike - strike_thick / 2.0) };
                // The em box has the letters in its middle, or the same share
                // above the baseline as the whole font.
                let above = if down { (size + (ascent - descent) as f32) / 2.0 } else { size * ascent as f32 / (ascent + descent).max(1) as f32 };
                let (ascent, descent) = (row(above), row(size - above));
                Places { ascent, descent, under: auto, own: [under.unwrap_or(auto[0]), auto[1]], through: [-middle, strike_thick] }
            }
            None => {
                let scale = self.scale(style);
                let (ascent, descent) = (GLYPH_HEIGHT * scale, 2 * scale);
                let auto = [(size / 10.0).max(2.0), thick];
                Places { ascent, descent, under: auto, own: auto, through: [-(ascent as f32) / 2.0, thick] }
            }
        };
        self.text_lines.places.insert(node, places);
        places
    }

    /// The pieces of text on a line from its left side. What is blank at both
    /// ends of the line has no lines.
    fn pieces(&mut self, atoms: &[usize]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for &index in atoms {
            let atom = &self.atoms[index];
            let AtomKind::Text(run) = atom.kind else { continue };
            let text = &self.leaves.runs[run];
            if text.text.is_empty() { continue; }
            let (x, node, length) = (text.x, text.node, text.length());
            // Without the turn that lines with their upper side below have.
            let row = text.ascent() - atom.ascent - atom.stand.raise - atom.above;
            pieces.push((index, Piece { run, x, row, places: self.text_places(node), range: [0, length], apart: false }));
        }
        for backwards in [false, true] {
            let mut ends: Box<dyn Iterator<Item = &usize>> = if backwards { Box::new(atoms.iter().rev()) } else { Box::new(atoms.iter()) };
            while let Some(index) = ends.next() {
                if self.ruby.atoms.contains(index) { continue; }
                let AtomKind::Text(run) = self.atoms[*index].kind else { break };
                let text = &self.leaves.runs[run];
                let count = text.text.chars().count();
                let blanks = if backwards { text.text.chars().rev().take_while(|character| blank(*character)).count() } else { text.text.chars().take_while(|character| blank(*character)).count() };
                if blanks > 0 {
                    if let Ok(at) = pieces.binary_search_by_key(index, |piece| piece.0) {
                        let (from, to) = if backwards { (0, count - blanks) } else { (blanks, count) };
                        let (left, width) = text.part(from, to);
                        let left = left.saturating_sub(text.x);
                        let range = &mut pieces[at].1.range;
                        *range = [range[0].max(left), range[1].min(left.saturating_add(width))];
                    }
                }
                if blanks < count { break; }
            }
        }
        let mut pieces: Vec<Piece> = pieces.into_iter().map(|piece| piece.1).collect();
        pieces.sort_by_key(|piece| piece.x);
        let mut others: Vec<i32> = atoms.iter().filter(|index| !matches!(self.atoms[**index].kind, AtomKind::Text(_)) && !self.ruby.atoms.contains(index)).map(|&index| self.atoms[index].x).collect();
        others.sort_unstable();
        for at in 1..pieces.len() {
            let passed = |x: i32| others.partition_point(|other| *other < x);
            pieces[at].apart = passed(pieces[at].x.saturating_add(1)) != passed(pieces[at - 1].x.saturating_add(1));
        }
        pieces.retain(|piece| piece.range[0] < piece.range[1]);
        pieces
    }

    /// Give the text of a complete line its lines.
    pub(super) fn decorate_text(&mut self, atoms: &[usize]) {
        if !self.text_lines.asked { return; }
        self.decorate_line(atoms);
    }

    #[inline(never)]
    fn decorate_line(&mut self, atoms: &[usize]) {
        let lined = atoms.iter().any(|&index| match self.atoms[index].kind {
            AtomKind::Text(run) => { let node = self.leaves.runs[run].node; self.decorated_by(node).element.is_some() }
            _ => false,
        });
        if !lined { return; }
        let pieces = self.pieces(atoms);
        // The elements of the line with their pieces, in the order of the page,
        // so that an outer element comes before what is in it.
        let mut of: std::collections::BTreeMap<(usize, usize), Vec<(usize, bool)>> = Default::default();
        let mut limit = limits::budget().items.saturating_sub(self.text_lines.count);
        'pieces: for (at, piece) in pieces.iter().enumerate() {
            let mut above = self.decorated_by(self.leaves.runs[piece.run].node);
            let mut moved = false;
            let mut around = Vec::new();
            while let Some(element) = above.element {
                if limit == 0 { self.reached(LayoutLimit::PaintItems, element); break 'pieces; }
                limit -= 1;
                self.text_lines.count += 1;
                moved |= above.moved;
                around.push((element, moved));
                above = self.text_lines.elements[&element].above;
            }
            for (depth, &(element, moved)) in around.iter().rev().enumerate() { of.entry((depth, element)).or_default().push((at, moved)); }
        }
        let mut lines: Vec<Vec<TextLine>> = pieces.iter().map(|_| Vec::new()).collect();
        for ((_, element), own) in of { self.lines_of(element, &pieces, &own, &mut lines); }
        for (piece, lines) in pieces.iter().zip(lines) {
            if !lines.is_empty() { self.leaves.runs[piece.run].lines = Some(lines.into()); }
        }
    }

    /// The lines of one element for its pieces, in the order from the left side.
    fn lines_of(&self, element: usize, pieces: &[Piece], own: &[(usize, bool)], lines: &mut [Vec<TextLine>]) {
        let style = &self.styles[element];
        let Some(asked) = style.decoration.as_deref() else { return };
        // Raised or lowered text does not move a line that goes through all.
        let level = |moved: bool| !moved || own.iter().all(|piece| piece.1);
        let level: Vec<&Piece> = own.iter().filter(|piece| level(piece.1)).map(|piece| &pieces[piece.0]).collect();
        let all = |value: &dyn Fn(&Piece) -> f32| mean(level.iter().map(|piece| (value(piece), piece.range[1] - piece.range[0])));
        let length = |length: &Length| self.length(length.clone(), (style.font_size * self.zoom).round() as i32, style).unwrap_or(0);
        let thick = |auto: f32, font: f32| match &asked.thickness { Thickness::Auto => row(auto), Thickness::FromFont => row(font), Thickness::Length(own) => length(own) }.clamp(1, FAR);
        let auto = all(&|piece| piece.places.under[1]);
        let [lower, upper] = [level.iter().map(|piece| piece.row + piece.places.descent).max(), level.iter().map(|piece| piece.row - piece.places.ascent).min()].map(Option::unwrap_or_default);
        let down = style.writing.mode.typographic();
        // The sides are those of text that runs down and lies to the right.
        let changed = down && style.underlining.side == Some(Side::Right);
        let offset = style.underlining.offset.as_ref().map(length);
        let under = |thick: i32| {
            let away = offset.unwrap_or(0);
            match style.underlining.near {
                _ if changed => upper.saturating_sub(away).saturating_sub(thick),
                Near::Auto if !down => match offset {
                    Some(away) => row(all(&|piece| piece.row as f32)).saturating_add(away),
                    None => row(all(&|piece| piece.row as f32 + piece.places.under[0])),
                },
                Near::FromFont => row(all(&|piece| piece.row as f32 + piece.places.own[0])).saturating_add(away),
                _ => lower.saturating_add(away),
            }
        };
        let first = pieces[own[0].0].x;
        let color = asked.color.resolve(style.color | 0xff00_0000);
        // Only a line in the color of a link changes with it.
        let link = self.text_lines.elements[&element].link.filter(|_| asked.color.needs_current()).map(|node| self.lines.whole(node));
        for (kind, on) in [(Kind::Under, asked::UNDER), (Kind::Over, asked::OVER), (Kind::Through, asked::THROUGH), (Kind::Under, asked::SPELLING), (Kind::Under, asked::GRAMMAR)] {
            if asked.lines & on == 0 { continue; }
            let (mut pattern, mut color) = (asked.pattern, color);
            let mut wide = thick(auto, all(&|piece| if kind == Kind::Through { piece.places.through[1] } else { piece.places.own[1] }));
            // Words that the browser would mark look like this.
            if on == asked::SPELLING { (pattern, color, wide) = (Pattern::Wavy, 0xffd0_2b2b, row(auto).max(1)); }
            if on == asked::GRAMMAR { (pattern, color, wide) = (Pattern::Wavy, 0xff2b_7d2b, row(auto).max(1)); }
            if color >> 24 == 0 { continue; }
            // What a line has beyond a solid one goes away from the text.
            let drawn = match kind { Kind::Under if changed => Kind::Over, Kind::Over if changed => Kind::Under, kind => kind };
            let top = match kind {
                Kind::Under => under(wide),
                Kind::Over if changed => lower,
                Kind::Over => upper.saturating_sub(wide),
                Kind::Through => 0,
            };
            let middle = |piece: &Piece| piece.row as f32 + piece.places.through[0];
            let whole = all(&middle);
            for (at, &(index, moved)) in own.iter().enumerate() {
                let piece = &pieces[index];
                let run = &self.leaves.runs[piece.run];
                let top = match kind { Kind::Through => row((if moved { whole } else { middle(piece) }) - wide as f32 / 2.0), _ => top };
                let [mut from, mut to] = piece.range;
                // The line goes on between two texts of the element, over the
                // edges of what is in it. That part belongs to the later text,
                // because the backgrounds of both are below it.
                let touch = |left: usize, right: usize| right == left + 1 && !pieces[right].apart && pieces[left].range[1] == self.leaves.runs[pieces[left].run].length() && pieces[right].range[0] == 0;
                if let Some(next) = own.get(at + 1).map(|next| next.0).filter(|&next| touch(index, next)) {
                    let gap = pieces[next].x.saturating_sub(piece.x);
                    if gap < to || pieces[next].run < piece.run { to = gap; }
                }
                if let Some(last) = at.checked_sub(1).map(|at| own[at].0).filter(|&last| touch(last, index) && pieces[last].run < piece.run) {
                    from = pieces[last].x.saturating_add(pieces[last].range[1]).saturating_sub(piece.x).min(0);
                }
                if from >= to { continue; }
                lines[index].push(TextLine {
                    kind: drawn, from, to,
                    top: top.saturating_sub(piece.row).saturating_add(run.ascent()),
                    thick: wide, pattern, color,
                    link: run.link.filter(|&own| link.is_some() && self.leaves.link_node(own) == link),
                    ink: self.styles[run.node].underlining.ink,
                    phase: piece.x.saturating_sub(first),
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "layout_text_decoration_tests.rs"]
mod tests;
