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
    /// How often it is turned to the right. The place is the one that it has
    /// when the page is turned back around its corner.
    quarters: u8,
}

/// What one character of the document takes on a line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot { units: [usize; 2], left: f64, right: f64, top: f64, bottom: f64, fixed: bool, rtl: bool }

/// A place in a page that is turned back by quarters, around its corner.
fn level([x, y, width, height]: [f64; 4], quarters: u8) -> [f64; 4] {
    match quarters % 4 {
        0 => [x, y, width, height],
        1 => [y, -x - width, height, width],
        2 => [-x - width, -y - height, width, height],
        _ => [-y - height, x, height, width],
    }
}

impl TextPlaces {
    pub(super) fn of(layout: &Layout) -> Self {
        let mut nodes: HashMap<usize, Vec<Piece>> = HashMap::new();
        let mut previous: Option<(usize, [f64; 2], f64)> = None;
        for (index, run) in layout.runs.iter().enumerate() {
            let fixed = layout.run_is_fixed(index);
            // The scene on screen is moved by the horizontal scroll offset.
            let x = f64::from(run.x) + if fixed { 0. } else { f64::from(layout.root_scroll_x()) };
            let [x, y, length, height] = level([x, f64::from(run.y), f64::from(run.width()), f64::from(run.height())], run.quarters);
            let baseline = y + f64::from(run.ascent() - run.shaped.as_ref().map_or(0, |shape| shape.central));
            let mut piece = Piece {
                x, y, height, fixed, quarters: run.quarters,
                characters: run.text.chars().collect(), edges: Vec::new(), space: [0.; 2],
            };
            piece.edges = (0..=piece.characters.len()).map(|at| run.character_x(at)).collect();
            let right = x + length;
            // The space between them, whichever of the two is on the left.
            let gap = |[from, to]: [f64; 2]| if x > to { x - to } else { from - right };
            if let Some((node, sides, _)) = previous.filter(|&(_, sides, line)| run.separator_before == " " && line == baseline && gap(sides) > 0.) {
                piece.space[0] = gap(sides);
                if let Some(last) = nodes.get_mut(&node).and_then(|pieces| pieces.last_mut()) { last.space[1] = gap(sides); }
            }
            previous = Some((run.node, [x, right], baseline));
            nodes.entry(run.node).or_default().push(piece);
        }
        // Texts that share a room get their own characters back.
        for &(host, own, count) in layout.lent.iter().rev() {
            let Some(last) = nodes.get_mut(&host).and_then(|pieces| pieces.last_mut()) else { continue };
            let Some(from) = last.characters.len().checked_sub(count) else { continue };
            let part = Piece {
                characters: last.characters.split_off(from), edges: last.edges[from..].to_vec(),
                space: [0., std::mem::take(&mut last.space[1])], ..*last
            };
            last.edges.truncate(from + 1);
            nodes.entry(own).or_default().insert(0, part);
        }
        Self { nodes, known: None }
    }

    pub(super) fn shift(&mut self, delta: [f64; 2], moves: impl Fn(usize) -> bool) {
        self.known = None;
        for (_, pieces) in self.nodes.iter_mut().filter(|(node, _)| moves(**node)) {
            for piece in pieces.iter_mut().filter(|piece| !piece.fixed) {
                let [x, y, _, _] = level([delta[0], delta[1], 0., 0.], piece.quarters);
                piece.x += x;
                piece.y += y;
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
    // The end of a line in the source is never painted as a space.
    if first == character || character.is_whitespace() && character != '\n' && first == ' ' { return Some(1); }
    if let Some(count) = begins(Box::new(character.to_uppercase())).or_else(|| begins(Box::new(character.to_lowercase()))) { return Some(count); }
    let letter = matches!(first as u32, 0x1D400..=0x1D7FF | 0x2100..=0x214F | 0x2212);
    (letter && !character.is_whitespace()).then_some(1)
}

#[derive(Clone, Copy)]
struct Painted { character: char, piece: usize, left: f64, right: f64, rtl: bool }

fn spots(text: &str, pieces: &[Piece]) -> Vec<Spot> {
    let painted_text: Vec<_> = pieces.iter().enumerate().flat_map(|(piece, part)| part.characters.iter().enumerate()
        .map(move |(at, &character)| {
            let (from, to) = (part.x + f64::from(part.edges[at]), part.x + f64::from(part.edges[at + 1]));
            let rtl = part.edges.first() > part.edges.last();
            Painted { character, piece, left: from.min(to), right: from.max(to), rtl }
        }))
        .collect();
    let spot = |units, piece: usize, left, right, rtl| {
        let part = &pieces[piece];
        Spot { units, left, right, top: part.y, bottom: part.y + part.height, fixed: part.fixed, rtl }
    };
    let mut spots = Vec::new();
    let mut spaces: Vec<[usize; 2]> = Vec::new();
    let (mut next, mut unit) = (0, 0);
    let mut last: Option<Painted> = None;
    // Spaces that the page collapsed: the first one is the gap that is left.
    let gap = |spots: &mut Vec<Spot>, spaces: &mut Vec<[usize; 2]>, before: Option<Painted>, after: Option<Painted>| {
        let same_line = |one: Painted, two: Painted| pieces[one.piece].y == pieces[two.piece].y;
        // The space goes on in the direction of the text around it.
        let ends = |one: Painted, width: f64| if one.rtl { (one.piece, one.left - width, one.left, true) } else { (one.piece, one.right, one.right + width, false) };
        let place = match (before, after) {
            (Some(one), Some(two)) if same_line(one, two) && two.left >= one.right => Some((one.piece, one.right, two.left, false)),
            (Some(one), Some(two)) if same_line(one, two) && two.right <= one.left => Some((one.piece, two.right, one.left, true)),
            (Some(one), None) => Some(ends(one, pieces[one.piece].space[1])),
            (Some(one), Some(_)) => Some(ends(one, 0.)),
            (None, Some(two)) => {
                let width = pieces[two.piece].space[0];
                Some(if two.rtl { (two.piece, two.right, two.right + width, true) } else { (two.piece, two.left - width, two.left, false) })
            }
            (None, None) => None,
        };
        let Some((piece, left, right, rtl)) = place else { spaces.clear(); return };
        for (index, units) in spaces.drain(..).enumerate() {
            let (left, right) = if index == 0 { (left, right) } else if rtl { (left, left) } else { (right, right) };
            spots.push(spot(units, piece, left, right, rtl));
        }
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
        let end = rest[skipped..skipped + count].iter().rev().find(|end| end.piece == first.piece).copied().unwrap_or(first);
        let (left, right) = (first.left.min(end.left), first.right.max(end.right));
        gap(&mut spots, &mut spaces, last, Some(first));
        spots.push(spot(units, first.piece, left, right, first.rtl));
        last = Some(Painted { left, right, ..first });
        next += skipped + count;
    }
    gap(&mut spots, &mut spaces, last, None);
    spots
}

/// One rectangle for each line that the part `from..to` of the text reaches.
/// An empty part has one without width.
fn parts(spots: &[Spot], [from, to]: [usize; 2]) -> Vec<Spot> {
    if from == to {
        let at = |spot: &Spot, x| Spot { left: x, right: x, ..*spot };
        let next = spots.iter().find(|spot| spot.units[1] > from).map(|spot| at(spot, if spot.rtl { spot.right } else { spot.left }));
        return next.or_else(|| spots.last().map(|spot| at(spot, if spot.rtl { spot.left } else { spot.right }))).into_iter().collect();
    }
    let mut lines: Vec<Spot> = Vec::new();
    for &spot in spots.iter().filter(|spot| spot.units[1] > from && spot.units[0] < to) {
        match lines.last_mut() {
            // Parts in another direction can stand anywhere on the line.
            Some(line) if line.top < spot.bottom && spot.top < line.bottom
                && if line.rtl || spot.rtl { spot.left <= line.right && spot.right >= line.left } else { spot.left >= line.left } => {
                (line.left, line.right, line.rtl) = (line.left.min(spot.left), line.right.max(spot.right), line.rtl || spot.rtl);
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
        // The lines of one text run all in the same direction.
        let quarters = self.texts.as_ref().and_then(|texts| texts.nodes.get(&node)?.first()).map_or(0, |piece| piece.quarters);
        Ok(parts(&spots, part).into_iter().map(|line| {
            let place = level([line.left, line.top, line.right - line.left, line.bottom - line.top], 4 - quarters);
            self.in_window(place, line.fixed)
        }).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(text: &str, x: f64, y: f64) -> Piece {
        let characters: Vec<char> = text.chars().collect();
        Piece { x, y, height: 10., fixed: false, edges: (0..=characters.len() as i32).map(|at| at * 5).collect(), characters, space: [0.; 2], quarters: 0 }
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
    fn text_from_right_to_left_has_its_places_from_the_other_side() {
        // Latin, then two words that go on to the left: "ab BA DC".
        let from_right = |text: &str, x: f64| {
            let plain = piece(text, x, 0.);
            Piece { edges: plain.edges.iter().rev().copied().collect(), ..plain }
        };
        let pieces = [piece("ab", 0., 0.), from_right("אב", 30.), from_right("גד", 15.)];
        let text = "ab אב  גד";
        assert_eq!(found(text, &pieces, [3, 4]), [[35., 0., 40., 10.]]);
        assert_eq!(found(text, &pieces, [3, 5]), [[30., 0., 40., 10.]]);
        // The gap has the first space, and the second one no width.
        assert_eq!(found(text, &pieces, [5, 6]), [[25., 0., 30., 10.]]);
        assert_eq!(found(text, &pieces, [6, 7]), [[25., 0., 25., 10.]]);
        assert_eq!(found(text, &pieces, [3, 9]), [[15., 0., 40., 10.]]);
        // A part over both directions is not one rectangle.
        assert_eq!(found(text, &pieces, [0, 2]), [[0., 0., 10., 10.]]);
        assert_eq!(found("abגד", &[piece("ab", 0., 0.), from_right("גד", 15.)], [1, 3]), [[5., 0., 10., 10.], [20., 0., 25., 10.]]);
        // Carets stand on the side where the character begins.
        assert_eq!(found(text, &pieces, [3, 3]), [[40., 0., 40., 10.]]);
        assert_eq!(found(text, &pieces, [9, 9]), [[15., 0., 15., 10.]]);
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
