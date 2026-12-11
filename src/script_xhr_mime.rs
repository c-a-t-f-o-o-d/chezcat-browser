//! Original finite MIME parsing/serialization for native XHR text handling.
use crate::http::script_request::token;
pub(super) struct Mime {
    pub essence: String,
    pub parameters: Vec<(String, String)>,
}
fn copy(text: &str) -> Result<String, String> {
    let mut next = String::new();
    next.try_reserve_exact(text.len())
        .map_err(|_| "Could not reserve MIME text.")?;
    next.push_str(text);
    Ok(next)
}
const ESSENCE_SCAN_BYTES: usize = 4096;

pub(super) struct Essence<'a> {
    kind: &'a str,
    subtype: &'a str,
    tail: &'a str,
    end: usize,
}

fn find_essence_byte<E>(
    source: &[u8], byte: u8, check: &mut impl FnMut() -> Result<(), E>,
) -> Result<Option<usize>, E> {
    for (index, batch) in source.chunks(ESSENCE_SCAN_BYTES).enumerate() {
        check()?;
        if let Some(offset) = batch.iter().position(|&value| value == byte) {
            return Ok(Some(index * ESSENCE_SCAN_BYTES + offset));
        }
    }
    Ok(None)
}

fn trim_subtype_end<'a, E>(
    source: &'a str, check: &mut impl FnMut() -> Result<(), E>,
) -> Result<&'a str, E> {
    let mut end = source.len();
    for batch in source.as_bytes().rchunks(ESSENCE_SCAN_BYTES) {
        check()?;
        let start = end - batch.len();
        if let Some(offset) = batch.iter().rposition(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n')) {
            return Ok(&source[..start + offset + 1]);
        }
        end = start;
    }
    Ok("")
}

fn valid_essence_token<E>(
    text: &str, check: &mut impl FnMut() -> Result<(), E>,
) -> Result<bool, E> {
    for batch in text.as_bytes().chunks(ESSENCE_SCAN_BYTES) {
        check()?;
        // MIME type tokens are ASCII. An invalid UTF-8 slice can only have
        // come from a token that the shared HTTP token predicate rejects.
        if !std::str::from_utf8(batch).is_ok_and(token) {
            return Ok(false);
        }
    }
    Ok(!text.is_empty())
}

// The native MIME parser rejects only at the type/subtype step. Invalid
// parameters are ignored. Callers that need only validity can stop here
// without allocating a table for parameters they would discard.
pub(super) fn inspect_trimmed_essence<E>(
    source: &str, mut check: impl FnMut() -> Result<(), E>,
) -> Result<Option<Essence<'_>>, E> {
    let Some(slash) = find_essence_byte(source.as_bytes(), b'/', &mut check)? else {
        return Ok(None);
    };
    let kind = &source[..slash];
    let tail = &source[slash + 1..];
    let end = find_essence_byte(tail.as_bytes(), b';', &mut check)?.unwrap_or(tail.len());
    let subtype = trim_subtype_end(&tail[..end], &mut check)?;
    if !valid_essence_token(kind, &mut check)? || !valid_essence_token(subtype, &mut check)? {
        return Ok(None);
    }
    Ok(Some(Essence { kind, subtype, tail, end }))
}

pub(super) fn parse(source: &str) -> Result<Option<Mime>, String> {
    let source = source.trim_matches([' ', '\t', '\r', '\n']);
    let Some(Essence { kind, subtype, tail, end }) =
        inspect_trimmed_essence(source, || Ok::<(), String>(()))? else {
            return Ok(None);
        };
    let mut essence = copy(kind)?;
    essence.make_ascii_lowercase();
    essence
        .try_reserve(1 + subtype.len())
        .map_err(|_| "Could not reserve MIME essence.")?;
    essence.push('/');
    let mut lower = copy(subtype)?;
    lower.make_ascii_lowercase();
    essence.push_str(&lower);
    let mut parameters = Vec::<(String, String)>::new();
    let mut names = std::collections::HashSet::<String>::new();
    let bytes = tail.as_bytes();
    let mut at = end;
    while at < bytes.len() {
        at += 1;
        while at < bytes.len() && matches!(bytes[at], b' ' | b'\t' | b'\r' | b'\n') {
            at += 1;
        }
        let start = at;
        while at < bytes.len() && !matches!(bytes[at], b';' | b'=') {
            at += 1;
        }
        let mut name = copy(&tail[start..at])?;
        name.make_ascii_lowercase();
        if at == bytes.len() {
            break;
        }
        if bytes[at] == b';' {
            continue;
        }
        at += 1;
        let mut value = String::new();
        if at < bytes.len() && bytes[at] == b'"' {
            at += 1;
            while at < bytes.len() {
                if bytes[at] == b'"' {
                    at += 1;
                    break;
                }
                if bytes[at] == b'\\' && at + 1 < bytes.len() {
                    at += 1;
                }
                let character = tail[at..].chars().next().unwrap();
                value
                    .try_reserve(character.len_utf8())
                    .map_err(|_| "Could not reserve MIME parameter.")?;
                value.push(character);
                at += character.len_utf8();
            }
            while at < bytes.len() && bytes[at] != b';' {
                at += 1;
            }
        } else {
            let start = at;
            while at < bytes.len() && bytes[at] != b';' {
                at += 1;
            }
            value = copy(tail[start..at].trim_end_matches([' ', '\t', '\r', '\n']))?;
            if value.is_empty() {
                continue;
            }
        }
        if !token(&name)
            || !value.chars().all(|character| {
                character == '\t'
                    || (' '..='~').contains(&character)
                    || ('\u{80}'..='\u{ff}').contains(&character)
            })
            || names.contains(&name)
        {
            continue;
        }
        parameters
            .try_reserve(1)
            .map_err(|_| "Could not reserve MIME parameter entry.")?;
        names
            .try_reserve(1)
            .map_err(|_| "Could not reserve MIME parameter names.")?;
        names.insert(copy(&name)?);
        parameters.push((name, value));
    }
    Ok(Some(Mime {
        essence,
        parameters,
    }))
}

#[cfg(test)]
mod essence_tests {
    use super::*;

    #[test]
    fn multipart_mime_validity_matches_the_native_parser_and_can_be_interrupted() {
        for source in ["", "text/plain", "text/plain  ;bad", "text/plain; a=\"unclosed",
                       " text/plain", "a /b", "a/ b", "text/plain,other", "text/plain; \u{fffd}"] {
            let trimmed = source.trim_matches([' ', '\t', '\r', '\n']);
            let checked = inspect_trimmed_essence(trimmed, || Ok::<(), ()>(())).unwrap();
            assert_eq!(checked.is_some(), parse(source).unwrap().is_some(), "{source}");
        }
        let long_subtype = format!("text/{}", "A".repeat(ESSENCE_SCAN_BYTES * 3));
        let mut batches = 0;
        let checked = inspect_trimmed_essence(&long_subtype, || {
            batches += 1;
            if batches == 3 { Err("interrupted") } else { Ok(()) }
        });
        assert!(matches!(checked, Err("interrupted")));
    }
}

// Fetch combines repeated Content-Type fields with commas. Quoted parameters
// can contain commas and escaped quotes, so only top-level commas split values.
pub(super) fn extract_content_type(value: &str) -> Result<Option<Mime>, String> {
    let values = crate::http::comma_separated_field_members(value);
    let mut result: Option<Mime> = None;
    let mut charset = None;
    for value in values {
        let Some(parsed) = parse(value)?.filter(|mime| mime.essence != "*/*") else {
            continue;
        };
        if result.as_ref().is_none_or(|previous| previous.essence != parsed.essence) {
            charset = parsed.charset().map(copy).transpose()?;
        }
        result = Some(parsed);
    }
    if let Some((mime, charset)) = result.as_mut().zip(charset) {
        if mime.charset().is_none() {
            mime.parameters.try_reserve(1).map_err(|_| "Could not reserve MIME charset entry.")?;
            mime.parameters.push((copy("charset")?, charset));
        }
    }
    Ok(result)
}

impl Mime {
    pub(super) fn charset(&self) -> Option<&str> {
        self.parameters
            .iter()
            .find(|(name, _)| name == "charset")
            .map(|(_, value)| value.as_str())
    }
    pub(super) fn force_utf8(&mut self) -> bool {
        if let Some((_, value)) = self
            .parameters
            .iter_mut()
            .find(|(name, _)| name == "charset")
        {
            if !value.eq_ignore_ascii_case("utf-8") {
                *value = "UTF-8".into();
                return true;
            }
        }
        false
    }
    pub(super) fn serialize(&self) -> Result<String, String> {
        let mut text = copy(&self.essence)?;
        for (name, value) in &self.parameters {
            let reserve = name
                .len()
                .checked_add(value.len().saturating_mul(2))
                .and_then(|size| size.checked_add(4))
                .ok_or("MIME serialization overflow.")?;
            text.try_reserve(reserve)
                .map_err(|_| "Could not reserve serialized MIME value.")?;
            text.push(';');
            text.push_str(name);
            text.push('=');
            if token(value) {
                text.push_str(value);
            } else {
                text.push('"');
                for character in value.chars() {
                    if matches!(character, '"' | '\\') {
                        text.push('\\');
                    }
                    text.push(character);
                }
                text.push('"');
            }
        }
        Ok(text)
    }
}
