//! Parts of elements that have a box of their own without being elements: the
//! content that style sheets add, and the first letters and lines of blocks. A page that has some is laid
//! out with a tree of its own, where each is an element behind all nodes of the
//! document. Everything that leaves the layout names the nodes of the document
//! again.
//! https://www.w3.org/TR/css-pseudo-4/#first-letter-pseudo
use super::*;
use super::first_line::{Cut, Lines, Mark};
use crate::html::{Namespace, Node};
use crate::text_breaks;
use std::borrow::Cow;
use std::sync::Arc;

/// No parser gives these names to an element.
pub(super) const FIRST_LETTER: &str = "::first-letter";
/// The punctuation before and behind the letter, inside of its box.
const PARTS: [&str; 2] = ["::prefix", "::suffix"];
const FIRST_LINE: &str = "::first-line";

pub(super) struct PseudoTree<'a> {
    source: &'a Document,
    nodes: Vec<Node>,
    styles: Vec<Arc<Style>>,
    opacities: Vec<Option<f64>>,
    homes: Homes,
    lines: Vec<FirstLine>,
    /// The styles of nodes on first lines.
    on_line: HashMap<usize, Arc<Style>>,
    /// The lines in drawings, whose blocks are laid out on their own.
    later: Arc<css::first_line::FirstLines>,
    parents: Vec<Option<usize>>,
    ruby: Arc<ruby::Found>,
}

/// What a layout needs.
type Parts = (Document, Vec<Arc<Style>>, css::ComputedProperties, Homes);

struct FirstLine {
    holder: usize,
    boxes: Vec<Arc<Style>>,
    /// Where the line ends at the latest, whatever fits in it.
    stop: Option<Stop>,
}

#[derive(Clone, Copy)]
enum Stop { Before(Cut), Behind(usize) }

/// The text that each added node belongs to, and the element that holds it.
#[derive(Clone)]
pub(super) struct Homes {
    nodes: usize,
    /// For each added node that is a generated box or in one, the number of
    /// its picture. They are the first ones.
    generated: Arc<Vec<usize>>,
    /// The elements that are pictures, with their numbers.
    replaced: Arc<Vec<(usize, usize)>>,
    added: Vec<(usize, usize)>,
    /// The parts of elements behind the end of a first line, and those before.
    halves: Vec<(usize, usize)>,
    computed: css::ComputedProperties,
    /// The elements that only surround others, and whether lines run down.
    around: Vec<(usize, Vec<usize>, bool)>,
}

impl<'a> PseudoTree<'a> {
    /// The tree with the boxes, or nothing if the page has none. `start` is the
    /// part of the document to lay out, if not all of it. The pictures in boxes
    /// get their sizes under the numbers of their nodes.
    #[inline(never)]
    pub(super) fn new(doc: &'a Document, styles: &[Arc<Style>], computed: &css::ComputedProperties, start: Option<&super::foreign::Start>, sizes: &mut Cow<'_, HashMap<usize, (usize, usize)>>, meter: Option<&mut css::CssBudget<'_>>) -> Result<Option<Self>, String> {
        let letters = computed.first_letters();
        let found = computed.first_lines();
        let (mut lines, mut later) = (Vec::new(), css::first_line::FirstLines::default());
        // The blocks in a drawing are laid out on their own.
        let drawn = |node: usize| doc.nodes.ancestors(node).take_while(|&node| start.map_or(true, |start| start.node() != node)).any(|node| doc.nodes[node].namespace == Namespace::Svg);
        for line in found.iter().flat_map(|found| &found.lines) {
            if start.is_some_and(|start| !start.holds(doc, line.holder)) { continue; }
            if drawn(line.holder) { later.lines.push(line.clone()); } else { lines.push(FirstLine { holder: line.holder, boxes: line.boxes.clone(), stop: None }); }
        }
        let annotated = styles.iter().any(|style| ruby::annotated(style));
        let (generated, replaced) = (computed.generated(), computed.replaced());
        if letters.is_empty() && lines.is_empty() && generated.is_empty() && replaced.is_empty() && !annotated { return Ok(None); }
        if let Some(meter) = meter {
            let times = if lines.is_empty() { 1 } else { 3 };
            meter.work(doc.nodes.len().saturating_mul(times))?;
            meter.copies(doc.nodes.iter().fold(0usize, |sum, node| sum.saturating_add(crate::scripting::layout_node_bytes(node))).saturating_mul(times))?;
        }
        let count = doc.nodes.len();
        let mut nodes: Vec<Node> = Vec::new();
        nodes.try_reserve_exact(count.saturating_add(letters.len().saturating_mul(7)).saturating_add(generated.iter().map(css::generated_content::Generated::nodes).sum::<usize>())).map_err(|_| "The layout has no room for first letters.")?;
        for (node, style) in doc.nodes.iter().zip(styles) {
            // The sources of scripts and style sheets show nowhere.
            let hidden = style.display == Display::None && matches!(node.kind, NodeKind::Text(_) | NodeKind::Cdata(_));
            nodes.push(if hidden { text_node(String::new()) } else { crate::scripting::copy_layout_node(node)? });
        }
        css::generated_content::Replaced::put_all(replaced, doc, &mut nodes);
        for own in replaced {
            // One that is not there takes no room of its own.
            let size = sizes.get(&own.number()).copied().unwrap_or_default();
            sizes.to_mut().insert(own.element, size);
        }
        let mut styles = styles.to_vec();
        let mut on_line = if lines.is_empty() && later.lines.is_empty() { HashMap::new() } else { found.map(|found| found.styles.clone()).unwrap_or_default() };
        let (mut added, mut opacities) = (Vec::new(), Vec::new());
        // These keep their own numbers in the finished layout.
        let (mut numbers, mut boxes) = (Vec::new(), Vec::new());
        let (mut pictured, mut absent) = (false, Vec::new());
        css::generated_content::insert(&mut nodes, generated, |made, _, part| {
            let own = styles.len();
            let part = part.map(|at| (at, &made.parts[at]));
            let number = css::generated_content::Generated::picture(made.element, made.side, part.map(|part| part.0));
            numbers.push(number);
            boxes.push(own - part.map_or(0, |part| part.0 + 1));
            added.push((own, made.element));
            let mut style = made.style_of(part.map(|part| part.1));
            if matches!(part, Some((_, css::generated_content::Part::Picture(_)))) {
                // A picture that is not there yet, or never comes, is no box.
                match sizes.get(&number).copied() {
                    Some(size) => { sizes.to_mut().insert(own, size); pictured = true; }
                    None => Arc::make_mut(&mut style).display = Display::None,
                }
            }
            if part.is_none() { pictured = false; }
            if part.is_some_and(|(at, _)| at + 1 == made.parts.len()) {
                // A marker shows its picture or a text.
                absent.extend(made.left_out(pictured).map(|at| own + at + 1 - made.parts.len()));
            }
            styles.push(style);
            opacities.push(part.is_none().then_some(made.style.opacity));
        });
        for node in absent { if matches!(nodes[node].kind, NodeKind::Text(_)) { nodes[node] = text_node(String::new()); } }
        for letter in letters {
            let parent = if letter.text < count { doc.nodes.parent(letter.text) } else { boxes.get(letter.text - count).copied() };
            let (Some(holder), Some(NodeKind::Text(text) | NodeKind::Cdata(text))) = (parent, nodes.get(letter.text).map(|node| &node.kind)) else { continue };
            let text = text.to_string();
            let Some(place) = nodes[holder].children.iter().position(|&child| child == letter.text) else { continue };
            let home = holder.checked_sub(count).map_or(holder, |at| added[at].1);
            let end = |at: usize| text.char_indices().nth(at).map_or(text.len(), |(at, _)| at);
            let (from, to) = (end(letter.range.start), end(letter.range.end));
            let mut add = |node: Node, style: Arc<Style>, opacity: Option<f64>| {
                nodes.push(node);
                styles.push(style);
                opacities.push(opacity);
                added.push((letter.text, home));
                nodes.len() - 1
            };
            // The text stands in the innermost box.
            let mut boxed = |range: std::ops::Range<usize>, boxes: &[Arc<Style>], tag: &str, before: Vec<usize>, after: Vec<usize>| {
                let inner = &boxes[boxes.len() - 1];
                let plain = if inner.opacity == 1. { inner.clone() } else { Arc::new(Style { opacity: 1., ..Style::clone(inner) }) };
                let own = add(text_node(text[range].to_string()), plain, None);
                let mut children = before.into_iter().chain([own]).chain(after).collect();
                for style in boxes.iter().rev() {
                    let kind = NodeKind::Element { tag: tag.into(), expanded_name: Vec::new(), id: None, href: None, attrs: Vec::new() };
                    children = vec![add(Node { kind, children, namespace: Namespace::Html }, style.clone(), Some(style.opacity))];
                }
                children
            };
            let mut middle = from..to;
            let mut sides = [Vec::new(), Vec::new()];
            for (side, part) in letter.parts.iter().enumerate() {
                let Some(part) = part else { continue };
                let (start, stop) = (end(part.range.start), end(part.range.end));
                if side == 0 { middle.start = stop; } else { middle.end = start; }
                sides[side] = boxed(start..stop, &part.boxes, PARTS[side], Vec::new(), Vec::new());
            }
            let [before, after] = sides;
            let child = boxed(middle, &letter.boxes, FIRST_LETTER, before, after)[0];
            let mut inserted = vec![child];
            if to < text.len() {
                if let Some(style) = on_line.get(&letter.text).cloned() { on_line.insert(nodes.len(), style); }
                let style = styles[letter.text].clone();
                let mut add = |node: Node| { nodes.push(node); styles.push(style.clone()); opacities.push(None); added.push((letter.text, home)); nodes.len() - 1 };
                inserted.push(add(text_node(text[to..].to_string())));
            }
            nodes[letter.text] = text_node(text[..from].to_string());
            nodes[holder].children.splice(place + 1..place + 1, inserted);
        }
        let mut ruby = ruby::Found::default();
        if annotated {
            let mut tree = ruby::Tree { doc, nodes: &mut nodes, styles: &mut styles, opacities: &mut opacities, added: &mut added, on_line: &mut on_line };
            ruby = ruby::Found::arrange(&mut tree, |node| start.is_none_or(|start| start.holds(doc, node)) && !drawn(node));
        }
        if added.is_empty() && replaced.is_empty() && lines.is_empty() && !ruby.any { return Ok(None); }
        let mut parents = Vec::new();
        if !lines.is_empty() {
            parents.resize(nodes.len(), None);
            for (parent, node) in nodes.iter().enumerate() { for &child in &node.children { parents[child] = Some(parent); } }
        }
        if !later.lines.is_empty() { later.styles = on_line.clone(); }
        let around = ruby.containers.iter().filter(|held| held.0 < count).map(|held| (held.0, held.1.clone(), styles[held.0].writing.mode.vertical())).collect();
        let homes = Homes { around, nodes: count, generated: Arc::new(numbers), replaced: Arc::new(replaced.iter().map(|own| (own.element, own.number())).collect()), added, halves: Vec::new(), computed: computed.clone() };
        let mut tree = Self { source: doc, nodes, styles, opacities, homes, lines, on_line, later: Arc::new(later), parents, ruby: Arc::new(ruby) };
        for line in 0..tree.lines.len() { tree.lines[line].stop = tree.stop(tree.lines[line].holder); }
        Ok(Some(tree))
    }

    pub(super) fn lines(&self) -> Lines { Lines::with(self.lines.len(), self.ruby.clone()) }

    /// Where the first line of a block ends, whatever fits in it.
    fn stop(&self, holder: usize) -> Option<Stop> {
        let mut steps: Vec<usize> = self.nodes[holder].children.iter().rev().copied().collect();
        while let Some(node) = steps.pop() {
            let style = self.on_line.get(&node).unwrap_or(&self.styles[node]);
            match &self.nodes[node].kind {
                NodeKind::Text(text) | NodeKind::Cdata(text) => {
                    if style.display == Display::None { continue; }
                    let keeps = css::pseudo_elements::keeps_lines(style.white_space);
                    let ends = |character: char| keeps && matches!(character, '\n' | '\r') || text_breaks::SEPARATORS.contains(&character);
                    let Some((at, _)) = text.char_indices().find(|&(_, character)| ends(character)) else { continue };
                    let length = if text[at..].starts_with("\r\n") { 2 } else { 1 };
                    let count = text[..at].chars().count() + length;
                    return Some(if count == text.chars().count() { Stop::Behind(node) } else { Stop::Before(Cut { node, at: count }) });
                }
                NodeKind::Element { tag, .. } => {
                    if style.display == Display::None { continue; }
                    if style.display != Display::Contents {
                        if style.float != css::FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed) { continue; }
                        if style.display.block_level() { return Some(Stop::Before(Cut { node, at: 0 })); }
                        if tag == "br" && self.nodes[node].namespace == Namespace::Html { return Some(Stop::Behind(node)); }
                        if style.display.atomic_inline() || style.skip_contents || node < self.source.nodes.len() && css::pseudo_elements::stands_alone(self.source, node, tag) { continue; }
                    }
                    steps.extend(self.nodes[node].children.iter().rev());
                }
                _ => {}
            }
        }
        None
    }

    /// The tree for a layout in which the first lines end at these places.
    pub(super) fn with(&mut self, lines: &mut Lines) -> Result<Parts, String> {
        let nodes = if self.lines.is_empty() { std::mem::take(&mut self.nodes) } else {
            self.nodes.iter().map(crate::scripting::copy_layout_node).collect::<Result<_, _>>()?
        };
        let mut round = Round { nodes, styles: self.styles.clone(), opacities: self.opacities.clone(), homes: self.homes.clone(), parents: &self.parents, marks: HashMap::new(), halves: Vec::new() };
        let mut ruby = None;
        for (at, line) in self.lines.iter().enumerate() {
            let cut = lines.cut(at);
            let right = match cut.map(Stop::Before).or(line.stop) {
                Some(stop) => round.divide(line.holder, stop)?,
                None => Vec::new(),
            };
            let halves = std::mem::take(&mut round.halves);
            if halves.iter().any(|half| self.ruby.division(half.0).is_some()) { round.divide_ruby(ruby.get_or_insert_with(|| (*self.ruby).clone()), &halves)?; }
            if let Some(cut) = cut.filter(|cut| cut.at > 0) { round.marks.insert(cut.node, Mark::Ends(at)); }
            let mut left = std::mem::take(&mut round.nodes[line.holder].children);
            // A marker beside the block is not in its line.
            let beside = left.first().is_some_and(|&first| css::generated_content::is_marker(&round.nodes[first]) && round.styles[first].float != css::FloatSide::None);
            let marker = beside.then(|| left.remove(0));
            // What is on the line has the style that it has there.
            let mut steps = left.clone();
            while let Some(node) = steps.pop() {
                if let Some(style) = self.on_line.get(&node) { round.styles[node] = style.clone(); }
                steps.extend(&round.nodes[node].children);
            }
            let place = left.iter().copied().find(|&node| !round.nodes[node].kind.is_nonrendered_node()).map_or(line.holder, |node| round.homes.text(node));
            let mut inside = left;
            for (depth, style) in line.boxes.iter().rev().enumerate() {
                let kind = NodeKind::Element { tag: FIRST_LINE.into(), expanded_name: Vec::new(), id: None, href: None, attrs: Vec::new() };
                let node = round.add(Node { kind, children: inside, namespace: Namespace::Html }, style.clone(), Some(style.opacity), (place, line.holder));
                round.marks.insert(node, if depth == 0 { Mark::Line(at) } else { Mark::Around });
                inside = vec![node];
            }
            inside.extend(right);
            inside.splice(0..0, marker);
            round.nodes[line.holder].children = inside;
            round.marks.insert(line.holder, Mark::Holder(at));
        }
        let Round { nodes, styles, opacities, homes, marks, .. } = round;
        lines.mark(marks);
        lines.ruby = ruby.map_or_else(|| self.ruby.clone(), Arc::new);
        let doc = self.source;
        let tree = css::generated_content::with_nodes(doc, nodes);
        let computed = homes.computed.with_boxes(opacities, self.later.clone());
        Ok((tree, styles, computed, homes))
    }
}

/// A tree with boxes for the first lines.
struct Round<'a> {
    nodes: Vec<Node>,
    styles: Vec<Arc<Style>>,
    opacities: Vec<Option<f64>>,
    homes: Homes,
    parents: &'a [Option<usize>],
    marks: HashMap<usize, Mark>,
    /// The elements that the last end of a line divided, with their rest.
    halves: Vec<(usize, usize)>,
}

impl Round<'_> {
    fn add(&mut self, node: Node, style: Arc<Style>, opacity: Option<f64>, home: (usize, usize)) -> usize {
        self.nodes.push(node);
        self.styles.push(style);
        self.opacities.push(opacity);
        self.homes.added.push(home);
        self.nodes.len() - 1
    }

    /// Take everything behind a place out of a block, and give it back. An
    /// element around the place has a part on both sides.
    fn divide(&mut self, holder: usize, stop: Stop) -> Result<Vec<usize>, String> {
        let (mut node, mut right, mut moves) = match stop {
            Stop::Behind(node) => (node, Vec::new(), false),
            Stop::Before(Cut { node, at: 0 }) => (node, Vec::new(), true),
            Stop::Before(Cut { node, at }) => {
                let (NodeKind::Text(text) | NodeKind::Cdata(text)) = &self.nodes[node].kind else { return Ok(Vec::new()) };
                let at = text.char_indices().nth(at).map_or(text.len(), |(at, _)| at);
                let (before, after) = (text[..at].to_string(), text[at..].to_string());
                self.nodes[node] = text_node(before);
                let home = (self.homes.text(node), self.homes.element(self.parents[node].unwrap_or(holder)));
                (node, vec![self.add(text_node(after), self.styles[node].clone(), None, home)], false)
            }
        };
        while let Some(parent) = self.parents[node] {
            let Some(place) = self.nodes[parent].children.iter().position(|&child| child == node) else { break };
            right.extend(self.nodes[parent].children.split_off(place + usize::from(!moves)));
            if parent == holder { break; }
            node = parent;
            moves = false;
            if right.is_empty() { continue; }
            if self.nodes[parent].children.iter().all(|&child| self.shows_nothing(child)) {
                // Nothing of the element is before the place.
                self.nodes[parent].children.append(&mut right);
                moves = true;
                continue;
            }
            let mut other = crate::scripting::copy_layout_node(&self.nodes[parent])?;
            other.children = std::mem::take(&mut right);
            if let NodeKind::Element { id, attrs, .. } = &mut other.kind {
                // Only the first part is the target of a link.
                *id = None;
                attrs.retain(|attr| !matches!(attr.name.qualified.as_str(), "id" | "name"));
            }
            let own = self.homes.own(parent);
            let style = self.styles[parent].clone();
            let opacity = Some(style.opacity);
            let other = self.add(other, style, opacity, (own, self.homes.element(own)));
            self.homes.halves.push((other, own));
            self.halves.push((parent, other));
            self.marks.insert(parent, Mark::First);
            self.marks.insert(other, Mark::Second(parent));
            right.push(other);
        }
        Ok(right)
    }

    /// Annotations over several parts of a text go with these parts.
    fn divide_ruby(&mut self, ruby: &mut ruby::Found, halves: &[(usize, usize)]) -> Result<(), String> {
        for &(unit, other) in halves {
            let Some(division) = ruby.division(unit).cloned() else { continue };
            let Some(&(_, rest)) = halves.iter().find(|half| half.0 == division.holder) else { continue };
            let behind: std::collections::HashSet<usize> = self.nodes[rest].children.iter().copied().collect();
            let Some(part) = division.starts.iter().position(|start| behind.contains(start)).filter(|&part| part > 0) else {
                // The line ends in the last part, and the annotations come
                // behind that.
                ruby.keep_whole(unit);
                continue;
            };
            let mut notes = Vec::new();
            for (note, starts) in &division.notes {
                let place = starts[part..].iter().flatten().next().and_then(|start| self.nodes[*note].children.iter().position(|child| child == start));
                let made = match place {
                    Some(place) => {
                        let mut made = crate::scripting::copy_layout_node(&self.nodes[*note])?;
                        made.children = self.nodes[*note].children.split_off(place);
                        // White space at the end of a line goes.
                        while self.nodes[*note].children.last().is_some_and(|&last| matches!(self.nodes[last].kind, NodeKind::Text(_) | NodeKind::Cdata(_)) && self.shows_nothing(last)) { self.nodes[*note].children.pop(); }
                        let own = self.homes.element(*note);
                        Some(self.add(made, self.styles[*note].clone(), None, (own, own)))
                    }
                    None => None,
                };
                let keeps = starts[..part].iter().any(Option::is_some);
                let Some(place) = self.nodes[other].children.iter().position(|child| child == note) else { continue };
                self.nodes[other].children.splice(place..=place, made);
                if keeps { self.nodes[unit].children.push(*note); }
                notes.push((*note, keeps, made));
            }
            ruby.halve(unit, other, part, (rest != other).then_some(rest), &notes);
        }
        Ok(())
    }

    fn shows_nothing(&self, node: usize) -> bool {
        match &self.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => text.is_empty() || !line_breaks::keeps_spaces(self.styles[node].white_space) && text.chars().all(text_breaks::blank),
            kind => kind.is_nonrendered_node(),
        }
    }
}

fn text_node(text: String) -> Node { Node { kind: NodeKind::Text(text.into()), children: Vec::new(), namespace: Namespace::None } }

impl Homes {
    /// The text or the element of the document that a node belongs to.
    fn text(&self, node: usize) -> usize { node.checked_sub(self.nodes).and_then(|at| self.added.get(at)).map_or(node, |home| home.0) }

    fn element(&self, node: usize) -> usize { node.checked_sub(self.nodes).and_then(|at| self.added.get(at)).map_or(node, |home| home.1) }

    /// The box that a part of it belongs to, if that is a generated one.
    fn own(&self, node: usize) -> usize {
        let own = self.text(node);
        if own.checked_sub(self.nodes).is_some_and(|at| at < self.generated.len()) { own } else { self.element(node) }
    }

    /// The number of a picture or of the background of a box.
    fn picture(&self, node: usize) -> usize {
        let own = self.own(node);
        own.checked_sub(self.nodes).and_then(|at| self.generated.get(at)).copied().unwrap_or(own)
    }

    /// Name the nodes of the document in a finished layout.
    #[inline(never)]
    pub(super) fn give_back(&self, page: &mut ViewportLayout) {
        page.computed_properties = self.computed.clone();
        let text = |node: &mut usize| *node = self.text(*node);
        let element = |node: &mut usize| *node = self.element(*node);
        for run in &mut page.runs { text(&mut run.node); }
        for item in &mut page.items {
            match item {
                // The text is inside of all that scrolls and clips the box.
                PaintItem::Background { node, .. } => *node = self.picture(*node),
                PaintItem::Image { node, .. } => *node = match self.replaced.binary_search_by_key(node, |own| own.0) {
                    Ok(at) => self.replaced[at].1,
                    Err(_) => self.picture(*node),
                },
                PaintItem::Rect { node, .. } | PaintItem::RoundedRect { node, .. }
                | PaintItem::HitBox { node, .. } => text(node),
                PaintItem::Text(_) | PaintItem::Control(_) => {}
            }
        }
        for node in &mut page.target_nodes { element(node); }
        for hit in &mut page.hits { element(&mut hit.node); }
        for hit in &mut page.raw_hits { text(&mut hit.node); }
        page.made = self.added.iter().zip(&*self.generated).map(|(home, &number)| (home.1, number)).collect();
        page.replaced = self.replaced.to_vec();
        for (host, own, _) in &mut page.lent { text(host); text(own); }
        page.lent.retain(|lent| lent.0 != lent.1);
        for background in &mut page.unpainted_backgrounds { background.0 = self.picture(background.0); }
        // The boxes of letters and lines neither scroll nor clip.
        for parents in [&mut page.scroll_parents, &mut page.clip_parents] {
            for node in 0..parents.len().min(self.nodes + self.generated.len()) {
                let mut parent = parents[node];
                while let Some(added) = parent.filter(|&parent| parent >= self.nodes) { parent = parents[added]; }
                parents[node] = parent;
            }
            parents.truncate(self.nodes + self.generated.len());
        }
        if let Some(reached) = page.reached_limit.get() {
            let mut node = reached.node;
            element(&mut node);
            page.reached_limit.set(Some(ReachedLimit { node, ..reached }));
        }
        let geometry = Arc::make_mut(&mut page.geometry);
        for &(other, own) in &self.halves { if own < self.nodes { geometry.join(own, other); } }
        for (node, held, down) in &self.around { geometry.surround(*node, held, *down); }
        geometry.keep_nodes(self.nodes);
        for parent in &mut geometry.offset_parents { if let OffsetParent::Element(node) = parent { element(node); } }
        for content in page.foreign.values_mut().flatten() { self.give_back(&mut content.page); }
    }
}

impl Engine<'_> {
    /// Whether a node is the box of a first letter.
    pub(super) fn first_letter(&self, node: usize) -> bool {
        matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == FIRST_LETTER || PARTS.contains(&tag.as_str()))
    }

    /// The block whose lines hold a text. A letter that floats is still a part
    /// of its word.
    pub(super) fn word_container(&self, node: usize) -> usize {
        let mut container = self.line_container(node);
        while self.first_letter(container) && self.parents[container].is_some() { container = self.line_container(container); }
        container
    }
}

#[cfg(test)]
#[path = "layout_generated_content_tests.rs"]
mod generated_content_tests;
#[cfg(test)]
#[path = "layout_replacement_tests.rs"]
mod replacement_tests;
#[cfg(test)]
#[path = "layout_pseudo_tree_tests.rs"]
mod tests;
