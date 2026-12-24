//! Bounded block/inline layout and a small, original flex formatting context.
//! Flex text is laid out once at its assigned width. Later height changes resize
//! stored boxes and translate their geometry, including nested flex children.
//! Wrapping columns only learn their line widths after measuring item heights,
//! so their items may be laid out a second time within a shared work budget.
use std::collections::{BTreeMap, HashMap};

use crate::css::{
    self, Align, Display, FlexAlign, FlexDirection, FlexPack, Length, LineHeight, ListStyle,
    Position, Style, TabSize, WhiteSpace,
};
use crate::fonts::Book;
use crate::forms::{self, Kind};
use crate::html::{Document, NodeKind};
use crate::paint::{ClipRect, GLYPH_ADVANCE, GLYPH_HEIGHT};
use crate::text::{FontSpec, Shape};

const MAX_RUNS: usize = 100_000;
const MAX_ITEMS: usize = 250_000;
const MAX_HEIGHT: i32 = 1_000_000;
const MAX_WIDTH: i32 = 32_768;
const MAX_DEPTH: usize = 128;
const MAX_FLEX_ITEMS: usize = 2_048;
const MAX_FLEX_WORK: usize = 4_000_000;
/// Work that repeated flex layout may add to a page in total: one unit for each
/// node, and one for each block of text or attribute bytes, read again.
const MAX_FLEX_RELAYOUT: usize = 40_000;
const RELAYOUT_BYTES_PER_UNIT: usize = 32;
const MAX_POSITIONED: usize = 2_048;
#[path = "layout_button_icon.rs"]
mod button_icon;
#[path="layout_scroll.rs"]
mod scrolling;
#[path = "layout_offset_parent.rs"]
mod offset_parent;
pub(crate) use offset_parent::{offset_parent_storage, offset_parent_work, OffsetParent};
#[path = "layout_translate.rs"]
mod translate;
pub(crate) use translate::VisualBorderRect;
#[path = "layout_opacity.rs"]
mod opacity;
#[path = "layout_grid.rs"]
mod grid;
#[path = "layout_grid_tracks.rs"]
mod grid_tracks;
#[cfg(test)]
#[path = "layout_grid_track_tests.rs"]
mod grid_track_tests;
#[path = "layout_order.rs"]
mod item_order;
use grid::GridGroup;
#[path = "layout_table_rows.rs"]
mod table_rows;

#[cfg(test)]
#[path = "layout_background_tests.rs"]
mod background_tests;

#[cfg(test)]
#[path = "layout_native_padding_tests.rs"]
mod native_padding_tests;

#[cfg(test)]
#[path = "layout_cascaded_viewport_tests.rs"]
mod cascaded_viewport_tests;

#[cfg(test)]
#[path = "layout_offset_parent_tests.rs"]
mod offset_parent_tests;

#[cfg(test)]
#[path = "layout_inline_word_intrinsic_tests.rs"]
mod inline_word_intrinsic_tests;
#[cfg(test)]
#[path = "layout_intrinsic_text_tests.rs"]
mod intrinsic_text_tests;

#[cfg(test)]
#[path = "layout_pre_line_tests.rs"]
mod pre_line_tests;

#[cfg(test)]
#[path = "layout_implicit_grid_tests.rs"]
mod implicit_grid_tests;

#[cfg(test)]
#[path = "layout_grid_alignment_tests.rs"]
mod grid_alignment_tests;

fn native_button_padding(kind: Option<Kind>) -> bool {
    matches!(kind, Some(Kind::Button | Kind::Submit | Kind::Reset))
}

/// Use page-space limits for an open axis. Actual paint buffers and hit
/// rectangles intersect this clip with their finite bounds before drawing.
fn overflow_clip(mut padding: ClipRect, overflow: css::Overflow) -> Option<ClipRect> {
    match (overflow.clips_x(), overflow.clips_y()) {
        (false, false) => return None,
        (true, true) => {}
        (true, false) => {
            padding.top = i32::MIN;
            padding.bottom = i32::MAX;
        }
        (false, true) => {
            padding.left = i32::MIN;
            padding.right = i32::MAX;
        }
    }
    Some(padding)
}

fn clipped_bottom(bounds: ClipRect, clip: Option<ClipRect>) -> Option<i32> {
    // Preserve zero-width layout extents when they are not clipped.
    let Some(clip) = clip else {
        return Some(bounds.bottom);
    };
    let area = bounds.intersect(clip);
    (area.left < area.right && area.top < area.bottom).then_some(area.bottom)
}

#[derive(Clone, Copy, Default)]
struct Intrinsic {
    preferred: i32,
    minimum: i32,
}

#[derive(Clone, Copy)]
struct TabStop {
    interval: i32,
    zero_width: i32,
}
impl TabStop {
    fn preserves_phase(self, later: Self) -> bool {
        // A zero tab does not move the pen. Otherwise the first aligned
        // period must also align every later stop's interval.
        later.interval == 0 || (self.interval != 0 && self.interval % later.interval == 0)
    }
    fn advance(self, offset: i32) -> i32 {
        if self.interval == 0 { return 0; }
        let gap = self.interval - offset.max(0) % self.interval;
        if gap.saturating_mul(2) < self.zero_width {
            gap.saturating_add(self.interval)
        } else { gap }
    }
}

// Only the first and last line join adjacent inline contributions. The
// preferred width already accounts for the complete intervening lines.
#[derive(Clone, Copy, Default)]
struct IntrinsicInline {
    first: i32,
    last: i32,
    breaks: bool,
    leading_space: bool,
    trailing_space: bool,
    leading_space_width: i32,
    trailing_space_width: i32,
    first_letter: Option<i32>,
    last_letter: Option<i32>,
    leading_space_letter: Option<i32>,
    trailing_space_letter: Option<i32>,
    first_content: bool,
    last_content: bool,
    middle: i32,
    // Historical names: collapsed summaries also admit bounded Latin-1 AL.
    ascii_word: bool,
    ascii_head: i32,
    ascii_head_tab: Option<TabStop>,
    // Zero, one, or multiple tabs: a summary classification, not admission.
    tabs: u8,
    preferred_tab: Option<(i32, TabStop)>,
    first_preferred_tab: Option<(i32, TabStop)>,
    // Known tab-free first line, independent of tabs on later forced lines.
    first_tab_free: bool,
    ascii_tail: i32,
}

#[derive(Clone, Copy)]
struct Mark {
    runs: usize,
    items: usize,
    atoms: usize,
    controls: usize,
    anchors: usize,
    boxes: usize,
    pending: usize,
    decorations: usize,
}

/// Everything a discarded layout pass must restore besides per-node records.
struct Checkpoint {
    mark: Mark,
    targets: usize,
    relatives: usize,
    inline_texts: usize,
    line_number: usize,
    line_completions: usize,
    visits: usize,
    separator: &'static str,
    inline_unforced: Option<(usize, bool)>,
    lists: Vec<i32>,
}

#[derive(Clone, Copy)]
struct Span {
    start: Mark,
    end: Mark,
}

struct FlexItem {
    nodes: Vec<usize>,
    style: Style,
    margin: [i32; 4],
    edges: [i32; 2], // Horizontal and vertical padding + borders.
    intrinsic: Intrinsic,
    base: f64,
    minimum: f64,
    maximum: f64,
    main: f64,
    width: i32,
    // Wrapping columns: content width before and after line stretching.
    unstretched_width: i32,
    line_width: i32,
    height: i32,
    natural_height: i32,
    minimum_height: i32,
    span: Option<Span>,
    x: i32,
    y: i32,
    replaced: bool,
    anonymous: bool,
}

struct FlexGroup {
    context: Option<usize>,
    style: Style,
    items: Vec<FlexItem>,
    lines: Vec<std::ops::Range<usize>>,
    // This container or a nested flex item wraps columns, so a height assigned
    // after layout can change item widths as well as positions.
    wraps_columns: bool,
    /// An automatic height that a minimum or maximum changed. It bounds wrapped
    /// columns but gives percentages no definite basis.
    bounded_height: Option<i32>,
    /// Keep the current lines at any height, because their items' widths can
    /// no longer follow a different set of columns.
    lines_kept: bool,
    /// A parent flex or grid container assigns this container's height, which
    /// makes it a definite percentage basis whatever value it has.
    height_assigned: bool,
}

impl FlexGroup {
    fn has_height_percentages(&self) -> bool {
        self.style.gap[0].has_percentage() || self.items.iter().any(|item| {
            let style = &item.style;
            [style.height, style.min_height, style.flex_basis].into_iter().chain(style.max_height)
                .any(Length::has_percentage)
        })
    }
}

enum FormattingContext {
    Flex(FlexGroup),
    Grid(GridGroup),
}

struct TableRow {
    node: Option<usize>,
    parent: usize,
    cells: Vec<usize>,
}

struct BoxRecord {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    natural_height: i32,
    definite_height: bool,
    first_empty_baseline: Option<i32>, // Relative to this box's border top.
    last_empty_baseline: Option<i32>,
    padding: [i32; 4],
    border: [i32; 4],
    background: Option<usize>,
    background_image: Option<usize>,
    borders: [Option<usize>; 4],
    hit_box: Option<usize>,
    formatting: Option<FormattingContext>,
}

impl BoxRecord {
    fn grid_complete(&self) -> bool {
        !matches!(&self.formatting, Some(FormattingContext::Grid(group)) if !group.complete)
    }
}

struct Pending {
    node: usize,
    link: Option<usize>,
    label: Option<usize>,
    depth: usize,
    x: i32,
    y: i32,
    fixed: bool,
    placed_bounds: Option<ClipRect>,
}

#[derive(Clone, Copy)]
struct ContainingBlock {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    definite_height: bool,
}

#[derive(Debug)]
pub struct TextRun {
    pub(crate) node:usize,
    pub x: i32,
    pub y: i32,
    pub text: String,
    pub scale: i32,
    pub color: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Text-stream separation; wrapping and font changes do not create spaces.
    pub separator_before: &'static str,
    #[cfg_attr(not(test), allow(dead_code))]
    pub link: Option<usize>,
    pixel_width: i32,
    pub shaped: Option<Shape>,
}

impl TextRun {
    pub fn width(&self) -> i32 {
        self.pixel_width
    }
    pub fn ascent(&self) -> i32 {
        self.shaped
            .as_ref()
            .map_or(GLYPH_HEIGHT * self.scale, |shape| shape.ascent)
    }
    pub fn height(&self) -> i32 {
        self.shaped
            .as_ref()
            .map_or((GLYPH_HEIGHT + 2) * self.scale, Shape::height)
    }
    pub fn character_x(&self, index: usize) -> i32 {
        if self.text == "\t" { return if index == 0 { 0 } else { self.pixel_width }; }
        self.shaped
            .as_ref()
            .map_or(index as i32 * GLYPH_ADVANCE * self.scale, |shape| {
                shape.x(index)
            })
    }
    pub fn character_at(&self, x: i32) -> usize {
        if self.text == "\t" { return usize::from(x.saturating_mul(2) >= self.pixel_width); }
        self.shaped.as_ref().map_or_else(
            || {
                let advance = GLYPH_ADVANCE * self.scale;
                (((x + advance / 2).max(0) / advance) as usize).min(self.text.chars().count())
            },
            |shape| shape.hit(x),
        )
    }
}

#[derive(Clone, Debug)]
pub enum PaintItem {
    Rect {
        node:usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        color: u32,
        alpha: u8,
    },
    /// One circular radius on an opaque block color background, optionally
    /// including one uniform solid border in the same boundary composite.
    /// The unnormalized radius is retained across final sizing/flex stretch.
    RoundedRect {
        node:usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        color: u32,
        alpha: u8,
        radius: f32,
        border: Option<crate::paint::UniformBorder>,
        /// Used physical color-clip insets; outer bounds remain border bounds.
        background_insets: [i32; 4],
    },
    Text(usize),
    Control(usize),
    /// A block decoration, independent of replaced-image atoms and intrinsic size.
    Background {
        node: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        image: css::BackgroundImage,
        presentation: crate::paint::BackgroundPresentation,
        clip_insets: [i32; 4],
        origin_insets: [i32; 4],
        /// Equal outer radius, normalized at final painted size.
        radius: f32,
        /// Joint opaque color/image material, clipped once at the curved edge.
        backing_color: Option<u32>,
    },
    Image {
        node: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        presentation: crate::paint::ImagePresentation,
        /// Equal circular content radius for admitted decoded HTML images.
        /// Uniform used edges are subtracted before normalization at final
        /// content size, including later flex/positioned sizing.
        radius: f32,
    },
    /// Interactive box geometry participates in hit order but paints no pixels.
    HitBox {
        node:usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        link: Option<usize>,
        control: Option<usize>,
    },
}

#[derive(Clone)]
struct HitRegion {
    node:usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    link: Option<usize>,
    control: Option<usize>,
}

const HIT_CHUNK_SIZE: usize = 64;
pub(crate) const PAINT_CHUNK_SIZE: usize = 64;

struct HitChunk {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    has_fixed: bool,
}

impl HitChunk {
    fn can_contain(&self, x: i32, y: i32) -> bool {
        self.has_fixed || (x >= self.left && x < self.right && y >= self.top && y < self.bottom)
    }
}

struct PaintChunk {
    top: i32,
    bottom: i32,
    has_fixed: bool,
}

#[derive(Clone, Debug)]
pub struct ImageControl {
    /// Content coordinates relative to the control's border-box origin.
    /// All values are zoomed layout pixels; side arrays are top/right/bottom/left.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub border: [i32; 4],
    pub border_color: [u32; 4],
    pub border_alpha: [u8; 4],
    pub presentation: crate::paint::ImagePresentation,
}

#[derive(Clone, Debug)]
pub struct ControlBackground {
    pub image: css::BackgroundImage,
    pub presentation: crate::paint::BackgroundPresentation,
}

#[derive(Clone, Debug)]
pub struct ControlBox {
    pub node: usize,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: i32,
    pub text_font: Option<FontSpec>,
    pub color: u32,
    pub background: Option<u32>,
    /// One CSS image layer on native button/submit/reset controls. It paints
    /// inside the control item, between its native face and foreground.
    pub background_image: Option<ControlBackground>,
    /// Authored native button-family padding, in zoomed top/right/bottom/left pixels.
    /// Other native control consumers retain their existing geometry paths.
    pub padding: [i32; 4],
    pub image: Option<ImageControl>,
}

#[derive(Default)]
struct FixedGeometry {
    runs: Vec<usize>,
    items: Vec<usize>,
    controls: Vec<usize>,
    anchors: Vec<usize>,
    hits: Vec<usize>,
}

/// The padding box and the leading borders actually used by the renderer.
/// Ordinary inline text has no client box; replaced elements do.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClientBox {
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub padding: [i32; 4],
}

/// Final unclipped border box in build coordinates. Fixed y is viewport-relative;
/// ordinary y is document-relative. Painting may translate fixed items on scroll,
/// while this canonical measurement remains unchanged for CSSOM snapshots.
#[derive(Clone, Copy, Debug)]
pub struct BorderRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub fixed: bool,
}

pub struct Layout {
    viewport: ViewportLayout,
    pub(crate) stylesheet_cache: Option<css::StylesheetCache>,
}

impl Layout {
    pub(crate) fn from_parts(viewport: ViewportLayout, stylesheet_cache: Option<css::StylesheetCache>) -> Self {
        Self { viewport, stylesheet_cache }
    }

    /// Separate the completed viewport from the selector cache owned by the layout thread.
    pub(crate) fn into_parts(self) -> (ViewportLayout, Option<css::StylesheetCache>) {
        (self.viewport, self.stylesheet_cache)
    }
}

impl std::ops::Deref for Layout {
    type Target = ViewportLayout;

    fn deref(&self) -> &Self::Target {
        &self.viewport
    }
}

impl std::ops::DerefMut for Layout {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.viewport
    }
}

/// Painting and hit testing use the same geometry for this document and viewport.
pub struct ViewportLayout {
    pub(crate) unpainted_backgrounds:Vec<(usize,css::BackgroundImage)>,
    pub(crate) has_hover_styles:bool,
    pub(crate) root_hit_node:Option<usize>,
    pub(crate) computed_properties: css::ComputedProperties,
    pub runs: Vec<TextRun>,
    pub items: Vec<PaintItem>,
    pub(crate) opacity_groups: Vec<crate::paint::OpacityGroup>,
    pub(crate) opacity_unavailable: bool,
    pub(crate) opacity_unsupported: bool,
    pub(crate) opacity_draw_refused: std::cell::Cell<bool>,
    pub(crate) opacity_root_background_unsupported: bool,
    pub anchors: Vec<(String, i32)>,
    anchor_nodes: Vec<usize>,
    pub controls: Vec<ControlBox>,
    pub(crate) button_icons: HashMap<usize, button_icon::ButtonIcon>,
    /// Laid out formulas by their math element.
    pub(crate) formulas: HashMap<usize, std::sync::Arc<crate::mathml::Picture>>,
    pub(crate) rendered_summaries: Vec<usize>,
    targets: Vec<String>,
    target_nodes: Vec<usize>,
    hits: Vec<HitRegion>,
    raw_hits: Vec<HitRegion>,
    hit_clips: Vec<Option<ClipRect>>,
    hit_chunks: Vec<HitChunk>,
    paint_chunks: Vec<PaintChunk>,
    pub height: i32,
    pub client_boxes: Vec<Option<ClientBox>>,
    pub scroll_heights: Vec<Option<i32>>,
    pub scroll_widths: Vec<Option<i32>>,
    pub viewport_scroll_height:i32,
    pub viewport_scroll_width:i32,
    pub viewport_scroll_unavailable:bool,
    pub(crate) incomplete_grid_nodes: Vec<bool>,
    pub border_rects: Vec<Option<BorderRect>>,
    /// Empty vectors mean the raw rectangles are also the visual geometry.
    pub(crate) visual_border_rects: Vec<Option<VisualBorderRect>>,
    pub(crate) visual_unavailable: Vec<bool>,
    pub(crate) transform_translations: Vec<Option<[f64; 2]>>,
    /// No padding-box record is insufficient to prove no inline CSS box.
    pub offset_unavailable: Vec<bool>,
    pub(crate) offset_parents: Vec<OffsetParent>,
    fixed_runs: Vec<bool>,
    fixed_items: Vec<bool>,
    fixed_controls: Vec<bool>,
    fixed_anchors: Vec<bool>,
    fixed_hits: Vec<bool>,
    /// Zero is ordinary flow; positioned nodes use their document index + 1.
    positioned_items: Vec<usize>,
    item_clips: Vec<Option<ClipRect>>,
    run_clips: Vec<Option<ClipRect>>,
    fixed: FixedGeometry,
    scroll: i32,
    root_scroll_x: i32,
    nested_scrolls: HashMap<usize, i32>,
    nested_scrolls_x: HashMap<usize, i32>,
    scroll_parents: Vec<Option<usize>>,
    clip_parents: Vec<Option<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FragmentScroll {
    Top,
    Position(i32),
    Stay,
    Missing,
}

impl ViewportLayout {
    /// Fixed items translate on scroll, so their original chunk bounds cannot
    /// reject a viewport. Other chunks retain final layout coordinates.
    pub(crate) fn paint_chunk_offscreen(&self, chunk: usize, scroll: i32, height: i32) -> bool {
        if height <= 0 { return false; }
        self.paint_chunks.get(chunk).is_some_and(|bounds|
            !bounds.has_fixed && (bounds.bottom <= scroll
                || bounds.top >= scroll.saturating_add(height)))
    }

    fn build_paint_chunks(&mut self) {
        self.paint_chunks = self.items.chunks(PAINT_CHUNK_SIZE)
            .zip(self.fixed_items.chunks(PAINT_CHUNK_SIZE))
            .map(|(items, fixed)| {
                let bounds = items.iter().map(|item| match item {
                    PaintItem::Text(index) => {
                        let run = &self.runs[*index];
                        (run.y, run.height())
                    }
                    PaintItem::Control(index) => {
                        let control = &self.controls[*index];
                        (control.y, control.height)
                    }
                    PaintItem::Rect { y, height, .. }
                    | PaintItem::RoundedRect { y, height, .. }
                    | PaintItem::Background { y, height, .. }
                    | PaintItem::Image { y, height, .. }
                    | PaintItem::HitBox { y, height, .. } => (*y, *height),
                });
                let (top, bottom) = bounds.fold((i32::MAX, i32::MIN), |(top, bottom), (y, height)| {
                    (top.min(y), bottom.max(y.saturating_add(height)))
                });
                PaintChunk { top, bottom, has_fixed: fixed.iter().any(|&value| value) }
            })
            .collect();
    }

    pub(crate) fn has_fixed_paint(&self) -> bool {
        !self.fixed.items.is_empty() || !self.fixed.runs.is_empty() || !self.fixed.controls.is_empty()
    }

    pub(crate) fn fragment_scroll(
        &self, doc: &Document, fragment: &str, check: impl Fn() -> Result<(), String>,
    ) -> Result<FragmentScroll, String> {
        Ok(self.scroll_to_indicated_part(crate::navigation::indicated_part(doc, fragment, check)?))
    }

    pub(crate) fn scroll_to_indicated_part(&self, target: crate::navigation::IndicatedPart) -> FragmentScroll {
        use crate::navigation::IndicatedPart;
        let node = match target {
            IndicatedPart::Top => return FragmentScroll::Top,
            IndicatedPart::Missing => return FragmentScroll::Missing,
            IndicatedPart::Element(node) => node,
        };
        let Some(position) = self.anchor_nodes.iter().position(|&anchor| anchor == node) else {
            // A beforematch listener can remove the selected element's label.
            return self.border_rects.get(node).and_then(Option::as_ref)
                .filter(|rect| !rect.fixed).map_or(FragmentScroll::Stay, |rect| FragmentScroll::Position(rect.y));
        };
        if self.fixed_anchors[position] { return FragmentScroll::Stay; }
        FragmentScroll::Position(self.anchors[position].1)
    }

    pub fn link_targets(&self) -> impl Iterator<Item = &str> {
        self.targets.iter().map(String::as_str)
    }
    /// Positive clipped hit regions intersecting this viewport. Regions may
    /// overlap or be occluded; only link_at at an actual point proves a hit.
    pub(crate) fn viewport_link_regions(&self, width: i32, scroll: i32, height: i32) -> usize {
        if width <= 0 || height <= 0 { return 0; }
        self.hits.iter().filter(|hit| hit.link.is_some_and(|index| index < self.targets.len())
            && hit.width > 0 && hit.height > 0 && hit.x < width && hit.x.saturating_add(hit.width) > 0
            && hit.y < scroll.saturating_add(height) && hit.y.saturating_add(hit.height) > scroll).count()
    }
    pub(crate) fn background_sources(&self) -> impl Iterator<Item = (usize, &css::BackgroundImage)> {
        self.items.iter().filter_map(|item| match item {
            PaintItem::Background { node, image, .. } => Some((*node, image)),
            PaintItem::Control(index) => {
                let control = &self.controls[*index];
                control.background_image.as_ref().map(|background| (control.node, &background.image))
            }
            _ => None,
        }).chain(self.unpainted_backgrounds.iter().map(|(node, image)| (*node, image)))
    }
    /// Walk paint-order chunks backward. A chunk with fixed content is always
    /// scanned because scrolling translates those hits after these bounds form.
    fn hit_at(&self, x: i32, y: i32) -> Option<&HitRegion> {
        for (hits, bounds) in self.hits.chunks(HIT_CHUNK_SIZE)
            .zip(&self.hit_chunks).rev()
        {
            if !bounds.can_contain(x, y) {
                continue;
            }
            if let Some(hit) = hits.iter().rev().find(|hit|
                x >= hit.x && x < hit.x.saturating_add(hit.width)
                && y >= hit.y && y < hit.y.saturating_add(hit.height))
            {
                return Some(hit);
            }
        }
        None
    }

    pub(crate) fn element_node_at(&self,x:i32,y:i32)->Option<usize>{
        self.hit_at(x,y).and_then(|h|(h.node!=0).then_some(h.node))
    }
    pub fn link_node_at(&self, x: i32, y: i32) -> Option<usize> {
        self.hit_at(x, y).and_then(|hit| hit.link)
            .and_then(|index| self.target_nodes.get(index)).copied()
    }
    /// Fixed content uses the same document-coordinate interface as ordinary
    /// content. Translate only its geometry when the viewport scroll changes;
    /// no layout or paint pass is repeated and a down/up round trip is exact.
    pub fn set_scroll(&mut self, scroll: i32) {
        let scroll = scroll.clamp(0, MAX_HEIGHT);
        let delta = scroll - self.scroll;
        if delta == 0 {
            return;
        }
        self.scroll = scroll;
        for &index in &self.fixed.runs {
            self.runs[index].y += delta;
        }
        for &index in &self.fixed.items {
            if let Some(clip) = &mut self.item_clips[index] {
                *clip = clip.translate_y(delta);
            }
            match &mut self.items[index] {
                PaintItem::Rect { y, .. }
                | PaintItem::RoundedRect { y, .. }
                | PaintItem::Background { y, .. }
                | PaintItem::Image { y, .. }
                | PaintItem::HitBox { y, .. } => *y += delta,
                _ => {}
            }
        }
        for &index in &self.fixed.runs {
            if let Some(clip) = &mut self.run_clips[index] {
                *clip = clip.translate_y(delta);
            }
        }
        for &index in &self.fixed.controls {
            self.controls[index].y += delta;
        }
        for &index in &self.fixed.anchors {
            self.anchors[index].1 += delta;
        }
        for &index in &self.fixed.hits {
            self.hits[index].y += delta;
        }
    }

    /// Move the retained root scene while keeping fixed descendants stationary.
    /// The measured document width and raw layout boxes retain document coordinates.
    pub(crate) fn root_scroll_x(&self) -> i32 { self.root_scroll_x }

    pub(crate) fn set_root_scroll_x(&mut self, offset: i32, viewport_width: i32) {
        let maximum = self.viewport_scroll_width.saturating_sub(viewport_width).max(0);
        let next = offset.clamp(0, maximum);
        let delta = self.root_scroll_x.saturating_sub(next);
        if delta == 0 { return; }
        self.root_scroll_x = next;
        for (index, run) in self.runs.iter_mut().enumerate() {
            if !self.fixed_runs[index] { run.x = run.x.saturating_add(delta); }
        }
        for (index, control) in self.controls.iter_mut().enumerate() {
            if !self.fixed_controls[index] { control.x = control.x.saturating_add(delta); }
        }
        for (index, item) in self.items.iter_mut().enumerate() {
            if self.fixed_items[index] { continue; }
            match item {
                PaintItem::Rect { x, .. } | PaintItem::RoundedRect { x, .. }
                | PaintItem::Background { x, .. } | PaintItem::Image { x, .. }
                | PaintItem::HitBox { x, .. } => *x = x.saturating_add(delta),
                PaintItem::Text(_) | PaintItem::Control(_) => {},
            }
            if let Some(clip) = self.item_clips[index].as_mut() {
                *clip = ClipRect { left: clip.left.saturating_add(delta),
                    right: clip.right.saturating_add(delta), ..*clip };
            }
        }
        for (index, clip) in self.run_clips.iter_mut().enumerate() {
            if !self.fixed_runs[index] {
                if let Some(clip) = clip.as_mut() {
                    *clip = ClipRect { left: clip.left.saturating_add(delta),
                        right: clip.right.saturating_add(delta), ..*clip };
                }
            }
        }
        if self.visual_border_rects.is_empty() {
            self.visual_border_rects = self.border_rects.iter().map(|raw| raw.map(|rect|
                VisualBorderRect {
                    x: f64::from(rect.x), y: f64::from(rect.y),
                    width: f64::from(rect.width), height: f64::from(rect.height),
                    fixed: rect.fixed,
                }
            )).collect();
            self.visual_unavailable = self.border_rects.iter().enumerate()
                .map(|(index, raw)| raw.is_none() && self.offset_unavailable[index]).collect();
        }
        for rect in self.visual_border_rects.iter_mut().flatten() {
            if !rect.fixed { rect.x += f64::from(delta); }
        }
        for (index, clip) in self.hit_clips.iter_mut().enumerate() {
            if !self.fixed_hits[index] {
                if let Some(clip) = clip.as_mut() {
                    *clip = ClipRect { left: clip.left.saturating_add(delta),
                        right: clip.right.saturating_add(delta), ..*clip };
                }
            }
        }
        // A wheel step changes geometry, not hit identity or order. Reuse the
        // retained vectors instead of cloning every region and allocating a new
        // chunk vector for each step. The raw bounds still restore clipped hits.
        if self.hits.len() != self.raw_hits.len() {
            self.hits = self.raw_hits.clone();
        }
        for (index, source) in self.raw_hits.iter_mut().enumerate() {
            if !self.fixed_hits[index] { source.x = source.x.saturating_add(delta); }
            let hit = &mut self.hits[index];
            hit.x = source.x; hit.y = source.y;
            hit.width = source.width; hit.height = source.height;
            if let Some(clip) = self.hit_clips[index] {
                let area = ClipRect::new(hit.x, hit.y, hit.width, hit.height).intersect(clip);
                hit.x = area.left; hit.y = area.top;
                hit.width = area.right - area.left; hit.height = area.bottom - area.top;
            }
        }
        self.hit_chunks.clear();
        self.hit_chunks.extend(self.hits.chunks(HIT_CHUNK_SIZE)
            .zip(self.fixed_hits.chunks(HIT_CHUNK_SIZE))
            .map(|(hits, fixed)| HitChunk {
                left: hits.iter().map(|hit| hit.x).min().unwrap_or(0),
                top: hits.iter().map(|hit| hit.y).min().unwrap_or(0),
                right: hits.iter().map(|hit| hit.x.saturating_add(hit.width)).max().unwrap_or(0),
                bottom: hits.iter().map(|hit| hit.y.saturating_add(hit.height)).max().unwrap_or(0),
                has_fixed: fixed.iter().any(|&value| value),
            }));
    }

    /// Move one measured scrollport's descendants on its selected axis in the
    /// retained scene used by paint, pointer hits and CSSOM visual geometry.
    /// The clip stays at the panel padding box; raw hit bounds are re-clipped
    /// after every move so previously hidden targets can become reachable.
    pub(crate) fn nested_scrolls(&self) -> &HashMap<usize, i32> { &self.nested_scrolls }
    pub(crate) fn nested_scrolls_x(&self) -> &HashMap<usize, i32> { &self.nested_scrolls_x }

    /// Use the painted hit and its DOM ancestors so an overlay cannot steal a
    /// wheel tick for a panel behind it. Only measured forward ranges
    /// with an actual client box can consume movement.
    pub(crate) fn nested_scrollports_at(&self, doc: &Document, x: i32, y: i32, horizontal: bool) -> Vec<usize> {
        let Some(mut node) = self.element_node_at(x, y) else { return Vec::new(); };
        let mut panels = Vec::new();
        for _ in 0..MAX_DEPTH {
            if node >= doc.nodes.len() { break; }
            if doc.nodes[node].namespace == crate::html::Namespace::Html
                && Some(node) != self.root_hit_node
                && crate::forms::kind(doc, node).is_none()
                && !matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. }
                    if matches!(tag.as_str(), "img" | "video" | "audio" | "canvas"
                        | "iframe" | "object" | "embed" | "option" | "optgroup"))
                && !self.visual_unavailable.get(node).copied().unwrap_or(false)
                && self.computed_properties.read_overflow(node).ok().flatten()
                    .is_some_and(|overflow| (if horizontal { overflow.x } else { overflow.y }).scrollable())
            {
                let measured = self.client_boxes.get(node).copied().flatten()
                    .zip((if horizontal { &self.scroll_widths } else { &self.scroll_heights })
                        .get(node).copied().flatten());
                if let Some((client, extent)) = measured {
                    if extent > (if horizontal { client.width } else { client.height })
                        && client.width > 0 && client.height > 0 {
                        let visual = self.visual_border_rects.get(node).copied().flatten();
                        let raw = self.border_rects.get(node).copied().flatten();
                        let rect = visual.map(|rect| (rect.x, rect.y, rect.fixed))
                            .or_else(|| raw.map(|rect| (f64::from(rect.x), f64::from(rect.y), rect.fixed)));
                        if let Some((left, top, false)) = rect {
                            let px = f64::from(x);
                            let py = f64::from(y);
                            let left = left + f64::from(client.left);
                            let top = top + f64::from(client.top);
                            if px >= left && px < left + f64::from(client.width)
                                && py >= top && py < top + f64::from(client.height) {
                                panels.push(node);
                            }
                        }
                    }
                }
            }
            let Some(parent) = self.scroll_parents.get(node).copied().flatten() else { break; };
            node = parent;
        }
        panels
    }

    /// Reveal a focused control through measured vertical overflow ancestors.
    /// Return changed offsets so the App can keep script CSSOM state in sync.
    pub(crate) fn reveal_control_in_nested_scrollports(
        &mut self, doc: &Document, node: usize,
    ) -> Vec<(usize, i32, bool)> {
        if node >= doc.nodes.len() || self.control_is_fixed(node) {
            return Vec::new();
        }
        let mut changed = Vec::new();
        let mut ancestor = self.scroll_parents.get(node).copied().flatten();
        for _ in 0..MAX_DEPTH {
            let Some(panel) = ancestor else { break; };
            if panel >= doc.nodes.len() { break; }
            ancestor = self.scroll_parents.get(panel).copied().flatten();
            if Some(panel) == self.root_hit_node { break; }
            let Some(overflow) = self.computed_properties.read_overflow(panel).ok().flatten()
                else { continue; };
            let Some(client) = self.client_boxes.get(panel).copied().flatten()
                else { continue; };
            if client.width <= 0 || client.height <= 0 { continue; }
            let panel_rect = self.visual_border_rects.get(panel).copied().flatten()
                .or_else(|| self.border_rects.get(panel).copied().flatten().map(|rect|
                    VisualBorderRect {
                        x: f64::from(rect.x), y: f64::from(rect.y),
                        width: f64::from(rect.width), height: f64::from(rect.height),
                        fixed: rect.fixed,
                    }));
            let Some(panel_rect) = panel_rect else { continue; };
            if panel_rect.fixed { continue; }

            for horizontal in [true, false] {
                let scrollable = (if horizontal { overflow.x } else { overflow.y }).scrollable();
                if !scrollable { continue; }
                let extent = (if horizontal { &self.scroll_widths } else { &self.scroll_heights })
                    .get(panel).copied().flatten();
                let size = if horizontal { client.width } else { client.height };
                if !extent.is_some_and(|extent| extent > size) { continue; }
                let Some(control) = self.controls.iter().find(|control| control.node == node)
                    else { break; };
                let (start, end, low, high) = if horizontal {
                    let left = panel_rect.x + f64::from(client.left);
                    (f64::from(control.x), f64::from(control.x + control.width),
                        left, left + f64::from(client.width))
                } else {
                    let top = panel_rect.y + f64::from(client.top);
                    (f64::from(control.y), f64::from(control.y + control.height),
                        top, top + f64::from(client.height))
                };
                let delta = if start < low { start - low }
                    else if end > high { end - high }
                    else { 0.0 };
                if delta == 0.0 { continue; }
                let previous = (if horizontal { &self.nested_scrolls_x } else { &self.nested_scrolls })
                    .get(&panel).copied().unwrap_or(0);
                let next = previous.saturating_add(delta.round() as i32);
                let moved = if horizontal {
                    self.set_nested_scroll_x(doc, panel, next)
                } else {
                    self.set_nested_scroll(doc, panel, next)
                }.unwrap_or(false);
                if moved {
                    let offset = (if horizontal { &self.nested_scrolls_x } else { &self.nested_scrolls })
                        .get(&panel).copied().unwrap_or(0);
                    changed.push((panel, offset, horizontal));
                }
            }
        }
        changed
    }

    /// Resolve one clipping box at its current visual position. A scroll
    /// update shares this result across descendants with the same parent.
    fn moved_clip_boundary(&self, node: usize) -> Option<ClipRect> {
        let measured = self.client_boxes.get(node).copied().flatten()
            .zip(self.visual_border_rects.get(node).copied().flatten());
        let (client, rect) = measured?;
        let overflow = self.computed_properties.read_overflow(node).ok().flatten()?;
        let bounds = ClipRect::new(
            (rect.x.round() as i32).saturating_add(client.left),
            (rect.y.round() as i32).saturating_add(client.top),
            client.width, client.height,
        );
        overflow_clip(bounds, overflow)
    }

    pub(crate) fn set_nested_scroll(
        &mut self, doc: &Document, node: usize, offset: i32,
    ) -> Result<bool, String> {
        self.set_nested_scroll_axis(doc, node, offset, false)
    }

    pub(crate) fn set_nested_scroll_x(
        &mut self, doc: &Document, node: usize, offset: i32,
    ) -> Result<bool, String> {
        self.set_nested_scroll_axis(doc, node, offset, true)
    }

    fn set_nested_scroll_axis(
        &mut self, doc: &Document, node: usize, offset: i32, horizontal: bool,
    ) -> Result<bool, String> {
        if node >= doc.nodes.len() || self.border_rects.len() != doc.nodes.len() {
            return Err("Nested scroll target no longer belongs to this layout.".into());
        }
        let Some(overflow) = self.computed_properties.read_overflow(node)
            .map_err(|_| "Nested scroll requires complete overflow style.")? else {
            return Ok(false);
        };
        if !(if horizontal { overflow.x } else { overflow.y }).scrollable() { return Ok(false); }
        let client = self.client_boxes.get(node).copied().flatten()
            .ok_or("Nested scroll requires a measured client box.")?;
        let extent = (if horizontal { &self.scroll_widths } else { &self.scroll_heights })
            .get(node).copied().flatten()
            .ok_or("Nested scroll requires measured forward-origin geometry.")?;
        let size = if horizontal { client.width } else { client.height };
        let offset = offset.clamp(0, extent.saturating_sub(size).max(0));
        let previous = (if horizontal { &self.nested_scrolls_x } else { &self.nested_scrolls })
            .get(&node).copied().unwrap_or(0);
        let delta = previous.saturating_sub(offset);
        if delta == 0 { return Ok(false); }
        let mut descendants = vec![false; doc.nodes.len()];
        let mut stack = doc.nodes[node].children.clone();
        while let Some(child) = stack.pop() {
            if child >= descendants.len() || descendants[child] { continue; }
            if let Some(parent) = self.scroll_parents.get(child).copied().flatten() {
                if parent != node && !descendants[parent] { continue; }
            }
            descendants[child] = true;
            stack.extend_from_slice(&doc.nodes[child].children);
        }
        for (index, run) in self.runs.iter_mut().enumerate() {
            if !self.fixed_runs[index] && descendants.get(run.node).copied().unwrap_or(false) {
                if horizontal { run.x = run.x.saturating_add(delta); } else { run.y = run.y.saturating_add(delta); }
            }
        }
        for (index, control) in self.controls.iter_mut().enumerate() {
            if !self.fixed_controls[index] && descendants.get(control.node).copied().unwrap_or(false) {
                if horizontal { control.x = control.x.saturating_add(delta); } else { control.y = control.y.saturating_add(delta); }
            }
        }
        for (index, item) in self.items.iter_mut().enumerate() {
            if self.fixed_items[index] { continue; }
            let owner = match item {
                PaintItem::Rect { node, .. } | PaintItem::RoundedRect { node, .. }
                | PaintItem::Background { node, .. } | PaintItem::Image { node, .. }
                | PaintItem::HitBox { node, .. } => *node,
                PaintItem::Text(_) | PaintItem::Control(_) => continue,
            };
            if !descendants.get(owner).copied().unwrap_or(false) { continue; }
            match item {
                PaintItem::Rect { x, y, .. } | PaintItem::RoundedRect { x, y, .. }
                | PaintItem::Background { x, y, .. } | PaintItem::Image { x, y, .. }
                | PaintItem::HitBox { x, y, .. } => {
                    if horizontal { *x = x.saturating_add(delta); }
                    else { *y = y.saturating_add(delta); }
                },
                PaintItem::Text(_) | PaintItem::Control(_) => {}
            }
        }
        if !horizontal {
            for (index, (_, y)) in self.anchors.iter_mut().enumerate() {
                if !self.fixed_anchors[index]
                    && descendants.get(self.anchor_nodes[index]).copied().unwrap_or(false) {
                    *y = y.saturating_add(delta);
                }
            }
        }
        if self.visual_border_rects.is_empty() {
            self.visual_border_rects = self.border_rects.iter().map(|raw| raw.map(|rect|
                VisualBorderRect {
                    x: f64::from(rect.x), y: f64::from(rect.y),
                    width: f64::from(rect.width), height: f64::from(rect.height),
                    fixed: rect.fixed,
                }
            )).collect();
            self.visual_unavailable = self.border_rects.iter().enumerate()
                .map(|(index, raw)| raw.is_none() && self.offset_unavailable[index]).collect();
        }
        for (index, rect) in self.visual_border_rects.iter_mut().enumerate() {
            if descendants[index] {
                if let Some(rect) = rect.as_mut() {
                    if !rect.fixed { if horizontal { rect.x += f64::from(delta); } else { rect.y += f64::from(delta); } }
                }
            }
        }
        // Most panels have no moving descendant clip. Keep that common path
        // linear and refresh clips only when a nested clipping box moved.
        let moving_clip = descendants.iter().enumerate().any(|(index, &child)|
            child && self.client_boxes.get(index).copied().flatten().is_some()
                && self.computed_properties.read_overflow(index).ok().flatten()
                    .is_some_and(|overflow| overflow.clips_x() || overflow.clips_y()));
        if moving_clip {
            let mut clips: Vec<Option<ClipRect>> = vec![None; doc.nodes.len()];
            let mut ready = vec![false; doc.nodes.len()];
            let mut boundaries: Vec<Option<Option<ClipRect>>> = vec![None; doc.nodes.len()];
            let mut chain = Vec::new();
            for (index, &child) in descendants.iter().enumerate() {
                if !child || ready[index] { continue; }
                let mut current = index;
                for _ in 0..MAX_DEPTH {
                    if current >= doc.nodes.len() || ready[current] { break; }
                    chain.push(current);
                    let Some(parent) = self.clip_parents.get(current).copied().flatten() else { break; };
                    if parent == current { break; }
                    current = parent;
                }
                while let Some(node) = chain.pop() {
                    let clip = self.clip_parents.get(node).copied().flatten()
                        .filter(|&parent| parent < doc.nodes.len())
                        .map(|parent| {
                            let inherited = clips[parent];
                            let boundary = if let Some(cached) = boundaries[parent] {
                                cached
                            } else {
                                let measured = self.moved_clip_boundary(parent);
                                boundaries[parent] = Some(measured);
                                measured
                            };
                            match (inherited, boundary) {
                                (Some(outer), Some(inner)) => Some(outer.intersect(inner)),
                                (Some(outer), None) => Some(outer),
                                (None, Some(inner)) => Some(inner),
                                (None, None) => None,
                            }
                        }).flatten();
                    clips[node] = clip;
                    ready[node] = true;
                }
            }
            for (index, item) in self.items.iter().enumerate() {
                if self.fixed_items[index] { continue; }
                let owner = match item {
                    PaintItem::Rect { node, .. } | PaintItem::RoundedRect { node, .. }
                    | PaintItem::Background { node, .. } | PaintItem::Image { node, .. }
                    | PaintItem::HitBox { node, .. } => *node,
                    PaintItem::Text(run) => self.runs[*run].node,
                    PaintItem::Control(control) => self.controls[*control].node,
                };
                if descendants.get(owner).copied().unwrap_or(false) {
                    self.item_clips[index] = clips[owner];
                }
            }
            for (index, run) in self.runs.iter().enumerate() {
                if !self.fixed_runs[index] && descendants.get(run.node).copied().unwrap_or(false) {
                    self.run_clips[index] = clips[run.node];
                }
            }
            for (index, hit) in self.raw_hits.iter().enumerate() {
                if !self.fixed_hits[index] && descendants.get(hit.node).copied().unwrap_or(false) {
                    self.hit_clips[index] = clips[hit.node];
                }
            }
        }
        if self.raw_hits.len() != self.hits.len() || self.hit_clips.len() != self.hits.len() {
            return Err(format!("Nested scrolling requires retained unclipped hit geometry (raw {}, hits {}, clips {}).", self.raw_hits.len(), self.hits.len(), self.hit_clips.len()));
        }
        self.hits.clear();
        for (index, source) in self.raw_hits.iter_mut().enumerate() {
            if !self.fixed_hits[index] && descendants.get(source.node).copied().unwrap_or(false) {
                if horizontal { source.x = source.x.saturating_add(delta); } else { source.y = source.y.saturating_add(delta); }
            }
            let mut hit = source.clone();
            if let Some(clip) = self.hit_clips[index] {
                let area = ClipRect::new(hit.x, hit.y, hit.width, hit.height).intersect(clip);
                hit.x = area.left; hit.y = area.top;
                hit.width = area.right - area.left;
                hit.height = area.bottom - area.top;
            }
            self.hits.push(hit);
        }
        self.hit_chunks = self.hits.chunks(HIT_CHUNK_SIZE)
            .zip(self.fixed_hits.chunks(HIT_CHUNK_SIZE))
            .map(|(hits, fixed)| HitChunk {
                left: hits.iter().map(|hit| hit.x).min().unwrap_or(0),
                top: hits.iter().map(|hit| hit.y).min().unwrap_or(0),
                right: hits.iter().map(|hit| hit.x.saturating_add(hit.width)).max().unwrap_or(0),
                bottom: hits.iter().map(|hit| hit.y.saturating_add(hit.height)).max().unwrap_or(0),
                has_fixed: fixed.iter().any(|&value| value),
            }).collect();
        self.build_paint_chunks();
        let offsets = if horizontal { &mut self.nested_scrolls_x } else { &mut self.nested_scrolls };
        if offset == 0 { offsets.remove(&node); }
        else { offsets.insert(node, offset); }
        Ok(true)
    }

    pub fn run_is_fixed(&self, run_index: usize) -> bool {
        self.fixed_runs.get(run_index).copied().unwrap_or(false)
    }

    pub fn control_is_fixed(&self, node_id: usize) -> bool {
        self.controls
            .iter()
            .zip(&self.fixed_controls)
            .any(|(control, fixed)| control.node == node_id && *fixed)
    }

    #[cfg(test)]
    pub fn anchor_is_fixed(&self, id: &str) -> bool {
        self.anchors
            .iter()
            .zip(&self.fixed_anchors)
            .find(|((name, _), _)| name == id)
            .is_some_and(|(_, fixed)| *fixed)
    }

    pub fn paint_is_positioned(&self, item_index: usize) -> bool {
        self.positioned_items.get(item_index).copied().unwrap_or(0) != 0
    }

    pub fn paint_clip(&self, item_index: usize) -> Option<ClipRect> {
        self.item_clips.get(item_index).copied().flatten()
    }

    /// Native video controls occupy their image item, including its paint order.
    /// A later painted/hit box at this point prevents activation through it.
    pub(crate) fn image_topmost_at(&self,node:usize,x:i32,y:i32)->bool {self.element_node_at(x,y)==Some(node)}

    pub fn run_clip(&self, run_index: usize) -> Option<ClipRect> {
        self.run_clips.get(run_index).copied().flatten()
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn control_at(&self, x: i32, y: i32) -> Option<usize> {
        self.hit_at(x, y).and_then(|hit| hit.control)
    }
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn link_at(&self, x: i32, y: i32) -> Option<&str> {
        self.hit_at(x, y).and_then(|hit| hit.link)
            .and_then(|index| self.targets.get(index)).map(String::as_str)
    }
}

#[derive(Clone, Copy)]
enum AtomKind {
    Text(usize),
    /// The text items of a formula directly precede its picture.
    Image { item: usize, node: usize, words: usize },
    Control(usize),
    InlineBlock(Span),
}

struct Atom {
    hanging_barrier_after: bool,
    kind: AtomKind,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    ascent: i32,
    line: usize,
    link: Option<usize>,
    control: Option<usize>,
    /// Internal lines in an atomic inline box do not become fragments of an
    /// enclosing inline decoration. Its single outer atom belongs to its parent.
    context: Option<usize>,
}

// Bound trial shaping independently of guarded emission, and observe the same
// cancellation authority while a long word is being considered for a wrap.
fn preserved_word_preview(
    word: &str, font: Option<&FontSpec>, advance: i32, mut pen: crate::text::Pen,
    mut width: i32, prefix_characters: usize, mut active: impl FnMut() -> bool,
) -> Option<i32> {
    let limit = crate::text::MAX_SHAPED_CHARACTERS.saturating_sub(prefix_characters);
    for (index, character) in word.chars().take(limit).enumerate() {
        if index % 1_024 == 0 && !active() { return None; }
        width = font.map_or(width.saturating_add(advance), |font| font.advance_pen_spaced(&mut pen, character, 0));
    }
    active().then_some(width)
}

// Bounded horizontal segments: ASCII AL/NU plus U+0022/U+0027 QU glue.
// Keep this shared by placement, inline previews and intrinsic summaries.
// This is not a general Unicode line-break classifier.
fn ascii_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'"' | b'\'' | b'#' | b'&' | b'*' | b'<' | b'=' | b'>' | b'@' | b'^' | b'_' | b'`' | b'~')
}

// Join admitted Latin-1 AL scalars, default-resolved AI scalars and NBSP.
// Straight and admitted curly QU glyphs retain default continuity beside
// supported non-East-Asian text. Context and language tailoring remain partial.
// This is not a general Unicode classifier or language-specific tailoring.
fn collapsed_word_character(character: char) -> bool {
    (character.is_ascii() && ascii_word_byte(character as u8))
        || matches!(character, '\u{a0}' | '\u{a6}'..='\u{aa}' | '\u{ac}' | '\u{ae}'..='\u{af}' | '\u{b2}'..='\u{b3}' | '\u{b5}'..='\u{b6}' | '\u{b8}'..='\u{ba}' | '\u{bc}'..='\u{be}' | '\u{c0}'..='\u{ff}' | '\u{2018}'..='\u{2019}' | '\u{201c}'..='\u{201d}')
}

// Preserve the ASCII producer and admit only the bounded non-ASCII subset.
fn preserved_word_text(text: &str) -> bool {
    text.chars().all(|character| character.is_ascii() || collapsed_word_character(character))
}

// Keep the existing byte ceiling without cutting a UTF8 scalar. Preview and
// placement use identical storage boundaries and native-pen restarts.
fn word_storage_chunks(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() { return None; }
        let mut end = text.len().min(4_096);
        while !text.is_char_boundary(end) { end -= 1; }
        let (chunk, rest) = text.split_at(end);
        text = rest;
        Some(chunk)
    })
}

fn letter_average(before: Option<i32>, after: Option<i32>) -> i32 {
    match (before, after) { (Some(a), Some(b)) => ((f64::from(a) + f64::from(b)) / 2.0).round() as i32, _ => 0 }
}

#[allow(clippy::too_many_arguments)]
fn preserved_letter_preview(
    word: &str, font: Option<&FontSpec>, advance: i32, mut pen: crate::text::Pen,
    mut width: i32, prefix_characters: usize, mut previous: bool, letter: i32,
    mut active: impl FnMut() -> bool,
) -> Option<i32> {
    let limit = crate::text::MAX_SHAPED_CHARACTERS.saturating_sub(prefix_characters);
    for (index, character) in word.chars().take(limit).enumerate() {
        if index % 1_024 == 0 && !active() { return None; }
        let unit = crate::text::letter_unit(character);
        width = font.map_or_else(|| width.saturating_add(advance).saturating_add(if previous && unit { letter } else { 0 }).clamp(-MAX_HEIGHT, MAX_HEIGHT),
            |font| font.advance_pen_letter_spaced(&mut pen, character, 0, letter));
        previous = unit;
    }
    active().then_some(width)
}

// Preview admitted preserved words with the same UTF8 storage runs, native
// pen restarts and retained separator metrics as guarded placement.
#[allow(clippy::too_many_arguments)]
fn preserved_spacing_preview(
    word: &str, font: Option<&FontSpec>, advance: i32, mut pen: crate::text::Pen,
    mut width: i32, prefix_bytes: usize, mut previous: bool, spacing: i32, letter: i32,
    mut active: impl FnMut() -> bool,
) -> Option<i32> {
    let limit = crate::text::MAX_SHAPED_CHARACTERS.saturating_sub(prefix_bytes);
    let mut bytes = prefix_bytes;
    let mut completed = 0i32;
    for (index, character) in word.chars().take(limit).enumerate() {
        if index % 1_024 == 0 && !active() { return None; }
        let unit = crate::text::letter_unit(character);
        if bytes + character.len_utf8() > 4_096 {
            completed = completed.saturating_add(width)
                .saturating_add(if previous && unit { letter } else { 0 });
            width = 0;
            pen = crate::text::Pen::default();
            bytes = 0;
            previous = false;
        }
        width = font.map_or_else(
            || width.saturating_add(advance)
                .saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 })
                .saturating_add(if previous && unit { letter } else { 0 }),
            |font| font.advance_pen_letter_spaced(&mut pen, character, spacing, letter),
        );
        bytes += character.len_utf8();
        previous = unit;
    }
    active().then_some(completed.saturating_add(width))
}

struct Flow {
    // Indentation is owned by this block flow, not descendant inline styles.
    indent: i32,
    indent_hanging: bool,
    indent_each_line: bool,
    indent_first: bool,
    // Content-box height for percentage children. A natural height measured
    // after laying out the children cannot serve as their percentage basis.
    definite_height: Option<i32>,
    // Line completion belongs to this formatting flow, independently of inner atom serials.
    completed_lines: usize,
    first_empty_line: Option<(usize, i32)>, // Completed line identity and baseline.
    last_empty_line: Option<(usize, i32)>,
    // Optional metrics preserve negative descent at zero line-height.
    inline_strut: Option<(i32, i32)>,
    left: i32,
    right: i32,
    x: i32,
    y: i32,
    line_height: i32,
    minimum_line_height: i32,
    minimum_ascent: i32,
    minimum_descent: i32,
    ascent: i32,
    descent: i32,
    atoms: Vec<usize>,
    space_pending: bool,
    pending_space_width: i32,
    pending_space_letter: i32,
    letter_after_space: Option<i32>,
    // Meaningful predecessor of trailing empty-inline geometry markers.
    empty_inline_predecessor: Option<usize>,
    preserved_break_after: bool,
    align: Align,
    white_space: WhiteSpace,
}

impl Flow {
    fn line_start(&self)->i32 {
        if self.indent==0{return self.left;}
        let indent=if self.indent_first ^ self.indent_hanging{self.indent}else{0};
        self.left.saturating_add(indent).clamp(-MAX_HEIGHT,MAX_HEIGHT)
    }
    fn with_indent(mut self,indent:i32,hanging:bool,each_line:bool)->Self {
        self.indent=indent;self.indent_hanging=hanging;self.indent_each_line=each_line;self.x=self.line_start();self
    }
    fn new(left: i32, right: i32, y: i32, align: Align, white_space: WhiteSpace, minimum_metrics: (i32, i32)) -> Self {
        let (minimum_ascent, minimum_descent) = minimum_metrics;
        let minimum_line_height = minimum_ascent.saturating_add(minimum_descent);
        Self {
            definite_height: None,
            indent: 0,
            indent_hanging: false,
            indent_each_line: false,
            indent_first: true,
            completed_lines: 0,
            first_empty_line: None,
            last_empty_line: None,
            inline_strut: None,
            left,
            right: right.max(left + 1),
            x: left,
            y,
            line_height: minimum_line_height,
            minimum_line_height,
            minimum_ascent,
            minimum_descent,
            ascent: minimum_ascent,
            descent: minimum_descent,
            atoms: Vec::new(),
            space_pending: false,
            pending_space_width: 0,
            pending_space_letter: 0,
            letter_after_space: None,
            empty_inline_predecessor: None,
            preserved_break_after: false,
            align,
            white_space,
        }
    }
}

struct Decoration {
    node: usize,
    before: usize,
    depth: usize,
    start: usize,
    end: usize,
    background: Option<u32>,
    border: [i32; 4],
    padding: [i32; 4],
    colors: [u32; 4],
    alpha: [u8; 4],
    // Only admitted single replaced-image decorations use a circular curve.
    // Ordinary fragmented inline decorations retain their existing path.
    radius: f32,
    items: Vec<PaintItem>,
    context: Option<usize>,
    link: Option<usize>,
    control: Option<usize>,
}

struct DecorationGroup {
    depth: usize,
    fixed: bool,
    layer: usize,
    clip: Option<ClipRect>,
    opacity: usize,
    items: Vec<PaintItem>,
}

struct TextInlineBox {
    node: usize,
    edges: [i32; 4],
}

struct Engine<'a> {
    interrupt: Option<&'a crate::javascript::ExecutionInterrupt>,
    fonts: &'a Book,
    doc: &'a Document,
    styles: Vec<std::rc::Rc<Style>>,
    item_order: item_order::ItemOrder,
    closed_details: HashMap<usize, Option<usize>>,
    canvas_background:Option<usize>,
    image_sizes: &'a HashMap<usize, (usize, usize)>,
    zoom: f32,
    layout: ViewportLayout,
    flow: Flow,
    atoms: Vec<Atom>,
    decorations: Vec<Decoration>,
    lists: Vec<i32>,
    line_number: usize,
    line_completions: usize, // Includes real empty lines across nested flows.
    visits: usize,
    pending_separator: &'static str,
    labels: HashMap<usize, usize>,
    active_label: Option<usize>,
    intrinsics: Vec<Option<Intrinsic>>,
    intrinsic_inline: HashMap<usize, IntrinsicInline>,
    canvas_sizes: HashMap<usize, (crate::html_canvas::NaturalDimension, crate::html_canvas::NaturalDimension)>,
    formulas: std::cell::RefCell<HashMap<usize, std::sync::Arc<crate::mathml::Picture>>>,
    measure_visits: usize,
    boxes: Vec<Option<BoxRecord>>,
    // Inline formatting establishes a box even when fragment dimensions are unavailable.
    inline_boxes: Vec<bool>,
    text_inline_boxes: Vec<TextInlineBox>,
    // Only the immediately completed unforced node may prove a subtree.
    // The boolean distinguishes strut-only output from ordinary glyphs.
    last_inline_unforced: Option<(usize, bool)>,
    used_margins:HashMap<usize,[i32;4]>,
    placed_boxes: Vec<usize>,
    flex_work: usize,
    flex_relayout: usize,
    // Set while positioning when an item was laid out at a superseded width.
    flex_stale: bool,
    // Nothing will repeat the items being positioned, so columns may not need
    // item widths other than those already laid out.
    columns_final: bool,
    // The flex item being laid out whose height its container assigns.
    assigned_item: Option<usize>,
    grid_budget: grid::GridBudget,
    viewport: ContainingBlock,
    parents: Vec<Option<usize>>,
    next_siblings: Vec<usize>,
    spans: Vec<Option<Span>>,
    pending: Vec<Pending>,
    positioning: Option<usize>,
    relatives: Vec<usize>,
    relative_cursor: usize,
    current_node: usize,
    run_nodes: Vec<usize>,
    decoration_cursor: usize,
    decoration_items: usize,
    inline_context: Option<usize>,
    translated_ranks: Vec<usize>,
    translated_owners: Option<(Vec<usize>, Vec<usize>)>,
    opacity_nodes: Vec<usize>,
    opacity_items: Vec<usize>,
    opacity_contexts: Vec<opacity::Context>,
}

/// Scripts and renderer use the document's full media viewport. Standalone
/// layouts know the dimensions, but have no primary-input device policy.
pub(crate) fn viewport_style_environment(
    doc: &Document, width: i32, height: i32, zoom: f32,
) -> css::MediaEnvironment {
    doc.media_environment.unwrap_or_else(|| {
        let mut environment = css::MediaEnvironment::desktop_viewport(width, height, zoom);
        environment.hover = css::Hover::Unknown;
        environment
    })
}

#[cfg(test)]
pub fn layout(doc: &Document, width: i32) -> Layout {
    build(doc, width, 1.0, &HashMap::new(), &HashMap::new())
}

#[cfg(test)]
pub fn build(
    doc: &Document,
    width: i32,
    zoom: f32,
    external_styles: &HashMap<usize, String>,
    image_sizes: &HashMap<usize, (usize, usize)>,
) -> Layout {
    build_viewport(doc, width, 760, zoom, external_styles, image_sizes)
}

pub fn build_viewport(
    doc: &Document,
    width: i32,
    height: i32,
    zoom: f32,
    external_styles: &HashMap<usize, String>,
    image_sizes: &HashMap<usize, (usize, usize)>,
) -> Layout {
    build_viewport_with_state(doc, width, height, zoom, external_styles, image_sizes, None)
}

/// Form values are live state; they must not be confused with initial HTML
/// checked/selected attributes when matching dynamic CSS selectors.
pub fn build_viewport_with_state(
    doc: &Document,
    width: i32,
    height: i32,
    zoom: f32,
    external_styles: &HashMap<usize, String>,
    image_sizes: &HashMap<usize, (usize, usize)>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
) -> Layout {
    build_viewport_with_fonts(
        doc,
        width,
        height,
        zoom,
        external_styles,
        image_sizes,
        checked,
        &Book::empty(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_viewport_with_fonts(
    doc: &Document,
    width: i32,
    height: i32,
    zoom: f32,
    external_styles: &HashMap<usize, String>,
    image_sizes: &HashMap<usize, (usize, usize)>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
    fonts: &Book,
) -> Layout {
    build_viewport_with_fonts_inner(doc, width, height, zoom, external_styles, image_sizes, checked, fonts, None, None)
        .expect("Default rendering has no caller-budget refusal.")
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_viewport_with_fonts_budgeted(
    doc: &Document, width: i32, height: i32, zoom: f32,
    external_styles: &HashMap<usize, String>, image_sizes: &HashMap<usize, (usize, usize)>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>, fonts: &Book, budget: &mut css::CssBudget<'_>,
) -> Result<Layout, String> {
    build_viewport_with_fonts_inner(doc, width, height, zoom, external_styles, image_sizes, checked, fonts, Some(budget), None)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_viewport_with_fonts_cached(
    doc:&Document,width:i32,height:i32,zoom:f32,external_styles:&HashMap<usize,String>,
    image_sizes:&HashMap<usize,(usize,usize)>,checked:Option<&dyn Fn(usize)->Option<bool>>,
    fonts:&Book,cache:Option<&css::StylesheetCache>,
) -> Layout {
    build_viewport_with_fonts_inner(doc,width,height,zoom,external_styles,image_sizes,checked,fonts,None,cache)
        .expect("Default rendering has no caller-budget refusal.")
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_viewport_with_fonts_budgeted_cached(
    doc:&Document,width:i32,height:i32,zoom:f32,external_styles:&HashMap<usize,String>,
    image_sizes:&HashMap<usize,(usize,usize)>,checked:Option<&dyn Fn(usize)->Option<bool>>,
    fonts:&Book,budget:&mut css::CssBudget<'_>,cache:Option<&css::StylesheetCache>,
) -> Result<Layout,String> {
    build_viewport_with_fonts_inner(doc,width,height,zoom,external_styles,image_sizes,checked,fonts,Some(budget),cache)
}

#[allow(clippy::too_many_arguments)]
fn build_viewport_with_fonts_inner(
    doc: &Document, width: i32, height: i32, zoom: f32,
    external_styles: &HashMap<usize, String>, image_sizes: &HashMap<usize, (usize, usize)>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>, fonts: &Book, budget: Option<&mut css::CssBudget<'_>>,
    stylesheet_cache: Option<&css::StylesheetCache>,
) -> Result<Layout, String> {
    let prepared = prepare_viewport_cascade(
        doc, width, height, zoom, external_styles, checked, budget, stylesheet_cache,
    )?;
    build_cascaded_viewport(prepared, image_sizes, fonts)
}

/// The cascade owns the computed styles for this viewport. Keep its document
/// borrowed until formatting finishes so a different DOM cannot be paired
/// with node-indexed style, geometry or hit data. Script-forced layout keeps
/// charging its original counters and deadline through both stages.
pub(crate) struct CascadedViewport<'a, 'counters> {
    doc: &'a Document,
    width: i32,
    height: i32,
    zoom: f32,
    cascade: css::CascadeOutput,
    budget: Option<&'a mut css::CssBudget<'counters>>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_viewport_cascade<'a, 'counters>(
    doc: &'a Document, width: i32, height: i32, zoom: f32,
    external_styles: &HashMap<usize, String>, checked: Option<&dyn Fn(usize) -> Option<bool>>,
    mut budget: Option<&'a mut css::CssBudget<'counters>>, stylesheet_cache: Option<&css::StylesheetCache>,
) -> Result<CascadedViewport<'a, 'counters>, String> {
    let width = width.clamp(1, 16_384);
    let zoom = if zoom.is_finite() {
        zoom.clamp(0.25, 5.0)
    } else {
        1.0
    };
    let environment = viewport_style_environment(doc, width, height, zoom);
    let cascade = match budget.as_deref_mut() {
        Some(meter) if stylesheet_cache.is_some() => css::compute_with_environment_and_properties_transform_budgeted_cached(
            doc,external_styles,checked,Some(environment),meter,stylesheet_cache,
        )?,
        Some(meter) => css::compute_with_environment_and_properties_transform_budgeted(
            doc, external_styles, checked, Some(environment), meter,
        )?,
        None => css::compute_with_environment_and_properties_cached(
            doc, external_styles, checked, Some(environment), stylesheet_cache,
        ),
    };
    Ok(CascadedViewport { doc, width, height, zoom, cascade, budget })
}

pub(crate) fn build_cascaded_viewport(
    prepared: CascadedViewport<'_, '_>, image_sizes: &HashMap<usize, (usize, usize)>, fonts: &Book,
) -> Result<Layout, String> {
    // Script-forced geometry shares the page turn's cancellation through
    // formatting, including line wrapping after the cascade has finished.
    let signal = prepared.budget.as_deref().and_then(|meter| meter.interrupt()).cloned();
    format_viewport(prepared, image_sizes, fonts, signal.as_ref())
}

/// The loader uses the full presentation cascade, with its normal document limits.
/// Charging the interruptible meter here does not consume an author script job.
pub(crate) fn build_worker_viewport(
    doc: &Document, width: i32, height: i32, zoom: f32, styles: &HashMap<usize, String>,
    image_sizes: &HashMap<usize, (usize, usize)>, checked: &dyn Fn(usize) -> Option<bool>, fonts: &Book,
    interrupt: &crate::javascript::ExecutionInterrupt,
) -> Result<Layout, String> {
    build_worker_viewport_with_style(doc, width, height, zoom, styles, image_sizes, checked, fonts,
        interrupt, None, None, None).map(|(layout, _)| layout)
}

pub(crate) fn build_worker_viewport_with_style(
    doc: &Document, width: i32, height: i32, zoom: f32, styles: &HashMap<usize, String>,
    image_sizes: &HashMap<usize, (usize, usize)>, checked: &dyn Fn(usize) -> Option<bool>, fonts: &Book,
    interrupt: &crate::javascript::ExecutionInterrupt, inspected_node: Option<usize>,
    cache: Option<&css::StylesheetCache>, current_cascade: Option<css::CascadeOutput>,
) -> Result<(Layout, Option<css::Style>), String> {
    let width = width.clamp(1, 16_384);
    if interrupt.is_cancelled() { return Err("Document presentation cancelled.".into()); }
    let cascade = if let Some(current) = current_cascade {
        current
    } else {
        let environment = viewport_style_environment(doc, width, height, zoom);
        let mut work = usize::MAX;
        let mut copies = usize::MAX;
        let mut meter = css::CssBudget::new(&mut work, &mut copies).with_interrupt(Some(interrupt.clone()));
        css::compute_with_environment_and_properties_budgeted_cached(
            doc, styles, Some(checked), Some(environment), &mut meter, cache,
        )?
    };
    let inspected = inspected_node.and_then(|node| cascade.styles.get(node)).cloned();
    let prepared = CascadedViewport { doc, width, height, zoom, cascade, budget: None };
    format_viewport(prepared, image_sizes, fonts, Some(interrupt)).map(|layout| (layout, inspected))
}

#[cfg(test)]
pub(crate) static WORKER_FORMAT_OBSERVER: std::sync::Mutex<Option<fn(&str, &crate::javascript::ExecutionInterrupt)>> =
    std::sync::Mutex::new(None);

fn format_viewport(
    prepared: CascadedViewport<'_, '_>, image_sizes: &HashMap<usize, (usize, usize)>, fonts: &Book,
    interrupt: Option<&crate::javascript::ExecutionInterrupt>,
) -> Result<Layout, String> {
    let check = || {
        if interrupt.is_some_and(crate::javascript::ExecutionInterrupt::is_cancelled) {
            Err(String::from("Navigation canceled."))
        } else { Ok(()) }
    };
    check()?;
    let CascadedViewport { doc, width, height, zoom, cascade, mut budget } = prepared;
    let css::CascadeOutput { styles, computed_properties, stylesheet_cache,has_hover } = cascade;
    if let Some(meter) = budget.as_deref_mut() {
        if computed_properties.has_transform_geometry() {
            // This caller budget accounts for transform-bearing layout, not
            // ordinary rendering. Include its shared style backing here.
            meter.work(styles.len())?;
            meter.copies(styles.len().saturating_mul(std::mem::size_of::<Style>() + 3 * std::mem::size_of::<usize>()))?;
            // Additional containing-block/fixed-family walks and the fixed
            // ancestor context retained only for transform-bearing cascades.
            meter.work(doc.nodes.len().saturating_mul(4 * MAX_DEPTH))?;
            meter.copies(doc.nodes.len().saturating_mul(std::mem::size_of::<OffsetParent>()))?;
        }
    }
    let root_hit_node=doc.nodes.first().and_then(|root|root.children.iter().copied().find(|&node|doc.nodes.get(node).is_some_and(|n|n.namespace==crate::html::Namespace::Html&&matches!(&n.kind,NodeKind::Element{tag,..}if tag=="html"))&&styles.get(node).is_some_and(|s|s.display!=Display::None&&s.visible&&s.pointer_events)));
    let mut page = ViewportLayout {
        unpainted_backgrounds:Vec::new(),
        has_hover_styles:has_hover,root_hit_node,
        computed_properties,
        runs: Vec::new(),
        items: Vec::new(),
        opacity_groups: Vec::new(),
        opacity_unavailable: false,
        opacity_unsupported: false,
        opacity_draw_refused: std::cell::Cell::new(false),
        opacity_root_background_unsupported: false,
        anchors: Vec::new(),
        anchor_nodes: Vec::new(),
        controls: Vec::new(),
        button_icons: HashMap::new(),
        formulas: HashMap::new(),
        rendered_summaries: Vec::new(),
        targets: Vec::new(),
        target_nodes: Vec::new(),
        hits: Vec::new(),
        raw_hits: Vec::new(),
        hit_clips: Vec::new(),
        hit_chunks: Vec::new(),
        paint_chunks: Vec::new(),
        height: 0,
        client_boxes: vec![None; doc.nodes.len()],
        scroll_heights:vec![None;doc.nodes.len()],
        scroll_widths:vec![None;doc.nodes.len()],
        viewport_scroll_height:0,
        viewport_scroll_width:0,
        viewport_scroll_unavailable:false,
        incomplete_grid_nodes: Vec::new(),
        border_rects: vec![None; doc.nodes.len()],
        visual_border_rects: Vec::new(),
        visual_unavailable: Vec::new(),
        transform_translations: Vec::new(),
        offset_unavailable: vec![true; doc.nodes.len()],
        offset_parents: vec![OffsetParent::Unavailable; doc.nodes.len()],
        fixed_runs: Vec::new(),
        fixed_items: Vec::new(),
        fixed_controls: Vec::new(),
        fixed_anchors: Vec::new(),
        fixed_hits: Vec::new(),
        positioned_items: Vec::new(),
        item_clips: Vec::new(),
        run_clips: Vec::new(),
        fixed: FixedGeometry::default(),
        scroll: 0,
        root_scroll_x: 0,
        nested_scrolls: HashMap::new(),
        nested_scrolls_x: HashMap::new(),
        scroll_parents: Vec::new(),
        clip_parents: Vec::new(),
    };
    #[cfg(test)]
    if let Some(interrupt)=interrupt {
        let observe=*WORKER_FORMAT_OBSERVER.lock().unwrap();
        if let Some(observe)=observe {observe(&doc.title,interrupt);}
        check()?;
    }
    // The root background extends over the page viewport, including short pages.
    let root_background = ["html", "body"].iter().find_map(|wanted| {
        doc.nodes.iter().enumerate().find_map(|(index, node)| {
            if matches!(&node.kind, NodeKind::Element { tag, .. } if tag == wanted) {
                styles
                    .get(index)
                    .filter(|style| style.display != Display::None)
                    .and_then(|style| style.background.map(|color|(index,color)))
            } else {
                None
            }
        })
    });
    if let Some((_,color)) = root_background {
        page.items.push(PaintItem::Rect {
            node:0,
            x: 0,
            y: 0,
            width,
            height: MAX_HEIGHT,
            color,
            alpha: 255,
        });
    }
    let mut parents = vec![None; doc.nodes.len()];
    let mut next_siblings = Vec::new();
    if styles.iter().any(|style| matches!(style.white_space, WhiteSpace::Normal | WhiteSpace::PreLine | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces)) {
        if let Some(meter) = budget.as_deref_mut() {
            meter.work(doc.nodes.len().saturating_add(doc.nodes.iter().map(|n| n.children.len()).sum::<usize>()))?;
            meter.copies(doc.nodes.len().saturating_mul(std::mem::size_of::<usize>()))?;
        }
        next_siblings.try_reserve_exact(doc.nodes.len())
            .map_err(|_| "Inline word traversal storage allocation failed.")?;
        next_siblings.resize(doc.nodes.len(), usize::MAX);
    }
    let mut canvas_sizes = HashMap::new();
    let mut closed_details = HashMap::new();
    let mut disclosure_summaries = Vec::new();
    for (parent, node) in doc.nodes.iter().enumerate() {
        if doc.is_details(parent) {
            let summary = doc.first_details_summary_slot(parent, || {
                check()?;
                if let Some(meter) = budget.as_deref_mut() { meter.work(1)?; }
                Ok(())
            })?;
            if let Some(slot) = summary {
                if let Some(meter) = budget.as_deref_mut() { meter.copies(2 * std::mem::size_of::<usize>())?; }
                disclosure_summaries.try_reserve(1).map_err(|_| "Summary layout storage reservation failed.")?;
                disclosure_summaries.push(node.children[slot]);
            }
            if doc.attr(parent, "open").is_none() {
                if let Some(meter) = budget.as_deref_mut() {
                    meter.copies(3 * std::mem::size_of::<(usize, Option<usize>)>())?;
                }
                closed_details.try_reserve(1).map_err(|_| "Disclosure layout storage reservation failed.")?;
                closed_details.insert(parent, summary);
            }
        }
        if doc.scripting_enabled && crate::html_canvas::element(doc, parent) {
            let NodeKind::Element { attrs, .. } = &node.kind else { unreachable!() };
            if let Some(meter) = budget.as_deref_mut() {
                meter.work(attrs.len().saturating_mul(2))?;
            }
            let raw_width = doc.attr(parent, "width");
            let raw_height = doc.attr(parent, "height");
            if let Some(meter) = budget.as_deref_mut() {
                meter.work(raw_width.map_or(1, str::len).saturating_add(raw_height.map_or(1, str::len)))?;
                meter.copies(3 * std::mem::size_of::<(usize, (crate::html_canvas::NaturalDimension, crate::html_canvas::NaturalDimension))>())?;
                canvas_sizes.try_reserve(1).map_err(|_| "Canvas natural-dimension storage reservation failed.")?;
            }
            canvas_sizes.insert(parent, (
                crate::html_canvas::natural_dimension(raw_width, "width"),
                crate::html_canvas::natural_dimension(raw_height, "height"),
            ));
        }
        let mut previous = None;
        for &child in &node.children {
            if child < parents.len() && child != 0 && parents[child].is_none() {
                parents[child] = Some(parent);
                if !next_siblings.is_empty() {
                    if let Some(previous) = previous { next_siblings[previous] = child; }
                    previous = Some(child);
                }
            }
        }
    }
    // Recursive walks retain small shared handles rather than copying an entire
    // Style into every native stack frame. Used-style overrides remain distinct.
    let item_order = item_order::ItemOrder::prepare(doc, &styles, &parents, budget.as_deref_mut())?;
    let mut shared_styles = Vec::new();
    shared_styles.try_reserve_exact(styles.len()).map_err(|_| "Layout style storage allocation failed".to_owned())?;
    shared_styles.extend(styles.into_iter().map(std::rc::Rc::new));
    let mut engine = Engine {
        interrupt,
        fonts,
        doc,
        styles: shared_styles,
        item_order,
        closed_details,
        canvas_background:root_background.map(|(node,_)|node),
        image_sizes,
        zoom,
        layout: page,
        flow: Flow::new(0, width, 0, Align::Left, WhiteSpace::Normal, (0, 0)),
        atoms: Vec::new(),
        decorations: Vec::new(),
        lists: Vec::new(),
        line_number: 0,
        line_completions: 0,
        visits: 0,
        pending_separator: "",
        labels: forms::label_targets(doc),
        active_label: None,
        intrinsics: vec![None; doc.nodes.len()],
        intrinsic_inline: HashMap::new(),
        canvas_sizes,
        formulas: Default::default(),
        measure_visits: 0,
        boxes: (0..doc.nodes.len()).map(|_| None).collect(),
        inline_boxes: vec![false; doc.nodes.len()],
        text_inline_boxes: Vec::new(),
        last_inline_unforced: None,
        used_margins:HashMap::new(),
        placed_boxes: Vec::new(),
        flex_work: MAX_FLEX_WORK,
        flex_relayout: MAX_FLEX_RELAYOUT,
        columns_final: false,
        assigned_item: None,
        flex_stale: false,
        grid_budget: grid::GridBudget::new(budget.as_deref()),
        viewport: ContainingBlock {
            x: 0,
            y: 0,
            width,
            height: height.clamp(1, 16_384),
            definite_height: true,
        },
        parents,
        next_siblings,
        spans: vec![None; doc.nodes.len()],
        pending: Vec::new(),
        positioning: None,
        relatives: Vec::new(),
        relative_cursor: 0,
        current_node: 0,
        run_nodes: Vec::new(),
        decoration_cursor: 0,
        decoration_items: 0,
        inline_context: None,
        translated_ranks: Vec::new(),
        translated_owners: None,
        opacity_nodes: Vec::new(),
        opacity_items: Vec::new(),
        opacity_contexts: Vec::new(),
    };
    if !doc.nodes.is_empty() {
        engine.walk(0, None, 0);
    }
    check()?;
    engine.finish_line(false, 0);
    engine.cache_decorations();
    engine.apply_relative();
    engine.place_positioned();
    if let Some(meter) = budget.as_deref_mut() {
        engine.grid_budget.settle(meter)?;
    }
    let (fixed_boxes, positioned_groups) = engine.mark_fixed();
    engine.finish_client_boxes();
    engine.finish_offset_parents();
    engine.finish_border_rects(&fixed_boxes);
    engine.finish_scroll_heights(&fixed_boxes);
    check()?;
    if engine.grid_budget.incomplete {
        engine.withhold_incomplete_grid_geometry(budget.as_deref_mut())?;
    }
    let inline_rects = engine.measure_text_inline_rects(budget.as_deref_mut())?;
    engine.apply_translations(budget.as_deref_mut(), &fixed_boxes, &inline_rects)?;
    // Inline client geometry is a readback. Flow and overflow still use the
    // existing layout boxes, paint fragments and hit regions.
    for (node, rect) in inline_rects {
        engine.layout.border_rects[node].get_or_insert(rect);
    }
    disclosure_summaries.retain(|&node| {
        engine.styles[node].visible
            && engine.layout.border_rects[node].is_some_and(|rect| rect.width > 0 && rect.height > 0)
    });
    engine.layout.rendered_summaries = disclosure_summaries;
    engine.prepare_opacity(budget.as_deref_mut())?;
    check()?;
    let atom_clips = engine.clip_overflow();
    // Flex children may move up as well as down after their single paint pass.
    // Recompute the final extent instead of retaining intermediate coordinates.
    let painted_bottom = engine
        .atoms
        .iter()
        .enumerate()
        .filter(|(index, _)| !engine.layout.fixed_hits[*index])
        .filter_map(|(index, atom)| {
            clipped_bottom(ClipRect::new(atom.x, atom.y, atom.width, atom.height), atom_clips[index])
        })
        .chain(
            engine
                .boxes
                .iter()
                .enumerate()
                .filter(|(node, _)| !fixed_boxes[*node])
                .filter_map(|(node, b)| b.as_ref().map(|b| (node, b)))
                .filter_map(|(node, b)| {
                    let bounds = ClipRect::new(
                        b.x,
                        b.y,
                        b.width + b.padding[1] + b.padding[3] + b.border[1] + b.border[3],
                        b.height + b.padding[0] + b.padding[2] + b.border[0] + b.border[2],
                    );
                    clipped_bottom(bounds, engine.ancestor_clip(node))
                }),
        )
        .chain(
            engine
                .pending
                .iter()
                .filter(|pending| !pending.fixed)
                .filter_map(|pending| {
                    clipped_bottom(pending.placed_bounds?, engine.ancestor_clip(pending.node))
                }),
        )
        .chain(
            engine
                .decorations
                .iter()
                .filter(|decoration| !engine.decoration_layer(decoration.node).1)
                .flat_map(|decoration| {
                    decoration.items.iter().filter_map(|item| match item {
                        PaintItem::Rect { x, y, width, height, .. }
                        | PaintItem::RoundedRect { x, y, width, height, .. } => clipped_bottom(
                            ClipRect::new(*x, *y, *width, *height),
                            engine.ancestor_clip(decoration.node),
                        ),
                        _ => None,
                    })
                }),
        )
        .max()
        .unwrap_or(0);
    engine.layout.height = engine
        .flow
        .y
        .max(painted_bottom)
        .saturating_add(16)
        .clamp(16, MAX_HEIGHT);
    engine.finish_decorations();
    if !engine.order_explicit_stacking(budget.as_deref_mut())? {
        engine.order_positioned_paint(positioned_groups, budget.as_deref_mut())?;
    }
    engine.filter_visibility_paint(budget.as_deref_mut())?;
    engine.finish_opacity();
    if engine.retain_nested_hits() {
        if let Some(meter) = budget.as_deref_mut() {
            meter.copies(engine.layout.items.len().saturating_mul(
                std::mem::size_of::<HitRegion>() + std::mem::size_of::<Option<ClipRect>>()
            ))?;
            meter.copies(doc.nodes.len().saturating_mul(std::mem::size_of::<Option<usize>>()))?;
            meter.work(doc.nodes.len())?;
        }
    }
    engine.build_hits();
    engine.restore_source_order(budget.as_deref_mut())?;
    engine.finish_visibility_outputs(budget.as_deref_mut())?;
    engine.place_button_icons(budget.as_deref_mut())?;
    engine.layout.build_paint_chunks();
    check()?;
    let indices = |flags: &[bool]| {
        flags
            .iter()
            .enumerate()
            .filter_map(|(index, flag)| flag.then_some(index))
            .collect()
    };
    engine.layout.fixed = FixedGeometry {
        runs: indices(&engine.layout.fixed_runs),
        items: indices(&engine.layout.fixed_items),
        controls: indices(&engine.layout.fixed_controls),
        anchors: indices(&engine.layout.fixed_anchors),
        hits: indices(&engine.layout.fixed_hits),
    };
    if !engine.layout.raw_hits.is_empty() {
        engine.layout.clip_parents = (0..doc.nodes.len())
            .map(|node| engine.clip_parent(node)).collect();
        // A caption is a wrapper child, outside its grid scrollport. Retain
        // source parents during layout, then publish these formatting edges.
        for node in 0..doc.nodes.len() {
            if let Some(grid) = engine.caption_grid_parent(node) {
                engine.parents[node] = engine.parents[grid];
            }
        }
        engine.layout.scroll_parents = std::mem::take(&mut engine.parents);
    }
    Ok(Layout { viewport: engine.layout, stylesheet_cache })
}

impl<'a> Engine<'a> {
    fn layout_children(&self, node: usize) -> &'a [usize] {
        let children = &self.doc.nodes[node].children;
        if self.styles[node].skip_contents {
            &[]
        } else if let Some(summary) = self.closed_details.get(&node) {
            summary.map_or(&[], |slot| &children[slot..=slot])
        } else {
            children
        }
    }

    fn finish_border_rects(&mut self, fixed_boxes: &[bool]) {
        for (node, record) in self.boxes.iter().enumerate() {
            if let Some(record) = record {
                if !record.grid_complete() { continue; }
                self.layout.border_rects[node] = Some(BorderRect {
                    x: record.x, y: record.y,
                    width: record.width + record.padding[1] + record.padding[3] + record.border[1] + record.border[3],
                    height: record.height + record.padding[0] + record.padding[2] + record.border[0] + record.border[2],
                    fixed: fixed_boxes.get(node).copied().unwrap_or(false),
                });
            }
        }
        for (index, item) in self.layout.items.iter().enumerate() {
            if let PaintItem::Image { node, x, y, .. } = item {
                if let Some(client) = self.layout.client_boxes[*node] {
                    self.layout.border_rects[*node] = Some(BorderRect {
                        x: *x - client.padding[3] - client.left,
                        y: *y - client.padding[0] - client.top,
                        width: client.width + client.left + client.right,
                        height: client.height + client.top + client.bottom,
                        fixed: self.layout.fixed_items.get(index).copied().unwrap_or(false),
                    });
                }
            }
        }
        for (index, control) in self.layout.controls.iter().enumerate() {
            self.layout.border_rects[control.node] = Some(BorderRect {
                x: control.x, y: control.y, width: control.width, height: control.height,
                fixed: self.layout.fixed_controls.get(index).copied().unwrap_or(false),
            });
        }
    }

    fn measure_text_inline_rects(
        &self, mut budget: Option<&mut css::CssBudget<'_>>,
    ) -> Result<HashMap<usize, BorderRect>, String> {
        let count = self.text_inline_boxes.len();
        if let Some(meter) = budget.as_deref_mut() {
            meter.work(count)?;
            meter.copies(count.saturating_mul(
                std::mem::size_of::<TextInlineBox>() + std::mem::size_of::<(usize, BorderRect)>() * 2,
            ))?;
        }
        let mut rects = HashMap::new();
        rects.try_reserve(count).map_err(|_| "Could not reserve inline client rectangles.")?;
        for &TextInlineBox { node, edges: [top, right, bottom, left] } in &self.text_inline_boxes {
            if self.layout.incomplete_grid_nodes.get(node) == Some(&true) { continue; }
            let Some(span) = self.spans[node] else { continue; };
            let atoms = &self.atoms[span.start.atoms..span.end.atoms];
            let Some(first) = atoms.first() else { continue; };
            let last = atoms.last().unwrap();
            if let Some(meter) = budget.as_deref_mut() { meter.work(atoms.len())?; }
            // Inline decoration and hit testing use these same final line
            // positions. Horizontal edges belong to the first and last line.
            let mut bounds = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for atom in atoms {
                bounds.0 = bounds.0.min(atom.x - if atom.line == first.line { left } else { 0 });
                bounds.1 = bounds.1.min(atom.y - top);
                bounds.2 = bounds.2.max(atom.x + atom.width + if atom.line == last.line { right } else { 0 });
                bounds.3 = bounds.3.max(atom.y + atom.height + bottom);
            }
            rects.insert(node, BorderRect {
                x: bounds.0, y: bounds.1, width: bounds.2 - bounds.0, height: bounds.3 - bounds.1,
                fixed: self.layout.fixed_hits[span.start.atoms],
            });
        }
        Ok(rects)
    }

    fn finish_client_boxes(&mut self) {
        // Read the final sizes, after flex stretching and positioned layout.
        for (node, record) in self.boxes.iter().enumerate() {
            if let Some(record) = record {
                if !record.grid_complete() { continue; }
                self.layout.client_boxes[node] = Some(ClientBox {
                    width: record.width + record.padding[3] + record.padding[1],
                    height: record.height + record.padding[0] + record.padding[2],
                    left: record.border[3],
                    top: record.border[0],
                    right: record.border[1],
                    bottom: record.border[2],
                    padding: record.padding,
                });
            }
        }
        for item in &self.layout.items {
            if let PaintItem::Image {
                node,
                width,
                height,
                ..
            } = item
            {
                if let Some(client) = &mut self.layout.client_boxes[*node] {
                    // image() stored the resolved padding before line/flex sizing.
                    client.width += *width;
                    client.height += *height;
                }
            }
        }
        for control in &self.layout.controls {
            let border = control.image.as_ref().map_or([1; 4], |image| image.border);
            self.layout.client_boxes[control.node] = Some(ClientBox {
                width: (control.width - border[1] - border[3]).max(0),
                height: (control.height - border[0] - border[2]).max(0),
                left: border[3],
                top: border[0],
                right: border[1],
                bottom: border[2],
                padding: control.padding,
            });
        }
        // Confirm only genuine no-box cases. Unmeasured inline fragments or
        // truncated/unsupported layout retain an explicit unavailable result.
        for node in 0..self.doc.nodes.len() {
            if self.layout.client_boxes[node].is_some() { continue; }
            let mut current=Some(node);
            let mut child=None;
            for _ in 0..MAX_DEPTH {
                let Some(parent)=current else {break;};
                if self.styles[parent].display == Display::None
                    || forms::kind(self.doc, parent) == Some(Kind::Hidden)
                    || child.is_some() && (self.styles[parent].skip_contents
                        || self.closed_details.contains_key(&parent)
                            && self.layout_children(parent).first().copied() != child)
                {
                    self.layout.offset_unavailable[node] = false;
                    break;
                }
                child=Some(parent);
                current=self.parents[parent];
            }
        }
    }

    fn loaded_image_control(&self, node: usize) -> bool {
        forms::kind(self.doc, node) == Some(Kind::Image) && self.image_sizes.contains_key(&node)
    }

    fn replaced_image(&self, node: usize) -> bool {
        matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img")
            || self.video(node)
            || self.canvas(node)
            || self.vector(node)
            || self.loaded_image_control(node)
    }
    /// Inline SVG and MathML roots draw as one picture.
    fn vector(&self, node: usize) -> bool { self.inline_svg(node) || self.math(node) }
    fn math(&self, node: usize) -> bool { crate::mathml::is_root(self.doc, node) }
    fn formula(&self, node: usize) -> std::sync::Arc<crate::mathml::Picture> {
        self.formulas.borrow_mut().entry(node).or_insert_with(|| std::sync::Arc::new(
            crate::mathml::layout(self.doc, &self.styles, self.fonts, self.zoom, node))).clone()
    }
    fn inline_svg(&self,node:usize)->bool {self.doc.nodes[node].namespace==crate::html::Namespace::Svg&&matches!(&self.doc.nodes[node].kind,NodeKind::Element{tag,..} if tag=="svg")}
    fn video(&self,node:usize)->bool {self.doc.nodes[node].namespace==crate::html::Namespace::Html&&matches!(&self.doc.nodes[node].kind,NodeKind::Element {tag,..} if tag=="video")}
    fn canvas(&self, node: usize) -> bool {
        self.doc.scripting_enabled && crate::html_canvas::element(self.doc, node)
    }

    fn containing_block(&self, node: usize, positioned: bool) -> ContainingBlock {
        let fixed = positioned && self.styles[node].position == Position::Fixed;
        if fixed && !self.layout.computed_properties.has_transform_geometry() { return self.viewport; }
        let mut parent = self.parents[node];
        for _ in 0..MAX_DEPTH {
            let Some(index) = parent else {
                break;
            };
            let style = &self.styles[index];
            if !positioned || self.transform_establishes_cb(index) || !fixed && style.position != Position::Static {
                if let Some(record) = &self.boxes[index] {
                    return if positioned {
                        ContainingBlock {
                            x: record.x + record.border[3],
                            y: record.y + record.border[0],
                            width: record.width + record.padding[1] + record.padding[3],
                            height: record.height + record.padding[0] + record.padding[2],
                            definite_height: true,
                        }
                    } else {
                        ContainingBlock {
                            x: record.x + record.border[3] + record.padding[3],
                            y: record.y + record.border[0] + record.padding[0],
                            width: record.width,
                            height: record.height,
                            definite_height: record.definite_height,
                        }
                    };
                }
                if positioned {
                    if let Some(span) = self.spans[index] {
                        let mut bounds: Option<(i32, i32, i32, i32)> = None;
                        for atom in &self.atoms[span.start.atoms..span.end.atoms] {
                            let (x, y, right, bottom) =
                                bounds.unwrap_or((atom.x, atom.y, atom.x, atom.y));
                            bounds = Some((
                                x.min(atom.x),
                                y.min(atom.y),
                                right.max(atom.x + atom.width),
                                bottom.max(atom.y + atom.height),
                            ));
                        }
                        if let Some((x, y, right, bottom)) = bounds {
                            let padding = self.edges(style.padding, right - x, style, false);
                            return ContainingBlock {
                                x: x - padding[3],
                                y: y - padding[0],
                                width: right - x + padding[1] + padding[3],
                                height: bottom - y + padding[0] + padding[2],
                                definite_height: true,
                            };
                        }
                    }
                }
            }
            parent = self.parents[index];
        }
        self.viewport
    }

    fn apply_relative(&mut self) {
        while self.relative_cursor < self.relatives.len() {
            let node = self.relatives[self.relative_cursor];
            self.relative_cursor += 1;
            let Some(span) = self.spans[node] else {
                continue;
            };
            let style = &self.styles[node];
            let container = self.containing_block(node, false);
            let vertical = |offset:Length| {
                if offset.has_percentage() && !container.definite_height {
                    None
                } else {
                    self.length(offset, container.height, style)
                }
            };
            // This engine has horizontal left-to-right writing: left wins an
            // over-constrained horizontal pair, and top wins vertically.
            let dx = self
                .length(style.inset[3], container.width, style)
                .or_else(|| {
                    self.length(style.inset[1], container.width, style)
                        .map(|n| -n)
                })
                .unwrap_or(0);
            let dy = vertical(style.inset[0])
                .or_else(|| vertical(style.inset[2]).map(|n| -n))
                .unwrap_or(0);
            self.move_span(span, dx, dy);
        }
    }

    fn positioned_axis(
        inset: [Option<i32>; 2],
        size: i32,
        extent: i32,
        margin: [i32; 2],
        auto_margin: [bool; 2],
        fallback: i32,
        vertical: bool,
    ) -> (i32,[i32;2]) {
        let [start, end] = inset;
        let [mut before, mut after] = margin;
        let [auto_before, auto_after] = auto_margin;
        if let (Some(start), Some(end)) = (start, end) {
            let spare = size - start - end - extent - before - after;
            match (auto_before, auto_after) {
                (true, true) => {
                    before = if vertical {
                        spare / 2
                    } else {
                        spare.max(0) / 2
                    };
                    after = spare - before;
                }
                (true, false) => before = spare,
                (false, true) => after = spare,
                _ => {}
            }
        }
        let position=start
            .map(|start| start + before)
            .or_else(|| end.map(|end| size - end - extent - after))
            .unwrap_or(fallback + before);
        (position,[before,after])
    }

    fn place_positioned(&mut self) {
        let mut cursor = 0;
        while cursor < self.pending.len() {
            let node = self.pending[cursor].node;
            let link = self.pending[cursor].link;
            let label = self.pending[cursor].label;
            let depth = self.pending[cursor].depth;
            let fallback = (self.pending[cursor].x, self.pending[cursor].y);
            cursor += 1;
            if self.finished() {
                break;
            }
            let original = self.styles[node].clone();
            let cb = self.containing_block(node, true);
            let margin = self.edges(original.margin, cb.width, &original, true);
            let control = !original.skip_contents && forms::kind(self.doc, node).is_some();
            let image = !original.skip_contents && self.replaced_image(node);
            let replaced = control || image;
            let padding = if control && !image && !native_button_padding(forms::kind(self.doc,node)) {
                [0; 4]
            } else {
                self.edges(original.padding, cb.width, &original, false)
            };
            let border = if control && !image {
                [0; 4]
            } else {
                self.border(&original, cb.width)
            };
            let edges = [
                padding[1] + padding[3] + border[1] + border[3],
                padding[0] + padding[2] + border[0] + border[2],
            ];
            let inset: [Option<i32>; 4] = std::array::from_fn(|side| {
                self.length(
                    original.inset[side],
                    if side % 2 == 0 { cb.height } else { cb.width },
                    &original,
                )
            });
            let decoded_image = self.decoded_constrained_image(node);
            let hint = |name| {
                if image && !self.canvas(node) {
                    self.doc
                        .attr(node, name)
                        .and_then(|value| value.trim().parse::<f32>().ok())
                        .filter(|value| value.is_finite() && *value >= 0.0)
                        .map(|value| {
                            let value =
                                (value * self.zoom).round().clamp(0.0, MAX_WIDTH as f32) as i32;
                            if (control || decoded_image) && original.border_box {
                                (value - edges[usize::from(name == "height")]).max(0)
                            } else {
                                value
                            }
                        })
                } else {
                    None
                }
            };
            // Positioning has resolved the containing padding-box height,
            // including an auto-height ancestor or the fixed viewport.
            // Constrain a definite axis before deriving the automatic other
            // axis, and resolve paired automatic constraints before fixing either.
            let replaced_size = (image && (self.canvas(node) || decoded_image))
                .then(|| self.image_dimensions(node, &original, cb.width, Some(cb.height)));
            let mut specified_width = self
                .dimension(original.width, Some(cb.width), &original, edges[0])
                .or_else(|| hint("width"))
                .or_else(|| replaced_size.map(|size| size.0));
            let specified_height = self
                .dimension(original.height, Some(cb.height), &original, edges[1])
                .or_else(|| hint("height"))
                .or_else(|| replaced_size.map(|size| size.1));
            if image && specified_width.is_none() {
                if let (Some(height), Some(&(width, natural_height))) =
                    (specified_height, self.image_sizes.get(&node))
                {
                    if natural_height > 0 {
                        specified_width = Some(
                            (i64::from(height) * width as i64 / natural_height as i64)
                                .clamp(0, i64::from(MAX_WIDTH)) as i32,
                        );
                    }
                }
            }
            let available = (cb.width
                - inset[1].unwrap_or(0)
                - inset[3].unwrap_or(0)
                - margin[1]
                - margin[3]
                - edges[0])
                .max(0);
            let width = specified_width.unwrap_or_else(|| {
                if !replaced && inset[1].is_some() && inset[3].is_some() {
                    available
                } else {
                    // Only shrink-to-fit width consumes intrinsic measurements.
                    // Definite and opposing-inset widths already have a result.
                    let intrinsic = self.intrinsic(node, depth);
                    available
                        .max((intrinsic.minimum - edges[0]).max(0))
                        .min((intrinsic.preferred - edges[0]).max(0))
                }
            });
            let width = self
                .constrained(
                    width,
                    original.min_width,
                    original.max_width,
                    Some(cb.width),
                    &original,
                    edges[0],
                )
                .min(MAX_WIDTH);
            let height = specified_height
                .or_else(|| {
                    if replaced {
                        None
                    } else {
                        inset[0].zip(inset[2]).map(|(top, bottom)| {
                            (cb.height - top - bottom - margin[0] - margin[2] - edges[1]).max(0)
                        })
                    }
                })
                .map(|height| {
                    self.constrained(
                        height,
                        original.min_height,
                        original.max_height,
                        Some(cb.height),
                        &original,
                        edges[1],
                    )
                });
            let mut used = (*original).clone();
            if matches!(used.display, Display::Inline | Display::InlineBlock | Display::InlineFlex) {
                used.display = if used.display==Display::InlineFlex {Display::Flex}else{Display::Block};
            }
            used.margin = [Length::Px(0.0); 4];
            used.width = Length::Px(width as f32 / self.zoom);
            used.min_width = Length::Px(0.0);
            used.max_width = None;
            used.height = height
                .map(|value| Length::Px(value as f32 / self.zoom))
                .unwrap_or(Length::Auto);
            used.min_height = self
                .dimension(original.min_height, Some(cb.height), &original, edges[1])
                .map(|value| Length::Px(value as f32 / self.zoom))
                .unwrap_or(Length::Auto);
            used.max_height = original
                .max_height
                .and_then(|value| self.dimension(value, Some(cb.height), &original, edges[1]))
                .map(|value| Length::Px(value as f32 / self.zoom));
            used.padding = padding.map(|value| Length::Px(value as f32 / self.zoom));
            used.border_width = border.map(|value| Length::Px(value as f32 / self.zoom));
            used.border_box = false;
            // This outer flow measures the positioned box, not an inline root.
            // A block container establishes its own strut inside block().
            let minimum_line_height = (0, 0);
            let flow = std::mem::replace(
                &mut self.flow,
                Flow::new(
                    0,
                    (width + edges[0]).max(1),
                    0,
                    used.align,
                    used.white_space,
                    minimum_line_height,
                ),
            );
            let previous_positioning = self.positioning.replace(node);
            let previous_label = self.active_label;
            let separator = self.pending_separator;
            self.active_label = label;
            self.styles[node] = std::rc::Rc::new(used);
            self.separate("\n");
            self.walk(node, link, depth);
            self.finish_line(false, 0);
            self.cache_decorations();
            let outer_height = self.flow.y.max(0);
            let (offset_x,horizontal_margin)=Self::positioned_axis(
                    [inset[3], inset[1]],
                    cb.width,
                    width + edges[0],
                    [margin[3], margin[1]],
                    [
                        original.margin[3] == Length::Auto,
                        original.margin[1] == Length::Auto,
                    ],
                    fallback.0 - cb.x,
                    false,
                );
            let (offset_y,vertical_margin)=Self::positioned_axis(
                    [inset[0], inset[2]],
                    cb.height,
                    outer_height,
                    [margin[0], margin[2]],
                    [
                        original.margin[0] == Length::Auto,
                        original.margin[2] == Length::Auto,
                    ],
                    fallback.1 - cb.y,
                    true,
                );
            let x=cb.x.saturating_add(offset_x);let y=cb.y.saturating_add(offset_y);
            self.used_margins.insert(node,[vertical_margin[0],horizontal_margin[1],vertical_margin[1],horizontal_margin[0]]);
            if let Some(span) = self.spans[node] {
                self.move_span(span, x, y);
            }
            self.pending[cursor - 1].placed_bounds =
                Some(ClipRect::new(x, y, width.saturating_add(edges[0]), outer_height));
            self.styles[node] = original;
            self.positioning = previous_positioning;
            self.active_label = previous_label;
            self.pending_separator = separator;
            self.flow = flow;
            self.apply_relative();
        }
    }

    fn mark_fixed(&mut self) -> (Vec<bool>, usize) {
        self.layout.fixed_runs = vec![false; self.layout.runs.len()];
        self.layout.fixed_items = vec![false; self.layout.items.len()];
        self.layout.fixed_controls = vec![false; self.layout.controls.len()];
        self.layout.fixed_anchors = vec![false; self.layout.anchors.len()];
        self.layout.fixed_hits = vec![false; self.atoms.len()];
        self.layout.positioned_items = vec![0; self.layout.items.len()];
        let mut positioned_groups = 0;
        for (node, span) in self.spans.iter().enumerate() {
            if (self.styles[node].position == Position::Static && !self.transform_establishes_cb(node))
                || !matches!(self.doc.nodes[node].kind, NodeKind::Element { .. })
            {
                continue;
            }
            positioned_groups += 1;
            if let Some(span) = span {
                self.layout.positioned_items[span.start.items..span.end.items].fill(node + 1);
            }
        }
        let mut boxes = vec![false; self.boxes.len()];
        for pending in &self.pending {
            if !pending.fixed {
                continue;
            }
            let Some(span) = self.spans[pending.node] else {
                continue;
            };
            self.layout.fixed_runs[span.start.runs..span.end.runs].fill(true);
            self.layout.fixed_items[span.start.items..span.end.items].fill(true);
            self.layout.fixed_controls[span.start.controls..span.end.controls].fill(true);
            self.layout.fixed_anchors[span.start.anchors..span.end.anchors].fill(true);
            self.layout.fixed_hits[span.start.atoms..span.end.atoms].fill(true);
            for &node in &self.placed_boxes[span.start.boxes..span.end.boxes] {
                boxes[node] = true;
            }
        }
        (boxes, positioned_groups)
    }

    fn clip_parent(&self, node: usize) -> Option<usize> {
        match self.styles[node].position {
            Position::Fixed => self.transformed_parent(node),
            Position::Absolute => {
                // An absolute box escapes overflow on ancestors between it
                // and its containing block (CSS 2.2 section 11.1).
                let mut parent = self.parents[node];
                for _ in 0..MAX_DEPTH {
                    let index = parent?;
                    if self.styles[index].position != Position::Static || self.transform_establishes_cb(index) {
                        return Some(index);
                    }
                    parent = self.parents[index];
                }
                None
            }
            _ => self.caption_grid_parent(node)
                .map_or(self.parents[node], |grid| self.parents[grid]),
        }
    }

    fn ancestor_clip(&self, node: usize) -> Option<ClipRect> {
        let mut node = node;
        let mut clip: Option<ClipRect> = None;
        for _ in 0..MAX_DEPTH {
            let Some(parent) = self.clip_parent(node) else {
                break;
            };
            if let Some(b) = &self.boxes[parent] {
                let padding = ClipRect::new(
                    b.x.saturating_add(b.border[3]),
                    b.y.saturating_add(b.border[0]),
                    b.width.saturating_add(b.padding[1]).saturating_add(b.padding[3]),
                    b.height.saturating_add(b.padding[0]).saturating_add(b.padding[2]),
                );
                if let Some(bounds) = overflow_clip(padding, self.styles[parent].overflow) {
                    clip = Some(clip.map_or(bounds, |old| old.intersect(bounds)));
                }
            }
            node = parent;
        }
        clip
    }

    fn clip_overflow(&mut self) -> Vec<Option<ClipRect>> {
        if let Some(clips) = self.translated_clips() { return clips; }
        self.layout.item_clips = vec![None; self.layout.items.len()];
        let mut atoms = vec![None; self.atoms.len()];
        // Parent spans include normal-flow descendants. Later child spans
        // replace them with their more specific clip; deferred positioned
        // spans receive their own containing-block-aware clip.
        for (node, span) in self.spans.iter().enumerate() {
            if let Some(span) = span {
                let clip = self.ancestor_clip(node);
                self.layout.item_clips[span.start.items..span.end.items].fill(clip);
                atoms[span.start.atoms..span.end.atoms].fill(clip);
            }
        }
        self.layout.run_clips = vec![None; self.layout.runs.len()];
        for (index, item) in self.layout.items.iter().enumerate() {
            if let PaintItem::Text(run) = item {
                self.layout.run_clips[*run] = self.layout.item_clips[index];
            }
        }
        atoms
    }

    fn restore_source_order(&mut self, budget: Option<&mut css::CssBudget<'_>>) -> Result<(), String> {
        if self.pending.is_empty() && !self.item_order.active() {
            return Ok(());
        }
        if self.item_order.active() {
            let count = self.layout.runs.len().saturating_add(self.layout.controls.len())
                .saturating_add(self.layout.anchors.len());
            if let Some(meter) = budget {
                meter.work(count.saturating_mul(count.max(1).ilog2() as usize + 2)
                    .saturating_add(self.layout.items.len()))?;
                meter.copies(count.saturating_mul(4 * std::mem::size_of::<usize>())
                    .saturating_add(self.layout.runs.len().saturating_mul(std::mem::size_of::<TextRun>()))
                    .saturating_add(self.layout.controls.len().saturating_mul(std::mem::size_of::<ControlBox>()))
                    .saturating_add(self.layout.anchors.len().saturating_mul(std::mem::size_of::<(String, i32)>()))
                    .saturating_mul(2))?;
            }
        }
        // Deferred layout changes paint order but must not change reading,
        // find, clipboard, keyboard or duplicate-fragment lookup order.
        let mut runs: Vec<_> = std::mem::take(&mut self.layout.runs)
            .into_iter()
            .enumerate()
            .collect();
        runs.sort_by_key(|(index, _)| (self.item_order.source_rank(self.run_nodes[*index]), *index));
        let mut run_map = vec![0; runs.len()];
        let old_fixed = std::mem::take(&mut self.layout.fixed_runs);
        let old_clips = std::mem::take(&mut self.layout.run_clips);
        for (new, (old, run)) in runs.into_iter().enumerate() {
            run_map[old] = new;
            self.layout.fixed_runs.push(old_fixed[old]);
            self.layout.run_clips.push(old_clips[old]);
            self.layout.runs.push(run);
        }
        if let Some(first) = self.layout.runs.first_mut() {
            first.separator_before = "";
        }
        let mut controls: Vec<_> = std::mem::take(&mut self.layout.controls)
            .into_iter()
            .enumerate()
            .collect();
        controls.sort_by_key(|(index, control)| (self.item_order.source_rank(control.node), *index));
        let mut control_map = vec![0; controls.len()];
        let old_fixed = std::mem::take(&mut self.layout.fixed_controls);
        for (new, (old, control)) in controls.into_iter().enumerate() {
            control_map[old] = new;
            self.layout.fixed_controls.push(old_fixed[old]);
            self.layout.controls.push(control);
        }
        let mut anchors: Vec<_> = std::mem::take(&mut self.layout.anchors)
            .into_iter()
            .enumerate()
            .collect();
        let old_nodes = std::mem::take(&mut self.layout.anchor_nodes);
        anchors.sort_by_key(|(index, _)| (self.item_order.source_rank(old_nodes[*index]), *index));
        let old_fixed = std::mem::take(&mut self.layout.fixed_anchors);
        for (old, anchor) in anchors {
            self.layout.fixed_anchors.push(old_fixed[old]);
            self.layout.anchor_nodes.push(old_nodes[old]);
            self.layout.anchors.push(anchor);
        }
        for item in &mut self.layout.items {
            match item {
                PaintItem::Text(index) => *index = run_map[*index],
                PaintItem::Control(index) => *index = control_map[*index],
                _ => {}
            }
        }
        Ok(())
    }

    fn order_positioned_paint(&mut self, positioned_groups: usize, budget: Option<&mut css::CssBudget<'_>>) -> Result<(), String> {
        if self.pending.is_empty() && self.relatives.is_empty() && self.translated_ranks.is_empty() {
            return Ok(());
        }
        // Opacity/transform contexts already supply scene ranks. The ordinary
        // positioned path also needs the current tree order after a DOM move.
        if positioned_groups > 1 && self.translated_ranks.is_empty() {
            self.rank_auto_positioned_items(budget)?;
        }
        let items = std::mem::take(&mut self.layout.items);
        let fixed = std::mem::take(&mut self.layout.fixed_items);
        let layers = std::mem::take(&mut self.layout.positioned_items);
        let clips = std::mem::take(&mut self.layout.item_clips);
        let opacity = std::mem::take(&mut self.opacity_items);
        if opacity.is_empty() {
            let mut ordered: Vec<_> = items.into_iter().zip(fixed).zip(layers).zip(clips).collect();
            ordered.sort_by_key(|((_, layer), _)| *layer);
            for (((item, fixed), layer), clip) in ordered {
                self.layout.items.push(item);
                self.layout.fixed_items.push(fixed);
                self.layout.positioned_items.push(layer);
                self.layout.item_clips.push(clip);
            }
            return Ok(());
        }
        let mut ordered: Vec<_> = items
            .into_iter()
            .zip(fixed)
            .zip(layers)
            .zip(clips)
            .enumerate()
            .map(|(index, item)| (item, opacity[index]))
            .collect();
        ordered.sort_by_key(|(((_, layer), _), _)| *layer);
        for ((((item, fixed), layer), clip), opacity) in ordered {
            self.layout.items.push(item);
            self.layout.fixed_items.push(fixed);
            self.layout.positioned_items.push(layer);
            self.layout.item_clips.push(clip);
            self.opacity_items.push(opacity);
        }
        Ok(())
    }

    fn retain_nested_hits(&self) -> bool {
        (self.layout.viewport_scroll_width > self.viewport.width
            && !self.layout.viewport_scroll_unavailable)
        || self.styles.iter().enumerate().any(|(node, style)| {
            self.layout.client_boxes.get(node).copied().flatten()
                .is_some_and(|client| {
                    (style.overflow.y.scrollable()
                        && self.layout.scroll_heights.get(node).copied().flatten()
                            .is_some_and(|height| height > client.height))
                    || (style.overflow.x.scrollable()
                        && self.layout.scroll_widths.get(node).copied().flatten()
                            .is_some_and(|width| width > client.width))
                })
        })
    }

    fn build_hits(&mut self) {
        let retain_raw = self.retain_nested_hits();
        let mut text_atoms = vec![None; self.layout.runs.len()];
        let mut control_atoms = vec![None; self.layout.controls.len()];
        let mut image_atoms = HashMap::new();
        // Image nodes are rendered once; decoration insertion can change paint
        // indices, so use their stable node IDs for the final ordering pass.
        for (index, atom) in self.atoms.iter().enumerate() {
            match atom.kind {
                AtomKind::Text(run) => text_atoms[run] = Some(index),
                AtomKind::Control(control) => control_atoms[control] = Some(index),
                AtomKind::Image { node, .. } => {
                    image_atoms.insert(node, index);
                }
                AtomKind::InlineBlock(_) => {}
            }
        }
        let atom_fixed = std::mem::take(&mut self.layout.fixed_hits);
        self.layout.hits.clear();
        self.layout.raw_hits.clear();
        self.layout.hit_clips.clear();
        for (index, item) in self.layout.items.iter().enumerate() {
            let owner=self.paint_owner(item);
            if owner!=0&&!self.styles.get(owner).is_some_and(|s|s.visible&&s.pointer_events){continue;}
            let (mut hit, fixed) = match item {
                PaintItem::Rect {node,x,y,width,height,..}
                | PaintItem::RoundedRect {node,x,y,width,height,..}
                | PaintItem::Background {node,x,y,width,height,..} => (
                    HitRegion {
                        node:*node,
                        x: *x,
                        y: *y,
                        width: *width,
                        height: *height,
                        link: None,
                        control: None,
                    },
                    self.layout.fixed_items[index],
                ),
                PaintItem::Text(run) | PaintItem::Control(run) => {
                    let atom = if matches!(item, PaintItem::Text(_)) {
                        text_atoms[*run]
                    } else {
                        control_atoms[*run]
                    };
                    let Some(atom) = atom else {
                        continue;
                    };
                    let a = &self.atoms[atom];
                    let mut node=if matches!(item,PaintItem::Text(_)){self.layout.runs[*run].node}else{self.layout.controls[*run].node};
                    for _ in 0..self.doc.nodes.len(){if matches!(self.doc.nodes[node].kind,NodeKind::Element{..}){break;}let Some(parent)=self.parents[node]else{node=0;break;};node=parent;}
                    (
                        HitRegion {
                            node,
                            x: a.x,
                            y: a.y,
                            width: a.width,
                            height: a.height,
                            link: a.link,
                            control: a.control,
                        },
                        atom_fixed[atom],
                    )
                }
                PaintItem::Image { node, .. } => {
                    let Some(atom) = image_atoms.get(node) else {
                        continue;
                    };
                    let a = &self.atoms[*atom];
                    (
                        HitRegion {
                            node:*node,
                            x: a.x,
                            y: a.y,
                            width: a.width,
                            height: a.height,
                            link: a.link,
                            control: a.control,
                        },
                        atom_fixed[*atom],
                    )
                }
                PaintItem::HitBox {
                    node,
                    x,
                    y,
                    width,
                    height,
                    link,
                    control,
                } => (
                    HitRegion {
                        node:*node,
                        x: *x,
                        y: *y,
                        width: *width,
                        height: *height,
                        link: *link,
                        control: *control,
                    },
                    self.layout.fixed_items[index],
                ),
            };
            if retain_raw {
                self.layout.raw_hits.push(hit.clone());
                self.layout.hit_clips.push(self.layout.item_clips[index]);
            }
            if let Some(clip) = self.layout.item_clips[index] {
                let area = ClipRect::new(hit.x, hit.y, hit.width, hit.height).intersect(clip);
                hit.x = area.left;
                hit.y = area.top;
                hit.width = area.right - area.left;
                hit.height = area.bottom - area.top;
            }
            self.layout.hits.push(hit);
            self.layout.fixed_hits.push(fixed);
        }
        self.layout.hit_chunks = self.layout.hits.chunks(HIT_CHUNK_SIZE)
            .zip(self.layout.fixed_hits.chunks(HIT_CHUNK_SIZE))
            .map(|(hits, fixed)| HitChunk {
                left: hits.iter().map(|hit| hit.x).min().unwrap(),
                top: hits.iter().map(|hit| hit.y).min().unwrap(),
                right: hits.iter().map(|hit| hit.x.saturating_add(hit.width)).max().unwrap(),
                bottom: hits.iter().map(|hit| hit.y.saturating_add(hit.height)).max().unwrap(),
                has_fixed: fixed.iter().any(|&value| value),
            })
            .collect();
    }

    fn separate(&mut self, separator: &'static str) {
        if separator == "\n" || self.pending_separator != "\n" {
            self.pending_separator = separator;
        }
    }

    fn scale(&self, style: &Style) -> i32 {
        (style.font_size * self.zoom / 8.0).round().clamp(1.0, 16.0) as i32
    }

    fn font_spec(&self, style: &Style) -> Option<FontSpec> {
        FontSpec::new(
            self.fonts,
            &style.font_families,
            style.font_weight,
            style.italic,
            style.font_size * self.zoom,
        )
    }
    fn text_width(&self, text: &str, style: &Style) -> i32 {
        self.font_spec(style).map_or_else(
            || {
                (text.chars().count().min(MAX_HEIGHT as usize) as i32)
                    .saturating_mul(GLYPH_ADVANCE * self.scale(style))
            },
            |font| font.measure(text),
        )
    }
    fn space_width(&self, style: &Style) -> i32 {
        self.text_width(" ", style).max(1)
    }
    fn letter_spacing(&self, style: &Style) -> i32 {
        if style.letter_spacing == Length::Px(0.0) { 0 } else { self.length(style.letter_spacing, 0, style).unwrap_or(0) }
    }
    fn letter_edge(&self, character: Option<char>, style: &Style) -> Option<i32> {
        character.filter(|&c| crate::text::letter_unit(c)).map(|_| self.letter_spacing(style))
    }
    fn previous_letter_spacing(&self) -> Option<i32> {
        let mut previous = self.flow.atoms.last().copied()?;
        if matches!(self.atoms[previous].kind, AtomKind::Text(run) if self.layout.runs[run].text.is_empty()) {
            previous = self.flow.empty_inline_predecessor?;
        }
        let AtomKind::Text(run) = self.atoms[previous].kind else { return None; };
        let run = &self.layout.runs[run];
        self.letter_edge(run.text.chars().next_back(), &self.styles[run.node])
    }
    fn letter_boundary(&self, text: &str, style: &Style) -> i32 {
        letter_average(self.flow.letter_after_space.or_else(|| self.previous_letter_spacing()), self.letter_edge(text.chars().next(), style))
    }
    fn spaced_shape(&self, text: &str, style: &Style, word: i32) -> Option<Shape> {
        let letter = self.letter_spacing(style);
        self.font_spec(style).map(|font| font.shape(text).with_word_spacing(word))
            .or_else(|| (word != 0 || letter != 0).then(|| Shape::bitmap_word_spaced(text, self.scale(style), word, style.bold, style.italic)))
            .map(|shape| shape.with_letter_spacing(letter))
    }
    fn preserved_word_spacing(&self, text: &str, style: &Style) -> i32 {
        if style.word_spacing == Length::Px(0.0) { return 0; }
        let preserved = matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap);
        // Collapsed U0020 gaps are handled separately. Other retained word
        // separators belong to their text run in every whitespace mode.
        if text.chars().any(|c| crate::text::is_word_separator(c) && (c != ' ' || preserved)) {
            self.length(style.word_spacing, 0, style).unwrap_or(0)
        } else { 0 }
    }
    fn collapsed_space_width(&self, style: &Style) -> i32 {
        let width = self.text_width(" ", style);
        // Preserve the base metric floor, and never add spacing to a
        // zero-advance separator. Word glyphs and tab stops retain their metrics.
        let extra = if width > 0 { self.length(style.word_spacing, 0, style).unwrap_or(0) } else { 0 };
        width.max(1).saturating_add(extra).clamp(-MAX_HEIGHT, MAX_HEIGHT)
    }

    fn tab_space_width(&self, node: usize, style: &Style) -> i32 {
        if !matches!(style.tab_size, TabSize::Spaces(_)) { return 0; }
        // The numeric multiplier belongs to this text, while its space metric
        // comes from the nearest block container. Reuse the bounded native
        // ancestry once per text consumer, never once per tab.
        let mut ancestor = Some(node);
        for _ in 0..MAX_DEPTH {
            let Some(index) = ancestor else { break; };
            let Some(owner) = self.styles.get(index) else { break; };
            let item = self.parents[index].and_then(|parent| self.styles.get(parent))
                .is_some_and(|parent| parent.display.flex_container() || parent.display == Display::Grid);
            // Intrinsic measurement precedes the temporary used-display
            // override for positioned/flex items. Grid items likewise own a
            // block container even when their authored display is inline.
            let blockified = item || matches!(owner.position, Position::Absolute | Position::Fixed);
            if matches!(self.doc.nodes[index].kind, NodeKind::Element { .. })
                && owner.display != Display::None
                && (owner.display != Display::Inline || blockified) {
                return self.space_width(owner);
            }
            ancestor = self.parents[index];
        }
        self.space_width(style)
    }

    fn tab_interval(&self, style: &Style, tab_space: i32) -> i32 {
        match style.tab_size {
            TabSize::Spaces(count) => (count * tab_space as f32).round().clamp(0.0, MAX_HEIGHT as f32) as i32,
            TabSize::Length(length) => self.length(length, 0, style).unwrap_or(0).max(0),
        }
    }

    fn tab_metrics(&self, style: &Style, tab_space: i32) -> TabStop {
        let interval = self.tab_interval(style, tab_space);
        TabStop { interval, zero_width: if interval == 0 { 0 } else { self.text_width("0", style) } }
    }
    fn tab_advance(&self, offset: i32, style: &Style, tab_space: i32) -> i32 {
        self.tab_metrics(style, tab_space).advance(offset)
    }

    fn length(&self, length: Length, reference: i32, style: &Style) -> Option<i32> {
        length
            .resolve(
                reference as f32 / self.zoom,
                style.font_size,
                style.root_font_size,
            )
            .map(|value| (value * self.zoom).round().clamp(-100_000.0, 100_000.0) as i32)
    }

    fn dimension(
        &self,
        length: Length,
        reference: Option<i32>,
        style: &Style,
        edges: i32,
    ) -> Option<i32> {
        if length.has_percentage() && reference.is_none() {
            return None;
        }
        self.length(length, reference.unwrap_or(0), style)
            .map(|n| (n - if style.border_box { edges } else { 0 }).max(0))
    }

    fn constrained(
        &self,
        value: i32,
        minimum: Length,
        maximum: Option<Length>,
        reference: Option<i32>,
        style: &Style,
        edges: i32,
    ) -> i32 {
        let low = self
            .dimension(minimum, reference, style, edges)
            .unwrap_or(0)
            .clamp(0, MAX_HEIGHT);
        let high = maximum
            .and_then(|n| self.dimension(n, reference, style, edges))
            .unwrap_or(MAX_HEIGHT)
            .clamp(low, MAX_HEIGHT);
        value.clamp(low, high)
    }

    fn edges(
        &self,
        values: [Length; 4],
        reference: i32,
        style: &Style,
        negative: bool,
    ) -> [i32; 4] {
        values.map(|value| {
            self.length(value, reference, style)
                .unwrap_or(0)
                .clamp(if negative { -MAX_WIDTH } else { 0 }, MAX_WIDTH)
        })
    }

    fn border(&self, style: &Style, reference: i32) -> [i32; 4] {
        let widths = self.edges(style.border_width, reference, style, false);
        std::array::from_fn(|index| {
            if style.border_solid[index] {
                widths[index].min(512)
            } else {
                0
            }
        })
    }

    fn line_height(&self, style: &Style) -> i32 {
        let font = self.font_spec(style);
        self.line_height_with_font(style, font.as_ref())
    }

    fn line_height_with_font(&self, style: &Style, font: Option<&FontSpec>) -> i32 {
        let font_height = font
            .map_or((GLYPH_HEIGHT + 3) * self.scale(style), |font| font.line_height());
        let height = match style.line_height {
            LineHeight::Normal => return font_height.clamp(1, 20_000),
            LineHeight::Factor(factor) => style.font_size * factor,
            LineHeight::Length(length) => length
                .resolve(style.font_size, style.font_size, style.root_font_size)
                .unwrap_or(style.font_size * 1.5),
        };
        ((height * self.zoom).round() as i32).clamp(0, 20_000)
    }

    fn line_metrics(&self, style: &Style) -> (i32, i32) {
        let font = self.font_spec(style);
        let (ascent, descent) = font.as_ref().map_or_else(
            || (GLYPH_HEIGHT * self.scale(style), 2 * self.scale(style)),
            FontSpec::metrics,
        );
        let leading = self.line_height_with_font(style, font.as_ref())
            .saturating_sub(ascent.saturating_add(descent));
        // Normal keeps its nonnegative gap and full first-font root metrics,
        // even when the used-height resource ceiling is below those metrics.
        let leading = if matches!(style.line_height, LineHeight::Normal) {
            leading.max(0)
        } else {
            leading
        };
        // Explicit line bounds can be shorter than the glyph ink. Split signed
        // leading consistently: round the upper half down, retain the remainder
        // below the baseline, and keep actual ink metrics on the atoms.
        let above = leading.div_euclid(2);
        (ascent.saturating_add(above), descent.saturating_add(leading - above))
    }

    fn finished(&self) -> bool {
        #[cfg(test)]
        if flex_column_wrap_tests::probe::poll() { return true; }
        self.interrupt.is_some_and(crate::javascript::ExecutionInterrupt::is_cancelled)
            || self.layout.runs.len() >= MAX_RUNS
            || self.layout.items.len() >= MAX_ITEMS
            || self.flow.y >= MAX_HEIGHT
            || self.visits >= 40_000
    }

    fn walk(&mut self, index: usize, link: Option<usize>, depth: usize) {
        if depth > MAX_DEPTH || self.finished() || index >= self.styles.len() {
            return;
        }
        if self.doc.scripting_enabled
            && matches!(&self.doc.nodes[index].kind, NodeKind::Element { tag, .. } if tag == "noscript")
        {
            return;
        }
        if matches!(self.doc.nodes[index].kind, NodeKind::Element { .. }) {
            let style = &self.styles[index];
            if style.display == Display::None || forms::kind(self.doc, index) == Some(Kind::Hidden)
            {
                return;
            }
            if matches!(style.position, Position::Absolute | Position::Fixed)
                && self.positioning != Some(index)
            {
                if self.pending.len() < MAX_POSITIONED {
                    let fixed = self.viewport_fixed(index);
                    self.pending.push(Pending {
                        node: index,
                        link,
                        label: self.active_label,
                        depth,
                        x: self.flow.x,
                        y: self.flow.y,
                        fixed,
                        placed_bounds: None,
                    });
                }
                self.visits += 1;
                return;
            }
        }
        let start = self.mark();
        let previous = self.current_node;
        self.current_node = index;
        self.walk_node(index, link, depth);
        self.current_node = previous;
        self.spans[index] = Some(Span {
            start,
            end: self.mark(),
        });
        if self.styles[index].position == Position::Relative
            && matches!(self.doc.nodes[index].kind, NodeKind::Element { .. })
        {
            self.relatives.push(index);
        }
    }

    fn anchor_label(&self, node: usize) -> Option<&'a str> {
        // URL fragments are scalar strings. An unmatched surrogate ID cannot
        // equal one and must not publish a replacement-character alias.
        self.doc.dom_attr(node, "id").and_then(|value| value.scalar().ok()).or_else(|| {
            let element = &self.doc.nodes[node];
            if element.namespace == crate::html::Namespace::Html
                && matches!(&element.kind, NodeKind::Element { tag, .. } if tag == "a") {
                self.doc.dom_attr(node, "name").and_then(|value| value.scalar().ok()).filter(|value| !value.is_empty())
            } else {
                None
            }
        })
    }

    fn anchor(&mut self, node: usize, id: &str, y: i32) {
        self.layout.anchors.push((id.to_owned(), y));
        self.layout.anchor_nodes.push(node);
    }

    fn walk_node(&mut self, index: usize, mut link: Option<usize>, depth: usize) {
        if depth > MAX_DEPTH || self.finished() {
            return;
        }
        self.visits += 1;
        let Some(node) = self.doc.nodes.get(index) else {
            return;
        };
        let Some(style) = self.styles.get(index).cloned() else {
            return;
        };
        match &node.kind {
            NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentFragment | NodeKind::DocumentType(_) => {},
            NodeKind::Text(text) | NodeKind::Cdata(text) => {
                self.last_inline_unforced = self.text(text, &style, link).map(|strut_only| (index, strut_only));
            },
            NodeKind::Element { tag, .. } => {
                if style.display == Display::None
                    || matches!(
                        tag.as_str(),
                        "head"
                            | "title"
                            | "script"
                            | "style"
                            | "link"
                            | "meta"
                            | "base"
                            | "template"
                            | "iframe"
                            | "object"
                            | "datalist"
                    )
                {
                    return;
                }
                if tag == "a" && node.namespace != crate::html::Namespace::Other {
                    if let Some(href) = self.doc.attr(index, "href") {
                        link = Some(self.layout.targets.len());
                        self.layout.targets.push(href.to_owned());
                        self.layout.target_nodes.push(index);
                    }
                }
                if tag == "label" {
                    let previous = self.active_label;
                    self.active_label = self.labels.get(&index).copied();
                    if style.display.block_level() {
                        self.block(index, &style, link, depth);
                    } else if style.display.atomic_inline() {
                        self.inline_block(index, &style, link, depth);
                    } else {
                        self.inline(index, &style, link, depth);
                    }
                    self.active_label = previous;
                    return;
                }
                if tag == "br" {
                    self.inline_boxes[index] = true;
                    if let Some(id) = self.anchor_label(index) {
                        self.anchor(index, id, self.flow.y);
                    }
                    self.finish_line(true, self.line_height(&style));
                    self.separate("\n");
                    return;
                }
                if !style.skip_contents && (tag == "img" || self.video(index) || self.canvas(index) || self.vector(index)) {
                    if style.display.block_level() {
                        self.finish_line(false, 0);
                        // This item is a block, not an occupied inline line.
                        // finish_line restores the containing inline floor after it.
                        self.flow.line_height = 0;
                        self.flow.ascent = 0;
                        self.flow.descent = 0;
                        self.separate("\n");
                    }
                    if let Some(id) = self.anchor_label(index) {
                        self.anchor(index, id, self.flow.y);
                    }
                    self.image(index, &style, link, depth);
                    if style.display.block_level() {
                        self.finish_line(false, 0);
                        self.separate("\n");
                    }
                    return;
                }
                if let Some(kind) = forms::kind(self.doc, index).filter(|_| !style.skip_contents) {
                    if kind == Kind::Hidden {
                        return;
                    }
                    if style.display.block_level() {
                        self.finish_line(false, 0);
                        self.separate("\n");
                    }
                    if let Some(id) = self.anchor_label(index) {
                        self.anchor(index, id, self.flow.y);
                    }
                    if self.loaded_image_control(index) {
                        self.image_control(index, &style);
                    } else {
                        self.control(index, &style, kind);
                    }
                    if style.display.block_level() {
                        self.finish_line(false, 0);
                        self.separate("\n");
                    }
                    return;
                }
                if style.display.block_level() {
                    self.block(index, &style, link, depth);
                } else if style.display.atomic_inline() || style.skip_contents
                    && (self.replaced_image(index) || forms::kind(self.doc, index).is_some())
                {
                    self.inline_block(index, &style, link, depth);
                } else {
                    if let Some(id) = self.anchor_label(index) {
                        self.anchor(index, id, self.flow.y);
                    }
                    self.inline(index, &style, link, depth);
                }
            }
        }
    }

    fn block(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) {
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
        // Top captions precede the decorated grid in the table wrapper.
        let y = if style.display == Display::Table {
            self.table_captions(index, style, link, depth, x, y, outer_width, false)
        } else { y };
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
        let formatting = if style.skip_contents {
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
        };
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
        self.boxes[index] = Some(BoxRecord {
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
        self.placed_boxes.push(index);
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

    fn table_caption_minimum(&mut self, index: usize, depth: usize) -> i32 {
        let captions: Vec<_> = self.layout_children(index).iter().copied()
            .take(table_rows::MAX_TABLE_VISITS)
            .filter(|&node| self.styles[node].display_alias == Some("table-caption")
                && self.styles[node].display != Display::None
                && !matches!(self.styles[node].position, Position::Absolute | Position::Fixed))
            .collect();
        let mut minimum = 0;
        for node in captions {
            let style = self.styles[node].clone();
            // Intrinsic percentage margins have no definite reference here.
            let margin = self.edges(style.margin, 0, &style, true);
            let width = self.intrinsic(node, depth + 1).minimum
                .saturating_add(margin[1]).saturating_add(margin[3])
                .clamp(0, MAX_WIDTH);
            minimum = minimum.max(width);
        }
        minimum
    }

    fn caption_grid_parent(&self, node: usize) -> Option<usize> {
        if self.styles[node].display_alias != Some("table-caption") { return None; }
        self.parents[node].filter(|&parent| self.styles[parent].display == Display::Table)
    }

    fn table_captions(
        &mut self, index: usize, style: &Style, link: Option<usize>, depth: usize,
        x: i32, y: i32, width: i32, bottom: bool,
    ) -> i32 {
        // Reuse the row collector's visit bound. Keep all admitted captions in
        // source order, including ones occurring after rows, without DOM edits.
        let captions: Vec<_> = self.layout_children(index).iter().copied()
            .take(table_rows::MAX_TABLE_VISITS)
            .filter(|&node| self.styles[node].display_alias == Some("table-caption")
                && self.styles[node].caption_bottom == bottom)
            .collect();
        if captions.is_empty() { return y; }
        let metrics = self.line_metrics(style);
        let previous = std::mem::replace(&mut self.flow,
            Flow::new(x, x.saturating_add(width), y, style.align, style.white_space, metrics));
        for node in captions {
            if self.finished() { break; }
            self.walk(node, link, depth + 1);
            self.finish_line(false, 0);
        }
        let bottom = self.flow.y;
        self.flow = previous;
        bottom
    }

    fn table_columns(&mut self, rows: &[TableRow], depth: usize) -> Vec<(i32, i32, f32, bool)> {
        let mut columns =
            vec![(0, 0, 0.0f32, false); rows.iter().map(|row| row.cells.len()).max().unwrap_or(0)];
        for row in rows {
            for (column, &node) in row.cells.iter().enumerate() {
                let intrinsic = self.intrinsic(node, depth + 1);
                columns[column].0 = columns[column].0.max(intrinsic.minimum);
                columns[column].1 = columns[column].1.max(intrinsic.preferred);
                // Constrainedness belongs to the column: any originating
                // non-spanning cell can supply a non-auto, non-percent width.
                columns[column].3 |= !matches!(self.styles[node].width,
                    Length::Auto | Length::Percent(_));
                if let Length::Percent(percent) = self.styles[node].width {
                    columns[column].2 = columns[column].2.max((percent / 100.0).clamp(0.0, 1.0));
                }
            }
        }
        columns
    }

    /// A separate-border table subset: shared non-spanning columns, intrinsic
    /// widths, percentage hints and one paint pass per cell. Consecutive cells
    /// may generate an anonymous row. Span resolution, collapsed borders and
    /// anonymous cells around ordinary non-table children remain unsupported.
    fn table(
        &mut self,
        index: usize,
        style: &Style,
        link: Option<usize>,
        depth: usize,
        width: i32,
    ) {
        let rows = self.table_rows(index);
        if rows.is_empty() {
            for &child in self.layout_children(index) {
                if self.styles[child].display_alias != Some("table-caption") {
                    self.walk(child, link, depth + 1);
                }
            }
            return;
        }
        let columns = self.table_columns(&rows, depth);
        let gaps = style
            .border_spacing
            .map(|v| self.length(v, 0, style).unwrap_or(0).max(0));
        let edges = gaps[0] * (columns.len() as i32 + 1);
        let room = (width - edges).max(0);
        let minimum = columns.iter().map(|col| col.0).sum::<i32>();
        let mut widths: Vec<_> = columns.iter().map(|col| col.0).collect();
        let mut spare = (room - minimum).max(0);
        // Grow through the admitted minimum, percentage, specified and
        // maximum guesses in order. Only adjacent guesses interpolate;
        // automatic preferred content cannot compete with an earlier stage.
        let mut desired = vec![0; columns.len()];
        for stage in 0..3 {
            if spare == 0 { break; }
            for ((want, &(minimum, preferred, percent, constrained)), &used)
                in desired.iter_mut().zip(&columns).zip(&widths)
            {
                let target = if percent > 0.0 {
                    minimum.max((room as f32 * percent).round() as i32)
                } else if stage == 2 || (stage == 1 && constrained) {
                    minimum.max(preferred)
                } else { minimum };
                *want = target.saturating_sub(used).max(0);
            }
            let total = desired.iter().map(|&n| i64::from(n)).sum::<i64>();
            if total == 0 { continue; }
            let allot = spare.min(total.min(i64::from(MAX_HEIGHT)) as i32);
            let (mut cumulative, mut assigned) = (0i64, 0i32);
            for (&want, used) in desired.iter().zip(&mut widths) {
                cumulative += i64::from(want);
                let next = (i64::from(allot) * cumulative / total) as i32;
                if want > 0 { *used += next - assigned; }
                assigned = next;
            }
            spare -= assigned;
        }
        if spare > 0 && !widths.is_empty() {
            // This stage starts after admitted preferred demands are met.
            // Every column here has an originating cell; column-box-only
            // tracks and fixed-mode sizing remain outside this subset.
            let class = |col: &(i32, i32, f32, bool)| {
                if !col.3 && col.2 == 0.0 { if col.1 > 0 { 0 } else { 1 } }
                else if col.2 == 0.0 && col.1 > 0 { 2 }
                else if col.2 > 0.0 { 3 } else { 4 }
            };
            let priority = columns.iter().map(class).min().unwrap_or(4);
            let weight = |col: &(i32, i32, f32, bool)| -> f64 {
                if class(col) != priority { 0.0 }
                else { match priority { 0 | 2 => f64::from(col.1),
                    3 => f64::from(col.2), _ => 1.0 } }
            };
            let total: f64 = columns.iter().map(weight).sum();
            let (mut cumulative, mut assigned) = (0.0, 0);
            for (col, used) in columns.iter().zip(&mut widths) {
                let share = weight(col);
                if share == 0.0 { continue; }
                cumulative += share;
                // Cumulative rounding preserves the exact available sum and
                // leaves non-recipients unchanged, including zero-width tracks.
                let next = if cumulative >= total { spare } else {
                    ((f64::from(spare) * cumulative / total).round() as i32)
                        .clamp(assigned, spare)
                };
                *used += next - assigned;
                assigned = next;
            }
        }
        let left = self.flow.left;
        self.flow.y = self.flow.y.saturating_add(gaps[1]).min(MAX_HEIGHT);
        let row_width = (width - 2 * gaps[0]).max(0);
        let mut group_extents: HashMap<usize, (i32, i32)> = HashMap::new();
        for row in rows {
            if self.finished() {
                break;
            }
            self.visits += 1;
            let top = self.flow.y;
            let start = self.mark();
            let row_style = row.node.map(|node| self.styles[node].clone());
            // Internal backgrounds cover originating cells, not the spacing
            // or missing-cell slots. Emit lower layers before any cell paint,
            // then give each fragment the final shared row height.
            let mut layers = Vec::new();
            let mut ancestor = Some(row.parent);
            for _ in 0..MAX_DEPTH {
                let Some(parent) = ancestor else { break };
                if parent == index { break; }
                if self.styles[parent].display == Display::TableRowGroup {
                    if let Some(color) = self.styles[parent].background {
                        layers.push((parent, color));
                    }
                }
                ancestor = self.parents[parent];
            }
            layers.reverse();
            if let Some(node) = row.node {
                if let Some(color) = self.styles[node].background {
                    layers.push((node, color));
                }
            }
            let mut backgrounds = Vec::new();
            for (node, color) in layers {
                let mut x = left + gaps[0];
                for &cell_width in widths.iter().take(row.cells.len()) {
                    if let Some(item) = self.rect_for(node, x, top, cell_width, 0, color) {
                        backgrounds.push((item, x, cell_width));
                    }
                    x = x.saturating_add(cell_width + gaps[0])
                        .clamp(-MAX_HEIGHT, MAX_HEIGHT);
                }
            }
            if let Some(node) = row.node {
                if let Some(id) = self.anchor_label(node) {
                    self.anchor(node, id, top);
                }
            }
            let mut height = row_style.as_ref()
                .and_then(|style| self.length(style.height, 0, style))
                .unwrap_or(0)
                .max(0);
            let mut placed = Vec::new();
            let mut x = left + gaps[0];
            for (column, node) in row.cells.into_iter().enumerate() {
                let original = self.styles[node].clone();
                let padding = self.edges(original.padding, width, &original, false);
                let border = self.border(&original, width);
                let horizontal = padding[1] + padding[3] + border[1] + border[3];
                let mut used = (*original).clone();
                used.display = if used.display==Display::InlineFlex {Display::Flex}else{Display::Block};
                used.margin = [Length::Px(0.0); 4];
                used.width = Length::Px((widths[column] - horizontal).max(0) as f32 / self.zoom);
                used.min_width = Length::Auto;
                used.max_width = None;
                used.border_box = false;
                used.legacy_align = None;
                used.padding = padding.map(|n| Length::Px(n as f32 / self.zoom));
                used.border_width = border.map(|n| Length::Px(n as f32 / self.zoom));
                let vertical = padding[0] + padding[2] + border[0] + border[2];
                used.height = self
                    .dimension(original.height, None, &original, vertical)
                    .map(|n| Length::Px(n as f32 / self.zoom))
                    .unwrap_or(Length::Auto);
                used.min_height = self
                    .dimension(original.min_height, None, &original, vertical)
                    .map(|n| Length::Px(n as f32 / self.zoom))
                    .unwrap_or(Length::Auto);
                used.max_height = original
                    .max_height
                    .and_then(|n| self.dimension(n, None, &original, vertical))
                    .map(|n| Length::Px(n as f32 / self.zoom));
                let minimum_line_height = self.line_metrics(&used);
                let prior = std::mem::replace(
                    &mut self.flow,
                    Flow::new(
                        x,
                        x + widths[column].max(1),
                        top,
                        used.align,
                        used.white_space,
                        minimum_line_height,
                    ),
                );
                self.styles[node] = std::rc::Rc::new(used);
                self.walk(node, link, depth + 2);
                self.finish_line(false, 0);
                // Cell height is a content minimum, not a clipping block height.
                // Include nested table wrappers (and their bottom captions) in
                // the shared row before stretching cell decorations.
                let natural = self.boxes[node].as_ref()
                    .map_or(0, |b| b.natural_height.saturating_add(vertical));
                let cell_height = (self.flow.y - top).max(natural).max(0);
                self.styles[node] = original;
                self.flow = prior;
                height = height.max(cell_height);
                placed.push((node, cell_height, vertical));
                x = x
                    .saturating_add(widths[column] + gaps[0])
                    .clamp(-MAX_HEIGHT, MAX_HEIGHT);
            }
            for (node, cell_height, vertical) in placed {
                let alignment = self
                    .doc
                    .attr(node, "valign")
                    .or_else(|| row.node.and_then(|row| self.doc.attr(row, "valign")))
                    .unwrap_or("middle");
                let extra = (height - cell_height).max(0);
                let offset = if alignment.eq_ignore_ascii_case("bottom") {
                    extra
                } else if alignment.eq_ignore_ascii_case("middle") {
                    extra / 2
                } else {
                    0
                };
                // Stretch only the cell's border/background; its contents keep
                // their measured height and move together for vertical alignment.
                if let Some(mut content) = self.spans[node] {
                    if let Some(record) = &self.boxes[node] {
                        content.start.items += usize::from(record.background.is_some())
                            + usize::from(record.background_image.is_some())
                            + record.borders.iter().filter(|n| n.is_some()).count()
                            + usize::from(record.hit_box.is_some());
                        content.end.boxes =
                            content.end.boxes.saturating_sub(1).max(content.start.boxes);
                        if self.anchor_label(node).is_some() {
                            content.start.anchors += 1;
                        }
                        self.move_span(content, 0, offset);
                    }
                    self.resize_box(node, (height - vertical).max(0), depth + 1);
                }
            }
            for (item, x, cell_width) in backgrounds {
                self.set_rect(item, x, top, cell_width, height);
            }
            if let Some(node) = row.node {
                self.spans[node] = Some(Span {
                    start,
                    end: self.mark(),
                });
                if row_style.as_ref().is_some_and(|style| style.position == Position::Relative) {
                    self.relatives.push(node);
                }
                self.layout.client_boxes[node] = Some(ClientBox {
                    width: row_width,
                    height,
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                    padding: [0; 4],
                });
            }
            // Group geometry spans its rows, independently of the cell-area
            // background fragments. Include spacing between those rows but not
            // the gaps to adjacent groups. Stop at this table so nested tables
            // cannot contribute their own rows to an outer group's bounds.
            let mut ancestor = Some(row.parent);
            for _ in 0..MAX_DEPTH {
                let Some(parent) = ancestor else { break };
                if parent == index {
                    break;
                }
                if self.styles[parent].display == Display::TableRowGroup {
                    let extent = group_extents.entry(parent).or_insert((top, top + height));
                    extent.0 = extent.0.min(top);
                    extent.1 = extent.1.max(top + height);
                }
                ancestor = self.parents[parent];
            }
            self.flow.y = top
                .saturating_add(height)
                .saturating_add(gaps[1])
                .min(MAX_HEIGHT);
            self.flow.x = left;
        }
        for (node, (top, bottom)) in group_extents {
            self.layout.client_boxes[node] = Some(ClientBox {
                width: row_width,
                height: (bottom - top).max(0),
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
                padding: [0; 4],
            });
        }
    }

    fn mark(&self) -> Mark {
        Mark {
            runs: self.layout.runs.len(),
            items: self.layout.items.len(),
            atoms: self.atoms.len(),
            controls: self.layout.controls.len(),
            anchors: self.layout.anchors.len(),
            boxes: self.placed_boxes.len(),
            pending: self.pending.len(),
            decorations: self.decorations.len(),
        }
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            mark: self.mark(),
            targets: self.layout.targets.len(),
            relatives: self.relatives.len(),
            inline_texts: self.text_inline_boxes.len(),
            line_number: self.line_number,
            line_completions: self.line_completions,
            visits: self.visits,
            separator: self.pending_separator,
            inline_unforced: self.last_inline_unforced,
            lists: self.lists.clone(),
        }
    }

    /// The nodes that can hold output of `roots`, and the cost of laying them
    /// out again: every node and byte of text that another pass would read.
    /// `None` when the page's remaining budget cannot pay for it.
    fn relayout_nodes(&self, roots: Vec<usize>) -> Option<(Vec<usize>, usize)> {
        let limit = self.flex_relayout;
        let (mut nodes, mut next) = (roots, 0);
        let mut cost = nodes.len();
        while let Some(&node) = nodes.get(next) {
            next += 1;
            let node_data = &self.doc.nodes[node];
            let bytes = match &node_data.kind {
                NodeKind::Text(text) | NodeKind::Cdata(text) => text.len(),
                NodeKind::Element { attrs, .. } => attrs.iter().map(|attr| attr.value.render_projection().len()).sum(),
                _ => 0,
            };
            cost += bytes / RELAYOUT_BYTES_PER_UNIT;
            // Hidden subtrees are skipped by layout and never hold output.
            let children: &[usize] = if self.styles[node].display == Display::None { &[] } else { &node_data.children };
            cost += children.len();
            if cost > limit { return None; }
            nodes.extend(children.iter().copied().filter(|&child| child < self.boxes.len()));
        }
        (cost <= limit).then_some((nodes, cost))
    }

    /// Discard everything laid out since `checkpoint`. Every record that can
    /// index the released storage is released with it: those of `nodes`, which
    /// own all of that output, and of the container's own items. Whatever stops
    /// a later pass early then finds no output instead of stale output. Work,
    /// grid and interruption budgets stay spent.
    fn rewind(&mut self, checkpoint: &Checkpoint, nodes: &[usize], group: &mut FlexGroup) {
        let mark = checkpoint.mark;
        self.layout.runs.truncate(mark.runs);
        self.run_nodes.truncate(mark.runs);
        self.layout.items.truncate(mark.items);
        self.atoms.truncate(mark.atoms);
        self.layout.controls.truncate(mark.controls);
        self.layout.anchors.truncate(mark.anchors);
        self.layout.anchor_nodes.truncate(mark.anchors);
        self.placed_boxes.truncate(mark.boxes);
        self.pending.truncate(mark.pending);
        self.decorations.truncate(mark.decorations);
        self.layout.targets.truncate(checkpoint.targets);
        self.layout.target_nodes.truncate(checkpoint.targets);
        self.relatives.truncate(checkpoint.relatives);
        self.text_inline_boxes.truncate(checkpoint.inline_texts);
        self.line_number = checkpoint.line_number;
        self.line_completions = checkpoint.line_completions;
        self.visits = checkpoint.visits;
        self.pending_separator = checkpoint.separator;
        self.last_inline_unforced = checkpoint.inline_unforced;
        self.lists.clone_from(&checkpoint.lists);
        for item in &mut group.items {
            (item.x, item.y, item.span) = (0, 0, None);
        }
        for &node in nodes {
            self.boxes[node] = None;
            self.spans[node] = None;
            self.inline_boxes[node] = false;
            self.layout.client_boxes[node] = None;
            self.used_margins.remove(&node);
        }
    }

    fn move_span(&mut self, span: Span, dx: i32, dy: i32) {
        let shift = |n: &mut i32, delta: i32| {
            *n = n.saturating_add(delta).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        };
        for run in &mut self.layout.runs[span.start.runs..span.end.runs] {
            shift(&mut run.x, dx);
            shift(&mut run.y, dy);
        }
        for item in &mut self.layout.items[span.start.items..span.end.items] {
            match item {
                PaintItem::Rect { x, y, .. }
                | PaintItem::RoundedRect { x, y, .. }
                | PaintItem::Background { x, y, .. }
                | PaintItem::Image { x, y, .. }
                | PaintItem::HitBox { x, y, .. } => {
                    shift(x, dx);
                    shift(y, dy);
                }
                _ => {}
            }
        }
        for atom in &mut self.atoms[span.start.atoms..span.end.atoms] {
            shift(&mut atom.x, dx);
            shift(&mut atom.y, dy);
        }
        for control in &mut self.layout.controls[span.start.controls..span.end.controls] {
            shift(&mut control.x, dx);
            shift(&mut control.y, dy);
        }
        for (_, y) in &mut self.layout.anchors[span.start.anchors..span.end.anchors] {
            shift(y, dy);
        }
        for &node in &self.placed_boxes[span.start.boxes..span.end.boxes] {
            if let Some(record) = &mut self.boxes[node] {
                shift(&mut record.x, dx);
                shift(&mut record.y, dy);
            }
        }
        for pending in &mut self.pending[span.start.pending..span.end.pending] {
            shift(&mut pending.x, dx);
            shift(&mut pending.y, dy);
        }
        for decoration in &mut self.decorations[span.start.decorations..span.end.decorations] {
            for item in &mut decoration.items {
                if let PaintItem::Rect { x, y, .. } | PaintItem::RoundedRect { x, y, .. }
                    | PaintItem::HitBox { x, y, .. } = item {
                    shift(x, dx);
                    shift(y, dy);
                }
            }
        }
    }

    fn collapsed_text_intrinsic(&self, text: &str, style: &Style) -> Intrinsic {
        self.collapsed_text_inline_intrinsic(text, style).0
    }

    fn collapsed_text_inline_intrinsic(&self, text: &str, style: &Style) -> (Intrinsic, IntrinsicInline) {
        // Keep the font's one-million-character shaping ceiling across the
        // complete text node, rather than restarting it for every word.
        let text = if text.len() > crate::text::MAX_SHAPED_CHARACTERS {
            let end = text.char_indices()
                .nth(crate::text::MAX_SHAPED_CHARACTERS)
                .map_or(text.len(), |(end, _)| end);
            &text[..end]
        } else {
            text
        };
        let advance = self.space_width(style);
        let space = self.collapsed_space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        let letter = self.letter_spacing(style);
        let font = self.font_spec(style);
        let (mut preferred, mut minimum) = (0i32, 0i32);
        let emergency = style.overflow_wrap == css::OverflowWrap::Anywhere && style.overflow_wrap.enabled(style.white_space);
        let mut inline = IntrinsicInline { leading_space_width: space, trailing_space_width: space, leading_space_letter: Some(letter), trailing_space_letter: Some(letter), ascii_word: !emergency && !text.is_empty() && text.chars().all(collapsed_word_character), ..IntrinsicInline::default() };
        let mut first_line = true;
        // Shape each collapsed word independently, as word() does during layout.
        // Keep the original whole-node shaping ceiling above across all lines.
        for line in text.split_inclusive(|c| matches!(style.white_space, WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap) && matches!(c, '\r' | '\n')) {
            let (mut line_width, mut seen_word) = (0i32, false);
            let mut line_last = None;
            inline.ascii_tail = 0;
            for word in line.split_ascii_whitespace() {
                let width = if letter != 0 { self.spaced_shape(word, style, spacing).map_or(0, |shape| shape.width()) } else { font.as_ref().map_or_else(
                    || {
                        let base = (word.chars().count().min(MAX_HEIGHT as usize) as i32).saturating_mul(advance);
                        if spacing == 0 { base } else {
                            let separators = word.chars().take(MAX_HEIGHT as usize).filter(|&c| crate::text::is_word_separator(c)).count() as i32;
                            base.min(MAX_HEIGHT).saturating_add(separators.saturating_mul(spacing).clamp(-MAX_HEIGHT, MAX_HEIGHT)).clamp(-MAX_HEIGHT, MAX_HEIGHT)
                        }
                    },
                    |font| font.measure_word_spaced(word, spacing),
                ) };
                let first = self.letter_edge(word.chars().next(), style);
                let last = self.letter_edge(word.chars().next_back(), style);
                if first_line && !seen_word { inline.first_letter = first; }
                let units = word.chars().all(collapsed_word_character);
                let ascii_word = units && !emergency;
                if first_line && !seen_word && !line.starts_with([' ', '\t', '\u{000c}', '\r', '\n']) {
                    inline.ascii_head = if ascii_word { width.min(MAX_WIDTH) } else { 0 };
                }
                inline.ascii_tail = if ascii_word { width.min(MAX_WIDTH) } else { 0 };
                if seen_word { line_width = line_width.saturating_add(space)
                    .saturating_add(letter_average(line_last, Some(letter)))
                    .saturating_add(letter_average(Some(letter), first)); }
                line_width = line_width.saturating_add(width);
                line_last = last;
                minimum = minimum.max(if emergency && units { self.ascii_unit_minimum(word, style) } else { width });
                seen_word = true;
            }
            if first_line {
                inline.first = line_width.min(MAX_WIDTH);
                inline.first_content = seen_word;
                inline.leading_space = line.starts_with([' ', '\t', '\u{000c}', '\r', '\n']);
                first_line = false;
            }
            let forced = matches!(style.white_space, WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap) && line.ends_with(['\r', '\n']);
            if inline.breaks && forced { inline.middle = inline.middle.max(line_width.min(MAX_WIDTH)); }
            inline.breaks |= forced;
            inline.last_content = !forced && seen_word;
            inline.last_letter = if forced { None } else { line_last };
            inline.last = if forced { 0 } else { line_width.min(MAX_WIDTH) };
            inline.trailing_space = !forced && line.ends_with([' ', '\t', '\u{000c}', '\r', '\n']);
            if forced || inline.trailing_space { inline.ascii_tail = 0; }
            preferred = preferred.max(line_width);
        }
        let preferred = preferred.min(MAX_WIDTH);
        (Intrinsic {
            preferred,
            minimum: if matches!(style.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap) { preferred } else { minimum.min(MAX_WIDTH) },
        }, inline)
    }

    /// Intrinsic widths are cached once per node. This is a bounded approximation
    /// to CSS min/max-content using the renderer's fonts and supported boxes.
    fn intrinsic(&mut self, node: usize, depth: usize) -> Intrinsic {
        if depth > MAX_DEPTH || self.measure_visits >= 40_000 {
            if self.grid_budget.measuring { self.grid_budget.measurement_complete = false; }
            return Intrinsic::default();
        }
        if matches!(self.doc.nodes[node].kind, NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentFragment) { return Intrinsic::default(); }
        if let Some(value) = self.intrinsics[node] {
            return value;
        }
        if self.grid_budget.measuring && (!self.grid_budget.measurement_complete || !self.grid_intrinsic_cost(node)) {
            self.grid_budget.measurement_complete = false;
            return Intrinsic::default();
        }
        self.measure_visits += 1;
        let style = self.styles[node].clone();
        if style.display == Display::None || forms::kind(self.doc, node) == Some(Kind::Hidden) {
            return Intrinsic::default();
        }
        let mut inline_info = None;
        let mut value = match &self.doc.nodes[node].kind {
            NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentFragment | NodeKind::DocumentType(_) => Intrinsic::default(),
            NodeKind::Text(text) | NodeKind::Cdata(text) if matches!(style.white_space, WhiteSpace::Normal | WhiteSpace::NoWrap | WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap) => {
                let (value, inline) = self.collapsed_text_inline_intrinsic(text, &style);
                inline_info = Some(inline);
                value
            }
            NodeKind::Text(text) | NodeKind::Cdata(text) => {
                let has_tabs = text.contains('\t');
                let tab_space = if has_tabs { self.tab_space_width(node, &style) } else { 0 };
                let advance = self.space_width(&style);
                let spacing = self.preserved_word_spacing(text, &style);
                let letter = self.letter_spacing(&style);
                let mut previous_letter = false;
                let mut minimum_letter = false;
                let font = self.font_spec(&style);
                let shaped = font.as_ref().map(|font| font.shape(text).with_word_spacing(spacing));
                // Preferred sizing matches uninterrupted native preserved placement
                // continuously, restarting at forced breaks, tabs and bounded
                // run boundaries. Retain the
                // existing minimum-content producer and whole-node ceiling.
                let ascii = text.is_ascii();
                let bounded_wrap = matches!(style.white_space, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces) && preserved_word_text(text);
                let emergency = style.overflow_wrap == css::OverflowWrap::Anywhere && style.overflow_wrap.enabled(style.white_space)
                    && (ascii || bounded_wrap) && text.split_ascii_whitespace().all(|word| word.chars().all(collapsed_word_character));
                let mut ascii_word = !emergency && !text.is_empty();
                let pre_wrap_ascii = bounded_wrap && style.white_space == WhiteSpace::PreWrap;
                let mut break_spaces_ascii = bounded_wrap && style.white_space == WhiteSpace::BreakSpaces;
                let (mut ascii_head, mut ascii_fragment_width) = (0i32, 0i32);
                let mut ascii_head_tab = None;
                let mut tabs = 0u8;
                let mut preferred_tab = None;
                let mut first_preferred_tab = None;
                let mut first_tab_free = false;
                let mut native_formfeed_seen = false;
                // Bitmap fallback uses the same fixed advance for every Unicode
                // scalar, so its tab phases share the existing ASCII summaries.
                let native_preserved = matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap);
                let mut preferred_tab_allowed = native_preserved;
                let (mut ascii_head_open, mut ascii_fragment) = (true, true);
                let mut pen = crate::text::Pen::default();
                let (mut segment_width, mut segment_bytes) = (0i32, 0usize);
                let (mut line, mut word, mut longest, mut preferred) =
                    (0i32, 0i32, 0i32, 0i32);
                let mut first_line = None;
                let mut first_line_content = false;
                let mut line_content = false;
                let mut middle = 0;
                for (i, character) in text.chars().enumerate() {
                    let unit = crate::text::letter_unit(character);
                    let letter_pair = if previous_letter && unit { letter } else { 0 };
                    previous_letter = unit;
                    if character == '\t' { tabs = (tabs + 1).min(2); }
                    ascii_word &= if bounded_wrap { collapsed_word_character(character) } else { character.is_ascii() && ascii_word_byte(character as u8) };
                    if character == '\u{000c}' {
                        break_spaces_ascii = false;
                        // Preferred native measurement uses the same formfeed
                        // pen advance as uninterrupted preserved placement.
                        // Minimum boundaries and Unicode soft wraps stay separate.
                        native_formfeed_seen |= font.is_some();
                    }
                    // Reuse the same metrics for the existing word and placed
                    // tab consumers, and retain the first tab's local prefix.
                    let tab = if preferred_tab_allowed && character == '\t' {
                        Some(self.tab_metrics(&style, tab_space))
                    } else { None };
                    if character == '\t' {
                        if tabs == 1 { preferred_tab = tab.map(|tab| (line, tab)); }
                        else if let (Some((_, first)), Some(tab)) = (preferred_tab, tab) {
                            if first.interval == 0 && tab.interval != 0 {
                                preferred_tab = Some((line, tab));
                            } else { preferred_tab_allowed &= first.preserves_phase(tab); }
                        }
                    }
                    let head_tab = if break_spaces_ascii && ascii_head_open && ascii_fragment { tab } else { None };
                    if head_tab.is_some() { ascii_head_tab = head_tab; }
                    let attach_head_space = break_spaces_ascii && ascii_head_open
                        && ascii_fragment && character == ' ';
                    if (pre_wrap_ascii || break_spaces_ascii) && matches!(character, ' ' | '\t' | '\u{000c}' | '\r' | '\n') {
                        if ascii_head_open {
                            ascii_head = if ascii_fragment { ascii_fragment_width } else { 0 };
                            ascii_head_open = false;
                        }
                        ascii_fragment_width = 0;
                        ascii_fragment = true;
                    }
                    // Keep precise native Unicode metadata within the existing
                    // whole-node shaping ceiling. Placement chunks by UTF8 bytes.
                    if (!ascii || native_formfeed_seen) && font.is_some() && i >= crate::text::MAX_SHAPED_CHARACTERS {
                        preferred_tab_allowed = false;
                    }
                    if bounded_wrap && segment_bytes + character.len_utf8() > 4_096 {
                        pen = crate::text::Pen::default();
                        segment_width = 0;
                        segment_bytes = 0;
                    }
                    let metric_width = if (ascii || native_preserved) && i < crate::text::MAX_SHAPED_CHARACTERS
                        && !matches!(character, '\r' | '\n' | '\t') {
                        font.as_ref().map(|font| {
                            let next = font.advance_pen_spaced(&mut pen, character, spacing);
                            let delta = next - segment_width;
                            segment_width = next;
                            segment_bytes += character.len_utf8();
                            delta
                        })
                    } else { None };
                    if matches!(character, '\r' | '\n' | '\t') || segment_bytes >= 4_096 {
                        pen = crate::text::Pen::default();
                        segment_width = 0;
                        segment_bytes = 0;
                    }
                    if !matches!(character, '\r' | '\n') { line_content = true; }
                    if matches!(character, '\r' | '\n') {
                        if first_line.is_none() { first_tab_free = tabs == 0 && preferred_tab_allowed; first_preferred_tab = if preferred_tab_allowed { preferred_tab } else { None }; first_line = Some(line); first_line_content = line_content; }
                        else { middle = middle.max(line); }
                        longest = longest.max(word);
                        preferred = preferred.max(line);
                        line = 0;
                        word = 0;
                        minimum_letter = false;
                        line_content = false;
                    } else if matches!(character, ' ' | '\t' | '\u{000c}') {
                        if style.white_space == WhiteSpace::BreakSpaces {
                            // A break follows each preserved space/tab, so the
                            // character still belongs to the preceding unbroken
                            // minimum-content fragment. Tab stops start anew
                            // when that fragment moves to its own line.
                            // Emergency units may also break before the retained gap.
                            let gap = if character == '\t' { tab.map_or_else(|| self.tab_advance(if emergency { 0 } else { word }, &style, tab_space), |tab| tab.advance(if emergency { 0 } else { word })) } else { advance.saturating_add(if character == ' ' { spacing } else { 0 }).saturating_add(if !emergency && minimum_letter && unit { letter } else { 0 }) };
                            longest = longest.max(if emergency { word.max(gap) } else { word.saturating_add(gap) });
                        } else {
                            longest = longest.max(word);
                        }
                        word = 0;
                        minimum_letter = false;
                        let placed_gap = if character == '\t' {
                            tab.map_or_else(|| self.tab_advance(line, &style, tab_space), |tab| tab.advance(line))
                        } else {
                            metric_width.unwrap_or(advance.saturating_add(if character == ' ' { spacing } else { 0 })).saturating_add(letter_pair)
                        };
                        line = line.saturating_add(placed_gap);
                        // Break-spaces can wrap after this space, so its
                        // advance belongs to the preceding boundary fragment.
                        if attach_head_space { ascii_head = ascii_head.saturating_add(placed_gap); }
                    } else {
                        let width = shaped
                            .as_ref()
                            .map_or_else(|| advance.saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }), |shape| shape.x(i + 1) - shape.x(i));
                        let placed_width = metric_width.unwrap_or(width).saturating_add(letter_pair);
                        line = line.saturating_add(placed_width);
                        if emergency && collapsed_word_character(character) {
                            longest = longest.max(word);
                            let mut buffer = [0; 4];
                            word = font.as_ref().map_or_else(|| advance.saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }), |font| font.measure_word_spaced(character.encode_utf8(&mut buffer), spacing));
                        } else { word = word.saturating_add(if bounded_wrap { metric_width.unwrap_or(width) } else { width }).saturating_add(if minimum_letter && unit { letter } else { 0 }); }
                        let fragment_width = placed_width.saturating_sub(if minimum_letter { 0 } else { letter_pair });
                        minimum_letter = unit;
                        if pre_wrap_ascii || break_spaces_ascii {
                            ascii_fragment &= collapsed_word_character(character);
                            ascii_fragment_width = ascii_fragment_width.saturating_add(fragment_width);
                        }
                    }
                }
                preferred = preferred.max(line).min(MAX_WIDTH);
                let ascii_boundaries = !emergency && (pre_wrap_ascii || break_spaces_ascii);
                if ascii_boundaries && ascii_head_open && ascii_fragment { ascii_head = ascii_fragment_width; }
                if !ascii_boundaries { ascii_head = 0; ascii_head_tab = None; }
                // First-line metadata was validated at its forced break;
                // ineligible later lines cannot erase that captured phase.
                if !preferred_tab_allowed || first_line.is_some() { preferred_tab = None; }
                let ascii_tail = if ascii_boundaries && ascii_fragment { ascii_fragment_width } else { 0 };
                if emergency { ascii_head = 0; ascii_head_tab = None; }
                // Preserved whitespace is already part of each fragment width;
                // it never becomes a collapsed pending gap. Only first/last
                // lines join adjacent inline contributions.
                inline_info = Some(IntrinsicInline {
                    first: first_line.unwrap_or(line).clamp(0, MAX_WIDTH),
                    last: line.clamp(0, MAX_WIDTH),
                    breaks: first_line.is_some(),
                    leading_space: false,
                    trailing_space: false,
                    leading_space_width: 0,
                    trailing_space_width: 0,
                    first_letter: self.letter_edge(text.chars().next(), &style),
                    last_letter: self.letter_edge(text.chars().next_back(), &style),
                    leading_space_letter: None,
                    trailing_space_letter: None,
                    first_content: if first_line.is_some() { first_line_content } else { line_content },
                    last_content: line_content,
                    middle: middle.clamp(0, MAX_WIDTH),
                    ascii_word,
                    ascii_head: if ascii_word { line.clamp(0, MAX_WIDTH) } else { ascii_head.clamp(0, MAX_WIDTH) },
                    ascii_head_tab,
                    tabs,
                    preferred_tab,
                    first_preferred_tab,
                    first_tab_free,
                    ascii_tail: if ascii_word { line.clamp(0, MAX_WIDTH) } else { ascii_tail.clamp(0, MAX_WIDTH) },
                });
                Intrinsic {
                    preferred,
                    minimum: if matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::BreakSpacesNoWrap) {
                        preferred
                    } else {
                        longest.max(word).min(preferred)
                    },
                }
            }
            NodeKind::Element { .. } if style.skip_contents => Intrinsic::default(),
            NodeKind::Element { tag, .. } if tag == "img" || self.video(node) || self.canvas(node) || self.vector(node) || self.loaded_image_control(node) => {
                let width = if self.math(node) { self.formula(node).width } else if self.canvas(node) {
                    let mut intrinsic_style = (*style).clone();
                    if intrinsic_style.width.has_percentage() {
                        intrinsic_style.width = Length::Auto;
                    }
                    self.image_dimensions(node, &intrinsic_style, 0, None).0
                } else if tag != "img" && !self.video(node) && !self.inline_svg(node) {
                    let mut intrinsic_style = (*style).clone();
                    if intrinsic_style.width.has_percentage() {
                        intrinsic_style.width = Length::Auto;
                    }
                    if intrinsic_style.max_width.is_some_and(Length::has_percentage) {
                        intrinsic_style.max_width = None;
                    }
                    self.image_control_dimensions(node, &intrinsic_style, 0, None).0
                } else if tag == "img" && self.image_sizes.contains_key(&node)
                    && (style.width == Length::Auto || style.width.has_percentage())
                    && !style.height.has_percentage()
                    && self.length(style.height, 0, &style).is_some() {
                    // A definite height transfers the decoded image's ratio to
                    // its automatic width before flex or shrink-to-fit sizing.
                    // Percentage widths have no containing block at this stage.
                    let mut intrinsic_style = (*style).clone();
                    intrinsic_style.width = Length::Auto;
                    if intrinsic_style.max_width.is_some_and(Length::has_percentage) {
                        intrinsic_style.max_width = None;
                    }
                    self.image_dimensions(node, &intrinsic_style, 0, None).0
                } else {
                    self.doc
                        .attr(node, "width")
                        .and_then(|s| s.parse::<f32>().ok())
                        .filter(|n| n.is_finite() && *n >= 0.0)
                        .map(|n| (n * self.zoom).round() as i32)
                        .or_else(|| {
                            self.image_sizes
                                .get(&node)
                                .map(|(w, _)| (*w as f32 * self.zoom).round() as i32)
                        })
                        .unwrap_or_else(|| {
                            ((self
                                .doc
                                .attr(node, "alt")
                                .unwrap_or("Image")
                                .chars()
                                .count()
                                .min(40) as i32)
                                * GLYPH_ADVANCE
                                * self.scale(&style)
                                + 20)
                                .clamp(64, 360)
                        })
                };
                Intrinsic {
                    preferred: width.clamp(0, MAX_WIDTH),
                    minimum: width.clamp(0, MAX_WIDTH),
                }
            }
            NodeKind::Element { .. } => {
                if let Some(kind) = forms::kind(self.doc, node) {
                    let scale = self.scale(&style);
                    let width = if matches!(kind, Kind::Checkbox | Kind::Radio) {
                        (GLYPH_HEIGHT + 4) * scale
                    } else if matches!(kind, Kind::Text | Kind::TextArea) {
                        (if kind==Kind::TextArea{crate::decimal_number::html_positive_with_fallback(self.doc.attr(node,"cols").unwrap_or(""),20) as i32}else{self.doc.attr(node,"size").and_then(|s|s.parse::<i32>().ok()).filter(|n|*n>0).unwrap_or(20)}).clamp(1,200)
                            * self.text_width("0", &style).max(1)
                            + 12
                    } else {
                        self.text_width(
                            &forms::caption(self.doc, node, kind)
                                .chars()
                                .take(80)
                                .collect::<String>(),
                            &style,
                        )
                        .max(1)
                            + if kind == Kind::Select { 36 } else { 20 }
                    };
                    Intrinsic {
                        preferred: width,
                        minimum: width,
                    }
                } else if style.display == Display::Grid && style.grid_columns.tracks().is_some() {
                    match self.explicit_grid_intrinsic(node, &style, depth) {
                        Some(value) => value,
                        None => { self.grid_budget.measurement_complete = false; Intrinsic::default() }
                    }
                } else {
                    let row = style.display.flex_container()
                        && matches!(
                            style.flex_direction,
                            FlexDirection::Row | FlexDirection::RowReverse
                        );
                    let (mut line, mut preferred, mut minimum, mut count) =
                        (0i32, 0i32, 0i32, 0usize);
                    let mut all_ascii_word = !style.display.flex_container() && style.display != Display::Grid;
                    let mut has_ascii_word = false;
                    let (mut ascii_head, mut ascii_tail) = (0i32, 0i32);
                    let mut ascii_head_tab = None;
                    let mut tabs = 0u8;
                    let mut preferred_tab: Option<(i32, TabStop)> = None;
                    let mut first_preferred_tab = None;
                    let mut first_tab_free = false;
                    let mut preferred_tabs_compatible = true;
                    let mut tab_minimum = 0;
                    let mut ascii_head_open = true;
                    let mut first_line = None;
                    let mut first_line_content = false;
                    let mut line_content = false;
                    let mut middle = 0;
                    let mut pending_space = false;
                    let mut pending_space_width = 0;
                    let mut pending_space_letter = None;
                    let mut first_letter = None;
                    let mut last_letter = None;
                    let mut leading_space_letter = None;
                    let mut leading_space = false;
                    let mut leading_space_width = 0;
                    let mut started = false;
                    let mut collapsed_context = matches!(style.white_space, WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap);
                    for &child in self.layout_children(node) {
                        if self.styles[child].display == Display::None
                            || forms::kind(self.doc, child) == Some(Kind::Hidden)
                            || (matches!(
                                self.styles[child].position,
                                Position::Absolute | Position::Fixed
                            ) && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. }))
                        {
                            continue;
                        }
                        if matches!(style.display, Display::Flex | Display::InlineFlex | Display::Grid)
                            && matches!(&self.doc.nodes[child].kind, NodeKind::Text(text) | NodeKind::Cdata(text) if text.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{000c}')))
                        {
                            continue;
                        }
                        if matches!(&self.doc.nodes[child].kind, NodeKind::Element { tag, .. } if tag == "br")
                        {
                            if first_line.is_none() && preferred_tabs_compatible { first_preferred_tab = preferred_tab; first_tab_free = tabs == 0; }
                            tabs = 2;
                            preferred_tabs_compatible = false;
                            all_ascii_word = false;
                            ascii_head_open = false;
                            ascii_tail = 0;
                            if first_line.is_none() { first_line = Some(line); first_line_content = line_content; }
                            else { middle = middle.max(line); }
                            preferred = preferred.max(line);
                            line = 0;
                            pending_space = false;
                            last_letter = None;
                            line_content = false;
                            started = true;
                            continue;
                        }
                        let dimensions = self.intrinsic(child, depth + 1);
                        let child_style = &self.styles[child];
                        let margin =
                            if matches!(self.doc.nodes[child].kind, NodeKind::Element { .. }) {
                                self.edges(child_style.margin, 0, child_style, true)
                            } else {
                                [0; 4]
                            };
                        let dimensions=if row {
                            let padding=self.edges(child_style.padding,0,child_style,false);
                            let border=self.border(child_style,0);
                            let kind=forms::kind(self.doc,child);
                            let edges=if kind.is_some()&&!self.replaced_image(child){if native_button_padding(kind){padding[1]+padding[3]}else{0}}else{padding[1]+padding[3]+border[1]+border[3]};
                            let (base,min,max)=self.flex_main_limits(child_style,edges,(dimensions.preferred-edges).max(0),(dimensions.minimum-edges).max(0),true,None);
                            let contribution=|value:i32|{let mut value=f64::from((value-edges).max(0));if child_style.flex_grow==0.0{value=value.min(base);}if child_style.flex_shrink==0.0{value=value.max(base);} (value.clamp(min,max).ceil()as i32).saturating_add(edges)};
                            Intrinsic{preferred:contribution(dimensions.preferred),minimum:contribution(dimensions.minimum)}
                        } else if (style.display.flex_container() && style.flex_wrap
                                || !style.display.flex_container() && child_style.display.block_level())
                            && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. })
                            && self.dimension(child_style.width, None, child_style, 0).is_some() {
                            // A normal block's definite width contributes its
                            // constrained outer size even when its contents are
                            // empty, as does that of an item in wrapped columns.
                            // Other flex automatic minima keep the separate
                            // content-based calculation above; percentages stay
                            // indefinite during intrinsic sizing. Text inherits
                            // style values but does not own a definite block box.
                            Intrinsic { preferred: dimensions.preferred, minimum: dimensions.preferred }
                        } else { dimensions };
                        let outer = dimensions.preferred.saturating_add(margin[1] + margin[3]);
                        let mut child_min = dimensions.minimum.saturating_add(margin[1] + margin[3]);
                        if row {
                            tabs = 2;
                            preferred_tabs_compatible = false;
                            all_ascii_word = false;
                            ascii_head_open = false;
                            ascii_tail = 0;
                            preferred = preferred.saturating_add(outer);
                            minimum = if style.flex_wrap {
                                minimum.max(child_min)
                            } else {
                                minimum.saturating_add(child_min)
                            };
                            count += 1;
                        } else if style.display.flex_container()
                            || ((style.display == Display::Grid || child_style.display.block_level())
                                && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. }))
                        {
                            tabs = 2;
                            preferred_tabs_compatible = false;
                            all_ascii_word = false;
                            ascii_head_open = false;
                            ascii_tail = 0;
                            preferred = preferred.max(line).max(outer);
                            line = 0;
                            last_letter = None;
                            minimum = minimum.max(child_min);
                        } else {
                            if let Some(mut fragment) = self.intrinsic_inline.get(&child).copied() {
                                // A trailing negative margin can keep a known
                                // phase when it leaves a positive last-line
                                // advance. Negative origins, clamped metrics
                                // and nonpositive suffixes remain unknown.
                                let last_floor = if fragment.breaks { Some(fragment.last) }
                                    else { fragment.preferred_tab.and_then(|(local, tab)|
                                        fragment.last.checked_sub(tab.advance(local))
                                                .and_then(|last| last.checked_add(margin[3]))) };
                                // Translation may consume the entire first
                                // tab's local advance. Stay positive even at
                                // that conservative floor, before any clamp.
                                let trailing_phase = margin[3] >= 0 && margin[1] < 0
                                    && last_floor.and_then(|last| last.checked_add(margin[1]))
                                        .is_some_and(|advance| advance > 0)
                                    && fragment.first.checked_add(margin[3])
                                        .is_some_and(|first| first < MAX_WIDTH)
                                    && dimensions.preferred < MAX_WIDTH
                                    && fragment.first < MAX_WIDTH
                                    && fragment.middle < MAX_WIDTH
                                    && fragment.last < MAX_WIDTH;
                                if margin[1] != 0 || margin[3] != 0 {
                                    fragment.ascii_head = 0;
                                    fragment.ascii_head_tab = None;
                                    // Word boundaries stay split at either edge.
                                    if margin[3] < 0 || margin[1] < 0 && !trailing_phase {
                                        fragment.preferred_tab = None;
                                        fragment.first_preferred_tab = None;
                                        fragment.first_tab_free = false;
                                    }
                                    fragment.ascii_tail = 0;
                                }
                                // A leading margin can consume part of the
                                // first tab advance. Bound the old minimum
                                // contribution by this fragment's translated
                                // own-origin maximum without changing its word
                                // or minimum-boundary producers.
                                if margin[3] > 0 && (margin[1] >= 0 || trailing_phase) {
                                    let own_preferred = if fragment.breaks {
                                        fragment.first_preferred_tab.map(|(local, tab)| {
                                            let first = fragment.first.saturating_add(margin[3])
                                                .saturating_add(tab.advance(margin[3].saturating_add(local)))
                                                .saturating_sub(tab.advance(local)).max(0);
                                            first.max(fragment.middle)
                                                .max(fragment.last.saturating_add(margin[1]))
                                        })
                                    } else { fragment.preferred_tab.map(|(local, tab)| {
                                        outer
                                            .saturating_add(tab.advance(margin[3].saturating_add(local)))
                                            .saturating_sub(tab.advance(local)).max(0)
                                    }) };
                                    if let Some(own_preferred) = own_preferred {
                                        child_min = child_min.min(own_preferred);
                                    }
                                }
                                let prior_tabs = tabs;
                                let prior_phase = if preferred_tabs_compatible { preferred_tab } else { None };
                                if fragment.tabs > 0 {
                                    if let Some((_, tab)) = fragment.preferred_tab {
                                        if let Some((_, first)) = preferred_tab {
                                            // Leading zero tabs never establish a phase;
                                            // use the first stop that moves the pen.
                                            if first.interval == 0 && tab.interval != 0 {
                                                preferred_tab = None;
                                            } else { preferred_tabs_compatible &= first.preserves_phase(tab); }
                                        }
                                    } else { preferred_tabs_compatible = false; }
                                }
                                tabs = (tabs + fragment.tabs).min(2);
                                let empty = !fragment.first_content && !fragment.last_content
                                    && !fragment.breaks && !fragment.leading_space
                                    && !fragment.trailing_space && outer == 0;
                                let letter_boundary = if pending_space || fragment.leading_space { 0 } else { letter_average(last_letter, fragment.first_letter) };
                                if !empty {
                                    if !started && fragment.first_content { first_letter = fragment.first_letter; }
                                    let head = if fragment.leading_space { 0 } else { fragment.ascii_head };
                                    if ascii_tail > 0 && (head > 0 || fragment.ascii_head_tab.is_some()) {
                                        let joined = ascii_tail.saturating_add(head).saturating_add(letter_boundary);
                                        let joined = fragment.ascii_head_tab.map_or(joined, |tab| joined.saturating_add(tab.advance(joined)));
                                        minimum = minimum.max(joined);
                                        if fragment.ascii_head_tab.is_some() { tab_minimum = tab_minimum.max(joined); }
                                    }
                                    if ascii_head_open {
                                        ascii_head = ascii_head.saturating_add(head).saturating_add(if has_ascii_word { letter_boundary } else { 0 });
                                        ascii_head_tab = fragment.ascii_head_tab;
                                        ascii_head_open = fragment.ascii_word;
                                    }
                                    ascii_tail = if fragment.ascii_word { ascii_tail.saturating_add(outer).saturating_add(if ascii_tail > 0 { letter_boundary } else { 0 }) }
                                        else if fragment.trailing_space { 0 } else { fragment.ascii_tail };
                                }
                                all_ascii_word &= fragment.ascii_word
                                    || (!fragment.first_content && !fragment.last_content
                                        && !fragment.breaks && !fragment.leading_space
                                        && !fragment.trailing_space && outer == 0);
                                has_ascii_word |= fragment.ascii_word;
                                collapsed_context = true;
                                if !started && !leading_space && fragment.leading_space {
                                    leading_space = true;
                                    leading_space_width = fragment.leading_space_width;
                                    leading_space_letter = fragment.leading_space_letter;
                                }
                                let gap = if line_content && fragment.first_content {
                                    let space = if pending_space { pending_space_letter }
                                        else if fragment.leading_space { fragment.leading_space_letter } else { None };
                                    let base = if pending_space { pending_space_width }
                                        else if fragment.leading_space { fragment.leading_space_width } else { 0 };
                                    base.saturating_add(if pending_space || fragment.leading_space {
                                        letter_average(last_letter, space).saturating_add(letter_average(space, fragment.first_letter))
                                    } else { letter_boundary })
                                } else { 0 };
                                // Once the first stop aligns, subsequent stops with
                                // compatible intervals retain their phase. Translate
                                // the first stop; word minima stay separate.
                                let outer = if !fragment.breaks {
                                    if let Some((local, tab)) = fragment.preferred_tab {
                                        let combined = line.saturating_add(gap).saturating_add(margin[3]).saturating_add(local);
                                        if preferred_tab.is_none() && preferred_tabs_compatible && first_line.is_none() {
                                            preferred_tab = Some((combined, tab));
                                        }
                                        outer.saturating_add(tab.advance(combined))
                                            .saturating_sub(tab.advance(local)).max(0)
                                    } else { outer }
                                } else { outer };
                                if fragment.breaks {
                                    let origin = line.saturating_add(gap);
                                    let tab_origin = origin.saturating_add(margin[3]);
                                    let first = if let Some((local, tab)) = fragment.first_preferred_tab {
                                        fragment.first.saturating_add(tab.advance(tab_origin.saturating_add(local)))
                                            .saturating_sub(tab.advance(local)).max(0)
                                    } else { fragment.first };
                                    let joined = origin.saturating_add(first).saturating_add(margin[3]);
                                    if first_line.is_none() {
                                        // Keep the earliest effective phase when the
                                        // incoming first line preserves its periods.
                                        first_preferred_tab = match (prior_tabs, prior_phase, fragment.first_preferred_tab) {
                                            (0, _, incoming) => incoming.map(|(local, tab)| (tab_origin.saturating_add(local), tab)),
                                            (_, Some((prefix, first)), Some((local, tab))) => {
                                                if first.interval == 0 && tab.interval != 0 {
                                                    Some((tab_origin.saturating_add(local), tab))
                                                } else if first.preserves_phase(tab) { Some((prefix, first)) }
                                                else { None }
                                            }
                                            (_, Some(first), None) if fragment.tabs == 0 || fragment.first_tab_free => Some(first),
                                            _ => None,
                                        };
                                        first_tab_free = prior_tabs == 0 && (fragment.tabs == 0 || fragment.first_tab_free);
                                        first_line = Some(joined);
                                        first_line_content = line_content || fragment.first_content;
                                    } else { middle = middle.max(joined); }
                                    middle = middle.max(fragment.middle);
                                    preferred = preferred.max(joined).max(fragment.middle);
                                    line = fragment.last.saturating_add(margin[1]);
                                    line_content = fragment.last_content;
                                    last_letter = fragment.last_letter;
                                    pending_space = fragment.trailing_space;
                                    pending_space_width = fragment.trailing_space_width;
                                    pending_space_letter = fragment.trailing_space_letter;
                                    started = true;
                                } else {
                                    line = line.saturating_add(gap).saturating_add(outer);
                                    if fragment.last_content {
                                        last_letter = fragment.last_letter;
                                        pending_space = fragment.trailing_space;
                                        pending_space_width = fragment.trailing_space_width;
                                    pending_space_letter = fragment.trailing_space_letter;
                                    } else if !pending_space && (fragment.leading_space || fragment.trailing_space) {
                                        pending_space = true;
                                        pending_space_width = if fragment.leading_space { fragment.leading_space_width }
                                            else { fragment.trailing_space_width };
                                        pending_space_letter = if fragment.leading_space { fragment.leading_space_letter }
                                            else { fragment.trailing_space_letter };
                                    }
                                    line_content |= fragment.last_content;
                                    started |= fragment.first_content;
                                }
                            } else {
                                // Zero-width atomic boxes still consume a pending space.
                                // Empty inline decoration changes the pen, not that state.
                                let content = match &self.doc.nodes[child].kind {
                                    NodeKind::Text(text) | NodeKind::Cdata(text) => !text.is_empty(),
                                    NodeKind::Element { .. } => child_style.display != Display::Inline
                                        || self.replaced_image(child) || self.canvas(child) || self.video(child)
                                        || self.vector(child) || forms::kind(self.doc, child).is_some(),
                                    _ => false,
                                };
                                if content || outer != 0 {
                                    last_letter = None;
                                    tabs = 2;
                                    preferred_tabs_compatible = false;
                                    all_ascii_word = false;
                                    ascii_head_open = false;
                                    ascii_tail = 0;
                                }
                                if pending_space && line_content && content {
                                    line = line.saturating_add(pending_space_width);
                                }
                                line = line.saturating_add(outer);
                                line_content |= content;
                                if content { pending_space = false; started = true; }
                            }
                            minimum = minimum.max(child_min);
                        }
                    }
                    // This bounded whole-word join matches admitted word
                    // continuity. Unsupported Unicode retains its existing
                    // fragment minima until boundary summaries model them.
                    let ascii_word = all_ascii_word && has_ascii_word;
                    if ascii_word { minimum = minimum.max(line); }
                    if (collapsed_context || first_line.is_some()) && style.display == Display::Inline {
                        inline_info = Some(IntrinsicInline {
                            first: first_line.unwrap_or(line).clamp(0, MAX_WIDTH),
                            last: line.clamp(0, MAX_WIDTH),
                            breaks: first_line.is_some(),
                            leading_space,
                            trailing_space: pending_space,
                            leading_space_width,
                            trailing_space_width: pending_space_width,
                            first_letter,
                            last_letter,
                            leading_space_letter,
                            trailing_space_letter: pending_space_letter,
                            first_content: if first_line.is_some() { first_line_content } else { line_content },
                            last_content: line_content,
                            middle: middle.clamp(0, MAX_WIDTH),
                            ascii_word,
                            ascii_head: ascii_head.clamp(0, MAX_WIDTH),
                            ascii_head_tab,
                            tabs,
                            preferred_tab: if preferred_tabs_compatible && first_line.is_none() { preferred_tab } else { None },
                            first_preferred_tab,
                            first_tab_free,
                            ascii_tail: ascii_tail.clamp(0, MAX_WIDTH),
                        });
                    }
                    if row {
                        let gap = self.length(style.gap[1], 0, &style).unwrap_or(0).max(0);
                        let gaps =
                            gap.saturating_mul(count.saturating_sub(1).min(MAX_FLEX_ITEMS) as i32);
                        preferred = preferred.saturating_add(gaps);
                        if !style.flex_wrap {
                            minimum = minimum.saturating_add(gaps);
                        }
                    }
                    if style.display.flex_container() && !row && style.flex_wrap {
                        if let Some(columns) = self.column_wrap_intrinsic(node, &style, preferred, depth) {
                            preferred = columns.max(minimum);
                        }
                    }
                    // A newly joined tab minimum is also a lower bound on
                    // preferred width; full mixed-tab max-content joins remain
                    // a separate approximation.
                    let mut preferred = preferred.max(line).max(tab_minimum).clamp(0, MAX_WIDTH);
                    // Exact single-word contribution: percentage terms resolve
                    // against zero here and the actual inner width at placement.
                    // Complex multi-line intrinsic summaries stay independent.
                    if ascii_word && matches!(style.display,Display::Block|Display::InlineBlock) && !style.text_indent.hanging {
                        let indent=self.length(style.text_indent.length,0,&style).unwrap_or(0);
                        if indent!=0{preferred=preferred.saturating_add(indent).clamp(0,MAX_WIDTH);minimum=preferred;}
                    }
                    // Inline no-wrap joins the full forced line. It does not
                    // suppress flex-item wrapping or independent grid/table
                    // intrinsic algorithms.
                    let inline_no_wrap = !style.display.flex_container()
                        && !matches!(style.display, Display::Grid | Display::Table)
                        && matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::NoWrap
                            | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap);
                    Intrinsic {
                        preferred,
                        minimum: if inline_no_wrap { preferred } else { minimum.clamp(0, MAX_WIDTH) },
                    }
                }
            }
        };
        if style.display == Display::Table {
            let rows = self.table_rows(node);
            let columns = self.table_columns(&rows, depth);
            let spacing = self
                .length(style.border_spacing[0], 0, &style)
                .unwrap_or(0)
                .max(0);
            let edges = spacing.saturating_mul(columns.len().saturating_add(1).min(129) as i32);
            let minimum = columns.iter().map(|col| col.0).sum::<i32>();
            let preferred = columns.iter().map(|col| col.1).sum::<i32>();
            let percent = columns.iter().map(|col| col.2).sum::<f32>();
            let fixed = columns
                .iter()
                .filter(|col| col.2 == 0.0)
                .map(|col| col.1)
                .sum::<i32>();
            let mut desired = preferred as f32;
            if percent > 0.0 && percent < 1.0 {
                desired = desired.max(fixed as f32 / (1.0 - percent));
            }
            for &(_, width, percent, _) in &columns {
                if percent > 0.0 {
                    desired = desired.max(width as f32 / percent);
                }
            }
            value.minimum = minimum.saturating_add(edges).min(MAX_WIDTH);
            value.preferred = (desired.ceil() as i32).saturating_add(edges).min(MAX_WIDTH);
        }
        if matches!(self.doc.nodes[node].kind, NodeKind::Element { .. }) {
            let undecorated_preferred = value.preferred;
            let padding = self.edges(style.padding, 0, &style, false);
            let border = self.border(&style, 0);
            let kind = forms::kind(self.doc,node);
            let edges = if kind.is_some() && !self.loaded_image_control(node) {
                if native_button_padding(kind) {padding[1] + padding[3]} else {0}
            } else {
                padding[1] + padding[3] + border[1] + border[3]
            };
            if let Some(width) = self.dimension(style.width, None, &style, edges) {
                if style.display == Display::TableCell {
                    // A finite cell width constrains its preferred contribution,
                    // while unbreakable content (including a nested table)
                    // remains a floor. Wrappable text need not stay unwrapped.
                    value.minimum = value.minimum.max(width);
                    value.preferred = value.minimum;
                } else {
                    value.preferred = width;
                    value.minimum = value.minimum.min(width);
                }
            }
            value.preferred = self.constrained(
                value.preferred,
                style.min_width,
                style.max_width,
                None,
                &style,
                edges,
            );
            // A cell's unbreakable content minimum survives max-width;
            // the preferred contribution above still observes that bound.
            value.minimum = self.constrained(
                value.minimum,
                style.min_width,
                if style.display == Display::TableCell {
                    None
                } else {
                    style.max_width
                },
                None,
                &style,
                edges,
            );
            value.preferred = value.preferred.saturating_add(edges).min(MAX_WIDTH);
            value.minimum = value.minimum.saturating_add(edges).min(MAX_WIDTH);
            if let Some(inline) = &mut inline_info {
                if inline.ascii_word {
                    inline.ascii_head = value.preferred;
                    inline.ascii_tail = value.preferred;
                }
                // Nonnegative inline edges retain a known preferred tab phase
                // only when constraints and saturation left its width intact.
                let tab_edges = padding[3] >= 0 && border[3] >= 0
                    && padding[1] >= 0 && border[1] >= 0
                    && undecorated_preferred.checked_add(edges) == Some(value.preferred);
                if tab_edges {
                    let leading = padding[3] + border[3];
                    if inline.breaks {
                        if let Some((local, tab)) = inline.first_preferred_tab {
                            inline.first = inline.first
                                .saturating_add(tab.advance(leading.saturating_add(local)))
                                .saturating_sub(tab.advance(local)).max(0);
                        }
                    } else if let Some((local, tab)) = inline.preferred_tab {
                        value.preferred = value.preferred
                            .saturating_add(tab.advance(leading.saturating_add(local)))
                            .saturating_sub(tab.advance(local)).max(0).min(MAX_WIDTH);
                        // The old minimum cannot exceed this fragment's own
                        // translated maximum; boundary-word producers stay put.
                        value.minimum = value.minimum.min(value.preferred);
                    }
                    inline.preferred_tab = inline.preferred_tab
                        .map(|(local, tab)| (leading.saturating_add(local), tab));
                    inline.first_preferred_tab = inline.first_preferred_tab
                        .map(|(local, tab)| (leading.saturating_add(local), tab));
                }
                // Decorated or resized mixed boxes retain their prior minima.
                if !inline.ascii_word && (edges != 0 || value.preferred != undecorated_preferred) {
                    inline.ascii_head = 0;
                    inline.ascii_head_tab = None;
                    if !tab_edges {
                        inline.preferred_tab = None;
                        inline.first_preferred_tab = None;
                        inline.first_tab_free = false;
                    }
                    inline.ascii_tail = 0;
                }
                inline.first = inline.first.saturating_add(padding[3] + border[3]).min(MAX_WIDTH);
                inline.last = inline.last.saturating_add(padding[1] + border[1]).min(MAX_WIDTH);
                if inline.breaks {
                    // Inline edges occur only at the beginning/end of the box;
                    // intervening complete lines do not inherit both edges.
                    value.preferred = inline.first.max(inline.last).max(inline.middle);
                    value.minimum = value.minimum.min(value.preferred);
                }
            }
        }
        if style.display == Display::Table {
            // A definite table width or max-width cannot reduce CAPMIN. This
            // final border-edge floor also reaches shrink-to-fit ancestors.
            value.minimum = value.minimum.max(self.table_caption_minimum(node, depth));
            value.preferred = value.preferred.max(value.minimum);
        }
        if !self.grid_budget.measuring || self.grid_budget.measurement_complete {
            self.intrinsics[node] = Some(value);
            if let Some(inline) = inline_info { self.intrinsic_inline.insert(node, inline); }
        }
        value
    }

    // Flex line admission and length distribution use fractional main sizes.
    // Round only when the line's cumulative sizes become physical rectangles;
    // rounding each 50% item early makes two halves overflow an odd-sized row.
    fn flex_dimension(&self, length: Length, reference: Option<i32>, style: &Style, edges: i32) -> Option<f64> {
        let physical=if let Length::Calc(value)=length{
            let reference=if length.has_percentage(){reference? as f32/self.zoom}else{0.0};
            Some(value.resolve(reference,style.font_size,style.root_font_size)?*f64::from(self.zoom))
        }else if let Length::Percent(percent)=length {
            // Avoid a lossy CSS/physical round trip: two exact halves must not
            // exceed their reference because of division by fractional zoom.
            let css_limit=100_000.0*f64::from(self.zoom);
            Some((f64::from(reference?)*f64::from(percent)/100.0).clamp(-css_limit,css_limit))
        } else {
            length.resolve(0.0,style.font_size,style.root_font_size)
                .map(|value| f64::from(value)*f64::from(self.zoom))
        };
        physical.map(|value| {
            (value.clamp(-100_000.0,100_000.0)-if style.border_box {f64::from(edges)}else{0.0}).max(0.0)
        })
    }

    fn flex_main_limits(&self,style:&Style,edges:i32,natural:i32,automatic_min:i32,row:bool,reference:Option<i32>)->(f64,f64,f64){
        let specified = self.flex_dimension(
            if row { style.width } else { style.height },
            reference,
            style,
            edges,
        );
        let base =
            self.flex_dimension(style.flex_basis, reference, style, edges)
                .or(specified)
                .unwrap_or(f64::from(natural));
        // Scrollable computed overflow removes the content-based automatic
        // minimum, even before the item has overflowed at its final size.
        let overflow = if row { style.overflow.x } else { style.overflow.y };
        let automatic_min = if overflow.scrollable() { 0 } else { automatic_min };
        let automatic_min = specified.map_or(f64::from(automatic_min), |n| f64::from(automatic_min).min(n));
        let maximum = (if row {
            style.max_width
        } else {
            style.max_height
        })
        .and_then(|v| self.flex_dimension(v, reference, style, edges));
        let automatic_min = maximum.map_or(automatic_min, |n| automatic_min.min(n));
        let minimum =
            self.flex_dimension(
                if row {
                    style.min_width
                } else {
                    style.min_height
                },
                reference,
                style,
                edges,
            )
            .unwrap_or(automatic_min);
        let maximum = maximum.unwrap_or(f64::from(if row { MAX_WIDTH } else { MAX_HEIGHT }))
            .max(minimum);
        (base,minimum,maximum)
    }

    fn flex_parameters(&self,item:&mut FlexItem,row:bool,reference:Option<i32>){
        let edges=item.edges[usize::from(!row)];
        let natural=(if row {item.intrinsic.preferred}else{item.natural_height}-edges).max(0);
        let automatic_min=(if row {item.intrinsic.minimum}else{item.minimum_height}-edges).max(0);
        let(base,minimum,maximum)=self.flex_main_limits(&item.style,edges,natural,automatic_min,row,reference);
        item.base=base;item.minimum=minimum;item.maximum=maximum;item.main=base.clamp(minimum,maximum);
    }

    /// Resolve flex lengths with the specification's freezing/violation loop.
    /// Each iteration freezes an item; a shared work budget also bounds hostile
    /// collections of nested containers and min/max constraints.
    fn flex_sizes(&mut self, items: &mut [FlexItem], available: i32, gap: i32, row: bool) {
        if items.is_empty() {
            return;
        }
        let edges = |item: &FlexItem| {
            f64::from(if row {
                item.edges[0] + item.margin[1] + item.margin[3]
            } else {
                item.edges[1] + item.margin[0] + item.margin[2]
            })
        };
        let room = f64::from(available)
            - f64::from(gap) * (items.len() - 1) as f64
            - items.iter().map(edges).sum::<f64>();
        let grow = items.iter().map(|item| item.main).sum::<f64>() < room;
        let mut frozen: Vec<bool> = items
            .iter()
            .map(|item| {
                let factor = if grow {
                    item.style.flex_grow
                } else {
                    item.style.flex_shrink
                };
                factor == 0.0 || (grow && item.base > item.main) || (!grow && item.base < item.main)
            })
            .collect();
        let initial = room
            - items
                .iter()
                .zip(&frozen)
                .map(|(item, frozen)| if *frozen { item.main } else { item.base })
                .sum::<f64>();
        for _ in 0..=items.len() {
            if frozen.iter().all(|value| *value) || self.flex_work < items.len() {
                break;
            }
            self.flex_work -= items.len();
            let mut remaining = room
                - items
                    .iter()
                    .zip(&frozen)
                    .map(|(item, frozen)| if *frozen { item.main } else { item.base })
                    .sum::<f64>();
            let factors = items
                .iter()
                .zip(&frozen)
                .filter(|(_, frozen)| !**frozen)
                .map(|(item, _)| {
                    f64::from(if grow {
                        item.style.flex_grow
                    } else {
                        item.style.flex_shrink
                    })
                })
                .sum::<f64>();
            if factors < 1.0 && (initial * factors).abs() < remaining.abs() {
                remaining = initial * factors;
            }
            let weight = items
                .iter()
                .zip(&frozen)
                .filter(|(_, frozen)| !**frozen)
                .map(|(item, _)| {
                    if grow {
                        f64::from(item.style.flex_grow)
                    } else {
                        f64::from(item.style.flex_shrink) * item.base
                    }
                })
                .sum::<f64>();
            let mut violations = vec![0.0; items.len()];
            let mut total = 0.0;
            for (index, item) in items.iter_mut().enumerate() {
                if frozen[index] {
                    continue;
                }
                let factor = if grow {
                    f64::from(item.style.flex_grow)
                } else {
                    f64::from(item.style.flex_shrink) * item.base
                };
                let target = item.base
                    + if weight > 0.0 {
                        remaining * factor / weight
                    } else {
                        0.0
                    };
                item.main = target.clamp(item.minimum, item.maximum);
                violations[index] = item.main - target;
                total += violations[index];
            }
            for index in 0..items.len() {
                if total.abs() < 0.000_01
                    || (total > 0.0 && violations[index] > 0.0)
                    || (total < 0.0 && violations[index] < 0.0)
                {
                    frozen[index] = true;
                }
            }
        }
    }

    /// Collect items into lines by their hypothetical outer main sizes. An
    /// indefinite main size (`None`) always produces a single line.
    fn flex_lines(items: &[FlexItem], available: Option<i32>, gap: i32, row: bool) -> Vec<std::ops::Range<usize>> {
        let mut lines = Vec::new();
        let (mut start, mut used) = (0, 0.0);
        for (index, item) in items.iter().enumerate() {
            let outer = item.main + f64::from(if row {
                item.edges[0] + item.margin[1] + item.margin[3]
            } else {
                item.edges[1] + item.margin[0] + item.margin[2]
            });
            if index > start && available.is_some_and(|available|
                used + f64::from(gap) + outer > f64::from(available))
            {
                lines.push(start..index);
                start = index;
                used = 0.0;
            }
            if index > start {
                used += f64::from(gap);
            }
            used += outer;
        }
        if start < items.len() {
            lines.push(start..items.len());
        }
        lines
    }

    /// Outer cross sizes of wrapped columns, before line stretching.
    fn flex_column_widths<'g>(group: &'g FlexGroup) -> impl Iterator<Item = i32> + 'g {
        group.lines.iter().map(|line| group.items[line.clone()].iter()
            .map(|item| item.unstretched_width + item.edges[0] + item.margin[1] + item.margin[3])
            .max().unwrap_or(0).max(0))
    }

    /// Whether the container of flex or grid item `node` sets its height after
    /// laying it out: by flexing or stretching it, or as a grid area does.
    /// https://drafts.csswg.org/css-flexbox-1/#definite-sizes
    fn height_assigned(&self, node: usize) -> bool {
        if self.assigned_item == Some(node) {
            return true;
        }
        let style = &self.styles[node];
        !matches!(style.position, Position::Absolute | Position::Fixed)
            && self.parents[node].is_some_and(|parent| self.styles[parent].display == Display::Grid
                && (style.height.has_percentage() || Self::stretches_height(style, &self.styles[parent])))
    }

    /// Whether an item with an automatic height stretches vertically.
    fn stretches_height(style: &Style, parent: &Style) -> bool {
        style.height == Length::Auto
            && style.margin[0] != Length::Auto && style.margin[2] != Length::Auto
            && style.align_self.unwrap_or(parent.align_items).unpack().0 == FlexAlign::Stretch
    }

    /// The content height of `node` and its minimum and maximum, as far as they
    /// are known before layout. Percentages follow the containing blocks up to
    /// the first height that does not depend on another.
    fn known_height(&self, node: usize, depth: usize) -> (Option<i32>, [i32; 2]) {
        let style = &self.styles[node];
        let border = self.border(style, 0);
        let padding = self.edges(style.padding, 0, style, false);
        let vertical = padding[0] + padding[2] + border[0] + border[2];
        let margin = self.edges(style.margin, 0, style, true);
        let positioned = matches!(style.position, Position::Absolute | Position::Fixed);
        let parent = self.containing_parent(node);
        let percentages = style.height.has_percentage() || style.min_height.has_percentage()
            || style.max_height.is_some_and(Length::has_percentage);
        // A single-line row stretches its items to its own definite height.
        let stretched = !positioned && parent.is_some_and(|parent| {
            let container = &self.styles[parent];
            container.display.flex_container() && !container.flex_wrap
                && matches!(container.flex_direction, FlexDirection::Row | FlexDirection::RowReverse)
                && Self::stretches_height(style, container)
        });
        let basis = if positioned {
            Some(self.containing_block(node, true).height)
        } else if depth >= MAX_DEPTH || !(percentages || stretched) {
            None
        } else {
            match parent {
                Some(parent) if self.parents[parent].is_some() => self.known_height(parent, depth + 1).0,
                // The root element refers to the initial containing block.
                _ => Some(self.viewport.height),
            }
        };
        let limits = [0, MAX_HEIGHT].map(|height| self.constrained(
            height, style.min_height, style.max_height, basis, style, vertical));
        let height = self.dimension(style.height, basis, style, vertical).or_else(|| {
            let outer = margin[0] + margin[2] + vertical;
            if stretched {
                basis.map(|basis| (basis - outer).max(0))
            } else if positioned && style.height == Length::Auto {
                let inset = |side: usize| self.length(style.inset[side], basis.unwrap_or(0), style);
                Some((basis? - inset(0)? - inset(2)? - outer).max(0))
            } else {
                None
            }
        });
        (height.map(|height| height.clamp(limits[0], limits[1])), limits)
    }

    /// The nearest ancestor that is not an inline box.
    fn containing_parent(&self, node: usize) -> Option<usize> {
        std::iter::successors(self.parents[node], |&parent| self.parents[parent])
            .take(MAX_DEPTH)
            .find(|&parent| self.styles[parent].display != Display::Inline || self.parents[parent].is_none())
    }

    /// The maximum intrinsic width of a wrapping column container: the sum of
    /// its lines when every item is given the largest item contribution. Its
    /// minimum is the largest minimum contribution, as for a single line.
    /// https://drafts.csswg.org/css-flexbox-1/#intrinsic-cross-sizes
    fn column_wrap_intrinsic(&mut self, node: usize, style: &Style, preferred: i32, depth: usize) -> Option<i32> {
        if self.boxes[node].is_some() || self.grid_budget.measuring || self.finished() {
            return None;
        }
        let (height, limits) = self.known_height(node, 0);
        if height.is_none() && limits[1] == MAX_HEIGHT {
            return None;
        }
        let (nodes, cost) = self.relayout_nodes(self.layout_children(node).to_vec())?;
        self.flex_relayout -= cost;
        let gap = self.length(style.gap[1], 0, style).unwrap_or(0).clamp(0, MAX_WIDTH);
        let width = preferred.clamp(0, MAX_WIDTH);
        let flow = std::mem::replace(
            &mut self.flow, Flow::new(0, width, 0, style.align, style.white_space, (0, 0)));
        let checkpoint = self.checkpoint();
        let mut group = self.flex_group(node, style, None, depth, width, height, limits, true);
        // Percentage edges contribute nothing to the width being measured.
        self.flex_items(&mut group, None, depth, 0, height, false);
        self.settle_flex(&mut group, width, height, limits, depth);
        let gaps = gap.saturating_mul(group.lines.len().saturating_sub(1) as i32);
        let total = Self::flex_column_widths(&group).fold(gaps, i32::saturating_add);
        let measured = (!self.finished()).then_some(total.clamp(0, MAX_WIDTH));
        self.rewind(&checkpoint, &nodes, &mut group);
        self.flow = flow;
        measured
    }

    /// Lay out a flex container, repeating the items when wrapped columns only
    /// settle their widths after the first pass has measured item heights.
    #[allow(clippy::too_many_arguments)]
    fn flex(
        &mut self, node: usize, style: &Style, link: Option<usize>, depth: usize,
        width: i32, height: Option<i32>, limits: [i32; 2],
    ) -> FlexGroup {
        let mut group = self.flex_group(node, style, link, depth, width, height, limits, false);
        let checkpoint = self.checkpoint();
        self.flex_items(&mut group, link, depth, width, height, false);
        let repeat = if group.wraps_columns && !self.finished() {
            self.relayout_nodes(group.items.iter().flat_map(|item| item.nodes.iter().copied()).collect())
        } else {
            None
        };
        let outer = std::mem::replace(&mut self.columns_final, repeat.is_none());
        let (used_height, settled) = self.settle_flex(&mut group, width, height, limits, depth);
        let (left, top) = (self.flow.left, self.flow.y);
        #[cfg(test)]
        if group.wraps_columns && self.flex_stale && repeat.is_none() {
            flex_column_wrap_tests::probe::repeat_denied();
        }
        if let Some((nodes, cost)) = repeat.filter(|_| self.flex_stale && !self.finished()) {
            #[cfg(test)]
            let repeat = flex_column_wrap_tests::probe::repeat_started();
            self.flex_relayout -= cost;
            self.rewind(&checkpoint, &nodes, &mut group);
            drop(nodes);
            self.flex_items(&mut group, link, depth, width, height, true);
            self.columns_final = true;
            self.position_flex(&mut group, left, top, width, settled, depth);
            #[cfg(test)]
            flex_column_wrap_tests::probe::repeat_finished(repeat);
        }
        self.columns_final = outer;
        self.flow.y = top.saturating_add(used_height).min(MAX_HEIGHT);
        self.flow.x = left;
        self.flow.space_pending = false;
        group
    }

    /// Position measured items, applying minimum and maximum heights to an
    /// automatic main size before wrapped lines are final, here and in nested
    /// containers. Returns the unbounded height and the settled height.
    fn settle_flex(
        &mut self, group: &mut FlexGroup, width: i32, height: Option<i32>, limits: [i32; 2], depth: usize,
    ) -> (i32, Option<i32>) {
        let (left, top) = (self.flow.left, self.flow.y);
        self.flex_stale = false;
        let used_height = self.position_flex(group, left, top, width, height, depth);
        let settled = used_height.clamp(limits[0], limits[1]);
        let resolves_percentages = height.is_none() && group.height_assigned && group.has_height_percentages();
        if height.is_none() && !group.height_assigned && settled != used_height {
            group.bounded_height = Some(settled);
        }
        if !group.wraps_columns || settled == used_height && !resolves_percentages {
            return (used_height, height);
        }
        self.position_flex(group, left, top, width, Some(settled), depth);
        (used_height, Some(settled))
    }

    /// Collect a container's in-flow items and assign their widths. This stays
    /// off the native stack while the items themselves are laid out.
    #[allow(clippy::too_many_arguments)]
    fn flex_group(
        &mut self,
        node: usize,
        style: &Style,
        link: Option<usize>,
        depth: usize,
        width: i32,
        height: Option<i32>,
        // Content-height bounds that still apply when `height` is indefinite.
        limits: [i32; 2],
        // Measuring an intrinsic width: item percentages of it have no basis.
        measuring: bool,
    ) -> FlexGroup {
        let row = matches!(
            style.flex_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        );
        let basis = (!measuring).then_some(width);
        let mut group = FlexGroup {
            context: self.inline_context,
            style: style.clone(),
            items: Vec::new(),
            lines: Vec::new(),
            wraps_columns: !row && style.flex_wrap,
            bounded_height: None,
            lines_kept: false,
            height_assigned: self.height_assigned(node),
        };
        for &child in self.layout_children(node) {
            if self.doc.nodes[child].kind.is_nonrendered_node() { continue; }
            if group.items.len() == MAX_FLEX_ITEMS {
                break;
            }
            if self.styles[child].display == Display::None
                || forms::kind(self.doc, child) == Some(Kind::Hidden)
            {
                continue;
            }
            if matches!(
                self.styles[child].position,
                Position::Absolute | Position::Fixed
            ) && matches!(self.doc.nodes[child].kind, NodeKind::Element { .. })
            {
                self.walk(child, link, depth + 1);
                continue;
            }
            let anonymous = matches!(self.doc.nodes[child].kind, NodeKind::Text(_) | NodeKind::Cdata(_));
            if let NodeKind::Text(text) | NodeKind::Cdata(text) = &self.doc.nodes[child].kind {
                if text
                    .chars()
                    .all(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{000c}'))
                {
                    continue;
                }
            }
            let mut child_style = if anonymous {
                Style::inherited(style)
            } else {
                (*self.styles[child]).clone()
            };
            let image = self.replaced_image(child);
            if image {
                // The existing image renderer honors HTML dimensions as size
                // hints. They also constrain flex sizing, including stretching.
                let hint = |name| {
                    if self.canvas(child) { return None; }
                    self.doc
                        .attr(child, name)
                        .and_then(|v| v.trim().parse::<f32>().ok())
                        .filter(|n| n.is_finite() && *n >= 0.0)
                        .map(|n| Length::Px(n.min(MAX_WIDTH as f32 / self.zoom)))
                };
                if child_style.width == Length::Auto {
                    if let Some(value) = hint("width") {
                        child_style.width = value;
                    }
                }
                if child_style.height == Length::Auto
                    || (height.is_none() && child_style.height.has_percentage())
                {
                    if let Some(value) = hint("height") {
                        child_style.height = value;
                    }
                }
            }
            let margin = self.edges(child_style.margin, basis.unwrap_or(0), &child_style, true);
            let padding = self.edges(child_style.padding, basis.unwrap_or(0), &child_style, false);
            let border = self.border(&child_style, width);
            let control = forms::kind(self.doc, child).is_some();
            let replaced = control || image;
            let edges = if control && !image {
                if native_button_padding(forms::kind(self.doc,child)) {
                    [padding[1] + padding[3],padding[0] + padding[2]]
                } else {[0, 0]}
            } else {
                [
                    padding[1] + padding[3] + border[1] + border[3],
                    padding[0] + padding[2] + border[0] + border[2],
                ]
            };
            let intrinsic = self.intrinsic(child, depth + 1);
            group.items.push(FlexItem {
                nodes: vec![child],
                style: child_style,
                margin,
                edges,
                intrinsic,
                base: 0.0,
                minimum: 0.0,
                maximum: 0.0,
                main: 0.0,
                width: 0,
                unstretched_width: 0,
                line_width: 0,
                height: 0,
                natural_height: 0,
                minimum_height: 0,
                span: None,
                x: 0,
                y: 0,
                replaced,
                anonymous,
            });
        }
        if self.item_order.reorders(node) {
            group.items.sort_unstable_by_key(|item| self.item_order.visual_rank(item.nodes[0]));
        }
        let column_gap = self
            .length(style.gap[1], width, style)
            .unwrap_or(0)
            .clamp(0, MAX_WIDTH);
        if row {
            for item in &mut group.items {
                self.flex_parameters(item, true, Some(width));
            }
            group.lines = Self::flex_lines(&group.items, style.flex_wrap.then_some(width), column_gap, true);
            for line in &group.lines {
                self.flex_sizes(&mut group.items[line.clone()], width, column_gap, true);
                let (mut exact, mut assigned) = (0.0, 0i32);
                for item in &mut group.items[line.clone()] {
                    exact += item.main;
                    item.width = (exact.round() as i32 - assigned).clamp(0, MAX_WIDTH);
                    assigned += item.width;
                }
            }
        } else {
            if !group.items.is_empty() {
                group.lines.push(0..group.items.len());
            }
            // An unbounded automatic height has exactly one line, which already
            // spans the container when lines stretch.
            let fills = !style.flex_wrap || height.is_none() && limits[1] == MAX_HEIGHT
                && style.align_content == FlexPack::Stretch;
            for item in &mut group.items {
                let explicit =
                    self.dimension(item.style.width, basis, &item.style, item.edges[0]);
                let (align, _) = item.style.align_self.unwrap_or(style.align_items).unpack();
                let available = (width - item.edges[0] - item.margin[1] - item.margin[3]).max(0);
                let auto_margin =
                    item.style.margin[1] == Length::Auto || item.style.margin[3] == Length::Auto;
                let stretches = align == FlexAlign::Stretch && !auto_margin && explicit.is_none();
                let constrain = |desired| self.constrained(
                    desired,
                    item.style.min_width,
                    item.style.max_width,
                    basis,
                    &item.style,
                    item.edges[0],
                ).min(MAX_WIDTH);
                let floor = if style.flex_wrap { (item.intrinsic.minimum - item.edges[0]).max(0) } else { 0 };
                let unstretched = constrain(explicit.unwrap_or_else(||
                    (item.intrinsic.preferred - item.edges[0]).min(available.max(floor)).max(0)));
                // A stretched image keeps the height of its unstretched width.
                let fills = fills && !(style.flex_wrap && self.replaced_image(item.nodes[0]));
                item.width = if stretches && fills { constrain(available) } else { unstretched };
                item.unstretched_width = unstretched;
            }
        }
        group
    }

    /// Lay out every item at its assigned width. A repeated pass adopts final
    /// line widths and assigned heights but keeps the first pass's content
    /// measurements, which determined those sizes.
    fn flex_items(
        &mut self, group: &mut FlexGroup, link: Option<usize>, depth: usize,
        width: i32, height: Option<i32>, repeated: bool,
    ) {
        let (left, top) = (self.flow.left, self.flow.y);
        let row = matches!(group.style.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
        let wrapped = group.style.flex_wrap && !row;
        let definite = height.is_some() || group.height_assigned;
        for item in &mut group.items {
            // Stretched row items, and column items of a definite main size,
            // keep the height that the container gives them.
            let sized = if row {
                Self::stretches_height(&item.style, &group.style)
            } else {
                definite
            };
            let assigned = (repeated && !item.replaced && !item.anonymous && item.height != item.natural_height)
                .then(|| (item.height - item.edges[1]).max(0));
            if repeated && wrapped { item.width = item.line_width; }
            if self.finished() {
                break;
            }
            let start = self.mark();
            let minimum_line_height = if item.anonymous {
                self.line_metrics(&item.style)
            } else {
                // A direct flex item is blockified below. Its synthetic outer
                // flow must not add a font descent to a replaced/control box.
                (0, 0)
            };
            let mut flow = Flow::new(
                left,
                left + (item.width + item.edges[0]).max(1),
                top,
                item.style.align,
                item.style.white_space,
                minimum_line_height,
            );
            if item.anonymous {
                // Anonymous text establishes its own block-container line flow.
                // Element items establish theirs in block(), so indent only here.
                let indent = self.length(item.style.text_indent.length, item.width, &item.style).unwrap_or(0);
                flow = flow.with_indent(indent, item.style.text_indent.hanging, item.style.text_indent.each_line);
            }
            let prior = std::mem::replace(&mut self.flow, flow);
            self.separate("\n");
            for &child in &item.nodes {
                let old = self.styles[child].clone();
                if !item.anonymous {
                    let mut used = (*old).clone();
                    used.margin = [Length::Px(0.0); 4];
                    used.width = Length::Px(item.width as f32 / self.zoom);
                    used.min_width = Length::Px(0.0);
                    used.max_width = None;
                    used.border_box = false;
                    used.padding = self
                        .edges(old.padding, width, &old, false)
                        .map(|n| Length::Px(n as f32 / self.zoom));
                    used.border_width = self
                        .border(&old, width)
                        .map(|n| Length::Px(n as f32 / self.zoom));
                    // The assigned content width must not change the original height's box model.
                    if let Some(h) =
                        self.dimension(item.style.height, height, &item.style, item.edges[1])
                    {
                        used.height = Length::Px(h as f32 / self.zoom);
                    }
                    used.min_height = self
                        .dimension(old.min_height, height, &old, item.edges[1])
                        .map(|n| Length::Px(n as f32 / self.zoom))
                        .unwrap_or(Length::Auto);
                    used.max_height = old
                        .max_height
                        .and_then(|n| self.dimension(n, height, &old, item.edges[1]))
                        .map(|n| Length::Px(n as f32 / self.zoom));
                    if let Some(h) = assigned {
                        used.height = Length::Px(h as f32 / self.zoom);
                        used.min_height = Length::Auto;
                        used.max_height = None;
                    }
                    if matches!(used.display, Display::Inline | Display::InlineBlock | Display::InlineFlex) {
                        used.display = if used.display==Display::InlineFlex {Display::Flex}else{Display::Block};
                    }
                    self.styles[child] = std::rc::Rc::new(used);
                }
                self.assigned_item = sized.then_some(child);
                self.walk(child, link, depth + 1);
                self.styles[child] = old;
            }
            self.finish_line(false, 0);
            item.height = (self.flow.y - top).max(0);
            let record = self.boxes[item.nodes[0]].as_ref();
            if !repeated {
                item.natural_height = item.height;
                item.minimum_height = record
                    .map_or(item.height, |record| record.natural_height + item.edges[1]);
            }
            group.wraps_columns |= record.is_some_and(|record|
                matches!(&record.formatting, Some(FormattingContext::Flex(nested)) if nested.wraps_columns));
            item.span = Some(Span {
                start,
                end: self.mark(),
            });
            self.flow = prior;
        }
    }

    fn resize_box(&mut self, node: usize, height: i32, depth: usize) {
        let Some(mut record) = self.boxes[node].take() else {
            return;
        };
        record.height = height.clamp(0, MAX_HEIGHT);
        let outer_width = record.width
            + record.padding[1]
            + record.padding[3]
            + record.border[1]
            + record.border[3];
        let outer_height = record.height
            + record.padding[0]
            + record.padding[2]
            + record.border[0]
            + record.border[2];
        if let Some(item) = record.background {
            self.set_rect(item, record.x, record.y, outer_width, outer_height);
        }
        if let Some(item) = record.background_image {
            self.set_background_rect(item, record.x, record.y, outer_width, outer_height);
        }
        if let Some(item) = record.hit_box {
            if let PaintItem::HitBox { width, height, .. } = &mut self.layout.items[item] {
                *width = outer_width;
                *height = outer_height;
            }
        }
        let alpha=record.borders.map(|item|item.and_then(|item|match self.layout.items.get(item) {
            Some(PaintItem::Rect {alpha,..})=>Some(*alpha),_=>None,
        }).unwrap_or(255));
        let sides=crate::paint::border_segments(record.x,record.y,outer_width,outer_height,record.border,alpha);
        for (side, (x, y, w, h)) in sides.into_iter().enumerate() {
            if let Some(item) = record.borders[side] {
                self.set_rect(item, x, y, w, h);
            }
        }
        if depth < MAX_DEPTH {
            if let Some(formatting) = &mut record.formatting {
                match formatting {
                    FormattingContext::Flex(group) => {
                        let (left, top) = (
                            record.x + record.border[3] + record.padding[3],
                            record.y + record.border[0] + record.padding[0],
                        );
                        // Grid rows are sized after their items were laid out, and
                        // nothing repeats those items.
                        let outer = self.columns_final;
                        self.columns_final |= self.parents[node]
                            .is_some_and(|parent| self.styles[parent].display == Display::Grid);
                        // Columns that need other item widths would overlap when
                        // the items cannot be repeated; keep the measured lines.
                        let measured = (self.columns_final && group.wraps_columns && !group.lines_kept)
                            .then(|| (group.lines.clone(), std::mem::take(&mut self.flex_stale)));
                        self.position_flex(group, left, top, record.width, Some(record.height), depth + 1);
                        if let Some((lines, stale)) = measured {
                            if self.flex_stale && group.lines != lines && group.lines.len() >= lines.len() {
                                #[cfg(test)]
                                flex_column_wrap_tests::probe::repeat_denied();
                                (group.lines, group.lines_kept) = (lines, true);
                                self.position_flex(group, left, top, record.width, Some(record.height), depth + 1);
                            }
                            self.flex_stale = stale;
                        }
                        self.columns_final = outer;
                    }
                    FormattingContext::Grid(group) => {
                        self.position_grid(group, node, Some(record.height), depth + 1);
                        self.grid_budget.incomplete |= !group.complete;
                    }
                }
            }
        }
        self.boxes[node] = Some(record);
    }

    fn resize_flex_item(&mut self, item: &mut FlexItem, outer_height: i32, depth: usize) {
        let outer_height = outer_height.max(item.edges[1]);
        if outer_height == item.height {
            return;
        }
        let content_height = outer_height - item.edges[1];
        if !item.anonymous && self.boxes[item.nodes[0]].is_some() {
            self.resize_box(item.nodes[0], content_height, depth + 1);
        } else if item.replaced {
            if let Some(span) = item.span {
                for atom in &mut self.atoms[span.start.atoms..span.end.atoms] {
                    atom.height = content_height;
                    atom.ascent = content_height;
                    match atom.kind {
                        AtomKind::Image { item: index, .. } => {
                            if let PaintItem::Image { height, .. } = &mut self.layout.items[index] {
                                *height = content_height;
                            }
                        }
                        AtomKind::Control(index) => {
                            let control = &mut self.layout.controls[index];
                            if let Some(image) = &mut control.image {
                                image.height = content_height;
                                control.height = outer_height;
                                atom.height = outer_height;
                                atom.ascent = outer_height;
                            } else {
                                control.height = content_height;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        item.height = outer_height;
    }

    fn pack(pack: FlexPack, free: f64, count: usize, reverse: bool, horizontal: bool) -> (f64, f64) {
        match pack.for_axis(reverse, free, horizontal) {
            FlexPack::End | FlexPack::LogicalEnd => (free, 0.0),
            FlexPack::Center => (free / 2.0, 0.0),
            FlexPack::Between if free > 0.0 && count > 1 => (0.0, free / (count - 1) as f64),
            FlexPack::Around if free > 0.0 && count > 0 => {
                (free / (2 * count) as f64, free / count as f64)
            }
            FlexPack::Evenly if free > 0.0 => {
                (free / (count + 1) as f64, free / (count + 1) as f64)
            }
            // Without space to share, distributed values fall back to the flex
            // container's start side: `space-between` as `safe flow-start` and
            // the others as `safe center`.
            // https://drafts.csswg.org/css-align-3/#distribution-values
            _ => (0.0, 0.0),
        }
    }

    fn position_flex(
        &mut self,
        group: &mut FlexGroup,
        _left: i32,
        _top: i32,
        width: i32,
        height: Option<i32>,
        depth: usize,
    ) -> i32 {
        let row = matches!(
            group.style.flex_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        );
        let reverse = matches!(
            group.style.flex_direction,
            FlexDirection::RowReverse | FlexDirection::ColumnReverse
        );
        // `height` limits the lines, but one that results from the content is no
        // percentage basis: gaps then count percentages as zero.
        // https://drafts.csswg.org/css-gaps-1/#gap-percent
        let definite_height = height.filter(|_| height != group.bounded_height);
        let row_gap = self
            .length(group.style.gap[0], definite_height.unwrap_or(0), &group.style)
            .unwrap_or(0)
            .clamp(0, MAX_WIDTH);
        let column_gap = self
            .length(group.style.gap[1], width, &group.style)
            .unwrap_or(0)
            .clamp(0, MAX_WIDTH);
        if !row {
            let percentage_basis = if group.style.flex_wrap { definite_height } else { height };
            for item in &mut group.items {
                self.flex_parameters(item, false, percentage_basis);
            }
            if group.style.flex_wrap && !group.lines_kept {
                group.lines = Self::flex_lines(&group.items, height, row_gap, false);
            }
            for line in &group.lines {
                let items = &mut group.items[line.clone()];
                if let Some(height) = height {
                    self.flex_sizes(items, height, row_gap, false);
                }
                let (mut exact, mut assigned) = (0.0, 0i32);
                for item in items {
                    exact += item.main;
                    let content = (exact.round() as i32 - assigned).clamp(0, MAX_HEIGHT);
                    assigned += content;
                    self.resize_flex_item(item, content + item.edges[1], depth);
                }
            }
        }
        // Baseline participants use their constrained hypothetical geometry before line sizing.
        if row {
            for item in &mut group.items {
                if Self::flex_baseline_participant(item, &group.style) {
                    let specified = self.dimension(item.style.height, height, &item.style, item.edges[1]);
                    let desired = self.constrained(specified.unwrap_or((item.natural_height-item.edges[1]).max(0)),
                        item.style.min_height, item.style.max_height, height, &item.style, item.edges[1]);
                    self.resize_flex_item(item, desired + item.edges[1], depth);
                }
            }
        }
        let mut cross_sizes = Vec::new();
        let mut line_baselines = Vec::new();
        for line in &group.lines {
            let mut cross = 0;
            let mut above: Option<i32> = None;
            let mut below: Option<i32> = None;
            for item in &group.items[line.clone()] {
                let value = if row {
                    let specified =
                        self.dimension(item.style.height, height, &item.style, item.edges[1]);
                    self.constrained(
                        specified.unwrap_or((item.natural_height - item.edges[1]).max(0)),
                        item.style.min_height,
                        item.style.max_height,
                        height,
                        &item.style,
                        item.edges[1],
                    ) + item.edges[1]
                        + item.margin[0]
                        + item.margin[2]
                } else {
                    width
                };
                if row && Self::flex_baseline_participant(item, &group.style) {
                    let baseline = self.flex_item_first_baseline(item, group.context, _top + item.y) - (_top + item.y);
                    let start = baseline + item.margin[0];
                    let end = value - start;
                    above = Some(above.map_or(start, |v| v.max(start)));
                    below = Some(below.map_or(end, |v| v.max(end)));
                } else { cross = cross.max(value); }
            }
            if let (Some(a), Some(b)) = (above, below) { cross = cross.max(a.saturating_add(b)); }
            line_baselines.push(above);
            cross_sizes.push(cross.max(0));
        }
        let wrap = group.style.flex_wrap;
        if !row && wrap {
            cross_sizes = Self::flex_column_widths(group).collect();
        }
        let cross_gap = if row { row_gap } else { column_gap };
        let natural_cross = cross_sizes.iter().map(|&n| i64::from(n)).sum::<i64>()
            + i64::from(cross_gap) * cross_sizes.len().saturating_sub(1) as i64;
        let natural_cross = natural_cross.clamp(0, i64::from(MAX_HEIGHT)) as i32;
        let natural_height = if row {
            i64::from(natural_cross)
        } else {
            group
                .items
                .iter()
                .map(|i| i64::from(i.height) + i64::from(i.margin[0]) + i64::from(i.margin[2]))
                .sum::<i64>()
                + i64::from(row_gap) * group.items.len().saturating_sub(1) as i64
        };
        let natural_height = natural_height.clamp(0, i64::from(MAX_HEIGHT)) as i32;
        let height_reference = height;
        let height = height.unwrap_or(natural_height).clamp(0, MAX_HEIGHT);
        let container_cross = if row { height } else { width };
        let reverse_cross = group.style.flex_wrap_reverse;
        let mut cross_offset = 0.0;
        let mut cross_extra = 0.0;
        if !wrap {
            if let Some(first) = cross_sizes.first_mut() {
                *first = container_cross;
            }
        } else {
            let spare = container_cross - natural_cross;
            if group.style.align_content == FlexPack::Stretch
                && spare > 0
                && !cross_sizes.is_empty()
            {
                let count = cross_sizes.len() as i32;
                for (i, value) in cross_sizes.iter_mut().enumerate() {
                    *value += spare / count + i32::from((i as i32) < spare % count);
                }
            } else {
                (cross_offset, cross_extra) = Self::pack(
                    group.style.align_content,
                    f64::from(spare),
                    cross_sizes.len(),
                    reverse_cross,
                    !row,
                );
            }
        }
        for (line_index, line) in group.lines.iter().enumerate() {
            let main_size = if row { width } else { height };
            let main_gap = if row { column_gap } else { row_gap };
            let count = line.len();
            let used = group.items[line.clone()]
                .iter()
                .map(|item| {
                    i64::from(if row {
                        item.width + item.edges[0] + item.margin[1] + item.margin[3]
                    } else {
                        item.height + item.margin[0] + item.margin[2]
                    })
                })
                .sum::<i64>()
                + i64::from(main_gap) * count.saturating_sub(1) as i64;
            let used = used.clamp(-i64::from(MAX_HEIGHT), i64::from(MAX_HEIGHT)) as i32;
            let free = main_size - used;
            let (start_side, end_side) = if row {
                if reverse {
                    (1, 3)
                } else {
                    (3, 1)
                }
            } else if reverse {
                (2, 0)
            } else {
                (0, 2)
            };
            let auto_count = group.items[line.clone()]
                .iter()
                .map(|item| {
                    usize::from(item.style.margin[start_side] == Length::Auto)
                        + usize::from(item.style.margin[end_side] == Length::Auto)
                })
                .sum::<usize>();
            let auto_margin = if free > 0 && auto_count > 0 {
                f64::from(free) / auto_count as f64
            } else {
                0.0
            };
            let pack = group.style.justify_content;
            let (mut main_offset, main_extra) = Self::pack(
                pack,
                if auto_margin > 0.0 {
                    0.0
                } else {
                    f64::from(free)
                },
                count,
                reverse,
                row,
            );
            for item in &mut group.items[line.clone()] {
                let (align, safe) = item.style.align_self.unwrap_or(group.style.align_items).unpack();
                let align = match align {
                    FlexAlign::LogicalStart | FlexAlign::SelfStart if reverse_cross => FlexAlign::End,
                    FlexAlign::LogicalEnd | FlexAlign::SelfEnd if reverse_cross => FlexAlign::Start,
                    FlexAlign::LogicalStart | FlexAlign::SelfStart => FlexAlign::Start,
                    FlexAlign::LogicalEnd | FlexAlign::SelfEnd => FlexAlign::End,
                    other => other,
                };
                let (cross_start, cross_end) = match (row, reverse_cross) {
                    (true, false) => (0, 2),
                    (true, true) => (2, 0),
                    (false, false) => (3, 1),
                    (false, true) => (1, 3),
                };
                let cross_size = cross_sizes[line_index];
                if row {
                    let specified = self.dimension(
                        item.style.height,
                        height_reference,
                        &item.style,
                        item.edges[1],
                    );
                    let auto_cross_margins = item.style.margin[0] == Length::Auto
                        || item.style.margin[2] == Length::Auto;
                    let desired = if align == FlexAlign::Stretch
                        && specified.is_none()
                        && !auto_cross_margins
                    {
                        cross_size - item.margin[0] - item.margin[2] - item.edges[1]
                    } else {
                        specified.unwrap_or((item.natural_height - item.edges[1]).max(0))
                    };
                    let desired = self.constrained(
                        desired.max(0),
                        item.style.min_height,
                        item.style.max_height,
                        height_reference,
                        &item.style,
                        item.edges[1],
                    );
                    self.resize_flex_item(item, desired + item.edges[1], depth);
                } else if wrap {
                    let stretches = align == FlexAlign::Stretch
                        && item.style.margin[1] != Length::Auto && item.style.margin[3] != Length::Auto
                        && self.dimension(item.style.width, Some(width), &item.style, item.edges[0]).is_none();
                    item.line_width = if stretches {
                        self.constrained(
                            (cross_size - item.margin[1] - item.margin[3] - item.edges[0]).max(0),
                            item.style.min_width, item.style.max_width, Some(width), &item.style, item.edges[0],
                        ).min(MAX_WIDTH)
                    } else {
                        item.unstretched_width
                    };
                    self.flex_stale |= item.line_width != item.width;
                }
                let outer_cross = if row {
                    item.height
                } else {
                    item.width + item.edges[0]
                };
                let spare =
                    cross_size - outer_cross - item.margin[cross_start] - item.margin[cross_end];
                let auto_start = item.style.margin[cross_start] == Length::Auto;
                let auto_end = item.style.margin[cross_end] == Length::Auto;
                let align_offset = if auto_start || auto_end {
                    if auto_start && spare > 0 {
                        if auto_end {
                            spare / 2
                        } else {
                            spare
                        }
                    } else if reverse_cross && spare < 0 {
                        // Overflowing cross auto margins retain the physical start edge.
                        spare
                    } else {
                        0
                    }
                } else if safe && spare < 0 {
                    // Explicit safe alignment falls back to flex-start, including
                    // the reversed cross-start; auto margins retain precedence.
                    0
                } else {
                    match align {
                        FlexAlign::End => spare,
                        FlexAlign::Center => spare / 2,
                        FlexAlign::Baseline if row => line_baselines[line_index].map_or(0, |shared| {
                            let baseline = self.flex_item_first_baseline(item, group.context, _top + item.y) - (_top + item.y);
                            if reverse_cross {
                                // First-baseline groups use physical self-start, even
                                // when wrap-reverse swaps the line's cross-start.
                                cross_size - shared + baseline - outer_cross - item.margin[2]
                            } else {
                                shared - item.margin[0] - baseline
                            }
                        }),
                        _ => 0,
                    }
                };
                main_offset += f64::from(item.margin[start_side])
                    + if item.style.margin[start_side] == Length::Auto {
                        auto_margin
                    } else {
                        0.0
                    };
                let outer_main = if row {
                    item.width + item.edges[0]
                } else {
                    item.height
                };
                let main = if reverse {
                    f64::from(main_size - outer_main) - main_offset
                } else {
                    main_offset
                };
                let cross = if reverse_cross {
                    (f64::from(container_cross) - cross_offset.round() - f64::from(outer_cross)
                        - f64::from(item.margin[cross_start]) - f64::from(align_offset))
                        .clamp(-f64::from(MAX_HEIGHT), f64::from(MAX_HEIGHT)) as i32
                } else {
                    cross_offset.round() as i32 + item.margin[cross_start] + align_offset
                };
                let (x, y) = if row {
                    (main.round() as i32, cross)
                } else {
                    (cross, main.round() as i32)
                };
                if let Some(span) = item.span {
                    self.move_span(span, x.saturating_sub(item.x), y.saturating_sub(item.y));
                }
                item.x = x;
                item.y = y;
                if let Some(&node)=item.nodes.first() {
                    let mut used=item.margin;
                    if item.style.margin[start_side]==Length::Auto {used[start_side]=(main_offset.round()-(main_offset-auto_margin).round()) as i32;}
                    if item.style.margin[end_side]==Length::Auto {let boundary=main_offset+f64::from(outer_main);used[end_side]=((boundary+auto_margin).round()-boundary.round()) as i32;}
                    if spare>0 {
                        if auto_start {used[cross_start]=used[cross_start].saturating_add(if auto_end{spare/2}else{spare});}
                        if auto_end {used[cross_end]=used[cross_end].saturating_add(if auto_start{spare-spare/2}else{spare});}
                    }
                    self.used_margins.insert(node,used);
                }
                main_offset += f64::from(outer_main + item.margin[end_side] + main_gap)
                    + main_extra
                    + if item.style.margin[end_side] == Length::Auto {
                        auto_margin
                    } else {
                        0.0
                    };
            }
            cross_offset += f64::from(cross_sizes[line_index] + cross_gap) + cross_extra;
        }
        height
    }

    fn flex_item_first_baseline(&self, item: &FlexItem, context: Option<usize>, origin: i32) -> i32 {
        self.flex_item_first_baseline_at_depth(item, context, origin, 0)
    }

    fn flex_item_first_baseline_at_depth(&self, item: &FlexItem, context: Option<usize>, origin: i32, depth: usize) -> i32 {
        let export = |baseline: i32| {
            if item.style.overflow.y.scrollable() && !item.anonymous {
                if let Some(b) = item.nodes.first().and_then(|&node| self.boxes[node].as_ref()) {
                    let height = b.height + b.padding[0] + b.padding[2] + b.border[0] + b.border[2];
                    return baseline.clamp(b.y, b.y.saturating_add(height));
                }
            }
            baseline
        };
        if !item.replaced && !item.anonymous {
            if let Some(&node) = item.nodes.first() {
                if self.boxes[node].as_ref().is_some_and(|b| matches!(b.formatting, Some(FormattingContext::Flex(_)))) {
                    return export(self.flex_container_first_baseline(node, origin.saturating_add(item.height), depth + 1));
                }
            }
            if let Some(baseline) = item.nodes.first().and_then(|&node| self.boxes[node].as_ref())
                .and_then(|b| b.first_empty_baseline.map(|offset| b.y + offset)) { return export(baseline); }
        }
        if let Some(span) = item.span {
            if let Some(atom) = self.atoms[span.start.atoms..span.end.atoms].iter().filter(|a| a.context == context && (
                matches!(a.kind, AtomKind::Text(_) | AtomKind::Control(_) | AtomKind::InlineBlock(_))
                || !item.replaced && matches!(a.kind, AtomKind::Image{node,..} if self.doc.nodes[node].namespace == crate::html::Namespace::Html
                    && matches!(&self.doc.nodes[node].kind,NodeKind::Element{tag,..} if tag=="img") && !self.styles[node].display.block_level())
            )).min_by_key(|a| a.line) { return export(atom.y + atom.ascent); }
        }
        origin.saturating_add(item.height)
    }

    fn flex_baseline_participant(item: &FlexItem, style: &Style) -> bool {
        item.style.align_self.unwrap_or(style.align_items) == FlexAlign::Baseline
            && item.style.margin[0] != Length::Auto && item.style.margin[2] != Length::Auto
    }

    fn inline_flex_baseline(&self,index:usize,fallback:i32)->i32{
        self.flex_container_first_baseline(index, fallback, 0)
    }

    fn flex_container_first_baseline(&self, index: usize, fallback: i32, depth: usize) -> i32 {
        if depth >= MAX_DEPTH { return fallback; }
        let Some(record)=self.boxes[index].as_ref()else{return fallback;};
        let Some(FormattingContext::Flex(group))=record.formatting.as_ref()else{return fallback;};
        let Some(line)=group.lines.first()else{return fallback;};
        let items=&group.items[line.clone()];
        let shared = matches!(group.style.flex_direction, FlexDirection::Row | FlexDirection::RowReverse)
            .then(|| items.iter().find(|item| Self::flex_baseline_participant(item, &group.style))).flatten();
        shared.or_else(|| items.first()).map_or(fallback, |item| {
            self.flex_item_first_baseline_at_depth(item, group.context, record.y + record.border[0] + record.padding[0] + item.y, depth)
        })
    }

    fn inline_block(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) {
        let available = (self.flow.right - self.flow.left).max(1);
        let margin = self.edges(style.margin, available, style, true);
        let padding = self.edges(style.padding, available, style, false);
        let border = self.border(style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let room = (available - margin[1] - margin[3] - horizontal).max(0);
        let width = self
            .dimension(style.width, Some(available), style, horizontal)
            .unwrap_or_else(|| {
                // Intrinsic widths are needed only for automatic shrink-to-fit.
                let intrinsic = self.intrinsic(index, depth);
                room.max((intrinsic.minimum - horizontal).max(0))
                    .min((intrinsic.preferred - horizontal).max(0))
            });
        let width = self
            .constrained(
                width,
                style.min_width,
                style.max_width,
                Some(available),
                style,
                horizontal,
            )
            .min(MAX_WIDTH);
        let outer_width = width + horizontal;
        let gap = if self.flow.space_pending && !self.flow.atoms.is_empty() {
            self.flow.pending_space_width
        } else {
            0
        };
        if !matches!(self.flow.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap | WhiteSpace::Pre)
            && !self.flow.atoms.is_empty()
            && self.flow.x + gap + margin[3] + outer_width + margin[1] > self.flow.right
        {
            self.finish_line(false, 0);
        } else {
            self.flow.x += gap;
        }
        let x = self.flow.x + margin[3];
        let y = self.flow.y + margin[0];
        let minimum_line_height = self.line_metrics(style);
        let previous = std::mem::replace(
            &mut self.flow,
            Flow::new(0, outer_width.max(1), 0, style.align, style.white_space, minimum_line_height),
        );
        let previous_context = self.inline_context.replace(index);
        let separator = self.pending_separator;
        let start = self.mark();
        let mut used = style.clone();
        used.display = if used.display==Display::InlineFlex {Display::Flex}else{Display::Block};
        used.width = Length::Px(width as f32 / self.zoom);
        used.min_width = Length::Auto;
        used.max_width = None;
        used.border_box = false;
        used.margin = [Length::Px(0.0); 4];
        // Percentage edges refer to the containing block, not the shrunken box.
        used.padding = padding.map(|n| Length::Px(n as f32 / self.zoom));
        used.border_width = border.map(|n| Length::Px(n as f32 / self.zoom));
        let vertical = padding[0] + padding[2] + border[0] + border[2];
        used.height = self
            .dimension(style.height, previous.definite_height, style, vertical)
            .map(|n| Length::Px(n as f32 / self.zoom))
            .unwrap_or(Length::Auto);
        used.min_height = self
            .dimension(style.min_height, previous.definite_height, style, vertical)
            .map(|n| Length::Px(n as f32 / self.zoom))
            .unwrap_or(Length::Auto);
        used.max_height = style
            .max_height
            .and_then(|n| self.dimension(n, previous.definite_height, style, vertical))
            .map(|n| Length::Px(n as f32 / self.zoom));
        self.block(index, &used, link, depth);
        let height = self.flow.y.max(0);
        let span = Span {
            start,
            end: self.mark(),
        };
        // Clamp the selected scroll-container baseline to its border box.
        let baseline = if style.display==Display::InlineFlex {
            let synthesized=height.saturating_add(margin[2]);
            let selected=self.inline_flex_baseline(index,synthesized);
            if style.overflow.y.scrollable(){selected.clamp(0,height)}else{selected}
        }
            else if style.overflow.y.scrollable() {height.saturating_add(margin[2]).clamp(0,height)}
            else if let Some(baseline)=self.boxes[index].as_ref().and_then(|b|b.last_empty_baseline.map(|offset|b.y+offset)) {baseline}
            else {self.atoms[start.atoms..span.end.atoms]
            .iter()
            .filter(|atom| atom.context == Some(index))
            .max_by_key(|atom| atom.line)
            .map_or(height.saturating_add(margin[2]), |atom| atom.y + atom.ascent)};
        if let Some(first) = self.layout.runs.get_mut(start.runs) {
            first.separator_before = if start.runs == 0 { "" } else { separator };
            self.pending_separator = "";
        } else {
            self.pending_separator = separator;
        }
        self.flow = previous;
        self.inline_context = previous_context;
        self.move_span(span, x, y);
        self.used_margins.insert(index,margin);
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::InlineBlock(span),
            x,
            y,
            width: outer_width,
            height,
            ascent: baseline,
            line: self.line_number,
            link,
            control: self.active_label.filter(|_| link.is_none()),
            context: self.inline_context,
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        if !style.skip_contents && !self.closed_details.contains_key(&index) {
            self.retain_inline_strut();
        }
        self.flow.x = (x + outer_width + margin[1]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.flow.ascent = self.flow.ascent.max(baseline + margin[0]);
        self.flow.descent = self.flow.descent.max(height - baseline + margin[2]);
        self.flow.line_height = self.flow.line_height.max(height + margin[0] + margin[2]);
        self.flow.space_pending = false;
        // The completed outer atom is independent of its inner flow's lines.
        // This witnesses outer admission, not complete inner traversal.
        self.last_inline_unforced = (!style.skip_contents && !self.closed_details.contains_key(&index)
            && !self.finished()).then_some((index, false));
    }

    fn inline(&mut self, index: usize, style: &Style, link: Option<usize>, depth: usize) {
        self.inline_boxes[index] = true;
        let parent_white_space = self.flow.white_space;
        let parent_inline_strut = self.flow.inline_strut;
        if !style.skip_contents && !self.closed_details.contains_key(&index) {
            let (ascent, descent) = self.line_metrics(style);
            self.flow.inline_strut = Some(parent_inline_strut.map_or((ascent, descent),
                |(a, d)| (a.max(ascent), d.max(descent))));
        }
        self.flow.white_space = style.white_space;
        let available = (self.flow.right - self.flow.left).max(1);
        let padding = self.edges(style.padding, available, style, false);
        let margin = self.edges(style.margin, available, style, true);
        let border = self.border(style, available);
        let before = self.layout.items.len();
        let start = self.atoms.len();
        let start_line = self.flow.completed_lines;
        let start_y = self.flow.y;
        let mut strut_only_subtree = true;
        let mut unforced_subtree = true;
        if padding[3] != 0 || border[3] != 0 { self.hanging_edge_barrier(); }
        self.flow.x = self
            .flow
            .x
            .saturating_add(padding[3] + border[3] + margin[3])
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        for &child in self.layout_children(index) {
            if self.finished() { break; }
            // Accept only this completed child, never a stale result from an
            // earlier walk or an unvisited/refused suffix. No extra tree scan.
            self.last_inline_unforced = None;
            self.walk(child, link, depth + 1);
            let unforced = if depth < MAX_DEPTH && child < self.styles.len() {
                self.doc.nodes.get(child).and_then(|node| match &node.kind {
                    NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } => Some(true),
                    NodeKind::Text(text) | NodeKind::Cdata(text) if text.is_empty() => Some(true),
                    NodeKind::Text(_) | NodeKind::Cdata(_) | NodeKind::Element { .. } =>
                        self.last_inline_unforced.filter(|(node, _)| *node == child)
                            .map(|(_, strut_only)| strut_only),
                    _ => None,
                })
            } else { None };
            strut_only_subtree &= unforced == Some(true);
            unforced_subtree &= unforced.is_some();
            if self.finished() {
                break;
            }
        }
        // Newly emitted atoms on the same unsaturated line also retain the
        // enclosing inline's first-font strut. With a zero block minimum,
        // exact unforced outcomes exclude invisible zero-height line breaks.
        // Wrapped or forced subtrees remain outside this bounded witness.
        let occupied_line = self.flow.completed_lines == start_line && start_line < usize::MAX
            && self.flow.y == start_y
            && (self.flow.minimum_line_height > 0 || unforced_subtree) && start_y < MAX_HEIGHT
            && self.flow.atoms.last().is_some_and(|atom| *atom >= start)
            && !style.skip_contents && !self.closed_details.contains_key(&index);
        // Without inline-axis edges, strut-only output adds no atom and an
        // otherwise empty line remains phantom.
        if (strut_only_subtree || occupied_line) && !self.finished() {
            let (ascent, descent) = self.line_metrics(style);
            self.flow.ascent = self.flow.ascent.max(ascent);
            self.flow.descent = self.flow.descent.max(descent);
            self.flow.line_height = self.flow.line_height.max(ascent.saturating_add(descent));
            // Inline-axis edges prevent an empty line from being phantom.
            // An admitted zero-glyph atom gives decorations a real fragment
            // without adding DOM text, glyph ink or advance of its own.
            if strut_only_subtree && [padding[1], padding[3], border[1], border[3], margin[1], margin[3]]
                .iter().any(|edge| *edge != 0)
            {
                self.flow.empty_inline_predecessor = self.flow.atoms.last().copied()
                    .and_then(|index| match self.atoms[index].kind {
                        AtomKind::Text(run) if self.layout.runs[run].text.is_empty() =>
                            self.flow.empty_inline_predecessor,
                        _ => Some(index),
                    });
                self.place_text(String::new(), style, link);
            }
        }
        if padding[1] != 0 || border[1] != 0 { self.hanging_edge_barrier(); }
        self.flow.x = self
            .flow
            .x
            .saturating_add(padding[1] + border[1] + margin[1])
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        // Final atom positions include descendants of a nested inline. Use
        // their union for the inline's bounding readback, including wrappers
        // that contain only child elements and no direct text node.
        if self.doc.scripting_enabled && start < self.atoms.len() && !self.finished()
            && self.doc.nodes[index].namespace == crate::html::Namespace::Html
        {
            self.text_inline_boxes.push(TextInlineBox {
                node: index,
                edges: std::array::from_fn(|i| padding[i] + border[i]),
            });
        }
        if self.decorations.len() < 8_192
            && (style.background.is_some()
                || border.iter().any(|width| *width > 0)
                || ((link.is_some() || self.active_label.is_some())
                    && padding.iter().any(|n| *n > 0)))
        {
            self.decorations.push(Decoration {
                node: index,
                radius: 0.0,
                before,
                depth,
                start,
                end: self.atoms.len(),
                background: style.background,
                border,
                padding,
                colors: style.border_color.map(|color| color.unwrap_or(style.color)),
                alpha: style.border_alpha,
                items: Vec::new(),
                context: self.inline_context,
                link,
                control: self.active_label.filter(|_| link.is_none()),
            });
        }
        self.flow.white_space = parent_white_space;
        self.flow.inline_strut = parent_inline_strut;
        // Suppressed/projected children are not a fully visited subtree proof.
        self.last_inline_unforced = (unforced_subtree && !style.skip_contents
            && !self.closed_details.contains_key(&index) && !self.finished())
            .then_some((index, strut_only_subtree));
    }

    fn text(&mut self, text: &str, style: &Style, link: Option<usize>) -> Option<bool> {
        if matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap) {
            let unforced = self.pre_text(text, style, link);
            return unforced.then_some(text.is_empty());
        }
        let mut strut_only = true;
        let mut unforced = true;
        let mut word = String::new();
        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            if matches!(style.white_space, WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap) && matches!(character, '\r' | '\n') {
                strut_only = false;
                unforced = false;
                if character == '\r' && characters.peek() == Some(&'\n') {
                    characters.next();
                }
                if !word.is_empty() {
                    self.word(&word, style, link, false);
                    word.clear();
                }
                self.finish_line(true, self.line_height(style));
                self.separate("\n");
                if self.finished() { return None; }
                continue;
            }
            if matches!(character, ' ' | '\t' | '\r' | '\n' | '\u{000c}') {
                if !word.is_empty() {
                    self.word(&word, style, link, false);
                    word.clear();
                }
                if !self.flow.space_pending { self.flow.pending_space_width = self.collapsed_space_width(style); self.flow.pending_space_letter = self.letter_spacing(style); }
                self.flow.space_pending = true;
                self.separate(" ");
                if self.finished() {
                    return None;
                }
            } else {
                strut_only = false;
                word.push(character);
            }
        }
        if !word.is_empty() {
            self.word(&word, style, link, true);
        }
        (unforced && !self.finished()).then_some(strut_only)
    }


    /// Scan admitted word units, including bounded collapsed Latin-1 letters.
    /// Restart native metrics at real lines/runs; general segmentation stays separate.
    fn emergency_ascii(&mut self, text: &str, style: &Style, link: Option<usize>) {
        let font = self.font_spec(style);
        let advance = self.space_width(style);
        let letter = self.letter_spacing(style);
        let spacing = self.preserved_word_spacing(text, style);
        let mut pen = crate::text::Pen::default();
        let mut chunk = String::new();
        let mut width = 0i32;
        for character in text.chars() {
            if self.finished() { break; }
            // Storage boundaries preserve the byte ceiling before appending a
            // complete UTF8 scalar; they do not introduce a line opportunity.
            if chunk.len() + character.len_utf8() > 4_096 {
                self.place_text(std::mem::take(&mut chunk), style, link);
                if self.finished() { break; }
                pen = crate::text::Pen::default();
                width = 0;
            }
            let pair = chunk.chars().next_back().is_some_and(crate::text::letter_unit)
                && crate::text::letter_unit(character);
            let unit = advance.saturating_add(if advance > 0 && crate::text::is_word_separator(character) { spacing } else { 0 });
            let mut trial = pen.clone();
            let mut next = font.as_ref().map_or_else(
                || width.saturating_add(unit).saturating_add(if pair { letter } else { 0 }),
                |font| font.advance_pen_letter_spaced(&mut trial, character, spacing, letter),
            );
            let mut encoded = [0; 4];
            let first = character.encode_utf8(&mut encoded);
            let edge = self.letter_boundary(if chunk.is_empty() { first } else { &chunk }, style);
            if self.flow.x.saturating_add(edge).saturating_add(next) > self.flow.right
                && (!self.flow.atoms.is_empty() || !chunk.is_empty())
            {
                if !chunk.is_empty() { self.place_text(std::mem::take(&mut chunk), style, link); }
                self.finish_line(false, 0);
                if self.finished() { break; }
                trial = crate::text::Pen::default();
                next = font.as_ref().map_or(unit,
                    |font| font.advance_pen_letter_spaced(&mut trial, character, spacing, letter));
            }
            chunk.push(character);
            pen = trial;
            width = next;
            if chunk.len() >= 4_096 {
                self.place_text(std::mem::take(&mut chunk), style, link);
                pen = crate::text::Pen::default();
                width = 0;
            }
        }
        if !chunk.is_empty() && !self.finished() { self.place_text(chunk, style, link); }
    }

    fn ascii_unit_minimum(&self, text: &str, style: &Style) -> i32 {
        let font = self.font_spec(style);
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        text.char_indices().map(|(i, character)| font.as_ref().map_or_else(
            || advance.saturating_add(if advance > 0 && crate::text::is_word_separator(character) { spacing } else { 0 }),
            |font| font.measure_word_spaced(&text[i..i + character.len_utf8()], spacing))).max().unwrap_or(0).clamp(0, MAX_WIDTH)
    }

    // Only ordinary, edge-free inline boxes may join this bounded preview.
    // Unsupported formatting keeps the existing placement path.
    fn word_preview_whitespace(&self, mode: WhiteSpace) -> bool {
        match self.styles[self.current_node].white_space {
            WhiteSpace::Normal | WhiteSpace::PreLine => matches!(mode, WhiteSpace::Normal | WhiteSpace::PreLine),
            WhiteSpace::PreWrap | WhiteSpace::BreakSpaces => matches!(mode, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces),
            _ => false,
        }
    }

    fn word_preview_inline(&self, node: usize) -> bool {
        let style = &self.styles[node];
        matches!(self.doc.nodes[node].kind, NodeKind::Element { .. })
            && self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && !self.closed_details.contains_key(&node)
            && !style.display.block_level() && !style.display.atomic_inline()
            && self.word_preview_whitespace(style.white_space)
            && {
                let available = (self.flow.right - self.flow.left).max(1);
                let padding = self.edges(style.padding, available, style, false);
                let margin = self.edges(style.margin, available, style, true);
                let border = self.border(style, available);
                [padding[1], padding[3], margin[1], margin[3], border[1], border[3]]
                    .iter().all(|edge| *edge == 0)
            }
    }

    fn preview_ascii_fragment(&self, text: &str, style: &Style, width: &mut i32,
        previous_letter: &mut Option<i32>, remaining: &mut usize) -> Option<()> {
        if text.len() > *remaining { return None; }
        *remaining -= text.len();
        // Match actual storage runs, including native pen restarts and the
        // letter boundary between runs. No combined string or DOM text copy.
        for chunk in word_storage_chunks(text) {
            if self.finished() { return None; }
            let letter = self.letter_edge(chunk.chars().next(), style);
            let spacing = self.preserved_word_spacing(chunk, style);
            let shaped = self.spaced_shape(chunk, style, spacing);
            let advance = shaped.as_ref().map_or_else(
                || (chunk.chars().count() as i32).saturating_mul(self.space_width(style)), Shape::width);
            *width = width.saturating_add(letter_average(*previous_letter, letter))
                .saturating_add(advance);
            *previous_letter = self.letter_edge(chunk.chars().next_back(), style);
        }
        Some(())
    }

    /// At an existing collapsed-space opportunity, measure the supported word
    /// across text nodes before choosing its line. Emergency wrapping remains
    /// a separate policy. The sibling index avoids rescanning a wide parent's
    /// prefix for every text node.
    fn fragmented_ascii_word_width(&self, word: &str, style: &Style) -> Option<i32> {
        if self.next_siblings.is_empty() { return None; }
        let mut width = 0;
        let mut letter = None;
        let mut remaining = crate::text::MAX_SHAPED_CHARACTERS;
        self.preview_ascii_fragment(word, style, &mut width, &mut letter, &mut remaining)?;
        self.fragmented_ascii_word_suffix_width(width, letter, remaining)
    }

    // Continue from the actual current-fragment pen width. Preserved text may
    // include spaces/tabs before that fragment; never reshape or copy them.
    fn fragmented_ascii_word_suffix_width(&self, mut width: i32, mut letter: Option<i32>,
        mut remaining: usize) -> Option<i32> {
        if self.next_siblings.is_empty() { return None; }
        let mut node = self.current_node;
        let mut depth = 0usize;
        let mut ancestor = node;
        while let Some(parent) = self.parents[ancestor] {
            depth += 1;
            if depth > MAX_DEPTH { return None; }
            ancestor = parent;
        }
        let mut enter = false;
        // Reuse the traversal and shaping ceilings. A refused/cancelled preview
        // never fabricates a completed suffix or changes the normal fallback.
        for _ in self.visits..40_000 {
            if self.finished() || depth > MAX_DEPTH { return None; }
            if enter {
                let next_style = &self.styles[node];
                match &self.doc.nodes[node].kind {
                    NodeKind::Text(text) | NodeKind::Cdata(text) => {
                        if !self.word_preview_whitespace(next_style.white_space) { return None; }
                        let length = text.char_indices().take_while(|(index, character)| {
                            *index <= remaining && collapsed_word_character(*character)
                        }).map(|(index, character)| index + character.len_utf8()).last().unwrap_or(0);
                        self.preview_ascii_fragment(&text[..length], next_style,
                            &mut width, &mut letter, &mut remaining)?;
                        if length < text.len() {
                            let delimiter = text.as_bytes()[length];
                            return (matches!(delimiter, b' ' | b'\t' | b'\r' | b'\n')
                                || delimiter == 0x0c && matches!(next_style.white_space, WhiteSpace::Normal | WhiteSpace::PreLine))
                                .then_some(width);
                        }
                    }
                    NodeKind::Element { tag, .. } => {
                        let skip = next_style.display == Display::None
                            || forms::kind(self.doc, node) == Some(Kind::Hidden)
                            || matches!(next_style.position, Position::Absolute | Position::Fixed)
                            || matches!(tag.as_str(), "head" | "title" | "script" | "style" | "link"
                                | "meta" | "base" | "template" | "iframe" | "object" | "datalist")
                            || (tag == "noscript" && self.doc.scripting_enabled);
                        if !skip {
                            if tag == "br" || next_style.display.block_level()
                                || next_style.display.atomic_inline() || self.replaced_image(node)
                                || self.video(node) || self.canvas(node) || self.vector(node)
                                || forms::kind(self.doc, node).is_some() { return Some(width); }
                            if !self.word_preview_inline(node) { return None; }
                            if let Some(&child) = self.layout_children(node).first() {
                                node = child;
                                depth += 1;
                                continue;
                            }
                        }
                    }
                    _ => {}
                }
            }
            let next = self.next_siblings[node];
            if next != usize::MAX {
                node = next;
                enter = true;
            } else {
                let Some(parent) = self.parents[node] else { return Some(width); };
                if self.styles[parent].display.block_level() || self.styles[parent].display.atomic_inline() {
                    return Some(width);
                }
                if !self.word_preview_inline(parent) { return None; }
                node = parent;
                depth = depth.saturating_sub(1);
                enter = false;
            }
        }
        None
    }

    fn word(&mut self, word: &str, style: &Style, link: Option<usize>, at_node_end: bool) {
        let ascii_word = word.chars().all(collapsed_word_character);
        // Empty-inline geometry markers do not introduce word boundaries.
        // Cache their predecessor at emission rather than scanning backward.
        let previous = self.flow.atoms.last().copied().and_then(|index| {
            match self.atoms[index].kind {
                AtomKind::Text(run) if self.layout.runs[run].text.is_empty() =>
                    self.flow.empty_inline_predecessor,
                _ => Some(index),
            }
        });
        let has_wrap_content = previous.is_some() || self.flow.space_pending
            || self.flow.preserved_break_after;
        let continues_ascii_word = ascii_word && !self.flow.space_pending
            && !self.flow.preserved_break_after
            && previous.is_some_and(|index| match self.atoms[index].kind {
                AtomKind::Text(run) => self.layout.runs[run].text.chars().next_back()
                    .is_some_and(collapsed_word_character),
                _ => false,
            });
        self.flow.preserved_break_after = false;
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(word, style);
        let shaped = self.spaced_shape(word, style, spacing);
        let characters: Vec<char> = word.chars().collect();
        let space_letter = (self.flow.space_pending && !self.flow.atoms.is_empty()).then_some(self.flow.pending_space_letter);
        let gap = if space_letter.is_some() {
            self.flow.pending_space_width.saturating_add(letter_average(self.previous_letter_spacing(), space_letter))
        } else { 0 };
        let boundary = letter_average(space_letter.or_else(|| self.previous_letter_spacing()), self.letter_edge(word.chars().next(), style));
        let word_width = shaped.as_ref().map_or_else(
            || (characters.len().min(MAX_HEIGHT as usize) as i32).saturating_mul(advance),
            Shape::width,
        );
        let wrap_width = if at_node_end && ascii_word && self.flow.space_pending
            && !self.flow.atoms.is_empty()
            && matches!(style.white_space, WhiteSpace::Normal | WhiteSpace::PreLine) {
            self.fragmented_ascii_word_width(word, style).unwrap_or(word_width)
        } else { word_width };
        if !matches!(style.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap)
            && !self.flow.atoms.is_empty() && has_wrap_content && !continues_ascii_word
            && self.flow.x.saturating_add(gap).saturating_add(boundary).saturating_add(wrap_width) > self.flow.right
        {
            self.finish_line(false, 0);
        } else {
            self.flow.x = self.flow.x.saturating_add(gap);
            self.flow.letter_after_space = space_letter;
        }
        self.flow.space_pending = false;
        if matches!(style.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap) {
            self.place_text(word.to_owned(), style, link);
            return;
        }
        if ascii_word {
            if style.overflow_wrap.enabled(style.white_space) {
                self.emergency_ascii(word, style, link);
                return;
            }
            // An admitted segment has no internal normal soft wrap.
            // Keep the byte ceiling and UTF8 boundaries without adding a line.
            for chunk in word_storage_chunks(word) {
                if self.finished() { break; }
                self.place_text(chunk.to_owned(), style, link);
            }
            return;
        }
        let mut offset = 0;
        while offset < characters.len() && !self.finished() {
            let available = self.flow.right - self.flow.x;
            let count = shaped
                .as_ref()
                .map_or_else(
                    || (available / advance).max(1) as usize,
                    |shape| shape.fitting_count(offset, available).max(1),
                )
                .min(characters.len() - offset);
            let text: String = characters[offset..offset + count].iter().collect();
            self.place_text(text, style, link);
            offset += count;
            if offset < characters.len() {
                self.finish_line(false, 0);
            }
        }
    }

    fn pre_text(&mut self, text: &str, style: &Style, link: Option<usize>) -> bool {
        if text.is_empty() || self.finished() { return !self.finished(); }
        if self.flow.space_pending {
            // A collapsed space before preserved content still owns its advance.
            // A leading forced break trims it; empty text above consumes nothing.
            if !self.flow.atoms.is_empty() && !text.starts_with(['\r', '\n']) {
                let space = Some(self.flow.pending_space_letter);
                self.flow.x = self.flow.x.saturating_add(self.flow.pending_space_width)
                    .saturating_add(letter_average(self.previous_letter_spacing(), space)).clamp(-MAX_HEIGHT, MAX_HEIGHT);
                self.flow.letter_after_space = space;
            }
            self.flow.space_pending = false;
        }
        let tab_space = if text.contains('\t') { self.tab_space_width(self.current_node, style) } else { 0 };
        if !preserved_word_text(text) || !matches!(style.white_space, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces) {
            // Keep unsupported Unicode on its existing producer; the admitted
            // Latin-1 letters and NBSP use bounded word-aware opportunities.
            self.flow.preserved_break_after = false;
            return self.unwrapped_pre_text(text, style, link, tab_space);
        }
        let font = self.font_spec(style);
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        let letter = self.letter_spacing(style);
        let mut chunk = String::new();
        let mut pen = crate::text::Pen::default();
        let mut width = 0i32;
        let mut boundary = self.flow.preserved_break_after;
        let flush = |engine: &mut Self, chunk: &mut String, pen: &mut crate::text::Pen, width: &mut i32| {
            if !chunk.is_empty() {
                engine.unwrapped_pre_text(&std::mem::take(chunk), style, link, tab_space);
            }
            *pen = crate::text::Pen::default();
            *width = 0;
        };
        let append = |engine: &mut Self, text: &str, chunk: &mut String, pen: &mut crate::text::Pen, width: &mut i32| {
            for character in text.chars() {
                if engine.finished() { break; }
                if chunk.len() + character.len_utf8() > 4_096 {
                    flush(engine, chunk, pen, width);
                    if engine.finished() { break; }
                }
                let pair = chunk.chars().next_back().is_some_and(crate::text::letter_unit) && crate::text::letter_unit(character);
                *width = font.as_ref().map_or(width.saturating_add(advance).saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }).saturating_add(if pair { letter } else { 0 }), |font| font.advance_pen_letter_spaced(pen, character, spacing, letter));
                chunk.push(character);
                if chunk.len() >= 4_096 { flush(engine, chunk, pen, width); }
            }
        };
        let mut offset = 0;
        let mut unforced = true;
        while offset < text.len() && !self.finished() {
            let tail = &text[offset..];
            match tail.as_bytes()[0] {
                b'\r' | b'\n' => {
                    unforced = false;
                    let bytes = if tail.starts_with("\r\n") { 2 } else { 1 };
                    flush(self, &mut chunk, &mut pen, &mut width);
                    self.unwrapped_pre_text(&tail[..bytes], style, link, tab_space);
                    boundary = false;
                    offset += bytes;
                }
                b'\t' => {
                    flush(self, &mut chunk, &mut pen, &mut width);
                    let gap = self.tab_advance(self.flow.x - self.flow.left, style, tab_space);
                    if style.white_space == WhiteSpace::BreakSpaces && (boundary || style.overflow_wrap.enabled(style.white_space)) && !self.flow.atoms.is_empty()
                        && self.flow.x.saturating_add(gap) > self.flow.right
                    { self.finish_line(false, 0); }
                    self.unwrapped_pre_text("\t", style, link, tab_space);
                    boundary = true;
                    offset += 1;
                }
                b' ' => {
                    let mut trial = pen.clone();
                    let next = font.as_ref().map_or(width.saturating_add(advance).saturating_add(spacing).saturating_add(if chunk.chars().next_back().is_some_and(crate::text::letter_unit) { letter } else { 0 }), |font| font.advance_pen_letter_spaced(&mut trial, ' ', spacing, letter));
                    let edge = self.letter_boundary(if chunk.is_empty() { " " } else { &chunk }, style);
                    if style.white_space == WhiteSpace::BreakSpaces && (boundary || style.overflow_wrap.enabled(style.white_space))
                        && (!self.flow.atoms.is_empty() || !chunk.is_empty())
                        && self.flow.x.saturating_add(edge).saturating_add(next) > self.flow.right
                    {
                        flush(self, &mut chunk, &mut pen, &mut width);
                        self.finish_line(false, 0);
                    }
                    append(self, " ", &mut chunk, &mut pen, &mut width);
                    boundary = true;
                    offset += 1;
                }
                _ => {
                    let bytes = tail.find([' ', '\t', '\r', '\n']).unwrap_or(tail.len());
                    let word = &tail[..bytes];
                    if boundary && (!self.flow.atoms.is_empty() || !chunk.is_empty()) {
                        let preview = preserved_spacing_preview(word, font.as_ref(), advance,
                            pen.clone(), width, chunk.len(),
                            chunk.chars().next_back().is_some_and(crate::text::letter_unit),
                            spacing, letter, || !self.finished());
                        let Some(mut next) = preview else { break; };
                        if bytes == tail.len() && word.chars().all(collapsed_word_character) {
                            if let Some(remaining) = crate::text::MAX_SHAPED_CHARACTERS
                                .checked_sub(chunk.len().saturating_add(word.len())) {
                                next = self.fragmented_ascii_word_suffix_width(next,
                                    self.letter_edge(word.chars().next_back(), style), remaining).unwrap_or(next);
                            }
                        }
                        let edge = self.letter_boundary(if chunk.is_empty() { word } else { &chunk }, style);
                        if self.flow.x.saturating_add(edge).saturating_add(next) > self.flow.right {
                            flush(self, &mut chunk, &mut pen, &mut width);
                            self.finish_line(false, 0);
                        }
                    }
                    if style.overflow_wrap.enabled(style.white_space) && word.chars().all(collapsed_word_character) {
                        flush(self, &mut chunk, &mut pen, &mut width);
                        self.flow.preserved_break_after = false;
                        self.emergency_ascii(word, style, link);
                    } else { append(self, word, &mut chunk, &mut pen, &mut width); }
                    boundary = false;
                    offset += bytes;
                }
            }
        }
        flush(self, &mut chunk, &mut pen, &mut width);
        self.flow.preserved_break_after = boundary;
        self.flow.space_pending = false;
        unforced && offset == text.len() && !self.finished()
    }

    fn unwrapped_pre_text(&mut self, text: &str, style: &Style, link: Option<usize>, tab_space: i32) -> bool {
        let advance = self.space_width(style);
        let spacing = self.preserved_word_spacing(text, style);
        let letter = self.letter_spacing(style);
        let font = self.font_spec(style);
        let mut chunk = String::new();
        let mut chunk_width = 0i32;
        let mut pen = crate::text::Pen::default();
        let flush = |engine: &mut Self, chunk: &mut String| {
            if !chunk.is_empty() {
                engine.place_text(std::mem::take(chunk), style, link);
            }
        };
        let bounded_wrap = matches!(style.white_space, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces) && preserved_word_text(text);
        let wrap = !text.is_ascii() && !bounded_wrap && matches!(style.white_space, WhiteSpace::PreWrap | WhiteSpace::BreakSpaces);
        let mut characters = text.chars().peekable();
        let mut unforced = true;
        while let Some(character) = characters.next() {
            if self.finished() {
                unforced = false;
                break;
            }
            if character == '\n' || character == '\r' {
                unforced = false;
                if character == '\r' && characters.peek() == Some(&'\n') {
                    characters.next();
                }
                flush(self, &mut chunk);
                chunk_width = 0;
                pen = crate::text::Pen::default();
                self.finish_line(true, self.line_height(style));
                self.separate("\n");
                continue;
            }
            if character == '\t' {
                flush(self, &mut chunk);
                chunk_width = 0;
                pen = crate::text::Pen::default();
                let gap = self.tab_advance(self.flow.x - self.flow.left, style, tab_space);
                // A tab is a single positioning operation, including fractional
                // and zero intervals; never expand a large interval into spaces.
                // A blank atom preserves tab-only line height without painting ink.
                let run_index = self.layout.runs.len();
                let atom_index = self.atoms.len();
                self.place_text(String::new(), style, link);
                // The preceding chunk may exhaust a real admission limit.
                // Never modify a prior atom when this blank run was refused.
                if self.layout.runs.len() != run_index + 1 || self.atoms.len() != atom_index + 1 {
                    unforced = false;
                    break;
                }
                let run = &mut self.layout.runs[run_index];
                run.pixel_width = gap;
                // The empty shape (when a font exists) paints no glyph; the
                // logical character remains selectable and survives separator
                // normalization and atomic-inline boundary restoration.
                run.text.push('\t');
                self.atoms[atom_index].width = gap;
                self.flow.x = self.flow.x.saturating_add(gap).min(MAX_HEIGHT);
                continue;
            }
            if bounded_wrap && chunk.len() + character.len_utf8() > 4_096 {
                flush(self, &mut chunk);
                if self.finished() { break; }
                chunk_width = 0;
                pen = crate::text::Pen::default();
            }
            let pair = chunk.chars().next_back().is_some_and(crate::text::letter_unit) && crate::text::letter_unit(character);
            let mut next_width = font.as_ref().map_or(chunk_width.saturating_add(advance).saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }).saturating_add(if pair { letter } else { 0 }), |font| {
                font.advance_pen_letter_spaced(&mut pen, character, spacing, letter)
            });
            let edge = if chunk.is_empty() { letter_average(self.flow.letter_after_space.or_else(|| self.previous_letter_spacing()), self.letter_edge(Some(character), style)) } else { self.letter_boundary(&chunk, style) };
            if wrap && self.flow.x.saturating_add(edge).saturating_add(next_width) > self.flow.right {
                flush(self, &mut chunk);
                pen = crate::text::Pen::default();
                next_width = font.as_ref().map_or(advance.saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 }), |font| font.advance_pen_letter_spaced(&mut pen, character, spacing, letter));
                self.finish_line(false, 0);
            }
            chunk.push(character);
            chunk_width = next_width;
            // Bound a run and prevent quadratic recounting on long preserved lines.
            if chunk.len() >= 4_096 {
                flush(self, &mut chunk);
                chunk_width = 0;
                pen = crate::text::Pen::default();
            }
        }
        flush(self, &mut chunk);
        self.flow.space_pending = false;
        unforced && !self.finished()
    }

    fn add_run(
        &mut self,
        text: String,
        x: i32,
        y: i32,
        style: &Style,
        link: Option<usize>,
    ) -> Option<usize> {
        if self.layout.runs.len() == MAX_RUNS || self.layout.items.len() == MAX_ITEMS {
            return None;
        }
        let index = self.layout.runs.len();
        let scale = self.scale(style);
        let spacing = self.preserved_word_spacing(&text, style);
        let shaped = self.spaced_shape(&text, style, spacing);
        let pixel_width = shaped.as_ref().map_or_else(
            || {
                (text.chars().count().min(MAX_HEIGHT as usize) as i32)
                    .saturating_mul(GLYPH_ADVANCE * scale)
            },
            Shape::width,
        );
        self.layout.runs.push(TextRun {
            node:self.current_node,
            x,
            y,
            text,
            scale,
            color: style.color,
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            separator_before: if index == 0 {
                ""
            } else {
                self.pending_separator
            },
            link,
            pixel_width,
            shaped,
        });
        self.run_nodes.push(self.current_node);
        self.pending_separator = "";
        self.layout.items.push(PaintItem::Text(index));
        Some(index)
    }

    /// Text under a formula, so that find, selection and copy reach it.
    fn formula_words(&mut self, node: usize, x: i32, y: i32, style: &Style, link: Option<usize>) -> usize {
        let formula = self.formula(node);
        let mut count = 0;
        for word in &formula.words {
            let index = self.layout.runs.len();
            if index == MAX_RUNS || self.layout.items.len() == MAX_ITEMS { break; }
            let shape = Shape::placed(word.text.chars().count(), word.width, word.ascent, word.descent);
            self.layout.runs.push(TextRun {
                node: word.node, x: x + word.x, y: y + word.y, text: word.text.clone(), scale: 1, color: style.color,
                bold: false, italic: false, underline: false,
                separator_before: if index == 0 { "" } else { self.pending_separator },
                link, pixel_width: shape.width(), shaped: Some(shape),
            });
            self.run_nodes.push(word.node);
            self.pending_separator = "";
            self.layout.items.push(PaintItem::Text(index));
            count += 1;
        }
        count
    }

    fn retain_inline_strut(&mut self) {
        if self.finished() { return; }
        if let Some((ascent, descent)) = self.flow.inline_strut {
            self.flow.ascent = self.flow.ascent.max(ascent);
            self.flow.descent = self.flow.descent.max(descent);
            self.flow.line_height = self.flow.line_height.max(ascent.saturating_add(descent));
        }
    }

    fn place_text(&mut self, text: String, style: &Style, link: Option<usize>) {
        let x = self.flow.x.saturating_add(self.letter_boundary(&text, style)).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        let Some(run) = self.add_run(text, x, self.flow.y, style, link) else {
            return;
        };
        self.flow.x = x;
        self.flow.letter_after_space = None;
        let width = self.layout.runs[run].width();
        let ascent = self.layout.runs[run].ascent();
        let text_height = self.layout.runs[run].height();
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::Text(run),
            x: self.flow.x,
            y: self.flow.y,
            width,
            height: text_height,
            ascent,
            line: self.line_number,
            link,
            control: self.active_label.filter(|_| link.is_none()),
            context: self.inline_context,
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        self.retain_inline_strut();
        self.flow.x = self
            .flow
            .x
            .saturating_add(width)
            .clamp(-MAX_HEIGHT, MAX_HEIGHT);
        let (first_ascent, first_descent) = self.line_metrics(style);
        let line_height = first_ascent.saturating_add(first_descent);
        let (layout_ascent, layout_descent) = if matches!(style.line_height, LineHeight::Normal) {
            let leading = line_height.saturating_sub(text_height).max(0);
            (ascent.saturating_add(leading / 2), (text_height - ascent).saturating_add(leading - leading / 2))
        } else {
            // Explicit line-height bounds belong to the first font, even when
            // fallback ink extends beyond them. Atoms retain actual ink metrics.
            (first_ascent, first_descent)
        };
        self.flow.ascent = self.flow.ascent.max(layout_ascent);
        self.flow.descent = self.flow.descent.max(layout_descent);
        self.flow.line_height = self.flow.line_height.max(line_height);
    }

    fn control(&mut self, node: usize, style: &Style, kind: Kind) {
        if self.layout.controls.len() >= forms::MAX_CONTROLS {
            return;
        }
        let available = (self.flow.right - self.flow.left).max(1);
        let scale = self.scale(style);
        let margin = self.edges(style.margin, available, style, true);
        let button_padding = native_button_padding(Some(kind));
        let padding = if button_padding {self.edges(style.padding,available,style,false)} else {[0;4]};
        let horizontal = padding[1] + padding[3];
        let vertical = padding[0] + padding[2];
        let toggle = matches!(kind, Kind::Checkbox | Kind::Radio);
        let default_width = if toggle {
            (GLYPH_HEIGHT + 4) * scale
        } else if matches!(kind, Kind::Text | Kind::TextArea) {
            let cells=(if kind==Kind::TextArea{crate::decimal_number::html_positive_with_fallback(self.doc.attr(node,"cols").unwrap_or(""),20) as i32}else{self.doc.attr(node,"size").and_then(|s|s.parse::<i32>().ok()).filter(|n|*n>0).unwrap_or(20)}).clamp(1,200);
            cells * self.text_width("0", style).max(1) + 12
        } else {
            self.text_width(
                &forms::caption(self.doc, node, kind)
                    .chars()
                    .take(80)
                    .collect::<String>(),
                style,
            )
            .max(1)
                + if kind == Kind::Select { 36 } else { 20 }
        };
        let mut width = self
            .dimension(style.width, Some(available), style, horizontal)
            .unwrap_or(default_width)
            .clamp(0, MAX_WIDTH);
        // Intrinsic controls fit the column. An explicit CSS width may overflow it.
        if style.width == Length::Auto {
            width = width.min((available-horizontal).max(0));
        }
        let width = self.constrained(width, style.min_width, style.max_width,
            Some(available), style, horizontal).saturating_add(horizontal).clamp(0, MAX_WIDTH);
        let default_height = if kind == Kind::TextArea {
            let rows=(crate::decimal_number::html_positive_with_fallback(self.doc.attr(node,"rows").unwrap_or(""),2) as i32).clamp(1,100);
            let line = self
                .font_spec(style)
                .map_or((GLYPH_HEIGHT + 2) * scale, |font| font.height() + 2);
            rows * line + 8
        } else {
            self.font_spec(style)
                .map_or((GLYPH_HEIGHT + 6) * scale, |font| font.height() + 10)
        };
        let reference = self.flow.definite_height;
        let content_height = self.dimension(style.height, reference, style, vertical)
            .unwrap_or(default_height);
        let height = self.constrained(content_height, style.min_height, style.max_height,
            reference, style, vertical).saturating_add(vertical).clamp(0, MAX_WIDTH);
        if width == 0 || height == 0 {
            return;
        }
        let gap = if self.flow.space_pending && !self.flow.atoms.is_empty() {
            self.flow.pending_space_width
        } else {
            0
        };
        if !matches!(self.flow.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap | WhiteSpace::Pre)
            && !self.flow.atoms.is_empty()
            && self.flow.x + gap + margin[3] + width + margin[1] > self.flow.right
        {
            self.finish_line(false, 0);
        } else {
            self.flow.x += gap;
        }
        let x = self.flow.x + margin[3];
        let y = self.flow.y + margin[0];
        let index = self.layout.controls.len();
        self.layout.controls.push(ControlBox {
            node,
            x,
            y,
            width,
            height,
            scale,
            text_font: self.font_spec(style),
            color: style.color,
            background: style.background,
            background_image: if button_padding {
                style.background_image.as_ref().map(|image| ControlBackground {
                    image: image.clone(),
                    presentation: self.background_presentation(style),
                })
            } else {
                None
            },
            padding,
            image: None,
        });
        self.used_margins.insert(node,margin);
        self.layout.items.push(PaintItem::Control(index));
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::Control(index),
            x,
            y,
            width,
            height,
            ascent: height,
            line: self.line_number,
            link: None,
            control: Some(node),
            context: self.inline_context,
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        if !style.display.block_level() && !style.skip_contents {
            self.retain_inline_strut();
        }
        self.flow.x = (x + width + margin[1]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.flow.ascent = self.flow.ascent.max(height + margin[0]);
        self.flow.descent = self.flow.descent.max(margin[2]);
        self.flow.line_height = self.flow.line_height.max(height + margin[0] + margin[2]);
        self.flow.space_pending = false;
        self.separate(" ");
        // The ordinary control's completed outer atom is occupied output.
        // Refusal/zero-size paths return earlier; the parent retains line guards.
        self.last_inline_unforced = (!style.display.block_level() && !style.skip_contents
            && !self.finished()).then_some((node, false));
    }

    fn image_control_dimensions(&self, node: usize, style: &Style, available: i32, height_reference: Option<i32>) -> (i32, i32) {
        // The decoded constraint solver converts every bound and definite size
        // from border-box once; retain the old fallback conversion otherwise.
        if !style.border_box || self.image_sizes.get(&node).is_some_and(|&(w,h)|w>0 && h>0) {
            return self.image_dimensions(node, style, available, height_reference);
        }
        let padding = self.edges(style.padding, available, style, false);
        let border = self.border(style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let vertical = padding[0] + padding[2] + border[0] + border[2];
        let pixels = |value: i32| Length::Px(value as f32 / self.zoom);
        let mut used = style.clone();
        // HTML image-button dimensions are width/height presentational hints,
        // so an explicit border-box applies to these hints as well as CSS sizes.
        let hint = |name| {
            self.doc
                .attr(node, name)
                .and_then(|value| value.trim().parse::<f32>().ok())
                .filter(|value| value.is_finite() && *value >= 0.0)
                .map(|value| Length::Px(value.min(MAX_WIDTH as f32 / self.zoom)))
        };
        let width = if style.width == Length::Auto {
            hint("width").unwrap_or(style.width)
        } else {
            style.width
        };
        let height = if (matches!(style.height,Length::Auto)||style.height.has_percentage()) {
            hint("height").unwrap_or(style.height)
        } else {
            style.height
        };
        used.width = self
            .dimension(width, Some(available), style, horizontal)
            .map(pixels)
            .unwrap_or(Length::Auto);
        used.height = self
            .dimension(height, None, style, vertical)
            .map(pixels)
            .unwrap_or(style.height);
        used.max_width = style.max_width.and_then(|value| {
            self.dimension(value, Some(available), style, horizontal)
                .map(pixels)
        });
        used.border_box = false;
        self.image_dimensions(node, &used, available, None)
    }

    fn image_control(&mut self, node: usize, style: &Style) {
        if self.layout.controls.len() >= forms::MAX_CONTROLS || self.layout.items.len() >= MAX_ITEMS
        {
            return;
        }
        let available = (self.flow.right - self.flow.left).max(1);
        let padding = self.edges(style.padding, available, style, false);
        let border = self.border(style, available);
        let mut margin = self.edges(style.margin, available, style, true);
        let (content_width, content_height) = self.image_control_dimensions(node, style, available, self.flow.definite_height);
        let width = content_width + padding[1] + padding[3] + border[1] + border[3];
        let height = content_height + padding[0] + padding[2] + border[0] + border[2];
        if (content_width == 0 || content_height == 0)
            && !(self.doc.nodes[node].namespace == crate::html::Namespace::Html
                && self.image_sizes.get(&node).is_some_and(|&(w, h)| w > 0 && h > 0)
                && width > 0 && height > 0)
        {
            return;
        }
        if style.display.block_level() {
            let spare = (available - width - margin[1] - margin[3]).max(0);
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
                _ => {}
            }
        }
        let gap = if self.flow.space_pending && !self.flow.atoms.is_empty() {
            self.flow.pending_space_width
        } else {
            0
        };
        if !matches!(self.flow.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap | WhiteSpace::Pre)
            && !self.flow.atoms.is_empty()
            && self.flow.x + gap + margin[3] + width + margin[1] > self.flow.right
        {
            self.finish_line(false, 0);
        } else {
            self.flow.x += gap;
        }
        let x = self.flow.x + margin[3];
        let y = self.flow.y + margin[0];
        let index = self.layout.controls.len();
        self.layout.controls.push(ControlBox {
            node,
            x,
            y,
            width,
            height,
            scale: self.scale(style),
            text_font: self.font_spec(style),
            color: style.color,
            background: style.background,
            background_image: None,
            padding: [0;4],
            image: Some(ImageControl {
                x: border[3] + padding[3],
                y: border[0] + padding[0],
                width: content_width,
                height: content_height,
                border,
                border_color: style.border_color.map(|color| color.unwrap_or(style.color)),
                border_alpha: style.border_alpha,
                presentation: self.image_presentation(node, style),
            }),
        });
        self.used_margins.insert(node,margin);
        self.layout.items.push(PaintItem::Control(index));
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::Control(index),
            x,
            y,
            width,
            height,
            ascent: height,
            line: self.line_number,
            link: None,
            control: Some(node),
            context: self.inline_context,
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        if !style.display.block_level() && !style.skip_contents {
            self.retain_inline_strut();
        }
        self.flow.x = (x + width + margin[1]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.flow.ascent = self.flow.ascent.max(height + margin[0]);
        self.flow.descent = self.flow.descent.max(margin[2]);
        self.flow.line_height = self.flow.line_height.max(height + margin[0] + margin[2]);
        self.flow.space_pending = false;
        self.separate(" ");
        // A completed loaded image control owns this admitted outer atom.
        // Resource and empty-outer-box refusal paths cannot export a witness.
        self.last_inline_unforced = (!style.display.block_level() && !style.skip_contents
            && !self.finished()).then_some((node, false));
    }

    fn background_presentation(&self, style: &Style) -> crate::paint::BackgroundPresentation {
        crate::paint::BackgroundPresentation {
            size: style.background_size,
            repeat: style.background_repeat,
            position: style.background_position.map(|position| {
                (
                    position.fraction,
                    self.length(position.offset, 0, style).unwrap_or(0) as f32,
                )
            }),
            scale: self.zoom,
            rendering: style.image_rendering,
        }
    }

    fn image_presentation(&self, node: usize, style: &Style) -> crate::paint::ImagePresentation {
        let natural = if let Some(&(width, height)) = self.canvas_sizes.get(&node) {
            (width.bounded_value(32_768.0) as f32, height.bounded_value(32_768.0) as f32)
        } else {
            let (width, height) = self.image_sizes.get(&node).copied().unwrap_or_default();
            (width.min(32_768) as f32, height.min(32_768) as f32)
        };
        crate::paint::ImagePresentation {
            fit: style.object_fit,
            rendering: style.image_rendering,
            position: style.object_position.map(|position| {
                (
                    position.fraction,
                    self.length(position.offset, 0, style).unwrap_or(0) as f32,
                )
            }),
            natural: (natural.0 * self.zoom, natural.1 * self.zoom),
        }
    }

    fn decoded_constrained_image(&self, node: usize) -> bool {
        self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && (matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img" || tag == "video")
                || self.loaded_image_control(node))
            && self.image_sizes.get(&node).is_some_and(|&(w, h)| w > 0 && h > 0)
    }

    fn image_dimensions(&self, node: usize, style: &Style, available: i32, height_reference: Option<i32>) -> (i32, i32) {
        if self.canvas(node) { return self.canvas_dimensions(node, style, available, height_reference); }
        if self.math(node) { let formula = self.formula(node); return (formula.width, formula.height); }
        let natural = self.image_sizes.get(&node).copied();
        let attribute = |name| {
            self.doc
                .attr(node, name)
                .and_then(|value| value.trim().parse::<f32>().ok())
                .filter(|value| value.is_finite() && *value >= 0.0)
                .map(|value| (value * self.zoom).round().clamp(0.0, MAX_WIDTH as f32) as i32)
        };
        let explicit_width = self
            .length(style.width, available, style)
            .or_else(|| attribute("width"));
        let explicit_height = (if style.height.has_percentage() {
            None
        } else {
            self.length(style.height, 0, style)
        })
        .or_else(|| attribute("height"));
        let (natural_width, natural_height) = natural
            .map(|(w, h)| {
                (
                    (w.min(32_768) as f32 * self.zoom).round() as i32,
                    (h.min(32_768) as f32 * self.zoom).round() as i32,
                )
            })
            .unwrap_or_else(|| {
                if self.video(node){return ((300.0*self.zoom).round() as i32,(150.0*self.zoom).round() as i32);}
                let alt = self
                    .doc
                    .attr(node, "alt")
                    .unwrap_or("Image")
                    .chars()
                    .count()
                    .min(40) as i32;
                // A placeholder is a replaced box, not a short inline line.
                // Preserve its content-font minimum and existing ratio when
                // authored line-height contributes less than the glyph ink.
                let font = self.font_spec(style);
                let font_height = font.as_ref().map_or(
                    (GLYPH_HEIGHT + 3) * self.scale(style), FontSpec::line_height,
                );
                let used_height = self.line_height_with_font(style, font.as_ref());
                let content_height = if matches!(style.line_height, LineHeight::Normal) {
                    used_height
                } else {
                    used_height.max(font_height)
                };
                (
                    (alt * GLYPH_ADVANCE * self.scale(style) + 20).clamp(64, 360),
                    content_height + 12,
                )
            });
        // Decoded HTML images, video frames and image buttons share natural
        // dimensions and used-size constraints. Canvas, SVG and undecoded
        // placeholder/default dimensions retain their separate paths.
        if self.decoded_constrained_image(node) {
            // Intrinsic measurement supplies no basis. Actual placement uses
            // only a specified containing content height, never natural height.
            let explicit_height = if style.height.has_percentage() {
                height_reference.and_then(|reference| self.length(style.height, reference, style))
                    .or_else(|| attribute("height"))
            } else {
                explicit_height
            };
            return self.decoded_image_dimensions(style, available, explicit_width, explicit_height,
                (natural_width, natural_height), height_reference);
        }
        let mut width = explicit_width.unwrap_or(natural_width).clamp(0, MAX_WIDTH);
        let mut height = explicit_height
            .unwrap_or_else(|| {
                if explicit_width.is_some() && natural_width > 0 {
                    (i64::from(natural_height) * i64::from(width) / i64::from(natural_width))
                        .clamp(0, i64::from(MAX_WIDTH)) as i32
                } else {
                    natural_height
                }
            })
            .clamp(0, MAX_WIDTH);
        if explicit_width.is_none() && explicit_height.is_some() && natural_height > 0 {
            width = (i64::from(natural_width) * i64::from(height) / i64::from(natural_height))
                .clamp(0, i64::from(MAX_WIDTH)) as i32;
        }
        if let Some(maximum) = style
            .max_width
            .and_then(|value| self.length(value, available, style))
        {
            if width > maximum.max(0) {
                if explicit_height.is_none() && width > 0 {
                    height =
                        (i64::from(height) * i64::from(maximum.max(0)) / i64::from(width)) as i32;
                }
                width = maximum.max(0);
            }
        }
        (width, height)
    }

    fn decoded_image_dimensions(
        &self, style: &Style, available: i32, width: Option<i32>, height: Option<i32>,
        natural: (i32, i32), height_reference: Option<i32>,
    ) -> (i32, i32) {
        let padding = self.edges(style.padding, available, style, false);
        let border = self.border(style, available);
        let edges = [padding[1] + padding[3] + border[1] + border[3],
            padding[0] + padding[2] + border[0] + border[2]];
        let definite = |value: Option<i32>, axis: usize| value.map(|value|
            (value - if style.border_box { edges[axis] } else { 0 }).clamp(0, MAX_WIDTH));
        let (width, height) = (definite(width, 0), definite(height, 1));
        let bound = |value, reference, edge| self.dimension(value, reference, style, edge)
            .unwrap_or(0).clamp(0, MAX_WIDTH);
        let low = [bound(style.min_width, Some(available), edges[0]),
            bound(style.min_height, height_reference, edges[1])];
        let high = [style.max_width.and_then(|value| self.dimension(value, Some(available), style, edges[0]))
                .unwrap_or(MAX_WIDTH).clamp(low[0], MAX_WIDTH),
            style.max_height.and_then(|value| self.dimension(value, height_reference, style, edges[1]))
                .unwrap_or(MAX_WIDTH).clamp(low[1], MAX_WIDTH)];
        let (nw, nh) = natural;
        let proportional = |value: i32, numerator: i32, denominator: i32| {
            (i64::from(value) * i64::from(numerator) / i64::from(denominator.max(1)))
                .clamp(0, i64::from(MAX_WIDTH)) as i32
        };
        if width.is_none() && height.is_none() && nw > 0 && nh > 0 {
            // CSS 2 replaced-element constraint table: scale both auto axes
            // together when possible. Opposing bounds may require distortion;
            // minimums take precedence over conflicting authored maximums.
            let (w, h) = (nw.clamp(0, MAX_WIDTH), nh.clamp(0, MAX_WIDTH));
            let by_width = |target| (target, proportional(target, h, w).clamp(low[1], high[1]));
            let by_height = |target| (proportional(target, w, h).clamp(low[0], high[0]), target);
            return match (w < low[0], w > high[0], h < low[1], h > high[1]) {
                (true, _, _, true) => (low[0], high[1]),
                (_, true, true, _) => (high[0], low[1]),
                (_, true, _, true) => {
                    if i64::from(high[0]) * i64::from(h) <= i64::from(high[1]) * i64::from(w) {
                        by_width(high[0])
                    } else { by_height(high[1]) }
                }
                (true, _, true, _) => {
                    if i64::from(low[0]) * i64::from(h) > i64::from(low[1]) * i64::from(w) {
                        by_width(low[0])
                    } else { by_height(low[1]) }
                }
                (_, true, _, _) => by_width(high[0]),
                (true, _, _, _) => by_width(low[0]),
                (_, _, _, true) => by_height(high[1]),
                (_, _, true, _) => by_height(low[1]),
                _ => (w, h),
            };
        }
        // Constrain a definite axis before it supplies an automatic dimension.
        // A bound on the auto dimension does not rewrite the definite axis.
        let width = width.map(|v| v.clamp(low[0], high[0]));
        let height = height.map(|v| v.clamp(low[1], high[1]));
        let w = width.unwrap_or_else(|| height.filter(|_| nh > 0)
            .map_or(nw, |h| proportional(h, nw, nh))).clamp(low[0], high[0]);
        let h = height.unwrap_or_else(|| if nw > 0 { proportional(w, nh, nw) }
            else { nh }).clamp(low[1], high[1]);
        (w, h)
    }

    fn canvas_dimensions(&self, node: usize, style: &Style, available: i32, height_reference: Option<i32>) -> (i32, i32) {
        let &(natural_width, natural_height) = self.canvas_sizes.get(&node)
            .expect("Every genuine context-none canvas has preflighted natural dimensions.");
        let padding = self.edges(style.padding, available, style, false);
        let border = self.border(style, available);
        let horizontal = padding[1] + padding[3] + border[1] + border[3];
        let vertical = padding[0] + padding[2] + border[0] + border[2];
        let explicit_width = self.dimension(style.width, Some(available), style, horizontal);
        let explicit_height = self.dimension(style.height, height_reference, style, vertical);
        let zoom = f64::from(self.zoom);
        let natural_width_px = natural_width.bounded_value(f64::from(MAX_HEIGHT) / zoom) * zoom;
        let natural_height_px = natural_height.bounded_value(f64::from(MAX_HEIGHT) / zoom) * zoom;
        let bounded = |value: f64| value.round().clamp(0.0, f64::from(MAX_HEIGHT)) as i32;
        let low = [
            self.dimension(style.min_width, Some(available), style, horizontal).unwrap_or(0).clamp(0, MAX_HEIGHT),
            self.dimension(style.min_height, height_reference, style, vertical).unwrap_or(0).clamp(0, MAX_HEIGHT),
        ];
        let high = [
            style.max_width.and_then(|n| self.dimension(n, Some(available), style, horizontal))
                .unwrap_or(MAX_HEIGHT).clamp(low[0], MAX_HEIGHT),
            style.max_height.and_then(|n| self.dimension(n, height_reference, style, vertical))
                .unwrap_or(MAX_HEIGHT).clamp(low[1], MAX_HEIGHT),
        ];
        // Keep ratios in the admitted raw natural dimensions, even when their
        // individual magnitudes exceed the finite layout coordinate range.
        let ratio_width = |height| natural_width.scaled_ratio(natural_height, f64::from(height));
        let ratio_height = |width| natural_height.scaled_ratio(natural_width, f64::from(width));
        let (width, height) = if explicit_width.is_none() && explicit_height.is_none()
            && !natural_width.is_zero() && !natural_height.is_zero()
        {
            let (w, h) = (bounded(natural_width_px), bounded(natural_height_px));
            let by_width = |width| (width, bounded(ratio_height(width).unwrap()).clamp(low[1], high[1]));
            let by_height = |height| (bounded(ratio_width(height).unwrap()).clamp(low[0], high[0]), height);
            // CSS 2's replaced-element constraint table. Opposing bounds may
            // distort the ratio; minimums take precedence over maximums.
            match (w < low[0], w > high[0], h < low[1], h > high[1]) {
                (true, _, _, true) => (low[0], high[1]),
                (_, true, true, _) => (high[0], low[1]),
                (_, true, _, true) => {
                    if ratio_height(high[0]).unwrap() <= f64::from(high[1]) { by_width(high[0]) }
                    else { by_height(high[1]) }
                }
                (true, _, true, _) => {
                    if ratio_height(low[0]).unwrap() > f64::from(low[1]) { by_width(low[0]) }
                    else { by_height(low[1]) }
                }
                (_, true, _, _) => by_width(high[0]),
                (true, _, _, _) => by_width(low[0]),
                (_, _, _, true) => by_height(high[1]),
                (_, _, true, _) => by_height(low[1]),
                _ => (w, h),
            }
        } else {
            // Constrain definite axes before they supply an automatic size.
            // A bound on an auto axis does not rewrite a definite other axis.
            let width = explicit_width.map(|n| n.clamp(low[0], high[0]));
            let height = explicit_height.map(|n| n.clamp(low[1], high[1]));
            let tentative_width = width.map(f64::from).unwrap_or_else(||
                height.and_then(ratio_width).unwrap_or(natural_width_px));
            let w = bounded(tentative_width).clamp(low[0], high[0]);
            let h = height.map(f64::from).unwrap_or_else(|| {
                if width.is_some() || w != bounded(tentative_width) {
                    ratio_height(w).unwrap_or(natural_height_px)
                } else { natural_height_px }
            });
            (w, bounded(h).clamp(low[1], high[1]))
        };
        (width.min(MAX_WIDTH), height.min(MAX_WIDTH))
    }

    fn image(&mut self, node: usize, style: &Style, link: Option<usize>, depth: usize) {
        if self.layout.items.len() >= MAX_ITEMS {
            return;
        }
        let available = (self.flow.right - self.flow.left).max(1);
        let mut margin = self.edges(style.margin, available, style, true);
        let padding = self.edges(style.padding, available, style, false);
        let border = self.border(style, available);
        let (width, height) = self.image_dimensions(node, style, available, self.flow.definite_height);
        if !self.canvas(node) && (width == 0 || height == 0) {
            // Decoded images and videos retain their padding and border box
            // even when either content dimension reaches zero.
            let decoded_box = self.doc.nodes[node].namespace == crate::html::Namespace::Html
                && matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img" || tag == "video")
                && self.image_sizes.get(&node).is_some_and(|&(w, h)| w > 0 && h > 0)
                && width + padding[1] + padding[3] + border[1] + border[3] > 0
                && height + padding[0] + padding[2] + border[0] + border[2] > 0;
            if !decoded_box { return; }
        }
        let horizontal = padding[3] + border[3] + padding[1] + border[1];
        // Rows of a replaced box above the text baseline. Images stand on it.
        let ascent = if self.math(node) {
            let formula = self.formula(node);
            let ascent = formula.ascent;
            if self.layout.formulas.try_reserve(1).is_err() { return; }
            self.layout.formulas.insert(node, formula);
            ascent
        } else { height };
        if style.display.block_level() {
            let spare = (available - width - horizontal - margin[3] - margin[1]).max(0);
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
                // A display formula fills the line and centers its content.
                _ if self.math(node) => margin[3] += spare / 2,
                _ => {}
            }
        }
        let gap = if self.flow.space_pending && !self.flow.atoms.is_empty() {
            self.flow.pending_space_width
        } else {
            0
        };
        if !matches!(self.flow.white_space, WhiteSpace::NoWrap | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap | WhiteSpace::Pre)
            && !self.flow.atoms.is_empty()
            && self.flow.x + gap + margin[3] + width + horizontal + margin[1] > self.flow.right
        {
            self.finish_line(false, 0);
        } else {
            self.flow.x += gap;
        }
        self.flow.x += margin[3] + border[3] + padding[3];
        let x = self.flow.x;
        let y = self.flow.y + margin[0];
        let words = if self.math(node) { self.formula_words(node, x, y, style, link) } else { 0 };
        let item = self.layout.items.len();
        let html_image = self.doc.nodes[node].namespace == crate::html::Namespace::Html
            && matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img");
        let colors = style.border_color.map(|color| color.unwrap_or(style.color));
        let uniform_border = border == [0; 4] || (border == [border[0]; 4]
            && style.border_solid == [true; 4] && colors == [colors[0]; 4]
            && style.border_alpha == [style.border_alpha[0]; 4]);
        let rounded_decoration = html_image && padding == [padding[0]; 4]
            && uniform_border && style.background_image.is_none()
            && matches!(style.background_clip, None | Some(css::BackgroundClip::BorderBox));
        let outer_radius = if html_image { style.circular_radius().unwrap_or(0.0) * self.zoom } else { 0.0 };
        let radius = if padding == [0; 4] && border == [0; 4] { outer_radius }
            else if rounded_decoration {
                // For uniform E, min(max(R-E,0),content/2) equals
                // max(min(R,(content+2E)/2)-E,0). Keep the inner radius
                // unnormalized so the existing painter uses final dimensions.
                (outer_radius - border[0].saturating_add(padding[0]) as f32).max(0.0)
            } else { 0.0 };
        self.layout.items.push(PaintItem::Image {
            node,
            x,
            y,
            width,
            height,
            presentation: self.image_presentation(node, style),
            radius,
        });
        // Keep resolved edges here; finish_client_boxes adds the final content
        // dimensions, which flex layout may still change.
        self.layout.client_boxes[node] = Some(ClientBox {
            width: padding[3] + padding[1],
            height: padding[0] + padding[2],
            left: border[3],
            top: border[0],
            right: border[1],
            bottom: border[2],
            padding,
        });
        self.used_margins.insert(node,margin);
        self.atoms.push(Atom {
            hanging_barrier_after: false,
            kind: AtomKind::Image { item, node, words },
            x,
            y,
            width,
            height,
            ascent,
            line: self.line_number,
            link,
            control: self.active_label.filter(|_| link.is_none()),
            context: self.inline_context,
        });
        self.flow.atoms.push(self.atoms.len() - 1);
        if !style.display.block_level() && !style.skip_contents
            && (self.canvas(node) || self.video(node) || self.math(node)
                || matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img"))
        {
            self.retain_inline_strut();
        }
        self.flow.x =
            (x + width + padding[1] + border[1] + margin[1]).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        self.flow.ascent = self
            .flow
            .ascent
            .max(ascent + padding[0] + border[0] + margin[0]);
        self.flow.descent = self.flow.descent.max(height - ascent + padding[2] + border[2] + margin[2]);
        self.flow.line_height = self
            .flow
            .line_height
            .max(height + padding[0] + border[0] + margin[0] + padding[2] + border[2] + margin[2]);
        self.flow.space_pending = false;
        if self.decorations.len() < 8_192
            && (style.background.is_some() || border.iter().any(|width| *width > 0))
        {
            self.decorations.push(Decoration {
                node,
                radius: if rounded_decoration { outer_radius } else { 0.0 },
                before: item,
                depth,
                start: self.atoms.len() - 1,
                end: self.atoms.len(),
                background: style.background,
                border,
                padding,
                colors: style.border_color.map(|color| color.unwrap_or(style.color)),
                alpha: style.border_alpha,
                items: Vec::new(),
                context: self.inline_context,
                link: None,
                control: None,
            });
        }
        // These completed local replaced boxes own a newly admitted outer atom.
        // SVG and refused producers cannot export this witness.
        self.last_inline_unforced = (!style.display.block_level() && !style.skip_contents
            && (matches!(&self.doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img")
                || self.canvas(node) || self.video(node))
            && !self.finished()).then_some((node, false));
    }

    fn hanging_edge_barrier(&mut self) {
        if let Some(&index) = self.flow.atoms.last() {
            self.atoms[index].hanging_barrier_after = true;
        }
    }

    fn trailing_pre_wrap_advance(&self) -> i32 {
        let mut edge = self.flow.x;
        let mut hanging = 0i32;
        for &index in self.flow.atoms.iter().rev() {
            let atom = &self.atoms[index];
            if atom.hanging_barrier_after { break; }
            // Inline padding, borders or other intervening advances prevent
            // the whitespace from reaching the line edge.
            if atom.x.saturating_add(atom.width) != edge { break; }
            let AtomKind::Text(index) = atom.kind else { break; };
            let run = &self.layout.runs[index];
            if self.styles.get(run.node).is_none_or(|style| style.white_space != WhiteSpace::PreWrap) { break; }
            let prefix = run.text.trim_end_matches([' ', '\t']);
            if prefix.len() == run.text.len() { break; }
            let prefix_width = run.character_x(prefix.chars().count());
            hanging = hanging.saturating_add(atom.width.saturating_sub(prefix_width).max(0)).min(MAX_HEIGHT);
            if !prefix.is_empty() { break; }
            edge = atom.x;
        }
        hanging
    }

    fn finish_line(&mut self, force: bool, minimum: i32) {
        if force { self.retain_inline_strut(); }
        let completed = force || !self.flow.atoms.is_empty();
        if completed { self.line_completions=self.line_completions.saturating_add(1); }
        if force && self.flow.atoms.is_empty() {
            self.flow.last_empty_line=Some((self.line_completions,self.flow.y.saturating_add(self.flow.ascent)));
        } else if completed {
            self.flow.last_empty_line=None;
        }
        if force && self.flow.atoms.is_empty() && self.flow.completed_lines==0 && self.flow.first_empty_line.is_none() {
            self.flow.first_empty_line=Some((self.line_completions,self.flow.y.saturating_add(self.flow.ascent)));
        }
        if self.flow.atoms.is_empty() {
            if force {
                self.flow.y = self.flow.y.saturating_add(minimum.max(self.flow.line_height).max(self.flow.ascent.saturating_add(self.flow.descent)).max(0)).min(MAX_HEIGHT);
            }
        } else {
            let trailing = self.trailing_pre_wrap_advance();
            // Before a forced break, only the overflowing part hangs. At
            // other line endings pre-wrap whitespace hangs unconditionally.
            let hanging = if force { trailing.min((self.flow.x - self.flow.right).max(0)) } else { trailing };
            let spare = self.flow.right.saturating_sub(self.flow.x.saturating_sub(hanging)).max(0);
            let shift = match self.flow.align {
                Align::Left => 0,
                Align::Center => spare / 2,
                Align::Right => spare,
            };
            let line_atoms = std::mem::take(&mut self.flow.atoms);
            for index in line_atoms {
                let atom = &mut self.atoms[index];
                let old_x = atom.x;
                let old_y = atom.y;
                atom.x = atom.x.saturating_add(shift);
                atom.y = self.flow.y.saturating_add(self.flow.ascent - atom.ascent);
                atom.line = self.line_number;
                match atom.kind {
                    AtomKind::Text(run) => {
                        self.layout.runs[run].x = atom.x;
                        self.layout.runs[run].y = atom.y;
                    }
                    AtomKind::Image { item, words, .. } => {
                        for word in item - words..item {
                            if let PaintItem::Text(run) = self.layout.items[word] {
                                let run = &mut self.layout.runs[run];
                                run.x = run.x.saturating_add(atom.x - old_x);
                                run.y = run.y.saturating_add(atom.y - old_y);
                            }
                        }
                        if let PaintItem::Image { x, y, .. } = &mut self.layout.items[item] {
                            *x = atom.x;
                            *y = atom.y;
                        }
                    }
                    AtomKind::Control(index) => {
                        self.layout.controls[index].x = atom.x;
                        self.layout.controls[index].y = atom.y;
                    }
                    AtomKind::InlineBlock(span) => {
                        let dx = atom.x - old_x;
                        let dy = atom.y - old_y;
                        self.move_span(span, dx, dy);
                    }
                }
            }
            let height = self
                .flow
                .line_height
                .max(self.flow.ascent + self.flow.descent)
                .max(minimum);
            self.flow.y = self.flow.y.saturating_add(height).min(MAX_HEIGHT);
            self.line_number += 1;
        }
        if completed {
            self.flow.completed_lines = self.flow.completed_lines.saturating_add(1);
            self.flow.indent_first = force && self.flow.indent_each_line;
        }
        self.flow.x = self.flow.line_start();
        // Every occupied line retains the containing block minimum. Empty
        // phantom lines still take the no-atoms path above and add no height.
        self.flow.line_height = self.flow.minimum_line_height;
        self.flow.ascent = self.flow.minimum_ascent;
        self.flow.descent = self.flow.minimum_descent;
        self.flow.empty_inline_predecessor = None;
        self.flow.letter_after_space = None;
        self.flow.space_pending = false;
        self.flow.preserved_break_after = false;
    }

    fn rect_for(&mut self,node:usize,x:i32,y:i32,width:i32,height:i32,color:u32)->Option<usize>{
        let item=self.rect(x,y,width,height,color)?;if let PaintItem::Rect{node:owner,..}=&mut self.layout.items[item]{*owner=node;}Some(item)
    }
    fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) -> Option<usize> {
        if self.layout.items.len() >= MAX_ITEMS {
            return None;
        }
        let index = self.layout.items.len();
        self.layout.items.push(PaintItem::Rect {
            node:self.current_node,
            x,
            y,
            width,
            height,
            color,
            alpha: 255,
        });
        Some(index)
    }

    #[allow(clippy::too_many_arguments)]
    fn background_image(
        &mut self,
        node: usize,
        style: &Style,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        clip_insets: [i32; 4],
        origin_insets: [i32; 4],
        radius: f32,
        backing_color: Option<u32>,
    ) -> Option<usize> {
        if self.layout.items.len() >= MAX_ITEMS {
            return None;
        }
        let image = style.background_image.as_ref()?.clone();
        let index = self.layout.items.len();
        self.layout.items.push(PaintItem::Background {
            node, x, y, width, height, image,
            presentation: self.background_presentation(style),
            clip_insets, origin_insets, radius, backing_color,
        });
        Some(index)
    }

    fn set_background_rect(&mut self, item: usize, x: i32, y: i32, width: i32, height: i32) {
        if let PaintItem::Background { x: rx, y: ry, width: rw, height: rh, .. } = &mut self.layout.items[item] {
            *rx = x;
            *ry = y;
            *rw = width.max(0);
            *rh = height.max(0);
        }
    }

    fn set_rect(&mut self, item: usize, x: i32, y: i32, width: i32, height: i32) {
        if let PaintItem::Rect {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
            ..
        } | PaintItem::RoundedRect {
            x: rx, y: ry, width: rw, height: rh, ..
        } = &mut self.layout.items[item]
        {
            *rx = x;
            *ry = y;
            *rw = width.max(0);
            *rh = height.max(0);
        }
    }

    fn cache_decorations(&mut self) {
        // Freeze each inline owner's original-flow fragments before relative
        // children move. Moving a subtree later translates only its own cached
        // decorations, never an ancestor's background or border.
        let mut remaining =
            MAX_ITEMS.saturating_sub(self.layout.items.len() + self.decoration_items);
        for decoration in &mut self.decorations[self.decoration_cursor..] {
            if remaining == 0 {
                break;
            }
            let mut lines: BTreeMap<usize, (i32, i32, i32, i32)> = BTreeMap::new();
            for atom in &self.atoms[decoration.start..decoration.end] {
                if atom.context != decoration.context {
                    continue;
                }
                let bounds = lines.entry(atom.line).or_insert((
                    atom.x,
                    atom.y,
                    atom.x + atom.width,
                    atom.y + atom.height,
                ));
                bounds.0 = bounds.0.min(atom.x);
                bounds.1 = bounds.1.min(atom.y);
                bounds.2 = bounds.2.max(atom.x + atom.width);
                bounds.3 = bounds.3.max(atom.y + atom.height);
            }
            let first = lines.keys().next().copied();
            let last = lines.keys().next_back().copied();
            let mut items = Vec::new();
            for (line, (left, top, right, bottom)) in lines {
                let border = [
                    decoration.border[0],
                    if Some(line) == last {
                        decoration.border[1]
                    } else {
                        0
                    },
                    decoration.border[2],
                    if Some(line) == first {
                        decoration.border[3]
                    } else {
                        0
                    },
                ];
                let x = left
                    - if Some(line) == first {
                        decoration.padding[3] + border[3]
                    } else {
                        0
                    };
                let y = top - decoration.padding[0] - border[0];
                let width = right - x
                    + if Some(line) == last {
                        decoration.padding[1] + border[1]
                    } else {
                        0
                    };
                let height = bottom - y + decoration.padding[2] + border[2];
                let rounded = decoration.radius > 0.0
                    && (decoration.background.is_some() || border[0] > 0);
                if rounded {
                    items.push(PaintItem::RoundedRect {
                        node: decoration.node, x, y, width, height,
                        color: decoration.background.unwrap_or(0),
                        alpha: if decoration.background.is_some() { 255 } else { 0 },
                        radius: decoration.radius,
                        border: (border[0] > 0).then_some(crate::paint::UniformBorder {
                            width: border[0], color: decoration.colors[0], alpha: decoration.alpha[0],
                        }),
                        background_insets: [0; 4],
                    });
                } else if let Some(color) = decoration.background {
                    items.push(PaintItem::Rect {
                        node:decoration.node,
                        x,
                        y,
                        width,
                        height,
                        color,
                        alpha: 255,
                    });
                }
                let boxes = crate::paint::border_segments(x,y,width,height,border,decoration.alpha);
                for (side, (x, y, width, height)) in boxes.into_iter().enumerate() {
                    if border[side] > 0 && !rounded {
                        items.push(PaintItem::Rect {
                        node:decoration.node,
                            x,
                            y,
                            width,
                            height,
                            color: decoration.colors[side],
                            alpha: decoration.alpha[side],
                        });
                    }
                }
                if items.len()<remaining {
                    items.push(PaintItem::HitBox {
                        node:decoration.node,
                        x,
                        y,
                        width,
                        height,
                        link: decoration.link,
                        control: decoration.control,
                    });
                }
                if items.len() >= remaining {
                    break;
                }
            }
            items.truncate(remaining);
            remaining -= items.len();
            self.decoration_items += items.len();
            decoration.items = items;
        }
        self.decoration_cursor = self.decorations.len();
    }

    fn decoration_layer(&self, node: usize) -> (usize, bool) {
        if let Some(&rank) = self.translated_ranks.get(node) { return (rank, self.viewport_fixed(node)); }
        let mut parent = Some(node);
        let (mut layer, mut fixed) = (0, false);
        for _ in 0..MAX_DEPTH {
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

    fn finish_decorations(&mut self) {
        let mut inserted: BTreeMap<usize, Vec<DecorationGroup>> = BTreeMap::new();
        let mut remaining = MAX_ITEMS.saturating_sub(self.layout.items.len());
        for index in 0..self.decorations.len() {
            if remaining == 0 {
                break;
            }
            let (layer, fixed) = self.decoration_layer(self.decorations[index].node);
            let clip = self.ancestor_clip(self.decorations[index].node);
            let opacity = self.opacity_nodes.get(self.decorations[index].node).copied().unwrap_or(0);
            let decoration = &mut self.decorations[index];
            let mut items = std::mem::take(&mut decoration.items);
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
            Vec::with_capacity(original.len() + MAX_ITEMS.saturating_sub(remaining).min(8_192));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::parse;

    #[test]
    fn script_geometry_honors_stop_between_cascade_and_formatting() {
        let doc = parse("<body><div>ordinary text without transforms</div></body>");
        let signal = crate::javascript::ExecutionInterrupt::new();
        let (mut work, mut copies) = (usize::MAX, usize::MAX);
        let mut budget = css::CssBudget::new(&mut work, &mut copies).with_interrupt(Some(signal.clone()));
        let prepared = prepare_viewport_cascade(&doc, 480, 320, 1.0, &HashMap::new(),
            None, Some(&mut budget), None).unwrap();
        signal.cancel();
        let result = build_cascaded_viewport(prepared, &HashMap::new(), &Book::empty());
        assert!(matches!(result, Err(message) if message == "Navigation canceled."));
        assert!(prepare_viewport_cascade(&doc, 480, 320, 1.0, &HashMap::new(),
            None, Some(&mut budget), None).is_err());
    }

    fn image_control_page(
        source: &str,
        width: i32,
        height: i32,
        zoom: f32,
        natural: Option<(usize, usize)>,
    ) -> Layout {
        let doc = parse(source);
        let images = doc
            .nodes
            .iter()
            .enumerate()
            .filter(|(node, _)| forms::kind(&doc, *node) == Some(Kind::Image))
            .filter_map(|(node, _)| natural.map(|size| (node, size)))
            .collect();
        build_viewport(&doc, width, height, zoom, &HashMap::new(), &images)
    }

    #[test]
    fn image_control_natural_geometry_keeps_padding_border_and_one_hit_target() {
        let page = image_control_page("<body style='margin:0'><input type=image src=go.gif alt=Run style='padding:3px 5px 7px 11px;border-top:1px solid red;border-right:2px solid green;border-bottom:3px solid blue;border-left:4px solid black;margin:13px 17px 19px 23px'></body>", 300, 200, 1.0, Some((80, 40)));
        assert_eq!(page.controls.len(), 1);
        let control = &page.controls[0];
        let image = control.image.as_ref().unwrap();
        assert_eq!(
            (control.x, control.y, control.width, control.height),
            (23, 13, 102, 54)
        );
        assert_eq!(
            (image.x, image.y, image.width, image.height),
            (15, 4, 80, 40)
        );
        assert_eq!(image.border, [1, 2, 3, 4]);
        assert_eq!(image.border_color, [0xff0000, 0x008000, 0x0000ff, 0x000000]);
        assert_eq!(page.control_at(23, 13), Some(control.node));
        assert_eq!(page.control_at(124, 66), Some(control.node));
        assert_eq!(page.control_at(22, 13), None);
        assert_eq!(page.control_at(125, 13), None);
        assert_eq!(page.control_at(23, 67), None);
        assert_eq!(
            page.items
                .iter()
                .filter(|item| matches!(item, PaintItem::Control(_)))
                .count(),
            1
        );
        assert!(!page
            .items
            .iter()
            .any(|item| matches!(item, PaintItem::Image { .. })));
    }

    #[test]
    fn image_control_dimensions_preserve_ratio_hints_css_box_model_and_zoom() {
        for (attrs, css, content, outer) in [
            ("", "", (120, 60), (120, 60)),
            ("width=60", "", (60, 30), (60, 30)),
            ("height=15", "", (30, 15), (30, 15)),
            ("width=60 height=25", "", (60, 25), (60, 25)),
            (
                "width=60 height=25",
                "width:90px;height:45px",
                (90, 45),
                (90, 45),
            ),
            ("width=60", "max-width:30px", (30, 15), (30, 15)),
            ("", "width:50%", (100, 50), (100, 50)),
            ("", "height:30px", (60, 30), (60, 30)),
            (
                "",
                "box-sizing:border-box;width:80px;height:40px;padding:4px;border:2px solid red",
                (68, 28),
                (80, 40),
            ),
            (
                "",
                "box-sizing:border-box;width:80px;max-width:60px;padding:4px;border:2px solid red",
                (48, 24),
                (60, 36),
            ),
            (
                "width=80 height=40",
                "box-sizing:border-box;padding:4px;border:2px solid red",
                (68, 28),
                (80, 40),
            ),
        ] {
            let source = format!("<body style='margin:0'><input type=image src=go.gif alt=Run {attrs} style='{css}'></body>");
            let page = image_control_page(&source, 200, 200, 1.0, Some((120, 60)));
            let control = &page.controls[0];
            let image = control.image.as_ref().unwrap();
            assert_eq!((image.width, image.height), content, "{attrs} / {css}");
            assert_eq!((control.width, control.height), outer, "{attrs} / {css}");
        }
        for zoom in [0.5, 1.0, 1.5, 2.0] {
            let page = image_control_page("<body style='margin:0'><input type=image src=go.gif width=60 style='padding:4px;border:2px solid red'></body>", 400, 200, zoom, Some((120, 60)));
            let control = &page.controls[0];
            let image = control.image.as_ref().unwrap();
            assert_eq!(
                (image.x, image.y, image.width, image.height),
                (
                    (6.0 * zoom) as i32,
                    (6.0 * zoom) as i32,
                    (60.0 * zoom) as i32,
                    (30.0 * zoom) as i32
                )
            );
            assert_eq!(
                (control.width, control.height),
                ((72.0 * zoom) as i32, (42.0 * zoom) as i32)
            );
            assert_eq!(
                page.control_at(control.x + 1, control.y + 1),
                Some(control.node)
            );
        }
    }

    #[test]
    fn missing_image_control_uses_the_normal_alt_caption_button() {
        let source =
            "<body style='margin:0'><input type=image src=missing.gif alt='Run check'></body>";
        let fallback = image_control_page(source, 300, 200, 1.0, None);
        let button = layout(
            &parse("<body style='margin:0'><input type=submit value='Run check'></body>"),
            300,
        );
        let control = &fallback.controls[0];
        let ordinary = &button.controls[0];
        assert!(control.image.is_none());
        assert_eq!(
            (control.width, control.height),
            (ordinary.width, ordinary.height)
        );
        assert_eq!(fallback.control_at(1, 1), Some(control.node));
        let loaded = image_control_page(source, 300, 200, 1.0, Some((30, 15)));
        assert_eq!(
            (loaded.controls[0].width, loaded.controls[0].height),
            (30, 15)
        );
        assert!(loaded.controls[0].image.is_some());
    }

    #[test]
    fn image_control_positioned_border_boxes_and_fixed_scroll_preserve_content_origin() {
        for position in ["absolute", "fixed"] {
            let source = format!("<body style='margin:0'><input type=image src=go.gif width=80 height=40 style='box-sizing:border-box;position:{position};right:10px;bottom:20px;padding:4px;border:2px solid red'></body>");
            let mut page = image_control_page(&source, 300, 200, 1.0, Some((120, 60)));
            let control = &page.controls[0];
            let node = control.node;
            let image = control.image.as_ref().unwrap();
            assert_eq!(
                (control.x, control.y, control.width, control.height),
                (210, 140, 80, 40),
                "{position}"
            );
            assert_eq!(
                (image.x, image.y, image.width, image.height),
                (6, 6, 68, 28)
            );
            assert_eq!(page.control_at(211, 141), Some(node));
            page.set_scroll(100);
            let expected_y = if position == "fixed" { 240 } else { 140 };
            assert_eq!(page.controls[0].y, expected_y);
            assert_eq!(page.controls[0].image.as_ref().unwrap().y, 6);
            assert_eq!(page.control_at(211, expected_y + 1), Some(node));
            page.set_scroll(0);
            assert_eq!(page.controls[0].y, 140);
        }
    }

    #[test]
    fn image_control_flex_shrink_stretch_and_intrinsics_keep_content_inside_control() {
        let shrinking = image_control_page("<body style='margin:0'><div style='display:flex;width:100px;align-items:flex-start'><input type=image src=go.gif style='min-width:0;padding:4px;border:1px solid red'><input type=image src=go.gif style='min-width:0;padding:4px;border:1px solid red'></div></body>", 300, 200, 1.0, Some((120, 60)));
        assert_eq!(shrinking.controls.len(), 2);
        for (index, control) in shrinking.controls.iter().enumerate() {
            let image = control.image.as_ref().unwrap();
            assert_eq!(
                (control.x, control.y, control.width, control.height),
                (50 * index as i32, 0, 50, 30)
            );
            assert_eq!(
                (image.x, image.y, image.width, image.height),
                (5, 5, 40, 20)
            );
            assert_eq!(shrinking.control_at(control.x + 49, 29), Some(control.node));
        }
        let stretched = image_control_page("<body style='margin:0'><div style='display:flex;width:200px;height:100px'><input type=image src=go.gif style='padding:4px;border:1px solid red'></div></body>", 300, 200, 1.0, Some((120, 60)));
        let control = &stretched.controls[0];
        let image = control.image.as_ref().unwrap();
        assert_eq!((control.width, control.height), (130, 100));
        assert_eq!(
            (image.x, image.y, image.width, image.height),
            (5, 5, 120, 90)
        );
        assert_eq!(stretched.control_at(129, 99), Some(control.node));
        let column = image_control_page("<body style='margin:0'><div style='display:flex;flex-direction:column;width:200px;height:100px'><input type=image src=go.gif style='flex:1 1 0px;min-height:0;padding:4px;border:1px solid red'></div></body>", 300, 200, 1.0, Some((120, 60)));
        let control = &column.controls[0];
        let image = control.image.as_ref().unwrap();
        assert_eq!((control.width, control.height), (200, 100));
        assert_eq!((image.width, image.height), (190, 90));
        assert_eq!(column.control_at(199, 99), Some(control.node));
        let intrinsic = image_control_page("<body style='margin:0'><span style='display:inline-block;background:blue'><input type=image src=go.gif height=20 style='padding:4px;border:1px solid red'></span></body>", 300, 200, 1.0, Some((120, 60)));
        assert_eq!(intrinsic.controls[0].width, 50);
        assert_eq!(rectangle(&intrinsic, 0x0000ff).2, 50);
    }

    #[test]
    fn image_control_clipping_and_relative_movement_share_paint_and_hit_geometry() {
        let page = image_control_page("<body style='margin:0'><div style='position:relative;left:20px;top:10px;width:50px;height:30px;overflow:hidden'><input type=image src=go.gif style='position:relative;left:10px;top:5px;padding:4px;border:1px solid red'></div></body>", 300, 200, 1.0, Some((80, 40)));
        let control = &page.controls[0];
        assert_eq!(
            (control.x, control.y, control.width, control.height),
            (30, 15, 90, 50)
        );
        assert_eq!(control.image.as_ref().unwrap().x, 5);
        let item = page
            .items
            .iter()
            .position(|item| matches!(item, PaintItem::Control(_)))
            .unwrap();
        assert_eq!(page.paint_clip(item), Some(ClipRect::new(20, 10, 50, 30)));
        assert_eq!(page.control_at(31, 16), Some(control.node));
        assert_eq!(page.control_at(69, 39), Some(control.node));
        assert_eq!(page.control_at(70, 39), None);
        assert_eq!(page.control_at(69, 40), None);
    }

    #[test]
    fn overflow_collapsed_content_has_no_paint_hit_or_scroll_extent() {
        let source = "<body style='margin:0'><div style='max-height:0;overflow:hidden'><a href=hidden>Hidden</a><input name=q><div style='height:3000px;background:red'>Long</div></div><div style='height:20px;background:blue'>After</div></body>";
        let page = layout(&parse(source), 400);
        assert_eq!(page.height, 36);
        assert_eq!(rectangle(&page, 0x0000ff), (0, 0, 400, 20));
        let hidden = page
            .runs
            .iter()
            .position(|run| run.text == "Hidden")
            .unwrap();
        let clip = page.run_clip(hidden).unwrap();
        assert_eq!(clip.top, clip.bottom);
        assert_eq!(page.link_at(2, 2), None);
        let control = &page.controls[0];
        assert_eq!(page.control_at(control.x + 2, control.y + 2), None);
        let visible = layout(
            &parse(&source.replace("overflow:hidden", "overflow:visible")),
            400,
        );
        assert!(visible.height >= 3000);
        assert!(visible.run_clip(hidden).is_none());
    }

    #[test]
    fn overflow_nested_padding_clips_move_with_relative_and_flex_layout() {
        let doc = parse("<body style='margin:0'><div style='width:100px;height:40px;padding:5px;border:2px solid blue;overflow:hidden;position:relative;left:20px;top:10px'><div style='width:100px;height:100px;overflow:hidden;position:relative;left:30px;top:15px'><a href=wide style='display:block;width:200px;height:100px;background:red'>Wide</a></div></div></body>");
        let page = layout(&doc, 400);
        let red = page
            .items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    PaintItem::Rect {
                        color: 0xff0000,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(page.paint_clip(red), Some(ClipRect::new(57, 32, 75, 30)));
        assert_eq!(page.link_at(60, 35), Some("wide"));
        assert_eq!(page.link_at(134, 35), None);
        assert_eq!(page.link_at(60, 64), None);
        let flex = layout(&parse("<body style='margin:0'><div style='display:flex;width:200px;height:100px;justify-content:flex-end;align-items:flex-end'><div style='width:60px;height:25px;overflow:hidden'><a href=flex style='display:block;width:100px;height:80px;background:red'>Flex</a></div></div></body>"), 400);
        let red = flex
            .items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    PaintItem::Rect {
                        color: 0xff0000,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(flex.paint_clip(red), Some(ClipRect::new(140, 75, 60, 25)));
        assert_eq!(flex.link_at(145, 80), Some("flex"));
        assert_eq!(flex.link_at(205, 80), None);
        assert_eq!(flex.link_at(145, 101), None);
    }

    #[test]
    fn overflow_axes_nested_clips_intersect_across_paint_and_link_hits() {
        let doc = parse(concat!(
            "<body style='margin:0'><div style='width:80px;height:90px;overflow:clip visible'>",
            "<div style='width:120px;height:60px;overflow:visible clip'>",
            "<a href=inside style='display:block;width:120px;height:90px;background:red'></a>",
            "</div></div></body>"
        ));
        let page = layout(&doc, 300);
        let item = page.items.iter().position(|item| {
            matches!(item, PaintItem::Rect { color: 0xff0000, .. })
        }).unwrap();
        assert_eq!(page.paint_clip(item), Some(ClipRect::new(0, 0, 80, 60)));
        assert_eq!(page.link_at(79, 59), Some("inside"));
        assert_eq!(page.link_at(80, 59), None);
        assert_eq!(page.link_at(79, 60), None);
    }

    #[test]
    fn overflow_positioned_descendants_use_their_containing_block() {
        let doc = parse("<body style='margin:0'><div style='position:relative;width:200px;height:100px;overflow:hidden'><div style='height:0;overflow:hidden'><a href=absolute style='position:absolute;left:50px;top:10px;width:200px;height:30px;background:red'>Absolute</a><a href=fixed style='position:fixed;left:260px;top:20px;width:60px;height:30px;background:blue'>Fixed</a></div></div><div style='position:fixed;left:20px;top:140px;width:50px;height:30px;overflow:hidden'><a href=child style='display:block;width:100px;height:60px;background:green'>Child</a></div></body>");
        let mut page = layout(&doc, 400);
        assert_eq!(page.link_at(60, 20), Some("absolute"));
        assert_eq!(page.link_at(205, 20), None);
        assert_eq!(page.link_at(265, 25), Some("fixed"));
        assert_eq!(page.link_at(25, 145), Some("child"));
        assert_eq!(page.link_at(75, 145), None);
        let child = page
            .runs
            .iter()
            .position(|run| run.text == "Child")
            .unwrap();
        let initial = page.run_clip(child).unwrap();
        page.set_scroll(200);
        assert_eq!(page.run_clip(child), Some(initial.translate_y(200)));
        assert_eq!(page.link_at(25, 345), Some("child"));
        assert_eq!(page.link_at(75, 345), None);
        page.set_scroll(0);
        assert_eq!(page.run_clip(child), Some(initial));
        assert_eq!(page.link_at(25, 145), Some("child"));
    }

    #[test]
    fn empty_before_block_percentage_padding_reserves_clipping_ancestor_height() {
        for (pseudo,content,expected) in [("::before","\"\"",112),(":before","\"\"",112),(":before","none",0)] {
            let source=format!("<style>body{{margin:0}}#thumb{{display:block;position:relative;width:200px}}#thumb{pseudo}{{display:block;content:{content};padding-top:56.25%}}#link{{position:absolute;inset:0;overflow:hidden}}</style><body><div id=thumb><a id=link><span style='display:inline-block;width:200px;height:80px'></span></a></div></body>");
            let doc=parse(&source);
            let page=layout(&doc,400);
            let node=|id:&str|(0..doc.nodes.len()).find(|&node|doc.attr(node,"id")==Some(id)).unwrap();
            assert_eq!(page.border_rects[node("thumb")].unwrap().height,expected,"{pseudo} {content}");
            assert_eq!(page.border_rects[node("link")].unwrap().height,expected,"{pseudo} {content}");
        }
    }

    fn rectangle(page: &Layout, wanted: u32) -> (i32, i32, i32, i32) {
        page.items
            .iter()
            .find_map(|item| match item {
                PaintItem::Rect {
                    x,
                    y,
                    width,
                    height,
                    color,
                    ..
                } if *color == wanted => Some((*x, *y, *width, *height)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn inline_blocks_center_and_keep_block_controls_in_one_row() {
        // The old full-width button rows came from an inline-block wrapper
        // containing a block box. This original fixture isolates that pattern.
        let doc = parse("<style>body{margin:0}.outer{display:inline-block}.inner{display:block;height:30px;border:1px solid #777;background:#eee}input{height:30px}</style><body><center><span class=outer><span class=inner><input id=first type=submit value=Search style='width:130px'></span></span> <span class=outer><span class=inner><input id=second type=submit value=Explore style='width:150px'></span></span></center></body>");
        let page = layout(&doc, 500);
        assert_eq!(page.controls.len(), 2);
        let first = &page.controls[0];
        let second = &page.controls[1];
        assert_eq!((first.x, first.y, first.width), (103, 1, 130));
        assert_eq!((second.x, second.y, second.width), (247, 1, 150));
        assert_eq!(
            page.control_at(first.x + 20, first.y + 10),
            Some(first.node)
        );
        assert_eq!(
            page.control_at(second.x + 20, second.y + 10),
            Some(second.node)
        );
        let panels: Vec<_> = page
            .items
            .iter()
            .filter_map(|item| match item {
                PaintItem::Rect {
                    x,
                    y,
                    width,
                    height,
                    color: 0xeeeeee,
                    ..
                } => Some((*x, *y, *width, *height)),
                _ => None,
            })
            .collect();
        assert_eq!(panels, [(102, 0, 132, 32), (246, 0, 152, 32)]);
        let narrow = layout(&doc, 220);
        assert!(narrow.controls[1].y > narrow.controls[0].y);
        for control in &narrow.controls {
            assert_eq!(
                narrow.control_at(control.x + 1, control.y + 1),
                Some(control.node)
            );
        }
    }

    #[test]
    fn nested_inline_blocks_move_links_anchors_and_decorations_together() {
        let doc = parse("<body style='margin:0;text-align:center'><span style='background:red'>X<span style='display:inline-block;width:100px;padding:10px;background:blue;position:relative;left:5px'><div><a id=inside href=target>Top</a></div><div style='display:inline-block;background:yellow'>Bottom</div></span>Y</span><p>After</p></body>");
        let page = layout(&doc, 400);
        let blue = rectangle(&page, 0x0000ff);
        assert_eq!(blue.0, 145);
        assert_eq!(blue.2, 120);
        let top = page.runs.iter().find(|run| run.text == "Top").unwrap();
        assert_eq!(page.link_at(top.x + 2, top.y + 2), Some("target"));
        let anchor = page.anchors.iter().find(|(id, _)| id == "inside").unwrap();
        assert_eq!(anchor.1 + 1, top.y);
        let red = rectangle(&page, 0xff0000);
        assert_eq!(red.0, 128);
        assert_eq!(red.2, 144);
        assert_eq!(
            page.items
                .iter()
                .filter(|item| matches!(
                    item,
                    PaintItem::Rect {
                        color: 0xff0000,
                        ..
                    }
                ))
                .count(),
            1
        );
        let yellow = rectangle(&page, 0xffff00);
        let bottom = page.runs.iter().find(|run| run.text == "Bottom").unwrap();
        assert_eq!(yellow.0, bottom.x);
        assert_eq!(yellow.1 + 1, bottom.y);
    }

    #[test]
    fn inline_blocks_have_shrink_width_and_source_text_order() {
        let doc = parse("<body style='margin:0'>Before <span style='display:inline-block;padding:4px;border:1px solid blue'><div>One</div><div>Two</div></span> After</body>");
        let page = layout(&doc, 500);
        let one = page.runs.iter().find(|run| run.text == "One").unwrap();
        let two = page.runs.iter().find(|run| run.text == "Two").unwrap();
        assert_eq!(one.x, two.x);
        assert!(two.y > one.y);
        let words: Vec<_> = page
            .runs
            .iter()
            .map(|run| (run.text.as_str(), run.separator_before))
            .collect();
        assert_eq!(
            words,
            [("Before", ""), ("One", " "), ("Two", "\n"), ("After", " ")]
        );
        let before = &page.runs[0];
        let after = &page.runs[3];
        assert_eq!(before.y, two.y);
        assert_eq!(after.y, two.y);
        assert!(after.x - before.x < 250);
    }

    #[test]
    fn table_columns_center_form_controls_and_share_row_widths() {
        let doc = parse("<body style='margin:0'><center><table cellpadding=0 cellspacing=0><tr valign=top><td width=25%><td align=center nowrap><input id=search style='width:200px;height:30px'><br><span style='display:inline-block'><span style='display:block'><input type=submit value=Go style='width:50px;height:25px'></span></span> <span style='display:inline-block'><span style='display:block'><input type=submit value=Next style='width:70px;height:25px'></span></span><td align=left width=25%><a href=help>Help</a><tr><td>A<td align=center><a id=second href=second>B</a><td>C</table></center></body>");
        let page = layout(&doc, 700);
        assert_eq!(page.controls.len(), 3);
        let field = &page.controls[0];
        assert_eq!((field.x, field.width), (250, 200));
        assert_eq!(page.control_at(field.x + 2, field.y + 2), Some(field.node));
        let help = page.runs.iter().find(|run| run.text == "Help").unwrap();
        assert_eq!((help.x, help.y), (450, 1));
        assert_eq!(page.link_at(help.x + 1, help.y + 1), Some("help"));
        assert_eq!(page.controls[1].y, page.controls[2].y);
        assert_eq!(page.controls[1].x, 284);
        assert_eq!(page.controls[2].x, 346);
        let a = page.runs.iter().find(|run| run.text == "A").unwrap();
        let b = page.runs.iter().find(|run| run.text == "B").unwrap();
        let c = page.runs.iter().find(|run| run.text == "C").unwrap();
        assert_eq!((a.x, b.x, c.x), (194, 344, 494));
        assert_eq!(a.y, b.y);
        assert_eq!(b.y, c.y);
        assert!(b.y >= page.controls[1].y + page.controls[1].height);
        assert_eq!(page.link_at(b.x + 1, b.y + 1), Some("second"));
        assert_eq!(
            page.anchors
                .iter()
                .find(|(id, _)| id == "second")
                .unwrap()
                .1,
            b.y - 1
        );
    }

    #[test]
    fn table_spacing_padding_nested_boxes_and_vertical_alignment_are_geometric() {
        // Keep this geometry fixture independent of the default normal font metrics.
        let doc = parse("<body style='margin:0;line-height:24px'><table style='width:220px;border-spacing:4px 6px' cellpadding=3><tbody><tr><td style='background:red;height:50px' valign=top><a id=tall href=tall>A</a></td><td style='background:blue;position:relative;left:7px' valign=bottom><a id=bottom href=bottom>B</a></td></tr><tr><td><table cellpadding=0 cellspacing=0><tr><td><a href=nested>N</a></td><td>Z</td></tr></table></td><td>C</td></tr></tbody></table></body>");
        let page = layout(&doc, 400);
        let a = page.runs.iter().find(|run| run.text == "A").unwrap();
        let b = page.runs.iter().find(|run| run.text == "B").unwrap();
        let n = page.runs.iter().find(|run| run.text == "N").unwrap();
        assert_eq!((a.x, a.y), (7, 12));
        assert!(b.y > a.y);
        assert_eq!(page.link_at(b.x + 1, b.y + 1), Some("bottom"));
        assert_eq!(
            page.anchors
                .iter()
                .find(|(id, _)| id == "bottom")
                .unwrap()
                .1,
            b.y - 3
        );
        assert!(n.y > b.y);
        assert_eq!(page.link_at(n.x + 1, n.y + 1), Some("nested"));
        let red = rectangle(&page, 0xff0000);
        let blue = rectangle(&page, 0x0000ff);
        assert_eq!((red.1, red.3), (6, 56));
        assert_eq!((blue.1, blue.3), (6, 56));
        assert_eq!(b.x, blue.0 + 3);
        assert_eq!(b.y - 3 + 24 + 3, blue.1 + blue.3);
    }

    #[test]
    fn table_row_and_group_client_boxes_follow_final_rendered_row_extents() {
        let doc = parse("<body style='margin:0'><table cellpadding=0 style='width:220px;border-spacing:4px 6px'><thead id=head><tr id=heading style='background:#123456'><td style='height:11px'></td></tr></thead><tbody id=body><tr id=first style='background:red'><td style='height:20px;padding:3px;border:2px solid black'></td></tr><tr id=second style='background:blue'><td style='height:40px'></td></tr></tbody><tbody id=hidden style='display:none'><tr id=hidden-row><td style='height:500px'></td></tr></tbody><tbody id=empty></tbody><tfoot id=foot><tr id=last style='background:#654321'><td style='height:17px'></td></tr></tfoot></table></body>");
        let node = |id| {
            (0..doc.nodes.len())
                .find(|&node| doc.attr(node, "id") == Some(id))
                .unwrap()
        };
        for zoom in [1.0, 2.0] {
            let page = build_viewport(&doc, 600, 400, zoom, &HashMap::new(), &HashMap::new());
            let client = |id| page.client_boxes[node(id)].expect("rendered table box");
            for (id, color) in [
                ("heading", 0x123456),
                ("first", 0xff0000),
                ("second", 0x0000ff),
                ("last", 0x654321),
            ] {
                let painted = rectangle(&page, color);
                let row = client(id);
                assert_eq!(
                    (row.width, row.height, row.left, row.top),
                    (painted.2, painted.3, 0, 0)
                );
            }
            let first = rectangle(&page, 0xff0000);
            let second = rectangle(&page, 0x0000ff);
            let body = client("body");
            assert_eq!(
                (body.width, body.height, body.left, body.top),
                (first.2, second.1 + second.3 - first.1, 0, 0)
            );
            assert_eq!(body.height, (76.0 * zoom) as i32);
            assert_eq!(client("head").height, client("heading").height);
            assert_eq!(client("foot").height, client("last").height);
            assert!(page.client_boxes[node("hidden")].is_none());
            assert!(page.client_boxes[node("hidden-row")].is_none());
            assert!(page.client_boxes[node("empty")].is_none());
        }
    }

    #[test]
    fn author_alignment_overrides_legacy_center_and_nowrap_still_collapses_spaces() {
        let doc = parse("<body style='margin:0'><center style='text-align:left'><div style='width:80px;background:red'>X</div></center><div style='width:35px;white-space:nowrap'>One  two\nthree</div></body>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000).0, 0);
        let words: Vec<_> = page.runs.iter().filter(|run| run.text != "X").collect();
        assert_eq!(
            words
                .iter()
                .map(|run| run.text.as_str())
                .collect::<Vec<_>>(),
            ["One", "two", "three"]
        );
        assert!(words.iter().all(|run| run.y == words[0].y));
        assert_eq!(words[1].x - words[0].x, 48);
    }

    #[test]
    fn atomic_inline_wrapping_uses_the_parent_whitespace_context() {
        // Keep this geometry fixture independent of the default normal font metrics.
        for (parent, child, expected) in [
            ("normal", "nowrap", (0, 24)),
            ("nowrap", "normal", (84, 0)),
            ("pre", "normal", (84, 0)),
        ] {
            let doc = parse(&format!("<body style='margin:0;line-height:24px;white-space:{parent}'>Before <span style='display:inline-block;width:150px;white-space:{child};background:red'>X</span></body>"));
            let page = layout(&doc, 200);
            let red = rectangle(&page, 0xff0000);
            assert_eq!((red.0, red.1), expected);
        }
    }

    #[test]
    fn closed_details_projects_only_its_first_summary_for_each_formatting_context() {
        for display in ["block", "inline-block", "flex", "grid", "table"] {
            let doc = parse(&format!(r#"<body style='margin:0'>
                <details style='display:{display};width:300px'>
                  <a id=missing href=before style='position:fixed;transform:translate(3px,4px);top:0;left:0'>secret</a>
                  <summary><a href=allowed>visible</a></summary>
                  <summary><button>secret</button></summary>
                </details>
                <details open=false><button>open</button></details>"#));
            let node = (1..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("missing")).unwrap();
            let page = layout(&doc, 400);
            assert!(page.border_rects[node].is_none(), "{display}");
            assert!(!page.offset_unavailable[node], "{display}");
            assert_eq!(page.controls.len(), 1, "{display}");
            assert_eq!(page.targets, ["allowed"], "{display}");
            let link_text: String = page.runs.iter().filter(|run| run.link == Some(0))
                .map(|run| run.text.as_str()).collect();
            assert_eq!(link_text, "visible", "{display}");
            assert!(!page.runs.iter().any(|run| run.text.contains("secret")), "{display}");
        }
    }

    #[test]
    fn hidden_until_found_preserves_outer_boxes_and_skips_descendant_projections() {
        for display in ["block", "inline-block", "flex", "grid", "table"] {
            let doc = parse(&format!(r#"<body style='margin:0'>
                <section id=outer hidden=UNTIL-FOUND style='display:{display};width:80px;height:25px;
                    margin:3px;padding:4px;border:2px solid blue;background:red'>
                    <a id=fixed href=refused style='position:fixed;top:0;left:0;width:50px;height:50px'>secret</a>
                    <button id=control>refused</button>
                </section>
                <div id=author hidden=until-found style='--show:visible;content-visibility:var(--show)'>
                    <a href=allowed>visible</a></div>
                <div id=ordinary hidden style='content-visibility:visible'>ordinary</div>"#));
            let node = |id| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
            let page = layout(&doc, 400);
            let outer = page.border_rects[node("outer")].unwrap();
            assert_eq!((outer.width, outer.height), (92, 37), "{display}");
            assert_eq!(rectangle(&page, 0xff0000), (outer.x, outer.y, outer.width, outer.height));
            for id in ["fixed", "control", "ordinary"] {
                assert!(page.border_rects[node(id)].is_none(), "{display} {id}");
                assert!(!page.offset_unavailable[node(id)], "{display} {id} lacks a box");
            }
            assert!(page.controls.is_empty());
            assert_eq!(page.targets, ["allowed"]);
            assert!(page.link_at(5, 5).is_none());
            assert!(page.runs.iter().any(|run| run.text == "visible"));
            assert!(!page.runs.iter().any(|run| run.text == "secret" || run.text == "ordinary"));
        }
    }

    #[test]
    fn link_box_padding_children_overlays_and_fixed_scroll_share_paint_order() {
        let doc = parse("<body style='margin:0'><a href=outer style='display:inline-block;width:160px;height:80px;padding:10px;background:red'><a href=inner style='display:block;width:60px;height:30px;background:blue'>Inner</a><input name=q style='width:100px;height:25px'></a><a href=empty style='display:inline-block;width:50px;height:40px'></a><div style='position:absolute;left:2px;top:2px;width:5px;height:5px;background:black'></div><a href=fixed style='position:fixed;right:5px;bottom:5px;width:60px;height:40px;background:green'>Pin</a></body>");
        let mut page = build_viewport(&doc, 400, 300, 1.0, &HashMap::new(), &HashMap::new());
        assert_eq!(page.link_at(8, 8), Some("outer"));
        assert_eq!(page.link_at(12, 12), Some("inner"));
        let control = &page.controls[0];
        assert_eq!(
            page.control_at(control.x + 2, control.y + 2),
            Some(control.node)
        );
        assert_eq!(page.link_at(control.x + 2, control.y + 2), None);
        assert_eq!(page.link_at(3, 3), None);
        // Empty inline-block alignment uses its bottom margin edge as baseline.
        let empty = page
            .items
            .iter()
            .find_map(|item| match item {
                PaintItem::HitBox {
                    x,
                    y,
                    width: 50,
                    height: 40,
                    ..
                } => Some((*x, *y)),
                _ => None,
            })
            .unwrap();
        assert_eq!(page.link_at(empty.0 + 20, empty.1 + 10), Some("empty"));
        assert_eq!(page.link_at(390, 290), Some("fixed"));
        page.set_scroll(200);
        assert_eq!(page.link_at(390, 490), Some("fixed"));
        page.set_scroll(0);
        assert_eq!(page.link_at(390, 290), Some("fixed"));
        let decorated = parse("<body style='margin:0'><a href=target style='display:inline-block;width:100px;padding:10px;background:red'><span style='padding:5px;background:blue'>X</span></a></body>");
        let decorated = layout(&decorated, 300);
        let blue = rectangle(&decorated, 0x0000ff);
        assert_eq!(decorated.link_at(blue.0 + 1, blue.1 + 1), Some("target"));
    }

    #[test]
    fn relative_offsets_move_geometry_without_changing_normal_flow() {
        let doc = parse("<style>body{margin:0}div{margin:0}</style><body><div style='width:100px;height:40px;background:red;position:relative;left:20px;right:99px;top:10px;bottom:99px'><a id=target href='#target'>Moved</a></div><div style='height:20px;background:blue'>Next</div></body>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000), (20, 10, 100, 40));
        assert_eq!(rectangle(&page, 0x0000ff), (0, 40, 400, 20));
        let run = page.runs.iter().find(|run| run.text == "Moved").unwrap();
        assert_eq!((run.x, run.y), (20, 11));
        assert_eq!(page.link_at(run.x + 2, run.y + 2), Some("#target"));
        assert_eq!(
            page.anchors
                .iter()
                .find(|(id, _)| id == "target")
                .unwrap()
                .1,
            10
        );
        let source: Vec<_> = page.runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(source, ["Moved", "Next"]);
        for offset in [0, 30] {
            let doc = parse(&format!("<body style='margin:0'><span style='background:red;position:relative;left:{offset}px'><span style='position:relative;left:100px;background:blue'><a href=one>A</a></span><a href=two>B</a></span></body>"));
            let page = layout(&doc, 400);
            assert_eq!(rectangle(&page, 0xff0000), (offset, 1, 24, 18));
            assert_eq!(rectangle(&page, 0x0000ff), (offset + 100, 1, 12, 18));
            assert_eq!(page.link_at(offset + 13, 2), Some("two"));
            assert_eq!(page.link_at(offset + 101, 2), Some("one"));
        }
        let doc = parse("<body style='margin:0'><span style='position:relative;top:100px;padding-bottom:40px;border-bottom:2px solid blue;background:red'>A</span></body>");
        let page = layout(&doc, 400);
        let background = rectangle(&page, 0xff0000);
        assert!(page.height >= background.1 + background.3 + 16);
    }

    #[test]
    fn absolute_padding_containing_block_stretch_percentages_and_margins() {
        let doc = parse("<style>body{margin:0}</style><body><div style='position:relative;margin:20px 0 0 30px;width:200px;height:120px;padding:10px;border:4px solid black'><div style='position:absolute;inset:10px 20px;padding:5px;border:2px solid black;background:red'></div><div style='position:absolute;right:8px;bottom:6px;width:50px;height:30px;margin:2px;background:blue'></div><div style='position:absolute;left:25%;top:50%;width:10px;height:10px;background:green'></div></div><div style='height:10px;background:purple'></div></body>");
        let page = layout(&doc, 500);
        assert_eq!(rectangle(&page, 0xff0000), (54, 34, 180, 120));
        assert_eq!(rectangle(&page, 0x0000ff), (194, 126, 50, 30));
        assert_eq!(rectangle(&page, 0x008000), (89, 94, 10, 10));
        assert_eq!(rectangle(&page, 0x800080), (0, 168, 500, 10));
        let doc = parse("<body style='margin:0'><div style='position:relative;width:200px;height:100px'><div style='position:absolute;inset:0;width:260px;height:160px;margin:auto;background:red'></div></div></body>");
        assert_eq!(rectangle(&layout(&doc, 400), 0xff0000), (0, -30, 260, 160));
    }

    #[test]
    fn positioned_nodes_do_not_consume_flex_space_and_keep_source_order() {
        let doc = parse("<style>body{margin:0}</style><body><div style='position:relative;width:300px;height:200px'><div style='display:flex;gap:10px;height:50px'><div style='flex:1;min-width:0;background:red'>Before</div><div style='position:absolute;right:5px;top:0;width:90px'>Middle</div><div style='flex:1;min-width:0;background:blue'>After</div></div><div style='position:absolute;left:30px;top:60px;width:100px;height:60px;background:green'><div style='position:absolute;left:50%;top:50%;width:20px;height:10px;background:purple'></div></div></div></body>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000), (0, 0, 145, 50));
        assert_eq!(rectangle(&page, 0x0000ff), (155, 0, 145, 50));
        assert_eq!(rectangle(&page, 0x008000), (30, 60, 100, 60));
        assert_eq!(rectangle(&page, 0x800080), (80, 90, 20, 10));
        let middle = page.runs.iter().find(|run| run.text == "Middle").unwrap();
        assert_eq!((middle.x, middle.y), (205, 1));
        assert_eq!(
            page.runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<Vec<_>>(),
            ["Before", "Middle", "After"]
        );
    }

    #[test]
    fn fixed_viewport_geometry_scrolls_exactly_without_growing_document() {
        let doc = parse("<style>body{margin:0}</style><body><div style='position:relative;left:50px;top:20px;height:2000px'><div style='position:fixed;right:10px;bottom:20px;width:100px;height:80px;background:blue'><a id=pin href='#pin'>Fixed</a><input name=q style='width:80px'><span style='background:yellow'>Label</span><div id=nested style='position:absolute;right:0;bottom:0;width:10px;height:10px;background:red'></div></div><div style='position:fixed;top:9000px;width:1px;height:100px;background:green'></div></div></body>");
        let mut page = build_viewport(&doc, 500, 300, 1.0, &HashMap::new(), &HashMap::new());
        assert_eq!(rectangle(&page, 0x0000ff), (390, 200, 100, 80));
        assert_eq!(rectangle(&page, 0xff0000), (480, 270, 10, 10));
        assert_eq!(page.height, 2036);
        let run = page
            .runs
            .iter()
            .position(|run| run.text == "Fixed")
            .unwrap();
        let node = page.controls[0].node;
        assert!(
            page.run_is_fixed(run)
                && page.control_is_fixed(node)
                && page.anchor_is_fixed("pin")
                && page.anchor_is_fixed("nested")
        );
        let initial = (page.runs[run].y, page.controls[0].y, page.anchors.clone());
        let decoration = rectangle(&page, 0xffff00);
        page.set_scroll(700);
        assert_eq!(rectangle(&page, 0x0000ff), (390, 900, 100, 80));
        assert_eq!(rectangle(&page, 0xff0000), (480, 970, 10, 10));
        assert_eq!(page.runs[run].y, initial.0 + 700);
        assert_eq!(page.controls[0].y, initial.1 + 700);
        assert_eq!(rectangle(&page, 0xffff00).1, decoration.1 + 700);
        assert_eq!(
            page.link_at(page.runs[run].x + 2, page.runs[run].y + 2),
            Some("#pin")
        );
        assert_eq!(
            page.control_at(page.controls[0].x + 2, page.controls[0].y + 2),
            Some(node)
        );
        for scroll in [1_000_000, 1_000_000, 21, 0] {
            page.set_scroll(scroll);
        }
        assert_eq!(
            (page.runs[run].y, page.controls[0].y, page.anchors.clone()),
            initial
        );
        assert_eq!(rectangle(&page, 0x0000ff), (390, 200, 100, 80));
        let zoomed = build_viewport(&doc, 600, 450, 1.5, &HashMap::new(), &HashMap::new());
        assert_eq!(rectangle(&page, 0xffff00), decoration);
        assert_eq!(rectangle(&zoomed, 0x0000ff), (435, 300, 150, 120));
    }

    #[test]
    fn stage_observations_distinguish_viewport_candidates_from_occluded_hits() {
        let doc = parse("<body style='margin:0'><a href=visible>Visible</a><a href=empty></a><a href=hidden style='display:none'>Hidden</a><div style='height:0;overflow:hidden'><a href=clipped>Clipped</a></div><a href=fixed style='position:fixed;left:150px;top:20px'>Fixed</a><div style='height:1200px'></div><a href=below>Below</a><div style='position:absolute;left:0;top:0;width:120px;height:60px;background:red'></div></body>");
        let mut page = build_viewport(&doc, 400, 200, 1.0, &HashMap::new(), &HashMap::new());
        let fixed = page.runs.iter().find(|r| r.text == "Fixed").unwrap();
        assert_eq!(page.link_at(fixed.x + 1, fixed.y + 1), Some("fixed"));
        assert_eq!(page.link_at(1, 1), None); // Visible link is genuinely occluded.
        assert_eq!(page.viewport_link_regions(400, 0, 200), 3); // Fixed link has box and text regions.
        assert!(page.link_targets().count() > page.viewport_link_regions(400, 0, 200));
        page.set_scroll(500);
        assert_eq!(page.viewport_link_regions(400, 500, 200), 2);
        assert_eq!(page.viewport_link_regions(0, 500, 200), 0);
    }

    #[test]
    fn positioned_sibling_paint_and_link_hits_follow_live_order_with_stable_node_ids() {
        let mut doc = parse("<!doctype html><style>body{margin:0}a{display:block;position:absolute;left:0;top:0;width:80px;height:30px}#a{background:red}#b{background:blue}</style><body><a id=a href=first>A</a><a id=b href=second>B</a></body>");
        let find = |id| (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap();
        let (a, b) = (find("a"), find("b"));
        let parent = doc.nodes.iter().position(|node| node.children.contains(&a) && node.children.contains(&b)).unwrap();
        let verify = |doc: &Document, front, url, color| {
            let scene = layout(doc, 240);
            assert_eq!(scene.element_node_at(20, 15), Some(front));
            assert_eq!(scene.link_at(20, 15), Some(url));
            let last = scene.items.iter().rev().find_map(|item| match item {
                PaintItem::Rect {node, color, ..} if *node == a || *node == b => Some((*node, *color)),
                _ => None,
            });
            assert_eq!(last, Some((front, color)));
        };
        verify(&doc, b, "second", 0x0000ff);
        let siblings = &mut doc.nodes[parent].children;
        let first = siblings.iter().position(|&n| n == a).unwrap();
        let second = siblings.iter().position(|&n| n == b).unwrap();
        siblings.swap(first, second);
        verify(&doc, a, "first", 0xff0000);
    }

    #[test]
    fn positioned_paint_order_blocks_click_through_opaque_backgrounds() {
        let doc = parse("<style>body{margin:0}</style><body><a href=behind>UnderlyingLink</a><div style='position:absolute;left:0;top:0;width:200px;height:60px;background:red'><a href=front>Top</a></div></body>");
        let page = layout(&doc, 400);
        assert_eq!(page.link_at(2, 2), Some("front"));
        assert_eq!(page.link_at(80, 2), None);
        assert_eq!(page.control_at(80, 2), None);
        let red = page
            .items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    PaintItem::Rect {
                        color: 0xff0000,
                        ..
                    }
                )
            })
            .unwrap();
        assert!(page.paint_is_positioned(red));
        assert!(!page.run_is_fixed(0));
        let nested = parse("<style>body{margin:0}</style><body><div style='position:absolute;left:0;top:0;width:100px;height:60px;background:red'><a style='position:absolute;left:0;top:0' href=early>Early</a></div><a style='position:absolute;left:0;top:0' href=late>Later</a></body>");
        assert_eq!(layout(&nested, 400).link_at(2, 2), Some("late"));
        let relative = parse("<style>body{margin:0}</style><body><div style='position:relative;top:20px;height:20px;background:red'><a href=relative>Relative</a></div><div style='height:20px;background:blue'>Normal</div></body>");
        assert_eq!(layout(&relative, 400).link_at(2, 22), Some("relative"));
    }

    #[test]
    fn positioned_replaced_images_preserve_dimensions_decoration_and_link_hits() {
        let doc = parse("<style>body{margin:0}</style><body><a href=image><img width=60 height=40 style='position:absolute;right:0;bottom:0;padding:5px;border:2px solid red'></a></body>");
        let node = doc
            .nodes
            .iter()
            .position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "img"))
            .unwrap();
        let page = build_viewport(
            &doc,
            200,
            100,
            1.0,
            &HashMap::new(),
            &HashMap::from([(node, (120, 80))]),
        );
        let bounds = page
            .items
            .iter()
            .find_map(|item| match item {
                PaintItem::Image {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => Some((*x, *y, *width, *height)),
                _ => None,
            })
            .unwrap();
        assert_eq!(bounds, (133, 53, 60, 40));
        assert_eq!(page.link_at(134, 54), Some("image"));
        assert_eq!(page.link_at(127, 47), None);
        assert_eq!(page.height, 116);
    }

    #[test]
    fn relative_percent_height_requires_a_definite_container_and_offsets_are_bounded() {
        for (height, expected_y) in [("height:100px", 10), ("height:50%", 0), ("", 0)] {
            let doc = parse(&format!("<style>body{{margin:0}}</style><body><div style='width:200px;{height}'><div style='position:relative;left:10%;top:10%;width:20px;height:20px;background:red'></div></div></body>"));
            let page = layout(&doc, 400);
            assert_eq!(rectangle(&page, 0xff0000), (20, expected_y, 20, 20));
        }
        let mut source = String::from("<style>body{margin:0}.box{position:absolute;left:1e30px;top:-1e30px;width:1px;height:1px;background:red}</style><body>");
        source.push_str(&"<div class=box></div>".repeat(MAX_POSITIONED + 5));
        source.push_str("<p>Still here</p></body>");
        let page = layout(&parse(&source), 400);
        assert_eq!(
            page.items
                .iter()
                .filter(|item| matches!(
                    item,
                    PaintItem::Rect {
                        color: 0xff0000,
                        ..
                    }
                ))
                .count(),
            MAX_POSITIONED
        );
        assert!(page.runs.iter().any(|run| run.text == "Still"));
        assert!(page.height <= MAX_HEIGHT);
    }

    #[test]
    fn cascade_layers_keep_full_width_flex_headers_inside_the_parent() {
        let doc = parse("<style>@layer reset, components;\
            @layer reset{*{box-sizing:border-box}body{margin:0}}\
            @layer components{#bar{display:flex;width:100%;padding-inline:16px}\
            #label{flex:1 1 auto;overflow:hidden}#action{flex:0 0 80px;height:24px}}\
            </style><body><div id=bar><div id=label><div style='width:600px'></div></div>\
            <div id=action></div></div></body>");
        for width in [320, 640] {
            let page = layout(&doc, width);
            let rect = |id: &str| {
                let n = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap();
                page.border_rects[n].unwrap()
            };
            let bar = rect("bar");
            let action = rect("action");
            assert_eq!((bar.x, bar.width), (0, width));
            assert_eq!((rect("label").x, action.x + action.width), (16, width - 16));
        }
    }

    #[test]
    fn flex_scrollable_overflow_releases_only_the_automatic_main_minimum() {
        for (style, expected) in [
            ("overflow:hidden", 220),
            ("overflow:auto", 220),
            ("overflow:scroll", 220),
            ("overflow-y:hidden", 220),
            ("overflow:hidden;min-width:240px", 240),
            ("overflow:visible", 480),
            ("overflow:clip", 480),
        ] {
            let doc = parse(&format!("<div style='display:flex;width:300px'>\
                <div style='flex:1 1 auto;{style};background:red'><div style='width:480px;height:20px'></div></div>\
                <div style='flex:0 0 80px;background:blue;height:20px'></div></div>"));
            let page = layout(&doc, 640);
            let label = rectangle(&page, 0xff0000);
            let action = rectangle(&page, 0x0000ff);
            assert_eq!((label.2, action.0, action.2), (expected, expected, 80), "{style}");
        }
    }

    #[test]
    fn flex_column_scrollable_item_respects_an_explicit_minimum() {
        for (style, expected) in [("overflow:auto", 80), ("overflow:auto;min-height:90px", 90)] {
            let doc = parse(&format!("<div style='display:flex;flex-direction:column;height:100px;width:200px'>\
                <div style='flex:1 1 auto;{style};background:red'><div style='height:180px'></div></div>\
                <div style='flex:0 0 20px;background:blue'></div></div>"));
            let page = layout(&doc, 400);
            let content = rectangle(&page, 0xff0000);
            let action = rectangle(&page, 0x0000ff);
            assert_eq!((content.3, action.1, action.3), (expected, expected, 20), "{style}");
        }
    }

    #[test]
    fn flex_growth_shrink_and_min_max_freezing_use_available_space() {
        for (first, second, justify, expected) in [
            (
                "flex:1 1 0px",
                "flex:2 1 0px",
                "flex-start",
                (0, 100, 100, 200),
            ),
            (
                "flex:1 1 0px;max-width:80px",
                "flex:2 1 0px",
                "flex-start",
                (0, 80, 80, 220),
            ),
            (
                "flex:0 1 200px;min-width:180px",
                "flex:0 1 200px",
                "flex-start",
                (0, 180, 180, 120),
            ),
            (
                "flex:.25 1 0px",
                "flex:.25 1 0px",
                "center",
                (75, 75, 150, 75),
            ),
        ] {
            let doc = parse(&format!("<div style='display:flex;width:300px;justify-content:{justify}'><div style='background:red;min-width:0;{first}'>A</div><div style='background:blue;min-width:0;{second}'>B</div></div>"));
            let page = layout(&doc, 400);
            let red = rectangle(&page, 0xff0000);
            let blue = rectangle(&page, 0x0000ff);
            assert_eq!(
                (red.0, red.2, blue.0, blue.2),
                expected,
                "{first} / {second}"
            );
            assert_eq!(red.1, blue.1);
        }
    }

    #[test]
    fn flex_wrap_gaps_border_box_and_percentage_basis_are_geometric() {
        let doc = parse("<div style='display:flex;flex-wrap:wrap;gap:20px 10px;width:250px'><div style='flex:0 0 120px;box-sizing:border-box;padding:10px;border:2px solid black;height:60px;background:red'>A</div><div style='flex:0 0 120px;height:60px;background:blue'>B</div><div style='flex:0 0 120px;height:60px;background:green'>C</div></div>");
        let page = layout(&doc, 500);
        assert_eq!(rectangle(&page, 0xff0000), (0, 0, 120, 60));
        assert_eq!(rectangle(&page, 0x0000ff), (130, 0, 120, 60));
        assert_eq!(rectangle(&page, 0x008000), (0, 80, 120, 60));
        let doc = parse("<div style='display:flex;width:300px'><div style='flex:0 0 25%;background:red'>A</div><div style='flex:0 0 75%;background:blue'>B</div></div>");
        let page = layout(&doc, 500);
        assert_eq!(
            (rectangle(&page, 0xff0000).2, rectangle(&page, 0x0000ff).2),
            (75, 225)
        );
    }

    #[test]
    fn flex_fractional_main_sizes_fit_before_pixel_rounding_and_keep_real_overflow() {
        for sizing in ["width:50%;flex:0 0 auto", "flex:0 0 50%", "width:50%;flex:none;min-width:50%;max-width:50%"] {
            let doc=parse(&format!("<div style='display:flex;flex-wrap:wrap;width:101px'><div style='min-width:0;{sizing};box-sizing:border-box;padding:4px;border:2px solid black;height:40px;background:red'>A</div><div style='min-width:0;{sizing};box-sizing:border-box;padding:4px;border:2px solid black;height:40px;background:blue'>B</div></div>"));
            let page=layout(&doc,500);let first=rectangle(&page,0xff0000);let second=rectangle(&page,0x0000ff);
            assert_eq!((first.0,first.1,first.2,second.0,second.1,second.2),(0,0,51,51,0,50),"{sizing}");
        }
        for sizing in ["box-sizing:content-box;width:50%;min-width:0", "box-sizing:border-box;width:50%;min-width:51px"] {
            let doc=parse(&format!("<div style='display:flex;flex-wrap:wrap;width:101px'><div style='flex:none;{sizing};padding:4px;border:2px solid black;height:40px;background:red'>A</div><div style='flex:none;{sizing};padding:4px;border:2px solid black;height:40px;background:blue'>B</div></div>"));
            let page=layout(&doc,500);assert!(rectangle(&page,0x0000ff).1>=rectangle(&page,0xff0000).3,"Real outer-size overflow must still wrap: {sizing}");
        }
    }

    #[test]
    fn flex_percentage_line_fit_uses_physical_reference_at_fractional_zoom() {
        let doc=parse("<div style='display:flex;flex-wrap:wrap;width:100%'><div style='width:50%;flex:none;min-width:0;box-sizing:border-box;padding:4px;border:2px solid black;height:40px;background:red'>A</div><div style='width:50%;flex:none;min-width:0;box-sizing:border-box;padding:4px;border:2px solid black;height:40px;background:blue'>B</div></div>");
        for (width,zoom) in [(64,1.5),(60,1.1),(101,1.25)] {
            let page=build(&doc,width,zoom,&HashMap::new(),&HashMap::new());
            let first=rectangle(&page,0xff0000);let second=rectangle(&page,0x0000ff);
            assert_eq!(first.1,second.1,"Two halves must fit before pixel allocation at zoom{zoom}: {first:?}, {second:?}");
            assert_eq!(first.2+second.2,width);
            assert_eq!(first.0+first.2,second.0);
        }
    }

    #[test]
    fn flex_nested_stretch_moves_text_links_and_anchors_without_repainting() {
        // Keep this geometry fixture independent of the default normal font metrics.
        for direction in ["row", "column"] {
            let doc = parse(&format!("<div style='display:flex;line-height:24px;width:300px;min-height:120px'><div style='display:flex;flex-direction:{direction};justify-content:center;align-items:center;flex:1;min-width:0;background:red'><a id=mark href=destination>A</a></div><div style='flex:1;min-width:0;background:blue'>B</div></div>"));
            let page = layout(&doc, 500);
            assert_eq!(rectangle(&page, 0xff0000), (0, 0, 150, 120));
            assert_eq!(rectangle(&page, 0x0000ff), (150, 0, 150, 120));
            let first = page.runs.iter().find(|run| run.text == "A").unwrap();
            assert_eq!((first.x, first.y), (69, 51), "{direction}");
            assert_eq!(
                page.anchors.iter().find(|(id, _)| id == "mark").unwrap().1,
                48
            );
            assert_eq!(page.link_at(first.x + 1, first.y + 1), Some("destination"));
            assert_eq!(
                page.runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<Vec<_>>(),
                ["A", "B"]
            );
        }
    }

    #[test]
    fn flex_column_growth_reverse_and_logical_start_keep_source_order() {
        let doc = parse("<div style='display:flex;flex-direction:column;width:200px;height:200px;gap:10px'><div style='flex:1;min-height:0;background:red'>A</div><div style='flex:3;min-height:0;background:blue'>B</div></div>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000), (0, 0, 200, 48));
        assert_eq!(rectangle(&page, 0x0000ff), (0, 58, 200, 142));
        let doc = parse("<div style='display:flex;flex-direction:column;width:200px;height:100px'><div style='height:80px;background:red'>A</div><div style='height:80px;background:blue'>B</div></div>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000), (0, 0, 200, 50));
        assert_eq!(rectangle(&page, 0x0000ff), (0, 50, 200, 50));
        for (justify, x) in [("flex-start", 160), ("start", 40)] {
            let doc = parse(&format!("<div style='display:flex;flex-direction:row-reverse;width:200px;justify-content:{justify}'><a href=one style='flex:none;width:40px;background:red'>A</a><a href=two style='flex:none;width:40px;background:blue'>B</a></div>"));
            let page = layout(&doc, 400);
            assert_eq!(rectangle(&page, 0xff0000).0, x);
            assert_eq!(rectangle(&page, 0x0000ff).0, x - 40);
            assert_eq!(
                page.runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<Vec<_>>(),
                ["A", "B"]
            );
            assert_eq!(page.link_at(x + 1, 1), Some("one"));
        }
    }

    #[test]
    fn flex_intrinsics_ignore_whitespace_boxes_and_text_node_margins() {
        let doc = parse("<div style='display:flex;width:200px'><div style='display:flex;flex:none;gap:10px;margin:20px;background:red'>A\n <input type=hidden name=ignored><span>B</span>\n </div><div style='flex:none;width:40px;background:blue'>C</div></div>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000).2, 34);
        assert_eq!(rectangle(&page, 0xff0000).0, 20);
        assert_eq!(rectangle(&page, 0x0000ff).0, 74);
        let a = page.runs.iter().find(|r| r.text == "A").unwrap();
        let b = page.runs.iter().find(|r| r.text == "B").unwrap();
        assert_eq!((a.x, b.x), (20, 42));
    }

    #[test]
    fn flex_auto_margins_and_wrapped_line_alignment_consume_spare_space() {
        // Keep this geometry fixture independent of the default normal font metrics.
        let doc = parse("<div style='display:flex;width:200px;height:100px'><div style='flex:none;width:40px;height:20px;margin-right:auto;margin-top:auto;margin-bottom:auto;background:red'>A</div><div style='flex:none;width:40px;background:blue'>B</div></div>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000), (0, 40, 40, 20));
        assert_eq!(rectangle(&page, 0x0000ff), (160, 0, 40, 100));
        let doc = parse("<div style='display:flex;flex-wrap:wrap;width:120px;height:200px;align-content:normal;align-items:center'><div style='flex:none;width:120px;height:20px;background:red'>A</div><div style='flex:none;width:120px;height:20px;background:blue'>B</div></div>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000).1, 40);
        assert_eq!(rectangle(&page, 0x0000ff).1, 140);
        let doc = parse("<div style='display:flex;line-height:24px;flex-direction:column;width:200px'><div style='margin-left:auto;background:red'>A</div></div>");
        let page = layout(&doc, 400);
        assert_eq!(rectangle(&page, 0xff0000), (188, 0, 12, 24));
    }

    #[test]
    fn flex_controls_images_and_zoom_use_final_hit_regions() {
        let doc = parse("<div style='display:flex;width:300px;height:100px;align-items:flex-end;gap:10px'><input style='width:80px;height:30px'><a href=picture><img id=pic width=60 height=40></a></div>");
        for zoom in [1.0, 1.5] {
            let page = build(&doc, 800, zoom, &HashMap::new(), &HashMap::new());
            let control = &page.controls[0];
            assert_eq!(
                (control.x, control.y, control.width, control.height),
                (
                    0,
                    (70.0 * zoom) as i32,
                    (80.0 * zoom) as i32,
                    (30.0 * zoom) as i32
                )
            );
            assert_eq!(
                page.control_at(control.x + 1, control.y + 1),
                Some(control.node)
            );
            let image = page
                .items
                .iter()
                .find_map(|item| match item {
                    PaintItem::Image {
                        x,
                        y,
                        width,
                        height,
                        ..
                    } => Some((*x, *y, *width, *height)),
                    _ => None,
                })
                .unwrap();
            // The anchor is a real inline container: its image has the root
            // normal-line descent below it; the direct control above does not.
            let scale = (16.0 * zoom / 8.0).round() as i32;
            let root_descent = 2 * scale + scale - scale / 2;
            assert_eq!(
                image,
                (
                    (90.0 * zoom) as i32,
                    (100.0 * zoom) as i32 - (40.0 * zoom) as i32 - root_descent,
                    (60.0 * zoom) as i32,
                    (40.0 * zoom) as i32
                )
            );
            assert_eq!(page.link_at(image.0 + 1, image.1 + 1), Some("picture"));
        }
        for direction in ["row", "column"] {
            for (css, expected_height) in [("", 40), ("height:70px", 70)] {
                let doc = parse(&format!("<div style='display:flex;flex-direction:{direction};width:300px;height:100px'><img width=60 height=40 style='{css}'></div>"));
                let page = layout(&doc, 400);
                let image = page
                    .items
                    .iter()
                    .find_map(|item| match item {
                        PaintItem::Image { width, height, .. } => Some((*width, *height)),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(image, (60, expected_height), "{direction} / {css}");
            }
        }
    }

    #[test]
    fn tall_normal_flow_is_not_limited_by_the_horizontal_width_bound() {
        // Keep this geometry fixture independent of the default normal font metrics.
        let doc = parse(&format!(
            "<pre style='margin:0;line-height:24px'>{}</pre><p style='margin:0'>After</p>",
            "Line\n".repeat(2_000)
        ));
        let page = layout(&doc, 400);
        let after = page.runs.iter().find(|run| run.text == "After").unwrap();
        assert!(after.y >= 48_000);
        assert!(page.height > after.y && page.height <= MAX_HEIGHT);
    }

    #[test]
    fn narrower_page_wraps_and_every_run_stays_in_column() {
        let doc = parse("<body><h1>A heading</h1><p>These words wrap onto several lines when the viewport becomes narrow.</p></body>");
        let wide = layout(&doc, 900);
        let narrow = layout(&doc, 300);
        assert!(narrow.height > wide.height);
        for run in &narrow.runs {
            assert!(run.x >= 8 && run.x + run.width() <= 292);
        }
    }

    #[test]
    fn hidden_content_does_not_paint_and_link_matches_its_text() {
        let doc = parse("<head><title>Secret title</title><style>.hidden{display:none}</style></head><p class=hidden>Hidden</p><p><a href='#end'>Click here</a></p><h2 id='end'>End</h2>");
        let page = layout(&doc, 640);
        assert!(!page
            .runs
            .iter()
            .any(|run| matches!(run.text.as_str(), "Secret" | "Hidden")));
        let run = page.runs.iter().find(|run| run.text == "Click").unwrap();
        assert_eq!(page.link_at(run.x + 1, run.y + 1), Some("#end"));
        assert!(page.anchors.iter().any(|(id, _)| id == "end"));
    }

    #[test]
    fn long_link_target_is_stored_once_for_many_words() {
        let target = "x".repeat(50_000);
        let doc = parse(&format!(
            "<a href='{}'>{}</a>",
            target,
            "word ".repeat(2000)
        ));
        let page = layout(&doc, 640);
        assert_eq!(page.targets.len(), 1);
        assert_eq!(page.runs.len(), 2000);
        assert!(page.runs.iter().all(|run| run.link == Some(0)));
    }

    #[test]
    fn centered_boxes_and_nested_backgrounds_paint_in_order() {
        let doc = parse("<div style='width:200px;margin:0 auto;padding:10px;background:red;border:2px solid black'><p style='margin:0;background:blue;color:white'>Hello <span style='background:yellow;color:black'>there</span></p></div>");
        let page = layout(&doc, 600);
        let first = page.runs.iter().find(|run| run.text == "Hello").unwrap();
        assert_eq!(first.x, 200);
        let red = page
            .items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    PaintItem::Rect {
                        color: 0xff0000,
                        ..
                    }
                )
            })
            .unwrap();
        let blue = page
            .items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    PaintItem::Rect {
                        color: 0x0000ff,
                        ..
                    }
                )
            })
            .unwrap();
        let yellow = page
            .items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    PaintItem::Rect {
                        color: 0xffff00,
                        ..
                    }
                )
            })
            .unwrap();
        let text = page
            .items
            .iter()
            .position(
                |item| matches!(item, PaintItem::Text(index) if page.runs[*index].text == "there"),
            )
            .unwrap();
        assert!(red < blue && blue < yellow && yellow < text);
    }

    #[test]
    fn image_links_follow_resized_images_and_text_align() {
        let doc = parse("<div style='text-align:center'><a href=target><img id=picture style='width:100px'></a></div>");
        let node = doc
            .nodes
            .iter()
            .position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "img"))
            .unwrap();
        let page = build(
            &doc,
            400,
            1.0,
            &HashMap::new(),
            &HashMap::from([(node, (200, 100))]),
        );
        assert!(page.items.iter().any(|item| matches!(
            item,
            PaintItem::Image {
                x: 150,
                width: 100,
                height: 50,
                ..
            }
        )));
        assert_eq!(page.link_at(151, 1), Some("target"));
    }

    #[test]
    fn preserved_whitespace_lists_and_extreme_values_are_bounded() {
        let doc = parse("<pre>A  B\nC\tD</pre><ol start=3><li>First</li><li>Second</li></ol><p style='font-size:999999px;width:999999px;padding:999999px'>End</p>");
        let page = build(&doc, 400, f32::NAN, &HashMap::new(), &HashMap::new());
        assert!(page.runs.iter().any(|run| run.text == "A  B"));
        assert!(page.runs.iter().any(|run| run.text == "3."));
        assert!(page.runs.iter().any(|run| run.text == "4."));
        assert!(page.runs.iter().all(|run| (1..=16).contains(&run.scale)));
        assert!(page.height <= MAX_HEIGHT);
    }

    #[test]
    fn text_stream_preserves_real_separators_across_wraps_and_font_changes() {
        let doc = parse("<div style='width:90px'>Supercalifragilistic <span style='font-size:32px'>mi</span><b>x</b>ed <em>style</em>.</div><p>next<br>line</p><pre>A  B\nC\tD</pre>");
        let page = layout(&doc, 300);
        let mut text = String::new();
        for run in &page.runs {
            text.push_str(run.separator_before);
            text.push_str(&run.text);
        }
        assert_eq!(
            text,
            "Supercalifragilistic mixed style.\nnext\nline\nA  B\nC\tD"
        );
        assert!(page
            .runs
            .windows(2)
            .any(|runs| runs[0].y != runs[1].y && runs[1].separator_before.is_empty()));
    }
}

#[cfg(test)]
#[path="layout_inline_flex_tests.rs"]
mod inline_flex_tests;

#[cfg(test)]
#[path="layout_flex_column_wrap_tests.rs"]
mod flex_column_wrap_tests;

#[cfg(test)]
#[path="layout_native_hover_tests.rs"]
mod native_hover_tests;

#[path="layout_visibility.rs"]
mod visibility;

#[cfg(test)]
#[path="layout_stacking_tests.rs"]
mod stacking_tests;

#[path="layout_stacking.rs"]
mod stacking;

#[cfg(test)]
#[path="layout_visual_id_exact_tests.rs"]
mod visual_id_exact_tests;

#[cfg(test)]
#[path="layout_image_ratio_tests.rs"]
mod image_ratio_tests;

#[cfg(test)]
#[path = "layout_image_constraint_tests.rs"]
mod image_constraint_tests;

#[cfg(test)]
#[path = "layout_table_anonymous_tests.rs"]
mod table_anonymous_tests;

#[cfg(test)]
#[path = "layout_table_anonymous_guard_tests.rs"]
mod table_anonymous_guard_tests;

#[cfg(test)]
#[path = "layout_order_tests.rs"]
mod order_tests;

#[cfg(test)]
#[path = "layout_button_background_tests.rs"]
mod button_background_tests;

#[cfg(test)]
#[path="layout_tab_size_tests.rs"]
mod tab_size_tests;

#[cfg(test)]
#[path="layout_break_spaces_tests.rs"]
mod break_spaces_tests;

#[cfg(test)]
#[path="layout_preserved_wrap_tests.rs"]
mod preserved_wrap_tests;

#[cfg(test)]
#[path="layout_hanging_space_tests.rs"]
mod hanging_space_tests;

#[cfg(test)]
#[path="layout_preserved_intrinsic_tests.rs"]
mod preserved_intrinsic_tests;

#[cfg(test)]
#[path = "layout_preserved_metric_tests.rs"]
mod preserved_metric_tests;

#[cfg(test)]
#[path = "layout_white_space_component_tests.rs"]
mod white_space_component_tests;

#[cfg(test)]
#[path = "layout_line_height_number_tests.rs"]
mod line_height_number_tests;

#[cfg(test)]
#[path = "layout_line_height_normal_tests.rs"]
mod line_height_normal_tests;

#[cfg(test)]
#[path = "layout_line_height_floor_tests.rs"]
mod line_height_floor_tests;
#[cfg(test)]
#[path = "layout_positive_leading_tests.rs"]
mod positive_leading_tests;

#[cfg(test)]
#[path = "layout_preserve_breaks_nowrap_tests.rs"]
mod preserve_breaks_nowrap_tests;

#[cfg(test)]
#[path = "layout_break_spaces_nowrap_tests.rs"]
mod break_spaces_nowrap_tests;

#[cfg(test)]
#[path = "layout_white_space_collapse_tests.rs"]
mod white_space_collapse_tests;

#[cfg(test)]
#[path = "layout_text_wrap_mode_tests.rs"]
mod text_wrap_mode_tests;

#[cfg(test)]
#[path="layout_collapsed_word_tests.rs"]
mod collapsed_word_tests;

#[cfg(test)]
#[path="layout_collapsed_space_metric_tests.rs"]
mod collapsed_space_metric_tests;

#[cfg(test)]
#[path="layout_preserved_gap_tests.rs"]
mod preserved_gap_tests;

#[cfg(test)]
#[path = "layout_negative_leading_tests.rs"]
mod negative_leading_tests;

#[cfg(test)]
mod hit_chunk_tests {
    use super::*;
    use crate::html::parse;

    #[test]
    fn long_page_pointer_hits_keep_paint_order_across_scroll() {
        let mut source = String::from("<body style='margin:0'>");
        for row in 0..1800 {
            source.push_str(&format!(
                "<a href='/row/{row}' style='display:block;height:20px'>row {row}</a>"
            ));
        }
        source.push_str("<a href='/fixed' style='position:fixed;top:0;left:0'>fixed</a>");
        let mut page = layout(&parse(&source), 320);
        assert!(page.hits.len() > 3000, "hits={}", page.hits.len());
        for scroll in [0, 4000, 12000, 0] {
            page.set_scroll(scroll);
            for y in [5, 25, 4005, 12005, page.height - 5] {
                for x in [1, 30, 319, 500] {
                    let expected = page.hits.iter().rev().find(|hit|
                        x >= hit.x && x < hit.x.saturating_add(hit.width)
                        && y >= hit.y && y < hit.y.saturating_add(hit.height));
                    let link = expected.and_then(|hit| hit.link)
                        .and_then(|index| page.targets.get(index)).map(String::as_str);
                    assert_eq!(page.link_at(x, y), link, "link at {x},{y}, scroll={scroll}");
                    assert_eq!(page.control_at(x, y), expected.and_then(|hit| hit.control));
                    assert_eq!(page.element_node_at(x, y),
                        expected.and_then(|hit| (hit.node != 0).then_some(hit.node)));
                }
            }
        }
        let y = 8_005;
        let started = std::time::Instant::now();
        let mut observed = 0usize;
        for _ in 0..5000 {
            observed += std::hint::black_box(page.link_at(5, y)).is_some() as usize;
            observed += std::hint::black_box(page.element_node_at(5, y)).is_some() as usize;
        }
        println!("hit_fixture hits={} observed={} elapsed_ns={}", page.hits.len(),
            observed, started.elapsed().as_nanos());
    }
}

#[cfg(test)]
#[path = "layout_image_control_constraint_tests.rs"]
mod image_control_constraint_tests;

#[cfg(test)]
#[path = "layout_replaced_percentage_height_tests.rs"]
mod replaced_percentage_height_tests;

#[cfg(test)]
#[path = "layout_root_percentage_height_tests.rs"]
mod root_percentage_height_tests;

#[cfg(test)]
#[path = "layout_canvas_percentage_height_tests.rs"]
mod canvas_percentage_height_tests;

#[cfg(test)]
#[path = "layout_canvas_ratio_constraint_tests.rs"]
mod canvas_ratio_constraint_tests;

#[cfg(test)]
#[path = "layout_canvas_positioned_height_tests.rs"]
mod canvas_positioned_height_tests;

#[cfg(test)]
#[path = "layout_positioned_image_constraint_tests.rs"]
mod positioned_image_constraint_tests;

#[cfg(test)]
#[path = "layout_positioned_image_hint_tests.rs"]
mod positioned_image_hint_tests;

#[cfg(test)]
#[path = "layout_empty_image_box_tests.rs"]
mod empty_image_box_tests;

#[cfg(test)]
#[path = "layout_positioned_measure_tests.rs"]
mod positioned_measure_tests;

#[cfg(test)]
#[path = "layout_inline_measure_tests.rs"]
mod inline_measure_tests;

#[cfg(test)]
#[path = "layout_table_measure_tests.rs"]
mod table_measure_tests;

#[cfg(test)]
#[path = "layout_table_background_tests.rs"]
mod table_background_tests;

#[cfg(test)]
#[path = "layout_table_order_tests.rs"]
mod table_order_tests;

#[cfg(test)]
#[path = "layout_table_caption_tests.rs"]
mod table_caption_tests;

// Grid scrolling preserves the separate caption box and its link geometry.
#[cfg(test)]
#[test]
fn caption_stays_outside_the_grid_when_its_rows_scroll() {
    let d=crate::html::parse("<style>html,body{margin:0}table{width:240px;height:40px;border-spacing:0;overflow:auto}caption{height:20px}td{height:40px;padding:0;border:0}</style><table id=t><caption><a href='#caption'>Caption</a></caption><tr><td>RowOne</td></tr><tr><td>RowTwo</td></tr><tr><td>RowThree</td></tr><tr><td>RowFour</td></tr></table>");
    let t=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("t")).unwrap();
    let mut p=build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());
    let caption=p.runs.iter().find(|r|r.text=="Caption").unwrap();
    let (x,y)=(caption.x+1,caption.y+1);let row=p.runs.iter().find(|r|r.text=="RowOne").unwrap().y;
    assert!(p.set_nested_scroll(&d,t,40).unwrap());
    assert_eq!(p.runs.iter().find(|r|r.text=="Caption").unwrap().y+1,y);
    assert_eq!(p.runs.iter().find(|r|r.text=="RowOne").unwrap().y,row-40);
    assert_eq!(p.link_at(x,y),Some("#caption"));
}

#[cfg(test)]
#[path = "layout_table_caption_side_tests.rs"]
mod table_caption_side_tests;

// Caption placement must preserve independent grid scrolling and wrapper flow.
#[cfg(test)]
#[test]
fn caption_bottom_keeps_grid_scroll_extent_and_parent_flow() {
    let d=crate::html::parse("<style>html,body{margin:0}table{width:240px;height:40px;border-spacing:0;overflow:auto;caption-side:bottom}caption{height:20px}td{height:40px;padding:0;border:0}#after{height:20px}</style><table id=t><caption id=k><a href='#caption'>Caption</a></caption><tr><td>RowOne</td></tr><tr><td>RowTwo</td></tr><tr><td>RowThree</td></tr><tr><td>RowFour</td></tr></table><div id=after>After</div>");
    let id=|name| (0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();
    let (t,k,after)=(id("t"),id("k"),id("after"));
    let mut p=build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());
    let caption=p.border_rects[k].unwrap();let grid=p.border_rects[t].unwrap();
    assert_eq!((grid.y,grid.height,caption.y,caption.height),(0,40,40,20));
    assert_eq!(p.border_rects[after].unwrap().y,60);
    assert_eq!(p.scroll_heights[t],Some(160));
    let r=p.runs.iter().find(|r|r.text=="Caption").unwrap();let (x,y)=(r.x+1,r.y+1);
    let row=p.runs.iter().find(|r|r.text=="RowOne").unwrap().y;
    assert!(p.set_nested_scroll(&d,t,40).unwrap());
    assert_eq!(p.border_rects[k].unwrap().y,caption.y);
    assert_eq!(p.runs.iter().find(|r|r.text=="RowOne").unwrap().y,row-40);
    assert_eq!(p.link_at(x,y),Some("#caption"));
}

#[cfg(test)]
#[path = "layout_table_caption_width_tests.rs"]
mod table_caption_width_tests;

// Invisible normal-flow boxes keep their width; positioned captions do not.
#[cfg(test)]
#[test]
fn caption_minimum_visibility_and_out_of_flow_ownership() {
    const WORD:&str="CaptionCaptionCaptionCaption";
    let page=|extra:&str|{
        let d=crate::html::parse(&format!("<style>html,body{{margin:0}}table{{width:40px;padding:0;border:0;border-spacing:0}}caption{{padding:0;margin:0;border:0}}td{{width:10px;padding:0;border:0}}</style><table id=t><caption>Short</caption><caption style='{extra}'>{WORD}</caption><tr><td>Data</td></tr></table>"));
        let t=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("t")).unwrap();
        let p=build_viewport(&d,640,480,1.0,&HashMap::new(),&HashMap::new());(d,p,t)
    };
    for extra in ["position:absolute","position:fixed","display:none"] {
        let(_,p,t)=page(extra);let short=p.runs.iter().find(|r|r.text=="Short").unwrap();
        assert_eq!(p.border_rects[t].unwrap().width,short.width(),"{extra}");
    }
    let(_,visible,t)=page("");let width=visible.border_rects[t].unwrap().width;
    assert_eq!(width,visible.runs.iter().find(|r|r.text==WORD).unwrap().width());
    let(_,hidden,t)=page("visibility:hidden");assert_eq!(hidden.border_rects[t].unwrap().width,width);
    assert!(!hidden.runs.iter().any(|r|r.text==WORD));
}

#[cfg(test)]
#[path = "layout_table_excess_tests.rs"]
mod table_excess_tests;

#[cfg(test)]
#[test]
fn table_excess_column_provenance_survives_rows_and_zoom() {
    let d=crate::html::parse("<style>html,body{margin:0}table{width:400px;border-spacing:0;padding:0;border:0}td{padding:0;border:0;font-size:16px;line-height:20px}</style><table id=t><tr><td id=a>Label</td><td id=b>Data</td></tr><tr><td id=c style='width:100px'>Other</td><td id=e>Value</td></tr></table>");
    let node=|id:&str|(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();
    for zoom in [0.5,1.0,1.5,2.0] {
        let p=build_viewport(&d,1000,600,zoom,&HashMap::new(),&HashMap::new());
        let rect=|id:&str|p.border_rects[node(id)].unwrap();
        assert_eq!(rect("a").width,(100.0*zoom)as i32);
        assert_eq!(rect("c").width,rect("a").width);
        assert_eq!(rect("b").width,rect("e").width);
        assert_eq!(rect("a").width+rect("b").width,rect("t").width);
        assert_eq!(rect("b").x,rect("a").x+rect("a").width);
    }
}

#[cfg(test)]
#[path = "layout_table_cell_width_tests.rs"]
mod table_cell_width_tests;

#[cfg(test)]
#[path = "layout_table_cell_minimum_tests.rs"]
mod table_cell_minimum_tests;

#[cfg(test)]
#[path = "layout_table_guess_tests.rs"]
mod table_guess_tests;

#[cfg(test)]
#[path = "layout_list_marker_tests.rs"]
mod list_marker_tests;

#[cfg(test)]
#[path = "layout_list_item_display_tests.rs"]
mod list_item_display_tests;

#[cfg(test)]
#[path = "layout_numbered_marker_tests.rs"]
mod numbered_marker_tests;

#[path = "layout_counter_style.rs"]
mod counter_style;

#[cfg(test)]
#[path="layout_text_indent_tests.rs"]
mod text_indent_tests;

#[cfg(test)]
#[path="layout_anonymous_text_indent_tests.rs"]
mod anonymous_text_indent_tests;

#[cfg(test)]
#[path="layout_word_spacing_tests.rs"]
mod word_spacing_tests;

#[cfg(test)]
#[path="layout_preserved_word_spacing_tests.rs"]
mod preserved_word_spacing_tests;

#[cfg(test)]
#[path="layout_mixed_word_spacing_tests.rs"]
mod mixed_word_spacing_tests;

#[cfg(test)]
#[path="layout_word_separator_spacing_tests.rs"]
mod word_separator_spacing_tests;

#[cfg(test)]
#[path="layout_letter_spacing_tests.rs"]
mod letter_spacing_tests;

#[cfg(test)]
#[path="layout_overflow_wrap_tests.rs"]
mod overflow_wrap_tests;


#[cfg(test)]
#[path="layout_overflow_wrap_boundary_tests.rs"]
mod overflow_wrap_boundary_tests;

#[cfg(test)]
#[path="layout_normal_wrap_boundary_tests.rs"]
mod normal_wrap_boundary_tests;

#[cfg(test)]
#[path="layout_preserved_boundary_tests.rs"]
mod preserved_boundary_tests;

#[cfg(test)]
#[path="layout_identifier_wrap_tests.rs"]
mod identifier_wrap_tests;

#[cfg(test)]
#[path="layout_ascii_word_break_tests.rs"]
mod ascii_word_break_tests;

#[cfg(test)]
#[path="layout_latin1_word_break_tests.rs"]
mod latin1_word_break_tests;

#[cfg(test)]
#[path="layout_nbsp_word_break_tests.rs"]
mod nbsp_word_break_tests;

#[cfg(test)]
#[path="layout_preserved_latin1_word_break_tests.rs"]
mod preserved_latin1_word_break_tests;

#[cfg(test)]
#[path="layout_quote_word_break_tests.rs"]
mod quote_word_break_tests;

#[cfg(test)]
#[path="layout_latin1_symbol_word_break_tests.rs"]
mod latin1_symbol_word_break_tests;

#[cfg(test)]
#[path="layout_latin1_ambiguous_word_break_tests.rs"]
mod latin1_ambiguous_word_break_tests;

#[cfg(test)]
#[path="layout_curly_quote_word_break_tests.rs"]
mod curly_quote_word_break_tests;
