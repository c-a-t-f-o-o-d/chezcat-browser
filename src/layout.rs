//! Bounded block/inline layout and a small, original flex formatting context.
//! Flex text is laid out once at its assigned width. Later height changes resize
//! stored boxes and translate their geometry, including nested flex children.
//! Wrapping columns only learn their line widths after measuring item heights,
//! so their items may be laid out a second time within a shared work budget.
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::css::{
    self, Align, Display, FlexAlign, FlexDirection, FlexPack, Length, LineHeight,
    Position, Style, TabSize, WhiteSpace,
};
use crate::fonts::Book;
use crate::forms::{self, Kind};
use crate::html::{Document, NodeKind};
use crate::paint::{ClipRect, GLYPH_ADVANCE, GLYPH_HEIGHT};
use crate::text::{FontSpec, Shape};
use crate::text_letter_spacing::Edge;

/// A run is a piece of text in one line. The highest page has room for this
/// many lines of 16 pixels.
const MAX_RUNS: usize = MAX_HEIGHT as usize / 16;
/// A box paints up to seven items: its color, its picture, four borders and
/// the place that takes the pointer. The eighth is for the text of a node.
const MAX_ITEMS: usize = 8 * crate::html::MAX_LOADED_DOCUMENT_NODES;
/// Up to here a number of 32 bits with a fraction still has every whole pixel.
const MAX_HEIGHT: i32 = 1 << f32::MANTISSA_DIGITS;
/// The same limit that a pen of `text.rs` has in one piece of text.
const MAX_TEXT_WIDTH: i32 = 1_000_000;
/// How often layout comes to one node of a document at most. A box with a place
/// of its own is found and placed, and a table row is counted beside its cells.
const VISITS_PER_NODE: usize = 2;
/// No document that the parser admits can use this up.
const MAX_VISITS: usize = VISITS_PER_NODE * crate::html::MAX_LOADED_DOCUMENT_NODES;
const MAX_WIDTH: i32 = 32_768;
/// Items of one flexible box or grid, rows, columns and cells of one table, and
/// the positioned boxes of a page. Each of them has a node of its own, so that
/// no document that the parser admits can use this up.
const MAX_ENTRIES: usize = crate::html::MAX_LOADED_DOCUMENT_NODES;
const MAX_FLEX_WORK: usize = 4_000_000;
/// Work that repeated flex layout may add to a page in total: one unit for each
/// node, and one for each block of text or attribute bytes, read again. A page
/// has this much and one unit for each of its nodes, so that wrapped columns of
/// any page can settle their widths once.
const MAX_FLEX_RELAYOUT: usize = 40_000;
const RELAYOUT_BYTES_PER_UNIT: usize = 32;
#[path = "layout_button_icon.rs"]
mod button_icon;
#[path = "layout_block.rs"]
mod block;
#[path = "layout_float.rs"]
mod float;
#[path = "layout_initial_letter.rs"]
mod initial_letter;
#[path = "layout_float_paint.rs"]
mod float_paint;
#[path = "layout_margins.rs"]
mod margins;
#[path = "layout_marker.rs"]
mod marker;
#[cfg(test)]
#[path = "layout_margin_tests.rs"]
mod margin_tests;
#[path = "layout_justify.rs"]
mod justify;
#[path = "layout_ruby.rs"]
mod ruby;
#[path = "layout_text_emphasis.rs"]
mod text_emphasis;
#[path = "layout_text_shadow.rs"]
mod text_shadow;
#[path = "layout_text_decoration.rs"]
mod text_decoration;
pub(crate) use justify::{half_rooms, joint, Group};
#[cfg(test)]
#[path = "layout_justify_tests.rs"]
mod justify_tests;
#[path = "layout_box_tree.rs"]
mod box_tree;
use box_tree::{BoxKind, BoxRecord, BoxTree};
#[path = "layout_table.rs"]
mod table;
#[path = "layout_flex.rs"]
mod flex;
#[path = "layout_focus.rs"]
mod focus;
#[path = "layout_turn.rs"]
mod turn;
#[path = "layout_line_ends.rs"]
pub(crate) mod line_ends;
#[path = "layout_control_turn.rs"]
mod control_turn;
#[path = "layout_combine.rs"]
mod combine;
#[path = "layout_transform.rs"]
mod transform;
#[path = "layout_box_drawing.rs"]
mod box_drawing;
#[cfg(test)]
#[path = "layout_box_drawing_tests.rs"]
mod box_drawing_tests;
use box_drawing::Drawing;
#[path = "layout_leaves.rs"]
mod leaves;
#[cfg(test)]
#[path = "layout_leaves_tests.rs"]
mod leaves_tests;
use leaves::{ImageLeaf, LeafCounts, Leaves};
#[path = "layout_words.rs"]
mod words;
#[path = "layout_inline.rs"]
mod inline;
#[path = "layout_breaks.rs"]
mod line_breaks;
#[path = "layout_hanging.rs"]
mod hanging;
pub(crate) use hanging::{closing_sign, opening_sign, stop_sign};
pub(crate) use line_breaks::RowRules;
#[path = "layout_bidi.rs"]
mod bidi_order;
#[path = "layout_inline_edges.rs"]
mod inline_edges;
use bidi_order::{Levels, Order, Places};
#[path = "layout_replaced.rs"]
mod replaced;
#[path = "layout_size_hints.rs"]
mod size_hints;
#[path = "layout_intrinsic.rs"]
mod intrinsic;
#[path = "layout_line_boxes.rs"]
mod line_boxes;
#[path = "layout_white_space.rs"]
mod white_space;
#[cfg(test)]
#[path = "layout_white_space_tests.rs"]
mod white_space_tests;
#[path = "layout_fragments.rs"]
mod fragments;
use fragments::Decoration;
#[cfg(test)]
#[path = "layout_box_tree_tests.rs"]
mod box_tree_tests;
#[path = "layout_limits.rs"]
mod limits;
#[path = "layout_depth.rs"]
mod depth;
pub(crate) use limits::{LayoutLimit, ReachedLimit};
#[cfg(test)]
#[path = "layout_dump.rs"]
mod dump;
#[cfg(test)]
#[path = "layout_dump_tests.rs"]
mod dump_tests;
#[cfg(test)]
#[path = "layout_limit_tests.rs"]
mod limit_tests;
#[cfg(all(test, chezcat_probes))]
#[path = "layout_baseline_probes.rs"]
mod baseline_probes;
#[path="layout_scroll.rs"]
mod scrolling;
#[path="layout_page_overflow.rs"]
mod page_overflow;
#[path = "layout_offset_parent.rs"]
mod offset_parent;
pub(crate) use offset_parent::{offset_parent_storage, offset_parent_work, OffsetParent};
#[path = "layout_translate.rs"]
mod translate;
#[path = "layout_geometry.rs"]
mod geometry;
#[cfg(test)]
#[path = "layout_geometry_tests.rs"]
mod geometry_tests;
pub use geometry::{BorderRect, ClientBox, NodeGeometry};
pub(crate) use geometry::VisualBorderRect;
#[path = "layout_pseudo_tree.rs"]
mod pseudo_tree;
#[path = "layout_first_line.rs"]
mod first_line;
#[path = "layout_opacity.rs"]
mod opacity;
#[path = "layout_grid.rs"]
mod grid;
#[path = "layout_grid_tracks.rs"]
mod grid_tracks;
#[cfg(test)]
#[path = "layout_grid_track_tests.rs"]
mod grid_track_tests;
#[path = "layout_foreign.rs"]
mod foreign;
#[path = "layout_formula.rs"]
mod formula;
pub(crate) use foreign::{file_contents, ForeignContent};
#[path = "layout_order.rs"]
mod item_order;
#[path = "layout_contents.rs"]
mod contents;
#[path = "layout_sizing_keywords.rs"]
mod sizing_keywords;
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
    first_letter: Option<Edge>,
    last_letter: Option<Edge>,
    leading_space_letter: Option<Edge>,
    trailing_space_letter: Option<Edge>,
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
    /// The room for a hyphen that shows if a line ends right behind it.
    hyphen: i32,
}

#[derive(Clone, Copy)]
struct Mark {
    leaves: LeafCounts,
    /// Place in the final display list.
    items: usize,
    atoms: usize,
    boxes: usize,
    pending: usize,
    decorations: usize,
}

/// Everything a discarded layout pass must restore besides per-node records.
struct Checkpoint {
    mark: Mark,
    links: usize,
    relatives: usize,
    inline_texts: usize,
    inner_edges: usize,
    line_number: usize,
    line_completions: usize,
    visits: usize,
    separator: &'static str,
    inline_unforced: Option<(usize, bool)>,
}

#[derive(Clone, Copy)]
struct Span {
    start: Mark,
    end: Mark,
}

struct FlexItem {
    nodes: Vec<usize>,
    style: std::sync::Arc<Style>,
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
    style: std::sync::Arc<Style>,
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
            [&style.height, &style.min_height, &style.flex_basis].into_iter().chain(&style.max_height)
                .any(Length::has_percentage)
        })
    }
}

enum FormattingContext {
    Flex(FlexGroup),
    Grid(GridGroup),
    /// The row groups of a table, which span rows and the gaps between them.
    Table(Vec<(usize, ClientBox)>),
}

struct TableRow {
    node: Option<usize>,
    parent: usize,
    cells: Vec<usize>,
}

struct Pending {
    node: usize,
    link: Option<usize>,
    label: Option<usize>,
    depth: usize,
    x: i32,
    y: i32,
    /// Whether `x` is the right side of the place and `y` the lower one.
    from_end: [bool; 2],
    fixed: bool,
}

#[derive(Clone, Copy)]
struct ContainingBlock {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    definite_height: bool,
    /// It begins at its right side.
    rtl: bool,
    /// It begins at its lower side.
    up: bool,
    /// Its lines run down or up.
    vertical: bool,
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
    /// The lines under, over and through it, the outermost first.
    pub(crate) lines: Option<Box<[crate::text::decoration::TextLine]>>,
    /// The marks at its characters.
    pub(crate) marks: Option<Box<crate::text::emphasis::Marks>>,
    pub(crate) shadows: Option<crate::text::shadow::Casts>,
    /// Text-stream separation; wrapping and font changes do not create spaces.
    pub separator_before: &'static str,
    #[cfg_attr(not(test), allow(dead_code))]
    pub link: Option<usize>,
    pixel_width: i32,
    pub shaped: Option<Shape>,
    /// How often the text is turned to the right, by a quarter each time.
    pub(crate) quarters: u8,
}

impl TextRun {
    /// The width and the height of the text in the page.
    pub fn width(&self) -> i32 { if self.lies() { self.thickness() } else { self.pixel_width } }
    pub fn height(&self) -> i32 { if self.lies() { self.pixel_width } else { self.thickness() } }
    /// Whether the text runs up or down.
    pub(crate) fn lies(&self) -> bool { self.quarters % 2 == 1 }
    /// How long the text is.
    pub(crate) fn length(&self) -> i32 { self.pixel_width }

    pub fn ascent(&self) -> i32 {
        self.shaped
            .as_ref()
            .map_or(GLYPH_HEIGHT * self.scale, |shape| shape.ascent)
    }
    /// The room of the text from its upper to its lower side.
    pub(crate) fn thickness(&self) -> i32 {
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
    /// The middle of some characters from the left side of the text.
    pub(crate) fn middle(&self, start: usize, end: usize) -> i32 {
        self.shaped.as_ref().map_or_else(|| (self.character_x(start) + self.character_x(end)) / 2, |shape| shape.middle(start, end))
    }
    /// The room that the text before a character takes, in any direction.
    pub(crate) fn advance_to(&self, index: usize) -> i32 {
        match &self.shaped { Some(shape) if self.text != "\t" => shape.along(index), _ => self.character_x(index) }
    }
    /// Where the text is, from this upper side, and how it is turned there.
    pub(crate) fn quarters_at(&self, y: i32) -> crate::paint::Quarters {
        crate::paint::Quarters::new(ClipRect::new(self.x, y, self.width(), self.height()), self.quarters)
    }
    /// The place of a part of the text in the page.
    pub(crate) fn area(&self, start: usize, end: usize) -> ClipRect {
        let (left, width) = self.part(start, end);
        self.quarters_at(self.y).out(ClipRect::new(left, self.y, width, self.thickness()))
    }
    /// The left side and the width of a part of the text, before it is turned.
    pub(crate) fn part(&self, start: usize, end: usize) -> (i32, i32) {
        let (start, end) = (self.character_x(start), self.character_x(end));
        (self.x.saturating_add(start.min(end)), (end - start).abs())
    }
    pub fn character_at(&self, x: i32) -> usize {
        if self.text == "\t" { return usize::from(x.saturating_mul(2) >= self.pixel_width); }
        self.shaped.as_ref().map_or_else(
            || {
                let characters: Vec<char> = self.text.chars().collect();
                crate::text_graphemes::nearest(&characters, GLYPH_ADVANCE * self.scale, x)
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
    /// Where the content of an inline SVG or a formula starts.
    drawing: Option<(i32, i32)>,
    /// False if only the content of the drawing can be hit.
    own: bool,
}

impl HitRegion {
    fn shift(&mut self, dx: i32, dy: i32) {
        self.x = self.x.saturating_add(dx);
        self.y = self.y.saturating_add(dy);
        if let Some((x, y)) = &mut self.drawing {
            (*x, *y) = (x.saturating_add(dx), y.saturating_add(dy));
        }
    }
}

/// The answer for one point. The element and its link can be inside a drawing.
struct PointHit<'a> {
    region: &'a HitRegion,
    node: usize,
    link: Option<(usize, &'a str)>,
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
    /// Whether the text begins on the right side. Without a value, the first
    /// letter of each paragraph decides.
    pub(crate) rtl: Option<bool>,
    /// Where the rows of a text area end.
    pub(crate) rows: RowRules,
    pub color: u32,
    pub background: Option<u32>,
    /// One CSS image layer on native button/submit/reset controls. It paints
    /// inside the control item, between its native face and foreground.
    pub background_image: Option<ControlBackground>,
    /// Authored native button-family padding, in zoomed top/right/bottom/left pixels.
    /// Other native control consumers retain their existing geometry paths.
    pub padding: [i32; 4],
    pub image: Option<ImageControl>,
    /// How often its text is turned to the right, by a quarter each time.
    pub(crate) quarters: u8,
    /// The first line of its text is the lowest one before it is turned.
    pub(crate) mirrored: bool,
}

#[derive(Default)]
struct FixedGeometry {
    runs: Vec<usize>,
    items: Vec<usize>,
    controls: Vec<usize>,
    anchors: Vec<usize>,
    hits: Vec<usize>,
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

/// A value that is noted on a finished layout, which threads can share.
pub(crate) struct Noted<T>(std::sync::Mutex<T>);

impl<T: Copy> Noted<T> {
    fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
    pub(crate) fn get(&self) -> T { *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) }
    pub(crate) fn set(&self, value: T) { *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = value; }
}

/// Painting and hit testing use the same geometry for this document and viewport.
pub struct ViewportLayout {
    /// Layout pixels for one CSS pixel.
    pub(crate) zoom: f32,
    pub(crate) unpainted_backgrounds:Vec<(usize,css::BackgroundImage)>,
    /// Characters that stand at the end of another text, because all of them
    /// share one room: that text, their own one, and how many there are.
    pub(crate) lent: Vec<(usize, usize, usize)>,
    pub(crate) has_hover_styles:bool,
    /// The print of the control states that the styles have asked for.
    pub(crate) control_states: Option<u64>,
    /// The element under the pointer when this layout was made.
    pub(crate) hover_node: Option<usize>,
    pub(crate) root_hit_node:Option<usize>,
    pub(crate) computed_properties: css::ComputedProperties,
    pub runs: Vec<TextRun>,
    pub items: Vec<PaintItem>,
    pub(crate) opacity_groups: Vec<crate::paint::OpacityGroup>,
    pub(crate) opacity_unavailable: bool,
    pub(crate) opacity_unsupported: bool,
    pub(crate) opacity_draw_refused: Noted<bool>,
    pub(crate) opacity_root_background_unsupported: bool,
    pub anchors: Vec<(String, i32)>,
    anchor_nodes: Vec<usize>,
    pub controls: Vec<ControlBox>,
    pub(crate) button_icons: HashMap<usize, button_icon::ButtonIcon>,
    /// Laid out formulas by their math element.
    pub(crate) formulas: HashMap<usize, std::sync::Arc<crate::mathml::Picture>>,
    pub(crate) rendered_summaries: Vec<usize>,
    /// Texts for the pointer on parts of formulas.
    pub(crate) hints: std::sync::Arc<crate::mathml::action::Hints>,
    /// Visible elements with a tab index, form controls included.
    pub(crate) focus_areas: Vec<usize>,
    targets: Vec<String>,
    target_nodes: Vec<usize>,
    hits: Vec<HitRegion>,
    raw_hits: Vec<HitRegion>,
    /// The elements of the generated boxes and of what is in them, with the
    /// numbers of their pictures. These nodes have the numbers behind all nodes
    /// of the document, which texts and paint name too.
    made: Vec<(usize, usize)>,
    /// The elements that are pictures of a style sheet, with their numbers.
    replaced: Vec<(usize, usize)>,
    /// Pointer targets inside each painted inline SVG.
    pub(crate) drawings: HashMap<usize, std::sync::Arc<crate::image::Drawing>>,
    /// The HTML inside each inline SVG.
    pub(crate) foreign: HashMap<usize, Vec<ForeignContent>>,
    hit_clips: Vec<Option<ClipRect>>,
    hit_chunks: Vec<HitChunk>,
    paint_chunks: Vec<PaintChunk>,
    pub height: i32,
    /// Size and place of every element, shared with the scripts that ask for them.
    geometry: std::sync::Arc<NodeGeometry>,
    /// Set when a limit kept part of the page out of this layout.
    pub(crate) reached_limit: Noted<Option<ReachedLimit>>,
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
    line_ends: line_ends::Lines,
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
                        let [above, below] = run.reach();
                        (run.y.saturating_sub(above), run.height().saturating_add(above).saturating_add(below))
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

    #[cfg(test)]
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
    pub(crate) fn background_sources(&self) -> Box<dyn Iterator<Item = (usize, &css::BackgroundImage)> + '_> {
        Box::new(self.items.iter().filter_map(|item| match item {
            PaintItem::Background { node, image, .. } => Some((*node, image)),
            PaintItem::Control(index) => {
                let control = &self.controls[*index];
                control.background_image.as_ref().map(|background| (control.node, &background.image))
            }
            _ => None,
        }).chain(self.unpainted_backgrounds.iter().map(|(node, image)| (*node, image)))
            .chain(self.foreign.values().flatten().flat_map(|content| content.page.background_sources())))
    }
    /// Walk paint-order chunks backward. A chunk with fixed content is always
    /// scanned because scrolling translates those hits after these bounds form.
    fn hit_at(&self, x: i32, y: i32) -> Option<PointHit<'_>> {
        for (hits, bounds) in self.hits.chunks(HIT_CHUNK_SIZE)
            .zip(&self.hit_chunks).rev()
        {
            if !bounds.can_contain(x, y) {
                continue;
            }
            for hit in hits.iter().rev().filter(|hit|
                x >= hit.x && x < hit.x.saturating_add(hit.width)
                && y >= hit.y && y < hit.y.saturating_add(hit.height))
            {
                let foreign = |node: usize| hit.drawing.and_then(|(left, top)|
                    self.foreign_hit(hit.node, node, x.saturating_sub(left), y.saturating_sub(top)));
                let inside = hit.drawing.zip(self.drawings.get(&hit.node))
                    .and_then(|((left, top), drawing)| drawing.hit(x.saturating_sub(left), y.saturating_sub(top), &|node| foreign(node).is_some()));
                let link = || hit.link.and_then(|index|
                    Some((*self.target_nodes.get(index)?, self.targets.get(index)?.as_str())));
                if let Some((node, inner)) = inside {
                    if let Some(content) = foreign(node) {
                        return Some(PointHit { link: content.link.or(inner).or_else(link), ..content });
                    }
                    return Some(PointHit { region: hit, node, link: inner.or_else(link) });
                }
                let part = hit.drawing.zip(self.formulas.get(&hit.node))
                    .and_then(|((left, top), formula)| formula.hit(x.saturating_sub(left), y.saturating_sub(top)));
                if let Some(node) = part { return Some(PointHit { region: hit, node, link: link() }); }
                if hit.own {
                    return Some(PointHit { region: hit, node: hit.node, link: link() });
                }
            }
        }
        None
    }

    pub(crate) fn element_node_at(&self,x:i32,y:i32)->Option<usize>{
        self.hit_at(x,y).and_then(|h|(h.node!=0).then_some(h.node))
    }
    pub fn link_node_at(&self, x: i32, y: i32) -> Option<usize> {
        self.hit_at(x, y).and_then(|hit| hit.link).map(|(node, _)| node)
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
            self.hits[index].shift(0, delta);
        }
    }

    /// Move the retained root scene while keeping fixed descendants stationary.
    /// The measured document width and raw layout boxes retain document coordinates.
    pub(crate) fn root_scroll_x(&self) -> i32 { self.root_scroll_x }

    pub(crate) fn set_root_scroll_x(&mut self, offset: i32, viewport_width: i32) {
        let (least, most) = self.viewport_scroll_range(viewport_width);
        let next = offset.clamp(least, most);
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
        std::sync::Arc::make_mut(&mut self.geometry).shift_visual_rects([f64::from(delta), 0.0], |_| true);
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
            for hit in &mut self.hits { if let Some(&home) = hit.node.checked_sub(self.geometry.border_rects.len()).and_then(|made| self.made.get(made)) { hit.node = home.0; } }
        }
        for (index, source) in self.raw_hits.iter_mut().enumerate() {
            if !self.fixed_hits[index] { source.shift(delta, 0); }
            let hit = &mut self.hits[index];
            hit.x = source.x; hit.y = source.y; hit.drawing = source.drawing;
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
        // The content of a drawing has no boxes, so start at the drawing.
        let Some(mut node) = self.hit_at(x, y).map(|hit| hit.region.node).filter(|&node| node != 0) else { return Vec::new(); };
        let mut panels = Vec::new();
        for _ in 0..doc.nodes.len() {
            if node >= doc.nodes.len() { break; }
            if doc.nodes[node].namespace == crate::html::Namespace::Html
                && Some(node) != self.root_hit_node
                && crate::forms::kind(doc, node).is_none()
                && !matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. }
                    if matches!(tag.as_str(), "img" | "video" | "audio" | "canvas"
                        | "iframe" | "object" | "embed" | "option" | "optgroup"))
                && !self.visual_unavailable.get(node).copied().unwrap_or(false)
                && self.used_overflow(&self.computed_properties, node).ok().flatten()
                    .is_some_and(|overflow| matches!(if horizontal { overflow.x } else { overflow.y }, css::OverflowValue::Auto | css::OverflowValue::Scroll))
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
        for _ in 0..doc.nodes.len() {
            let Some(panel) = ancestor else { break; };
            if panel >= doc.nodes.len() { break; }
            ancestor = self.scroll_parents.get(panel).copied().flatten();
            if Some(panel) == self.root_hit_node { break; }
            let Some(overflow) = self.used_overflow(&self.computed_properties, panel).ok().flatten()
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
        let overflow = self.used_overflow(&self.computed_properties, node).ok().flatten()?;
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
        let Some(overflow) = self.used_overflow(&self.computed_properties, node)
            .map_err(|_| "Nested scroll requires complete overflow style.")? else {
            return Ok(false);
        };
        if !(if horizontal { overflow.x } else { overflow.y }).scrollable() { return Ok(false); }
        let (least, most) = self.scroll_range(node, horizontal)
            .ok_or("Nested scroll requires a measured scrolling area.")?;
        let offset = offset.clamp(least, most);
        let previous = (if horizontal { &self.nested_scrolls_x } else { &self.nested_scrolls })
            .get(&node).copied().unwrap_or(0);
        let delta = previous.saturating_sub(offset);
        if delta == 0 { return Ok(false); }
        let count = doc.nodes.len().max(self.scroll_parents.len());
        let mut descendants = vec![false; count];
        let mut stack = doc.nodes[node].children.clone();
        while let Some(child) = stack.pop() {
            if child >= descendants.len() || descendants[child] { continue; }
            if let Some(parent) = self.scroll_parents.get(child).copied().flatten() {
                if parent != node && !descendants[parent] { continue; }
            }
            descendants[child] = true;
            stack.extend_from_slice(&doc.nodes[child].children);
        }
        // Pictures of generated boxes have numbers of their own.
        let mut pictures = HashMap::new();
        for (at, &(_, number)) in self.made.iter().enumerate() { pictures.insert(number, doc.nodes.len() + at); }
        pictures.extend(self.replaced.iter().map(|&(element, number)| (number, element)));
        let owner_of = |node: usize| pictures.get(&node).copied().unwrap_or(node);
        // A generated box is inside of its element, whatever number it has.
        for made in doc.nodes.len()..count {
            descendants[made] = self.scroll_parents[made].is_some_and(|parent| parent == node || descendants[parent]);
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
            if !descendants.get(owner_of(owner)).copied().unwrap_or(false) { continue; }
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
        let shift = if horizontal { [f64::from(delta), 0.0] } else { [0.0, f64::from(delta)] };
        std::sync::Arc::make_mut(&mut self.geometry).shift_visual_rects(shift, |index| descendants[index]);
        // Most panels have no moving descendant clip. Keep that common path
        // linear and refresh clips only when a nested clipping box moved.
        let moving_clip = descendants.iter().enumerate().any(|(index, &child)|
            child && self.client_boxes.get(index).copied().flatten().is_some()
                && self.used_overflow(&self.computed_properties, index).ok().flatten()
                    .is_some_and(|overflow| overflow.clips_x() || overflow.clips_y()));
        if moving_clip {
            let mut clips: Vec<Option<ClipRect>> = vec![None; count];
            let mut ready = vec![false; count];
            let mut boundaries: Vec<Option<Option<ClipRect>>> = vec![None; count];
            let mut chain = Vec::new();
            for (index, &child) in descendants.iter().enumerate() {
                if !child || ready[index] { continue; }
                let mut current = index;
                for _ in 0..count {
                    if current >= count || ready[current] { break; }
                    chain.push(current);
                    let Some(parent) = self.clip_parents.get(current).copied().flatten() else { break; };
                    if parent == current { break; }
                    current = parent;
                }
                while let Some(node) = chain.pop() {
                    let clip = self.clip_parents.get(node).copied().flatten()
                        .filter(|&parent| parent < count)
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
                let owner = owner_of(owner);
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
                if horizontal { source.shift(delta, 0); } else { source.shift(0, delta); }
            }
            let mut hit = source.clone();
            if let Some(&home) = hit.node.checked_sub(doc.nodes.len()).and_then(|made| self.made.get(made)) { hit.node = home.0; }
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
        self.hit_at(x, y).and_then(|hit| hit.region.control)
    }
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn link_at(&self, x: i32, y: i32) -> Option<&str> {
        self.hit_at(x, y).and_then(|hit| hit.link).map(|(_, address)| address)
    }
}

#[derive(Clone, Copy)]
enum AtomKind {
    Text(usize),
    /// A picture and, for a formula, the text and boxes on it.
    Image { image: usize, node: usize, content: Option<Span> },
    Control(usize),
    InlineBlock(Span),
}

use line_boxes::Stand;

struct Atom {
    hanging_barrier_after: bool,
    /// How far signs hang over the line on the left and on the right side.
    overhang: [i32; 2],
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
    order: Order,
    stand: Stand,
    /// How far the baseline of `stand` is above that of the line.
    above: i32,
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

// Preview admitted preserved words with the same UTF8 storage runs, native
// pen restarts and retained separator metrics as guarded placement.
#[allow(clippy::too_many_arguments)]
fn preserved_spacing_preview(
    word: &str, font: Option<&FontSpec>, advance: i32, mut pen: crate::text::Pen,
    mut width: i32, prefix_bytes: usize, spacing: i32, letter: i32,
    mut active: impl FnMut() -> bool,
) -> Option<i32> {
    let limit = crate::text::MAX_SHAPED_CHARACTERS.saturating_sub(prefix_bytes);
    let mut bytes = prefix_bytes;
    let mut completed = 0i32;
    for (index, character) in word.chars().take(limit).enumerate() {
        if index % 1_024 == 0 && !active() { return None; }
        if bytes + character.len_utf8() > 4_096 {
            if let Some(font) = font { width = font.pen_width(&mut pen); }
            completed = completed.saturating_add(width)
                .saturating_add(pen.room(character, letter));
            width = 0;
            pen = crate::text::Pen::default();
            bytes = 0;
        }
        match font {
            None => width = width.saturating_add(advance)
                .saturating_add(if crate::text::is_word_separator(character) { spacing } else { 0 })
                .saturating_add(pen.room(character, letter)),
            Some(font) => font.feed_spaced(&mut pen, character, spacing, letter),
        }
        bytes += character.len_utf8();
    }
    if let Some(font) = font.filter(|_| bytes != prefix_bytes || completed != 0) { width = font.pen_width(&mut pen); }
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
    /// The first line of a block with a style of its own is being placed.
    first_line: Option<usize>,
    first_empty_line: Option<(usize, i32)>, // Completed line identity and baseline.
    last_empty_line: Option<(usize, i32)>,
    // Optional metrics preserve negative descent at zero line-height.
    inline_strut: Option<(i32, i32)>,
    /// How far the open inline element is above the baseline of the line, or
    /// of the element that follows a side of the line.
    raise: i32,
    apart: Option<(usize, line_boxes::Edge)>,
    /// The open elements around that one.
    outer: Vec<line_boxes::Around>,
    /// How many of them count in the current line already.
    outer_counted: usize,
    /// What is placed now has no height in its line.
    weightless: bool,
    /// The current line begins with a letter that is placed like a float.
    letter: bool,
    /// What follows the sides of the current line.
    sides: Vec<line_boxes::Side>,
    left: i32,
    right: i32,
    x: i32,
    y: i32,
    /// Margins below `y` that nothing has ended yet.
    strut: margins::Strut,
    /// The upper border edge of the block that opened this flow. It is open
    /// while only margins have been seen.
    top: Option<i32>,
    /// What waits for that edge begins here in the list of the engine.
    waiting: usize,
    /// No block opened this flow: it holds a single box, an anonymous text or
    /// the page.
    fresh: bool,
    /// The border of a block with clearance does not begin above this.
    floor: i32,
    /// The open margins hold those of an empty block with clearance.
    cleared: bool,
    /// The first float of this formatting context in the list of the engine.
    floats: usize,
    /// How much floats take of the current line on the left and right side.
    aside: [i32; 2],
    /// What a float on the left side took after the line had begun.
    pushed: i32,
    /// How high the current line is known to be. Floats beside any part of it
    /// make it shorter.
    tall: i32,
    /// Floats that wait for the end of the line.
    late: Vec<float::Float>,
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
    // The level of that space, and what else belongs to the next word.
    gap_level: Option<u8>,
    /// The levels of the isolated parts that began or ended since the last box.
    isolated: [u8; 2],
    // Edges of inline elements that begin before the next box, and all
    // edges on this line.
    lead: i32,
    rims: Vec<inline_edges::Rim>,
    ahead: i32,
    glued: bool,
    letter_after_space: Option<Edge>,
    // Meaningful predecessor of trailing empty-inline geometry markers.
    empty_inline_predecessor: Option<usize>,
    preserved_break_after: bool,
    align: Align,
    align_last: css::LastAlign,
    /// The line ends because the next content does not fit.
    soft: bool,
    /// Collapsed spaces of a line that can be stretched: the place of the next
    /// box in it, and the text of the space.
    gaps: Vec<(usize, usize)>,
    /// The sign that ends the last line of the block has its place.
    closing: bool,
    /// How far a sign hangs over the start of the line.
    hung_start: i32,
    /// The next text ends in a sign that needs no room.
    sign_fits: bool,
    /// The container of these lines and boxes is written from right to left.
    rtl: bool,
    /// For lines that find their own direction: whether they are aligned to
    /// their end.
    own_direction: Option<bool>,
    plaintext: bool,
    white_space: WhiteSpace,
}

impl Flow {
    fn line_start(&self)->i32 {
        if self.indent==0{return self.line_left();}
        let indent=if self.indent_first ^ self.indent_hanging{self.indent}else{0};
        self.line_left().saturating_add(indent).clamp(-MAX_HEIGHT,MAX_HEIGHT)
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
            first_line: None,
            first_empty_line: None,
            last_empty_line: None,
            inline_strut: None,
            raise: 0,
            apart: None,
            outer: Vec::new(),
            outer_counted: 0,
            weightless: false,
            letter: false,
            sides: Vec::new(),
            left,
            right: right.max(left + 1),
            x: left,
            y,
            strut: margins::Strut::default(),
            top: Some(y),
            waiting: 0,
            fresh: true,
            floor: i32::MIN,
            cleared: false,
            floats: usize::MAX,
            aside: [0; 2],
            pushed: 0,
            tall: 0,
            late: Vec::new(),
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
            gap_level: None,
            isolated: bidi_order::WHOLE,
            lead: 0,
            rims: Vec::new(),
            ahead: 0,
            glued: false,
            letter_after_space: None,
            empty_inline_predecessor: None,
            preserved_break_after: false,
            align,
            align_last: css::LastAlign::Auto,
            soft: false,
            gaps: Vec::new(),
            closing: false,
            hung_start: 0,
            sign_fits: false,
            rtl: false,
            own_direction: None,
            plaintext: false,
            white_space,
        }
    }
    fn with_direction_of(mut self, style: &Style) -> Self {
        self.align_last = style.align_last;
        self.plaintext = style.direction_scope == css::DirectionScope::Plaintext;
        if self.plaintext { self.own_direction = style.align_end; }
        self.with_rtl(style.spacing_rtl)
    }
    fn with_rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }
}

struct TextInlineBox {
    node: usize,
    edges: [i32; 4],
    own: line_boxes::Own,
}

struct Engine<'a> {
    room: depth::Room,
    /// What stands in blocks whose upper edge is still open.
    waiting: Vec<margins::Waiting>,
    floats: Vec<float::Float>,
    initials: initial_letter::Initials,
    /// The page has floats.
    floated: bool,
    around: Vec<depth::Around>,
    /// What the boxes around each node leave visible of it, at the end.
    clips: Vec<Option<ClipRect>>,
    interrupt: Option<&'a crate::javascript::ExecutionInterrupt>,
    fonts: &'a Book,
    doc: &'a Document,
    styles: Vec<std::sync::Arc<Style>>,
    item_order: item_order::ItemOrder,
    contents: &'a contents::Contents,
    closed_details: HashMap<usize, Option<usize>>,
    canvas_background:Option<usize>,
    image_sizes: &'a HashMap<usize, (usize, usize)>,
    zoom: f32,
    layout: ViewportLayout,
    flow: Flow,
    atoms: Vec<Atom>,
    levels: Levels,
    /// An element asks for its own way to justify text.
    justifies: bool,
    breaks: line_breaks::LineBreaks,
    ruby: ruby::Ruby,
    text_lines: text_decoration::TextLines,
    text_marks: text_emphasis::TextMarks,
    text_shadows: text_shadow::TextShadows,
    spaces: white_space::Spaces,
    /// Where the lines of the text that is being placed can end, and how many
    /// of its characters have their place.
    text_breaks: Option<line_breaks::Known>,
    text_at: usize,
    /// The level of the text that is being placed, and of its paragraph.
    text_level: Option<[u8; 2]>,
    /// How the letters that are not placed yet join, if some do.
    text_places: Places,
    decorations: Vec<Decoration>,
    line_number: usize,
    line_completions: usize, // Includes real empty lines across nested flows.
    visits: usize,
    pending_separator: &'static str,
    labels: HashMap<usize, usize>,
    active_label: Option<usize>,
    intrinsics: Vec<Option<Intrinsic>>,
    intrinsic_inline: HashMap<usize, IntrinsicInline>,
    /// The content of boxes whose sizes are words.
    content_widths: HashMap<usize, Intrinsic>,
    canvas_sizes: HashMap<usize, (crate::html_canvas::NaturalDimension, crate::html_canvas::NaturalDimension)>,
    formulas: std::cell::RefCell<HashMap<usize, std::sync::Arc<crate::mathml::Picture>>>,
    /// Sizes of the elements that the page lays out inside of formulas.
    formula_content: HashMap<usize, crate::mathml::PageBox>,
    /// Elements other than math that start a formula of their own.
    formula_starts: std::collections::HashSet<usize>,
    measure_visits: usize,
    boxes: BoxTree,
    leaves: Leaves,
    geometry: NodeGeometry,
    /// Length of the final display list so far.
    drawn: usize,
    // Inline formatting establishes a box even when fragment dimensions are unavailable.
    inline_boxes: Vec<bool>,
    /// The inline elements with text that have padding or a border, and all
    /// others too if a script can ask for them.
    text_inline_boxes: Vec<TextInlineBox>,
    /// Edges of inline elements in others, by the boxes that they stand beside.
    inner_edges: Vec<inline_edges::Inner>,
    // Only the immediately completed unforced node may prove a subtree.
    // The boolean distinguishes strut-only output from ordinary glyphs.
    last_inline_unforced: Option<(usize, bool)>,
    used_margins:HashMap<usize,[i32;4]>,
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
    /// The only element inside the document, for a part of it.
    start: Option<&'a foreign::Start>,
    viewport: ContainingBlock,
    turns: turn::Turns,
    markers: marker::Markers,
    /// The upper side of the letters is the lower side of the lines that are
    /// being placed.
    mirrored: bool,
    lines: first_line::Lines,
    parents: Vec<Option<usize>>,
    next_siblings: Vec<usize>,
    spans: Vec<Option<Span>>,
    pending: Vec<Pending>,
    positioning: Option<usize>,
    relatives: Vec<usize>,
    relative_cursor: usize,
    current_node: usize,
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
    checked: Option<&dyn css::control_states::Controls>,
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
    checked: Option<&dyn css::control_states::Controls>,
    fonts: &Book,
) -> Layout {
    build_viewport_with_fonts_inner(doc, width, height, zoom, external_styles, image_sizes, checked, fonts, None, None)
        .expect("Default rendering has no caller-budget refusal.")
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_viewport_with_fonts_budgeted(
    doc: &Document, width: i32, height: i32, zoom: f32,
    external_styles: &HashMap<usize, String>, image_sizes: &HashMap<usize, (usize, usize)>,
    checked: Option<&dyn css::control_states::Controls>, fonts: &Book, budget: &mut css::CssBudget<'_>,
) -> Result<Layout, String> {
    build_viewport_with_fonts_inner(doc, width, height, zoom, external_styles, image_sizes, checked, fonts, Some(budget), None)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_viewport_with_fonts_cached(
    doc:&Document,width:i32,height:i32,zoom:f32,external_styles:&HashMap<usize,String>,
    image_sizes:&HashMap<usize,(usize,usize)>,checked:Option<&dyn css::control_states::Controls>,
    fonts:&Book,cache:Option<&css::StylesheetCache>,
) -> Layout {
    build_viewport_with_fonts_inner(doc,width,height,zoom,external_styles,image_sizes,checked,fonts,None,cache)
        .expect("Default rendering has no caller-budget refusal.")
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_viewport_with_fonts_budgeted_cached(
    doc:&Document,width:i32,height:i32,zoom:f32,external_styles:&HashMap<usize,String>,
    image_sizes:&HashMap<usize,(usize,usize)>,checked:Option<&dyn css::control_states::Controls>,
    fonts:&Book,budget:&mut css::CssBudget<'_>,cache:Option<&css::StylesheetCache>,
) -> Result<Layout,String> {
    build_viewport_with_fonts_inner(doc,width,height,zoom,external_styles,image_sizes,checked,fonts,Some(budget),cache)
}

#[allow(clippy::too_many_arguments)]
fn build_viewport_with_fonts_inner(
    doc: &Document, width: i32, height: i32, zoom: f32,
    external_styles: &HashMap<usize, String>, image_sizes: &HashMap<usize, (usize, usize)>,
    checked: Option<&dyn css::control_states::Controls>, fonts: &Book, budget: Option<&mut css::CssBudget<'_>>,
    stylesheet_cache: Option<&css::StylesheetCache>,
) -> Result<Layout, String> {
    let prepared = prepare_viewport_cascade_with_fonts(
        doc, width, height, zoom, external_styles, checked, budget, stylesheet_cache, Some(fonts),
    )?;
    let mut page = build_cascaded_viewport(prepared, image_sizes, fonts)?;
    page.control_states = checked.and_then(|controls| controls.followed());
    Ok(page)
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

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_viewport_cascade<'a, 'counters>(
    doc: &'a Document, width: i32, height: i32, zoom: f32,
    external_styles: &HashMap<usize, String>, checked: Option<&dyn css::control_states::Controls>,
    budget: Option<&'a mut css::CssBudget<'counters>>, stylesheet_cache: Option<&css::StylesheetCache>,
) -> Result<CascadedViewport<'a, 'counters>, String> {
    prepare_viewport_cascade_with_fonts(doc, width, height, zoom, external_styles, checked, budget, stylesheet_cache, None)
}

#[allow(clippy::too_many_arguments)]
fn prepare_viewport_cascade_with_fonts<'a, 'counters>(
    doc: &'a Document, width: i32, height: i32, zoom: f32,
    external_styles: &HashMap<usize, String>, checked: Option<&dyn css::control_states::Controls>,
    mut budget: Option<&'a mut css::CssBudget<'counters>>, stylesheet_cache: Option<&css::StylesheetCache>, fonts: Option<&Book>,
) -> Result<CascadedViewport<'a, 'counters>, String> {
    let width = width.clamp(1, 16_384);
    let zoom = if zoom.is_finite() {
        zoom.clamp(0.25, 5.0)
    } else {
        1.0
    };
    let surroundings = css::glyph_units::Surroundings { window: Some(viewport_style_environment(doc, width, height, zoom)), fonts };
    let cascade = match budget.as_deref_mut() {
        Some(meter) if stylesheet_cache.is_some() => css::compute_with_environment_and_properties_transform_budgeted_cached(
            doc,external_styles,checked,surroundings,meter,stylesheet_cache,
        )?,
        Some(meter) => css::compute_with_environment_and_properties_transform_budgeted(
            doc, external_styles, checked, surroundings, meter,
        )?,
        None => css::compute_with_environment_and_properties_cached(
            doc, external_styles, checked, surroundings, stylesheet_cache,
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
    image_sizes: &HashMap<usize, (usize, usize)>, checked: &dyn css::control_states::Controls, fonts: &Book,
    interrupt: &crate::javascript::ExecutionInterrupt,
) -> Result<Layout, String> {
    build_worker_viewport_with_style(doc, width, height, zoom, styles, image_sizes, checked, fonts,
        interrupt, None, None, None).map(|(layout, _)| layout)
}

pub(crate) fn build_worker_viewport_with_style(
    doc: &Document, width: i32, height: i32, zoom: f32, styles: &HashMap<usize, String>,
    image_sizes: &HashMap<usize, (usize, usize)>, checked: &dyn css::control_states::Controls, fonts: &Book,
    interrupt: &crate::javascript::ExecutionInterrupt, inspected_node: Option<usize>,
    cache: Option<&css::StylesheetCache>, current_cascade: Option<css::CascadeOutput>,
) -> Result<(Layout, Option<css::Style>), String> {
    let width = width.clamp(1, 16_384);
    if interrupt.is_cancelled() { return Err("Document presentation cancelled.".into()); }
    let cascade = if let Some(current) = current_cascade {
        current
    } else {
        let surroundings = css::glyph_units::Surroundings { window: Some(viewport_style_environment(doc, width, height, zoom)), fonts: Some(fonts) };
        let mut work = usize::MAX;
        let mut copies = usize::MAX;
        let mut meter = css::CssBudget::new(&mut work, &mut copies).with_interrupt(Some(interrupt.clone()));
        css::compute_with_environment_and_properties_budgeted_cached(
            doc, styles, Some(checked), surroundings, &mut meter, cache,
        )?
    };
    let inspected = inspected_node.and_then(|node| cascade.styles.get(node)).map(|style| Style::clone(style));
    let prepared = CascadedViewport { doc, width, height, zoom, cascade, budget: None };
    let mut page = format_viewport(prepared, image_sizes, fonts, Some(interrupt))?;
    page.control_states = checked.followed();
    Ok((page, inspected))
}

#[cfg(test)]
pub(crate) static WORKER_FORMAT_OBSERVER: std::sync::Mutex<Option<fn(&str, &crate::javascript::ExecutionInterrupt)>> =
    std::sync::Mutex::new(None);

fn format_viewport(
    prepared: CascadedViewport<'_, '_>, image_sizes: &HashMap<usize, (usize, usize)>, fonts: &Book,
    interrupt: Option<&crate::javascript::ExecutionInterrupt>,
) -> Result<Layout, String> {
    format_from(prepared, None, image_sizes, fonts, interrupt)
}

fn format_from(
    prepared: CascadedViewport<'_, '_>, start: Option<&foreign::Start>, image_sizes: &HashMap<usize, (usize, usize)>, fonts: &Book,
    interrupt: Option<&crate::javascript::ExecutionInterrupt>,
) -> Result<Layout, String> {
    let CascadedViewport { doc, width, height, zoom, cascade, budget } = prepared;
    // The cache stays on the thread of the caller.
    let css::CascadeOutput { styles, computed_properties, stylesheet_cache, has_hover } = cascade;
    let mut budget = budget;
    let mut image_sizes = std::borrow::Cow::Borrowed(image_sizes);
    let made = pseudo_tree::PseudoTree::new(doc, &styles, &computed_properties, start, &mut image_sizes, budget.as_deref_mut())?;
    let image_sizes = &*image_sizes;
    let lay_out = |doc: &Document, styles: Vec<std::sync::Arc<Style>>, computed_properties: css::ComputedProperties, budget: Option<&mut css::CssBudget<'_>>, lines: &mut first_line::Lines| {
        depth::with_room(doc, (styles, computed_properties, budget, lines), |(styles, computed_properties, mut budget, lines), room| {
            let mut again = None;
            let kept = turn::Turns::needed(&styles).then(|| styles.clone());
            let mut page = format_in(room, (doc, width, height, zoom), styles, computed_properties, budget.as_deref_mut(), start, image_sizes, fonts, interrupt, &mut again, lines)?;
            while let (true, Some(styles)) = (again.is_some(), &kept) {
                page = format_in(room, (doc, width, height, zoom), styles.clone(), page.computed_properties, budget.as_deref_mut(), start, image_sizes, fonts, interrupt, &mut again, lines)?;
            }
            page.has_hover_styles = has_hover;
            Ok::<_, String>(page)
        })
    };
    let viewport = match made {
        None => lay_out(doc, styles, computed_properties, budget, &mut first_line::Lines::default())?,
        Some(mut made) => {
            let mut lines = made.lines();
            loop {
                let (tree, styles, computed_properties, homes) = made.with(&mut lines)?;
                let mut page = lay_out(&tree, styles, computed_properties, budget.as_deref_mut(), &mut lines)?;
                if !lines.done() { continue; }
                homes.give_back(&mut page);
                // Whoever loads the pictures asks the page for them.
                let pictures = page.computed_properties.generated().iter().filter(|_| start.is_none()).flat_map(|made| made.pictures()).chain(page.computed_properties.replaced().iter().filter(|_| start.is_none()).filter_map(|own| own.picture())).map(|(number, image)| (number, image.clone())).collect::<Vec<_>>();
                page.unpainted_backgrounds.extend(pictures);
                break page;
            }
        }
    };
    Ok(Layout { viewport, stylesheet_cache })
}

#[allow(clippy::too_many_arguments)]
fn format_in(
    room: depth::Room, (doc, width, height, zoom): (&Document, i32, i32, f32), mut styles: Vec<std::sync::Arc<Style>>,
    computed_properties: css::ComputedProperties, mut budget: Option<&mut css::CssBudget<'_>>, start: Option<&foreign::Start>, image_sizes: &HashMap<usize, (usize, usize)>, fonts: &Book,
    interrupt: Option<&crate::javascript::ExecutionInterrupt>,
    // The heights that the layout before found, and those for another one.
    stretches: &mut Option<turn::Stretches>,
    lines: &mut first_line::Lines,
) -> Result<ViewportLayout, String> {
    let check = || {
        if interrupt.is_some_and(crate::javascript::ExecutionInterrupt::is_cancelled) {
            Err(String::from("Navigation canceled."))
        } else { Ok(()) }
    };
    check()?;
    if let Some(meter) = budget.as_deref_mut() {
        if computed_properties.has_transform_geometry() {
            // This caller budget accounts for transform-bearing layout, not
            // ordinary rendering. Include its shared style backing here.
            meter.work(styles.len())?;
            meter.copies(styles.len().saturating_mul(std::mem::size_of::<Style>() + 3 * std::mem::size_of::<usize>()))?;
            // Additional containing-block/fixed-family walks and the fixed
            // ancestor context retained only for transform-bearing cascades.
            meter.work(doc.nodes.len().saturating_mul(4 * room.steps()))?;
            meter.copies(doc.nodes.len().saturating_mul(std::mem::size_of::<OffsetParent>()))?;
        }
    }
    let root_hit_node=doc.nodes.first().and_then(|root|root.children.iter().copied().find(|&node|doc.nodes.get(node).is_some_and(|n|n.namespace==crate::html::Namespace::Html&&matches!(&n.kind,NodeKind::Element{tag,..}if tag=="html"))&&styles.get(node).is_some_and(|s|s.display!=Display::None&&s.visible&&s.pointer_events!=css::PointerEvents::None)));
    let mut page = ViewportLayout {
        zoom,
        unpainted_backgrounds:Vec::new(),
        lent: Vec::new(),
        has_hover_styles: false,
        control_states: None,
        hover_node: doc.native_hover.get(),
        root_hit_node,
        computed_properties,
        runs: Vec::new(),
        items: Vec::new(),
        opacity_groups: Vec::new(),
        opacity_unavailable: false,
        opacity_unsupported: false,
        opacity_draw_refused: Noted::new(false),
        opacity_root_background_unsupported: false,
        anchors: Vec::new(),
        anchor_nodes: Vec::new(),
        controls: Vec::new(),
        button_icons: HashMap::new(),
        formulas: HashMap::new(),
        rendered_summaries: Vec::new(),
        hints: Default::default(),
        focus_areas: Vec::new(),
        targets: Vec::new(),
        target_nodes: Vec::new(),
        hits: Vec::new(),
        raw_hits: Vec::new(),
        made: Vec::new(),
        replaced: Vec::new(),
        drawings: HashMap::new(),
        foreign: HashMap::new(),
        hit_clips: Vec::new(),
        hit_chunks: Vec::new(),
        paint_chunks: Vec::new(),
        height: 0,
        geometry: Default::default(),
        reached_limit: Noted::new(None),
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
        line_ends: Default::default(),
    };
    #[cfg(test)]
    if let Some(interrupt)=interrupt {
        let observe=*WORKER_FORMAT_OBSERVER.lock().unwrap();
        if let Some(observe)=observe {observe(&doc.title,interrupt);}
        check()?;
    }
    // The root background extends over the page viewport, including short pages.
    let root_background = ["html", "body"].iter().filter(|_| start.is_none()).find_map(|wanted| {
        doc.nodes.iter().enumerate().find_map(|(index, node)| {
            if crate::html::html_name(node) == *wanted {
                styles
                    .get(index)
                    .filter(|style| !style.display.boxless())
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
    // A part of a drawing outside of every drawing has no box.
    // https://www.w3.org/TR/SVG2/render.html#TermRenderableElement
    for (node, style) in styles.iter_mut().enumerate() {
        if doc.nodes[node].namespace == crate::html::Namespace::Svg && style.display != Display::None && start.is_none_or(|start| start.node() != node)
            && parents[node].is_none_or(|parent| doc.nodes[parent].namespace != crate::html::Namespace::Svg)
            && !matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "svg") {
            std::sync::Arc::make_mut(style).display = Display::None;
        }
    }
    if let Some(start) = start {
        parents[start.node()] = Some(0);
        if let Some(next) = next_siblings.get_mut(start.node()) { *next = usize::MAX; }
    }
    let contents = contents::Contents::prepare(doc, &mut styles, &mut parents, &mut next_siblings, &closed_details, budget.as_deref_mut())?;
    let corner = start.map_or((0, 0), foreign::Start::corner);
    // Recursive walks retain small shared handles rather than copying an entire
    // Style into every native stack frame. Used-style overrides remain distinct.
    let dimension_sources = size_hints::apply(doc, &mut styles, &parents, || crate::image_selection::Environment::of_page(
        viewport_style_environment(doc, width, height, zoom), zoom));
    let item_order = item_order::ItemOrder::prepare(doc, &styles, &parents, &contents, start, budget.as_deref_mut())?;
    // math-auto changes a text of one letter only.
    for (node, style) in styles.iter_mut().enumerate().filter(|(_, style)| style.math.auto) {
        let letter = matches!(&doc.nodes[node].kind, NodeKind::Text(text) | NodeKind::Cdata(text) if text.chars().nth(1).is_none());
        if !letter && crate::mathml::element(doc, node).is_none() { std::sync::Arc::make_mut(style).math.auto = false; }
    }
    let formula_starts = crate::mathml::starts(doc, &styles, &parents);
    for &node in &formula_starts {
        if styles[node].display != Display::Block { std::sync::Arc::make_mut(&mut styles[node]).display = Display::Block; }
    }
    let page_overflow = page_overflow::take(doc, &mut styles);
    let turns = turn::Turns::prepare(doc, &mut styles, &parents, |node, style| {
        let NodeKind::Element { tag, .. } = &doc.nodes[node].kind else { return false };
        let html = doc.nodes[node].namespace == crate::html::Namespace::Html;
        !style.skip_contents && (html && matches!(tag.as_str(), "img" | "video") || canvas_sizes.contains_key(&node) || forms::kind(doc, node).is_some()
            || doc.nodes[node].namespace == crate::html::Namespace::Svg && tag == "svg")
            || crate::mathml::is_root(doc, node) || formula_starts.contains(&node)
    }, |node| forms::kind(doc, node).is_some_and(control_turn::follows_lines)).with_stretches(stretches.take().unwrap_or_default());
    let levels = Levels::new(doc, &styles);
    let page_rtl = scrolling::page_is_rtl(doc, &styles);
    let page_vertical = { let [root, body] = scrolling::page_elements(doc, &styles); body.or(root).is_some_and(|node| styles[node].writing.mode.vertical()) };
    let mut engine = Engine {
        room,
        waiting: Vec::new(),
        floats: Vec::new(),
        initials: Default::default(),
        floated: false,
        around: Vec::new(),
        clips: Vec::new(),
        levels,
        justifies: styles.iter().any(|style| style.text_justify != css::TextJustify::Auto),
        breaks: line_breaks::LineBreaks::new(doc, &styles),
        ruby: ruby::Ruby::new(lines.ruby.clone()),
        text_lines: text_decoration::TextLines::prepare(&styles),
        text_marks: text_emphasis::TextMarks::prepare(&styles),
        text_shadows: text_shadow::TextShadows::prepare(&styles),
        spaces: white_space::Spaces::new(doc, &styles),
        text_breaks: None,
        text_at: 0,
        text_level: None,
        text_places: Places::new(),
        interrupt,
        fonts,
        doc,
        styles,
        item_order,
        contents: &contents,
        closed_details,
        canvas_background:root_background.map(|(node,_)|node),
        image_sizes,
        zoom,
        layout: page,
        flow: Flow::new(corner.0, corner.0.saturating_add(width), corner.1, Align::Left, WhiteSpace::Normal, (0, 0)).with_rtl(page_rtl),
        atoms: Vec::new(),
        decorations: Vec::new(),
        line_number: 0,
        line_completions: 0,
        visits: 0,
        pending_separator: "",
        labels: start.map_or_else(|| forms::label_targets(doc), |start| start.labels().clone()),
        active_label: None,
        intrinsics: vec![None; doc.nodes.len()],
        intrinsic_inline: HashMap::new(),
        content_widths: HashMap::new(),
        canvas_sizes,
        formulas: Default::default(),
        formula_content: HashMap::new(),
        formula_starts,
        measure_visits: 0,
        boxes: BoxTree::new(doc.nodes.len()),
        leaves: Leaves::new(dimension_sources),
        geometry: NodeGeometry::unmeasured(doc.nodes.len()),
        // The canvas background is there before layout starts.
        drawn: usize::from(root_background.is_some()),
        inline_boxes: vec![false; doc.nodes.len()],
        text_inline_boxes: Vec::new(),
        inner_edges: Vec::new(),
        last_inline_unforced: None,
        used_margins:HashMap::new(),
        flex_work: limits::flex_work(),
        flex_relayout: MAX_FLEX_RELAYOUT + doc.nodes.len(),
        columns_final: false,
        assigned_item: None,
        flex_stale: false,
        grid_budget: grid::GridBudget::new(budget.as_deref()),
        start,
        viewport: ContainingBlock {
            x: corner.0,
            y: corner.1,
            width,
            height: height.clamp(1, 16_384),
            definite_height: true,
            rtl: page_rtl,
            up: false,
            vertical: page_vertical,
        },
        turns,
        markers: Default::default(),
        mirrored: false,
        parents,
        next_siblings,
        spans: vec![None; doc.nodes.len()],
        pending: Vec::new(),
        lines: std::mem::take(lines),
        positioning: None,
        relatives: Vec::new(),
        relative_cursor: 0,
        current_node: 0,
        decoration_cursor: 0,
        decoration_items: 0,
        inline_context: None,
        translated_ranks: Vec::new(),
        translated_owners: None,
        opacity_nodes: Vec::new(),
        opacity_items: Vec::new(),
        opacity_contexts: Vec::new(),
    };
    engine.lines.begin();
    engine.find_initials();
    engine.join_labels();
    engine.find_surroundings();
    engine.find_spaces();
    engine.find_transformed();
    engine.find_combined();
    engine.measure_ruby();
    if !doc.nodes.is_empty() {
        engine.walk(0, None, 0);
    }
    check()?;
    engine.finish_line(false, 0);
    engine.close_fragments();
    engine.apply_relative();
    engine.place_positioned();
    *stretches = engine.turns.again();
    *lines = std::mem::take(&mut engine.lines);
    if stretches.is_some() || !lines.settle() { return Ok(engine.layout); }
    engine.turn_styles_back();
    engine.give_letters_back();
    #[cfg(test)]
    limits::VISITED.set([engine.visits, engine.measure_visits]);
    engine.finish_client_boxes();
    engine.write_display_list();
    if let Some(meter) = budget.as_deref_mut() {
        engine.grid_budget.settle(meter)?;
    }
    let (fixed_boxes, positioned_groups) = engine.mark_fixed();
    engine.geometry.page_overflow = page_overflow;
    engine.finish_offset_parents();
    engine.finish_border_rects(&fixed_boxes);
    engine.finish_scroll_heights(&fixed_boxes);
    check()?;
    if engine.grid_budget.incomplete {
        engine.withhold_incomplete_grid_geometry(budget.as_deref_mut())?;
        engine.finish_reached_limit();
    }
    let inline_rects = engine.measure_text_inline_rects(budget.as_deref_mut())?;
    engine.apply_translations(budget.as_deref_mut(), &fixed_boxes, &inline_rects)?;
    // Inline client geometry is a readback. Flow and overflow still use the
    // existing layout boxes, paint fragments and hit regions.
    for (node, rect) in inline_rects {
        engine.geometry.border_rects[node].get_or_insert(rect);
    }
    disclosure_summaries.retain(|&node| {
        engine.styles[node].visible
            && engine.geometry.border_rects[node].is_some_and(|rect| rect.width > 0 && rect.height > 0)
    });
    engine.layout.rendered_summaries = disclosure_summaries;
    if !engine.layout.formulas.is_empty() { engine.layout.hints = std::sync::Arc::new(crate::mathml::action::Hints::collect(doc)); }
    engine.prepare_opacity(budget.as_deref_mut())?;
    check()?;
    engine.clip_overflow();
    // Ink outside of the scrolling area cannot be reached and does not count.
    engine.layout.height = engine.flow.y.max(engine.geometry.viewport_scroll_height).clamp(1, MAX_HEIGHT);
    engine.finish_decorations();
    if !engine.order_explicit_stacking(budget.as_deref_mut())? {
        engine.order_positioned_paint(positioned_groups, budget.as_deref_mut())?;
    }
    engine.order_floats(budget.as_deref_mut())?;
    engine.filter_visibility_paint(budget.as_deref_mut())?;
    engine.finish_opacity();
    engine.find_line_ends();
    #[cfg(test)]
    engine.boxes.publish();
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
    engine.place_formula_parts(budget.as_deref_mut())?;
    engine.lay_out_foreign(budget.as_deref_mut())?;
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
            // A marker beside an item does not scroll with what is in it.
            if let Some(item) = engine.marked_item(node) { engine.parents[node] = engine.parents[item]; }
        }
        engine.layout.scroll_parents = std::mem::take(&mut engine.parents);
    }
    engine.layout.geometry = std::sync::Arc::new(engine.geometry);
    engine.layout.collect_focus_areas(doc, &engine.styles);
    Ok(engine.layout)
}

impl<'a> Engine<'a> {
    fn layout_children(&self, node: usize) -> &'a [usize] {
        if let Some(start) = self.start.filter(|_| node == 0) { return start.nodes(); }
        let children = &self.doc.nodes[node].children;
        if let Some(own) = self.ruby.cut(node) { return &children[own]; }
        if self.styles[node].skip_contents {
            &[]
        } else if let Some(list) = self.contents.children(node) {
            list
        } else if let Some(summary) = self.closed_details.get(&node) {
            summary.map_or(&[], |slot| &children[slot..=slot])
        } else {
            children
        }
    }

    fn loaded_image_control(&self, node: usize) -> bool {
        forms::kind(self.doc, node) == Some(Kind::Image) && self.image_sizes.contains_key(&node)
    }

    /// The name of an element that HTML gives its layout, otherwise empty. In
    /// another namespace an `img` or a `br` is an element like every other.
    fn html_tag(&self, node: usize) -> &'a str { crate::html::html_name(&self.doc.nodes[node]) }

    fn replaced_image(&self, node: usize) -> bool {
        self.html_tag(node) == "img"
            || self.video(node)
            || self.canvas(node)
            || self.vector(node)
            || self.loaded_image_control(node)
    }
    /// Inline SVG and MathML roots draw as one picture.
    fn vector(&self, node: usize) -> bool { self.inline_svg(node) || self.math(node) }
    fn math(&self, node: usize) -> bool { crate::mathml::is_root(self.doc, node) || self.formula_starts.contains(&node) }
    fn inline_svg(&self,node:usize)->bool {self.doc.nodes[node].namespace==crate::html::Namespace::Svg&&matches!(&self.doc.nodes[node].kind,NodeKind::Element{tag,..} if tag=="svg")}
    fn video(&self,node:usize)->bool {self.doc.nodes[node].namespace==crate::html::Namespace::Html&&matches!(&self.doc.nodes[node].kind,NodeKind::Element {tag,..} if tag=="video")}
    fn canvas(&self, node: usize) -> bool {
        self.doc.scripting_enabled && crate::html_canvas::element(self.doc, node)
    }

    fn containing_block(&self, node: usize, positioned: bool) -> ContainingBlock {
        let fixed = positioned && self.styles[node].position == Position::Fixed;
        if fixed && !self.layout.computed_properties.has_transform_geometry() { return self.viewport; }
        let mut parent = self.parents[node];
        for _ in 0..self.parents.len() {
            let Some(index) = parent else {
                break;
            };
            let style = self.page_style(index);
            let starts = scrolling::block_starts(style, self.turns.mode(index));
            let vertical = self.turns.mode(index).vertical();
            if !positioned || self.transform_establishes_cb(index) || !fixed && style.position != Position::Static {
                if let Some(record) = self.boxes.get(index) {
                    return if positioned {
                        ContainingBlock {
                            x: record.x + record.border[3],
                            y: record.y + record.border[0],
                            width: record.width + record.padding[1] + record.padding[3],
                            height: record.height + record.padding[0] + record.padding[2],
                            definite_height: true,
                            rtl: starts[0], up: starts[1], vertical,
                        }
                    } else {
                        ContainingBlock {
                            x: record.x + record.border[3] + record.padding[3],
                            y: record.y + record.border[0] + record.padding[0],
                            width: record.width,
                            height: record.height,
                            definite_height: record.definite_height,
                            rtl: starts[0], up: starts[1], vertical,
                        }
                    };
                }
                if let Some(part) = positioned.then(|| self.formula_part_box(index)).flatten() { return part; }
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
                            let padding = self.edges(style.padding.clone(), right - x, style, false);
                            return ContainingBlock {
                                x: x - padding[3],
                                y: y - padding[0],
                                width: right - x + padding[1] + padding[3],
                                height: bottom - y + padding[0] + padding[2],
                                definite_height: true,
                                rtl: starts[0], up: starts[1], vertical,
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
            let style = self.page_style(node);
            let container = self.containing_block(node, false);
            let vertical = |offset:Length| {
                if offset.has_percentage() && !container.definite_height {
                    None
                } else {
                    self.length(offset, container.height, style)
                }
            };
            // The start side of the container wins an over-constrained pair.
            let left = self.length(style.inset[3].clone(), container.width, style);
            let right = self.length(style.inset[1].clone(), container.width, style).map(|n| -n);
            let dx = if container.rtl { right.or(left) } else { left.or(right) }.unwrap_or(0);
            let top = vertical(style.inset[0].clone());
            let bottom = vertical(style.inset[2].clone()).map(|n| -n);
            let dy = if container.up { bottom.or(top) } else { top.or(bottom) }.unwrap_or(0);
            self.move_span(span, dx, dy);
        }
    }

    fn positioned_axis(
        inset: [Option<i32>; 2],
        size: i32,
        extent: i32,
        margin: [i32; 2],
        auto_margin: [bool; 2],
        // The place in the flow, and whether it is the end of the box.
        (fallback, from_end): (i32, bool),
        // Whether the blocks of the container follow each other here.
        blocks: bool,
        rtl: bool,
    ) -> (i32,[i32;2]) {
        let [start, end] = inset;
        let [mut before, mut after] = margin;
        let [auto_before, auto_after] = auto_margin;
        if let (Some(start), Some(end)) = (start, end) {
            let spare = size - start - end - extent - before - after;
            match (auto_before, auto_after) {
                (true, true) => {
                    before = if blocks {
                        spare / 2
                    } else if rtl && spare < 0 {
                        spare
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
        let from_start = start.map(|start| start + before);
        let from_the_end = end.map(|end| size - end - extent - after);
        let position = if rtl { from_the_end.or(from_start) } else { from_start.or(from_the_end) }
            .unwrap_or(if from_end { fallback - extent - after } else { fallback + before });
        (position,[before,after])
    }

    /// A style whose margins and paddings have their size. Percentages belong
    /// to the length of the lines of the containing block.
    /// https://www.w3.org/TR/css-writing-modes-4/#dimension-mapping
    #[inline(never)]
    fn with_edges_along(&self, style: &std::sync::Arc<Style>, length: i32) -> std::sync::Arc<Style> {
        if !style.margin.iter().chain(&style.padding).any(Length::has_percentage) { return style.clone(); }
        let mut used = (**style).clone();
        for edge in used.margin.iter_mut().chain(&mut used.padding).filter(|edge| edge.has_percentage()) {
            if let Some(size) = self.length(edge.clone(), length, style) { *edge = Length::Px(size as f32 / self.zoom); }
        }
        std::sync::Arc::new(used)
    }

    fn place_positioned(&mut self) {
        let mut cursor = 0;
        while cursor < self.pending.len() {
            let node = self.pending[cursor].node;
            let link = self.pending[cursor].link;
            let label = self.pending[cursor].label;
            let depth = self.pending[cursor].depth;
            let fallback = (self.pending[cursor].x, self.pending[cursor].y);
            let from_end = self.pending[cursor].from_end;
            cursor += 1;
            if self.finished() {
                break;
            }
            let own = self.styles[node].clone();
            let cb = self.containing_block(node, true);
            let mut original = if cb.vertical { self.with_edges_along(&own, cb.height) } else { own.clone() };
            let margin = self.edges(original.margin.clone(), cb.width, &original, true);
            let control = !original.skip_contents && forms::kind(self.doc, node).is_some();
            let image = !original.skip_contents && self.replaced_image(node);
            let replaced = control || image;
            let padding = if control && !image && !native_button_padding(forms::kind(self.doc,node)) {
                [0; 4]
            } else {
                self.edges(original.padding.clone(), cb.width, &original, false)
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
                    original.inset[side].clone(),
                    if side % 2 == 0 { cb.height } else { cb.width },
                    &original,
                )
            });
            let room = [(1, 3, cb.width), (0, 2, cb.height)].map(|(a, b, whole)|
                Some((whole - inset[a].unwrap_or(0) - inset[b].unwrap_or(0) - margin[a] - margin[b] - edges[usize::from(a == 0)]).max(0)));
            if let Some(settled) = self.settled(node, &original.clone(), cb.width, room, edges, depth) { original = settled; }
            // Positioning has resolved the containing padding-box height,
            // including an auto-height ancestor or the fixed viewport.
            // Constrain a definite axis before deriving the automatic other
            // axis, and resolve paired automatic constraints before fixing either.
            let replaced_size = (image && !self.math(node))
                .then(|| {
                    let taken = inset[1].unwrap_or(0) + inset[3].unwrap_or(0) + margin[1] + margin[3] + edges[0];
                    self.image_dimensions_in(node, &original, cb.width, cb.width.saturating_sub(taken), Some(cb.height))
                });
            let specified_width = self
                .dimension(original.width.clone(), Some(cb.width), &original, edges[0])
                .or_else(|| replaced_size.map(|size| size.0));
            let specified_height = self
                .dimension(original.height.clone(), Some(cb.height), &original, edges[1])
                .or_else(|| replaced_size.map(|size| size.1));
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
                    original.min_width.clone(),
                    original.max_width.clone(),
                    Some(cb.width),
                    &original,
                    edges[0],
                )
                .min(MAX_WIDTH);
            let height = specified_height
                .or_else(|| {
                    if replaced || original.height.by_content() {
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
                        original.min_height.clone(),
                        original.max_height.clone(),
                        Some(cb.height),
                        &original,
                        edges[1],
                    )
                });
            let mut used = (*original).clone();
            used.display = used.display.blockified();
            used.margin = [const { Length::Px(0.0) }; 4];
            used.width = Length::Px(width as f32 / self.zoom);
            used.min_width = Length::Px(0.0);
            used.max_width = None;
            used.height = height
                .map(|value| Length::Px(value as f32 / self.zoom))
                .unwrap_or(Length::Auto);
            (_, used.min_height, used.max_height) = self.used_heights(&original, Some(cb.height), edges[1]);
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
            let first_box = self.boxes.len();
            let previous_positioning = self.positioning.replace(node);
            let previous_label = self.active_label;
            let separator = self.pending_separator;
            self.active_label = label;
            self.styles[node] = std::sync::Arc::new(used);
            self.separate("\n");
            self.walk(node, link, depth);
            self.finish_line(false, 0);
            self.close_fragments();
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
                    (fallback.0 - cb.x, from_end[0]),
                    cb.vertical,
                    cb.rtl,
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
                    (fallback.1 - cb.y, from_end[1]),
                    !cb.vertical,
                    cb.up,
                );
            let x=cb.x.saturating_add(offset_x);let y=cb.y.saturating_add(offset_y);
            self.used_margins.insert(node,[vertical_margin[0],horizontal_margin[1],vertical_margin[1],horizontal_margin[0]]);
            if let Some(span) = self.spans[node] {
                self.move_span(span, x, y);
            }
            // Ancestors that are positioned themselves were placed earlier.
            let mut ancestor = self.parents[node];
            while let Some(parent) = ancestor {
                if let Some(id) = self.boxes.principal(parent) {
                    self.boxes.adopt(id, first_box);
                    break;
                }
                ancestor = self.parents[parent];
            }
            self.styles[node] = own;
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
        let mut boxes = vec![false; self.doc.nodes.len()];
        for pending in &self.pending {
            if !pending.fixed {
                continue;
            }
            let Some(span) = self.spans[pending.node] else {
                continue;
            };
            self.layout.fixed_runs[span.start.leaves.runs..span.end.leaves.runs].fill(true);
            self.layout.fixed_items[span.start.items..span.end.items].fill(true);
            self.layout.fixed_controls[span.start.leaves.controls..span.end.leaves.controls].fill(true);
            self.layout.fixed_anchors[span.start.leaves.anchors..span.end.leaves.anchors].fill(true);
            self.layout.fixed_hits[span.start.atoms..span.end.atoms].fill(true);
            for item in &self.boxes.all()[span.start.boxes..span.end.boxes] {
                if let Some(node) = item.node.filter(|_| item.kind != BoxKind::TableRow) {
                    boxes[node] = true;
                }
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
                for _ in 0..self.parents.len() {
                    let index = parent?;
                    if self.styles[index].position != Position::Static || self.transform_establishes_cb(index) {
                        return Some(index);
                    }
                    parent = self.parents[index];
                }
                None
            }
            _ => if let Some(item) = self.marked_item(node) { self.clip_parent(item) }
                else { self.caption_grid_parent(node).map_or(self.parents[node], |grid| self.parents[grid]) },
        }
    }

    fn ancestor_clips(&self) -> Vec<Option<ClipRect>> {
        depth::from_ancestors(self.parents.len(), |node| self.clip_parent(node), |_, parent: Option<(usize, Option<ClipRect>)>| {
            let (parent, clip) = parent?;
            let bounds = self.boxes.get(parent).and_then(|b| {
                let padding = ClipRect::new(
                    b.x.saturating_add(b.border[3]),
                    b.y.saturating_add(b.border[0]),
                    b.width.saturating_add(b.padding[1]).saturating_add(b.padding[3]),
                    b.height.saturating_add(b.padding[0]).saturating_add(b.padding[2]),
                );
                overflow_clip(padding, self.styles[parent].overflow)
            });
            match (bounds, clip) {
                (Some(bounds), Some(clip)) => Some(bounds.intersect(clip)),
                (bounds, clip) => bounds.or(clip),
            }
        })
    }

    fn clip_overflow(&mut self) -> Vec<Option<ClipRect>> {
        self.clips = self.ancestor_clips();
        if let Some(clips) = self.translated_clips() { return clips; }
        self.layout.item_clips = vec![None; self.layout.items.len()];
        let mut atoms = vec![None; self.atoms.len()];
        // Parent spans include normal-flow descendants. Later child spans
        // replace them with their more specific clip; deferred positioned
        // spans receive their own containing-block-aware clip.
        let clipped = self.clips.iter().any(Option::is_some);
        for (node, span) in self.spans.iter().enumerate().filter(|_| clipped) {
            if let Some(span) = span {
                let clip = self.clips[node];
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
        self.item_order.rank(self.doc, &self.parents, &self.contents, self.start)?;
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
        runs.sort_by_key(|(index, run)| (self.item_order.source_rank(run.node), *index));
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
        (self.geometry.viewport_scroll_width > self.viewport.width
            && !self.geometry.viewport_scroll_unavailable)
        || self.styles.iter().enumerate().any(|(node, style)| {
            self.geometry.client_boxes.get(node).copied().flatten()
                .is_some_and(|client| {
                    (style.overflow.y.scrollable()
                        && self.geometry.scroll_heights.get(node).copied().flatten()
                            .is_some_and(|height| height > client.height))
                    || (style.overflow.x.scrollable()
                        && self.geometry.scroll_widths.get(node).copied().flatten()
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
            let own = owner == 0 || self.styles.get(owner).is_some_and(|s| s.visible && s.pointer_events != css::PointerEvents::None);
            // The content of a drawing or formula can be hit when the whole cannot.
            let drawing = match item {
                PaintItem::Image { node, x, y, .. } if self.inline_svg(*node) || self.math(*node) => Some((*x, *y)),
                _ => None,
            };
            if !own && drawing.is_none() { continue; }
            let (hit, fixed) = match item {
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
                        drawing,
                        own,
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
                    for _ in 0..self.doc.nodes.len(){if matches!(self.doc.nodes[node].kind,NodeKind::Element{..}){break;}let Some(parent)=self.doc.nodes.parent(node)else{node=0;break;};node=parent;}
                    (
                        HitRegion {
                            node,
                            x: a.x,
                            y: a.y,
                            width: a.width,
                            height: a.height,
                            link: a.link,
                            control: a.control,
                            drawing,
                            own,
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
                            drawing,
                            own,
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
                        drawing,
                        own,
                    },
                    self.layout.fixed_items[index],
                ),
            };
            // Around a formula only its moved parts can be hit.
            let around = drawing.and_then(|_| self.layout.formulas.get(&hit.node)).filter(|formula| formula.over != [0; 4]).map(|formula| {
                let [above, right, below, left] = formula.over;
                HitRegion { x: hit.x.saturating_sub(left), y: hit.y.saturating_sub(above), width: hit.width.saturating_add(left + right),
                    height: hit.height.saturating_add(above + below), own: false, ..hit.clone() }
            });
            for mut hit in around.into_iter().chain([hit]) {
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

    fn scale(&self, style: &Style) -> i32 {
        (style.font_size * self.zoom / 8.0).round().clamp(1.0, 16.0) as i32
    }

    /// The font of a text that runs from left to right. Parts with another
    /// direction change it.
    fn font_spec(&self, style: &Style) -> Option<FontSpec> {
        FontSpec::matching(self.fonts, &style.font_families, style.wanted_font(), style.font_size * self.zoom).map(|font| font.with_math_auto(style.math.auto).with_language(style.language).with_settings(style.font_settings.clone()).with_synthesis(style.font_choice.small_caps, style.font_choice.position).with_ligatures(style.letter_spacing == Length::Px(0.0)).with_right_to_left(false))
            .map(|font| if style.writing.mode.typographic() { font.with_orientation(style.writing.orientation, style.writing.combining()) } else { font })
    }

    /// The font of a control, which holds its text as a whole.
    fn control_font(&self, style: &Style) -> Option<FontSpec> {
        let spacing = [self.letter_spacing(style), if style.word_spacing == Length::Px(0.0) { 0 } else { self.length(style.word_spacing.clone(), 0, style).unwrap_or(0) }];
        self.font_spec(style).map(|font| font.with_transform(style.math.transform, crate::font_shaping::capitals::Tongue::of(style.language)).with_spacing(spacing))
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
        let widths = self.edges(style.border_width.clone(), reference, style, false);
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
            LineHeight::Length(ref length) => length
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
        let central = self.central(style);
        let (ascent, descent) = (ascent - central, descent + central);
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
        if self.interrupt.is_some_and(crate::javascript::ExecutionInterrupt::is_cancelled) {
            return true;
        }
        let Some(limit) = self.exhausted() else { return false };
        self.reached(limit, self.current_node);
        true
    }

    fn walk_box(&mut self, index: usize, link: Option<usize>, depth: usize) {
        #[cfg(test)]
        depth::tests::note();
        if self.finished() || index >= self.styles.len() {
            return;
        }
        if self.too_deep(depth) {
            if self.has_box(index) { self.reached(LayoutLimit::Depth, index); }
            return;
        }
        if self.doc.scripting_enabled
            && self.html_tag(index) == "noscript"
        {
            return;
        }
        if matches!(self.doc.nodes[index].kind, NodeKind::Element { .. }) {
            let style = &self.styles[index];
            if style.display.boxless() || forms::kind(self.doc, index) == Some(Kind::Hidden)
            {
                return;
            }
            if matches!(style.position, Position::Absolute | Position::Fixed)
                && self.positioning != Some(index)
            {
                if self.pending.len() < limits::budget().entries {
                    let fixed = self.viewport_fixed(index);
                    self.pending.push(Pending {
                        node: index,
                        link,
                        label: self.active_label,
                        depth,
                        x: if self.flow.rtl {
                            self.flow.line_left().saturating_add(self.flow.line_end()).saturating_sub(self.flow.x)
                        } else { self.flow.x },
                        y: self.here(),
                        from_end: [self.flow.rtl, false],
                        fixed,
                    });
                    self.wait(margins::Waiting::Positioned(self.pending.len() - 1));
                } else {
                    self.reached(LayoutLimit::PositionedBoxes, index);
                }
                self.visits += 1;
                return;
            }
            if let Some(settled) = self.settled_here(index, depth) {
                let style = std::mem::replace(&mut self.styles[index], settled);
                self.walk_box(index, link, depth);
                self.styles[index] = style;
                return;
            }
            let style = &self.styles[index];
            // An item, a cell and the root stand alone in their flow. They do
            // not float.
            if style.float != css::FloatSide::None && self.flow.floats != usize::MAX && self.parents[index] != Some(0) {
                return self.float(index, link, depth);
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
                && matches!(&element.kind, NodeKind::Element { tag, .. } if css::generated_content::name(self.doc, node, tag) == "a") {
                self.doc.dom_attr(node, "name").and_then(|value| value.scalar().ok()).filter(|value| !value.is_empty())
            } else {
                None
            }
        })
    }

    fn walk_node(&mut self, index: usize, mut link: Option<usize>, depth: usize) {
        if self.finished() {
            return;
        }
        self.visits += 1;
        let Some(node) = self.doc.nodes.get(index) else {
            return;
        };
        let Some(style) = self.styles.get(index).cloned() else {
            return;
        };
        if self.flow.atoms.is_empty() && !(style.display.block_level() && matches!(node.kind, NodeKind::Element { .. })) { self.narrow(); }
        match &node.kind {
            NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. } | NodeKind::DocumentFragment | NodeKind::DocumentType(_) => {},
            // An earlier text holds all of its letters.
            NodeKind::Text(_) | NodeKind::Cdata(_) if style.display == Display::None => {}
            NodeKind::Text(_) | NodeKind::Cdata(_) => {
                let Some(text) = self.laid_text(index) else { return };
                self.last_inline_unforced = self.text(&text, &style, link).map(|strut_only| (index, strut_only));
                if let Some(first_line::Mark::Ends(line)) = self.lines.of(index) { self.end_first_line(line); }
            },
            NodeKind::Element { .. } => {
                let tag = self.html_tag(index);
                if style.display == Display::None
                    || matches!(
                        tag,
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
                let named = css::generated_content::name(self.doc, index, tag);
                if named == "a" && node.namespace != crate::html::Namespace::Other {
                    if let Some(href) = self.doc.attr(index, "href") {
                        link = Some(self.link(index, href));
                    }
                }
                if !self.ruby.none() && self.ruby_box(index, &style, link, depth) { return; }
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
                        self.anchor(index, id, self.here());
                    }
                    self.end_line(&style);
                    self.clear_line(style.clear);
                    self.separate("\n");
                    return;
                }
                if self.turns.holds(index) {
                    if let Some(id) = self.anchor_label(index) { self.anchor(index, id, self.here()); }
                    if style.display.block_level() { self.block(index, &style, link, depth); } else { self.inline_block(index, &style, link, depth); }
                    return;
                }
                if !style.skip_contents && (tag == "img" || self.video(index) || self.canvas(index) || self.vector(index)) {
                    let edges = style.display.block_level().then(|| self.begin_block_line(&style));
                    if style.display.block_level() {
                        // This item is a block, not an occupied inline line.
                        // finish_line restores the containing inline floor after it.
                        self.flow.line_height = 0;
                        self.flow.ascent = 0;
                        self.flow.descent = 0;
                        self.separate("\n");
                    }
                    if let Some(id) = self.anchor_label(index) {
                        self.anchor(index, id, self.here());
                    }
                    let label = self.active_label;
                    if named == "label" { self.active_label = css::generated_content::labeled(self.doc, index); }
                    self.image(index, &style, link, depth);
                    self.active_label = label;
                    if let Some(edges) = edges {
                        self.end_block_line(edges);
                        self.separate("\n");
                    }
                    return;
                }
                if let Some(kind) = forms::kind(self.doc, index).filter(|_| !style.skip_contents) {
                    if kind == Kind::Hidden {
                        return;
                    }
                    let edges = style.display.block_level().then(|| self.begin_block_line(&style));
                    if edges.is_some() {
                        // As for a picture, no line of text is around this block.
                        (self.flow.line_height, self.flow.ascent, self.flow.descent) = (0, 0, 0);
                        self.separate("\n");
                    }
                    if let Some(id) = self.anchor_label(index) {
                        self.anchor(index, id, self.here());
                    }
                    if self.loaded_image_control(index) {
                        self.image_control(index, &style);
                    } else {
                        self.control(index, &style, kind);
                    }
                    if let Some(edges) = edges {
                        self.end_block_line(edges);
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
                        self.anchor(index, id, self.here());
                    }
                    self.inline(index, &style, link, depth);
                }
            }
        }
    }

    fn mark(&self) -> Mark {
        Mark {
            leaves: self.leaves.counts(),
            items: self.drawn,
            atoms: self.atoms.len(),
            boxes: self.boxes.len(),
            pending: self.pending.len(),
            decorations: self.decorations.len(),
        }
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            mark: self.mark(),
            links: self.leaves.links(),
            relatives: self.relatives.len(),
            inline_texts: self.text_inline_boxes.len(),
            inner_edges: self.inner_edges.len(),
            line_number: self.line_number,
            line_completions: self.line_completions,
            visits: self.visits,
            separator: self.pending_separator,
            inline_unforced: self.last_inline_unforced,
        }
    }

    fn move_span(&mut self, span: Span, dx: i32, dy: i32) {
        let shift = |n: &mut i32, delta: i32| {
            *n = n.saturating_add(delta).clamp(-MAX_HEIGHT, MAX_HEIGHT);
        };
        self.leaves.shift(span.start.leaves, span.end.leaves, |x, y| {
            shift(x, dx);
            shift(y, dy);
        });
        for atom in &mut self.atoms[span.start.atoms..span.end.atoms] {
            shift(&mut atom.x, dx);
            shift(&mut atom.y, dy);
        }
        for record in self.boxes.range_mut(span.start.boxes..span.end.boxes) {
            shift(&mut record.x, dx);
            shift(&mut record.y, dy);
        }
        for pending in &mut self.pending[span.start.pending..span.end.pending] {
            shift(&mut pending.x, dx);
            shift(&mut pending.y, dy);
        }
        for decoration in &mut self.decorations[span.start.decorations..span.end.decorations] {
            for fragment in &mut decoration.fragments {
                shift(&mut fragment.x, dx);
                shift(&mut fragment.y, dy);
            }
        }
    }

    #[inline(never)]
    fn inline_block_style(&self, style: &Style, padding: [i32; 4], border: [i32; 4], width: i32, containing_height: Option<i32>) -> std::sync::Arc<Style> {
        let mut used = style.clone();
        used.display = if used.display.atomic_inline() { used.display.blockified() } else { Display::Block };
        used.width = Length::Px(width as f32 / self.zoom);
        used.min_width = Length::Auto;
        used.max_width = None;
        used.border_box = false;
        used.margin = [const { Length::Px(0.0) }; 4];
        // Percentage edges refer to the containing block, not the shrunken box.
        used.padding = padding.map(|n| Length::Px(n as f32 / self.zoom));
        used.border_width = border.map(|n| Length::Px(n as f32 / self.zoom));
        let vertical = padding[0] + padding[2] + border[0] + border[2];
        (used.height, used.min_height, used.max_height) = self.used_heights(style, containing_height, vertical);
        std::sync::Arc::new(used)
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
        assert_eq!((control.width, control.height), (190, 100));
        assert_eq!(
            (image.x, image.y, image.width, image.height),
            (5, 5, 180, 90)
        );
        assert_eq!(stretched.control_at(189, 99), Some(control.node));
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
        assert_eq!(page.height, 20);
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
        for (pseudo,content,expected) in [("::before","\"\"",113),(":before","\"\"",113),(":before","none",0)] {
            let source=format!("<style>body{{margin:0}}#thumb{{display:block;position:relative;width:200px}}#thumb{pseudo}{{display:block;content:{content};padding-top:56.25%}}#link{{position:absolute;inset:0;overflow:hidden}}</style><body><div id=thumb><a id=link><span style='display:inline-block;width:200px;height:80px'></span></a></div></body>");
            let doc=parse(&source);
            let page=layout(&doc,400);
            let node=|id:&str|(0..doc.nodes.len()).find(|&node|doc.attr(node,"id")==Some(id)).unwrap();
            assert_eq!(page.border_rects[node("thumb")].unwrap().height,expected,"{pseudo} {content}");
            assert_eq!(page.border_rects[node("link")].unwrap().height,expected,"{pseudo} {content}");
        }
        // 56.25% of 200 px is 112.5 px, which an element rounds in the same way.
        let doc=parse("<body style='margin:0'><div style='width:200px'><div id=box style='padding-top:56.25%'></div></div></body>");
        let node=(0..doc.nodes.len()).find(|&node|doc.attr(node,"id")==Some("box")).unwrap();
        assert_eq!(layout(&doc,400).border_rects[node].unwrap().height,113);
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
        let doc = parse("<body style='margin:0'><a href=outer style='display:inline-block;width:160px;height:80px;padding:10px;background:red'><table style='border-spacing:0'><tr><td style='padding:0'><a href=inner style='display:block;width:60px;height:30px;background:blue'>Inner</a><input name=q style='width:100px;height:25px'></td></tr></table></a><a href=empty style='display:inline-block;width:50px;height:40px'></a><div style='position:absolute;left:2px;top:2px;width:5px;height:5px;background:black'></div><a href=fixed style='position:fixed;right:5px;bottom:5px;width:60px;height:40px;background:green'>Pin</a></body>");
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
        // The line below the padding counts too.
        assert_eq!(page.height, background.1 + background.3);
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
        assert_eq!(page.height, 2020);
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
        assert_eq!(page.height, 100);
    }

    #[test]
    fn relative_percent_height_requires_a_definite_container_and_offsets_are_bounded() {
        for (height, expected_y) in [("height:100px", 10), ("height:50%", 0), ("", 0)] {
            let doc = parse(&format!("<style>body{{margin:0}}</style><body><div style='width:200px;{height}'><div style='position:relative;left:10%;top:10%;width:20px;height:20px;background:red'></div></div></body>"));
            let page = layout(&doc, 400);
            assert_eq!(rectangle(&page, 0xff0000), (20, expected_y, 20, 20));
        }
        let mut source = String::from("<style>body{margin:0}.box{position:absolute;left:1e30px;top:-1e30px;width:1px;height:1px;background:red}</style><body>");
        source.push_str(&"<div class=box></div>".repeat(2_053));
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
            2_053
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
        let doc = parse("<!doctype html><body style='margin:0'><div style='display:flex;width:300px;height:100px;align-items:flex-end;gap:10px'><input style='width:80px;height:30px'><a href=picture><img id=pic width=60 height=40></a></div>");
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
#[path="layout_line_break_tests.rs"]
mod line_break_tests;
#[cfg(test)]
#[path="layout_word_break_tests.rs"]
mod word_break_tests;
#[cfg(test)]
#[path = "layout_hyphen_tests.rs"]
mod hyphen_tests;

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
#[path="layout_font_variant_tests.rs"]
mod font_variant_tests;

#[cfg(test)]
#[path="layout_namespace_tests.rs"]
mod namespace_tests;

#[cfg(test)]
#[path="layout_curly_quote_word_break_tests.rs"]
mod curly_quote_word_break_tests;
