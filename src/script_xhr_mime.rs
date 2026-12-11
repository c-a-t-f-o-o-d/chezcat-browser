//! Original finite MIME parsing/serialization for native XHR text handling.
use crate::http::script_request::token;
use std::collections::{HashMap, hash_map::RandomState};
use std::hash::{BuildHasher, Hasher};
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

fn skip_while(
    bytes: &[u8], at: usize, predicate: impl Fn(u8) -> bool,
    check: &mut impl FnMut() -> Result<(), String>,
) -> Result<usize, String> {
    for (index, batch) in bytes[at..].chunks(ESSENCE_SCAN_BYTES).enumerate() {
        check()?;
        if let Some(offset) = batch.iter().position(|&byte| !predicate(byte)) {
            return Ok(at + index * ESSENCE_SCAN_BYTES + offset);
        }
    }
    Ok(bytes.len())
}

fn append_checked(
    output: &mut String, text: &str, lower: bool,
    check: &mut impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    output.try_reserve_exact(text.len()).map_err(|_| "Could not reserve MIME text.")?;
    let mut start = 0;
    while start < text.len() {
        check()?;
        let mut end = start.saturating_add(ESSENCE_SCAN_BYTES).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let before = output.len();
        output.push_str(&text[start..end]);
        if lower {
            output[before..].make_ascii_lowercase();
        }
        start = end;
    }
    Ok(())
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
    parse_checked(source, 0, || Ok(()))
}

pub(super) fn parse_checked(
    source: &str, reserved_slots: usize, mut check: impl FnMut() -> Result<(), String>,
) -> Result<Option<Mime>, String> {
    let whitespace = |byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n');
    let start = skip_while(source.as_bytes(), 0, whitespace, &mut check)?;
    let source = trim_subtype_end(&source[start..], &mut check)?;
    let Some(Essence { kind, subtype, tail, end }) =
        inspect_trimmed_essence(source, &mut check)? else {
            return Ok(None);
        };
    let mut essence = String::new();
    essence
        .try_reserve_exact(kind.len() + 1 + subtype.len())
        .map_err(|_| "Could not reserve MIME essence.")?;
    append_checked(&mut essence, kind, true, &mut check)?;
    essence.push('/');
    append_checked(&mut essence, subtype, true, &mut check)?;
    let mut parameters = Vec::<(String, String)>::new();
    // Hash parameter names in checked batches. The table only hashes fixed
    // size keys, and the collision chain still checks exact name equality.
    let fingerprint_builder = RandomState::new();
    let mut names = HashMap::<u64, usize>::new();
    let mut previous = Vec::<Option<usize>>::new();
    if reserved_slots != 0 {
        // FileReader provides a metered upper bound on the entry count.
        // This keeps resizing out of its author-sized metadata scan.
        check()?;
        parameters.try_reserve_exact(reserved_slots).map_err(|_| "Could not reserve MIME parameter entries.")?;
        previous.try_reserve_exact(reserved_slots).map_err(|_| "Could not reserve MIME name links.")?;
        names.try_reserve(reserved_slots).map_err(|_| "Could not reserve MIME parameter names.")?;
    }
    let bytes = tail.as_bytes();
    let mut at = end;
    while at < bytes.len() {
        at = skip_while(bytes, at + 1, whitespace, &mut check)?;
        let start = at;
        at = skip_while(bytes, at, |byte| !matches!(byte, b';' | b'='), &mut check)?;
        if at == bytes.len() {
            break;
        }
        if bytes[at] == b';' {
            continue;
        }
        let mut name = String::new();
        append_checked(&mut name, &tail[start..at], true, &mut check)?;
        at += 1;
        let mut value = String::new();
        if at < bytes.len() && bytes[at] == b'"' {
            at += 1;
            let mut next_check = at;
            while at < bytes.len() {
                if at >= next_check {
                    check()?;
                    next_check = at.saturating_add(ESSENCE_SCAN_BYTES);
                }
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
            at = skip_while(bytes, at, |byte| byte != b';', &mut check)?;
        } else {
            let start = at;
            at = skip_while(bytes, at, |byte| byte != b';', &mut check)?;
            let text = trim_subtype_end(&tail[start..at], &mut check)?;
            if text.is_empty() {
                continue;
            }
            append_checked(&mut value, text, false, &mut check)?;
        }
        let mut next_check = 0;
        let mut valid = true;
        for (offset, character) in value.char_indices() {
            if offset >= next_check {
                check()?;
                next_check = offset.saturating_add(ESSENCE_SCAN_BYTES);
            }
            if character != '\t' && !(' '..='~').contains(&character)
                && !('\u{80}'..='\u{ff}').contains(&character) {
                valid = false;
                break;
            }
        }
        if !valid || !valid_essence_token(&name, &mut check)? {
            continue;
        }
        let mut hasher = fingerprint_builder.build_hasher();
        for batch in name.as_bytes().chunks(ESSENCE_SCAN_BYTES) {
            check()?;
            hasher.write(batch);
        }
        let fingerprint = hasher.finish();
        let head = names.get(&fingerprint).copied();
        let mut candidate = head;
        while let Some(index) = candidate {
            check()?;
            let key = &parameters[index].0;
            if key.len() == name.len() {
                let mut same = true;
                for (left, right) in key.as_bytes().chunks(ESSENCE_SCAN_BYTES)
                    .zip(name.as_bytes().chunks(ESSENCE_SCAN_BYTES))
                {
                    check()?;
                    if left != right {
                        same = false;
                        break;
                    }
                }
                if same {
                    break;
                }
            }
            candidate = previous[index];
        }
        if candidate.is_some() {
            continue;
        }
        parameters
            .try_reserve(1)
            .map_err(|_| "Could not reserve MIME parameter entry.")?;
        names
            .try_reserve(1)
            .map_err(|_| "Could not reserve MIME parameter names.")?;
        previous.try_reserve(1).map_err(|_| "Could not reserve MIME name link.")?;
        names.insert(fingerprint, parameters.len());
        previous.push(head);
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

    #[test]
    fn mime_parameter_scan_can_be_interrupted_inside_one_field() {
        let value = "v".repeat(ESSENCE_SCAN_BYTES * 16);
        for input in [format!("text/plain;p={value}"), format!("text/plain;p=\"{value}\"")] {
            let mut checks = 0;
            let result = parse_checked(&input, 1, || {
                checks += 1;
                if checks == 17 { Err("interrupted".to_owned()) } else { Ok(()) }
            });
            assert!(matches!(result, Err(error) if error == "interrupted"));
            assert_eq!(parse(&input).unwrap().unwrap().parameters[0].1, value);
        }
    }

    #[test]
    fn mime_parameter_names_are_checked_and_keep_the_first_value() {
        use std::fmt::Write;
        let name = "a".repeat(ESSENCE_SCAN_BYTES * 4);
        let mut input = format!("text/plain;{name}=first");
        for index in 0..256 {
            write!(&mut input, ";p{index}=extra").unwrap();
        }
        write!(&mut input, ";{name}=duplicate").unwrap();
        let parsed = parse_checked(&input, 258, || Ok(())).unwrap().unwrap();
        assert_eq!(parsed.parameters.len(), 257);
        assert_eq!(parsed.parameters[0], (name, "first".into()));
        let mut checks = 0;
        let stopped = parse_checked(&input, 258, || {
            checks += 1;
            if checks == 22 { Err("interrupted".to_owned()) } else { Ok(()) }
        });
        assert!(matches!(stopped, Err(error) if error == "interrupted"));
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
