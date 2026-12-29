//! Finite circular radius state from the real ordered cascade. Painting admits
//! only one equal absolute radius on borderless block backgrounds. Per-corner
//! slots preserve shorthand/longhand precedence without inventing a circle for
//! an elliptical, percentage, unequal or unavailable winning value.
//! https://www.w3.org/TR/css-backgrounds-3/#border-radius
use super::*;

pub(super) fn property(name: &str) -> bool {
    corner(name, false).is_some() || name == "border-radius"
}

/// Declaration admission shares the exact authored cascade grammar.
pub(super) fn valid(name: &str, source: &str) -> bool {
    property(name) && radii(source, corner(name, false).is_some()).is_some()
}

/// The place of a corner. The logical ones follow the direction of the text.
pub(super) fn corner(name: &str, axes: impl Into<writing_mode::Axes>) -> Option<usize> {
    match logical_names::physical(name, axes).map_or(name, |names| names[0]) {
        "border-top-left-radius" => Some(0),
        "border-top-right-radius" => Some(1),
        "border-bottom-right-radius" => Some(2),
        "border-bottom-left-radius" => Some(3),
        _ => None,
    }
}

fn length(source: &str) -> Option<Option<Length>> {
    // Reuse the existing complete ASCII CSS number/dimension grammar. Negative
    // literal radii are invalid even when their units exceed this renderer's subset.
    if syntax::number(source).is_some_and(|(value, _)| value < 0.0) {
        return None;
    }
    match translate::length(source, true) {
        Ok(Length::Px(value) | Length::Em(value) | Length::Rem(value)) if value < 0.0 => None,
        Ok(Length::Percent(value)) if value < 0.0 => None,
        // Percentages inside calculations still need the final box axes.
        // Preserve unavailable state, including zero or canceled percentage
        // terms, rather than inventing a circle by resolving against zero.
        Ok(value) if value.has_percentage() => Some(None),
        Err(TransformSyntax::Unsupported) => Some(None),
        Ok(value) => Some(Some(value)),
        Err(TransformSyntax::Invalid) => None,
    }
}

fn axis(source: &str) -> Option<[Option<Length>; 4]> {
    let parts = border_parts(source)?;
    let mut lengths = [const { None }; 4];
    for (index, part) in parts.iter().enumerate() {
        lengths[index] = length(part)?;
    }
    four(&lengths[..parts.len()])
}

type RadiusAxes = (Option<Length>, Option<Length>);

fn radii(source: &str, single_corner: bool) -> Option<[RadiusAxes; 4]> {
    // Keep the existing grouped border-component limits. A refused source is
    // unavailable, rather than permission to resurrect a lower circular value.
    if source.len() > 2048 { return Some([const { (None, None) }; 4]); }
    let mut depth = 0usize;
    let mut slash = None;
    for (index, byte) in source.bytes().enumerate() {
        match byte {
            b'(' => {
                depth += 1;
                if depth > 8 { return Some([const { (None, None) }; 4]); }
            }
            b')' => depth = depth.checked_sub(1)?,
            b'/' if depth == 0 => {
                if slash.replace(index).is_some() { return None; }
            }
            _ => {}
        }
    }
    if depth != 0 { return None; }
    // A corner longhand has two space-separated axes; the shorthand uses '/'.
    // border_parts preserves whole functions, including internal whitespace and
    // division. Only the top-level slash found above separates radius axes.
    if single_corner {
        if slash.is_some() { return None; }
        let parts = border_parts(source)?;
        let (x, y) = match parts.as_slice() {
            [x] => { let x = length(x)?; (x.clone(), x) }
            [x, y] => (length(x)?, length(y)?),
            _ => return None,
        };
        return Some(std::array::from_fn(|_| (x.clone(), y.clone())));
    }
    let (horizontal, vertical) = if let Some(index) = slash {
        (axis(&source[..index])?, axis(&source[index + 1..])?)
    } else {
        let horizontal = axis(source)?;
        (horizontal.clone(), horizontal)
    };
    // Authored units and calculation structure need not match for the final
    // absolute axes to describe the same circle. Retain both until computation.
    Some(std::array::from_fn(|index| (horizontal[index].clone(), vertical[index].clone())))
}

pub(super) fn cascade<'u, 'a>(
    parent: ([Option<Length>; 4], impl Into<writing_mode::Axes>),
    axes: impl Into<writing_mode::Axes>,
    font: f32,
    root_font: f32,
    units: impl Into<glyph_units::Units<'u>>,
    declarations: impl Iterator<Item = (&'a Declaration, bool)>,
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> [Option<Length>; 4] {
    let (units, parent, axes) = (units.into(), (parent.0, parent.1.into()), axes.into());
    let mut result = [const { Some(Length::Px(0.0)) }; 4];
    let mut done = [false; 4];
    let mut skip_inline = [false; 4];
    let initial = [const { (Some(Length::Px(0.0)), Some(Length::Px(0.0))) }; 4];
    for (declaration, is_inline) in declarations {
        if !property(&declaration.name) { continue; }
        let affected: [bool; 4] = std::array::from_fn(|index| {
            !done[index] && !(skip_inline[index] && is_inline)
                && corner(&declaration.name, axes).is_none_or(|corner| corner == index)
        });
        if !affected.iter().any(|value| *value) { continue; }
        let substituted = custom_properties::has_var(&declaration.value);
        let text = if substituted {
            match variables.substitute(&declaration.value, budget) {
                Ok(Some(value)) => value,
                Ok(None) => "initial".into(),
                Err(()) => {
                    for index in 0..4 { if affected[index] { result[index] = None; done[index] = true; } }
                    continue;
                }
            }
        } else {
            // The generic cascade source charge covers this bounded copy.
            declaration.value.clone()
        };
        let text = text.trim().to_ascii_lowercase();
        if text == "revert-layer" && is_inline {
            for index in 0..4 { if affected[index] { skip_inline[index] = true; } }
            continue;
        }
        let value = match text.as_str() {
            // A logical corner inherits the same logical corner of the parent.
            "inherit" => Some(std::array::from_fn(|index| {
                let radius = parent.0[corner(&declaration.name, parent.1).unwrap_or(index)].clone();
                (radius.clone(), radius)
            })),
            "initial" | "unset" | "revert" | "revert-layer" => Some(initial.clone()),
            _ => radii(&text, corner(&declaration.name, axes).is_some()),
        };
        let Some(value) = value.or_else(|| substituted.then_some(initial.clone())) else { continue; };
        for index in 0..4 {
            if affected[index] {
                let (x, y) = value[index].clone();
                let resolve = |length: Option<Length>| length
                    .and_then(|length| sizing_math::resolve_viewport(length, units).resolve(0.0, font, root_font))
                    .map(|value| value.max(0.0));
                let horizontal = resolve(x.clone());
                result[index] = if x == y {
                    // Preserve the existing identical-axis path and bounds.
                    horizontal.map(Length::Px)
                } else {
                    // Compare computed lengths, after fonts and nonnegative
                    // calculation range. Saturation at the coordinate bound
                    // cannot establish equality of previously different axes.
                    horizontal.zip(resolve(y))
                        .filter(|(x, y)| x == y && *x < 100_000.0)
                        .map(|(value, _)| Length::Px(value))
                };
                done[index] = true;
            }
        }
        if done == [true; 4] { break; }
    }
    result
}

pub(super) fn uniform(radii: [Option<Length>; 4]) -> Option<f32> {
    let Some(Length::Px(radius)) = radii[0] else { return None; };
    (radius.is_finite() && radius > 0.0 && radii.iter().all(|other| *other == Some(Length::Px(radius)))).then_some(radius)
}

#[cfg(test)]
#[path = "css_radius_tests.rs"]
mod tests;
