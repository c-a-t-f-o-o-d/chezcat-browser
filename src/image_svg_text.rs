//! SVG text from the engine's own font outlines.
//! https://www.w3.org/TR/SVG2/text.html#TextLayoutAlgorithm
use super::text_path::Track;
use super::text_style::{Anchor, Baseline, Flow, Shift};
use super::*;
use crate::fonts::{Book, Face, Wait};
use std::ops::Range;

const MAX_CHARACTERS: usize = 16 * 1024;

pub(super) enum Piece {
    Path(Path),
    Letters(Vec<Letter>),
}

/// A letter with colors of its own.
pub(super) struct Letter {
    pub(super) bitmap: Arc<Bitmap>,
    /// From its pixels to the space of the text.
    pub(super) place: Matrix,
}

/// Painted outlines and pictures in order, plus the character cells of the whole element.
pub(super) struct Layout {
    pub(super) pieces: Vec<(Style, Piece)>,
    pub(super) cells: Path,
    /// The span of each cell, and the element and style of each span.
    pub(super) owners: Vec<usize>,
    pub(super) spans: Vec<(usize, Style)>,
}

pub(super) struct Span {
    /// The element that directly contains the characters.
    pub(super) element: usize,
    /// The characters inside the element, also in elements within it.
    pub(super) range: Range<usize>,
    pub(super) style: Style,
    /// Downward offset from the text position to the alphabetic baseline.
    offset: f64,
    /// The part of it that does not come from an alignment.
    pub(super) shift: f64,
    underline: bool,
    overline: bool,
    through: bool,
}

/// Positions run along the line and away from it until they are final.
pub(super) struct Character {
    pub(super) span: usize,
    pub(super) source: char,
    pub(super) face: Option<Arc<Face>>,
    pub(super) glyph: u16,
    /// The glyphs of a word with the rules of its font, from the left of this
    /// character and up from the line in em, and the width of them all. The
    /// other characters that they stand for have no picture.
    pub(super) shaped: Option<(Vec<(u16, f64, f64)>, f64)>,
    /// The size of these glyphs, as a part of the size of the text.
    pub(super) scale: f64,
    /// The word that it is a part of, if the font has rules for it.
    pub(super) word: usize,
    /// A formatting character, or one whose picture is part of another.
    pub(super) empty: bool,
    /// Not turned in vertical text.
    pub(super) upright: bool,
    /// The height of an upright glyph and its start above the baseline, in em,
    /// if the font has them, and what the rules of the font add to the height.
    pub(super) column: Option<[f64; 2]>,
    pub(super) down: f64,
    /// In a run from right to left.
    pub(super) right: bool,
    /// Drawn from right to left, for the direction of an old script.
    pub(super) mirrored: bool,
    /// Part of the character before it, and never placed on its own.
    pub(super) attached: bool,
    chunk: usize,
    /// Collapsible white space at the end of the text is removed.
    space: bool,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) advance: f64,
    /// Kerning after it, which the advance does not contain.
    pub(super) kern: f64,
    /// Its advance with kerning, before the length of the text is adjusted.
    pub(super) natural: f64,
    stretch: f64,
    pub(super) rotate: f64,
    /// Past the end of a path.
    pub(super) hidden: bool,
    /// Its font is on the way.
    wait: Option<Wait>,
    absolute: (Option<f64>, Option<f64>),
}

impl Character {
    /// The width of the glyph for a size of one user unit.
    pub(super) fn width(&self) -> f64 {
        if let Some((_, width)) = self.shaped { return width; }
        self.face.as_ref().map_or(0.6, |face| f64::from(face.font.advance(self.glyph, 1.)))
    }
}

/// Position attributes of one element over its addressable characters.
pub(super) struct Lists {
    pub(super) range: Range<usize>,
    pub(super) x: Vec<f64>,
    pub(super) y: Vec<f64>,
    dx: Vec<f64>,
    dy: Vec<f64>,
    rotate: Vec<f64>,
    length: Option<(f64, bool)>,
}

pub(super) type Outline = Vec<Vec<(f64, f64, bool)>>;
type Outlines = HashMap<(usize, u16), Arc<Outline>>;

fn fonts(page: Option<&Book>) -> Book {
    #[cfg(test)]
    if let Some(book) = super::text_tests::BOOK.with(|book| book.borrow().clone()) {
        return book;
    }
    page.cloned().unwrap_or_else(Book::system)
}

fn list(node: &Node, key: &str, reference: f64, style: &Style) -> ImageResult<Vec<f64>> {
    let mut out = Vec::new();
    for word in length::pieces(node.attr(key).unwrap_or(""), |c| c == ',' || c.is_ascii_whitespace()).filter(|word| !word.is_empty()) {
        if out.len() >= MAX_CHARACTERS {
            break;
        }
        match presentation::length(word, reference, style.units())? {
            Some(value) => out.push(value),
            // An invalid list is treated as if it were not specified.
            None => return Ok(Vec::new()),
        }
    }
    Ok(out)
}

/// Font values for a size of one user unit. Sizes scale linearly.
fn ascent_descent(face: Option<&Arc<Face>>) -> (f64, f64) {
    face.map_or((0.8, 0.2), |face| {
        let metrics = face.font.metrics(1.);
        (f64::from(metrics.ascent), f64::from(metrics.descent))
    })
}

impl Renderer<'_> {
    /// Pictures of letters only count for painting. All other uses take outlines.
    pub(super) fn text(&mut self, index: usize, style: &Style, matrix: Matrix, painted: bool) -> ImageResult<Layout> {
        match self.layout(index, style, matrix, painted) {
            // One label must not hide the drawing around it in a page.
            Err(error) if self.geometry.is_some() && error.ends_with("not implemented.") => {
                Ok(Layout { pieces: Vec::new(), cells: Vec::new(), owners: Vec::new(), spans: Vec::new() })
            }
            layout => layout,
        }
    }

    fn layout(&mut self, index: usize, style: &Style, matrix: Matrix, painted: bool) -> ImageResult<Layout> {
        // Glyph outlines have their own bounds. They use the shared work
        // allowance but not the author path segment count.
        let segments = self.work.segments;
        let layout = self.lay_out(index, style, matrix)?.outline(matrix, painted, &mut self.work, segments)?;
        self.work.segments = segments;
        Ok(layout)
    }

    /// Place the characters of a text element.
    pub(super) fn lay_out(&mut self, index: usize, style: &Style, matrix: Matrix) -> ImageResult<Build> {
        let book = fonts(self.fonts.as_deref());
        // Text on a path is horizontal text.
        let tracked = self.nodes[index].children.iter().any(|&child| self.nodes[child].name == "textPath");
        let mut build = Build {
            book, flow: if tracked { Flow::Horizontal } else { style.text.flow }, controls: Vec::new(), visual: Vec::new(),
            spans: Vec::new(), characters: Vec::new(), lists: Vec::new(), tracks: Vec::new(), outlines: HashMap::new(),
        };
        self.collect(&mut build, index, style, matrix, (0., [false; 3]))?;
        while build.characters.last().is_some_and(|last| last.space && !build.spans[last.span].style.text.preserve) {
            build.characters.pop();
        }
        build.ask();
        for lists in &mut build.lists {
            lists.range.end = lists.range.end.min(build.characters.len());
            lists.range.start = lists.range.start.min(lists.range.end);
        }
        for track in &mut build.tracks {
            track.range.end = track.range.end.min(build.characters.len());
            track.range.start = track.range.start.min(track.range.end);
        }
        for span in &mut build.spans {
            span.range.end = span.range.end.min(build.characters.len());
            span.range.start = span.range.start.min(span.range.end);
        }
        self.work.tick(build.characters.len().saturating_mul(4 + build.lists.len()))?;
        build.arrange(&style.text);
        build.position();
        Ok(build)
    }

    /// Append an element's characters. `inherited` carries the accumulated
    /// baseline offset and decorations of the enclosing text elements.
    fn collect(&mut self, build: &mut Build, index: usize, style: &Style, matrix: Matrix, inherited: (f64, [bool; 3])) -> ImageResult<()> {
        self.work.tick(1)?;
        let text = &style.text;
        let size = style.font_size;
        let face = build.book.find(&text.families, &text.wanted, None).map(|face| face.varied(text.settings.as_ref()));
        let (ascent, descent) = ascent_descent(face.as_ref());
        let raise = match text.shift {
            Shift::None => 0.,
            Shift::Sub => -0.2 * size,
            Shift::Super => 0.33 * size,
            Shift::Length(length) => length,
        };
        let shift = inherited.0 - raise;
        let align = match text.alignment.unwrap_or(text.dominant) {
            Baseline::Auto if build.flow == Flow::Vertical => (ascent - descent) / 2.,
            Baseline::Auto | Baseline::Alphabetic => 0.,
            Baseline::Middle => build.x_height(face.as_ref()) / 2.,
            Baseline::Central => (ascent - descent) / 2.,
            Baseline::Hanging => ascent * 0.8,
            Baseline::Mathematical => ascent / 2.,
            Baseline::Before => ascent,
            Baseline::After => -descent,
        };
        let [underline, overline, through] = inherited.1;
        let lines = [underline || text.underline, overline || text.overline, through || text.through];
        let span = build.spans.len();
        let start = build.characters.len();
        build.spans.push(Span { element: index, range: start..start, style: style.clone(), offset: shift + align * size, shift, underline: lines[0], overline: lines[1], through: lines[2] });
        let segments = self.work.segments;
        let node = &self.nodes[index];
        let node_name = node.name.clone();
        let lists = if matches!(node_name.as_str(), "text" | "tspan") {
            let (width, height) = self.viewport;
            let rotate = node.attr("rotate").unwrap_or("").split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|word| !word.is_empty()).take(MAX_CHARACTERS)
                .map(presentation::number).collect::<ImageResult<Option<Vec<f64>>>>()?.unwrap_or_default();
            let length = match node.attr("textLength") {
                Some(value) => presentation::size(value, width, style.units())?,
                None => None,
            };
            let start = build.characters.len();
            Some(Lists {
                range: start..start,
                x: list(node, "x", width, style)?,
                y: list(node, "y", height, style)?,
                dx: list(node, "dx", width, style)?,
                dy: list(node, "dy", height, style)?,
                rotate,
                length: length.map(|length| (length, node.attr("lengthAdjust") == Some("spacingAndGlyphs"))),
            })
        } else {
            None
        };
        let (open, close) = text_flow::controls(style.text.order, style.text.rtl);
        build.control(open);
        let slot = lists.map(|lists| {
            build.lists.push(lists);
            build.lists.len() - 1
        });
        for child in self.nodes[index].children.clone() {
            match self.nodes[child].name.as_str() {
                "#text" => {
                    self.work.tick(self.nodes[child].text.len())?;
                    build.characters(&self.nodes[child].text, span, face.as_ref())?;
                }
                "tspan" | "a" => {
                    let style = self.style(child, style)?;
                    if style.display {
                        self.collect(build, child, &style, matrix, (shift, lines))?;
                    }
                }
                "textPath" => {
                    let style = self.style(child, style)?;
                    // Only a direct child of the text element starts a path.
                    if !style.display || node_name != "text" {
                        continue;
                    }
                    let Some(mut track) = self.track(child, &style, matrix)? else { continue };
                    self.work.segments = segments;
                    let start = build.characters.len();
                    self.collect(build, child, &style, matrix, (shift, lines))?;
                    track.range = start..build.characters.len();
                    build.tracks.push(track);
                }
                _ => {}
            }
        }
        build.control(close);
        build.spans[span].range.end = build.characters.len();
        if let Some(slot) = slot {
            build.lists[slot].range.end = build.characters.len();
        }
        Ok(())
    }
}

pub(super) struct Build {
    pub(super) book: Book,
    pub(super) flow: Flow,
    /// Formatting characters of elements, with the character after them.
    pub(super) controls: Vec<(usize, char)>,
    /// The characters in the order of the line.
    pub(super) visual: Vec<usize>,
    pub(super) spans: Vec<Span>,
    pub(super) characters: Vec<Character>,
    pub(super) lists: Vec<Lists>,
    tracks: Vec<Track>,
    outlines: Outlines,
}

impl Build {
    /// Ask for fonts that are not here yet. Only text with a place needs them.
    fn ask(&mut self) {
        for run in self.characters.chunk_by_mut(|a, b| a.span == b.span) {
            let text = &self.spans[run[0].span].style.text;
            let shown: String = run.iter().map(|character| if character.space { ' ' } else { character.source }).collect();
            let waits = self.book.want(&text.families, &text.wanted, &shown);
            if waits.is_empty() { continue; }
            for (character, shown) in run.iter_mut().zip(shown.chars()) { character.wait = waits.get(&shown).cloned(); }
        }
    }

    fn control(&mut self, characters: &[char]) {
        self.controls.extend(characters.iter().map(|control| (self.characters.len(), *control)));
    }

    fn outline_of(&mut self, face: &Arc<Face>, glyph: u16) -> Arc<Outline> {
        let font = &face.font;
        self.outlines.entry((Arc::as_ptr(font) as usize, glyph)).or_insert_with(|| {
            // A damaged glyph leaves its advance and the other text in place.
            Arc::new(font.contours(glyph).unwrap_or_default())
        }).clone()
    }

    fn x_height(&mut self, face: Option<&Arc<Face>>) -> f64 {
        let Some(face) = face.filter(|face| face.font.glyph_index('x') != 0) else {
            return 0.5;
        };
        let outline = self.outline_of(face, face.font.glyph_index('x'));
        let top = outline.iter().flatten().map(|point| point.1).fold(0., f64::max);
        if top > 0. { top } else { 0.5 }
    }

    fn characters(&mut self, content: &str, span: usize, first: Option<&Arc<Face>>) -> ImageResult<()> {
        let style = &self.spans[span].style;
        let text = style.text.clone();
        let mut rest = content.chars();
        while let Some(source) = rest.next() {
            let space = matches!(source, ' ' | '\t' | '\n' | '\r');
            if space && !text.preserve {
                // Collapse runs, including across elements and at the start.
                let last = self.characters.last();
                if last.is_none_or(|last| last.space && !self.spans[last.span].style.text.preserve) {
                    continue;
                }
            }
            let character = if space { ' ' } else { source };
            if self.characters.len() >= MAX_CHARACTERS {
                return Err("SVG text character limit reached (16384).".into());
            }
            let face = first.filter(|face| face.supports(character)).cloned()
                .or_else(|| self.book.find(&text.families, &text.wanted, Some(character)).map(|face| face.varied(text.settings.as_ref())))
                .or_else(|| first.cloned());
            let glyph = face.as_ref().map_or(0, |face| face.font.glyph_before(character, rest.clone().next()));
            self.characters.push(Character {
                span, source: character, face, glyph, shaped: None, scale: 1., word: 0, empty: false, upright: false, right: false, mirrored: false, attached: false, chunk: 0, space,
                x: 0., y: 0., advance: 0., kern: 0., natural: 0., column: None, down: 0., stretch: 1., rotate: 0., hidden: false, wait: None, absolute: (None, None),
            });
        }
        Ok(())
    }

    fn position(&mut self) {
        let Self { spans, characters, lists, tracks, visual, flow, .. } = self;
        // Natural advances with kerning inside one face and size.
        for character in characters.iter_mut() { character.natural = character.advance; }
        let mut pen = 0.;
        let mut before: Option<usize> = None;
        for &at in visual.iter() {
            if characters[at].attached && characters[at].right { continue; }
            if let Some(last) = before {
                let (before, now) = (&characters[last], &characters[at]);
                let size = spans[now.span].style.font_size;
                let mut kern = 0.;
                if let (Some(a), Some(b)) = (&before.face, &now.face) {
                    if Arc::ptr_eq(a, b) && size == spans[before.span].style.font_size && !(before.upright || now.upright) && (now.word == 0 || now.word != before.word)
                        && a.shaper.kerns(crate::font_shaping::Choice::of(spans[now.span].style.text.settings.as_deref())) {
                        kern = f64::from(b.font.kerning(before.glyph, now.glyph, 1.)) * size;
                    }
                }
                pen += kern;
                characters[last].kern = kern;
                characters[last].natural += kern;
            }
            characters[at].x = pen;
            pen += characters[at].advance;
            before = Some(at);
        }
        // Marks stand over the middle of their letter from right to left.
        let mut letters = Vec::with_capacity(characters.len());
        let mut letter = 0;
        for at in 0..characters.len() {
            if !characters[at].attached { letter = at; }
            letters.push(letter);
            if at == letter || !characters[at].right { continue; }
            let size = spans[characters[at].span].style.font_size;
            let ink = characters[at].face.as_ref().and_then(|face| face.font.bounds(characters[at].glyph)).map_or(0., |ink| (ink[0] + ink[2]) / 2.);
            let base = &characters[letter];
            characters[at].x = base.x + base.width() * spans[base.span].style.font_size / 2. - ink * size;
        }
        // Ancestors come first, so a descendant's own value replaces theirs.
        let mut relative = vec![(0., 0.); characters.len()];
        if let Some(first) = characters.first_mut() {
            first.absolute = (Some(0.), Some(0.));
        }
        for list in lists.iter() {
            for (offset, at) in list.range.clone().enumerate() {
                let character = &mut characters[at];
                // Along the line and away from it.
                let ((x, y), (dx, dy), sign) = match flow {
                    Flow::Horizontal => ((&list.x, &list.y), (&list.dx, &list.dy), 1.),
                    Flow::SidewaysLeft => ((&list.y, &list.x), (&list.dy, &list.dx), -1.),
                    _ => ((&list.y, &list.x), (&list.dy, &list.dx), 1.),
                };
                if let Some(x) = x.get(offset).filter(|_| !character.attached) { character.absolute.0 = Some(*x * sign); }
                if let Some(y) = y.get(offset).filter(|_| !character.attached) { character.absolute.1 = Some(*y); }
                if let Some(dx) = dx.get(offset) { relative[at].0 = *dx * sign; }
                if let Some(dy) = dy.get(offset) { relative[at].1 = *dy; }
                if let Some(angle) = list.rotate.get(offset).or(list.rotate.last()) { character.rotate = *angle; }
            }
        }
        for at in 1..characters.len() {
            if characters[at].attached { characters[at].rotate = characters[at - 1].rotate; }
        }
        for track in tracks.iter().filter(|track| !track.range.is_empty()) {
            // Text on a path starts its own chunk, and so does text after it.
            characters[track.range.start].absolute = (Some(0.), Some(0.));
            if let Some(after) = characters.get_mut(track.range.end) {
                let end = track.end();
                after.absolute = (after.absolute.0.or(Some(end.0)), after.absolute.1.or(Some(end.1)));
            }
        }
        let mut shift = (0., 0.);
        for (character, &(dx, dy)) in characters.iter_mut().zip(&relative) {
            shift = (shift.0 + dx, shift.1 + dy);
            character.x += shift.0;
            character.y += shift.1;
        }
        // Inner lengths resolve first and then move as one unit.
        let mut resolved: Vec<Range<usize>> = Vec::new();
        let mut rank = vec![0; characters.len()];
        for (place, &at) in visual.iter().enumerate() { rank[at] = place; }
        for list in lists.iter().rev() {
            let Some((target, glyphs)) = list.length.filter(|_| !list.range.is_empty()) else { continue };
            let range = list.range.clone();
            let left = characters[range.clone()].iter().map(|c| c.x.min(c.x + c.advance)).fold(f64::INFINITY, f64::min);
            let right = characters[range.clone()].iter().map(|c| c.x.max(c.x + c.advance)).fold(f64::NEG_INFINITY, f64::max);
            let delta = target - (right - left);
            if glyphs {
                if right <= left { continue; }
                let factor = target / (right - left);
                for character in &mut characters[range.clone()] {
                    character.x = left + (character.x - left) * factor;
                    character.advance *= factor;
                    character.kern *= factor;
                    character.stretch *= factor;
                }
            } else {
                let unit = |at: usize| {
                    let letter = letters[at].max(range.start);
                    resolved.iter().find(|inner| inner.contains(&letter)).map_or(letter, |inner| inner.start)
                };
                let line: Vec<(usize, usize)> = visual.iter().filter(|at| range.contains(at)).map(|&at| (at, unit(at))).collect();
                let units = line.chunk_by(|a, b| a.1 == b.1).count();
                let step = if units > 1 { delta / (units - 1) as f64 } else { 0. };
                for (unit, group) in line.chunk_by(|a, b| a.1 == b.1).enumerate() {
                    for &(at, _) in group { characters[at].x += step * unit as f64; }
                }
            }
            let last = range.clone().map(|at| rank[at]).max().unwrap_or(0);
            for at in (0..characters.len()).filter(|&at| rank[at] > last && !range.contains(&at)) {
                characters[at].x += delta;
            }
            resolved.retain(|inner| inner.start < range.start || inner.end > range.end);
            resolved.push(range);
        }
        // A character's own offset adds to its absolute position. Charts rely
        // on this for y with dy, and the literal algorithm would cancel it.
        let mut shift = (0., 0.);
        for (character, (dx, dy)) in characters.iter_mut().zip(relative) {
            if let Some(x) = character.absolute.0 { shift.0 = x + dx - character.x; }
            if let Some(y) = character.absolute.1 { shift.1 = y + dy - character.y; }
            character.x += shift.0;
            character.y += shift.1;
        }
        // Each absolute position starts a chunk that is anchored on its own.
        let (mut start, mut number) = (0, 0);
        while start < characters.len() {
            let end = (start + 1..characters.len()).find(|&at| characters[at].absolute != (None, None)).unwrap_or(characters.len());
            let chunk = &mut characters[start..end];
            // A mark over its letter has no part in the width of the line.
            let over = |c: &Character| c.attached && c.right;
            let bare = chunk.iter().all(over);
            let line = || chunk.iter().filter(|c| bare || !over(c));
            let left = line().map(|c| c.x.min(c.x + c.advance)).fold(f64::INFINITY, f64::min);
            let right = line().map(|c| c.x.max(c.x + c.advance)).fold(f64::NEG_INFINITY, f64::max);
            let origin = chunk[0].x;
            let text = &spans[chunk[0].span].style.text;
            // The start is the right edge in a right-to-left context.
            let shift = match text.anchor {
                Anchor::Middle => origin - (left + right) / 2.,
                Anchor::Start if !text.rtl => origin - left,
                Anchor::End if text.rtl => origin - left,
                _ => origin - right,
            };
            number += 1;
            for character in chunk {
                character.x += shift;
                character.chunk = number;
            }
            start = end;
        }
        for track in tracks.iter() {
            track.follow(spans, characters);
        }
        for character in characters.iter_mut().filter(|_| *flow != Flow::Horizontal) {
            let along = if *flow == Flow::SidewaysLeft { -character.x } else { character.x };
            (character.x, character.y) = (character.y, along);
        }
    }

    /// The corners of the cell of a character with a width.
    pub(super) fn cell(&self, character: &Character, turn: f64, width: f64) -> [Point; 4] {
        let span = &self.spans[character.span];
        let (sin, cos) = (character.rotate + turn).to_radians().sin_cos();
        let (ascent, descent) = ascent_descent(character.face.as_ref());
        let [top, bottom] = [-ascent, descent].map(|y| y * span.style.font_size + span.offset);
        [(0., top), (width, top), (width, bottom), (0., bottom)].map(|(x, y)| (character.x + x * cos - y * sin, character.y + x * sin + y * cos))
    }

    fn outline(&mut self, matrix: Matrix, painted: bool, work: &mut Work<'_>, segments: usize) -> ImageResult<Layout> {
        let characters = std::mem::take(&mut self.characters);
        let spans = self.spans.iter().map(|span| (span.element, span.style.clone())).collect();
        let mut layout = Layout { pieces: Vec::new(), cells: Vec::new(), owners: Vec::new(), spans };
        let turn = self.turn();
        let line: Vec<usize> = self.visual.iter().copied().filter(|&at| !(characters[at].attached && characters[at].right)).collect();
        // Decorations join neighbors so that a line has no seams.
        let level = |character: &Character| if turn == 0. { character.y } else { character.x };
        let ends: HashMap<usize, usize> = line.chunk_by(|&a, &b| {
            let (a, b) = (&characters[a], &characters[b]);
            a.span == b.span && a.chunk == b.chunk && !a.hidden && !b.hidden && a.rotate == 0. && b.rotate == 0. && level(a) == level(b)
        }).map(|run| (run[0], run[run.len() - 1])).collect();
        let mut start = 0;
        while start < characters.len() {
            let span = characters[start].span;
            let end = start + characters[start..].iter().take_while(|c| c.span == span).count();
            let (style, offset) = (self.spans[span].style.clone(), self.spans[span].offset);
            let size = style.font_size;
            let mut path: Path = Vec::new();
            let mut letters = Vec::new();
            let color = style.letter_color().filter(|_| painted);
            let (mut below, mut above) = (Vec::new(), Vec::new());
            for (at, character) in characters.iter().enumerate().take(end).skip(start) {
                work.tick(16)?;
                work.segments = segments;
                if character.hidden {
                    continue;
                }
                let (sin, cos) = (character.rotate + turn).to_radians().sin_cos();
                let place = |x: f64, y: f64| {
                    let y = y + offset;
                    (character.x + x * cos - y * sin, character.y + x * sin + y * cos)
                };
                let (ascent, descent) = ascent_descent(character.face.as_ref());
                let mut rectangle = |top: f64, bottom: f64, right: f64, target: &mut Path, work: &mut Work<'_>| {
                    polygon(vec![place(0., top), place(right, top), place(right, bottom), place(0., bottom)], target, work)
                };
                polygon(self.cell(character, turn, character.advance).to_vec(), &mut layout.cells, work)?;
                layout.owners.push(span);
                if !style.visible {
                    continue;
                }
                if let Some(last) = ends.get(&at) {
                    let last = &characters[*last];
                    let along = if turn == 0. { last.x - character.x } else { (last.y - character.y).abs() };
                    let right = if character.rotate == 0. { along + last.advance } else { character.advance };
                    let thick = size * 0.07;
                    let lines = &self.spans[span];
                    if lines.underline { rectangle(size * 0.1, size * 0.1 + thick, right, &mut below, work)?; }
                    if lines.overline { rectangle(-ascent * size, thick - ascent * size, right, &mut below, work)?; }
                    if lines.through { rectangle(-size * 0.3 - thick / 2., thick / 2. - size * 0.3, right, &mut above, work)?; }
                }
                // Text that waits for its font keeps its place unseen.
                if let Some(wait) = character.wait.as_ref().filter(|wait| wait.hides()) {
                    self.book.page_fonts.leave_out(wait);
                    continue;
                }
                let Some(face) = &character.face else { continue };
                let slant = f64::from(face.shear(&style.text.wanted));
                let bold = face.embolden(&style.text.wanted);
                let single = [(character.glyph, 0., 0.)];
                let glyphs = character.shaped.as_ref().map_or(&single[..], |shaped| &shaped.0);
                // An upright glyph stands in the middle of the line, below its position.
                let (sine, cosine) = character.rotate.to_radians().sin_cos();
                let start = character.column.map_or_else(|| ascent / (ascent + descent).max(0.01), |column| column[1]);
                let (middle, top) = (character.width() * size / 2. + self.spans[span].shift, size * start);
                let stand = |x: f64, y: f64| {
                    let (x, y) = (x - middle, (y + top) * character.stretch);
                    (character.x + x * cosine - y * sine, character.y + x * sine + y * cosine)
                };
                for &(glyph, left, up) in glyphs {
                    let outline = self.outline_of(face, glyph);
                    // Signs of old scripts turn around within their width.
                    let wide = f64::from(face.font.advance(glyph, 1.));
                    let turned = |x: f64| if character.mirrored { wide - x } else { x } * character.scale;
                    // A point of the glyph, in font sizes to the right and down.
                    let spot = |x: f64, y: f64| {
                        let (x, y) = ((left + turned(x)) * size, (y * character.scale - up) * size);
                        if character.upright { stand(x, y) } else { place(x * character.stretch, y) }
                    };
                    if let Some(color) = color {
                        let (from, along, down) = (spot(0., 0.), spot(1., 0.), spot(0., 1.));
                        let to = Matrix([along.0 - from.0, along.1 - from.1, down.0 - from.0, down.1 - from.1, from.0, from.1]);
                        if let Some(letter) = Letter::of(face, glyph, &outline, color, to, matrix, work)? {
                            letters.push(letter);
                            continue;
                        }
                    }
                    for shift in [0., size / 32.].into_iter().take(if bold { 2 } else { 1 }) {
                        for contour in outline.iter() {
                            let point = |(x, y, on): (f64, f64, bool)| {
                                let y = y * character.scale;
                                let (x, y) = ((left + turned(x) + y * slant) * size + shift, -(up + y) * size);
                                (if character.upright { stand(x, y) } else { place(x * character.stretch, y) }, on)
                            };
                            glyph_contour(&mut contour.iter().map(|p| point(*p)).collect::<Vec<_>>(), matrix, &mut path, work)?;
                        }
                    }
                }
            }
            let mut add = |piece: Piece| layout.pieces.push((style.clone(), piece));
            for path in [below, path] { if !path.is_empty() { add(Piece::Path(path)); } }
            if !letters.is_empty() { add(Piece::Letters(letters)); }
            if !above.is_empty() { add(Piece::Path(above)); }
            start = end;
        }
        Ok(layout)
    }
}

/// Convert TrueType on-curve and off-curve points to a flattened contour.
fn glyph_contour(points: &mut [(Point, bool)], matrix: Matrix, path: &mut Path, work: &mut Work<'_>) -> ImageResult<()> {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return Ok(());
    };
    let start = match (first.1, last.1) {
        (true, _) => first.0,
        (false, true) => last.0,
        (false, false) => mid(last.0, first.0),
    };
    let mut contour = Contour { points: Vec::new(), closed: true };
    add(&mut contour, start, work)?;
    let mut current = start;
    let mut control: Option<Point> = None;
    let quadratic = |contour: &mut Contour, from: Point, control: Point, to: Point, work: &mut Work<'_>| {
        let toward = |end: Point| (end.0 + (control.0 - end.0) * 2. / 3., end.1 + (control.1 - end.1) * 2. / 3.);
        cubic(contour, [from, toward(from), toward(to), to], matrix, work)
    };
    for &(point, on) in points.iter() {
        if on {
            match control.take() {
                Some(off) => quadratic(&mut contour, current, off, point, work)?,
                None if point != current => add(&mut contour, point, work)?,
                None => {}
            }
            current = point;
        } else if let Some(off) = control.replace(point) {
            let implied = mid(off, point);
            quadratic(&mut contour, current, off, implied, work)?;
            current = implied;
        }
    }
    if let Some(off) = control {
        quadratic(&mut contour, current, off, start, work)?;
    }
    if contour.points.len() > 2 {
        path.push(contour);
    }
    Ok(())
}
