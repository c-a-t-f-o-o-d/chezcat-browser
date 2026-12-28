//! Environment variables, which a page uses with `env()`.
//! https://www.w3.org/TR/css-env-1/
use super::syntax;

/// A use of an environment variable: its value, and the text that stands in
/// for a variable that does not exist.
pub(super) struct Use<'a> {
    pub(super) value: Option<&'static str>,
    pub(super) fallback: Option<&'a str>,
}

/// Read what stands between the brackets of `env()`: a name, whole numbers for
/// the dimensions of the variable, and a fallback behind a comma.
/// https://www.w3.org/TR/css-env-1/#env-function
pub(super) fn read(text: &str) -> Option<Use<'_>> {
    let comma = syntax::find(text, 0, |byte| byte == b',');
    let fallback = text.get(comma + 1..);
    if fallback.is_some_and(|fallback| !syntax::whole(fallback)) { return None; }
    let head = super::without_comments(&text[..comma]);
    let head = syntax::trim(&head);
    let (name, end) = syntax::name_at(head, 0)?;
    if ["inherit", "initial", "unset", "revert", "revert-layer", "default"].iter().any(|word| name.eq_ignore_ascii_case(word)) { return None; }
    let places = &head[end..];
    if !places.is_empty() && !places.starts_with(|c: char| c.is_ascii_whitespace()) { return None; }
    let mut dimensions = 0usize;
    for place in places.split_ascii_whitespace() {
        let digits = place.strip_prefix('+').unwrap_or(place);
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
        dimensions += 1;
    }
    Some(Use { value: value(&name).filter(|_| dimensions == 0), fallback })
}

/// The value of a variable without dimensions. The variables with two exist
/// only where a fold or a gap divides the window, and this window is one whole
/// rectangle without covered edges. It has its own zoom, which changes the
/// size of the page and not only that of its text.
/// https://www.w3.org/TR/css-env-1/#environment
fn value(name: &str) -> Option<&'static str> {
    Some(match name {
        "safe-area-inset-top" | "safe-area-inset-right" | "safe-area-inset-bottom" | "safe-area-inset-left"
        | "safe-area-max-inset-top" | "safe-area-max-inset-right" | "safe-area-max-inset-bottom" | "safe-area-max-inset-left" => "0px",
        "preferred-text-scale" => "1",
        _ => return None,
    })
}
