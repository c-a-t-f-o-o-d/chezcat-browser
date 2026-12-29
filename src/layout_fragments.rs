//! Inline elements with a background, a border or a padded link. Each line
//! that such an element reaches holds one fragment of it. A fragment is closed
//! with its line, so a child that is moved afterwards does not stretch it. The
//! fragments are drawn after layout, below the content that they surround.
use super::*;

/// Border box of the part on one line, with the border sides drawn there.
pub(super) struct Fragment {
    pub(super) x: i32,
    pub(super) y: i32,
    width: i32,
    height: i32,
    border: [i32; 4],
}

impl Fragment {
    pub(super) fn turn(&mut self, turn: turn::Turn, size: [i32; 2]) {
        [self.x, self.y, self.width, self.height] = turn.place([self.x, self.y, self.width, self.height], size);
        self.border = turn.sides(&self.border);
    }
}

pub(super) struct Decoration {
    pub(super) node: usize,
    pub(super) before: usize,
    pub(super) depth: usize,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) background: Option<u32>,
    pub(super) border: [i32; 4],
    pub(super) padding: [i32; 4],
    /// Whether the element begins on its right side.
    pub(super) rtl: bool,
    pub(super) colors: [u32; 4],
    pub(super) alpha: [u8; 4],
    // Only admitted single replaced-image decorations use a circular curve.
    // Ordinary fragmented inline decorations retain their existing path.
    pub(super) radius: f32,
    pub(super) fragments: Vec<Fragment>,
    /// The box of an inline element. A picture has the box of its atom.
    pub(super) own: Option<line_boxes::Own>,
    /// How many items the fragments draw within the item limit.
    pub(super) count: usize,
    /// Its lines are complete and have their fragments.
    pub(super) closed: bool,
    pub(super) context: Option<usize>,
    pub(super) link: Option<usize>,
    pub(super) control: Option<usize>,
}

struct DecorationGroup {
    depth: usize,
    fixed: bool,
    layer: usize,
    clip: Option<ClipRect>,
    opacity: usize,
    items: Vec<PaintItem>,
}

impl Decoration {
    fn rounded(&self) -> bool {
        self.radius > 0.0 && (self.background.is_some() || self.border[0] > 0)
    }

    /// Items of one fragment: its color, its border sides and its hit region.
    fn count(&self, border: [i32; 4]) -> usize {
        1 + if self.rounded() { 1 } else {
            usize::from(self.background.is_some()) + border.iter().filter(|side| **side > 0).count()
        }
    }

    /// What the fragments draw, line by line.
    pub(super) fn items(&self) -> Vec<PaintItem> {
        let mut items = Vec::with_capacity(self.count);
        let mut push = |item| if items.len() < self.count { items.push(item); };
        let node = self.node;
        for &Fragment { x, y, width, height, border } in &self.fragments {
            let rounded = self.rounded();
            if rounded {
                push(PaintItem::RoundedRect {
                    node, x, y, width, height,
                    color: self.background.unwrap_or(0),
                    alpha: if self.background.is_some() { 255 } else { 0 },
                    radius: self.radius,
                    border: (border[0] > 0).then_some(crate::paint::UniformBorder {
                        width: border[0], color: self.colors[0], alpha: self.alpha[0],
                    }),
                    background_insets: [0; 4],
                });
            } else {
                if let Some(color) = self.background {
                    push(PaintItem::Rect { node, x, y, width, height, color, alpha: 255 });
                }
                let sides = crate::paint::border_segments(x, y, width, height, border, self.alpha);
                for (side, (x, y, width, height)) in sides.into_iter().enumerate() {
                    if border[side] > 0 {
                        push(PaintItem::Rect { node, x, y, width, height, color: self.colors[side], alpha: self.alpha[side] });
                    }
                }
            }
            push(PaintItem::HitBox { node, x, y, width, height, link: self.link, control: self.control });
        }
        items
    }
}

impl Engine<'_> {
    /// Form the fragments of the decorations whose lines are complete.
    pub(super) fn close_fragments(&mut self) {
        let mut remaining = limits::budget().items.saturating_sub(self.drawn + self.decoration_items);
        let beside = inline_edges::Beside { parents: &self.parents, inline: &self.inline_boxes, edges: &self.inner_edges };
        for decoration in &mut self.decorations[self.decoration_cursor..] {
            if remaining == 0 {
                break;
            }
            // Those of a turned box have been there before.
            if std::mem::replace(&mut decoration.closed, true) { continue; }
            // Letters on their upper side are seen from the other side.
            let turned: Vec<Atom> = if self.mirrored { self.atoms[decoration.start..decoration.end].iter().map(|atom| atom.turned(turn::Turn::MIRROR, [0; 2])).collect() } else { Vec::new() };
            let mut lines: BTreeMap<usize, Vec<&Atom>> = BTreeMap::new();
            for atom in if self.mirrored { &turned[..] } else { &self.atoms[decoration.start..decoration.end] } {
                if atom.context == decoration.context { lines.entry(atom.line).or_default().push(atom); }
            }
            let first = lines.keys().next().copied();
            let last = lines.keys().next_back().copied();
            let across = if self.mirrored { turn::Turn::MIRROR } else { turn::Turn::default() };
            let padding = across.sides(&decoration.padding);
            let rtl = decoration.rtl;
            let own = decoration.own;
            let node = decoration.node;
            let sides = own.map_or_else(Vec::new, |own| own.lines(lines.values().flatten().copied()));
            let sides = &sides;
            let parts = lines.into_iter().flat_map(|(line, atoms)| {
                let groups = bidi_order::neighbors(atoms.into_iter());
                let count = groups.len();
                groups.into_iter().enumerate().map(move |(at, group)| {
                    // The element begins and ends at the outer sides of its
                    // first and of its last line.
                    let [left, right] = [at == 0, at + 1 == count];
                    let [begins, ends] = [Some(line) == first, Some(line) == last];
                    let edges = if rtl { (left && ends, right && begins) } else { (left && begins, right && ends) };
                    let bounds = group.iter().fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |bounds, atom| {
                        let [top, bottom] = own.map_or([atom.y, atom.y + atom.height], |own| own.edges(atom, sides));
                        let [before, after] = own.map_or([0; 2], |_| beside.reach(node, atom));
                        (bounds.0.min(atom.x - before), bounds.1.min(top), bounds.2.max(atom.x + atom.width + after), bounds.3.max(bottom))
                    });
                    (edges, bounds)
                })
            });
            for ((opens, closes), (left, top, right, bottom)) in parts {
                let mut border = across.sides(&decoration.border);
                if !closes { border[1] = 0; }
                if !opens { border[3] = 0; }
                let x = left - if opens { padding[3] + border[3] } else { 0 };
                let y = top - padding[0] - border[0];
                let width = right - x + if closes { padding[1] + border[1] } else { 0 };
                let height = bottom - y + padding[2] + border[2];
                decoration.count += decoration.count(border);
                let mut fragment = Fragment { x, y, width, height, border };
                fragment.turn(across, [0; 2]);
                decoration.fragments.push(fragment);
                if decoration.count >= remaining {
                    decoration.count = remaining;
                    break;
                }
            }
            remaining -= decoration.count;
            self.decoration_items += decoration.count;
        }
        self.decoration_cursor = self.decorations.len();
    }

    pub(super) fn decoration_layer(&self, node: usize) -> (usize, bool) {
        if let Some(&rank) = self.translated_ranks.get(node) { return (rank, self.viewport_fixed(node)); }
        if let Some(around) = self.around.get(node).filter(|_| !self.layout.computed_properties.has_transform_geometry()) {
            return (around.layer, around.fixed);
        }
        let mut parent = Some(node);
        let (mut layer, mut fixed) = (0, false);
        for _ in 0..self.parents.len() {
            let Some(index) = parent else {
                break;
            };
            let position = self.styles[index].position;
            if layer == 0 && position != Position::Static {
                layer = index + 1;
            }
            if position == Position::Fixed {
                fixed = true;
                break;
            }
            parent = self.parents[index];
        }
        (layer, fixed)
    }

    /// Insert the drawing of the fragments below the content they surround.
    pub(super) fn finish_decorations(&mut self) {
        let mut inserted: BTreeMap<usize, Vec<DecorationGroup>> = BTreeMap::new();
        let mut remaining = limits::budget().items.saturating_sub(self.layout.items.len());
        for index in 0..self.decorations.len() {
            if remaining == 0 {
                self.reached(LayoutLimit::PaintItems, self.decorations[index].node);
                break;
            }
            let (layer, fixed) = self.decoration_layer(self.decorations[index].node);
            let clip = self.clips[self.decorations[index].node];
            let opacity = self.opacity_nodes.get(self.decorations[index].node).copied().unwrap_or(0);
            let decoration = &self.decorations[index];
            let mut items = decoration.items();
            items.truncate(remaining);
            remaining -= items.len();
            inserted
                .entry(decoration.before)
                .or_default()
                .push(DecorationGroup {
                    depth: decoration.depth,
                    fixed,
                    layer,
                    clip,
                    opacity,
                    items,
                });
        }
        for groups in inserted.values_mut() {
            groups.sort_by_key(|group| group.depth);
        }
        let original = std::mem::take(&mut self.layout.items);
        let original_fixed = std::mem::take(&mut self.layout.fixed_items);
        let original_positioned = std::mem::take(&mut self.layout.positioned_items);
        let original_clips = std::mem::take(&mut self.layout.item_clips);
        let original_opacity = std::mem::take(&mut self.opacity_items);
        let has_opacity = !original_opacity.is_empty();
        let mut ordered =
            Vec::with_capacity(original.len() + limits::budget().items.saturating_sub(remaining).min(8_192));
        for (index, item) in original.into_iter().enumerate() {
            if let Some(groups) = inserted.remove(&index) {
                for group in groups {
                    self.layout
                        .fixed_items
                        .extend(std::iter::repeat_n(group.fixed, group.items.len()));
                    self.layout
                        .positioned_items
                        .extend(std::iter::repeat_n(group.layer, group.items.len()));
                    self.layout
                        .item_clips
                        .extend(std::iter::repeat_n(group.clip, group.items.len()));
                    if has_opacity { self.opacity_items.extend(std::iter::repeat_n(group.opacity, group.items.len())); }
                    ordered.extend(group.items);
                }
            }
            self.layout.fixed_items.push(original_fixed[index]);
            self.layout
                .positioned_items
                .push(original_positioned[index]);
            self.layout.item_clips.push(original_clips[index]);
            if has_opacity { self.opacity_items.push(original_opacity[index]); }
            ordered.push(item);
        }
        self.layout.items = ordered;
    }
}
