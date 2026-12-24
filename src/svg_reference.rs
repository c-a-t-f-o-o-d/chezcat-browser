//! Borrowed local SVG references shared by DOM admission and the rasterizer.
pub(crate) fn fragment(text:&str)->Option<&str>{text.strip_prefix('#')}

pub(crate) fn effect(text:&str)->Result<Option<&str>,&'static str>{
    let value=text.trim();
    if value=="none"{return Ok(None);}
    let mut inner=value.strip_prefix("url(").and_then(|value|value.strip_suffix(')'))
        .ok_or("SVG clipping and masking support one local url(#id) reference only.")?.trim();
    if inner.starts_with(['\'', '"']) {
        let quote=inner.as_bytes()[0] as char;
        inner=inner[1..].strip_suffix(quote).ok_or("Unclosed quoted SVG effect reference.")?;
    }
    let id=fragment(inner).filter(|id|!id.is_empty()&&!id.contains(|ch:char|ch.is_whitespace()||matches!(ch,'\''|'"'|'('|')')))
        .ok_or("SVG clipping and masking cannot fetch external references.")?;
    Ok(Some(id))
}

/// Read the url() at the start of a value and return its target and the rest.
/// The target is the fragment of a local reference, or empty for all others,
/// which never name an element. None is malformed.
pub(crate) fn leading_url(text: &str) -> Option<(&str, &str)> {
    if !text.get(..4)?.eq_ignore_ascii_case("url(") {
        return None;
    }
    let body = text[4..].trim_start();
    let (target, rest) = match body.as_bytes().first()? {
        quote @ (b'"' | b'\'') => {
            let (target, rest) = body[1..].split_once(*quote as char)?;
            (target, rest.trim_start().strip_prefix(')')?)
        }
        _ => {
            let (target, rest) = body.split_once(')')?;
            let target = target.trim_end();
            if target.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '(')) {
                return None;
            }
            (target, rest)
        }
    };
    let target = fragment(target).filter(|id| !id.contains(char::is_whitespace)).unwrap_or("");
    Some((target, rest.trim()))
}

/// The local targets of every url() in a value.
pub(crate) fn local_urls(text: &str) -> impl Iterator<Item = &str> {
    text.split("url(").skip(1).filter_map(|rest| {
        let inner = rest[..rest.find(')')?].trim().trim_matches(['\'', '"']);
        fragment(inner).filter(|id| !id.is_empty())
    })
}

/// Bound the legacy SVG background hint without enabling background-image
/// filters or accepting URL-bearing values. Shared by DOM admission and draw.
pub(crate) fn passive_background_hint(value: &str) -> bool {
    if value.len() > 256 { return false; }
    let mut words = value.split_ascii_whitespace();
    match words.next() {
        Some("accumulate" | "inherit") => words.next().is_none(),
        Some("new") => {
            let mut count = 0;
            for word in words {
                let Ok(number) = word.parse::<f64>() else { return false };
                if !number.is_finite() || count >= 4 || (count >= 2 && number < 0.0) {
                    return false;
                }
                count += 1;
            }
            count == 0 || count == 4
        }
        _ => false,
    }
}
