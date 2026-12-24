//! Horizontal left-to-right SVG text from the engine's own font outlines.
//! https://www.w3.org/TR/SVG2/text.html#TextLayoutAlgorithm
use super::text_path::Track;
use super::text_style::{Anchor, Baseline, Shift};
use super::*;
use crate::fonts::{Book, Face};
use std::ops::Range;

const MAX_CHARACTERS: usize = 16 * 1024;

/// Painted outlines in order, plus the character cells of the whole element.
pub(super) struct Layout {
    pub(super) pieces: Vec<(Style, Path)>,
    pub(super) cells: Path,
    /// The span of each cell, and the element and style of each span.
    pub(super) owners: Vec<usize>,
    pub(super) spans: Vec<(usize, Style)>,
}

pub(super) struct Span {
    /// The element that directly contains the characters.
    element: usize,
    pub(super) style: Style,
    /// Downward offset from the text position to the alphabetic baseline.
    offset: f64,
    underline: bool,
    overline: bool,
    through: bool,
}

pub(super) struct Character {
    pub(super) span: usize,
    face: Option<Arc<Face>>,
    glyph: u16,
    /// Collapsible white space at the end of the text is removed.
    space: bool,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) advance: f64,
    stretch: f64,
    pub(super) rotate: f64,
    /// Past the end of a path.
    pub(super) hidden: bool,
    absolute: (Option<f64>, Option<f64>),
}

/// Position attributes of one element over its addressable characters.
struct Lists {
    range: Range<usize>,
    x: Vec<f64>,
    y: Vec<f64>,
    dx: Vec<f64>,
    dy: Vec<f64>,
    rotate: Vec<f64>,
    length: Option<(f64, bool)>,
}

type Outline = Vec<Vec<(f64, f64, bool)>>;
type Outlines = HashMap<(usize, u16), Arc<Outline>>;

fn fonts() -> Book {
    #[cfg(test)]
    if let Some(book) = super::text_tests::BOOK.with(|book| book.borrow().clone()) {
        return book;
    }
    Book::system()
}

fn right_to_left(character: char) -> bool {
    matches!(character as u32,
        0x0590..=0x08ff | 0x200f | 0x202b | 0x202e | 0x2067 | 0xfb1d..=0xfdff | 0xfe70..=0xfeff
        | 0x10800..=0x10fff | 0x1e800..=0x1efff)
}

fn list(node: &Node, key: &str, reference: f64, style: &Style) -> ImageResult<Vec<f64>> {
    let mut out = Vec::new();
    for word in node.attr(key).unwrap_or("").split(|c: char| c == ',' || c.is_ascii_whitespace()).filter(|word| !word.is_empty()) {
        if out.len() >= MAX_CHARACTERS {
            break;
        }
        match presentation::length(word, reference, (style.font_size, style.root_font_size))? {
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
    pub(super) fn text(&mut self, index: usize, style: &Style, matrix: Matrix) -> ImageResult<Layout> {
        match self.layout(index, style, matrix) {
            // One label must not hide the drawing around it in a page.
            Err(error) if self.geometry.is_some() && error.ends_with("not implemented.") => {
                Ok(Layout { pieces: Vec::new(), cells: Vec::new(), owners: Vec::new(), spans: Vec::new() })
            }
            layout => layout,
        }
    }

    fn layout(&mut self, index: usize, style: &Style, matrix: Matrix) -> ImageResult<Layout> {
        let book = fonts();
        // Glyph outlines have their own bounds. They use the shared work
        // allowance but not the author path segment count.
        let segments = self.work.segments;
        let mut build = Build { book, spans: Vec::new(), characters: Vec::new(), lists: Vec::new(), tracks: Vec::new(), outlines: HashMap::new() };
        self.collect(&mut build, index, style, matrix, (0., [false; 3]))?;
        while build.characters.last().is_some_and(|last| last.space && !build.spans[last.span].style.text.preserve) {
            build.characters.pop();
        }
        for lists in &mut build.lists {
            lists.range.end = lists.range.end.min(build.characters.len());
            lists.range.start = lists.range.start.min(lists.range.end);
        }
        for track in &mut build.tracks {
            track.range.end = track.range.end.min(build.characters.len());
            track.range.start = track.range.start.min(track.range.end);
        }
        self.work.tick(build.characters.len().saturating_mul(4 + build.lists.len()))?;
        build.position();
        let layout = build.outline(matrix, &mut self.work, segments)?;
        self.work.segments = segments;
        Ok(layout)
    }

    /// Append an element's characters. `inherited` carries the accumulated
    /// baseline offset and decorations of the enclosing text elements.
    fn collect(&mut self, build: &mut Build, index: usize, style: &Style, matrix: Matrix, inherited: (f64, [bool; 3])) -> ImageResult<()> {
        self.work.tick(1)?;
        let text = &style.text;
        if text.vertical {
            return Err("SVG vertical writing mode is not implemented.".into());
        }
        let size = style.font_size;
        let face = build.book.select(&text.families, text.weight, text.italic);
        let (ascent, descent) = ascent_descent(face.as_ref());
        let raise = match text.shift {
            Shift::None => 0.,
            Shift::Sub => -0.2 * size,
            Shift::Super => 0.33 * size,
            Shift::Length(length) => length,
        };
        let shift = inherited.0 - raise;
        let align = match text.alignment.unwrap_or(text.dominant) {
            Baseline::Alphabetic => 0.,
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
        build.spans.push(Span { element: index, style: style.clone(), offset: shift + align * size, underline: lines[0], overline: lines[1], through: lines[2] });
        let segments = self.work.segments;
        let node = &self.nodes[index];
        let node_name = node.name.clone();
        let lists = if matches!(node_name.as_str(), "text" | "tspan") {
            let (width, height) = self.viewport;
            let rotate = node.attr("rotate").unwrap_or("").split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|word| !word.is_empty()).take(MAX_CHARACTERS)
                .map(presentation::number).collect::<ImageResult<Option<Vec<f64>>>>()?.unwrap_or_default();
            let length = match node.attr("textLength") {
                Some(value) => presentation::length(value, width, (size, style.root_font_size))?.filter(|length| *length >= 0.),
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
        if let Some(slot) = slot {
            build.lists[slot].range.end = build.characters.len();
        }
        Ok(())
    }
}

struct Build {
    book: Book,
    spans: Vec<Span>,
    characters: Vec<Character>,
    lists: Vec<Lists>,
    tracks: Vec<Track>,
    outlines: Outlines,
}

impl Build {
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
        let (text, size) = (style.text.clone(), style.font_size);
        for source in content.chars() {
            let space = matches!(source, ' ' | '\t' | '\n' | '\r');
            if space && !text.preserve {
                // Collapse runs, including across elements and at the start.
                let last = self.characters.last();
                if last.is_none_or(|last| last.space && !self.spans[last.span].style.text.preserve) {
                    continue;
                }
            }
            let character = if space { ' ' } else { source };
            if right_to_left(character) {
                return Err("SVG right-to-left text is not implemented.".into());
            }
            if self.characters.len() >= MAX_CHARACTERS {
                return Err("SVG text character limit reached (16384).".into());
            }
            let face = first.filter(|face| face.supports(character)).cloned()
                .or_else(|| self.book.resolve(&text.families, text.weight, text.italic, character))
                .or_else(|| first.cloned());
            let glyph = face.as_ref().map_or(0, |face| face.font.glyph_index(character));
            let mut advance = face.as_ref().map_or(0.6, |face| f64::from(face.font.advance(glyph, 1.))) * size + text.letter;
            if matches!(character, ' ' | '\u{a0}') {
                advance += text.word;
            }
            self.characters.push(Character {
                span, face, glyph, space, x: 0., y: 0., advance, stretch: 1., rotate: 0., hidden: false, absolute: (None, None),
            });
        }
        Ok(())
    }

    fn position(&mut self) {
        let Self { spans, characters, lists, tracks, .. } = self;
        // Natural advances with kerning inside one face and size.
        let mut pen = 0.;
        for at in 0..characters.len() {
            if let Some((before, now)) = at.checked_sub(1).map(|before| (&characters[before], &characters[at])) {
                let size = spans[now.span].style.font_size;
                if let (Some(a), Some(b)) = (&before.face, &now.face) {
                    if Arc::ptr_eq(a, b) && size == spans[before.span].style.font_size {
                        pen += f64::from(b.font.kerning(before.glyph, now.glyph, 1.)) * size;
                    }
                }
            }
            characters[at].x = pen;
            pen += characters[at].advance;
        }
        // Ancestors come first, so a descendant's own value replaces theirs.
        let mut relative = vec![(0., 0.); characters.len()];
        if let Some(first) = characters.first_mut() {
            first.absolute = (Some(0.), Some(0.));
        }
        for list in lists.iter() {
            for (offset, at) in list.range.clone().enumerate() {
                let character = &mut characters[at];
                if let Some(x) = list.x.get(offset) { character.absolute.0 = Some(*x); }
                if let Some(y) = list.y.get(offset) { character.absolute.1 = Some(*y); }
                if let Some(dx) = list.dx.get(offset) { relative[at].0 = *dx; }
                if let Some(dy) = list.dy.get(offset) { relative[at].1 = *dy; }
                if let Some(angle) = list.rotate.get(offset).or(list.rotate.last()) { character.rotate = *angle; }
            }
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
                    character.stretch *= factor;
                }
            } else {
                let unit = |at: usize| resolved.iter().find(|inner| inner.contains(&at)).map_or(at, |inner| inner.start);
                let units = range.clone().filter(|&at| unit(at) == at).count();
                let step = if units > 1 { delta / (units - 1) as f64 } else { 0. };
                let mut moved = -step;
                for at in range.clone() {
                    if unit(at) == at { moved += step; }
                    characters[at].x += moved;
                }
            }
            for character in &mut characters[range.end..] {
                character.x += delta;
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
        let mut start = 0;
        while start < characters.len() {
            let end = (start + 1..characters.len()).find(|&at| characters[at].absolute != (None, None)).unwrap_or(characters.len());
            let chunk = &mut characters[start..end];
            let left = chunk.iter().map(|c| c.x.min(c.x + c.advance)).fold(f64::INFINITY, f64::min);
            let right = chunk.iter().map(|c| c.x.max(c.x + c.advance)).fold(f64::NEG_INFINITY, f64::max);
            let origin = chunk[0].x;
            let text = &spans[chunk[0].span].style.text;
            // The start is the right edge in a right-to-left context.
            let shift = match text.anchor {
                Anchor::Middle => origin - (left + right) / 2.,
                Anchor::Start if !text.rtl => origin - left,
                Anchor::End if text.rtl => origin - left,
                _ => origin - right,
            };
            for character in chunk {
                character.x += shift;
            }
            start = end;
        }
        for track in tracks.iter() {
            track.follow(spans, characters);
        }
    }

    fn outline(&mut self, matrix: Matrix, work: &mut Work<'_>, segments: usize) -> ImageResult<Layout> {
        let characters = std::mem::take(&mut self.characters);
        let spans = self.spans.iter().map(|span| (span.element, span.style.clone())).collect();
        let mut layout = Layout { pieces: Vec::new(), cells: Vec::new(), owners: Vec::new(), spans };
        let mut start = 0;
        while start < characters.len() {
            let span = characters[start].span;
            let end = start + characters[start..].iter().take_while(|c| c.span == span).count();
            let (style, offset) = (self.spans[span].style.clone(), self.spans[span].offset);
            let size = style.font_size;
            let mut path: Path = Vec::new();
            let (mut below, mut above) = (Vec::new(), Vec::new());
            for (at, character) in characters.iter().enumerate().take(end).skip(start) {
                work.tick(16)?;
                work.segments = segments;
                if character.hidden {
                    continue;
                }
                let (sin, cos) = character.rotate.to_radians().sin_cos();
                let place = |x: f64, y: f64| {
                    let y = y + offset;
                    (character.x + x * cos - y * sin, character.y + x * sin + y * cos)
                };
                let (ascent, descent) = ascent_descent(character.face.as_ref());
                let rectangle = |top: f64, bottom: f64, right: f64, target: &mut Path, work: &mut Work<'_>| {
                    polygon(vec![place(0., top), place(right, top), place(right, bottom), place(0., bottom)], target, work)
                };
                rectangle(-ascent * size, descent * size, character.advance, &mut layout.cells, work)?;
                layout.owners.push(span);
                if !style.visible {
                    continue;
                }
                // Join upright neighbors so that a line has no seams.
                let run = |at: usize| {
                    characters[at + 1..end].iter().take_while(|next| !next.hidden && next.absolute == (None, None) && next.rotate == 0. && next.y == character.y).count() + at
                };
                let joined = at > start && !characters[at - 1].hidden && character.rotate == 0. && character.absolute == (None, None)
                    && characters[at - 1].rotate == 0. && characters[at - 1].y == character.y;
                let lines = &self.spans[span];
                if (lines.underline || lines.overline || lines.through) && !joined {
                    let right = if character.rotate == 0. {
                        let last = &characters[run(at)];
                        last.x + last.advance - character.x
                    } else {
                        character.advance
                    };
                    let thick = size * 0.07;
                    if lines.underline { rectangle(size * 0.1, size * 0.1 + thick, right, &mut below, work)?; }
                    if lines.overline { rectangle(-ascent * size, thick - ascent * size, right, &mut below, work)?; }
                    if lines.through { rectangle(-size * 0.3 - thick / 2., thick / 2. - size * 0.3, right, &mut above, work)?; }
                }
                let Some(face) = &character.face else { continue };
                let slant = if style.text.italic && !face.italic { 0.2 } else { 0. };
                let bold = style.text.weight >= 600 && face.weight < 600;
                let outline = self.outline_of(face, character.glyph);
                for shift in [0., size / 32.].into_iter().take(if bold { 2 } else { 1 }) {
                    for contour in outline.iter() {
                        let point = |(x, y, on): (f64, f64, bool)| {
                            (place(((x + y * slant) * size + shift) * character.stretch, -y * size), on)
                        };
                        glyph_contour(&mut contour.iter().map(|p| point(*p)).collect::<Vec<_>>(), matrix, &mut path, work)?;
                    }
                }
            }
            for path in [below, path, above] {
                if !path.is_empty() {
                    layout.pieces.push((style.clone(), path));
                }
            }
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
