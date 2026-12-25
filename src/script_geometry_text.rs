//! Where the characters of a text node stand in the page. The layout keeps
//! text as it is painted: without collapsed spaces and with transformed
//! letters. Scripts count in the text of the document.
//! https://drafts.csswg.org/cssom-view/#dom-range-getclientrects
use super::*;

/// The painted text of a layout, by text node.
#[derive(Default)]
pub(super) struct TextPlaces {
    nodes: HashMap<usize, Vec<Piece>>,
    /// The text that a script measured last.
    known: Option<(usize, Arc<Vec<Spot>>)>,
}

/// Text that was painted as one unit, in coordinates of the document.
struct Piece {
    x: f64,
    y: f64,
    height: f64,
    fixed: bool,
    characters: Vec<char>,
    /// Where the characters begin and where the last one ends.
    edges: Vec<i32>,
    /// The width of the space before and behind it.
    space: [f64; 2],
}

/// What one character of the document takes on a line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot { units: [usize; 2], left: f64, right: f64, top: f64, bottom: f64, fixed: bool }

impl TextPlaces {
    pub(super) fn of(layout: &Layout) -> Self {
        let mut nodes: HashMap<usize, Vec<Piece>> = HashMap::new();
        let mut previous: Option<(usize, f64, f64)> = None;
        for (index, run) in layout.runs.iter().enumerate() {
            let fixed = layout.run_is_fixed(index);
            // The scene on screen is moved by the horizontal scroll offset.
            let x = f64::from(run.x) + if fixed { 0. } else { f64::from(layout.root_scroll_x()) };
            let baseline = f64::from(run.y.saturating_add(run.ascent()));
            let mut piece = Piece {
                x, y: f64::from(run.y), height: f64::from(run.height()), fixed,
                characters: run.text.chars().collect(), edges: Vec::new(), space: [0.; 2],
            };
            piece.edges = (0..=piece.characters.len()).map(|at| run.character_x(at)).collect();
            if let Some((node, end, _)) = previous.filter(|&(_, end, line)| run.separator_before == " " && line == baseline && x > end) {
                piece.space[0] = x - end;
                if let Some(last) = nodes.get_mut(&node).and_then(|pieces| pieces.last_mut()) { last.space[1] = x - end; }
            }
            previous = Some((run.node, x + f64::from(run.width()), baseline));
            nodes.entry(run.node).or_default().push(piece);
        }
        Self { nodes, known: None }
    }

    pub(super) fn shift(&mut self, delta: [f64; 2], moves: impl Fn(usize) -> bool) {
        self.known = None;
        for (_, pieces) in self.nodes.iter_mut().filter(|(node, _)| moves(**node)) {
            for piece in pieces.iter_mut().filter(|piece| !piece.fixed) {
                piece.x += delta[0];
                piece.y += delta[1];
            }
        }
    }
}

/// How many painted characters one character of the document became. Case
/// changes can make several, and formulas have letters of their own.
fn painted(character: char, rest: &[Painted]) -> Option<usize> {
    let first = rest.first()?.character;
    let begins = |mut changed: Box<dyn Iterator<Item = char>>| {
        let mut count = 0;
        changed.all(|expected| { count += 1; rest.get(count - 1).is_some_and(|painted| painted.character == expected) }).then_some(count)
    };
    if first == character || character.is_whitespace() && first == ' ' { return Some(1); }
    if let Some(count) = begins(Box::new(character.to_uppercase())).or_else(|| begins(Box::new(character.to_lowercase()))) { return Some(count); }
    let letter = matches!(first as u32, 0x1D400..=0x1D7FF | 0x2100..=0x214F | 0x2212);
    (letter && !character.is_whitespace()).then_some(1)
}

#[derive(Clone, Copy)]
struct Painted { character: char, piece: usize, left: f64, right: f64 }

fn spots(text: &str, pieces: &[Piece]) -> Vec<Spot> {
    let painted_text: Vec<_> = pieces.iter().enumerate().flat_map(|(piece, part)| part.characters.iter().enumerate()
        .map(move |(at, &character)| Painted { character, piece, left: part.x + f64::from(part.edges[at]), right: part.x + f64::from(part.edges[at + 1]) }))
        .collect();
    let spot = |units, piece: usize, left, right| {
        let part = &pieces[piece];
        Spot { units, left, right, top: part.y, bottom: part.y + part.height, fixed: part.fixed }
    };
    let mut spots = Vec::new();
    let mut spaces: Vec<[usize; 2]> = Vec::new();
    let (mut next, mut unit) = (0, 0);
    let mut last: Option<Painted> = None;
    // Spaces that the page collapsed: the first one is the gap that is left.
    let gap = |spots: &mut Vec<Spot>, spaces: &mut Vec<[usize; 2]>, before: Option<Painted>, after: Option<Painted>| {
        let same_line = |one: Painted, two: Painted| pieces[one.piece].y == pieces[two.piece].y && two.left >= one.right;
        let place = match (before, after) {
            (Some(one), Some(two)) if same_line(one, two) => Some((one.piece, one.right, two.left)),
            (Some(one), None) => Some((one.piece, one.right, one.right + pieces[one.piece].space[1])),
            (Some(one), Some(_)) => Some((one.piece, one.right, one.right)),
            (None, Some(two)) => Some((two.piece, two.left - pieces[two.piece].space[0], two.left)),
            (None, None) => None,
        };
        let Some((piece, left, right)) = place else { spaces.clear(); return };
        for (index, units) in spaces.drain(..).enumerate() { spots.push(spot(units, piece, if index == 0 { left } else { right }, right)); }
    };
    for character in text.chars() {
        let units = [unit, unit + character.len_utf16()];
        unit = units[1];
        let rest = &painted_text[next..];
        // The painter can add a character of its own, such as a hyphen.
        let found = painted(character, rest).map(|count| (0, count))
            .or_else(|| if character.is_whitespace() { None } else { painted(character, rest.get(1..)?).map(|count| (1, count)) });
        let Some((skipped, count)) = found else {
            if character.is_whitespace() { spaces.push(units); }
            continue;
        };
        let first = rest[skipped];
        let end = rest[skipped..skipped + count].iter().rev().find(|end| end.piece == first.piece).map_or(first.right, |end| end.right);
        gap(&mut spots, &mut spaces, last, Some(first));
        spots.push(spot(units, first.piece, first.left, end));
        last = Some(Painted { right: end, ..first });
        next += skipped + count;
    }
    gap(&mut spots, &mut spaces, last, None);
    spots
}

/// One rectangle for each line that the part `from..to` of the text reaches.
/// An empty part has one without width.
fn parts(spots: &[Spot], [from, to]: [usize; 2]) -> Vec<Spot> {
    if from == to {
        let next = spots.iter().find(|spot| spot.units[1] > from).map(|spot| Spot { right: spot.left, ..*spot });
        return next.or_else(|| spots.last().map(|spot| Spot { left: spot.right, ..*spot })).into_iter().collect();
    }
    let mut lines: Vec<Spot> = Vec::new();
    for &spot in spots.iter().filter(|spot| spot.units[1] > from && spot.units[0] < to) {
        match lines.last_mut() {
            Some(line) if line.top < spot.bottom && spot.top < line.bottom && spot.left >= line.left => {
                line.right = line.right.max(spot.right);
                (line.top, line.bottom) = (line.top.min(spot.top), line.bottom.max(spot.bottom));
            }
            _ => lines.push(spot),
        }
    }
    lines
}

impl Geometry {
    /// Rectangles around a part of a text node, given in UTF-16 units. A text
    /// without a place in the page has none.
    pub(crate) fn text_rects(&mut self, doc: &Document, forms: &Forms, node: usize, part: [usize; 2], host_work: &mut usize, copy_work: &mut usize) -> Result<Vec<[f64; 4]>, String> {
        self.ensure_layout(doc, forms, host_work, copy_work)?;
        if self.texts.is_none() {
            // From here on, each layout of this page keeps its text.
            self.wants_texts = true;
            self.measured = false;
            self.ensure_layout(doc, forms, host_work, copy_work)?;
        }
        let texts = self.texts.as_mut().ok_or("The layout kept no text.")?;
        let known = texts.known.as_ref().filter(|(known, _)| *known == node).map(|(_, spots)| spots.clone());
        let spots = match known {
            Some(spots) => spots,
            None => {
                let Some(pieces) = texts.nodes.get(&node) else { return Ok(Vec::new()) };
                let Some(text) = doc.nodes[node].kind.character_dom_string() else { return Ok(Vec::new()) };
                *host_work = host_work.checked_sub(text.used_bytes()).ok_or("DOM work limit reached while measuring text.")?;
                let spots = Arc::new(spots(text.render_projection(), pieces));
                texts.known = Some((node, spots.clone()));
                spots
            }
        };
        *host_work = host_work.checked_sub(spots.len() / 16 + 1).ok_or("DOM work limit reached while measuring text.")?;
        Ok(parts(&spots, part).into_iter().map(|line| self.in_window([line.left, line.top, line.right - line.left, line.bottom - line.top], line.fixed)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(text: &str, x: f64, y: f64) -> Piece {
        let characters: Vec<char> = text.chars().collect();
        Piece { x, y, height: 10., fixed: false, edges: (0..=characters.len() as i32).map(|at| at * 5).collect(), characters, space: [0.; 2] }
    }

    fn found(text: &str, pieces: &[Piece], part: [usize; 2]) -> Vec<[f64; 4]> {
        parts(&spots(text, pieces), part).into_iter().map(|line| [line.left, line.top, line.right, line.bottom]).collect()
    }

    #[test]
    fn collapsed_spaces_and_line_breaks_keep_document_offsets() {
        let pieces = [piece("ab", 0., 0.), piece("cd", 15., 0.), piece("ef", 0., 10.)];
        let text = "  ab \n cd\tef ";
        assert_eq!(found(text, &pieces, [2, 4]), [[0., 0., 10., 10.]]);
        // The first collapsed space has the gap, the others have no width.
        assert_eq!(found(text, &pieces, [4, 5]), [[10., 0., 15., 10.]]);
        assert_eq!(found(text, &pieces, [5, 7]), [[15., 0., 15., 10.]]);
        assert_eq!(found(text, &pieces, [3, 12]), [[5., 0., 25., 10.], [0., 10., 10., 20.]]);
        assert_eq!(found(text, &pieces, [9, 10]), [[25., 0., 25., 10.]]);
        assert_eq!(found(text, &pieces, [0, 0]), [[0., 0., 0., 10.]]);
        assert_eq!(found(text, &pieces, [13, 13]), [[10., 10., 10., 20.]]);
        assert!(found("  ", &[], [0, 2]).is_empty());
    }

    #[test]
    fn changed_letters_and_added_characters_do_not_move_the_offsets() {
        assert_eq!(found("aßb", &[piece("ASSB", 0., 0.)], [1, 2]), [[5., 0., 15., 10.]]);
        assert_eq!(found("aßb", &[piece("ASSB", 0., 0.)], [2, 3]), [[15., 0., 20., 10.]]);
        assert_eq!(found("ABC", &[piece("abc", 0., 0.)], [2, 3]), [[10., 0., 15., 10.]]);
        // A character outside of the basic plane counts twice.
        assert_eq!(found("😀b", &[piece("😀b", 0., 0.)], [2, 3]), [[5., 0., 10., 10.]]);
        assert_eq!(found("x", &[piece("𝑥", 0., 0.)], [0, 1]), [[0., 0., 5., 10.]]);
        assert_eq!(found("ab", &[piece("a-", 0., 0.), piece("b", 0., 10.)], [1, 2]), [[0., 10., 5., 20.]]);
        // A character that is not painted has no place of its own.
        assert_eq!(found("a\u{ad}b", &[piece("ab", 0., 0.)], [2, 3]), [[5., 0., 10., 10.]]);
        assert!(found("a\u{ad}b", &[piece("ab", 0., 0.)], [1, 2]).is_empty());
    }
}
