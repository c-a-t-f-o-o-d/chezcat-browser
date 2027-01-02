//! The represented alignment and whitespace modes share inherited defaults.
use super::*;
use custom_properties::{Budget, Variables};

pub(super) fn property(name: &str) -> bool {
    matches!(name, "unicode-bidi" | "white-space" | "white-space-collapse" | "white-space-trim" | "text-wrap-mode" | "tab-size")
        || vertical_align::property(name) || text_align::property(name) || name == HANGING_PUNCTUATION || ruby::property(name) || initial_letter::property(name) || text_decoration::property(name) || text_emphasis::property(name) || name == text_shadow::NAME || counters::property(name) || name == text_overflow::NAME || generated_content::property(name) || list_style::property(name)
}

/// The parts of a value of `white-space`. Those that are missing have their
/// initial value.
fn whitespace(value: &str) -> Option<(WhiteSpace, SpaceTrim)> {
    let mode = match value {
        "normal" => Some(WhiteSpace::Normal),
        "pre" => Some(WhiteSpace::Pre),
        "pre-line" => Some(WhiteSpace::PreLine),
        "pre-wrap" => Some(WhiteSpace::PreWrap),
        _ => None,
    };
    if let Some(mode) = mode { return Some((mode, SpaceTrim::NONE)); }
    let (mut spaces, mut wrapping, mut trim) = (None, None, None);
    let mut words = value.split_ascii_whitespace().peekable();
    while let Some(word) = words.next() {
        if SpaceTrim::keyword(word) {
            if trim.is_some() { return None; }
            let mut names = vec![word];
            while let Some(word) = words.next_if(|word| SpaceTrim::keyword(word)) {
                if names.len() == 3 { return None; }
                names.push(word);
            }
            trim = Some(SpaceTrim::read(names.into_iter())?);
        } else if let Some(mode) = collapse(WhiteSpace::Normal, word) {
            if spaces.replace(mode).is_some() { return None; }
        } else {
            if wrapping.is_some() { return None; }
            wrapping = Some(wrap(WhiteSpace::Normal, word)?);
        }
    }
    if spaces.is_none() && wrapping.is_none() && trim.is_none() { return None; }
    Some((joined(spaces.unwrap_or(WhiteSpace::Normal), wrapping.unwrap_or(WhiteSpace::Normal)), trim.unwrap_or(SpaceTrim::NONE)))
}

/// The shortest value of `white-space` for its parts.
pub(super) fn whitespace_text(space: WhiteSpace, trim: SpaceTrim) -> String {
    use WhiteSpace::*;
    let name = match space {
        Normal => "normal", NoWrap => "nowrap", Pre => "pre", PreWrap => "pre-wrap",
        PreLine => "pre-line", PreLineNoWrap => "preserve-breaks nowrap",
        BreakSpaces => "break-spaces", BreakSpacesNoWrap => "break-spaces nowrap",
    };
    if trim == SpaceTrim::NONE { return name.into(); }
    let parts = [(collapse_name(space), "collapse"), (wrap_name(space), "wrap")];
    let mut words: Vec<&str> = parts.iter().filter(|(name, initial)| name != initial).map(|(name, _)| *name).collect();
    let trim = trim.text();
    words.push(&trim);
    words.join(" ")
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
    if math::starts(value) { return sizing_math::tab_size(value); }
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
    let source = if matches!(name, "white-space" | "white-space-collapse" | "white-space-trim" | "text-wrap-mode" | "tab-size") { easing_trim(source) } else { source.trim() };
    let value = source.to_ascii_lowercase();
    if matches!(value.as_str(), "inherit" | "initial" | "unset") { return true; }
    match name {
        // The letters of a string stay as they are.
        name if text_emphasis::property(name) => text_emphasis::valid(name, source),
        text_overflow::NAME => text_overflow::read(source).is_some(),
        name if generated_content::property(name) => generated_content::valid(name, source),
        name if counters::property(name) => counters::valid(name, source),
        name if list_style::property(name) => list_style::valid(name, source),
        name if text_align::property(name) => text_align::valid(name, &value),
        HANGING_PUNCTUATION => HangingPunctuation::read(&value).is_some(),
        text_shadow::NAME => text_shadow::read(&value).is_some(),
        name if ruby::property(name) => ruby::Ruby::default().set(name, &value),
        name if initial_letter::property(name) => initial_letter::InitialLetter::default().set(name, &value),
        name if text_decoration::property(name) => text_decoration::valid(name, &value),
        "unicode-bidi" => DirectionScope::named(&value).is_some(),
        "white-space" => whitespace(&value).is_some(),
        "white-space-collapse" => collapse(WhiteSpace::Normal, &value).is_some(),
        "white-space-trim" => SpaceTrim::read(value.split_ascii_whitespace()).is_some(),
        "text-wrap-mode" => wrap(WhiteSpace::Normal, &value).is_some(),
        "tab-size" => tab_size(&value).is_some(),
        name => vertical_align::property(name) && vertical_align::valid(name, &value),
    }
}

fn reset(style: &mut Style, parent: Option<&Style>, name: &str) {
    match name {
        name if text_align::property(name) => text_align::reset(style, parent, name),
        name if ruby::property(name) => style.ruby.take(name, &parent.map_or_else(ruby::Ruby::default, |parent| parent.ruby)),
        // Only the lines are not inherited, and `inherit` has its own branch.
        "initial-letter" => style.initial.lines = None,
        name if initial_letter::property(name) => style.initial.take(name, &parent.map(|parent| parent.initial.clone()).unwrap_or_default()),
        name if text_decoration::property(name) => text_decoration::reset(style, parent, name, false),
        name if text_emphasis::property(name) => text_emphasis::take(&mut style.emphasis, parent.and_then(|parent| parent.emphasis.as_deref()), name),
        text_shadow::NAME => style.shadows = parent.and_then(|parent| parent.shadows.clone()),
        text_overflow::NAME => style.line_ends = None,
        name if generated_content::property(name) => generated_content::reset(style, parent, name),
        name if counters::property(name) => counters::take(&mut style.counters, None, name),
        name if list_style::property(name) => list_style::reset(style, parent, name),
        HANGING_PUNCTUATION => style.hanging = parent.map_or(HangingPunctuation::NONE, |parent| parent.hanging),
        "unicode-bidi" => style.direction_scope = DirectionScope::Normal,
        "white-space" => {
            style.white_space = parent.map_or(WhiteSpace::Normal, |parent| parent.white_space);
            style.white_space_trim = SpaceTrim::NONE;
        }
        "white-space-trim" => style.white_space_trim = SpaceTrim::NONE,
        "white-space-collapse" => {
            let inherited = parent.map_or("collapse", |parent| collapse_name(parent.white_space));
            if let Some(space) = collapse(style.white_space, inherited) { style.white_space = space; }
        }
        "text-wrap-mode" => {
            let inherited = parent.map_or("wrap", |parent| wrap_name(parent.white_space));
            if let Some(space) = wrap(style.white_space, inherited) { style.white_space = space; }
        }
        "tab-size" => {style.tab_size = parent.map_or(TabSize::Spaces(8.0), |parent| parent.tab_size.clone());style.tab_size_known=parent.is_none_or(|parent|parent.tab_size_known);},
        name if vertical_align::property(name) => vertical_align::reset(style, parent.filter(|_| name == "dominant-baseline"), name),
        _ => {}
    }
}

pub(super) fn literal(style: &mut Style, parent: Option<&Style>, name: &str, value: &str) -> bool {
    if name == "unicode-bidi" && value == "inherit" {
        style.direction_scope = parent.map_or(DirectionScope::Normal, |parent| parent.direction_scope);
        return true;
    }
    if name == "initial-letter" && value == "inherit" {
        style.initial.lines = parent.and_then(|parent| parent.initial.lines);
        return true;
    }
    if value == "inherit" && vertical_align::property(name) {
        vertical_align::reset(style, parent, name);
        return true;
    }
    if value == "inherit" && text_decoration::property(name) {
        text_decoration::reset(style, parent, name, true);
        return true;
    }
    if matches!(value, "inherit" | "initial" | "unset") {
        reset(style, if value == "initial" { None } else { parent }, name);
        if value == "inherit" && matches!(name, "white-space" | "white-space-trim") {
            style.white_space_trim = parent.map_or(SpaceTrim::NONE, |parent| parent.white_space_trim);
        }
        return true;
    }
    match name {
        name if text_align::property(name) => text_align::literal(style, parent, name, value),
        name if ruby::property(name) => style.ruby.set(name, value),
        name if initial_letter::property(name) => style.initial.set(name, value),
        name if text_decoration::property(name) => text_decoration::literal(style, name, value),
        HANGING_PUNCTUATION => HangingPunctuation::read(value).is_some_and(|hanging| { style.hanging = hanging; true }),
        text_shadow::NAME => text_shadow::read(value).is_some_and(|shadows| { style.shadows = shadows; true }),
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
        "white-space-trim" => SpaceTrim::read(value.split_ascii_whitespace()).is_some_and(|trim| {
            style.white_space_trim = trim;
            true
        }),
        "white-space" => whitespace(value).is_some_and(|(space, trim)| {
            (style.white_space, style.white_space_trim) = (space, trim);
            true
        }),
        name => vertical_align::property(name) && vertical_align::literal(style, name, value),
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
    // Pictures inside of a sheet are as long as their files.
    if matches!(name, "content" | list_style::IMAGE) && !custom_properties::has_var(&declaration.value) { budget.work(declaration.value.len())?; budget.copy(declaration.value.len().saturating_mul(4).saturating_add(512))?; }
    else { parser_storage(&declaration.value, budget)?; }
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
    let source = if matches!(name, "white-space" | "white-space-collapse" | "white-space-trim" | "text-wrap-mode" | "tab-size") { easing_trim(source) } else { source.trim() };
    let value = source.to_ascii_lowercase();
    if name == "tab-size" && math::starts(&value) || matches!(name, "vertical-align" | "baseline-shift") && value.contains('(') {
        let (work, copies) = sizing_math::cost(&value);
        budget.work(work)?;
        budget.copy(copies)?;
    }
    let accepted = if text_emphasis::property(name) { text_emphasis::literal(style, parent, name, source) }
        else if name == text_overflow::NAME { text_overflow::literal(style, parent, source) }
        else if generated_content::property(name) { generated_content::literal(style, parent, name, source, declaration.stylesheet) }
        else if list_style::property(name) { list_style::literal(style, parent, name, source, declaration.stylesheet) }
        else if counters::property(name) { counters::literal(&mut style.counters, parent.and_then(|parent| parent.counters.as_deref()), name, source) } else { literal(style, parent, name, &value) };
    if !accepted && variable {
        reset(style, parent, name);
        Ok(true)
    } else { Ok(accepted) }
}
