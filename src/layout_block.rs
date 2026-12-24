//! Block boxes in four phases: measure the outer box, open it, lay out its
//! content and close it. Only the short driver stays on the stack while the
//! children are laid out, so nesting costs little stack at every level.
use super::*;

/// Used outer geometry before the content height is known.
struct BlockGeometry {
    margin: [i32; 4],
    padding: [i32; 4],
    border: [i32; 4],
    width: i32,
    outer_width: i32,
    x: i32,
    y: i32,
}

/// Paint items and the interrupted parent flow of a box whose children are
/// being laid out.
struct OpenBlock {
    top: i32,
    vertical: i32,
    reference: Option<i32>,
    specified_height: Option<i32>,
    background: Option<usize>,
    background_image: Option<usize>,
    borders: [Option<usize>; 4],
    hit_box: Option<usize>,
    marker: Option<usize>,
    list: bool,
    atom_start: usize,
    first_box: usize,
    first_line_completion: usize,
    previous: Flow,
}

impl Engine<'_> {
    pub(super) fn block(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) {
        let mut geometry = self.measure_block(index, style, depth);
        let BlockGeometry { x, outer_width, width, .. } = geometry;
        // Top captions precede the decorated grid in the table wrapper.
        if style.display == Display::Table {
            geometry.y = self.table_captions(index, style, link, depth, x, geometry.y, outer_width, false);
        }
        let open = self.open_block(index, style, link, &geometry);
        let formatting = self.block_content(index, style, link, depth, width, &open);
        let (y, margin) = (geometry.y, geometry.margin);
        let outer_height = self.close_block(index, style, depth, geometry, open, formatting);
        // Bottom captions extend wrapper flow, never the grid border/scroll box.
        let bottom = y.saturating_add(outer_height).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        let bottom = if style.display == Display::Table {
            self.table_captions(index, style, link, depth, x, bottom, outer_width, true)
        } else { bottom };
        self.flow.y = bottom
            .saturating_add(margin[2])
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        // Following anonymous inline content is not the first child line.
        self.flow.indent_first = false;
        self.flow.x = self.flow.line_start();
        self.flow.space_pending = false;
        self.separate("\n");
    }

    #[inline(never)]
    fn measure_block(&mut self, index: usize, style: &Style, depth: usize) -> BlockGeometry {
        self.finish_line(false, 0);
        self.separate("\n");
        let available = (self.flow.right - self.flow.left).max(1);
        let mut margin = self.edges(style.margin, available, style, true);
        let padding = self.edges(style.padding, available, style, false);
        let border = self.border(style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        // Cells are already admitted at their column minima. Keep the outer
        // table and its clip wide enough to contain those same columns.
        let table_minimum = if style.display == Display::Table {
            let rows = self.table_rows(index);
            let columns = self.table_columns(&rows, depth);
            if columns.is_empty() {
                0
            } else {
                let spacing = self.length(style.border_spacing[0], 0, style)
                    .unwrap_or(0).max(0);
                let gaps = spacing.saturating_mul(
                    columns.len().saturating_add(1).min(129) as i32);
                columns.iter().fold(0i32, |width, column| {
                    width.saturating_add(column.0)
                }).saturating_add(gaps).min(MAX_WIDTH)
            }
        } else {
            0
        };
        let caption_minimum = if style.display == Display::Table {
            self.table_caption_minimum(index, depth)
        } else { 0 };
        let width = self
            .dimension(style.width, Some(available), style, horizontal)
            .unwrap_or_else(|| {
                if style.display == Display::Table {
                    let intrinsic = self.intrinsic(index, depth);
                    available
                        .max((intrinsic.minimum - horizontal).max(0))
                        .min((intrinsic.preferred - horizontal).max(0))
                } else {
                    available.saturating_sub(margin[1] + margin[3] + horizontal)
                }
            })
            .clamp(0, MAX_WIDTH);
        let width = self
            .constrained(
                width,
                style.min_width,
                style.max_width,
                Some(available),
                style,
                horizontal,
            )
            .max(table_minimum)
            // Caption contributions include their own edges and margins.
            // The grid border edge is the wrapper width: subtract grid edges
            // here because block sizing adds them once to its content width.
            .max(caption_minimum.saturating_sub(horizontal).max(0))
            .min(MAX_WIDTH);
        let spare = (available - width - horizontal - margin[1] - margin[3]).max(0);
        match (
            style.margin[3] == Length::Auto,
            style.margin[1] == Length::Auto,
        ) {
            (true, true) => {
                margin[3] = spare / 2;
                margin[1] = spare - margin[3];
            }
            (true, false) => margin[3] = spare,
            (false, true) => margin[1] = spare,
            _ if self.doc.attr(index, "align").is_none() => {
                // HTML's legacy center/align behavior also aligns fixed-width
                // descendants. CSS text-align alone never centers block boxes.
                match style.legacy_align {
                    Some(Align::Center) => margin[3] += spare / 2,
                    Some(Align::Right) => margin[3] += spare,
                    _ => {}
                }
            }
            _ => {}
        }
        let x = (self.flow.left + margin[3]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        let y = self
            .flow
            .y
            .saturating_add(margin[0])
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        let outer_width = (width + horizontal).max(0);
        BlockGeometry { margin, padding, border, width, outer_width, x, y }
    }

    /// Reserve the paint items below the content and start the inner flow.
    #[inline(never)]
    fn open_block(&mut self, index: usize, style: &Style, link: Option<usize>, geometry: &BlockGeometry) -> OpenBlock {
        let BlockGeometry { padding, border, width, outer_width, x, y, .. } = *geometry;
        let top = y + border[0] + padding[0];
        let left = x + border[3] + padding[3];
        let colors = style.border_color.map(|color| color.unwrap_or(style.color));
        // A color propagated to the canvas is not repainted on its source box.
        // https://drafts.csswg.org/css-backgrounds-3/#body-background
        let mut background = if self.canvas_background==Some(index){None}else{style.background.and_then(|color|self.rect(x,y,outer_width,0,color))};
        // Keep the outer item bounds for geometry/hits. Color clipping changes
        // only coverage, using the actual used border and padding dimensions.
        let uniform = (border[0] > 0 && border == [border[0]; 4]
            && style.border_solid == [true; 4] && colors == [colors[0]; 4]
            && style.border_alpha == [style.border_alpha[0]; 4])
            .then_some(crate::paint::UniformBorder {
                width: border[0], color: colors[0], alpha: style.border_alpha[0],
            });
        let clip_insets = match style.background_clip {
            Some(css::BackgroundClip::PaddingBox) => border,
            Some(css::BackgroundClip::ContentBox) => std::array::from_fn(|side| border[side].saturating_add(padding[side])),
            _ => [0; 4],
        };
        let origin_insets = match style.background_origin {
            Some(css::BackgroundOrigin::BorderBox) => [0; 4],
            Some(css::BackgroundOrigin::ContentBox) => std::array::from_fn(|side| border[side].saturating_add(padding[side])),
            _ => border,
        };
        let mut rounded_border = false;
        if style.background_image.is_some() || matches!(style.display, Display::Block | Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineBlock) {
            let circular = if style.background_image.is_none() && (border == [0; 4] || uniform.is_some()) { style.circular_radius() } else { None };
            let radius = circular.unwrap_or(0.0) * self.zoom;
            let insets = clip_insets;
            // Unequal rounded insets produce elliptical inner corners, outside
            // this circular-color slice. Preserve their existing decoration.
            let insets = if radius > 0.0 && insets != [insets[0]; 4] { [0; 4] } else { insets };
            // A transparent color material still needs the circular stroke.
            // Reuse the ordinary item admission and final-size bookkeeping;
            // alpha zero leaves the original destination visible inside it.
            if background.is_none() && style.background.is_none()
                && radius > 0.0 && uniform.is_some()
                && matches!(style.background_clip, None | Some(css::BackgroundClip::BorderBox)) {
                background = self.rect(x, y, outer_width, 0, 0);
                if let Some(item) = background {
                    if let PaintItem::Rect { alpha, .. } = &mut self.layout.items[item] { *alpha = 0; }
                }
            }
            if let Some(item) = background.filter(|_| circular.is_some() || insets != [0; 4]) {
                if let PaintItem::Rect { color, alpha, .. } = self.layout.items[item] {
                    self.layout.items[item] = PaintItem::RoundedRect {
                        node:index,
                        x, y, width: outer_width, height: 0, color, alpha, radius,
                        border: if circular.is_some() { uniform } else { None },
                        background_insets: insets,
                    };
                    rounded_border = circular.is_some() && uniform.is_some();
                }
            }
        }
        // Opaque/unequal borders, elliptical inner curves and propagated
        // canvas colors retain their existing presentation.
        let image_radius = if (style.background.is_none() || self.canvas_background != Some(index))
            && (border == [0; 4] || style.border_alpha == [0; 4])
            && clip_insets == [clip_insets[0]; 4]
        { style.circular_radius().unwrap_or(0.0) * self.zoom } else { 0.0 };
        let joint_color = if image_radius > 0.0 { background.and(style.background) } else { None };
        let background_image = self.background_image(index, style, x, y, outer_width, 0, clip_insets, origin_insets, image_radius, joint_color);
        if background_image.is_some() && joint_color.is_some() {
            // Keep original item geometry/order and admission accounting.
            // Its material moves to the admitted image item, which also paints
            // the color when the resource is unavailable or has not arrived.
            if let Some(item) = background {
                match &mut self.layout.items[item] {
                    PaintItem::Rect { alpha, .. } | PaintItem::RoundedRect { alpha, .. } => *alpha = 0,
                    _ => unreachable!(),
                }
            }
        }
        let borders: [Option<usize>; 4] = std::array::from_fn(|side| {
            if border[side] > 0 && !rounded_border {
                let item=self.rect(x, y, 0, 0, colors[side]);
                if let Some(item)=item {if let PaintItem::Rect {alpha,..}=&mut self.layout.items[item] {*alpha=style.border_alpha[side];}}
                item
            } else {
                None
            }
        });
        let hit_box = if self.layout.items.len() < MAX_ITEMS
        {
            let item = self.layout.items.len();
            self.layout.items.push(PaintItem::HitBox {
                node:index,
                x,
                y,
                width: outer_width,
                height: 0,
                link,
                control: self.active_label.filter(|_| link.is_none()),
            });
            Some(item)
        } else {
            None
        };
        let tag = match &self.doc.nodes[index].kind {
            NodeKind::Element { tag, .. } => {
                if let Some(id) = self.anchor_label(index) {
                    self.anchor(index, id, y);
                }
                tag.clone()
            }
            _ => String::new(),
        };
        let minimum_line_height = self.line_metrics(style);
        let indent = self.length(style.text_indent.length,width,style).unwrap_or(0);
        let previous = std::mem::replace(
            &mut self.flow,
            Flow::new(
                left,
                left + width.max(1),
                top,
                style.align,
                style.white_space,
                minimum_line_height,
            ).with_indent(indent,style.text_indent.hanging,style.text_indent.each_line),
        );
        let list = matches!(tag.as_str(), "ul" | "ol");
        if list {
            let start = self
                .doc
                .attr(index, "start")
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(1)
                .clamp(-1_000_000, 1_000_000);
            self.lists.push(start);
        }
        let marker = if style.display_alias == Some("list-item") {
            let count = if let Some(counter) = self.lists.last_mut() {
                if let Some(value) = self
                    .doc
                    .attr(index, "value")
                    .filter(|_| tag == "li")
                    .and_then(|value| value.parse::<i32>().ok())
                {
                    *counter = value.clamp(-1_000_000, 1_000_000);
                }
                let value = *counter;
                *counter = counter.saturating_add(1);
                value
            } else {
                1
            };
            let text = counter_style::marker(style.list_style, count);
            text.and_then(|text| {
                let marker_width = self.text_width(&text, style);
                self.add_run(
                    text,
                    left - marker_width - (8.0 * self.zoom) as i32,
                    top,
                    style,
                    None,
                )
            })
        } else {
            None
        };
        if marker.is_some() {
            self.separate(" ");
        }
        let atom_start = self.atoms.len();
        // An earlier descendant flow must keep its first-baseline priority.
        let first_line_completion = self.line_completions;
        let vertical = border[0] + padding[0] + padding[2] + border[2];
        // The actual HTML document element uses the initial containing block.
        // An auto-height root still leaves its descendants' basis unresolved.
        let reference = if self.doc.kind == crate::html::DocumentKind::Html
            && self.parents[index] == Some(0)
            && self.doc.nodes[index].namespace == crate::html::Namespace::Html
            && matches!(&self.doc.nodes[index].kind, NodeKind::Element { tag, .. } if tag == "html")
            && matches!(&self.doc.nodes[0].kind, NodeKind::Element { tag, .. } if tag == "#document")
        {
            Some(self.viewport.height)
        } else {
            previous.definite_height
        };
        let specified_height = self.dimension(style.height, reference, style, vertical)
            .map(|height| self.constrained(height, style.min_height, style.max_height,
                reference, style, vertical));
        self.flow.definite_height = specified_height;
        OpenBlock { top, vertical, reference, specified_height, background, background_image, borders, hit_box,
            marker, list, atom_start, first_box: self.boxes.len(), first_line_completion, previous }
    }

    fn block_content(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize, width: i32, open: &OpenBlock) -> Option<FormattingContext> {
        let OpenBlock { specified_height, reference, vertical, .. } = *open;
        if style.skip_contents {
            None
        } else if style.display.flex_container() {
            let limits = [0, MAX_HEIGHT].map(|height| self.constrained(
                height, style.min_height, style.max_height, reference, style, vertical));
            Some(FormattingContext::Flex(self.flex(index, style, link, depth, width, specified_height, limits)))
        } else if style.display == Display::Grid {
            let group = self.grid(index, style, link, depth, width, specified_height);
            self.grid_budget.incomplete |= !group.complete;
            Some(FormattingContext::Grid(group))
        } else if style.display == Display::Table {
            self.table(index, style, link, depth, width);
            None
        } else {
            // An empty generated block can still establish intrinsic height
            // through percentage padding. Its percentage basis is the host's
            // content width, as for an ordinary in-flow block child.
            if let Some(padding_top)=style.before_block_padding_top {
                let generated_height=self.length(padding_top,width,style).unwrap_or(0).max(0);
                self.flow.y=self.flow.y.saturating_add(generated_height).min(MAX_HEIGHT);
            }
            for &child in self.layout_children(index) {
                self.walk(child, link, depth + 1);
                if self.finished() {
                    break;
                }
            }
            None
        }
    }

    /// Give the box its final height and return to the parent flow.
    #[inline(never)]
    fn close_block(&mut self, index: usize, style: &Style, depth: usize, geometry: BlockGeometry, open: OpenBlock, formatting: Option<FormattingContext>) -> i32 {
        let BlockGeometry { margin, padding, border, width, outer_width, x, y } = geometry;
        let OpenBlock { top, vertical, reference, specified_height, background, background_image, borders, hit_box,
            marker, list, atom_start, first_box, first_line_completion, previous } = open;
        self.finish_line(false, 0);
        if let Some(run) = marker {
            if let Some(first) = self.atoms.get(atom_start) {
                self.layout.runs[run].y = first.y;
            }
        }
        if list {
            self.lists.pop();
        }
        let natural_height = (self.flow.y - top).max(0);
        let content_height = self.constrained(
            specified_height.unwrap_or(natural_height),
            style.min_height,
            style.max_height,
            reference,
            style,
            vertical,
        );
        let outer_height =
            (border[0] + padding[0] + content_height + padding[2] + border[2]).clamp(0, MAX_HEIGHT);
        if let Some(item) = background {
            self.set_rect(item, x, y, outer_width, outer_height);
        }
        if let Some(item) = background_image {
            self.set_background_rect(item, x, y, outer_width, outer_height);
        }
        if let Some(item) = hit_box {
            if let PaintItem::HitBox { height, .. } = &mut self.layout.items[item] {
                *height = outer_height;
            }
        }
        let boxes = crate::paint::border_segments(x,y,outer_width,outer_height,border,style.border_alpha);
        for side in 0..4 {
            if let Some(item) = borders[side] {
                let (x, y, w, h) = boxes[side];
                self.set_rect(item, x, y, w, h);
            }
        }
        self.boxes.push(BoxKind::of(style.display), Some(index), first_box, BoxRecord {
            x,
            y,
            width,
            height: content_height,
            natural_height,
            definite_height: specified_height.is_some(),
            first_empty_baseline: self.flow.first_empty_line.filter(|(line,_)|*line==first_line_completion.saturating_add(1)).map(|(_,baseline)|baseline-y),
            last_empty_baseline: self.flow.last_empty_line.filter(|(line,_)|*line==self.line_completions).map(|(_,baseline)|baseline-y),
            padding,
            border,
            background,
            background_image,
            borders,
            hit_box,
            formatting,
        });
        self.used_margins.insert(index,margin);
        // A min/max-height constraint can establish a different final flex size.
        if matches!(style.display, Display::Flex | Display::InlineFlex | Display::Grid) && content_height != natural_height {
            self.resize_box(index, content_height, depth);
        }
        // Ordinary block descendants contribute their real in-flow baselines.
        let first_empty_line = (style.display==Display::Block && !style.overflow.y.scrollable())
            .then_some(self.flow.first_empty_line).flatten()
            .filter(|(line,_)|*line==first_line_completion.saturating_add(1));
        let last_empty_line = (style.display==Display::Block && !style.overflow.y.scrollable())
            .then_some(self.flow.last_empty_line).flatten()
            .filter(|(line,_)|*line==self.line_completions);
        self.flow = previous;
        if self.flow.first_empty_line.is_none() { self.flow.first_empty_line=first_empty_line; }
        if let Some(line)=last_empty_line { self.flow.last_empty_line=Some(line); }
        outer_height
    }
}

#[cfg(test)]
pub(super) mod stack_tests {
    use super::*;
    use std::cell::Cell;

    thread_local! { static LOWEST: Cell<usize> = const { Cell::new(usize::MAX) }; }

    /// Remember the lowest stack address that layout reached on this thread.
    #[inline(never)]
    pub(in crate::layout) fn note() {
        let here = 0u8;
        let at = std::hint::black_box(&raw const here).addr();
        LOWEST.with(|lowest| lowest.set(lowest.get().min(at)));
    }

    /// Stack bytes that layout uses for one kind of box nested to the limit.
    fn used(open: &'static str, close: &'static str) -> usize {
        std::thread::Builder::new().stack_size(32 * 1024 * 1024).spawn(move || {
            let doc = crate::html::parse(&format!("<!doctype html><body>{}x{}", open.repeat(MAX_DEPTH + 8), close.repeat(MAX_DEPTH + 8)));
            let start = 0u8;
            let start = std::hint::black_box(&raw const start).addr();
            let page = layout(&doc, 400);
            assert!(!page.border_rects.is_empty());
            start - LOWEST.with(Cell::get)
        }).unwrap().join().unwrap()
    }

    #[test]
    fn boxes_nested_to_the_depth_limit_fit_a_small_stack() {
        // Default threads have 2 MiB. Leave room for the caller and the leaf.
        const ALLOWANCE: usize = 1280 * 1024;
        let mut over = Vec::new();
        for (open, close) in [
            ("<div>", "</div>"),
            ("<div style='height:1px;overflow:auto'>", "</div>"),
            ("<span>", "</span>"),
            ("<div style='float:left'>", "</div>"),
            ("<div style='position:relative'>", "</div>"),
            ("<div style='position:absolute'>", "</div>"),
            ("<div style='display:inline-block'>", "</div>"),
            ("<div style='display:flex'>", "</div>"),
            ("<div style='display:flex;flex-direction:column'>", "</div>"),
            ("<div style='display:flex;flex-wrap:wrap'>", "</div>"),
            ("<div style='display:inline-flex'>", "</div>"),
            ("<div style='display:grid'>", "</div>"),
            ("<div style='display:table'>", "</div>"),
            ("<div style='display:table'><div style='display:table-caption'>", "</div></div>"),
            ("<table><tr><td>", "</table>"),
            ("<ul><li>", "</ul>"),
            ("<button>", "</button>"),
        ] {
            let bytes = used(open, close);
            if bytes > ALLOWANCE { over.push((open, bytes)); }
        }
        assert!(over.is_empty(), "{over:?}");
    }
}
