//! Default values, presentational attributes and math properties of MathML
//! elements. Script sizes follow the change in math-depth from the parent.
use super::*;

/// Inherited values that select mathematical spacing, size and italics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MathStyle {
    pub(crate) depth: i16,
    /// math-style: compact. Formulas in running text save height.
    pub(crate) compact: bool,
    /// math-shift: compact. Superscripts below a bar rise less.
    pub(crate) cramped: bool,
    /// text-transform: math-auto. A single letter becomes italic.
    pub(crate) auto: bool,
    /// What text-transform says besides that.
    pub(crate) transform: TextTransform,
}

/// The place of a child in its parent: its element position, counted from
/// zero, whether an mprescripts element comes before it, and for a child of
/// maction the position of the shown one.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Place { pub(super) index: usize, pub(super) prescript: bool, pub(super) shown: usize }

const MAX_DEPTH: i16 = 1000;

/// The space in a cell. The vertical value is half of the usual x-height.
pub(crate) const MATH_CELL_PADDING: [Length; 4] = [Length::Em(0.23), Length::Em(0.4), Length::Em(0.23), Length::Em(0.4)];

/// A length attribute that needs a calculation, the window size or a font.
pub(crate) fn attribute_length(value: &str, environment: Option<MediaEnvironment>, fonts: &crate::fonts::Book, style: &Style, root: Option<&Style>) -> Option<Length> {
    let fonts = glyph_units::Fonts::new(Some(fonts));
    let units = glyph_units::Units::new(environment, &fonts).of(fonts.own(style)).below(fonts.own(root.unwrap_or(&Style::default())));
    Some(sizing_math::resolve_viewport(box_spacing::length(value, true)?, units)).filter(|value| *value != Length::Auto)
}

fn truth(doc: &Document, node: usize, name: &str) -> Option<bool> {
    let value = doc.attr(node, name)?;
    if value.eq_ignore_ascii_case("true") { Some(true) } else if value.eq_ignore_ascii_case("false") { Some(false) } else { None }
}

/// User agent rules and attribute hints, in that order.
pub(super) fn defaults(style: &mut Style, parent: &Style, doc: &Document, node: usize, tag: &str,
    owner: Option<(usize, &str)>, place: Place) {
    let Place { index, prescript, shown } = place;
    let mut inherit_size = tag == "math";
    (style.display, style.display_alias) = match tag {
        "math" => (Display::Inline, Some("inline math")),
        "mtable" => (Display::Table, Some("inline-table")),
        "mtr" => (Display::TableRow, None),
        "mtd" => (Display::TableCell, None),
        _ => (Display::Block, Some("block math")),
    };
    match tag {
        "math" => {
            let block = doc.attr(node, "display").is_some_and(|value| value.eq_ignore_ascii_case("block"));
            if block { (style.display, style.display_alias) = (Display::Block, Some("block math")); }
            style.math = MathStyle { depth: 0, compact: !block, cramped: false, auto: parent.math.auto, transform: parent.math.transform };
            style.font_families = vec!["math".into()];
            style.font_weight = 400;
            style.bold = false;
            style.set_slant(crate::fonts::Slant::UPRIGHT);
            style.line_height = LineHeight::Normal;
            style.line_height_known = true;
            style.text_indent = TextIndent::default();
            style.letter_spacing = Length::Px(0.0);
            style.word_spacing = Length::Px(0.0);
            style.spacing_rtl = false;
            style.border_spacing = [const { Length::Px(0.0) }; 2];
        }
        "mi" => (style.math.auto, style.math.transform) = (true, TextTransform::NONE),
        "merror" => {
            style.border_width = [const { Length::Px(1.0) }; 4];
            style.border_solid = [true; 4];
            style.border_color = [Some(0xff0000); 4];
            style.background = Some(0xffffe0);
        }
        "mphantom" => style.visible = false,
        "mtable" => style.math.compact = true,
        "mtd" => {
            // The start of a line, which elements around it ask for, ends here.
            (style.align, style.align_end) = (Align::Center, None);
            style.padding = MATH_CELL_PADDING;
        }
        "mfrac" => { style.padding[1] = Length::Px(1.0); style.padding[3] = Length::Px(1.0); }
        "msqrt" | "mroot" => style.math.cramped = true,
        _ => {}
    }
    if let Some((parent_node, parent_tag)) = owner {
        let accent = |name| truth(doc, parent_node, name) == Some(true);
        match parent_tag {
            "semantics" if index > 0 => (style.display, style.display_alias) = (Display::None, None),
            "maction" if index != shown => (style.display, style.display_alias) = (Display::None, None),
            "mfrac" => {
                if parent.math.compact { style.math.depth += 1; }
                style.math.compact = true;
                style.math.cramped |= index == 1;
            }
            "mroot" if index > 0 => { style.math.depth += 2; style.math.compact = true; }
            "msub" | "msup" | "msubsup" | "mmultiscripts" | "munder" | "mover" | "munderover" if index > 0 => {
                style.math.depth += 1;
                style.math.compact = true;
                inherit_size |= match (parent_tag, index) {
                    ("munder" | "munderover", 1) => accent("accentunder"),
                    ("mover", 1) | ("munderover", 2) => accent("accent"),
                    _ => false,
                };
                style.math.cramped |= match parent_tag {
                    "msub" | "msubsup" => index == 1,
                    // Subscripts come first in each pair.
                    "mmultiscripts" => index % 2 == usize::from(!prescript),
                    _ => false,
                };
            }
            "mover" | "munderover" => style.math.cramped |= accent("accent"),
            _ => {}
        }
    }
    if let Some(level) = doc.attr(node, "scriptlevel").map(str::trim) {
        if let Ok(value) = level.parse::<i16>() {
            style.math.depth = if level.starts_with(['+', '-']) { parent.math.depth.saturating_add(value) } else { value };
            inherit_size = false;
        }
    }
    if let Some(display) = truth(doc, node, "displaystyle") { style.math.compact = !display; }
    style.math.depth = style.math.depth.clamp(-MAX_DEPTH, MAX_DEPTH);
    if !inherit_size { resize(style, parent); }
    if let Some(dir) = doc.attr(node, "dir") {
        if dir.eq_ignore_ascii_case("rtl") { style.spacing_rtl = true; }
        if dir.eq_ignore_ascii_case("ltr") { style.spacing_rtl = false; }
    }
    if tag == "mi" && doc.attr(node, "mathvariant").is_some_and(|value| value.trim().eq_ignore_ascii_case("normal")) { style.math.auto = false; }
}

/// Color, background and size in attributes, which count as rules of the page.
pub(super) fn attributes(style: &mut Style, parent: &Style, doc: &Document, node: usize) {
    let hint = |name| doc.attr(node, name).filter(|value| value.len() <= 256).map(|value| value.trim().to_ascii_lowercase());
    if let Some(value) = hint("mathcolor").and_then(|value| color(&value)) { style.color = value; }
    if let Some(value) = hint("mathbackground").and_then(|value| color(&value)) { style.background = Some(value); }
    if let Some(value) = hint("mathsize") {
        // Keywords are not lengths. An unknown viewport leaves the size alone.
        if let Some(length) = box_spacing::length(&value, false) {
            if let Some(size) = font_size_computed(length, parent.font_size, style.root_font_size, None) { style.font_size = size; }
        }
    }
}

/// font-size: math, with the scales of the font that the parent uses.
fn resize(style: &mut Style, parent: &Style) {
    let scale = script_scale(parent.math.depth, style.math.depth, || crate::mathml::script_scales(&parent.font_families));
    style.font_size = (parent.font_size * scale).clamp(1.0, 256.0);
}

/// The change of text size between two script levels. A math font gives its
/// own sizes for levels one and two. Each further level takes the usual step.
fn script_scale(from: i16, to: i16, font: impl FnOnce() -> Option<[f32; 2]>) -> f32 {
    let (low, high) = (from.min(to), from.max(to));
    if low == high { return 1.0; }
    let mut steps = i32::from(high) - i32::from(low);
    let mut scale = 1.0;
    if let Some([one, two]) = if low <= 1 && high >= 1 { font() } else { None } {
        if low <= 0 && high >= 2 { scale = two; steps -= 2; }
        else if low == 1 { scale = two / one; steps -= 1; }
        else { scale = one; steps -= 1; }
    }
    scale *= 0.71f32.powi(steps);
    if to < from { 1.0 / scale } else { scale }
}

pub(super) fn property(name: &str) -> bool {
    matches!(name, "math-style" | "math-shift" | "math-depth" | "text-transform")
}

pub(super) fn takes(name: &str, value: &str) -> bool {
    match value {
        "initial" | "inherit" | "unset" | "revert" | "revert-layer" => true,
        "normal" | "compact" => name == "math-style" || name == "math-shift",
        _ if name == text_transform::NAME => value == "math-auto" || TextTransform::read(value).is_some(),
        _ => name == "math-depth" && (value == "auto-add" || depth(value).is_some()),
    }
}

/// The number of a `math-depth`, and whether it adds to the one of the parent.
fn depth(value: &str) -> Option<(i16, bool)> {
    let added = value.strip_prefix("add(").and_then(|rest| rest.strip_suffix(')'));
    Some((added.unwrap_or(value).trim().parse().ok()?, added.is_some()))
}

/// Author declarations in ascending priority. The font size of a MathML element
/// follows a changed depth here, so a later font-size declaration still wins.
pub(super) fn cascade<'a>(style: &mut Style, parent: &Style, sized: bool, declarations: impl Iterator<Item = &'a Declaration>,
    variables: &custom_properties::Variables, budget: &mut custom_properties::Budget) {
    let depth = style.math.depth;
    let base = style.math;
    for declaration in declarations.filter(|declaration| property(&declaration.name)) {
        let substituted;
        let value = if custom_properties::has_var(&declaration.value) {
            match variables.substitute(&declaration.value, budget) {
                Ok(Some(value)) if takes(&declaration.name, &value.trim().to_ascii_lowercase()) => { substituted = value; substituted.as_str() }
                _ => "unset",
            }
        } else { declaration.value.as_str() };
        let value = value.trim().to_ascii_lowercase();
        let from = match value.as_str() {
            "inherit" | "unset" => Some(parent.math),
            "initial" => Some(MathStyle::default()),
            "revert" | "revert-layer" => Some(base),
            _ => None,
        };
        let math = &mut style.math;
        match (declaration.name.as_str(), value.as_str()) {
            ("math-style", _) if from.is_some() => math.compact = from.unwrap().compact,
            ("math-shift", _) if from.is_some() => math.cramped = from.unwrap().cramped,
            ("math-depth", _) if from.is_some() => math.depth = from.unwrap().depth,
            (text_transform::NAME, _) if from.is_some() => (math.auto, math.transform) = (from.unwrap().auto, from.unwrap().transform),
            ("math-style", "normal" | "compact") => math.compact = value == "compact",
            ("math-shift", "normal" | "compact") => math.cramped = value == "compact",
            ("math-depth", "auto-add") => math.depth = parent.math.depth + i16::from(parent.math.compact),
            ("math-depth", _) => {
                if let Some((number, added)) = self::depth(&value) {
                    math.depth = if added { parent.math.depth.saturating_add(number) } else { number };
                }
            }
            (text_transform::NAME, "math-auto") => (math.auto, math.transform) = (true, TextTransform::NONE),
            (text_transform::NAME, _) => if let Some(transform) = TextTransform::read(&value) { (math.auto, math.transform) = (false, transform); },
            _ => {}
        }
        math.depth = math.depth.clamp(-MAX_DEPTH, MAX_DEPTH);
    }
    if sized && style.math.depth != depth { resize(style, parent); }
}

#[cfg(test)]
#[path = "css_mathml_tests.rs"]
mod tests;
