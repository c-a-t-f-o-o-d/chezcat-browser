//! A bounded CSS subset for block, inline and basic flex layout.
use std::collections::HashMap;
use std::time::Instant;
#[path="css_stylesheet_cache.rs"]
mod stylesheet_cache;
#[path="css_typed_values.rs"]
mod typed_values;
#[path="css_shared_styles.rs"]
mod shared_styles;
#[path="css_rule_candidates.rs"]
mod rule_candidates;
pub(crate) use stylesheet_cache::{sheet_faces, PreparedStylesheetCache, SheetFaces, StylesheetCache};
#[cfg(test)]
pub(crate) use stylesheet_cache::faces_of;

#[path="css_media.rs"]
mod media;
#[path="css_selector_comments.rs"]
mod selector_comments;
#[path="css_selector_groups.rs"]
mod selector_groups;
pub use media::{Hover, MediaEnvironment};
pub(crate) use media::media_can_match;

pub(crate) fn serialize_media_query_list(source: &str) -> String {
    media::serialize_list(source)
}

pub(crate) fn media_query_list_matches(query: &str, environment: Option<MediaEnvironment>) -> bool {
    media::matches(query, environment)
}
#[path="css_sizing_math.rs"]
mod sizing_math;
pub use sizing_math::CalculatedLength;
#[path="css_math.rs"]
mod math;
pub(crate) use math::{Calculation, Kind as MathKind, Percentages};
#[path="css_custom_properties.rs"]
mod custom_properties;
#[path="css_font_values.rs"]
mod font_values;
#[path="css_font_choice.rs"]
mod font_choice;
#[path = "css_font_settings.rs"]
pub(crate) mod font_settings;
#[path = "css_font_variants.rs"]
pub(crate) mod font_variants;
pub(crate) use font_settings::FontSettings;
#[path="css_font_displays.rs"]
mod font_displays;
pub(crate) use font_choice::{shorthand_angle as font_shorthand_angle, slant as font_slant, synthesis as font_synthesis, synthesis_style as font_synthesis_style, synthesis_text, synthesis_words, SYNTHESIS_NAMES, width as font_width, FontChoice};
#[path="css_mathml.rs"]
mod mathml;
pub(crate) use mathml::{attribute_length as math_attribute_length, MathStyle};
#[path="css_text_values.rs"]
mod text_values;
#[path = "css_text_direction.rs"]
mod text_direction;
pub(crate) use text_direction::{field_direction, DirectionScope};
#[path="css_shorthand_names.rs"]
mod shorthand_names;
#[path="css_text_indent.rs"]
mod text_indent;
#[path="css_word_spacing.rs"]
mod word_spacing;
#[path="css_overflow_wrap.rs"]
mod overflow_wrap;
pub use overflow_wrap::OverflowWrap;
#[path="css_word_break.rs"]
pub(crate) mod word_break;
pub use word_break::{Hyphens, LineBreak, WordBreak};
#[path="css_letter_spacing.rs"]
mod letter_spacing;
pub(crate) use text_indent::TextIndent;
#[cfg(test)]
#[path="css_font_value_budget_tests.rs"]
mod font_value_budget_tests;
#[cfg(test)]
#[path="css_text_value_tests.rs"]
mod text_value_tests;
#[cfg(test)]
#[path="css_white_space_collapse_tests.rs"]
mod white_space_collapse_tests;
#[cfg(test)]
#[path="css_text_wrap_mode_tests.rs"]
mod text_wrap_mode_tests;
#[path="css_svg_geometry.rs"]
mod svg_geometry;
#[path="css_svg_paint.rs"]
mod svg_paint;
#[path="css_computed_style.rs"]
mod computed_style;
pub(crate) use computed_style::{CascadeOutput, ComputedProperties, ComputedStyleUnavailable, CssBudget};
use computed_style::check_css_deadline;
pub(crate) fn computed_custom_property_name(name: &str) -> bool { custom_properties::custom_name(name) }
pub(crate) fn inline_custom_value(value: &str) -> bool { value.len() <= 2048 && custom_properties::valid_syntax(value) }
#[path="css_overflow.rs"]
mod overflow;
pub use overflow::{Overflow, OverflowValue};
#[path="css_position.rs"]
mod position;
#[path="css_touch_action.rs"]
mod touch_action;
pub(crate) use touch_action::{TouchAction, specified as specified_touch_action};
#[path="css_opacity.rs"]
mod opacity;
pub(crate) use opacity::{serialize as serialize_opacity, specified as specified_opacity, Specified as SpecifiedOpacity};
#[path = "css_color_functions.rs"]
mod color_functions;
#[path = "css_color_names.rs"]
mod color_names;
#[path = "css_color_spaces.rs"]
mod color_spaces;
pub(crate) use color_functions::{parse_solid_color, ParsedColor};
#[path="css_box_spacing.rs"]
mod box_spacing;
#[path="css_scroll_margin.rs"]
mod scroll_margin;
#[path="css_scroll_padding.rs"]
mod scroll_padding;
#[path = "css_pending_scroll.rs"]
pub(crate) mod pending_scroll;
#[path="css_image_placement.rs"]
mod image_placement;
#[cfg(test)]
#[path="css_spacing_default_tests.rs"]
mod spacing_default_tests;
#[path="css_radius.rs"]
mod radius;
#[path="css_background_clip.rs"]
mod background_clip;
#[path="css_background_origin.rs"]
mod background_origin;
#[path="css_background_shorthand.rs"]
mod background_shorthand;
#[cfg(test)]
#[path="css_background_shorthand_tests.rs"]
mod background_shorthand_tests;
pub use background_clip::BackgroundClip;
pub use background_origin::BackgroundOrigin;
#[path="css_line_height.rs"]
mod line_height;
#[path = "css_grid_alignment.rs"]
mod grid_alignment;
#[path = "css_place_items.rs"]
mod place_items;
#[path = "css_place_self.rs"]
mod place_self;
pub use grid_alignment::Justify;
#[path = "css_grid_tracks.rs"]
pub(crate) mod grid_tracks;
pub use grid_tracks::GridColumns;
#[cfg(test)]
#[path = "css_grid_track_tests.rs"]
mod grid_track_tests;
#[cfg(test)]
#[path="css_height_variable_tests.rs"]
mod height_variable_tests;
#[cfg(test)]
#[path="css_root_selector_tests.rs"]
mod root_selector_tests;
#[cfg(test)]
#[path="css_selector_comment_tests.rs"]
mod selector_comment_tests;
#[cfg(test)]
#[path="css_selector_comment_boundary_tests.rs"]
mod selector_comment_boundary_tests;
#[cfg(test)]
#[path="css_selector_group_tests.rs"]
mod selector_group_tests;
#[cfg(test)]
#[path="css_flex_alignment_tests.rs"]
mod flex_alignment_tests;
#[path="css_translate.rs"]
mod translate;
#[path="css_easing.rs"]
mod easing;
pub(crate) use easing::{normalize as normalize_easing, specified as specified_easing, source_cost as easing_source_cost};
pub(crate) use easing::valid as inline_easing_value;
pub(crate) use easing::{priority as easing_priority, trim as easing_trim};
pub use translate::Transform;
pub(crate) use translate::{individual_text as individual_translate_text, normalize_individual_translate, normalize_transform, TransformSyntax};
pub(crate) use translate::source_cost as transform_source_cost;

use crate::html::{Document, NodeKind};

// Current browser-owned initial font basis. Media em/rem units use this initial
// value, independently of author font declarations and physical display zoom.
const INITIAL_FONT_SIZE: f32 = 16.0;
const INITIAL_COLOR:u32=0x26364a;

const MAX_DECLARATIONS: usize = 4096;
const MAX_GROUPED_BOX_BYTES: usize = 2048;
const MAX_SELECTOR_BYTES: usize = 512;
const MAX_SELECTOR_NESTING: usize = 8;
const MAX_MATCH_STEPS: usize = 128_000_000;
use crate::stylesheet_source_budget::{STYLESHEET_DOCUMENT_BYTES,SOURCE_WORK_CHUNK,SOURCE_WORK_PER_CHUNK};

/// Host policy, shared by resource decoding, retention and the complete parser.
/// These are allowances, never sizes used for maximum-sized preallocation.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct StylesheetLimits { pub sheet_bytes:usize, pub document_bytes:usize, pub rules:usize }
impl Default for StylesheetLimits {
    fn default()->Self {Self{sheet_bytes:8*1024*1024,document_bytes:STYLESHEET_DOCUMENT_BYTES,rules:65_536}}
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct StylesheetUsage {pub bytes:usize,pub rules:usize}
impl StylesheetLimits {
    pub fn accept(self,source:&str,usage:StylesheetUsage)->Result<StylesheetUsage,String> {
        let bytes=usage.bytes.checked_add(source.len()).ok_or("Stylesheet byte accounting overflow.")?;
        if source.len()>self.sheet_bytes || bytes>self.document_bytes {
            return Err(format!("Complete stylesheet refused: {} decoded UTF-8 bytes; allowances {} per sheet / {} per document.",source.len(),self.sheet_bytes,self.document_bytes));
        }
        let remaining=self.rules.checked_sub(usage.rules).ok_or("Stylesheet rule accounting overflow.")?;
        let mut declarations_exhausted=false;
        let count=media::walk(source,remaining,None,|_,body,_| {
            // Admission counts declarations before executing the additional
            // computed-property grammars with a caller's reserved work.
            if parse_declarations_inner(body,MAX_DECLARATIONS+1,false,None).expect("unmetered admission").len()>MAX_DECLARATIONS {declarations_exhausted=true;return false;}
            true
        })?;
        if declarations_exhausted {return Err(format!("Complete stylesheet refused: per-block declaration allowance {MAX_DECLARATIONS} reached."));}
        let rules=usage.rules.checked_add(count).ok_or("Stylesheet rule accounting overflow.")?;
        Ok(StylesheetUsage{bytes,rules})
    }
}

/// The same ordered, whole-sheet admission is used for rendering and reports.
/// A refusal never supplies a prefix to the parser or consumes the next sheet's
/// allowance. The DOM retains the author's complete text.
enum SheetCandidate<'a> {
    Source(usize, std::borrow::Cow<'a, str>),
    Error(String),
}

// One source/scope traversal for admission, fresh parsing and cache validation.
// Keep errors in document order, including refused inline source allocation.
fn stylesheet_sources_with<'a>(doc:&'a Document,external:&'a HashMap<usize,String>,replacement:Option<(usize,&'a str)>,environment:Option<MediaEnvironment>,mut meter:Option<&mut CssBudget<'_>>) -> Result<Vec<SheetCandidate<'a>>,String> {
    if let Some(meter)=meter.as_deref_mut() {
        meter.copies(doc.nodes.len().saturating_mul(std::mem::size_of::<bool>()+2*std::mem::size_of::<usize>()+2*std::mem::size_of::<SheetCandidate<'_>>()))?;
    }
    let mut sources=Vec::new();
    let mut seen=vec![false;doc.nodes.len()];let mut stack=if doc.nodes.is_empty(){Vec::new()}else{vec![0]};
    while let Some(node)=stack.pop() {
        if let Some(meter)=meter.as_deref_mut() {meter.work(3)?;}
        if node>=doc.nodes.len() || seen[node] {continue;}seen[node]=true;
        let entry=&doc.nodes[node];
        let tag=crate::html::resource_name(entry);
        if matches!(tag,"template"|"iframe"|"object")&&!doc.ordinary_templates.contains(&node) || tag=="noscript"&&doc.scripting_enabled {continue;}
        if let Some(meter)=meter.as_deref_mut() {meter.work(entry.children.len())?;}
        stack.extend(entry.children.iter().rev().copied().filter(|&child|child!=0));
        if !matches!(tag,"style"|"link") {continue;}
        if tag == "style" && doc.withheld_inline_styles.contains(&node) {continue;}
        if let Some(meter)=meter.as_deref_mut() {
            if let NodeKind::Element{attrs,..}=&entry.kind {
                meter.work(attrs.len().saturating_mul(2))?;
                for attr in attrs {
                    meter.work(attr.name.bytes().max(1).div_ceil(64))?;
                    if attr.name.html_is("media") {meter.work(attr.value.len().max(1).div_ceil(64).saturating_mul(4))?;}
                }
            }
        }
        if !media::matches(doc.attr(node,"media").unwrap_or(""),environment) {continue;}
        let source=if tag=="link" {
            let source=if let Some((_,source))=replacement.filter(|(owner,_)|*owner==node) {source} else {let Some(source)=external.get(&node) else {continue;};source.as_str()};
            std::borrow::Cow::Borrowed(source)
        } else {
            if let Some(meter)=meter.as_deref_mut() {meter.work(entry.children.len().saturating_mul(2))?;}
            let mut length=Some(0usize);
            for &child in &entry.children {if let Some(crate::html::Node{kind:NodeKind::Text(text) | NodeKind::Cdata(text),..})=doc.nodes.get(child) {length=length.and_then(|n|n.checked_add(text.len()));}}
            let Some(length)=length.filter(|&n|n<=doc.stylesheet_limits.sheet_bytes) else {sources.push(SheetCandidate::Error(format!("CSS node {node}: complete inline stylesheet exceeds its byte allowance.")));continue;};
            if let Some(meter)=meter.as_deref_mut() {meter.work(length.max(1).div_ceil(64).saturating_mul(2))?;meter.copies(length)?;}
            let mut source=String::new();
            if source.try_reserve(length).is_err() {sources.push(SheetCandidate::Error(format!("CSS node {node}: stylesheet allocation failed.")));continue;}
            for &child in &entry.children {if let Some(crate::html::Node{kind:NodeKind::Text(text) | NodeKind::Cdata(text),..})=doc.nodes.get(child) {source.push_str(text);}}
            std::borrow::Cow::Owned(source)
        };
        sources.push(SheetCandidate::Source(node,source));
    }
    Ok(sources)
}

fn admit_stylesheets<'a>(doc:&Document,sources:Vec<SheetCandidate<'a>>,deadline:Option<Instant>) -> Result<(Vec<(usize,std::borrow::Cow<'a,str>)>,Vec<String>,StylesheetUsage),String> {
    let mut accepted=Vec::new();let mut errors=Vec::new();let mut usage=StylesheetUsage::default();
    for candidate in sources {
        check_css_deadline(deadline)?;
        let (node,source)=match candidate {SheetCandidate::Source(node,source)=>(node,source),SheetCandidate::Error(error)=>{errors.push(error);continue;}};
        match doc.stylesheet_limits.accept(&source,usage) {
            Ok(next)=>{usage=next;accepted.push((node,source));},
            Err(error)=>errors.push(format!("CSS node {node}: {error}")),
        }
    }
    check_css_deadline(deadline)?;
    Ok((accepted,errors,usage))
}
fn accepted_stylesheets_with<'a>(doc:&'a Document,external:&'a HashMap<usize,String>,replacement:Option<(usize,&'a str)>) -> (Vec<(usize,std::borrow::Cow<'a,str>)>,Vec<String>,StylesheetUsage) {
    let sources = stylesheet_sources_with(doc,external,replacement,doc.media_environment,None).expect("unbudgeted stylesheet source collection");
    admit_stylesheets(doc,sources,None).expect("unbudgeted stylesheet admission")
}
pub(crate) fn accepted_stylesheets<'a>(doc:&'a Document,external:&'a HashMap<usize,String>)->(Vec<(usize,std::borrow::Cow<'a,str>)>,Vec<String>,StylesheetUsage) {accepted_stylesheets_with(doc,external,None)}
pub fn check_stylesheet_candidate(doc:&Document,external:&HashMap<usize,String>,node:usize,source:&str)->Result<StylesheetUsage,String> {
    let (accepted,errors,usage)=accepted_stylesheets_with(doc,external,Some((node,source)));
    if accepted.iter().any(|(owner,_)|*owner==node) {return Ok(usage);}
    let prefix=format!("CSS node {node}:");
    Err(errors.into_iter().find(|error|error.starts_with(&prefix)).unwrap_or_else(||"Stylesheet is not active in the current connected document.".into()))
}
pub(crate) fn document_order(doc:&Document)->Vec<usize> {
    let mut order=Vec::new();let mut seen=vec![false;doc.nodes.len()];let mut stack=if doc.nodes.is_empty(){Vec::new()}else{vec![0]};
    while let Some(node)=stack.pop(){if node>=seen.len()||seen[node]{continue;}seen[node]=true;order.push(node);stack.extend(doc.nodes[node].children.iter().rev().copied().filter(|&child|child!=0));}order
}
pub(crate) fn inline_stylesheet(doc:&Document,node:usize)->Result<String,String> {
    let mut source=String::new();
    for &child in &doc.nodes[node].children {if let Some(crate::html::Node{kind:NodeKind::Text(text) | NodeKind::Cdata(text),..})=doc.nodes.get(child) {
        let length=source.len().checked_add(text.len()).ok_or("Stylesheet text length overflow.")?;
        if length>doc.stylesheet_limits.sheet_bytes {return Err("Complete inline stylesheet exceeds its byte allowance.".into());}
        source.try_reserve(text.len()).map_err(|_|"Inline stylesheet allocation failed.")?;source.push_str(text);
    }}Ok(source)
}
pub fn stylesheet_usage(doc:&Document,external:&HashMap<usize,String>)->StylesheetUsage {accepted_stylesheets(doc,external).2}
pub fn stylesheet_diagnostics(doc:&Document,external:&HashMap<usize,String>)->Vec<String> {accepted_stylesheets(doc,external).1}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Auto,
    Px(f32),
    Percent(f32),
    Em(f32),
    Rem(f32),
    Calc(CalculatedLength),
}

impl Length {
    pub fn has_percentage(self)->bool{matches!(self,Self::Percent(_))||matches!(self,Self::Calc(value)if value.percentage)}
    pub fn resolve(self, reference: f32, font: f32, root_font: f32) -> Option<f32> {
        let value = match self {
            Self::Auto => return None,
            Self::Px(value) => value,
            Self::Percent(value) => reference * value / 100.0,
            Self::Em(value) => font * value,
            Self::Rem(value) => root_font * value,
            Self::Calc(value)=>value.resolve(reference,font,root_font)?.clamp(-100_000.0,100_000.0)as f32,
        };
        Some(value.clamp(-100_000.0, 100_000.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    None,
    Block,
    Inline,
    InlineBlock,
    InlineFlex,
    Flex,
    Grid,
    Table,
    TableRowGroup,
    TableRow,
    TableCell,
}

impl Display {
    pub fn flex_container(self)->bool{matches!(self,Self::Flex|Self::InlineFlex)}
    pub fn atomic_inline(self)->bool{matches!(self,Self::InlineBlock|Self::InlineFlex)}
    pub fn block_level(self) -> bool {
        matches!(
            self,
            Self::Block
                | Self::Flex
                | Self::Grid
                | Self::Table
                | Self::TableRowGroup
                | Self::TableRow
                | Self::TableCell
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Static,
    Relative,
    Absolute,
    Fixed,
    /// Computed sticky keyword; scroll-dependent clamping is not implemented.
    Sticky,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexDirection {
    Row,
    RowReverse,
    Column,
    ColumnReverse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexPack {
    Start,
    End,
    LogicalStart,
    LogicalEnd,
    Left,
    Right,
    Center,
    Between,
    Around,
    Evenly,
    Stretch,
    Safe(FlexContentPosition),
    Unsafe(FlexContentPosition),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexContentPosition { Start, End, FlexStart, FlexEnd, Center, Left, Right }

impl FlexPack {
    pub(crate) fn explicit_overflow(self) -> bool {
        matches!(self, Self::Safe(_) | Self::Unsafe(_))
    }

    /// `reverse` says that the flex start is the end of the container. For a
    /// horizontal axis `across` says whether the container is written from
    /// right to left.
    pub(crate) fn for_axis(self, reverse: bool, free: f64, across: Option<bool>) -> Self {
        let pack = match self {
            // Safe overflow resolves to the flex edge before physical positions
            // acquire their logical-start fallback on nonhorizontal axes.
            Self::Safe(_) if free < 0.0 => return Self::Start,
            Self::Safe(position) | Self::Unsafe(position) => match position {
                FlexContentPosition::Start => Self::LogicalStart,
                FlexContentPosition::End => Self::LogicalEnd,
                FlexContentPosition::FlexStart => Self::Start,
                FlexContentPosition::FlexEnd => Self::End,
                FlexContentPosition::Center => Self::Center,
                FlexContentPosition::Left => Self::Left,
                FlexContentPosition::Right => Self::Right,
            },
            other => other,
        };
        let pack = match pack {
            Self::Left if across == Some(true) => Self::LogicalEnd,
            Self::Right if across == Some(false) => Self::LogicalEnd,
            Self::Left | Self::Right => Self::LogicalStart,
            other => other,
        };
        match pack {
            Self::LogicalStart if reverse => Self::End,
            Self::LogicalEnd if reverse => Self::Start,
            other => other,
        }
    }

}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexAlign {
    Baseline,
    Stretch,
    Start,
    End,
    LogicalStart,
    LogicalEnd,
    SelfStart,
    SelfEnd,
    Center,
    Safe(FlexPosition),
    Unsafe(FlexPosition),
}

/// Positional alignment retains the explicit overflow mode in computed style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexPosition { Start, End, SelfStart, SelfEnd, FlexStart, FlexEnd, Center, Normal }

impl FlexPosition {
    fn alignment(self) -> FlexAlign {
        match self {
            Self::Start => FlexAlign::LogicalStart, Self::End => FlexAlign::LogicalEnd,
            Self::SelfStart => FlexAlign::SelfStart, Self::SelfEnd => FlexAlign::SelfEnd,
            Self::FlexStart => FlexAlign::Start, Self::FlexEnd => FlexAlign::End,
            Self::Center => FlexAlign::Center, Self::Normal => FlexAlign::Stretch,
        }
    }
}

impl FlexAlign {
    pub(crate) fn unpack(self) -> (Self, bool) {
        match self {
            Self::Safe(position) => (position.alignment(), true),
            Self::Unsafe(position) => (position.alignment(), false),
            other => (other, false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Inherited tab intervals: numbers retain their space-metric multiplier;
/// lengths are computed to CSS pixels before inheritance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabSize { Spaces(f32), Length(Length) }

pub(crate) fn whitespace_components(space: WhiteSpace) -> (&'static str, &'static str) {
    (text_values::collapse_name(space), text_values::wrap_name(space))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhiteSpace {
    Normal,
    NoWrap,
    Pre,
    PreWrap,
    BreakSpaces,
    BreakSpacesNoWrap,
    PreLine,
    PreLineNoWrap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectFit {
    Fill,
    Contain,
    Cover,
    None,
    ScaleDown,
    ContainScaleDown,
    CoverScaleDown,
}
impl ObjectFit {
    pub(crate) const fn text(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Contain => "contain",
            Self::Cover => "cover",
            Self::None => "none",
            Self::ScaleDown => "scale-down",
            Self::ContainScaleDown => "contain scale-down",
            Self::CoverScaleDown => "cover scale-down",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageRendering {
    Auto,
    Smooth,
    HighQuality,
    CrispEdges,
    Pixelated,
}
impl ImageRendering {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Smooth => "smooth",
            Self::HighQuality => "high-quality",
            Self::CrispEdges => "crisp-edges",
            Self::Pixelated => "pixelated",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectPosition {
    pub fraction: f32,
    pub offset: Length,
}

impl ObjectPosition {
    const START: Self = Self {
        fraction: 0.0,
        offset: Length::Px(0.0),
    };
    const CENTER: Self = Self {
        fraction: 0.5,
        offset: Length::Px(0.0),
    };
}

/// One supported background layer, with its winning declaration's base owner.
/// A style attribute has no stylesheet owner and resolves against the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundImage {
    pub url: String,
    pub stylesheet: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BackgroundSize {
    Auto,
    Contain,
    Cover,
    /// Computed lengths, retained percentages and intrinsic auto axes.
    Dimensions([Length; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListStyle {
    Disc,
    Circle,
    Square,
    Decimal,
    DecimalLeadingZero,
    LowerAlpha,
    LowerLatin,
    UpperAlpha,
    UpperLatin,
    LowerRoman,
    UpperRoman,
    None,
}

#[derive(Clone, Copy, Debug)]
pub enum LineHeight {
    Normal,
    Factor(f32),
    Length(Length),
}

#[derive(Clone, Debug)]
pub struct Style {
    pub display: Display,
    /// Empty block ::before with a supported top padding, resolved in layout.
    pub before_block_padding_top: Option<Length>,
    pub(crate) display_alias:Option<&'static str>,
    pub(crate) skip_contents: bool,
    pub position: Position,
    /// A non-none identity translation still establishes a containing block.
    pub transform: Transform,
    pub(crate) translate: Transform,
    /// Computed physical axes; scrollbars and scroll APIs are separate.
    pub overflow: Overflow,
    pub visible:bool,
    pub(crate) pointer_events:PointerEvents,
    pub(crate) z_index:Option<std::sync::Arc<z_index::Value>>,
    pub(crate) order: order::Value,
    /// Physical offsets: top, right, bottom, left.
    pub inset: [Length; 4],
    pub color: u32,
    pub(crate) svg_paint:Option<std::sync::Arc<crate::image::SvgPaint>>,
    pub(crate) svg_paint_known:bool,
    /// Computed scalar. Ordinary HTML paint groups composite after descendants.
    pub opacity: f64,
    pub background: Option<u32>,
    /// Retain currentColor through explicit inheritance; background holds the
    /// used opaque color after this element's foreground cascade finishes.
    pub background_current_color: bool,
    /// None retains an unsupported or resource-refused clip winner.
    pub background_clip: Option<BackgroundClip>,
    /// None retains an unavailable positioning-area winner.
    pub background_origin: Option<BackgroundOrigin>,
    pub background_image: Option<BackgroundImage>,
    /// Repeat the single background layer along the horizontal/vertical axes.
    pub background_repeat: [bool; 2],
    pub background_position: [ObjectPosition; 2],
    pub background_size: BackgroundSize,
    pub object_fit: ObjectFit,
    pub image_rendering: ImageRendering,
    pub object_position: [ObjectPosition; 2],
    pub font_size: f32,
    pub root_font_size: f32,
    pub font_families: Vec<String>,
    pub font_weight: u16,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub(crate) font_choice: FontChoice,
    /// Nothing if both properties are "normal".
    pub(crate) font_settings: Option<std::sync::Arc<FontSettings>>,
    pub(crate) math: MathStyle,
    pub align: Align,
    pub legacy_align: Option<Align>,
    /// Alignment to the start (false) or the end (true) of a line. `align`
    /// has its side for the direction of this element.
    pub(crate) align_end: Option<bool>,
    pub(crate) direction_scope: DirectionScope,
    pub line_height: LineHeight,
    // Availability of inherited computed lengths, before their font provenance is lost.
    pub line_height_known: bool,
    pub white_space: WhiteSpace,
    pub overflow_wrap: OverflowWrap,
    pub word_break: WordBreak,
    pub line_break: LineBreak,
    pub hyphens: Hyphens,
    pub tab_size: TabSize,
    pub tab_size_known: bool,
    pub list_style: ListStyle,
    pub(crate) text_indent: TextIndent,
    pub(crate) text_indent_known: bool,
    pub(crate) word_spacing: Length,
    pub(crate) word_spacing_known: bool,
    pub(crate) letter_spacing: Length,
    pub(crate) letter_spacing_known: bool,
    pub(crate) spacing_rtl: bool,
    /// The name that fonts have for the language of the text.
    pub(crate) language: Option<crate::text_language::Tag>,
    pub margin: [Length; 4],
    pub scroll_margin: [Length; 4],
    pub scroll_padding: [Length; 4],
    pub padding: [Length; 4],
    pub border_width: [Length; 4],
    pub border_color: [Option<u32>; 4],
    /// Border-only straight alpha. Other CSS color consumers remain opaque.
    pub border_alpha: [u8; 4],
    pub border_solid: [bool; 4],
    /// Clockwise from top-left. None preserves an unsupported winning radius.
    /// The current paint consumer admits equal circular absolute values only.
    pub border_radius: [Option<Length>; 4],
    pub width: Length,
    pub max_width: Option<Length>,
    pub height: Length,
    pub min_width: Length,
    pub min_height: Length,
    pub max_height: Option<Length>,
    pub border_box: bool,
    pub flex_direction: FlexDirection,
    pub flex_wrap: bool,
    pub flex_wrap_reverse: bool,
    pub justify_content: FlexPack,
    pub align_content: FlexPack,
    pub align_items: FlexAlign,
    pub align_self: Option<FlexAlign>,
    pub justify_items: Justify,
    pub justify_self: Justify,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_basis: Length,
    /// Row gap, column gap; percentages use the respective content-box axis.
    pub gap: [Length; 2],
    pub grid_columns: GridColumns,
    pub(crate) grid_column: [grid_tracks::GridLine; 2],
    pub grid_auto_stretch: bool,
    pub border_spacing: [Length; 2],
    /// Inherited physical caption placement; false is the initial top side.
    pub(crate) caption_bottom: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            display: Display::Inline,
            before_block_padding_top: None,
            display_alias:None,
            skip_contents: false,
            position: Position::Static,
            transform: Transform::None,
            translate: Transform::None,
            overflow: Overflow::default(),
            visible:true,pointer_events:PointerEvents::Auto,z_index:None,
            order: order::Value::default(),
            inset: [Length::Auto; 4],
            color: INITIAL_COLOR,
            svg_paint:None,svg_paint_known:true,
            opacity: 1.0,
            background: None,
            background_current_color: false,
            background_clip: Some(BackgroundClip::BorderBox),
            background_origin: Some(BackgroundOrigin::PaddingBox),
            background_image: None,
            background_repeat: [true; 2],
            background_position: [ObjectPosition::START; 2],
            background_size: BackgroundSize::Auto,
            object_fit: ObjectFit::Fill,
            image_rendering: ImageRendering::Auto,
            object_position: [ObjectPosition::CENTER; 2],
            font_size: INITIAL_FONT_SIZE,
            root_font_size: INITIAL_FONT_SIZE,
            font_families: vec!["serif".into()],
            font_weight: 400,
            bold: false,
            italic: false,
            underline: false,
            font_choice: FontChoice::default(),
            font_settings: None,
            math: MathStyle::default(),
            align: Align::Left,
            legacy_align: None,
            align_end: Some(false),
            direction_scope: DirectionScope::Normal,
            line_height: LineHeight::Normal,
            line_height_known: true,
            white_space: WhiteSpace::Normal,
            overflow_wrap: OverflowWrap::Normal,
            word_break: WordBreak::Normal,
            line_break: LineBreak::Auto,
            hyphens: Hyphens::Manual,
            tab_size: TabSize::Spaces(8.0),
            tab_size_known: true,
            list_style: ListStyle::Disc,
            text_indent: TextIndent::default(),
            text_indent_known: true,
            word_spacing: Length::Px(0.0),
            word_spacing_known: true,
            letter_spacing: Length::Px(0.0),
            letter_spacing_known: true,
            spacing_rtl: false,
            language: None,
            margin: [Length::Px(0.0); 4],
            scroll_margin: [Length::Px(0.0); 4],
            scroll_padding: [Length::Auto; 4],
            padding: [Length::Px(0.0); 4],
            border_width: [Length::Px(3.0); 4],
            border_color: [None; 4],
            border_alpha: [255; 4],
            border_solid: [false; 4],
            border_radius: [Some(Length::Px(0.0)); 4],
            width: Length::Auto,
            max_width: None,
            height: Length::Auto,
            min_width: Length::Auto,
            min_height: Length::Auto,
            max_height: None,
            border_box: false,
            flex_direction: FlexDirection::Row,
            flex_wrap: false,
            flex_wrap_reverse: false,
            justify_content: FlexPack::Start,
            align_content: FlexPack::Stretch,
            align_items: FlexAlign::Stretch,
            align_self: None,
            justify_items: Justify::Normal,
            justify_self: Justify::Auto,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: Length::Auto,
            gap: [Length::Px(0.0); 2],
            grid_columns: GridColumns::default(),
            grid_column: [grid_tracks::GridLine::Auto; 2],
            grid_auto_stretch: true,
            border_spacing: [Length::Px(2.0); 2],
            caption_bottom: false,
        }
    }
}

impl Style {
    pub(crate) fn circular_radius(&self) -> Option<f32> {
        radius::uniform(self.border_radius)
    }

    pub(crate) fn inherited(parent: &Self) -> Self {
        Self {
            visible:parent.visible,pointer_events:parent.pointer_events,
            color: parent.color,
            svg_paint:parent.svg_paint.clone(),svg_paint_known:parent.svg_paint_known,
            image_rendering: parent.image_rendering,
            font_size: parent.font_size,
            root_font_size: parent.root_font_size,
            font_families: parent.font_families.clone(),
            font_weight: parent.font_weight,
            bold: parent.bold,
            italic: parent.italic,
            underline: parent.underline,
            font_choice: parent.font_choice,
            font_settings: parent.font_settings.clone(),
            math: parent.math,
            align: parent.align,
            legacy_align: parent.legacy_align,
            align_end: parent.align_end,
            direction_scope: DirectionScope::Normal,
            line_height: parent.line_height,
            line_height_known: parent.line_height_known,
            white_space: parent.white_space,
            overflow_wrap: parent.overflow_wrap,
            word_break: parent.word_break,
            line_break: parent.line_break,
            hyphens: parent.hyphens,
            tab_size: parent.tab_size,
            tab_size_known: parent.tab_size_known,
            list_style: parent.list_style,
            text_indent: TextIndent::inherited(parent),
            text_indent_known: parent.text_indent_known,
            word_spacing: word_spacing::inherited(parent),
            word_spacing_known: parent.word_spacing_known,
            letter_spacing: letter_spacing::inherited(parent),
            letter_spacing_known: parent.letter_spacing_known,
            border_spacing: parent.border_spacing,
            caption_bottom: parent.caption_bottom,
            spacing_rtl: parent.spacing_rtl,
            language: parent.language,
            ..Self::default()
        }
    }
}

#[cfg(test)]
fn object_position(value: &str) -> Option<[ObjectPosition; 2]> {
    image_placement::position(value, false)
}

#[derive(Debug)]
struct Declaration {
    name: String,
    value: String,
    important: bool,
    stylesheet: Option<usize>,
}

#[derive(Debug)]
struct Compound {
    universal: bool,
    tag: Option<String>,
    ids: Vec<String>,
    classes: Vec<String>,
    attributes: Vec<AttributeSelector>,
    root: bool,
    scope: bool,
    checked: bool,
    focus:bool,
    focus_within:bool,
    hover:bool,
    target: bool,
    disabled: bool,
    negations: Vec<Vec<Selector>>,
    groups: Vec<Vec<Selector>>,
    relational: Vec<Vec<Selector>>,
    structural:Vec<structural::Predicate>,
}

#[derive(Debug)]
struct AttributeSelector {
    name: String,
    // The authored case, kept only when it differs. Elements outside the HTML
    // namespace compare it exactly.
    cased: Option<String>,
    value: Option<String>,
    operator: AttributeOperator,
    ascii_insensitive: bool,
    substring_prefix: Vec<usize>,
}
#[derive(Clone,Copy,Debug)]
enum AttributeOperator {Exact,Token,Dash,Prefix,Suffix,Substring}

#[path="css_attribute_substrings.rs"]
mod attribute_substrings;

#[derive(Clone, Copy, Debug)]
enum Relation {
    Descendant,
    Child,
    AdjacentSibling,
    GeneralSibling,
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum SelectorTarget { Element, Before, After }

#[derive(Debug)]
struct Selector {
    target: SelectorTarget,
    parts: Vec<Compound>,
    relations: Vec<Relation>,
    specificity: (u16, u16, u16),
    relative: Option<Relation>,
}

impl Selector{fn depends_on_hover(&self)->bool{self.target==SelectorTarget::Element&&self.parts.iter().any(|p|p.hover||p.negations.iter().chain(&p.groups).chain(&p.relational).flatten().any(Selector::depends_on_hover))}}

struct Rule {
    layer: usize,
    selectors: Vec<Selector>,
    declarations: Vec<Declaration>,
    /// The typed value of each declaration, once the sheet is prepared.
    typed: Vec<typed_values::Typed>,
}

pub fn compute(doc: &Document, external: &HashMap<usize, String>) -> Vec<Style> {
    compute_with_state(doc, external, None)
}

/// DOM queries use the same selector grammar as styles. Candidates are supplied
/// in connected document order by the DOM bridge, excluding the query root.
/// Every traversal shares the caller's remaining job budget.
#[cfg(test)]
pub fn query_first(
    doc: &Document,
    source: &str,
    candidates: &[usize],
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
    budget: &mut usize,
) -> Result<Option<usize>, String> {
    let mut copy_budget=usize::MAX;
    query_matches(doc, source, candidates, checked, budget, true,usize::MAX,None,&mut copy_budget)
        .map(|matches| matches.first().copied())
}

/// Match the supported selector grammar in candidate order, once per candidate.
/// Test convenience entry; production callers supply their retained allowance.
#[cfg(test)]
pub fn query_all(
    doc: &Document,
    source: &str,
    candidates: &[usize],
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
    budget: &mut usize,
) -> Result<Vec<usize>, String> {
    let mut copy_budget=usize::MAX;
    query_all_with_storage(doc,source,candidates,checked,budget,usize::MAX,None,&mut copy_budget)
}

/// Result backing is fallibly admitted against the caller's current storage.
/// The caller retains responsibility for charging the returned capacity and
/// atomically publishing its registry record.
#[cfg(test)]
pub fn query_all_with_storage(
    doc:&Document,source:&str,candidates:&[usize],checked:Option<&dyn Fn(usize)->Option<bool>>,
    budget:&mut usize,result_bytes:usize,result_limit:Option<usize>,copy_budget:&mut usize,
)->Result<Vec<usize>,String> {
    query_matches(doc,source,candidates,checked,budget,false,result_bytes,result_limit,copy_budget)
}

/// No author callbacks run here. The caller owns a byte-admitted candidate
/// vector and checked topology; compaction reuses that backing for the result.
#[cfg(test)]
pub fn query_with_topology(
    doc:&Document,source:&str,candidates:Vec<usize>,checked:Option<&dyn Fn(usize)->Option<bool>>,
    budget:&mut usize,parents:&[Option<usize>],sibling_slots:&[usize],first_only:bool,copy_budget:&mut usize,
)->Result<Vec<usize>,String> {
    query_scoped_with_topology(doc,source,candidates,checked,budget,parents,sibling_slots,first_only,copy_budget,None)
}

/// The query receiver is fixed before matching, including matches/closest.
/// Descendant candidate filtering never replaces the receiver's scope identity.
pub fn query_scoped_with_topology(
    doc:&Document,source:&str,mut candidates:Vec<usize>,checked:Option<&dyn Fn(usize)->Option<bool>>,
    budget:&mut usize,parents:&[Option<usize>],sibling_slots:&[usize],first_only:bool,copy_budget:&mut usize,
    scope:Option<usize>,
)->Result<Vec<usize>,String> {
    if source.len()>MAX_SELECTOR_BYTES*16{return Err("Selector query exceeds 8 KiB.".into());}
    let (group_work, group_storage)=selector_groups::query_cost(source);
    let storage=structural::query_cost(source).max(group_storage);
    let syntax_work=group_work.max(if storage==0{0}else{source.len().saturating_mul(4)});
    if syntax_work>*budget{*budget=0;return Err("DOM selector syntax work allowance exhausted.".into());}
    *budget-=syntax_work;
    if storage>*copy_budget{*copy_budget=0;return Err("DOM selector syntax copy allowance exhausted.".into());}
    *copy_budget-=storage;
    let selectors=parse_selector_list(source,false).ok_or("Invalid selector or selector syntax outside the supported subset.")?;
    // Detached leaves and parked inert slots can extend the document arena
    // without participating in the checked connected topology. Per-node
    // lookups treat their missing parent/sibling metadata as absent ancestry.
    let context=MatchContext{doc,parents,previous_elements:&[],sibling_slots:Some(sibling_slots),checked,charge_text:true,scope:relational::scope_root(doc,scope),relative_anchor:None};
    let mut kept=0;
    for position in 0..candidates.len() {
        let node=candidates[position];
        if node>=doc.nodes.len(){return Err("Selector candidate identity is unavailable.".into());}
        let matched=selectors.iter().any(|selector|matches_selector(selector,node,&context,budget));
        if *budget==0{return Err("DOM selector work limit reached.".into());}
        if matched {
            if kept!=position {
                let bytes=std::mem::size_of::<usize>();
                if bytes>*copy_budget{*copy_budget=0;return Err("DOM selector result copy work limit reached.".into());}
                *copy_budget-=bytes;candidates[kept]=node;
            }
            kept+=1;if first_only{break;}
        }
    }
    if kept==0{return Ok(Vec::new());}
    candidates.truncate(kept);Ok(candidates)
}

pub fn valid_query_selector(source: &str) -> bool {
    source.len() <= MAX_SELECTOR_BYTES * 16 && parse_selector_list(source, false).is_some()
}

#[cfg(test)]
fn query_matches(
    doc: &Document,
    source: &str,
    candidates: &[usize],
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
    budget: &mut usize,
    first_only: bool,
    result_bytes:usize,
    result_limit:Option<usize>,
    copy_budget:&mut usize,
) -> Result<Vec<usize>, String> {
    if source.len() > MAX_SELECTOR_BYTES * 16 {
        return Err("Selector query exceeds 8 KiB.".into());
    }
    let selectors = parse_selector_list(source, false)
        .ok_or("Invalid selector or selector syntax outside the supported subset.")?;
    let cost = doc.nodes.len().saturating_mul(3);
    if cost > *budget {
        *budget = 0;
        return Err("DOM selector work limit reached.".into());
    }
    *budget -= cost;
    let mut parents = vec![None; doc.nodes.len()];
    let mut previous_elements = vec![None; doc.nodes.len()];
    for (parent, node) in doc.nodes.iter().enumerate() {
        let mut previous = None;
        for &child in &node.children {
            if child != 0 && child < parents.len() && parents[child].is_none() {
                parents[child] = Some(parent);
                if matches!(doc.nodes[child].kind, NodeKind::Element { .. }) {
                    previous_elements[child] = previous;
                    previous = Some(child);
                }
            }
        }
    }
    let context = MatchContext {
        doc,
        parents: &parents,
        previous_elements: &previous_elements,
        sibling_slots:None,
        checked,
        charge_text: true,
        scope: relational::scope_root(doc,None),
        relative_anchor: None,
    };
    let mut matched = Vec::new();
    for &node in candidates {
        if selectors
            .iter()
            .any(|selector| matches_selector(selector, node, &context, budget))
        {
            if result_limit.is_some_and(|limit|matched.len()>=limit) {
                return Err(format!("DOM selector result limit reached ({} elements).",result_limit.unwrap()));
            }
            if matched.len()==matched.capacity() {
                let before=matched.capacity();let slot=std::mem::size_of::<usize>();
                let available=(result_bytes/slot).saturating_sub(before);
                let growth=before.max(4).min(available);
                if growth==0{return Err("DOM retained selector result allowance exhausted.".into());}
                let mut next=Vec::new();next.try_reserve_exact(before.checked_add(growth).ok_or("Selector result capacity overflow.")?).map_err(|_|"Could not reserve selector result storage.")?;
                if next.capacity()>result_bytes/slot{return Err("DOM retained selector result allocation exceeds allowance.".into());}
                // Admit movement before publishing the replacement. Work is
                // cumulative; a refusal leaves no partial snapshot exposed.
                if matched.len()>*budget{*budget=0;return Err("DOM selector work limit reached.".into());}
                *budget-=matched.len();
                let bytes=matched.len()*slot;
                if bytes>*copy_budget{*copy_budget=0;return Err("DOM selector result copy work limit reached.".into());}
                *copy_budget-=bytes;next.append(&mut matched);matched=next;
            }
            matched.push(node);
            if first_only {
                return Ok(matched);
            }
        }
        if *budget == 0 {
            return Err("DOM selector work limit reached.".into());
        }
    }
    Ok(matched)
}

// Form controls can have live checkedness different from their original HTML.
// Returning None leaves an element's initial checked/selected attribute in use.
pub fn compute_with_state(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
) -> Vec<Style> {
    compute_with_environment(doc,external,checked,doc.media_environment)
}

pub(crate) fn compute_with_environment(
    doc: &Document,
    external: &HashMap<usize,String>,
    checked: Option<&dyn Fn(usize)->Option<bool>>,
    environment: Option<MediaEnvironment>,
) -> Vec<Style> {
    let output = compute_with_environment_and_properties(doc, external, checked, environment);
    output.styles.into_iter().map(std::sync::Arc::unwrap_or_clone).collect()
}

pub(crate) fn compute_with_environment_and_properties(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
    environment: Option<MediaEnvironment>,
) -> CascadeOutput {
    // Only an explicitly supplied script budget makes the shared core fallible.
    compute_cascade(doc, external, checked, environment, None, None, None, false).expect("unbudgeted CSS cascade")
}

pub(crate) fn compute_with_environment_and_properties_budgeted(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
    environment: Option<MediaEnvironment>,
    budget: &mut CssBudget<'_>,
) -> Result<CascadeOutput, String> {
    compute_cascade(doc, external, checked, environment, Some(budget), None, None, false)
}

/// Preserve the established layout allowance while reserving the additional
/// transform/opacity parser, cascade and snapshot work before it runs.
pub(crate) fn compute_with_environment_and_properties_transform_budgeted(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
    environment: Option<MediaEnvironment>,
    budget: &mut CssBudget<'_>,
) -> Result<CascadeOutput, String> {
    compute_cascade(doc, external, checked, environment, None, Some(budget), None, false)
}

pub(crate) fn compute_with_environment_and_properties_cached(
    doc: &Document, external: &HashMap<usize,String>, checked: Option<&dyn Fn(usize)->Option<bool>>,
    environment: Option<MediaEnvironment>, cache: Option<&StylesheetCache>,
) -> CascadeOutput {
    compute_cascade(doc,external,checked,environment,None,None,cache,true).expect("unbudgeted cached CSS cascade")
}

pub(crate) fn compute_with_environment_and_properties_budgeted_cached(
    doc: &Document, external: &HashMap<usize,String>, checked: Option<&dyn Fn(usize)->Option<bool>>,
    environment: Option<MediaEnvironment>, budget: &mut CssBudget<'_>, cache: Option<&StylesheetCache>,
) -> Result<CascadeOutput,String> {
    compute_cascade(doc,external,checked,environment,Some(budget),None,cache,true)
}

pub(crate) fn compute_with_environment_and_properties_transform_budgeted_cached(
    doc: &Document, external: &HashMap<usize,String>, checked: Option<&dyn Fn(usize)->Option<bool>>,
    environment: Option<MediaEnvironment>, budget: &mut CssBudget<'_>, cache: Option<&StylesheetCache>,
) -> Result<CascadeOutput,String> {
    compute_cascade(doc,external,checked,environment,None,Some(budget),cache,true)
}

fn reserve_transform_storage(
    nodes: usize, known: &mut Vec<bool>, meter: Option<&mut CssBudget<'_>>,
) -> Result<(), String> {
    if !known.is_empty() { return Ok(()); }
    if let Some(meter) = meter {
        meter.work(nodes)?;
        meter.copies(nodes.saturating_mul(std::mem::size_of::<Option<Transform>>() + std::mem::size_of::<bool>()))?;
    }
    known.try_reserve_exact(nodes).map_err(|_| "Transform certainty storage reservation failed.")?;
    known.resize(nodes, true);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn compute_cascade(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn Fn(usize) -> Option<bool>>,
    environment: Option<MediaEnvironment>,
    mut meter: Option<&mut CssBudget<'_>>,
    mut transform_meter: Option<&mut CssBudget<'_>>,
    previous_sheets: Option<&StylesheetCache>,
    retain_sheets: bool,
) -> Result<CascadeOutput, String> {
    if let Some(meter) = meter.as_deref_mut() {
        meter.document_structure(doc)?;
    }
    let mut parents = vec![None; doc.nodes.len()];
    let mut previous_elements = vec![None; doc.nodes.len()];
    for (parent, node) in doc.nodes.iter().enumerate() {
        let mut previous = None;
        for &child in &node.children {
            if child != 0 && child < parents.len() && parents[child].is_none() {
                parents[child] = Some(parent);
                if matches!(doc.nodes[child].kind, NodeKind::Element { .. }) {
                    previous_elements[child] = previous;
                    previous = Some(child);
                }
            }
        }
    }
    let match_context = MatchContext {
        doc,
        parents: &parents,
        previous_elements: &previous_elements,
        sibling_slots:None,
        checked,
        charge_text: meter.is_some(),
        scope: relational::scope_root(doc,None),
        relative_anchor: None,
    };
    // Script moves preserve arena identity, so a parent can have a later arena
    // index than its child. Visit the connected physical tree in preorder for
    // inheritance and stylesheet order. Retained detached nodes keep defaults.
    let mut order = Vec::new();
    let mut visited = vec![false; doc.nodes.len()];
    let mut stack = if doc.nodes.is_empty() {
        Vec::new()
    } else {
        vec![0]
    };
    while let Some(index) = stack.pop() {
        if index >= doc.nodes.len() || visited[index] {
            continue;
        }
        visited[index] = true;
        order.push(index);
        stack.extend(
            doc.nodes[index]
                .children
                .iter()
                .rev()
                .copied()
                .filter(|&child| child != 0 && parents.get(child) == Some(&Some(index))),
        );
    }
    // Inert content does not supply stylesheets or change the live document's
    // root font size, even when its children were created before their parent.
    let mut inert = vec![false; doc.nodes.len()];
    for &index in &order {
        if let Some(parent) = parents[index] {
            inert[index] = inert[parent]
                || match crate::html::html_name(&doc.nodes[parent]) {
                    "template" | "iframe" | "object" => !doc.ordinary_templates.contains(&parent),
                    "noscript" => doc.scripting_enabled,
                    _ => false,
                };
        }
    }
    let prepared = stylesheet_cache::prepare(doc,external,environment,previous_sheets,retain_sheets,
        meter.as_deref_mut(),transform_meter.as_deref_mut())?;
    let rules = prepared.rules();
    let has_transform_rules = prepared.has_transform;

    let mut computed = vec![std::sync::Arc::new(Style::default()); doc.nodes.len()];
    let mut shared = shared_styles::Shared::new(doc.nodes.len());
    let mut matched: Vec<shared_styles::Match> = Vec::new();
    let mut variables = vec![custom_properties::Variables::default(); doc.nodes.len()];
    let mut eligible = vec![false; doc.nodes.len()];
    let mut complete = true;
    let mut overflow_known = vec![[true; 2]; doc.nodes.len()];
    let mut position_known = vec![true; doc.nodes.len()];
    let mut canvas_foregrounds = HashMap::new();
    let mut svg_geometry = HashMap::new();
    let mut touch_actions: HashMap<usize, Option<TouchAction>> = HashMap::new();
    let mut font_sizes: HashMap<usize, Option<f32>> = HashMap::new();
    // Default opacity 1 requires no retained per-node allocation. A None entry
    // records an indeterminate winner rather than fabricating that default.
    let mut opacities: HashMap<usize, Option<f64>> = HashMap::new();
    let mut math_places: HashMap<usize, mathml::Place> = HashMap::new();
    let mut individual_translates: HashMap<usize, Option<Transform>> = HashMap::new();
    let mut transform_known = Vec::new();
    if has_transform_rules {
        if transform_meter.is_some() {
            reserve_transform_storage(doc.nodes.len(), &mut transform_known, transform_meter.as_deref_mut())?;
        } else {
            reserve_transform_storage(doc.nodes.len(), &mut transform_known, meter.as_deref_mut())?;
        }
    }
    let mut variable_budget = custom_properties::Budget::default();
    let mut font_cache = font_values::LiteralCache::default();
    // Paint has no independent count/scratch ceiling: supplied CSS job budgets,
    // checked allocation, and the existing image/cache allowances govern it.
    let mut paint_budget=custom_properties::Budget::with_remaining(usize::MAX,usize::MAX);
    let paint_needed=svg_paint::needed(doc,&order,&parents,&inert,meter.as_deref_mut(),transform_meter.as_deref_mut())?;
    let mut budget = MAX_MATCH_STEPS;
    let mut root_font_size = INITIAL_FONT_SIZE;
    let mut root_font_known = true;
    // Script geometry may only charge transform work. Keep ordinary selector
    // matching interruptible even when there is no transform to charge.
    for (position, &index) in order.iter().enumerate() {
        if position % 64 == 0 {
            if let Some(budget) = transform_meter.as_deref() { budget.check_execution()?; }
        }
        let node = &doc.nodes[index];
        if let Some(meter) = meter.as_deref_mut() {
            if let Some(parent) = parents[index].and_then(|parent| computed.get(parent)) { meter.parent(parent)?; }
        }
        let parent = parents[index]
            .and_then(|parent| computed.get(parent))
            .cloned()
            .unwrap_or_default();
        let has_element_parent = parents[index].is_some_and(|parent| {
            let node = &doc.nodes[parent];
            matches!(&node.kind, NodeKind::Element { tag, .. }
                if !(node.namespace == crate::html::Namespace::None
                    && (parent == 0 || matches!(tag.as_str(), "#document" | "#fragment"))))
        });
        let inherited_variables = parents[index].and_then(|parent|variables.get(parent)).cloned().unwrap_or_default();
        let parent_overflow_known = parents[index].map_or([true; 2], |parent| overflow_known[parent]);
        let parent_position_known = parents[index].map_or(true, |parent| position_known[parent]);
        let parent_transform_known = parents[index].and_then(|parent| transform_known.get(parent)).copied().unwrap_or(true);
        let parent_opacity_known = parents[index].and_then(|parent| opacities.get(&parent)).is_none_or(Option::is_some);
        variables[index] = inherited_variables.clone();
        if inert[index]
            || doc.scripting_enabled
                && crate::html::html_name(node) == "noscript"
        {
            computed[index] = shared.leaf(parents[index], &parent, true);
            continue;
        }
        // Comments are real DOM leaves with no CSS box or inherited display.
        if node.kind.is_nonrendered_node() {
            computed[index] = shared.leaf(parents[index], &parent, true);
            continue;
        }
        let NodeKind::Element { tag, .. } = &node.kind else {
            computed[index] = shared.leaf(parents[index], &parent, false);
            continue;
        };
        // HTML defaults and presentational hints never apply to MathML.
        static FOREIGN: String = String::new();
        let tag = if node.namespace == crate::html::Namespace::Other { &FOREIGN } else { tag };
        let math_tag = crate::mathml::element(doc, index);
        eligible[index] = true;
        matched.clear();
        let candidates = if let Some(indexed) = prepared.rule_candidates() {
            indexed.for_element(&match_context, index, rules.len(), meter.as_deref_mut())?
        } else { rule_candidates::Candidates::All(0..rules.len()) };
        for (candidate, order) in candidates.enumerate() {
            if candidate % 512 == 0 {
                if let Some(budget) = transform_meter.as_deref() { budget.check_execution()?; }
            }
            if budget == 0 {
                complete = false;
                break;
            }
            let rule = &rules[order];
            let mut rule_budget = budget;
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(1)?;
                rule_budget = rule_budget.min(meter.remaining_work());
            }
            let before = rule_budget;
            let specificity = rule
                .selectors
                .iter()
                .filter(|selector| matches_selector(selector, index, &match_context, &mut rule_budget))
                .map(|selector| selector.specificity)
                .max();
            let before_specificity = rule.selectors.iter()
                .filter(|selector| selector.target==SelectorTarget::Before)
                .filter(|selector| matches_selector_target(selector,index,&match_context,&mut rule_budget,SelectorTarget::Before))
                .map(|selector| selector.specificity).max();
            let spent = before - rule_budget;
            budget -= spent;
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(spent)?;
                if rule_budget == 0 && meter.remaining_work() == 0 { return Err("CSS selector job work limit reached.".into()); }
            }
            if budget == 0 { complete = false; }
            if specificity.is_some() || before_specificity.is_some() {
                matched.push((order, specificity, before_specificity));
            }
        }
        // An earlier element with the same inputs already has the result.
        let inputs = if complete { shared.inputs(doc, &parents, index, paint_needed.get(index) == Some(&true)) } else { None };
        if let Some(origin) = inputs.as_ref().and_then(|inputs| shared.find(inputs, &matched)) {
            shared.origins[index] = origin;
            computed[index] = computed[origin].clone();
            variables[index] = variables[origin].clone();
            overflow_known[index] = overflow_known[origin];
            position_known[index] = position_known[origin];
            if !transform_known.is_empty() { transform_known[index] = transform_known[origin]; }
            if let Some(&size) = font_sizes.get(&origin) {
                if let Some(meter)=meter.as_deref_mut() {meter.font_size(false)?;}
                else if let Some(meter)=transform_meter.as_deref_mut() {meter.font_size(false)?;}
                font_sizes.try_reserve(1).map_err(|_|"Font-size snapshot reservation failed.")?;
                font_sizes.insert(index,size);
            }
            if let Some(&action) = touch_actions.get(&origin) {
                if let Some(meter)=meter.as_deref_mut() {meter.touch_action(false)?;}
                else if let Some(meter)=transform_meter.as_deref_mut() {meter.touch_action(false)?;}
                touch_actions.try_reserve(1).map_err(|_|"Touch-action snapshot reservation failed.")?;
                touch_actions.insert(index,action);
            }
            if let Some(&opacity) = opacities.get(&origin) {
                if let Some(meter) = meter.as_deref_mut() { meter.opacity(false)?; }
                else if let Some(meter) = transform_meter.as_deref_mut() { meter.opacity(false)?; }
                opacities.try_reserve(1).map_err(|_| "Opacity snapshot reservation failed.")?;
                opacities.insert(index, opacity);
            }
            if let Some(&translate) = individual_translates.get(&origin) {
                let copies = 3 * std::mem::size_of::<(usize, Option<Transform>)>();
                if let Some(meter) = transform_meter.as_deref_mut() { meter.copies(copies)?; }
                else if let Some(meter) = meter.as_deref_mut() { meter.copies(copies)?; }
                individual_translates.try_reserve(1).map_err(|_| "Individual translate snapshot reservation failed.")?;
                individual_translates.insert(index, translate);
            }
            continue;
        }
        let mut style = Style::inherited(&parent);
        if !has_element_parent { style.image_rendering = ImageRendering::Auto; }
        style.root_font_size = root_font_size;
        let hidden_until_found = tag != "embed" && doc.is_hidden_until_found(index);
        user_agent(&mut style, tag, doc.attr(index, "href").is_some());
        if let Some(math_tag) = math_tag {
            let owner = parents[index].and_then(|parent| Some((parent, crate::mathml::element(doc, parent)?)));
            let place = previous_elements[index].map_or_else(Default::default, |previous| {
                let place = math_places.get(&previous).copied().unwrap_or_default();
                mathml::Place { index: place.index + 1, prescript: place.prescript
                    || crate::mathml::element(doc, previous) == Some("mprescripts") }
            });
            if owner.is_some() {
                math_places.try_reserve(1).map_err(|_| "MathML child position reservation failed.")?;
                math_places.insert(index, place);
            }
            mathml::defaults(&mut style, &parent, doc, index, math_tag, owner, place);
        }
        // The native face is a UA default. Applying it before the cascade
        // lets a transparent author background reveal the page underneath.
        if node.namespace == crate::html::Namespace::Html
            && (tag == "button" || (tag == "input" && matches!(
                crate::forms::kind(doc, index),
                Some(crate::forms::Kind::Button | crate::forms::Kind::Submit | crate::forms::Kind::Reset)
            )))
        {
            style.background = Some(0xe3edf2);
        }
        if node.namespace == crate::html::Namespace::Html && matches!(tag.as_str(), "details" | "summary") {
            style.display = Display::Block;
        }
        if !hidden_until_found && doc.attr(index, "hidden").is_some() {
            style.display = Display::None;
        }
        style.skip_contents = hidden_until_found;
        if tag == "th" && (parent.align == Align::Left || parent.align_end == Some(false)) {
            style.align = Align::Center;
            style.align_end = None;
        }
        if node.namespace == crate::html::Namespace::Html { style.direction_scope = text_direction::scope(doc, index, tag); }
        // Legacy HTML presentation is a zero-specificity author hint. Apply it
        // before stylesheets and inline declarations so ordinary CSS wins.
        if tag == "font" {
            if let Some(meter) = meter.as_deref_mut() { meter.source(doc.attr(index, "face").map_or(0, str::len))?; }
            if let Some(families) = doc.attr(index, "face").and_then(font_families) {
                style.font_families = families;
            }
        }
        if matches!(
            tag.as_str(),
            "div"
                | "p"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "td"
                | "th"
                | "tr"
                | "thead"
                | "tbody"
                | "tfoot"
        ) {
            match doc
                .attr(index, "align")
                .map(str::trim)
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("left") => {
                    style.align = Align::Left;
                    style.legacy_align = Some(Align::Left);
                    style.align_end = None;
                }
                Some("center") => {
                    style.align = Align::Center;
                    style.legacy_align = Some(Align::Center);
                    style.align_end = None;
                }
                Some("right") => {
                    style.align = Align::Right;
                    style.legacy_align = Some(Align::Right);
                    style.align_end = None;
                }
                _ => {}
            }
        }
        if matches!(tag.as_str(), "table" | "td" | "th") {
            if let Some(width) = doc.attr(index, "width").and_then(html_dimension) {
                style.width = width;
            }
        }
        // https://html.spec.whatwg.org/multipage/rendering.html#the-textarea-element-2
        if tag == "textarea" && doc.attr(index, "wrap").is_some_and(|wrap| wrap.eq_ignore_ascii_case("off")) {
            style.white_space = WhiteSpace::Pre;
        }
        if tag == "table" {
            if let Some(spacing) = doc.attr(index, "cellspacing").and_then(html_pixels) {
                style.border_spacing = [Length::Px(spacing); 2];
            }
            if doc
                .attr(index, "align")
                .is_some_and(|align| align.eq_ignore_ascii_case("center"))
            {
                style.margin[1] = Length::Auto;
                style.margin[3] = Length::Auto;
            }
        }
        if matches!(tag.as_str(), "td" | "th") {
            if doc.attr(index, "nowrap").is_some() {
                style.white_space = WhiteSpace::NoWrap;
            }
            let mut ancestor = parents[index];
            while let Some(node) = ancestor {
                if matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "table")
                {
                    if let Some(padding) = doc.attr(node, "cellpadding").and_then(html_pixels) {
                        style.padding = [Length::Px(padding); 4];
                    }
                    break;
                }
                ancestor = parents[node];
            }
        }
        let mut applicable = Vec::new();
        let mut before_applicable = Vec::new();
        let mut has_transform = false;
        let mut has_direction = false;
        for &(order, specificity, before_specificity) in &matched {
            let rule = &rules[order];
            if let Some(specificity) = specificity {
                if let Some(meter) = meter.as_deref_mut() {
                    meter.work(rule.declarations.len())?;
                    meter.copies(rule.declarations.len().saturating_mul(128))?;
                }
                for (declaration_order, declaration) in rule.declarations.iter().enumerate() {
                    has_transform |= matches!(declaration.name.as_str(), "transform" | "translate");
                    has_direction |= declaration.name == "direction";
                    applicable.push((
                        (
                            declaration.important,
                            false,
                            specificity,
                            order,
                            declaration_order,
                        ),
                        declaration,
                    ));
                }
            }
            if let Some(specificity) = before_specificity {
                if let Some(meter) = meter.as_deref_mut() {
                    meter.work(rule.declarations.len())?;
                    meter.copies(rule.declarations.len().saturating_mul(128))?;
                }
                for (declaration_order,declaration) in rule.declarations.iter().enumerate() {
                    if matches!(declaration.name.as_str(),"content"|"display"|"padding-top") {
                        before_applicable.push(((declaration.important,specificity,order,declaration_order),declaration));
                    }
                }
            }
        }
        if let Some(meter) = meter.as_deref_mut() { meter.source(doc.attr(index, "style").map_or(0, |text| prefix(text, 16_384).len()))?; }
        let inline = if let Some(text) = doc.attr(index, "style") {
            // Parser attributes honor the policy active at their source node.
            // Later attribute writes use all installed meta policies; individual
            // CSSOM property writes carry their own explicit authorization.
            let policy_node = if doc.mutated_style_attributes.contains(&index) { usize::MAX } else { index };
            if doc.cssom_style_authorized.contains(&index)
                || doc.style_policy.allows_style_attribute(policy_node, text).is_ok()
            {
                let pending_view;
                let text = if let Some(records) = doc.pending_scroll_styles.get(&index) {
                    // Charge the selected meter without unifying its independent lifetime.
                    pending_view = pending_scroll::source(prefix(text, 16_384), records, false, |work, copies| {
                        if let Some(meter) = transform_meter.as_deref_mut() { meter.work(work)?; meter.copies(copies)?; } else if let Some(meter) = meter.as_deref_mut() { meter.work(work)?; meter.copies(copies)?; } Ok(())
                    })?;
                    pending_view.as_str()
                } else { prefix(text, 16_384) };
                if let Some(meter) = transform_meter.as_deref_mut() {
                    parse_declarations_inner(text,MAX_DECLARATIONS,true,Some(meter))?
                } else {
                    parse_declarations_inner(text,MAX_DECLARATIONS,true,meter.as_deref_mut())?
                }
            } else { Vec::new() }
        } else { Vec::new() };
        for (order, declaration) in inline.iter().enumerate() {
            has_direction |= declaration.name == "direction";
            if matches!(declaration.name.as_str(), "transform" | "translate") {
                has_transform = true;
                if transform_meter.is_some() {
                    reserve_transform_storage(doc.nodes.len(), &mut transform_known, transform_meter.as_deref_mut())?;
                } else {
                    reserve_transform_storage(doc.nodes.len(), &mut transform_known, meter.as_deref_mut())?;
                }
            }
            if let Some(meter) = meter.as_deref_mut() { meter.work(1)?; meter.copies(128)?; }
            applicable.push((
                (declaration.important, true, (0, 0, 0), 0, order),
                declaration,
            ));
        }
        if let Some(meter) = meter.as_deref_mut() {
            let count = applicable.len();
            let comparisons = if count < 2 { 0 } else { count.saturating_mul(usize::BITS as usize - count.leading_zeros() as usize) };
            meter.work(comparisons)?;
        }
        // Inline declarations keep precedence within each importance group.
        // Among stylesheet rules, compare layers before specificity and
        // reverse the layer order for important declarations.
        applicable.sort_by_key(|&(p, _)| {
            let layer = if p.1 { 0 } else { rules[p.3].layer };
            let rank = if p.0 { usize::MAX - layer } else { layer };
            (p.0, p.1, rank, p.2, p.3, p.4)
        });
        let cascade = |budget: &mut custom_properties::Budget| custom_properties::Variables::cascade(&inherited_variables,
            applicable.iter().map(|(_,declaration)|*declaration), budget);
        variables[index] = if let Some(meter) = meter.as_deref_mut() { meter.variables(&mut variable_budget, cascade)? } else { cascade(&mut variable_budget) };
        if let Some(meter) = meter.as_deref_mut() {
            // Source preflight and reverse winner lookups inspect the list
            // for each independently computed position/transform consumer.
            meter.work(applicable.len().saturating_mul(if has_transform { 4 } else { 2 }))?;
            for (_, declaration) in applicable.iter().filter(|(_, declaration)| matches!(declaration.name.as_str(), "position" | "transform" | "translate")) {
                meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
            }
        }
        if has_transform {
            if let Some(meter) = transform_meter.as_deref_mut() {
                meter.work(applicable.len().saturating_mul(2))?;
                for (_, declaration) in applicable.iter().filter(|(_, declaration)| matches!(declaration.name.as_str(), "transform" | "translate")) {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                }
            }
        }
        // The width and the settings are also reset by the font shorthand.
        let mut choices = applicable.iter().filter(|(_, declaration)| font_choice::property(&declaration.name) || declaration.name == "font").peekable();
        if choices.peek().is_some() && (parent.font_choice.width != 1000 || parent.font_settings.is_some() || choices.any(|(_, declaration)| font_choice::property(&declaration.name) || declaration.value.contains(['d', 'D', '(']) || small_capitals(&declaration.value))) {
            let mut resolve = |budget: &mut custom_properties::Budget| font_choice::cascade(&mut style, &parent,
                applicable.iter().map(|(_, declaration)| *declaration), &variables[index], budget);
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(applicable.len())?;
                meter.variables(&mut variable_budget, resolve)?;
            } else if let Some(meter) = transform_meter.as_deref_mut() {
                meter.work(applicable.len())?;
                meter.variables(&mut variable_budget, resolve)?;
            } else { resolve(&mut variable_budget); }
        }
        if applicable.iter().any(|(_, declaration)| mathml::property(&declaration.name)) {
            let mut resolve = |budget: &mut custom_properties::Budget| mathml::cascade(&mut style, &parent, math_tag.is_some(),
                applicable.iter().map(|(_, declaration)| *declaration), &variables[index], budget);
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(applicable.len())?;
                meter.variables(&mut variable_budget, resolve)?;
            } else if let Some(meter) = transform_meter.as_deref_mut() {
                meter.work(applicable.len())?;
                meter.variables(&mut variable_budget, resolve)?;
            } else { resolve(&mut variable_budget); }
        }
        let resolve_position = |budget: &mut custom_properties::Budget| {
            let candidates = applicable.iter().rev()
                .filter(|(_, declaration)| declaration.name == "position")
                .map(|(priority, declaration)| (*declaration, priority.1));
            position::cascade(parent.position, parent_position_known, candidates, &variables[index], budget)
        };
        let (computed_position, known) = if let Some(meter) = meter.as_deref_mut() {
            meter.variables(&mut variable_budget, resolve_position)?
        } else {
            resolve_position(&mut variable_budget)
        };
        style.position = computed_position;
        position_known[index] = known;
        style.language = text_direction::language(doc, index, parent.language);
        // Map logical spacing against the winning direction, even if it is
        // declared after a physical or logical edge in the same rule.
        if node.namespace == crate::html::Namespace::Html {
            if let Some(rtl) = text_direction::attribute(doc, index, tag) { style.spacing_rtl = rtl; }
        }
        if has_direction {
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(applicable.len())?;
            } else if let Some(meter) = transform_meter.as_deref_mut() {
                meter.work(applicable.len())?;
            }
            for (_, declaration) in applicable.iter().rev().filter(|(_, d)| d.name == "direction") {
                let resolve = |budget: &mut custom_properties::Budget| {
                    box_spacing::direction(&declaration.value, parent.spacing_rtl, &variables[index], budget)
                };
                let rtl = if let Some(meter) = meter.as_deref_mut() {
                    meter.source(declaration.value.len())?;
                    meter.variables(&mut variable_budget, resolve)?
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.source(declaration.value.len())?;
                    meter.variables(&mut variable_budget, resolve)?
                } else {
                    resolve(&mut variable_budget)
                };
                if let Some(rtl) = rtl {
                    style.spacing_rtl = rtl;
                    break;
                }
            }
        }
        if style.spacing_rtl && node.namespace == crate::html::Namespace::Html && matches!(tag.as_str(), "ul" | "ol" | "dd") {
            // The room of the browser's own style sheet is at the start side.
            style.padding.swap(1, 3);
            style.margin.swap(1, 3);
        }
        let mut has_radius = false;
        let mut sheet_background_clip = Some(BackgroundClip::BorderBox);
        let mut sheet_background_origin = Some(BackgroundOrigin::PaddingBox);
        let mut sheet_line_height = (parent.line_height, parent.line_height_known);
        let mut sheet_text_indent = (style.text_indent, style.text_indent_known);
        let mut sheet_overflow_wrap = style.overflow_wrap;
        let mut sheet_word_break = word_break::Values::of(&style);
        let mut sheet_word_spacing = (style.word_spacing, style.word_spacing_known);
        let mut sheet_letter_spacing = (style.letter_spacing, style.letter_spacing_known);
        let mut sheet_z_index=None;
        let mut sheet_order=order::Value::default();
        interaction_style::presentation(&mut style,&parent,doc,index);
        let mut sheet_interaction=([parent.visible,hidden_until_found],style.pointer_events);
        let mut sheet_grid_alignment = (style.justify_items, style.justify_self);
        let mut sheet_align_items = style.align_items;
        let mut sheet_align_self = style.align_self;
        let mut sheet_grid_columns = GridColumns::default();
        let mut sheet_grid_placement = style.grid_column;
        let parent_font_known=parents[index].and_then(|parent|font_sizes.get(&parent)).is_none_or(Option::is_some);
        let mut font_known=parent_font_known;
        if node.namespace==crate::html::Namespace::Svg {
            for name in ["font-family","font-style","font-weight"] {
                let Some(text)=doc.attr(index,name) else {continue};
                let mut hint=|budget:&mut custom_properties::Budget|svg_geometry::face_hint(&mut style,&parent,name,text,&variables[index],budget);
                if let Some(meter)=meter.as_deref_mut(){meter.variables(&mut variable_budget,hint)?;}
                else if let Some(meter)=transform_meter.as_deref_mut(){meter.variables(&mut variable_budget,hint)?;}
                else {hint(&mut variable_budget);}
            }
            if let Some(text)=doc.attr(index,"font-size") {
                let hint=|budget:&mut custom_properties::Budget|svg_geometry::font_hint(&mut style,&parent,text,&variables[index],budget,&mut font_known,parent_font_known,root_font_known);
                if let Some(meter)=meter.as_deref_mut(){meter.variables(&mut variable_budget,hint)?;}
                else if let Some(meter)=transform_meter.as_deref_mut(){meter.variables(&mut variable_budget,hint)?;}
                else {let mut hint=hint;hint(&mut variable_budget);}
            }
        }
        let mut sheet_touch_action = Some(TouchAction::AUTO);
        let mut touch_action = Some(TouchAction::AUTO);
        let parent_touch_action = parents[index].and_then(|parent| touch_actions.get(&parent)).copied().unwrap_or(Some(TouchAction::AUTO));
        let mut sheet_opacity = (1.0, true);
        let mut opacity_known = true;
        for (priority, declaration) in &applicable {
            if matches!(declaration.name.as_str(), "transform" | "translate") {
                continue;
            }
            if matches!(declaration.name.as_str(), "position" | "direction") { continue; }
            if let Some(meter) = meter.as_deref_mut() { meter.source(declaration.name.len().saturating_add(declaration.value.len()))?; }
            let typed = if priority.1 { None } else { rules[priority.3].typed.get(priority.4) };
            if let Some(typed) = typed {
                if typed.apply(&mut style, &parent, declaration.stylesheet) {
                    match typed {
                        typed_values::Typed::AlignItems(value) => sheet_align_items = *value,
                        typed_values::Typed::AlignSelf(value) => sheet_align_self = *value,
                        typed_values::Typed::Background(_) => {
                            sheet_background_clip = style.background_clip;
                            sheet_background_origin = style.background_origin;
                        }
                        _ => {}
                    }
                    if custom_properties::flex_alignment_property(&declaration.name) && meter.is_none() {
                        if let Some(meter) = transform_meter.as_deref_mut() {
                            meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                        }
                    }
                    continue;
                }
            }
            if radius::property(&declaration.name) { has_radius = true; continue; }
            if declaration.name == "place-items" {
                let mut resolve = |budget: &mut custom_properties::Budget| {
                    place_items::apply(&mut style, &parent, declaration, priority.1,
                        &mut sheet_align_items, &mut sheet_grid_alignment,
                        &variables[index], budget, has_element_parent)
                };
                if let Some(meter) = meter.as_deref_mut() {
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| "CSS place-items computation unavailable.")?;
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| "CSS place-items computation unavailable.")?;
                } else if resolve(&mut variable_budget).is_err() { complete = false; }
                continue;
            }
            if declaration.name == "place-self" {
                let mut resolve = |budget: &mut custom_properties::Budget| {
                    place_self::apply(&mut style, &parent, declaration, priority.1,
                        &mut sheet_align_self, &mut sheet_grid_alignment,
                        &variables[index], budget, has_element_parent)
                };
                if let Some(meter) = meter.as_deref_mut() {
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| "CSS place-self computation unavailable.")?;
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| "CSS place-self computation unavailable.")?;
                } else if resolve(&mut variable_budget).is_err() { complete = false; }
                continue;
            }
            if declaration.name == "font-size" {
                let apply=|budget:&mut custom_properties::Budget| if let Some(typed_values::Typed::FontSize(size)) = typed {
                    (style.font_size, font_known) = size.computed(&parent, style.root_font_size, budget, parent_font_known, root_font_known, environment);
                } else { custom_properties::apply_font_size_with_environment(&mut style,&parent,declaration,&variables[index],budget,&mut font_known,parent_font_known,root_font_known,environment) };
                if let Some(meter)=meter.as_deref_mut() {meter.variables(&mut variable_budget,apply)?;}
                else if let Some(meter)=transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget,apply)?;
                } else {let mut apply=apply;apply(&mut variable_budget);}
                continue;
            }
            if declaration.name == "touch-action" {
                let apply = |budget: &mut custom_properties::Budget| touch_action::apply(&mut touch_action, &mut sheet_touch_action, parent_touch_action, declaration, priority.1, &variables[index], budget);
                if let Some(meter)=meter.as_deref_mut() {meter.variables(&mut variable_budget,apply)?;}
                else if let Some(meter)=transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget,apply)?;
                } else {let mut apply=apply;apply(&mut variable_budget);}
                continue;
            }
            if declaration.name == "opacity" {
                let mut apply_opacity = |budget: &mut custom_properties::Budget| {
                    if let Some(typed_values::Typed::Opacity(value)) = typed {
                        (style.opacity, opacity_known, sheet_opacity) = (*value, true, (*value, true));
                        return;
                    }
                    opacity::apply(&mut style,declaration,priority.1,&mut sheet_opacity,
                        (parent.opacity,parent_opacity_known),&mut opacity_known,&variables[index],budget)
                };
                if let Some(meter) = meter.as_deref_mut() {
                    meter.variables(&mut variable_budget,apply_opacity)?;
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    // This force-layout entry meters newly introduced property
                    // work without charging the established full cascade twice.
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget,apply_opacity)?;
                } else { apply_opacity(&mut variable_budget); }
                continue;
            }
            if declaration.name == "order" {
                let mut resolve = |budget: &mut custom_properties::Budget| {
                    order::apply(&mut style, &parent, declaration, priority.1,
                        &mut sheet_order, &variables[index], budget)
                };
                if let Some(meter) = meter.as_deref_mut() {
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| "CSS order computation allowance reached.")?;
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| "CSS order computation allowance reached.")?;
                } else if resolve(&mut variable_budget).is_err() {
                    complete = false;
                }
                continue;
            }
            if matches!(declaration.name.as_str(), "grid-template-columns" | "grid-column" | "grid-column-start" | "grid-column-end") {
                let mut resolve = |budget: &mut custom_properties::Budget| {
                    grid_tracks::apply(&mut style, &parent, declaration, priority.1,
                        &mut sheet_grid_columns, &mut sheet_grid_placement, &variables[index], budget)
                };
                if let Some(meter) = meter.as_deref_mut() {
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| "Grid track computation allowance reached.")?;
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| "Grid track computation allowance reached.")?;
                } else if resolve(&mut variable_budget).is_err() { complete = false; }
                continue;
            }
            let font_property = font_values::property(&declaration.name);
            let leading_property = declaration.name == "line-height";
            let indent_property = declaration.name == "text-indent";
            let wrapping_property = declaration.name == "overflow-wrap";
            let breaking_property = word_break::property(&declaration.name);
            let spacing_property = declaration.name == "word-spacing" || declaration.name == "letter-spacing";
            if font_property || leading_property || indent_property || spacing_property || wrapping_property || breaking_property || text_values::property(&declaration.name) {
                let mut resolve = |budget: &mut custom_properties::Budget| {
                    if wrapping_property {
                        overflow_wrap::apply(&mut style,&parent,declaration,priority.1,&mut sheet_overflow_wrap,&variables[index],budget,has_element_parent)
                    } else if breaking_property {
                        word_break::apply(&mut style,&parent,declaration,priority.1,&mut sheet_word_break,&variables[index],budget,has_element_parent)
                    } else if indent_property {
                        text_indent::apply_known(&mut style,&parent,declaration,priority.1,&mut sheet_text_indent,&variables[index],budget,has_element_parent)
                    } else if declaration.name == "letter-spacing" {
                        letter_spacing::apply(&mut style,&parent,declaration,priority.1,&mut sheet_letter_spacing,&variables[index],budget,has_element_parent)
                    } else if spacing_property {
                        word_spacing::apply(&mut style,&parent,declaration,priority.1,&mut sheet_word_spacing,&variables[index],budget,has_element_parent)
                    } else if let Some(typed_values::Typed::LineHeight(value)) = typed {
                        (style.line_height, style.line_height_known, sheet_line_height) = (*value, true, (*value, true));
                        Ok(true)
                    } else if leading_property {
                        line_height::apply_known(&mut style, &parent, declaration, priority.1,
                            &mut sheet_line_height, &variables[index], budget)
                    } else if font_property {
                        font_values::apply_with_environment(&mut style, &parent, declaration, &variables[index], budget,
                            has_element_parent, &mut font_known, parent_font_known, root_font_known,
                            &mut font_cache, (!priority.1).then_some((priority.3, priority.4)),environment)
                    } else {
                        text_values::apply(&mut style, &parent, declaration, &variables[index], budget, has_element_parent)
                    }
                };
                let refusal = if font_property { "CSS font computation allowance reached." }
                    else { "CSS text computation allowance reached." };
                let accepted = if let Some(meter) = meter.as_deref_mut() {
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| refusal)?
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| refusal)?
                } else {
                    match resolve(&mut variable_budget) {
                        Ok(accepted) => accepted,
                        // Bounded rendering may retain a fallback, but a
                        // refused value cannot publish complete computed values.
                        Err(()) => { complete = false; false },
                    }
                };
                if accepted && declaration.name == "font" && !priority.1 {
                    sheet_line_height = (style.line_height, style.line_height_known);
                }
                continue;
            }
            let retained_scroll = if priority.1 { doc.pending_scroll_styles.get(&index).and_then(|records| records.iter().find(|r| r.name == declaration.name)) } else { None };
            let projected_scroll = if let Some(record) = retained_scroll {
                // Charge the selected meter without unifying its independent lifetime.
                Some(pending_scroll::whole(record, declaration.stylesheet, |work, copies| {
                    if let Some(meter) = transform_meter.as_deref_mut() { meter.work(work)?; meter.copies(copies)?; } else if let Some(meter) = meter.as_deref_mut() { meter.work(work)?; meter.copies(copies)?; } Ok(())
                })?)
            } else { None };
            let box_declaration = projected_scroll.as_ref().unwrap_or(declaration);
            let saved_scroll = (style.scroll_margin, style.scroll_padding);
            let mut apply_box = |budget: &mut custom_properties::Budget| {
                if z_index::apply(&mut style,&parent,declaration,priority.1,&mut sheet_z_index,&variables[index],budget){true}
                else if interaction_style::apply(&mut style,&parent,declaration,priority.1,hidden_until_found,&mut sheet_interaction,&variables[index],budget){true}
                else if grid_alignment::apply(&mut style,&parent,declaration,priority.1,&mut sheet_grid_alignment,&variables[index],budget) {
                    true
                } else if background_origin::apply(&mut style,&parent,declaration,priority.1,&mut sheet_background_origin,&variables[index],budget) {
                    true
                } else if background_clip::apply(&mut style,&parent,declaration,priority.1,&mut sheet_background_clip,&variables[index],budget) {
                    true
                } else if custom_properties::apply_overflow(&mut style,&parent,declaration,&variables[index],budget,&mut overflow_known[index],parent_overflow_known) {
                    true
                } else {
                    custom_properties::apply_box_with_parent(&mut style,&parent,box_declaration,&variables[index],budget,has_element_parent)
                }
            };
            let applied = if let Some(meter) = meter.as_deref_mut() {
                meter.variables(&mut variable_budget, apply_box)?
            } else if custom_properties::flex_alignment_property(&declaration.name)
                || declaration.name == "content-visibility"
            {
                if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget, apply_box)?
                } else { apply_box(&mut variable_budget) }
            } else { apply_box(&mut variable_budget) };
            if !applied {
                apply(&mut style, &parent, box_declaration, has_element_parent);
            }
            if let Some(record) = retained_scroll {
                let (family, _, side) = pending_scroll::side(record.name).ok_or("Unknown native pending scroll side.")?;
                for i in 0..4 { if i != side { if family == "scroll-margin" { style.scroll_margin[i] = saved_scroll.0[i]; } else { style.scroll_padding[i] = saved_scroll.1[i]; } } }
            }
            if !priority.1 && declaration.name == "align-items" { sheet_align_items = style.align_items; }
            if !priority.1 && declaration.name == "align-self" { sheet_align_self = style.align_self; }
            if !priority.1 && declaration.name == "background"
                && (applied || background_clip::resets_background(declaration.value.trim())) {
                sheet_background_clip = style.background_clip;
                sheet_background_origin = style.background_origin;
            }
        }
        // currentColor computes to itself, including across explicit inherit;
        // its used value is this element's final foreground, independent of
        // declaration order. Existing foreground and border policy is unchanged.
        if style.background_current_color {style.background=Some(style.color);}
        style.overflow.computed_availability(&mut overflow_known[index]);
        style.overflow = style.overflow.computed();
        if tag == "html" {
            root_font_size = style.font_size;
            root_font_known = font_known;
            style.root_font_size = root_font_size;
        }
        if let LineHeight::Length(length) = style.line_height {
            // Freeze availability with the declaring element's font, just as
            // computation freezes the length before it can be inherited.
            if let Some(meter)=meter.as_deref_mut(){meter.work(1)?;}
            style.line_height_known &= computed_style::spacing_source_known(length,font_known,root_font_known,style.font_size,style.root_font_size,environment)
                && match length {
                    Length::Percent(value)=>value==0.0||font_known,
                    Length::Calc(value)=>value.coefficients[1]==0.0||font_known,
                    _=>true,
                };
        }
        style.line_height = line_height::computed(style.line_height,style.font_size,style.root_font_size,environment);
        if transform_meter.is_none() || meter.is_some() {
            if let Some(meter)=meter.as_deref_mut(){meter.work(3)?;}
            style.text_indent_known &= computed_style::spacing_source_known(style.text_indent.length,font_known,root_font_known,style.font_size,style.root_font_size,environment);
            style.word_spacing_known &= computed_style::spacing_source_known(style.word_spacing,font_known,root_font_known,style.font_size,style.root_font_size,environment);
            style.letter_spacing_known &= computed_style::spacing_source_known(style.letter_spacing,font_known,root_font_known,style.font_size,style.root_font_size,environment);
        }
        if let TabSize::Length(length) = style.tab_size {
            style.tab_size_known &= match length {
                Length::Em(value)=>value==0.0||font_known,
                Length::Rem(value)=>value==0.0||root_font_known,
                Length::Calc(value)=>(value.coefficients[2]==0.0||font_known)&&(value.coefficients[3]==0.0||root_font_known),
                _=>true,
            };
            let length = sizing_math::resolve_viewport(length, environment);
            let computed = length.resolve(0.0, style.font_size, style.root_font_size)
                .map(|value| Length::Px(value.max(0.0)))
                .unwrap_or_else(|| match length {
                    // An unavailable viewport stays unresolved. Freeze font
                    // units at this element before its value is inherited.
                    Length::Calc(value) => Length::Calc(value.inherited(&style)),
                    value => value,
                });
            style.tab_size = TabSize::Length(computed);
            style.tab_size_known &= matches!(computed,Length::Px(_));
        }
        if paint_needed.get(index)==Some(&true) {
            let paint=|budget:&mut custom_properties::Budget|svg_paint::compute(doc,index,&parent,applicable.iter().map(|(_,d)|*d),&variables[index],budget);
            let (paint,known)=if let Some(meter)=meter.as_deref_mut(){meter.variables(&mut paint_budget,paint)?}else if let Some(meter)=transform_meter.as_deref_mut(){meter.variables(&mut paint_budget,paint)?}else{paint(&mut paint_budget)};
            style.svg_paint=paint;style.svg_paint_known=known;
        }
        if node.namespace==crate::html::Namespace::Svg {
            let parent_geometry=parents[index].and_then(|id|svg_geometry.get(&id)).and_then(Option::as_ref);
            let outer=tag=="svg" && parents[index].is_none_or(|id|doc.nodes[id].namespace!=crate::html::Namespace::Svg);
            let charge=|meter:&mut CssBudget<'_>|->Result<(),String>{
                meter.work(1)?;
                meter.copies(std::mem::size_of::<(usize,Option<crate::image::SvgStyle>)>().checked_mul(6).and_then(|n|n.checked_add(9*32)).ok_or("SVG computed geometry backing overflow.")?)
            };
            if let Some(meter)=meter.as_deref_mut() {charge(meter)?;}
            else if let Some(meter)=transform_meter.as_deref_mut() {charge(meter)?;}
            let resolve=|budget:&mut custom_properties::Budget|svg_geometry::compute(doc,index,tag,outer,parent_geometry,parent_geometry.is_some(),style.font_size,style.root_font_size,environment.map(|environment|(environment.width,environment.height)),font_known&&root_font_known,applicable.iter().map(|(_,d)|*d),&variables[index],budget);
            let geometry=if let Some(meter)=meter.as_deref_mut() {meter.variables(&mut variable_budget,resolve)?} else if let Some(meter)=transform_meter.as_deref_mut() {meter.variables(&mut variable_budget,resolve)?} else {resolve(&mut variable_budget)};
            svg_geometry.try_reserve(1).map_err(|_|"SVG computed geometry snapshot reservation failed.")?;
            svg_geometry.insert(index,geometry.map(|mut geometry|{geometry.set_paint(style.svg_paint.clone(),style.svg_paint_known,0xff000000|style.color);if outer {svg_geometry::page_text(&mut geometry,&parent);}geometry}));
        }
        let viewport_length=|value|sizing_math::resolve_viewport(value,environment);
        style.width=viewport_length(style.width);style.height=viewport_length(style.height);style.min_width=viewport_length(style.min_width);style.min_height=viewport_length(style.min_height);style.max_width=style.max_width.map(viewport_length);style.max_height=style.max_height.map(viewport_length);style.flex_basis=viewport_length(style.flex_basis);style.margin=style.margin.map(viewport_length);style.scroll_margin=style.scroll_margin.map(viewport_length);style.scroll_padding=style.scroll_padding.map(viewport_length);style.padding=style.padding.map(viewport_length);style.gap=style.gap.map(viewport_length);
        style.inset=style.inset.map(viewport_length);
        let mut compute_tracks = |budget: &mut custom_properties::Budget| grid_tracks::computed(&mut style, environment, budget);
        if let Some(meter) = meter.as_deref_mut() {
            meter.variables(&mut variable_budget, compute_tracks)?
                .map_err(|()| "Computed grid track storage allowance reached.")?;
        } else if let Some(meter) = transform_meter.as_deref_mut() {
            meter.variables(&mut variable_budget, compute_tracks)?
                .map_err(|()| "Computed grid track storage allowance reached.")?;
        } else if compute_tracks(&mut variable_budget).is_err() { complete = false; }

        image_placement::computed(&mut style, environment);
        // Height inherits its computed length, not a parent's em/rem token.
        // Percentages and auto retain their containing-block/used-value role.
        if matches!(style.height, Length::Em(_) | Length::Rem(_)) {
            style.height = Length::Px(style.height.resolve(0.0,style.font_size,style.root_font_size).unwrap());
        }
        if has_radius {
            if let Some(meter) = meter.as_deref_mut() { meter.work(applicable.len())?; }
            let resolve_radius = |budget: &mut custom_properties::Budget| {
                radius::cascade(parent.border_radius, style.font_size, style.root_font_size,
                    applicable.iter().rev().map(|(priority, declaration)| (*declaration, priority.1)),
                    &variables[index], budget)
            };
            style.border_radius = if let Some(meter) = meter.as_deref_mut() {
                meter.variables(&mut variable_budget, resolve_radius)?
            } else { resolve_radius(&mut variable_budget) };
        }
        // Computed transform lengths use final font metrics, so inherited em
        // and rem translations retain the parent's absolute computed lengths.
        let resolve_transform = |budget: &mut custom_properties::Budget| {
            let candidates = applicable.iter().rev()
                .filter(|(_, declaration)| declaration.name == "transform")
                .map(|(priority, declaration)| (*declaration, priority.1));
            translate::cascade_property(parent.transform, parent_transform_known, style.font_size,
                style.root_font_size, candidates, &variables[index], budget, false, environment)
        };
        let (computed_transform, known) = if !has_transform {
            (Transform::None, true)
        } else if let Some(meter) = transform_meter.as_deref_mut() {
            meter.variables(&mut variable_budget, resolve_transform)?
        } else if let Some(meter) = meter.as_deref_mut() {
            meter.variables(&mut variable_budget, resolve_transform)?
        } else {
            resolve_transform(&mut variable_budget)
        };
        style.transform = computed_transform;
        if has_transform {
            if let Some(meter) = transform_meter.as_deref_mut() { meter.work(applicable.len())?; }
            else if let Some(meter) = meter.as_deref_mut() { meter.work(applicable.len())?; }
        }
        if has_transform && applicable.iter().any(|(_, d)| d.name == "translate") {
            let parent_known = parents[index].and_then(|p| individual_translates.get(&p)).is_none_or(Option::is_some);
            let resolve = |budget: &mut custom_properties::Budget| {
                translate::cascade_property(parent.translate, parent_known, style.font_size, style.root_font_size,
                    applicable.iter().rev().filter(|(_, d)| d.name == "translate").map(|(p, d)| (*d, p.1)),
                    &variables[index], budget, true, environment)
            };
            let (value, known) = if let Some(meter) = transform_meter.as_deref_mut() {
                meter.variables(&mut variable_budget, resolve)?
            } else if let Some(meter) = meter.as_deref_mut() {
                meter.variables(&mut variable_budget, resolve)?
            } else { resolve(&mut variable_budget) };
            style.translate = value;
            let first = individual_translates.is_empty();
            let copies = (if first { 6 } else { 3 }) * std::mem::size_of::<(usize, Option<Transform>)>();
            if let Some(meter) = transform_meter.as_deref_mut() {
                meter.work(applicable.len().saturating_add(1))?; meter.copies(copies)?;
            } else if let Some(meter) = meter.as_deref_mut() {
                meter.work(applicable.len().saturating_add(1))?; meter.copies(copies)?;
            }
            individual_translates.try_reserve(1).map_err(|_| "Individual translate snapshot reservation failed.")?;
            individual_translates.insert(index, known.then_some(value));
        }
        if !transform_known.is_empty() { transform_known[index] = known; }
        if style.display==Display::InlineFlex && (parent.display.flex_container() || parent.display==Display::Grid || matches!(style.position,Position::Absolute|Position::Fixed)) {style.display=Display::Flex;}
        // Grid children establish independent formatting contexts. Retain the
        // computed blockification for geometry and transform applicability too.
        if parent.display == Display::Grid && matches!(style.display,
            Display::Inline | Display::InlineBlock | Display::TableRowGroup | Display::TableRow | Display::TableCell)
        {
            style.display = Display::Block;
        }
        if crate::html_canvas::element(doc, index) {
            let first = canvas_foregrounds.is_empty();
            if let Some(meter) = meter.as_deref_mut() { meter.canvas_foreground(first)?; }
            else if let Some(meter) = transform_meter.as_deref_mut() { meter.canvas_foreground(first)?; }
            canvas_foregrounds.try_reserve(1).map_err(|_| "Canvas foreground snapshot reservation failed.")?;
            canvas_foregrounds.insert(index, style.color);
        }
        if !font_known || style.font_size != INITIAL_FONT_SIZE {
            if let Some(meter)=meter.as_deref_mut() {meter.font_size(font_sizes.is_empty())?;}
            else if let Some(meter)=transform_meter.as_deref_mut() {meter.font_size(font_sizes.is_empty())?;}
            font_sizes.try_reserve(1).map_err(|_|"Font-size snapshot reservation failed.")?;
            font_sizes.insert(index,font_known.then_some(style.font_size));
        }
        if touch_action != Some(TouchAction::AUTO) {
            if let Some(meter)=meter.as_deref_mut() {meter.touch_action(touch_actions.is_empty())?;}
            else if let Some(meter)=transform_meter.as_deref_mut() {meter.touch_action(touch_actions.is_empty())?;}
            touch_actions.try_reserve(1).map_err(|_|"Touch-action snapshot reservation failed.")?;
            touch_actions.insert(index,touch_action);
        }
        if !opacity_known || style.opacity != 1.0 {
            let first = opacities.is_empty();
            if let Some(meter) = meter.as_deref_mut() { meter.opacity(first)?; }
            else if let Some(meter) = transform_meter.as_deref_mut() { meter.opacity(first)?; }
            opacities.try_reserve(1).map_err(|_| "Opacity snapshot reservation failed.")?;
            opacities.insert(index, opacity_known.then_some(style.opacity));
        }
        if !before_applicable.is_empty() {
            if let Some(meter)=meter.as_deref_mut() {
                let count=before_applicable.len();
                meter.work(count.saturating_mul(usize::BITS as usize-count.leading_zeros() as usize))?;
            }
            before_applicable.sort_by_key(|&(priority,_)| {
                let layer=rules[priority.2].layer;
                let rank=if priority.0 {usize::MAX-layer}else{layer};
                (priority.0,rank,priority.1,priority.2,priority.3)
            });
            let (mut content,mut display,mut padding_top)=(None,None,None);
            for (_,declaration) in before_applicable {
                match declaration.name.as_str() {
                    "content"=>content=Some(matches!(declaration.value.trim(),"\"\""|"''")),
                    "display"=>display=Some(declaration.value.trim().eq_ignore_ascii_case("block")),
                    "padding-top"=>padding_top=Some(parse_length(declaration.value.trim(),false,false)),
                    _=>{}
                }
            }
            if content==Some(true)&&display==Some(true) {
                style.before_block_padding_top=padding_top.flatten();
            }
        }
        if let Some(end) = style.align_end { style.align = if end == style.spacing_rtl { Align::Left } else { Align::Right }; }
        computed[index] = std::sync::Arc::new(style);
        if let Some(inputs) = inputs.filter(|_| complete) { shared.offer(inputs, &matched, index); }
    }
    let overflows = computed.iter().zip(overflow_known).map(|(style, known)| known.iter().all(|known| *known).then_some(style.overflow)).collect();
    let positions = computed.iter().zip(position_known).map(|(style, known)| known.then_some(style.position)).collect();
    let mut has_transform_geometry = false;
    let has_transform_declarations = !transform_known.is_empty();
    let transforms = computed.iter().zip(transform_known).zip(&eligible).map(|((style, known), eligible)| {
        has_transform_geometry |= *eligible && (!known || !style.transform.is_none() || !style.translate.is_none());
        known.then_some(style.transform)
    }).collect();
    has_transform_geometry |= individual_translates.values().any(|value| value.is_none());
    if has_transform_declarations {
        has_transform_geometry |= !complete;
    }
    check_css_deadline(meter.as_deref().and_then(CssBudget::deadline)
        .or_else(|| transform_meter.as_deref().and_then(CssBudget::deadline)))?;
    let mut presentation=Vec::new();
    let mut slots=Vec::new();
    // The transform-only layout path keeps its existing no-property cost.
    // Presentation reads can request a funded complete snapshot separately.
    if transform_meter.is_none()||meter.is_some(){
        if let Some(meter)=meter.as_deref_mut(){meter.presentation(computed.len())?;meter.work(computed.len().saturating_mul(2))?;}
        // Elements with one result share its snapshot. Other nodes have none.
        slots.try_reserve_exact(computed.len()).map_err(|_|"Computed presentation index reservation failed.")?;
        slots.resize(computed.len(), usize::MAX);
        let mut presented = Vec::new();
        for index in 0..computed.len() {
            if eligible[index] && shared.origins[index] == index { slots[index] = presented.len(); presented.push(index); }
        }
        for index in 0..computed.len() { slots[index] = slots[shared.origins[index]]; }
        presentation.try_reserve_exact(presented.len()).map_err(|_|"Computed presentation snapshot reservation failed.")?;
        let extra=presentation.capacity().checked_sub(presented.len()).and_then(|n|n.checked_mul(std::mem::size_of::<computed_style::ComputedPresentation>())).ok_or("Computed presentation extra backing overflow.")?;
        if extra!=0{if let Some(meter)=meter.as_deref_mut(){meter.copies(extra)?;}}
        presentation.extend(presented.iter().map(|&index|(index,&computed[index])).map(|(index,style)|computed_style::ComputedPresentation{font_choice:style.font_choice,font_settings:style.font_settings.clone(),italic:style.italic,rtl:style.spacing_rtl,scope:style.direction_scope,align:style.align,align_end:style.align_end,font_weight:style.font_weight,image_rendering:style.image_rendering,text_indent:computed_style::text_indent_value(style,environment),line_height:computed_style::line_height_value(style,font_sizes.get(&index).is_none_or(Option::is_some)),object_fit:style.object_fit,object_position:style.object_position.map(computed_style::object_position_value),display:computed_style::style_display(style),color:style.color,visible:style.visible,skip_contents:style.skip_contents,pointer_events:style.pointer_events,z_index:style.z_index.clone(),order:style.order.clone(),white_space:style.white_space,overflow_wrap:style.overflow_wrap,word_break:style.word_break,line_break:style.line_break,hyphens:style.hyphens,tab_size:style.tab_size_known.then_some(style.tab_size),word_spacing:computed_style::spacing_value(style.word_spacing,style.word_spacing_known,style,environment),letter_spacing:computed_style::spacing_value(style.letter_spacing,style.letter_spacing_known,style,environment),justify_items:style.justify_items,justify_self:style.justify_self,scroll_margin:style.scroll_margin.map(|value|value.resolve(0.0,style.font_size,style.root_font_size)),scroll_padding:style.scroll_padding.map(|value|scroll_padding::computed(value,style.font_size,style.root_font_size))}));
    }
    Ok(CascadeOutput { has_hover:prepared.has_hover,styles: computed, computed_properties: ComputedProperties::new(variables, eligible, complete, overflows, positions, transforms, has_transform_geometry, canvas_foregrounds, opacities, touch_actions, font_sizes, presentation, slots, svg_geometry).with_individual_translates(individual_translates), stylesheet_cache:prepared.cache })
}

fn prefix(text: &str, maximum: usize) -> &str {
    let mut end = text.len().min(maximum);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn user_agent(style: &mut Style, tag: &str, link: bool) {
    if tag=="video" {style.object_fit=ObjectFit::Contain;}
    if matches!(
        tag,
        "#document"
            | "html"
            | "body"
            | "div"
            | "center"
            | "p"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "aside"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "pre"
            | "hr"
            | "form"
            | "fieldset"
            | "figure"
            | "figcaption"
            | "address"
            | "dl"
            | "dt"
            | "dd"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
    ) {
        style.display = Display::Block;
    }
    if tag=="li"{style.display_alias=Some("list-item");}
    if matches!(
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
        )
    {
        style.display = Display::None;
    }
    match tag {
        "center" => {
            style.align = Align::Center;
            style.legacy_align = Some(Align::Center);
            style.align_end = None;
        }
        "table" => style.display = Display::Table,
        "caption" => {style.display=Display::Block;style.display_alias=Some("table-caption");},
        "thead" | "tbody" | "tfoot" => {style.display=Display::TableRowGroup;style.display_alias=match tag{"thead"=>Some("table-header-group"),"tfoot"=>Some("table-footer-group"),_=>None};},
        "tr" => style.display = Display::TableRow,
        "td" | "th" => {
            style.display = Display::TableCell;
            style.padding = [Length::Px(1.0); 4];
        }
        "body" => style.margin = [Length::Px(8.0); 4],
        "p" | "pre" | "ul" | "ol" | "dl" | "figure" => {
            style.margin[0] = Length::Em(1.0);
            style.margin[2] = Length::Em(1.0);
        }
        "blockquote" => {
            style.margin = [
                Length::Em(1.0),
                Length::Px(40.0),
                Length::Em(1.0),
                Length::Px(40.0),
            ]
        }
        "dd" => style.margin[3] = Length::Px(40.0),
        "hr" => {
            style.margin[0] = Length::Px(8.0);
            style.margin[2] = Length::Px(8.0);
            style.border_width[0] = Length::Px(1.0);
            style.border_solid[0] = true;
            style.border_color[0] = Some(0xb9c2cc);
        }
        _ => {}
    }
    if matches!(tag, "ul" | "ol") {
        style.padding[3] = Length::Px(32.0);
        style.list_style = if tag == "ol" {
            ListStyle::Decimal
        } else {
            ListStyle::Disc
        };
    }
    if let Some(size) = match tag {
        "h1" => Some(32.0),
        "h2" => Some(24.0),
        "h3" => Some(20.0),
        "h4" => Some(16.0),
        "h5" => Some(14.0),
        "h6" => Some(12.0),
        _ => None,
    } {
        style.font_size = size;
        style.bold = true;
        style.font_weight = 700;
        style.margin[0] = Length::Em(0.65);
        style.margin[2] = Length::Em(0.5);
    }
    if matches!(tag, "strong" | "b" | "th") {
        style.bold = true;
        style.font_weight = 700;
    }
    if matches!(tag, "em" | "i" | "cite" | "address") {
        style.set_slant(crate::fonts::Slant::Italic);
    }
    if tag == "u" {
        style.underline = true;
    }
    if tag == "small" {
        style.font_size *= 0.8;
    }
    if tag == "pre" {
        style.white_space = WhiteSpace::Pre;
    }
    if tag == "textarea" {
        style.white_space = WhiteSpace::PreWrap;
        style.overflow_wrap = OverflowWrap::BreakWord;
    }
    if matches!(tag, "pre" | "code" | "kbd" | "samp" | "tt") {
        style.font_families = vec!["monospace".into()];
    }
    if tag == "a" && link {
        style.color = 0x1569b6;
        style.underline = true;
    }
}

pub(crate) fn without_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut position = 0;
    let mut quote = 0;
    while position < bytes.len() {
        let byte = bytes[position];
        if quote != 0 {
            output.push(byte);
            position += 1;
            if byte == b'\\' && position < bytes.len() {
                output.push(bytes[position]);
                position += 1;
            } else if byte == quote {
                quote = 0;
            }
        } else if matches!(byte, b'\'' | b'"') {
            quote = byte;
            output.push(byte);
            position += 1;
        } else if byte == b'/' && bytes.get(position + 1) == Some(&b'*') {
            position += 2;
            while position + 1 < bytes.len() && &bytes[position..position + 2] != b"*/" {
                position += 1;
            }
            position = (position + 2).min(bytes.len());
            output.push(b' ');
        } else {
            output.push(byte);
            position += 1;
        }
    }
    String::from_utf8(output).unwrap_or_default()
}

#[cfg(test)]
fn parse_sheet(source:&str,rules:&mut Vec<Rule>) {
    let _=parse_sheet_with_media(source,rules,None,StylesheetLimits::default().rules);
}

fn parse_sheet_with_media(source:&str,rules:&mut Vec<Rule>,environment:Option<MediaEnvironment>,maximum_blocks:usize)->Result<(),String> {
    let first = rules.len();
    let mut layers = media::Layers::default();
    parse_sheet_with_media_inner(source,rules,environment,maximum_blocks,None,None,None,&mut layers).map_err(|error| match error {
        SheetParseFailure::Budget(message) | SheetParseFailure::Rejected(message) => message,
    })?;
    layers.finish(&mut rules[first..]);
    Ok(())
}
enum SheetParseFailure { Budget(String), Rejected(String) }
fn parse_sheet_with_media_inner(source:&str,rules:&mut Vec<Rule>,environment:Option<MediaEnvironment>,maximum_blocks:usize,
    mut selector_meter:Option<&mut CssBudget<'_>>,mut transform_meter:Option<&mut CssBudget<'_>>,deadline:Option<Instant>,
    layers:&mut media::Layers)->Result<(),SheetParseFailure> {
    let first=rules.len();
    let mut allocation_failed=false;
    let mut budget_failure=None;
    let mut blocks=0u8;
    let result=media::walk_layered(source,maximum_blocks,environment,Some(layers),|prelude,body,active,layer| {
        if blocks==0 {
            if let Err(error)=check_css_deadline(deadline) {
                budget_failure=Some(error);
                return false;
            }
        }
        blocks=blocks.wrapping_add(1);
        if active && !prelude.trim_start().starts_with('@') {
            // Functional groups can retain many compound vectors per source
            // byte. Admit their syntax before allocation on stylesheet misses,
            // as on native queries; reused parsed sheets need no second charge.
            if selector_meter.is_some() || transform_meter.is_some() {
                let (work, storage) = selector_groups::query_cost(prelude);
                let admitted = if let Some(meter) = selector_meter.as_deref_mut() {
                    meter.work(work).and_then(|_| meter.copies(storage))
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.work(work).and_then(|_| meter.copies(storage))
                } else { Ok(()) };
                if let Err(error) = admitted {
                    budget_failure = Some(error);
                    return false;
                }
            }
            if let Some(selectors)=parse_selector_list(prelude, true) {
                let parsed = if let Some(meter) = transform_meter.as_deref_mut() {
                    parse_declarations_inner(body,MAX_DECLARATIONS,true,Some(meter))
                } else {
                    parse_declarations_inner(body,MAX_DECLARATIONS,true,selector_meter.as_deref_mut())
                };
                let declarations=match parsed {
                    Ok(declarations)=>declarations,
                    Err(error)=>{budget_failure=Some(error);return false;}
                };
                if !selectors.is_empty() && !declarations.is_empty() {
                    if rules.try_reserve(1).is_err() {allocation_failed=true;return false;}
                    rules.push(Rule{layer,selectors,declarations,typed:Vec::new()});
                }
            }
        }
        true
    });
    if let Some(error)=budget_failure.or_else(|| check_css_deadline(deadline).err()) {
        rules.truncate(first);
        return Err(SheetParseFailure::Budget(error));
    }
    if let Err(error)=result {rules.truncate(first);return Err(SheetParseFailure::Rejected(error));}
    if allocation_failed {rules.truncate(first);return Err(SheetParseFailure::Rejected("Stylesheet rule allocation failed.".into()));}
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub enum FontSource {
    Local(String),
    Url {
        url: String,
        format: Option<String>,
        unsupported_technology: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontFace {
    pub family: String,
    /// The lowest and the highest weight that the font has.
    pub weight: u16,
    pub heaviest: u16,
    /// The same for the width, in tenths of a percent.
    pub widths: (u16, u16),
    pub slants: crate::fonts::Slants,
    pub sources: Vec<FontSource>,
    pub ranges: Vec<(u32, u32)>,
    pub(crate) display: crate::fonts::Display,
    /// What the family has for faces without a value of their own. Faces that
    /// have one say "auto" here, so that no other value takes this place.
    pub(crate) family_display: Option<crate::fonts::Display>,
    pub(crate) measures: crate::fonts::Measures,
    pub(crate) settings: FontSettings,
    pub error: Option<String>,
}

impl FontFace {
    pub(crate) fn extent(&self) -> crate::fonts::Extent {
        crate::fonts::Extent { weights: (self.weight, self.heaviest), widths: self.widths, slants: self.slants }
    }

    /// The value of font-display that counts for this face.
    pub(crate) fn shown(&self) -> crate::fonts::Display {
        if self.display == Default::default() { self.family_display.unwrap_or_default() } else { self.display }
    }

    /// The installed face that a local() source stands for.
    pub(crate) fn wanted(&self) -> crate::fonts::Wanted { self.extent().usual() }
}

/// Descriptors retain source order and URL case; the loader supplies the URL of
/// the stylesheet which owns them. Unsupported data never grants a fetch.
#[cfg(test)]
pub fn font_faces(source: &str) -> Vec<FontFace> {
    font_faces_with_limits(source,StylesheetLimits::default())
}
pub fn font_faces_with_limits(source:&str,limits:StylesheetLimits)->Vec<FontFace> { font_faces_for(source, limits, None) }

/// Later faces of a page are not used. Services give one weight of a font for
/// ideographs as a hundred files and more, each with its own face.
const MAX_FACES: usize = 4096;

/// The faces outside of conditions and inside of the ones that hold.
pub(crate) fn font_faces_for(source: &str, limits: StylesheetLimits, environment: Option<MediaEnvironment>) -> Vec<FontFace> {
    let mut faces = Vec::new();
    if limits.accept(source,StylesheetUsage::default()).is_err() {return faces;}
    let _ = media::walk(source, limits.rules, environment, |prelude, body, active| {
        if active && is_font_face(prelude) { faces.push(font_face(body)); }
        faces.len() < MAX_FACES
    });
    faces
}
fn is_font_face(prelude: &str) -> bool { prelude.starts_with('@') && without_comments(prelude).trim().eq_ignore_ascii_case("@font-face") }

/// The face that the block of a rule describes.
fn font_face(body: &str) -> FontFace {
    let mut face = FontFace {
        family: String::new(),
        weight: 400,
        heaviest: 400,
        widths: (1000, 1000),
        slants: crate::fonts::Slants::Oblique(0, 0),
        sources: Vec::new(),
        ranges: Vec::new(),
        display: Default::default(),
        family_display: None,
        measures: Default::default(),
        settings: Default::default(),
        error: None,
    };
    for declaration in parse_declarations(body) {
        if declaration.important {
            continue;
        }
        let value = declaration.value.trim();
        match declaration.name.as_str() {
            "font-family" => match font_families(value).filter(|names| names.len() == 1) {
                Some(mut names) => face.family = names.remove(0),
                None => face.error = Some("Invalid font-face family descriptor.".into()),
            },
            "font-weight" => {
                match font_weights(value) {
                    Some(weights) => (face.weight, face.heaviest) = weights,
                    None => face.error = Some("Invalid font-face weight descriptor.".into()),
                }
            }
            "font-style" | "font-width" | "font-stretch" => {
                let mut extent = face.extent();
                if font_choice::descriptor(&mut extent, &declaration.name, value) {
                    (face.widths, face.slants) = (extent.widths, extent.slants);
                } else {
                    face.error = Some(format!("Invalid font-face {} descriptor.", declaration.name));
                }
            }
            // Another value is passed over like an unknown descriptor.
            "font-display" => if let Some(display) = crate::fonts::Display::named(value) {
                (face.display, face.family_display) = (display, Some(Default::default()));
            },
            "ascent-override" | "descent-override" | "line-gap-override" | "size-adjust" => {
                font_choice::measure(&mut face.measures, &declaration.name, value);
            }
            name if font_settings::descriptor(name) => { face.settings.read(name, value); }
            "src" => match font_sources(value) {
                Some(sources) => face.sources = sources,
                None => {
                    face.error =
                        Some("Invalid or unsupported font-face src descriptor.".into())
                }
            },
            "unicode-range" => match unicode_ranges(value) {
                Some(ranges) => face.ranges = ranges,
                None => {
                    face.error = Some(
                        "Invalid or oversized font-face unicode-range descriptor.".into(),
                    )
                }
            },
            _ => {}
        }
    }
    if face.family.is_empty() || face.sources.is_empty() {
        face.error = Some("Font-face requires a family and a supported src list.".into());
    }
    face
}

/// One or two weights. "auto" stands for the usual weight.
/// https://www.w3.org/TR/css-fonts-4/#font-prop-desc
fn font_weights(value: &str) -> Option<(u16, u16)> {
    let lower = value.to_ascii_lowercase();
    let weights: Vec<u16> = lower.split_ascii_whitespace().map(|word| match word {
        "inherit" | "unset" | "initial" | "revert" | "revert-layer" | "bolder" | "lighter" => None,
        "auto" if lower == "auto" => Some(400),
        // Faces are kept with whole weights.
        _ => font_weight(word, 400).or_else(|| word.parse::<f32>().ok()
            .filter(|weight| translate::number_end(word) == Some(word.len()) && (1.0..=1000.0).contains(weight)).map(|weight| weight.round() as u16)),
    }).collect::<Option<_>>()?;
    match weights[..] {
        [one] => Some((one, one)),
        // They can be in any order.
        [a, b] => Some((a.min(b), a.max(b))),
        _ => None,
    }
}

fn font_sources(value: &str) -> Option<Vec<FontSource>> {
    let mut sources = Vec::new();
    for source in css_list(value)? {
        if sources.len() == 8 {
            return None;
        }
        let (name, argument, mut rest) = css_function(source)?;
        if name.eq_ignore_ascii_case("local") {
            if !rest.trim().is_empty() {
                return None;
            }
            let mut family = font_families(argument)?;
            if family.len() != 1 {
                return None;
            }
            sources.push(FontSource::Local(family.remove(0)));
        } else if name.eq_ignore_ascii_case("url") {
            let argument = argument.trim();
            let url = if argument.starts_with(['\'', '"']) {
                css_string(argument)?
            } else {
                if argument
                    .chars()
                    .any(|ch| ch.is_ascii_whitespace() || matches!(ch, '\'' | '"' | '(' | ')'))
                {
                    return None;
                }
                css_unescape(argument)?
            };
            if url.is_empty() || url.len() > 2048 && !crate::image_data::is_data(&url) {
                return None;
            }
            let mut format = None;
            let mut unsupported_technology = false;
            while !rest.trim().is_empty() {
                let (name, argument, tail) = css_function(rest)?;
                if name.eq_ignore_ascii_case("format") && format.is_none() {
                    format = Some(
                        if argument.trim().starts_with(['\'', '"']) {
                            css_string(argument.trim())?
                        } else {
                            argument.trim().to_owned()
                        }
                        .to_ascii_lowercase(),
                    );
                } else if name.eq_ignore_ascii_case("tech") {
                    // Every technology in the list must be there.
                    unsupported_technology |= !argument.split(',').all(|name| name.trim().eq_ignore_ascii_case("variations"));
                } else {
                    return None;
                }
                rest = tail;
            }
            sources.push(FontSource::Url {
                url,
                format,
                unsupported_technology,
            });
        } else {
            return None;
        }
    }
    (!sources.is_empty()).then_some(sources)
}

// This first layer accepts only one URL function. Unsupported layers, image
// functions and trailing shorthand tokens do not replace an earlier valid URL.
pub(crate) fn background_image_url(value: &str) -> Option<String> {
    let value = value.trim();
    if !value.get(..4)?.eq_ignore_ascii_case("url(") {
        return None;
    }
    let (name, argument, rest) = css_function(value)?;
    if !name.eq_ignore_ascii_case("url") || !rest.trim().is_empty() {
        return None;
    }
    let argument = argument.trim();
    let url = if argument.starts_with(['\'', '"']) {
        css_string(argument)?
    } else {
        if argument.chars().any(|ch| {
            ch.is_ascii_whitespace() || ch.is_control() || matches!(ch, '\'' | '"' | '(' | ')')
        }) {
            return None;
        }
        css_unescape(argument)?
    };
    (!url.is_empty() && url.len() <= 2048 && !url.chars().any(char::is_control))
        .then_some(url)
}

fn unicode_ranges(value: &str) -> Option<Vec<(u32, u32)>> {
    let mut ranges = Vec::new();
    for range in value.split(',') {
        if ranges.len() == 128 {
            return None;
        }
        let value = range.trim();
        if !value.get(..2)?.eq_ignore_ascii_case("u+") {
            return None;
        }
        let value = &value[2..];
        let parse = |part: &str| {
            (!part.is_empty()
                && part.len() <= 6
                && part.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(part, 16).ok())
            .flatten()
        };
        let (start, end) = if let Some((start, end)) = value.split_once('-') {
            (parse(start)?, parse(end)?)
        } else if value.contains('?') {
            if value.len() > 6 || value.is_empty() {
                return None;
            }
            let first = value.find('?')?;
            if !value[first..].bytes().all(|byte| byte == b'?') {
                return None;
            }
            (
                parse(&value.replace('?', "0"))?,
                parse(&value.replace('?', "F"))?,
            )
        } else {
            let code = parse(value)?;
            (code, code)
        };
        if start > end || end > 0x10ffff {
            return None;
        }
        ranges.push((start, end));
    }
    (!ranges.is_empty()).then_some(ranges)
}

fn css_list(value: &str) -> Option<Vec<&str>> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut quote = '\0';
    let mut escaped = false;
    let mut depth = 0usize;
    for (index, ch) in value.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if quote != '\0' {
            if ch == quote {
                quote = '\0';
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = ch,
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
            }
            ',' if depth == 0 => {
                let piece = value[start..index].trim();
                if piece.is_empty() {
                    return None;
                }
                pieces.push(piece);
                start = index + 1;
            }
            _ => {}
        }
    }
    if quote != '\0' || escaped || depth != 0 {
        return None;
    }
    let last = value[start..].trim();
    if last.is_empty() {
        return None;
    }
    pieces.push(last);
    Some(pieces)
}

fn css_function(value: &str) -> Option<(&str, &str, &str)> {
    let value = value.trim();
    let open = value.find('(')?;
    let name = value[..open].trim();
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphabetic() || byte == b'-')
    {
        return None;
    }
    let mut quote = '\0';
    let mut escaped = false;
    for (index, ch) in value[open + 1..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if quote != '\0' {
            if ch == quote {
                quote = '\0';
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = ch,
            '(' => return None,
            ')' => {
                let end = open + 1 + index;
                return Some((name, &value[open + 1..end], &value[end + 1..]));
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn css_string(value: &str) -> Option<String> {
    let quote = value.chars().next()?;
    if !matches!(quote, '\'' | '"') || value.len() < 2 || !value.ends_with(quote) {
        return None;
    }
    let body = &value[1..value.len() - 1];
    let mut escaped = false;
    for ch in body.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
        } else if ch == quote || matches!(ch, '\n' | '\r' | '\u{c}') {
            return None;
        }
    }
    if escaped {
        return None;
    }
    css_unescape(body)
}

fn css_unescape(value: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let ch = chars.next()?;
        if ch.is_ascii_hexdigit() {
            let mut number = ch.to_digit(16)?;
            for _ in 1..6 {
                if !chars.peek().is_some_and(|ch| ch.is_ascii_hexdigit()) {
                    break;
                }
                number = number * 16 + chars.next()?.to_digit(16)?;
            }
            if chars.peek().is_some_and(char::is_ascii_whitespace) {
                let whitespace = chars.next();
                if whitespace == Some('\r') && chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            out.push(
                char::from_u32(number)
                    .filter(|ch| *ch != '\0')
                    .unwrap_or('\u{fffd}'),
            );
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
        } else if !matches!(ch, '\n' | '\u{c}') {
            out.push(ch);
        }
    }
    Some(out)
}

fn font_families(value: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    for family in css_list(value)? {
        if names.len() == 16 {
            return None;
        }
        let name = if family.starts_with(['\'', '"']) {
            css_string(family)?
        } else {
            if family
                .chars()
                .any(|ch| matches!(ch, '\'' | '"' | '(' | ')' | '/' | ';' | ':' | '{' | '}'))
            {
                return None;
            }
            let name = css_unescape(family)?;
            if name.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
                return None;
            }
            name.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
        };
        if name.is_empty() || name.len() > 256 {
            return None;
        }
        names.push(name);
    }
    Some(names)
}

fn font_weight(value: &str, parent: u16) -> Option<u16> {
    match value {
        "normal" | "initial" => Some(400),
        "bold" => Some(700),
        "inherit" | "unset" => Some(parent),
        "bolder" => Some(if parent < 350 {
            400
        } else if parent < 550 {
            700
        } else if parent < 900 {
            900
        } else {
            parent
        }),
        "lighter" => Some(if parent < 100 {
            parent
        } else if parent < 550 {
            100
        } else if parent < 750 {
            400
        } else {
            700
        }),
        _ => value
            .parse::<u16>()
            .ok()
            .filter(|weight| (1..=1000).contains(weight)),
    }
}

/// Size, line height, families, weight, slant and width.
type FontShorthand = (String, Option<String>, Vec<String>, u16, crate::fonts::Slant, u16);

/// Use the same byte bound and finite shorthand grammar as a CSS declaration.
pub(crate) fn font_check_query(value: &str) -> Option<(Vec<String>, u16, bool)> {
    if value.len() > 2048 {
        return None;
    }
    let (size, _, families, weight, slant, _) = font_shorthand(value, 400)?;
    font_size_length(&size)?;
    Some((families, weight, slant != crate::fonts::Slant::UPRIGHT))
}

/// Whether the `font` shorthand asks for small capitals.
fn small_capitals(value: &str) -> bool {
    value.as_bytes().windows(10).any(|part| part.eq_ignore_ascii_case(b"small-caps"))
        && font_shorthand_component(value, 400, Some(font_variants::WHOLE)).is_some_and(|(_, own)| own.as_deref() == Some("small-caps"))
}

fn font_shorthand(value: &str, parent_weight: u16) -> Option<FontShorthand> {
    font_shorthand_component(value, parent_weight, None).map(|(parsed, _)| parsed)
}

fn font_shorthand_component(value: &str, parent_weight: u16, component: Option<&str>) -> Option<(FontShorthand, Option<String>)> {
    let bytes = value.as_bytes();
    let mut position = 0;
    let mut weight = 400;
    let mut weight_source = "normal";
    let mut style_source = "normal";
    let mut variant_source = "normal";
    let mut width_source = "normal".to_owned();
    let mut slant = crate::fonts::Slant::UPRIGHT;
    let mut width = None;
    let mut weight_seen = false;
    let mut style_seen = false;
    let mut tokens = 0;
    loop {
        while bytes.get(position).is_some_and(u8::is_ascii_whitespace) {
            position += 1;
        }
        let start = position;
        let mut depth=0usize;
        while let Some(&byte)=bytes.get(position) {
            if depth==0 && (byte.is_ascii_whitespace() || byte==b'/') {break;}
            match byte {
                b'('=>{depth+=1;if depth>8{return None;}},
                b')'=>depth=depth.checked_sub(1)?,
                _=>{},
            }
            position+=1;
        }
        if depth!=0 || position == start || tokens > 5 {
            return None;
        }
        tokens += 1;
        let token = value[start..position].to_ascii_lowercase();
        let is_size = matches!(
            token.as_str(),
            "xx-small"
                | "x-small"
                | "small"
                | "medium"
                | "large"
                | "x-large"
                | "xx-large"
                | "smaller"
                | "larger"
        ) || (!matches!(token.as_str(),"inherit"|"unset"|"initial") && font_size_length(&token).is_some());
        if is_size {
            while bytes.get(position).is_some_and(u8::is_ascii_whitespace) {
                position += 1;
            }
            let line = if bytes.get(position) == Some(&b'/') {
                position += 1;
                while bytes.get(position).is_some_and(u8::is_ascii_whitespace) {
                    position += 1;
                }
                let start = position;
                let mut depth = 0usize;
                while let Some(&byte) = bytes.get(position) {
                    if byte.is_ascii_whitespace() && depth == 0 { break; }
                    match byte {
                        b'(' => { depth += 1; if depth > 8 { return None; } },
                        b')' => depth = depth.checked_sub(1)?,
                        _ => {},
                    }
                    position += 1;
                }
                if depth != 0 { return None; }
                let line = value[start..position].to_ascii_lowercase();
                if matches!(line.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer")
                    || line_height::literal(&line, LineHeight::Normal).is_none()
                { return None; }
                Some(line)
            } else {
                None
            };
            let families = font_families(value[position..].trim())?;
            let specified = component.map(|name| match name {
                "font-size" => token.clone(),
                "line-height" => line.clone().unwrap_or_else(|| "normal".into()),
                "font-family" => value[position..].trim().to_owned(),
                "font-weight" => weight_source.to_ascii_lowercase(),
                "font-style" => style_source.to_ascii_lowercase(),
                "font-variant" => variant_source.to_owned(),
                "font-width" | "font-stretch" => width_source.clone(),
                _ => unreachable!("checked font component"),
            });
            return Some(((token, line, families, weight, slant, width.unwrap_or(1000)), specified));
        }
        match token.as_str() {
            "normal" => {}
            "small-caps" if variant_source == "normal" => variant_source = "small-caps",
            "italic" | "oblique" if !style_seen => {
                slant = font_slant(&token)?;
                if token == "oblique" {
                    if let Some((angle, end)) = font_shorthand_angle(&value[position..]) {
                        slant = crate::fonts::Slant::Oblique(angle);
                        position += end;
                    }
                }
                style_source = &value[start..position];
                style_seen = true;
            }
            // Percentages would be sizes here.
            _ if width.is_none() && token.ends_with("ed") && font_width(&token).is_some() => {
                width = font_width(&token);
                width_source = token;
            }
            _ if !weight_seen && !matches!(token.as_str(), "inherit" | "unset" | "initial") => {
                weight = font_weight(&token, parent_weight)?;
                weight_source = &value[start..position];
                weight_seen = true;
            }
            _ => return None,
        }
    }
}

/// Specified components use the renderer grammar while retaining relative
/// weights, oblique style and authored family spelling instead of computed faces.
pub(crate) fn specified_font_component(value: &str, name: &str, meter: &mut CssBudget<'_>) -> Result<Option<String>, String> {
    meter.source(value.len())?;
    if value.len() > 2048 { return Ok(None); }
    let lower = value.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer") {
        return Ok(Some(lower));
    }
    if custom_properties::has_var(value) {
        return Ok(custom_properties::valid_syntax(value).then(String::new));
    }
    if lower.as_bytes().windows(5).any(|part| part == b"calc(") {
        let (work, copies) = sizing_math::cost(value);
        meter.work(work.saturating_mul(2))?;
        meter.copies(copies.saturating_mul(2))?;
    }
    Ok(font_shorthand_component(value.trim(), 400, Some(name)).and_then(|(_, text)| text))
}


/// The represented font longhands share one finite shorthand grammar.
pub(crate) const FONT_COMPONENT_NAMES: [&str; 6] = [
    "font-style", "font-weight", "font-width", "font-size", "line-height", "font-family",
];

/// Expand only a shorthand whose other components can be retained independently.
/// Pending substitution must not be discarded. Small capitals are the last
/// component, if the shorthand asks for them.
pub(crate) fn font_components_for_removal(value: &str, meter: &mut CssBudget<'_>) -> Result<Option<Vec<(&'static str, String)>>, String> {
    // One variant check and six component projections use the same parser.
    // Fund all seven source passes and their allocations before parsing.
    meter.source(value.len().saturating_mul(7))?;
    if value.len() > 2048 { return Ok(None); }
    let lower = value.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer") {
        return Ok(Some(FONT_COMPONENT_NAMES.map(|name| (name, lower.clone())).into()));
    }
    if custom_properties::has_var(value) {
        return if custom_properties::valid_syntax(value) {
            Err("Individual font removal cannot split a pending-substitution shorthand.".into())
        } else { Ok(None) };
    }
    if lower.as_bytes().windows(5).any(|part| part == b"calc(") {
        let (work, copies) = sizing_math::cost(value);
        meter.work(work.saturating_mul(14))?;
        meter.copies(copies.saturating_mul(14))?;
    }
    let Some((_, variant)) = font_shorthand_component(value.trim(), 400, Some("font-variant")) else { return Ok(None); };
    // Source admission covers the bounded parse passes and temporary storage.
    // Each projection uses exactly the already-admitted renderer grammar.
    Ok(Some(FONT_COMPONENT_NAMES.into_iter().map(|name| {
        (name, font_shorthand_component(value.trim(), 400, Some(name)).expect("same admitted font source").1.expect("requested font component"))
    }).chain(variant.filter(|variant| variant != "normal").map(|variant| ("font-variant-caps", variant))).collect()))
}

fn parse_selector_list(source: &str, pseudo_targets: bool) -> Option<Vec<Selector>> {
    let mut state = selector_groups::ParseState::default();
    selector_groups::list(source, pseudo_targets, &mut state)
}

fn parse_selector(source: &str) -> Option<Selector> {
    let mut state = selector_groups::ParseState::default();
    parse_selector_at_depth(source, 0, &mut state)
}

fn parse_selector_at_depth(source: &str, depth: usize, state: &mut selector_groups::ParseState) -> Option<Selector> {
    if !state.admit(depth <= MAX_SELECTOR_NESTING) { return None; }
    let source = source.trim_matches(|character: char| character.is_ascii_whitespace());
    if source.is_empty() { return None; }
    if !state.admit(selector_comments::within_limit(source, MAX_SELECTOR_BYTES, true)) { return None; }
    let bytes = source.as_bytes();
    let mut position = 0;
    skip_selector_space(bytes, &mut position);
    if position == bytes.len() { return None; }
    let mut parts = Vec::new();
    let mut relations = Vec::new();
    let mut specificity = (0u16, 0u16, 0u16);
    let mut target=SelectorTarget::Element;
    while position < bytes.len() && parts.len() < 12 {
        let compound_start = position;
        let mut part = Compound {
            universal: false,
            tag: None,
            ids: Vec::new(),
            classes: Vec::new(),
            attributes: Vec::new(),
            root: false,
            scope: false,
            checked: false,
            focus:false,
            focus_within:false,
            hover:false,
            target: false,
            disabled: false,
            negations: Vec::new(),
            groups: Vec::new(),
            relational: Vec::new(),
            structural:Vec::new(),
        };
        if bytes[position] == b'*' {
            part.universal=true;
            position += 1;
        } else if starts_selector_ident(bytes, position) {
            let start = position;
            while bytes.get(position).is_some_and(|b| ident(*b)) {
                position += 1;
            }
            part.tag = Some(source[start..position].to_owned());
            specificity.2 += 1;
        }
        loop {
            selector_comments::skip(bytes, &mut position);
            match bytes.get(position) {
                Some(b'.' | b'#') => {
                    let id = bytes[position] == b'#';
                    position += 1;
                    if !id { selector_comments::skip(bytes, &mut position); }
                    if !starts_selector_ident(bytes, position) {
                        return None;
                    }
                    let start = position;
                    while bytes.get(position).is_some_and(|b| ident(*b)) {
                        position += 1;
                    }
                    if start == position {
                        return None;
                    }
                    if id {
                        part.ids.push(source[start..position].to_owned());
                        specificity.0 += 1;
                    } else {
                        part.classes.push(source[start..position].to_owned());
                        specificity.1 += 1;
                    }
                }
                Some(b'[') => {
                    part.attributes
                        .push(parse_attribute(source, &mut position, state)?);
                    specificity.1 += 1;
                }
                Some(b':') => {
                    position += 1;
                    selector_comments::skip(bytes, &mut position);
                    if bytes.get(position)==Some(&b':') {
                        if state.in_has { return None; }
                        position+=1;
                        selector_comments::skip(bytes, &mut position);
                        let start=position;
                        while bytes.get(position).is_some_and(|b|ident(*b)) {position+=1;}
                        target=if source[start..position].eq_ignore_ascii_case("before") {SelectorTarget::Before}
                            else if source[start..position].eq_ignore_ascii_case("after") {SelectorTarget::After}
                            else {return None;};
                        // This finite slice admits only a terminal pseudo-element.
                        // It never repairs a malformed suffix or later combinator.
                        skip_selector_space(bytes, &mut position);
                        if position != bytes.len() {return None;}
                        specificity.2+=1;
                        break;
                    }
                    let start = position;
                    while bytes.get(position).is_some_and(|b| ident(*b)) {
                        position += 1;
                    }
                    let name=&source[start..position];
                    if name.eq_ignore_ascii_case("before") || name.eq_ignore_ascii_case("after") {
                        // CSS 2 legacy spelling is still used by major sites.
                        // Like ::before/::after, it is terminal and never a DOM target.
                        if state.in_has { return None; }
                        target=if name.eq_ignore_ascii_case("before") {SelectorTarget::Before} else {SelectorTarget::After};
                        skip_selector_space(bytes,&mut position);
                        if position!=bytes.len() {return None;}
                        specificity.2+=1;
                        break;
                    } else if name.eq_ignore_ascii_case("not") || name.eq_ignore_ascii_case("is") || name.eq_ignore_ascii_case("where") {
                        let negation = name.eq_ignore_ascii_case("not");
                        let arguments = selector_groups::arguments(source, &mut position, depth, !negation, state)?;
                        if !name.eq_ignore_ascii_case("where") {
                            let maximum = arguments.iter().map(|selector| selector.specificity).max().unwrap_or((0, 0, 0));
                            specificity.0 = specificity.0.checked_add(maximum.0).or_else(|| { state.refused = true; None })?;
                            specificity.1 = specificity.1.checked_add(maximum.1).or_else(|| { state.refused = true; None })?;
                            specificity.2 = specificity.2.checked_add(maximum.2).or_else(|| { state.refused = true; None })?;
                        }
                        let groups = if negation { &mut part.negations } else { &mut part.groups };
                        state.reserve(groups, 1)?;
                        groups.push(arguments);
                    } else if name.eq_ignore_ascii_case("has") {
                        if state.in_has { return None; }
                        let arguments = selector_groups::relative_arguments(source, &mut position, depth, state)?;
                        let maximum = arguments.iter().map(|selector| selector.specificity).max()?;
                        specificity.0 = specificity.0.checked_add(maximum.0).or_else(|| { state.refused = true; None })?;
                        specificity.1 = specificity.1.checked_add(maximum.1).or_else(|| { state.refused = true; None })?;
                        specificity.2 = specificity.2.checked_add(maximum.2).or_else(|| { state.refused = true; None })?;
                        state.reserve(&mut part.relational, 1)?;
                        part.relational.push(arguments);
                    } else if name.eq_ignore_ascii_case("scope") {
                        part.scope=true;specificity.1+=1;
                    } else if structural::name(name) {
                        part.structural.push(structural::parse(name,source,&mut position,&mut state.refused)?);specificity.1+=1;
                    } else if name.eq_ignore_ascii_case("root") {
                        part.root=true;specificity.1+=1;
                    } else if name.eq_ignore_ascii_case("target") {
                        part.target=true;specificity.1+=1;
                    } else if name.eq_ignore_ascii_case("hover") {
                        part.hover=true;specificity.1+=1;
                    } else if name.eq_ignore_ascii_case("focus") {
                        part.focus=true;specificity.1+=1;
                    } else if name.eq_ignore_ascii_case("focus-within") {
                        part.focus_within=true;specificity.1+=1;
                    } else if name.eq_ignore_ascii_case("checked") {
                        part.checked=true;specificity.1+=1;
                    } else if name.eq_ignore_ascii_case("disabled") {
                        part.disabled=true;specificity.1+=1;
                    } else {
                        return None;
                    }
                }
                _ => break,
            }
        }
        if compound_start == position {
            return None;
        }
        parts.push(part);
        let separated = skip_selector_space(bytes, &mut position);
        if position == bytes.len() {
            break;
        }
        if matches!(bytes[position], b'>' | b'+' | b'~') {
            let relation = match bytes[position] {
                b'>' => Relation::Child,
                b'+' => Relation::AdjacentSibling,
                _ => Relation::GeneralSibling,
            };
            position += 1;
            skip_selector_space(bytes, &mut position);
            if position == bytes.len() {
                return None;
            }
            relations.push(relation);
        } else if separated {
            relations.push(Relation::Descendant);
        } else {
            return None;
        }
    }
    if !state.admit(position == bytes.len() || parts.len() < 12) { return None; }
    if position != bytes.len() || relations.len() + 1 != parts.len() {
        return None;
    }
    Some(Selector {
        target,
        parts,
        relations,
        specificity,
        relative: None,
    })
}

fn parse_attribute(source: &str, position: &mut usize, state: &mut selector_groups::ParseState) -> Option<AttributeSelector> {
    let bytes = source.as_bytes();
    *position += 1; // '['
    skip_selector_space(bytes, position);
    let start = *position;
    if !starts_selector_ident(bytes, *position) {
        return None;
    }
    while bytes.get(*position).is_some_and(|b| ident(*b)) {
        *position += 1;
    }
    let authored = &source[start..*position];
    let name = authored.to_ascii_lowercase();
    let cased = (name != authored).then(|| authored.to_owned());
    let mut ascii_insensitive = html_attribute_insensitive(&name);
    skip_selector_space(bytes, position);
    if bytes.get(*position) == Some(&b']') {
        *position += 1;
        return Some(AttributeSelector {
            name,
            cased,
            value: None,
            operator:AttributeOperator::Exact,
            ascii_insensitive,
            substring_prefix: Vec::new(),
        });
    }
    // Matcher delimiters can have comments between them, but no whitespace.
    // Namespace syntax and malformed operators still reject the whole selector.
    let operator = match bytes.get(*position) {
        Some(b'~') => AttributeOperator::Token,
        Some(b'|') => AttributeOperator::Dash,
        Some(b'^') => AttributeOperator::Prefix,
        Some(b'$') => AttributeOperator::Suffix,
        Some(b'*') => AttributeOperator::Substring,
        _ => AttributeOperator::Exact,
    };
    if !matches!(operator, AttributeOperator::Exact) {
        *position += 1;
        selector_comments::skip(bytes, position);
    }
    if bytes.get(*position) != Some(&b'=') {
        return None;
    }
    *position += 1;
    skip_selector_space(bytes, position);
    let value = if let Some(&quote @ (b'\'' | b'"')) = bytes.get(*position) {
        *position += 1;
        let start = *position;
        while bytes.get(*position).is_some_and(|byte| *byte != quote) {
            let byte = bytes[*position];
            if byte == b'\\' || byte < b' ' && byte != b'\t' {
                return None;
            }
            *position += 1;
        }
        if bytes.get(*position) != Some(&quote) {
            return None;
        }
        let value = source[start..*position].to_owned();
        *position += 1;
        value
    } else {
        let start = *position;
        if !starts_selector_ident(bytes, *position) {
            return None;
        }
        while bytes.get(*position).is_some_and(|b| ident(*b)) {
            *position += 1;
        }
        source[start..*position].to_owned()
    };
    skip_selector_space(bytes, position);
    if let Some(byte) = bytes.get(*position) {
        match byte.to_ascii_lowercase() {
            b'i' => ascii_insensitive = true,
            b's' => ascii_insensitive = false,
            b']' => {}
            _ => return None,
        }
        if *byte != b']' {
            *position += 1;
            skip_selector_space(bytes, position);
        }
    }
    if bytes.get(*position) != Some(&b']') {
        return None;
    }
    *position += 1;
    let substring_prefix = if matches!(operator, AttributeOperator::Substring) {
        attribute_substrings::prefix_table(&value, ascii_insensitive).or_else(|| { state.refused = true; None })?
    } else {
        Vec::new()
    };
    Some(AttributeSelector {
        name,
        cased,
        value: Some(value),
        operator,
        ascii_insensitive,
        substring_prefix,
    })
}

fn skip_selector_space(bytes: &[u8], position: &mut usize) -> bool {
    let mut whitespace = false;
    loop {
        while bytes.get(*position).is_some_and(u8::is_ascii_whitespace) {
            *position += 1;
            whitespace = true;
        }
        if !selector_comments::skip(bytes, position) { return whitespace; }
    }
}

fn starts_selector_ident(bytes: &[u8], position: usize) -> bool {
    match bytes.get(position) {
        Some(b'-') => bytes
            .get(position + 1)
            .is_some_and(|byte| ident_start(*byte)),
        Some(byte) => ident_start(*byte),
        None => false,
    }
}

fn html_attribute_insensitive(name: &str) -> bool {
    // HTML's attribute-selector comparison rules apply regardless of whether
    // an attribute is meaningful on the particular HTML element.
    matches!(
        name,
        "accept"
            | "accept-charset"
            | "align"
            | "alink"
            | "axis"
            | "bgcolor"
            | "charset"
            | "checked"
            | "clear"
            | "codetype"
            | "color"
            | "compact"
            | "declare"
            | "defer"
            | "dir"
            | "direction"
            | "disabled"
            | "enctype"
            | "face"
            | "frame"
            | "hreflang"
            | "http-equiv"
            | "lang"
            | "language"
            | "link"
            | "media"
            | "method"
            | "multiple"
            | "nohref"
            | "noresize"
            | "noshade"
            | "nowrap"
            | "readonly"
            | "rel"
            | "rev"
            | "rules"
            | "scope"
            | "scrolling"
            | "selected"
            | "shape"
            | "target"
            | "text"
            | "type"
            | "valign"
            | "valuetype"
            | "vlink"
    )
}

fn ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte>=0x80 || matches!(byte, b'_' | b'-')
}
fn ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte>=0x80 || matches!(byte, b'_' | b'-')
}

#[path="css_relational.rs"]
mod relational;

#[derive(Clone, Copy)]
struct MatchContext<'a> {
    doc: &'a Document,
    parents: &'a [Option<usize>],
    previous_elements: &'a [Option<usize>],
    // Browser queries reuse checked native topology instead of allocating a
    // second whole-document previous-sibling table. Style passes use the table.
    sibling_slots:Option<&'a [usize]>,
    checked: Option<&'a dyn Fn(usize) -> Option<bool>>,
    // Query jobs share their finite host-work allowance with string matching.
    // Style computation retains its existing node/compound accounting.
    charge_text: bool,
    scope: Option<usize>,
    relative_anchor: Option<usize>,
}

impl<'a> MatchContext<'a> {
    fn focus_matches(&self,node:usize,within:bool,budget:&mut usize)->bool{self.interaction_matches(self.doc.native_focus.get(),node,within,budget)}
    fn interaction_matches(&self,target:Option<usize>,node:usize,within:bool,budget:&mut usize)->bool{
        let Some(focus)=target else{return false;};
        if !within && focus!=node{return false;}
        if !self.doc.nodes.get(focus).is_some_and(|n|matches!(n.kind,NodeKind::Element{..})){return false;}
        let(mut current,mut contains)=(Some(focus),false);
        for _ in 0..self.doc.nodes.len(){
            if *budget==0{return false;}*budget-=1;
            let Some(index)=current else{return false;};contains|=index==node;
            if index==0{return contains;}
            current=self.parents.get(index).copied().flatten();
        }
        false
    }

    fn previous_element(&self,node:usize,budget:&mut usize)->Option<usize> {
        let Some(slots)=self.sibling_slots else{return self.previous_elements.get(node).copied().flatten();};
        let parent=self.parents.get(node).copied().flatten()?;
        let slot=*slots.get(node)?;
        let children=&self.doc.nodes.get(parent)?.children;
        for &child in children.get(..slot)?.iter().rev() {
            if *budget==0{return None;}*budget-=1;
            if matches!(self.doc.nodes.get(child)?.kind,NodeKind::Element{..}){return Some(child);}
        }
        None
    }

    fn text_work(&self, bytes: usize, budget: &mut usize) -> bool {
        if !self.charge_text {
            return true;
        }
        // One work unit covers at most 64 inspected bytes. This caps selector
        // string work below 6.4 MB for a 100000-unit job, while short attribute
        // checks still cost at least one unit. Charge before inspecting bytes.
        let cost = bytes.max(1).div_ceil(64);
        if cost > *budget {
            *budget = 0;
            return false;
        }
        *budget -= cost;
        true
    }

    fn equal(&self, actual: &str, expected: &str, insensitive: bool, budget: &mut usize) -> bool {
        // Unequal lengths terminate string equality without scanning either
        // value. Equal lengths may inspect every byte.
        let cost = if actual.len() == expected.len() {
            actual.len()
        } else {
            1
        };
        self.text_work(cost, budget)
            && if insensitive {
                actual.eq_ignore_ascii_case(expected)
            } else {
                actual == expected
            }
    }

    fn attribute(&self,node:usize,name:&str,budget:&mut usize)->Option<&'a str>{self.dom_attribute(node,name,budget).map(crate::dom_string::DomString::render_projection)}

    fn dom_attribute(&self, node: usize, name: &str, budget: &mut usize) -> Option<&'a crate::dom_string::DomString> {
        if !self.charge_text {
            return self.doc.dom_attr(node, name);
        }
        self.exact_attribute(node, name, budget)
    }

    fn exact_attribute(&self, node: usize, name: &str, budget: &mut usize) -> Option<&'a crate::dom_string::DomString> {
        let NodeKind::Element { attrs, .. } = &self.doc.nodes.get(node)?.kind else {
            return None;
        };
        for attr in attrs {
            if attr.name.namespace.is_empty() && self.equal(&attr.name.qualified, name, false, budget) {
                return Some(&attr.value);
            }
            if *budget == 0 {
                return None;
            }
        }
        None
    }
}

fn matches_selector(
    selector: &Selector,
    node: usize,
    context: &MatchContext<'_>,
    budget: &mut usize,
) -> bool {
    matches_selector_target(selector,node,context,budget,SelectorTarget::Element)
}

fn matches_selector_target(
    selector: &Selector,
    node: usize,
    context: &MatchContext<'_>,
    budget: &mut usize,
    target: SelectorTarget,
) -> bool {
    if selector.target!=target {
        // Generated boxes never enter DOM selector results or element styles.
        if *budget!=0 {*budget-=1;}
        return false;
    }
    fn at(
        selector: &Selector,
        part: usize,
        node: usize,
        context: &MatchContext<'_>,
        budget: &mut usize,
    ) -> bool {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        let compound = &selector.parts[part];
        if matches!(context.doc.nodes.get(node).map(|node| &node.kind), Some(NodeKind::DocumentFragment)) {
            // A fragment is a featureless scope anchor, never a query result.
            // It can participate only as the left end of a relationship.
            return part == 0 && selector.parts.len() > 1 && selector.relative.is_none()
                && relational::virtual_scope_matches(compound,node,context,budget);
        }
        let Some(crate::html::Node {
            kind: NodeKind::Element { tag, expanded_name, .. },
            namespace,
            ..
        }) = context.doc.nodes.get(node)
        else {
            return false;
        };
        if compound.scope && context.scope != Some(node) { return false; }
        if compound.root {
            // :root is the document element, not every parentless element or
            // every HTML-tagged node. The parser's node0 is a synthetic Element;
            // fragment/context arenas must not acquire document-root semantics.
            // Existing parent/sibling tables identify the first real Element in
            // physical document order without another walk or retained vector.
            // https://drafts.csswg.org/selectors/#the-root-pseudo
            let document = context.doc.nodes.first().is_some_and(|root| {
                root.namespace == crate::html::Namespace::None
                    && matches!(&root.kind, NodeKind::Element { tag, .. } if tag == "#document")
            });
            if !document || node == 0
                || context.parents.get(node) != Some(&Some(0))
                || context.previous_element(node,budget).is_some()
            {
                return false;
            }
        }
        if compound
            .tag
            .as_ref()
            .is_some_and(|expected| !context.text_work(expanded_name.first().and_then(|n|n.local.as_ref()).map_or_else(||if tag.len()==expected.len(){tag.len()}else{1},|local|local.used_bytes().saturating_add(expected.len())),budget)||!crate::html::element_names::local_matches(tag,expanded_name,expected,*namespace==crate::html::Namespace::Html&&context.doc.kind==crate::html::DocumentKind::Html))
        {
            return false;
        }
        if !compound.ids.is_empty() {
            let Some(id) = context.dom_attribute(node,"id",budget) else { return false; };
            let id = id.view();
            for expected in &compound.ids {
                // Compare authoritative code units, never the render projection.
                // Admit the complete borrowed scan before reading its units.
                let cost = id.logical_bytes().saturating_add(expected.len());
                if !context.text_work(cost,budget) || !id.equals(expected) { return false; }
            }
        }
        if !compound.classes.is_empty() {
            let class = context.dom_attribute(node,"class",budget)
                .map(crate::dom_string::DomString::view)
                .unwrap_or(crate::dom_string::DomStringRef::Scalar(""));
            for expected in &compound.classes {
                // Admit the token scan and exact comparison before inspecting
                // scalar/raw units, once per compound and ancestor attempt.
                let cost = class.logical_bytes().saturating_mul(2).saturating_add(expected.len());
                if !context.text_work(cost, budget)
                    || !crate::dom_string::ascii_whitespace_tokens(class)
                        .any(|actual| actual.equals(expected))
                {
                    return false;
                }
            }
        }
        for attribute in &compound.attributes {
            let found = match &attribute.cased {
                Some(name) if context.doc.nodes[node].namespace != crate::html::Namespace::Html => context.exact_attribute(node, name, budget),
                _ => context.dom_attribute(node, &attribute.name, budget),
            };
            let Some(native) = found else {
                return false;
            };
            if let Some(expected) = &attribute.value {
                if let Some(units)=native.raw_units(){
                    if !attribute_substrings::matches_units(attribute,units,expected,context,budget){return false;}
                    continue;
                }
                let actual=native.render_projection();
                let matches=match attribute.operator {
                    AttributeOperator::Exact=>context.equal(actual, expected, attribute.ascii_insensitive, budget),
                    AttributeOperator::Token=>{
                        // Pay for token scanning/comparisons and expected-token
                        // validation before scanning borrowed text. No token Vec.
                        let cost=actual.len().saturating_mul(2).saturating_add(expected.len());
                        context.text_work(cost,budget) && !expected.is_empty()
                            && !expected.as_bytes().iter().any(u8::is_ascii_whitespace)
                            && actual.split_ascii_whitespace().any(|token|if attribute.ascii_insensitive {token.eq_ignore_ascii_case(expected)}else{token==expected})
                    }
                    _ => attribute_substrings::matches(attribute, actual, expected, context, budget),
                };
                if !matches {
                    return false;
                }
            }
        }
        if compound.target && context.doc.fragment_target.get() != Some(node) {
            return false;
        }
        if compound.hover && !context.interaction_matches(context.doc.native_hover.get(),node,true,budget){return false;}
        if compound.focus {if !context.focus_matches(node,false,budget){return false;}}
        else if compound.focus_within && !context.focus_matches(node,true,budget){return false;}
        for predicate in &compound.structural{if !predicate.matches(context,node,budget){return false;}}
        if compound.checked {
            let initial = match tag.as_str() {
                "input"
                    if context.attribute(node, "type", budget).is_some_and(|kind| {
                        context.equal(kind, "checkbox", true, budget)
                            || context.equal(kind, "radio", true, budget)
                    }) =>
                {
                    context.attribute(node, "checked", budget).is_some()
                }
                "option" => context.attribute(node, "selected", budget).is_some(),
                _ => return false,
            };
            if !context
                .checked
                .and_then(|checked| checked(node))
                .unwrap_or(initial)
            {
                return false;
            }
        }
        if compound.disabled {
            let disabled=context.actually_disabled(node,budget);
            if !disabled || *budget==0 {return false;}
        }
        for arguments in &compound.groups {
            let included = arguments.iter().any(|argument| matches_selector(argument, node, context, budget));
            if !included || *budget == 0 { return false; }
        }
        for arguments in &compound.relational {
            if !arguments.iter().any(|argument|relational::matches(argument,node,context,budget)) || *budget==0 { return false; }
        }
        for arguments in &compound.negations {
            let excluded=arguments.iter().any(|argument|matches_selector(argument,node,context,budget));
            // Exhaustion is not evidence that a negated selector failed.
            if excluded || *budget==0 {return false;}
        }
        // A failed bounded attribute lookup must not be mistaken for an
        // absent HTML attribute and then overridden by live checkedness.
        if context.charge_text && *budget == 0 {
            return false;
        }
        if part == 0 {
            return selector.relative.is_none_or(|relation|relational::anchored(relation,node,context,budget));
        }
        let mut parent = context.parents.get(node).copied().flatten();
        match selector.relations[part - 1] {
            Relation::Child => {
                parent.is_some_and(|parent| at(selector, part - 1, parent, context, budget))
            }
            Relation::Descendant => {
                for _ in 0..128 {
                    let Some(index) = parent else {
                        break;
                    };
                    if at(selector, part - 1, index, context, budget) {
                        return true;
                    }
                    if *budget == 0 {
                        break;
                    }
                    parent = context.parents.get(index).copied().flatten();
                }
                false
            }
            Relation::AdjacentSibling => context.previous_element(node,budget)
                .is_some_and(|previous| at(selector, part - 1, previous, context, budget)),
            Relation::GeneralSibling => {
                let mut previous = context.previous_element(node,budget);
                while let Some(index) = previous {
                    if at(selector, part - 1, index, context, budget) {
                        return true;
                    }
                    if *budget == 0 {
                        break;
                    }
                    previous = context.previous_element(index,budget);
                }
                false
            }
        }
    }
    at(selector, selector.parts.len() - 1, node, context, budget)
}

fn parse_declarations(source: &str) -> Vec<Declaration> {
    parse_declarations_bounded(source,MAX_DECLARATIONS)
}

/// CSSOM specified order keeps the winning occurrence, including its original
/// position. Use the renderer's declaration tokenizer and custom-name grammar.
pub(crate) fn grid_alignment_property(name: &str) -> bool { matches!(name, "justify-items" | "justify-self") }
pub(crate) fn specified_grid_alignment(name: &str, source: &str) -> Option<String> {
    grid_alignment::specified(name, source)
}
pub(crate) fn grid_alignment_source_cost(bytes: usize) -> (usize, usize) {
    (bytes.saturating_mul(8).saturating_add(1), bytes.saturating_mul(4))
}

pub(crate) fn inline_declaration_names(source: &str, supported: &[&str], meter: Option<&mut CssBudget<'_>>) -> Result<Vec<String>, String> {
    inline_declaration_priorities(source, supported, None, meter, true).map(|entries| entries.into_iter().map(|(name, _)| name).collect())
}

// Canonical physical border components followed by its reset-only image
// components. Metadata does not expose image grammar or native setters.
const BORDER_COMPONENTS: &[&str] = &[
    "border-top-width", "border-right-width", "border-bottom-width", "border-left-width",
    "border-top-style", "border-right-style", "border-bottom-style", "border-left-style",
    "border-top-color", "border-right-color", "border-bottom-color", "border-left-color",
    "border-image-source", "border-image-slice", "border-image-width", "border-image-outset", "border-image-repeat",
];
pub(crate) fn inline_border_reset_property(name: &str) -> bool { BORDER_COMPONENTS[12..].contains(&name) }
fn priority_components(name: &str) -> Option<&'static [&'static str]> {
    if let Some(parts) = border_side_components(name).or_else(|| shorthand_names::components(name)) { return Some(parts); }
    Some(match name {
        "border" => BORDER_COMPONENTS,
        "border-radius" => &["border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius"],
        "border-style" => &["border-top-style", "border-right-style", "border-bottom-style", "border-left-style"],
        "border-color" => &["border-top-color", "border-right-color", "border-bottom-color", "border-left-color"],
        "border-width" => &["border-top-width", "border-right-width", "border-bottom-width", "border-left-width"],
        "margin" => &["margin-top", "margin-right", "margin-bottom", "margin-left"],
        "scroll-margin" => &["scroll-margin-top", "scroll-margin-right", "scroll-margin-bottom", "scroll-margin-left"],
        "scroll-padding" => &["scroll-padding-top", "scroll-padding-right", "scroll-padding-bottom", "scroll-padding-left"],
        "padding" => &["padding-top", "padding-right", "padding-bottom", "padding-left"],
        "inset" => &["top", "right", "bottom", "left"],
        "flex" => &["flex-grow", "flex-shrink", "flex-basis"],
        "flex-flow" => &["flex-direction", "flex-wrap"],
        "gap" => &["row-gap", "column-gap"],
        "overflow" => &["overflow-x", "overflow-y"],
        "place-items" => &["align-items", "justify-items"],
        "font-synthesis" => &font_choice::SYNTHESIS_NAMES,
        font_variants::WHOLE => &font_variants::LONGHANDS,
        "place-self" => &["align-self", "justify-self"],
        "place-content" => &["align-content", "justify-content"],
        _ => return None,
    })
}
fn priority_related(name: &str, query: &str) -> bool {
    name == query
        || priority_components(query).is_some_and(|parts| parts.contains(&name))
        || priority_components(name).is_some_and(|parts| parts.contains(&query))
        || priority_components(name).zip(priority_components(query)).is_some_and(|(left, right)| left.iter().any(|part| right.contains(part)))
        || border_reset_components(name, query).is_some()
        || name == "overflow" && matches!(query, "overflow-x" | "overflow-y")
        || name == "white-space" && matches!(query, "white-space-collapse" | "text-wrap-mode")
}
/// Specified priority flags, independent of whether shorthand values serialize.
/// The parts of `white-space` that nothing here reads remain unavailable.
pub(crate) fn inline_declaration_priority(source: &str, supported: &[&str], query: &str, meter: Option<&mut CssBudget<'_>>) -> Result<bool, String> {
    if query == "white-space" {
        return Err(format!("Priority readback does not support the full {query} shorthand inventory."));
    }
    let entries = inline_declaration_priorities(source, supported, Some(query), meter, true)?;
    let important = |name: &str| entries.iter().any(|(key, priority)| key == name && *priority);
    Ok(priority_components(query).map_or_else(|| important(query), |parts| parts.iter().all(|part| important(part))))
}
/// Fund a complete expansion before allocating any winner. The allowance covers
/// tree nodes, name copies and both result vectors, with sparse node capacity.
fn fund_expansion(parts: &[&str], meter: &mut CssBudget<'_>) -> Result<(), String> {
    let names = parts.iter().map(|name| name.len()).sum::<usize>();
    meter.work(parts.len().saturating_mul(8).saturating_add(names))?;
    meter.copies(parts.len().saturating_mul(16).saturating_mul(std::mem::size_of::<(String, (usize, bool))>()).saturating_add(names.saturating_mul(3)))
}

fn inline_declaration_priorities(source: &str, supported: &[&str], query: Option<&str>, mut meter: Option<&mut CssBudget<'_>>, readback: bool) -> Result<Vec<(String, bool)>, String> {
    use std::collections::BTreeMap;
    let declarations = parse_declarations_inner(source, MAX_DECLARATIONS + 1, true, meter.as_deref_mut())?;
    if declarations.len() > MAX_DECLARATIONS { return Err("Inline CSS declaration limit reached.".into()); }
    let mut winners: BTreeMap<String, (usize, bool)> = BTreeMap::new();
    let mut order = 0;
    for decl in declarations {
        let name = decl.name.as_str();
        if query.is_some_and(|q| q == "border" || inline_border_reset_property(q)) && (name == "border-image" || inline_border_reset_property(name)) {
            return Err("Border priority readback cannot represent authored border-image declarations.".into());
        }
        if query.is_some_and(|query| !priority_related(name, query)) { continue; }
        if query.is_some() && name == "white-space" { return Err("Priority readback does not support the full white-space shorthand inventory.".into()); }
        let border_reset = query.and_then(|query| border_reset_components(name, query));
        let overflow_priority = query.is_some_and(overflow::property) && overflow::property(name);
        if !name.starts_with("--") && supported.binary_search(&name).is_err() && !overflow_priority && border_reset.is_none() { continue; }
        // Raw readback omits values outside the represented image grammar.
        // Whole-block mutation must retain them for its explicit refusal guard.
        if readback && name == "background-image" {
            if let Some(meter) = meter.as_deref_mut() { meter.source(name.len().saturating_add(decl.value.len()))?; }
            if !inline_background_image_value(&decl.value) { continue; }
        }
        let alignment = matches!(name, "place-items" | "place-self") || custom_properties::flex_alignment_property(name);
        if grid_alignment_property(name) {
            if let Some(meter) = meter.as_deref_mut() { let (work, copies) = grid_alignment_source_cost(decl.value.len()); meter.work(work)?; meter.copies(copies)?; }
            if specified_grid_alignment(name, &decl.value).is_none() { continue; }
        }
        let font = font_values::property(name);
        let text = text_values::property(name);
        if name == "line-height" || name == "font" {
            if let Some(meter) = meter.as_deref_mut() {
                // Fund arithmetic token backing before raw CSSOM validation.
                // Two evaluations conservatively cover shorthand validation.
                if decl.value.as_bytes().windows(5).any(|part| part.eq_ignore_ascii_case(b"calc(")) {
                    let (work, copies) = sizing_math::cost(&decl.value);
                    meter.work(work.saturating_mul(2))?;
                    meter.copies(copies.saturating_mul(2))?;
                }
            }
        }
        if name == "order" {
            if let Some(meter) = meter.as_deref_mut() {
                let (work, copies) = self::order::source_cost(name.len().saturating_add(decl.value.len()));
                meter.work(work)?;
                meter.copies(copies)?;
            }
        } else if custom_properties::inset_property(name) || image_placement::property(name) || alignment || font || text || overflow::property(name) || name == "overflow-wrap" || word_break::property(name) || name == "border" || border_channel(name).is_some() || border_side_components(name).is_some() || radius::property(name) || border_reset.is_some() || matches!(name, "border-spacing" | "caption-side" | "list-style-type") {
            if let Some(meter) = meter.as_deref_mut() {
                meter.source(name.len().saturating_add(decl.value.len()))?;
            }
        }
        let value = decl.value.to_ascii_lowercase();
        let variable = if alignment || font || text { custom_properties::has_var(&decl.value) } else { value.contains("var(") };
        let wide = matches!(value.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer");
        if name == "animation-timing-function" {
            if let Some(meter) = meter.as_deref_mut() { meter.work(easing_source_cost(value.len()).0)?; }
        }
        if name == "grid-template-columns" {
            let specified = if let Some(meter) = meter.as_deref_mut() {
                grid_tracks::specified(&decl.value, meter)?
            } else {
                let (mut work, mut copies) = custom_properties::Budget::default().remaining();
                let mut fallback = CssBudget::new(&mut work, &mut copies);
                grid_tracks::specified(&decl.value, &mut fallback)?
            };
            if specified.is_none() { continue; }
        }
        let expanded: &[&str] = match name {
            "border" => {
                if !variable && !wide && parse_border(&value).is_none() { continue; }
                if let Some(meter) = meter.as_deref_mut() {
                    fund_expansion(BORDER_COMPONENTS, meter)?;
                }
                BORDER_COMPONENTS
            }
            "border-radius" => {
                if !variable && !wide && !radius::valid(name, &value) { continue; }
                &["border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius"]
            }
            "border-width" => {
                if !variable && !wide && border_width_values(&value).is_none() { continue; }
                &["border-top-width", "border-right-width", "border-bottom-width", "border-left-width"]
            }
            "border-style" => {
                if !variable && !wide && border_style_values(&value).is_none() { continue; }
                &["border-top-style", "border-right-style", "border-bottom-style", "border-left-style"]
            }
            "border-color" => {
                if !variable && !wide && border_color_values(&value).is_none() { continue; }
                &["border-top-color", "border-right-color", "border-bottom-color", "border-left-color"]
            }
            _ if border_side_components(name).is_some() => {
                if !variable && !wide && parse_border(&value).is_none() { continue; }
                border_side_components(name).unwrap()
            }
            _ if border_reset.is_some() => {
                if !variable && !wide && parse_border(&value).is_none() { continue; }
                border_reset.unwrap()
            }
            "scroll-padding" => {
                if !variable && !wide && !scroll_padding::valid(name, &value) { continue; }
                &["scroll-padding-top","scroll-padding-right","scroll-padding-bottom","scroll-padding-left"]
            }
            "scroll-margin" => {
                if !variable && !wide && !scroll_margin::valid(name, &value) { continue; }
                &["scroll-margin-top","scroll-margin-right","scroll-margin-bottom","scroll-margin-left"]
            }
            "margin" | "padding" => {
                if !variable && !wide && box_spacing::shorthand(&value, name == "margin").is_none() { continue; }
                if name == "margin" { &["margin-top","margin-right","margin-bottom","margin-left"] }
                else { &["padding-top","padding-right","padding-bottom","padding-left"] }
            }
            "inset" => {
                if !variable && !wide && inset_values(&value).is_none() { continue; }
                &["top","right","bottom","left"]
            }
            "flex" => {
                if !variable && !wide && flex_shorthand(&value).is_none() { continue; }
                &["flex-grow","flex-shrink","flex-basis"]
            }
            "flex-flow" => {
                if !variable && !wide && flex_flow_value(&value).is_none() { continue; }
                &["flex-direction", "flex-wrap"]
            }
            "place-self" => {
                if !variable && !wide && !place_self::valid(&value) { continue; }
                &["align-self", "justify-self"]
            }
            "place-items" => {
                if !variable && !wide && !place_items::valid(&value) { continue; }
                &["align-items", "justify-items"]
            }
            "place-content" => {
                if !variable && !wide && place_content_values(&value).is_none() { continue; }
                &["align-content", "justify-content"]
            }
            "gap" => {
                if !variable && !wide && gap_values(&value).is_none() { continue; }
                &["row-gap", "column-gap"]
            }
            "overflow" => {
                if !variable && !wide && overflow::specified(name, &value).is_none() { continue; }
                &["overflow-x", "overflow-y"]
            }
            "overflow-x" | "overflow-y" if query.is_some_and(overflow::property) => {
                if !variable && !wide && overflow::specified(name, &value).is_none() { continue; }
                std::slice::from_ref(&name)
            }
            "font-synthesis" => {
                if !variable && !wide && !font_choice::valid(name, &value) { continue; }
                &font_choice::SYNTHESIS_NAMES
            }
            font_variants::WHOLE => {
                if !variable && !wide && !font_choice::valid(name, &value) { continue; }
                &font_variants::LONGHANDS
            }
            "background" | "font" | "text-decoration" => {
                if !shorthand_names::valid(name, &decl.value) { continue; }
                let parts = shorthand_names::components(name).unwrap();
                if let Some(meter) = meter.as_deref_mut() { fund_expansion(parts, meter)?; }
                parts
            }
            "z-index" if !z_index::valid(&decl.value)=>continue,
            "order" if !order::valid(&decl.value)=>continue,
            name if interaction_style::property(name) && !interaction_style::valid(name,&decl.value)=>continue,
            "color" | "background-color" if !inline_color_value(&value) => continue,
            "animation-timing-function" if !inline_easing_value(&value) => continue,
            "touch-action" if touch_action::specified(&value).is_none() => continue,
            "width" | "height" | "min-width" | "min-height" if !variable && !wide && sizing_value(&value,Length::Auto).is_none() => continue,
            "max-width" | "max-height" if !variable && !wide && max_sizing_value(&value).is_none() => continue,
            "top" | "right" | "bottom" | "left" if !variable && !wide && inset_length(&value).is_none() => continue,
            s if scroll_margin::property(s) && !variable && !wide && !scroll_margin::valid(s, &value) => continue,
            s if scroll_padding::property(s) && !variable && !wide && !scroll_padding::valid(s, &value) => continue,
            s if image_placement::property(s) && !variable && !wide && !image_placement::valid(s, &value) => continue,
            s if alignment && !variable && !wide && !flex_alignment_value(s, &value) => continue,
            s if font && !variable && !wide && !font_values::valid(s, &decl.value) => continue,
            s if text && !variable && !wide && !text_values::valid(s, &decl.value) => continue,
            "row-gap" | "column-gap" if !variable && !wide && gap_length(&value).is_none() => continue,
            s if s.starts_with("margin-") && !variable && !wide && box_spacing::length(&value, true).is_none() => continue,
            s if s.starts_with("padding-") && !variable && !wide && box_spacing::length(&value, false).is_none() => continue,
            _ => std::slice::from_ref(&name),
        };
        if !variable && !wide && !finite_inline_value(name, &value, &decl.value) { continue; }
        for &longhand in expanded {
            if !winners.get(longhand).is_some_and(|(_, important)| *important && !decl.important) {
                winners.insert(longhand.into(), (order, decl.important));
            }
            order += 1;
        }
        if winners.len() > MAX_DECLARATIONS { return Err("Expanded inline CSS declaration limit reached.".into()); }
    }
    let mut names: Vec<_> = winners.into_iter().collect();
    names.sort_unstable_by_key(|(_, (order, _))| *order);
    Ok(names.into_iter().map(|(name, (_, important))| (name, important)).collect())
}

/// Existing represented image values; no loading or new image syntax.
pub(crate) fn inline_background_image_value(source: &str) -> bool {
    let value = easing_trim(source);
    ["none", "inherit", "initial", "unset", "revert", "revert-layer"].iter()
        .any(|keyword| value.eq_ignore_ascii_case(keyword))
        || custom_properties::has_var(value) && custom_properties::valid_syntax(value)
        || background_image_url(value).is_some()
}

// These initial values can be expressed faithfully without synthesizing
// missing layout or paint effects for non-default text formatting.
pub(crate) fn overflow_wrap_keyword(value: &str) -> Option<&'static str> { OverflowWrap::parse(easing_trim(value)).map(OverflowWrap::text) }

pub(crate) fn text_reset_keyword(name: &str) -> Option<&'static str> {
    match name {
        "text-transform" | "text-shadow" => Some("none"),
        _ => None,
    }
}

fn finite_inline_value(name: &str, lower: &str, raw: &str) -> bool {
    if let Some(initial) = text_reset_keyword(name) { return lower == initial; }
    match name{
                "background"|"font"|"text-decoration"|"text-decoration-line"=>shorthand_names::valid(name,raw),
                "display"=>display_value(lower).is_some(),
                "background-clip"=>background_clip::valid(lower),
                "background-origin"=>background_origin::valid(lower),
                name if radius::property(name)=>radius::valid(name,lower),
                name if scroll_margin::property(name)=>scroll_margin::valid(name,lower),
                name if scroll_padding::property(name)=>scroll_padding::valid(name,lower),
                "border"=>parse_border(lower).is_some(),
                name if border_side_components(name).is_some()=>parse_border(lower).is_some(),
                "border-style"=>border_style_values(lower).is_some(),
                name if border_channel(name)==Some(1)=>border_style_value(lower).is_some(),
                "border-color"=>border_color_values(lower).is_some(),
                name if border_channel(name)==Some(2)=>border_color_value(lower).is_some(),
                "border-width"=>border_width_values(lower).is_some(),
                name if border_width_property(name)=>border_length(lower).is_some(),
                "border-spacing"=>border_spacing_value(lower).is_some(),
                "caption-side"=>matches!(lower,"top"|"bottom"),
                "list-style-type"=>list_style_type_value(lower).is_some(),
                "text-indent"=>text_indent::parse(lower).is_some(),
                "overflow-wrap"=>OverflowWrap::parse(lower).is_some(),
                "word-break"|"line-break"|"hyphens"=>word_break::keyword(name,lower).is_some(),
                "word-spacing"=>word_spacing::parse(lower).is_some(),
                "letter-spacing"=>letter_spacing::parse(lower).is_some(),
                "box-sizing"=>matches!(lower,"content-box"|"border-box"),
                "flex-direction"=>matches!(lower,"row"|"row-reverse"|"column"|"column-reverse"),
                "flex-wrap"=>flex_wrap(lower).is_some(),
                "flex-flow"=>flex_flow_value(lower).is_some(),
                "overflow"|"overflow-x"|"overflow-y"=>overflow::specified(name,lower).is_some(),
                "flex-grow"|"flex-shrink"=>flex_factor(lower).is_some(),
                "flex-basis"=>sizing_value(lower,Length::Auto).is_some(),
                name if grid_alignment_property(name) => specified_grid_alignment(name, raw).is_some(),
                "place-items" => place_items::valid(lower),
                "place-self" => place_self::valid(lower),
                name if custom_properties::flex_alignment_property(name)=>flex_alignment_value(name,lower),
                name if font_values::property(name)=>font_values::valid(name,raw),
                name if text_values::property(name)=>text_values::valid(name,raw),
                name if font_choice::property(name)=>font_choice::valid(name,lower),
                "direction"=>matches!(lower,"ltr"|"rtl"),
                "font-size"=>font_size_length(lower).is_some(),
                "line-height"=>line_height::literal(lower,LineHeight::Normal).is_some(),
                name if image_placement::property(name)=>image_placement::valid(name,lower),
                _=>true,
            }
}

/// Parsed CSSOM block values use the same declaration/value grammar as layout.
pub(crate) fn inline_text_declarations(source:&str,supported:&[&str],meter:&mut CssBudget<'_>) -> Result<Vec<(String,String,bool)>,String> {
    let declarations=parse_declarations_inner(source,MAX_DECLARATIONS+1,true,Some(meter))?;
    if declarations.len()>MAX_DECLARATIONS{return Err("Inline CSS declaration limit reached.".into());}
    let mut result=Vec::new();
    result.try_reserve_exact(declarations.len()).map_err(|_|"Cannot reserve inline declaration block.")?;
    for decl in declarations {
        if !decl.name.starts_with("--") && supported.binary_search(&decl.name.as_str()).is_err(){continue;}
        let single=format!("{}:{}{};",decl.name,decl.value,if decl.important{" !important"}else{""});
        let names=inline_declaration_priorities(&single,supported,None,Some(meter),false)?;
        if names.is_empty(){continue;}
        let lower=decl.value.to_ascii_lowercase();
        let wide=matches!(lower.as_str(),"inherit"|"initial"|"unset"|"revert"|"revert-layer");
        let variable=if custom_properties::flex_alignment_property(&decl.name) || font_values::property(&decl.name) || text_values::property(&decl.name) {custom_properties::has_var(&decl.value)} else {lower.contains("var(")};
        if !wide&&!variable {
            let valid=finite_inline_value(&decl.name,&lower,&decl.value);
            if !valid{continue;}
        }
        let value = if decl.name == "overflow-wrap" {
            if let Some(value) = OverflowWrap::parse(easing_trim(&decl.value)) { value.text().to_owned() } else { decl.value }
        } else if let Some(value) = word_break::keyword(&decl.name, &decl.value) { value.to_owned() } else { decl.value };
        result.push((decl.name,value,decl.important));
    }
    Ok(result)
}

pub(crate) fn interaction_property(name: &str) -> bool { interaction_style::property(name) }
pub(crate) fn whitespace_component_property(name: &str) -> bool {
    matches!(name, "white-space" | "white-space-collapse" | "text-wrap-mode" | "tab-size")
}
pub(crate) fn whitespace_component_source_cost(name: &str, source: &str) -> (usize, usize) {
    let basic = source.len().saturating_mul(2);
    if name != "tab-size" { return (basic, basic); }
    let source = easing_trim(source);
    let (work, copies) = if source.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("calc(")) { sizing_math::cost(source) } else { (0, 0) };
    (basic.saturating_add(work), basic.saturating_add(copies).saturating_add(384))
}
pub(crate) fn specified_whitespace_component(name: &str, source: &str) -> Option<String> {
    if !whitespace_component_property(name) { return None; }
    let source = easing_trim(source);
    if custom_properties::has_var(source) {
        return custom_properties::valid_syntax(source).then(|| source.to_owned());
    }
    if !text_values::valid(name, source) { return None; }
    let value = source.to_ascii_lowercase();
    if name == "tab-size" {
        if let Some(end) = translate::number_end(&value) {
            let number = value[..end].parse::<f64>().ok()?;
            return Some(format!("{}{}", if number == 0.0 { 0.0 } else { number }, &value[end..]));
        }
    }
    Some(value)
}
pub(crate) fn inline_interaction_value(name:&str,value:&str)->bool{interaction_style::valid(name,value)}
pub(crate) fn specified_interaction_value(name:&str,value:&str)->Option<String>{if !interaction_style::valid(name,value){return None;}Some(if custom_properties::has_var(value){value.trim_ascii().to_owned()}else{value.trim_ascii().to_ascii_lowercase()})}

pub(crate) fn inline_color_value(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    matches!(value.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer")
        || value.contains("var(") && custom_properties::valid_syntax(&value)
        || parse_solid_color(&value).is_some()
}

fn gap_length(value: &str) -> Option<Length> {
    if value == "normal" { Some(Length::Px(0.0)) }
    else if value.starts_with("calc(") { sizing_math::length(value, false) }
    else { sizing_math::viewport_literal(value, false).or_else(|| parse_length(value, false, false)) }
}

fn gap_values(value: &str) -> Option<[Length; 2]> {
    let grouped = border_parts(value)?;
    let mut parts = grouped.iter().copied();
    let row = gap_length(parts.next()?)?;
    let column = match parts.next() { Some(part) => gap_length(part)?, None => row };
    parts.next().is_none().then_some([row, column])
}
// Shared raw declaration boundaries for the parser and native style bridge.
// This preserves quoted/parenthesized URL payloads without allocating a split
// snapshot or inventing a second interpretation of semicolons.
pub(crate) struct DeclarationItems<'a> {
    source: &'a str,
    chars: std::str::CharIndices<'a>,
    start: usize,
    quote: char,
    depth: usize,
    escaped: bool,
    open_comment: bool,
    finished: bool,
}
pub(crate) fn declaration_items(source: &str) -> DeclarationItems<'_> {
    DeclarationItems { source, chars: source.char_indices(), start: 0, quote: '\0', depth: 0, escaped: false, open_comment: false, finished: false }
}
impl DeclarationItems<'_> {
    pub(crate) fn complete(&self) -> bool { self.finished && self.quote == '\0' && self.depth == 0 && !self.escaped && !self.open_comment }
}
impl<'a> Iterator for DeclarationItems<'a> {
    type Item = &'a str;
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let (index, character) = match self.chars.next() {
                Some(next) => next,
                None if !self.finished => { self.finished = true; (self.source.len(), ';') },
                None => return None,
            };
            if self.escaped { self.escaped = false; continue; }
            if self.quote != '\0' {
                if character == '\\' { self.escaped = true; }
                else if character == self.quote { self.quote = '\0'; }
                continue;
            }
            if matches!(character, '\'' | '"') { self.quote = character; continue; }
            if character == '/' && self.chars.as_str().starts_with('*') {
                self.chars.next();
                self.open_comment = true;
                while let Some((_, next)) = self.chars.next() {
                    if next == '*' && self.chars.as_str().starts_with('/') {
                        self.chars.next(); self.open_comment = false; break;
                    }
                }
                continue;
            }
            if matches!(character,'('| '[' | '{') { self.depth += 1; }
            if matches!(character,')'| ']' | '}') { self.depth = self.depth.saturating_sub(1); }
            if character != ';' || self.depth != 0 { continue; }
            let item = &self.source[self.start..index];
            self.start = (index + 1).min(self.source.len());
            return Some(item);
        }
    }
}
pub(crate) fn declaration_priority(value: &str) -> (&str, bool) {
    easing_priority(value)
}
/// A font inside of its rule and a path are as long as the sheet allows.
fn value_limit(name: &str, value: &str) -> usize {
    let embeds = name == "src" && value.as_bytes().windows(5).any(|part| part.eq_ignore_ascii_case(b"data:"));
    if embeds || matches!(name, "d" | "clip-path") { StylesheetLimits::default().sheet_bytes } else { 2_048 }
}

fn parse_declarations_bounded(source:&str,maximum:usize)->Vec<Declaration> {
    parse_declarations_inner(source,maximum,true,None).expect("unmetered declarations")
}
fn parse_declarations_inner(source:&str,maximum:usize,validate_values:bool,
    mut transform_meter:Option<&mut CssBudget<'_>>)->Result<Vec<Declaration>,String> {
    let source = without_comments(source);
    let mut declarations = Vec::new();
    for item in declaration_items(&source) {
        if let Some((name, value)) = item.split_once(':') {
            let raw_name = if ["justify-items", "justify-self"].iter().any(|property| name.trim().eq_ignore_ascii_case(property)) || name.trim().eq_ignore_ascii_case("animation-timing-function") || (name.trim().eq_ignore_ascii_case("white-space") || name.trim().eq_ignore_ascii_case("white-space-collapse") || name.trim().eq_ignore_ascii_case("text-wrap-mode") || name.trim().eq_ignore_ascii_case("tab-size")) { easing_trim(name) } else { name.trim() };
            if raw_name.len() > 64 { continue; }
            let name = if raw_name.starts_with("--") { raw_name.to_owned() } else { raw_name.to_ascii_lowercase() };
            let name = match name.as_str() { "word-wrap" => "overflow-wrap".to_owned(), "font-stretch" => "font-width".to_owned(), _ => name };
            let (value, important) = if matches!(name.as_str(), "animation-timing-function" | "white-space" | "white-space-collapse" | "text-wrap-mode" | "tab-size") || grid_alignment_property(&name) || name.starts_with("--") { easing_priority(value) } else { declaration_priority(value) };
            let custom = name.starts_with("--");
            if !name.is_empty() && name.len() <= 64 && value.len() <= value_limit(&name, value) && (!value.is_empty() || custom)
                && (!custom || custom_properties::custom_name(&name))
                && (name != "overflow-wrap" || overflow_wrap::valid(value))
                && (!word_break::property(&name) || word_break::valid(&name, value))
                && (name != "position" || position::valid_declaration(value))
                && (name != "touch-action" || touch_action::specified(value).is_some())
                && (!(custom || value.to_ascii_lowercase().contains("var(")) || custom_properties::valid_syntax(&value)) {
                if matches!(name.as_str(), "transform" | "translate") && validate_values {
                    if let Some(meter) = transform_meter.as_deref_mut() {
                        translate::preflight(meter, name.len().saturating_add(value.len()))?;
                    }
                    if !(if name == "translate" { translate::valid_individual_declaration(value) } else { translate::valid_declaration(value) }) {continue;}
                }
                if name == "opacity" && validate_values {
                    if let Some(meter) = transform_meter.as_deref_mut() {
                        meter.source(name.len().saturating_add(value.len()))?;
                    }
                    if !opacity::valid_declaration(value) { continue; }
                }
                declarations.push(Declaration {
                    name,
                    value: value.to_owned(),
                    important,
                    stylesheet: None,
                });
            }
        }
        if declarations.len() == maximum {
            break;
        }
    }
    Ok(declarations)
}

fn parse_length(value: &str, auto: bool, negative: bool) -> Option<Length> {
    let value = value.trim().to_ascii_lowercase();
    if auto && value == "auto" {
        return Some(Length::Auto);
    }
    let (number, unit) = if let Some(number) = value.strip_suffix("rem") {
        (number, "rem")
    } else if let Some(number) = value.strip_suffix("px") {
        (number, "px")
    } else if let Some(number) = value.strip_suffix("em") {
        (number, "em")
    } else if let Some(number) = value.strip_suffix("pt") {
        (number, "pt")
    } else if let Some(number) = value.strip_suffix("pc") {
        (number, "pc")
    } else if let Some(number) = value.strip_suffix('%') {
        (number, "%")
    } else {
        let end = translate::number_end(&value)?;
        let unit = &value[end..];
        if sizing_math::physical_factor(unit).is_some() {
            (&value[..end], unit)
        } else {
            (value.as_str(), "")
        }
    };
    let number: f32 = number.trim().parse().ok()?;
    if !number.is_finite() || (!negative && number < 0.0) || (unit.is_empty() && number != 0.0) {
        return None;
    }
    length_with_unit(number, unit)
}

fn length_with_unit(number: f32, unit: &str) -> Option<Length> {
    if let Some(factor) = sizing_math::physical_factor(unit) {
        // Convert before applying the existing pixel coordinate bound. Raw
        // dimensions below one pixel per unit must not lose their magnitude.
        let pixels = number as f64 * factor;
        return pixels.is_finite().then(|| Length::Px(pixels.clamp(-10_000.0, 10_000.0) as f32));
    }
    let number = number.clamp(-10_000.0, 10_000.0);
    Some(match unit {
        "%" => Length::Percent(number),
        "em" => Length::Em(number),
        "rem" => Length::Rem(number),
        "pt" => Length::Px(number * (96.0 / 72.0)),
        "pc" => Length::Px(number * 16.0),
        "px" | "" => Length::Px(number),
        _ => return None,
    })
}

fn html_pixels(value: &str) -> Option<f32> {
    let value = value.trim().parse::<f32>().ok()?;
    (value.is_finite() && value >= 0.0).then_some(value.min(10_000.0))
}

fn html_dimension(value: &str) -> Option<Length> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        Some(Length::Percent(html_pixels(percent)?))
    } else {
        Some(Length::Px(html_pixels(value)?))
    }
}

fn four<T: Copy>(values: &[T]) -> Option<[T; 4]> {
    Some(match values {
        [a] => [*a; 4],
        [a, b] => [*a, *b, *a, *b],
        [a, b, c] => [*a, *b, *c, *b],
        [a, b, c, d] => [*a, *b, *c, *d],
        _ => return None,
    })
}

fn inset_length(value: &str) -> Option<Length> {
    let value = value.trim_ascii();
    if !value.eq_ignore_ascii_case("auto")
        && !value.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("calc(")) {
        let end = translate::number_end(value)?;
        if !matches!(value[end..].to_ascii_lowercase().as_str(),
            "" | "px" | "pt" | "pc" | "in" | "cm" | "mm" | "q" | "em" | "rem" | "%" | "vw" | "vh") {
            return None;
        }
    }
    box_spacing::length(value, true)
}

fn inset_values(value: &str) -> Option<[Length; 4]> {
    let parts = border_parts(value)?;
    let mut values = [Length::Auto; 4];
    for (slot, part) in values.iter_mut().zip(&parts) {
        *slot = inset_length(part)?;
    }
    four(&values[..parts.len()])
}

fn border_width_property(name: &str) -> bool {
    matches!(name, "border-width" | "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width")
}
fn border_width_values(value: &str) -> Option<[Length; 4]> {
    let values: Option<Vec<_>> = value.split_ascii_whitespace().take(5).map(border_length).collect();
    values.and_then(|values| four(&values))
}
fn border_style_value(value: &str) -> Option<bool> {
    match value { "solid" => Some(true), "none" | "hidden" => Some(false), _ => None }
}
fn border_style_values(value: &str) -> Option<[bool; 4]> {
    let values: Option<Vec<_>> = value.split_ascii_whitespace().take(5).map(border_style_value).collect();
    values.and_then(|values| four(&values))
}
fn border_color_values(value: &str) -> Option<[(Option<u32>, u8); 4]> {
    let values = border_parts(value).and_then(|parts| parts.into_iter().map(border_color_value).collect::<Option<Vec<_>>>());
    values.and_then(|values| four(&values))
}
fn border_channel(name: &str) -> Option<usize> {
    if border_width_property(name) { return Some(0); }
    match name {
        "border-style" | "border-top-style" | "border-right-style" | "border-bottom-style" | "border-left-style" => Some(1),
        "border-color" | "border-top-color" | "border-right-color" | "border-bottom-color" | "border-left-color" => Some(2),
        _ => None,
    }
}
fn border_side_components(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "border-top" => &["border-top-width", "border-top-style", "border-top-color"],
        "border-right" => &["border-right-width", "border-right-style", "border-right-color"],
        "border-bottom" => &["border-bottom-width", "border-bottom-style", "border-bottom-color"],
        "border-left" => &["border-left-width", "border-left-style", "border-left-color"],
        _ => return None,
    })
}
fn border_reset_components(name: &str, query: &str) -> Option<&'static [&'static str]> {
    if name == "border" {
        if let Some(parts) = border_side_components(query) { return Some(parts); }
    }
    let channel = border_channel(query)?;
    if name == "border" { return priority_components(["border-width", "border-style", "border-color"][channel]); }
    let parts = border_side_components(name)?;
    let parts = &parts[channel..channel + 1];
    (priority_components(query).is_some() || parts.contains(&query)).then_some(parts)
}
fn border_length(value: &str) -> Option<Length> {
    match value {
        "thin" => Some(Length::Px(1.0)),
        "medium" => Some(Length::Px(3.0)),
        "thick" => Some(Length::Px(5.0)),
        _ => parse_length(value, false, false).filter(|value| !matches!(value, Length::Percent(_))),
    }
}

fn flex_factor(value: &str) -> Option<f32> {
    value
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| n.min(10_000.0))
}

fn flex_direction(value: &str) -> Option<FlexDirection> {
    match value {
        "row" => Some(FlexDirection::Row),
        "row-reverse" => Some(FlexDirection::RowReverse),
        "column" => Some(FlexDirection::Column),
        "column-reverse" => Some(FlexDirection::ColumnReverse),
        _ => None,
    }
}

fn flex_wrap(value: &str) -> Option<(bool, bool)> {
    match value {
        "nowrap" => Some((false, false)),
        "wrap" => Some((true, false)),
        "wrap-reverse" => Some((true, true)),
        _ => None,
    }
}

fn flex_pack(value: &str) -> Option<FlexPack> { content_pack(value, false) }
fn justify_pack(value: &str) -> Option<FlexPack> { content_pack(value, true) }

fn content_pack(value: &str, physical_positions: bool) -> Option<FlexPack> {
    let mut words = value.split_ascii_whitespace();
    if let (Some(mode @ ("safe" | "unsafe")), Some(position), None) = (words.next(), words.next(), words.next()) {
        let position = match position {
            "start" => FlexContentPosition::Start, "end" => FlexContentPosition::End,
            "flex-start" => FlexContentPosition::FlexStart, "flex-end" => FlexContentPosition::FlexEnd,
            "center" => FlexContentPosition::Center,
            "left" if physical_positions => FlexContentPosition::Left,
            "right" if physical_positions => FlexContentPosition::Right,
            _ => return None,
        };
        return Some(if mode == "safe" { FlexPack::Safe(position) } else { FlexPack::Unsafe(position) });
    }
    match value {
        "flex-start" | "normal" => Some(FlexPack::Start),
        "flex-end" => Some(FlexPack::End),
        "start" => Some(FlexPack::LogicalStart),
        "end" => Some(FlexPack::LogicalEnd),
        "center" => Some(FlexPack::Center),
        "left" if physical_positions => Some(FlexPack::Left),
        "right" if physical_positions => Some(FlexPack::Right),
        "space-between" => Some(FlexPack::Between),
        "space-around" => Some(FlexPack::Around),
        "space-evenly" => Some(FlexPack::Evenly),
        "stretch" => Some(FlexPack::Stretch),
        _ => None,
    }
}

fn flex_align(value: &str) -> Option<FlexAlign> { item_alignment(value, false) }
fn flex_self_align(value: &str) -> Option<FlexAlign> { item_alignment(value, true) }

fn item_alignment(value: &str, self_property: bool) -> Option<FlexAlign> {
    let mut words = value.split_ascii_whitespace();
    let components = (words.next(), words.next(), words.next());
    if matches!(components, (Some("first"), Some("baseline"), None) | (Some("baseline"), Some("first"), None)) {
        return Some(FlexAlign::Baseline);
    }
    if let (Some(mode @ ("safe" | "unsafe")), Some(position), None) = components {
        let position = match position {
            "start" => FlexPosition::Start, "end" => FlexPosition::End,
            "self-start" => FlexPosition::SelfStart, "self-end" => FlexPosition::SelfEnd,
            "flex-start" => FlexPosition::FlexStart, "flex-end" => FlexPosition::FlexEnd,
            "center" => FlexPosition::Center,
            "normal" if self_property => FlexPosition::Normal,
            _ => return None,
        };
        return Some(if mode == "safe" { FlexAlign::Safe(position) } else { FlexAlign::Unsafe(position) });
    }
    match value {
        "baseline" => Some(FlexAlign::Baseline),
        "normal" | "stretch" => Some(FlexAlign::Stretch),
        "flex-start" => Some(FlexAlign::Start),
        "start" => Some(FlexAlign::LogicalStart),
        "self-start" => Some(FlexAlign::SelfStart),
        "self-end" => Some(FlexAlign::SelfEnd),
        "flex-end" => Some(FlexAlign::End),
        "end" => Some(FlexAlign::LogicalEnd),
        "center" => Some(FlexAlign::Center),
        _ => None,
    }
}

// Logical content components may contain two tokens each. Reject extra tokens
// before searching component boundaries; baseline content is not implemented.
fn place_content_values(value: &str) -> Option<[&str; 2]> {
    let count = value.split_ascii_whitespace().take(5).count();
    if count == 0 || count > 4 { return None; }
    if flex_pack(value).is_some() && justify_pack(value).is_some() {
        return Some([value, value]);
    }
    for (index, ch) in value.char_indices() {
        if !ch.is_ascii_whitespace() || index > 0 && value.as_bytes()[index - 1].is_ascii_whitespace() { continue; }
        let first = value[..index].trim_ascii();
        let second = value[index..].trim_ascii();
        if flex_pack(first).is_some() && justify_pack(second).is_some() {
            return Some([first, second]);
        }
    }
    None
}

fn flex_alignment_value(name: &str, value: &str) -> bool {
    match name {
        "place-items" => place_items::valid(value),
        "place-self" => place_self::valid(value),
        "place-content" => place_content_values(value).is_some(),
        "justify-content" => justify_pack(value).is_some(),
        "align-content" => flex_pack(value).is_some(),
        "align-items" => flex_align(value).is_some(),
        "align-self" => value == "auto" || flex_self_align(value).is_some(),
        _ => false,
    }
}

fn flex_shorthand(value: &str) -> Option<(f32, f32, Length)> {
    match value {
        "none" => return Some((0.0, 0.0, Length::Auto)),
        "auto" => return Some((1.0, 1.0, Length::Auto)),
        "initial" => return Some((0.0, 1.0, Length::Auto)),
        _ => {}
    }
    let mut factors = Vec::new();
    let mut basis = None;
    let mut factors_ended = false;
    let mut count = 0;
    for part in border_parts(value)? {
        count += 1;
        if count > 3 {
            return None;
        }
        if factors.len() < 2 {
            if let Some(factor) = flex_factor(part) {
                if factors_ended {
                    return None;
                }
                factors.push(factor);
                continue;
            }
        }
        if basis.is_some() {
            return None;
        }
        basis = Some(sizing_value(part,Length::Auto)?);
        factors_ended = !factors.is_empty();
    }
    if count == 0 {
        return None;
    }
    Some((
        factors.first().copied().unwrap_or(1.0),
        factors.get(1).copied().unwrap_or(1.0),
        basis.unwrap_or(Length::Percent(0.0)),
    ))
}

fn display_value(value:&str)->Option<Display>{
    if let Some(alias)=typed_values::math_display(value){return Some(if alias=="block math"{Display::Block}else{Display::Inline});}
    Some(match value{
    "none"=>Display::None,"block"|"list-item"|"table-caption"=>Display::Block,"inline"=>Display::Inline,"inline-block"=>Display::InlineBlock,"inline-flex"=>Display::InlineFlex,"flex"=>Display::Flex,"grid"=>Display::Grid,"table"=>Display::Table,"table-row-group"|"table-header-group"|"table-footer-group"=>Display::TableRowGroup,"table-row"=>Display::TableRow,"table-cell"=>Display::TableCell,_=>return None,
})}
fn list_style_type_value(value: &str) -> Option<ListStyle> {
    Some(match value {
        "none" => ListStyle::None,
        "decimal" => ListStyle::Decimal,
        "decimal-leading-zero" => ListStyle::DecimalLeadingZero,
        "lower-alpha" => ListStyle::LowerAlpha,
        "lower-latin" => ListStyle::LowerLatin,
        "upper-alpha" => ListStyle::UpperAlpha,
        "upper-latin" => ListStyle::UpperLatin,
        "lower-roman" => ListStyle::LowerRoman,
        "upper-roman" => ListStyle::UpperRoman,
        "disc" => ListStyle::Disc,
        "circle" => ListStyle::Circle,
        "square" => ListStyle::Square,
        _ => return None,
    })
}
fn border_spacing_value(value: &str) -> Option<[Length; 2]> {
    let values: Option<Vec<_>> = value
        .split_ascii_whitespace()
        .take(3)
        .map(|v| parse_length(v, false, false).filter(|v| !matches!(v, Length::Percent(_))))
        .collect();
    match values?.as_slice() {
        [all] => Some([*all; 2]),
        [horizontal, vertical] => Some([*horizontal, *vertical]),
        _ => None,
    }
}
fn flex_flow_value(value:&str)->Option<(FlexDirection,bool,bool)>{
    let mut direction=None;let mut wrap=None;let mut count=0;
    for part in value.split_ascii_whitespace(){count+=1;if let Some(value)=flex_direction(part){if direction.replace(value).is_some(){return None;}}else if let Some(value)=flex_wrap(part){if wrap.replace(value).is_some(){return None;}}else{return None;}}
    let (wrap,reverse)=wrap.unwrap_or((false,false));
    (count!=0).then_some((direction.unwrap_or(FlexDirection::Row),wrap,reverse))
}
fn max_sizing_value(value:&str)->Option<Option<Length>>{
    let value=value.trim();if value.eq_ignore_ascii_case("none"){return Some(None);}
    if value.starts_with("calc("){return sizing_math::length(value,false).map(Some);}
    if let Some(value)=sizing_math::viewport_literal(value,false){return Some(Some(value));}
    if !value.is_ascii()||value.bytes().any(|b|b.is_ascii_whitespace()){return None;}
    parse_length(value,false,false).map(Some)
}

// Shared finite sizing grammar for literal and substituted longhands. Separate
// tokens cannot form a dimension, including var(--number)px after substitution.
fn sizing_value(value: &str, parent: Length) -> Option<Length> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("inherit") { return Some(parent); }
    if value.eq_ignore_ascii_case("initial") || value.eq_ignore_ascii_case("unset") {
        return Some(Length::Auto);
    }
    if value.to_ascii_lowercase().starts_with("calc("){return sizing_math::length(value,false);}
    if let Some(value)=sizing_math::viewport_literal(value,false){return Some(value);}
    if !value.is_ascii() || value.bytes().any(|byte|byte.is_ascii_whitespace()) { return None; }
    parse_length(value,true,false)
}

// Shared finite font-size grammar for literal and substituted longhands.
// Font-size em/% use the parent's computed size; rem uses the current root
// metric (the initial root metric while computing the root's own font-size).
fn font_size_length(value:&str)->Option<Length> {
    // Validate independently of the viewport: admission cannot reject a valid
    // value just because its computed reference is unavailable at this stage.
    // Only calc() may contain internal whitespace; var(--n)px stays two tokens.
    if value.starts_with("calc(") { return sizing_math::length(value,false); }
    if !value.is_ascii() || value.bytes().any(|byte|byte.is_ascii_whitespace()) {return None;}
    Some(match value {
        "inherit"|"unset"=>Length::Percent(100.0),
        "initial"|"medium"=>Length::Px(INITIAL_FONT_SIZE),
        "xx-small"=>Length::Px(9.0),"x-small"=>Length::Px(10.0),"small"=>Length::Px(13.0),
        "large"=>Length::Px(18.0),"x-large"=>Length::Px(24.0),"xx-large"=>Length::Px(32.0),
        "smaller"=>Length::Percent(80.0),"larger"=>Length::Percent(120.0),
        _=>sizing_math::viewport_literal(value,false).or_else(||parse_length(value,false,false))?,
    })
}
fn font_size_computed(length:Length,parent:f32,root:f32,environment:Option<MediaEnvironment>)->Option<f32> {
    sizing_math::resolve_viewport(length,environment).resolve(parent,parent,root)
        .filter(|size|size.is_finite()).map(|size|size.clamp(1.0,256.0))
}
fn font_size_value(value:&str,parent:f32,root:f32)->Option<f32> {
    font_size_computed(font_size_length(value)?,parent,root,None)
}

/// Apply the existing finite font shorthand once. Its line-height component
/// participates in the same stylesheet checkpoint as the longhand.
fn font_size_available(value:&str,parent:bool,root:bool)->bool {
    // This is a validated size, so em/rem can occur only as unit tokens.
    // Keep dependencies even when arithmetic cancels a coefficient to zero.
    let bytes=value.as_bytes();
    let em=bytes.windows(2).enumerate().any(|(i,unit)|unit==b"em"&&(i==0||bytes[i-1]!=b'r'));
    (root || !value.contains("rem")) && (parent || !(em || value.contains('%')
        || matches!(value,"inherit"|"unset"|"larger"|"smaller")))
}
fn apply_font(style: &mut Style, parent: &Style, declaration: &Declaration, value: &str) -> bool {
    apply_font_with_availability(style,parent,declaration,value,&mut true,true,true)
}
fn apply_font_with_availability(style: &mut Style,parent:&Style,declaration:&Declaration,value:&str,known:&mut bool,parent_known:bool,root_known:bool)->bool {
    if matches!(value, "inherit" | "unset") {
        *known=parent_known;
        style.font_size = parent.font_size;
        style.font_families = parent.font_families.clone();
        style.font_weight = parent.font_weight;
        style.bold = parent.bold;
        (style.italic, style.font_choice.angle) = (parent.italic, parent.font_choice.angle);
        style.line_height = parent.line_height;
    } else if value == "initial" {
        *known=true;
        style.font_size = INITIAL_FONT_SIZE;
        style.font_families = vec!["serif".into()];
        style.font_weight = 400;
        style.bold = false;
        style.set_slant(crate::fonts::Slant::UPRIGHT);
        style.line_height = LineHeight::Normal;
    } else if let Some((size, line, families, weight, slant, _)) =
        font_shorthand(&declaration.value, parent.font_weight)
    {
        *known=font_size_available(&size.to_ascii_lowercase(),parent_known,root_known);
        style.font_families = families;
        style.font_weight = weight;
        style.bold = weight >= 600;
        style.set_slant(slant);
        style.line_height = LineHeight::Normal;
        apply(style,parent,&Declaration {
            name: "font-size".into(), value: size, important: false,
            stylesheet: declaration.stylesheet,
        },true);
        if let Some(line) = line {
            if let Some(value) = line_height::literal(&line,parent.line_height) {
                style.line_height = value;
            }
        }
    } else { return false; }
    true
}

fn apply(style: &mut Style, parent: &Style, declaration: &Declaration, has_element_parent: bool) {
    let source = if matches!(declaration.name.as_str(), "white-space" | "white-space-collapse" | "text-wrap-mode" | "tab-size") { easing_trim(&declaration.value) } else { declaration.value.trim() };
    let value = source.to_ascii_lowercase();
    if scroll_padding::property(&declaration.name) {
        scroll_padding::apply(style, parent, &declaration.name, &value);
        return;
    }
    if scroll_margin::property(&declaration.name) {
        scroll_margin::apply(style, parent, &declaration.name, &value);
        return;
    }
    if image_placement::property(&declaration.name) {
        image_placement::apply(style, parent, &declaration.name, &value, has_element_parent);
        return;
    }
    if declaration.name == "caption-side" {
        match value.as_str() {
            "top" | "initial" => style.caption_bottom = false,
            "bottom" => style.caption_bottom = true,
            "inherit" | "unset" => style.caption_bottom = parent.caption_bottom,
            _ => {}
        }
        return;
    }
    let border = custom_properties::border_property(&declaration.name);
    let inset = custom_properties::inset_property(&declaration.name);
    let alignment = custom_properties::flex_alignment_property(&declaration.name);
    if (custom_properties::layout_property(&declaration.name) || box_spacing::property(&declaration.name) || border || inset)
        && matches!(value.as_str(), "inherit" | "initial" | "unset") {
        custom_properties::reset_box(style,parent,&declaration.name,value=="inherit" && (!(border || inset || alignment) || has_element_parent));
        return;
    }
    match declaration.name.as_str() {
        "display" => {if let Some(parsed)=display_value(&value){style.display=parsed;style.display_alias=typed_values::display_alias(&value);}},
        "overflow" | "overflow-x" | "overflow-y" => { overflow::apply(style, parent, &declaration.name, &value); }
        "inset" => {
            if let Some(values) = inset_values(&value) {
                style.inset = values;
            }
        }
        "top" | "right" | "bottom" | "left" => {
            let side = match declaration.name.as_str() {
                "top" => 0,
                "right" => 1,
                "bottom" => 2,
                _ => 3,
            };
            if let Some(length) = inset_length(&value) {
                style.inset[side] = length;
            }
        }
        "color" => {
            // color is inherited; currentColor on color itself is inherit.
            // Keep the finite initial palette rather than adding system colors.
            if matches!(value.as_str(), "inherit" | "unset" | "currentcolor") {
                style.color = parent.color;
            } else if value == "initial" {
                style.color = Style::default().color;
            } else if let Some(color) = color(&value) {
                style.color = color;
            }
        }
        "background-color" => {
            if value == "inherit" {
                style.background = parent.background;
                style.background_current_color = parent.background_current_color;
            } else if value == "currentcolor" {
                style.background = Some(style.color);
                style.background_current_color = true;
            } else if matches!(value.as_str(), "none" | "initial" | "unset") {
                style.background = None;
                style.background_current_color = false;
            } else if let Some(color) = background_color_value(&value) {
                style.background = color;
                style.background_current_color = false;
            }
        }
        "background-image" => {
            if value == "inherit" {
                style.background_image = parent.background_image.clone();
            } else if matches!(value.as_str(), "none" | "initial" | "unset") {
                style.background_image = None;
            } else if let Some(url) = background_image_url(&declaration.value) {
                style.background_image = Some(BackgroundImage {
                    url,
                    stylesheet: declaration.stylesheet,
                });
            }
        }
        "background" => {
            if value == "inherit" {
                style.background = parent.background;
                style.background_current_color = parent.background_current_color;
                style.background_image = parent.background_image.clone();
                style.background_clip = parent.background_clip;
                style.background_origin = parent.background_origin;
                style.background_repeat = parent.background_repeat;
                style.background_position = parent.background_position;
                style.background_size = parent.background_size;
            } else if matches!(value.as_str(), "initial" | "unset") {
                custom_properties::reset_box(style, parent, "background", false);
            } else if let Some(background) = background_shorthand::parse(&declaration.value) {
                background_shorthand::apply(style, background, declaration.stylesheet);
            }
        }
        "font" => {
            apply_font(style,parent,declaration,&value);
        }
        "font-family" => {
            if matches!(value.as_str(), "inherit" | "unset") {
                style.font_families = parent.font_families.clone();
            } else if value == "initial" {
                style.font_families = vec!["serif".into()];
            } else if let Some(families) = font_families(&declaration.value) {
                style.font_families = families;
            }
        }
        "font-size" => {
            if let Some(size)=font_size_value(&value,parent.font_size,style.root_font_size) {style.font_size=size;}
        }
        "font-weight" => {
            if let Some(weight) = font_weight(&value, parent.font_weight) {
                style.font_weight = weight;
                style.bold = weight >= 600;
            }
        }
        "font-style" => match value.as_str() {
            "initial" => style.set_slant(crate::fonts::Slant::UPRIGHT),
            "inherit" | "unset" => (style.italic, style.font_choice.angle) = (parent.italic, parent.font_choice.angle),
            _ => if let Some(slant) = font_slant(&value) { style.set_slant(slant); },
        },
        // A line that is not named is reset, which leaves only the one that the
        // parent draws through its content.
        "text-decoration" | "text-decoration-line" => match value.as_str() {
            "none" => style.underline = false,
            "inherit" | "initial" | "unset" => custom_properties::reset_box(style, parent, "text-decoration", false),
            _ => if let Some(underline) = shorthand_names::line(&declaration.name, &value) {
                style.underline = underline || parent.underline;
            },
        }
        "text-align" | "unicode-bidi" | "white-space" | "white-space-collapse" | "text-wrap-mode" | "tab-size" => {
            text_values::literal(style, has_element_parent.then_some(parent), &declaration.name, &value);
        }
        "line-height" => {
            if let Some(value) = line_height::literal(&value,parent.line_height) {style.line_height=value;}
        }
        "border-spacing" => {
            if let Some(value) = border_spacing_value(&value) { style.border_spacing = value; }
        }
        "list-style-type" => {
            match value.as_str() {
                "initial" => style.list_style = ListStyle::Disc,
                "inherit" | "unset" => style.list_style = parent.list_style,
                _ => if let Some(parsed) = list_style_type_value(&value) {
                    style.list_style = parsed;
                },
            }
        }
        "list-style" => {
            match value.as_str() {
                "initial" => style.list_style = ListStyle::Disc,
                "inherit" | "unset" => style.list_style = parent.list_style,
                _ => for part in value.split_ascii_whitespace() {
                    if let Some(value) = list_style_type_value(part) { style.list_style = value; }
                }
            }
        }
        "margin" => {
            if let Some(values) = box_spacing::shorthand(&value, true) {
                style.margin = values;
            }
        }
        "padding" => {
            if let Some(values) = box_spacing::shorthand(&value, false) {
                style.padding = values;
            }
        }
        "width" => {if let Some(value)=sizing_value(&value,parent.width){style.width=value;}}
        "height" => {if let Some(value)=sizing_value(&value,parent.height){style.height=value;}}
        "min-width" => {if let Some(value)=sizing_value(&value,parent.min_width){style.min_width=value;}}
        "min-height" => {if let Some(value)=sizing_value(&value,parent.min_height){style.min_height=value;}}
        "max-width" => {if let Some(value)=max_sizing_value(&value){style.max_width=value;}}
        "max-height" => {if let Some(value)=max_sizing_value(&value){style.max_height=value;}}
        "box-sizing" => match value.as_str() {
            "content-box" | "initial" | "unset" => style.border_box = false,
            "border-box" => style.border_box = true,
            "inherit" => style.border_box = parent.border_box,
            _ => {}
        },
        "flex-direction" => {
            if let Some(value) = flex_direction(&value) {
                style.flex_direction = value;
            }
        }
        "flex-wrap" => {
            if let Some(value) = flex_wrap(&value) {
                (style.flex_wrap, style.flex_wrap_reverse) = value;
            }
        }
        "flex-flow"=>{if let Some((direction,wrap,reverse))=flex_flow_value(&value){style.flex_direction=direction;style.flex_wrap=wrap;style.flex_wrap_reverse=reverse;}}
        "place-content" => {
            if let Some(values) = place_content_values(&value) {
                for (name, value) in ["align-content", "justify-content"].into_iter().zip(values) {
                    apply(style, parent, &Declaration { name: name.into(), value: value.into(), important: declaration.important, stylesheet: declaration.stylesheet }, has_element_parent);
                }
            }
        }
        "justify-content" => {
            if let Some(pack) = justify_pack(&value) {
                style.justify_content = pack;
                style.grid_auto_stretch = matches!(value.as_str(), "normal" | "stretch");
            }
        }
        "align-content" => {
            if value == "normal" {
                style.align_content = FlexPack::Stretch;
            } else if let Some(value) = flex_pack(&value) {
                style.align_content = value;
            }
        }
        "align-items" => {
            if let Some(value) = flex_align(&value) {
                style.align_items = value;
            }
        }
        "align-self" => {
            if value == "auto" {
                style.align_self = None;
            } else if let Some(value) = flex_self_align(&value) {
                style.align_self = Some(value);
            }
        }
        "flex-grow" => {
            if let Some(value) = flex_factor(&value) {
                style.flex_grow = value;
            }
        }
        "flex-shrink" => {
            if let Some(value) = flex_factor(&value) {
                style.flex_shrink = value;
            }
        }
        "flex-basis" => {
            if let Some(value) = sizing_value(&value,parent.flex_basis) {
                style.flex_basis = value;
            }
        }
        "flex" => {
            if let Some((grow, shrink, basis)) = flex_shorthand(&value) {
                style.flex_grow = grow;
                style.flex_shrink = shrink;
                style.flex_basis = basis;
            }
        }
        "gap" => {
            if let Some(gap) = gap_values(&value) { style.gap = gap; }
        }
        "row-gap" | "column-gap" => {
            if let Some(value) = gap_length(&value) {
                style.gap[usize::from(declaration.name == "column-gap")] = value;
            }
        }
        "border" => apply_border(style, None, &value),
        "border-width" => {
            if let Some(values) = border_width_values(&value) {
                style.border_width = values;
            }
        }
        "border-color" => {
            if let Some(values) = border_color_values(&value) {
                style.border_color = values.map(|(rgb,_)|rgb);
                style.border_alpha = values.map(|(_,alpha)|alpha);
            }
        }
        "border-style" => {
            if let Some(values) = border_style_values(&value) {
                style.border_solid = values;
            }
        }
        name => {
            if let Some(sides) = box_spacing::logical_sides(name, style.spacing_rtl) {
                let margin = name.starts_with("margin-");
                if let Some(values) = box_spacing::logical_values(&value, margin, sides.len()) {
                    let edges = if margin { &mut style.margin } else { &mut style.padding };
                    for (&side, value) in sides.iter().zip(values) {
                        edges[side] = value;
                    }
                }
                return;
            }
            for (side, index) in [("top", 0), ("right", 1), ("bottom", 2), ("left", 3)] {
                if name == format!("margin-{side}") {
                    if let Some(value) = box_spacing::length(&value, true) {
                        style.margin[index] = value;
                    }
                } else if name == format!("padding-{side}") {
                    if let Some(value) = box_spacing::length(&value, false) {
                        style.padding[index] = value;
                    }
                } else if name == format!("border-{side}") {
                    apply_border(style, Some(index), &value);
                } else if name == format!("border-{side}-width") {
                    if let Some(value) = border_length(&value) {
                        style.border_width[index] = value;
                    }
                } else if name == format!("border-{side}-color") {
                    if let Some((rgb,alpha)) = border_color_value(&value) {
                        style.border_color[index] = rgb;
                        style.border_alpha[index] = alpha;
                    }
                } else if name == format!("border-{side}-style") {
                    if let Some(value) = border_style_value(&value) { style.border_solid[index] = value; }
                }
            }
        }
    }
}

fn apply_border(style: &mut Style, side: Option<usize>, value: &str) {
    let Some((width,solid,rgb,alpha))=parse_border(value) else {return;};
    for index in 0..4 {
        if side.is_none() || side == Some(index) {
            style.border_width[index] = width;
            style.border_solid[index] = solid;
            style.border_color[index] = rgb;
            style.border_alpha[index] = alpha;
        }
    }
}

// Border component boundaries are whitespace outside functions. Splitting an
// rgba() at its internal spaces would turn a single color into several tokens.
// The existing declaration/output limit also bounds this finite scanner.
fn border_parts(value:&str)->Option<Vec<&str>> {
    if value.len()>MAX_GROUPED_BOX_BYTES {return None;}
    let mut result=Vec::new();let mut start=None;let mut depth=0usize;
    for (index,ch) in value.char_indices() {
        if ch.is_ascii_whitespace() && depth==0 {
            if let Some(start)=start.take() {
                if result.len()==4 {return None;}result.push(&value[start..index]);
            }
            continue;
        }
        if start.is_none() {start=Some(index);}
        match ch {
            '('=>{depth+=1;if depth>8{return None;}},
            ')'=>{depth=depth.checked_sub(1)?;},
            '\''|'"'|'['|']'|'{'|'}'|'\\'=>return None,
            _=>{},
        }
    }
    if depth!=0 {return None;}
    if let Some(start)=start {if result.len()==4{return None;}result.push(&value[start..]);}
    if result.is_empty(){None}else{Some(result)}
}

/// The color, or None for `currentcolor`, and its alpha.
fn border_color_value(value:&str)->Option<(Option<u32>,u8)> {
    match parse_solid_color(value)? {
        ParsedColor::Solid(argb) => Some((Some(argb & 0xffffff), (argb >> 24) as u8)),
        ParsedColor::CurrentColor => Some((None, 255)),
        ParsedColor::Derived(_) => None,
    }
}

// The outer option rejects unsupported values. A valid clear color removes
// the fill without removing the image. Resolve currentColor at the caller.
fn background_color_value(value: &str) -> Option<Option<u32>> {
    let ParsedColor::Solid(argb) = parse_solid_color(value)? else { return None };
    match argb >> 24 {
        0 => Some(None),
        255 => Some(Some(argb & 0xffffff)),
        _ => None,
    }
}

fn parse_border(value:&str)->Option<(Length,bool,Option<u32>,u8)> {
    let mut width = Length::Px(3.0);
    let mut solid = false;
    let(mut rgb,mut alpha)=(None,255);
    let(mut seen_width,mut seen_style,mut seen_color)=(false,false,false);
    for part in border_parts(value)? {
        if let Some(value) = border_length(part) {
            if seen_width{return None;}width=value;seen_width=true;
        } else if let Some(value) = border_style_value(part) {
            if seen_style{return None;}solid=value;seen_style=true;
        } else if let Some((value,opacity)) = border_color_value(part) {
            if seen_color{return None;}rgb=value;alpha=opacity;seen_color=true;
        } else {
            return None;
        }
    }
    Some((width,solid,rgb,alpha))
}

/// An opaque color for text, which has no alpha here.
fn color(value: &str) -> Option<u32> {
    match parse_solid_color(value)? {
        ParsedColor::Solid(argb) if argb >> 24 == 255 => Some(argb & 0xffffff),
        _ => None,
    }
}

#[cfg(test)]
mod background_tests {
    use super::*;

    fn node(doc: &Document, id: &str) -> usize {
        doc.nodes.iter().enumerate()
            .find_map(|(index, _)| (doc.attr(index, "id") == Some(id)).then_some(index))
            .unwrap()
    }

    fn assert_initial(style: &Style) {
        assert!(style.background_image.is_none());
        assert_eq!(style.background_repeat, [true, true]);
        assert_eq!(style.background_position, [ObjectPosition::START; 2]);
        assert_eq!(style.background_size, BackgroundSize::Auto);
    }

    #[test]
    fn opaque_functional_background_checks_opacity_with_eight_bits() {
        for value in [
            "rgba(12,34,56,.99)", "rgb(12 34 56 / 99%)", "rgba(12,34,56,.01)",
            "rgb(12,,34,56)", "rgba(12,34%,56,1)", "rgb(12 34 56 / 1.)",
        ] {
            assert_eq!(background_color_value(value), None, "{value}");
        }
        assert_eq!(background_color_value(&format!("rgba(12,34,56,{}1)", " ".repeat(2048))), None);
        assert_eq!(background_color_value("rgba(12,34,56,0)"), Some(None));
        // Eight bits per component are the required precision.
        assert_eq!(background_color_value("rgba(12,34,56,.999)"), Some(Some(0x0c2238)));
        assert_eq!(background_color_value("rgba(12,34,56,.001)"), Some(None));
        assert_eq!(background_color_value("hsl(120 100% 25%)"), Some(Some(0x008000)));
        assert_eq!(background_color_value("rgba(12,34,56)"), Some(Some(0x0c2238)));
        assert_eq!(background_color_value("rgb(12 34 56 / 120%)"), Some(Some(0x0c2238)));
        assert_eq!(parse_solid_color("rgba(12,34,56,.999)"), Some(ParsedColor::Solid(0xff0c2238)));
    }

    #[test]
    fn opaque_functional_background_variable_and_shorthand_share_cascade_rules() {
        let doc = crate::html::parse(r#"<style>
            .base{--paint:rgba(24,68,101,1);background-image:url(Tile.ppm);background-clip:content-box}
            #long{background-color:var(--paint)}#short{background:var(--paint)}
            #sheet{background:rgba(24,68,101,1)}#partial{background:rgba(24,68,101,.99)}
            </style><div class=base id=long></div><div class=base id=short></div>
            <div class=base id=sheet style='background-clip:revert-layer'></div>
            <div class=base id=partial style='background-clip:revert-layer'></div>"#);
        let styles = compute(&doc, &HashMap::new());
        let long = &styles[node(&doc, "long")];
        assert_eq!(long.background, Some(0x184465));
        assert_eq!(long.background_image.as_ref().unwrap().url, "Tile.ppm");
        assert_eq!(long.background_clip, Some(BackgroundClip::ContentBox));
        for id in ["short", "sheet"] {
            let style = &styles[node(&doc, id)];
            assert_eq!(style.background, Some(0x184465), "{id}");
            assert_eq!(style.background_clip, Some(BackgroundClip::BorderBox), "{id}");
            assert_initial(style);
        }
        let partial = &styles[node(&doc, "partial")];
        assert_eq!(partial.background, None);
        assert_eq!(partial.background_image, long.background_image);
        assert_eq!(partial.background_clip, Some(BackgroundClip::ContentBox));
    }

    #[test]
    fn background_url_preserves_case_and_decodes_existing_css_strings() {
        for (css, url) in [
            ("url(Pixels/CornerBG.PPM)", "Pixels/CornerBG.PPM"),
            ("URL(\"Mixed Case/CornerBG.PPM\")", "Mixed Case/CornerBG.PPM"),
            (r"url('Pixels/\43 ornerBG.PPM')", "Pixels/CornerBG.PPM"),
            ("url('Images/paren(1).ppm')", "Images/paren(1).ppm"),
            ("url(../Textures/Camel.ppm?V=AbC#Part)", "../Textures/Camel.ppm?V=AbC#Part"),
        ] {
            assert_eq!(background_image_url(css).as_deref(), Some(url), "{css}");
        }
    }

    #[test]
    fn background_url_rejects_malformed_or_unsupported_layers_without_guessing() {
        for css in [
            "", "none", "url()", "url('')", "url (a.ppm)", "url(a b.ppm)",
            "url(a.ppm", "url('a.ppm)", "url(a.ppm))", "url(a.ppm) red",
            "url(a.ppm),url(b.ppm)", "url(a.ppm) url(b.ppm)",
            "linear-gradient(red,blue)", "image-set(url(a.ppm) 1x)",
            "url('a\n.ppm')", "url(a\0.ppm)", r"url('a\a .ppm')",
        ] {
            assert!(background_image_url(css).is_none(), "{css:?}");
        }
    }

    #[test]
    fn background_winner_keeps_raw_url_and_exact_stylesheet_owner() {
        let doc = crate::html::parse(r#"
            <style id=first>
              #order{background-image:url(FirstCase.ppm)}
              #specific{background-image:url(SpecificCase.ppm)}
              .fallback{background-image:url(ClassCase.ppm)}
              #missing{background-image:url(UnmatchedCase.ppm)}
            </style>
            <link id=external rel=stylesheet href=sheet>
            <style id=last>
              #order{background-image:url(LastCase.PPM)}
              .fallback{background-image:url(LaterClass.ppm)}
            </style>
            <div id=order></div><div id=specific class=fallback></div>
            <div id=priority class=priority style="background-image:url(InlineLoses.ppm)"></div>
            <div id=inline-important class=priority style="background-image:url(InlineWins.PPM)!important"></div>
            <div id=inline style="background-image:url(InlineCase.PPM)"></div>
            <div id=invalid></div><div id=plain></div>
        "#);
        let external = HashMap::from([(node(&doc, "external"),
            ".priority{background-image:url(Pixels/ExternalCase.PPM)!important}#inline{background-image:url(SheetLoses.ppm)}#invalid{background-image:url(ValidCase.PPM);background-image:url(a.ppm),url(b.ppm)}".into())]);
        let styles = compute(&doc, &external);
        for (id, url, owner) in [
            ("order", "LastCase.PPM", Some(node(&doc, "last"))),
            ("specific", "SpecificCase.ppm", Some(node(&doc, "first"))),
            ("priority", "Pixels/ExternalCase.PPM", Some(node(&doc, "external"))),
            ("inline-important", "InlineWins.PPM", None),
            ("inline", "InlineCase.PPM", None),
            ("invalid", "ValidCase.PPM", Some(node(&doc, "external"))),
        ] {
            assert_eq!(styles[node(&doc, id)].background_image,
                Some(BackgroundImage { url: url.into(), stylesheet: owner }), "{id}");
        }
        assert!(styles[node(&doc, "plain")].background_image.is_none());
    }

    #[test]
    fn background_is_noninherited_and_explicit_inherit_keeps_base_owner() {
        let doc = crate::html::parse(r#"
            <style id=sheet>#parent{background-image:url(Pixels/ParentCase.ppm);background-repeat:repeat-x;background-position:right bottom;background-size:cover;background-color:#123456}</style>
            <div id=parent>
              <div id=normal></div>
              <div id=inherited style="background-image:inherit;background-repeat:inherit;background-position:inherit;background-size:inherit;background-color:inherit"></div>
              <div id=shorthand style="background:inherit"></div>
              <div id=unset style="background-image:url(Own.ppm);background-repeat:no-repeat;background-position:center;background-size:contain;background-image:unset;background-repeat:unset;background-position:unset;background-size:unset"></div>
            </div>
        "#);
        let styles = compute(&doc, &HashMap::new());
        let parent = &styles[node(&doc, "parent")];
        assert_initial(&styles[node(&doc, "normal")]);
        assert_eq!(styles[node(&doc, "normal")].background, None);
        assert_initial(&styles[node(&doc, "unset")]);
        for id in ["inherited", "shorthand"] {
            let inherited = &styles[node(&doc, id)];
            assert_eq!(inherited.background_image, parent.background_image, "{id}");
            assert_eq!(inherited.background_image.as_ref().unwrap().stylesheet, Some(node(&doc, "sheet")));
            assert_eq!(inherited.background_repeat, [true, false]);
            assert_eq!(inherited.background_position, parent.background_position);
            assert_eq!(inherited.background_size, BackgroundSize::Cover);
            assert_eq!(inherited.background, Some(0x123456));
        }
    }

    #[test]
    fn background_color_shorthand_resets_layer_but_longhands_and_invalid_compounds_do_not() {
        let doc = crate::html::parse(r#"
            <style id=sheet>.seed{background-image:url(SeedCase.ppm);background-repeat:no-repeat;background-position:center;background-size:cover;background-color:#112233}</style>
            <div id=color class=seed style="background-color:#abcdef"></div>
            <div id=reset class=seed style="background:#abcdef"></div>
            <div id=transparent class=seed style="background:transparent"></div>
            <div id=none class=seed style="background:none"></div>
            <div id=initial class=seed style="background:initial"></div>
            <div id=unset class=seed style="background:unset"></div>
            <div id=invalid class=seed style="background:url(Other.ppm) red fixed"></div>
            <div id=image-none class=seed style="background-image:none"></div>
        "#);
        let styles = compute(&doc, &HashMap::new());
        let color = &styles[node(&doc, "color")];
        assert_eq!(color.background, Some(0xabcdef));
        assert_eq!(color.background_image.as_ref().unwrap().url, "SeedCase.ppm");
        assert_eq!(color.background_image.as_ref().unwrap().stylesheet, Some(node(&doc, "sheet")));
        assert_eq!(color.background_repeat, [false, false]);
        assert_eq!(color.background_size, BackgroundSize::Cover);
        assert_initial(&styles[node(&doc, "reset")]);
        assert_eq!(styles[node(&doc, "reset")].background, Some(0xabcdef));
        for id in ["transparent", "none", "initial", "unset"] {
            assert_initial(&styles[node(&doc, id)]);
            assert_eq!(styles[node(&doc, id)].background, None, "{id}");
        }
        let invalid = &styles[node(&doc, "invalid")];
        assert_eq!(invalid.background, Some(0x112233));
        assert_eq!(invalid.background_image, color.background_image);
        assert_eq!(invalid.background_repeat, [false, false]);
        assert_eq!(invalid.background_position, [ObjectPosition::CENTER; 2]);
        assert_eq!(invalid.background_size, BackgroundSize::Cover);
        let none = &styles[node(&doc, "image-none")];
        assert!(none.background_image.is_none());
        assert_eq!(none.background_repeat, [false, false]);
        assert_eq!(none.background_position, [ObjectPosition::CENTER; 2]);
        assert_eq!(none.background_size, BackgroundSize::Cover);
        assert_eq!(none.background, Some(0x112233));
    }

    #[test]
    fn background_repeat_position_and_size_accept_only_the_finite_supported_values() {
        for (repeat, expected) in [
            ("repeat", [true, true]), ("no-repeat", [false, false]),
            ("repeat-x", [true, false]), ("repeat-y", [false, true]),
        ] {
            let doc = crate::html::parse(&format!("<div id=target style='background-repeat:{repeat};background-repeat:round'>T</div>"));
            assert_eq!(compute(&doc, &HashMap::new())[node(&doc, "target")].background_repeat, expected);
        }
        for (size, expected) in [
            ("auto", BackgroundSize::Auto), ("contain", BackgroundSize::Contain),
            ("cover", BackgroundSize::Cover),
        ] {
            let doc = crate::html::parse(&format!("<div id=target style='background-size:{size};background-size:-32px 24px'>T</div>"));
            assert_eq!(compute(&doc, &HashMap::new())[node(&doc, "target")].background_size, expected);
        }
        let doc = crate::html::parse("<div id=target style='background-position:right 2px bottom 25%;background-position:top 4px right;background-repeat:repeat-y;background-repeat:repeat no-repeat repeat;background-size:contain;background-size:contain,cover'>T</div>");
        let styles = compute(&doc, &HashMap::new());
        let style = &styles[node(&doc, "target")];
        assert_eq!(style.background_position, [
            ObjectPosition { fraction: 1.0, offset: Length::Px(0.0) },
            ObjectPosition { fraction: 0.0, offset: Length::Px(4.0) },
        ]);
        assert_eq!(style.background_repeat, [false, true]);
        assert_eq!(style.background_size, BackgroundSize::Contain);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_stylesheet_declarations_beyond_old_prefix_apply_or_refuse_whole_block() {
        let doc=crate::html::parse("<link href=sheet><p id=target>Target</p>");
        let node=doc.nodes.iter().enumerate().find_map(|(n,_)|(doc.attr(n,"id")==Some("target")).then_some(n)).unwrap();
        let link=doc.nodes.iter().enumerate().find_map(|(n,_)|(doc.attr(n,"href")==Some("sheet")).then_some(n)).unwrap();
        let source=format!("#target{{width:1px;{}width:99px}}","height:1px;".repeat(512));
        let mut external=HashMap::from([(link,source)]);assert_eq!(compute(&doc,&external)[node].width,Length::Px(99.0));
        external.insert(link,format!("#target{{width:1px;{}width:99px}}","height:1px;".repeat(MAX_DECLARATIONS)));
        assert_eq!(compute(&doc,&external)[node].width,Length::Auto);assert!(stylesheet_diagnostics(&doc,&external)[0].contains("declaration allowance"));
    }

    #[test]
    fn shared_stylesheet_candidate_rechecks_changed_inline_sources_before_publication() {
        let mut doc=crate::html::parse("<style>/*changed after request*/</style><link rel=stylesheet href=sheet><div id=target>T</div>");
        doc.stylesheet_limits=StylesheetLimits{sheet_bytes:128,document_bytes:100,rules:8};
        let link=doc.nodes.iter().enumerate().find_map(|(n,_)|(doc.attr(n,"href")==Some("sheet")).then_some(n)).unwrap();
        let text=doc.nodes.iter().position(|node|matches!(&node.kind,NodeKind::Text(value) if value.contains("changed after request"))).unwrap();
        let source="#target{width:77px}";let external=HashMap::new();
        assert!(check_stylesheet_candidate(&doc,&external,link,source).is_ok());
        doc.nodes[text].kind=NodeKind::Text(format!("/*{}*/#target{{width:199px}}","x".repeat(70)).into());
        assert!(check_stylesheet_candidate(&doc,&external,link,source).unwrap_err().contains("per document"));
        assert!(external.is_empty(),"Preflight must not publish the source");
        doc.nodes[text].kind=NodeKind::Text(String::new().into());assert!(check_stylesheet_candidate(&doc,&external,link,source).is_ok());
    }

    #[test]
    fn shared_stylesheet_parser_admits_complete_sources_or_reports_atomic_refusal() {
        let mut doc=crate::html::parse("<link rel=stylesheet href=sheet><div id=target>Target</div>");
        let link=doc.nodes.iter().enumerate().find_map(|(n,_)|(doc.attr(n,"href")==Some("sheet")).then_some(n)).unwrap();
        let target=doc.nodes.iter().enumerate().find_map(|(n,_)|(doc.attr(n,"id")==Some("target")).then_some(n)).unwrap();
        let source=String::from_utf8(crate::compression::gzip(include_bytes!("../tools/fixtures/large-tail.css.gz"),8*1024*1024,&||Ok(())).unwrap()).unwrap();
        let mut external=HashMap::from([(link,source)]);
        assert_eq!(compute(&doc,&external)[target].width,Length::Px(173.0));
        assert_eq!(stylesheet_usage(&doc,&external).rules,4097);
        doc.stylesheet_limits=StylesheetLimits{sheet_bytes:2*1024*1024,document_bytes:2*1024*1024,rules:32};
        assert_eq!(compute(&doc,&external)[target].width,Length::Auto);assert!(stylesheet_diagnostics(&doc,&external)[0].contains("parser block allowance"));
        external.insert(link,"#target{width:47px}".into());assert_eq!(compute(&doc,&external)[target].width,Length::Px(47.0));
        let limits=StylesheetLimits::default();assert!(limits.accept("a{}",StylesheetUsage{bytes:usize::MAX,rules:0}).is_err());assert!(limits.accept("a{}",StylesheetUsage{bytes:0,rules:usize::MAX}).is_err());
        let huge_comment=format!("/*{}*/@font-face{{font-family:TailFace;src:local(TailFace)}}","x".repeat(1500000));
        assert_eq!(font_faces(&huge_comment)[0].family,"TailFace");
    }

    #[test]
    fn image_rendering_inherits_and_preserves_valid_cascade_values() {
        use super::ImageRendering::*;
        let doc = crate::html::parse("<style>img{image-rendering:auto}.sharp{image-rendering:pixelated!important}</style><div style='image-rendering:crisp-edges'><span id=inherited></span><img id=auto><img id=unset style='image-rendering:unset'><img id=smooth style='image-rendering:smooth;image-rendering:bogus'><img id=pixel class=sharp style='image-rendering:smooth'><img id=initial style='image-rendering:initial'><img id=quality style='image-rendering:high-quality'><img id=speed style='image-rendering:optimizeSpeed'><img id=legacy-quality style='image-rendering:optimizeQuality'></div>");
        let styles = super::compute(&doc, &std::collections::HashMap::new());
        for (id, expected) in [
            ("inherited", CrispEdges),
            ("auto", Auto),
            ("unset", CrispEdges),
            ("smooth", Smooth),
            ("pixel", Pixelated),
            ("initial", Auto),
            ("quality", HighQuality),
            ("speed", CrispEdges),
            ("legacy-quality", Smooth),
        ] {
            let node = doc
                .nodes
                .iter()
                .enumerate()
                .find(|(i, _)| doc.attr(*i, "id") == Some(id))
                .unwrap()
                .0;
            assert_eq!(styles[node].image_rendering, expected, "{id}");
        }
    }
    #[test]
    fn image_fit_and_position_parse_axis_keywords_offsets_and_cascade() {
        use super::{Length, ObjectFit, ObjectPosition};
        let axis = |fraction, px| ObjectPosition {
            fraction,
            offset: Length::Px(px),
        };
        let center = axis(0.5, 0.0);
        for (text, expected) in [
            ("center", [center, center]),
            ("top", [center, axis(0.0, 0.0)]),
            ("25%", [axis(0.25, 0.0), center]),
            ("bottom right", [axis(1.0, 0.0), axis(1.0, 0.0)]),
            ("left 10px", [axis(0.0, 0.0), axis(0.0, 10.0)]),
            ("10px top", [axis(0.0, 10.0), axis(0.0, 0.0)]),
            ("right 10px bottom 20%", [axis(1.0, -10.0), axis(0.8, 0.0)]),
            ("left -3px bottom 4px", [axis(0.0, -3.0), axis(1.0, -4.0)]),
            ("top 7px right 0", [axis(1.0, 0.0), axis(0.0, 7.0)]),
            ("-50% 125%", [axis(-0.5, 0.0), axis(1.25, 0.0)]),
        ] {
            assert_eq!(super::object_position(text), Some(expected), "{text}");
        }
        for text in [
            "",
            "center bottom 4px",
            "left -3px center",
            "top 7px right",
            "top 10px",
            "10px left",
            "right left",
            "10px center right",
            "left top bottom",
            "left 4px right 5px",
            "center 3px bottom",
            "auto",
            "NaN",
            "infinitypx",
        ] {
            assert!(super::object_position(text).is_none(), "{text}");
        }
        assert_eq!(
            super::object_position("right 2em bottom 1rem").unwrap(),
            [
                ObjectPosition {
                    fraction: 1.0,
                    offset: Length::Em(-2.0)
                },
                ObjectPosition {
                    fraction: 1.0,
                    offset: Length::Rem(-1.0)
                }
            ]
        );
        let doc=crate::html::parse("<div style='object-fit:cover;object-position:left top'><img id=a style='object-fit:contain;object-fit:bogus;object-position:25% 75%;object-position:top 4px'><img id=b><img id=c style='object-fit:inherit;object-position:inherit'></div>");
        let styles = super::compute(&doc, &std::collections::HashMap::new());
        let node = |id| {
            doc.nodes
                .iter()
                .enumerate()
                .find(|(i, _)| doc.attr(*i, "id") == Some(id))
                .unwrap()
                .0
        };
        assert_eq!(styles[node("a")].object_fit, ObjectFit::Contain);
        assert_eq!(
            styles[node("a")].object_position,
            [axis(0.25, 0.0), axis(0.75, 0.0)]
        );
        assert_eq!(styles[node("b")].object_fit, ObjectFit::Fill);
        assert_eq!(styles[node("b")].object_position, [center, center]);
        assert_eq!(styles[node("c")].object_fit, ObjectFit::Cover);
        assert_eq!(styles[node("c")].object_position, [axis(0.0, 0.0); 2]);
    }

    #[test]
    fn token_attribute_selectors_match_complete_ascii_words_and_preserve_case_rules() {
        for (attribute,selector,expected) in [
            ("rel='alternate STYLESHEET'","link[rel~=\"stylesheet\"]",true),
            ("rel='alternate STYLESHEET'","link[rel~=stylesheet s]",false),
            ("rel='alternate STYLESHEET'","link[rel~=STYLESHEET S]",true),
            ("rel='alternate STYLESHEET'","link[rel~=stylesheet I]",true),
            ("rel='xstylesheet stylesheetx'","[rel~=stylesheet]",false),
            ("rel=''","[rel~='']",false),
            ("rel='alternate stylesheet'","[rel~='alternate stylesheet']",false),
            ("rel='alternate stylesheet'","[rel~='\t']",false),
            ("data-words='left&#9;ready&#10;middle&#12;other&#13;last end'","[data-words~=ready]",true),
            ("data-words='left&#9;ready&#10;middle&#12;other&#13;last end'","[data-words~=other]",true),
            ("data-words='left&#11;ready'","[data-words~=ready]",false),
            ("data-words='left&#160;ready'","[data-words~=ready]",false),
            ("data-words='left&#160;ready'","[data-words~='left\u{a0}ready']",true),
            ("data-words='Ready'","[data-words~=ready]",false),
            ("data-words='Ready'","[data-words~=ready i]",true),
            ("data-words='Ä'","[data-words~='ä' i]",false),
            ("data-words='Ä'","[data-words~='Ä' i]",true),
            ("data-empty=''","[data-words~=ready]",false),
        ] {
            assert!(super::valid_query_selector(selector),"{selector}");
            let doc=parse(&format!("<style>{selector}{{color:#123456}}</style><link id=target {attribute}>"));let node=doc.nodes.iter().position(|item|matches!(&item.kind,NodeKind::Element {id:Some(id),..} if id=="target")).unwrap();
            assert_eq!(compute(&doc,&HashMap::new())[node].color==0x123456,expected,"{attribute} {selector}");let mut budget=1_000_000;assert_eq!(super::query_first(&doc,selector,&[node],None,&mut budget).unwrap().is_some(),expected,"{selector}");
        }
    }

    #[test]
    fn query_text_scans_share_the_job_budget_without_charging_unread_values() {
        let large_class = "unrelated ".repeat(190_000);
        let doc = crate::html::parse(&format!("<style>.missing{{color:red}} div{{color:#123456}}</style><div class='{large_class}'></div>"));
        let node = doc
            .nodes
            .iter()
            .position(|node| {
                matches!(&node.kind,
            crate::html::NodeKind::Element { tag, .. } if tag == "div")
            })
            .unwrap();
        let mut budget = 100_000;
        assert_eq!(
            super::query_first(&doc, "div", &[node], None, &mut budget).unwrap(),
            Some(node)
        );
        // A tag query does not inspect the huge unrelated class attribute.
        assert!(budget > 99_000);
        assert_eq!(
            super::query_first(&doc, ".missing", &[node], None, &mut budget).unwrap(),
            None
        );
        assert!(super::query_first(&doc, ".missing", &[node], None, &mut budget).is_err());
        assert_eq!(budget, 0);
        // The rendering path keeps its established selector budget behavior.
        assert_eq!(
            super::compute(&doc, &std::collections::HashMap::new())[node].color,
            0x123456
        );
        let mut budget=1000; // Explicit small text-scan profile, not a normal cap.
        assert!(super::query_first(&doc,"[class~=missing]",&[node],None,&mut budget).is_err());assert_eq!(budget,0);
        assert!(super::query_first(&doc,"[class~=missing]",&[node],None,&mut budget).is_err());let mut fresh=1000;assert_eq!(super::query_first(&doc,"div",&[node],None,&mut fresh).unwrap(),Some(node));
    }

    #[test]
    fn repeated_compounds_ancestors_and_attribute_lookups_cannot_hide_query_work() {
        let attrs = (0..256)
            .map(|index| format!(" data-{index}=x"))
            .collect::<String>();
        let doc = crate::html::parse(&format!(
            "<div{attrs} class='{}'><div class='{}'><span></span></div></div>",
            "hit ".repeat(2048),
            "hit ".repeat(2048)
        ));
        let node = doc
            .nodes
            .iter()
            .position(|node| {
                matches!(&node.kind,
            crate::html::NodeKind::Element { tag, .. } if tag == "span")
            })
            .unwrap();
        for selector in [
            ".hit.hit.hit.hit.hit.hit.hit.hit span",
            "[data-missing] span",
        ] {
            let mut budget = 1000;
            let mut exhausted = false;
            for _ in 0..8 {
                if super::query_first(&doc, selector, &[node], None, &mut budget).is_err() {
                    exhausted = true;
                    break;
                }
            }
            assert!(exhausted, "unaccounted repeated matching for {selector}");
            assert_eq!(budget, 0);
        }
    }

    #[test]
    fn overflow_hidden_is_noninherited_and_invalid_values_preserve_cascade() {
        let doc = crate::html::parse("<div id=parent style='overflow:hidden'><div id=normal>N</div><div id=inherited style='overflow:inherit'>I</div><div id=reset style='overflow:hidden;overflow:unset'>R</div><div id=invalid style='overflow:hidden;overflow:potato'>X</div></div>");
        let styles = super::compute(&doc, &std::collections::HashMap::new());
        for (id, expected) in [
            ("parent", OverflowValue::Hidden),
            ("normal", OverflowValue::Visible),
            ("inherited", OverflowValue::Hidden),
            ("reset", OverflowValue::Visible),
            ("invalid", OverflowValue::Hidden),
        ] {
            let node = doc.nodes.iter().position(|node| matches!(&node.kind, crate::html::NodeKind::Element { id: Some(value), .. } if value == id)).unwrap();
            assert_eq!(styles[node].overflow, Overflow { x: expected, y: expected }, "{id}");
        }
    }
    use super::*;
    use crate::html::parse;

    #[test]
    fn legacy_table_hints_and_center_yield_to_author_css() {
        let doc = parse("<style>.override{text-align:right;padding:7px;width:80px}</style><center id=outer><table id=table cellpadding=3 cellspacing=4 width=50%><tr><td id=cell align=center nowrap width=25% class=override>X</td></tr></table></center>");
        let styles = compute(&doc, &HashMap::new());
        let by_id = |id: &str| {
            &styles[doc
                .nodes
                .iter()
                .position(
                    |n| matches!(&n.kind, NodeKind::Element {id:Some(actual), ..} if actual == id),
                )
                .unwrap()]
        };
        assert_eq!(by_id("outer").display, Display::Block);
        assert_eq!(by_id("outer").legacy_align, Some(Align::Center));
        assert_eq!(by_id("table").display, Display::Table);
        assert_eq!(by_id("table").width, Length::Percent(50.0));
        assert_eq!(by_id("table").border_spacing, [Length::Px(4.0); 2]);
        assert_eq!(by_id("cell").display, Display::TableCell);
        assert_eq!(by_id("cell").align, Align::Right);
        assert_eq!(by_id("cell").legacy_align, None);
        assert_eq!(by_id("cell").white_space, WhiteSpace::NoWrap);
        assert_eq!(by_id("cell").padding, [Length::Px(7.0); 4]);
        assert_eq!(by_id("cell").width, Length::Px(80.0));
    }

    #[test]
    fn font_shorthand_size_line_height_and_absolute_units_are_validated_together() {
        let doc = parse("<div id=good style=\"font:italic 700 12pt/1.25 'A Font',sans-serif;width:2pc\"><span id=reset style='font:400 13px/27px Arial,sans-serif'>A</span></div><div id=bad style='font-size:17px;font-weight:bold;font:30px / 1 / Arial'></div><div id=bad2 style='font-size:17px;font-weight:bold;font:30px Arial / 2'></div>");
        let styles = compute(&doc, &HashMap::new());
        let by_id = |id: &str| {
            &styles[doc
                .nodes
                .iter()
                .position(
                    |n| matches!(&n.kind, NodeKind::Element {id:Some(actual), ..} if actual == id),
                )
                .unwrap()]
        };
        let good = by_id("good");
        assert_eq!(good.font_size, 16.0);
        assert_eq!(good.font_families, ["A Font", "sans-serif"]);
        assert_eq!(good.font_weight, 700);
        assert!(good.bold && good.italic);
        assert!(matches!(good.line_height, LineHeight::Factor(1.25)));
        assert_eq!(good.width, Length::Px(32.0));
        let reset = by_id("reset");
        assert_eq!(reset.font_families, ["Arial", "sans-serif"]);
        assert_eq!(reset.font_weight, 400);
        assert_eq!(reset.font_size, 13.0);
        assert!(!reset.bold && !reset.italic);
        assert!(matches!(
            reset.line_height,
            LineHeight::Length(Length::Px(27.0))
        ));
        for id in ["bad", "bad2"] {
            assert_eq!(by_id(id).font_size, 17.0);
            assert!(by_id(id).bold);
        }
    }

    #[test]
    fn font_families_inherit_and_relative_weights_select_numeric_faces() {
        let doc = parse(
            r#"<div style="font-family:'Case Sensitive URL Is Separate', Times New Roman, serif;font-weight:500"><span id=child style="font-weight:bolder">A</span><span id=light style="font-weight:lighter;font-family:'Quoted, Family',monospace">V</span></div><font id=legacy face="Verdana,Arial">A</font><font id=legacyoverride face=Verdana style="font-family:serif">A</font>"#,
        );
        let styles = compute(&doc, &HashMap::new());
        let by_id = |id: &str| {
            &styles[doc
                .nodes
                .iter()
                .position(
                    |n| matches!(&n.kind, NodeKind::Element {id:Some(actual),..} if actual == id),
                )
                .unwrap()]
        };
        assert_eq!(
            by_id("child").font_families,
            ["Case Sensitive URL Is Separate", "Times New Roman", "serif"]
        );
        assert_eq!(by_id("child").font_weight, 700);
        assert_eq!(by_id("light").font_weight, 100);
        assert_eq!(by_id("legacy").font_families, ["Verdana", "Arial"]);
        assert_eq!(by_id("legacyoverride").font_families, ["serif"]);
        assert_eq!(
            by_id("light").font_families,
            ["Quoted, Family", "monospace"]
        );
        assert_eq!(
            font_families(r#""A\20 Font", sans-serif"#).unwrap(),
            ["A Font", "sans-serif"]
        );
        assert!(font_families("Arial,,serif").is_none());
    }

    #[test]
    fn font_face_sources_keep_case_alternatives_and_unicode_subsets() {
        let faces = font_faces(
            r#"/* ignored */ @media print { @font-face{font-family:Never;src:url(print.ttf)} }
        @font-face { font-family:'Page Font';font-weight:700;font-style:italic;
          src:local('Local Font'),url('../Fonts/Case.WOFF2?v=1') format('woff2'),url(../Fonts/Case.ttf) format(truetype);
          unicode-range:U+0041-005A, U+E9, U+1F6??; }
        @font-face {font-family:Broken;src:url(a.ttf);unicode-range:U+110000;}
        p{font-family:'Page Font'}"#,
        );
        assert_eq!(faces.len(), 2);
        let face = &faces[0];
        assert!(face.error.is_none());
        assert_eq!(face.family, "Page Font");
        assert_eq!((face.weight, face.heaviest), (700, 700));
        assert_eq!(face.slants, crate::fonts::Slants::Italic);
        assert_eq!(face.ranges, [(65, 90), (233, 233), (0x1f600, 0x1f6ff)]);
        assert!(matches!(&face.sources[0],FontSource::Local(name) if name == "Local Font"));
        assert!(
            matches!(&face.sources[1],FontSource::Url{url,format:Some(format),..} if url == "../Fonts/Case.WOFF2?v=1" && format == "woff2")
        );
        assert!(matches!(&face.sources[2],FontSource::Url{url,..} if url == "../Fonts/Case.ttf"));
        assert!(faces[1].error.as_ref().unwrap().contains("unicode-range"));
    }

    #[test]
    fn font_face_weights_can_be_a_range() {
        for (value, expected) in [
            ("100 900", Some((100, 900))), ("900 100", Some((100, 900))), ("normal bold", Some((400, 700))), ("350.4", Some((350, 350))),
            ("BOLD", Some((700, 700))), ("auto", Some((400, 400))), ("1 1000", Some((1, 1000))),
            ("100 auto", None), ("0 900", None), ("100 1001", None), ("100 200 300", None), ("100, 900", None), ("lighter", None), ("100 bolder", None),
        ] {
            let faces = font_faces(&format!("@font-face{{font-family:A;src:url(a.ttf);font-weight:{value}}}"));
            assert_eq!(faces[0].error.is_none().then_some((faces[0].weight, faces[0].heaviest)), expected, "{value}");
        }
        for (value, expected) in [("tech(variations)", false), ("format(woff2) tech( Variations )", false), ("tech(variations, variations)", false),
            ("tech(color-colrv1)", true), ("tech(variations, palettes)", true), ("tech()", true), ("", false)] {
            let faces = font_faces(&format!("@font-face{{font-family:A;src:url(a.ttf) {value}}}"));
            assert!(matches!(faces[0].sources[..], [FontSource::Url { unsupported_technology, .. }] if unsupported_technology == expected), "{value}");
        }
    }

    #[test]
    fn flex_properties_shorthands_validation_and_noninheritance() {
        let doc = parse("<div id=parent style='display:flex;flex-flow:column-reverse wrap;flex:2 3 25%;gap:8px 2em;align-content:normal;align-items:center;justify-content:start;box-sizing:border-box;min-width:0;min-height:12px;max-height:200px'><span id=child>X</span></div>");
        let styles = compute(&doc, &HashMap::new());
        let by_id = |id: &str| {
            &styles[doc.nodes.iter().position(|n| matches!(&n.kind, NodeKind::Element { id:Some(actual), .. } if actual == id)).unwrap()]
        };
        let parent = by_id("parent");
        assert_eq!(parent.display, Display::Flex);
        assert_eq!(parent.flex_direction, FlexDirection::ColumnReverse);
        assert!(parent.flex_wrap && parent.border_box);
        assert_eq!(
            (parent.flex_grow, parent.flex_shrink, parent.flex_basis),
            (2.0, 3.0, Length::Percent(25.0))
        );
        assert_eq!(parent.gap, [Length::Px(8.0), Length::Em(2.0)]);
        assert_eq!(parent.align_content, FlexPack::Stretch);
        assert_eq!(parent.justify_content, FlexPack::LogicalStart);
        assert_eq!(parent.align_items, FlexAlign::Center);
        assert_eq!(parent.min_width, Length::Px(0.0));
        assert_eq!(parent.min_height, Length::Px(12.0));
        assert_eq!(parent.max_height, Some(Length::Px(200.0)));
        let child = by_id("child");
        assert_eq!(
            (
                child.display,
                child.flex_direction,
                child.flex_grow,
                child.flex_shrink
            ),
            (Display::Inline, FlexDirection::Row, 0.0, 1.0)
        );
        assert_eq!(child.gap, [Length::Px(0.0); 2]);
        assert!(!child.border_box);
        for invalid in [
            "1 10px 2",
            "1 auto 2",
            "1 2 3 4",
            "-1",
            "1 -2",
            "NaN",
            "1 2 -3px",
            "auto auto",
        ] {
            assert!(flex_shorthand(invalid).is_none(), "{invalid}");
        }
        assert_eq!(
            flex_shorthand("10px 1 2"),
            Some((1.0, 2.0, Length::Px(10.0)))
        );
        assert_eq!(flex_shorthand("0 0 0"), Some((0.0, 0.0, Length::Px(0.0))));
        assert_eq!(flex_shorthand("2"), Some((2.0, 1.0, Length::Percent(0.0))));
        assert_eq!(flex_shorthand("none"), Some((0.0, 0.0, Length::Auto)));
    }

    #[test]
    fn positioning_offsets_are_atomic_bounded_and_not_inherited() {
        let doc = parse(concat!(
            "<style>#parent{position:relative;inset:1px 2% -3em auto}",
            "#override{position:absolute;inset:8px;inset:1px broken;left:-4px;top:nan;position:sticky}",
            "#inherit{position:inherit;inset:inherit}#invalid{position:absolute;position:sideways}</style>",
            "<div id=parent><span id=child>Child</span><span id=inherit>Inherited</span></div>",
            "<div id=override>Override</div><div id=invalid>Invalid keyword</div>",
        ));
        let styles = compute(&doc, &HashMap::new());
        let by_id = |id: &str| {
            &styles[doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { id: Some(actual), .. } if actual == id)).unwrap()]
        };
        assert_eq!(by_id("parent").position, Position::Relative);
        assert_eq!(
            by_id("parent").inset,
            [
                Length::Px(1.0),
                Length::Percent(2.0),
                Length::Em(-3.0),
                Length::Auto
            ]
        );
        assert_eq!(by_id("child").position, Position::Static);
        assert_eq!(by_id("child").inset, [Length::Auto; 4]);
        assert_eq!(by_id("inherit").position, Position::Relative);
        assert_eq!(by_id("inherit").inset,
            [Length::Px(1.0), Length::Percent(2.0), Length::Px(-48.0), Length::Auto]);
        assert_eq!(by_id("override").position, Position::Sticky);
        assert_eq!(by_id("invalid").position, Position::Absolute);
        assert_eq!(
            by_id("override").inset,
            [
                Length::Px(8.0),
                Length::Px(8.0),
                Length::Px(8.0),
                Length::Px(-4.0)
            ]
        );
    }

    #[test]
    fn cascade_respects_specificity_source_order_inline_and_important() {
        let doc = parse("<style>p{color:red}.note{color:blue}#a{color:green}#a{color:purple}p{font-weight:bold!important}</style><p id=a class=note style='color:#123456;font-weight:normal'>Text</p>");
        let styles = compute(&doc, &HashMap::new());
        let node = doc
            .nodes
            .iter()
            .position(
                |node| matches!(&node.kind, NodeKind::Element { id: Some(id), .. } if id == "a"),
            )
            .unwrap();
        assert_eq!(styles[node].color, 0x123456);
        assert!(styles[node].bold);
    }

    #[test]
    fn selectors_distinguish_descendants_children_and_class_tokens() {
        let doc = parse("<style>.box > p{color:red}.box span em{color:blue}.ox{font-weight:bold}</style><div class=box><p id=a>A</p><span><p id=b>B</p><em id=c>C</em></span></div>");
        let styles = compute(&doc, &HashMap::new());
        let by_id = |id: &str| {
            styles[doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { id: Some(actual), .. } if actual == id)).unwrap()].clone()
        };
        assert_eq!(by_id("a").color, 0xff0000);
        assert_ne!(by_id("b").color, 0xff0000);
        assert_eq!(by_id("c").color, 0x0000ff);
        assert!(!by_id("a").bold);
    }

    #[test]
    fn sibling_selectors_skip_text_stay_in_the_parent_and_backtrack() {
        let doc = parse(
            "<style>
            #source + .item {color:red}
            #source ~ .item {font-weight:bold}
            .root > .gate + .group .target {color:blue}
            .lead + .mid ~ #backtrack {margin-left:11px}
            </style>
            <section class=root>
              <span id=before class=item>Before</span>
              <input id=source>
              text <!-- element adjacency ignores this -->
              <label id=adjacent class=item>Adjacent</label>
              <span id=later class=item>Later</span>
              <div><span id=nested class=item>Other parent</span></div>
              <div class=gate></div><div class=group><em id=mixed class=target>Mixed</em></div>
              <span class=lead></span><i class=mid></i><i class=mid></i><b id=backtrack>Backtrack</b>
            </section><span id=outside class=item>Outside</span>",
        );
        let styles = compute(&doc, &HashMap::new());
        let by_id = |id: &str| {
            &styles[doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { id: Some(actual), .. } if actual == id)).unwrap()]
        };
        assert_eq!(by_id("adjacent").color, 0xff0000);
        assert!(by_id("adjacent").bold);
        assert_ne!(by_id("later").color, 0xff0000);
        assert!(by_id("later").bold);
        for id in ["before", "nested", "outside"] {
            assert!(!by_id(id).bold, "{id}");
            assert_ne!(by_id(id).color, 0xff0000, "{id}");
        }
        assert_eq!(by_id("mixed").color, 0x0000ff);
        assert_eq!(by_id("backtrack").margin[3], Length::Px(11.0));
    }

    #[test]
    fn checked_sibling_accordion_uses_live_state_without_changing_attributes() {
        let doc = parse(
            "<style>
            .panel {max-height:0;overflow:hidden}
            .accordion input:checked ~ .panel {max-height:14rem}
            .accordion input:CHECKED ~ .label {color:#636363}
            input[checked] {margin-top:7px}
            </style>
            <div class=accordion><input id=on type=checkbox checked>
              <label id=label class=label>Toggle</label><div id=panel class=panel>Details</div>
            </div>
            <div class=accordion><input id=off type=checkbox>
              <div id=other class=panel>Other details</div>
            </div>",
        );
        let index = |id: &str| {
            doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { id: Some(actual), .. } if actual == id)).unwrap()
        };
        let on = index("on");
        let off = index("off");
        let initial = compute(&doc, &HashMap::new());
        assert_eq!(initial[index("panel")].max_height, Some(Length::Rem(14.0)));
        assert_eq!(initial[index("label")].color, 0x636363);
        assert_eq!(initial[index("other")].max_height, Some(Length::Px(0.0)));
        let checked = |node| {
            if node == on {
                Some(false)
            } else if node == off {
                Some(true)
            } else {
                None
            }
        };
        let changed = compute_with_state(&doc, &HashMap::new(), Some(&checked));
        assert_eq!(changed[index("panel")].max_height, Some(Length::Px(0.0)));
        assert_ne!(changed[index("label")].color, 0x636363);
        assert_eq!(changed[index("other")].max_height, Some(Length::Rem(14.0)));
        assert_eq!(changed[index("panel")].overflow, Overflow { x: OverflowValue::Hidden, y: OverflowValue::Hidden });
        assert_eq!(changed[on].margin[0], Length::Px(7.0));
        assert_eq!(changed[off].margin[0], Length::Px(0.0));
    }

    #[test]
    fn checked_only_applies_to_checkable_inputs_and_options() {
        let doc = parse(
            "<style>:checked{color:#123456}</style>
            <input id=checkbox type=CHECKBOX checked><input id=radio type=radio checked>
            <input id=text type=text checked><input id=missing checked>
            <div id=div checked>Not a control</div>
            <option id=selected selected>Selected</option><option id=unselected>Not selected</option>",
        );
        let index = |id: &str| {
            doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { id: Some(actual), .. } if actual == id)).unwrap()
        };
        let initial = compute(&doc, &HashMap::new());
        for id in ["checkbox", "radio", "selected"] {
            assert_eq!(initial[index(id)].color, 0x123456, "{id}");
        }
        for id in ["text", "missing", "div", "unselected"] {
            assert_ne!(initial[index(id)].color, 0x123456, "{id}");
        }
        let checked = |_| Some(true);
        let all_checked = compute_with_state(&doc, &HashMap::new(), Some(&checked));
        assert_eq!(all_checked[index("unselected")].color, 0x123456);
        for id in ["text", "missing", "div"] {
            assert_ne!(all_checked[index(id)].color, 0x123456, "{id}");
        }
        let unchecked = |_| Some(false);
        let all_unchecked = compute_with_state(&doc, &HashMap::new(), Some(&unchecked));
        for id in ["checkbox", "radio", "selected", "unselected"] {
            assert_ne!(all_unchecked[index(id)].color, 0x123456, "{id}");
        }
    }

    #[test]
    fn attribute_selectors_respect_html_case_rules_quotes_and_flags() {
        let html = "<input id=target type=CHECKBOX checked data-token=Camel data-empty='' data-text='A, B > C + D ~ E' data-unicode='Ä' lang=EN role=BUTTON>";
        for (selector, expected) in [
            ("[DATA-TOKEN]", true),
            ("[missing]", false),
            ("[data-token=Camel]", true),
            ("[data-token=camel]", false),
            ("[data-token=camel I]", true),
            ("[data-token=Camel s]", true),
            ("[data-token=camel s]", false),
            ("[data-token=\"Camel\"i]", true),
            ("[type=checkbox]", true),
            ("[type=checkbox s]", false),
            ("[type=CHECKBOX S]", true),
            ("[data-empty='']", true),
            ("[data-empty]", true),
            ("[data-text='A, B > C + D ~ E']", true),
            (".missing,[data-text='A, B > C + D ~ E'],.other", true),
            ("[data-unicode='ä' i]", false),
            ("[data-unicode='Ä' i]", true),
            ("[lang=en]", true),
            ("[role=button]", false),
            ("input:checked[TYPE=checkbox]", true),
            ("[type~=checkbox]",true),
            ("input, [type~=checkbox]",true),
        ] {
            let doc = parse(&format!("<style>{selector}{{color:#123456}}</style>{html}"));
            let styles = compute(&doc, &HashMap::new());
            let target = doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { id: Some(id), .. } if id == "target")).unwrap();
            assert_eq!(styles[target].color == 0x123456, expected, "{selector}");
        }
    }

    #[test]
    fn attribute_and_checked_specificity_participate_in_the_cascade() {
        let doc = parse(
            "<style>
            .note{color:red}
            [data-kind=info]{color:blue}
            #winner{color:purple}
            .note:checked{color:green}
            [type=checkbox][checked]{color:#123456}
            .box input:checked{font-weight:bold}
            input[type=checkbox]{font-weight:normal}
            </style>
            <p id=equal class=note data-kind=info>Attribute ties class</p>
            <div class=box><input id=compound class=note type=checkbox checked>
              <input id=winner class=note type=checkbox checked></div>",
        );
        let styles = compute(&doc, &HashMap::new());
        let by_id = |id: &str| {
            &styles[doc.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { id: Some(actual), .. } if actual == id)).unwrap()]
        };
        assert_eq!(by_id("equal").color, 0x0000ff);
        assert_eq!(by_id("compound").color, 0x123456);
        assert!(by_id("compound").bold);
        assert_eq!(by_id("winner").color, 0x800080);
    }

    #[test]
    fn unsupported_and_malformed_selectors_do_not_broaden_a_rule() {
        for selector in [
            "input:unknown",
            "input:checked()",
            "input::checked",
            "input:not(:checked,)",
            "input:checked +",
            "input + ~ div",
            "[type~=]",
            "[type~ =checkbox]",
            "[type~==checkbox]",
            "[type| =checkbox]",
            "[type^==check]",
            "[type$=]",
            "[type**=check]",
            "[ns|type]",
            "[*|type]",
            "[type=]",
            "[type=1]",
            "[type=-1]",
            "[type=-]",
            "[type=checkbox q]",
            "[type=checkbox i s]",
            "[type i]",
            "[type='check\\box']",
            "[type='check\nbox']",
            "[type='checkbox'",
            "[type[checked]]",
            "input,",
            ",input",
            "input,[broken",
            "input, [type~=]",
            "\u{2003}input:unknown",
        ] {
            let mut rules = Vec::new();
            parse_sheet(&format!("{selector}{{color:red}}"), &mut rules);
            assert!(
                rules.is_empty(),
                "unsupported selector became a rule: {selector}"
            );
        }
        // Non-ASCII code points are identifier starts, not CSS whitespace.
        // Acceptance must retain the whole type name rather than broaden to input.
        let selector = parse_selector("\u{2003}input").unwrap();
        assert_eq!(selector.parts[0].tag.as_deref(),Some("\u{2003}input"));
        let doc = crate::html::parse("<!doctype html><input>");
        let order:Vec<_>=(0..doc.nodes.len()).collect();let mut work=100_000;
        assert!(query_first(&doc,"\u{2003}input",&order,None,&mut work).unwrap().is_none());
        assert!(parse_selector(&["div"; 12].join(" ~ ")).is_some());
        assert!(parse_selector(&["div"; 13].join(" ~ ")).is_none());
        assert!(
            parse_selector(&format!("[data-x='{}']", "a".repeat(MAX_SELECTOR_BYTES))).is_none()
        );
        assert!(parse_selector_list(&["input"; 16].join(","), false).is_some());
        assert!(parse_selector_list(&["input"; 17].join(","), false).is_some());
    }

    #[test]
    fn external_sheets_keep_document_order_and_at_rules_do_not_leak() {
        let doc = parse("<style>p{color:red}@media print{p{display:none}}</style><link rel=stylesheet href=x><style>p{font-weight:bold}</style><p id=a>A</p>");
        let link = doc
            .nodes
            .iter()
            .position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "link"))
            .unwrap();
        let styles = compute(&doc, &HashMap::from([(link, "p{color:blue}".to_owned())]));
        let node = doc
            .nodes
            .iter()
            .position(
                |node| matches!(&node.kind, NodeKind::Element { id: Some(id), .. } if id == "a"),
            )
            .unwrap();
        assert_eq!(styles[node].color, 0x0000ff);
        assert_eq!(styles[node].display, Display::Block);
        assert!(styles[node].bold);
    }

    #[test]
    fn inert_subtrees_do_not_supply_styles_but_display_none_does_not_disable_a_sheet() {
        let doc = parse("<style>p{color:blue}</style><template><style>p{color:red}</style><link rel=stylesheet href=x></template><iframe><style>p{display:none}</style></iframe><object><style>p{font-size:99px}</style></object><div style='display:none'><style>p{font-weight:bold}</style></div><p id=live>Visible</p>");
        let link = doc
            .nodes
            .iter()
            .position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "link"))
            .unwrap();
        let styles = compute(
            &doc,
            &HashMap::from([(link, "p{color:green;display:none}".to_owned())]),
        );
        let live = doc
            .nodes
            .iter()
            .position(
                |node| matches!(&node.kind, NodeKind::Element { id: Some(id), .. } if id == "live"),
            )
            .unwrap();
        assert_eq!(styles[live].color, 0x0000ff);
        assert_eq!(styles[live].display, Display::Block);
        assert_eq!(styles[live].font_size, 16.0);
        assert!(styles[live].bold);
    }

    #[test]
    fn reparented_older_nodes_inherit_from_newer_parents_in_physical_tree_order() {
        let mut doc = parse("<p id=older>child<b id=inner>nested</b></p><div id=newer style='color:#123456;font-size:23px'>parent</div>");
        let older = (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some("older"))
            .unwrap();
        let inner = (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some("inner"))
            .unwrap();
        let newer = (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some("newer"))
            .unwrap();
        assert!(older < newer);
        doc.nodes[0].children.retain(|&node| node != older);
        doc.nodes[newer].children.push(older);
        let styles = compute(&doc, &HashMap::new());
        assert_eq!(styles.len(), doc.nodes.len());
        assert_eq!(styles[older].color, 0x123456);
        assert_eq!(styles[inner].color, 0x123456);
        assert_eq!(styles[older].font_size, 23.0);
        assert_eq!(styles[inner].font_size, 23.0);
        assert!(styles[inner].bold);

        doc.nodes[0].children.retain(|&node| node != newer);
        let detached = compute(&doc, &HashMap::new());
        assert_eq!(detached[newer].color, Style::default().color);
        assert_eq!(detached[older].font_size, Style::default().font_size);
    }

    #[test]
    fn reparented_older_stylesheets_remain_inert_under_newer_containers() {
        let mut doc = parse("<style id=older>p{color:red}</style><style>p{color:blue}</style><p id=live>visible</p><template id=newer></template>");
        let older = (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some("older"))
            .unwrap();
        let newer = (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some("newer"))
            .unwrap();
        let live = (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some("live"))
            .unwrap();
        doc.nodes[0].children.retain(|&node| node != older);
        doc.nodes[newer].children.push(older);
        let styles = compute(&doc, &HashMap::new());
        assert_eq!(styles[live].color, 0x0000ff);
        assert_eq!(styles[older].display, Display::None);

        // A detached sheet must not affect the connected document either.
        doc.nodes[0].children.retain(|&node| node != newer);
        let styles = compute(&doc, &HashMap::new());
        assert_eq!(styles[live].color, 0x0000ff);
    }

    #[test]
    fn stylesheet_media_enables_screen_and_all_but_skips_print_and_viewport_attributes() {
        let doc = parse("<style media=print>p{display:none}</style><style media='(max-width:600px)'>p{font-size:99px}</style><style media=' SCREEN '>p{color:blue}</style><style media=all>p{font-weight:bold}</style><p id=live>Visible</p>");
        let styles = compute(&doc, &HashMap::new());
        let live = doc
            .nodes
            .iter()
            .position(
                |node| matches!(&node.kind, NodeKind::Element { id: Some(id), .. } if id == "live"),
            )
            .unwrap();
        assert_eq!(styles[live].color, 0x0000ff);
        assert_eq!(styles[live].display, Display::Block);
        assert_eq!(styles[live].font_size, 16.0);
        assert!(styles[live].bold);
    }
}

#[cfg(test)]
#[path="css_media_tests.rs"]
mod media_tests;

#[path="css_selector_state.rs"]
mod selector_state;

#[cfg(test)]
#[path="css_selector_negation_tests.rs"]
mod selector_negation_tests;

#[cfg(test)]
#[path="css_selector_negation_protocol_tests.rs"]
mod selector_negation_protocol_tests;

#[cfg(test)]
#[path="css_responsive_tests.rs"]
mod responsive_tests;

#[cfg(test)]
#[path="css_rgba_border_tests.rs"]
mod rgba_border_tests;

#[cfg(test)]
#[path="css_background_variable_tests.rs"]
mod background_variable_tests;

#[cfg(test)]
#[path="css_color_variable_tests.rs"]
mod color_variable_tests;

#[cfg(test)]
#[path="css_font_size_variable_tests.rs"]
mod font_size_variable_tests;

#[cfg(test)]
#[path="css_computed_style_tests.rs"]
mod computed_style_tests;

#[cfg(test)]
#[path="css_overflow_tests.rs"]
mod overflow_tests;

#[cfg(test)]
#[path="css_position_tests.rs"]
mod position_tests;

#[cfg(test)]
#[path="css_translate_tests.rs"]
mod translate_tests;

#[cfg(test)]
#[path="css_attribute_substring_tests.rs"]
mod attribute_substring_tests;

#[cfg(test)]
#[path="css_layout_variable_tests.rs"]
mod layout_variable_tests;

#[cfg(test)]
#[path="css_sizing_math_tests.rs"]
mod sizing_math_tests;

#[cfg(test)]
#[path="css_viewport_sizing_tests.rs"]
mod viewport_sizing_tests;

#[cfg(test)]
#[path="css_structural_tests.rs"]
mod structural_tests;

#[path="css_structural.rs"]
mod structural;

#[path="css_interaction_style.rs"]
mod interaction_style;
pub(crate) use interaction_style::PointerEvents;

#[path="css_z_index.rs"]
pub(crate) mod z_index;

#[path = "css_order.rs"]
pub(crate) mod order;

#[cfg(test)]
#[path = "css_order_tests.rs"]
mod order_tests;

#[cfg(test)]
#[path="css_svg_geometry_tests.rs"]
mod svg_geometry_tests;

#[cfg(test)]
#[path="css_svg_paint_tests.rs"]
mod svg_paint_tests;

#[cfg(test)]
#[path="css_class_exact_tests.rs"]
mod class_exact_tests;

#[cfg(test)]
#[path="css_selector_ident_start_tests.rs"]
mod selector_ident_start_tests;

#[cfg(test)]
#[path="css_id_exact_tests.rs"]
mod css_id_exact_tests;

#[cfg(test)]
#[path = "css_border_default_tests.rs"]
mod border_default_tests;

#[cfg(test)]
#[path = "css_inset_value_tests.rs"]
mod inset_value_tests;

#[cfg(test)]
#[path = "css_background_size_tests.rs"]
mod background_size_tests;

#[cfg(test)]
#[path = "css_image_placement_tests.rs"]
mod image_placement_tests;

#[cfg(test)]
#[path = "css_font_value_tests.rs"]
mod font_value_tests;

#[cfg(test)]
#[path="css_relational_tests.rs"]
mod relational_tests;

#[cfg(test)]
#[path="css_tab_size_tests.rs"]
mod tab_size_tests;

#[cfg(test)]
#[path = "css_gap_admission_tests.rs"]
mod gap_admission_tests;

#[cfg(test)]
#[path = "css_inline_raw_admission_tests.rs"]
mod inline_raw_admission_tests;

#[cfg(test)]
#[path = "css_background_image_raw_tests.rs"]
mod css_background_image_raw_tests;

#[cfg(test)]
#[path = "css_list_marker_tests.rs"]
mod list_marker_tests;

#[cfg(test)]
#[path = "css_numbered_marker_tests.rs"]
mod numbered_marker_tests;

#[cfg(test)]
#[path="css_text_indent_tests.rs"]
mod text_indent_tests;

#[cfg(test)]
#[path="css_word_spacing_tests.rs"]
mod word_spacing_tests;

#[cfg(test)]
#[path="css_letter_spacing_tests.rs"]
mod letter_spacing_tests;
