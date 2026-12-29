//! The logical names of the sizes and sides of a box. Each one stands for the
//! physical names that the direction of the element's own text gives it, so
//! the code of the properties only knows physical names. Lines are horizontal.
//! https://www.w3.org/TR/css-logical-1/#box
use super::*;

type Row = (&'static str, &'static [&'static str], &'static [&'static str]);

/// The logical name, then its physical names from start to end: with text from
/// left to right, and from right to left. In the order of their bytes.
const NAMES: &[Row] = &[
    ("block-size", &["height"], &["height"]),
    ("border-block", &["border-top", "border-bottom"], &["border-top", "border-bottom"]),
    ("border-block-color", &["border-top-color", "border-bottom-color"], &["border-top-color", "border-bottom-color"]),
    ("border-block-end", &["border-bottom"], &["border-bottom"]),
    ("border-block-end-color", &["border-bottom-color"], &["border-bottom-color"]),
    ("border-block-end-style", &["border-bottom-style"], &["border-bottom-style"]),
    ("border-block-end-width", &["border-bottom-width"], &["border-bottom-width"]),
    ("border-block-start", &["border-top"], &["border-top"]),
    ("border-block-start-color", &["border-top-color"], &["border-top-color"]),
    ("border-block-start-style", &["border-top-style"], &["border-top-style"]),
    ("border-block-start-width", &["border-top-width"], &["border-top-width"]),
    ("border-block-style", &["border-top-style", "border-bottom-style"], &["border-top-style", "border-bottom-style"]),
    ("border-block-width", &["border-top-width", "border-bottom-width"], &["border-top-width", "border-bottom-width"]),
    ("border-end-end-radius", &["border-bottom-right-radius"], &["border-bottom-left-radius"]),
    ("border-end-start-radius", &["border-bottom-left-radius"], &["border-bottom-right-radius"]),
    ("border-inline", &["border-left", "border-right"], &["border-right", "border-left"]),
    ("border-inline-color", &["border-left-color", "border-right-color"], &["border-right-color", "border-left-color"]),
    ("border-inline-end", &["border-right"], &["border-left"]),
    ("border-inline-end-color", &["border-right-color"], &["border-left-color"]),
    ("border-inline-end-style", &["border-right-style"], &["border-left-style"]),
    ("border-inline-end-width", &["border-right-width"], &["border-left-width"]),
    ("border-inline-start", &["border-left"], &["border-right"]),
    ("border-inline-start-color", &["border-left-color"], &["border-right-color"]),
    ("border-inline-start-style", &["border-left-style"], &["border-right-style"]),
    ("border-inline-start-width", &["border-left-width"], &["border-right-width"]),
    ("border-inline-style", &["border-left-style", "border-right-style"], &["border-right-style", "border-left-style"]),
    ("border-inline-width", &["border-left-width", "border-right-width"], &["border-right-width", "border-left-width"]),
    ("border-start-end-radius", &["border-top-right-radius"], &["border-top-left-radius"]),
    ("border-start-start-radius", &["border-top-left-radius"], &["border-top-right-radius"]),
    ("inline-size", &["width"], &["width"]),
    ("inset-block", &["top", "bottom"], &["top", "bottom"]),
    ("inset-block-end", &["bottom"], &["bottom"]),
    ("inset-block-start", &["top"], &["top"]),
    ("inset-inline", &["left", "right"], &["right", "left"]),
    ("inset-inline-end", &["right"], &["left"]),
    ("inset-inline-start", &["left"], &["right"]),
    ("margin-block", &["margin-top", "margin-bottom"], &["margin-top", "margin-bottom"]),
    ("margin-block-end", &["margin-bottom"], &["margin-bottom"]),
    ("margin-block-start", &["margin-top"], &["margin-top"]),
    ("margin-inline", &["margin-left", "margin-right"], &["margin-right", "margin-left"]),
    ("margin-inline-end", &["margin-right"], &["margin-left"]),
    ("margin-inline-start", &["margin-left"], &["margin-right"]),
    ("max-block-size", &["max-height"], &["max-height"]),
    ("max-inline-size", &["max-width"], &["max-width"]),
    ("min-block-size", &["min-height"], &["min-height"]),
    ("min-inline-size", &["min-width"], &["min-width"]),
    ("padding-block", &["padding-top", "padding-bottom"], &["padding-top", "padding-bottom"]),
    ("padding-block-end", &["padding-bottom"], &["padding-bottom"]),
    ("padding-block-start", &["padding-top"], &["padding-top"]),
    ("padding-inline", &["padding-left", "padding-right"], &["padding-right", "padding-left"]),
    ("padding-inline-end", &["padding-right"], &["padding-left"]),
    ("padding-inline-start", &["padding-left"], &["padding-right"]),
    ("scroll-margin-block", &["scroll-margin-top", "scroll-margin-bottom"], &["scroll-margin-top", "scroll-margin-bottom"]),
    ("scroll-margin-block-end", &["scroll-margin-bottom"], &["scroll-margin-bottom"]),
    ("scroll-margin-block-start", &["scroll-margin-top"], &["scroll-margin-top"]),
    ("scroll-margin-inline", &["scroll-margin-left", "scroll-margin-right"], &["scroll-margin-right", "scroll-margin-left"]),
    ("scroll-margin-inline-end", &["scroll-margin-right"], &["scroll-margin-left"]),
    ("scroll-margin-inline-start", &["scroll-margin-left"], &["scroll-margin-right"]),
    ("scroll-padding-block", &["scroll-padding-top", "scroll-padding-bottom"], &["scroll-padding-top", "scroll-padding-bottom"]),
    ("scroll-padding-block-end", &["scroll-padding-bottom"], &["scroll-padding-bottom"]),
    ("scroll-padding-block-start", &["scroll-padding-top"], &["scroll-padding-top"]),
    ("scroll-padding-inline", &["scroll-padding-left", "scroll-padding-right"], &["scroll-padding-right", "scroll-padding-left"]),
    ("scroll-padding-inline-end", &["scroll-padding-right"], &["scroll-padding-left"]),
    ("scroll-padding-inline-start", &["scroll-padding-left"], &["scroll-padding-right"]),
];

/// The logical longhands of the shorthands. In the order of their bytes.
const SHORTHANDS: &[(&str, &[&str])] = &[
    ("border-block", &["border-block-start-width", "border-block-end-width", "border-block-start-style", "border-block-end-style", "border-block-start-color", "border-block-end-color"]),
    ("border-block-color", &["border-block-start-color", "border-block-end-color"]),
    ("border-block-end", &["border-block-end-width", "border-block-end-style", "border-block-end-color"]),
    ("border-block-start", &["border-block-start-width", "border-block-start-style", "border-block-start-color"]),
    ("border-block-style", &["border-block-start-style", "border-block-end-style"]),
    ("border-block-width", &["border-block-start-width", "border-block-end-width"]),
    ("border-inline", &["border-inline-start-width", "border-inline-end-width", "border-inline-start-style", "border-inline-end-style", "border-inline-start-color", "border-inline-end-color"]),
    ("border-inline-color", &["border-inline-start-color", "border-inline-end-color"]),
    ("border-inline-end", &["border-inline-end-width", "border-inline-end-style", "border-inline-end-color"]),
    ("border-inline-start", &["border-inline-start-width", "border-inline-start-style", "border-inline-start-color"]),
    ("border-inline-style", &["border-inline-start-style", "border-inline-end-style"]),
    ("border-inline-width", &["border-inline-start-width", "border-inline-end-width"]),
    ("inset-block", &["inset-block-start", "inset-block-end"]),
    ("inset-inline", &["inset-inline-start", "inset-inline-end"]),
    ("margin-block", &["margin-block-start", "margin-block-end"]),
    ("margin-inline", &["margin-inline-start", "margin-inline-end"]),
    ("padding-block", &["padding-block-start", "padding-block-end"]),
    ("padding-inline", &["padding-inline-start", "padding-inline-end"]),
    ("scroll-margin-block", &["scroll-margin-block-start", "scroll-margin-block-end"]),
    ("scroll-margin-inline", &["scroll-margin-inline-start", "scroll-margin-inline-end"]),
    ("scroll-padding-block", &["scroll-padding-block-start", "scroll-padding-block-end"]),
    ("scroll-padding-inline", &["scroll-padding-inline-start", "scroll-padding-inline-end"]),
];

fn row(name: &str) -> Option<&'static Row> { NAMES.binary_search_by_key(&name, |row| row.0).ok().map(|at| &NAMES[at]) }

pub(crate) fn known(name: &str) -> bool { row(name).is_some() }

/// The physical names of a logical one, from start to end.
pub(super) fn physical(name: &str, rtl: bool) -> Option<&'static [&'static str]> { row(name).map(|row| if rtl { row.2 } else { row.1 }) }

pub(crate) fn components(name: &str) -> Option<&'static [&'static str]> {
    SHORTHANDS.binary_search_by_key(&name, |row| row.0).ok().map(|at| SHORTHANDS[at].1)
}

/// The shorthand of a start and an end side, and which of both a name is.
pub(crate) fn pair(name: &str) -> Option<(&'static str, usize)> {
    SHORTHANDS.iter().filter(|row| row.1.len() == 2).find_map(|row| row.1.iter().position(|part| *part == name).map(|at| (row.0, at)))
}

/// Every other logical name that a logical shorthand sets completely.
pub(crate) fn inside(name: &str) -> Vec<&'static str> {
    let whole = components(name).unwrap_or_default();
    NAMES.iter().map(|row| row.0).filter(|own| *own != name)
        .filter(|own| components(own).map_or(whole.contains(own), |parts| parts.iter().all(|part| whole.contains(part)))).collect()
}

/// Whether two names, one of them logical, can set the same side or size. The
/// later one of a block counts, so its place matters.
/// https://www.w3.org/TR/cssom-1/#set-a-css-declaration
pub(crate) fn meet(one: &str, other: &str) -> bool {
    if one == other || !known(one) && !known(other) { return false; }
    let shared = |rtl| {
        let own = property_table::places(one, rtl);
        property_table::places(other, rtl).iter().any(|place| own.contains(place))
    };
    // Two logical names are the same side in both directions or in none.
    shared(false) || !(known(one) && known(other)) && shared(true)
}

/// The value of each physical name. Two sides take one value or two, but both
/// sides of `border-inline` and `border-block` have the whole value.
pub(super) fn values<'a>(name: &str, value: &'a str) -> Option<[&'a str; 2]> {
    if physical(name, false)?.len() == 1 || matches!(name, "border-inline" | "border-block") { return Some([value; 2]); }
    match border_parts(value)?.as_slice() {
        [both] => Some([both; 2]),
        [start, end] => Some([start, end]),
        _ => None,
    }
}

/// Whether a value without keywords for every property and without variables
/// is right for the name.
pub(super) fn valid(name: &str, value: &str) -> bool {
    if radius::property(name) { return radius::valid(name, value); }
    let Some((names, values)) = physical(name, false).zip(values(name, value)) else { return false };
    names.iter().zip(values).all(|(name, value)| custom_properties::valid_box(name, value))
}

/// Set a declaration whose value is still text. One whose variables give no
/// right value leaves the initial values.
pub(super) fn apply(style: &mut Style, parent: &Style, declaration: &Declaration, variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget, has_element_parent: bool) {
    let name = declaration.name.as_str();
    let Some(names) = physical(name, style.spacing_rtl) else { return };
    let substituted = custom_properties::has_var(&declaration.value);
    let text = if substituted { variables.substitute(&declaration.value, budget).ok().flatten().unwrap_or_default() } else { declaration.value.clone() };
    let text = text.trim().to_ascii_lowercase();
    let affordable = !substituted || !math::contained(&text) || {
        let (work, copies) = sizing_math::cost(&text);
        budget.work(work).and_then(|_| budget.copy(copies)).is_ok()
    };
    match text.as_str() {
        "inherit" if has_element_parent => inherit(style, parent, name),
        "inherit" | "initial" | "unset" => reset(style, parent, names),
        _ if affordable && valid(name, &text) => for (name, value) in names.iter().zip(values(name, &text).unwrap_or_default()) {
            let declaration = Declaration { name: (*name).into(), value: value.into(), important: declaration.important, stylesheet: declaration.stylesheet };
            super::apply(style, parent, &declaration, has_element_parent);
        },
        _ if substituted => reset(style, parent, names),
        _ => {}
    }
}

fn reset(style: &mut Style, parent: &Style, names: &[&str]) {
    for name in names { custom_properties::reset_box(style, parent, name, false); }
}

/// A start side inherits the start side of the parent, whose text can run the
/// other way.
fn inherit(style: &mut Style, parent: &Style, name: &str) {
    let across = style.spacing_rtl != parent.spacing_rtl;
    let same = physical(name, false) == physical(name, true);
    if across && !same { turn(style); }
    for name in physical(name, parent.spacing_rtl).unwrap_or_default() { custom_properties::reset_box(style, parent, name, true); }
    if across && !same { turn(style); }
}

/// Exchange everything that belongs to the left and to the right side.
fn turn(style: &mut Style) {
    for sides in [&mut style.margin, &mut style.padding, &mut style.scroll_margin, &mut style.scroll_padding, &mut style.border_width, &mut style.inset] {
        sides.swap(1, 3);
    }
    style.border_solid.swap(1, 3);
    style.border_color.swap(1, 3);
    style.border_alpha.swap(1, 3);
}

#[cfg(test)]
#[path = "css_logical_names_tests.rs"]
mod tests;
