//! A bounded CSS subset for block, inline and basic flex layout.
use std::collections::HashMap;
use std::time::Instant;
#[path="css_stylesheet_cache.rs"]
mod stylesheet_cache;
#[path="css_typed_values.rs"]
mod typed_values;
#[path="css_shared_styles.rs"]
mod shared_styles;
#[path = "css_property_table.rs"]
mod property_table;
use property_table::Status;
#[path = "css_defaulting.rs"]
mod defaulting;
#[path="css_rule_candidates.rs"]
mod rule_candidates;
pub(crate) use stylesheet_cache::{sheet_faces, PreparedStylesheetCache, SheetFaces, StylesheetCache};
#[cfg(test)]
pub(crate) use stylesheet_cache::faces_of;

#[path = "css_syntax.rs"]
pub(crate) mod syntax;
pub(crate) use syntax::{declaration_items, without_comments};
#[path="css_media.rs"]
mod media;
#[path="css_supports.rs"]
pub(crate) mod supports;
#[path="css_imports.rs"]
pub(crate) mod imports;
#[path = "css_links.rs"]
pub(crate) mod links;
#[path="css_selector_comments.rs"]
mod selector_comments;
#[path="css_selector_groups.rs"]
mod selector_groups;
#[path = "css_selector_names.rs"]
pub(crate) mod selector_names;
pub use media::{Hover, MediaEnvironment};
pub(crate) use media::{layer_names, media_can_match, Layers};

pub(crate) fn serialize_media_query_list(source: &str) -> String {
    media::serialize_list(source)
}

pub(crate) fn media_query_list_matches(query: &str, environment: Option<MediaEnvironment>) -> bool {
    media::matches(query, environment)
}
#[path="css_sizing_math.rs"]
mod sizing_math;
pub use sizing_math::{CalculatedLength, MathLength};
#[path="css_sizing_keywords.rs"]
mod sizing_keywords;
pub use sizing_keywords::SizeKeyword;
#[path="css_math.rs"]
mod math;
pub(crate) use math::{Calculation, Kind as MathKind, Percentages};
#[path="css_custom_properties.rs"]
mod custom_properties;
#[path="css_font_values.rs"]
mod font_values;
#[path="css_font_choice.rs"]
mod font_choice;
#[path = "css_glyph_units.rs"]
pub(crate) mod glyph_units;
#[path = "css_font_families.rs"]
pub(crate) mod font_families;
pub use font_families::FontFamily;
use font_families::read as font_families;
#[path = "css_font_sources.rs"]
mod font_sources;
pub use font_sources::FontSource;
#[cfg(test)]
#[path = "css_font_sources_tests.rs"]
mod font_sources_tests;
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
pub(crate) use mathml::{attribute_length as math_attribute_length, MathStyle, MATH_CELL_PADDING};
#[path="css_text_values.rs"]
mod text_values;
#[path = "css_text_align.rs"]
mod text_align;
#[path = "css_pseudo_elements.rs"]
pub(crate) mod pseudo_elements;
#[path = "css_first_line.rs"]
pub(crate) mod first_line;
#[path = "css_hanging_punctuation.rs"]
mod hanging_punctuation;
#[path = "css_text_decoration.rs"]
pub(crate) mod text_decoration;
#[path = "css_text_shadow.rs"]
pub(crate) mod text_shadow;
#[path = "css_text_emphasis.rs"]
pub(crate) mod text_emphasis;
#[path = "css_ruby.rs"]
pub(crate) mod ruby;
#[path = "css_generated_content.rs"]
pub(crate) mod generated_content;
#[path = "css_text_overflow.rs"]
pub(crate) mod text_overflow;
#[path = "css_initial_letter.rs"]
pub(crate) mod initial_letter;
#[path = "css_text_transform.rs"]
mod text_transform;
pub(crate) use text_transform::{Case, TextTransform, NAME as TEXT_TRANSFORM};
pub(crate) use hanging_punctuation::{HangingPunctuation, HangingStops, NAME as HANGING_PUNCTUATION};
pub(crate) use text_align::{line_side, property as aligns_text, stiff_side, LastAlign, TextJustify};
#[path = "css_writing_mode.rs"]
pub(crate) mod writing_mode;
pub(crate) use writing_mode::{Combine, TextOrientation, Writing, WritingMode};
#[path = "css_text_direction.rs"]
mod text_direction;
pub(crate) use text_direction::{field_direction, DirectionScope};
#[path="css_shorthand_names.rs"]
mod shorthand_names;
#[path = "css_list_style.rs"]
mod list_style;
pub use list_style::ListStyle;
pub(crate) use pseudo_elements::marker_defaults;
#[path = "css_counters.rs"]
mod counters;
#[path = "css_counter_style.rs"]
mod counter_style;
#[path = "css_counter_style_rules.rs"]
mod counter_style_rules;
pub(crate) use counter_style::Styles as CounterStyles;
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
#[path = "css_vertical_align.rs"]
pub(crate) mod vertical_align;
#[cfg(test)]
#[path = "css_vertical_align_tests.rs"]
mod vertical_align_tests;
#[path = "css_white_space_trim.rs"]
mod white_space_trim;
pub(crate) use white_space_trim::SpaceTrim;
#[cfg(test)]
#[path = "css_white_space_trim_tests.rs"]
mod white_space_trim_tests;
#[cfg(test)]
#[path="css_text_wrap_mode_tests.rs"]
mod text_wrap_mode_tests;
#[path="css_tree_counting.rs"]
pub(crate) mod tree_counting;
#[path="css_svg_geometry.rs"]
mod svg_geometry;
#[path="css_svg_paint.rs"]
mod svg_paint;
#[path="css_computed_style.rs"]
mod computed_style;
pub(crate) use computed_style::{CascadeOutput, ComputedProperties, ComputedStyleUnavailable, CssBudget};
use computed_style::check_css_deadline;
#[cfg(test)]
pub(crate) use custom_properties::overflowing_map;
pub(crate) fn custom_property_name(name: &str) -> bool { custom_properties::custom_name(name) }
/// Whether a style sheet can have the name of a custom property as it is.
pub(crate) fn computed_custom_property_name(name: &str) -> bool { custom_property_name(name) && syntax::written_name(name) == name }
/// The value of an environment variable for the text between the brackets of
/// `env()`, and its fallback. Nothing if the text is not valid.
pub(crate) fn environment(text: &str) -> Option<(Option<&'static str>, Option<&str>)> { env::read(text).map(|used| (used.value, used.fallback)) }
pub(crate) fn inline_custom_value(value: &str) -> bool { value.len() <= custom_properties::MAX_OUTPUT && custom_properties::valid_syntax(value) }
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
#[path = "css_logical_names.rs"]
pub(crate) mod logical_names;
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
/// Queries up to this length pay nothing for their syntax when it is simple.
const FREE_QUERY_BYTES: usize = 8 * 1024;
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
    let mut sources=Vec::new();let mut sets=links::Sets::default();
    let mut seen=vec![false;doc.nodes.len()];let mut stack=if doc.nodes.is_empty(){Vec::new()}else{vec![0]};
    while let Some(node)=stack.pop() {
        if let Some(meter)=meter.as_deref_mut() {meter.work(3)?;}
        if node>=doc.nodes.len() || seen[node] {continue;}seen[node]=true;
        let entry=&doc.nodes[node];
        let tag=crate::html::resource_name(entry);
        if matches!(tag,"template"|"iframe"|"object")&&!doc.ordinary_templates.contains(&node) || tag=="noscript"&&doc.scripting_enabled {continue;}
        if let Some(meter)=meter.as_deref_mut() {meter.work(entry.children.len())?;}
        stack.extend(entry.children.iter().rev().copied().filter(|&child|child!=0));
        if tag=="meta" {sets.meta(doc,node);continue;}
        if !matches!(tag,"style"|"link") && !matches!(entry.kind,NodeKind::ProcessingInstruction{..}) {continue;}
        if tag == "style" && doc.withheld_inline_styles.contains(&node) {continue;}
        if let Some(meter)=meter.as_deref_mut() {
            if let NodeKind::ProcessingInstruction{data,..}=&entry.kind {meter.work(data.used_bytes())?;meter.copies(data.used_bytes())?;}
            if let NodeKind::Element{attrs,..}=&entry.kind {
                meter.work(attrs.len().saturating_mul(if tag=="link" {12} else {4}))?;
                for attr in attrs {
                    meter.work(attr.name.bytes().max(1).div_ceil(64))?;
                    if attr.name.html_is("media") {meter.work(attr.value.len().max(1).div_ceil(64).saturating_mul(4))?;}
                }
            }
        }
        let Some(owner)=links::owner(doc,node) else {continue;};
        sets.sheet(&owner);
        if !media::matches(&owner.media,environment) {continue;}
        // A style element has one too, once the sheets that it imports are there.
        let loaded=replacement.filter(|(owner,_)|*owner==node).map(|(_,source)|source).or_else(||external.get(&node).map(String::as_str));
        let source=if let Some(source)=loaded {std::borrow::Cow::Borrowed(source)} else if tag!="style" {continue;} else {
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
        let length=source.len();
        let source=syntax::prepared(source);
        if let (std::borrow::Cow::Owned(_),true,Some(meter))=(&source,loaded.is_some(),meter.as_deref_mut()) {meter.copies(length)?;}
        sets.member(owner,sources.len());
        sources.push(SheetCandidate::Source(node,source));
    }
    sets.choose(&mut sources);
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
    // The sheet is there, and waits until its set is chosen.
    if links::in_a_set(doc,node) && !errors.iter().any(|error|error.starts_with(&prefix)) {return Ok(usage);}
    Err(errors.into_iter().find(|error|error.starts_with(&prefix)).unwrap_or_else(||"Stylesheet is not active in the current connected document.".into()))
}
pub(crate) fn document_order(doc:&Document)->Vec<usize> {
    let mut order=Vec::new();let mut seen=vec![false;doc.nodes.len()];let mut stack=if doc.nodes.is_empty(){Vec::new()}else{vec![0]};
    while let Some(node)=stack.pop(){if node>=seen.len()||seen[node]{continue;}seen[node]=true;order.push(node);stack.extend(doc.nodes[node].children.iter().rev().copied().filter(|&child|child!=0));}order
}
/// Whether the text of a style element is a style sheet by its type.
pub(crate) fn is_style_block(doc:&Document,node:usize)->bool {doc.attr(node,"type").is_none_or(|kind|kind.is_empty()||kind.eq_ignore_ascii_case("text/css"))}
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

#[derive(Clone, Debug, PartialEq)]
pub enum Length {
    Auto,
    Px(f32),
    Percent(f32),
    Em(f32),
    Rem(f32),
    Calc(CalculatedLength),
    Math(std::sync::Arc<MathLength>),
    /// A word that sizes a box. Lengths of other kinds never have it.
    Keyword(SizeKeyword),
}

impl Length {
    /// Whether the size of the window can still change what this is.
    fn waits(&self)->bool{matches!(self,Self::Calc(_)|Self::Math(_))}
    pub fn has_percentage(&self)->bool{matches!(self,Self::Percent(_))||matches!(self,Self::Calc(value)if value.percentage)||matches!(self,Self::Math(value)if value.has_percentage())}
    pub fn resolve(&self, reference: f32, font: f32, root_font: f32) -> Option<f32> {
        let value = match *self {
            Self::Auto | Self::Keyword(_) => return None,
            Self::Math(ref value)=>value.resolve(reference,font,root_font)?.clamp(-100_000.0,100_000.0)as f32,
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
    Contents,
    Block,
    Inline,
    InlineBlock,
    InlineFlex,
    InlineGrid,
    InlineTable,
    Flex,
    Grid,
    Table,
    TableRowGroup,
    TableRow,
    TableCell,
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
    /// As `stretch`, but a picture in a grid keeps its size.
    Normal,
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
            Self::Center => FlexAlign::Center, Self::Normal => FlexAlign::Normal,
        }
    }
}

impl FlexAlign {
    /// The place, where `normal` is `stretch`, and whether it is a safe one.
    pub(crate) fn unpack(self) -> (Self, bool) {
        let (place, safe) = match self {
            Self::Safe(position) => (position.alignment(), true),
            Self::Unsafe(position) => (position.alignment(), false),
            other => (other, false),
        };
        (if place == Self::Normal { Self::Stretch } else { place }, safe)
    }

    pub(crate) fn normal(self) -> bool {
        matches!(self, Self::Normal | Self::Safe(FlexPosition::Normal) | Self::Unsafe(FlexPosition::Normal))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    /// The words of a line go apart until it is full.
    Justify,
}

/// Inherited tab intervals: numbers retain their space-metric multiplier;
/// lengths are computed to CSS pixels before inheritance.
#[derive(Clone, Debug, PartialEq)]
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

#[derive(Clone, Debug, PartialEq)]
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

#[derive(Clone, Debug, PartialEq)]
pub enum BackgroundSize {
    Auto,
    Contain,
    Cover,
    /// Computed lengths, retained percentages and intrinsic auto axes.
    Dimensions([Length; 2]),
}

#[derive(Clone, Debug)]
pub enum LineHeight {
    Normal,
    Factor(f32),
    Length(Length),
}

#[derive(Clone, Debug)]
pub struct Style {
    pub display: Display,
    /// Empty block ::before with a supported top padding, resolved in layout.
    pub(crate) content: generated_content::Own,
    pub(crate) counters: counters::Own,
    pub(crate) quotes: generated_content::Quotes,
    pub(crate) display_alias:Option<&'static str>,
    /// The display of the nearest box: its own, or for `contents` the one of
    /// the element around it.
    pub(crate) box_around: Display,
    pub(crate) float:FloatSide,
    pub(crate) clear:FloatSide,
    /// The `clear` of an empty block `::after`.
    pub(crate) skip_contents: bool,
    pub position: Position,
    /// A non-none identity translation still establishes a containing block.
    pub transform: Transform,
    pub(crate) translate: Transform,
    /// Computed physical axes; scrollbars and scroll APIs are separate.
    pub overflow: Overflow,
    pub visible:bool,
    /// `visibility` is `collapse`, and not `hidden`.
    pub(crate) collapse:bool,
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
    pub font_families: Vec<FontFamily>,
    pub font_weight: u16,
    pub bold: bool,
    pub italic: bool,
    /// The lines that the element itself asks for.
    pub(crate) decoration: Option<std::sync::Arc<text_decoration::TextDecoration>>,
    pub(crate) underlining: text_decoration::Underlining,
    /// The marks at the characters, if anything about them is not as usual.
    pub(crate) emphasis: Option<std::sync::Arc<text_emphasis::TextEmphasis>>,
    pub(crate) shadows: text_shadow::Shadows,
    /// What stands at the ends of its lines. Not inherited.
    pub(crate) line_ends: text_overflow::TextOverflow,
    pub(crate) font_choice: FontChoice,
    /// Nothing if both properties are "normal".
    pub(crate) font_settings: Option<std::sync::Arc<FontSettings>>,
    pub(crate) math: MathStyle,
    pub align: Align,
    pub legacy_align: Option<Align>,
    /// Alignment to the start (false) or the end (true) of a line. `align`
    /// has its side for the direction of this element.
    pub(crate) align_end: Option<bool>,
    pub(crate) align_last: LastAlign,
    pub(crate) text_justify: TextJustify,
    pub(crate) hanging: HangingPunctuation,
    pub(crate) ruby: ruby::Ruby,
    pub(crate) initial: initial_letter::InitialLetter,
    pub(crate) direction_scope: DirectionScope,
    pub line_height: LineHeight,
    // Availability of inherited computed lengths, before their font provenance is lost.
    pub line_height_known: bool,
    pub white_space: WhiteSpace,
    /// Not inherited, as the three parts of `vertical-align` below.
    pub(crate) white_space_trim: SpaceTrim,
    pub(crate) baseline_source: vertical_align::BaselineSource,
    pub(crate) alignment_baseline: vertical_align::AlignmentBaseline,
    pub(crate) dominant_baseline: vertical_align::AlignmentBaseline,
    pub(crate) baseline_shift: vertical_align::BaselineShift,
    pub overflow_wrap: OverflowWrap,
    pub word_break: WordBreak,
    pub line_break: LineBreak,
    pub hyphens: Hyphens,
    pub tab_size: TabSize,
    pub tab_size_known: bool,
    pub list_style: ListStyle,
    /// The picture that is the marker of an item.
    pub(crate) list_image: Option<std::sync::Arc<BackgroundImage>>,
    pub(crate) list_inside: bool,
    /// The direction of the parent says where a marker outside stands.
    pub(crate) marker_by_parent: bool,
    pub(crate) text_indent: TextIndent,
    pub(crate) text_indent_known: bool,
    pub(crate) word_spacing: Length,
    pub(crate) word_spacing_known: bool,
    pub(crate) letter_spacing: Length,
    pub(crate) letter_spacing_known: bool,
    pub(crate) spacing_rtl: bool,
    pub(crate) writing: Writing,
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
    /// Whether a style sheet gives `width` and `height`, `auto` included.
    /// Otherwise the attributes of a picture count.
    pub(crate) sized: [bool; 2],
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
            content: None,
            counters: None,
            quotes: generated_content::Quotes::Auto,
            display_alias:None,
            float:FloatSide::None,
            clear:FloatSide::None,
            box_around: Display::Inline,
            skip_contents: false,
            position: Position::Static,
            transform: Transform::None,
            translate: Transform::None,
            overflow: Overflow::default(),
            visible:true,collapse:false,pointer_events:PointerEvents::Auto,z_index:None,
            order: order::Value::default(),
            inset: [const { Length::Auto }; 4],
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
            decoration: None,
            underlining: text_decoration::Underlining::default(),
            emphasis: None,
            shadows: None,
            line_ends: None,
            font_choice: FontChoice::default(),
            font_settings: None,
            math: MathStyle::default(),
            align: Align::Left,
            legacy_align: None,
            align_end: Some(false),
            align_last: LastAlign::Auto,
            text_justify: TextJustify::Auto,
            hanging: HangingPunctuation::NONE,
            ruby: ruby::Ruby::default(),
            initial: Default::default(),
            direction_scope: DirectionScope::Normal,
            line_height: LineHeight::Normal,
            line_height_known: true,
            white_space: WhiteSpace::Normal,
            white_space_trim: SpaceTrim::NONE,
            baseline_source: vertical_align::BaselineSource::Auto,
            alignment_baseline: vertical_align::AlignmentBaseline::Baseline,
            dominant_baseline: vertical_align::AlignmentBaseline::Baseline,
            baseline_shift: vertical_align::BaselineShift::NONE,
            overflow_wrap: OverflowWrap::Normal,
            word_break: WordBreak::Normal,
            line_break: LineBreak::Auto,
            hyphens: Hyphens::Manual,
            tab_size: TabSize::Spaces(8.0),
            tab_size_known: true,
            list_style: ListStyle::Disc,
            list_image: None,
            list_inside: false,
            marker_by_parent: false,
            text_indent: TextIndent::default(),
            text_indent_known: true,
            word_spacing: Length::Px(0.0),
            word_spacing_known: true,
            letter_spacing: Length::Px(0.0),
            letter_spacing_known: true,
            spacing_rtl: false,
            writing: Writing::default(),
            language: None,
            margin: [const { Length::Px(0.0) }; 4],
            scroll_margin: [const { Length::Px(0.0) }; 4],
            scroll_padding: [const { Length::Auto }; 4],
            padding: [const { Length::Px(0.0) }; 4],
            border_width: [const { Length::Px(3.0) }; 4],
            border_color: [None; 4],
            border_alpha: [255; 4],
            border_solid: [false; 4],
            border_radius: [const { Some(Length::Px(0.0)) }; 4],
            width: Length::Auto,
            max_width: None,
            height: Length::Auto,
            min_width: Length::Auto,
            min_height: Length::Auto,
            max_height: None,
            sized: [false; 2],
            border_box: false,
            flex_direction: FlexDirection::Row,
            flex_wrap: false,
            flex_wrap_reverse: false,
            justify_content: FlexPack::Start,
            align_content: FlexPack::Stretch,
            align_items: FlexAlign::Normal,
            align_self: None,
            justify_items: Justify::Normal,
            justify_self: Justify::Auto,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: Length::Auto,
            gap: [const { Length::Px(0.0) }; 2],
            grid_columns: GridColumns::default(),
            grid_column: [grid_tracks::GridLine::Auto; 2],
            grid_auto_stretch: true,
            border_spacing: [const { Length::Px(0.0) }; 2],
            caption_bottom: false,
        }
    }
}

impl Style {
    pub(crate) fn circular_radius(&self) -> Option<f32> {
        radius::uniform(self.border_radius.clone())
    }

    pub(crate) fn inherited(parent: &Self) -> Self {
        Self {
            visible:parent.visible,collapse:parent.collapse,pointer_events:parent.pointer_events,
            color: parent.color,
            svg_paint:parent.svg_paint.clone(),svg_paint_known:parent.svg_paint_known,
            image_rendering: parent.image_rendering,
            font_size: parent.font_size,
            root_font_size: parent.root_font_size,
            font_families: parent.font_families.clone(),
            font_weight: parent.font_weight,
            bold: parent.bold,
            italic: parent.italic,
            decoration: None,
            underlining: parent.underlining.clone(),
            emphasis: parent.emphasis.clone(),
            shadows: parent.shadows.clone(),
            content: None,
            counters: None,
            quotes: parent.quotes.clone(),
            line_ends: None,
            font_choice: parent.font_choice,
            font_settings: parent.font_settings.clone(),
            math: parent.math,
            align: parent.align,
            legacy_align: parent.legacy_align,
            align_end: parent.align_end,
            align_last: parent.align_last,
            text_justify: parent.text_justify,
            hanging: parent.hanging,
            ruby: parent.ruby,
            initial: parent.initial.inherited(),
            direction_scope: DirectionScope::Normal,
            line_height: parent.line_height.clone(),
            line_height_known: parent.line_height_known,
            white_space: parent.white_space,
            white_space_trim: SpaceTrim::NONE,
            baseline_source: vertical_align::BaselineSource::Auto,
            alignment_baseline: vertical_align::AlignmentBaseline::Baseline,
            dominant_baseline: parent.dominant_baseline,
            baseline_shift: vertical_align::BaselineShift::NONE,
            overflow_wrap: parent.overflow_wrap,
            word_break: parent.word_break,
            line_break: parent.line_break,
            hyphens: parent.hyphens,
            tab_size: parent.tab_size.clone(),
            tab_size_known: parent.tab_size_known,
            list_style: parent.list_style.clone(),
            list_image: parent.list_image.clone(),
            list_inside: parent.list_inside,
            marker_by_parent: parent.marker_by_parent,
            text_indent: TextIndent::inherited(parent),
            text_indent_known: parent.text_indent_known,
            word_spacing: word_spacing::inherited(parent),
            word_spacing_known: parent.word_spacing_known,
            letter_spacing: letter_spacing::inherited(parent),
            letter_spacing_known: parent.letter_spacing_known,
            border_spacing: parent.border_spacing.clone(),
            caption_bottom: parent.caption_bottom,
            spacing_rtl: parent.spacing_rtl,
            writing: parent.writing,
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
    // The address that the namespace has to have, which is empty for none.
    namespace: Option<std::sync::Arc<str>>,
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
    facts: Vec<facts::Fact>,
    // Only `:active` and `:hover`, and outside of every function.
    bare_action: bool,
}

#[derive(Debug)]
struct AttributeSelector {
    space: selector_names::Space,
    name: String,
    // The authored case, kept only when it differs. All but HTML elements in
    // an HTML document compare it exactly.
    cased: Option<String>,
    value: Option<String>,
    operator: AttributeOperator,
    // What the flag says, or nothing without one.
    fold: Option<bool>,
    // Whether HTML elements fold the values of this attribute without a flag.
    listed: bool,
    substring_prefix: Vec<usize>,
}
#[derive(Clone,Copy,Debug)]
enum AttributeOperator {Exact,Token,Dash,Prefix,Suffix,Substring}

#[path="css_attribute_substrings.rs"]
mod attribute_substrings;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Relation {
    Descendant,
    Child,
    AdjacentSibling,
    GeneralSibling,
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum SelectorTarget { Element, Marker, Before, After, BeforeMarker, AfterMarker, FirstLetter, FirstLine, Prefix, Suffix }

#[derive(Debug)]
struct Selector {
    target: SelectorTarget,
    parts: Vec<Compound>,
    relations: Vec<Relation>,
    specificity: (u16, u16, u16),
    relative: Option<Relation>,
}

impl Selector{fn depends_on_hover(&self)->bool{self.target==SelectorTarget::Element&&self.parts.iter().any(|p|p.hover||p.negations.iter().chain(&p.groups).chain(&p.relational).flatten().chain(p.structural.iter().flat_map(structural::Predicate::listed)).any(Selector::depends_on_hover))}}

struct Rule {
    layer: usize,
    selectors: Vec<Selector>,
    declarations: Vec<Declaration>,
    /// The typed value of each declaration, once the sheet is prepared.
    typed: Vec<typed_values::Typed>,
    /// Whether `all`, or a keyword that takes declarations back, is among them.
    resets: bool,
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
    checked: Option<&dyn control_states::Controls>,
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
    checked: Option<&dyn control_states::Controls>,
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
    doc:&Document,source:&str,candidates:&[usize],checked:Option<&dyn control_states::Controls>,
    budget:&mut usize,result_bytes:usize,result_limit:Option<usize>,copy_budget:&mut usize,
)->Result<Vec<usize>,String> {
    query_matches(doc,source,candidates,checked,budget,false,result_bytes,result_limit,copy_budget)
}

/// No author callbacks run here. The caller owns a byte-admitted candidate
/// vector and checked topology; compaction reuses that backing for the result.
#[cfg(test)]
pub fn query_with_topology(
    doc:&Document,source:&str,candidates:Vec<usize>,checked:Option<&dyn control_states::Controls>,
    budget:&mut usize,parents:&[Option<usize>],sibling_slots:&[usize],first_only:bool,copy_budget:&mut usize,
)->Result<Vec<usize>,String> {
    query_scoped_with_topology(doc,source,candidates,checked,budget,parents,sibling_slots,first_only,copy_budget,None)
}

/// The query receiver is fixed before matching, including matches/closest.
/// Descendant candidate filtering never replaces the receiver's scope identity.
pub fn query_scoped_with_topology(
    doc:&Document,source:&str,mut candidates:Vec<usize>,checked:Option<&dyn control_states::Controls>,
    budget:&mut usize,parents:&[Option<usize>],sibling_slots:&[usize],first_only:bool,copy_budget:&mut usize,
    scope:Option<usize>,
)->Result<Vec<usize>,String> {
    let (group_work, group_storage)=selector_groups::query_cost(source);
    let storage=structural::query_cost(source).max(group_storage);
    let syntax_work=group_work.max(if storage==0{0}else{source.len().saturating_mul(4)});
    if syntax_work>*budget{*budget=0;return Err("DOM selector syntax work allowance exhausted.".into());}
    *budget-=syntax_work;
    if storage>*copy_budget{*copy_budget=0;return Err("DOM selector syntax copy allowance exhausted.".into());}
    *copy_budget-=storage;
    let selectors=parse_selector_list(&syntax::given(source),false).ok_or("Invalid selector or selector syntax outside the supported subset.")?;
    // Detached leaves and parked inert slots can extend the document arena
    // without participating in the checked connected topology. Per-node
    // lookups treat their missing parent/sibling metadata as absent ancestry.
    let positions=structural::Positions::default();
    let context=MatchContext{doc,parents,previous_elements:&[],sibling_slots:Some(sibling_slots),checked,charge_text:true,scope:relational::scope_root(doc,scope),relative_anchor:None,positions:Some(&positions)};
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

pub fn valid_query_selector(source: &str) -> bool { valid_selector_in(source, &selector_names::Namespaces::default()) }
fn valid_selector_in(source: &str, names: &selector_names::Namespaces) -> bool {
    parse_selector_list_in(&syntax::given(source), false, names).is_some()
}

#[cfg(test)]
fn query_matches(
    doc: &Document,
    source: &str,
    candidates: &[usize],
    checked: Option<&dyn control_states::Controls>,
    budget: &mut usize,
    first_only: bool,
    result_bytes:usize,
    result_limit:Option<usize>,
    copy_budget:&mut usize,
) -> Result<Vec<usize>, String> {
    let selectors = parse_selector_list(&syntax::given(source), false)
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
    let positions = structural::Positions::default();
    let context = MatchContext {
        doc,
        parents: &parents,
        previous_elements: &previous_elements,
        sibling_slots:None,
        checked,
        charge_text: true,
        scope: relational::scope_root(doc,None),
        relative_anchor: None,
        positions: Some(&positions),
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
    checked: Option<&dyn control_states::Controls>,
) -> Vec<Style> {
    compute_with_environment(doc,external,checked,doc.media_environment)
}

pub(crate) fn compute_with_environment<'s>(
    doc: &Document,
    external: &HashMap<usize,String>,
    checked: Option<&dyn control_states::Controls>,
    surroundings: impl Into<glyph_units::Surroundings<'s>>,
) -> Vec<Style> {
    let output = compute_with_environment_and_properties(doc, external, checked, surroundings);
    output.styles.into_iter().map(std::sync::Arc::unwrap_or_clone).collect()
}

pub(crate) fn compute_with_environment_and_properties<'s>(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn control_states::Controls>,
    surroundings: impl Into<glyph_units::Surroundings<'s>>,
) -> CascadeOutput {
    // Only an explicitly supplied script budget makes the shared core fallible.
    compute_cascade(doc, external, checked, surroundings.into(), None, None, None, false).expect("unbudgeted CSS cascade")
}

pub(crate) fn compute_with_environment_and_properties_budgeted<'s>(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn control_states::Controls>,
    surroundings: impl Into<glyph_units::Surroundings<'s>>,
    budget: &mut CssBudget<'_>,
) -> Result<CascadeOutput, String> {
    compute_cascade(doc, external, checked, surroundings.into(), Some(budget), None, None, false)
}

/// Preserve the established layout allowance while reserving the additional
/// transform/opacity parser, cascade and snapshot work before it runs.
pub(crate) fn compute_with_environment_and_properties_transform_budgeted<'s>(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn control_states::Controls>,
    surroundings: impl Into<glyph_units::Surroundings<'s>>,
    budget: &mut CssBudget<'_>,
) -> Result<CascadeOutput, String> {
    compute_cascade(doc, external, checked, surroundings.into(), None, Some(budget), None, false)
}

pub(crate) fn compute_with_environment_and_properties_cached<'s>(
    doc: &Document, external: &HashMap<usize,String>, checked: Option<&dyn control_states::Controls>,
    surroundings: impl Into<glyph_units::Surroundings<'s>>, cache: Option<&StylesheetCache>,
) -> CascadeOutput {
    compute_cascade(doc,external,checked,surroundings.into(),None,None,cache,true).expect("unbudgeted cached CSS cascade")
}

pub(crate) fn compute_with_environment_and_properties_budgeted_cached<'s>(
    doc: &Document, external: &HashMap<usize,String>, checked: Option<&dyn control_states::Controls>,
    surroundings: impl Into<glyph_units::Surroundings<'s>>, budget: &mut CssBudget<'_>, cache: Option<&StylesheetCache>,
) -> Result<CascadeOutput,String> {
    compute_cascade(doc,external,checked,surroundings.into(),Some(budget),None,cache,true)
}

pub(crate) fn compute_with_environment_and_properties_transform_budgeted_cached<'s>(
    doc: &Document, external: &HashMap<usize,String>, checked: Option<&dyn control_states::Controls>,
    surroundings: impl Into<glyph_units::Surroundings<'s>>, budget: &mut CssBudget<'_>, cache: Option<&StylesheetCache>,
) -> Result<CascadeOutput,String> {
    compute_cascade(doc,external,checked,surroundings.into(),None,Some(budget),cache,true)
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
    checked: Option<&dyn control_states::Controls>,
    surroundings: glyph_units::Surroundings<'_>,
    meter: Option<&mut CssBudget<'_>>,
    transform_meter: Option<&mut CssBudget<'_>>,
    previous_sheets: Option<&StylesheetCache>,
    retain_sheets: bool,
) -> Result<CascadeOutput, String> {
    cascade_pass(doc, external, checked, surroundings, meter, transform_meter, previous_sheets, retain_sheets, None)
}

/// Compute the styles of all nodes, or of those on first lines alone.
#[allow(clippy::too_many_arguments)]
fn cascade_pass(
    doc: &Document,
    external: &HashMap<usize, String>,
    checked: Option<&dyn control_states::Controls>,
    surroundings: glyph_units::Surroundings<'_>,
    mut meter: Option<&mut CssBudget<'_>>,
    mut transform_meter: Option<&mut CssBudget<'_>>,
    previous_sheets: Option<&StylesheetCache>,
    retain_sheets: bool,
    on_lines: Option<&first_line::Pass<'_>>,
) -> Result<CascadeOutput, String> {
    let environment = surroundings.window;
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
    let positions = structural::Positions::default();
    let match_context = MatchContext {
        doc,
        parents: &parents,
        previous_elements: &previous_elements,
        sibling_slots:None,
        checked,
        charge_text: meter.is_some(),
        scope: relational::scope_root(doc,None),
        relative_anchor: None,
        positions: Some(&positions),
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
    if let Some(pass) = on_lines { order.retain(|&node| pass.wanted[node]); }
    let parsed;
    let prepared = if let Some(pass) = on_lines { parsed = None; pass.sheets } else {
        parsed = Some(stylesheet_cache::prepare(doc,external,environment,previous_sheets,retain_sheets,
            meter.as_deref_mut(),transform_meter.as_deref_mut())?);
        parsed.as_ref().expect("sheets of this pass")
    };
    let rules = prepared.rules();
    let has_transform_rules = prepared.has_transform;

    let mut computed = vec![std::sync::Arc::new(Style::default()); doc.nodes.len()];
    let fonts = glyph_units::Fonts::new(surroundings.fonts);
    let mut owns: Vec<Option<glyph_units::Own>> = vec![None; doc.nodes.len()];
    let initial_own = fonts.own(&Style::default());
    let mut root_own = initial_own;
    // What the document gives to its elements.
    let document = crate::text_language::inherited(None, Some(facts::default_language(doc)), None)
        .map(|language| std::sync::Arc::new(Style { language: Some(language), ..Style::default() }));
    let mut shared = shared_styles::Shared::new(doc.nodes.len());
    let quirks = selector_names::quirks(doc);
    let mut margin_edges = margin_quirks::Edges::default();
    let mut matched: Vec<shared_styles::Match> = Vec::new();
    let has_boxes = generated_content::TARGETS.map(|target| on_lines.is_none() && rules.iter().any(|rule| rule.selectors.iter().any(|selector| selector.target == target)));
    let gives_content: Vec<bool> = if has_boxes == [false; 5] { Vec::new() } else { rules.iter().map(|rule| rule.declarations.iter().any(|declaration| declaration.name == "content")).collect() };
    let mut asked_boxes: Vec<generated_content::AskedBoxes> = Vec::new();
    let has_letters = rules.iter().any(|rule| rule.selectors.iter().any(|selector| matches!(selector.target, SelectorTarget::FirstLetter | SelectorTarget::Prefix | SelectorTarget::Suffix)));
    let mut first_letters: Vec<pseudo_elements::AskedLetter> = Vec::new();
    let has_lines = on_lines.is_none() && rules.iter().any(|rule| rule.selectors.iter().any(|selector| selector.target == SelectorTarget::FirstLine));
    let mut first_lines: Vec<pseudo_elements::Asked> = Vec::new();
    let mut lists = vec![list_style::Around::default(); doc.nodes.len()];
    let mut variables = vec![custom_properties::Variables::default(); doc.nodes.len()];
    let sibling_places = tree_counting::Places::new(doc, rules);
    let mut eligible = vec![false; doc.nodes.len()];
    let mut complete = true;
    let root = display::root(doc);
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
    let mut variable_budget = custom_properties::Budget::for_elements(doc.nodes.len());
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
            .or(document.as_ref().filter(|_| index == 0))
            .cloned()
            .unwrap_or_default();
        let given = on_lines.and_then(|pass| pass.given.get(&parents[index]?));
        let parent = given.map_or(parent, |given| given.style.clone());
        if let (Some(given), Some(block)) = (given, parents[index]) { shared.set_apart(block, given.line); }
        let has_element_parent = parents[index].is_some_and(|parent| {
            let node = &doc.nodes[parent];
            matches!(&node.kind, NodeKind::Element { tag, .. }
                if !(node.namespace == crate::html::Namespace::None
                    && (parent == 0 || matches!(tag.as_str(), "#document" | "#fragment"))))
        });
        let mut inherited_variables = parents[index].and_then(|parent|variables.get(parent)).cloned().unwrap_or_default();
        inherited_variables.place = sibling_places.as_ref().map(|places| places.of(index));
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
        let mut letter_rules: [Vec<(usize, (u16, u16, u16))>; 3] = Default::default();
        let mut line_rules = Vec::new();
        let mut box_rules: [Vec<(usize, (u16, u16, u16))>; 5] = Default::default();
        let around_lists = parents[index].map_or_else(Default::default, |parent| lists[parent]);
        lists[index] = if node.namespace == crate::html::Namespace::Html { around_lists.inside(tag) } else { around_lists };
        let candidates = if let Some(indexed) = prepared.rule_candidates().filter(|_| !generated_content::quotation(doc, index)) {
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
            let mut box_specificity = [None; 5];
            for ((own, target), _) in box_specificity.iter_mut().zip(generated_content::TARGETS).zip(has_boxes).filter(|(_, has)| *has) {
                *own = rule.selectors.iter().filter(|selector| selector.target == target)
                    .filter(|selector| matches_selector_target(selector, index, &match_context, &mut rule_budget, target))
                    .map(|selector| selector.specificity).max();
            }
            // The letter with its punctuation, and the punctuation on each side.
            let mut letter_specificity = [None; 3];
            if has_letters {
                for (own, target) in letter_specificity.iter_mut().zip([SelectorTarget::FirstLetter, SelectorTarget::Prefix, SelectorTarget::Suffix]) {
                    *own = rule.selectors.iter().filter(|selector| selector.target == target)
                        .filter(|selector| matches_selector_target(selector, index, &match_context, &mut rule_budget, target))
                        .map(|selector| selector.specificity).max();
                }
            }
            let line_specificity = if !has_lines { None } else { rule.selectors.iter()
                .filter(|selector| selector.target==SelectorTarget::FirstLine)
                .filter(|selector| matches_selector_target(selector,index,&match_context,&mut rule_budget,SelectorTarget::FirstLine))
                .map(|selector| selector.specificity).max() };
            let spent = before - rule_budget;
            budget -= spent;
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(spent)?;
                if rule_budget == 0 && meter.remaining_work() == 0 { return Err("CSS selector job work limit reached.".into()); }
            }
            if budget == 0 { complete = false; }
            for (rules, specificity) in letter_rules.iter_mut().zip(letter_specificity) { if let Some(specificity) = specificity { rules.push((order, specificity)); } }
            if let Some(specificity) = line_specificity { line_rules.push((order, specificity)); }
            for (rules, specificity) in box_rules.iter_mut().zip(box_specificity) { if let Some(specificity) = specificity { rules.push((order, specificity)); } }
            if let Some(specificity) = specificity { matched.push((order, specificity)); }
        }
        if on_lines.is_none() && (generated_content::quotation(doc, index) || !box_rules[0].is_empty() || box_rules[1..3].iter().flatten().any(|&(rule, _)| gives_content[rule])) {
            asked_boxes.push((index, box_rules));
        }
        if !line_rules.is_empty() { first_lines.push(pseudo_elements::Asked { block: index, rules: line_rules }); }
        if letter_rules.iter().any(|rules| !rules.is_empty()) { first_letters.push((index, letter_rules)); }
        // An earlier element with the same inputs already has the result.
        let no_margins = if quirks { margin_edges.without_margins(doc, parents[index], index, tag) } else { [false; 2] };
        // The place among the siblings is no input of a shared result, except
        // for values that count.
        let inputs = if complete && no_margins == [false; 2] { shared.inputs(doc, &parents, index, paint_needed.get(index) == Some(&true), sibling_places.as_ref().and_then(|places| places.used(index, &matched))) } else { None };
        if let Some(origin) = inputs.as_ref().and_then(|inputs| shared.find(inputs, &matched)) {
            shared.origins[index] = origin;
            computed[index] = computed[origin].clone();
            owns[index] = owns[origin];
            // The boxes of the element have its own place.
            variables[index] = variables[origin].clone();
            variables[index].place = inherited_variables.place;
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
            if let Some(translate) = individual_translates.get(&origin).cloned() {
                let copies = 3 * std::mem::size_of::<(usize, Option<Transform>)>();
                if let Some(meter) = transform_meter.as_deref_mut() { meter.copies(copies)?; }
                else if let Some(meter) = meter.as_deref_mut() { meter.copies(copies)?; }
                individual_translates.try_reserve(1).map_err(|_| "Individual translate snapshot reservation failed.")?;
                individual_translates.insert(index, translate);
            }
            continue;
        }
        // The size of a font refers to the font of the parent.
        let parent_own = given.map(|given| fonts.own(&given.style)).or_else(|| owns[parents[index]?]).unwrap_or(initial_own);
        let parent_units = glyph_units::Units::new(environment, &fonts).of(parent_own).below(root_own);
        let mut style = Style::inherited(&parent);
        if !has_element_parent { style.image_rendering = ImageRendering::Auto; }
        style.root_font_size = root_font_size;
        let hidden_until_found = tag != "embed" && doc.is_hidden_until_found(index);
        user_agent(&mut style, tag, doc.attr(index, "href").is_some());
        text_decoration::defaults(&mut style, tag, doc.attr(index, "href").is_some(), doc.attr(index, "title").is_some());
        if let Some(language) = doc.attr(index, "lang") {
            initial_letter::defaults(&mut style, language);
            text_decoration::language(&mut style, language);
            text_emphasis::language(&mut style, language);
        }
        if matches!(tag.as_str(), "ruby" | "rt" | "rp" | "rb" | "rtc" | "rbc") {
            let inside = parents[index].is_some_and(|parent| matches!(&doc.nodes[parent].kind, NodeKind::Element { tag, .. } if tag == "rtc"));
            ruby::defaults(&mut style, tag, inside);
            text_emphasis::defaults(&mut style, tag);
        }
        for (side, none) in [0, 2].into_iter().zip(no_margins) { if none { style.margin[side] = Length::Px(0.0); } }
        if let Some(math_tag) = math_tag {
            let owner = parents[index].and_then(|parent| Some((parent, crate::mathml::element(doc, parent)?)));
            let first = || mathml::Place {
                shown: owner.filter(|owner| owner.1 == "maction").map_or(0, |(parent, _)| crate::mathml::action::selected(doc, parent)),
                ..Default::default()
            };
            let place = previous_elements[index].map_or_else(first, |previous| {
                let place = math_places.get(&previous).copied().unwrap_or_default();
                mathml::Place { index: place.index + 1, shown: place.shown, prescript: place.prescript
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
            (style.align, style.align_end) = (Align::Center, None);
        }
        if node.namespace == crate::html::Namespace::Html && matches!(tag.as_str(), "details" | "summary") {
            style.display = Display::Block;
            if tag == "summary" { list_style::summary(&mut style, doc, index); }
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
        vertical_align::elements(&mut style, &parent, doc, index, tag);
        if node.namespace == crate::html::Namespace::Html { counters::defaults(&mut style, tag); list_style::defaults(&mut style, tag, around_lists, quirks); }
        // `revert` goes back to the look that the element has up to here.
        let resets = matched.iter().any(|&(order, _)| rules[order].resets)
            || doc.attr(index, "style").is_some_and(|text| text.contains('\\') || defaulting::mentions(text)
                || text.as_bytes().windows(3).any(|part| part.eq_ignore_ascii_case(b"all")));
        let mut own_look = resets.then(|| style.clone());
        if math_tag.is_some() { mathml::attributes(&mut style, &parent, doc, index); }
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
                Some("justify") => {
                    style.align = Align::Justify;
                    style.legacy_align = Some(Align::Left);
                    style.align_end = None;
                }
                _ => {}
            }
        }
        if matches!(tag.as_str(), "table" | "td" | "th") {
            if let Some(width) = doc.attr(index, "width").and_then(html_dimension) {
                // Zero counts as no width here.
                match width {
                    Length::Px(size) if size > 0.0 => style.width = Length::Px(size.min(10_000.0)),
                    Length::Percent(size) if size > 0.0 => style.width = width,
                    _ => {}
                }
            }
        }
        // https://html.spec.whatwg.org/multipage/rendering.html#the-textarea-element-2
        if tag == "textarea" && doc.attr(index, "wrap").is_some_and(|wrap| wrap.eq_ignore_ascii_case("off")) {
            style.white_space = WhiteSpace::Pre;
        }
        float::hints(&mut style, doc, index, tag);
        vertical_align::hints(&mut style, doc, index, tag);
        if node.namespace == crate::html::Namespace::Html { counters::hints(&mut style, doc, index, tag); list_style::hints(&mut style, doc, index, tag); }
        if tag == "table" {
            if let Some(spacing) = doc.attr(index, "cellspacing").and_then(html_pixels) {
                style.border_spacing = [Length::Px(spacing), Length::Px(spacing)];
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
                        style.padding = std::array::from_fn(|_| Length::Px(padding));
                    }
                    break;
                }
                ancestor = parents[node];
            }
        }
        let mut applicable = Vec::new();
        let mut has_transform = false;
        let (mut has_direction, mut has_writing) = (false, false);
        for &(order, specificity) in &matched {
            let rule = &rules[order];
            {
                if let Some(meter) = meter.as_deref_mut() {
                    meter.work(rule.declarations.len())?;
                    meter.copies(rule.declarations.len().saturating_mul(128))?;
                }
                for (declaration_order, declaration) in rule.declarations.iter().enumerate() {
                    has_transform |= matches!(declaration.name.as_str(), "transform" | "translate");
                    has_direction |= declaration.name == "direction";
                    has_writing |= writing_mode::property(&declaration.name);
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
        }
        if let Some(meter) = meter.as_deref_mut() { meter.source(doc.attr(index, "style").map_or(0, str::len))?; }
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
                    pending_view = pending_scroll::source(text, records, false, |work, copies| {
                        if let Some(meter) = transform_meter.as_deref_mut() { meter.work(work)?; meter.copies(copies)?; } else if let Some(meter) = meter.as_deref_mut() { meter.work(work)?; meter.copies(copies)?; } Ok(())
                    })?;
                    pending_view.as_str()
                } else { text };
                if let Some(meter) = transform_meter.as_deref_mut() {
                    parse_declarations_inner(text,MAX_DECLARATIONS,true,Some(meter))?
                } else {
                    parse_declarations_inner(text,MAX_DECLARATIONS,true,meter.as_deref_mut())?
                }
            } else { Vec::new() }
        } else { Vec::new() };
        for (order, declaration) in inline.iter().enumerate() {
            has_direction |= declaration.name == "direction";
            has_writing |= writing_mode::property(&declaration.name);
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
        let cascade = |budget: &mut custom_properties::Budget| if resets {
            defaulting::variables(rules, &applicable, &inherited_variables, budget)
        } else {
            custom_properties::Variables::cascade(&inherited_variables, applicable.iter().map(|(_, declaration)| *declaration), budget)
        };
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
        style.language = text_direction::language(doc, index, parent.language);
        // Map logical spacing against the winning direction, even if it is
        // declared after a physical or logical edge in the same rule.
        if node.namespace == crate::html::Namespace::Html {
            if let Some(rtl) = text_direction::attribute(doc, index, tag) { style.spacing_rtl = rtl; }
        }
        let directions = if resets { defaulting::left(rules, &applicable, "direction", &[]) }
            else if has_direction { applicable.iter().filter(|(_, d)| d.name == "direction").copied().collect() } else { Vec::new() };
        if has_direction {
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(applicable.len())?;
            } else if let Some(meter) = transform_meter.as_deref_mut() {
                meter.work(applicable.len())?;
            }
            for (_, declaration) in directions.iter().rev() {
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
        if has_writing || resets && parent.writing != Writing::default() {
            let resolve = |budget: &mut custom_properties::Budget| Writing::cascade(parent.writing, rules, &applicable, resets, &variables[index], budget);
            style.writing = if let Some(meter) = meter.as_deref_mut() {
                meter.work(applicable.len().saturating_mul(2))?;
                meter.variables(&mut variable_budget, resolve)?
            } else if let Some(meter) = transform_meter.as_deref_mut() {
                meter.work(applicable.len().saturating_mul(2))?;
                meter.variables(&mut variable_budget, resolve)?
            } else { resolve(&mut variable_budget) };
            if let Some(own_look) = &mut own_look { own_look.writing = style.writing; }
        }
        if style.writing.mode.vertical() {
            // The attributes of pictures name physical sides.
            if node.namespace == crate::html::Namespace::Html && !matches!(tag.as_str(), "img" | "input" | "video" | "canvas") {
                for style in std::iter::once(&mut style).chain(&mut own_look) { style.turn_own_room(); }
            }
        } else if style.spacing_rtl && node.namespace == crate::html::Namespace::Html && matches!(tag.as_str(), "ul" | "ol" | "dd") {
            // The room of the browser's own style sheet is at the start side.
            for style in std::iter::once(&mut style).chain(&mut own_look) {
                style.padding.swap(1, 3);
                style.margin.swap(1, 3);
            }
        }
        // From here on nothing is left of `all` and of keywords that take
        // declarations back.
        let settled = if resets {
            let count = applicable.len();
            let settle = |budget: &mut custom_properties::Budget| defaulting::settle(rules, &applicable, style.axes(), &variables[index], budget);
            has_transform |= !transform_known.is_empty();
            let settled = if let Some(meter) = meter.as_deref_mut() { meter.variables(&mut variable_budget, settle)? }
                else if let Some(meter) = transform_meter.as_deref_mut() { meter.variables(&mut variable_budget, settle)? }
                else { settle(&mut variable_budget) };
            let entries = settled.runs.iter().map(|run| run.list.len()).sum::<usize>().saturating_add(settled.list.len());
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(count.saturating_mul(settled.list.len().max(64)))?;
                meter.copies(entries.saturating_mul(128))?;
            }
            settled
        } else { defaulting::Settled { list: applicable, runs: Vec::new() } };
        let applicable = &settled.list;
        // The width and the settings are also reset by the font shorthand.
        let mut choices = applicable.iter().filter(|(_, declaration)| font_choice::property(&declaration.name) || declaration.name == "font").peekable();
        if choices.peek().is_some() && (parent.font_choice.width != 1000 || parent.font_settings.is_some() || choices.any(|(_, declaration)| font_choice::property(&declaration.name) || declaration.value.contains(['d', 'D', '(']) || small_capitals(&declaration.value))) {
            let mut resolve = |budget: &mut custom_properties::Budget| settled.each(&mut style, |style, list| font_choice::cascade(style, &parent,
                list.iter().map(|(_, declaration)| *declaration), &variables[index], budget));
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
        let mut has_radius = false;
        interaction_style::presentation(&mut style,&parent,doc,index);
        let parent_font_known=parents[index].and_then(|parent|font_sizes.get(&parent)).is_none_or(Option::is_some);
        let mut status = Status { overflow: overflow_known[index], font: parent_font_known, ..Status::INITIAL };
        if node.namespace==crate::html::Namespace::Svg {
            for name in ["font-family","font-style","font-weight"] {
                let Some(text)=doc.attr(index,name) else {continue};
                let mut hint=|budget:&mut custom_properties::Budget|svg_geometry::face_hint(&mut style,&parent,name,text,&variables[index],budget);
                if let Some(meter)=meter.as_deref_mut(){meter.variables(&mut variable_budget,hint)?;}
                else if let Some(meter)=transform_meter.as_deref_mut(){meter.variables(&mut variable_budget,hint)?;}
                else {hint(&mut variable_budget);}
            }
            if let Some(text)=doc.attr(index,"font-size") {
                let hint=|budget:&mut custom_properties::Budget|svg_geometry::font_hint(&mut style,&parent,text,&variables[index],budget,&mut status.font,parent_font_known,root_font_known);
                if let Some(meter)=meter.as_deref_mut(){meter.variables(&mut variable_budget,hint)?;}
                else if let Some(meter)=transform_meter.as_deref_mut(){meter.variables(&mut variable_budget,hint)?;}
                else {let mut hint=hint;hint(&mut variable_budget);}
            }
        }
        let parent_touch_action = parents[index].and_then(|parent| touch_actions.get(&parent)).copied().unwrap_or(Some(TouchAction::AUTO));
        let mut turns = defaulting::Turns::new(&settled, &style, status);
        for step in settled.steps() {
            let Some((priority, declaration)) = step else {
                if let Some(turns) = &mut turns { turns.turn(&settled, &mut style, &mut status); }
                continue;
            };
            if matches!(declaration.name.as_str(), "transform" | "translate") {
                continue;
            }
            if matches!(declaration.name.as_str(), "position" | "direction") || writing_mode::property(&declaration.name) { continue; }
            if let Some(own_look) = &own_look {
                if defaulting::revert(priority, declaration, (&mut style, &mut status), (own_look, parent_font_known)) { continue; }
            }
            if let Some(meter) = meter.as_deref_mut() { meter.source(declaration.name.len().saturating_add(declaration.value.len()))?; }
            let typed = if priority.1 { None } else { rules[priority.3].typed.get(priority.4) };
            if let Some(typed) = typed {
                if typed.apply(&mut style, &parent, declaration.stylesheet) {
                    if custom_properties::flex_alignment_property(&declaration.name) && meter.is_none() {
                        if let Some(meter) = transform_meter.as_deref_mut() {
                            meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                        }
                    }
                    continue;
                }
            }
            if radius::property(&declaration.name) { has_radius = true; continue; }
            if logical_names::known(&declaration.name) {
                let mut resolve = |budget: &mut custom_properties::Budget| {
                    logical_names::apply(&mut style, &parent, declaration, &variables[index], budget, has_element_parent)
                };
                if let Some(meter) = meter.as_deref_mut() { meter.variables(&mut variable_budget, resolve)?; }
                else { resolve(&mut variable_budget); }
                continue;
            }
            if declaration.name == "place-items" {
                let mut resolve = |budget: &mut custom_properties::Budget| {
                    place_items::apply(&mut style, &parent, declaration, &variables[index], budget, has_element_parent)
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
                    place_self::apply(&mut style, &parent, declaration, &variables[index], budget, has_element_parent)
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
                    (style.font_size, status.font) = size.computed(&parent, style.root_font_size, budget, parent_font_known, root_font_known, parent_units);
                } else { custom_properties::apply_font_size_with_environment(&mut style,&parent,declaration,&variables[index],budget,&mut status.font,parent_font_known,root_font_known,parent_units) };
                if let Some(meter)=meter.as_deref_mut() {meter.variables(&mut variable_budget,apply)?;}
                else if let Some(meter)=transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget,apply)?;
                } else {let mut apply=apply;apply(&mut variable_budget);}
                continue;
            }
            if declaration.name == "touch-action" {
                let apply = |budget: &mut custom_properties::Budget| touch_action::apply(&mut status.touch, parent_touch_action, declaration, &variables[index], budget);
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
                        (style.opacity, status.opacity) = (*value, true);
                        return;
                    }
                    opacity::apply(&mut style,declaration,(parent.opacity,parent_opacity_known),&mut status.opacity,&variables[index],budget)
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
                    order::apply(&mut style, &parent, declaration, &variables[index], budget)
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
                    grid_tracks::apply(&mut style, &parent, declaration, &variables[index], budget)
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
                        overflow_wrap::apply(&mut style,&parent,declaration,&variables[index],budget,has_element_parent)
                    } else if breaking_property {
                        word_break::apply(&mut style,&parent,declaration,&variables[index],budget,has_element_parent)
                    } else if indent_property {
                        text_indent::apply_known(&mut style,&parent,declaration,&variables[index],budget,has_element_parent)
                    } else if declaration.name == "letter-spacing" {
                        letter_spacing::apply(&mut style,&parent,declaration,&variables[index],budget,has_element_parent)
                    } else if spacing_property {
                        word_spacing::apply(&mut style,&parent,declaration,&variables[index],budget,has_element_parent)
                    } else if let Some(typed_values::Typed::LineHeight(value)) = typed {
                        (style.line_height, style.line_height_known) = (value.clone(), true);
                        Ok(true)
                    } else if leading_property {
                        line_height::apply_known(&mut style, &parent, declaration, &variables[index], budget)
                    } else if font_property {
                        font_values::apply_with_environment(&mut style, &parent, declaration, &variables[index], budget,
                            has_element_parent, &mut status.font, parent_font_known, root_font_known,
                            &mut font_cache, (!priority.1).then_some((priority.3, priority.4)),parent_units)
                    } else {
                        text_values::apply(&mut style, &parent, declaration, &variables[index], budget, has_element_parent)
                    }
                };
                let refusal = if font_property { "CSS font computation allowance reached." }
                    else { "CSS text computation allowance reached." };
                if let Some(meter) = meter.as_deref_mut() {
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| refusal)?;
                } else if let Some(meter) = transform_meter.as_deref_mut() {
                    meter.source(declaration.name.len().saturating_add(declaration.value.len()))?;
                    meter.variables(&mut variable_budget, resolve)?
                        .map_err(|()| refusal)?;
                } else if resolve(&mut variable_budget).is_err() {
                    // Bounded rendering may retain a fallback, but a
                    // refused value cannot publish complete computed values.
                    complete = false;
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
            let saved_scroll = retained_scroll.map(|_| (style.scroll_margin.clone(), style.scroll_padding.clone()));
            let mut apply_box = |budget: &mut custom_properties::Budget| {
                if z_index::apply(&mut style,&parent,declaration,&variables[index],budget){true}
                else if interaction_style::apply(&mut style,&parent,declaration,hidden_until_found,&variables[index],budget){true}
                else if grid_alignment::apply(&mut style,&parent,declaration,&variables[index],budget) {
                    true
                } else if background_origin::apply(&mut style,&parent,declaration,&variables[index],budget) {
                    true
                } else if background_clip::apply(&mut style,&parent,declaration,&variables[index],budget) {
                    true
                } else if custom_properties::apply_overflow(&mut style,&parent,declaration,&variables[index],budget,&mut status.overflow,parent_overflow_known) {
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
            if let Some((record, saved_scroll)) = retained_scroll.zip(saved_scroll) {
                let (family, _, side) = pending_scroll::side(record.name).ok_or("Unknown native pending scroll side.")?;
                for i in 0..4 { if i != side { if family == "scroll-margin" { style.scroll_margin[i] = saved_scroll.0[i].clone(); } else { style.scroll_padding[i] = saved_scroll.1[i].clone(); } } }
            }
        }
        // currentColor computes to itself, including across explicit inherit;
        // its used value is this element's final foreground, independent of
        // declaration order. Existing foreground and border policy is unchanged.
        if style.background_current_color {style.background=Some(style.color);}
        overflow_known[index] = status.overflow;
        style.overflow.computed_availability(&mut overflow_known[index]);
        style.overflow = style.overflow.computed();
        if tag == "html" {
            root_font_size = style.font_size;
            root_font_known = status.font;
            style.root_font_size = root_font_size;
        }
        // In the height of a line itself, a line is that of the parent.
        let units = if matches!(style.line_height, LineHeight::Length(Length::Math(_))) { parent_units.of(fonts.own(&style)).with_line_of(parent_own) } else { parent_units };
        if let LineHeight::Length(length) = &style.line_height {
            // Freeze availability with the declaring element's font, just as
            // computation freezes the length before it can be inherited.
            if let Some(meter)=meter.as_deref_mut(){meter.work(1)?;}
            style.line_height_known &= computed_style::spacing_source_known(length,status.font,root_font_known,style.font_size,style.root_font_size,units)
                && match *length {
                    Length::Percent(value)=>value==0.0||status.font,
                    Length::Calc(value)=>value.coefficients[1]==0.0||status.font,
                    Length::Math(ref value)=>!value.has_percentage()||status.font,
                    _=>true,
                };
        }
        style.line_height = line_height::computed(style.line_height,style.font_size,style.root_font_size,units);
        let own = fonts.own(&style);
        owns[index] = Some(own);
        if tag == "html" { root_own = own; }
        let units = parent_units.of(own).below(root_own);
        if transform_meter.is_none() || meter.is_some() {
            if let Some(meter)=meter.as_deref_mut(){meter.work(3)?;}
            style.text_indent_known &= computed_style::spacing_source_known(&style.text_indent.length,status.font,root_font_known,style.font_size,style.root_font_size,units);
            style.word_spacing_known &= computed_style::spacing_source_known(&style.word_spacing,status.font,root_font_known,style.font_size,style.root_font_size,units);
            style.letter_spacing_known &= computed_style::spacing_source_known(&style.letter_spacing,status.font,root_font_known,style.font_size,style.root_font_size,units);
        }
        if let TabSize::Length(length) = style.tab_size.clone() {
            style.tab_size_known &= match length {
                Length::Em(value)=>value==0.0||status.font,
                Length::Rem(value)=>value==0.0||root_font_known,
                Length::Calc(value)=>(value.coefficients[2]==0.0||status.font)&&(value.coefficients[3]==0.0||root_font_known),
                Length::Math(ref value)=>value.fonts().iter().zip([status.font,root_font_known]).all(|(used,known)|!used||known),
                _=>true,
            };
            let length = sizing_math::resolve_viewport(length, units);
            let computed = match length.resolve(0.0, style.font_size, style.root_font_size) {
                Some(value) => Length::Px(value.max(0.0)),
                // An unavailable viewport stays unresolved. Freeze font
                // units at this element before its value is inherited.
                None => custom_properties::inherited_layout_length(length, &style),
            };
            style.tab_size_known &= matches!(computed,Length::Px(_));
            style.tab_size = TabSize::Length(computed);
        }
        let parts = defaulting::drawn_parts(&settled, &style);
        if paint_needed.get(index)==Some(&true) {
            let paint=|budget:&mut custom_properties::Budget|svg_paint::compute(doc,index,&parent,applicable.iter().map(defaulting::drawn).chain(&parts),&variables[index],budget);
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
            let resolve=|budget:&mut custom_properties::Budget|svg_geometry::compute(doc,index,tag,outer,parent_geometry,parent_geometry.is_some(),style.font_size,style.root_font_size,units,status.font&&root_font_known,applicable.iter().map(defaulting::drawn).chain(&parts),&variables[index],budget);
            let geometry=if let Some(meter)=meter.as_deref_mut() {meter.variables(&mut variable_budget,resolve)?} else if let Some(meter)=transform_meter.as_deref_mut() {meter.variables(&mut variable_budget,resolve)?} else {resolve(&mut variable_budget)};
            svg_geometry.try_reserve(1).map_err(|_|"SVG computed geometry snapshot reservation failed.")?;
            svg_geometry.insert(index,geometry.map(|mut geometry|{geometry.set_paint(style.svg_paint.clone(),style.svg_paint_known,0xff000000|style.color);geometry.add_letters(units.letters(geometry.letters_in_paint()));if outer {svg_geometry::page_text(&mut geometry,&parent);}geometry}));
        }
        let window=|value:&mut Length|if value.waits(){*value=sizing_math::resolve_viewport(std::mem::replace(value,Length::Auto),units);};
        for value in [&mut style.width,&mut style.height,&mut style.min_width,&mut style.min_height,&mut style.flex_basis] {window(value);}
        style.max_width.iter_mut().chain(&mut style.max_height).chain(&mut style.margin).chain(&mut style.padding).chain(&mut style.gap).chain(&mut style.inset)
            .chain(&mut style.scroll_margin).chain(&mut style.scroll_padding).chain(&mut style.border_width).chain(&mut style.border_spacing)
            .chain([&mut style.text_indent.length,&mut style.letter_spacing,&mut style.word_spacing]).for_each(window);
        let mut compute_tracks = |budget: &mut custom_properties::Budget| grid_tracks::computed(&mut style, units, budget);
        if let Some(meter) = meter.as_deref_mut() {
            meter.variables(&mut variable_budget, compute_tracks)?
                .map_err(|()| "Computed grid track storage allowance reached.")?;
        } else if let Some(meter) = transform_meter.as_deref_mut() {
            meter.variables(&mut variable_budget, compute_tracks)?
                .map_err(|()| "Computed grid track storage allowance reached.")?;
        } else if compute_tracks(&mut variable_budget).is_err() { complete = false; }

        image_placement::computed(&mut style, units);
        vertical_align::computed(&mut style, units);
        initial_letter::computed(&mut style, units);
        text_decoration::computed(&mut style, units);
        text_emphasis::computed(&mut style);
        text_shadow::computed(&mut style, units);
        text_overflow::computed(&mut style, units);
        generated_content::computed(&mut style, &parent, parents[index].and_then(|parent| parents[parent]).and_then(|around| computed[around].language).or(parent.language));
        // Height inherits its computed length, not a parent's em/rem token.
        // Percentages and auto retain their containing-block/used-value role.
        if matches!(style.height, Length::Em(_) | Length::Rem(_)) {
            style.height = Length::Px(style.height.resolve(0.0,style.font_size,style.root_font_size).unwrap());
        }
        if has_radius {
            if let Some(meter) = meter.as_deref_mut() { meter.work(applicable.len())?; }
            let resolve_radius = |budget: &mut custom_properties::Budget| {
                settled.corners(|list| radius::cascade((parent.border_radius.clone(), parent.axes()), style.axes(), style.font_size, style.root_font_size, units,
                    list.iter().rev().map(|(priority, declaration)| (*declaration, priority.1)),
                    &variables[index], budget))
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
            translate::cascade_property(parent.transform.clone(), parent_transform_known, style.font_size,
                style.root_font_size, candidates, &variables[index], budget, false, units)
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
                translate::cascade_property(parent.translate.clone(), parent_known, style.font_size, style.root_font_size,
                    applicable.iter().rev().filter(|(_, d)| d.name == "translate").map(|(p, d)| (*d, p.1)),
                    &variables[index], budget, true, units)
            };
            let (value, known) = if let Some(meter) = transform_meter.as_deref_mut() {
                meter.variables(&mut variable_budget, resolve)?
            } else if let Some(meter) = meter.as_deref_mut() {
                meter.variables(&mut variable_budget, resolve)?
            } else { resolve(&mut variable_budget) };
            style.translate = value.clone();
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
        display::settle(&mut style, doc, index, &parent, Some(index) == root);
        if crate::html_canvas::element(doc, index) {
            let first = canvas_foregrounds.is_empty();
            if let Some(meter) = meter.as_deref_mut() { meter.canvas_foreground(first)?; }
            else if let Some(meter) = transform_meter.as_deref_mut() { meter.canvas_foreground(first)?; }
            canvas_foregrounds.try_reserve(1).map_err(|_| "Canvas foreground snapshot reservation failed.")?;
            canvas_foregrounds.insert(index, style.color);
        }
        if !status.font || style.font_size != INITIAL_FONT_SIZE {
            if let Some(meter)=meter.as_deref_mut() {meter.font_size(font_sizes.is_empty())?;}
            else if let Some(meter)=transform_meter.as_deref_mut() {meter.font_size(font_sizes.is_empty())?;}
            font_sizes.try_reserve(1).map_err(|_|"Font-size snapshot reservation failed.")?;
            font_sizes.insert(index,status.font.then_some(style.font_size));
        }
        if status.touch != Some(TouchAction::AUTO) {
            if let Some(meter)=meter.as_deref_mut() {meter.touch_action(touch_actions.is_empty())?;}
            else if let Some(meter)=transform_meter.as_deref_mut() {meter.touch_action(touch_actions.is_empty())?;}
            touch_actions.try_reserve(1).map_err(|_|"Touch-action snapshot reservation failed.")?;
            touch_actions.insert(index,status.touch);
        }
        if !status.opacity || style.opacity != 1.0 {
            let first = opacities.is_empty();
            if let Some(meter) = meter.as_deref_mut() { meter.opacity(first)?; }
            else if let Some(meter) = transform_meter.as_deref_mut() { meter.opacity(first)?; }
            opacities.try_reserve(1).map_err(|_| "Opacity snapshot reservation failed.")?;
            opacities.insert(index, status.opacity.then_some(style.opacity));
        }
        if let Some(end) = style.align_end { style.align = if end == style.spacing_rtl { Align::Left } else { Align::Right }; }
        computed[index] = std::sync::Arc::new(style);
        if let Some(inputs) = inputs.filter(|_| complete) { shared.offer(inputs, &matched, index); }
    }
    if on_lines.is_some() {
        return Ok(CascadeOutput { has_hover: false, styles: computed, computed_properties: ComputedProperties::new(Vec::new(), Vec::new(), complete, Vec::new(), Vec::new(), Vec::new(), false, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new(), Vec::new(), Vec::new(), HashMap::new()).with_sizes_of_fonts(fonts.asked()), stylesheet_cache: None });
    }
    let (mut generated, mut ordinals, mut counter_styles) = (Vec::new(), HashMap::new(), std::sync::Arc::default());
    if !asked_boxes.is_empty() || generated_content::marked(&computed) {
        let sources = pseudo_elements::Sources { doc, parents: &parents, rules, styles: &computed, variables: &variables, fonts: &fonts, window: environment, root: root_own };
        counter_styles = stylesheet_cache::counter_styles(doc, external, parsed.as_ref().and_then(|parsed| parsed.cache.as_ref()));
        (generated, ordinals) = sources.generated(&asked_boxes, &counter_styles, &mut variable_budget, |work| {
            if let Some(meter) = meter.as_deref_mut() { meter.work(work) } else if let Some(meter) = transform_meter.as_deref_mut() { meter.work(work) } else { Ok(()) }
        })?;
    }
    let replaced = generated_content::replaced(doc, &computed);
    // First letters and first lines are looked for in generated text too.
    let extended = if generated.is_empty() && replaced.is_empty() || first_letters.is_empty() && first_lines.is_empty() { None } else {
        if let Some(meter) = meter.as_deref_mut() {
            meter.work(doc.nodes.len())?;
            meter.copies(doc.nodes.iter().fold(0usize, |sum, node| sum.saturating_add(crate::scripting::layout_node_bytes(node))))?;
        }
        Some(generated_content::Extended::new(doc, &generated, &replaced, &parents, &computed, &variables)?)
    };
    let (mut lines, mut over, mut sized) = (first_line::FirstLines::default(), None, false);
    if !first_lines.is_empty() {
        let sources = pseudo_elements::Sources { doc, parents: &parents, rules, styles: &computed, variables: &variables, fonts: &fonts, window: environment, root: root_own }.over(extended.as_ref());
        let found = sources.lines(&first_lines, &mut variable_budget, |work| {
            if let Some(meter) = meter.as_deref_mut() { meter.work(work) } else if let Some(meter) = transform_meter.as_deref_mut() { meter.work(work) } else { Ok(()) }
        })?;
        if !found.lines.is_empty() {
            // What stands on the lines inherits from them.
            let pass = first_line::Pass { sheets: prepared, wanted: &found.wanted, given: &found.given };
            let on_lines = cascade_pass(doc, external, checked, surroundings, meter.as_deref_mut(), transform_meter.as_deref_mut(), None, false, Some(&pass))?;
            (complete, sized) = (complete && on_lines.computed_properties.is_complete(), on_lines.computed_properties.sized_by_fonts());
            let mut on_lines = on_lines.styles;
            if extended.is_some() { sources.generated_on_lines(&asked_boxes, &generated, &found, &mut on_lines, &mut variable_budget); }
            lines = found.with(&on_lines);
            if !first_letters.is_empty() { over = Some(found.over(&lines, sources.styles)); }
        }
    }
    let first_letters = if first_letters.is_empty() { Vec::new() } else {
        let mut sources = pseudo_elements::Sources { doc, parents: &parents, rules, styles: &computed, variables: &variables, fonts: &fonts, window: environment, root: root_own }.over(extended.as_ref());
        if let Some(over) = &over { sources.styles = over; }
        sources.letters(&first_letters, &mut variable_budget, |work| {
            if let Some(meter) = meter.as_deref_mut() { meter.work(work) } else if let Some(meter) = transform_meter.as_deref_mut() { meter.work(work) } else { Ok(()) }
        })?
    };
    let overflows = computed.iter().zip(overflow_known).map(|(style, known)| known.iter().all(|known| *known).then_some(style.overflow)).collect();
    let positions = computed.iter().zip(position_known).map(|(style, known)| known.then_some(style.position)).collect();
    let mut has_transform_geometry = false;
    let has_transform_declarations = !transform_known.is_empty();
    let transforms = computed.iter().zip(transform_known).zip(&eligible).map(|((style, known), eligible)| {
        has_transform_geometry |= *eligible && (!known || !style.transform.is_none() || !style.translate.is_none());
        known.then_some(style.transform.clone())
    }).collect();
    has_transform_geometry |= individual_translates.values().any(|value| value.is_none());
    has_transform_geometry |= generated.iter().any(|made| !made.style.transform.is_none() || !made.style.translate.is_none());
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
        presentation.extend(presented.iter().map(|&index|(index,&computed[index])).map(|(index,style)|computed_style::ComputedPresentation{content:style.content.clone(),counters:style.counters.clone(),list_style:style.list_style.clone(),list_marks:(style.list_inside,style.marker_by_parent,style.list_image.clone()),quotes:style.quotes.clone(),font_choice:style.font_choice,font_settings:style.font_settings.clone(),italic:style.italic,rtl:style.spacing_rtl,writing:style.writing,scope:style.direction_scope,align:style.align,align_end:style.align_end,align_last:style.align_last,text_justify:style.text_justify,hanging:style.hanging,ruby:style.ruby,decoration:(style.decoration.clone(),style.underlining.clone()),emphasis:style.emphasis.clone(),shadows:style.shadows.clone(),line_ends:style.line_ends.clone(),initial:style.initial.clone(),math:style.math,font_weight:style.font_weight,image_rendering:style.image_rendering,text_indent:computed_style::text_indent_value(style,environment),line_height:computed_style::line_height_value(style,font_sizes.get(&index).is_none_or(Option::is_some)),object_fit:style.object_fit,object_position:style.object_position.clone().map(computed_style::object_position_value),display:computed_style::style_display(style),color:style.color,visible:style.visible,skip_contents:style.skip_contents,pointer_events:style.pointer_events,float:style.float,clear:style.clear,z_index:style.z_index.clone(),order:style.order.clone(),white_space:style.white_space,white_space_trim:style.white_space_trim,baseline:(style.baseline_source,style.alignment_baseline,style.baseline_shift.clone(),style.dominant_baseline),overflow_wrap:style.overflow_wrap,word_break:style.word_break,line_break:style.line_break,hyphens:style.hyphens,tab_size:style.tab_size_known.then_some(style.tab_size.clone()),word_spacing:computed_style::spacing_value(&style.word_spacing,style.word_spacing_known,style,environment),letter_spacing:computed_style::spacing_value(&style.letter_spacing,style.letter_spacing_known,style,environment),justify_items:style.justify_items,justify_self:style.justify_self,scroll_margin:style.scroll_margin.clone().map(|value|value.resolve(0.0,style.font_size,style.root_font_size)),scroll_padding:style.scroll_padding.clone().map(|value|scroll_padding::computed(value,style.font_size,style.root_font_size))}));
    }
    Ok(CascadeOutput { has_hover:prepared.has_hover,styles: computed, computed_properties: ComputedProperties::new(variables, eligible, complete, overflows, positions, transforms, has_transform_geometry, canvas_foregrounds, opacities, touch_actions, font_sizes, presentation, slots, svg_geometry).with_individual_translates(individual_translates).with_sizes_of_fonts(fonts.asked() || sized).with_first_letters(first_letters).with_first_lines(lines).with_generated(generated, replaced, ordinals, counter_styles), stylesheet_cache: parsed.and_then(|parsed| parsed.cache) })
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
        "table" => {
            style.display = Display::Table;
            style.border_spacing = [const { Length::Px(2.0) }; 2];
        }
        "caption" => {style.display=Display::Block;style.display_alias=Some("table-caption");},
        "thead" | "tbody" | "tfoot" => {style.display=Display::TableRowGroup;style.display_alias=match tag{"thead"=>Some("table-header-group"),"tfoot"=>Some("table-footer-group"),_=>None};},
        "tr" => style.display = Display::TableRow,
        "td" | "th" => {
            style.display = Display::TableCell;
            style.padding = [const { Length::Px(1.0) }; 4];
        }
        "body" => style.margin = [const { Length::Px(8.0) }; 4],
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
        if tag == "ol" { style.list_style = ListStyle::Decimal; }
    }
    // https://html.spec.whatwg.org/multipage/rendering.html#sections-and-headings
    if let Some((size, margin)) = match tag {
        "h1" => Some((2.0, 0.67)),
        "h2" => Some((1.5, 0.83)),
        "h3" => Some((1.17, 1.0)),
        "h4" => Some((1.0, 1.33)),
        "h5" => Some((0.83, 1.67)),
        "h6" => Some((0.67, 2.33)),
        _ => None,
    } {
        style.font_size *= size;
        style.bold = true;
        style.font_weight = 700;
        style.margin[0] = Length::Em(margin);
        style.margin[2] = Length::Em(margin);
    }
    if matches!(tag, "strong" | "b" | "th") {
        style.bold = true;
        style.font_weight = 700;
    }
    if matches!(tag, "em" | "i" | "cite" | "address") {
        style.set_slant(crate::fonts::Slant::Italic);
    }
    if matches!(tag, "small" | "sub" | "sup") {
        style.font_size *= 0.8;
    }
    if matches!(tag, "sub" | "sup") {
        style.line_height = LineHeight::Normal;
    }
    if tag == "pre" {
        style.white_space = WhiteSpace::Pre;
        style.hanging = HangingPunctuation::NONE;
    }
    if matches!(tag, "input" | "select" | "button" | "textarea") {
        (style.math.auto, style.math.transform) = (false, TextTransform::NONE);
        (style.letter_spacing, style.word_spacing) = (Length::Px(0.0), Length::Px(0.0));
        (style.letter_spacing_known, style.word_spacing_known) = (true, true);
        style.text_indent = TextIndent::default();
        style.text_indent_known = true;
        style.shadows = None;
        if tag == "button" { (style.align, style.align_end) = (Align::Center, None); } else { (style.align, style.align_end) = (Align::Left, Some(false)); }
        (style.align_last, style.legacy_align) = (LastAlign::Auto, None);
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
    }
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
    let result=media::walk_layered(source,maximum_blocks,environment,Some(layers),|prelude,body,active,layer,names| {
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
            if let Some(selectors)=parse_selector_list_in(prelude, true, names) {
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
                    rules.push(Rule{layer,selectors,declarations,typed:Vec::new(),resets:false});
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
    let source = &*syntax::prepared(source.into());
    let _ = media::walk(source, limits.rules, environment, |prelude, body, active| {
        if active && is_font_face(prelude) { faces.push(font_face(body)); }
        faces.len() < MAX_FACES
    });
    faces
}
fn is_font_face(prelude: &str) -> bool { prelude.starts_with('@') && without_comments(prelude).trim().eq_ignore_ascii_case("@font-face") }

/// The face that the block of a rule describes. A value that a descriptor does
/// not have leaves the one before it, like a declaration of a property.
/// https://www.w3.org/TR/css-fonts-4/#font-face-rule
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
    let mut refused = Vec::new();
    for declaration in parse_declarations(body) {
        if declaration.important {
            continue;
        }
        let value = declaration.value.trim();
        match declaration.name.as_str() {
            "font-family" => if let Some(name) = font_families::name(value) { face.family = name; },
            "font-weight" => if let Some(weights) = font_weights(value) { (face.weight, face.heaviest) = weights; },
            "font-style" | "font-width" | "font-stretch" => {
                let mut extent = face.extent();
                if font_choice::descriptor(&mut extent, &declaration.name, value) { (face.widths, face.slants) = (extent.widths, extent.slants); }
            }
            "font-display" => if let Some(display) = crate::fonts::Display::named(value) {
                (face.display, face.family_display) = (display, Some(Default::default()));
            },
            "ascent-override" | "descent-override" | "line-gap-override" | "size-adjust" => {
                font_choice::measure(&mut face.measures, &declaration.name, value);
            }
            name if font_settings::descriptor(name) => { face.settings.read(name, value); }
            "src" => {
                let sources = font_sources::read(value);
                // Without a usable source the whole value is an invalid one.
                if sources.iter().any(|source| !matches!(source, FontSource::Unusable(_))) { face.sources = sources; } else {
                    refused.extend(sources.into_iter().filter_map(|source| match source { FontSource::Unusable(reason) => Some(reason), _ => None }));
                }
            }
            "unicode-range" => if let Some(ranges) = font_sources::ranges(value) { face.ranges = ranges; },
            _ => {}
        }
    }
    if face.family.is_empty() || face.sources.is_empty() {
        refused.insert(0, "Font-face requires a family and a supported src list".into());
        face.error = Some(refused.join("; "));
    }
    face
}

/// One or two weights. "auto" stands for the usual weight.
/// https://www.w3.org/TR/css-fonts-4/#font-prop-desc
fn font_weights(value: &str) -> Option<(u16, u16)> {
    let lower = value.to_ascii_lowercase();
    let weights: Vec<u16> = border_parts(&lower)?.into_iter().map(|word| match word {
        "inherit" | "unset" | "initial" | "revert" | "revert-layer" | "bolder" | "lighter" => None,
        "auto" if lower == "auto" => Some(400),
        _ => font_weight(word, 400),
    }).collect::<Option<_>>()?;
    match weights[..] {
        [one] => Some((one, one)),
        // They can be in any order.
        [a, b] => Some((a.min(b), a.max(b))),
        _ => None,
    }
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
    let url = css_address(argument)?;
    (!url.is_empty() && (url.len() <= 2048 || crate::image_data::is_data(&url)) && !url.chars().any(char::is_control))
        .then_some(url)
}

fn css_list(value: &str) -> Option<Vec<&str>> {
    let pieces: Vec<&str> = syntax::split(value, |byte| byte == b',')?.into_iter().map(str::trim).collect();
    (!pieces.iter().any(|piece| piece.is_empty())).then_some(pieces)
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
    let (end, behind) = syntax::block(value, open);
    let argument = &value[open + 1..end];
    let nested = !syntax::address(value, open) && syntax::find(argument, 0, |byte| byte == b'(') != argument.len();
    (behind > end && !nested).then_some((name, argument, &value[behind..]))
}

/// The address in the brackets of `url()`.
fn css_address(argument: &str) -> Option<String> {
    let argument = syntax::trim(argument);
    if argument.starts_with(['\'', '"']) { return css_string(argument); }
    if !syntax::whole(&format!("url({argument})")) { return None; }
    css_unescape(argument)
}

pub(crate) fn css_string(value: &str) -> Option<String> {
    if !value.starts_with(['\'', '"']) { return None; }
    syntax::string_at(value, 0).filter(|(_, end)| *end == value.len()).map(|(text, _)| text.into_owned())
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
        _ => if math::starts(value) { sizing_math::any_number(value).map(|weight| weight.clamp(1.0, 1000.0)) }
            else { syntax::whole_number(value).filter(|weight| (1.0..=1000.0).contains(weight)) }
            // Faces are kept with whole weights.
            .map(|weight| weight.round() as u16),
    }
}

/// Size, line height, families, weight, slant and width.
type FontShorthand = (String, Option<String>, Vec<FontFamily>, u16, crate::fonts::Slant, u16);

/// Use the same byte bound and finite shorthand grammar as a CSS declaration.
pub(crate) fn font_check_query(value: &str) -> Option<(Vec<FontFamily>, u16, bool)> {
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
        // Style, variant, weight and width stand before the size, each once.
        if tokens > 4 { return None; }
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
    if lower.as_bytes().iter().any(|&byte| byte == b'(') && math::contained(lower.as_str()) {
        let (work, copies) = sizing_math::cost(value);
        meter.work(work.saturating_mul(2))?;
        meter.copies(copies.saturating_mul(2))?;
    }
    Ok(font_shorthand_component(value.trim(), 400, Some(name)).and_then(|(_, text)| text))
}


/// The represented font longhands share one finite shorthand grammar.
pub(crate) use shorthand_names::DECORATION as DECORATION_COMPONENT_NAMES;
pub(crate) use text_emphasis::PARTS as EMPHASIS_COMPONENT_NAMES;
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
    if lower.as_bytes().iter().any(|&byte| byte == b'(') && math::contained(lower.as_str()) {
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

/// A selector list in a sheet that declares these namespaces.
fn parse_selector_list_in(source: &str, pseudo_targets: bool, names: &selector_names::Namespaces) -> Option<Vec<Selector>> {
    let mut state = selector_groups::ParseState { names: Some(names), ..Default::default() };
    selector_groups::list(source, pseudo_targets, &mut state)
}

fn parse_selector(source: &str) -> Option<Selector> {
    let mut state = selector_groups::ParseState::default();
    parse_selector_at_depth(source, 0, &mut state)
}

/// Each part stays at its highest value and never carries into the next one.
fn add_specificity(sum: &mut (u16, u16, u16), more: (u16, u16, u16)) {
    *sum = (sum.0.saturating_add(more.0), sum.1.saturating_add(more.1), sum.2.saturating_add(more.2));
}

fn parse_selector_at_depth(source: &str, depth: usize, state: &mut selector_groups::ParseState<'_>) -> Option<Selector> {
    let free_subject = std::mem::take(&mut state.free_subject);
    if !state.admit(depth <= MAX_SELECTOR_NESTING) { return None; }
    // White space at the end can belong to an escape.
    let source = source.trim_ascii_start();
    if source.is_empty() { return None; }
    let bytes = source.as_bytes();
    let mut position = 0;
    skip_selector_space(bytes, &mut position);
    if position == bytes.len() { return None; }
    let mut parts = Vec::new();
    let mut relations = Vec::new();
    let mut specificity = (0u16, 0u16, 0u16);
    let mut target=SelectorTarget::Element;
    while position < bytes.len() {
        let compound_start = position;
        let mut part = Compound {
            universal: false,
            namespace: None,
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
            facts: Vec::new(),
            bare_action: false,
        };
        let mut typed = false;
        let mut space = selector_names::Space::Unnamed;
        if let Some((named, local)) = selector_names::qualified(source, &mut position, true, state).ok()? {
            (space, typed) = (named, true);
            part.universal = local.is_none();
            part.tag = local.map(std::borrow::Cow::into_owned);
            add_specificity(&mut specificity, (0, 0, u16::from(part.tag.is_some())));
        }
        part.namespace = selector_names::wanted(space, state);
        loop {
            selector_comments::skip(bytes, &mut position);
            match bytes.get(position) {
                Some(b'.' | b'#') => {
                    let id = bytes[position] == b'#';
                    position += 1;
                    if !id { selector_comments::skip(bytes, &mut position); }
                    // A hash without the form of a name selects nothing.
                    let (name, end) = syntax::name_at(source, position)?;
                    position = end;
                    if id {
                        part.ids.push(name.into_owned());
                        add_specificity(&mut specificity, (1, 0, 0));
                    } else {
                        part.classes.push(name.into_owned());
                        add_specificity(&mut specificity, (0, 1, 0));
                    }
                }
                Some(b'[') => {
                    part.attributes
                        .push(parse_attribute(source, &mut position, state)?);
                    add_specificity(&mut specificity, (0, 1, 0));
                }
                Some(b':') => {
                    position += 1;
                    selector_comments::skip(bytes, &mut position);
                    if bytes.get(position)==Some(&b':') {
                        if state.in_has { return None; }
                        position+=1;
                        selector_comments::skip(bytes, &mut position);
                        let (name,end)=syntax::name_at(source,position)?;
                        position=end;
                        target=if name.eq_ignore_ascii_case("before") {SelectorTarget::Before}
                            else if name.eq_ignore_ascii_case("after") {SelectorTarget::After}
                            else if name.eq_ignore_ascii_case("first-letter") {SelectorTarget::FirstLetter}
                            else if name.eq_ignore_ascii_case("first-line") {SelectorTarget::FirstLine}
                            else if name.eq_ignore_ascii_case("marker") {SelectorTarget::Marker}
                            else {return None;};
                        // This finite slice admits only a terminal pseudo-element.
                        // It never repairs a malformed suffix or later combinator.
                        if let (Some((marker, _)), Some(end)) = (generated_content::marked_box(target), pseudo_elements::marker_at(source, position)) { (target, position) = (marker, end); add_specificity(&mut specificity, (0, 0, 1)); }
                        if target == SelectorTarget::FirstLetter {
                            if let Some((part, end)) = pseudo_elements::part_at(source, position) { (target, position) = (part, end); add_specificity(&mut specificity, (0, 0, 1)); }
                        }
                        skip_selector_space(bytes, &mut position);
                        if position != bytes.len() {return None;}
                        add_specificity(&mut specificity, (0, 0, 1));
                        break;
                    }
                    let (name,end)=syntax::name_at(source,position)?;
                    position=end;
                    let name=name.as_ref();
                    if name.eq_ignore_ascii_case("before") || name.eq_ignore_ascii_case("after") || name.eq_ignore_ascii_case("first-letter") || name.eq_ignore_ascii_case("first-line") {
                        // CSS 2 legacy spelling is still used by major sites.
                        // Like ::before/::after, it is terminal and never a DOM target.
                        if state.in_has { return None; }
                        target=if name.eq_ignore_ascii_case("before") {SelectorTarget::Before} else if name.eq_ignore_ascii_case("after") {SelectorTarget::After} else if name.eq_ignore_ascii_case("first-line") {SelectorTarget::FirstLine} else {SelectorTarget::FirstLetter};
                        if let (Some((marker, _)), Some(end)) = (generated_content::marked_box(target), pseudo_elements::marker_at(source, position)) { (target, position) = (marker, end); add_specificity(&mut specificity, (0, 0, 1)); }
                        if target == SelectorTarget::FirstLetter {
                            if let Some((part, end)) = pseudo_elements::part_at(source, position) { (target, position) = (part, end); add_specificity(&mut specificity, (0, 0, 1)); }
                        }
                        skip_selector_space(bytes,&mut position);
                        if position!=bytes.len() {return None;}
                        add_specificity(&mut specificity, (0, 0, 1));
                        break;
                    } else if name.eq_ignore_ascii_case("not") || name.eq_ignore_ascii_case("is") || name.eq_ignore_ascii_case("where") {
                        let negation = name.eq_ignore_ascii_case("not");
                        let arguments = selector_groups::arguments(source, &mut position, depth, !negation, state)?;
                        if !name.eq_ignore_ascii_case("where") {
                            let maximum = arguments.iter().map(|selector| selector.specificity).max().unwrap_or((0, 0, 0));
                            add_specificity(&mut specificity, maximum);
                        }
                        let groups = if negation { &mut part.negations } else { &mut part.groups };
                        state.reserve(groups, 1)?;
                        groups.push(arguments);
                    } else if name.eq_ignore_ascii_case("has") {
                        if state.in_has { return None; }
                        let arguments = selector_groups::relative_arguments(source, &mut position, depth, state)?;
                        let maximum = arguments.iter().map(|selector| selector.specificity).max()?;
                        add_specificity(&mut specificity, maximum);
                        state.reserve(&mut part.relational, 1)?;
                        part.relational.push(arguments);
                    } else if name.eq_ignore_ascii_case("scope") {
                        part.scope=true;add_specificity(&mut specificity, (0, 1, 0));
                    } else if structural::name(name) {
                        let predicate = structural::parse(name, source, &mut position, depth, state)?;
                        let maximum = predicate.listed().iter().map(|selector| selector.specificity).max().unwrap_or((0, 0, 0));
                        add_specificity(&mut specificity, maximum);
                        add_specificity(&mut specificity, (0, 1, 0));
                        part.structural.push(predicate);
                    } else if name.eq_ignore_ascii_case("root") {
                        part.root=true;add_specificity(&mut specificity, (0, 1, 0));
                    } else if name.eq_ignore_ascii_case("target") {
                        part.target=true;add_specificity(&mut specificity, (0, 1, 0));
                    } else if name.eq_ignore_ascii_case("hover") {
                        part.hover=true;add_specificity(&mut specificity, (0, 1, 0));
                    } else if name.eq_ignore_ascii_case("focus") {
                        part.focus=true;add_specificity(&mut specificity, (0, 1, 0));
                    } else if name.eq_ignore_ascii_case("focus-within") {
                        part.focus_within=true;add_specificity(&mut specificity, (0, 1, 0));
                    } else if name.eq_ignore_ascii_case("checked") {
                        part.checked=true;add_specificity(&mut specificity, (0, 1, 0));
                    } else if name.eq_ignore_ascii_case("disabled") {
                        part.disabled=true;add_specificity(&mut specificity, (0, 1, 0));
                    } else {
                        part.facts.push(facts::parse(name, source, &mut position).ok()??);
                        add_specificity(&mut specificity, (0, 1, 0));
                    }
                }
                _ => break,
            }
        }
        if compound_start == position {
            return None;
        }
        // The subject of an argument asks for the default namespace only with a
        // type or `*` of its own.
        // https://www.w3.org/TR/selectors-4/#matches
        let mut behind = position;
        skip_selector_space(bytes, &mut behind);
        if free_subject && !typed && behind == bytes.len() { part.namespace = None; }
        part.bare_action = depth == 0 && !typed && target == SelectorTarget::Element && facts::bare_action(&part);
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

fn parse_attribute(source: &str, position: &mut usize, state: &mut selector_groups::ParseState<'_>) -> Option<AttributeSelector> {
    let bytes = source.as_bytes();
    *position += 1; // '['
    skip_selector_space(bytes, position);
    let (space, authored) = selector_names::qualified(source, position, false, state).ok()??;
    let authored = authored?;
    let name = authored.to_ascii_lowercase();
    let cased = (name != authored).then(|| authored.into_owned());
    let listed = html_attribute_insensitive(&name);
    let mut fold = None;
    skip_selector_space(bytes, position);
    if bytes.get(*position) == Some(&b']') {
        *position += 1;
        return Some(AttributeSelector {
            space,
            name,
            cased,
            value: None,
            operator:AttributeOperator::Exact,
            fold,
            listed,
            substring_prefix: Vec::new(),
        });
    }
    // Matcher delimiters can have comments between them, but no whitespace.
    // Malformed operators still reject the whole selector.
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
    let (value, end) = if matches!(bytes.get(*position), Some(b'\'' | b'"')) {
        syntax::string_at(source, *position)?
    } else {
        syntax::name_at(source, *position)?
    };
    let value = value.into_owned();
    *position = end;
    skip_selector_space(bytes, position);
    if let Some((flag, end)) = syntax::name_at(source, *position) {
        let i = flag.eq_ignore_ascii_case("i");
        if !i && !flag.eq_ignore_ascii_case("s") { return None; }
        fold = Some(i);
        *position = end;
        skip_selector_space(bytes, position);
    }
    if bytes.get(*position) != Some(&b']') {
        return None;
    }
    *position += 1;
    let substring_prefix = if matches!(operator, AttributeOperator::Substring) && fold.unwrap_or(listed) {
        attribute_substrings::prefix_table(&value).or_else(|| { state.refused = true; None })?
    } else {
        Vec::new()
    };
    Some(AttributeSelector {
        space,
        name,
        cased,
        value: Some(value),
        operator,
        fold,
        listed,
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
    checked: Option<&'a dyn control_states::Controls>,
    // Query jobs share their finite host-work allowance with string matching.
    // Style computation retains its existing node/compound accounting.
    charge_text: bool,
    scope: Option<usize>,
    relative_anchor: Option<usize>,
    // Places among many siblings, counted once for as long as the document stays.
    positions: Option<&'a structural::Positions>,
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
    /// Whether one compound matches an element, for the first one with the
    /// relation to the anchor of `:has()`.
    fn fits(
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
        // The document stands above its root element in the tree, but it is no
        // element, so that `* html` finds nothing.
        if *namespace == crate::html::Namespace::None && tag == "#document" { return false; }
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
        if let Some(address) = &compound.namespace {
            if !context.text_work(address.len(), budget) || !selector_names::within(*namespace, expanded_name, address) { return false; }
        }
        let quirks = selector_names::quirks(context.doc);
        if !compound.ids.is_empty() {
            let Some(id) = context.dom_attribute(node,"id",budget) else { return false; };
            let id = id.view();
            for expected in &compound.ids {
                // Compare authoritative code units, never the render projection.
                // Admit the complete borrowed scan before reading its units.
                let cost = id.logical_bytes().saturating_add(expected.len());
                if !context.text_work(cost,budget) || !selector_names::same_name(id, expected, quirks) { return false; }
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
                        .any(|actual| selector_names::same_name(actual, expected, quirks))
                {
                    return false;
                }
            }
        }
        if !compound.attributes.iter().all(|attribute| selector_names::attribute(attribute, node, context, budget)) {
            return false;
        }
        if compound.target && context.doc.fragment_target.get() != Some(node) {
            return false;
        }
        if compound.hover && !context.hovered(node, budget) { return false; }
        if compound.bare_action && quirks && !context.fact(&facts::Fact::Link, node, budget) { return false; }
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
                .and_then(|controls| if tag == "option" { controls.state(node, control_states::State::Selected, budget) } else { controls.checked(node) })
                .unwrap_or(initial)
            {
                return false;
            }
        }
        if compound.disabled {
            let disabled=context.actually_disabled(node,budget);
            if !disabled || *budget==0 {return false;}
        }
        for fact in &compound.facts {
            if !context.fact(fact, node, budget) || *budget == 0 { return false; }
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
        true
    }
    // From the subject to the left. A compound that fails sends the search back
    // to the last step with a choice: first to an earlier sibling, then to a
    // higher ancestor. Steps before the last descendant step never help, since
    // a lower start has all ancestors of a higher one. So two places are enough,
    // however long the selector is.
    let (mut part, mut node) = (selector.parts.len() - 1, node);
    let (mut ancestors, mut siblings) = (None, None);
    loop {
        let mut next = None;
        if fits(selector, part, node, context, budget) {
            if part == 0 { return true; }
            part -= 1;
            let relation = selector.relations[part];
            next = match relation {
                Relation::Child | Relation::Descendant => context.parents.get(node).copied().flatten(),
                Relation::AdjacentSibling | Relation::GeneralSibling => context.previous_element(node, budget),
            };
            match (relation, next) {
                // Without a parent there is no higher ancestor to go to.
                (Relation::Child | Relation::Descendant, None) => return false,
                (Relation::Descendant, Some(at)) => (ancestors, siblings) = (Some((part, at)), None),
                (Relation::GeneralSibling, Some(at)) => siblings = Some((part, at)),
                _ => {}
            }
        }
        if *budget == 0 { return false; }
        if next.is_none() {
            if let Some((from, at)) = siblings {
                next = context.previous_element(at, budget);
                siblings = next.map(|at| (from, at));
                part = from;
            }
        }
        if next.is_none() {
            let Some((from, at)) = ancestors else { return false; };
            next = context.parents.get(at).copied().flatten();
            ancestors = next.map(|at| (from, at));
            part = from;
        }
        let Some(at) = next else { return false; };
        node = at;
    }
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
    if let Some(parts) = border_side_components(name).or_else(|| shorthand_names::components(name)).or_else(|| logical_names::components(name)) { return Some(parts); }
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
        "white-space" => &["white-space-collapse", "text-wrap-mode", "white-space-trim"],
        "vertical-align" => vertical_align::PARTS,
        "text-align" => text_align::PARTS,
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
}
/// Specified priority flags, independent of whether shorthand values serialize.
pub(crate) fn inline_declaration_priority(source: &str, supported: &[&str], query: &str, meter: Option<&mut CssBudget<'_>>) -> Result<bool, String> {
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
                if math::contained(&decl.value) {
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
        } else if logical_names::known(name) || custom_properties::inset_property(name) || image_placement::property(name) || alignment || font || text || overflow::property(name) || name == "overflow-wrap" || word_break::property(name) || name == "border" || border_channel(name).is_some() || border_side_components(name).is_some() || radius::property(name) || border_reset.is_some() || matches!(name, "border-spacing" | "caption-side" | "list-style-type") {
            if let Some(meter) = meter.as_deref_mut() {
                meter.source(name.len().saturating_add(decl.value.len()))?;
            }
        }
        let value = decl.value.to_ascii_lowercase();
        let variable = if alignment || font || text { custom_properties::has_var(&decl.value) } else { syntax::substituted(&value) };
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
            _ if logical_names::known(name) => {
                if !variable && !wide && !logical_names::valid(name, &value) { continue; }
                logical_names::components(name).unwrap_or(std::slice::from_ref(&name))
            }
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
            // The list of names shows this one as it was written.
            "white-space" if query.is_some() => {
                if !variable && !wide && !text_values::valid(name, &decl.value) { continue; }
                &["white-space-collapse", "text-wrap-mode", "white-space-trim"]
            }
            "text-align" if query.is_some() => {
                if !variable && !wide && !text_values::valid(name, &decl.value) { continue; }
                text_align::PARTS
            }
            "vertical-align" if query.is_some() => {
                if !variable && !wide && !text_values::valid(name, &decl.value) { continue; }
                vertical_align::PARTS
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
            "background" | "font" | "text-decoration" | "text-emphasis" => {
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
            "width" | "height" | "min-width" | "min-height" if !variable && !wide && sizing_keywords::size(&value,Length::Auto).is_none() => continue,
            "max-width" | "max-height" if !variable && !wide && sizing_keywords::maximum(&value).is_none() => continue,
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

pub(crate) fn overflow_wrap_keyword(value: &str) -> Option<&'static str> { OverflowWrap::parse(easing_trim(value)).map(OverflowWrap::text) }

fn finite_inline_value(name: &str, lower: &str, raw: &str) -> bool {
    if name == TEXT_TRANSFORM { return lower == "math-auto" || TextTransform::read(lower).is_some(); }
    match name{
                "background"|"font"|"text-decoration"|"text-emphasis"=>shorthand_names::valid(name,raw),
                // Only keywords for every property and variables.
                "all"=>false,
                "display"=>display::parse(lower).is_some(),
                "background-clip"=>background_clip::valid(lower),
                "background-origin"=>background_origin::valid(lower),
                name if logical_names::known(name)=>logical_names::valid(name,lower),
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
                "grid-column"|"grid-column-start"|"grid-column-end"=>grid_tracks::valid_place(name,lower),
                name if mathml::property(name)=>mathml::takes(name,lower),
                "caption-side"=>matches!(lower,"top"|"bottom"),
                "list-style-type"=>list_style::kind(lower).is_some(),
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
                "flex-basis"=>sizing_keywords::size(lower,Length::Auto).is_some(),
                name if grid_alignment_property(name) => specified_grid_alignment(name, raw).is_some(),
                "place-items" => place_items::valid(lower),
                "place-self" => place_self::valid(lower),
                name if custom_properties::flex_alignment_property(name)=>flex_alignment_value(name,lower),
                name if font_values::property(name)=>font_values::valid(name,raw),
                name if text_values::property(name)=>text_values::valid(name,raw),
                name if font_choice::property(name)=>font_choice::valid(name,lower),
                "direction"=>matches!(lower,"ltr"|"rtl"),
                name if writing_mode::property(name)=>writing_mode::valid(name,lower.trim()),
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
        let variable=if custom_properties::flex_alignment_property(&decl.name) || font_values::property(&decl.name) || text_values::property(&decl.name) {custom_properties::has_var(&decl.value)} else {syntax::substituted(&lower)};
        if !wide&&!variable {
            let valid=finite_inline_value(&decl.name,&lower,&decl.value);
            if !valid{continue;}
        }
        let value = if decl.name == "overflow-wrap" {
            if let Some(value) = OverflowWrap::parse(easing_trim(&decl.value)) { value.text().to_owned() } else { decl.value }
        } else if let Some(value) = word_break::keyword(&decl.name, &decl.value) { value.to_owned() } else { decl.value };
        let name = if decl.name.starts_with("--") { syntax::written_name(&decl.name).into_owned() } else { decl.name };
        result.push((name,value,decl.important));
    }
    Ok(result)
}

pub(crate) fn interaction_property(name: &str) -> bool { interaction_style::property(name) }
pub(crate) fn whitespace_component_property(name: &str) -> bool {
    matches!(name, "white-space" | "white-space-collapse" | "white-space-trim" | "text-wrap-mode" | "tab-size")
}
pub(crate) fn whitespace_component_source_cost(name: &str, source: &str) -> (usize, usize) {
    let basic = source.len().saturating_mul(2);
    if name != "tab-size" { return (basic, basic); }
    let source = easing_trim(source);
    let (work, copies) = if math::starts(source) { sizing_math::cost(source) } else { (0, 0) };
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
    if name == "white-space-trim" {
        if let Some(trim) = SpaceTrim::read(value.split_ascii_whitespace()) { return Some(trim.text()); }
    }
    if name == "tab-size" {
        if let Some((number, unit)) = syntax::number(&value) {
            return Some(format!("{}{unit}", if number == 0.0 { 0.0 } else { number }));
        }
    }
    Some(value)
}
pub(crate) fn inline_interaction_value(name:&str,value:&str)->bool{interaction_style::valid(name,value)}
pub(crate) fn specified_interaction_value(name:&str,value:&str)->Option<String>{if !interaction_style::valid(name,value){return None;}Some(if custom_properties::has_var(value){value.trim_ascii().to_owned()}else{value.trim_ascii().to_ascii_lowercase()})}

pub(crate) fn inline_color_value(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    matches!(value.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer")
        || syntax::substituted(&value) && custom_properties::valid_syntax(&value)
        || parse_solid_color(&value).is_some()
}

fn gap_length(value: &str) -> Option<Length> {
    if value == "normal" { Some(Length::Px(0.0)) }
    else if math::starts(value) { sizing_math::length(value, false) }
    else { sizing_math::viewport_literal(value, false).or_else(|| parse_length(value, false, false)) }
}

fn gap_values(value: &str) -> Option<[Length; 2]> {
    let grouped = border_parts(value)?;
    let mut parts = grouped.iter().copied();
    let row = gap_length(parts.next()?)?;
    let column = match parts.next() { Some(part) => gap_length(part)?, None => row.clone() };
    parts.next().is_none().then_some([row, column])
}
pub(crate) fn declaration_priority(value: &str) -> (&str, bool) { syntax::priority(value) }
/// A font or a picture inside of its rule and a path are as long as the sheet
/// allows.
fn value_limit(name: &str, value: &str) -> usize {
    if name.starts_with("--") { return custom_properties::MAX_OUTPUT; }
    let embeds = matches!(name, "background" | "background-image" | "content" | "list-style" | "list-style-image") && value.as_bytes().windows(5).any(|part| part.eq_ignore_ascii_case(b"data:"));
    if embeds || matches!(name, "d" | "clip-path" | "src" | "unicode-range" | "symbols" | "additive-symbols") { StylesheetLimits::default().sheet_bytes } else { 2_048 }
}

fn parse_declarations_bounded(source:&str,maximum:usize)->Vec<Declaration> {
    parse_declarations_inner(source,maximum,true,None).expect("unmetered declarations")
}
fn parse_declarations_inner(source:&str,maximum:usize,validate_values:bool,
    mut transform_meter:Option<&mut CssBudget<'_>>)->Result<Vec<Declaration>,String> {
    let source = without_comments(&syntax::prepared(std::borrow::Cow::Borrowed(source)));
    let mut declarations = Vec::new();
    for item in declaration_items(&source) {
        if let Some((name, value)) = syntax::declaration_parts(item) {
            let raw_name = if name.contains('\\') { syntax::name(name).into() } else { std::borrow::Cow::Borrowed(name) };
            let custom = raw_name.starts_with("--");
            if raw_name.len() > 64 && !custom { continue; }
            let name = if custom { raw_name.into_owned() } else { raw_name.to_ascii_lowercase() };
            let name = match name.as_str() { "word-wrap" => "overflow-wrap".to_owned(), "font-stretch" => "font-width".to_owned(), _ => name };
            // The end of the text closes what is open in the last value.
            let last = syntax::offset(&source, item) + item.len() == source.len();
            let value = if last { syntax::closed(value) } else { value.into() };
            let value = if custom { value } else { syntax::plain(&value).into_owned().into() };
            let (value, important) = declaration_priority(&value);
            // Other white space than that of CSS belongs to no value.
            // The sources of a font are read one by one, also behind a broken one.
            if name != "src" && !syntax::whole(value) || !custom && value.trim() != value { continue; }
            if value.len() <= value_limit(&name, value) && (!value.is_empty() || custom)
                && (!custom || custom_properties::custom_name(&name))
                && (name != "overflow-wrap" || overflow_wrap::valid(value))
                && (!word_break::property(&name) || word_break::valid(&name, value))
                && (name != "position" || position::valid_declaration(value))
                && (name != "all" || defaulting::valid_all(value))
                && (name != "touch-action" || touch_action::specified(value).is_some())
                && (!(custom || syntax::replaced(value)) || custom_properties::valid_syntax(value))
                && (custom || !tree_counting::contains(value) || tree_counting::valid(&name, value)) {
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
    let (number, unit) = syntax::number(&value)?;
    let number = number as f32;
    if (!negative && number < 0.0) || (unit.is_empty() && number != 0.0) {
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

/// The rules for parsing non-negative integers. What stands behind the digits
/// does not count.
/// https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-non-negative-integers
fn html_pixels(value: &str) -> Option<f32> {
    let value = html_space(value);
    let digits = value.strip_prefix('+').unwrap_or(value);
    let end = digits.bytes().take_while(u8::is_ascii_digit).count();
    let value = digits[..end].parse::<f32>().ok()?;
    Some(value.min(10_000.0))
}

fn html_space(value: &str) -> &str { value.trim_start_matches([' ', '\t', '\n', '\r', '\u{c}']) }

/// The rules for parsing dimension values.
/// https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-dimension-values
pub(crate) fn html_dimension(value: &str) -> Option<Length> {
    let value = html_space(value);
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let mut end = digits(value);
    if end == 0 { return None; }
    if value[end..].starts_with('.') { end += 1 + digits(&value[end + 1..]); }
    let number = value[..end].parse::<f32>().ok().filter(|number| number.is_finite())?;
    Some(if value[end..].starts_with('%') { Length::Percent(number.min(10_000.0)) } else { Length::Px(number) })
}

/// The `width` or `height` attribute of a drawing, a length of CSS or a number.
/// https://www.w3.org/TR/SVG2/geometry.html#Sizing
pub(crate) fn drawing_size(value: &str) -> Option<Length> {
    let value = value.trim_ascii();
    if let Some(number) = syntax::whole_number(value) { return (number >= 0.0).then_some(Length::Px(number as f32)); }
    sizing_value(value, Length::Auto).filter(|size| *size != Length::Auto)
}

fn four<T: Clone>(values: &[T]) -> Option<[T; 4]> {
    let places = match values.len() { 1 => [0; 4], 2 => [0, 1, 0, 1], 3 => [0, 1, 2, 1], 4 => [0, 1, 2, 3], _ => return None };
    Some(places.map(|at| values[at].clone()))
}

fn inset_length(value: &str) -> Option<Length> {
    let value = value.trim_ascii();
    if !value.eq_ignore_ascii_case("auto")
        && !math::starts(value) {
        let unit = value[translate::number_end(value)?..].to_ascii_lowercase();
        if !matches!(unit.as_str(), "" | "%") && !math::page_unit(&unit) { return None; }
    }
    box_spacing::length(value, true)
}

fn inset_values(value: &str) -> Option<[Length; 4]> {
    let parts = border_parts(value)?;
    let mut values = [const { Length::Auto }; 4];
    for (slot, part) in values.iter_mut().zip(&parts) {
        *slot = inset_length(part)?;
    }
    four(&values[..parts.len()])
}

fn border_width_property(name: &str) -> bool {
    matches!(name, "border-width" | "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width")
}
fn border_width_values(value: &str) -> Option<[Length; 4]> {
    four(&border_parts(value)?.into_iter().map(border_length).collect::<Option<Vec<_>>>()?)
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
        _ => box_spacing::length(value, false).filter(|value| !value.has_percentage()),
    }
}

fn flex_factor(value: &str) -> Option<f32> {
    if math::starts(value) { return sizing_math::any_number(value).map(|n| n.clamp(0.0, 10_000.0) as f32); }
    syntax::whole_number(value).filter(|n| *n >= 0.0).map(|n| n.min(10_000.0) as f32)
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
        "normal" => Some(FlexAlign::Normal),
        "stretch" => Some(FlexAlign::Stretch),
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
        // The words that every property has stand alone.
        if basis.is_some() || matches!(part, "inherit" | "initial" | "unset") {
            return None;
        }
        basis = Some(sizing_keywords::size(part,Length::Auto)?);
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

fn border_spacing_value(value: &str) -> Option<[Length; 2]> {
    let length = |part: &str| box_spacing::length(part, false).filter(|value| !value.has_percentage());
    match border_parts(value)?[..] {
        [all] => length(all).map(|all| [all.clone(), all]),
        [horizontal, vertical] => Some([length(horizontal)?, length(vertical)?]),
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
    if math::starts(value){return sizing_math::length(value,false).map(Some);}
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
    if math::starts(value){return sizing_math::length(value,false);}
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
    // Only a calculation may contain internal whitespace; var(--n)px stays two tokens.
    if math::starts(value) { return sizing_math::length(value,false); }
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
fn font_size_computed<'a>(length:Length,parent:f32,root:f32,units:impl Into<glyph_units::Units<'a>>)->Option<f32> {
    sizing_math::resolve_viewport(length,units).resolve(parent,parent,root)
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
        style.line_height = parent.line_height.clone();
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
            if let Some(value) = line_height::literal(&line,parent.line_height.clone()) {
                style.line_height = value;
            }
        }
    } else { return false; }
    true
}

fn apply(style: &mut Style, parent: &Style, declaration: &Declaration, has_element_parent: bool) {
    let source = if matches!(declaration.name.as_str(), "white-space" | "white-space-collapse" | "white-space-trim" | "text-wrap-mode" | "tab-size") { easing_trim(&declaration.value) } else { declaration.value.trim() };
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
    if text_emphasis::property(&declaration.name) {
        text_emphasis::literal(style, has_element_parent.then_some(parent), &declaration.name, source);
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
    if (custom_properties::layout_property(&declaration.name) || box_spacing::property(&declaration.name) || declaration.name == "border-spacing" || border || inset)
        && matches!(value.as_str(), "inherit" | "initial" | "unset") {
        custom_properties::reset_box(style,parent,&declaration.name,(value=="inherit" || value=="unset" && declaration.name=="border-spacing") && (!(border || inset || alignment) || has_element_parent));
        return;
    }
    match declaration.name.as_str() {
        "display" => if let Some((display, alias)) = display::parse(&value) { (style.display, style.display_alias) = (display, alias); },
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
            } else if matches!(value.as_str(), "initial" | "unset") {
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
                style.background_position = parent.background_position.clone();
                style.background_size = parent.background_size.clone();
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
        "text-align" | "text-align-all" | "text-align-last" | "text-justify" | "hanging-punctuation" | "ruby-position" | "ruby-align" | "ruby-merge" | "ruby-overhang" | "initial-letter" | "initial-letter-align" | "initial-letter-wrap" | "unicode-bidi" | "white-space" | "white-space-collapse" | "white-space-trim" | "text-wrap-mode" | "tab-size"
        | "vertical-align" | "baseline-source" | "alignment-baseline" | "baseline-shift" | "dominant-baseline"
        | "text-decoration" | "text-decoration-line" | "text-decoration-style" | "text-decoration-color" | "text-decoration-thickness"
        | "text-underline-position" | "text-underline-offset" | "text-decoration-skip-ink" => {
            text_values::literal(style, has_element_parent.then_some(parent), &declaration.name, &value);
        }
        "line-height" => {
            if let Some(value) = line_height::literal(&value,parent.line_height.clone()) {style.line_height=value;}
        }
        "border-spacing" => {
            if let Some(value) = border_spacing_value(&value) { style.border_spacing = value; }
        }
        "list-style-type" => {
            match value.as_str() {
                "initial" => style.list_style = ListStyle::Disc,
                "inherit" | "unset" => style.list_style = parent.list_style.clone(),
                _ => if let Some(parsed) = list_style::kind(source) {
                    style.list_style = parsed;
                },
            }
        }
        "list-style" => {
            match value.as_str() {
                "initial" => list_style::take(style, &Style::default()),
                "inherit" | "unset" => list_style::take(style, parent),
                _ => if let Some(parsed) = list_style::shorthand(source) { parsed.apply(style, declaration.stylesheet); },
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
        "width" => {if let Some(value)=sizing_keywords::size(&value,parent.width.clone()){(style.width,style.sized[0])=(value,true);}}
        "height" => {if let Some(value)=sizing_keywords::size(&value,parent.height.clone()){(style.height,style.sized[1])=(value,true);}}
        "min-width" => {if let Some(value)=sizing_keywords::size(&value,parent.min_width.clone()){style.min_width=value;}}
        "min-height" => {if let Some(value)=sizing_keywords::size(&value,parent.min_height.clone()){style.min_height=value;}}
        "max-width" => {if let Some(value)=sizing_keywords::maximum(&value){style.max_width=value;}}
        "max-height" => {if let Some(value)=sizing_keywords::maximum(&value){style.max_height=value;}}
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
            if let Some(value) = sizing_keywords::size(&value,parent.flex_basis.clone()) {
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
            style.border_width[index] = width.clone();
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
            ("center", [center.clone(), center.clone()]),
            ("top", [center.clone(), axis(0.0, 0.0)]),
            ("25%", [axis(0.25, 0.0), center.clone()]),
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
        assert_eq!(styles[node("b")].object_position, [center.clone(), center]);
        assert_eq!(styles[node("c")].object_fit, ObjectFit::Cover);
        assert_eq!(styles[node("c")].object_position, [axis(0.0, 0.0), axis(0.0, 0.0)]);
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
        assert_eq!(by_id("table").border_spacing, [const { Length::Px(4.0) }; 2]);
        assert_eq!(by_id("cell").display, Display::TableCell);
        assert_eq!(by_id("cell").align, Align::Right);
        assert_eq!(by_id("cell").legacy_align, None);
        assert_eq!(by_id("cell").white_space, WhiteSpace::NoWrap);
        assert_eq!(by_id("cell").padding, [const { Length::Px(7.0) }; 4]);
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
            matches!(&face.sources[1],FontSource::Url{url} if url == "../Fonts/Case.WOFF2?v=1")
        );
        assert!(matches!(&face.sources[2],FontSource::Url{url,..} if url == "../Fonts/Case.ttf"));
        assert!(faces[1].error.is_none() && faces[1].ranges.is_empty());
    }

    #[test]
    fn font_face_weights_can_be_a_range() {
        for (value, expected) in [
            ("100 900", Some((100, 900))), ("900 100", Some((100, 900))), ("normal bold", Some((400, 700))), ("350.4", Some((350, 350))),
            ("BOLD", Some((700, 700))), ("auto", Some((400, 400))), ("1 1000", Some((1, 1000))),
            ("100 auto", None), ("0 900", None), ("100 1001", None), ("100 200 300", None), ("100, 900", None), ("lighter", None), ("100 bolder", None),
        ] {
            let faces = font_faces(&format!("@font-face{{font-family:A;src:url(a.ttf);font-weight:{value}}}"));
            // Another value is passed over.
            assert_eq!((faces[0].weight, faces[0].heaviest), expected.unwrap_or((400, 400)), "{value}");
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
            (parent.flex_grow, parent.flex_shrink, parent.flex_basis.clone()),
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
            // A flex container makes blocks of its children.
            (Display::Block, FlexDirection::Row, 0.0, 1.0)
        );
        assert_eq!(child.gap, [const { Length::Px(0.0) }; 2]);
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
        assert_eq!(by_id("child").inset, [const { Length::Auto }; 4]);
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
            "[*|*]",
            "[*type]",
            "[type=]",
            "[type=1]",
            "[type=-1]",
            "[type=-]",
            "[type=checkbox q]",
            "[type=checkbox i s]",
            "[type i]",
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
        // The name of an attribute can be one of every namespace.
        let mut rules = Vec::new();
        parse_sheet("[*|type]{color:red}", &mut rules);
        assert_eq!(rules.len(), 1);
        // An em space is no white space of CSS and no character of a name, so
        // this must not become a selector for input. An escape makes it a name.
        assert!(parse_selector("\u{2003}input").is_none());
        let selector = parse_selector("\\2003 input").unwrap();
        assert_eq!(selector.parts[0].tag.as_deref(),Some("\u{2003}input"));
        let doc = crate::html::parse("<!doctype html><input>");
        let order:Vec<_>=(0..doc.nodes.len()).collect();let mut work=100_000;
        assert!(query_first(&doc,"\\2003 input",&order,None,&mut work).unwrap().is_none());
        // The escape is U+000B here, and not the letter b.
        let doc = crate::html::parse("<!doctype html><input type=checkbox>");
        let order:Vec<_>=(0..doc.nodes.len()).collect();
        assert!(query_first(&doc,"[type='check\\box']",&order,None,&mut work).unwrap().is_none());
        assert!(parse_selector(&["div"; 12].join(" ~ ")).is_some());
        assert!(parse_selector(&["div"; 13].join(" ~ ")).is_some());
        assert!(
            parse_selector(&format!("[data-x='{}']", "a".repeat(FREE_QUERY_BYTES * 2))).is_some()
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
#[path = "css_control_states.rs"]
pub(crate) mod control_states;
#[path = "css_selector_facts.rs"]
pub(crate) mod facts;
#[cfg(test)]
#[path = "css_selector_facts_tests.rs"]
mod facts_tests;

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
#[cfg(test)]
#[path="css_selector_cases_tests.rs"]
mod selector_cases_tests;

#[path="css_structural.rs"]
mod structural;
pub(crate) use structural::formula_end;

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
#[path="css_selector_name_tests.rs"]
mod selector_name_tests;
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

#[cfg(test)]
#[path="css_cascade_order_tests.rs"]
mod cascade_order_tests;

#[cfg(test)]
#[path="css_lengths_tests.rs"]
mod lengths_tests;

#[path="css_env.rs"]
mod env;
#[cfg(test)]
#[path="css_env_tests.rs"]
mod env_tests;

#[path="css_margin_quirks.rs"]
mod margin_quirks;

#[path = "css_display.rs"]
mod display;
#[path="css_float.rs"]
mod float;
pub(crate) use float::Side as FloatSide;
#[cfg(test)]
#[path="css_float_tests.rs"]
mod float_tests;
