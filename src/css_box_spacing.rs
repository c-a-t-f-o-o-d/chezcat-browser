//! Physical and logical margin and padding share typed sizing arithmetic.
use super::{border_parts, four, parse_length, Length};

pub(super) fn property(name: &str) -> bool {
    matches!(name,
        "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left" |
        "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left") || logical_sides(name, false).is_some()
}

// Physical indices in start-to-end order for horizontal writing.
pub(super) fn logical_sides(name: &str, rtl: bool) -> Option<&'static [usize]> {
    let suffix = name.strip_prefix("margin-").or_else(|| name.strip_prefix("padding-"))?;
    Some(match suffix {
        "block" => &[0, 2],
        "block-start" => &[0],
        "block-end" => &[2],
        "inline" if rtl => &[1, 3],
        "inline" => &[3, 1],
        "inline-start" if rtl => &[1],
        "inline-start" => &[3],
        "inline-end" if rtl => &[3],
        "inline-end" => &[1],
        _ => return None,
    })
}

pub(super) fn logical_values(value: &str, margin: bool, count: usize) -> Option<[Length; 2]> {
    let parts = border_parts(value)?;
    if parts.len() > count {
        return None;
    }
    let first = length(parts.first()?, margin)?;
    let last = match parts.get(1) {
        Some(part) => length(part, margin)?,
        None => first,
    };
    Some([first, last])
}

pub(super) fn direction(
    value: &str,
    inherited: bool,
    variables: &super::custom_properties::Variables,
    budget: &mut super::custom_properties::Budget,
) -> Option<bool> {
    let resolved;
    let variable = super::custom_properties::has_var(value);
    let value = if variable {
        resolved = variables.substitute(value, budget).ok().flatten();
        resolved.as_deref().unwrap_or("").trim_ascii()
    } else {
        value.trim_ascii()
    };
    if value.eq_ignore_ascii_case("rtl") {
        Some(true)
    } else if value.eq_ignore_ascii_case("ltr") || value.eq_ignore_ascii_case("initial") {
        Some(false)
    } else if variable || value.eq_ignore_ascii_case("inherit") || value.eq_ignore_ascii_case("unset") {
        Some(inherited)
    } else {
        None
    }
}

pub(super) fn length(value:&str,margin:bool)->Option<Length>{let value=value.trim_ascii();if value.to_ascii_lowercase().starts_with("calc("){return super::sizing_math::length(value,margin);}if value.chars().any(char::is_whitespace){return None;}super::sizing_math::viewport_literal(value,margin).or_else(||parse_length(value,margin,margin))}

pub(super) fn shorthand(value: &str, margin: bool) -> Option<[Length; 4]> {
    let parts = border_parts(value)?;
    let mut values = [Length::Px(0.0); 4];
    for (slot, part) in values.iter_mut().zip(&parts) {
        *slot = length(part, margin)?;
    }
    four(&values[..parts.len()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::{compute, Style};
    use std::collections::HashMap;

    fn computed(source: &str) -> Style {
        let doc = crate::html::parse(&format!(
            "<html><head><style>{source}</style></head><body><div id=parent><div id=test></div></div></body></html>"));
        let id = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("test")).unwrap();
        compute(&doc, &HashMap::new()).swap_remove(id)
    }

    #[test]
    fn box_spacing_logical_pairs_cascade_with_physical_sides() {
        let style = computed("#parent{--space:4px 6px} #test{padding:1px;padding-inline:var(--space);\
            padding-block:2px calc(3px * 3);padding-left:8px;margin-inline:auto -2px;\
            margin-block-start:3px!important;margin-top:9px;margin-block-end:5px}");
        use Length::{Auto, Px};
        assert_eq!(style.padding, [Px(2.0), Px(6.0), Px(9.0), Px(8.0)]);
        assert_eq!(style.margin, [Px(3.0), Px(-2.0), Px(5.0), Auto]);
    }

    #[test]
    fn box_spacing_logical_invalid_pair_is_atomic_and_variable_reset_is_targeted() {
        let style = computed("#test{padding:5px;padding-block:8px -1px;padding-inline:2px 4px 6px;\
            padding-block-end:3px 1px; margin:9px;margin-inline:var(--missing);\
            margin-block:2px 8px;margin-block-start:initial;padding-inline-start:var(--missing,7px)}");
        use Length::Px;
        assert_eq!(style.padding, [Px(5.0), Px(5.0), Px(5.0), Px(7.0)]);
        assert_eq!(style.margin, [Px(0.0), Px(0.0), Px(8.0), Px(0.0)]);
    }

    #[test]
    fn box_spacing_resolves_direction_before_mapping_and_inherits_logical_edges() {
        let style = computed("#parent{--dir:rtl;font-size:10px;margin-inline:1em 2em}\
            #test{margin-inline:inherit;padding-inline-end:7px;padding-inline-start:3px;\
            direction:var(--dir)!important;direction:ltr}");
        use Length::Px;
        assert_eq!(style.margin, [Px(0.0), Px(10.0), Px(0.0), Px(20.0)]);
        assert_eq!(style.padding, [Px(0.0), Px(3.0), Px(0.0), Px(7.0)]);

        let doc = crate::html::parse("<div dir=rtl><div id=item style='margin-inline:2px 9px'></div></div>");
        let id = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("item")).unwrap();
        assert_eq!(compute(&doc, &HashMap::new())[id].margin, [Px(0.0), Px(2.0), Px(0.0), Px(9.0)]);
    }

    #[test]
    fn box_spacing_products_keep_number_type_units_and_property_ranges() {
        assert_eq!(length("calc(1.5rem * .5)", false), Some(Length::Rem(0.75)));
        assert_eq!(length("calc(-.5 * 1.5rem)", true), Some(Length::Rem(-0.75)));
        assert_eq!(length("calc(25%*2e0)", true), Some(Length::Percent(50.0)));
        assert_eq!(length("calc(-2em * -.25)", false), Some(Length::Em(0.5)));
        assert_eq!(length("calc(0 * 3px)", false), Some(Length::Px(0.0)));
        assert_eq!(length("calc(2 * 3pt)", true), Some(Length::Px(8.0)));
        assert_eq!(length("calc(.25 * 4pc)", true), Some(Length::Px(16.0)));
        assert_eq!(length("calc(-3px * 2)", false), Some(Length::Px(0.0)));
        assert_eq!(length("-3px", false), None);
        assert_eq!(length("calc(20000px * .25)", true), Some(Length::Px(5000.0)));
        assert_eq!(length("calc(9000px * 2)", true), Some(Length::Px(10000.0)));
        let style = computed("#test{margin:Auto CaLc(-.5 * 1.5REM) 1px; padding:calc(25% * .5) calc(2 * .5em)}");
        assert_eq!(style.margin, [Length::Auto, Length::Rem(-0.75), Length::Px(1.0), Length::Rem(-0.75)]);
        assert_eq!(style.padding, [Length::Percent(12.5), Length::Em(1.0), Length::Percent(12.5), Length::Em(1.0)]);
    }

    #[test]
    fn box_spacing_rejects_other_types_operators_and_malformed_components() {
        for value in ["calc(-1 * 0)", "calc(2 * 3)", "calc(2px * 3%)", "calc(2 * 1ch)",
            "calc(2 * auto)", "calc(1rem * 2px * 3)", "calc(1px + 2)", "calc(1px / 0)",
            "calc(calc(1px * 2px) * 2)", "calc(1. * 2px)", "calc(1e * 2px)", "calc(1px * nan)",
            "calc(1e999 * 0px)", "calc(2 * 3 px)", "calc(2 * 3\u{00a0}px)",
            "calc(2 * 3px)more", "calc(2 * 3px", "calc(2 * )", "0 px"] {
            assert_eq!(length(value, true), None, "{value}");
        }
        for (source,expected) in [("calc(1rem * 2 * 3)",Length::Rem(6.0)),("calc(1px + 2px)",Length::Px(3.0)),("calc(1px / 2)",Length::Px(0.5)),("calc(calc(1px * 2) * 2)",Length::Px(4.0))]{assert_eq!(length(source,true),Some(expected),"{source}");}
        assert!(length(&format!("calc({}1px*2)", " ".repeat(2048)), true).is_none());
        assert!(shorthand("1px 2px 3px 4px 5px", true).is_none());
        assert!(shorthand(&"calc(".repeat(9), false).is_none());
        let style = computed("#test{padding:3px;margin:4px;padding:10px calc(2px*2px);margin:calc(2*1ch);padding-left:-4px}");
        assert_eq!(style.padding, [Length::Px(3.0); 4]);
        assert_eq!(style.margin, [Length::Px(4.0); 4]);
    }

    #[test]
    fn box_spacing_variables_expand_with_token_boundaries_and_targeted_resets() {
        let style = computed("#parent{--Gutter:1.5rem;--half:.5;--n:7;--zero:0;margin:6px 8px} \
            #test{margin:calc(-.5*var(--Gutter));padding:calc(var(--Gutter)*var(--half)); \
            margin-top:var(--zero);margin-right:var(--missing,inherit);margin-bottom:calc(2*var(--n)px); \
            padding-right:calc(2px*var(--missing));padding-bottom:calc(2.5 * -2px)}");
        assert_eq!(style.margin, [Length::Px(0.0), Length::Px(8.0), Length::Px(0.0), Length::Rem(-0.75)]);
        assert_eq!(style.padding, [Length::Rem(0.75), Length::Px(0.0), Length::Px(0.0), Length::Rem(0.75)]);
        let reset = computed("#test{--two:2;--bad:3ch; margin:8px; margin:3px calc(var(--two)*var(--bad)); \
            margin-left:4px; padding:9px; padding-left:var(--two)px; border:3px solid red}");
        assert_eq!(reset.margin, [Length::Px(0.0),Length::Px(0.0),Length::Px(0.0),Length::Px(4.0)]);
        assert_eq!(reset.padding, [Length::Px(9.0),Length::Px(9.0),Length::Px(9.0),Length::Px(0.0)]);
        assert_eq!(reset.border_width, [Length::Px(3.0); 4]);
    }

    #[test]
    fn box_spacing_math_leaves_other_property_grammars_intact() {
        let style = computed("#test{width:31px;width:calc(3px*2);top:7px;top:calc(3px*2); \
            gap:5px;gap:calc(3px*2);border:3px solid red;border-width:calc(3px*2); \
            font-size:12px;font-size:calc(3px*2);font-size:calc(3px*2px);padding-left:calc(3px*2)}");
        assert_eq!(style.width, Length::Px(6.0));
        assert_eq!(style.inset[0], Length::Px(6.0));
        assert_eq!(style.gap, [Length::Px(6.0); 2]);
        assert_eq!(style.border_width, [Length::Px(3.0); 4]);
        assert_eq!(style.font_size, 6.0);
        assert_eq!(style.padding[3], Length::Px(6.0));
    }
}
