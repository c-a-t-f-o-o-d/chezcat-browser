//! Content and element visibility and HTML pointer eligibility in the ordered cascade.
use super::*;
pub(super) fn property(name: &str) -> bool {
    matches!(name, "visibility" | "pointer-events" | "content-visibility")
}
/// What a pointer over an element can hit. An HTML box only distinguishes
/// `none` from every other value.
/// https://www.w3.org/TR/SVG2/interact.html#PointerEventsProperty
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PointerEvents {
    #[default]
    Auto,
    BoundingBox,
    VisiblePainted,
    VisibleFill,
    VisibleStroke,
    Visible,
    Painted,
    Fill,
    Stroke,
    All,
    None,
}
impl PointerEvents {
    // CSSOM serializes keywords in lower case.
    const VALUES: [(Self, &'static str); 11] = [
        (Self::Auto, "auto"),
        (Self::BoundingBox, "bounding-box"),
        (Self::VisiblePainted, "visiblepainted"),
        (Self::VisibleFill, "visiblefill"),
        (Self::VisibleStroke, "visiblestroke"),
        (Self::Visible, "visible"),
        (Self::Painted, "painted"),
        (Self::Fill, "fill"),
        (Self::Stroke, "stroke"),
        (Self::All, "all"),
        (Self::None, "none"),
    ];
    pub(crate) fn text(self) -> &'static str {
        Self::VALUES.iter().find(|(value, _)| *value == self).map_or("auto", |(_, text)| text)
    }
    pub(crate) fn parse(value: &str, parent: Self) -> Option<Self> {
        match value {
            _ if ["inherit", "unset", "revert", "revert-layer"].iter().any(|word| value.eq_ignore_ascii_case(word)) => Some(parent),
            _ if value.eq_ignore_ascii_case("initial") => Some(Self::Auto),
            _ => Self::VALUES.iter().find(|(_, text)| text.eq_ignore_ascii_case(value)).map(|(found, _)| *found),
        }
    }
}
fn literal(name: &str, value: &str, parent: bool, initial_hidden: bool) -> Option<bool> {
    if name == "content-visibility" {
        return match value {
            "hidden" => Some(true),
            "visible" | "initial" | "unset" => Some(false),
            "inherit" => Some(parent),
            "revert" | "revert-layer" => Some(initial_hidden),
            _ => None,
        };
    }
    match value {
        "inherit" | "unset" | "revert" | "revert-layer" => return Some(parent),
        "initial" => return Some(true),
        _ => {}
    }
    match (name, value) {
        ("visibility", "visible") => Some(true),
        ("visibility", "hidden") => Some(false),
        _ => None,
    }
}
/// An SVG presentation attribute, which every style rule overrides.
pub(super) fn presentation(style: &mut Style, parent: &Style, doc: &Document, node: usize) {
    if doc.nodes[node].namespace != crate::html::Namespace::Svg {
        return;
    }
    if let Some(value) = doc.attr(node, "pointer-events").and_then(|value| PointerEvents::parse(value.trim_ascii(), parent.pointer_events)) {
        style.pointer_events = value;
    }
}
pub(super) fn valid(name: &str, source: &str) -> bool {
    let value = source.trim_ascii().to_ascii_lowercase();
    (if name == "pointer-events" { PointerEvents::parse(&value, PointerEvents::Auto).is_some() }
        else { literal(name, &value, true, false).is_some() })
        || custom_properties::has_var(source) && custom_properties::valid_syntax(source)
}
pub(super) fn apply(
    style: &mut Style,
    parent: &Style,
    decl: &Declaration,
    inline: bool,
    initial_hidden: bool,
    sheet: &mut ([bool; 2], PointerEvents),
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> bool {
    if !property(&decl.name) {
        return false;
    }
    let (index, inherited, unset) = match decl.name.as_str() {
        "visibility" => (0, parent.visible, parent.visible),
        _ => (1, parent.skip_contents, false),
    };
    let substituted = custom_properties::has_var(&decl.value);
    let text;
    let source = if substituted {
        match variables.substitute(&decl.value, budget) {
            Ok(Some(value)) => {
                text = value;
                text.as_str()
            }
            _ => "unset",
        }
    } else {
        decl.value.as_str()
    };
    let value = source.trim_ascii().to_ascii_lowercase();
    if decl.name == "pointer-events" {
        let result = if inline && value == "revert-layer" {
            Some(sheet.1)
        } else {
            PointerEvents::parse(&value, parent.pointer_events).or_else(|| substituted.then_some(parent.pointer_events))
        };
        if let Some(value) = result {
            style.pointer_events = value;
            if !inline {
                sheet.1 = value;
            }
        }
        return true;
    }
    let result = if inline && value == "revert-layer" {
        Some(sheet.0[index])
    } else {
        literal(&decl.name, &value, inherited, initial_hidden).or_else(|| substituted.then_some(unset))
    };
    if let Some(value) = result {
        match index {
            0 => style.visible = value,
            _ => style.skip_contents = value,
        }
        if !inline {
            sheet.0[index] = value;
        }
    }
    true
}
