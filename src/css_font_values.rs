//! Finite inherited font values share the native family and shorthand parsers.
use super::*;
use custom_properties::{Budget, Variables};

pub(super) fn property(name: &str) -> bool {
    matches!(name, "font" | "font-family" | "font-weight" | "font-style")
}

/// Literal admission for the represented longhands. Family tokens retain case,
/// quotes and commas; var-looking text inside a quoted family is ordinary data.
pub(super) fn valid(name: &str, source: &str) -> bool {
    let value = source.trim().to_ascii_lowercase();
    if matches!(value.as_str(), "inherit" | "initial" | "unset") { return true; }
    match name {
        "font-family" => font_families(source).is_some(),
        "font-weight" => font_weight(&value, 400).is_some(),
        "font-style" => matches!(value.as_str(), "normal" | "italic" | "oblique"),
        _ => false,
    }
}

fn parser_storage(bytes: usize, budget: &mut Budget) -> Result<(), ()> {
    // The declaration parser bounds input to 2048 bytes. Reserve the same
    // conservative scan/token/String allowance as CssBudget::source, including
    // the expanded text: a short var() reference can produce a much larger font.
    budget.work(bytes.max(1).div_ceil(64).saturating_mul(512))?;
    budget.copy(bytes.saturating_mul(64))
}

// Rule and declaration positions refer to immutable stylesheet declarations
// for this cascade only. Weight parsing can depend on the current parent.
type Key = (usize, usize, u16);

#[derive(Clone)]
enum Parsed {
    Inherit,
    Initial,
    Family(Vec<String>),
    Weight(u16),
    Italic(bool),
    Shorthand(FontShorthand),
    Invalid,
}

fn family_bytes(families: &[String]) -> usize {
    families.iter().fold(0usize, |bytes, family| {
        bytes.saturating_add(family.len()).saturating_add(std::mem::size_of::<String>())
    })
}

impl Parsed {
    fn parse(name: &str, source: &str, parent_weight: u16) -> Self {
        let source = source.trim();
        let value = source.to_ascii_lowercase();
        match value.as_str() {
            "inherit" | "unset" => return Self::Inherit,
            "initial" => return Self::Initial,
            _ => {}
        }
        match name {
            "font-family" => font_families(source).map(Self::Family),
            "font-weight" => font_weight(&value, parent_weight).map(Self::Weight),
            "font-style" => match value.as_str() {
                "normal" => Some(Self::Italic(false)),
                "italic" | "oblique" => Some(Self::Italic(true)),
                _ => None,
            },
            "font" => font_shorthand(source, parent_weight).map(Self::Shorthand),
            _ => None,
        }.unwrap_or(Self::Invalid)
    }

    fn copy_bytes(&self) -> usize {
        match self {
            Self::Family(families) => family_bytes(families),
            Self::Shorthand((size, line, families, ..)) => family_bytes(families)
                .saturating_add(size.len()).saturating_add(line.as_ref().map_or(0, String::len)),
            _ => 0,
        }
    }
}

// Fixed storage. A collision simply falls back to normal parsing. Neither
// inline declarations nor substitutions can be reused by stylesheet position.
#[derive(Default)]
pub(super) struct LiteralCache([Option<(Key, Parsed)>; 32]);

impl LiteralCache {
    fn slot(&mut self, key: Key) -> &mut Option<(Key, Parsed)> {
        let index = key.0.wrapping_mul(17).wrapping_add(key.1) % self.0.len();
        &mut self.0[index]
    }

    fn read(&mut self, key: Key, budget: &mut Budget) -> Result<Option<Parsed>, ()> {
        budget.work(1)?;
        let Some((stored, value)) = self.slot(key).as_ref() else { return Ok(None); };
        if *stored != key { return Ok(None); }
        // Relative units and leading are still evaluated for this element.
        if let Parsed::Shorthand((size, line, ..)) = value {
            let bytes = size.len().saturating_add(line.as_ref().map_or(0, String::len));
            parser_storage(bytes, budget)?;
        }
        if let Parsed::Shorthand((size,line,..))=value {
            for source in std::iter::once(size.as_str()).chain(line.as_deref()) {
                if source.starts_with("calc(") {
                    let (work,copies)=sizing_math::cost(source);
                    budget.work(work)?;budget.copy(copies)?;
                }
            }
        }
        budget.copy(value.copy_bytes())?;
        Ok(Some(value.clone()))
    }

    fn remember(&mut self, key: Key, value: &Parsed, budget: &mut Budget) {
        let bytes = value.copy_bytes();
        let (work, copies) = budget.remaining();
        if bytes <= work.min(copies) && budget.copy(bytes).is_ok() {
            *self.slot(key) = Some((key, value.clone()));
        }
    }
}

fn reset(style: &mut Style, parent: Option<&Style>, name: &str,
    budget: &mut Budget, known: &mut bool, parent_known: bool, available: bool) -> Result<bool, ()> {
    let whole = name == "font";
    if whole || name == "font-family" {
        // Node-level inheritance does not cover this additional declaration
        // copy. Pay for every Vec entry and each owned family before cloning.
        let bytes = parent.map_or(5 + std::mem::size_of::<String>(),
            |parent| family_bytes(&parent.font_families));
        if budget.copy(bytes).is_err() {
            if whole { *known = false; }
            return Err(());
        }
        style.font_families = parent.map_or_else(|| vec!["serif".into()], |parent| parent.font_families.clone());
    }
    if whole || name == "font-weight" {
        style.font_weight = parent.map_or(400, |parent| parent.font_weight);
        style.bold = style.font_weight >= 600;
    }
    if whole || name == "font-style" {
        style.italic = parent.is_some_and(|parent| parent.italic);
    }
    if whole {
        style.font_size = parent.map_or(INITIAL_FONT_SIZE, |parent| parent.font_size);
        style.line_height = parent.map_or(LineHeight::Normal, |parent| parent.line_height);
        style.line_height_known = available && parent.is_none_or(|parent|parent.line_height_known);
        *known = available && (parent.is_none() || parent_known);
    }
    Ok(true)
}

/// Apply an accepted font declaration atomically. Invalid substituted winners
/// use inherited unset; malformed literals leave the previous declaration alone.
/// A refused substitution is distinct from a missing/cyclic computed value.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(super) fn apply(style: &mut Style, parent: &Style, declaration: &Declaration,
    variables: &Variables, budget: &mut Budget, has_element_parent: bool,
    known: &mut bool, parent_known: bool, root_known: bool, cache: &mut LiteralCache,
    sheet_position: Option<(usize, usize)>) -> Result<bool, ()> {
    apply_with_environment(style,parent,declaration,variables,budget,has_element_parent,
        known,parent_known,root_known,cache,sheet_position,None)
}
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_with_environment(style: &mut Style, parent: &Style, declaration: &Declaration,
    variables: &Variables, budget: &mut Budget, has_element_parent: bool,
    known: &mut bool, parent_known: bool, root_known: bool, cache: &mut LiteralCache,
    sheet_position: Option<(usize, usize)>,environment:Option<MediaEnvironment>) -> Result<bool, ()> {
    let name = declaration.name.as_str();
    let parent = has_element_parent.then_some(parent);
    let parent_known = parent.is_none() || parent_known;
    let parent_weight = parent.map_or(400, |parent| parent.font_weight);
    let key = sheet_position.map(|(rule, position)| (rule, position, parent_weight));
    let cached = match key {
        Some(key) => match cache.read(key, budget) {
            Ok(value) => value,
            Err(()) => {
                if name == "font" { *known = false; }
                return Err(());
            }
        },
        None => None,
    };
    let (parsed, variable) = if let Some(parsed) = cached {
        (parsed, false)
    } else {
        if parser_storage(declaration.value.len(), budget).is_err() {
            if name == "font" { *known = false; }
            return Err(());
        }
        let variable = custom_properties::has_var(&declaration.value);
        let substituted;
        let source = if variable {
            substituted = match variables.substitute(&declaration.value, budget) {
                Ok(Some(value)) => value,
                Ok(None) => return reset(style, parent, name, budget, known, parent_known, true),
                Err(()) => {
                    let (_, _, work_refused, copy_refused) = budget.usage();
                    if work_refused || copy_refused {
                        if name == "font" { *known = false; }
                        return Err(());
                    }
                    return reset(style, parent, name, budget, known, parent_known, false);
                }
            };
            if parser_storage(substituted.len(), budget).is_err() {
                if name == "font" { *known = false; }
                return Err(());
            }
            substituted.as_str()
        } else { declaration.value.as_str() };
        if name == "font" && source.as_bytes().windows(5).any(|part| part.eq_ignore_ascii_case(b"calc(")) {
            // Cold shorthand validates and applies both size and leading.
            // Reserve four complete parses before either parser allocates;
            // cache hits fund each actual component application above.
            let (work, copies) = sizing_math::cost(source);
            if budget.work(work.saturating_mul(4)).and_then(|_| budget.copy(copies.saturating_mul(4))).is_err() {
                *known = false;
                return Err(());
            }
        }
        let parsed = Parsed::parse(name, source, parent_weight);
        if !variable {
            if let Some(key) = key { cache.remember(key, &parsed, budget); }
        }
        (parsed, variable)
    };
    let accepted = match parsed {
        Parsed::Initial => return reset(style, None, name, budget, known, parent_known, true),
        Parsed::Inherit => return reset(style, parent, name, budget, known, parent_known, true),
        Parsed::Family(families) => {
            style.font_families = families;
            true
        }
        Parsed::Weight(weight) => {
            style.font_weight = weight;
            style.bold = weight >= 600;
            true
        }
        Parsed::Italic(italic) => {
            style.italic = italic;
            true
        }
        Parsed::Shorthand((size, line, families, weight, italic)) => {
            let parent_size = parent.map_or(INITIAL_FONT_SIZE, |parent| parent.font_size);
            if let Some(length) = font_size_length(&size) {
                let size_value=font_size_computed(length,parent_size,style.root_font_size,environment);
                let parent_line = parent.map_or(LineHeight::Normal, |parent| parent.line_height);
                let leading = line.as_deref().and_then(|line| line_height::literal(line, parent_line))
                    .unwrap_or(LineHeight::Normal);
                style.font_size = size_value.unwrap_or(parent_size);
                style.font_families = families;
                style.font_weight = weight;
                style.bold = weight >= 600;
                style.italic = italic;
                style.line_height = leading;
                style.line_height_known = !line.as_deref().is_some_and(|line|matches!(line,"inherit"|"unset"|"revert"|"revert-layer"))
                    || parent.is_none_or(|parent|parent.line_height_known);
                *known = size_value.is_some() && font_size_available(&size, parent_known, root_known);
                true
            } else { false }
        }
        Parsed::Invalid => false,
    };
    if !accepted && variable {
        reset(style, parent, name, budget, known, parent_known, true)
    } else { Ok(accepted) }
}
