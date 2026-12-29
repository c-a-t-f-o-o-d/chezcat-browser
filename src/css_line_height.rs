//! Finite line-height values in the renderer's ordered declaration pass.
//! Unitless numbers inherit as numbers; font-relative lengths inherit after
//! computation against the declaring element's final font metrics.
use super::*;

pub(super) fn literal(value: &str, parent: LineHeight) -> Option<LineHeight> {
    match value {
        "normal" | "initial" => return Some(LineHeight::Normal),
        "inherit" | "unset" | "revert" | "revert-layer" => return Some(parent),
        _ => {}
    }
    if math::starts(value) { return sizing_math::line_height(value); }
    // Substitution cannot manufacture a dimension by adjoining separate tokens,
    // e.g. var(--number)px. Only the existing single-token unit grammar is used.
    if !value.is_ascii() || value.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    if let Some(number) = syntax::whole_number(value) {
        return (number >= 0.0).then_some(LineHeight::Factor(number as f32));
    }
    sizing_math::viewport_literal(value, false).or_else(|| parse_length(value, false, false)).map(LineHeight::Length)
}

pub(super) fn apply_known(
    style: &mut Style,
    parent: &Style,
    declaration: &Declaration,
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> Result<bool, ()> {
    if declaration.name != "line-height" {
        return Ok(false);
    }
    let substituted = custom_properties::has_var(&declaration.value);
    let text;
    let source = if substituted {
        match variables.substitute(&declaration.value, budget) {
            Ok(Some(value)) => {
                text = value;
                text.as_str()
            }
            // This inherited property uses unset at invalid computed value
            // time. Refused finite expansion uses the existing inherited
            // renderer fallback, without reviving an earlier declaration.
            Ok(None) | Err(()) => "unset",
        }
    } else {
        declaration.value.as_str()
    };
    let value = source.trim().to_ascii_lowercase();
    if math::starts(&value) {
        let (work, copies) = sizing_math::cost(&value);
        budget.work(work)?;
        budget.copy(copies)?;
    }
    let inherited=matches!(value.as_str(),"inherit"|"unset"|"revert"|"revert-layer");
    let computed = match literal(&value, parent.line_height.clone()) {
        Some(value)=>Some((value,!inherited||parent.line_height_known)),
        None if substituted=>Some((parent.line_height.clone(),parent.line_height_known)),
        None=>None,
    };
    if let Some((value,known)) = computed {
        style.line_height = value;
        style.line_height_known = known;
    }
    Ok(true)
}

pub(super) fn computed<'u>(value: LineHeight, font: f32, root_font: f32,
    units: impl Into<glyph_units::Units<'u>>) -> LineHeight {
    let units = units.into();
    match value {
        LineHeight::Normal | LineHeight::Factor(_) => value,
        LineHeight::Length(length) => {
            let length = match length {
                Length::Calc(value) => Length::Calc(value.leading_computed(font, root_font, units.window())),
                Length::Math(_) => match sizing_math::resolve_viewport(length, units) {
                    Length::Math(value) => value.fixed(font, root_font, Some(font)),
                    length => length,
                },
                value => value,
            };
            LineHeight::Length(length.resolve(font, font, root_font)
                .map(Length::Px).unwrap_or(length))
        }
    }
}

#[cfg(test)]
#[path = "css_line_height_tests.rs"]
mod tests;
