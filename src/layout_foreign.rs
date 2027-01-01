//! HTML inside the `foreignObject` elements of inline SVG. Each element is the
//! viewport and the containing block of its content, which is laid out at the
//! scale that the drawing gives it, so text stays sharp.
//! https://www.w3.org/TR/SVG2/embedded.html#ForeignObjectElement
use super::*;
use crate::html::Namespace;
use crate::image::{Place, Placed, Slot, SvgStyle};
use std::sync::Arc;

/// Drawings with foreign content inside foreign content.
const MAX_NESTED: usize = 8;
/// Pixels of the content that one element can show.
const MAX_AREA: i32 = 4_000_000;
/// The zoom levels of the page. A drawing scales what lies beyond.
const SCALES: [f64; 2] = [0.25, 5.];

/// The content of one element.
pub(crate) struct ForeignContent {
    pub(crate) node: usize,
    pub(crate) page: Box<ViewportLayout>,
    /// Pixels of `page` along one unit of the user space.
    pub(crate) scale: f64,
    /// Where the box of the element starts in `page`.
    pub(crate) corner: (i32, i32),
    /// The part of `page` that shows.
    pub(crate) area: ClipRect,
    placed: Placed,
}

impl ForeignContent {
    pub(super) fn placed(&self) -> Placed { self.placed }
}

/// The element that a layout starts with instead of the document.
pub(super) struct Start {
    node: [usize; 1],
    corner: (i32, i32),
    /// How many elements like this one are around it.
    depth: usize,
    /// The element and all nodes in it.
    inside: Vec<usize>,
    /// The controls of all labels of the document.
    labels: HashMap<usize, usize>,
}

impl Start {
    pub(super) fn node(&self) -> usize { self.node[0] }

    /// Whether a node is in the element.
    pub(super) fn holds(&self, doc: &Document, node: usize) -> bool { doc.nodes.ancestors(node).any(|node| node == self.node[0]) }
    pub(super) fn nodes(&self) -> &[usize] { &self.node }
    pub(super) fn inside(&self) -> &[usize] { &self.inside }
    pub(super) fn labels(&self) -> &HashMap<usize, usize> { &self.labels }
    pub(super) fn corner(&self) -> (i32, i32) { self.corner }
}

/// Attributes that decide the place of a box. Style values come from the page.
const PLACING: [&str; 10] =
    ["display", "transform", "viewBox", "preserveAspectRatio", "x", "y", "width", "height", "requiredExtensions", "systemLanguage"];

fn foreign(doc: &Document, node: usize) -> bool {
    let node = &doc.nodes[node];
    node.namespace == Namespace::Svg && matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "foreignObject")
}

/// The containers from a drawing to its foreign elements, as source for the
/// SVG renderer: the text, the values and the node of each element.
struct Skeleton<'a> {
    doc: &'a Document,
    computed: &'a css::ComputedProperties,
    inside: &'a HashSet<usize>,
    text: String,
    values: Vec<SvgStyle>,
    nodes: Vec<usize>,
}

impl Skeleton<'_> {
    fn add(&mut self, root: usize) -> Option<()> {
        let mut stack = vec![(root, false)];
        while let Some((node, end)) = stack.pop() {
            let NodeKind::Element { tag, attrs, .. } = &self.doc.nodes[node].kind else { continue };
            if end {
                self.text.push_str(&format!("</{tag}>"));
                continue;
            }
            let mut value = self.computed.read_svg_geometry(node).ok()??.clone();
            value.keep_window(attrs.iter().map(|attr| attr.value.as_str()));
            self.values.push(value);
            self.nodes.push(node);
            self.text.push_str(&format!("<{tag}"));
            for attr in attrs.iter().filter(|attr| attr.name.namespace.is_empty() && PLACING.contains(&attr.name.qualified.as_str())) {
                let text = attr.value.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
                self.text.push_str(&format!(" {}=\"{text}\"", attr.name.qualified));
            }
            self.text.push('>');
            stack.push((node, true));
            if !self.inside.contains(&node) || foreign(self.doc, node) { continue; }
            // A switch chooses between all of its children.
            stack.extend(self.doc.nodes[node].children.iter().rev()
                .filter(|&&child| self.inside.contains(&child) || tag == "switch" && self.doc.nodes[child].namespace == Namespace::Svg
                    && matches!(&self.doc.nodes[child].kind, NodeKind::Element { tag, .. } if crate::image::svg_content(tag).is_some()))
                .map(|&child| (child, false)));
        }
        Some(())
    }
}

/// What the content of an element is laid out with.
struct Room<'a> {
    doc: &'a Document,
    styles: &'a [Arc<Style>],
    computed: &'a css::ComputedProperties,
    has_hover: bool,
    labels: &'a HashMap<usize, usize>,
    /// How many elements like this one are around it, with itself.
    depth: usize,
    image_sizes: &'a HashMap<usize, (usize, usize)>,
    fonts: &'a Book,
    interrupt: Option<&'a crate::javascript::ExecutionInterrupt>,
}

/// An element and all nodes in it.
fn within(doc: &Document, node: usize) -> Vec<usize> {
    let mut inner = vec![node];
    let mut at = 0;
    while at < inner.len() && inner.len() <= doc.nodes.len() {
        inner.extend_from_slice(&doc.nodes[inner[at]].children);
        at += 1;
    }
    inner
}

/// Lay out the foreign content of a file, which has no page around it.
pub(crate) fn file_contents(
    doc: &Document, cascade: &css::CascadeOutput, places: &[Place], drawing: (i32, i32), image_sizes: &HashMap<usize, (usize, usize)>,
    fonts: &Book, interrupt: Option<&crate::javascript::ExecutionInterrupt>,
) -> Result<Vec<ForeignContent>, String> {
    let labels = forms::label_targets(doc);
    let room = Room { doc, styles: &cascade.styles, computed: &cascade.computed_properties, has_hover: false, labels: &labels, depth: 1, image_sizes, fonts, interrupt };
    let mut contents = Vec::new();
    for place in places { contents.extend(room.content(&within(doc, place.node), &place.slot, drawing)?); }
    Ok(contents)
}

impl Engine<'_> {
    /// Lay out the foreign content of every drawing that shows, and give its
    /// elements their place in this layout.
    pub(super) fn lay_out_foreign(&mut self, mut budget: Option<&mut css::CssBudget<'_>>) -> Result<(), String> {
        let count = self.doc.nodes.len();
        let found: Vec<usize> = match self.start {
            // The element itself belongs to the drawing around it.
            Some(start) => start.inside[1..].iter().copied().filter(|&node| foreign(self.doc, node)).collect(),
            None => (0..count).filter(|&node| foreign(self.doc, node)).collect(),
        };
        // The path from each drawing to its foreign elements.
        let mut inside: HashMap<usize, HashSet<usize>> = HashMap::new();
        for node in found {
            let mut path = vec![node];
            while let Some(parent) = self.parents[path[path.len() - 1]]
                // A drawing directly inside a foreign element is another one.
                .filter(|&parent| self.doc.nodes[parent].namespace == Namespace::Svg && !foreign(self.doc, parent)) {
                path.push(parent);
            }
            // Each step of the path has the same drawing around it.
            let root = path[path.len() - 1];
            if self.inline_svg(root) { inside.entry(root).or_default().extend(path); }
        }
        if inside.is_empty() { return Ok(()); }
        let drawings: Vec<(usize, [i32; 4], bool)> = self.layout.items.iter().enumerate().filter_map(|(index, item)| match *item {
            PaintItem::Image { node, x, y, width, height, .. } if inside.contains_key(&node) && width > 0 && height > 0 =>
                Some((node, [x, y, width, height], self.layout.fixed_items.get(index).copied().unwrap_or(false))),
            _ => None,
        }).collect();
        for (root, [x, y, width, height], fixed) in drawings {
            if self.start.is_some_and(|start| start.depth >= MAX_NESTED) {
                self.reached(LayoutLimit::Depth, root);
                continue;
            }
            let computed = self.layout.computed_properties.clone();
            let mut skeleton = Skeleton { doc: self.doc, computed: &computed, inside: &inside[&root], text: String::new(), values: Vec::new(), nodes: Vec::new() };
            if let Some(meter) = budget.as_deref_mut() { meter.work(inside[&root].len())?; }
            if skeleton.add(root).is_none() { continue; }
            let interrupt = self.interrupt;
            let check = || if interrupt.is_some_and(crate::javascript::ExecutionInterrupt::is_cancelled) {
                Err(String::from("Navigation canceled."))
            } else { Ok(()) };
            // A drawing that cannot be read shows nothing at all.
            let slots = crate::image::svg_slots(&skeleton.text, &skeleton.values, &crate::image::DrawingView { size: (width as usize, height as usize), zoom: self.zoom, fonts: None }, &check);
            check()?;
            let nodes = skeleton.nodes;
            let mut contents = Vec::new();
            for slot in slots.unwrap_or_default() {
                if let Some(meter) = budget.as_deref_mut() { meter.work(count.saturating_mul(8))?; }
                let inner = within(self.doc, nodes[slot.element]);
                let room = Room {
                    doc: self.doc, styles: &self.styles, computed: &computed, has_hover: self.layout.has_hover_styles, labels: &self.labels,
                    depth: self.start.map_or(0, |start| start.depth) + 1, image_sizes: self.image_sizes, fonts: self.fonts, interrupt: self.interrupt,
                };
                if let Some(content) = room.content(&inner, &slot, (width, height))? {
                    if let Some(reached) = content.page.reached_limit.get() { self.reached(reached.limit, reached.node); }
                    self.adopt_geometry(&content, &inner, root, (x, y), fixed);
                    contents.push(content);
                }
            }
            self.layout.foreign.insert(root, contents);
        }
        Ok(())
    }

    /// The elements inside have their boxes in the page, where scripts read them.
    fn adopt_geometry(&mut self, content: &ForeignContent, inside: &[usize], root: usize, origin: (i32, i32), fixed: bool) {
        let inner = &content.page.geometry;
        // Sizes in pixels of the page zoom, as for all other elements.
        let ratio = f64::from(self.zoom) / content.scale;
        let sized = |value: i32| if ratio == 1. { value } else { (f64::from(value) * ratio).round() as i32 };
        let shift = match (self.geometry.border_rects[root], self.geometry.visual_border_rects.get(root).copied().flatten()) {
            (Some(raw), Some(seen)) => (seen.x - f64::from(raw.x), seen.y - f64::from(raw.y)),
            _ => (0., 0.),
        };
        for &node in inside {
            if !inner.offset_unavailable[node] { self.geometry.offset_unavailable[node] = false; }
            if inner.incomplete_grid_nodes.get(node) == Some(&true) {
                self.geometry.incomplete_grid_nodes.resize(self.doc.nodes.len(), false);
                self.geometry.incomplete_grid_nodes[node] = true;
            }
            if let Some(client) = inner.client_boxes[node] {
                self.geometry.client_boxes[node] = Some(ClientBox {
                    width: sized(client.width), height: sized(client.height),
                    left: sized(client.left), top: sized(client.top), right: sized(client.right), bottom: sized(client.bottom),
                    padding: client.padding.map(sized),
                });
                self.geometry.scroll_heights[node] = inner.scroll_heights[node].map(sized);
                self.geometry.scroll_widths[node] = inner.scroll_widths[node].map(sized);
            }
            let raw = inner.border_rects[node];
            if raw.is_some() { self.geometry.offset_parents[node] = inner.offset_parents[node]; }
            let seen = inner.visual_border_rects.get(node).copied().flatten()
                .map(|rect| [rect.x, rect.y, rect.width, rect.height])
                .or_else(|| raw.map(|rect| [rect.x, rect.y, rect.width, rect.height].map(f64::from)));
            let Some([x, y, width, height]) = seen else { continue };
            let (x, y) = (x - f64::from(content.corner.0), y - f64::from(content.corner.1));
            let (from, to) = content.placed.around(false, (x, y), (x + width, y + height));
            let (left, top) = (from.0 + f64::from(origin.0), from.1 + f64::from(origin.1));
            let (width, height) = (to.0 - from.0, to.1 - from.1);
            self.geometry.border_rects[node] = Some(BorderRect {
                x: (left - shift.0).round() as i32, y: (top - shift.1).round() as i32,
                width: width.round() as i32, height: height.round() as i32, fixed,
            });
            if !self.geometry.visual_border_rects.is_empty() {
                self.geometry.visual_border_rects[node] = Some(VisualBorderRect { x: left, y: top, width, height, fixed });
                self.geometry.visual_unavailable[node] = false;
            }
        }
    }
}

impl Room<'_> {
    fn content(&self, inside: &[usize], slot: &Slot, drawing: (i32, i32)) -> Result<Option<ForeignContent>, String> {
        let node = inside[0];
        let natural = slot.scale();
        if !(natural.is_finite() && natural > 0.) { return Ok(None); }
        let scale = natural.clamp(SCALES[0], SCALES[1]);
        let Some(placed) = slot.placed(scale) else { return Ok(None) };
        let side = |length: f64| (length * scale).round().clamp(0., f64::from(MAX_WIDTH)) as i32;
        let (width, height) = (side(slot.size.0), side(slot.size.1));
        let mut style = Style::clone(&self.styles[node]);
        let pixels = |value: i32| Length::Px((f64::from(value) / scale) as f32);
        style.display = Display::Block;
        style.position = Position::Static;
        (style.transform, style.translate) = (css::Transform::None, css::Transform::None);
        (style.margin, style.padding, style.border_width) = ([const { Length::Px(0.) }; 4], [const { Length::Px(0.) }; 4], [const { Length::Px(0.) }; 4]);
        (style.width, style.height) = (pixels(width), pixels(height));
        (style.min_width, style.max_width) = (Length::Auto, None);
        (style.min_height, style.max_height) = (Length::Auto, None);
        style.before_block_padding_top = None;
        style.after_clear = css::FloatSide::None;
        style.z_index = None;
        let style = Arc::new(style);
        let lay_out = |corner: (i32, i32)| -> Result<Box<ViewportLayout>, String> {
            let mut styles = self.styles.to_vec();
            styles[node] = style.clone();
            let cascade = css::CascadeOutput {
                has_hover: self.has_hover, styles, computed_properties: self.computed.clone(), stylesheet_cache: None,
            };
            let prepared = CascadedViewport { doc: self.doc, width, height, zoom: scale as f32, cascade, budget: None };
            let start = Start { node: [node], corner, depth: self.depth, inside: inside.to_vec(), labels: self.labels.clone() };
            Ok(Box::new(format_from(prepared, Some(&start), self.image_sizes, self.fonts, self.interrupt)?.viewport))
        };
        let mut corner = (0, 0);
        let mut page = lay_out(corner)?;
        let mut area = ClipRect::new(0, 0, width, height);
        if slot.overflow {
            let mut extent = page.extent();
            // Painting starts at zero. Make room for content before the corner.
            let before = (extent.left.min(0).saturating_neg().min(MAX_WIDTH), extent.top.min(0).saturating_neg().min(MAX_WIDTH));
            if before != (0, 0) {
                corner = before;
                page = lay_out(corner)?;
                extent = page.extent();
            }
            area = ClipRect::new(corner.0, corner.1, width, height).join(extent);
        }
        // Only what the drawing can show.
        let ((left, top), (right, bottom)) = placed.around(true, (0., 0.), (f64::from(drawing.0), f64::from(drawing.1)));
        let whole = |value: f64| value.clamp(-1e6, 1e6) as i32;
        let (left, top) = (whole(left.floor()).saturating_add(corner.0), whole(top.floor()).saturating_add(corner.1));
        let (right, bottom) = (whole(right.ceil()).saturating_add(corner.0), whole(bottom.ceil()).saturating_add(corner.1));
        area = area.intersect(ClipRect { left: left.max(0), top: top.max(0), right: right.max(0), bottom: bottom.max(0) });
        area.right = area.right.min(area.left.saturating_add(MAX_WIDTH / 4));
        area.bottom = area.bottom.min(area.top.saturating_add(MAX_AREA / (area.right - area.left).max(1)));
        Ok(Some(ForeignContent { node, page, scale, corner, area, placed }))
    }
}

impl ViewportLayout {
    /// The area of everything that shows, with the clips of the content.
    fn extent(&self) -> ClipRect {
        let mut found: Option<ClipRect> = None;
        for (index, item) in self.items.iter().enumerate() {
            let area = match item {
                PaintItem::Text(run) => {
                    let run = &self.runs[*run];
                    // Slanted and wide glyphs reach beyond their advance.
                    let reach = run.thickness() / 2;
                    run.quarters_at(run.y).out(ClipRect::new(run.x - reach, run.y, run.length() + 2 * reach, run.thickness()))
                }
                PaintItem::Control(control) => {
                    let control = &self.controls[*control];
                    ClipRect::new(control.x, control.y, control.width, control.height)
                }
                PaintItem::Rect { x, y, width, height, .. } | PaintItem::RoundedRect { x, y, width, height, .. }
                | PaintItem::Background { x, y, width, height, .. } | PaintItem::Image { x, y, width, height, .. } => ClipRect::new(*x, *y, *width, *height),
                PaintItem::HitBox { .. } => continue,
            };
            let area = self.paint_clip(index).map_or(area, |clip| area.intersect(clip));
            if area.right > area.left && area.bottom > area.top {
                found = Some(found.map_or(area, |all| all.join(area)));
            }
        }
        found.unwrap_or(ClipRect::new(0, 0, 0, 0))
    }

    /// What the content of an element has at a pixel of its drawing.
    pub(super) fn foreign_hit(&self, root: usize, node: usize, x: i32, y: i32) -> Option<PointHit<'_>> {
        let content = self.foreign.get(&root)?.iter().find(|content| content.node == node)?;
        let (x, y) = content.placed.back((f64::from(x) + 0.5, f64::from(y) + 0.5));
        let (x, y) = (x.floor() as i32 + content.corner.0, y.floor() as i32 + content.corner.1);
        let area = content.area;
        if x < area.left || x >= area.right || y < area.top || y >= area.bottom { return None; }
        // The element itself is a target through the box in its drawing.
        content.page.hit_at(x, y).filter(|hit| hit.node != 0 && hit.node != node)
    }
}
