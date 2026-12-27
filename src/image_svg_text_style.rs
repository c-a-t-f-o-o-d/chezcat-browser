//! Inherited font and text properties for SVG text content.
use super::*;
use crate::fonts::{Slant, Wanted, USUAL_ANGLE};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Anchor {
    Start,
    Middle,
    End,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Baseline {
    /// Alphabetic in horizontal text and central in vertical text.
    Auto,
    Alphabetic,
    Middle,
    Central,
    Hanging,
    Mathematical,
    Before,
    After,
}
/// Upward baseline movement, resolved with the font size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shift {
    None,
    Sub,
    Super,
    Length(f64),
}

/// Where lines run. Sideways text turns every character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Flow {
    Horizontal,
    Vertical,
    SidewaysRight,
    /// Turned to the left, from the bottom to the top.
    SidewaysLeft,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Orientation {
    /// Upright in scripts that are written downward, and turned in others.
    Mixed,
    Upright,
    Sideways,
}
/// The effect of an element on the order of its characters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Order {
    Normal,
    Embed,
    Isolate,
    Override,
    IsolateOverride,
    Plaintext,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TextStyle {
    pub(super) families: Vec<String>,
    pub(super) wanted: Wanted,
    pub(super) settings: Option<Arc<crate::css::FontSettings>>,
    pub(super) anchor: Anchor,
    pub(super) letter: f64,
    pub(super) word: f64,
    pub(super) dominant: Baseline,
    pub(super) preserve: bool,
    pub(super) flow: Flow,
    pub(super) orientation: Orientation,
    pub(super) rtl: bool,
    // These do not inherit. Layout combines them along the element tree.
    pub(super) order: Order,
    pub(super) alignment: Option<Baseline>,
    pub(super) shift: Shift,
    pub(super) underline: bool,
    pub(super) overline: bool,
    pub(super) through: bool,
}
impl Default for TextStyle {
    fn default() -> Self {
        Self {
            families: Vec::new(),
            wanted: Wanted::new(400, false),
            settings: None,
            anchor: Anchor::Start,
            letter: 0.,
            word: 0.,
            dominant: Baseline::Auto,
            preserve: false,
            flow: Flow::Horizontal,
            orientation: Orientation::Mixed,
            rtl: false,
            order: Order::Normal,
            alignment: None,
            shift: Shift::None,
            underline: false,
            overline: false,
            through: false,
        }
    }
}

impl ComputedValues {
    /// Text values from the page around the outermost element.
    pub(crate) fn set_text(&mut self, families: &[String], wanted: Wanted, settings: Option<Arc<crate::css::FontSettings>>, [letter, word]: [f64; 2], preserve: bool, rtl: bool) {
        self.text = Some(Arc::new(TextStyle { families: families.to_vec(), wanted, settings, letter, word, preserve, rtl, ..TextStyle::default() }));
    }
    /// Copied definitions keep the page values of their original image.
    pub(crate) fn share_text(&mut self, parent: Option<&Self>) {
        self.text = parent.and_then(|parent| parent.text.clone());
    }
    pub(super) fn text_record(&self) -> Option<(usize, usize)> {
        self.text.as_ref().map(|text| {
            let names = text.families.iter().map(|name| name.capacity() + std::mem::size_of::<String>()).sum::<usize>();
            let settings = text.settings.as_ref().map_or(0, |settings| std::mem::size_of_val(&**settings) + settings.bytes());
            (Arc::as_ptr(text) as usize, std::mem::size_of::<TextStyle>() + 2 * std::mem::size_of::<usize>() + names + settings)
        })
    }
}

impl TextStyle {
    /// Start an element from its parent's values.
    pub(super) fn child(text: &Arc<Self>) -> Arc<Self> {
        let initial = Self::default();
        if text.order == Order::Normal && text.alignment.is_none() && text.shift == Shift::None && !(text.underline || text.overline || text.through) {
            return text.clone();
        }
        Arc::new(Self {
            order: initial.order,
            alignment: initial.alignment,
            shift: initial.shift,
            underline: false,
            overline: false,
            through: false,
            ..(**text).clone()
        })
    }
    fn copy(&mut self, from: &Self, key: &str) {
        match key {
            "font-family" => self.families = from.families.clone(),
            "font-weight" => self.wanted.weight = from.wanted.weight,
            "font-style" => self.wanted.slant = from.wanted.slant,
            "font-width" | "font-stretch" => self.wanted.width = from.wanted.width,
            "font-synthesis" => self.wanted.synthesis = from.wanted.synthesis,
            "font-synthesis-weight" => self.wanted.synthesis.weight = from.wanted.synthesis.weight,
            "font-synthesis-style" => self.wanted.synthesis.style = from.wanted.synthesis.style,
            "font" => {
                self.families = from.families.clone();
                self.wanted = Wanted { synthesis: self.wanted.synthesis, ..from.wanted };
                self.settings = from.settings.clone();
            }
            _ if crate::css::font_settings::property(key) => { crate::css::font_settings::apply(&mut self.settings, Some(&from.settings), key, ""); }
            "text-anchor" => self.anchor = from.anchor,
            "letter-spacing" => self.letter = from.letter,
            "word-spacing" => self.word = from.word,
            "dominant-baseline" => self.dominant = from.dominant,
            "white-space" | "xml:space" => self.preserve = from.preserve,
            "writing-mode" => self.flow = from.flow,
            "text-orientation" | "glyph-orientation-vertical" => self.orientation = from.orientation,
            "unicode-bidi" => self.order = from.order,
            "direction" => self.rtl = from.rtl,
            "alignment-baseline" => self.alignment = from.alignment,
            "baseline-shift" => self.shift = from.shift,
            _ => {
                self.underline = from.underline;
                self.overline = from.overline;
                self.through = from.through;
            }
        }
    }
}

fn property(key: &str) -> bool {
    matches!(
        key,
        "font-family" | "font-weight" | "font-style" | "font-width" | "font-stretch" | "font-synthesis" | "font-synthesis-weight"
            | "font-synthesis-style" | "font" | "text-anchor" | "letter-spacing" | "word-spacing"
            | "dominant-baseline" | "white-space" | "xml:space" | "writing-mode" | "text-orientation"
            | "glyph-orientation-vertical" | "unicode-bidi" | "direction" | "alignment-baseline"
            | "baseline-shift" | "text-decoration" | "text-decoration-line"
    ) || crate::css::font_settings::property(key)
}

/// Comma-separated family names. Quoted names keep their spacing.
fn families(text: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    loop {
        let name = if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) {
            let end = rest[1..].find(quote)?;
            let name = rest[1..1 + end].to_owned();
            rest = rest[end + 2..].trim_start();
            if !(rest.is_empty() || rest.starts_with(',')) {
                return None;
            }
            name
        } else {
            let end = rest.find(',').unwrap_or(rest.len());
            let name = rest[..end].split_ascii_whitespace().collect::<Vec<_>>().join(" ");
            rest = &rest[end..];
            if name.contains(['"', '\'', '(', ')', '/', ';']) || name.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            name
        };
        if name.is_empty() || name.len() > 256 || out.len() >= 32 {
            return None;
        }
        out.push(name);
        match rest.strip_prefix(',') {
            Some(next) => rest = next.trim_start(),
            None => return Some(out),
        }
    }
}

fn weight(text: &str, parent: u16) -> Option<u16> {
    Some(match text {
        "normal" => 400,
        "bold" => 700,
        // CSS Fonts relative weights.
        "bolder" => match parent {
            0..350 => 400,
            350..550 => 700,
            _ => parent.max(900),
        },
        "lighter" => match parent {
            0..100 => parent,
            100..550 => 100,
            550..750 => 400,
            _ => 700,
        },
        _ => {
            let value: f64 = text.parse().ok()?;
            (text.starts_with(|c: char| c.is_ascii_digit()) && (1. ..=1000.).contains(&value)).then_some(value as u16)?
        }
    })
}

fn shorthand(style: &mut Style, parent: &Style, value: &str) -> ImageResult<bool> {
    let mut text = TextStyle { ..(*style.text).clone() };
    text.wanted = Wanted { synthesis: text.wanted.synthesis, ..Wanted::new(400, false) };
    text.settings = None;
    let mut rest = value;
    let size = loop {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = rest[..end].to_ascii_lowercase();
        rest = &rest[end..];
        match word.as_str() {
            "" => return Ok(false),
            "italic" => text.wanted.slant = Slant::Italic,
            "oblique" => {
                let (angle, end) = crate::css::font_shorthand_angle(rest).unwrap_or((USUAL_ANGLE, 0));
                text.wanted.slant = Slant::Oblique(angle);
                rest = &rest[end..];
            }
            "normal" => {}
            "small-caps" if text.settings.is_none() => { crate::css::font_settings::apply(&mut text.settings, None, "font-variant-caps", "small-caps"); }
            word if word.ends_with("ed") && crate::css::font_width(word).is_some() => text.wanted.width = crate::css::font_width(word).unwrap_or(1000),
            word => match weight(word, parent.text.wanted.weight) {
                Some(value) => text.wanted.weight = value,
                None => break word.to_owned(),
            },
        }
    };
    rest = rest.trim_start();
    let size = match size.split_once('/') {
        // A separated line height follows its slash as another word.
        Some((size, line)) => {
            if line.is_empty() {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                rest = &rest[end..];
            }
            size.to_owned()
        }
        None => {
            if let Some(line) = rest.strip_prefix('/') {
                let line = line.trim_start();
                rest = &line[line.find(char::is_whitespace).unwrap_or(line.len())..];
            }
            size
        }
    };
    let Some(families) = families(rest) else {
        return Ok(false);
    };
    let Some(size) = geometry::computed_font_size(&size, parent, true)? else {
        return Ok(false);
    };
    text.families = families;
    style.font_size = size;
    style.text = Arc::new(text);
    Ok(true)
}

/// Apply a text property. None means that the key is not one.
pub(super) fn apply(style: &mut Style, parent: &Style, key: &str, value: &str) -> Option<ImageResult<bool>> {
    property(key).then(|| set(style, parent, key, value.trim()))
}

fn set(style: &mut Style, parent: &Style, key: &str, value: &str) -> ImageResult<bool> {
    let lower = value.to_ascii_lowercase();
    let inherits = !matches!(key, "unicode-bidi" | "alignment-baseline" | "baseline-shift" | "text-decoration" | "text-decoration-line");
    match lower.as_str() {
        "inherit" | "unset" | "revert" if lower == "inherit" || inherits => {
            Arc::make_mut(&mut style.text).copy(&parent.text, key);
            if key == "font" {
                style.font_size = parent.font_size;
            }
            return Ok(true);
        }
        "initial" | "unset" | "revert" => {
            Arc::make_mut(&mut style.text).copy(&TextStyle::default(), key);
            if key == "font" {
                style.font_size = 16.;
            }
            return Ok(true);
        }
        _ => {}
    }
    if key == "font" {
        return shorthand(style, parent, value);
    }
    let units = style.units();
    let spacing = |text: &str| match text {
        "normal" => Ok(Some(0.)),
        _ => presentation::length(text, units.font, units),
    };
    let baseline = |text: &str| {
        Some(match text {
            "auto" | "use-script" | "no-change" | "reset-size" => Baseline::Auto,
            "alphabetic" | "baseline" => Baseline::Alphabetic,
            "middle" => Baseline::Middle,
            "central" => Baseline::Central,
            "hanging" => Baseline::Hanging,
            "mathematical" => Baseline::Mathematical,
            "before-edge" | "text-before-edge" | "text-top" | "top" => Baseline::Before,
            "after-edge" | "text-after-edge" | "text-bottom" | "bottom" | "ideographic" => Baseline::After,
            _ => return None,
        })
    };
    let mut text = (*style.text).clone();
    macro_rules! assign {
        ($($field:ident).+, $value:expr) => {
            match $value {
                Some(value) => text.$($field).+ = value,
                None => return Ok(false),
            }
        };
    }
    match key {
        "font-family" => assign!(families, families(value)),
        "font-weight" => assign!(wanted.weight, weight(&lower, parent.text.wanted.weight)),
        "font-style" => assign!(wanted.slant, crate::css::font_slant(&lower)),
        "font-width" | "font-stretch" => assign!(wanted.width, crate::css::font_width(&lower)),
        _ if crate::css::font_settings::property(key) => if !crate::css::font_settings::apply(&mut text.settings, None, key, value) { return Ok(false); },
        "font-synthesis" => assign!(wanted.synthesis, crate::css::font_synthesis(&lower)),
        "font-synthesis-weight" => assign!(wanted.synthesis.weight, match lower.as_str() { "auto" => Some(true), "none" => Some(false), _ => None }),
        "font-synthesis-style" => assign!(wanted.synthesis.style, crate::css::font_synthesis_style(&lower)),
        "text-anchor" => assign!(anchor, match lower.as_str() {
            "start" => Some(Anchor::Start),
            "middle" => Some(Anchor::Middle),
            "end" => Some(Anchor::End),
            _ => None,
        }),
        "letter-spacing" => assign!(letter, spacing(&lower)?),
        "word-spacing" => assign!(word, spacing(&lower)?),
        "dominant-baseline" => assign!(dominant, baseline(&lower)),
        "alignment-baseline" => assign!(alignment, match lower.as_str() {
            "auto" | "baseline" => Some(None),
            value => baseline(value).map(Some),
        }),
        "baseline-shift" => assign!(shift, match lower.as_str() {
            "baseline" => Some(Shift::None),
            "sub" => Some(Shift::Sub),
            "super" => Some(Shift::Super),
            value => presentation::length(value, units.font, units)?.map(Shift::Length),
        }),
        "white-space" => assign!(preserve, match lower.as_str() {
            "normal" | "nowrap" | "pre-line" => Some(false),
            "pre" | "pre-wrap" | "break-spaces" => Some(true),
            _ => None,
        }),
        "xml:space" => assign!(preserve, match value {
            "default" => Some(false),
            "preserve" => Some(true),
            _ => None,
        }),
        "writing-mode" => assign!(flow, match lower.as_str() {
            "horizontal-tb" | "lr" | "lr-tb" | "rl" | "rl-tb" => Some(Flow::Horizontal),
            "vertical-rl" | "vertical-lr" | "tb" | "tb-rl" => Some(Flow::Vertical),
            "sideways-rl" => Some(Flow::SidewaysRight),
            "sideways-lr" => Some(Flow::SidewaysLeft),
            _ => None,
        }),
        "text-orientation" => assign!(orientation, match lower.as_str() {
            "mixed" => Some(Orientation::Mixed),
            "upright" => Some(Orientation::Upright),
            "sideways" | "sideways-right" => Some(Orientation::Sideways),
            _ => None,
        }),
        "glyph-orientation-vertical" => assign!(orientation, match lower.as_str() {
            "auto" => Some(Orientation::Mixed),
            "0" | "0deg" => Some(Orientation::Upright),
            "90" | "90deg" => Some(Orientation::Sideways),
            _ => None,
        }),
        "unicode-bidi" => assign!(order, match lower.as_str() {
            "normal" => Some(Order::Normal),
            "embed" => Some(Order::Embed),
            "isolate" => Some(Order::Isolate),
            "bidi-override" => Some(Order::Override),
            "isolate-override" => Some(Order::IsolateOverride),
            "plaintext" => Some(Order::Plaintext),
            _ => None,
        }),
        "direction" => assign!(rtl, match lower.as_str() {
            "ltr" => Some(false),
            "rtl" => Some(true),
            _ => None,
        }),
        _ => {
            // Decoration colors and line styles in the shorthand paint as a
            // solid line with the text's own paint.
            let has = |line: &str| lower.split_ascii_whitespace().any(|word| word == line);
            if !["none", "underline", "overline", "line-through"].into_iter().any(has) {
                return Ok(false);
            }
            text.underline = has("underline");
            text.overline = has("overline");
            text.through = has("line-through");
        }
    }
    style.text = Arc::new(text);
    Ok(true)
}
