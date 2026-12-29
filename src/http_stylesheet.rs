//! What only a style sheet asks of its addresses and of its answer.
use super::*;

pub(crate) fn check_request(
    origin: &Origin,
    target: &HttpUrl,
) -> Result<(), String> {
    if origin.is_secure() && !target.secure {
        return Err("HTTPS stylesheets cannot use an unencrypted HTTP source.".into());
    }
    Ok(())
}

/// `crossed` says whether the request has been at another origin.
pub(super) fn check_response(response: &Response, crossed: bool) -> Result<(), String> {
    if !(200..300).contains(&response.status) {
        return Err(format!("HTTP {} while fetching a stylesheet.", response.status));
    }
    if response.status == 206 || response.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-range")) {
        return Err("Stylesheets require a complete response; unsolicited partial content is not supported.".into());
    }
    let has_content_type = response.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    let content_type = response_content_type(&response.headers).unwrap_or("");
    let mime = content_type.split(';').next().unwrap_or("").trim();
    // Fetch uses the first decoded X-Content-Type-Options member. A
    // same-origin legacy sheet may omit Content-Type only when its server
    // has not explicitly opted into nosniff.
    let nosniff = response.headers.iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("x-content-type-options"))
        .flat_map(|(_, value)| comma_separated_field_members(value))
        .next()
        .is_some_and(|value| value.trim_matches([' ', '\t']).eq_ignore_ascii_case("nosniff"));
    if !mime.eq_ignore_ascii_case("text/css") && (crossed || has_content_type || nosniff) {
        return Err(if nosniff {
            "X-Content-Type-Options nosniff requires a text/css stylesheet Content-Type.".into()
        } else if mime.is_empty() {
            "Cross-origin stylesheets require an unambiguous text/css Content-Type.".into()
        } else {
            "Stylesheet response has an unsupported Content-Type; text/css is required.".into()
        });
    }
    // The same-origin initial loader's existing missing-type subset stays
    // available. Dynamic callers retain their stricter text/css check.
    Ok(())
}

#[cfg(test)]
#[path = "http_stylesheet_tests.rs"]
pub(super) mod tests;
