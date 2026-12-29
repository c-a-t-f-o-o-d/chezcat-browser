//! What a box draws, and the pass that writes it into the display list once
//! every box has its final place and size.
//!
//! Layout writes nothing into the list. A box counts the items it will draw
//! when it opens, which fixes their places in the list. Moving or stretching the box afterwards
//! changes nothing but the box.
use super::*;

/// The color of a background, with a corner curve or insets if it has them.
#[derive(Clone, Copy)]
enum Material {
    Plain,
    Shaped { radius: f32, border: Option<crate::paint::UniformBorder>, insets: [i32; 4] },
}

struct Image {
    image: css::BackgroundImage,
    presentation: crate::paint::BackgroundPresentation,
    clip_insets: [i32; 4],
    origin_insets: [i32; 4],
    radius: f32,
    backing_color: Option<u32>,
}

/// Background, borders and hit region of a block, flex, grid or table box or a
/// cell, in the order in which they are drawn.
struct BlockDrawing {
    node: usize,
    background: Option<(Material, u32, u8)>,
    image: Option<Image>,
    /// Color and alpha of the sides that are drawn as rectangles.
    borders: [Option<(u32, u8)>; 4],
    border_alpha: [u8; 4],
    link: Option<usize>,
    control: Option<usize>,
}

/// Backgrounds of row groups and of a row behind each cell of the row.
struct RowDrawing {
    layers: Vec<(usize, u32)>,
    /// Left edge from the row's own, and width.
    cells: Vec<(i32, i32)>,
    /// The cells stand below each other.
    down: bool,
}

enum Content {
    Block(Box<BlockDrawing>),
    Row(RowDrawing),
}

pub(super) struct Drawing {
    /// Place of the first item in the final display list.
    first: usize,
    count: usize,
    content: Content,
}

impl BlockDrawing {
    fn count(&self) -> usize {
        usize::from(self.background.is_some()) + usize::from(self.image.is_some())
            + self.borders.iter().flatten().count() + 1
    }

    fn items(&self, record: &BoxRecord, push: &mut dyn FnMut(PaintItem)) {
        let node = self.node;
        let (x, y) = (record.x, record.y);
        let outer_width = record.width + record.padding[1] + record.padding[3] + record.border[1] + record.border[3];
        let outer_height = record.outer_height();
        let (width, height) = (outer_width.max(0), outer_height.max(0));
        if let Some((material, color, alpha)) = self.background {
            push(match material {
                Material::Plain => PaintItem::Rect { node, x, y, width, height, color, alpha },
                Material::Shaped { radius, border, insets } => PaintItem::RoundedRect {
                    node, x, y, width, height, color, alpha, radius, border, background_insets: insets,
                },
            });
        }
        if let Some(image) = &self.image {
            push(PaintItem::Background {
                node, x, y, width, height, image: image.image.clone(), presentation: image.presentation.clone(),
                clip_insets: image.clip_insets, origin_insets: image.origin_insets,
                radius: image.radius, backing_color: image.backing_color,
            });
        }
        let sides = crate::paint::border_segments(x, y, outer_width, outer_height, record.border, self.border_alpha);
        for ((x, y, width, height), side) in sides.into_iter().zip(self.borders) {
            if let Some((color, alpha)) = side {
                push(PaintItem::Rect { node, x, y, width: width.max(0), height: height.max(0), color, alpha });
            }
        }
        push(PaintItem::HitBox {
            node, x, y, width: outer_width, height: outer_height, link: self.link, control: self.control,
        });
    }
}

impl Drawing {
    /// The box is turned. Before that it had this size.
    pub(super) fn turn(&mut self, turn: turn::Turn, size: [i32; 2]) {
        match &mut self.content {
            Content::Block(block) => {
                (block.borders, block.border_alpha) = (turn.sides(&block.borders), turn.sides(&block.border_alpha));
                if let Some((Material::Shaped { insets, .. }, ..)) = &mut block.background { *insets = turn.sides(insets); }
                if let Some(image) = &mut block.image {
                    (image.clip_insets, image.origin_insets) = (turn.sides(&image.clip_insets), turn.sides(&image.origin_insets));
                }
            }
            Content::Row(row) => {
                // The place on the axis along the cells says where they are.
                for (offset, own) in &mut row.cells {
                    let along = if row.down { [0, *offset, 0, *own] } else { [*offset, 0, *own, 0] };
                    let [x, y, _, _] = turn.place(along, size);
                    *offset = if turn.crosses(row.down) { y } else { x };
                }
                row.down = turn.crosses(row.down);
            }
        }
    }
}

impl RowDrawing {
    fn items(&self, record: &BoxRecord, push: &mut dyn FnMut(PaintItem)) {
        for &(node, color) in &self.layers {
            for &(offset, width) in &self.cells {
                let along = |start: i32| start.saturating_add(offset).clamp(-MAX_HEIGHT, MAX_HEIGHT);
                let ([x, y], [width, height]) = if self.down { ([record.x, along(record.y)], [record.width, width]) }
                    else { ([along(record.x), record.y], [width, record.height]) };
                push(PaintItem::Rect { node, x, y, width: width.max(0), height: height.max(0), color, alpha: 255 });
            }
        }
    }
}

impl Engine<'_> {
    /// Take the next places in the display list, as many as the limit allows.
    fn reserve(&mut self, wanted: usize, content: Content) -> Drawing {
        let first = self.drawn;
        let count = wanted.min(limits::budget().items.saturating_sub(first));
        self.drawn += count;
        Drawing { first, count, content }
    }

    pub(super) fn row_drawing(&mut self, layers: Vec<(usize, u32)>, cells: Vec<(i32, i32)>) -> Drawing {
        self.reserve(layers.len() * cells.len(), Content::Row(RowDrawing { layers, cells, down: false }))
    }

    /// Settle what a box draws below its content.
    pub(super) fn block_drawing(&mut self, index: usize, style: &Style, link: Option<usize>, padding: [i32; 4], border: [i32; 4]) -> Drawing {
        let colors = style.border_color.map(|color| color.unwrap_or(style.color));
        // A color propagated to the canvas is not repainted on its source box.
        // https://drafts.csswg.org/css-backgrounds-3/#body-background
        let mut background = if self.canvas_background == Some(index) { None }
            else { style.background.map(|color| (Material::Plain, color, 255)) };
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
        if style.background_image.is_some() || matches!(style.display, Display::Block | Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid | Display::InlineBlock) {
            let circular = if style.background_image.is_none() && (border == [0; 4] || uniform.is_some()) { style.circular_radius() } else { None };
            let radius = circular.unwrap_or(0.0) * self.zoom;
            // Unequal rounded insets produce elliptical inner corners, outside
            // this circular-color slice. Preserve their existing decoration.
            let insets = if radius > 0.0 && clip_insets != [clip_insets[0]; 4] { [0; 4] } else { clip_insets };
            // A transparent color material still needs the circular stroke.
            // Alpha zero leaves the original destination visible inside it.
            if background.is_none() && style.background.is_none()
                && radius > 0.0 && uniform.is_some()
                && matches!(style.background_clip, None | Some(css::BackgroundClip::BorderBox)) {
                background = Some((Material::Plain, 0, 0));
            }
            if let Some((material, ..)) = background.as_mut().filter(|_| circular.is_some() || insets != [0; 4]) {
                *material = Material::Shaped { radius, border: if circular.is_some() { uniform } else { None }, insets };
                rounded_border = circular.is_some() && uniform.is_some();
            }
        }
        // Opaque/unequal borders, elliptical inner curves and propagated
        // canvas colors retain their existing presentation.
        let image_radius = if (style.background.is_none() || self.canvas_background != Some(index))
            && (border == [0; 4] || style.border_alpha == [0; 4])
            && clip_insets == [clip_insets[0]; 4]
        { style.circular_radius().unwrap_or(0.0) * self.zoom } else { 0.0 };
        let backing_color = if image_radius > 0.0 { background.and(style.background) } else { None };
        let image = style.background_image.as_ref().map(|image| Image {
            image: image.clone(), presentation: self.background_presentation(style),
            clip_insets, origin_insets, radius: image_radius, backing_color,
        });
        if image.is_some() && backing_color.is_some() {
            // The color is painted with the image, also when the resource is
            // unavailable or has not arrived. Its own item stays for the hit
            // region and for the order.
            if let Some((_, _, alpha)) = &mut background { *alpha = 0; }
        }
        let borders = std::array::from_fn(|side|
            (border[side] > 0 && !rounded_border).then_some((colors[side], style.border_alpha[side])));
        let drawing = BlockDrawing {
            node: index, background, image, borders, border_alpha: style.border_alpha, link,
            control: self.active_label.filter(|_| link.is_none()),
        };
        self.reserve(drawing.count(), Content::Block(Box::new(drawing)))
    }

    /// Write the display list: the leaves and the drawing of every box, each at
    /// the place that it took during layout.
    pub(super) fn write_display_list(&mut self) {
        let (runs, controls, mut images) = self.finish_leaves();
        // Text around other content of a formula lies below all of it.
        let mut runs: Vec<_> = runs.into_iter().enumerate().collect();
        runs.sort_by_key(|&(_, place)| place);
        let mut runs = runs.into_iter().peekable();
        let mut controls = controls.into_iter().enumerate().peekable();
        let mut order: Vec<_> = self.boxes.all().iter()
            .filter(|item| item.drawing.count > 0)
            .map(|item| (&item.drawing, &item.record))
            .collect();
        order.sort_unstable_by_key(|(drawing, _)| drawing.first);
        let mut boxes = order.into_iter().peekable();
        let items = &mut self.layout.items;
        items.reserve_exact(self.drawn - items.len());
        while items.len() < self.drawn {
            let place = items.len();
            if let Some((run, _)) = runs.next_if(|&(_, at)| at == place) {
                items.push(PaintItem::Text(run));
            } else if let Some((drawing, record)) = boxes.next_if(|(drawing, _)| drawing.first == place) {
                let end = place + drawing.count;
                let mut push = |item| if items.len() < end { items.push(item); };
                match &drawing.content {
                    Content::Block(block) => block.items(record, &mut push),
                    Content::Row(row) => row.items(record, &mut push),
                }
                debug_assert_eq!(items.len(), end);
            } else if let Some((control, _)) = controls.next_if(|&(_, at)| at == place) {
                items.push(PaintItem::Control(control));
            } else {
                let Some((at, item)) = images.next() else {
                    debug_assert!(false, "nothing is drawn at {place}");
                    break;
                };
                debug_assert_eq!(at, place);
                items.push(item);
            }
        }
    }
}
