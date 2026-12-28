//! Declaration values that are interpreted once, when a stylesheet is prepared.
//! The cascade applies the typed value to every element that a rule matches.
//! Values that depend on the element, such as `var()` and most of the keywords
//! that all properties share, keep their text.
use super::*;

/// Values of the four sides, top first. A shorthand sets all of them.
type Sides<T> = [Option<T>; 4];

#[derive(Clone, Copy, Debug)]
pub(super) enum Size { Width, Height, MinWidth, MinHeight, FlexBasis }

#[derive(Debug)]
pub(super) enum Typed {
    /// Interpreted from its text by the property's own code.
    Text,
    /// Nothing here reads this property, or the value is not valid for it.
    Unused,
    Color(u32),
    ParentColor,
    BackgroundColor(Option<u32>),
    Background(Box<background_shorthand::Background>),
    BackgroundImage(Option<String>),
    Display(Display, Option<&'static str>),
    Size(Size, Length),
    MaxWidth(Option<Length>),
    MaxHeight(Option<Length>),
    BorderBox(bool),
    Inset(Box<Sides<Length>>),
    /// The second set applies to right-to-left spacing.
    Margin(Box<[Sides<Length>; 2]>),
    Padding(Box<[Sides<Length>; 2]>),
    Border([bool; 4], (Length, bool, Option<u32>, u8)),
    BorderWidth(Box<Sides<Length>>),
    BorderSolid(Sides<bool>),
    BorderColor(Box<Sides<(Option<u32>, u8)>>),
    BorderSpacing([Length; 2]),
    FlexDirection(FlexDirection),
    FlexWrap(bool, bool),
    FlexFlow(FlexDirection, bool, bool),
    Flex(f32, f32, Length),
    FlexGrow(f32),
    FlexShrink(f32),
    Gap([Option<Length>; 2]),
    /// Whether free space also stretches automatic grid tracks.
    JustifyContent(FlexPack, bool),
    AlignContent(FlexPack),
    AlignItems(FlexAlign),
    AlignSelf(Option<FlexAlign>),
    Underline(bool),
    ListStyle(ListStyle),
    CaptionBottom(bool),
    FontSize(FontSize),
    LineHeight(LineHeight),
    Opacity(f64),
}

#[derive(Debug)]
pub(super) struct FontSize { length: Length, needs_parent: bool, needs_root: bool, bytes: usize }

/// Whether some part of the cascade reads this property.
fn read(name: &str) -> bool {
    custom_properties::box_property(name) || radius::property(name) || font_values::property(name) || text_values::property(name)
        || interaction_style::property(name) || grid_alignment_property(name) || overflow::property(name)
        || matches!(name, "transform" | "translate" | "position" | "direction" | "place-items" | "place-self" | "touch-action" | "opacity"
            | "order" | "grid-template-columns" | "grid-column" | "grid-column-start" | "grid-column-end" | "line-height" | "text-indent"
            | "overflow-wrap" | "word-break" | "line-break" | "hyphens" | "word-spacing" | "letter-spacing" | "z-index" | "background-origin" | "background-clip"
            | "background-image" | "border-spacing" | "list-style")
}

fn side(name: &str) -> Option<usize> {
    ["top", "right", "bottom", "left"].iter().position(|side| *side == name)
}

fn one<T>(side: usize, value: T) -> Sides<T> {
    let mut sides = [const { None }; 4];
    sides[side] = Some(value);
    sides
}

fn spacing(name: &str, value: &str, margin: bool) -> Option<Box<[Sides<Length>; 2]>> {
    if matches!(name, "margin" | "padding") {
        return box_spacing::shorthand(value, margin).map(|values| { let values = values.map(Some); Box::new([values.clone(), values]) });
    }
    if let Some(sides) = box_spacing::logical_sides(name, false) {
        let values = box_spacing::logical_values(value, margin, sides.len())?;
        let mut result = [const { [const { None }; 4] }; 2];
        for (rtl, result) in result.iter_mut().enumerate() {
            for (&side, value) in box_spacing::logical_sides(name, rtl == 1)?.iter().zip(&values) { result[side] = Some(value.clone()); }
        }
        return Some(Box::new(result));
    }
    let sides = one(side(name.split_once('-')?.1)?, box_spacing::length(value, margin)?);
    Some(Box::new([sides.clone(), sides]))
}

fn border(name: &str, value: &str) -> Option<Typed> {
    let rest = name.strip_prefix("border")?.trim_start_matches('-');
    let (edge, part) = rest.split_once('-').map_or((side(rest), if side(rest).is_some() { "" } else { rest }), |(edge, part)| (side(edge), part));
    Some(match (edge, part) {
        (_, "") => Typed::Border(std::array::from_fn(|index| edge.is_none_or(|edge| edge == index)), parse_border(value)?),
        (None, "width") => Typed::BorderWidth(Box::new(border_width_values(value)?.map(Some))),
        (None, "style") => Typed::BorderSolid(border_style_values(value)?.map(Some)),
        (None, "color") => Typed::BorderColor(Box::new(border_color_values(value)?.map(Some))),
        (Some(edge), "width") => Typed::BorderWidth(Box::new(one(edge, border_length(value)?))),
        (Some(edge), "style") => Typed::BorderSolid(one(edge, border_style_value(value)?)),
        (Some(edge), "color") => Typed::BorderColor(Box::new(one(edge, border_color_value(value)?))),
        _ => return None,
    })
}

fn literal(name: &str, value: &str) -> Option<Typed> {
    if custom_properties::border_property(name) { return border(name, value); }
    if box_spacing::property(name) {
        return if name.starts_with("margin") { spacing(name, value, true).map(Typed::Margin) } else { spacing(name, value, false).map(Typed::Padding) };
    }
    if let Some(side) = side(name) { return inset_length(value).map(|value| Typed::Inset(Box::new(one(side, value)))); }
    let size = |size| sizing_value(value, Length::Auto).map(|value| Typed::Size(size, value));
    match name {
        "inset" => inset_values(value).map(|values| Typed::Inset(Box::new(values.map(Some)))),
        "color" => color(value).map(Typed::Color),
        "background-color" => background_color_value(value).map(Typed::BackgroundColor),
        "display" => display_value(value).map(|display| Typed::Display(display, display_alias(value))),
        "width" => size(Size::Width),
        "height" => size(Size::Height),
        "min-width" => size(Size::MinWidth),
        "min-height" => size(Size::MinHeight),
        "flex-basis" => size(Size::FlexBasis),
        "max-width" => max_sizing_value(value).map(Typed::MaxWidth),
        "max-height" => max_sizing_value(value).map(Typed::MaxHeight),
        "box-sizing" => match value { "border-box" => Some(Typed::BorderBox(true)), "content-box" => Some(Typed::BorderBox(false)), _ => None },
        "border-spacing" => border_spacing_value(value).map(Typed::BorderSpacing),
        "flex-direction" => flex_direction(value).map(Typed::FlexDirection),
        "flex-wrap" => flex_wrap(value).map(|(wrap, reverse)| Typed::FlexWrap(wrap, reverse)),
        "flex-flow" => flex_flow_value(value).map(|(direction, wrap, reverse)| Typed::FlexFlow(direction, wrap, reverse)),
        "flex" => flex_shorthand(value).map(|(grow, shrink, basis)| Typed::Flex(grow, shrink, basis)),
        "flex-grow" => flex_factor(value).map(Typed::FlexGrow),
        "flex-shrink" => flex_factor(value).map(Typed::FlexShrink),
        "gap" => gap_values(value).map(|values| Typed::Gap(values.map(Some))),
        "row-gap" => gap_length(value).map(|value| Typed::Gap([Some(value), None])),
        "column-gap" => gap_length(value).map(|value| Typed::Gap([None, Some(value)])),
        "justify-content" => justify_pack(value).map(|pack| Typed::JustifyContent(pack, matches!(value, "normal" | "stretch"))),
        "align-content" if value == "normal" => Some(Typed::AlignContent(FlexPack::Stretch)),
        "align-content" => flex_pack(value).map(Typed::AlignContent),
        "align-items" => flex_align(value).map(Typed::AlignItems),
        "align-self" if value == "auto" => Some(Typed::AlignSelf(None)),
        "align-self" => flex_self_align(value).map(|value| Typed::AlignSelf(Some(value))),
        "text-decoration" | "text-decoration-line" if value == "none" => Some(Typed::Underline(false)),
        // Without an underline of its own the parent's value counts.
        "text-decoration" | "text-decoration-line" => shorthand_names::line(name, value).filter(|underline| *underline).map(Typed::Underline),
        "list-style-type" => list_style_type_value(value).map(Typed::ListStyle),
        "list-style" => list_style::shorthand(value).map(Typed::ListStyle),
        "caption-side" => match value { "top" => Some(Typed::CaptionBottom(false)), "bottom" => Some(Typed::CaptionBottom(true)), _ => None },
        _ => None,
    }
}

/// The two display values of formulas. The words may come in any order.
/// https://www.w3.org/TR/mathml-core/#new-display-math-value
pub(super) fn math_display(value: &str) -> Option<&'static str> {
    let mut words = value.split_ascii_whitespace();
    match (words.next()?, words.next(), words.next()) {
        ("math", None, None) | ("math", Some("inline"), None) | ("inline", Some("math"), None) => Some("inline math"),
        ("math", Some("block"), None) | ("block", Some("math"), None) => Some("block math"),
        _ => None,
    }
}

pub(super) fn display_alias(value: &str) -> Option<&'static str> {
    if let Some(alias) = math_display(value) { return Some(alias); }
    ["list-item", "table-caption", "table-header-group", "table-footer-group"].into_iter().find(|alias| *alias == value)
}

pub(super) fn prepare(declaration: &Declaration) -> Typed {
    #[cfg(test)]
    if tests::off() { return Typed::Text; }
    let name = declaration.name.as_str();
    if !read(name) { return Typed::Unused; }
    if custom_properties::has_var(&declaration.value) { return Typed::Text; }
    let value = declaration.value.trim().to_ascii_lowercase();
    match (name, value.as_str()) {
        ("color", "inherit" | "unset" | "currentcolor") => return Typed::ParentColor,
        ("color", "initial") => return Typed::Color(Style::default().color),
        ("background-color", "initial" | "unset") => return Typed::BackgroundColor(None),
        ("background-image", "none" | "initial" | "unset") => return Typed::BackgroundImage(None),
        (_, "inherit" | "initial" | "unset" | "revert" | "revert-layer") => return Typed::Text,
        _ => {}
    }
    let calculated = math::contained(&value);
    match name {
        // Calculations here are charged to the page's allowance when they run.
        "font-size" | "line-height" | "opacity" if calculated => Typed::Text,
        "font-size" => font_size_length(&value).map_or(Typed::Text, |length| Typed::FontSize(FontSize {
            length, needs_parent: !font_size_available(&value, false, true), needs_root: !font_size_available(&value, true, false),
            bytes: declaration.value.len(),
        })),
        "line-height" => line_height::literal(&value, LineHeight::Normal).map_or(Typed::Text, Typed::LineHeight),
        "opacity" => opacity::literal(&declaration.value).map_or(Typed::Text, Typed::Opacity),
        "background" => background_shorthand::parse(&declaration.value).filter(|value| !value.follows_color())
            .map_or(Typed::Text, |value| Typed::Background(Box::new(value))),
        "background-image" => background_image_url(&declaration.value).map_or(Typed::Text, |url| Typed::BackgroundImage(Some(url))),
        "background-color" if value == "currentcolor" => Typed::Text,
        _ => match literal(name, &value) {
            Some(typed) => typed,
            // A refused value of these properties has no effect at all.
            None if matches!(name, "width" | "height" | "min-width" | "min-height" | "max-width" | "max-height" | "display" | "color")
                || box_spacing::property(name) || custom_properties::border_property(name) || custom_properties::inset_property(name) => Typed::Unused,
            None => Typed::Text,
        },
    }
}

fn set<T: Clone>(target: &mut [T; 4], sides: &Sides<T>) {
    for (target, value) in target.iter_mut().zip(sides) {
        if let Some(value) = value { target.clone_from(value); }
    }
}

impl FontSize {
    /// The computed size and whether it is known. None if the allowance refuses it.
    pub(super) fn computed(&self, parent: &Style, root: f32, budget: &mut custom_properties::Budget, parent_known: bool, root_known: bool,
        environment: Option<MediaEnvironment>) -> (f32, bool) {
        // The same allowance that reading the text costs.
        if budget.work(self.bytes.saturating_mul(8)).and_then(|_| budget.copy(self.bytes.saturating_mul(3))).is_err() {
            return (parent.font_size, false);
        }
        let size = font_size_computed(self.length.clone(), parent.font_size, root, environment);
        (size.unwrap_or(parent.font_size), size.is_some() && (parent_known || !self.needs_parent) && (root_known || !self.needs_root))
    }
}

impl Typed {
    /// Set the value. Returns false for one that another part of the cascade applies.
    pub(super) fn apply(&self, style: &mut Style, parent: &Style, stylesheet: Option<usize>) -> bool {
        match self {
            Self::Text | Self::FontSize(_) | Self::LineHeight(_) | Self::Opacity(_) => return false,
            Self::Unused => {}
            Self::Color(color) => style.color = *color,
            Self::ParentColor => style.color = parent.color,
            Self::BackgroundColor(color) => (style.background, style.background_current_color) = (*color, false),
            Self::Background(value) => background_shorthand::apply(style, value.as_ref().clone(), stylesheet),
            Self::BackgroundImage(url) => style.background_image = url.clone().map(|url| BackgroundImage { url, stylesheet }),
            Self::Display(display, alias) => (style.display, style.display_alias) = (*display, *alias),
            Self::Size(Size::Width, value) => (style.width, style.sized[0]) = (value.clone(), true),
            Self::Size(Size::Height, value) => (style.height, style.sized[1]) = (value.clone(), true),
            Self::Size(Size::MinWidth, value) => style.min_width = value.clone(),
            Self::Size(Size::MinHeight, value) => style.min_height = value.clone(),
            Self::Size(Size::FlexBasis, value) => style.flex_basis = value.clone(),
            Self::MaxWidth(value) => style.max_width = value.clone(),
            Self::MaxHeight(value) => style.max_height = value.clone(),
            Self::BorderBox(value) => style.border_box = *value,
            Self::Inset(sides) => set(&mut style.inset, sides),
            Self::Margin(sides) => set(&mut style.margin, &sides[usize::from(style.spacing_rtl)]),
            Self::Padding(sides) => set(&mut style.padding, &sides[usize::from(style.spacing_rtl)]),
            Self::Border(edges, (width, solid, color, alpha)) => for index in (0..4).filter(|&index| edges[index]) {
                style.border_width[index] = width.clone();
                style.border_solid[index] = *solid;
                style.border_color[index] = *color;
                style.border_alpha[index] = *alpha;
            },
            Self::BorderWidth(sides) => set(&mut style.border_width, sides),
            Self::BorderSolid(sides) => set(&mut style.border_solid, sides),
            Self::BorderColor(sides) => for (index, value) in sides.iter().enumerate() {
                if let Some(value) = value { (style.border_color[index], style.border_alpha[index]) = *value; }
            },
            Self::BorderSpacing(value) => style.border_spacing = value.clone(),
            Self::FlexDirection(value) => style.flex_direction = *value,
            Self::FlexWrap(wrap, reverse) => (style.flex_wrap, style.flex_wrap_reverse) = (*wrap, *reverse),
            Self::FlexFlow(direction, wrap, reverse) => (style.flex_direction, style.flex_wrap, style.flex_wrap_reverse) = (*direction, *wrap, *reverse),
            Self::Flex(grow, shrink, basis) => (style.flex_grow, style.flex_shrink, style.flex_basis) = (*grow, *shrink, basis.clone()),
            Self::FlexGrow(value) => style.flex_grow = *value,
            Self::FlexShrink(value) => style.flex_shrink = *value,
            Self::Gap(values) => for (target, value) in style.gap.iter_mut().zip(values) {
                if let Some(value) = value { target.clone_from(value); }
            },
            Self::JustifyContent(pack, stretch) => (style.justify_content, style.grid_auto_stretch) = (*pack, *stretch),
            Self::AlignContent(value) => style.align_content = *value,
            Self::AlignItems(value) => style.align_items = *value,
            Self::AlignSelf(value) => style.align_self = *value,
            Self::Underline(value) => style.underline = *value,
            Self::ListStyle(value) => style.list_style = *value,
            Self::CaptionBottom(value) => style.caption_bottom = *value,
        }
        true
    }
}

#[cfg(test)]
#[path = "css_typed_value_tests.rs"]
mod tests;
