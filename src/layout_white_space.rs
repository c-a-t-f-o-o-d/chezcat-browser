//! Which white space of a page takes part in its lines. The elements of a
//! block share one stream of characters, so this is found for all of them at
//! once, before levels, breaks and widths are.
//! https://www.w3.org/TR/css-text-4/#white-space-processing
use super::*;
use crate::bidi::control;
use std::rc::Rc;

/// The text of a node as the lines take it. Mostly that is its own.
pub(super) enum LaidText<'a> { Own(&'a str), Changed(Rc<str>) }

impl std::ops::Deref for LaidText<'_> {
    type Target = str;
    fn deref(&self) -> &str { match self { Self::Own(text) => text, Self::Changed(text) => text } }
}

#[derive(Default)]
pub(super) struct Spaces {
    /// Whether any text can lose white space other than next to a space.
    needed: bool,
    pub(super) nodes: HashMap<usize, Rc<str>>,
    /// Texts whose last characters hang, because no more text follows them.
    pub(super) hanging: std::collections::HashSet<usize>,
    /// Texts that show other letters than they have.
    pub(super) changed: HashMap<usize, transform::Changed>,
}

/// The characters that Unicode calls spaces, other than the two that every page
/// has. Lines neither collapse nor stretch them.
pub(super) fn other_space(character: char) -> bool {
    matches!(character, '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

/// Whether a character at the end of a line hangs there, and whether it does so
/// before a forced end too.
/// https://www.w3.org/TR/css-text-4/#white-space-phase-2
pub(super) fn hangs(mode: WhiteSpace, character: char) -> Option<bool> {
    match mode {
        WhiteSpace::Normal | WhiteSpace::NoWrap | WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap => other_space(character).then_some(true),
        WhiteSpace::PreWrap => (matches!(character, ' ' | '\t') || other_space(character)).then_some(false),
        WhiteSpace::Pre | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap => None,
    }
}

/// What a character is for the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Text whose spaces and line ends collapse.
    Collapse,
    /// Text that keeps the ends of its lines only.
    Lines,
    /// Text that keeps all.
    Keep,
    /// A picture, a control or another box in the line, and a forced end.
    Box,
    /// The edge of a block.
    Edge,
}

#[derive(Clone, Copy, Debug)]
struct Unit { character: char, kind: Kind, dropped: bool }

impl Unit {
    fn text(self) -> bool { matches!(self.kind, Kind::Collapse | Kind::Lines | Kind::Keep) }
    fn space(self) -> bool { self.text() && matches!(self.character, ' ' | '\t' | '\n') }
    fn collapsible(self) -> bool { self.space() && (self.kind == Kind::Collapse || self.kind == Kind::Lines && self.character != '\n') }
    /// Characters that only direct others are passed over.
    fn passed(self) -> bool { self.dropped || self.text() && directs(self.character) }
    fn content(self) -> bool { self.kind == Kind::Box || self.text() && !self.space() && !directs(self.character) }
}

/// The characters with the property Bidi_Control.
fn directs(character: char) -> bool {
    use control::*;
    matches!(character, '\u{61c}' | '\u{200e}' | '\u{200f}' | LRE | RLE | PDF | LRO | RLO | LRI | RLI | FSI | PDI)
}

/// The text of one block with the elements that trim the space around them.
#[derive(Default)]
struct Stream {
    units: Vec<Unit>,
    texts: Vec<(usize, usize)>,
    /// Where such an element begins and ends.
    before: Vec<(usize, usize)>,
    after: Vec<(usize, usize)>,
    inner: Vec<(usize, usize)>,
    inner_blocks: Vec<(usize, usize)>,
}

impl Stream {
    fn mark(&mut self, trim: css::SpaceTrim, begin: usize, block: bool) {
        let end = self.units.len();
        if trim.before() { self.before.push((begin, begin)); }
        if trim.after() { self.after.push((end, end)); }
        if trim.inner() { if block { &mut self.inner_blocks } else { &mut self.inner }.push((begin, end)); }
    }

    fn edge(&mut self) { self.units.push(Unit { character: '\n', kind: Kind::Edge, dropped: false }); }

    /// Drop the white space from the start of each range on, up to the end of
    /// the range or to what stops it. `back` goes from the end to the start.
    /// Each unit is read once, however many ranges begin before it.
    fn trim(&mut self, ranges: &[(usize, usize)], back: bool, inner: bool, whole: bool) {
        let count = self.units.len();
        let mut ranges: Vec<(usize, usize)> = ranges.iter().map(|&(begin, end)| match (back, inner) {
            (false, true) => (begin, end),
            (true, true) => (count - end, count - begin),
            (false, false) => (end, count),
            (true, false) => (count - begin, count),
        }).collect();
        ranges.sort_unstable_by_key(|&(begin, end)| (begin, std::cmp::Reverse(end)));
        let place = |at: usize| if back { count - 1 - at } else { at };
        let mut next = 0;
        for (begin, end) in ranges {
            if begin < next { continue; }
            let (mut at, mut line) = (begin, begin);
            while at < end {
                let unit = self.units[place(at)];
                if if inner { unit.content() } else { !unit.passed() && !unit.collapsible() } { break; }
                at += 1;
                if unit.space() && (whole || unit.character == '\n') { line = at; }
            }
            for at in begin..line {
                let unit = &mut self.units[place(at)];
                unit.dropped |= unit.space();
            }
            next = at;
        }
    }

    /// Take out what the page does not show.
    fn process(&mut self) {
        for (ranges, inner, whole) in [(std::mem::take(&mut self.inner), true, true), (std::mem::take(&mut self.inner_blocks), true, false)] {
            for back in [false, true] { self.trim(&ranges, back, inner, whole); }
        }
        let (before, after) = (std::mem::take(&mut self.before), std::mem::take(&mut self.after));
        self.trim(&before, true, false, true);
        self.trim(&after, false, false, true);
        let mut previous: Option<Unit> = None;
        let mut at = 0;
        while at < self.units.len() {
            let unit = self.units[at];
            if !unit.collapsible() || unit.dropped {
                if !unit.passed() { previous = Some(unit); }
                at += 1;
                continue;
            }
            let (begin, mut line, mut directed) = (at, false, false);
            while let Some(&unit) = self.units.get(at).filter(|unit| unit.passed() || unit.collapsible()) {
                if !unit.dropped {
                    line |= unit.collapsible() && unit.character == '\n';
                    directed |= !unit.collapsible();
                }
                at += 1;
            }
            let joins = line && match (previous, self.units.get(at)) {
                (Some(before), Some(&after)) => before.content() && before.text() && after.content() && after.text() && unbroken(before.character, after.character),
                _ => false,
            };
            if joins || directed {
                let first = usize::from(!joins);
                self.units[begin..at].iter_mut().filter(|unit| !unit.dropped && unit.collapsible()).skip(first).for_each(|unit| unit.dropped = true);
            }
        }
    }
}

/// Whether two lines of the source belong together without a space: scripts
/// that write none between words, and places that have a break of their own.
/// https://www.w3.org/TR/css-text-4/#line-break-transform
fn unbroken(before: char, after: char) -> bool {
    const ZERO: char = '\u{200b}';
    before == ZERO || after == ZERO || crate::text_breaks::unspaced(before) && crate::text_breaks::unspaced(after)
}

impl Spaces {
    pub(super) fn new(doc: &Document, styles: &[std::sync::Arc<Style>]) -> Self {
        let special = |character: char| character == '\r' || directs(character) || character == '\u{200b}' || other_space(character) || crate::text_breaks::unspaced(character);
        let text = |text: &str| if text.is_ascii() { text.contains('\r') } else { text.chars().any(special) };
        let needed = styles.iter().any(|style| style.white_space_trim != css::SpaceTrim::NONE)
            || doc.nodes.iter().any(|node| matches!(&node.kind, NodeKind::Text(own) | NodeKind::Cdata(own) if text(own)));
        Self { needed, ..Self::default() }
    }
}

impl<'a> Engine<'a> {
    /// The text of a node without the white space that the page leaves out.
    pub(super) fn laid_text(&self, node: usize) -> Option<LaidText<'a>> {
        if let Some(changed) = self.spaces.nodes.get(&node) { return Some(LaidText::Changed(changed.clone())); }
        let doc: &'a Document = self.doc;
        match &doc.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => Some(LaidText::Own(text)),
            _ => None,
        }
    }

    /// Take the space marks of Ogham, which are visible, from the end of the
    /// line where white space collapses.
    pub(super) fn drop_marks(&mut self) {
        const MARK: char = '\u{1680}';
        let Some(index) = self.previous_content() else { return };
        let AtomKind::Text(at) = self.atoms[index].kind else { return };
        let run = &self.leaves.runs[at];
        let kept = run.text.trim_end_matches(MARK);
        if kept.len() == run.text.len() { return; }
        let style = self.styles[run.node].clone();
        if hangs(style.white_space, MARK) != Some(true) { return; }
        let text = kept.to_owned();
        let shape = self.shape_from(&text, &style, self.preserved_word_spacing(&text, &style), false, [false; 2]);
        let width = shape.as_ref().map_or_else(|| self.text_width(&text, &style), |shape| shape.width());
        let run = &mut self.leaves.runs[at];
        let less = run.pixel_width.saturating_sub(width);
        (run.text, run.pixel_width, run.shaped) = (text, width, shape);
        let end = self.atoms[index].x.saturating_add(self.atoms[index].width);
        self.atoms[index].width = self.atoms[index].width.saturating_sub(less);
        for &after in self.flow.atoms.iter().rev().take_while(|&&after| after != index) {
            self.atoms[after].x = self.atoms[after].x.saturating_sub(less);
        }
        self.boxes.shift_places(self.inline_context, end, -less);
        self.flow.x = self.flow.x.saturating_sub(less);
    }

    /// The part of a text that makes its box wider. `text` is the laid one.
    pub(super) fn measured_text<'t>(&self, node: usize, text: &'t str) -> &'t str {
        if self.spaces.hanging.contains(&node) { text.trim_end_matches(other_space) } else { text }
    }

    /// Find the texts that lose white space, one block after the other.
    pub(super) fn find_spaces(&mut self) {
        if !self.spaces.needed || self.doc.nodes.is_empty() { return; }
        enum Step { Enter(usize), Leave(usize, usize, bool) }
        let (mut found, mut hanging) = (HashMap::new(), std::collections::HashSet::new());
        let mut roots = vec![0];
        while let Some(root) = roots.pop() {
            let mut stream = Stream::default();
            let mut steps = vec![Step::Leave(root, 0, true)];
            let items = |node: usize| self.styles[node].display.holds_items();
            steps.extend(self.layout_children(root).iter().rev().map(|&child| Step::Enter(child)));
            while let Some(step) = steps.pop() {
                let node = match step {
                    Step::Enter(node) => node,
                    Step::Leave(node, begin, block) => {
                        let trim = self.styles[node].white_space_trim;
                        // The line around a box of its own trims beside it.
                        if node == root { stream.mark(trim.only_inner(), begin, true); continue; }
                        stream.mark(trim, begin, block);
                        if block { stream.edge(); }
                        continue;
                    }
                };
                let Some(style) = self.styles.get(node) else { continue };
                if self.parents[node].is_some_and(items) { stream.edge(); }
                match &self.doc.nodes[node].kind {
                    NodeKind::Text(text) | NodeKind::Cdata(text) => {
                        let kind = match css::whitespace_components(style.white_space).0 {
                            "collapse" => Kind::Collapse,
                            "preserve-breaks" => Kind::Lines,
                            _ => Kind::Keep,
                        };
                        stream.texts.push((node, stream.units.len()));
                        // A carriage return is like a space everywhere.
                        stream.units.extend(text.chars().map(|character| Unit { character: if character == '\r' { ' ' } else { character }, kind, dropped: false }));
                    }
                    NodeKind::Element { .. } => {
                        let tag = self.html_tag(node);
                        if style.display.boxless() { continue; }
                        if style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) {
                            roots.push(node);
                            continue;
                        }
                        // An annotation does not stand between its base and the next text.
                        if self.ruby.note(node) { roots.push(node); continue; }
                        let begin = stream.units.len();
                        let own = style.display.atomic_inline();
                        if own || tag == "br" || style.skip_contents || self.replaced(node, tag) {
                            stream.units.push(Unit { character: '\u{fffc}', kind: Kind::Box, dropped: false });
                            stream.mark(style.white_space_trim.only_around(), begin, false);
                            if own { roots.push(node); }
                            continue;
                        }
                        let block = style.display.block_level();
                        if block { stream.edge(); }
                        steps.push(Step::Leave(node, begin, block));
                        steps.extend(self.layout_children(node).iter().rev().map(|&child| Step::Enter(child)));
                    }
                    _ => {}
                }
            }
            stream.process();
            // The text of a line that ends here, from its end.
            let mut last = true;
            for (at, unit) in stream.units.iter().enumerate().rev().filter(|(_, unit)| !unit.passed()) {
                if matches!(unit.kind, Kind::Edge) { last = true; continue; }
                if unit.collapsible() { continue; }
                if last && matches!(unit.kind, Kind::Collapse | Kind::Lines) && other_space(unit.character) {
                    hanging.insert(stream.texts[stream.texts.partition_point(|text| text.1 <= at) - 1].0);
                } else { last = false; }
            }
            let ends = stream.texts.iter().skip(1).map(|text| text.1).chain([stream.units.len()]);
            for (&(node, begin), end) in stream.texts.iter().zip(ends) {
                // What stands between two texts is not part of the first one.
                let units = || stream.units[begin..end].iter().filter(|unit| unit.text());
                let changed = units().any(|unit| unit.dropped) || self.laid_text(node).is_some_and(|text| text.contains('\r'));
                if changed { found.insert(node, units().filter(|unit| !unit.dropped).map(|unit| unit.character).collect::<String>().into()); }
            }
        }
        (self.spaces.nodes, self.spaces.hanging) = (found, hanging);
    }
}
