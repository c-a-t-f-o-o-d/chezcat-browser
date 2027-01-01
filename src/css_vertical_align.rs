//! `vertical-align` and its parts: where a box stands in its line.
//! https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#transverse-alignment
use super::*;

/// Whether the first or the last line of a box gives its baselines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BaselineSource { #[default] Auto, First, Last }

/// The baseline that a box shares with its parent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AlignmentBaseline {
    #[default] Baseline, TextBottom, Alphabetic, Ideographic, Middle, Central, Mathematical, TextTop,
    /// The middle of the box on the baseline, as the attribute `align=middle`
    /// of a picture asks. No value of the property gives it.
    MiddleOnBaseline,
    /// Only `dominant-baseline` has this one.
    Hanging,
}

/// How far a box stands above that place, or the side of the line that it
/// follows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BaselineShift { Length(Length), Sub, Super, Top, Center, Bottom }

impl BaselineShift {
    pub(crate) const NONE: Self = Self::Length(Length::Px(0.0));

    fn named(word: &str) -> Option<Self> {
        Some(match word {
            "sub" => Self::Sub, "super" => Self::Super, "top" => Self::Top, "center" => Self::Center, "bottom" => Self::Bottom,
            _ => return None,
        })
    }

    fn read(value: &str) -> Option<Self> {
        Self::named(value).or_else(|| match box_spacing::length(value, true)? {
            Length::Auto | Length::Keyword(_) => None,
            length => Some(Self::Length(length)),
        })
    }
}

/// The baseline that boxes in a line share when they ask for none. `Baseline`
/// stands for `auto`, which is the alphabetic one in horizontal lines.
/// https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#dominant-baseline-property
const DOMINANT: &str = "dominant-baseline";

const NAMES: [&str; 5] = [DOMINANT, "vertical-align", "baseline-source", "alignment-baseline", "baseline-shift"];

pub(crate) const PARTS: &[&str] = &["baseline-source", "alignment-baseline", "baseline-shift"];

pub(crate) fn property(name: &str) -> bool { NAMES.contains(&name) }

fn source(word: &str) -> Option<BaselineSource> {
    Some(match word { "auto" => BaselineSource::Auto, "first" => BaselineSource::First, "last" => BaselineSource::Last, _ => return None })
}

fn baseline(word: &str) -> Option<AlignmentBaseline> {
    use AlignmentBaseline::*;
    Some(match word {
        "baseline" => Baseline, "text-bottom" => TextBottom, "alphabetic" => Alphabetic, "ideographic" => Ideographic,
        "middle" => Middle, "central" => Central, "mathematical" => Mathematical, "text-top" => TextTop,
        _ => return None,
    })
}

/// Old drawings have the two names with `edge`.
fn dominant(word: &str) -> Option<AlignmentBaseline> {
    match word {
        "auto" => Some(AlignmentBaseline::Baseline), "hanging" => Some(AlignmentBaseline::Hanging),
        "text-before-edge" => Some(AlignmentBaseline::TextTop), "text-after-edge" => Some(AlignmentBaseline::TextBottom),
        "baseline" => None,
        _ => baseline(word),
    }
}

type Parts = (BaselineSource, AlignmentBaseline, BaselineShift);

/// The shorthand: each part once, in any order. What is missing is reset.
fn whole(value: &str) -> Option<Parts> {
    let words = border_parts(value)?;
    if words.is_empty() || words.len() > 3 { return None; }
    let (mut from, mut line, mut shift) = (None, None, None);
    for word in words {
        let again = if word != "auto" && source(word).is_some() { from.replace(source(word)?).is_some() }
            else if let Some(found) = baseline(word) { line.replace(found).is_some() }
            else { shift.replace(BaselineShift::read(word)?).is_some() };
        if again { return None; }
    }
    Some((from.unwrap_or_default(), line.unwrap_or_default(), shift.unwrap_or(BaselineShift::NONE)))
}

pub(super) fn valid(name: &str, value: &str) -> bool {
    match name {
        "vertical-align" => whole(value).is_some(),
        "baseline-source" => source(value).is_some(),
        "alignment-baseline" => baseline(value).is_some(),
        DOMINANT => dominant(value).is_some(),
        _ => BaselineShift::read(value).is_some(),
    }
}

/// Take the parts that a name sets from another style, or their first values.
pub(super) fn reset(style: &mut Style, from: Option<&Style>, name: &str) {
    let all = name == "vertical-align";
    if name == DOMINANT { style.dominant_baseline = from.map_or(AlignmentBaseline::Baseline, |from| from.dominant_baseline); }
    if all || name == "baseline-source" { style.baseline_source = from.map_or(BaselineSource::Auto, |from| from.baseline_source); }
    if all || name == "alignment-baseline" { style.alignment_baseline = from.map_or(AlignmentBaseline::Baseline, |from| from.alignment_baseline); }
    if all || name == "baseline-shift" { style.baseline_shift = from.map_or(BaselineShift::NONE, |from| from.baseline_shift.clone()); }
}

/// Read a value in small letters that is no keyword of all properties.
pub(super) fn literal(style: &mut Style, name: &str, value: &str) -> bool {
    match name {
        "vertical-align" => whole(value).map(|parts| (style.baseline_source, style.alignment_baseline, style.baseline_shift) = parts),
        "baseline-source" => source(value).map(|value| style.baseline_source = value),
        "alignment-baseline" => baseline(value).map(|value| style.alignment_baseline = value),
        DOMINANT => dominant(value).map(|value| style.dominant_baseline = value),
        _ => BaselineShift::read(value).map(|value| style.baseline_shift = value),
    }.is_some()
}

/// Lengths of a font and of the window become pixels. A percentage waits for
/// the height of the line.
pub(super) fn computed<'a>(style: &mut Style, units: impl Into<glyph_units::Units<'a>>) {
    let BaselineShift::Length(length) = &style.baseline_shift else { return };
    if matches!(length, Length::Px(_) | Length::Percent(_)) { return; }
    let length = custom_properties::inherited_layout_length(sizing_math::resolve_viewport(length.clone(), units), style);
    style.baseline_shift = BaselineShift::Length(length);
}

fn number(value: f32) -> f32 { if value == 0.0 { 0.0 } else { value } }

impl AlignmentBaseline {
    pub(super) fn text(self) -> &'static str {
        use AlignmentBaseline::*;
        match self {
            Baseline => "baseline", TextBottom => "text-bottom", Alphabetic => "alphabetic", Ideographic => "ideographic",
            Middle | MiddleOnBaseline => "middle", Central => "central", Mathematical => "mathematical", TextTop => "text-top", Hanging => "hanging",
        }
    }
}

/// A computed length with the percentage that it still has.
pub(super) fn length_text(length: &Length) -> Option<String> {
    Some(match length {
        Length::Px(value) => format!("{}px", number(*value)),
        Length::Percent(value) => format!("{}%", number(*value)),
        Length::Calc(value) if value.coefficients[2..].iter().all(|part| *part == 0.0) => {
            let (pixels, percent) = (number(value.coefficients[0]), number(value.coefficients[1]));
            let sign = if pixels < 0.0 { '-' } else { '+' };
            format!("calc({percent}% {sign} {}px)", pixels.abs())
        }
        _ => return None,
    })
}

/// The value that scripts read. The shorthand leaves out what is at its first
/// value. Nothing, if a length is not known.
pub(super) fn text(name: &str, (from, line, shift, main): (BaselineSource, AlignmentBaseline, &BaselineShift, AlignmentBaseline)) -> Option<String> {
    if name == DOMINANT { return Some(if main == AlignmentBaseline::Baseline { "auto" } else { main.text() }.into()); }
    let source = match from { BaselineSource::Auto => "auto", BaselineSource::First => "first", BaselineSource::Last => "last" };
    let moved = match shift {
        BaselineShift::Sub => "sub".into(), BaselineShift::Super => "super".into(), BaselineShift::Top => "top".into(),
        BaselineShift::Center => "center".into(), BaselineShift::Bottom => "bottom".into(),
        BaselineShift::Length(length) => length_text(length)?,
    };
    Some(match name {
        "baseline-source" => source.into(),
        "alignment-baseline" => line.text().into(),
        "baseline-shift" => moved,
        _ => {
            let mut words = Vec::new();
            if from != BaselineSource::Auto { words.push(source); }
            if line != AlignmentBaseline::Baseline { words.push(line.text()); }
            if *shift != BaselineShift::NONE { words.push(&moved); }
            if words.is_empty() { "baseline".into() } else { words.join(" ") }
        }
    })
}

/// What the elements of HTML ask for without any attribute.
/// https://html.spec.whatwg.org/multipage/rendering.html
pub(super) fn elements(style: &mut Style, parent: &Style, doc: &Document, node: usize, tag: &str) {
    if doc.nodes[node].namespace != crate::html::Namespace::Html { return; }
    match tag {
        "sub" => style.baseline_shift = BaselineShift::Sub,
        "sup" => style.baseline_shift = BaselineShift::Super,
        "thead" | "tbody" | "tfoot" => style.alignment_baseline = AlignmentBaseline::Middle,
        "tr" | "td" | "th" => reset(style, Some(parent), "vertical-align"),
        _ => {}
    }
}

/// What their attributes ask for. These count as rules of the page.
pub(super) fn hints(style: &mut Style, doc: &Document, node: usize, tag: &str) {
    if doc.nodes[node].namespace != crate::html::Namespace::Html { return; }
    let word = |name: &str| doc.attr(node, name).map(|value| value.trim().to_ascii_lowercase());
    if matches!(tag, "thead" | "tbody" | "tfoot" | "tr" | "td" | "th") {
        let parts = match word("valign").as_deref() {
            Some("top") => (AlignmentBaseline::Baseline, BaselineShift::Top),
            Some("middle") => (AlignmentBaseline::Middle, BaselineShift::NONE),
            Some("bottom") => (AlignmentBaseline::Baseline, BaselineShift::Bottom),
            Some("baseline") => (AlignmentBaseline::Baseline, BaselineShift::NONE),
            _ => return,
        };
        (style.alignment_baseline, style.baseline_shift) = parts;
    }
    let picture = tag == "input" && word("type").as_deref() == Some("image");
    if picture || matches!(tag, "img" | "iframe" | "embed" | "object") {
        let parts = match word("align").as_deref() {
            Some("top") => (AlignmentBaseline::Baseline, BaselineShift::Top),
            Some("texttop") => (AlignmentBaseline::TextTop, BaselineShift::NONE),
            Some("absmiddle" | "abscenter") => (AlignmentBaseline::Middle, BaselineShift::NONE),
            Some("middle" | "center") => (AlignmentBaseline::MiddleOnBaseline, BaselineShift::NONE),
            Some("absbottom") => (AlignmentBaseline::Baseline, BaselineShift::Bottom),
            _ => return,
        };
        (style.alignment_baseline, style.baseline_shift) = parts;
    }
}
