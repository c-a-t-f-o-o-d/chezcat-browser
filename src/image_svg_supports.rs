//! Conditions of @supports rules in the style sheets of SVG images.
//! https://www.w3.org/TR/css-conditional-3/#at-supports
use super::*;
use crate::css::selector_names::Namespaces;

const MAX_NESTING: usize = 16;

/// Whether a condition holds. An invalid condition does not.
pub(super) fn holds(text: &str, names: &Namespaces) -> bool {
    condition(text, 0, names).unwrap_or(false)
}

/// The rest of a text after a keyword that ends at a space or a bracket.
fn keyword<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let rest = text.get(word.len()..)?;
    (text[..word.len()].eq_ignore_ascii_case(word) && rest.starts_with(|c: char| c.is_ascii_whitespace())).then(|| rest.trim_start())
}

fn condition(text: &str, depth: usize, names: &Namespaces) -> Option<bool> {
    let text = text.trim();
    if let Some(rest) = keyword(text, "not") {
        let (value, rest) = term(rest, depth, names)?;
        return rest.is_empty().then_some(!value);
    }
    let (mut value, mut rest) = term(text, depth, names)?;
    let mut operator = None;
    while !rest.is_empty() {
        let (all, tail) = match (keyword(rest, "and"), keyword(rest, "or")) {
            (Some(tail), _) => (true, tail),
            (_, Some(tail)) => (false, tail),
            _ => return None,
        };
        // Both operators in one list need brackets.
        if *operator.get_or_insert(all) != all {
            return None;
        }
        let (next, tail) = term(tail, depth, names)?;
        value = if all { value && next } else { value || next };
        rest = tail;
    }
    Some(value)
}

/// One bracketed condition, declaration or function, and the text after it.
fn term<'a>(text: &'a str, depth: usize, names: &Namespaces) -> Option<(bool, &'a str)> {
    if depth >= MAX_NESTING {
        return None;
    }
    let (name, body) = text.split_once('(')?;
    let end = stylesheet::find(body, &[')'])?;
    let (body, rest) = (body[..end].trim(), body[end + 1..].trim_start());
    let value = if name.eq_ignore_ascii_case("selector") {
        selector::parse(body, names).is_ok()
    } else if !name.is_empty() {
        if !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            return None;
        }
        false
    } else if body.starts_with('(') || keyword(body, "not").is_some() || body.split_once('(').is_some_and(|(name, _)| !name.contains(':')) {
        condition(body, depth + 1, names)?
    } else {
        body.split_once(':').is_some_and(|(key, value)| declaration(key.trim(), value.trim()))
    };
    Some((value, rest))
}

/// Whether drawings follow a declaration.
pub(crate) fn declaration(key: &str, value: &str) -> bool {
    if key.starts_with("--") {
        return true;
    }
    let key = key.to_ascii_lowercase();
    let value = match value.rsplit_once('!') {
        Some((value, priority)) if priority.trim().eq_ignore_ascii_case("important") => value.trim_end(),
        _ => value,
    };
    if value.is_empty() {
        return false;
    }
    match key.as_str() {
        "display" => matches!(value.to_ascii_lowercase().as_str(), "none" | "inline" | "block" | "inline-block" | "contents" | "flex"
            | "inline-flex" | "grid" | "inline-grid" | "flow-root" | "list-item" | "table" | "inline-table" | "inherit" | "initial" | "unset" | "revert"),
        "font-size" => geometry::computed_font_size(value, &Style::default(), true).is_ok_and(|size| size.is_some()),
        "color" | "fill" | "stroke" | "vector-effect" => presentation::validity(&key, value) == presentation::Validity::Valid,
        _ if geometry::property(&key).is_some() => ComputedValues::valid("", &key, value, false).unwrap_or(false),
        _ => presentation::index(&key).is_some() && presentation::validity(&key, value) == presentation::Validity::Valid,
    }
}
