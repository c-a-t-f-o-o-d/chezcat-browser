//! The first lines of blocks, which rules style with `::first-line`. What the
//! line holds inherits from it, so the elements that can be on one get a second
//! style, from another pass over the rules. The layout decides which of the two
//! shows, when it knows where the line ends.
//! https://www.w3.org/TR/css-pseudo-4/#first-line-pseudo
use super::*;
use super::pseudo_elements::{holds_lines, keeps_lines, stands_alone, Asked, Sources};
use std::sync::Arc;

/// The first line of one or more blocks.
#[derive(Clone, Debug)]
pub(crate) struct FirstLine {
    /// The innermost block, whose line it is.
    pub(crate) holder: usize,
    /// The styles of its boxes. The first is around the others.
    pub(crate) boxes: Vec<Arc<Style>>,
}

/// The first lines of a document, and the styles of all nodes that can be on
/// one of them.
#[derive(Debug, Default)]
pub(crate) struct FirstLines {
    pub(crate) lines: Vec<FirstLine>,
    pub(crate) styles: HashMap<usize, Arc<Style>>,
}

/// What the children of a block inherit on its first line.
pub(super) struct Given { pub(super) line: usize, pub(super) style: Arc<Style> }

/// A pass over the rules for the nodes on first lines alone.
pub(super) struct Pass<'a> {
    pub(super) sheets: &'a stylesheet_cache::ParsedSheets,
    /// The nodes on the lines, and all around them.
    pub(super) wanted: &'a [bool],
    pub(super) given: &'a HashMap<usize, Given>,
}

/// Whether a property has an effect on a first line.
/// https://www.w3.org/TR/css-pseudo-4/#first-line-styling
pub(super) fn applies(name: &str) -> bool {
    name.starts_with("--") || ["font", "background", "text-decoration", "white-space", "text-wrap"].iter().any(|start| name.starts_with(start))
        || matches!(name, "all" | "color" | "opacity" | "line-height" | "letter-spacing" | "word-spacing" | "text-transform" | "text-shadow" | "vertical-align" | "baseline-shift"
            | "baseline-source" | "alignment-baseline" | "dominant-baseline" | "line-break" | "word-break" | "overflow-wrap" | "word-wrap" | "hyphens")
}

/// The block that has the first formatted line of a block.
/// https://www.w3.org/TR/css-pseudo-4/#first-formatted-line
fn holder(doc: &Document, styles: &[Arc<Style>], block: usize) -> Option<usize> {
    if !holds_lines(doc, styles, block) { return None; }
    let mut holder = block;
    let mut steps: Vec<usize> = doc.nodes[block].children.iter().rev().copied().collect();
    while let Some(node) = steps.pop() {
        let style = styles.get(node)?;
        match &doc.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => {
                if style.display == Display::None || text.is_empty() { continue; }
                // Spaces that are kept make a line too.
                let blank = |character: char| matches!(character, ' ' | '\t' | '\u{c}') || matches!(character, '\n' | '\r') && !keeps_lines(style.white_space);
                let kept = matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap);
                if kept || !text.chars().all(blank) { return Some(holder); }
            }
            NodeKind::Element { tag, .. } => {
                if outside(styles, node) { continue; }
                if style.display == Display::Contents { steps.extend(doc.nodes[node].children.iter().rev()); continue; }
                if style.display.block_level() {
                    if !holds_lines(doc, styles, node) { return None; }
                    holder = node;
                    steps.clear();
                } else if stands_alone(doc, node, tag) || style.display.atomic_inline() || style.skip_contents { return Some(holder); }
                steps.extend(doc.nodes[node].children.iter().rev());
            }
            _ => {}
        }
    }
    None
}

/// Whether an element floats or has a place of its own, or no box at all.
fn outside(styles: &[Arc<Style>], node: usize) -> bool {
    let style = &styles[node];
    style.display == Display::None || style.display != Display::Contents && (style.float != FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed))
}

/// The style from which the children of a block inherit on its first line:
/// inherited properties come from the line, and all others from the block.
/// https://www.w3.org/TR/css-pseudo-4/#first-line-inheritance
fn inherited_on(block: &Style, line: &Style) -> Style {
    let mut style = block.clone();
    let mut status = property_table::Status::INITIAL;
    for longhand in property_table::LONGHANDS.iter().filter(|longhand| longhand.inherited) {
        if let Some(take) = longhand.take { take((&mut style, &mut status), (line, &property_table::Status::INITIAL)); }
    }
    // Lines under the text go through all that stands on it.
    style.underline = line.underline;
    style
}

/// The lines that rules ask for, before their elements have styles.
#[derive(Default)]
pub(super) struct Found {
    pub(super) lines: Vec<FirstLine>,
    pub(super) given: HashMap<usize, Given>,
    pub(super) wanted: Vec<bool>,
    /// The nodes that can be on a line.
    nodes: Vec<usize>,
}

impl Sources<'_, '_> {
    /// Find the lines of these blocks. Outer blocks come first.
    #[inline(never)]
    pub(super) fn lines(&self, asked: &[Asked], budget: &mut custom_properties::Budget, mut charge: impl FnMut(usize) -> Result<(), String>) -> Result<Found, String> {
        let mut found = Found::default();
        let mut places: HashMap<usize, usize> = HashMap::new();
        for asked in asked {
            charge(16)?;
            let Some(holder) = holder(self.doc, self.styles, asked.block) else { continue };
            charge(asked.rules.iter().map(|&(rule, _)| self.rules[rule].declarations.len()).sum::<usize>().saturating_mul(8))?;
            let at = *places.entry(holder).or_insert_with(|| {
                found.lines.push(FirstLine { holder, boxes: Vec::new() });
                found.lines.len() - 1
            });
            let around = found.lines[at].boxes.last().unwrap_or(&self.styles[holder]).clone();
            let style = Arc::new(self.line_style(asked, &around, budget));
            found.lines[at].boxes.push(style);
        }
        if found.lines.is_empty() { return Ok(found); }
        let count = self.doc.nodes.len();
        charge(count)?;
        // A box in the line that has such a line itself keeps its own styles.
        let mut above = vec![false; count];
        for line in &found.lines {
            let mut next = Some(line.holder);
            while let Some(node) = next.filter(|&node| !above[node]) {
                above[node] = true;
                next = self.parents[node];
            }
        }
        found.wanted = above.clone();
        for (at, line) in found.lines.iter().enumerate() {
            let inner = &line.boxes[line.boxes.len() - 1];
            let style = Arc::new(inherited_on(&self.styles[line.holder], inner));
            found.given.insert(line.holder, Given { line: at, style });
            let mut steps: Vec<usize> = self.doc.nodes[line.holder].children.iter().rev().copied().collect();
            while let Some(node) = steps.pop() {
                charge(1)?;
                if matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) {
                    if outside(self.styles, node) { continue; }
                    let display = &self.styles[node].display;
                    if display.block_level() { break; }
                    if above[node] && display.atomic_inline() { continue; }
                    if display.atomic_inline() { self.whole(node, &mut found.nodes, &mut found.wanted); continue; }
                }
                found.nodes.push(node);
                found.wanted[node] = true;
                steps.extend(self.doc.nodes[node].children.iter().rev());
            }
        }
        Ok(found)
    }

    /// Everything inside of a box in the line inherits from the line too.
    fn whole(&self, node: usize, nodes: &mut Vec<usize>, wanted: &mut [bool]) {
        let mut steps = vec![node];
        while let Some(node) = steps.pop() {
            nodes.push(node);
            wanted[node] = true;
            steps.extend(&self.doc.nodes[node].children);
        }
    }
}

impl Found {
    /// The lines with the styles that a pass over the rules gave.
    pub(super) fn with(&self, styles: &[Arc<Style>]) -> FirstLines {
        FirstLines { lines: self.lines.clone(), styles: self.nodes.iter().map(|&node| (node, styles[node].clone())).collect() }
    }

    /// The styles of all nodes where those on a first line have the ones that
    /// they have there.
    pub(super) fn over(&self, lines: &FirstLines, styles: &[Arc<Style>]) -> Vec<Arc<Style>> {
        let mut styles = styles.to_vec();
        for (&node, style) in &lines.styles { styles[node] = style.clone(); }
        for (&node, given) in &self.given { styles[node] = given.style.clone(); }
        styles
    }
}
