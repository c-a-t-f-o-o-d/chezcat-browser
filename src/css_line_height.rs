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
    if value.starts_with("calc(") { return sizing_math::line_height(value); }
    // Substitution cannot manufacture a dimension by adjoining separate tokens,
    // e.g. var(--number)px. Only the existing single-token unit grammar is used.
    if !value.is_ascii() || value.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    if let Ok(number) = value.parse::<f32>() {
        return (number.is_finite() && number >= 0.0)
            .then_some(LineHeight::Factor(number));
    }
    if value.ends_with("vw") || value.ends_with("vh") {
        return sizing_math::viewport_literal(value, false).map(LineHeight::Length);
    }
    parse_length(value, false, false).map(LineHeight::Length)
}

/// A stylesheet-only checkpoint permits element-attached revert-layer without
/// a second substitution or cascade implementation. Accepted font shorthand
/// resets are included by the same forward pass in css.rs.
pub(super) fn apply_known(
    style: &mut Style,
    parent: &Style,
    declaration: &Declaration,
    inline: bool,
    sheet: &mut (LineHeight, bool),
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
    if value.starts_with("calc(") {
        let (work, copies) = sizing_math::cost(&value);
        budget.work(work)?;
        budget.copy(copies)?;
    }
    let computed = if inline && value == "revert-layer" {
        Some(*sheet)
    } else {
        let inherited=matches!(value.as_str(),"inherit"|"unset"|"revert"|"revert-layer");
        match literal(&value, parent.line_height) {
            Some(value)=>Some((value,!inherited||parent.line_height_known)),
            None if substituted=>Some((parent.line_height,parent.line_height_known)),
            None=>None,
        }
    };
    if let Some((value,known)) = computed {
        style.line_height = value;
        style.line_height_known = known;
        if !inline { *sheet = (value,known); }
    }
    Ok(true)
}

// Direct parser tests retain their value-only checkpoint interface.
#[cfg(test)]
pub(super) fn apply(style:&mut Style,parent:&Style,declaration:&Declaration,inline:bool,
    sheet:&mut LineHeight,variables:&custom_properties::Variables,budget:&mut custom_properties::Budget)->Result<bool,()> {
    let mut checkpoint=(*sheet,true);
    let result=apply_known(style,parent,declaration,inline,&mut checkpoint,variables,budget);
    *sheet=checkpoint.0;result
}

pub(super) fn computed(value: LineHeight, font: f32, root_font: f32,
    environment: Option<MediaEnvironment>) -> LineHeight {
    match value {
        LineHeight::Normal | LineHeight::Factor(_) => value,
        LineHeight::Length(length) => {
            let length = match length {
                Length::Calc(value) => Length::Calc(value.leading_computed(font, root_font, environment)),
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
