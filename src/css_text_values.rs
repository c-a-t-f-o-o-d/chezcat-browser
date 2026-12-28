//! The represented alignment and whitespace modes share inherited defaults.
use super::*;
use custom_properties::{Budget, Variables};

pub(super) fn property(name: &str) -> bool {
    matches!(name, "text-align" | "unicode-bidi" | "white-space" | "white-space-collapse" | "text-wrap-mode" | "tab-size")
}

fn alignment(value: &str) -> Option<Align> {
    match value {
        "left" | "start" => Some(Align::Left),
        "center" => Some(Align::Center),
        "right" | "end" => Some(Align::Right),
        _ => None,
    }
}

fn whitespace(value: &str) -> Option<WhiteSpace> {
    let mut modes = [""; 2];
    let mut count = 0;
    let mut no_trim = false;
    for (index, part) in value.split_ascii_whitespace().enumerate() {
        if index >= 3 { return None; }
        if part == "none" {
            if no_trim { return None; }
            no_trim = true;
        } else {
            if count == modes.len() { return None; }
            modes[count] = part;
            count += 1;
        }
    }
    if count == 0 { return no_trim.then_some(WhiteSpace::Normal); }
    let first = modes[0];
    let second = (count == 2).then_some(modes[1]);
    if no_trim && matches!(first, "normal" | "pre" | "pre-wrap" | "pre-line") { return None; }
    match (first, second) {
        ("normal" | "collapse" | "wrap", None) => Some(WhiteSpace::Normal),
        ("nowrap", None) => Some(WhiteSpace::NoWrap),
        ("pre", None) => Some(WhiteSpace::Pre),
        ("pre-line" | "preserve-breaks", None) => Some(WhiteSpace::PreLine),
        ("pre-wrap" | "preserve", None) => Some(WhiteSpace::PreWrap),
        ("break-spaces", None) => Some(WhiteSpace::BreakSpaces),
        ("collapse", Some("wrap")) | ("wrap", Some("collapse")) => Some(WhiteSpace::Normal),
        ("collapse", Some("nowrap")) | ("nowrap", Some("collapse")) => Some(WhiteSpace::NoWrap),
        ("preserve", Some("wrap")) | ("wrap", Some("preserve")) => Some(WhiteSpace::PreWrap),
        ("preserve", Some("nowrap")) | ("nowrap", Some("preserve")) => Some(WhiteSpace::Pre),
        ("preserve-breaks", Some("wrap")) | ("wrap", Some("preserve-breaks")) => Some(WhiteSpace::PreLine),
        ("preserve-breaks", Some("nowrap")) | ("nowrap", Some("preserve-breaks")) => Some(WhiteSpace::PreLineNoWrap),
        ("break-spaces", Some("wrap")) | ("wrap", Some("break-spaces")) => Some(WhiteSpace::BreakSpaces),
        ("break-spaces", Some("nowrap")) | ("nowrap", Some("break-spaces")) => Some(WhiteSpace::BreakSpacesNoWrap),
        _ => None,
    }
}

// The represented combined states retain the independent wrapping component.
pub(super) fn collapse_name(space: WhiteSpace) -> &'static str {
    match space {
        WhiteSpace::Normal | WhiteSpace::NoWrap => "collapse",
        WhiteSpace::Pre | WhiteSpace::PreWrap => "preserve",
        WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap => "preserve-breaks",
        WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap => "break-spaces",
    }
}

fn collapse(space: WhiteSpace, value: &str) -> Option<WhiteSpace> {
    let nowrap = matches!(space, WhiteSpace::NoWrap | WhiteSpace::Pre |
        WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap);
    match (value, nowrap) {
        ("collapse", false) => Some(WhiteSpace::Normal),
        ("collapse", true) => Some(WhiteSpace::NoWrap),
        ("preserve", false) => Some(WhiteSpace::PreWrap),
        ("preserve", true) => Some(WhiteSpace::Pre),
        ("preserve-breaks", false) => Some(WhiteSpace::PreLine),
        ("preserve-breaks", true) => Some(WhiteSpace::PreLineNoWrap),
        ("break-spaces", false) => Some(WhiteSpace::BreakSpaces),
        ("break-spaces", true) => Some(WhiteSpace::BreakSpacesNoWrap),
        _ => None,
    }
}

pub(super) fn wrap_name(space: WhiteSpace) -> &'static str {
    if matches!(space, WhiteSpace::NoWrap | WhiteSpace::Pre |
        WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpacesNoWrap) { "nowrap" } else { "wrap" }
}

/// The spaces of one value with the wrapping of another.
pub(super) fn joined(spaces: WhiteSpace, wrapping: WhiteSpace) -> WhiteSpace {
    wrap(spaces, wrap_name(wrapping)).unwrap_or(spaces)
}

fn wrap(space: WhiteSpace, value: &str) -> Option<WhiteSpace> {
    let seed = match value {
        "wrap" => WhiteSpace::Normal,
        "nowrap" => WhiteSpace::NoWrap,
        _ => return None,
    };
    collapse(seed, collapse_name(space))
}

fn tab_size(value: &str) -> Option<TabSize> {
    // Vertical tab is not CSS whitespace, including inside arithmetic.
    if value.bytes().any(|byte| byte == 0x0b) { return None; }
    if value.starts_with("calc(") { return sizing_math::tab_size(value); }
    if value.bytes().any(|byte| byte.is_ascii_whitespace()) { return None; }
    let (number, unit) = syntax::number(value)?;
    let number = number as f32;
    if number < 0.0 { return None; }
    if unit.is_empty() { return Some(TabSize::Spaces(number)); }
    let physical = match unit {
        "in" => Some(96.0), "cm" => Some(96.0 / 2.54),
        "mm" => Some(96.0 / 25.4), "q" => Some(96.0 / 101.6),
        _ => None,
    };
    if let Some(factor) = physical {
        // Reuse native literal admission before the fixed absolute-unit scale,
        // as for the existing point/pica conversions. No new length producer.
        let Length::Px(admitted) = length_with_unit(number, "px")? else { return None; };
        return Some(TabSize::Length(Length::Px(admitted * factor)));
    }
    let length = box_spacing::length(value, false)?;
    (!length.has_percentage()).then_some(TabSize::Length(length))
}

pub(super) fn valid(name: &str, source: &str) -> bool {
    let source = if matches!(name, "white-space" | "white-space-collapse" | "text-wrap-mode" | "tab-size") { easing_trim(source) } else { source.trim() };
    let value = source.to_ascii_lowercase();
    if matches!(value.as_str(), "inherit" | "initial" | "unset") { return true; }
    match name {
        "text-align" => alignment(&value).is_some(),
        "unicode-bidi" => DirectionScope::named(&value).is_some(),
        "white-space" => whitespace(&value).is_some(),
        "white-space-collapse" => collapse(WhiteSpace::Normal, &value).is_some(),
        "text-wrap-mode" => wrap(WhiteSpace::Normal, &value).is_some(),
        "tab-size" => tab_size(&value).is_some(),
        _ => false,
    }
}

fn reset(style: &mut Style, parent: Option<&Style>, name: &str) {
    match name {
        "text-align" => {
            style.align = parent.map_or(Align::Left, |parent| parent.align);
            style.legacy_align = parent.and_then(|parent| parent.legacy_align);
            style.align_end = parent.map_or(Some(false), |parent| parent.align_end);
        }
        "unicode-bidi" => style.direction_scope = DirectionScope::Normal,
        "white-space" => style.white_space = parent.map_or(WhiteSpace::Normal, |parent| parent.white_space),
        "white-space-collapse" => {
            let inherited = parent.map_or("collapse", |parent| collapse_name(parent.white_space));
            if let Some(space) = collapse(style.white_space, inherited) { style.white_space = space; }
        }
        "text-wrap-mode" => {
            let inherited = parent.map_or("wrap", |parent| wrap_name(parent.white_space));
            if let Some(space) = wrap(style.white_space, inherited) { style.white_space = space; }
        }
        "tab-size" => {style.tab_size = parent.map_or(TabSize::Spaces(8.0), |parent| parent.tab_size);style.tab_size_known=parent.is_none_or(|parent|parent.tab_size_known);},
        _ => {}
    }
}

pub(super) fn literal(style: &mut Style, parent: Option<&Style>, name: &str, value: &str) -> bool {
    if name == "unicode-bidi" && value == "inherit" {
        style.direction_scope = parent.map_or(DirectionScope::Normal, |parent| parent.direction_scope);
        return true;
    }
    if matches!(value, "inherit" | "initial" | "unset") {
        reset(style, if value == "initial" { None } else { parent }, name);
        return true;
    }
    match name {
        "text-align" => alignment(value).is_some_and(|align| {
            style.align = align;
            style.legacy_align = None;
            style.align_end = match value { "start" => Some(false), "end" => Some(true), _ => None };
            true
        }),
        "unicode-bidi" => DirectionScope::named(value).is_some_and(|scope| {
            style.direction_scope = scope;
            true
        }),
        "tab-size" => tab_size(value).is_some_and(|size| { style.tab_size = size; style.tab_size_known=true; true }),
        "text-wrap-mode" => wrap(style.white_space, value).is_some_and(|space| {
            style.white_space = space;
            true
        }),
        "white-space-collapse" => collapse(style.white_space, value).is_some_and(|space| {
            style.white_space = space;
            true
        }),
        "white-space" => whitespace(value).is_some_and(|space| {
            style.white_space = space;
            true
        }),
        _ => false,
    }
}

fn parser_storage(source: &str, budget: &mut Budget) -> Result<(), ()> {
    // Reserve scan/token/String storage before token detection or lowercasing,
    // including expanded values whose size can exceed their short reference.
    budget.work(source.len().max(1).div_ceil(64).saturating_mul(512))?;
    budget.copy(source.len().saturating_mul(64))
}

/// Invalid substituted winners inherit; malformed literals preserve prior values.
/// A resource refusal must remain distinguishable from either kind of invalidity.
pub(super) fn apply(style: &mut Style, parent: &Style, declaration: &Declaration,
    variables: &Variables, budget: &mut Budget, has_element_parent: bool) -> Result<bool, ()> {
    let name = declaration.name.as_str();
    let parent = has_element_parent.then_some(parent);
    parser_storage(&declaration.value, budget)?;
    let variable = custom_properties::has_var(&declaration.value);
    let substituted;
    let source = if variable {
        substituted = match variables.substitute(&declaration.value, budget) {
            Ok(Some(value)) => value,
            Ok(None) => { reset(style, parent, name); return Ok(true); }
            Err(()) => {
                let (_, _, work_refused, copy_refused) = budget.usage();
                if work_refused || copy_refused { return Err(()); }
                reset(style, parent, name);
                if name=="tab-size" {style.tab_size_known=false;}
                return Ok(true);
            }
        };
        parser_storage(&substituted, budget)?;
        substituted.as_str()
    } else { declaration.value.as_str() };
    let source = if matches!(name, "white-space" | "white-space-collapse" | "text-wrap-mode" | "tab-size") { easing_trim(source) } else { source.trim() };
    let value = source.to_ascii_lowercase();
    if name == "tab-size" && value.starts_with("calc(") {
        let (work, copies) = sizing_math::cost(&value);
        budget.work(work)?;
        budget.copy(copies)?;
    }
    let accepted = literal(style, parent, name, &value);
    if !accepted && variable {
        reset(style, parent, name);
        Ok(true)
    } else { Ok(accepted) }
}
