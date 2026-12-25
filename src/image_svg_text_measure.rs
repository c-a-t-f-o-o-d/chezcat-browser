//! Where the characters of SVG text stand, for scripts that measure it.
//! https://www.w3.org/TR/SVG2/text.html#InterfaceSVGTextContentElement
use super::hit::DrawnSource;
use super::text::{Build, Character};
use super::text_style::Flow;
use super::*;
use std::ops::Range;

/// A typographic character: a letter with the marks that belong to it.
struct Cluster {
    /// The index of its first character, in UTF-16 code units.
    first: usize,
    /// Its advance with kerning and spacing, before `textLength` has an effect.
    length: f64,
    start: Point,
    end: Point,
    angle: f64,
    cells: Vec<[Point; 4]>,
}

/// The placed characters of one text element.
pub(crate) struct PlacedText {
    /// The page nodes of the element and of those inside it, with the code
    /// units that each contains.
    elements: Vec<(usize, Range<usize>)>,
    clusters: Vec<Cluster>,
    /// The cluster that answers for each code unit. A character that is not
    /// shown leaves this to the next one.
    units: Vec<Option<usize>>,
}

impl PlacedText {
    pub(crate) fn node(&self) -> usize { self.elements[0].0 }

    pub(crate) fn len(&self) -> usize { self.units.len() }

    /// The code units inside an element.
    pub(crate) fn range(&self, node: usize) -> Range<usize> {
        self.elements.iter().find(|(element, _)| *element == node).map_or(0..0, |(_, range)| range.clone())
    }

    /// The sum of the advances that begin in a range of code units.
    pub(crate) fn length(&self, range: Range<usize>) -> f64 {
        self.clusters.iter().filter(|cluster| range.contains(&cluster.first)).map(|cluster| cluster.length).sum()
    }

    fn cluster(&self, unit: usize) -> Option<&Cluster> { self.units.get(unit).copied().flatten().map(|at| &self.clusters[at]) }

    pub(crate) fn start(&self, unit: usize) -> Option<Point> { self.cluster(unit).map(|cluster| cluster.start) }

    pub(crate) fn end(&self, unit: usize) -> Option<Point> { self.cluster(unit).map(|cluster| cluster.end) }

    /// The direction of the line at a character, in degrees.
    pub(crate) fn angle(&self, unit: usize) -> Option<f64> { self.cluster(unit).map(|cluster| cluster.angle) }

    /// The box around the cell of a character: left, top, width and height.
    pub(crate) fn extent(&self, unit: usize) -> Option<[f64; 4]> {
        let points = self.cluster(unit)?.cells.iter().flatten();
        let [left, top, right, bottom] = points.fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
            |[left, top, right, bottom], &(x, y)| [left.min(x), top.min(y), right.max(x), bottom.max(y)]);
        Some([left, top, right - left, bottom - top])
    }

    /// The last character in a range whose cell contains a point.
    pub(crate) fn at(&self, range: Range<usize>, point: Point) -> Option<usize> {
        self.clusters.iter().rev().filter(|cluster| range.contains(&cluster.first))
            .find(|cluster| cluster.cells.iter().any(|cell| inside(cell, point))).map(|cluster| cluster.first)
    }
}

/// Whether a point is in a rectangle with four corners in order.
fn inside(cell: &[Point; 4], (x, y): Point) -> bool {
    let sides = [0, 1, 2, 3].map(|at| {
        let ((ax, ay), (bx, by)) = (cell[at], cell[(at + 1) % 4]);
        (bx - ax) * (y - ay) - (by - ay) * (x - ax)
    });
    let area = (cell[1].0 - cell[0].0) * (cell[2].1 - cell[1].1) - (cell[1].1 - cell[0].1) * (cell[2].0 - cell[1].0);
    area != 0. && (sides.iter().all(|side| *side >= 0.) || sides.iter().all(|side| *side <= 0.))
}

impl Build {
    /// What scripts can ask about the characters. `node` gives the page node
    /// of an element of the source.
    fn placed(&self, node: &dyn Fn(usize) -> usize) -> PlacedText {
        let turn = self.turn();
        let mut starts = Vec::with_capacity(self.characters.len() + 1);
        let mut clusters: Vec<Cluster> = Vec::new();
        let mut shown: Vec<Option<usize>> = Vec::with_capacity(self.characters.len());
        let mut unit = 0;
        for (at, character) in self.characters.iter().enumerate() {
            starts.push(unit);
            let first = unit;
            unit += character.source.len_utf16();
            let joined = character.attached && at > 0;
            if character.empty && !joined {
                shown.push(None);
                continue;
            }
            if !(joined && !clusters.is_empty()) {
                clusters.push(Cluster { first, length: 0., start: (0., 0.), end: (0., 0.), angle: character.rotate + turn, cells: Vec::new() });
            }
            let index = clusters.len() - 1;
            let cluster = &mut clusters[index];
            cluster.length += character.natural;
            shown.push((!character.hidden).then_some(index));
            if character.hidden || character.empty { continue; }
            // Marks of text from right to left stand over their letter.
            let over = character.attached && character.right;
            let [from, to] = self.ends(character, turn);
            if cluster.cells.is_empty() { (cluster.start, cluster.end) = if character.right { (to, from) } else { (from, to) }; }
            else if !over { cluster.end = to; }
            if !over || cluster.cells.is_empty() { cluster.cells.push(self.cell(character, turn, character.advance + character.kern)); }
        }
        starts.push(unit);
        let mut units = vec![None; unit];
        let mut answer = shown.iter().rev().flatten().next().copied();
        for (at, own) in shown.iter().enumerate().rev() {
            answer = own.or(answer);
            units[starts[at]..starts[at + 1]].fill(answer);
        }
        let elements = self.spans.iter().map(|span| (node(span.element), starts[span.range.start]..starts[span.range.end])).collect();
        PlacedText { elements, clusters, units }
    }

    /// The text positions before and after a character along its line.
    fn ends(&self, character: &Character, turn: f64) -> [Point; 2] {
        let (sin, cos) = (character.rotate + turn).to_radians().sin_cos();
        let shift = self.spans[character.span].shift;
        [0., character.advance + character.kern].map(|x| (character.x + x * cos - shift * sin, character.y + x * sin + shift * cos))
    }
}

/// The placed characters of the text elements of a drawing, or of one of them.
/// `time` is the document time of a drawing that moves.
pub(crate) fn placed_text(source: &DrawnSource, size: (usize, usize), time: Option<f64>, only: Option<usize>, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Vec<PlacedText>> {
    let timeline = std::cell::RefCell::new(None);
    let playhead = time.map(|time| animation::Playhead { timeline: &timeline, time });
    let target = Target { used: Some(size), playhead, given: &source.given, ..Target::default() };
    let (mut renderer, matrix) = match prepare(source.text.as_bytes(), target, Some(&source.geometry), check)? {
        Prepared::Ready(renderer, matrix) => (*renderer, matrix),
        Prepared::Done(_) => return Ok(Vec::new()),
    };
    let records = foreign::numbered(&renderer.nodes);
    let node = |index: usize| source.elements[records[index]].node;
    // The way to one element, from the root.
    let way: Option<Vec<usize>> = match only {
        Some(only) => {
            let Some(at) = (0..renderer.nodes.len()).find(|&at| renderer.nodes[at].name == "text" && node(at) == only) else { return Ok(Vec::new()) };
            Some(std::iter::successors(Some(at), |&at| renderer.nodes[at].parent).collect())
        }
        None => None,
    };
    let mut found = Vec::new();
    let mut stack = vec![(0, Style { window: Some(renderer.root.1), ..Style::default() }, matrix, renderer.viewport)];
    while let Some((index, parent, matrix, viewport)) = stack.pop() {
        renderer.work.tick(1)?;
        if renderer.nodes[index].name == "#text" || !document::admitted(&renderer.nodes[index]) || way.as_ref().is_some_and(|way| !way.contains(&index)) { continue; }
        renderer.viewport = viewport;
        let style = renderer.style(index, &parent)?;
        if !style.display { continue; }
        let (mut matrix, mut viewport) = (matrix, viewport);
        if index != 0 {
            // The matrix only decides how finely the curve of a path is followed.
            if let Ok(place) = renderer.placement(index, &style, matrix, &mut Vec::new(), None) { matrix = matrix.multiply(place)?; }
        }
        if renderer.nodes[index].name == "text" {
            match renderer.lay_out(index, &style, matrix) {
                Ok(build) => found.push(build.placed(&node)),
                // The painter leaves such a text out as well.
                Err(error) if error.ends_with("not implemented.") => {}
                Err(error) => return Err(error),
            }
            continue;
        }
        if renderer.viewport_element(index, None) {
            let Some(inner) = renderer.nested_viewport(index, &style, matrix, UseSize::default())? else { continue };
            (matrix, viewport) = (inner.matrix, inner.size);
        }
        stack.extend(renderer.nodes[index].children.iter().rev().map(|&child| (child, style.clone(), matrix, viewport)));
    }
    check()?;
    Ok(found)
}

impl Build {
    /// How far the line is turned from left to right.
    pub(super) fn turn(&self) -> f64 {
        match self.flow { Flow::Horizontal => 0., Flow::SidewaysLeft => -90., _ => 90. }
    }
}
