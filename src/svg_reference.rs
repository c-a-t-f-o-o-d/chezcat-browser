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
    let (target, rest) = address(text)?;
    let target = fragment(target).filter(|id| !id.contains(char::is_whitespace)).unwrap_or("");
    Some((target, rest.trim()))
}

/// Read the url() at the start of a value and return its address and the rest.
fn address(text: &str) -> Option<(&str, &str)> {
    if !text.get(..4)?.eq_ignore_ascii_case("url(") {
        return None;
    }
    let body = text[4..].trim_start();
    Some(match body.as_bytes().first()? {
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
    })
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

/// Surrounds the owner of an address in the name that stands for an element of
/// another file, so that it never meets an identifier of the page.
const FILE: char = '\u{f8fe}';
/// Surrounds a character of such a name that `url()` cannot hold.
const ESCAPE: char = '\u{f8fd}';

/// Give each element of another file in a value a local name. It keeps the
/// address and the style sheet that the address is relative to.
pub(crate) fn named(value: &str, sheet: Option<usize>) -> std::borrow::Cow<'_, str> {
    let start = |text: &str| text.as_bytes().windows(4).position(|part| part.eq_ignore_ascii_case(b"url("));
    if start(value).is_none() {
        return value.into();
    }
    let mut out = String::with_capacity(value.len() + 16);
    let mut rest = value;
    while let Some(at) = start(rest) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some((address, after)) = address(rest) else { break };
        // A picture has no fragment, and data has no site.
        let element = address.split_once('#').is_some_and(|(file, id)| !file.is_empty() && !id.is_empty());
        if element && !crate::image_data::is_data(address) {
            out.push_str("url(\"#");
            out.push(FILE);
            if let Some(sheet) = sheet { out.push_str(&sheet.to_string()); }
            out.push(FILE);
            for c in address.chars() {
                if c.is_whitespace() || matches!(c, '(' | ')' | '"' | '\'') {
                    out.push_str(&format!("{ESCAPE}{:x}{ESCAPE}", c as u32));
                } else {
                    out.push(c);
                }
            }
            out.push_str("\")");
        } else {
            out.push_str(&rest[..rest.len() - after.len()]);
        }
        rest = after;
    }
    out.push_str(rest);
    out.into()
}

/// The style sheet and address behind a name for an element of another file.
pub(crate) fn outside(name: &str) -> Option<(Option<usize>, String)> {
    let (sheet, text) = name.strip_prefix(FILE)?.split_once(FILE)?;
    let mut address = String::with_capacity(text.len());
    for (at, part) in text.split(ESCAPE).enumerate() {
        if at % 2 == 0 { address.push_str(part); } else { address.push(char::from_u32(u32::from_str_radix(part, 16).ok()?)?); }
    }
    Some((sheet.parse().ok(), address))
}

/// Whether a name stands for an element of another file.
pub(crate) fn is_outside(name: &str) -> bool {
    name.starts_with(FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_reference_names_keep_their_address_and_style_sheet() {
        for (value, sheet, address) in [
            ("url(a.svg#b)", None, "a.svg#b"), ("URL( 'a (1).svg#b' ) red", Some(7), "a (1).svg#b"),
            ("url(\"it's.svg?q=1#b\")", Some(0), "it's.svg?q=1#b"), ("blur(2px) url(https://example.invalid/a.svg#b)", None, "https://example.invalid/a.svg#b"),
        ] {
            let text = named(value, sheet);
            let names: Vec<&str> = local_urls(&text).collect();
            assert_eq!(names.len(), 1, "{value}");
            assert!(is_outside(names[0]));
            assert_eq!(outside(names[0]), Some((sheet, address.to_owned())), "{value}");
        }
        assert!(named("url(a.svg#b) red", None).ends_with("\") red"));
        for same in ["none", "url(#a)", "url(picture.png)", "url(a.svg#)", "url()", "url('a.svg#b)", "url(data:image/svg+xml,x#b)", "red"] {
            assert_eq!(named(same, None), same);
        }
        assert_eq!(local_urls(&named("url(a.svg#b) url(#c) url(d.svg#e)", None)).count(), 3);
        for bad in ["a", "\u{f8fe}", "\u{f8fe}\u{f8fe}\u{f8fd}zz\u{f8fd}"] { assert_eq!(outside(bad), None); }
    }
}
