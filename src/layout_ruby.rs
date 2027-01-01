//! Annotated texts. The elements become a structure of their own before the
//! layout: a column holds a base and its annotations, and a group several
//! columns with what stands over all of them. Annotations take no room in the
//! line. Each column is as wide as its widest part.
//! https://www.w3.org/TR/css-ruby-1/
use super::*;
use super::line_breaks::{wraps, Piece};
use crate::css::ruby::{Merge, Position as Place, Role, Spread};
use crate::css::vertical_align::{AlignmentBaseline, BaselineShift};
use crate::css::writing_mode::WritingMode;
use crate::css::{LastAlign, TextJustify};
use crate::html::{Namespace, Node};
use crate::text_breaks::{self, Break};
use crate::text_letter_spacing::{Letters, Side as Letter};
use std::collections::HashSet;
use std::sync::Arc;

/// No parser gives this name to an element.
const MADE: &str = "::ruby";

#[path = "layout_ruby_parts.rs"]
mod parts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side { Over, Under, Between }

#[derive(Clone, Debug)]
struct Column {
    node: usize,
    /// The element that is the base, if one is.
    own: Option<usize>,
    spread: Spread,
    notes: Vec<usize>,
    /// A space between this annotation and the next one that the bases lack.
    space: Option<usize>,
}

#[derive(Clone, Debug)]
struct Group { node: usize, notes: Vec<usize> }

#[derive(Clone, Debug)]
struct Segment {
    /// Its annotations, and what no line divides.
    notes: Vec<usize>,
    units: Vec<usize>,
    /// How many annotated texts are around it.
    depth: usize,
    columns: std::ops::Range<usize>,
    group: Option<Group>,
    /// Annotations can go over the text beside it.
    overhangs: bool,
}

#[derive(Clone, Copy, Debug)]
struct Note { segment: usize, column: Option<usize>, level: usize, side: Side, spread: Spread }

/// What the structure of a page has.
#[derive(Clone, Debug, Default)]
pub(super) struct Found {
    columns: Vec<Column>,
    segments: Vec<Segment>,
    notes: HashMap<usize, Note>,
    /// What no line divides, and the segment of each.
    units: HashMap<usize, usize>,
    /// Those of them with parts that stand on lines of their own if need be.
    divisions: HashMap<usize, parts::Division>,
    /// The elements that hold several bases or annotations, and these.
    pub(super) containers: Vec<(usize, Vec<usize>)>,
    /// Whether the tree has changed.
    pub(super) any: bool,
}

/// The tree that gets the structure.
pub(super) struct Tree<'t> {
    pub(super) doc: &'t Document,
    pub(super) nodes: &'t mut Vec<Node>,
    pub(super) styles: &'t mut Vec<Arc<Style>>,
    pub(super) opacities: &'t mut Vec<Option<f64>>,
    pub(super) added: &'t mut Vec<(usize, usize)>,
    pub(super) on_line: &'t mut HashMap<usize, Arc<Style>>,
}

struct Base { nodes: Vec<usize>, own: Option<usize>, text: String }

enum Item {
    Base(Base),
    /// An annotation, and whether no element stands for it.
    Text(usize, bool),
    Bases(usize, Vec<Item>),
    Texts(usize, Vec<Item>),
    /// White space that only divides the parts.
    White(Vec<usize>),
    /// White space at the edge of a base, and boxes outside of the flow.
    Loose(Vec<usize>),
}

/// The annotations of one level, each with the white space behind it.
struct Level { container: Option<usize>, notes: Vec<(usize, bool, Vec<usize>)>, open: bool }

#[derive(Default)]
struct Parts { container: Option<usize>, bases: Vec<(Base, Vec<usize>)>, levels: Vec<Level>, after: Vec<usize> }

fn blank(text: &str) -> bool { text.chars().all(text_breaks::blank) }

fn unbroken(mode: WhiteSpace) -> WhiteSpace {
    match mode {
        WhiteSpace::Normal => WhiteSpace::NoWrap,
        WhiteSpace::PreLine => WhiteSpace::PreLineNoWrap,
        WhiteSpace::PreWrap => WhiteSpace::Pre,
        WhiteSpace::BreakSpaces => WhiteSpace::BreakSpacesNoWrap,
        other => other,
    }
}

/// Whether a style has a part in such a text.
pub(super) fn annotated(style: &Style) -> bool { style.ruby_role().is_some() || style.ruby_block() }

impl Found {
    /// Give the annotated texts of a tree their structure. `wanted` says which
    /// elements this layout places.
    pub(super) fn arrange(tree: &mut Tree<'_>, wanted: impl Fn(usize) -> bool) -> Self {
        let mut found = Self::default();
        let mut parents = vec![None; tree.nodes.len()];
        for (parent, node) in tree.nodes.iter().enumerate() { for &child in &node.children { parents[child] = Some(parent); } }
        // Blocks with such a text inside, and parts without one around them.
        let mut wrapped = Vec::new();
        for node in 0..tree.nodes.len() {
            if !annotated(&tree.styles[node]) || !matches!(tree.nodes[node].kind, NodeKind::Element { .. }) || !wanted(node) { continue; }
            if tree.styles[node].ruby_block() { wrapped.push(node); continue; }
            let (Some(role), Some(parent)) = (tree.role(node), parents[node]) else { continue };
            let around = std::iter::successors(Some(parent), |&at| parents[at]).find(|&at| tree.styles[at].display != Display::Contents).unwrap_or(parent);
            if !tree.styles[around].ruby_block() && !proper(role, tree.role(around)) { wrapped.push(parent); }
        }
        wrapped.sort_unstable();
        wrapped.dedup();
        for parent in wrapped { tree.wrap(parent); }
        parents.resize(tree.nodes.len(), None);
        for (parent, node) in tree.nodes.iter().enumerate() { for &child in &node.children { parents[child] = Some(parent); } }
        // The outer ones come first, and the inner ones take their styles.
        let mut containers: Vec<(usize, usize)> = (0..tree.nodes.len()).filter(|&node| tree.role(node) == Some(Role::Container) && (node >= tree.doc.nodes.len() || wanted(node)))
            .map(|node| (std::iter::successors(parents[node], |&at| parents[at]).filter(|&at| tree.role(at) == Some(Role::Container)).count(), node)).collect();
        containers.sort_unstable();
        for (depth, container) in containers { found.container(tree, container, depth); }
        found
    }

    fn container(&mut self, tree: &mut Tree<'_>, node: usize, depth: usize) {
        self.any = true;
        let items = tree.items(node, Role::Container);
        tree.edit(node, |style| style.display_alias = None);
        let sole = items.iter().filter(|item| !matches!(item, Item::Loose(_))).count() == 1;
        let mut out = Vec::new();
        let mut parts: Option<Parts> = None;
        let mut items = trimmed(items, sole).into_iter().peekable();
        while let Some(item) = items.next() {
            match item {
                Item::Base(base) => {
                    if parts.as_ref().is_some_and(|parts| !parts.levels.is_empty()) { self.segment(tree, node, depth, parts.take(), &mut out); }
                    parts.get_or_insert_with(Parts::default).bases.push((base, Vec::new()));
                }
                Item::Bases(container, inner) => {
                    self.segment(tree, node, depth, parts.take(), &mut out);
                    let mut own = Parts { container: Some(container), ..Parts::default() };
                    for item in inner {
                        match item {
                            Item::Base(base) => own.bases.push((base, Vec::new())),
                            Item::White(nodes) | Item::Loose(nodes) => match own.bases.last_mut() { Some(last) => last.1.extend(nodes), None => out.extend(nodes) },
                            _ => {}
                        }
                    }
                    parts = Some(own);
                    // Bases behind a container of their own are others.
                    if matches!(items.peek(), Some(Item::Base(_))) { self.segment(tree, node, depth, parts.take(), &mut out); }
                }
                Item::Text(note, made) => {
                    let parts = parts.get_or_insert_with(Parts::default);
                    match parts.levels.last_mut().filter(|level| level.open) {
                        Some(level) => level.notes.push((note, made, Vec::new())),
                        None => parts.levels.push(Level { container: None, notes: vec![(note, made, Vec::new())], open: true }),
                    }
                }
                Item::Texts(container, inner) => {
                    let parts = parts.get_or_insert_with(Parts::default);
                    for level in &mut parts.levels { level.open = false; }
                    let mut level = Level { container: Some(container), notes: Vec::new(), open: false };
                    for item in inner {
                        match item {
                            Item::Text(note, made) => level.notes.push((note, made, Vec::new())),
                            Item::White(nodes) => if let Some(last) = level.notes.last_mut() { last.2.extend(nodes); },
                            Item::Loose(nodes) => parts.after.extend(nodes),
                            _ => {}
                        }
                    }
                    parts.levels.push(level);
                }
                Item::White(nodes) => match (&mut parts, items.peek()) {
                    (Some(parts), Some(Item::Base(_))) if parts.levels.is_empty() && !parts.bases.is_empty() => if let Some(last) = parts.bases.last_mut() { last.1.extend(nodes); },
                    (Some(parts), Some(Item::Text(..))) if parts.levels.last().is_some_and(|level| level.open) => {
                        if let Some(last) = parts.levels.last_mut().and_then(|level| level.notes.last_mut()) { last.2.extend(nodes); }
                    }
                    _ => { self.segment(tree, node, depth, parts.take(), &mut out); out.extend(nodes); }
                },
                Item::Loose(nodes) => match &mut parts {
                    Some(parts) if parts.levels.is_empty() => match parts.bases.last_mut() { Some(last) => last.1.extend(nodes), None => parts.after.extend(nodes) },
                    Some(own) if !nodes.iter().any(|&node| matches!(tree.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_))) => own.after.extend(nodes),
                    _ => { self.segment(tree, node, depth, parts.take(), &mut out); out.extend(nodes); }
                },
            }
        }
        self.segment(tree, node, depth, parts, &mut out);
        tree.nodes[node].children = out;
    }

    /// Pair the bases of a segment with their annotations.
    fn segment(&mut self, tree: &mut Tree<'_>, container: usize, depth: usize, parts: Option<Parts>, out: &mut Vec<usize>) {
        let Some(Parts { container: around, mut bases, levels, after }) = parts else { return };
        // These elements have no boxes of their own in the layout.
        for level in &levels {
            if let Some(container) = level.container.filter(|&container| level.notes.iter().all(|note| note.0 != container)) {
                self.containers.push((container, level.notes.iter().map(|note| note.0).collect()));
                tree.nodes[container].children.clear();
            }
        }
        let held = self.containers.len();
        if let Some(container) = around {
            tree.nodes[container].children.clear();
            self.containers.push((container, bases.iter().filter_map(|base| base.0.own).collect()));
        }
        if levels.is_empty() {
            for (base, behind) in bases { out.extend(base.nodes); out.extend(behind); }
            out.extend(after);
            return;
        }
        let spans = |level: &Level| level.container.is_some() && level.notes.len() == 1 && level.notes[0].1;
        let count = levels.iter().filter(|level| !spans(level)).map(|level| level.notes.len()).max().unwrap_or(0).max(bases.len()).max(1);
        bases.resize_with(count, || (Base { nodes: Vec::new(), own: None, text: String::new() }, Vec::new()));
        let style = tree.styles[container].clone();
        let segment = self.segments.len();
        // Bases in which a line can end, if it can in their annotations too.
        let wrapping: Vec<bool> = bases.iter().enumerate().map(|(at, (base, _))| {
            let open = |nodes: &[usize]| tree.lone_text(nodes).is_some_and(|text| wraps(tree.styles[text].white_space));
            open(base.own.map_or(&base.nodes[..], |own| &tree.nodes[own].children)) && levels.iter().filter_map(|level| level.notes.get(at)).all(|note| open(&tree.nodes[note.0].children))
        }).collect();
        let (mut before, mut overhangs) = (None, true);
        let mut columns: Vec<(Vec<usize>, Vec<usize>, Option<usize>)> = vec![Default::default(); count];
        let mut over_all = Vec::new();
        let mut grouped = false;
        // The annotations over several bases, with what belongs to each.
        let (mut shared, mut spanned) = (Vec::new(), false);
        for (at, level) in levels.into_iter().enumerate() {
            let whole = spans(&level);
            let own = level.container.map_or_else(|| style.clone(), |node| tree.styles[node].clone());
            let other = |side| if side == Side::Over { Side::Under } else { Side::Over };
            let side = match own.ruby.position {
                Place::Over => Side::Over,
                Place::Under => Side::Under,
                Place::Between if style.writing.mode.vertical() => Side::Over,
                Place::Between => Side::Between,
                Place::AlternateUnder => before.map_or(Side::Under, other),
                Place::Alternate | Place::AlternateOver => before.map_or(Side::Over, other),
            };
            if side != Side::Between { before = Some(side); }
            overhangs &= !own.ruby.inside && side != Side::Between;
            let hidden = |tree: &Tree<'_>, note: usize, base: &str| tree.styles[note].collapse || own.ruby.merge != Merge::Merge && tree.content(note) == base;
            if whole {
                let note = level.notes[0].0;
                let text: String = bases.iter().map(|base| base.0.text.as_str()).collect();
                if hidden(tree, note, &text) { tree.hide(note); continue; }
                tree.note(note, side);
                let single = count == 1 || side == Side::Between;
                if side == Side::Between { columns[count - 1].1.push(note); } else if single { columns[0].0.push(note); } else { over_all.push(note); (grouped, spanned) = (true, true); }
                self.notes.insert(note, Note { segment, column: single.then_some(count - 1), level: at, side, spread: tree.styles[note].ruby.spread });
                continue;
            }
            let merges = count > 1 && level.notes.len() > 1 && side != Side::Between && match own.ruby.merge {
                Merge::Separate => false,
                Merge::Merge => true,
                // Annotations that do not all fit share the room.
                Merge::Auto => level.notes.iter().zip(&bases).any(|(note, base)| tree.about(&[note.0]) > tree.about(&base.0.nodes)),
            };
            if merges {
                let first = level.notes[0].0;
                let (mut inside, mut starts) = (Vec::new(), vec![None; count]);
                for (at, (note, _, behind)) in level.notes.into_iter().enumerate() {
                    if hidden(tree, note, &bases[at].0.text) { tree.hide(note); } else { inside.push(note); starts[at] = Some(note); }
                    inside.extend(behind);
                }
                if !inside.iter().any(|&node| matches!(tree.nodes[node].kind, NodeKind::Element { .. })) { continue; }
                for &node in &inside { tree.edit(node, |style| style.display_alias = None); }
                let all = tree.element(first, first, inside);
                tree.note(all, side);
                over_all.push(all);
                shared.push((all, starts));
                grouped = true;
                self.notes.insert(all, Note { segment, column: None, level: at, side, spread: own.ruby.spread });
                continue;
            }
            for (column, (note, _, behind)) in level.notes.into_iter().enumerate() {
                if !behind.is_empty() && bases[column].1.is_empty() && column + 1 < count { columns[column].2 = Some(note); }
                if hidden(tree, note, &bases[column].0.text) { tree.hide(note); continue; }
                tree.note(note, side);
                if side == Side::Between { columns[column].1.push(note); } else { columns[column].0.push(note); }
                self.notes.insert(note, Note { segment, column: Some(column), level: at, side, spread: tree.styles[note].ruby.spread });
            }
        }
        let first = self.columns.len();
        let (mut inside, mut behind_all) = (Vec::new(), Vec::new());
        let (mut own_units, mut between_all, mut starts) = (Vec::new(), Vec::new(), Vec::new());
        for (at, ((mut base, behind), (notes, between, space))) in bases.into_iter().zip(columns).enumerate() {
            let noted = !notes.is_empty() || !between.is_empty();
            for &note in notes.iter().chain(&between) { if let Some(note) = self.notes.get_mut(&note) { note.column = Some(self.columns.len()); } }
            if !noted && !grouped {
                inside.extend(base.nodes);
            } else {
                let own_parts = if wrapping[at] && !grouped && between.is_empty() { tree.divide(container, &mut base.nodes, base.own, &notes) } else { None };
                for &node in &base.nodes { tree.unbroken(node); }
                let own = base.own;
                let spread = own.map_or(style.ruby.spread, |own| tree.styles[own].ruby.spread);
                if let Some(own) = own { tree.edit(own, |style| style.display_alias = None); }
                let mut children = base.nodes;
                children.extend(&notes);
                let column = tree.made(container, children);
                if let (None, Some(held)) = (own, self.containers.get_mut(held)) { held.1.push(column); }
                if let Some((starts, notes)) = own_parts { self.divisions.insert(column, parts::Division { holder: own.unwrap_or(column), starts, notes }); }
                self.columns.push(Column { node: column, own, spread, notes, space });
                let unit = if between.is_empty() { column } else {
                    let mut children = vec![column];
                    children.extend(&between);
                    between_all.extend(between);
                    tree.made(container, children)
                };
                if !grouped { self.units.insert(unit, segment); own_units.push(unit); }
                starts.push(unit);
                inside.push(unit);
            }
            if at + 1 < count { inside.extend(behind); } else { behind_all = behind; }
        }
        let group = grouped.then(|| {
            for &node in &inside { if matches!(tree.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_)) { tree.unbroken(node); } }
            inside.extend(&over_all);
            let node = tree.made(container, std::mem::take(&mut inside));
            self.units.insert(node, segment);
            own_units.push(node);
            inside.push(node);
            if !spanned { self.divisions.insert(node, parts::Division { holder: node, starts, notes: shared }); }
            Group { node, notes: over_all }
        });
        let own_notes: Vec<usize> = self.columns[first..].iter().flat_map(|column| column.notes.iter().copied()).chain(between_all).chain(group.iter().flat_map(|group| group.notes.iter().copied())).collect();
        if first < self.columns.len() { self.segments.push(Segment { notes: own_notes, units: own_units, depth, columns: first..self.columns.len(), group, overhangs: overhangs && depth == 0 }); }
        out.extend(inside);
        out.extend(behind_all);
        out.extend(after);
    }
}

/// Whether a part stands in an element that it belongs to.
fn proper(role: Role, around: Option<Role>) -> bool {
    match role {
        Role::Container => true,
        Role::Base => matches!(around, Some(Role::Container | Role::BaseContainer)),
        Role::Text => matches!(around, Some(Role::Container | Role::TextContainer)),
        Role::BaseContainer | Role::TextContainer => around == Some(Role::Container),
    }
}

/// Take away the white space that stands at the edges and between levels.
/// https://www.w3.org/TR/css-ruby-1/#trim-ruby-space
fn trimmed(items: Vec<Item>, sole: bool) -> Vec<Item> {
    if sole { return items; }
    let kinds: Vec<Option<u8>> = items.iter().map(|item| match item {
        Item::Base(_) => Some(0), Item::Text(..) => Some(1), Item::Bases(..) => Some(2), Item::Texts(..) => Some(3), Item::White(_) | Item::Loose(_) => None,
    }).collect();
    items.into_iter().enumerate().filter(|(at, item)| {
        if !matches!(item, Item::White(_)) { return true; }
        let before = kinds[..*at].iter().rev().flatten().next();
        let next = kinds[at + 1..].iter().flatten().next();
        match (before, next) {
            (None, _) | (_, None) | (_, Some(3)) => false,
            (Some(before), Some(1)) => *before == 1,
            _ => true,
        }
    }).map(|(_, item)| item).collect()
}

impl Tree<'_> {
    fn role(&self, node: usize) -> Option<Role> {
        let NodeKind::Element { tag, .. } = &self.nodes[node].kind else { return None };
        let role = self.styles[node].ruby_role()?;
        // Pictures and controls have no parts.
        (node >= self.doc.nodes.len() || !css::pseudo_elements::stands_alone(self.doc, node, tag)).then_some(role)
    }

    fn text(&self, node: usize) -> Option<&str> {
        match &self.nodes[node].kind { NodeKind::Text(text) | NodeKind::Cdata(text) => Some(text), _ => None }
    }

    /// Whether a node has a box in the line.
    fn flows(&self, node: usize) -> bool {
        let style = &self.styles[node];
        match self.nodes[node].kind {
            NodeKind::Text(_) | NodeKind::Cdata(_) => style.display != Display::None,
            NodeKind::Element { .. } => style.display != Display::None && style.float == css::FloatSide::None && !matches!(style.position, Position::Absolute | Position::Fixed)
                && (node >= self.doc.nodes.len() || forms::kind(self.doc, node) != Some(Kind::Hidden)),
            _ => false,
        }
    }

    fn edit(&mut self, node: usize, change: impl Fn(&mut Style)) {
        change(Arc::make_mut(&mut self.styles[node]));
        if let Some(style) = self.on_line.get_mut(&node) { change(Arc::make_mut(style)); }
    }

    fn add(&mut self, node: Node, style: Arc<Style>, home: (usize, usize)) -> usize {
        self.nodes.push(node);
        self.styles.push(style);
        self.opacities.push(None);
        self.added.push(home);
        self.nodes.len() - 1
    }

    /// The element of the document that a node belongs to.
    fn home(&self, node: usize) -> usize { node.checked_sub(self.doc.nodes.len()).map_or(node, |at| self.added[at].1) }

    /// An element with the style that a child of another one has.
    fn element(&mut self, like: usize, home: usize, children: Vec<usize>) -> usize {
        let kind = NodeKind::Element { tag: MADE.into(), expanded_name: Vec::new(), id: None, href: None, attrs: Vec::new() };
        let home = self.home(home);
        let style = Arc::new(Style::inherited(&self.styles[like]));
        let node = self.add(Node { kind, children, namespace: Namespace::Html }, style, (home, home));
        if let Some(style) = self.on_line.get(&like).map(|style| Arc::new(Style::inherited(style))) { self.on_line.insert(node, style); }
        node
    }

    /// A box that no line divides.
    fn made(&mut self, container: usize, children: Vec<usize>) -> usize {
        let node = self.element(container, container, children);
        self.edit(node, |style| {
            style.white_space = unbroken(style.white_space);
            style.direction_scope = css::DirectionScope::Isolate;
        });
        node
    }

    /// The children of an element, and those taken out of elements without a box.
    fn children(&mut self, node: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut steps: Vec<usize> = self.nodes[node].children.iter().rev().copied().collect();
        while let Some(node) = steps.pop() {
            if matches!(self.nodes[node].kind, NodeKind::Element { .. }) && self.styles[node].display == Display::Contents {
                steps.extend(std::mem::take(&mut self.nodes[node].children).into_iter().rev());
            } else { out.push(node); }
        }
        out
    }

    fn content(&self, node: usize) -> String {
        let mut out = String::new();
        let mut steps = vec![node];
        while let Some(node) = steps.pop() {
            if let Some(text) = self.text(node) { out.push_str(text); }
            steps.extend(self.nodes[node].children.iter().rev());
        }
        out
    }

    /// About how wide some text is, to find out if annotations fit.
    fn about(&self, nodes: &[usize]) -> f32 {
        let mut width = 0.0;
        let mut steps = nodes.to_vec();
        while let Some(node) = steps.pop() {
            if let Some(text) = self.text(node) {
                width += text.trim_matches(text_breaks::blank).chars().map(|character| if text_breaks::wide(character) { 1.0 } else { 0.55 }).sum::<f32>() * self.styles[node].font_size;
            }
            steps.extend(&self.nodes[node].children);
        }
        width
    }

    /// Put parts that no annotated text holds into one.
    fn wrap(&mut self, parent: usize) {
        let children = self.nodes[parent].children.clone();
        if self.styles[parent].ruby_block() {
            let made = self.element(parent, parent, children);
            self.edit(made, |style| style.display_alias = Some("ruby"));
            self.edit(parent, |style| style.display_alias = None);
            self.nodes[parent].children = vec![made];
            return;
        }
        let around = self.role(parent);
        let (mut out, mut run, mut last) = (Vec::new(), Vec::new(), 0);
        let close = |tree: &mut Self, run: &mut Vec<usize>, last: &mut usize, out: &mut Vec<usize>| {
            if run.is_empty() { return; }
            let rest = run.split_off(*last);
            let made = tree.element(parent, parent, std::mem::take(run));
            tree.edit(made, |style| style.display_alias = Some("ruby"));
            out.push(made);
            out.extend(rest);
            *last = 0;
        };
        for child in children {
            if self.flows(child) && self.role(child).is_some_and(|role| !proper(role, around)) {
                run.push(child);
                last = run.len();
            } else if !run.is_empty() && (!self.flows(child) || self.text(child).is_some_and(blank)) {
                run.push(child);
            } else {
                close(self, &mut run, &mut last, &mut out);
                out.push(child);
            }
        }
        close(self, &mut run, &mut last, &mut out);
        self.nodes[parent].children = out;
    }

    /// The parts of an element with one of the roles.
    fn items(&mut self, parent: usize, around: Role) -> Vec<Item> {
        let mut out = Vec::new();
        let mut run: Vec<usize> = Vec::new();
        for child in self.children(parent) {
            let role = self.role(child).filter(|&role| role != Role::Container && self.flows(child) && proper(role, Some(around)));
            let Some(role) = role else { run.push(child); continue };
            self.close(parent, around, &mut run, &mut out);
            out.push(match role {
                Role::Base => Item::Base(Base { nodes: vec![child], own: Some(child), text: self.content(child) }),
                Role::BaseContainer => { let inner = self.items(child, role); Item::Bases(child, edges(inner)) }
                Role::TextContainer => { let inner = self.items(child, role); Item::Texts(child, edges(inner)) }
                _ => Item::Text(child, false),
            });
        }
        let alone = out.is_empty();
        self.close(parent, around, &mut run, &mut out);
        // An annotation without an element of its own is that of its level.
        if let (true, Role::TextContainer, [Item::Text(note, true)]) = (alone, around, &mut out[..]) {
            self.nodes[parent].children = std::mem::take(&mut self.nodes[*note].children);
            *note = parent;
        }
        out
    }

    /// Content that stands in none of the parts is a part itself.
    fn close(&mut self, parent: usize, around: Role, run: &mut Vec<usize>, out: &mut Vec<Item>) {
        let mut run = std::mem::take(run);
        if run.is_empty() { return; }
        if !run.iter().any(|&node| self.flows(node)) { out.push(Item::Loose(run)); return; }
        if run.iter().all(|&node| !self.flows(node) || self.text(node).is_some_and(blank)) { out.push(Item::White(run)); return; }
        if around == Role::TextContainer {
            let note = self.element(parent, parent, run);
            out.push(Item::Text(note, true));
            return;
        }
        let text = run.iter().map(|&node| self.content(node)).collect();
        // White space at the edges stands outside of the base.
        let holds = |tree: &Self, node: usize| tree.flows(node) && !tree.text(node).is_some_and(|text| blank(text) && collapses(tree.styles[node].white_space));
        let first = run.iter().position(|&node| holds(self, node)).unwrap_or(0);
        let last = run.iter().rposition(|&node| holds(self, node)).unwrap_or(run.len() - 1);
        let mut behind = run.split_off(last + 1);
        let mut own = run.split_off(first);
        if let Some(text) = own.first().and_then(|&node| self.text(node)).filter(|_| collapses(self.styles[own[0]].white_space)) {
            let at = text.len() - text.trim_start_matches(text_breaks::blank).len();
            if at > 0 { run.push(own[0]); own[0] = self.split(parent, own[0], at); }
        }
        let end = own.len() - 1;
        if let Some(text) = self.text(own[end]).filter(|_| collapses(self.styles[own[end]].white_space)) {
            let at = text.trim_end_matches(text_breaks::blank).len();
            if at < text.len() { let rest = self.split(parent, own[end], at); behind.insert(0, rest); }
        }
        if !run.is_empty() { out.push(Item::Loose(run)); }
        out.push(Item::Base(Base { nodes: own, own: None, text }));
        if !behind.is_empty() { out.push(Item::Loose(behind)); }
    }

    /// Divide a text, and give back the second part.
    fn split(&mut self, parent: usize, node: usize, at: usize) -> usize {
        let text = self.text(node).unwrap_or_default();
        let (before, after) = (text[..at].to_string(), text[at..].to_string());
        let text_node = |text: String| Node { kind: NodeKind::Text(text.into()), children: Vec::new(), namespace: Namespace::None };
        self.nodes[node] = text_node(before);
        let home = (node.checked_sub(self.doc.nodes.len()).map_or(node, |at| self.added[at].0), self.home(parent));
        let other = self.add(text_node(after), self.styles[node].clone(), home);
        if let Some(style) = self.on_line.get(&node).cloned() { self.on_line.insert(other, style); }
        other
    }

    /// Nothing in this annotation shows.
    fn hide(&mut self, node: usize) {
        self.edit(node, |style| style.display = Display::None);
        self.nodes[node].children.clear();
    }

    /// No line ends in this node.
    fn unbroken(&mut self, node: usize) {
        let mut steps = vec![node];
        while let Some(node) = steps.pop() {
            self.edit(node, |style| style.white_space = unbroken(style.white_space));
            if !self.styles[node].display.atomic_inline() && self.flows(node) { steps.extend(&self.nodes[node].children); }
        }
    }

    /// Make an element an annotation. It is a box of its own behind its base.
    fn note(&mut self, node: usize, side: Side) {
        self.unbroken(node);
        let mut steps = vec![node];
        while let Some(at) = steps.pop() {
            let ends = matches!(&self.nodes[at].kind, NodeKind::Element { tag, .. } if tag == "br");
            if let Some(text) = self.text(at).filter(|text| text.contains(['\n', '\r'])) {
                let text = text.replace(['\n', '\r'], " ");
                self.nodes[at].kind = NodeKind::Text(text.into());
            }
            if ends { self.edit(at, |style| style.display = Display::None); }
            if at != node && self.styles[at].display.atomic_inline() { continue; }
            steps.extend(&self.nodes[at].children);
            if ends { continue; }
            let children = std::mem::take(&mut self.nodes[at].children);
            let mut out = Vec::new();
            for child in children {
                out.push(child);
                if !matches!(&self.nodes[child].kind, NodeKind::Element { tag, .. } if tag == "br") { continue; }
                // A forced end of a line is only a space here.
                let (style, home) = (self.styles[at].clone(), self.home(at));
                out.push(self.add(Node { kind: NodeKind::Text(" ".to_string().into()), children: Vec::new(), namespace: Namespace::None }, style, (home, home)));
            }
            self.nodes[at].children = out;
        }
        if side == Side::Between {
            let texts: Vec<usize> = self.nodes[node].children.iter().copied().filter(|&child| self.text(child).is_some()).collect();
            for node in texts.into_iter().chain([node]) { self.edit(node, |style| style.writing.mode = WritingMode::VerticalRl); }
        }
        self.edit(node, |style| {
            (style.display, style.display_alias) = (Display::InlineBlock, None);
            (style.width, style.height, style.min_width, style.min_height) = (Length::Auto, Length::Auto, Length::Auto, Length::Auto);
            (style.max_width, style.max_height) = (None, None);
            (style.baseline_shift, style.alignment_baseline) = (BaselineShift::NONE, AlignmentBaseline::Baseline);
            style.text_indent = Default::default();
            style.overflow = Default::default();
            (style.align, style.align_end) = (Align::Center, None);
        });
    }
}

fn collapses(mode: WhiteSpace) -> bool { matches!(mode, WhiteSpace::Normal | WhiteSpace::NoWrap) }

/// The parts of a level without the white space at its edges.
fn edges(mut items: Vec<Item>) -> Vec<Item> {
    if items.len() < 2 { return items; }
    if matches!(items.last(), Some(Item::White(_))) { items.pop(); }
    if matches!(items.first(), Some(Item::White(_))) { items.remove(0); }
    items
}

/// Where a column stands in its line.
#[derive(Clone, Copy, Debug, Default)]
struct Room {
    /// The width of the widest part, and of the annotations over it.
    width: i32,
    /// What goes between the letters of the base.
    fill: i32,
    /// From the annotations to the end of the widest part.
    tail: i32,
    /// How far the annotations go over the text before and behind it.
    over: [i32; 2],
}

#[derive(Clone, Copy, Debug, Default)]
struct Wide { width: i32, pad: i32 }

/// What the layout knows of the annotated texts.
#[derive(Default)]
pub(super) struct Ruby {
    line: OnLine,
    found: Arc<Found>,
    columns: HashMap<usize, usize>,
    groups: HashMap<usize, Room>,
    /// What lines can divide, with the room of its first, its widest and its
    /// last part.
    parts: HashMap<usize, (Arc<parts::Parts>, [i32; 3])>,
    /// The children that a node has on the current line, if not all.
    cuts: HashMap<usize, std::ops::Range<usize>>,
    rooms: Vec<Room>,
    wides: HashMap<usize, Wide>,
    /// The room that each part needs which no line divides.
    units: HashMap<usize, (i32, [i32; 2])>,
    /// The texts in those parts.
    inside: HashMap<usize, usize>,
    /// The boxes of annotations.
    pub(super) atoms: HashSet<usize>,
    filling: bool,
}

impl Ruby {
    pub(super) fn new(found: Arc<Found>) -> Self {
        let columns = found.columns.iter().enumerate().map(|(at, column)| (column.node, at)).collect();
        Self { columns, rooms: vec![Room::default(); found.columns.len()], found, ..Self::default() }
    }

    pub(super) fn none(&self) -> bool { self.found.segments.is_empty() }
    pub(super) fn on_line(&self) -> bool { !self.line.notes.is_empty() || !self.line.rows.is_empty() }
    /// Whether a node stands over or under the line, and not in it.
    pub(super) fn aside(&self, node: usize) -> bool { !self.none() && self.found.notes.get(&node).is_some_and(|note| note.side != Side::Between) }
    pub(super) fn note(&self, node: usize) -> bool { !self.none() && self.found.notes.contains_key(&node) }
    pub(super) fn unit(&self, node: usize) -> bool { !self.none() && self.found.units.contains_key(&node) }
    /// The room for such a part in its line, if it is known.
    pub(super) fn unit_width(&self, node: usize) -> Option<i32> { self.units.get(&node).map(|unit| unit.0) }
    /// The room of the first, the widest and the last part, if lines can end
    /// in it.
    pub(super) fn least(&self, node: usize) -> Option<[i32; 3]> { self.parts.get(&node).map(|parts| parts.1) }
    /// The children that a node has on the current line, if not all.
    pub(super) fn cut(&self, node: usize) -> Option<std::ops::Range<usize>> { if self.cuts.is_empty() { None } else { self.cuts.get(&node).cloned() } }
    /// The room between the letters of a base that is narrower than its
    /// annotations.
    pub(super) fn fill(&self, node: usize) -> i32 { self.columns.get(&node).map_or(0, |&at| self.rooms[at].fill) }
    /// How far annotations go over the text on both sides of such a part.
    pub(super) fn over(&self, node: usize) -> i32 { self.units.get(&node).map_or(0, |unit| unit.1[0] + unit.1[1]) }
    /// Whether a box of the line is an annotation.
    pub(super) fn holds(&self, atom: usize) -> bool { !self.atoms.is_empty() && self.atoms.contains(&atom) }
    /// Whether the line cannot be stretched between two texts.
    pub(super) fn stiff(&self, one: usize, other: usize) -> bool {
        !self.filling && !self.inside.is_empty() && self.inside.get(&one).is_some_and(|unit| self.inside.get(&other) == Some(unit))
    }
}

/// An annotation in the current line, and a column.
#[derive(Clone, Copy, Debug)]
struct Placed { atom: usize, note: Note, above: i32, below: i32 }

#[derive(Clone, Copy, Debug)]
struct Row { segment: usize, column: usize, from: usize, to: usize, over: i32 }

/// What lines that are not complete have of them. Lines in a box of another
/// line are complete before that one goes on.
#[derive(Default)]
struct OnLine { notes: Vec<Placed>, rows: Vec<Row> }

impl Engine<'_> {
    /// Find the widths of all columns, the inner ones first.
    #[inline(never)]
    pub(super) fn measure_ruby(&mut self) {
        if self.ruby.none() { return; }
        self.breaks.needed = true;
        let found = self.ruby.found.clone();
        for &unit in found.units.keys() {
            let mut steps = vec![unit];
            while let Some(node) = steps.pop() {
                if found.notes.contains_key(&node) { continue; }
                // The outer one counts for a text in several.
                if matches!(self.doc.nodes[node].kind, NodeKind::Text(_) | NodeKind::Cdata(_)) {
                    let depth = |unit: usize| found.segments[found.units[&unit]].depth;
                    let known = self.ruby.inside.entry(node).or_insert(unit);
                    if depth(unit) < depth(*known) { *known = unit; }
                }
                steps.extend(self.layout_children(node));
            }
        }
        let mut order: Vec<usize> = (0..found.segments.len()).collect();
        order.sort_by_key(|&at| std::cmp::Reverse(found.segments[at].depth));
        for at in order { if self.finished() { return; } self.measure_segment(&found, at); }
    }

    fn levels_above(&self, node: usize) -> usize { std::iter::successors(self.parents[node], |&at| self.parents[at]).count() }

    /// The element with the annotated text that a part belongs to. One that
    /// goes over the end of a first line has two parts.
    fn annotated_text(&self, node: usize) -> usize {
        std::iter::successors(self.parents[node], |&at| self.parents[at])
            .find(|at| !self.ruby.columns.contains_key(at) && !self.ruby.groups.contains_key(at) && !self.ruby.found.units.contains_key(at)).unwrap_or(node)
    }

    fn forget(&mut self, node: usize) {
        self.intrinsics[node] = None;
        self.intrinsic_inline.remove(&node);
    }

    fn pixels(&self, width: i32) -> Length { Length::Px(width as f32 / self.zoom) }

    /// The room that an annotation needs, and its own edges.
    fn note_width(&mut self, node: usize, depth: usize) -> (i32, i32) {
        let style = self.styles[node].clone();
        let margin = self.edges(style.margin.clone(), 0, &style, true);
        let own = self.intrinsic(node, depth).preferred;
        (own.saturating_add(margin[1] + margin[3]).max(0), margin[1] + margin[3])
    }

    /// The widths of the base of a column, and of its widest part.
    fn column_widths(&mut self, column: &Column, depth: usize) -> (i32, i32) {
        self.forget(column.node);
        let base = self.intrinsic(column.node, depth).preferred;
        let most = column.notes.iter().map(|&note| self.note_width(note, depth + 1).0).max().unwrap_or(0).max(base);
        self.forget(column.node);
        (base, most)
    }

    fn measure_segment(&mut self, found: &Found, place: usize) {
        let segment = &found.segments[place];
        let depth = self.levels_above(found.columns[segment.columns.start].node) + 1;
        // Their own metrics count, and not the height of a line.
        for &node in &segment.notes {
            let note = found.notes[&node];
            let (ascent, descent) = self.font_metrics(&self.styles[node]);
            let height = self.pixels(ascent.saturating_add(descent));
            let (base, below) = self.font_metrics(&self.styles[self.annotated_text(node)]);
            let least = self.pixels(base.saturating_add(below));
            let style = Arc::make_mut(&mut self.styles[node]);
            style.line_height = LineHeight::Length(height);
            if note.side == Side::Between { style.min_height = least; }
        }
        let mut bases = Vec::new();
        for at in segment.columns.clone() {
            let widths = self.column_widths(&found.columns[at], depth);
            bases.push(widths);
            self.ruby.rooms[at].width = widths.1;
        }
        for (at, &unit) in segment.units.iter().enumerate() {
            let own = if segment.group.is_some() { 0..bases.len() } else { at..at + 1 };
            let columns = segment.columns.start + own.start..segment.columns.start + own.end;
            let alone = segment.group.is_some() || self.ruby.columns.contains_key(&unit);
            let beside = if segment.overhangs && alone { self.kana_beside(unit) } else { [false; 2] };
            let parts = self.find_parts(found, place, unit, columns.clone(), &bases[own.clone()], beside, depth);
            let known = self.settle_unit(found, segment, unit, columns, &mut bases[own], beside, true, depth);
            self.ruby.units.insert(unit, known);
            if let Some(parts) = parts {
                let least = self.least_parts(&parts);
                self.ruby.parts.insert(unit, (Arc::new(parts), least));
            }
        }
    }

    /// Give something that stands on one line the room that it needs there. Its
    /// own room comes back, and how far annotations go over the text beside it.
    #[allow(clippy::too_many_arguments)]
    fn settle_unit(&mut self, found: &Found, segment: &Segment, unit: usize, columns: std::ops::Range<usize>, bases: &mut [(i32, i32)], beside: [bool; 2], last: bool, depth: usize) -> (i32, [i32; 2]) {
        if let Some(group) = &segment.group {
            let children = self.layout_children(group.node).to_vec();
            let clear = |engine: &mut Self| {
                engine.forget(group.node);
                for &child in &children { if matches!(engine.doc.nodes[child].kind, NodeKind::Element { .. }) { engine.forget(child); } }
                for at in columns.clone() { engine.forget(found.columns[at].node); }
                for &note in &group.notes { engine.forget(note); }
            };
            clear(self);
            let mut whole = self.intrinsic(group.node, depth).preferred;
            for &(base, most) in &*bases { whole = whole.saturating_add(most - base); }
            let most = group.notes.iter().map(|&note| self.note_width(note, depth).0).max().unwrap_or(0);
            let more = (most - whole).max(0);
            let count = bases.len() as i32;
            for (at, base) in bases.iter_mut().enumerate() {
                let share = (i64::from(more) * (at as i64 + 1) / i64::from(count) - i64::from(more) * at as i64 / i64::from(count)) as i32;
                base.1 = base.1.saturating_add(share);
            }
            clear(self);
            self.ruby.groups.insert(group.node, Room { width: whole.max(most), ..Room::default() });
        }
        let mut sides = Vec::new();
        for (at, &mut (base, width)) in columns.clone().zip(bases) {
            let space = last || at + 1 < columns.end;
            sides.push(self.settle_column(&found.columns[at], at, base, width, space, depth));
        }
        if let Some(group) = &segment.group {
            let width = self.ruby.groups[&group.node].width;
            for &note in &group.notes { self.settle_note(found, note, width, depth); }
        }
        // The text around it can be under the annotations.
        let mut over = [0; 2];
        if beside != [false; 2] {
            let (first, last) = (columns.start, columns.end - 1);
            let sides = [sides[0][0], sides[last - first][1]];
            let notes = segment.columns.clone().flat_map(|at| &found.columns[at].notes).chain(segment.group.iter().flat_map(|group| &group.notes));
            let most = notes.map(|&note| (self.styles[note].font_size * self.zoom / 2.0) as i32).min().unwrap_or(0);
            for side in 0..2 { if beside[side] { over[side] = sides[side].min(most).max(0); } }
            self.move_edge(found.columns[first].node, 0, over[0]);
            self.move_edge(found.columns[last].node, 1, over[1]);
            self.ruby.rooms[first].over[0] = over[0];
            self.ruby.rooms[last].over[1] = over[1];
            if let Some(room) = self.ruby.groups.get_mut(&unit) { room.tail = over[1]; }
        }
        self.forget(unit);
        for at in columns { self.forget(found.columns[at].node); }
        let style = self.styles[unit].clone();
        let margin = self.edges(style.margin.clone(), 0, &style, true);
        let width = self.intrinsic(unit, depth).preferred.saturating_add(margin[1] + margin[3] + self.ruby.fill(unit));
        (width, over)
    }

    /// The side of a box where its lines begin, and where they end.
    fn inline_sides(&self, node: usize) -> [usize; 2] { if self.begins_right(node) { [1, 3] } else { [3, 1] } }

    /// Let a column begin later or end earlier by so much.
    fn move_edge(&mut self, node: usize, side: usize, width: i32) {
        if width == 0 { return; }
        let at = self.inline_sides(node)[side];
        let style = self.styles[node].clone();
        let own = self.edges(style.margin.clone(), 0, &style, true)[at];
        let length = self.pixels(own - width);
        Arc::make_mut(&mut self.styles[node]).margin[at] = length;
    }

    /// Give a column its width, and find what stands beside its base.
    fn settle_column(&mut self, column: &Column, at: usize, base: i32, width: i32, space: bool, depth: usize) -> [i32; 2] {
        let content = column.own.unwrap_or(column.node);
        let (start, fill, end) = self.spread(content, column.spread, width.saturating_sub(base).max(0));
        let sides = self.inline_sides(content);
        for (side, room) in sides.into_iter().zip([start, end]) {
            if room == 0 { continue; }
            let style = self.styles[content].clone();
            let own = self.edges(style.padding.clone(), 0, &style, false)[side];
            let length = self.pixels(own.saturating_add(room));
            // The room in an element belongs to it, as its padding does.
            let style = Arc::make_mut(&mut self.styles[content]);
            if column.own.is_some() { style.padding[side] = length; } else { style.margin[side] = length; }
        }
        if let Some(note) = column.space.filter(|_| space) {
            let space = self.collapsed_space_width(&self.styles[note]);
            self.move_edge(column.node, 1, -space);
        }
        self.forget(content);
        self.forget(column.node);
        let found = self.ruby.found.clone();
        for &note in &column.notes { self.settle_note(&found, note, width, depth); }
        self.ruby.rooms[at] = Room { width, fill, tail: if column.own.is_some() { 0 } else { end }, over: [0; 2] };
        [start, end]
    }

    /// Give an annotation the width of what it stands over.
    fn settle_note(&mut self, found: &Found, node: usize, width: i32, depth: usize) {
        let (own, _) = self.note_width(node, depth);
        let (start, fill, _) = self.spread(node, found.notes[&node].spread, width.saturating_sub(own).max(0));
        let rtl = self.styles[node].spacing_rtl;
        let begins = found.notes[&node].spread == Spread::Start;
        let style = Arc::make_mut(&mut self.styles[node]);
        (style.align, style.align_last) = if fill > 0 { (Align::Justify, LastAlign::Justify) }
            else if begins { (if rtl { Align::Right } else { Align::Left }, LastAlign::Auto) }
            else { (Align::Center, LastAlign::Auto) };
        self.ruby.wides.insert(node, Wide { width, pad: if fill > 0 { start } else { 0 } });
    }

    /// Divide a room among the start, the places between letters and the end.
    /// https://www.w3.org/TR/css-ruby-1/#ruby-align-property
    fn spread(&mut self, node: usize, spread: Spread, room: i32) -> (i32, i32, i32) {
        if room == 0 { return (0, 0, 0); }
        if spread == Spread::Start { return (0, 0, room); }
        let places = if spread == Spread::Center { 0 } else { self.places_between(node) as i32 };
        if places == 0 { return (room / 2, 0, room - room / 2); }
        if spread == Spread::Between { return (0, room, 0); }
        let side = room / (places + 1) / 2;
        (side, room - 2 * side, side)
    }

    /// How many places of a content can be stretched.
    fn places_between(&mut self, node: usize) -> usize {
        let (mut count, mut steps, mut last) = (0, vec![node], None);
        while let Some(node) = steps.pop() {
            match &self.doc.nodes[node].kind {
                NodeKind::Text(_) | NodeKind::Cdata(_) => {
                    let Some(text) = self.laid_text(node) else { continue };
                    let text = text.to_string();
                    let (mut letters, mut inside) = (Letters::default(), false);
                    for character in text.chars() {
                        let room = letters.room(character);
                        if crate::text::unseen(character) { continue; }
                        let mark = crate::text_graphemes::goes_with(character);
                        let letter = Letter::of(character).map(|side| (justify::Group::of(character), side, node));
                        if let (Some((one, before, from)), Some((other, side, _)), false) = (last, letter, mark) {
                            if (!inside || room) && justify::joint(self.method(from, node), self.styles[node].language == Some(*b"KOR "), (one, before), (other, side)).is_some() { count += 1; }
                        }
                        if let Some((justify::Group::Space, ..)) = letter {
                            if !matches!(self.styles[node].text_justify, TextJustify::None | TextJustify::Ruby) { count += 1; }
                        }
                        inside = true;
                        if !mark { last = letter; }
                    }
                }
                NodeKind::Element { .. } => {
                    let style = &self.styles[node];
                    if self.ruby.note(node) && !steps.is_empty() || style.display == Display::None { continue; }
                    if steps.len() + count > 0 && style.display.atomic_inline() && !self.ruby.note(node) { last = None; continue; }
                    steps.extend(self.layout_children(node).iter().rev().filter(|&&child| !self.ruby.note(child)));
                }
                _ => {}
            }
        }
        count
    }

    /// The places of a part among the characters of its block.
    fn unit_places(&mut self, unit: usize) -> Option<(line_breaks::Known, usize)> {
        let known = self.known_unit(unit)?;
        let pieces = &known.lines.pieces;
        let end = pieces[pieces.partition_point(|piece| piece.0 < known.start)..].iter().find(|piece| matches!(piece.1, Piece::Leave(node) if node == unit))?.0;
        Some((known, end))
    }

    /// Whether small letters before and behind a part have room over them.
    fn kana_beside(&mut self, unit: usize) -> [bool; 2] {
        // What is next to it in the text can be elsewhere on such a line.
        if self.begins_right(unit) { return [false; 2]; }
        let Some((known, end)) = self.unit_places(unit) else { return [false; 2] };
        let size = self.styles[unit].font_size;
        [known.start.checked_sub(1), Some(end)].map(|at| at.is_some_and(|at| {
            let Some(&character) = known.lines.text.get(at) else { return false };
            let kana = character == '\u{30fc}' || matches!(crate::font_shaping::script(character).as_ref(), Some(b"hira" | b"kana"));
            if !kana { return false; }
            let pieces = &known.lines.pieces;
            let owner = pieces[..pieces.partition_point(|piece| piece.0 <= at)].iter().rev().find_map(|piece| if let Piece::Text(node) = piece.1 { Some(node) } else { None });
            owner.is_some_and(|node| !self.ruby.inside.contains_key(&node) && self.styles[node].font_size <= size
                && std::iter::successors(self.parents[unit], |&at| self.parents[at]).any(|around| self.parents[node] == Some(around)))
        }))
    }

    /// Lay out a part of an annotated text. False if the node is none.
    #[inline(never)]
    pub(super) fn ruby_box(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) -> bool {
        let found = self.ruby.found.clone();
        if let Some(&note) = found.notes.get(&index) {
            if let Some(id) = self.anchor_label(index) { self.anchor(index, id, self.here()); }
            self.place_note(index, note, style, link, depth);
            return true;
        }
        let column = self.ruby.columns.get(&index).copied();
        let unit = self.ruby.units.get(&index).copied();
        if column.is_none() && unit.is_none() { return false; }
        if unit.is_some() && self.ruby_parts(index, link, depth) { return true; }
        if let Some((width, over)) = unit { self.begin_unit(index, width, over); }
        let Some(at) = column else { self.inline(index, style, link, depth); return true };
        let from = self.atoms.len();
        self.place_column(index, at, style, link, depth);
        let segment = found.segments.partition_point(|segment| segment.columns.end <= at);
        self.ruby.line.rows.push(Row { segment, column: at, from, to: self.atoms.len(), over: self.ruby.rooms[at].over[1] });
        true
    }

    /// Lay out a base in the room of its column.
    fn place_column(&mut self, index: usize, at: usize, style: &Style, link: Option<usize>, depth: usize) {
        let over = self.ruby.rooms[at].over[0];
        let from = self.atoms.len();
        if over > 0 && self.flow.atoms.is_empty() {
            // Nothing is before the start of a line.
            let mut whole = style.clone();
            let side = self.inline_sides(index)[0];
            whole.margin[side] = self.pixels(self.edges(style.margin.clone(), 0, style, true)[side] + over);
            self.inline(index, &whole, link, depth);
        } else { self.inline(index, style, link, depth); }
        self.fill_column(from, self.ruby.rooms[at].fill);
    }

    /// Whether a line can end before such a part.
    pub(super) fn ends_before(&mut self, unit: usize) -> bool {
        let parent = self.parents[unit].unwrap_or(unit);
        let Some(known) = self.known_unit(unit).filter(|_| wraps(self.styles[parent].white_space)) else { return false };
        known.lines.breaks.get(known.start).is_some_and(|place| place.soft())
    }

    /// End the line before a part that does not fit in it.
    fn begin_unit(&mut self, unit: usize, width: i32, over: [i32; 2]) {
        let Some((known, end)) = self.unit_places(unit) else { return };
        let gap = if self.flow.space_pending && !self.flow.atoms.is_empty() { self.flow.pending_space_width } else { 0 };
        let most = width.saturating_add(over[1]).max(width.saturating_add(self.ahead_of(&known.lines, end, false, Some(unit))));
        let place = known.lines.breaks.get(known.start).copied().unwrap_or(Break::Never);
        let parent = self.parents[unit].unwrap_or(unit);
        if !self.flow.atoms.is_empty() && place.soft() && wraps(self.styles[parent].white_space)
            && self.flow.x.saturating_add(gap).saturating_add(most) > self.flow.line_end() {
            self.end_line_at(place);
            self.flow.space_pending = false;
        }
        self.make_room(most.saturating_add(gap));
    }

    /// Stretch the base of a column.
    fn fill_column(&mut self, from: usize, room: i32) {
        if room <= 0 { return; }
        let place = self.flow.atoms.partition_point(|&atom| atom < from);
        let own = self.flow.atoms.split_off(place);
        let before = std::mem::replace(&mut self.flow.atoms, own);
        let gaps = std::mem::take(&mut self.flow.gaps);
        let (outer, inner): (Vec<_>, Vec<_>) = gaps.into_iter().partition(|gap| gap.0 < place);
        self.flow.gaps = inner.into_iter().map(|gap| (gap.0 - place, gap.1)).collect();
        self.ruby.filling = true;
        if !self.fill_line(room) { self.flow.x = self.flow.x.saturating_add(room); }
        self.ruby.filling = false;
        let own = std::mem::replace(&mut self.flow.atoms, before);
        self.flow.atoms.extend(own);
        self.flow.gaps = outer;
    }

    /// Lay out an annotation behind its base. Its height follows when the line
    /// is complete.
    fn place_note(&mut self, index: usize, note: Note, style: &Style, link: Option<usize>, depth: usize) {
        if note.side == Side::Between {
            let weightless = std::mem::replace(&mut self.flow.weightless, true);
            self.inline_block(index, style, link, depth);
            self.flow.weightless = weightless;
            let Some(&atom) = self.flow.atoms.last() else { return };
            self.ruby.atoms.insert(atom);
            let margin = self.edges(style.margin.clone(), 0, style, true);
            self.ruby.line.notes.push(Placed { atom, note, above: margin[0], below: self.atoms[atom].height + margin[2] });
            return;
        }
        let Wide { width, pad } = self.ruby.wides.get(&index).copied().unwrap_or_default();
        let tail = match note.column { Some(at) => self.ruby.rooms[at].tail, None => self.parents[index].and_then(|group| self.ruby.groups.get(&group)).map_or(0, |room| room.tail) };
        let margin = self.edges(style.margin.clone(), 0, style, true);
        let mut padding = self.edges(style.padding.clone(), 0, style, false);
        let border = self.border(style, 0);
        padding[1] += pad;
        padding[3] += pad;
        let edges = padding[1] + padding[3] + border[1] + border[3];
        let inner = width.saturating_sub(margin[1] + margin[3] + edges).max(0);
        let outer = inner + edges;
        let strut = self.root_strut(style);
        let flow = Flow::new(0, outer.max(1), 0, style.align, style.white_space, strut);
        let previous = std::mem::replace(&mut self.flow, flow);
        let context = self.inline_context.replace(index);
        let separator = self.pending_separator;
        let start = self.mark();
        let used = self.inline_block_style(style, padding, border, inner, previous.definite_height);
        self.block(index, &used, link, depth);
        let height = self.flow.y.max(0);
        let span = Span { start, end: self.mark() };
        let baseline = self.atoms[start.atoms..span.end.atoms].iter().find(|atom| atom.context == Some(index)).map_or(height, |atom| self.finished_baseline(atom));
        let baseline = if self.mirrored { height - baseline } else { baseline };
        if let Some(first) = self.leaves.runs.get_mut(start.leaves.runs) {
            first.separator_before = if start.leaves.runs == 0 { "" } else { separator };
            self.pending_separator = "";
        } else { self.pending_separator = separator; }
        self.flow = previous;
        self.inline_context = context;
        let before = if self.begins_right(index) { -tail + margin[3] } else { tail - width + margin[3] };
        let x = self.flow.x;
        self.move_span(span, x.saturating_add(before), self.flow.y);
        self.used_margins.insert(index, margin);
        let order = self.box_order(index, [0; 2]);
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::InlineBlock(span),
            x,
            y: self.flow.y,
            width: 0,
            height,
            ascent: baseline,
            line: self.line_number,
            link,
            control: self.active_label.filter(|_| link.is_none()),
            context: self.inline_context,
            order,
            stand: self.standing(),
            above: 0,
            overhang: [0; 2],
        });
        let atom = self.atoms.len() - 1;
        self.flow.atoms.push(atom);
        self.ruby.atoms.insert(atom);
        self.ruby.line.notes.push(Placed { atom, note, above: baseline + margin[0], below: height - baseline + margin[2] });
        self.last_inline_unforced = (!self.finished()).then_some((index, false));
    }

    /// Stack the annotations of a complete line outwards from their bases. If
    /// the lines are too near to each other for them, this one gets higher.
    /// https://www.w3.org/TR/css-ruby-1/#line-height
    #[inline(never)]
    pub(super) fn stack_notes(&mut self) {
        let Some(&first) = self.flow.atoms.first() else { return };
        let line = &mut self.ruby.line;
        let own = line.notes.iter().position(|placed| placed.atom >= first).unwrap_or(line.notes.len());
        let notes = line.notes.split_off(own);
        let own = line.rows.iter().position(|row| row.from >= first).unwrap_or(line.rows.len());
        let rows = line.rows.split_off(own);
        let found = self.ruby.found.clone();
        // Nothing is behind the end of a line that an annotation could go over.
        let last = rows.iter().max_by_key(|row| (row.to, row.from)).filter(|row| self.flow.atoms.last().is_some_and(|&atom| (row.from..row.to).contains(&atom)));
        if let Some(row) = last { self.flow.x = self.flow.x.saturating_add(row.over); }
        let mut segments: Vec<usize> = notes.iter().map(|placed| placed.note.segment).collect();
        segments.sort_unstable();
        segments.dedup();
        // What is in a base belongs to the height of it.
        segments.sort_by_key(|&at| std::cmp::Reverse(found.segments[at].depth));
        for at in segments {
            let own: Vec<Placed> = notes.iter().copied().filter(|placed| placed.note.segment == at).collect();
            let stand = self.atoms[own[0].atom].stand;
            let style = self.styles[self.annotated_text(found.columns[own[0].note.column.unwrap_or(found.segments[at].columns.start)].node)].clone();
            let (ascent, descent) = self.font_metrics(&style);
            let all = [ascent.saturating_add(stand.raise), descent.saturating_sub(stand.raise)];
            let extent = |engine: &Self, column: Option<usize>| {
                let mut extent = all;
                for row in rows.iter().filter(|row| row.segment == at && column.is_none_or(|column| row.column == column)) {
                    let atoms = &engine.flow.atoms;
                    for &atom in &atoms[atoms.partition_point(|&atom| atom < row.from)..atoms.partition_point(|&atom| atom < row.to)] {
                        if own.iter().any(|placed| placed.atom == atom) { continue; }
                        let atom = &engine.atoms[atom];
                        if atom.stand.apart != stand.apart || matches!(atom.kind, AtomKind::Text(run) if engine.leaves.runs[run].text.is_empty()) { continue; }
                        extent[0] = extent[0].max(atom.ascent.saturating_add(atom.stand.raise));
                        extent[1] = extent[1].max((atom.height - atom.ascent).saturating_sub(atom.stand.raise));
                    }
                }
                extent
            };
            let mut around = extent(self, None);
            for placed in own.iter().filter(|placed| placed.note.side == Side::Between) {
                let [top, bottom] = extent(self, placed.note.column);
                let height = placed.above + placed.below;
                let above = if placed.note.spread == Spread::Start { top } else { (top - bottom + height).div_euclid(2) };
                let atom = &mut self.atoms[placed.atom];
                atom.ascent = above - placed.above - atom.stand.raise;
                around = [around[0].max(above), around[1].max(height - above)];
                self.contribute(Stand { raise: 0, ..stand }, above, height - above);
            }
            let mut levels: Vec<&Placed> = own.iter().filter(|placed| placed.note.side != Side::Between).collect();
            if levels.is_empty() { continue; }
            levels.sort_by_key(|placed| placed.note.level);
            for level in levels.chunk_by(|one, other| one.note.level == other.note.level) {
                let above = level.iter().map(|placed| placed.above).max().unwrap_or(0);
                let below = level.iter().map(|placed| placed.below).max().unwrap_or(0);
                // The height of their baseline over that of the line.
                let over = level[0].note.side == Side::Over;
                let baseline = if over { around[0].saturating_add(below) } else { -around[1].saturating_add(above) };
                let side = &mut around[usize::from(!over)];
                *side = side.saturating_add(above + below);
                for placed in level {
                    let atom = &mut self.atoms[placed.atom];
                    atom.ascent = baseline.saturating_add(atom.ascent) - atom.stand.raise;
                }
            }
            for row in rows.iter().filter(|row| row.segment == at) { self.text_marks.beyond(row.from..row.to, around); }
            self.make_way(&style, stand, around);
        }
    }

    /// Make a line higher that has too little room for what stands over and
    /// under a text with this style.
    pub(super) fn make_way(&mut self, style: &Style, stand: Stand, around: [i32; 2]) {
        let (ascent, descent) = self.line_metrics(style);
        let line = [ascent.saturating_add(stand.raise), descent.saturating_sub(stand.raise)];
        let needed = [around[0].saturating_sub(line[0]), around[1].saturating_sub(line[1])];
        let more = needed[0].saturating_add(needed[1]);
        if more <= 0 { return; }
        let [over, under] = if needed[0] <= 0 { [0, more] } else if needed[1] <= 0 { [more, 0] } else { needed };
        self.contribute(Stand { raise: 0, ..stand }, line[0].saturating_add(over), line[1].saturating_add(under));
    }
}

#[cfg(test)]
#[path = "layout_ruby_tests.rs"]
mod tests;
