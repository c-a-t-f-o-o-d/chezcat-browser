//! SVG geometry uses the document's matched, priority-sorted declarations and
//! variable environment. The image painter receives typed values, never a
//! stylesheet rewritten into DOM attributes. Unsupported winners stay unknown.
use super::*;
#[allow(clippy::too_many_arguments)]
pub(super) fn compute<'u, 'a>(
    doc: &Document,
    node: usize,
    tag: &str,
    outer: bool,
    parent: Option<&crate::image::SvgStyle>,
    parent_known: bool,
    font: f32,
    root: f32,
    units: impl Into<glyph_units::Units<'u>>,
    font_known: bool,
    declarations: impl Iterator<Item = &'a Declaration>,
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> Option<crate::image::SvgStyle> {
    let units = units.into();
    if !font_known {
        return None;
    }
    let mut value = crate::image::SvgStyle::new(font as f64, root as f64);
    value.set_window(units.window().map(|window| (window.width, window.height)));
    // A font that nothing else needs is fetched for a unit that is used.
    let letters = |value: &mut crate::image::SvgStyle, text: &str| value.add_letters(units.letters(crate::image::SvgStyle::letters_in(text)));
    value.share_text(parent);
    if let NodeKind::Element { attrs, .. } = &doc.nodes[node].kind {
        for attr in attrs {
            letters(&mut value, &attr.value);
            if !attr.name.namespace.is_empty()
                || !crate::image::SvgStyle::property(&attr.name.qualified)
            {
                continue;
            }
            budget.work(attr.value.len().checked_add(1)?).ok()?;
            let substituted;
            let text = if custom_properties::has_var(&attr.value) {
                substituted = variables.substitute(&attr.value, budget).ok()?;
                substituted.as_deref().unwrap_or("initial")
            } else { &attr.value };
            letters(&mut value, text);
            value
                .apply(parent, tag, &attr.name.qualified, text, false, outer)
                .ok()?;
        }
    }
    for d in declarations {
        if d.important { value.pin(&d.name, &d.value); }
        if !crate::image::SvgStyle::property(&d.name) {
            continue;
        }
        budget.work(d.value.len().checked_add(1)?).ok()?;
        let substituted;
        let text = if custom_properties::has_var(&d.value) {
            substituted = variables.substitute(&d.value, budget).ok()?;
            match substituted.as_deref() {
                Some(text) => match crate::image::SvgStyle::valid(tag, &d.name, text, outer) {
                    Ok(true) => text,
                    Ok(false) => "initial",
                    Err(_) => {
                        value.mark_unknown(&d.name);
                        continue;
                    }
                },
                None => "initial",
            }
        } else {
            d.value.as_str()
        };
        letters(&mut value, text);
        match crate::image::SvgStyle::valid(tag, &d.name, text, outer) {
            Ok(false) => continue,
            Err(_) => {
                value.mark_unknown(&d.name);
                continue;
            }
            Ok(true) => {}
        }
        if text.trim().eq_ignore_ascii_case("inherit") && !parent_known {
            value.mark_unknown(&d.name);
            continue;
        }
        value.apply(parent, tag, &d.name, text, true, outer).ok()?;
    }
    Some(value)
}

/// Text properties that the outermost element inherits from the page.
pub(super) fn page_text(value: &mut crate::image::SvgStyle, parent: &Style) {
    let pixels = |length: Length, known: bool| {
        let value = length.resolve(0., parent.font_size, parent.root_font_size).filter(|_| known);
        value.map_or(0., f64::from)
    };
    value.set_text(
        &parent.font_families,
        parent.wanted_font(),
        parent.font_settings.clone(),
        [pixels(parent.letter_spacing.clone(), parent.letter_spacing_known), pixels(parent.word_spacing.clone(), parent.word_spacing_known)],
        matches!(parent.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap),
        parent.spacing_rtl,
    );
}

/// Family, style and weight attributes, which every style rule overrides.
/// Without them text of other namespaces inside would not inherit the font.
pub(super) fn face_hint(style: &mut Style, parent: &Style, name: &str, text: &str, variables: &custom_properties::Variables, budget: &mut custom_properties::Budget) {
    let size = text.len().saturating_add(name.len()).saturating_add(std::mem::size_of::<Declaration>());
    if text.len() > 2048 || budget.work(text.len()).is_err() || budget.copy(size).is_err() { return; }
    let value = if custom_properties::has_var(text) {
        // An invalid variable leaves the inherited value.
        let Ok(Some(value)) = variables.substitute(text, budget) else { return };
        value
    } else { text.to_owned() };
    apply(style, parent, &Declaration { name: name.into(), value, important: false, stylesheet: None }, true);
}

// SVG presentation font size is a zero-specificity author hint, before the
// matched stylesheet/inline cascade. Unitless attribute numbers are user units.
pub(super) fn font_hint(
    style: &mut Style,
    parent: &Style,
    text: &str,
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
    known: &mut bool,
    parent_known: bool,
    root_known: bool,
) {
    if text.len() > 2048
        || budget
            .copy(
                text.len()
                    .saturating_add(std::mem::size_of::<Declaration>())
                    .saturating_add(2),
            )
            .is_err()
    {
        *known = false;
        return;
    }
    let text = text.trim();
    let value = if syntax::whole_number(text).is_some() {
        format!("{text}px")
    } else {
        text.to_owned()
    };
    let declaration = Declaration {
        name: "font-size".into(),
        value,
        important: false,
        stylesheet: None,
    };
    custom_properties::apply_font_size(
        style,
        parent,
        &declaration,
        variables,
        budget,
        known,
        parent_known,
        root_known,
    );
}
