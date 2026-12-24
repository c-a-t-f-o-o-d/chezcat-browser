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
