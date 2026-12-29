//! `src` and `unicode-range` of `@font-face`: where the files of a font are and
//! which characters it is for.
//! https://www.w3.org/TR/css-fonts-4/#font-face-src-parsing
use super::*;

/// A source of a font in the order of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum FontSource {
    Local(String),
    Url { url: String },
    /// One that is malformed or not supported, and why.
    Unusable(String),
}

/// Every entry of the list counts for itself.
pub(super) fn read(value: &str) -> Vec<FontSource> {
    let (mut sources, mut start) = (Vec::new(), 0);
    loop {
        let end = syntax::find(value, start, |byte| byte == b',');
        sources.push(entry(value[start..end].trim()).unwrap_or_else(FontSource::Unusable));
        if end == value.len() { return sources; }
        start = end + 1;
    }
}

fn entry(text: &str) -> Result<FontSource, String> {
    let malformed = || format!("src has a malformed entry: {}", text.chars().take(80).collect::<String>());
    let (name, argument, mut rest) = css_function(text).ok_or_else(malformed)?;
    if name.eq_ignore_ascii_case("local") {
        if !rest.trim().is_empty() || generic(argument.trim()) { return Err(malformed()); }
        let mut names = font_families(argument).filter(|names| names.len() == 1).ok_or_else(malformed)?;
        return Ok(FontSource::Local(names.remove(0)));
    }
    if !name.eq_ignore_ascii_case("url") { return Err(malformed()); }
    let url = css_address(argument).filter(|url| !url.is_empty()).ok_or_else(malformed)?;
    if url.len() > 2048 && !crate::image_data::is_data(&url) { return Err("src has an address of more than 2,048 bytes".into()); }
    // The format comes first, and each of the two once.
    let mut unsupported = None;
    for wanted in ["format", "tech"] {
        if rest.trim().is_empty() { break; }
        let (name, argument, behind) = css_function(rest).ok_or_else(malformed)?;
        if !name.eq_ignore_ascii_case(wanted) {
            if wanted == "format" { continue; }
            return Err(malformed());
        }
        let known = if wanted == "format" { format(argument) } else { technologies(argument) }.ok_or_else(malformed)?;
        if !known { unsupported.get_or_insert_with(|| format!("src {wanted}({}) is not implemented", argument.trim().trim_matches(['"', '\'']))); }
        rest = behind;
    }
    if !rest.trim().is_empty() { return Err(malformed()); }
    unsupported.map_or(Ok(FontSource::Url { url }), Err)
}

/// Whether the format can be read, or nothing if this is none. The names of
/// earlier drafts, which many pages use, are strings.
fn format(argument: &str) -> Option<bool> {
    let argument = argument.trim();
    if argument.starts_with(['"', '\'']) { return css_string(argument).map(|name| crate::font::known_format(&name.to_ascii_lowercase())); }
    let name = syntax::only_name(argument)?.to_ascii_lowercase();
    match name.as_str() {
        "collection" | "embedded-opentype" | "opentype" | "svg" | "truetype" | "woff" | "woff2" => Some(crate::font::known_format(&name)),
        _ => None,
    }
}

/// The same for the technologies, all of which must be there.
fn technologies(argument: &str) -> Option<bool> {
    let mut known = true;
    for name in argument.split(',') {
        known &= crate::font::known_technology(&syntax::only_name(name.trim())?)?;
    }
    Some(known)
}

/// A word for a kind of font is no name without quotes.
fn generic(name: &str) -> bool {
    ["serif", "sans-serif", "cursive", "fantasy", "monospace", "system-ui", "math", "ui-serif", "ui-sans-serif", "ui-monospace", "ui-rounded"]
        .iter().any(|word| name.eq_ignore_ascii_case(word))
}

/// The ranges of characters. One that is none makes the whole value invalid.
/// https://www.w3.org/TR/css-fonts-4/#unicode-range-desc
pub(super) fn ranges(value: &str) -> Option<Vec<(u32, u32)>> { value.split(',').map(|range| characters(range.trim())).collect() }

fn characters(text: &str) -> Option<(u32, u32)> {
    if !text.get(..2)?.eq_ignore_ascii_case("u+") { return None; }
    let text = &text[2..];
    let number = |digits: &str| ((1..=6).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok()).flatten();
    let (start, end) = if let Some((start, end)) = text.split_once('-') { (number(start)?, number(end)?) } else {
        // Question marks at the end stand for any digit.
        if text.trim_end_matches('?').contains('?') { return None; }
        (number(&text.replace('?', "0"))?, number(&text.replace('?', "F"))?)
    };
    (start <= end && end <= 0x10ffff).then_some((start, end))
}
