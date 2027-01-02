//! The order of inline content. The characters of a paragraph get their levels
//! once for all inline elements in it, and each complete line puts its boxes
//! in the order of these levels.
//! https://www.w3.org/TR/css-writing-modes-4/#text-direction
use super::*;
use crate::bidi::{self, control};
use crate::css::DirectionScope;
use crate::text_joining::{self, Place};
use std::collections::VecDeque;
use std::rc::Rc;

/// The place of a box in the order of its line.
#[derive(Clone, Copy, Debug)]
pub(super) struct Order {
    pub(super) level: u8,
    /// The level of the paragraph.
    pub(super) base: u8,
    /// The level of the space in front of it.
    pub(super) gap: Option<u8>,
    /// The lowest levels at which isolated parts begin or end before it, in
    /// front of the space and behind it.
    pub(super) apart: [u8; 2],
    /// Room before and after the box in the order of the text.
    pub(super) room: [i32; 2],
    /// The margins of the box itself on the left and on the right side.
    pub(super) margin: [i32; 2],
    /// The edges of elements beside it that stand in others, as a part of
    /// `Engine::inner_edges`.
    pub(super) inner: [u32; 2],
    /// The place from the left side, on a line that has a new order.
    pub(super) place: Option<usize>,
}

/// No isolated part begins or ends.
pub(super) const WHOLE: [u8; 2] = [u8::MAX; 2];

/// The level of a character, that of its paragraph, and how it joins to its
/// neighbors. Tabs and the ends of lines have no place.
pub(super) type Level = ([u8; 2], Option<Place>);

/// Levels of the characters, or of the box, that a node has in its paragraph.
type Known = Rc<[Level]>;

/// How the characters of a text join.
pub(super) type Places = VecDeque<Option<Place>>;

/// Whether letters outside of a part join to it, before it and after it.
pub(super) fn joined<'a>(places: impl DoubleEndedIterator<Item = &'a Option<Place>> + Clone) -> [bool; 2] { text_joining::joined(places.map(|place| place.unwrap_or(Place::None))) }

#[derive(Default)]
pub(super) struct Levels {
    /// Whether anything in the page is not just written from left to right.
    needed: bool,
    nodes: HashMap<usize, Option<Known>>,
    /// The lowest level of the isolated parts that begin or end before a node.
    apart: HashMap<usize, u8>,
}

impl Levels {
    pub(super) fn new<S: std::borrow::Borrow<Style>>(doc: &Document, styles: &[S]) -> Self {
        let text = |node: &crate::html::Node| match &node.kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => !text.is_ascii() && text.chars().any(|character| bidi::needed(&[character]) || text_joining::joins_to_the_right(character)),
            _ => false,
        };
        let needed = styles.iter().any(|style| {
            let style = style.borrow();
            style.spacing_rtl || style.direction_scope != DirectionScope::Normal
        }) || doc.nodes.iter().any(text);
        Self { needed, nodes: HashMap::new(), apart: HashMap::new() }
    }
}

/// The text of one paragraph, and which node each character comes from.
/// Letters do not join over the cuts, which are places in the text.
struct Paragraph { text: Vec<char>, from: Vec<Option<(usize, usize)>>, base: Option<bool>, cuts: Vec<usize> }

impl Paragraph {
    fn control(&mut self, character: char) {
        self.text.push(character);
        self.from.push(None);
    }

    /// How each character joins to the others.
    fn places(&self) -> Vec<Place> {
        if !self.text.iter().any(|&character| character >= '\u{600}') { return vec![Place::None; self.text.len()]; }
        if self.cuts.is_empty() { return text_joining::places(&self.text); }
        let mut text = self.text.clone();
        for &cut in self.cuts.iter().rev() { text.insert(cut, '\u{200c}'); }
        let mut places = text_joining::places(&text);
        for &cut in &self.cuts { places.remove(cut); }
        places
    }
}

/// The characters that stand for an inline element in the order algorithm.
fn controls(style: &Style) -> [&'static [char]; 2] {
    use control::*;
    let rtl = style.spacing_rtl;
    match style.direction_scope {
        DirectionScope::Normal => [&[], &[]],
        DirectionScope::Embed => [if rtl { &[RLE] } else { &[LRE] }, &[PDF]],
        DirectionScope::Override => [if rtl { &[RLO] } else { &[LRO] }, &[PDF]],
        DirectionScope::Isolate => [if rtl { &[RLI] } else { &[LRI] }, &[PDI]],
        DirectionScope::IsolateOverride => [if rtl { &[FSI, RLO] } else { &[FSI, LRO] }, &[PDF, PDI]],
        DirectionScope::Plaintext => [&[FSI], &[PDI]],
    }
}

impl<'a> Engine<'a> {
    pub(super) fn orders_text(&self) -> bool { self.levels.needed }

    /// Whether a child takes part in the lines of the element around it.
    fn in_line(&self, node: usize) -> bool {
        self.styles.get(node).is_some_and(|style| !style.display.block_level() && !style.display.atomic_inline() && !style.display.boxless()
            // A box with a place of its own holds its lines itself.
            && !matches!(style.position, Position::Absolute | Position::Fixed))
    }

    /// The block whose lines hold a node.
    pub(super) fn line_container(&self, node: usize) -> usize {
        let mut container = self.parents[node].unwrap_or(node);
        for _ in 0..self.parents.len() {
            if !self.in_line(container) { break; }
            let Some(parent) = self.parents[container] else { break };
            container = parent;
        }
        container
    }

    /// The levels of a text or an inline box, by its characters.
    pub(super) fn known_levels(&mut self, node: usize) -> Option<Known> {
        if !self.levels.needed { return None; }
        if !self.levels.nodes.contains_key(&node) {
            self.find_levels(self.line_container(node));
            self.levels.nodes.entry(node).or_insert(None);
        }
        self.levels.nodes[&node].clone()
    }

    fn find_levels(&mut self, container: usize) {
        let style = self.styles[container].clone();
        let base = (style.direction_scope != DirectionScope::Plaintext).then_some(style.spacing_rtl);
        let mut paragraph = Paragraph { text: Vec::new(), from: Vec::new(), base, cuts: Vec::new() };
        // The controls that are open, for the next paragraph.
        let mut open: Vec<&'static [char]> = Vec::new();
        if matches!(style.direction_scope, DirectionScope::Override | DirectionScope::IsolateOverride) {
            open.push(if style.spacing_rtl { &[control::RLO] } else { &[control::LRO] });
        }
        for controls in &open { controls.iter().for_each(|&character| paragraph.control(character)); }
        let mut found: HashMap<usize, Vec<Level>> = HashMap::new();
        enum Step { Enter(usize), Leave(&'static [char], bool) }
        let mut steps: Vec<Step> = self.layout_children(container).iter().rev().map(|&child| Step::Enter(child)).collect();
        while let Some(step) = steps.pop() {
            let node = match step {
                Step::Leave(controls, cut) => {
                    if cut { paragraph.cuts.push(paragraph.text.len()); }
                    controls.iter().for_each(|&character| paragraph.control(character));
                    if !controls.is_empty() { open.pop(); }
                    continue;
                }
                Step::Enter(node) => node,
            };
            let Some(style) = self.styles.get(node).cloned() else { continue };
            match &self.doc.nodes[node].kind {
                NodeKind::Text(_) | NodeKind::Cdata(_) => {
                    let Some(text) = self.laid_text(node) else { continue };
                    let lines = matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces
                        | WhiteSpace::BreakSpacesNoWrap | WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap);
                    for (at, character) in text.chars().enumerate() {
                        let ends = matches!(character, '\n' | '\r') && lines || matches!(character, '\u{85}' | '\u{2029}');
                        // Other separators of paragraphs do not end a line.
                        // Upright letters all go down, whatever their script.
                        let character = if (style.writing.upright() || style.writing.combining() == css::Combine::All) && !ends && !character.is_whitespace() && !bidi::ignorable(character) { 'a' } else { character };
                        paragraph.text.push(if !ends && matches!(character, '\n' | '\r' | '\u{1c}'..='\u{1e}') { ' ' } else { character });
                        paragraph.from.push(Some((node, at)));
                        if ends { finish(&mut paragraph, &open, &mut found, &mut self.levels.apart); }
                    }
                }
                NodeKind::Element { tag, .. } => {
                    if style.display == Display::None || style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) { continue; }
                    if tag == "br" || style.display.block_level() {
                        finish(&mut paragraph, &open, &mut found, &mut self.levels.apart);
                    } else if matches!(style.direction_scope, DirectionScope::Embed | DirectionScope::Override) && !style.display.atomic_inline() && self.replaced(node, tag) {
                        // It counts as a letter of its direction, which joins
                        // to no other one.
                        // https://www.w3.org/TR/css-writing-modes-4/#bidi-atomic-inlines
                        paragraph.text.push(if style.spacing_rtl { '\u{5d0}' } else { 'A' });
                        paragraph.from.push(Some((node, 0)));
                    } else if style.display.atomic_inline() || style.skip_contents || self.replaced(node, tag) {
                        paragraph.text.push('\u{fffc}');
                        paragraph.from.push(Some((node, 0)));
                    } else {
                        let [begin, end] = controls(&style);
                        let sides = if self.begins_right(node) { [1, 3] } else { [3, 1] };
                        let [first, last] = sides.map(|side| self.has_edge(&style, side));
                        if first { paragraph.cuts.push(paragraph.text.len()); }
                        begin.iter().for_each(|&character| paragraph.control(character));
                        if !begin.is_empty() { open.push(begin); }
                        steps.push(Step::Leave(end, last));
                        steps.extend(self.layout_children(node).iter().rev().map(|&child| Step::Enter(child)));
                    }
                }
                _ => {}
            }
        }
        finish(&mut paragraph, &open, &mut found, &mut self.levels.apart);
        self.levels.nodes.extend(found.into_iter().map(|(node, levels)| (node, Some(levels.into()))));

        fn finish(paragraph: &mut Paragraph, open: &[&'static [char]], found: &mut HashMap<usize, Vec<Level>>, parts: &mut HashMap<usize, u8>) {
            if paragraph.from.iter().any(Option::is_some) {
                let base = paragraph.base.unwrap_or_else(|| bidi::begins_right_to_left(&paragraph.text));
                let levels = bidi::levels(&paragraph.text, Some(base));
                let mut apart: Option<u8> = None;
                for (at_all, ((&level, from), place)) in levels.iter().zip(&paragraph.from).zip(paragraph.places()).enumerate() {
                    let Some((node, at)) = *from else {
                        if matches!(paragraph.text[at_all], control::LRI | control::RLI | control::FSI | control::PDI) { apart = Some(apart.map_or(level, |apart| apart.min(level))); }
                        continue;
                    };
                    if let Some(apart) = apart.take().filter(|_| at == 0) { parts.insert(node, apart); }
                    let known = found.entry(node).or_default();
                    debug_assert_eq!(known.len(), at);
                    // A form feed always ends the line, so apply L1 before grouping runs.
                    let level = if paragraph.text[at_all] == '\u{c}' { u8::from(base) } else { level };
                    known.push(([level, u8::from(base)], Some(place).filter(|_| !matches!(paragraph.text[at_all], '\n' | '\r' | '\t'))));
                }
            }
            paragraph.text.clear();
            paragraph.cuts.clear();
            paragraph.from.clear();
            for controls in open { controls.iter().for_each(|&character| paragraph.control(character)); }
        }
    }

    /// Whether an inline element has a margin, border or padding on a side.
    /// Letters do not join over it.
    /// https://www.w3.org/TR/css-text-3/#boundary-shaping
    fn has_edge(&self, style: &Style, side: usize) -> bool {
        const WIDTH: i32 = 10_000;
        self.edges(style.margin.clone(), WIDTH, style, true)[side] != 0 || self.edges(style.padding.clone(), WIDTH, style, false)[side] != 0 || self.border(style, WIDTH)[side] != 0
    }

    pub(super) fn replaced(&self, node: usize, tag: &str) -> bool {
        tag == "img" || self.video(node) || self.canvas(node) || self.vector(node) || forms::kind(self.doc, node).is_some()
    }

    /// The order of a box that is not text, with its margins. The caller has
    /// added the box behind them.
    pub(super) fn box_order(&mut self, node: usize, margin: [i32; 2]) -> Order {
        let gap = self.flow.gap_level.take();
        let lead = std::mem::take(&mut self.flow.lead);
        let room = [lead + margin[0], margin[1]];
        let [level, base] = self.known_levels(node).and_then(|levels| levels.first().map(|level| level.0)).unwrap_or_else(|| {
            [u8::from(self.levels.needed && self.styles[self.line_container(node)].spacing_rtl); 2]
        });
        self.part(node);
        Order { level, base, gap, apart: std::mem::replace(&mut self.flow.isolated, WHOLE), room, margin, inner: [0; 2], place: None }
    }

    /// Remember the isolated parts that begin or end before a node.
    fn part(&mut self, node: usize) {
        if let Some(&level) = self.levels.apart.get(&node) { self.flow.isolated[1] = self.flow.isolated[1].min(level); }
    }

    /// The font for the text that is being placed, with its direction.
    pub(super) fn text_font(&self, style: &Style) -> Option<FontSpec> {
        self.font_spec(style).map(|font| font.with_right_to_left(self.places_right_to_left()))
    }

    pub(super) fn places_right_to_left(&self) -> bool { self.text_level.is_some_and(|[level, _]| level % 2 == 1) }

    /// The width of a word whose parts are placed one by one.
    pub(super) fn leveled_width(&self, word: &str, levels: &[Level], style: &Style) -> i32 {
        let mut before = None;
        level_parts(word, levels).iter().fold(0i32, |width, (part, level, places)| {
            let spacing = self.preserved_word_spacing(part, style);
            let room = Edge::between(before, self.first_edge(part, style));
            before = self.last_edge(part.chars(), style);
            width.saturating_add(room).saturating_add(self.shape_from(part, style, spacing, level[0] % 2 == 1, joined(places.iter())).map_or_else(|| self.text_width(part, style), |shape| shape.width()))
        })
    }

    pub(super) fn text_order(&mut self) -> Order {
        // An inline element without content has no level of its own.
        let Some([level, base]) = self.text_level else { return self.box_order(self.current_node, [0; 2]) };
        let lead = std::mem::take(&mut self.flow.lead);
        Order { level, base, gap: self.flow.gap_level.take(), apart: std::mem::replace(&mut self.flow.isolated, WHOLE), room: [lead, 0], margin: [0; 2], inner: [0; 2], place: None }
    }

    /// The levels of the text that the walk has reached, if they matter for
    /// its order or its letters join.
    pub(super) fn begin_text(&mut self, text: &str) -> Option<Known> {
        if !self.levels.needed { return None; }
        let known = self.known_levels(self.current_node);
        self.part(self.current_node);
        self.text_level = known.as_ref().and_then(|levels| levels.first().map(|level| level.0));
        known.filter(|levels| levels.iter().any(|level| level.0 != levels[0].0 || joins(level)) && levels.len() == text.chars().count())
    }

    pub(super) fn end_text(&mut self) {
        self.text_level = None;
        self.text_places.clear();
    }

    /// How many ends of lines and tabs are in front of the text to be placed.
    fn skipped(&self) -> usize { self.text_places.iter().take_while(|place| place.is_none()).count() }

    /// Whether letters before and after the next text to be placed join to it.
    pub(super) fn text_joined(&self, text: &str) -> [bool; 2] {
        if self.text_places.is_empty() || text.is_empty() { return [false; 2]; }
        joined(self.text_places.iter().skip(self.skipped()).take(text.chars().count()))
    }

    /// Go on to the letters after so many that have their place now.
    pub(super) fn pass_text(&mut self, count: usize) {
        if self.text_places.is_empty() || count == 0 { return; }
        let end = (self.skipped() + count).min(self.text_places.len());
        self.text_places.drain(..end);
    }

    fn take_places(&mut self, levels: &[Level]) {
        self.text_places.clear();
        if levels.iter().any(joins) { self.text_places.extend(levels.iter().map(|level| level.1)); }
    }

    /// Place a word whose parts can have different directions. A line can end
    /// before the word, but not between the parts.
    pub(super) fn ordered_word(&mut self, word: &str, levels: &[Level], style: &Style, link: Option<usize>, at_node_end: bool) {
        let parts = level_parts(word, levels);
        let first = parts.first().map_or(0, |part| part.0.chars().count());
        let ahead = if parts.len() > 1 { self.leveled_width(&word.chars().skip(first).collect::<String>(), &levels[first..], style) } else { 0 };
        let count = parts.len();
        for (index, (part, level, places)) in parts.into_iter().enumerate() {
            if self.finished() { break; }
            self.text_places = places;
            self.text_level = Some(level);
            self.flow.ahead = if index == 0 { ahead } else { 0 };
            self.flow.glued = index > 0;
            self.word(&part, style, link, at_node_end && index + 1 == count);
        }
        (self.flow.ahead, self.flow.glued) = (0, false);
    }

    /// Preserved text, one direction after the other. Spaces are parts of
    /// their own, because they change their level at the end of a line.
    pub(super) fn ordered_pre_text(&mut self, text: &str, levels: &[Level], style: &Style, link: Option<usize>) -> bool {
        let mut unforced = true;
        let mut part = String::new();
        let mut before: Option<([u8; 2], bool)> = None;
        self.take_places(levels);
        let ordered = levels.iter().any(|level| level.0 != levels[0].0);
        for (character, &(level, _)) in text.chars().zip(levels) {
            let kind = (level, ordered && level[0] != level[1] && character.is_whitespace());
            if before.is_some_and(|before| before != kind) {
                unforced &= self.pre_text(&std::mem::take(&mut part), style, link);
                if self.finished() { return false; }
            }
            if before != Some(kind) { self.text_level = Some(level); }
            before = Some(kind);
            part.push(character);
        }
        self.pre_text(&part, style, link) && unforced
    }

    /// The text of a marker, beside the side where the lines of its item
    /// begin. Numbers and their suffix can have different directions.
    pub(super) fn marker_runs(&mut self, text: String, sides: [i32; 2], y: i32, style: &Style) -> std::ops::Range<usize> {
        let first = self.leaves.runs.len();
        // A space at the end of the text is the room beside the item.
        let (text, gap) = match text.strip_suffix(' ') { Some(text) => (text.to_string(), (8.0 * self.zoom) as i32), None => (text, 0) };
        if text.is_empty() { return first..first; }
        if style.spacing_rtl {
            self.paragraph_runs(&text, Some(true), style, None);
            for run in &mut self.leaves.runs[first..] { (run.x, run.y) = (run.x.saturating_add(sides[1]).saturating_add(gap), y); }
        } else {
            let outer = (self.text_level.take(), std::mem::take(&mut self.text_places));
            let width = self.text_width(&text, style);
            self.add_run(text, sides[0] - width - gap, y, style, None);
            (self.text_level, self.text_places) = outer;
        }
        first..self.leaves.runs.len()
    }

    /// A text as a paragraph of its own from the corner of the page, and its
    /// width. Without a base its first letters give the direction.
    pub(super) fn paragraph_runs(&mut self, text: &str, base: Option<bool>, style: &Style, link: Option<usize>) -> i32 {
        let outer = (self.text_level.take(), std::mem::take(&mut self.text_places));
        let characters: Vec<char> = text.chars().collect();
        let levels = bidi::levels(&characters, base);
        let parts = level_parts(text, &levels.iter().map(|&level| ([level, u8::from(base == Some(true))], Some(Place::None))).collect::<Vec<_>>());
        let mut runs = Vec::with_capacity(parts.len());
        for (part, level, _) in parts {
            self.text_level = Some(level);
            runs.extend(self.add_run(part, 0, 0, style, link).map(|run| (run, level[0])));
        }
        let mut x = 0i32;
        for at in bidi::order(&runs.iter().map(|run| run.1).collect::<Vec<_>>()) {
            let run = &mut self.leaves.runs[runs[at].0];
            run.x = x;
            x = x.saturating_add(run.width());
        }
        (self.text_level, self.text_places) = outer;
        x
    }

    /// Where the boxes of a complete line stand, before its alignment, and
    /// whether the line begins on the right side.
    pub(super) fn ordered_places(&mut self, atoms: &[usize]) -> Option<(Vec<i32>, bool)> {
        if !self.levels.needed { return None; }
        let base = self.atoms[*atoms.first()?].order.base;
        if base == 0 && !self.turned_edges() && atoms.iter().all(|&atom| self.atoms[atom].order.level == 0) { return None; }
        // White space at the end of a line has the level of the paragraph.
        for &atom in atoms.iter().rev() {
            let space = match self.atoms[atom].kind {
                AtomKind::Text(run) => self.leaves.runs[run].text.chars().all(char::is_whitespace),
                _ => false,
            };
            if !space { break; }
            self.atoms[atom].order.level = base;
            self.atoms[atom].order.gap = Some(base);
        }
        // Boxes and the room between them, in the order of the text.
        let mut items: Vec<(i32, Option<usize>)> = Vec::with_capacity(atoms.len() * 2 + 1);
        let mut levels = Vec::with_capacity(atoms.len() * 2 + 1);
        let mut end = self.flow.line_left();
        let mut previous = base;
        for (index, &atom) in atoms.iter().enumerate() {
            let atom = &self.atoms[atom];
            let [before, after] = atom.order.room;
            // The marks of isolated parts have no width, and a level of their own.
            let mut mark = |items: &mut Vec<_>, levels: &mut Vec<u8>, at: usize| if index > 0 && atom.order.apart[at] != u8::MAX {
                items.push((0, None));
                levels.push(atom.order.apart[at]);
            };
            mark(&mut items, &mut levels, 0);
            let gap = atom.x.saturating_sub(before).saturating_sub(end);
            if gap != 0 {
                items.push((gap, None));
                levels.push(if index == 0 { base } else { atom.order.gap.unwrap_or_else(|| {
                    // Room between two isolated parts is in neither of them.
                    let [one, other] = atom.order.apart;
                    previous.min(atom.order.level).min(one).min(other)
                }) });
            }
            mark(&mut items, &mut levels, 1);
            items.push((atom.width, Some(index)));
            levels.push(atom.order.level);
            end = atom.x.saturating_add(atom.width).saturating_add(after);
            previous = atom.order.level;
        }
        items.push((self.flow.x.saturating_sub(end), None));
        levels.push(base);
        let mut places = vec![0; atoms.len()];
        let mut place = 0;
        let order = bidi::order(&levels);
        for &item in &order {
            let Some(index) = items[item].1 else { continue };
            self.atoms[atoms[index]].order.place = Some(place);
            places[index] = place;
            place += 1;
        }
        let edges = self.edge_room(atoms, Some(&places));
        let mut places = vec![0; atoms.len()];
        let mut x = self.flow.line_left();
        for item in order {
            let (width, index) = items[item];
            if let Some(index) = index {
                let margin = self.atoms[atoms[index]].order.margin;
                let edge = edges.get(index).copied().unwrap_or_default();
                places[index] = x.saturating_add(margin[0]).saturating_add(edge[0]);
                x = places[index].saturating_add(margin[1]).saturating_add(edge[1]);
            }
            x = x.saturating_add(width);
        }
        Some((places, base == 1))
    }
}

/// The parts of a word that have one level each.
fn level_parts(word: &str, levels: &[Level]) -> Vec<(String, [u8; 2], Places)> {
    let mut parts: Vec<(String, [u8; 2], Places)> = Vec::new();
    for (character, &(level, place)) in word.chars().zip(levels) {
        match parts.last_mut() {
            Some((part, known, places)) if *known == level => {
                part.push(character);
                places.push_back(place);
            }
            _ => parts.push((character.into(), level, [place].into())),
        }
    }
    parts
}

/// Whether a character joins to one of its neighbors.
pub(super) fn joins(level: &Level) -> bool { matches!(level.1, Some(Place::First | Place::Middle | Place::Last)) }

/// The groups of boxes of one line that stand next to each other, from left
/// to right. Boxes in a line without a new order are one group.
pub(super) fn neighbors<'a>(atoms: impl Iterator<Item = &'a Atom>) -> Vec<Vec<&'a Atom>> {
    let mut atoms: Vec<&Atom> = atoms.collect();
    if atoms.iter().any(|atom| atom.order.place.is_none()) { return vec![atoms]; }
    atoms.sort_by_key(|atom| atom.order.place);
    let mut groups: Vec<Vec<&Atom>> = Vec::new();
    for atom in atoms {
        match groups.last_mut() {
            Some(group) if group.last().and_then(|last| last.order.place).map(|last| last + 1) == atom.order.place => group.push(atom),
            _ => groups.push(vec![atom]),
        }
    }
    groups
}

#[cfg(test)]
#[path = "layout_bidi_tests.rs"]
mod tests;
