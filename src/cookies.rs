//! Bounded, memory-only session cookies written for ChezCat.
//!
//! RFC 6265 and the HTTP working group's 6265bis draft define the cookie,
//! expiry, path, prefix, and SameSite rules used here:
//! https://www.rfc-editor.org/rfc/rfc6265
//! https://httpwg.org/http-extensions/draft-ietf-httpbis-rfc6265bis.html
//!
//! This is an explicit conservative subset: ASCII cookie syntax, no nameless
//! cookies and no persistence. Host-only and Domain cookies have distinct scope.
//! Bundled ICANN/PRIVATE public-suffix data prevents registry/tenant-wide cookies.
//! The caller supplies schemeful registrable-domain SameSite context. Unspecified/invalid SameSite means Lax, without
//! a temporary unsafe-method exception. Only HTTPS is considered secure.

use crate::url::{HttpUrl, Origin, Parts};
use std::cmp::Reverse;
use std::fmt;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_SET_BYTES: usize = 4096;
const MAX_COOKIES: usize = 256;
const MAX_DOMAIN_COOKIES: usize = 50;
const MAX_STORED_BYTES: usize = 64 * 1024;
// Leave room for "Cookie: " and CRLF inside an 8 KiB HTTP header line.
const MAX_OUTPUT_BYTES: usize = 8 * 1024 - 10;
const MAX_AGE_SECONDS: i64 = 400 * 24 * 60 * 60;

/// Share one session with `Arc<Session>` across document and HTTP workers.
/// Debug output contains counts only; it never includes cookie names or values.
#[derive(Default)]
pub struct Session {
    store: Mutex<Store>,
    /// The open connections of the same visits.
    connections: crate::http::Connections,
}

#[path = "page_cookies.rs"]
mod page_cookies;
pub(crate) use page_cookies::Door;
pub(crate) use page_cookies::there::{hear, let_go};
#[cfg(test)]
pub(crate) use page_cookies::there::doors;

#[derive(Default)]
struct Store {
    cookies: Vec<Cookie>,
    next_creation: u64,
    clear_generation: u64,
    context_generation: u64,
    context_overflow_generation: u64,
    context_clears: Vec<(Origin, u64)>,
    cache_generation: u64,
    cache_overflow_generation: u64,
    cache_clears: Vec<(Origin, u64)>,
}

#[derive(PartialEq, Eq)]
struct Partition {
    secure: bool,
    site: String,
}

impl Partition {
    fn new(top_level: Parts<'_>) -> Self {
        Self { secure: top_level.secure, site: partition_site(top_level.host).to_owned() }
    }

    fn matches(&self, top_level: Parts<'_>) -> bool {
        self.secure == top_level.secure && self.site == partition_site(top_level.host)
    }
}

pub(crate) fn partition_site(host: &str) -> &str {
    let host = canonical_cookie_host(host).unwrap_or(host);
    if host.parse::<IpAddr>().is_ok() {
        host
    } else {
        crate::public_suffix::registrable_domain(host).unwrap_or(host)
    }
}

/// Cookie authority is independent of Fetch credentials and SameSite taint.
#[derive(Clone, Copy)]
pub(crate) struct Access<'a> {
    top_level: Option<Parts<'a>>,
    unpartitioned: bool,
}

impl<'a> Access<'a> {
    /// A top-level document with an opaque origin has no site. It reaches
    /// neither the cookies of a site nor any partition.
    pub(crate) fn new(top_level: Option<&'a Origin>, target: &HttpUrl) -> Self {
        Self::within(top_level.and_then(Origin::parts), target)
    }

    /// The document at `url` itself, or the navigation to it.
    pub(crate) fn own(url: &'a HttpUrl) -> Self {
        Self::within(Some(url.parts()), url)
    }

    fn within(top_level: Option<Parts<'a>>, target: &HttpUrl) -> Self {
        let top_level = top_level.filter(|origin| canonical_cookie_host(origin.host).is_some());
        Self {
            unpartitioned: top_level.is_some_and(|origin| one_site(origin, target.parts())),
            top_level,
        }
    }

    fn allows(self, cookie: &Cookie) -> bool {
        match &cookie.partition {
            None => self.unpartitioned,
            Some(partition) => self.top_level.is_some_and(|origin| partition.matches(origin)),
        }
    }
}

struct Cookie {
    partition: Option<Partition>,
    domain: String,
    host_only: bool,
    path: String,
    name: String,
    value: String,
    secure: bool,
    http_only: bool,
    same_site: SameSite,
    expires: Option<i64>,
    creation: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SameSite {
    Lax,
    Strict,
    None,
}

impl Cookie {
    fn bytes(&self) -> usize {
        self.domain.len() + self.path.len() + self.name.len() + self.value.len() + 5
            + self.partition.as_ref().map_or(0, |key| key.site.len() + 1)
    }

    fn expired(&self, now: i64) -> bool {
        self.expires.is_some_and(|expiry| expiry <= now)
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Ok(store) = self.store.lock() else {
            return f.write_str("Session { unavailable }");
        };
        f.debug_struct("Session")
            .field("cookies", &store.cookies.len())
            .field(
                "stored_bytes",
                &store.cookies.iter().map(Cookie::bytes).sum::<usize>(),
            )
            .finish_non_exhaustive()
    }
}

impl Session {
    /// Clear every cookie in this in-memory browser session. Responses from
    /// exchanges started before this clear cannot restore the removed state.
    /// Later exchanges and document writes may establish new cookies.
    pub fn clear(&self) -> Result<usize, String> {
        let mut store = self.store.lock()
            .map_err(|_| "Session cookie store is unavailable.".to_owned())?;
        let next = store.clear_generation.checked_add(1)
            .ok_or("Cookie clear generation is exhausted.")?;
        let removed = store.cookies.len();
        store.cookies.clear();
        store.clear_generation = next;
        drop(store);
        // A server would know the visitor again by an open connection.
        self.connections.clear();
        Ok(removed)
    }

    pub(crate) fn connections(&self) -> &crate::http::Connections { &self.connections }

    /// Clear cookies owned by the HTTPS response's registrable site, across
    /// subdomains, paths and top-level partitions. In-flight older responses
    /// cannot restore cookies after this server-directed clear.
    pub(crate) fn clear_site_data_cookies(&self, url: &HttpUrl) -> Result<usize, String> {
        if !url.secure {
            return Ok(0);
        }
        let Some(host) = canonical_cookie_host(&url.host) else {
            return Ok(0);
        };
        let site = partition_site(host);
        let mut store = self.store.lock()
            .map_err(|_| "Session cookie store is unavailable.".to_owned())?;
        let next = store.clear_generation.checked_add(1)
            .ok_or("Cookie clear generation is exhausted.")?;
        let before = store.cookies.len();
        store.cookies.retain(|cookie| !partition_site(&cookie.domain).eq_ignore_ascii_case(site));
        store.clear_generation = next;
        Ok(before - store.cookies.len())
    }

    /// Mark a secure response origin so every live document at that origin
    /// retires its execution context. A bounded overflow conservatively
    /// invalidates all secure contexts instead of losing a clear signal.
    pub(crate) fn clear_site_data_contexts(&self, url: &HttpUrl) -> Result<u64, String> {
        if !url.secure { return Ok(0); }
        let mut store = self.store.lock()
            .map_err(|_| "Session cookie store is unavailable.".to_owned())?;
        let next = store.context_generation.checked_add(1)
            .ok_or("Execution-context clear generation is exhausted.")?;
        store.context_generation = next;
        if let Some((_, generation)) = store.context_clears.iter_mut()
            .find(|(origin, _)| origin.owns(url)) {
            *generation = next;
        } else if store.context_clears.len() < 4096 {
            store.context_clears.push((url.origin(), next));
        } else {
            store.context_overflow_generation = next;
            store.context_clears.clear();
        }
        Ok(next)
    }

    /// Invalidate preflight grants for one secure response origin in every
    /// live document worker. Overflow conservatively invalidates all origins.
    pub(crate) fn clear_site_data_cache(&self, url: &HttpUrl) -> Result<u64, String> {
        if !url.secure { return Ok(0); }
        let mut store = self.store.lock()
            .map_err(|_| "Session cookie store is unavailable.".to_owned())?;
        let next = store.cache_generation.checked_add(1)
            .ok_or("Site-data cache generation is exhausted.")?;
        store.cache_generation = next;
        if let Some((_, generation)) = store.cache_clears.iter_mut()
            .find(|(origin, _)| origin.owns(url)) {
            *generation = next;
        } else if store.cache_clears.len() < 4096 {
            store.cache_clears.push((url.origin(), next));
        } else {
            store.cache_overflow_generation = next;
            store.cache_clears.clear();
        }
        Ok(next)
    }

    pub(crate) fn cache_generation(&self, url: &HttpUrl) -> Result<u64, String> {
        let store = self.store.lock()
            .map_err(|_| "Session cookie store is unavailable.".to_owned())?;
        Ok(store.cache_clears.iter()
            .find(|(origin, _)| origin.owns(url))
            .map_or(store.cache_overflow_generation, |(_, generation)| *generation))
    }

    pub(crate) fn context_clear_sequence(&self) -> Result<u64, String> {
        self.store.lock().map(|store| store.context_generation)
            .map_err(|_| "Session cookie store is unavailable.".to_owned())
    }

    pub(crate) fn context_state(&self, url: &HttpUrl) -> Result<(u64, u64), String> {
        let store = self.store.lock()
            .map_err(|_| "Session cookie store is unavailable.".to_owned())?;
        let generation = if url.secure {
            store.context_clears.iter()
                .find(|(origin, _)| origin.owns(url))
                .map_or(store.context_overflow_generation, |(_, generation)| *generation)
        } else { 0 };
        Ok((store.context_generation, generation))
    }

    pub(crate) fn context_generation(&self, url: &HttpUrl) -> Result<u64, String> {
        if !url.secure { return Ok(0); }
        let store = self.store.lock()
            .map_err(|_| "Session cookie store is unavailable.".to_owned())?;
        Ok(store.context_clears.iter()
            .find(|(origin, _)| origin.owns(url))
            .map_or(store.context_overflow_generation, |(_, generation)| *generation))
    }

    pub(crate) fn clear_generation(&self) -> Result<u64, String> {
        self.store.lock().map(|store| store.clear_generation)
            .map_err(|_| "Session cookie store is unavailable.".to_owned())
    }

    /// Process one Set-Cookie field value, not a comma-joined header list.
    /// Rejected input leaves existing live cookies intact; errors contain no
    /// input data. Expired cookies are discarded before capacity checks.
    /// The caller must restrict this to top-level responses or same-origin
    /// resources, including redirect hops; this API has no cross-site resource
    /// context with which to validate SameSite acceptance.
    #[cfg(test)]
    pub fn set_http(&self, url: &HttpUrl, header: &str) -> Result<(), String> {
        self.set_at(url, header, true, now_seconds())
    }

    /// Process a credential-eligible HTTP Set-Cookie in the authorized storage
    /// scope. SameSite context includes redirect history for subresources.
    #[cfg(test)]
    pub(crate) fn set_http_with_access(
        &self, url: &HttpUrl, header: &str, access: Access<'_>, same_site: bool,
    ) -> Result<(), String> {
        self.set_at_with_access(url, header, access, true, same_site, now_seconds())
    }

    pub(crate) fn set_http_with_access_at_generation(
        &self, url: &HttpUrl, header: &str, access: Access<'_>, same_site: bool,
        expected_clear_generation: u64,
    ) -> Result<(), String> {
        self.set_at_with_access_checked(url, header, access, true, same_site, now_seconds(),
            Some(expected_clear_generation), None)
    }

    /// Process a document.cookie assignment. Invalid/protected writes return
    /// a generic error so the DOM setter can ignore them without exposing data.
    pub fn set_document(&self, url: &HttpUrl, text: &str) -> Result<(), String> {
        self.set_at(url, text, false, now_seconds())
    }

    /// A retired document cannot restore cookies after its origin was cleared.
    pub(crate) fn set_document_at_context_generation(
        &self, url: &HttpUrl, text: &str, expected: u64,
    ) -> Result<(), String> {
        self.set_at_with_access_checked(url, text, Access::own(url),
            false, true, now_seconds(), None, Some(expected))
    }

    pub(crate) fn document_at_context_generation(&self, url: &HttpUrl, expected: u64) -> String {
        self.get_at_with_access_checked(url, Access::own(url),
            true, true, false, now_seconds(), Some(expected))
    }

    /// Return a Cookie field value. `same_site` must use the initiating
    /// document's scheme and registrable domain; `top_level_safe` is only for safe
    /// top-level navigation, never an arbitrary subresource or POST.
    #[cfg(test)]
    pub fn request_header(&self, url: &HttpUrl, same_site: bool, top_level_safe: bool) -> String {
        self.get_at(url, false, same_site, top_level_safe, now_seconds())
    }

    pub(crate) fn request_header_with_access(
        &self, url: &HttpUrl, access: Access<'_>, same_site: bool, top_level_safe: bool,
    ) -> String {
        self.get_at_with_access(url, access, false, same_site, top_level_safe, now_seconds())
    }

    /// Return the visible document.cookie string for a top-level document.
    /// HttpOnly cookies are excluded, including from HTTPS documents.
    pub fn document(&self, url: &HttpUrl) -> String {
        self.get_at(url, true, true, false, now_seconds())
    }

    fn set_at(&self, url: &HttpUrl, text: &str, http: bool, now: i64) -> Result<(), String> {
        self.set_at_with_access(url, text, Access::own(url), http, true, now)
    }

    #[cfg(test)]
    fn set_at_context(
        &self, url: &HttpUrl, text: &str, http: bool, same_site: bool, now: i64,
    ) -> Result<(), String> {
        self.set_at_with_access(url, text, Access::own(url), http, same_site, now)
    }

    fn set_at_with_access(
        &self, url: &HttpUrl, text: &str, access: Access<'_>, http: bool, same_site: bool,
        now: i64,
    ) -> Result<(), String> {
        self.set_at_with_access_checked(url, text, access, http, same_site, now, None, None)
    }

    fn set_at_with_access_checked(
        &self, url: &HttpUrl, text: &str, access: Access<'_>, http: bool, same_site: bool,
        now: i64, expected_clear_generation: Option<u64>, expected_context_generation: Option<u64>,
    ) -> Result<(), String> {
        let mut cookie = parse_cookie(url, text, access, http, now)?;
        if !same_site && cookie.same_site != SameSite::None {
            return Err("Cross-site subresources cannot set non-None SameSite cookies.".into());
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| "Session cookie store is unavailable.".to_owned())?;
        if expected_clear_generation.is_some_and(|expected| expected != store.clear_generation) {
            return Err("Cookie session was cleared during the HTTP exchange.".into());
        }
        if expected_context_generation.is_some_and(|expected| {
            store.context_clears.iter().find(|(origin, _)| origin.owns(url))
                .map_or(store.context_overflow_generation, |(_, generation)| *generation) != expected
        }) {
            return Err("Document execution context was cleared.".into());
        }
        store.cookies.retain(|old| !old.expired(now));

        // A non-secure response cannot overlay a Secure cookie at its path or
        // below it. The asymmetric path rule also prevents a longer-path cookie
        // from taking precedence over the protected cookie on the wire.
        if !url.secure
            && store.cookies.iter().any(|old| {
                old.secure && old.partition == cookie.partition
                    && (domain_matches(&old.domain, &cookie.domain)
                        || domain_matches(&cookie.domain, &old.domain))
                    && old.name == cookie.name
                    && path_matches(&cookie.path, &old.path)
            })
        {
            return Err("An insecure origin cannot replace a Secure cookie.".into());
        }
        let previous = store.cookies.iter().position(|old| {
            old.partition == cookie.partition && old.domain == cookie.domain
                && old.host_only == cookie.host_only && old.path == cookie.path
                && old.name == cookie.name
        });
        // A script must not shadow an HttpOnly cookie through another identity
        // that would be sent to the same host and path. Host-only and Domain
        // cookies remain separate for server assignments and deletion.
        if !http && store.cookies.iter().any(|old| {
            old.http_only && old.partition == cookie.partition
                && old.name == cookie.name
                && (domain_matches(&old.domain, &cookie.domain)
                    || domain_matches(&cookie.domain, &old.domain))
                && (path_matches(&cookie.path, &old.path)
                    || path_matches(&old.path, &cookie.path))
        }) {
            return Err("Document scripts cannot shadow an HttpOnly cookie.".into());
        }
        // Protection checks also apply to deletion attempts.
        if cookie.expired(now) {
            if let Some(index) = previous {
                store.cookies.remove(index);
            }
            return Ok(());
        }
        if previous.is_none()
            && (store.cookies.len() >= MAX_COOKIES
                || store
                    .cookies
                    .iter()
                    .filter(|old| old.partition == cookie.partition && old.domain == cookie.domain)
                    .count()
                    >= MAX_DOMAIN_COOKIES)
        {
            return Err("Session cookie count limit reached.".into());
        }
        let bytes: usize = store.cookies.iter().map(Cookie::bytes).sum();
        let replaced_bytes = previous.map_or(0, |index| store.cookies[index].bytes());
        if bytes - replaced_bytes + cookie.bytes() > MAX_STORED_BYTES {
            return Err("Session cookie storage limit reached.".into());
        }
        if let Some(index) = previous {
            cookie.creation = store.cookies[index].creation;
            store.cookies[index] = cookie;
        } else {
            cookie.creation = store.next_creation;
            store.next_creation = store
                .next_creation
                .checked_add(1)
                .ok_or("Session cookie sequence limit reached.")?;
            store.cookies.push(cookie);
        }
        Ok(())
    }

    fn get_at(
        &self,
        url: &HttpUrl,
        document: bool,
        same_site: bool,
        top_level_safe: bool,
        now: i64,
    ) -> String {
        self.get_at_with_access(url, Access::own(url), document, same_site, top_level_safe, now)
    }

    fn get_at_with_access(
        &self, url: &HttpUrl, access: Access<'_>, document: bool, same_site: bool,
        top_level_safe: bool, now: i64,
    ) -> String {
        self.get_at_with_access_checked(url, access, document, same_site, top_level_safe, now, None)
    }

    fn get_at_with_access_checked(
        &self, url: &HttpUrl, access: Access<'_>, document: bool, same_site: bool,
        top_level_safe: bool, now: i64, expected_context_generation: Option<u64>,
    ) -> String {
        let Some(host) = canonical_cookie_host(&url.host) else {
            return String::new();
        };
        let Ok(mut store) = self.store.lock() else {
            return String::new();
        };
        if expected_context_generation.is_some_and(|expected| {
            store.context_clears.iter().find(|(origin, _)| origin.owns(url))
                .map_or(store.context_overflow_generation, |(_, generation)| *generation) != expected
        }) { return String::new(); }
        store.cookies.retain(|cookie| !cookie.expired(now));
        let mut selected: Vec<_> = store
            .cookies
            .iter()
            .filter(|cookie| {
                access.allows(cookie) && (if cookie.host_only {
                    cookie.domain.eq_ignore_ascii_case(host)
                } else {
                    domain_matches(host, &cookie.domain)
                        && !crate::public_suffix::is_public_suffix(&cookie.domain)
                })
                    && path_matches(&url.path, &cookie.path)
                    && (!cookie.secure || url.secure)
                    && (!document || !cookie.http_only)
                    && (same_site
                        || cookie.same_site == SameSite::None
                        || cookie.same_site == SameSite::Lax && top_level_safe)
            })
            .collect();
        selected.sort_unstable_by_key(|cookie| (Reverse(cookie.path.len()), cookie.creation));
        let mut output = String::new();
        for cookie in selected {
            let separator = usize::from(!output.is_empty()) * 2;
            let added = separator + cookie.name.len() + 1 + cookie.value.len();
            if added > MAX_OUTPUT_BYTES - output.len() {
                continue;
            }
            if separator != 0 {
                output.push_str("; ");
            }
            output.push_str(&cookie.name);
            output.push('=');
            output.push_str(&cookie.value);
        }
        output
    }
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

fn trim(value: &str) -> &str {
    value.trim_matches([' ', '\t'])
}

fn parse_cookie(url: &HttpUrl, text: &str, access: Access<'_>, http: bool, now: i64) -> Result<Cookie, String> {
    if text.len() > MAX_SET_BYTES {
        return Err("A cookie assignment is limited to 4096 bytes.".into());
    }
    if !text.is_ascii()
        || text
            .bytes()
            .any(|byte| byte == 127 || byte < 32 && byte != b'\t')
    {
        return Err("Cookie input must use ASCII without control characters.".into());
    }
    let host = canonical_cookie_host(&url.host)
        .ok_or("Cookie origin is outside the supported URL subset.")?;
    if url.path.len() > 16 * 1024 {
        return Err("Cookie origin is outside the supported URL subset.".into());
    }
    let mut fields = text.split(';');
    let (name, value) = fields
        .next()
        .and_then(|pair| pair.split_once('='))
        .ok_or("A cookie needs a name and value separated by '='.")?;
    let (name, value) = (trim(name), trim(value));
    if name.is_empty() || !name.bytes().all(cookie_name_byte) || !valid_value(value) {
        return Err("Cookie name or value uses unsupported syntax.".into());
    }
    let mut domain = None;
    let default = default_path(&url.path);
    let mut path = default;
    let mut explicit_root_path = false;
    let mut secure = false;
    let mut partitioned = false;
    let mut http_only = false;
    let mut same_site = SameSite::Lax;
    let mut expires = None;
    let mut max_age = None;
    for field in fields {
        let (attribute, value) = field.split_once('=').unwrap_or((field, ""));
        let (attribute, value) = (trim(attribute), trim(value));
        if attribute.eq_ignore_ascii_case("partitioned") {
            partitioned = true;
        } else if attribute.eq_ignore_ascii_case("domain") {
            domain = Some(value);
        } else if attribute.eq_ignore_ascii_case("path") && value.len() <= 1024 {
            path = if value.starts_with('/') {
                value
            } else {
                default
            };
            explicit_root_path = value == "/";
        } else if attribute.eq_ignore_ascii_case("secure") {
            secure = true;
        } else if attribute.eq_ignore_ascii_case("httponly") {
            http_only = true;
        } else if attribute.eq_ignore_ascii_case("samesite") {
            same_site = if value.eq_ignore_ascii_case("strict") {
                SameSite::Strict
            } else if value.eq_ignore_ascii_case("none") {
                SameSite::None
            } else {
                SameSite::Lax
            };
        } else if attribute.eq_ignore_ascii_case("expires") {
            if let Some(parsed) = cookie_date(value) {
                expires = Some(parsed.min(now.saturating_add(MAX_AGE_SECONDS)));
            }
        } else if attribute.eq_ignore_ascii_case("max-age") {
            if let Some(parsed) = age_seconds(value) {
                max_age = Some(now.saturating_add(parsed));
            }
        }
    }
    let host = host.to_ascii_lowercase();
    let mut scope = host.clone();
    let mut host_only = true;
    // An empty attribute is ignored. Keep its presence for the stricter
    // existing __Host- prefix check below (no Domain attribute at all).
    if let Some(attribute) = domain.filter(|value| !value.is_empty()) {
        let candidate = attribute.strip_prefix('.').unwrap_or(attribute).to_ascii_lowercase();
        if !valid_host(&candidate) || !domain_matches(&host, &candidate) {
            return Err("Cookie Domain does not match its originating host.".into());
        }
        if host.parse::<IpAddr>().is_ok() {
            // An exact IP Domain cannot widen scope; retain it as host-only.
            // domain_matches has already rejected a suffix of an IP literal.
        } else if crate::public_suffix::is_public_suffix(&candidate) {
            if candidate != host {
                return Err("Cookie Domain is a public suffix.".into());
            }
            // A public-suffix host may set a cookie for itself, never children.
        } else {
            // Do not let a tenant skip its public/private suffix by choosing
            // a still-higher parent that is not itself a listed suffix.
            // E.g. a.hosting.example.com cannot escape hosting.example.com
            // by setting Domain=example.com when that hosting boundary is PSL.
            let boundary = crate::public_suffix::registrable_domain(&host)
                .ok_or("Cookie origin has no registrable domain.")?;
            if !domain_matches(&candidate, boundary) {
                return Err("Cookie Domain crosses its registrable site boundary.".into());
            }
            scope = candidate;
            host_only = false;
        }
    }
    if secure && !url.secure {
        return Err("Secure cookies require an HTTPS origin.".into());
    }
    if http_only && !http {
        return Err("Document scripts cannot set HttpOnly cookies.".into());
    }
    if same_site == SameSite::None && !secure {
        return Err("SameSite=None cookies require Secure.".into());
    }
    // Cookie identities remain case-sensitive. Prefix checks intentionally use
    // the current draft's stricter case-insensitive user-agent protection.
    let secure_prefix = name
        .get(..9)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("__Secure-"));
    let host_prefix = name
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("__Host-"));
    let http_prefix = name
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("__Http-"));
    let host_http_prefix = name
        .get(..12)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("__Host-Http-"));
    if (secure_prefix || host_prefix || http_prefix) && !secure {
        return Err("Protected cookie prefixes require Secure.".into());
    }
    if (http_prefix || host_http_prefix) && !http_only {
        return Err("HTTP-prefixed cookies require HttpOnly.".into());
    }
    if host_prefix && (domain.is_some() || !explicit_root_path) {
        return Err("Host-prefixed cookies require explicit Path=/ and no Domain.".into());
    }
    let partition = if partitioned {
        if !secure {
            return Err("Partitioned cookies require Secure.".into());
        }
        Some(Partition::new(access.top_level.ok_or("Partitioned cookies require a top-level site.")?))
    } else {
        if !access.unpartitioned {
            return Err("Unpartitioned third-party cookies are blocked.".into());
        }
        None
    };
    Ok(Cookie {
        partition,
        domain: scope,
        host_only,
        path: path.to_owned(),
        name: name.to_owned(),
        value: value.to_owned(),
        secure,
        http_only,
        same_site,
        expires: max_age.or(expires),
        creation: 0,
    })
}

fn cookie_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

fn valid_value(value: &str) -> bool {
    let value = if value.starts_with('"') {
        let Some(value) = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
        else {
            return false;
        };
        value
    } else {
        value
    };
    value
        .bytes()
        .all(|byte| matches!(byte, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e))
}

/// Cookie DNS identity omits one terminal root marker. Keep the URL origin's
/// own spelling separate, and keep Domain attribute validation strict.
fn canonical_cookie_host(host: &str) -> Option<&str> {
    let bare = host.strip_suffix('.').unwrap_or(host);
    if host.ends_with('.') && bare.parse::<IpAddr>().is_ok() {
        return None;
    }
    valid_host(bare).then_some(bare)
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && (host.parse::<IpAddr>().is_ok()
            || host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            }))
}

/// Both names use the URL parser's ASCII DNS subset. A dot boundary is
/// mandatory and numeric IP suffixes never grant cookie authority.
fn domain_matches(host: &str, domain: &str) -> bool {
    host.eq_ignore_ascii_case(domain)
        || host.parse::<IpAddr>().is_err()
            && host.len() > domain.len()
            && host.as_bytes().get(host.len() - domain.len() - 1) == Some(&b'.')
            && host.get(host.len() - domain.len()..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(domain))
}

/// Cookie site equality is NOT origin equality: ports do not participate,
/// but HTTP and HTTPS remain separate. IPs/public-suffix hosts match exactly.
/// Never use this to loosen CSP, CORS, script or resource credential checks.
pub(crate) fn same_site(left: &HttpUrl, right: &HttpUrl) -> bool {
    one_site(left.parts(), right.parts())
}

pub(crate) fn one_site(left: Parts<'_>, right: Parts<'_>) -> bool {
    if left.secure != right.secure {
        return false;
    }
    let (Some(left_host), Some(right_host)) =
        (canonical_cookie_host(left.host), canonical_cookie_host(right.host))
    else {
        return false;
    };
    if left_host.eq_ignore_ascii_case(right_host) {
        return true;
    }
    if left_host.parse::<IpAddr>().is_ok() || right_host.parse::<IpAddr>().is_ok() {
        return false;
    }
    let left = left_host.to_ascii_lowercase();
    let right = right_host.to_ascii_lowercase();
    match (
        crate::public_suffix::registrable_domain(&left),
        crate::public_suffix::registrable_domain(&right),
    ) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

/// Context for one top-level redirect chain. A cross-site hop permanently
/// removes Strict eligibility for that chain, including a return to its source.
/// The optional false context preserves an earlier cross-site UI reload.
pub(crate) struct NavigationContext<'a> {
    origin: Option<&'a Origin>,
    allowed: bool,
}

impl<'a> NavigationContext<'a> {
    pub(crate) fn new(origin: Option<&'a Origin>, reload: Option<bool>) -> Self {
        Self {
            origin,
            allowed: reload != Some(false),
        }
    }

    pub(crate) fn is_same_site(&self, target: &HttpUrl) -> bool {
        self.allowed && self.origin.is_some_and(|origin| origin.same_site(target))
    }

    pub(crate) fn redirect(&mut self, from: &HttpUrl, to: &HttpUrl) {
        self.allowed &= same_site(from, to);
    }
}

fn default_path(path: &str) -> &str {
    if !path.starts_with('/') {
        return "/";
    }
    match path.rfind('/') {
        Some(index) if index > 0 => &path[..index],
        _ => "/",
    }
}

fn path_matches(request: &str, cookie: &str) -> bool {
    request == cookie
        || request.starts_with(cookie)
            && (cookie.ends_with('/') || request.as_bytes().get(cookie.len()) == Some(&b'/'))
}

fn age_seconds(value: &str) -> Option<i64> {
    let digits = value.strip_prefix('-').unwrap_or(value);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if value.starts_with('-') {
        return Some(0);
    }
    Some(digits.bytes().fold(0, |total: i64, byte| {
        (total * 10 + i64::from(byte - b'0')).min(MAX_AGE_SECONDS)
    }))
}

fn number_prefix(token: &str, min: usize, max: usize) -> Option<(u32, &str)> {
    let length = token.bytes().take_while(u8::is_ascii_digit).count();
    if length < min || length > max {
        return None;
    }
    let number = token.as_bytes()[..length]
        .iter()
        .fold(0, |number, byte| number * 10 + u32::from(byte - b'0'));
    Some((number, &token[length..]))
}

fn time_token(token: &str) -> Option<(u32, u32, u32)> {
    let (hour, rest) = number_prefix(token, 1, 2)?;
    let (minute, rest) = number_prefix(rest.strip_prefix(':')?, 1, 2)?;
    let (second, _) = number_prefix(rest.strip_prefix(':')?, 1, 2)?;
    Some((hour, minute, second))
}

fn month_token(token: &str) -> Option<u32> {
    let month = token.get(..3)?;
    if token.as_bytes().get(3).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|name| name.eq_ignore_ascii_case(month))
    .map(|index| index as u32 + 1)
}

/// Scan the date's bounded tokens independently of weekday and formatting.
/// UTC conversion uses Gregorian year/month counts, not an OS date parser.
fn cookie_date(value: &str) -> Option<i64> {
    if !value.is_ascii() {
        return None;
    }
    let (mut time, mut day, mut month, mut year) = (None, None, None, None);
    for token in value.split(|ch: char| {
        matches!(ch as u32, 0x09 | 0x20..=0x2f | 0x3b..=0x40 | 0x5b..=0x60 | 0x7b..=0x7e)
    }) {
        if time.is_none() {
            if let Some(found) = time_token(token) {
                time = Some(found);
                continue;
            }
        }
        if day.is_none() {
            if let Some((found, _)) = number_prefix(token, 1, 2) {
                day = Some(found);
                continue;
            }
        }
        if month.is_none() {
            if let Some(found) = month_token(token) {
                month = Some(found);
                continue;
            }
        }
        if year.is_none() {
            if let Some((found, _)) = number_prefix(token, 2, 4) {
                year = Some(found);
            }
        }
    }
    let (hour, minute, second) = time?;
    let (day, month, mut year) = (day?, month?, year?);
    year += match year {
        0..=69 => 2000,
        70..=99 => 1900,
        _ => 0,
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = [
        31,
        28 + u32::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if year < 1601
        || day == 0
        || day > days_in_month[month as usize - 1]
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let leap_days = |year: u32| i64::from(year / 4 - year / 100 + year / 400);
    let before_month = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let days = 365 * (i64::from(year) - 1970) + leap_days(year - 1) - leap_days(1969)
        + before_month[month as usize - 1]
        + i64::from(leap && month > 2)
        + i64::from(day - 1);
    Some(days * 86400 + i64::from(hour * 3600 + minute * 60 + second))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleared_context_cannot_read_or_restore_document_cookies() {
        let session = Session::default();
        let source = url("https://account.example.test/page");
        let other = url("https://other.example.org/page");
        session.set_http(&source, "secret=old; Secure; Path=/").unwrap();
        let stale = session.context_generation(&source).unwrap();
        assert_eq!(session.document_at_context_generation(&source, stale), "secret=old");
        session.clear_site_data_contexts(&source).unwrap();
        assert!(session.document_at_context_generation(&source, stale).is_empty());
        assert!(session.set_document_at_context_generation(&source, "secret=restored", stale).is_err());
        assert_eq!(session.document(&source), "secret=old");
        assert_eq!(session.context_generation(&other).unwrap(), 0);
        session.set_document_at_context_generation(&other, "other=kept", 0).unwrap();
        assert_eq!(session.document(&other), "other=kept");
        let fresh = session.context_generation(&source).unwrap();
        session.set_document_at_context_generation(&source, "secret=fresh", fresh).unwrap();
        assert_eq!(session.document(&source), "secret=fresh");
    }

    #[test]
    fn site_data_cookie_clear_respects_private_suffixes_and_partitions() {
        let session = Session::default();
        let source = url("https://sub.foo.github.io/logout");
        let sibling = url("https://app.foo.github.io/");
        let tenant = url("https://bar.github.io/");
        let top = url("https://other.example.org/");
        session.set_http(&source, "source=secret; Secure; HttpOnly; Path=/").unwrap();
        session.set_http(&sibling, "sibling=secret; Secure; Path=/").unwrap();
        session.set_http(&tenant, "tenant=kept; Secure; Path=/").unwrap();
        session.set_http_with_access(&source,
            "partitioned=secret; Secure; Partitioned; SameSite=None; Path=/",
            Access::new(Some(&top.origin()), &source), false).unwrap();
        let generation = session.clear_generation().unwrap();
        assert_eq!(session.clear_site_data_cookies(&source).unwrap(), 3);
        assert_eq!(session.clear_generation().unwrap(), generation + 1);
        assert!(session.request_header(&source, true, false).is_empty());
        assert!(session.request_header(&sibling, true, false).is_empty());
        assert!(session.request_header_with_access(&source,
            Access::new(Some(&top.origin()), &source), false, false).is_empty());
        assert_eq!(session.request_header(&tenant, true, false), "tenant=kept");
        let plain = url("http://sub.foo.github.io/logout");
        assert_eq!(session.clear_site_data_cookies(&plain).unwrap(), 0);
        assert_eq!(session.request_header(&tenant, true, false), "tenant=kept");
    }

    #[test]
    fn clear_removes_http_only_and_partitioned_cookies_without_disclosing_values() {
        let session = Session::default();
        let first = url("https://first.example.test/");
        let resource = url("https://resource.other.test/");
        session.set_http(&first, "private=secret; HttpOnly; Secure; Path=/").unwrap();
        session.set_http_with_access(&resource,
            "partitioned=secret; Secure; Partitioned; SameSite=None; Path=/",
            Access::new(Some(&first.origin()), &resource), false).unwrap();
        assert!(session.request_header(&first, true, false).contains("private=secret"));
        assert!(session.request_header_with_access(&resource,
            Access::new(Some(&first.origin()), &resource), false, false).contains("partitioned=secret"));
        assert_eq!(session.clear().unwrap(), 2);
        assert_eq!(session.request_header(&first, true, false), "");
        assert_eq!(session.request_header_with_access(&resource,
            Access::new(Some(&first.origin()), &resource), false, false), "");
        assert_eq!(session.clear().unwrap(), 0);
        session.set_document(&first, "new=value; Secure; Path=/").unwrap();
        assert_eq!(session.document(&first), "new=value");
    }

    #[test]
    fn partitioned_cookies_keep_same_name_replacement_and_deletion_within_the_top_level_site() {
        let session = Session::default();
        let resource = url("https://resource.other.test/path");
        let first = url("https://app.example.test/");
        let peer = url("https://sibling.example.test:444/");
        let second = url("https://example.org/");
        let different_scheme = url("http://app.example.test/");
        let first_origin = first.origin();
        let one = Access::new(Some(&first_origin), &resource);
        let second_origin = second.origin();
        let two = Access::new(Some(&second_origin), &resource);
        let wire = |access| session.request_header_with_access(&resource, access, false, false);

        session.set_http(&resource, "id=global; Secure; SameSite=None; Path=/").unwrap();
        for (access, value) in [(one, "first"), (two, "second")] {
            session.set_http_with_access(
                &resource, &format!("id={value}; Secure; Partitioned; SameSite=None; Path=/"),
                access, false,
            ).unwrap();
        }
        assert_eq!(wire(one), "id=first");
        let peer_origin = peer.origin();
        assert_eq!(wire(Access::new(Some(&peer_origin), &resource)), "id=first");
        assert_eq!(wire(two), "id=second");
        let different_scheme_origin = different_scheme.origin();
        assert_eq!(wire(Access::new(Some(&different_scheme_origin), &resource)), "");
        assert_eq!(wire(Access::new(None, &resource)), "");
        assert_eq!(session.document(&resource), "id=global");

        for access in [one, Access::new(None, &resource)] {
            assert!(session.set_http_with_access(
                &resource, "id=; Secure; SameSite=None; Path=/; Max-Age=0", access, false,
            ).is_err());
        }
        session.set_http_with_access(
            &resource, "id=; Secure; Partitioned; SameSite=None; Path=/; Max-Age=0", one, false,
        ).unwrap();
        assert_eq!(wire(one), "");
        assert_eq!(wire(two), "id=second");
        assert_eq!(session.document(&resource), "id=global");
    }

    #[test]
    fn partitioned_cookies_require_secure_and_keep_http_only_and_same_site_rules() {
        let session = Session::default();
        let resource = url("https://resource.other.test/");
        let top = url("https://app.example.test/");
        let top_origin = top.origin();
        let access = Access::new(Some(&top_origin), &resource);
        for assignment in [
            "id=missing_secure; Partitioned; Path=/",
            "id=strict; Secure; Partitioned; SameSite=Strict; Path=/",
        ] {
            assert!(session.set_http_with_access(&resource, assignment, access, false).is_err());
        }
        assert!(session.set_http_with_access(
            &resource, "id=unknown; Secure; Partitioned; SameSite=None; Path=/",
            Access::new(None, &resource), false,
        ).is_err());
        session.set_http(
            &resource, "id=secret; Secure; Partitioned; HttpOnly; SameSite=None; Path=/",
        ).unwrap();
        assert!(session.set_document(
            &resource, "id=; Secure; Partitioned; SameSite=None; Path=/; Max-Age=0",
        ).is_err());
        assert!(session.document(&resource).is_empty());
        assert_eq!(session.request_header(&resource, true, true), "id=secret");
        assert!(session.request_header_with_access(&resource, access, false, false).is_empty());
    }
    use std::sync::Arc;

    const NOW: i64 = 1_700_000_000;

    fn url(text: &str) -> HttpUrl {
        crate::url::parse(text).unwrap().0
    }

    #[test]
    fn refreshed_private_suffix_separates_hosted_tenant_cookies_and_sites() {
        let first = url("https://a.localhost.cc/");
        let second = url("https://b.localhost.cc/");
        let session = Session::default();
        assert!(session.set_document(&first, "shared=secret; Domain=localhost.cc; Secure; Path=/").is_err());
        assert!(!same_site(&first, &second));
        assert!(session.request_header(&second, true, false).is_empty());
    }

    fn request(session: &Session, target: &HttpUrl) -> String {
        session.get_at(target, false, true, false, NOW)
    }

    #[test]
    fn cross_site_subresource_non_none_creation_overwrite_and_deletion_leave_store_untouched() {
        let target = url("https://resource.example.test/");
        for suffix in ["", "; SameSite=Lax", "; SameSite=Strict", "; SameSite=invalid"] {
            let session = Session::default();
            session.set_at(&target, "id=kept; Path=/; Secure; HttpOnly; SameSite=None", true, NOW).unwrap();
            session.set_at(&target, "expired=retained; Path=/; Max-Age=1", true, NOW).unwrap();
            for assignment in [format!("new=refused; Path=/{suffix}"),
                format!("id=refused; Path=/{suffix}"),
                format!("id=; Path=/; Max-Age=0{suffix}")] {
                let error = session.set_at_context(&target, &assignment, true, false, NOW + 2).unwrap_err();
                assert!(!error.contains("refused") && !error.contains("kept"));
                // Refusal precedes even expiry cleanup, not just replacement.
                let store = session.store.lock().unwrap();
                assert_eq!(store.next_creation, 2);
                assert_eq!(store.cookies.len(), 2);
                assert_eq!(store.cookies[0].name, "id");
                assert_eq!(store.cookies[0].value, "kept");
                assert!(store.cookies[0].http_only && store.cookies[0].secure);
                assert_eq!(store.cookies[0].creation, 0);
                assert_eq!(store.cookies[1].name, "expired");
                assert_eq!(store.cookies[1].expires, Some(NOW + 1));
            }
            assert_eq!(session.get_at(&target, false, false, false, NOW + 2), "id=kept");
            assert_eq!(session.get_at(&target, true, true, false, NOW + 2), "");
        }
    }

    #[test]
    fn cross_site_subresource_none_secure_uses_normal_http_only_scope_expiry_and_replacement() {
        let session = Session::default();
        let target = url("https://resource.example.test/a/page");
        session.set_at_context(&target, "visible=one; Path=/a; Secure; SameSite=None; Max-Age=10", true, false, NOW).unwrap();
        session.set_at_context(&target, "hidden=secret; Path=/a; Secure; HttpOnly; SameSite=None", true, false, NOW).unwrap();
        assert_eq!(session.get_at(&target, false, false, false, NOW), "visible=one; hidden=secret");
        assert_eq!(session.get_at(&target, true, true, false, NOW), "visible=one");
        assert_eq!(session.get_at(&url("http://resource.example.test/a/page"), false, false, false, NOW), "");
        assert_eq!(session.get_at(&url("https://resource.example.test/else"), false, false, false, NOW), "");
        assert_eq!(session.get_at(&url("https://other.example.test/a/page"), false, false, false, NOW), "");
        session.set_at_context(&target, "visible=two; Path=/a; Secure; SameSite=None; Max-Age=10", true, false, NOW + 1).unwrap();
        assert_eq!(session.store.lock().unwrap().cookies[0].creation, 0);
        assert_eq!(session.get_at(&target, false, false, false, NOW + 10), "visible=two; hidden=secret");
        assert_eq!(session.get_at(&target, false, false, false, NOW + 11), "hidden=secret");
        session.set_at_context(&target, "hidden=; Path=/a; Secure; HttpOnly; SameSite=None; Max-Age=0", true, false, NOW + 11).unwrap();
        assert_eq!(session.get_at(&target, false, false, false, NOW + 11), "");
        // The restriction uses the incoming flag, not the old cookie's flag.
        session.set_at(&target, "old=first; Path=/a; SameSite=Strict", true, NOW + 12).unwrap();
        session.set_at_context(&target, "old=changed; Path=/a; Secure; SameSite=None", true, false, NOW + 12).unwrap();
        assert_eq!(session.get_at(&target, false, false, false, NOW + 12), "old=changed");
        assert!(!format!("{session:?}").contains("changed"));
    }

    #[test]
    fn same_site_subresource_keeps_existing_creation_and_safe_retrieval_semantics() {
        let legacy = Session::default();
        let resource = Session::default();
        let target = url("https://resource.example.test/a/page");
        for assignment in ["default=one; Path=/", "lax=two; Path=/; SameSite=Lax",
            "strict=three; Path=/; SameSite=Strict", "invalid=four; Path=/; SameSite=invalid",
            "none=five; Path=/; Secure; SameSite=None", "hidden=six; Path=/; Secure; HttpOnly",
            "deep=seven; Path=/a", "deep=changed; Path=/a", "default=; Path=/; Max-Age=0"] {
            legacy.set_at(&target, assignment, true, NOW).unwrap();
            resource.set_at_context(&target, assignment, true, true, NOW).unwrap();
        }
        for at in [NOW, NOW + 1] {
            for same_site in [false, true] {
                for top_level_safe in [false, true] {
                    assert_eq!(resource.get_at(&target, false, same_site, top_level_safe, at),
                        legacy.get_at(&target, false, same_site, top_level_safe, at));
                }
            }
            assert_eq!(resource.get_at(&target, true, true, false, at),
                legacy.get_at(&target, true, true, false, at));
        }
    }

    #[test]
    fn subresource_none_still_requires_secure_origin_domain_and_prefix_protections() {
        let session = Session::default();
        let target = url("https://resource.example.test/a/page");
        for assignment in ["bad=one; SameSite=None", "bad=one; Secure; SameSite=None; Domain=other.test",
            "bad=one; Secure; SameSite=None; Domain=test",
            "__Host-bad=one; Secure; SameSite=None; Path=/other",
            "__Host-bad=one; Secure; SameSite=None; Path=/; Domain=resource.example.test"] {
            assert!(session.set_at_context(&target, assignment, true, false, NOW).is_err());
        }
        assert!(session.set_at_context(&url("http://resource.example.test/a/page"),
            "bad=one; Secure; SameSite=None", true, false, NOW).is_err());
        assert_eq!(session.store.lock().unwrap().cookies.len(), 0);
        session.set_at_context(&target, "protected=secret; Path=/; Secure; HttpOnly; SameSite=None", true, false, NOW).unwrap();
        for assignment in ["protected=changed; Path=/; Secure; SameSite=None",
            "protected=; Path=/; Secure; SameSite=None; Max-Age=0"] {
            assert!(session.set_at(&target, assignment, false, NOW).is_err());
        }
        assert_eq!(session.get_at(&target, false, false, false, NOW), "protected=secret");
        assert_eq!(session.get_at(&target, true, true, false, NOW), "");
    }

    #[test]
    fn http_and_document_views_preserve_path_and_creation_order() {
        let session = Session::default();
        let target = url("https://example.test/a/page?query=1");
        session
            .set_at(&target, "root=private; Path=/; HttpOnly; Secure", true, NOW)
            .unwrap();
        session.set_at(&target, "first=one", false, NOW).unwrap();
        session.set_at(&target, "second=two", true, NOW).unwrap();
        session
            .set_at(&target, "first=changed", false, NOW)
            .unwrap();
        assert_eq!(
            request(&session, &target),
            "first=changed; second=two; root=private"
        );
        assert_eq!(
            session.get_at(&target, true, true, false, NOW),
            "first=changed; second=two"
        );
        assert_eq!(
            request(&session, &url("https://example.test/a")),
            "first=changed; second=two; root=private"
        );
        assert_eq!(
            request(&session, &url("https://example.test/ab")),
            "root=private"
        );
        assert_eq!(request(&session, &url("http://example.test/")), "");
    }

    #[test]
    fn matching_domain_shares_only_with_its_domain_and_children() {
        let session = Session::default();
        let target = url("https://www.example.test/path");
        session
            .set_at(
                &target,
                "SID=upper; Domain=.EXAMPLE.test; Path=/",
                true,
                NOW,
            )
            .unwrap();
        session
            .set_at(&target, "sid=lower; Domain=www.example.test", true, NOW)
            .unwrap();
        assert_eq!(
            request(&session, &url("https://www.example.test:8443/")),
            "SID=upper; sid=lower"
        );
        assert_eq!(request(&session, &url("https://example.test/")), "SID=upper");
        assert_eq!(request(&session, &url("https://consent.example.test/")), "SID=upper");
        assert_eq!(request(&session, &url("https://child.www.example.test/")), "SID=upper; sid=lower");
        for other in ["https://badexample.test/", "https://example.test.attacker.test/"] {
            assert_eq!(request(&session, &url(other)), "");
        }
        for domain in [
            "other.test",
            "badexample.test",
            "example.test.",
            "..example.test",
        ] {
            assert!(session
                .set_at(&target, &format!("x=secret; Domain={domain}"), true, NOW)
                .is_err());
        }
        let ip = url("http://127.0.0.1/");
        assert!(session
            .set_at(&ip, "ip=yes; Domain=0.0.1", true, NOW)
            .is_err());
        session
            .set_at(&ip, "ip=yes; Domain=127.0.0.1", true, NOW)
            .unwrap();
        assert_eq!(request(&session, &ip), "ip=yes");
    }

    #[test]
    fn newly_listed_public_suffix_refuses_cross_tenant_cookie_scope() {
        let session = Session::default();
        let tenant = url("https://x.api.br/");
        let sibling = url("https://y.api.br/");
        assert!(session
            .set_at(&tenant, "shared=bad; Domain=api.br; Path=/", true, NOW)
            .is_err());
        session.set_at(&tenant, "host=ok; Path=/", true, NOW).unwrap();
        assert_eq!(request(&session, &tenant), "host=ok");
        assert_eq!(request(&session, &sibling), "");
    }

    #[test]
    fn scripts_and_insecure_origins_cannot_overwrite_protected_cookies() {
        let session = Session::default();
        let https = url("https://example.test/login/page");
        let http = url("http://example.test/login/page");
        session
            .set_at(
                &https,
                "auth=secret; Path=/login; Secure; HttpOnly",
                true,
                NOW,
            )
            .unwrap();
        for assignment in [
            "auth=changed; Path=/login",
            "auth=; Path=/login; Max-Age=0",
            "other=x; HttpOnly",
        ] {
            assert!(session.set_at(&https, assignment, false, NOW).is_err());
        }
        for assignment in [
            "auth=changed; Path=/login",
            "auth=; Path=/login; Max-Age=0",
            "auth=shadow; Path=/login/deep",
            "new=secret; Secure",
        ] {
            assert!(session.set_at(&http, assignment, true, NOW).is_err());
        }
        assert_eq!(request(&session, &https), "auth=secret");
        assert_eq!(session.get_at(&https, true, true, false, NOW), "");
        session
            .set_at(&http, "auth=separate; Path=/other", true, NOW)
            .unwrap();
        session
            .set_at(
                &https,
                "auth=replaced; Path=/login; Secure; HttpOnly",
                true,
                NOW,
            )
            .unwrap();
        assert_eq!(request(&session, &https), "auth=replaced");
    }

    #[test]
    fn script_cannot_shadow_deeper_http_only_cookie_from_broader_path() {
        let session = Session::default();
        let target = url("https://example.test/login/page");
        session.set_at(&target, "auth=private; Secure; HttpOnly; Path=/login", true, NOW).unwrap();
        assert!(session.set_at(&target, "auth=shadow; Secure; Path=/", false, NOW).is_err());
        assert!(session.set_at(&target, "auth=; Secure; Path=/; Max-Age=0", false, NOW).is_err());
        assert!(session.set_at(&target,
            "auth=shadow; Secure; Domain=example.test; Path=/", false, NOW).is_err());
        session.set_at(&target, "auth=elsewhere; Secure; Path=/other", false, NOW).unwrap();
        session.set_at(&target, "other=visible; Secure; Path=/", false, NOW).unwrap();
        assert_eq!(request(&session, &target), "auth=private; other=visible");
        assert_eq!(session.get_at(&target, true, true, false, NOW), "other=visible");
        session.set_at(&target, "auth=server; Secure; HttpOnly; Path=/", true, NOW).unwrap();
        assert_eq!(request(&session, &target), "auth=private; other=visible; auth=server");
    }

    #[test]
    fn document_domain_cookie_cannot_shadow_host_only_http_only_identity() {
        let session = Session::default();
        let target = url("https://example.test/login");
        session.set_at(&target, "auth=private; Secure; HttpOnly; Path=/login", true, NOW).unwrap();
        assert!(session.set_at(&target,
            "auth=shadow; Secure; Domain=example.test; Path=/login", false, NOW).is_err());
        assert!(session.set_at(&target,
            "auth=; Secure; Domain=example.test; Path=/login; Max-Age=0", false, NOW).is_err());
        assert_eq!(request(&session, &target), "auth=private");
        assert_eq!(session.get_at(&target, true, true, false, NOW), "");
        let sibling = url("https://sub.example.test/login");
        session.set_at(&target,
            "auth=domain; Secure; HttpOnly; Domain=example.test; Path=/login", true, NOW).unwrap();
        assert_eq!(request(&session, &target), "auth=private; auth=domain");
        assert_eq!(request(&session, &sibling), "auth=domain");
        session.set_at(&target, "auth=host; Secure; HttpOnly; Path=/login", true, NOW).unwrap();
        assert_eq!(request(&session, &target), "auth=host; auth=domain");
        assert_eq!(request(&session, &sibling), "auth=domain");
    }

    #[test]
    fn mixed_case_prefixes_keep_their_security_rules_and_distinct_names() {
        let session = Session::default();
        let target = url("https://example.test/");
        for assignment in [
            "__Secure-id=x",
            "__sEcUrE-id=x",
            "__Host-id=x; Secure",
            "__hOsT-id=x; Secure; Path=/else",
            "__Host-id=x; Secure; Path=/; Domain=example.test",
        ] {
            assert!(session.set_at(&target, assignment, true, NOW).is_err());
        }
        assert!(session
            .set_at(
                &url("http://example.test/"),
                "__Secure-id=x; Secure",
                true,
                NOW
            )
            .is_err());
        session
            .set_at(&target, "__Host-id=upper; Secure; Path=/", false, NOW)
            .unwrap();
        session
            .set_at(&target, "__host-id=lower; Secure; Path=/", false, NOW)
            .unwrap();
        assert_eq!(
            request(&session, &target),
            "__Host-id=upper; __host-id=lower"
        );
    }

    #[test]
    fn http_provenance_prefixes_require_server_secure_http_only_and_host_scope() {
        let session = Session::default();
        let target = url("https://example.test/");
        for name in ["__Http-id", "__http-id", "__Host-Http-id", "__host-http-id"] {
            assert!(session.set_at(&target, &format!("{name}=script; Secure; Path=/"), false, NOW).is_err(), "{name}");
            assert!(session.set_at(&target, &format!("{name}=server; Secure; Path=/"), true, NOW).is_err(), "{name}");
            assert!(session.set_at(&target, &format!("{name}=server; HttpOnly; Path=/"), true, NOW).is_err(), "{name}");
            session.set_at(&target, &format!("{name}=server; Secure; HttpOnly; Path=/"), true, NOW).unwrap();
        }
        assert!(session.document(&target).is_empty());
        assert!(session.set_at(&target,
            "__Host-Http-wide=server; Secure; HttpOnly; Domain=example.test; Path=/", true, NOW).is_err());
        assert!(session.set_at(&target,
            "__Host-Http-path=server; Secure; HttpOnly; Path=/other", true, NOW).is_err());
        assert!(session.set_at(&target,
            "__Host-Http-script=script; Secure; HttpOnly; Path=/", false, NOW).is_err());
        assert!(session.request_header(&target, true, false).contains("__Http-id=server"));
    }

    #[test]
    fn samesite_lax_defaults_and_safe_top_level_exception_are_explicit() {
        let session = Session::default();
        let target = url("https://example.test/");
        for assignment in [
            "default=a",
            "strict=b; SameSite=Strict",
            "lax=c; SameSite=Lax",
            "none=d; Secure; SameSite=None",
            "unknown=e; SameSite=unknown",
        ] {
            session.set_at(&target, assignment, true, NOW).unwrap();
        }
        assert!(session
            .set_at(&target, "bad=x; SameSite=None", true, NOW)
            .is_err());
        assert_eq!(session.get_at(&target, false, false, false, NOW), "none=d");
        assert_eq!(
            session.get_at(&target, false, false, true, NOW),
            "default=a; lax=c; none=d; unknown=e"
        );
        assert_eq!(
            request(&session, &target),
            "default=a; strict=b; lax=c; none=d; unknown=e"
        );
        assert_eq!(
            session.get_at(&url("http://example.test/"), false, false, false, NOW),
            ""
        );
    }

    #[test]
    fn expiry_max_age_precedence_deletion_and_lifetime_caps() {
        let session = Session::default();
        let target = url("https://example.test/");
        session
            .set_at(
                &target,
                "a=one; Max-Age=2; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
                true,
                NOW,
            )
            .unwrap();
        assert_eq!(
            session.get_at(&target, false, true, false, NOW + 1),
            "a=one"
        );
        assert_eq!(session.get_at(&target, false, true, false, NOW + 2), "");
        session
            .set_at(
                &target,
                "a=two; Expires=Tue, 14 Nov 2023 22:13:21 GMT; Max-Age=+2",
                true,
                NOW,
            )
            .unwrap();
        assert_eq!(request(&session, &target), "a=two");
        assert_eq!(session.get_at(&target, false, true, false, NOW + 1), "");
        session
            .set_at(
                &target,
                "a=three; Max-Age=9999999999999999999999999999999",
                true,
                NOW,
            )
            .unwrap();
        assert_eq!(
            session.get_at(&target, false, true, false, NOW + MAX_AGE_SECONDS - 1),
            "a=three"
        );
        assert_eq!(
            session.get_at(&target, false, true, false, NOW + MAX_AGE_SECONDS),
            ""
        );
        session
            .set_at(
                &target,
                "a=four; Expires=Tue, 01 Jan 9999 00:00:00 GMT",
                true,
                NOW,
            )
            .unwrap();
        assert_eq!(
            session.get_at(&target, false, true, false, NOW + MAX_AGE_SECONDS),
            ""
        );
        session.set_at(&target, "a=five", true, NOW).unwrap();
        session
            .set_at(
                &target,
                "a=gone; Max-Age=-999999999999999999999999999",
                false,
                NOW,
            )
            .unwrap();
        assert_eq!(request(&session, &target), "");
    }

    #[test]
    fn cookie_dates_accept_common_forms_and_reject_invalid_calendar_values() {
        for text in [
            "Tue, 14 Nov 2023 22:13:20 GMT",
            "Tuesday, 14-Nov-23 22:13:20 GMT",
            "Tue Nov 14 22:13:20 2023",
        ] {
            assert_eq!(cookie_date(text), Some(NOW));
        }
        assert_eq!(cookie_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(
            cookie_date("Tue, 29 Feb 2000 00:00:00 GMT"),
            Some(951_782_400)
        );
        assert_eq!(
            cookie_date("Mon, 01 Jan 1601 00:00:00 GMT"),
            Some(-11_644_473_600)
        );
        for text in [
            "31 Feb 2024 00:00:00 GMT",
            "29 Feb 2100 00:00:00 GMT",
            "01 Jan 1599 00:00:00 GMT",
            "01 Jan 2024 24:00:00 GMT",
            "01 Jan 2024 00:00:60 GMT",
            "Jan 2024 00:00:00 GMT",
            "not a date",
        ] {
            assert_eq!(cookie_date(text), None, "{text}");
        }
    }

    #[test]
    fn syntax_rejections_do_not_leak_input_and_valid_quotes_are_retained() {
        let session = Session::default();
        let target = url("https://example.test/");
        for assignment in [
            "=sensitive",
            "bad name=sensitive",
            "bad:name=sensitive",
            "n=sensitive\r\nInjected: yes",
            "n=sensitive\0",
            "n=sensitive,other",
            "n=\"sensitive",
            "n=sensitive\\x",
            "n=sensitiveé",
        ] {
            let error = session.set_at(&target, assignment, true, NOW).unwrap_err();
            assert!(!error.contains("sensitive"));
        }
        assert!(session
            .set_at(&target, &format!("n={}", "x".repeat(4095)), true, NOW)
            .is_err());
        session
            .set_at(&target, "quoted=\"a=b\"; Unknown=ignored", true, NOW)
            .unwrap();
        session.set_at(&target, "empty=", true, NOW).unwrap();
        assert_eq!(request(&session, &target), "quoted=\"a=b\"; empty=");
        assert!(!format!("{session:?}").contains("quoted"));
        assert!(!format!("{session:?}").contains("a=b"));
    }

    #[test]
    fn capacity_rejects_atomically_and_expiry_releases_space() {
        let session = Session::default();
        let target = url("https://example.test/");
        for index in 0..MAX_DOMAIN_COOKIES {
            session
                .set_at(&target, &format!("c{index}=keep; Max-Age=2"), true, NOW)
                .unwrap();
        }
        assert!(session
            .set_at(&target, "extra=rejected", true, NOW)
            .is_err());
        session.set_at(&target, "c0=changed", true, NOW).unwrap();
        assert!(request(&session, &target).starts_with("c0=changed; c1=keep"));
        session
            .set_at(&target, "extra=accepted", true, NOW + 2)
            .unwrap();
        assert_eq!(
            session.get_at(&target, false, true, false, NOW + 2),
            "c0=changed; extra=accepted"
        );

        let total = Session::default();
        for index in 0..MAX_COOKIES {
            total
                .set_at(&url(&format!("https://h{index}.test/")), "n=v", true, NOW)
                .unwrap();
        }
        assert!(total
            .set_at(&url("https://another.test/"), "n=v", true, NOW)
            .is_err());
        let bytes = Session::default();
        for index in 0..15 {
            bytes
                .set_at(
                    &target,
                    &format!("c{index}={}", "v".repeat(4000)),
                    true,
                    NOW,
                )
                .unwrap();
        }
        bytes.set_at(&target, "last=keep", true, NOW).unwrap();
        assert!(bytes
            .set_at(&target, &format!("huge={}", "w".repeat(4090)), true, NOW)
            .is_ok());
        assert!(bytes
            .set_at(&target, &format!("last={}", "x".repeat(4090)), true, NOW)
            .is_err());
        assert!(request(&bytes, &target).ends_with("last=keep"));
    }

    #[test]
    fn output_limit_skips_whole_cookies_without_losing_shorter_later_entries() {
        let session = Session::default();
        let target = url("https://example.test/a/page");
        let first = format!("a={}", "x".repeat(4090));
        let second = format!("b={}", "y".repeat(4090));
        session.set_at(&target, &first, false, NOW).unwrap();
        session.set_at(&target, &second, false, NOW).unwrap();
        session.set_at(&target, "c=last", false, NOW).unwrap();
        let expected = format!("{first}; c=last");
        assert_eq!(request(&session, &target), expected);
        assert_eq!(session.get_at(&target, true, true, false, NOW), expected);
        assert!(expected.len() <= MAX_OUTPUT_BYTES);
    }

    #[test]
    fn public_session_api_is_shared_in_memory_and_never_debugs_values() {
        let session = Arc::new(Session::default());
        let target = url("https://example.test/");
        let workers: Vec<_> = (0..4)
            .map(|index| {
                let session = Arc::clone(&session);
                let target = target.clone();
                std::thread::spawn(move || {
                    session
                        .set_http(&target, &format!("worker{index}=secret; Secure; HttpOnly"))
                        .unwrap();
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
        session
            .set_document(&target, "visible=yes; Secure")
            .unwrap();
        assert_eq!(session.document(&target), "visible=yes");
        let sent = session.request_header(&target, true, false);
        assert_eq!(sent.split("; ").count(), 5);
        assert!(!format!("{session:?}").contains("secret"));
        assert!(Session::default()
            .request_header(&target, true, false)
            .is_empty());
    }
}

#[cfg(test)]
#[path = "cookies_domain_tests.rs"]
mod domain_tests;
