//! Content and element visibility and HTML pointer eligibility in the ordered cascade.
use super::*;
pub(super) fn property(name: &str) -> bool {
    matches!(name, "visibility" | "pointer-events" | "content-visibility")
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
        ("visibility", "visible") | ("pointer-events", "auto") => Some(true),
        ("visibility", "hidden") | ("pointer-events", "none") => Some(false),
        _ => None,
    }
}
pub(super) fn valid(name: &str, source: &str) -> bool {
    let value = source.trim_ascii().to_ascii_lowercase();
    literal(name, &value, true, false).is_some()
        || custom_properties::has_var(source) && custom_properties::valid_syntax(source)
}
pub(super) fn apply(
    style: &mut Style,
    parent: &Style,
    decl: &Declaration,
    inline: bool,
    initial_hidden: bool,
    sheet: &mut [bool; 3],
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> bool {
    if !property(&decl.name) {
        return false;
    }
    let (index, inherited, unset) = match decl.name.as_str() {
        "visibility" => (0, parent.visible, parent.visible),
        "pointer-events" => (1, parent.pointer_events, parent.pointer_events),
        _ => (2, parent.skip_contents, false),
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
    let result = if inline && value == "revert-layer" {
        Some(sheet[index])
    } else {
        literal(&decl.name, &value, inherited, initial_hidden).or_else(|| substituted.then_some(unset))
    };
    if let Some(value) = result {
        match index {
            0 => style.visible = value,
            1 => style.pointer_events = value,
            _ => style.skip_contents = value,
        }
        if !inline {
            sheet[index] = value;
        }
    }
    true
}
