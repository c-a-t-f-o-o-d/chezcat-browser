//! Physical scrollport insets used by measured scrollIntoView alignment.
use super::{border_parts, four, Length, Style};

pub(super) fn property(name: &str) -> bool {
    matches!(name, "scroll-padding" | "scroll-padding-top" | "scroll-padding-right"
        | "scroll-padding-bottom" | "scroll-padding-left")
}

fn length(value: &str) -> Option<Length> {
    if value == "auto" { return Some(Length::Auto); }
    super::box_spacing::length(value, false)
}

pub(super) fn valid(name: &str, value: &str) -> bool {
    if name == "scroll-padding" { shorthand(value).is_some() } else { length(value).is_some() }
}

fn shorthand(value: &str) -> Option<[Length; 4]> {
    let parts = border_parts(value)?;
    let mut values = [const { Length::Auto }; 4];
    for (slot, part) in values.iter_mut().zip(&parts) { *slot = length(part)?; }
    four(&values[..parts.len()])
}

pub(super) fn apply(style: &mut Style, parent: &Style, name: &str, value: &str) {
    if matches!(value, "inherit" | "initial" | "unset") {
        super::custom_properties::reset_box(style, parent, name, value == "inherit");
    } else if name == "scroll-padding" {
        if let Some(values) = shorthand(value) { style.scroll_padding = values; }
    } else if let Some(value) = length(value) {
        let side = match name {
            "scroll-padding-top" => 0, "scroll-padding-right" => 1,
            "scroll-padding-bottom" => 2, _ => 3
        };
        style.scroll_padding[side] = value;
    }
}

/// Pixel intercept and percentage contribution at a 100px scrollport.
pub(super) fn computed(value: Length, font: f32, root_font: f32) -> Option<(f32, f32)> {
    if matches!(value, Length::Auto) { return Some((0.0, 0.0)); }
    if let Length::Calc(calc) = value {
        let c = calc.coefficients;
        if c[4] != 0.0 || c[5] != 0.0 { return None; }
        // CalculatedLength::resolve clamps nonnegative values. Keep the raw
        // intercept until the actual scrollport dimension is available.
        let pixels = c[0] as f64 + c[2] as f64 * font as f64
            + c[3] as f64 * root_font as f64;
        if !pixels.is_finite() || pixels.abs() > f32::MAX as f64 { return None; }
        return Some((pixels as f32, c[1]));
    }
    let start = value.resolve(0.0, font, root_font)?;
    let at_hundred = value.resolve(100.0, font, root_font)?;
    Some((start, at_hundred - start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn computed_style(source: &str) -> Style {
        let doc = crate::html::parse(&format!(
            "<html><head><style>{source}</style></head><body><div id=parent><div id=test></div></div></body></html>"));
        let id = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("test")).unwrap();
        super::super::compute(&doc, &HashMap::new()).swap_remove(id)
    }

    #[test]
    fn scroll_padding_cascades_auto_percentages_and_noninheritance() {
        assert_eq!(computed_style("#test{scroll-padding:auto 10% 2em 4px}").scroll_padding,
            [Length::Auto, Length::Percent(10.0), Length::Em(2.0), Length::Px(4.0)]);
        assert_eq!(computed_style("#parent{scroll-padding:8px}").scroll_padding, [const { Length::Auto }; 4]);
        assert_eq!(computed_style("#parent{scroll-padding:8px} #test{scroll-padding:inherit}").scroll_padding, [const { Length::Px(8.0) }; 4]);
        assert_eq!(computed(Length::Percent(25.0), 16.0, 16.0), Some((0.0, 25.0)));
    }

    #[test]
    fn scroll_padding_variables_and_inherited_font_lengths() {
        let style = computed_style("#parent{--header:80px;font-size:20px;scroll-padding-top:2em} #test{font-size:10px;scroll-padding:7px;scroll-padding-top:var(--header)}");
        assert_eq!(style.scroll_padding, [Length::Px(80.0),Length::Px(7.0),Length::Px(7.0),Length::Px(7.0)]);
        assert_eq!(computed_style("#parent{font-size:20px;scroll-padding-top:2em} #test{font-size:10px;scroll-padding-top:inherit}").scroll_padding[0], Length::Px(40.0));
        assert_eq!(computed_style("#test{scroll-padding:7px;scroll-padding-top:var(--missing)}").scroll_padding[0], Length::Auto);
    }

    #[test]
    fn scroll_padding_mixed_sign_calc_keeps_percentage_until_scrollport_resolution() {
        let value = computed_style("#test{scroll-padding-top:calc(10% - 20px)}").scroll_padding[0].clone();
        assert_eq!(computed(value, 16.0, 16.0), Some((-20.0, 10.0)));
    }

    #[test]
    fn scroll_padding_rejects_negative_and_partial_values() {
        for value in ["-1px", "-10%", "1px bad", "1px 2px 3px 4px 5px"] {
            assert!(!valid("scroll-padding", value), "{value}");
        }
        assert_eq!(computed_style("#test{scroll-padding:7px;scroll-padding:2px bad}").scroll_padding,[const { Length::Px(7.0) }; 4]);
    }
}
