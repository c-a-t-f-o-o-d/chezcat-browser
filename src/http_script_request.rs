//! Shared original HTTP transport for script APIs. JavaScript adapters own
//! request lifecycle; HTTP owns real sockets, TLS, cookies and cancellation.
use super::*;

#[path = "http_script_preflight_cache.rs"]
mod preflight_cache;
pub(crate) use preflight_cache::PreflightCache;
use preflight_cache::{Key as PreflightKey, header_granted, max_age, method_granted};

pub(crate) use super::{ResponseKind as ScriptResponseKind, ResponseUpdate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptCredentials {
    Omit,
    SameOrigin,
    Include,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptRedirect {
    Follow,
    Error,
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptOriginHeader {
    Owner,
    Null,
}

// The HTTP parser accepts only status codes 100 through 599. This status
// denotes an opaque or opaque-redirect response delivered into the document.
pub(crate) const OPAQUE_STATUS: u16 = 0;
pub(super) fn copy_url(url: &HttpUrl) -> Result<HttpUrl, String> {
    Ok(HttpUrl {
        secure: url.secure,
        host: copy_text(&url.host)?,
        port: url.port,
        path: copy_text(&url.path)?,
        query: url.query.as_deref().map(copy_text).transpose()?,
    })
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ScriptMethod {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
    Options,
    Extension(String),
}
impl ScriptMethod {
    fn cors_safelisted(&self) -> bool {
        matches!(self, Self::Get | Self::Head | Self::Post)
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Extension(name) => name,
            standard => standard.trace_name(),
        }
    }

    pub(super) fn trace_name(&self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Options => "OPTIONS",
            // Trace rows are fixed-size and do not retain author method text.
            Self::Extension(_) => "EXTENSION",
        }
    }

    pub(crate) fn from_fetch(name: String) -> Self {
        match name.as_str() {
            "GET" => Self::Get,
            "HEAD" => Self::Head,
            "POST" => Self::Post,
            "PUT" => Self::Put,
            "PATCH" => Self::Patch,
            "DELETE" => Self::Delete,
            "OPTIONS" => Self::Options,
            _ => Self::Extension(name),
        }
    }

    pub(crate) fn retained_bytes(&self) -> usize {
        match self {
            Self::Extension(name) => name.capacity(),
            _ => 0,
        }
    }
    pub(crate) fn parse(name: &str) -> Result<Self, (&'static str, &'static str)> {
        if !token(name) {
            return Err(("SyntaxError", "HTTP method must be a nonempty token."));
        }
        if ["CONNECT", "TRACE", "TRACK"]
            .iter()
            .any(|value| name.eq_ignore_ascii_case(value))
        {
            return Err((
                "SecurityError",
                "This HTTP method is forbidden to script requests.",
            ));
        }
        match name.to_ascii_uppercase().as_str() {
            "GET" => Ok(Self::Get),
            "HEAD" => Ok(Self::Head),
            "POST" => Ok(Self::Post),
            "PUT" => Ok(Self::Put),
            "PATCH" => Ok(Self::Patch),
            "DELETE" => Ok(Self::Delete),
            "OPTIONS" => Ok(Self::Options),
            _ => Err((
                "NotSupportedError",
                "This script HTTP method is not implemented.",
            )),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScriptRequest {
    pub method: ScriptMethod,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl ScriptRequest {
    pub(crate) fn try_copy(&self) -> Result<Self, String> {
        let mut headers = Vec::new();
        headers
            .try_reserve_exact(self.headers.len())
            .map_err(|_| "Could not reserve script request headers.")?;
        for (name, value) in &self.headers {
            headers.push((copy_text(name)?, copy_text(value)?));
        }
        let mut body = Vec::new();
        body.try_reserve_exact(self.body.len())
            .map_err(|_| "Could not reserve script request body.")?;
        body.extend_from_slice(&self.body);
        Ok(Self {
            method: match &self.method {
                ScriptMethod::Extension(name) => ScriptMethod::Extension(copy_text(name)?),
                standard => standard.clone(),
            },
            headers,
            body,
        })
    }
    pub(crate) fn payload_bytes(&self) -> usize {
        self.method.retained_bytes()
            + self.body.capacity()
            + self.headers.capacity() * std::mem::size_of::<(String, String)>()
            + self
                .headers
                .iter()
                .map(|(name, value)| name.capacity() + value.capacity())
                .sum::<usize>()
    }
    pub(super) fn wire_headers(&self) -> Result<String, String> {
        if let ScriptMethod::Extension(name) = &self.method {
            if name.len() > MAX_LINE_BYTES || !token(name) || forbidden_fetch_method(name) {
                return Err("Script HTTP extension method is invalid or exceeds the line allowance.".into());
            }
        }
        if matches!(self.method, ScriptMethod::Get | ScriptMethod::Head) && !self.body.is_empty() {
            return Err("GET/HEAD script requests cannot carry a body.".into());
        }
        if self.body.len() > MAX_BODY_BYTES {
            return Err("Script request body exceeds the HTTP body policy.".into());
        }
        let mut wire = String::new();
        if !matches!(self.method, ScriptMethod::Get | ScriptMethod::Head) {
            wire.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        for (name, value) in &self.headers {
            validate_header(name, value)?;
            let size = wire
                .len()
                .checked_add(name.len())
                .and_then(|size| size.checked_add(value.len() + 4))
                .filter(|size| *size < MAX_HEADER_BYTES)
                .ok_or("Script request headers exceed the HTTP header policy.")?;
            wire.try_reserve(size - wire.len())
                .map_err(|_| "Could not reserve script request header wire.")?;
            wire.push_str(name);
            wire.push_str(": ");
            wire.push_str(value);
            wire.push_str("\r\n");
        }
        Ok(wire)
    }
    pub(super) fn redirect(&mut self, status: u16, from: &HttpUrl, to: &HttpUrl) {
        if status == 303 && !matches!(self.method, ScriptMethod::Get | ScriptMethod::Head)
            || matches!(status, 301 | 302) && self.method == ScriptMethod::Post
        {
            self.method = ScriptMethod::Get;
            self.body = Vec::new();
            self.headers.retain(|(name, _)| {
                !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "content-encoding" | "content-language" | "content-location" | "content-type"
                )
            });
        }
        if !from.same_origin(to) {
            self.headers
                .retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
        }
    }
    fn cors_unsafe_header_names(&self) -> Result<Vec<String>, String> {
        let mut names = Vec::new();
        let safelisted_size: usize = self.headers.iter()
            .filter(|(name, value)| cors_safe_header(name, value))
            .map(|(_, value)| value.len())
            .sum();
        let repeated_content_type = self.headers.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .take(2)
            .count() > 1;
        let repeated_range = self.headers.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("range"))
            .take(2)
            .count() > 1;
        for (name, value) in &self.headers {
            if safelisted_size > 1024 || !cors_safe_header(name, value)
                || repeated_content_type && name.eq_ignore_ascii_case("content-type")
                || repeated_range && name.eq_ignore_ascii_case("range")
            {
                names.try_reserve(1).map_err(|_| "Could not retain CORS request-header names.")?;
                let mut name = copy_text(name)?;
                name.make_ascii_lowercase();
                names.push(name);
            }
        }
        names.sort_unstable();
        names.dedup();
        Ok(names)
    }
}
pub(super) fn copy_text(text: &str) -> Result<String, String> {
    let mut value = String::new();
    value
        .try_reserve_exact(text.len())
        .map_err(|_| "Could not reserve script request text.")?;
    value.push_str(text);
    Ok(value)
}

pub(super) fn copy_headers(headers: &[(String, String)]) -> Result<Vec<(String, String)>, String> {
    let mut copied = Vec::new();
    copied.try_reserve_exact(headers.len()).map_err(|_| "Could not reserve response headers.")?;
    for (name, value) in headers {
        copied.push((copy_text(name)?, copy_text(value)?));
    }
    Ok(copied)
}
pub(crate) use crate::http_token::valid as token;

pub(crate) fn forbidden_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    forbidden_fetch_header_name(&name)
        || matches!(name.as_str(), "permissions-policy" | "user-agent")
        || method_override_header(&name)
}

// The Fetch Headers object describes script data. The transport policy above
// remains stricter when a script request is admitted to the network.
pub(crate) fn forbidden_fetch_header_name(name: &str) -> bool {
    name.starts_with("proxy-")
        || name.starts_with("sec-")
        || matches!(
            name,
            "accept-charset"
                | "accept-encoding"
                | "access-control-request-headers"
                | "access-control-request-method"
                | "connection"
                | "content-length"
                | "cookie"
                | "cookie2"
                | "date"
                | "dnt"
                | "expect"
                | "host"
                | "keep-alive"
                | "origin"
                | "referer"
                | "set-cookie"
                | "te"
                | "trailer"
                | "transfer-encoding"
                | "upgrade"
                | "via"
        )
}

pub(crate) fn method_override_header(name: &str) -> bool {
    matches!(name, "x-http-method" | "x-http-method-override" | "x-method-override")
}

pub(crate) fn forbidden_fetch_method(method: &str) -> bool {
    ["CONNECT", "TRACE", "TRACK"].iter().any(|name| method.eq_ignore_ascii_case(name))
}
pub(crate) fn validate_header(name: &str, value: &str) -> Result<(), String> {
    if !token(name) || forbidden_header(name) {
        return Err("Invalid or browser-controlled script request header.".into());
    }
    if !value
        .bytes()
        .all(|byte| byte == b'\t' || (32..=126).contains(&byte))
    {
        return Err(
            "Script request header values require supported ASCII field text without CR/LF/NUL."
                .into(),
        );
    }
    if name.len() + value.len() + 2 > MAX_LINE_BYTES {
        return Err("Script request header exceeds the HTTP field policy.".into());
    }
    Ok(())
}
pub(crate) fn cors_safe_header(name: &str, value: &str) -> bool {
    // Header ByteStrings use one wire byte per character. Rust stores the
    // characters above ASCII as two UTF-8 bytes.
    if value.len() > 128 && value.chars().count() > 128 {
        return false;
    }
    let unsafe_byte =
        |byte: u8| byte < 32 && byte != b'\t' || byte == 127 || b"\"():<>?@[\\]{}".contains(&byte);
    match name.to_ascii_lowercase().as_str() {
        "accept" => !value.bytes().any(unsafe_byte),
        "accept-language" | "content-language" => value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" *,-.;=".contains(&byte)),
        "content-type" => {
            !value.bytes().any(unsafe_byte)
                && matches!(
                    value
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim_matches([' ', '\t'])
                        .to_ascii_lowercase()
                        .as_str(),
                    "application/x-www-form-urlencoded" | "multipart/form-data" | "text/plain"
                )
        }
        "range" => cors_safe_range(value),
        _ => false,
    }
}

fn cors_safe_range(value: &str) -> bool {
    let Some((start, end)) = value.strip_prefix("bytes=").and_then(|range| range.split_once('-')) else {
        return false;
    };
    if start.is_empty() || !start.bytes().chain(end.bytes()).all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    if end.is_empty() {
        return true;
    }

    // Compare arbitrary decimal endpoints within the header budget without integer overflow.
    let start = start.trim_start_matches('0');
    let end = end.trim_start_matches('0');
    (start.len(), start) <= (end.len(), end)
}
fn filter_response_headers(
    headers: &mut Vec<(String, String)>,
    cors: bool,
    credentials: ScriptCredentials,
) {
    let exposed = if cors {
        // A malformed field invalidates the entire grant list. Safelisted fields
        // are still visible on an otherwise admitted CORS response.
        cors_grant_tokens(headers, "Access-Control-Expose-Headers")
            .unwrap_or_default()
            .into_iter()
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let wildcard =
        credentials != ScriptCredentials::Include && exposed.iter().any(|name| name == "*");
    headers.retain(|(name, _)| {
        let name = name.to_ascii_lowercase();
        !matches!(name.as_str(), "set-cookie" | "set-cookie2")
            && (!cors
                || wildcard
                || matches!(
                    name.as_str(),
                    "cache-control"
                        | "content-language"
                        | "content-length"
                        | "content-type"
                        | "expires"
                        | "last-modified"
                        | "pragma"
                )
                || exposed.contains(&name))
    });
}

fn cors_grant_tokens<'a>(
    headers: &'a [(String, String)],
    field: &str,
) -> Result<Vec<&'a str>, String> {
    let mut grants = Vec::new();
    for (_, value) in headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case(field)) {
        for value in value.split(',').map(|part| part.trim_matches([' ', '\t'])) {
            if value.is_empty() {
                continue;
            }
            if !token(value) {
                return Err(format!("Invalid {field} token in CORS response."));
            }
            grants.try_reserve(1).map_err(|_| "Could not retain CORS grants.")?;
            grants.push(value);
        }
    }
    Ok(grants)
}

impl<'a> Pool<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn preflight_script_hop(
        &self,
        target: &HttpUrl,
        actual: &ScriptRequest,
        origin: &Origin,
        route: &Route<'_>,
        force: bool,
        deadline: Deadline<'_>,
        events: &mut Vec<String>,
        worst_site: &mut FetchSite,
    ) -> Result<(), String> {
        let Some(serialized_origin) = route.request_origin() else {
            return Ok(());
        };
        let unsafe_names = actual.cors_unsafe_header_names()?;
        if !force && actual.method.cors_safelisted() && unsafe_names.is_empty() {
            return Ok(());
        }
        let wildcard = route.permits_wildcard();
        let generation = self.cookies.as_ref()
            .map(|store| store.cache_generation(target)).transpose()?.unwrap_or(0);
        // Redirect-tainted requests have opaque wire authority. They always
        // perform their own OPTIONS exchange and never share a cached grant.
        let cached = self.script_preflight_cache.filter(|_| serialized_origin != "null").map(|cache| {
            (cache, PreflightKey { origin: serialized_origin, target, credentialed: !wildcard, generation })
        });
        if cached.is_some_and(|(cache, key)| {
            cache.permits(key, &actual.method, &unsafe_names, force, Instant::now())
        }) {
            return Ok(());
        }

        let options = Request::Script {
            request: ScriptRequest { method: ScriptMethod::Options, headers: Vec::new(), body: Vec::new() },
            origin: origin.clone(),
            origin_header: ScriptOriginHeader::Owner,
        };
        let mut wire = request(target, &options, FetchMode::Normal)?;
        append_resource_fetch_metadata(&mut wire, target, origin, "cors", "empty", worst_site)?;
        append_request_field(&mut wire, "Connection", "close")?;
        append_request_field(&mut wire, "Origin", serialized_origin)?;
        append_request_field(&mut wire, "Access-Control-Request-Method", actual.method.name())?;
        if !unsafe_names.is_empty() {
            let bytes = unsafe_names.iter().map(String::len).sum::<usize>() + unsafe_names.len() - 1;
            let mut value = String::new();
            value.try_reserve_exact(bytes).map_err(|_| "Could not serialize CORS request-header names.")?;
            for name in &unsafe_names {
                if !value.is_empty() {
                    value.push(',');
                }
                value.push_str(name);
            }
            append_request_field(&mut wire, "Access-Control-Request-Headers", &value)?;
        }

        // This exchange bypasses redirect following, cookie processing and
        // response publication. Its socket closes after the final headers.
        let (message, _) = self.exchange(Exchange {
            url: target, party: Party::Document { origin: Some(origin), credentials: false },
            outgoing: &options, head: &wire, limits: BodyLimits::uniform(0), deadline, keep_connection: false,
            kind: "script-cors-preflight", document: false, image: None, opaque_mime: None,
            head_only: true, redirect: ScriptRedirect::Follow, route: None,
        }, events, None, None)?;
        route.check_cors(&message.headers)?;
        if !(200..=299).contains(&message.status) {
            return Err("CORS preflight response status was not successful.".into());
        }
        let mut methods = cors_grant_tokens(&message.headers, "Access-Control-Allow-Methods")?;
        // Fetch grants the requested method when a mandatory preflight has no
        // Allow-Methods field. Keep an explicitly present list authoritative.
        if force && !message.headers.iter().any(|(name, _)|
            name.eq_ignore_ascii_case("Access-Control-Allow-Methods")) {
            methods.push(actual.method.name());
        }
        let headers = cors_grant_tokens(&message.headers, "Access-Control-Allow-Headers")?;
        if !actual.method.cors_safelisted() && !method_granted(&actual.method, &methods, wildcard) {
            return Err("CORS preflight did not grant the request method.".into());
        }
        if !unsafe_names.iter().all(|name| header_granted(name, &headers, wildcard)) {
            return Err("CORS preflight did not grant an unsafe request header.".into());
        }
        if self.cookies.as_ref().map(|store| store.cache_generation(target))
            .transpose()?.unwrap_or(0) != generation {
            return Err("CORS preflight grant was invalidated by a site-data cache clear.".into());
        }
        if let Some((cache, key)) = cached {
            cache.remember(key, &methods, &headers, max_age(&message.headers), Instant::now());
        }
        Ok(())
    }

    /// The request of a script. It sees the answer only as far as the mode
    /// of its request allows.
    pub(crate) fn fetch_for_script(&self, fetch: Fetch<'_>, policy: &crate::csp::PolicySet) -> Result<Response, String> {
        let Fetch { url, payload, mode, credentials, redirect, mut on_response, body_sent, guard, .. } = fetch;
        let Request::Script { request, origin, origin_header } = payload else {
            return Err("Only a script asks this way.".into());
        };
        let no_cors = mode == Mode::NoCors;
        // Admission validates even fields not needed by the selected CORS path.
        request.wire_headers()?;
        if no_cors && !request.method.cors_safelisted() {
            return Err("The native no-cors request method is outside the safelist.".into());
        }
        if no_cors && request.method == ScriptMethod::Post && *origin_header != ScriptOriginHeader::Null {
            return Err("A no-cors POST requires a suppressed Origin.".into());
        }
        // Direct transport callers and worker snapshots share this initial
        // rewrite. Redirects are rewritten by the transport before each guard.
        let source = policy.upgrade_resource(usize::MAX, &crate::navigation::Location {
            url: Some(url.clone()), path: None, root: None, fragment: None,
        })?;
        let url = source.url.as_ref().ok_or("Script request lost HTTP(S) authority.")?;
        let upgrade = policy.upgrades_insecure_requests(usize::MAX)?;
        let seen_first_hop = std::sync::atomic::AtomicBool::new(false);
        let filter = |target: &HttpUrl| {
            if let Some(guard) = guard { guard(target)?; }
            let redirected = seen_first_hop.swap(true, Ordering::Relaxed);
            let location = crate::navigation::Location {
                url: Some(target.clone()),
                path: None,
                fragment: None,
                root: None,
            };
            if no_cors {
                policy.allows_no_cors_connect_redirected(&location, redirected)?;
            } else {
                policy.allows_connect_redirected(&location, redirected)?;
            }
            if !origin.owns(target) {
                if no_cors && redirect != ScriptRedirect::Follow {
                    return Err("A foreign no-cors request requires follow redirect mode.".into());
                }
                if no_cors && !request.cors_unsafe_header_names()?.is_empty() {
                    return Err("The foreign no-cors request headers are outside the safelist.".into());
                }
                if !no_cors && *origin_header == ScriptOriginHeader::Null {
                    return Err("This script Origin policy requires a same-origin target.".into());
                }
            }
            Ok(())
        };
        let observe = on_response.is_some();
        let mut publish = |mut update: ResponseUpdate<'_>| {
            // The bytes of an opaque answer are never published.
            if let ResponseUpdate::Headers(response) = &mut update {
                if response.kind != ResponseKind::Opaque {
                    filter_response_headers(&mut response.headers, response.kind == ResponseKind::Cors, credentials);
                }
            }
            if let Some(on_response) = on_response.as_deref_mut() {
                on_response(update);
            }
        };
        let mut response = self.fetch(Fetch {
            url, payload, destination: Destination::Request, kind: "script-request", origin: Some(origin),
            mode, credentials, redirect, cache: fetch.cache, limit: fetch.limit, upgrade_insecure: upgrade,
            embedder: Embedder::default(), guard: Some(&filter), referrer: fetch.referrer,
            force_preflight: fetch.force_preflight, keep_connection: true,
            on_response: observe.then_some(&mut publish as &mut dyn FnMut(ResponseUpdate<'_>)),
            body_sent: body_sent.map(|sent| sent as &mut dyn FnMut()),
        }).inspect_err(|_| {
            if let Some(cache) = self.script_preflight_cache.filter(|_| !no_cors) {
                // Conservatively evict the document's grants on exchange
                // failure, including a refusal after reusing a cached grant.
                cache.clear();
            }
        })?;
        if matches!(response.kind, ResponseKind::Opaque | ResponseKind::OpaqueRedirect) {
            response.status = OPAQUE_STATUS;
            response.status_text = String::new();
            response.headers = Vec::new();
            response.body = Vec::new();
            response.encoded_body_bytes = 0;
            if response.kind == ResponseKind::Opaque {
                response.redirected = false;
                response.fragment = None;
            }
        } else {
            filter_response_headers(
                &mut response.headers,
                response.kind == ResponseKind::Cors,
                credentials,
            );
        }
        Ok(response)
    }
}
#[cfg(test)]
#[path = "http_script_request_tests.rs"]
mod tests;
