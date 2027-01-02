//! Every longhand that a declaration can set: its name, whether it is
//! inherited, and the part of a computed style that belongs to it.
//! https://www.w3.org/TR/2022/CR-css-cascade-5-20220113/#shorthand
use super::*;

/// Results of an element's declarations that stand beside its style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Status {
    pub(super) overflow: [bool; 2],
    pub(super) opacity: bool,
    pub(super) touch: Option<TouchAction>,
    pub(super) font: bool,
}

impl Status { pub(super) const INITIAL: Self = Self { overflow: [true; 2], opacity: true, touch: Some(TouchAction::AUTO), font: true }; }

type Take = fn((&mut Style, &mut Status), (&Style, &Status));

pub(super) struct Longhand {
    pub(super) name: &'static str,
    pub(super) inherited: bool,
    /// Copies the value from another style. Without it the property is read
    /// after the other declarations, only by drawings, or not at all.
    pub(super) take: Option<Take>,
}

const YES: bool = true;
const NO: bool = false;

macro_rules! table {
    ($($name:literal $inherited:ident $(($($field:ident $([$at:literal])?),+))? $({$to:ident, $from:ident => $body:expr})?;)+) => {
        pub(super) const LONGHANDS: &[Longhand] = &[$(Longhand { name: $name, inherited: $inherited, take: table!(@ $(($($field $([$at])?),+))? $({$to, $from => $body})?) }),+];
    };
    (@) => { None };
    (@ ($($field:ident $([$at:literal])?),+)) => { Some(|to, from| { $(to.0.$field$([$at])? = from.0.$field$([$at])?.clone();)+ }) };
    (@ {$to:ident, $from:ident => $body:expr}) => { Some(|$to, $from| $body) };
}

table! {
    "color" YES (color);
    "direction" YES;
    "unicode-bidi" NO (direction_scope);
    "font-family" YES (font_families);
    "font-size" YES {to, from => { to.0.font_size = from.0.font_size; to.1.font = from.1.font; }};
    "font-weight" YES (font_weight, bold);
    "font-style" YES {to, from => { to.0.italic = from.0.italic; to.0.font_choice.angle = from.0.font_choice.angle; }};
    "font-width" YES {to, from => to.0.font_choice.width = from.0.font_choice.width};
    "font-synthesis-weight" YES {to, from => to.0.font_choice.synthesis.weight = from.0.font_choice.synthesis.weight};
    "font-synthesis-style" YES {to, from => to.0.font_choice.synthesis.style = from.0.font_choice.synthesis.style};
    "font-synthesis-small-caps" YES {to, from => to.0.font_choice.small_caps = from.0.font_choice.small_caps};
    "font-synthesis-position" YES {to, from => to.0.font_choice.position = from.0.font_choice.position};
    "font-feature-settings" YES {to, from => setting(to.0, from.0, "font-feature-settings")};
    "font-variation-settings" YES {to, from => setting(to.0, from.0, "font-variation-settings")};
    "font-language-override" YES {to, from => setting(to.0, from.0, "font-language-override")};
    "font-variant-ligatures" YES {to, from => setting(to.0, from.0, "font-variant-ligatures")};
    "font-variant-caps" YES {to, from => setting(to.0, from.0, "font-variant-caps")};
    "font-variant-alternates" YES {to, from => setting(to.0, from.0, "font-variant-alternates")};
    "font-variant-numeric" YES {to, from => setting(to.0, from.0, "font-variant-numeric")};
    "font-variant-east-asian" YES {to, from => setting(to.0, from.0, "font-variant-east-asian")};
    "font-variant-position" YES {to, from => setting(to.0, from.0, "font-variant-position")};
    "font-kerning" YES {to, from => setting(to.0, from.0, "font-kerning")};
    "line-height" YES (line_height, line_height_known);
    "letter-spacing" YES (letter_spacing, letter_spacing_known);
    "word-spacing" YES (word_spacing, word_spacing_known);
    "text-align-all" YES (align, legacy_align, align_end);
    "text-align-last" YES (align_last);
    "text-justify" YES (text_justify);
    "hanging-punctuation" YES (hanging);
    "ruby-position" YES {to, from => to.0.ruby.position = from.0.ruby.position};
    "ruby-align" YES {to, from => to.0.ruby.spread = from.0.ruby.spread};
    "ruby-merge" YES {to, from => to.0.ruby.merge = from.0.ruby.merge};
    "ruby-overhang" YES {to, from => to.0.ruby.inside = from.0.ruby.inside};
    "initial-letter" NO {to, from => to.0.initial.lines = from.0.initial.lines};
    "initial-letter-align" YES {to, from => to.0.initial.take("initial-letter-align", &from.0.initial)};
    "initial-letter-wrap" YES {to, from => to.0.initial.take("initial-letter-wrap", &from.0.initial)};
    "text-indent" YES (text_indent, text_indent_known);
    "text-transform" YES {to, from => (to.0.math.auto, to.0.math.transform) = (from.0.math.auto, from.0.math.transform)};
    "text-overflow" NO (line_ends);
    "content" NO (content);
    "contain" NO {to, from => counters::take(&mut to.0.counters, from.0.counters.as_deref(), "contain")};
    "counter-reset" NO {to, from => counters::take(&mut to.0.counters, from.0.counters.as_deref(), "counter-reset")};
    "counter-increment" NO {to, from => counters::take(&mut to.0.counters, from.0.counters.as_deref(), "counter-increment")};
    "counter-set" NO {to, from => counters::take(&mut to.0.counters, from.0.counters.as_deref(), "counter-set")};
    "quotes" YES (quotes);
    "text-shadow" YES {to, from => to.0.shadows = from.0.shadows.clone()};
    "text-decoration-line" NO {to, from => text_decoration::take(&mut to.0.decoration, from.0.decoration.as_deref(), "text-decoration-line")};
    "text-decoration-style" NO {to, from => text_decoration::take(&mut to.0.decoration, from.0.decoration.as_deref(), "text-decoration-style")};
    "text-decoration-color" NO {to, from => text_decoration::take(&mut to.0.decoration, from.0.decoration.as_deref(), "text-decoration-color")};
    "text-decoration-thickness" NO {to, from => text_decoration::take(&mut to.0.decoration, from.0.decoration.as_deref(), "text-decoration-thickness")};
    "text-decoration-skip-ink" YES {to, from => to.0.underlining.take("text-decoration-skip-ink", &from.0.underlining)};
    "text-underline-position" YES {to, from => to.0.underlining.take("text-underline-position", &from.0.underlining)};
    "text-emphasis-style" YES {to, from => text_emphasis::take(&mut to.0.emphasis, from.0.emphasis.as_deref(), "text-emphasis-style")};
    "text-emphasis-color" YES {to, from => text_emphasis::take(&mut to.0.emphasis, from.0.emphasis.as_deref(), "text-emphasis-color")};
    "text-emphasis-position" YES {to, from => text_emphasis::take(&mut to.0.emphasis, from.0.emphasis.as_deref(), "text-emphasis-position")};
    "text-underline-offset" YES {to, from => to.0.underlining.take("text-underline-offset", &from.0.underlining)};
    "white-space-collapse" YES {to, from => to.0.white_space = text_values::joined(from.0.white_space, to.0.white_space)};
    "white-space-trim" NO (white_space_trim);
    "text-wrap-mode" YES {to, from => to.0.white_space = text_values::joined(to.0.white_space, from.0.white_space)};
    "tab-size" YES (tab_size, tab_size_known);
    "overflow-wrap" YES (overflow_wrap);
    "word-break" YES (word_break);
    "line-break" YES (line_break);
    "hyphens" YES (hyphens);
    "math-style" YES {to, from => to.0.math.compact = from.0.math.compact};
    "math-shift" YES {to, from => to.0.math.cramped = from.0.math.cramped};
    "math-depth" YES {to, from => to.0.math.depth = from.0.math.depth};
    "list-style-type" YES (list_style);
    "list-style-image" YES (list_image);
    "list-style-position" YES (list_inside);
    "marker-side" YES (marker_by_parent);
    "caption-side" YES (caption_bottom);
    "border-spacing" YES (border_spacing);
    "visibility" YES (visible, collapse);
    "pointer-events" YES (pointer_events);
    "image-rendering" YES (image_rendering);
    "display" NO (display, display_alias);
    "position" NO (position);
    "float" NO (float);
    "clear" NO (clear);
    "top" NO (inset[0]);
    "right" NO (inset[1]);
    "bottom" NO (inset[2]);
    "left" NO (inset[3]);
    "z-index" NO (z_index);
    "order" NO (order);
    "opacity" NO {to, from => { to.0.opacity = from.0.opacity; to.1.opacity = from.1.opacity; }};
    "overflow-x" NO {to, from => { to.0.overflow.x = from.0.overflow.x; to.1.overflow[0] = from.1.overflow[0]; }};
    "overflow-y" NO {to, from => { to.0.overflow.y = from.0.overflow.y; to.1.overflow[1] = from.1.overflow[1]; }};
    "content-visibility" NO (skip_contents);
    "touch-action" NO {to, from => to.1.touch = from.1.touch};
    "animation-timing-function" NO;
    "transform" NO;
    "translate" NO;
    "width" NO (width, sized[0]);
    "height" NO (height, sized[1]);
    "min-width" NO (min_width);
    "min-height" NO (min_height);
    "max-width" NO (max_width);
    "max-height" NO (max_height);
    "box-sizing" NO (border_box);
    "margin-top" NO (margin[0]);
    "margin-right" NO (margin[1]);
    "margin-bottom" NO (margin[2]);
    "margin-left" NO (margin[3]);
    "padding-top" NO (padding[0]);
    "padding-right" NO (padding[1]);
    "padding-bottom" NO (padding[2]);
    "padding-left" NO (padding[3]);
    "scroll-margin-top" NO (scroll_margin[0]);
    "scroll-margin-right" NO (scroll_margin[1]);
    "scroll-margin-bottom" NO (scroll_margin[2]);
    "scroll-margin-left" NO (scroll_margin[3]);
    "scroll-padding-top" NO (scroll_padding[0]);
    "scroll-padding-right" NO (scroll_padding[1]);
    "scroll-padding-bottom" NO (scroll_padding[2]);
    "scroll-padding-left" NO (scroll_padding[3]);
    "border-top-width" NO (border_width[0]);
    "border-right-width" NO (border_width[1]);
    "border-bottom-width" NO (border_width[2]);
    "border-left-width" NO (border_width[3]);
    "border-top-style" NO (border_solid[0]);
    "border-right-style" NO (border_solid[1]);
    "border-bottom-style" NO (border_solid[2]);
    "border-left-style" NO (border_solid[3]);
    "border-top-color" NO (border_color[0], border_alpha[0]);
    "border-right-color" NO (border_color[1], border_alpha[1]);
    "border-bottom-color" NO (border_color[2], border_alpha[2]);
    "border-left-color" NO (border_color[3], border_alpha[3]);
    "border-top-left-radius" NO;
    "border-top-right-radius" NO;
    "border-bottom-right-radius" NO;
    "border-bottom-left-radius" NO;
    "background-color" NO (background, background_current_color);
    "background-image" NO (background_image);
    "background-repeat" NO (background_repeat);
    "background-position" NO (background_position);
    "background-size" NO (background_size);
    "background-clip" NO (background_clip);
    "background-origin" NO (background_origin);
    "object-fit" NO (object_fit);
    "object-position" NO (object_position);
    "flex-direction" NO (flex_direction);
    "flex-wrap" NO (flex_wrap, flex_wrap_reverse);
    "flex-grow" NO (flex_grow);
    "flex-shrink" NO (flex_shrink);
    "flex-basis" NO (flex_basis);
    "justify-content" NO (justify_content, grid_auto_stretch);
    "align-content" NO (align_content);
    "align-items" NO (align_items);
    "align-self" NO (align_self);
    "justify-items" NO (justify_items);
    "justify-self" NO (justify_self);
    "row-gap" NO (gap[0]);
    "column-gap" NO (gap[1]);
    "grid-template-columns" NO (grid_columns);
    "grid-column-start" NO (grid_column[0]);
    "grid-column-end" NO (grid_column[1]);
    // Only drawings read these.
    "fill" YES;
    "stroke" YES;
    "d" NO;
    "x" NO;
    "y" NO;
    "cx" NO;
    "cy" NO;
    "r" NO;
    "rx" NO;
    "ry" NO;
    "vector-effect" NO;
    "fill-opacity" YES;
    "stroke-opacity" YES;
    "stop-opacity" NO;
    "stop-color" NO;
    "stroke-width" YES;
    "stroke-dasharray" YES;
    "stroke-dashoffset" YES;
    "stroke-linecap" YES;
    "stroke-linejoin" YES;
    "stroke-miterlimit" YES;
    "paint-order" YES;
    "fill-rule" YES;
    "clip-rule" YES;
    "clip-path" NO;
    "mask-image" NO;
    "mask-type" NO;
    "mask-mode" NO;
    "mask-composite" NO;
    "transform-origin" NO;
    "transform-box" NO;
    "filter" NO;
    "mix-blend-mode" NO;
    "isolation" NO;
    "marker-start" YES;
    "marker-mid" YES;
    "marker-end" YES;
    "color-interpolation" YES;
    "color-interpolation-filters" YES;
    "flood-color" NO;
    "flood-opacity" NO;
    "lighting-color" NO;
    "writing-mode" YES;
    "text-orientation" YES;
    "text-combine-upright" YES;
    "glyph-orientation-vertical" YES;
    "text-anchor" YES;
    "dominant-baseline" YES (dominant_baseline);
    "baseline-source" NO (baseline_source);
    "alignment-baseline" NO (alignment_baseline);
    "baseline-shift" NO (baseline_shift);
}

fn setting(to: &mut Style, from: &Style, name: &str) {
    font_settings::apply(&mut to.font_settings, Some(&from.font_settings), name, "");
}

const SHORTHANDS: &[(&str, &[&str])] = &[
    ("background", &["background-color", "background-image", "background-repeat", "background-position", "background-size", "background-clip", "background-origin"]),
    ("border", &["border-top-width", "border-right-width", "border-bottom-width", "border-left-width",
        "border-top-style", "border-right-style", "border-bottom-style", "border-left-style",
        "border-top-color", "border-right-color", "border-bottom-color", "border-left-color"]),
    ("border-bottom", &["border-bottom-width", "border-bottom-style", "border-bottom-color"]),
    ("border-color", &["border-top-color", "border-right-color", "border-bottom-color", "border-left-color"]),
    ("border-left", &["border-left-width", "border-left-style", "border-left-color"]),
    ("border-radius", &["border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius"]),
    ("border-right", &["border-right-width", "border-right-style", "border-right-color"]),
    ("border-style", &["border-top-style", "border-right-style", "border-bottom-style", "border-left-style"]),
    ("border-top", &["border-top-width", "border-top-style", "border-top-color"]),
    ("border-width", &["border-top-width", "border-right-width", "border-bottom-width", "border-left-width"]),
    ("flex", &["flex-grow", "flex-shrink", "flex-basis"]),
    ("flex-flow", &["flex-direction", "flex-wrap"]),
    ("font", &["font-family", "font-size", "font-weight", "font-style", "font-width", "font-feature-settings", "font-variation-settings", "font-language-override",
        "font-variant-ligatures", "font-variant-caps", "font-variant-alternates", "font-variant-numeric", "font-variant-east-asian",
        "font-variant-position", "font-kerning", "line-height"]),
    ("font-synthesis", &["font-synthesis-weight", "font-synthesis-style", "font-synthesis-small-caps", "font-synthesis-position"]),
    ("font-variant", &font_variants::LONGHANDS),
    ("gap", &["row-gap", "column-gap"]),
    ("grid-column", &["grid-column-start", "grid-column-end"]),
    ("inset", &["top", "right", "bottom", "left"]),
    ("list-style", &["list-style-position", "list-style-image", "list-style-type"]),
    ("margin", &["margin-top", "margin-right", "margin-bottom", "margin-left"]),
    ("marker", &["marker-start", "marker-mid", "marker-end"]),
    ("mask", &["mask-image", "mask-mode", "mask-composite"]),
    ("overflow", &["overflow-x", "overflow-y"]),
    ("padding", &["padding-top", "padding-right", "padding-bottom", "padding-left"]),
    ("place-content", &["align-content", "justify-content"]),
    ("place-items", &["align-items", "justify-items"]),
    ("place-self", &["align-self", "justify-self"]),
    ("scroll-margin", &["scroll-margin-top", "scroll-margin-right", "scroll-margin-bottom", "scroll-margin-left"]),
    ("scroll-padding", &["scroll-padding-top", "scroll-padding-right", "scroll-padding-bottom", "scroll-padding-left"]),
    ("text-align", text_align::PARTS),
    ("text-decoration", shorthand_names::DECORATION),
    (text_emphasis::WHOLE, text_emphasis::PARTS),
    ("vertical-align", vertical_align::PARTS),
    ("white-space", &["white-space-collapse", "text-wrap-mode", "white-space-trim"]),
];

/// The place of a longhand in the table.
pub(super) fn place(name: &str) -> Option<usize> { LONGHANDS.iter().position(|longhand| longhand.name == name) }

/// The longhands that a property sets, by their places. The logical sides of a
/// box depend on the direction of its text. Nothing for unknown names.
pub(super) fn places(name: &str, axes: impl Into<writing_mode::Axes>) -> Vec<usize> {
    let axes = axes.into();
    if name == "all" {
        return (0..LONGHANDS.len()).filter(|&at| !matches!(LONGHANDS[at].name, "direction" | "unicode-bidi")).collect();
    }
    if let Some(names) = logical_names::physical(name, axes) {
        return names.iter().flat_map(|name| places(name, axes)).collect();
    }
    match SHORTHANDS.iter().find(|(own, _)| *own == name) {
        Some((_, parts)) => parts.iter().filter_map(|part| place(part)).collect(),
        None => place(name).into_iter().collect(),
    }
}

#[cfg(test)]
#[path = "css_property_table_tests.rs"]
mod tests;
