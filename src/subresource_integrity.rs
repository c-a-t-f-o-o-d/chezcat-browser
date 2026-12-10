use crate::csp::{base64, base64_digit};
use crate::crypto_hash::Sha256;
use crate::crypto_sha512::{sha384_checked, sha512_checked};

const CHECK_BYTES: usize = 64 * 1024;

pub(crate) const INELIGIBLE: &str = "Subresource Integrity requires an eligible response.";
const MISMATCH: &str = "Subresource Integrity digest did not match.";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Algorithm {
    Sha256,
    Sha384,
    Sha512,
}

fn whitespace(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\u{000c}' | '\r' | ' ')
}

pub(crate) fn declaration(value: Option<&str>) -> Option<&str> {
    value.map(|value| value.trim_matches(whitespace)).filter(|value| !value.is_empty())
}

fn token<'a>(
    value: &'a str,
    check: &impl Fn() -> Result<(), String>,
) -> Result<Option<(Algorithm, &'a str)>, String> {
    const PREFIX_LEN: usize = "sha256-".len();
    let algorithm = match value.get(..PREFIX_LEN) {
        Some("sha256-") => Algorithm::Sha256,
        Some("sha384-") => Algorithm::Sha384,
        Some("sha512-") => Algorithm::Sha512,
        _ => return Ok(None),
    };
    let rest = &value[PREFIX_LEN..];
    if !rest.as_bytes().first().is_some_and(|&byte| base64_digit(byte)) {
        return Ok(None);
    }
    let mut digest_end = None;
    let mut padding = 0;
    for (batch_index, batch) in rest.as_bytes().chunks(CHECK_BYTES).enumerate() {
        check()?;
        for (index, &byte) in batch.iter().enumerate() {
            match byte {
                visible if digest_end.is_some() && visible.is_ascii_graphic() => {}
                b'?' if digest_end.is_none() => digest_end = Some(batch_index * CHECK_BYTES + index),
                b'=' if digest_end.is_none() && padding < 2 => padding += 1,
                digit if digest_end.is_none() && padding == 0 && base64_digit(digit) => {}
                _ => return Ok(None),
            }
        }
    }
    let end = digest_end.unwrap_or(rest.len());
    Ok(Some((algorithm, &rest[..end])))
}

fn visit_tokens<'a>(
    metadata: &'a str,
    check: &impl Fn() -> Result<(), String>,
    mut visit: impl FnMut(Algorithm, &'a str),
) -> Result<(), String> {
    let mut start = 0;
    let mut next_check = 0;
    for (index, ch) in metadata.char_indices() {
        if index >= next_check {
            check()?;
            next_check = index.saturating_add(CHECK_BYTES);
        }
        if whitespace(ch) {
            if let Some((algorithm, digest)) = token(&metadata[start..index], check)? {
                visit(algorithm, digest);
            }
            start = index + 1;
        }
    }
    if let Some((algorithm, digest)) = token(&metadata[start..], check)? {
        visit(algorithm, digest);
    }
    check()
}

/// Check an already captured, nonempty declaration against bytes after HTTP
/// content decoding and before script character decoding.
pub(crate) fn verify(
    metadata: &str,
    eligible: bool,
    bytes: &[u8],
    check: &impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    if !eligible {
        return Err(INELIGIBLE.to_owned());
    }
    let mut strongest = None;
    visit_tokens(metadata, check, |algorithm, _| {
        strongest = strongest.max(Some(algorithm));
    })?;
    let Some(strongest) = strongest else {
        return Ok(());
    };
    let actual = match strongest {
        Algorithm::Sha256 => {
            let mut hasher = Sha256::new();
            for batch in bytes.chunks(CHECK_BYTES) {
                check()?;
                hasher.update(batch)?;
            }
            base64(&hasher.finalize())
        }
        Algorithm::Sha384 => base64(&sha384_checked(bytes, check)?),
        Algorithm::Sha512 => base64(&sha512_checked(bytes, check)?),
    };
    let mut matched = false;
    visit_tokens(metadata, check, |algorithm, expected| {
        matched |= algorithm == strongest && expected == actual;
    })?;
    if matched {
        Ok(())
    } else {
        Err(MISMATCH.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn check() -> Result<(), String> {
        Ok(())
    }

    const SHA256: &str = "sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=";
    const SHA384: &str = "sha384-ywB1P0WjXou1oD1pmsZQBycsMqsO3tFjGotgWkP/W+2AhgcroefMI1i67KE0yCWn";
    const SHA512: &str = "sha512-3a81oZNherrMQXNJriBBMRLm+k6JqX6iCp7u5ktV05ohkpkqJ0/BqDa6PCOj/uu9RU1EI2Q86A4qmslPpUyknw==";

    #[test]
    fn integrity_uses_only_the_strongest_supported_algorithm_and_all_its_alternatives() {
        for metadata in [SHA256, SHA384, SHA512] {
            assert_eq!(verify(metadata, true, b"abc", &check), Ok(()));
            assert_eq!(verify(metadata, true, b"abcd", &check).unwrap_err(), MISMATCH);
        }
        assert_eq!(verify(&format!("{SHA256} sha512-bad"), true, b"abc", &check).unwrap_err(), MISMATCH);
        assert_eq!(verify(&format!("sha512-bad {SHA512}?future {SHA256}"), true, b"abc", &check), Ok(()));
        assert_eq!(verify(&format!("{SHA256} sha512-!"), true, b"abc", &check), Ok(()));
    }

    #[test]
    fn integrity_rejects_ineligible_responses_before_matching() {
        assert_eq!(declaration(Some(" \t\n\u{000c}\r")), None);
        let unsupported = "md5-do-not-use";
        assert_eq!(verify(unsupported, true, b"abc", &check), Ok(()));
        assert_eq!(verify(unsupported, false, b"abc", &check).unwrap_err(), INELIGIBLE);
        assert_eq!(verify(SHA512, false, b"abc", &check).unwrap_err(), INELIGIBLE);
    }

    #[test]
    fn integrity_can_cancel_between_batches_of_metadata_and_response_bytes() {
        let bytes = vec![0; 3 * CHECK_BYTES];
        for metadata in [SHA256, SHA384, SHA512] {
            let calls = Cell::new(0);
            let canceled_during_hash = || {
                calls.set(calls.get() + 1);
                if calls.get() == 5 { Err("Canceled during integrity hashing".into()) } else { Ok(()) }
            };
            assert_eq!(
                verify(metadata, true, &bytes, &canceled_during_hash).unwrap_err(),
                "Canceled during integrity hashing",
            );
        }
        let metadata = "x".repeat(3 * CHECK_BYTES);
        let calls = Cell::new(0);
        let canceled_during_scan = || {
            calls.set(calls.get() + 1);
            if calls.get() == 2 { Err("Canceled during integrity metadata scan".into()) } else { Ok(()) }
        };
        assert_eq!(verify(&metadata, true, b"", &canceled_during_scan).unwrap_err(), "Canceled during integrity metadata scan");

        let token = format!("sha256-{}", "x".repeat(3 * CHECK_BYTES));
        let calls = Cell::new(0);
        let canceled_during_validation = || {
            calls.set(calls.get() + 1);
            if calls.get() == 6 { Err("Canceled during integrity token validation".into()) } else { Ok(()) }
        };
        assert_eq!(
            verify(&token, true, b"", &canceled_during_validation).unwrap_err(),
            "Canceled during integrity token validation",
        );
    }
}
