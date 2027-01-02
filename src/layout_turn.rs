//! Vertical lines. Every box is laid out as if its lines were horizontal. The
//! finished content of a box whose lines run another way than those around it
//! is turned into the space of the box around it, and so on up to the page.
//! https://www.w3.org/TR/css-writing-modes-4/
//!
//! While a box is laid out, its style has the sides and sizes that they have
//! in the space of the box around it. After layout every place, and every
//! style, is that of the page again.
use super::*;
use crate::css::writing_mode::WritingMode;
use std::sync::Arc;

/// How one space lies in another one. Axis 0 goes to the right and axis 1
/// down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Turn {
    /// The two axes change places.
    across: bool,
    /// Whether each axis of the new space counts from the other end.
    back: [bool; 2],
}

impl Turn {
    /// The space of lines with this mode in the page.
    pub(super) fn of(mode: WritingMode) -> Self {
        match mode {
            WritingMode::HorizontalTb => Self::default(),
            WritingMode::VerticalRl | WritingMode::SidewaysRl => Self { across: true, back: [true, false] },
            WritingMode::VerticalLr => Self { across: true, back: [false; 2] },
            WritingMode::SidewaysLr => Self { across: true, back: [false, true] },
        }
    }

    /// Up and down change places.
    pub(super) const MIRROR: Self = Self { across: false, back: [false, true] };

    /// Whether something that runs down, or to the right, runs down now.
    pub(super) fn crosses(self, down: bool) -> bool { self.across != down }

    fn from(self, axis: usize) -> usize { if self.across { 1 - axis } else { axis } }

    fn then(self, next: Self) -> Self {
        Self { across: self.across != next.across, back: std::array::from_fn(|axis| next.back[axis] != self.back[next.from(axis)]) }
    }

    /// How boxes with lines of one mode lie among those of another one.
    pub(super) fn between(own: WritingMode, around: WritingMode) -> Self { Self::of(own).then(Self::of(around).inverse()) }

    /// Whether lines along those around begin at their other end.
    pub(super) fn flips(self) -> bool { self.back[0] }

    pub(super) fn inverse(self) -> Self {
        Self { across: self.across, back: std::array::from_fn(|axis| self.back[self.from(axis)]) }
    }

    /// Where a rectangle of a space with this size lies in the new one.
    pub(super) fn place(self, [x, y, width, height]: [i32; 4], size: [i32; 2]) -> [i32; 4] {
        let (at, own) = ([x, y], [width, height]);
        let start = |axis: usize| {
            let from = self.from(axis);
            if self.back[axis] { size[from].saturating_sub(at[from]).saturating_sub(own[from]) } else { at[from] }
        };
        [start(0), start(1), own[self.from(0)], own[self.from(1)]]
    }

    pub(super) fn size(self, size: [i32; 2]) -> [i32; 2] { [size[self.from(0)], size[self.from(1)]] }

    /// Whether something at the end of each axis is there in the new space.
    pub(super) fn ends(self, ends: [bool; 2]) -> [bool; 2] { std::array::from_fn(|axis| ends[self.from(axis)] != self.back[axis]) }

    /// Values of the top, right, bottom and left side.
    pub(super) fn sides<T: Clone>(self, sides: &[T; 4]) -> [T; 4] {
        std::array::from_fn(|side| {
            let axis = side % 2;
            // The sides with even numbers are those of the vertical axis.
            let from = if self.across { 1 - axis } else { axis };
            let end = matches!(side, 1 | 2) != self.back[1 - axis];
            sides[match (from, end) { (0, false) => 0, (0, true) => 2, (_, true) => 1, (_, false) => 3 }].clone()
        })
    }

    /// The style as the new space sees it.
    fn style(self, style: &Style) -> Style {
        let mut used = style.clone();
        used.margin = self.sides(&style.margin);
        used.padding = self.sides(&style.padding);
        used.border_width = self.sides(&style.border_width);
        used.border_solid = self.sides(&style.border_solid);
        used.border_color = self.sides(&style.border_color);
        used.border_alpha = self.sides(&style.border_alpha);
        used.inset = self.sides(&style.inset);
        if self.across {
            std::mem::swap(&mut used.width, &mut used.height);
            std::mem::swap(&mut used.min_width, &mut used.min_height);
            std::mem::swap(&mut used.max_width, &mut used.max_height);
            std::mem::swap(&mut used.overflow.x, &mut used.overflow.y);
        }
        used
    }
}

/// How often the letters of a mode are turned to the right.
pub(super) fn quarters(mode: WritingMode) -> u8 {
    match mode { WritingMode::HorizontalTb => 0, WritingMode::SidewaysLr => 3, _ => 1 }
}

/// How the content of a box lies in the space around the box.
#[derive(Clone, Copy)]
struct Root { mode: WritingMode, around: WritingMode, turn: Turn, whole: bool }

/// What a page with vertical lines needs. Other pages have nothing here.
#[derive(Default)]
pub(super) struct Turns {
    /// The mode of the lines in each node.
    modes: Vec<WritingMode>,
    roots: HashMap<usize, Root>,
    /// The styles of the page, where those of the layout differ.
    styles: HashMap<usize, Arc<Style>>,
    /// The length of the lines that a trial found.
    lengths: HashMap<usize, i32>,
    /// The boxes whose content is laid out for a height that their container
    /// gives them later, and those that got one in this layout.
    stretched: Stretches,
    found: HashMap<usize, Stretch>,
}

/// The height of the content of a box without its container, and with it.
#[derive(Clone, Copy, PartialEq)]
struct Stretch { natural: i32, height: i32 }

/// What a layout found out for the next one. Text that crosses the lines around
/// its box runs along the height, so it needs the final height of the box.
#[derive(Default)]
pub(super) struct Stretches { sizes: HashMap<usize, Stretch>, repeats: usize }

impl Stretches {
    /// How often a page is laid out again. Each time settles the boxes inside
    /// of those that the time before has settled.
    const MOST: usize = 3;
}

impl Turns {
    pub(super) fn mode(&self, node: usize) -> WritingMode { self.modes.get(node).copied().unwrap_or_default() }

    pub(super) fn holds(&self, node: usize) -> bool { !self.roots.is_empty() && self.roots.contains_key(&node) }

    /// Whether the lines of the box cross those around it.
    pub(super) fn crosses(&self, node: usize) -> bool { !self.roots.is_empty() && self.roots.get(&node).is_some_and(|root| root.turn.across) }

    pub(super) fn needed(styles: &[Arc<Style>]) -> bool { styles.iter().any(|style| style.writing.mode.vertical()) }

    pub(super) fn with_stretches(mut self, stretched: Stretches) -> Self {
        self.stretched = stretched;
        self
    }

    /// The container gives the box this height.
    pub(super) fn stretch(&mut self, node: usize, natural: i32, height: i32) {
        if self.roots.get(&node).is_none_or(|root| root.whole) { return; }
        if natural == height { self.found.remove(&node); } else { self.found.insert(node, Stretch { natural, height }); }
    }

    /// The heights for another layout, when this one was made with others.
    pub(super) fn again(&mut self) -> Option<Stretches> {
        if self.found == self.stretched.sizes || self.stretched.repeats == Stretches::MOST { return None; }
        Some(Stretches { sizes: std::mem::take(&mut self.found), repeats: self.stretched.repeats + 1 })
    }

    /// Find the boxes whose lines run another way than those around them.
    /// `sized` tells whether an element is a picture or a control, whose
    /// content is no part of this layout, and `text` whether it is a control
    /// whose text follows the lines. All others never lie.
    pub(super) fn prepare(doc: &Document, styles: &mut [Arc<Style>], parents: &[Option<usize>], sized: impl Fn(usize, &Style) -> bool, text: impl Fn(usize) -> bool) -> Self {
        if !Self::needed(styles) { return Self::default(); }
        if let [Some(root), Some(body)] = scrolling::page_elements(doc, styles) {
            // The body decides for the whole page.
            // https://www.w3.org/TR/css-writing-modes-4/#principal-flow
            let mode = styles[body].writing.mode;
            if styles[root].writing.mode != mode { Arc::make_mut(&mut styles[root]).writing.mode = mode; }
        }
        if let [Some(root), _] = scrolling::page_elements(doc, styles) {
            // The window begins where the page does.
            let from_right = scrolling::block_starts(&styles[root], styles[root].writing.mode)[0];
            if styles[root].writing.mode.vertical() && styles[0].spacing_rtl != from_right { Arc::make_mut(&mut styles[0]).spacing_rtl = from_right; }
        }
        for style in styles.iter_mut().filter(|style| style.spacing_rtl && style.writing.upright()) {
            // Upright letters go from top to bottom in any language.
            let own = Arc::make_mut(style);
            own.spacing_rtl = false;
            if let Some(end) = own.align_end { own.align = if end { Align::Right } else { Align::Left }; }
        }
        let element = |node: usize| matches!(doc.nodes[node].kind, NodeKind::Element { .. });
        for node in 0..styles.len() {
            // What a picture shows does not lie either.
            if styles[node].writing.mode.vertical() && doc.nodes[node].namespace == crate::html::Namespace::Html && element(node) && sized(node, &styles[node]) && !text(node) {
                Arc::make_mut(&mut styles[node]).writing = Default::default();
            }
        }
        // What a picture or a control holds is no part of this layout.
        let found = depth::from_ancestors(parents.len(), |node| parents[node], |node, parent: Option<(usize, (WritingMode, bool))>| {
            let (around, inside) = parent.map_or((WritingMode::HorizontalTb, false), |parent| parent.1);
            if node == 0 || inside { return (WritingMode::HorizontalTb, inside); }
            let part = matches!(styles[node].display, Display::TableRow | Display::TableRowGroup);
            if part || !element(node) { (around, false) } else if sized(node, &styles[node]) { (if text(node) { styles[node].writing.mode } else { WritingMode::HorizontalTb }, true) } else { (styles[node].writing.mode, false) }
        });
        let modes = found.into_iter().map(|(mode, _)| mode).collect();
        let mut turns = Self { modes, ..Self::default() };
        for node in (1..styles.len().min(parents.len())).filter(|&node| element(node)) {
            let away = matches!(styles[node].position, Position::Absolute | Position::Fixed);
            let around = parents[node].filter(|_| !away).map_or(WritingMode::HorizontalTb, |parent| turns.modes[parent]);
            let mode = turns.modes[node];
            let turn = Turn::of(mode).then(Turn::of(around).inverse());
            if turn != Turn::default() { turns.roots.insert(node, Root { mode, around, turn, whole: sized(node, &styles[node]) }); }
            if around.vertical() {
                let own = Arc::new(Turn::of(around).inverse().style(&styles[node]));
                turns.styles.insert(node, std::mem::replace(&mut styles[node], own));
            }
        }
        turns
    }

    /// How a line of the node is read, from its place in the page, and the
    /// way back. The upper side of the letters is up then.
    pub(super) fn reading(&self, node: usize) -> Option<Reading> {
        let mode = self.mode(node);
        if !mode.vertical() { return None; }
        let level = if mode == WritingMode::VerticalLr { WritingMode::VerticalRl } else { mode };
        let back = Turn::of(level);
        Some(Reading { there: back.inverse(), back, sides: Turn::of(mode).then(back.inverse()) })
    }
}

/// See `Turns::reading`. `sides` takes the sides of a style in layout.
#[derive(Clone, Copy)]
pub(super) struct Reading { pub(super) there: Turn, pub(super) back: Turn, pub(super) sides: Turn }

impl Atom {
    pub(super) fn turned(&self, turn: Turn, size: [i32; 2]) -> Self {
        let [x, y, width, height] = turn.place([self.x, self.y, self.width, self.height], size);
        Self { x, y, width, height, ..*self }
    }
}

/// The finished content of a turned box, with its upper left corner at 0.
struct Laid { span: Span, size: [i32; 2], padding: [i32; 4], border: [i32; 4] }

impl Engine<'_> {
    /// The style of the page for a node, also while the layout has another.
    pub(super) fn page_style(&self, node: usize) -> &Arc<Style> { self.turns.styles.get(&node).unwrap_or(&self.styles[node]) }

    /// Every box has its place in the page now.
    pub(super) fn turn_styles_back(&mut self) {
        for (node, style) in std::mem::take(&mut self.turns.styles) { self.styles[node] = style; }
    }

    /// Lay out the content of a box in lines of its own direction, and turn it
    /// into the space around it. `whole` is the width of the containing block.
    #[inline(never)]
    fn turned_content(&mut self, index: usize, root: Root, style: &Style, whole: Option<i32>, link: Option<usize>, depth: usize) -> Laid {
        let reference = whole.unwrap_or(0);
        let margin = self.edges(style.margin.clone(), reference, style, true);
        let drawn = root.whole && forms::kind(self.doc, index).is_some() && !self.replaced_image(index);
        let own_padding = !drawn || native_button_padding(forms::kind(self.doc, index));
        let padding = if own_padding { self.edges(style.padding.clone(), reference, style, false) } else { [0; 4] };
        let border = if drawn { [0; 4] } else { self.border(style, reference) };
        let edges = [padding[1] + padding[3] + border[1] + border[3], padding[0] + padding[2] + border[0] + border[2]];
        let zoom = self.zoom;
        let px = move |size: i32| Length::Px(size as f32 / zoom);
        // The sizes become numbers here, because their percentages belong to
        // the box around this one.
        let mut placed = style.clone();
        placed.display = if style.display.atomic_inline() || !style.display.block_level() { style.display.blockified() } else { style.display };
        let width = |length: Length| if length.by_content() { length } else { self.dimension(length, whole, style, edges[0]).map_or(Length::Auto, px) };
        placed.width = width(style.width.clone());
        placed.min_width = width(style.min_width.clone());
        placed.max_width = style.max_width.clone().map(width).filter(|limit| *limit != Length::Auto);
        (placed.height, placed.min_height, placed.max_height) = self.used_heights(style, self.flow.definite_height, edges[1]);
        let stretch = whole.and_then(|_| {
            self.turns.found.remove(&index);
            self.turns.stretched.sizes.get(&index).copied()
        });
        if let Some(stretch) = stretch { (placed.height, placed.min_height, placed.max_height) = (px(stretch.height), Length::Auto, None); }
        placed.border_box = false;
        placed.margin = [const { Length::Px(0.0) }; 4];
        placed.padding = padding.map(px);
        if !drawn { placed.border_width = border.map(px); }
        placed.legacy_align = None;
        placed.float = css::FloatSide::None;
        let into = root.turn.inverse();
        let mut used = into.style(&placed);
        let page = [self.viewport.width, self.viewport.height];
        // The longest line that fits, across the lines around this box or not.
        let around = if root.turn.across { [self.flow.definite_height, whole] } else { [whole, self.flow.definite_height] };
        let ends = if root.turn.across { margin[0] + margin[2] + edges[1] } else { margin[1] + margin[3] + edges[0] };
        let most = page[usize::from(root.mode.vertical())];
        let room = around[0].map_or(most, |room| room.min(most)).saturating_sub(ends).max(0);
        let inner = into.size(edges);
        if root.whole {
            if !root.mode.vertical() { used.writing = Default::default(); }
        } else if self.parents[index] == Some(0) {
            // The page has lines of the same direction, and this box fills it.
            if used.width == Length::Auto { used.width = px(most.saturating_sub(ends).max(0)); }
        } else if used.width == Length::Auto && !root.turn.across {
            // Lines along those around it are as long as they can be.
            used.width = px(reference.saturating_sub(ends).max(0));
        } else if used.width == Length::Auto || used.width.by_content() {
            let length = match self.turns.lengths.get(&index) {
                Some(&length) => length,
                None => {
                    let word = used.width.keyword();
                    let mut free = used.clone();
                    (free.width, free.min_width, free.max_width) = (Length::Auto, Length::Auto, None);
                    let before = std::mem::replace(&mut self.styles[index], Arc::new(free));
                    let content = self.intrinsic(index, depth);
                    self.intrinsics[index] = None;
                    self.intrinsic_inline.remove(&index);
                    self.styles[index] = before;
                    let [least, all] = [content.minimum, content.preferred].map(|size| (size - inner[0]).max(0));
                    let length = match word {
                        Some(css::SizeKeyword::MinContent) => least,
                        Some(css::SizeKeyword::MaxContent) => all.max(least),
                        _ => room.max(least).min(all.max(least)),
                    };
                    self.constrained(length, used.min_width.clone(), used.max_width.clone(), None, &used, 0)
                }
            };
            self.turns.lengths.insert(index, length);
            used.width = px(length);
        }
        if !root.whole {
            if used.min_width.by_content() { used.min_width = Length::Auto; }
            used.max_width = used.max_width.filter(|limit| !limit.by_content());
        }
        let used = Arc::new(used);
        let wide = if root.whole { around[0].unwrap_or(page[0]) } else {
            self.dimension(used.width.clone(), None, &used, 0).unwrap_or(0).saturating_add(inner[0])
        }.max(1);
        let flow = std::mem::replace(&mut self.flow, Flow::new(0, wide, 0, used.align, used.white_space, (0, 0)));
        // Its lines are none of those around it.
        let context = self.inline_context.replace(self.doc.nodes.len() + index);
        let mirrored = std::mem::replace(&mut self.mirrored, root.mode == WritingMode::VerticalLr);
        let cursor = std::mem::replace(&mut self.decoration_cursor, self.decorations.len());
        let style = std::mem::replace(&mut self.styles[index], used.clone());
        let start = self.mark();
        if root.whole { self.walk_node(index, link, depth); } else { self.block(index, &used, link, depth); }
        self.finish_line(false, 0);
        self.close_fragments();
        self.styles[index] = style;
        (self.inline_context, self.mirrored, self.decoration_cursor) = (context, mirrored, cursor);
        let span = Span { start, end: self.mark() };
        let height = std::mem::replace(&mut self.flow, flow).y.max(0);
        let (left, right) = if root.whole {
            // Pictures and controls find their size while they are placed.
            self.atoms[start.atoms..].last().map_or((0, 0), |atom| match atom.kind {
                AtomKind::Image { image, .. } => {
                    let image = &self.leaves.images[image];
                    let left = image.x - image.padding[3] - image.border[3];
                    (left, left + image.outer_width())
                }
                _ => (atom.x, atom.x + atom.width),
            })
        } else {
            self.boxes.get(index).map_or((0, 0), |record| (0, record.x + record.width + record.padding[1] + record.padding[3] + record.border[1] + record.border[3]))
        };
        if left != 0 { self.move_span(span, -left, 0); }
        let size = [right - left, height];
        self.turn_span(span, root, size);
        if let Some(id) = self.boxes.principal(index) {
            // Nothing lays the content out again for another height.
            let record = self.boxes.record_mut(id);
            if record.grid_complete() && !matches!(record.formatting, Some(FormattingContext::Table(_))) { record.formatting = None; }
        }
        let mut size = root.turn.size(size);
        if let Some(Stretch { natural, height }) = stretch {
            // The container finds the height as if nothing was known.
            size[1] = size[1].saturating_sub(height - natural).max(0);
            if let Some(id) = self.boxes.principal(index) {
                let record = self.boxes.record_mut(id);
                (record.height, record.natural_height) = (natural, natural);
            }
        }
        Laid { span, size, padding, border }
    }

    /// Move all that was laid out in a space of this size into the one around.
    fn turn_span(&mut self, span: Span, root: Root, size: [i32; 2]) {
        let Root { turn, mode, around, .. } = root;
        let quarter = (quarters(mode) + 4 - quarters(around)) % 4;
        let (start, end) = (span.start.leaves, span.end.leaves);
        for run in &mut self.leaves.runs[start.runs..end.runs] {
            [run.x, run.y, _, _] = turn.place([run.x, run.y, run.width(), run.height()], size);
            run.quarters = (run.quarters + quarter) % 4;
        }
        let mut nodes = Vec::new();
        for control in &mut self.leaves.controls[start.controls..end.controls] {
            [control.x, control.y, control.width, control.height] = turn.place([control.x, control.y, control.width, control.height], size);
            control.quarters = (control.quarters + quarter) % 4;
            control.padding = turn.sides(&control.padding);
            nodes.push(control.node);
        }
        for image in &mut self.leaves.images[start.images..end.images] {
            [image.x, image.y, image.width, image.height] = turn.place([image.x, image.y, image.width, image.height], size);
            (image.padding, image.border) = (turn.sides(&image.padding), turn.sides(&image.border));
            nodes.push(image.node);
        }
        for anchor in &mut self.leaves.anchors[start.anchors..end.anchors] {
            [anchor.x, anchor.y, _, _] = turn.place([anchor.x, anchor.y, 0, 0], size);
        }
        for atom in &mut self.atoms[span.start.atoms..span.end.atoms] { *atom = atom.turned(turn, size); }
        for item in self.boxes.items_mut(span.start.boxes..span.end.boxes) {
            let record = &mut item.record;
            let sides = [record.padding, record.border];
            let edges = |side: usize| sides[0][side] + sides[1][side];
            let whole = [record.x, record.y, record.width + edges(1) + edges(3), record.height + edges(0) + edges(2)];
            item.drawing.turn(turn, [whole[2], whole[3]]);
            [record.x, record.y, _, _] = turn.place(whole, size);
            (record.padding, record.border) = (turn.sides(&record.padding), turn.sides(&record.border));
            if turn.across {
                std::mem::swap(&mut record.width, &mut record.height);
                record.definite_height = true;
            }
            record.natural_height = record.height;
            (record.first_empty_baseline, record.last_empty_baseline) = (None, None);
            if let Some(FormattingContext::Table(groups)) = &mut record.formatting {
                for (_, client) in groups.iter_mut().filter(|_| turn.across) { std::mem::swap(&mut client.width, &mut client.height); }
            }
            nodes.extend(item.node);
        }
        for entry in &mut self.pending[span.start.pending..span.end.pending] {
            [entry.x, entry.y, _, _] = turn.place([entry.x, entry.y, 0, 0], size);
            entry.from_end = turn.ends(entry.from_end);
        }
        for decoration in &mut self.decorations[span.start.decorations..span.end.decorations] {
            (decoration.colors, decoration.alpha) = (turn.sides(&decoration.colors), turn.sides(&decoration.alpha));
            (decoration.border, decoration.padding) = (turn.sides(&decoration.border), turn.sides(&decoration.padding));
            for fragment in &mut decoration.fragments { fragment.turn(turn, size); }
        }
        nodes.sort_unstable();
        nodes.dedup();
        for node in nodes {
            if let Some(margin) = self.used_margins.get_mut(&node) { *margin = turn.sides(margin); }
        }
    }

    /// Lay out a turned box at its place among the blocks around it.
    #[inline(never)]
    pub(super) fn turned_block(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) {
        let Some(root) = self.turns.roots.remove(&index) else { return };
        self.finish_line(false, 0);
        self.separate("\n");
        let whole = (self.flow.right - self.flow.left).max(1);
        let laid = self.turned_content(index, root, style, Some(whole), link, depth);
        self.turns.roots.insert(index, root);
        let mut used = style.clone();
        used.display = Display::Block;
        (used.width, used.min_width, used.max_width) = (Length::Px((laid.size[0] - laid.padding[1] - laid.padding[3] - laid.border[1] - laid.border[3]).max(0) as f32 / self.zoom), Length::Auto, None);
        used.border_box = false;
        used.padding = laid.padding.map(|size| Length::Px(size as f32 / self.zoom));
        if laid.border == [0; 4] { used.border_solid = [false; 4]; }
        used.border_width = laid.border.map(|size| Length::Px(size as f32 / self.zoom));
        self.place_block(index, &used, laid.span, laid.size[1], depth);
    }

    /// The width that a turned box takes in the lines around it. Only a trial
    /// finds it.
    #[inline(never)]
    pub(super) fn turned_intrinsic(&mut self, index: usize, depth: usize) -> Intrinsic {
        let Some((nodes, cost)) = self.relayout_nodes(vec![index]) else {
            self.reached(LayoutLimit::FlexRepeat, index);
            return Intrinsic::default();
        };
        let Some(root) = self.turns.roots.remove(&index) else { return Intrinsic::default() };
        self.flex_relayout -= cost;
        let style = self.styles[index].clone();
        let checkpoint = self.checkpoint();
        let decorated = self.decoration_items;
        let (floats, waiting) = (self.floats.len(), self.waiting.len());
        let node = std::mem::replace(&mut self.current_node, index);
        let laid = self.turned_content(index, root, &style, None, None, depth);
        self.rewind(&checkpoint, &nodes, &mut []);
        self.floats.truncate(floats);
        self.waiting.truncate(waiting);
        (self.current_node, self.decoration_items) = (node, decorated);
        self.turns.roots.insert(index, root);
        let value = Intrinsic { preferred: laid.size[0].clamp(0, MAX_WIDTH), minimum: laid.size[0].clamp(0, MAX_WIDTH) };
        self.intrinsics[index] = Some(value);
        value
    }
}

#[cfg(test)]
#[path = "layout_turn_tests.rs"]
mod tests;
