//! Physical scroll margins used by measured scrollIntoView alignment.
use super::{border_parts, four, Length, Style};

pub(super) fn property(name: &str) -> bool {
    matches!(name, "scroll-margin" | "scroll-margin-top" | "scroll-margin-right"
        | "scroll-margin-bottom" | "scroll-margin-left")
}

fn length(value: &str) -> Option<Length> {
    let parsed = super::box_spacing::length(value, true)?;
    (!matches!(parsed, Length::Auto) && !parsed.has_percentage()).then_some(parsed)
}

pub(super) fn valid(name: &str, value: &str) -> bool {
    if name == "scroll-margin" { shorthand(value).is_some() } else { length(value).is_some() }
}

fn shorthand(value: &str) -> Option<[Length; 4]> {
    let parts = border_parts(value)?;
    let mut values = [const { Length::Px(0.0) }; 4];
    for (slot, part) in values.iter_mut().zip(&parts) { *slot = length(part)?; }
    four(&values[..parts.len()])
}

pub(super) fn apply(style: &mut Style, parent: &Style, name: &str, value: &str) {
    let sides = if name == "scroll-margin" {
        &[0, 1, 2, 3][..]
    } else {
        &[match name { "scroll-margin-top" => 0, "scroll-margin-right" => 1,
            "scroll-margin-bottom" => 2, _ => 3 }][..]
    };
    if matches!(value, "inherit" | "initial" | "unset") {
        super::custom_properties::reset_box(style, parent, name, value == "inherit");
    } else if name == "scroll-margin" {
        if let Some(values) = shorthand(value) { style.scroll_margin = values; }
    } else if let Some(value) = length(value) {
        style.scroll_margin[sides[0]] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn computed(source: &str) -> Style {
        let doc = crate::html::parse(&format!(
            "<html><head><style>{source}</style></head><body><div id=parent><div id=test></div></div></body></html>"));
        let id = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("test")).unwrap();
        super::super::compute(&doc, &HashMap::new()).swap_remove(id)
    }

    #[test]
    fn physical_scroll_margin_cascades_and_does_not_inherit_implicitly() {
        let style = computed("#parent{scroll-margin:8px 12px} #test{scroll-margin:1em 2px 3px;scroll-margin-left:-4px}");
        assert_eq!(style.scroll_margin, [Length::Em(1.0),Length::Px(2.0),Length::Px(3.0),Length::Px(-4.0)]);
        assert_eq!(computed("#parent{scroll-margin:8px}").scroll_margin, [const { Length::Px(0.0) }; 4]);
        assert_eq!(computed("#parent{scroll-margin:8px} #test{scroll-margin:inherit}").scroll_margin, [const { Length::Px(8.0) }; 4]);
    }

    #[test]
    fn scroll_margin_variables_reset_invalid_winners_and_inherit_computed_lengths() {
        let resolved = computed("#parent{--header:80px} #test{scroll-margin:7px;scroll-margin-top:var(--header)}");
        assert_eq!(resolved.scroll_margin, [Length::Px(80.0),Length::Px(7.0),Length::Px(7.0),Length::Px(7.0)]);
        let missing = computed("#test{scroll-margin:7px;scroll-margin-top:var(--missing)}");
        assert_eq!(missing.scroll_margin, [Length::Px(0.0),Length::Px(7.0),Length::Px(7.0),Length::Px(7.0)]);
        let inherited = computed("#parent{font-size:20px;scroll-margin-top:2em} #test{font-size:10px;scroll-margin-top:inherit}");
        assert_eq!(inherited.scroll_margin[0], Length::Px(40.0));
    }

    #[test]
    fn scroll_margin_viewport_units_resolve_before_presentation() {
        let doc = crate::html::parse("<style>#test{scroll-margin-top:10vh}</style><div id=test></div>");
        let id = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("test")).unwrap();
        let result = super::super::compute_with_environment_and_properties(
            &doc, &HashMap::new(), None, Some(super::super::MediaEnvironment {
                width: 640.0, height: 480.0, hover: super::super::Hover::Hover }));
        assert_eq!(result.styles[id].scroll_margin[0].resolve(0.0, 16.0, 16.0), Some(48.0));
        assert_eq!(result.computed_properties.read_presentation(id).unwrap().unwrap().scroll_margin[0], Some(48.0));
    }

    #[test]
    fn scroll_margin_rejects_percentages_auto_and_partial_shorthands() {
        for value in ["auto", "10%", "calc(10% + 2px)", "1px 2px 3px 4px 5px", "2px bogus"] {
            assert!(!valid("scroll-margin", value), "{value}");
        }
        assert_eq!(computed("#test{scroll-margin:7px;scroll-margin:2px bogus}").scroll_margin, [const { Length::Px(7.0) }; 4]);
    }
}
