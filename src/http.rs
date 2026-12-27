//! Bounded HTTP/1.1 GET/form-POST transport, using standard-library sockets.
//! Message framing follows RFC 9110 / RFC 9112. HTTPS uses our TLS implementation.
//! Gzip/zlib content decoding follows framing and precedes document/image parsing.
//! No proxy, HTTP credentials or response cache. Browser loads can attach a
//! bounded memory-only cookie session. A document load can
//! share at most three authenticated connections, each with one exchange at a
//! time. Only complete, unambiguous HTTP/1.1 messages permit another request.

use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::url::{HttpUrl, Origin};
use crate::{compression, network_trace, random, tls, trust};
use network_trace::PhaseKind;

#[cfg(test)]
#[path = "http_network_tests.rs"]
mod network_tests;

#[cfg(test)]
#[path = "http_deadline_tests.rs"]
mod deadline_tests;

#[cfg(test)]
#[path = "http_capacity_tests.rs"]
mod capacity_tests;

#[cfg(test)]
#[path = "http_field_capacity_tests.rs"]
mod field_capacity_tests;

#[path = "http_connect.rs"]
mod connection;
use connection::{connect, lna_address_space};
pub(crate) use connection::AddressSpace;

#[path = "http_hsts.rs"]
pub(crate) mod hsts;

#[path = "http_media_cors.rs"]
mod media_cors;
pub(crate) use media_cors::{CorsSettingsMode as StylesheetMode, CorsSettingsMode, Credentials as MediaCredentials};

#[path = "http_stylesheet.rs"]
mod stylesheet;
pub(crate) use stylesheet::{check_request as check_stylesheet_request, StylesheetFailure, StylesheetResponse};

#[path = "http_script_request.rs"]
pub(crate) mod script_request;
#[path = "http_script_referrer.rs"]
pub(crate) mod script_referrer;
#[path = "http_image_request.rs"]
pub(crate) mod image_request;
pub(crate) use script_request::{
    OPAQUE_STATUS, ScriptCredentials, ScriptMethod, ScriptOriginHeader, ScriptRedirect,
    ScriptRequest,
};

/// Browser-owned source of a top-level document navigation. Cookie context is
/// separate: address-bar actions may retain the old page for SameSite checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NavigationInitiator {
    Direct,
    Origin(Origin),
    /// A native page-link activation with the origin of the page of the link.
    ActivatedLink(Option<Origin>),
    /// An accepted native form input default action, separate from script forms.
    ActivatedForm(Option<Origin>),
    Opaque,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum FetchSite {
    SameOrigin,
    SameSite,
    CrossSite,
}

fn trustworthy_fetch_metadata_url(url: &HttpUrl) -> bool {
    url.secure
        || url.host.eq_ignore_ascii_case("localhost")
        || url.host.to_ascii_lowercase().ends_with(".localhost")
        || url.host.parse::<IpAddr>().is_ok_and(|address| address.is_loopback())
}

fn document_fetch_site(initiator: &NavigationInitiator, target: &HttpUrl) -> Option<FetchSite> {
    match initiator {
        NavigationInitiator::Direct => None,
        NavigationInitiator::Opaque | NavigationInitiator::ActivatedLink(None)
        | NavigationInitiator::ActivatedForm(None) => Some(FetchSite::CrossSite),
        NavigationInitiator::Origin(origin) | NavigationInitiator::ActivatedLink(Some(origin))
        | NavigationInitiator::ActivatedForm(Some(origin))
            if origin.owns(target) => Some(FetchSite::SameOrigin),
        NavigationInitiator::Origin(origin) | NavigationInitiator::ActivatedLink(Some(origin))
        | NavigationInitiator::ActivatedForm(Some(origin))
            if origin.same_site(target) => Some(FetchSite::SameSite),
        NavigationInitiator::Origin(_) | NavigationInitiator::ActivatedLink(Some(_))
        | NavigationInitiator::ActivatedForm(Some(_)) => Some(FetchSite::CrossSite),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptFetchMode {
    Cors,
    NoCors,
    SameOrigin,
}

impl From<bool> for ScriptFetchMode {
    fn from(no_cors: bool) -> Self {
        if no_cors { Self::NoCors } else { Self::Cors }
    }
}

impl ScriptFetchMode {
    fn wire(self) -> &'static str {
        match self {
            Self::Cors => "cors",
            Self::NoCors => "no-cors",
            Self::SameOrigin => "same-origin",
        }
    }
}

fn append_resource_fetch_metadata(
    request: &mut String,
    target: &HttpUrl,
    origin: &Origin,
    mode: &str,
    destination: &str,
    worst_site: &mut FetchSite,
) -> Result<(), String> {
    let site = if origin.owns(target) {
        FetchSite::SameOrigin
    } else if origin.same_site(target) {
        FetchSite::SameSite
    } else {
        FetchSite::CrossSite
    };
    *worst_site = (*worst_site).max(site);
    if !trustworthy_fetch_metadata_url(target) {
        return Ok(());
    }
    append_request_field(request, "Sec-Fetch-Dest", destination)?;
    append_request_field(request, "Sec-Fetch-Mode", mode)?;
    append_request_field(request, "Sec-Fetch-Site", match worst_site {
        FetchSite::SameOrigin => "same-origin",
        FetchSite::SameSite => "same-site",
        FetchSite::CrossSite => "cross-site",
    })
}

fn append_script_fetch_metadata(
    request: &mut String,
    target: &HttpUrl,
    origin: &Origin,
    mode: ScriptFetchMode,
    worst_site: &mut FetchSite,
) -> Result<(), String> {
    append_resource_fetch_metadata(request, target, origin, mode.wire(), "empty", worst_site)
}

fn append_document_fetch_metadata(
    request: &mut String,
    target: &HttpUrl,
    initiator: &NavigationInitiator,
    worst_site: &mut FetchSite,
) -> Result<(), String> {
    if let Some(site) = document_fetch_site(initiator, target) {
        *worst_site = (*worst_site).max(site);
    }
    if !trustworthy_fetch_metadata_url(target) {
        return Ok(());
    }
    append_request_field(request, "Sec-Fetch-Dest", "document")?;
    append_request_field(request, "Sec-Fetch-Mode", "navigate")?;
    let site = match initiator {
        NavigationInitiator::Direct => "none",
        _ => match worst_site {
            FetchSite::SameOrigin => "same-origin",
            FetchSite::SameSite => "same-site",
            FetchSite::CrossSite => "cross-site",
        },
    };
    append_request_field(request, "Sec-Fetch-Site", site)?;
    if matches!(initiator, NavigationInitiator::ActivatedLink(_) | NavigationInitiator::ActivatedForm(_)) {
        append_request_field(request, "Sec-Fetch-User", "?1")?;
    }
    Ok(())
}

// Other callers retain the existing transport and exact-origin arguments.
enum ResourceFetch<'origin, 'state, 'upload> {
    Cors(media_cors::Config<'origin>),
    Font(&'origin Origin),
    /// Without CORS. The flag says that the page requires an embedder grant.
    DisplayImage(&'origin Origin, bool, Option<script_referrer::Hops<'origin>>),
    CorsImage(media_cors::Config<'origin>, Option<script_referrer::Hops<'origin>>),
    Stylesheet(&'state mut stylesheet::State<'origin>, StylesheetMode),
    Script {
        config: media_cors::Config<'origin>,
        force_preflight: bool,
        no_cors: bool,
        script_mode: ScriptFetchMode,
        redirect: ScriptRedirect,
        referrer: Option<script_referrer::Hops<'origin>>,
        response: Option<&'state mut dyn FnMut(script_request::ResponseUpdate<'_>)>,
        body_sent: Option<&'upload mut dyn FnMut()>,
    },
}

#[derive(Clone, Copy)]
enum RedirectBody {
    #[cfg(test)]
    Read,
    SkipWithLocation,
    SkipAll,
}

enum ResponseRead<'a> {
    Headers {
        status: u16,
        text: &'a str,
        fields: &'a [(String, String)],
    },
    Body(&'a [u8], usize),
}

type ResponseObserver<'a> = dyn FnMut(ResponseRead<'_>) + 'a;
type BodyObserver<'a> = dyn FnMut(&[u8]) + 'a;

const MAX_BODY_BYTES: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy)]
struct BodyLimits {
    wire: usize,
    decoded: usize,
}

impl BodyLimits {
    fn uniform(limit: usize) -> Self {
        Self {
            wire: limit,
            decoded: limit,
        }
    }

    fn capped(self, limit: usize) -> Self {
        Self {
            wire: self.wire.min(limit),
            decoded: self.decoded.min(limit),
        }
    }

    fn validate(self) -> Result<(), String> {
        if self.wire > MAX_BODY_BYTES || self.decoded > MAX_BODY_BYTES {
            return Err("HTTP body limit cannot exceed 512 MiB.".into());
        }
        Ok(())
    }
}

/// The body that a form can send. Its text alone can have as many bytes.
pub const MAX_FORM_BYTES: usize = 64 * 1024 * 1024;
const FORM_TOO_LARGE: &str = "HTTP form request body exceeds 64 MiB.";
pub const USER_AGENT: &str = concat!("ChezCat/", env!("CARGO_PKG_VERSION"));
const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_LINE_BYTES: usize = 8 * 1024;
const MAX_CHUNK_METADATA: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 5;

// Fetch Standard section 2.9. This sorted table blocks HTTP(S) from speaking
// to unrelated services, including after an HSTS or redirect URL rewrite.
const BAD_HTTP_PORTS: &[u16] = &[
    0, 1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77,
    79, 87, 95, 101, 102, 103, 104, 109, 110, 111, 113, 115, 117, 119, 123,
    135, 137, 139, 143, 161, 179, 389, 427, 465, 512, 513, 514, 515, 526,
    530, 531, 532, 540, 548, 554, 556, 563, 587, 601, 636, 989, 990, 993,
    995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000,
    6566, 6665, 6666, 6667, 6668, 6669, 6679, 6697, 10080,
];

fn bad_http_port(port: u16) -> bool {
    BAD_HTTP_PORTS.binary_search(&port).is_ok()
}
const MAX_CONTENT_CODINGS: usize = 4;
const MAX_EMPTY_CODINGS: usize = 32;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
// One initial exchange plus at most five redirects; retries do not add time.
const OVERALL_TIMEOUT: Duration = Duration::from_secs(20 * (MAX_REDIRECTS as u64 + 1));
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const POLL_TIMEOUT: Duration = Duration::from_millis(200);
const MAX_CONNECTIONS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchMode {
    Normal,
    /// This browser has no local HTTP cache; also instruct intermediaries not
    /// to retain this response for a script's no-store request.
    NoStore,
    /// Skip browser caches when one is added, omit conditional validators and
    /// ask intermediary caches to validate with the origin (RFC 9111 5.2.1.4).
    FullReload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormPostEncoding {
    UrlEncoded,
    PlainText,
    Multipart(crate::form_multipart_boundary::MultipartBoundary),
}

impl std::fmt::Display for FormPostEncoding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UrlEncoded => formatter.write_str("application/x-www-form-urlencoded"),
            Self::PlainText => formatter.write_str("text/plain"),
            Self::Multipart(boundary) => {
                formatter.write_str(crate::form_multipart_boundary::MEDIA_PREFIX)?;
                formatter.write_str(boundary.as_str())
            }
        }
    }
}

/// Navigation payloads are explicit; resource requests continue to use GET.
/// No submitted values are written to the activity report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Get,
    Script { request: ScriptRequest, origin: Origin, origin_header: ScriptOriginHeader },
    FormPost {
        body: Vec<u8>,
        /// A local document has an opaque origin, serialized as `null`.
        origin: Option<HttpUrl>,
        encoding: FormPostEncoding,
    },
}

impl Request {
    pub fn is_post(&self) -> bool {
        matches!(self, Self::FormPost { .. } | Self::Script {request:ScriptRequest {method:ScriptMethod::Post,..},..})
    }

    fn method(&self) -> &str {
        match self {
            Self::Script { request, .. } => request.method.name(),
            other => other.trace_method(),
        }
    }

    fn trace_method(&self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::FormPost { .. } => "POST",
            Self::Script { request, .. } => request.method.trace_name(),
        }
    }

    fn body(&self) -> &[u8] {
        match self {
            Self::Get => &[],
            Self::FormPost { body, .. } => body,
            Self::Script {request,..}=>&request.body,
        }
    }

    fn redirect(&mut self, status: u16, from: &HttpUrl, to: &HttpUrl) -> Result<(), String> {
        if from.secure && !to.secure {
            return Err("HTTPS redirect to unencrypted HTTP was blocked.".into());
        }
        if let Self::Script {request,..}=self {
            if from.secure && !to.secure {return Err("HTTPS script request redirect to HTTP was blocked.".into());}
            request.redirect(status,from,to);
            return Ok(());
        }
        if self.is_post() {
            if matches!(status, 301..=303) {
                *self = Self::Get;
            } else if !from.same_origin(to) {
                return Err("Cross-origin redirect retaining a POST body was blocked; form values were not forwarded.".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Response {
    pub document_timing:Option<network_trace::DocumentTiming>,
    pub url: HttpUrl,
    /// Actual followed redirect provenance, including chains returning to the
    /// original URL. Never infer document identity from a final URL comparison.
    pub redirected: bool,
    /// Serialized redirect fragment. None preserves the caller's fragment; Some("") clears it.
    pub fragment: Option<String>,
    pub status: u16,
    /// Received HTTP reason phrase with bytes represented as Latin-1 code points.
    pub status_text: String,
    pub encoded_body_bytes: usize,
    /// Authenticated protocol of the final exchange, not an assumed version.
    pub protocol: Option<&'static str>,
    /// The final exchange can be GET after a POST redirect. Callers use this
    /// to avoid an automatic POST replay during refresh/history navigation.
    pub request_is_post: bool,
    /// Final cookie request context, retained even when no Cookie field was
    /// sent. UI reloads must not upgrade an originally cross-site navigation.
    pub cookie_same_site: bool,
    /// Original headers; Content-Encoding and Content-Length describe the
    /// encoded representation. `body` contains the fully decoded bytes.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub events: Vec<String>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }
}

pub fn fetch(
    url: &HttpUrl,
    limit: usize,
    same_origin: Option<&Origin>,
    cancel: &AtomicBool,
    trust: &trust::Store,
    mode: FetchMode,
) -> Result<Response, String> {
    fetch_request(url, &Request::Get, limit, same_origin, cancel, trust, mode)
}

pub fn fetch_request(
    url: &HttpUrl,
    initial: &Request,
    limit: usize,
    same_origin: Option<&Origin>,
    cancel: &AtomicBool,
    trust: &trust::Store,
    mode: FetchMode,
) -> Result<Response, String> {
    // Standalone callers keep their original one-exchange lifetime. The loader
    // explicitly owns a Pool for its document and supported subresources.
    fetch_in_pool(
        &Pool::new(cancel, trust),
        url,
        initial,
        BodyLimits::uniform(limit),
        same_origin,
        mode,
        false,
        "document",
        false,
        None,
        None,
        None,
    )
}

struct ClassicScriptFetch<'a> {
    origin: &'a Origin,
    require_corp: bool,
    credentialless: bool,
    muted_errors: std::cell::Cell<bool>,
    received_bytes: std::cell::Cell<usize>,
}

impl<'a> ClassicScriptFetch<'a> {
    fn new(origin: &'a Origin, require_corp: bool, credentialless: bool) -> Self {
        Self { origin, require_corp, credentialless, muted_errors: std::cell::Cell::new(false), received_bytes: std::cell::Cell::new(0) }
    }

    fn admit_hop(&self, target: &HttpUrl) -> Result<bool, String> {
        check_classic_script_origin(self.origin, target)?;
        // Origin exit permanently mutes exception details and prevents
        // credential use, even if a later redirect returns to the origin.
        let same_origin_chain = !self.muted_errors.get() && self.origin.owns(target);
        self.muted_errors.set(!same_origin_chain);
        Ok(same_origin_chain)
    }

    fn received(&self, bytes: usize) -> Result<(), String> {
        let bytes = self.received_bytes.get().checked_add(bytes)
            .ok_or("Classic script received-byte accounting overflow.")?;
        self.received_bytes.set(bytes);
        Ok(())
    }
}

pub(crate) struct ClassicScriptResponse {
    pub(crate) response: Response,
    pub(crate) muted_errors: bool,
    pub(crate) received_bytes: usize,
}

pub(crate) struct ClassicScriptFailure {
    pub(crate) message: String,
    pub(crate) received_bytes: usize,
}

#[allow(clippy::too_many_arguments)]
fn fetch_in_pool(
    pool: &Pool<'_>,
    url: &HttpUrl,
    initial: &Request,
    limits: BodyLimits,
    same_origin: Option<&Origin>,
    mode: FetchMode,
    retain: bool,
    kind: &'static str,
    document: bool,
    classic_script: Option<&ClassicScriptFetch<'_>>,
    resource_guard: Option<&ResourceFilter<'_>>,
    resource: Option<ResourceFetch<'_, '_, '_>>,
) -> Result<Response, String> {
    fetch_in_pool_upgraded(pool, url, initial, limits, same_origin, mode, retain, kind,
        document, classic_script, resource_guard, resource, false)
}

#[allow(clippy::too_many_arguments)]
fn fetch_in_pool_upgraded(
    pool: &Pool<'_>,
    url: &HttpUrl,
    initial: &Request,
    limits: BodyLimits,
    same_origin: Option<&Origin>,
    mode: FetchMode,
    retain: bool,
    kind: &'static str,
    document: bool,
    classic_script: Option<&ClassicScriptFetch<'_>>,
    resource_guard: Option<&ResourceFilter<'_>>,
    resource: Option<ResourceFetch<'_, '_, '_>>,
    upgrade_insecure: bool,
) -> Result<Response, String> {
    let cancel = pool.cancel;
    let classic_origin = classic_script.map(|script| script.origin);
    limits.validate()?;
    let body_limit=if matches!(initial,Request::Script {..}) {MAX_BODY_BYTES}else{MAX_FORM_BYTES};
    if initial.body().len() > body_limit {
        return Err(if matches!(initial,Request::Script {..}) {"Script request body exceeds the HTTP body policy."}else{FORM_TOO_LARGE}.into());
    }
    let overall_deadline = pool.new_overall_deadline()?;
    let mut current = match &pool.hsts {
        Some(store) => store.transport_url(url, SystemTime::now(), Instant::now())?,
        None => url.clone(),
    };
    let mut outgoing = match initial {
        Request::Script { request, origin, origin_header } => Request::Script {
            request: request.try_copy()?,
            origin: origin.clone(),
            origin_header: *origin_header,
        },
        _=>initial.clone(),
    };
    let mut fragment = None;
    let mut visited = HashSet::new();
    let mut fetch_site = FetchSite::SameOrigin;
    let mut events = Vec::new();
    let mut document_cookie_context = crate::cookies::NavigationContext::new(
        pool.cookie_origin.as_ref(),
        pool.cookie_context,
    );
    let public_image = match &resource {
        Some(ResourceFetch::DisplayImage(origin, require_corp, _)) => Some((*origin, image_request::Embedding::Display { require_corp: *require_corp })),
        Some(ResourceFetch::CorsImage(config, _)) => Some((config.origin, image_request::Embedding::Cors)),
        _ => None,
    };
    let script_no_cors = matches!(&resource, Some(ResourceFetch::Script { no_cors: true, .. }));
    let script_fetch_mode = match &resource {
        Some(ResourceFetch::Script { script_mode, .. }) => Some(*script_mode),
        _ => None,
    };
    let (mut cors, mut stylesheet, resource_document, mut script_response, script_preflight,
        mut body_sent, redirect, mut referrer, resource_metadata) = match resource {
        Some(ResourceFetch::DisplayImage(origin, _, referrer)) =>
            (None, None, Some(origin), None, None, None, ScriptRedirect::Follow, referrer,
                Some((origin, "image", "no-cors"))),
        Some(ResourceFetch::CorsImage(config, referrer)) => (
            Some(media_cors::State::new(config)?), None, Some(config.origin), None, None, None, ScriptRedirect::Follow, referrer,
                Some((config.origin, "image", "cors"))),
        Some(ResourceFetch::Cors(config)) => (
            Some(media_cors::State::new(config)?), None, Some(config.origin), None, None, None, ScriptRedirect::Follow, None, None,
        ),
        Some(ResourceFetch::Font(origin)) => {
            let config = media_cors::Config { origin, credentials: MediaCredentials::SameOrigin, omit: false };
            (Some(media_cors::State::new(config)?), None, Some(origin), None, None, None, ScriptRedirect::Follow, None,
                Some((origin, "font", "cors")))
        }
        Some(ResourceFetch::Stylesheet(state, mode)) => {
            let origin = state.origin();
            let request_mode = if mode == StylesheetMode::NoCors { "no-cors" } else { "cors" };
            (None, Some(state), Some(origin), None, None, None, ScriptRedirect::Follow, None,
                Some((origin, "style", request_mode)))
        }
        Some(ResourceFetch::Script { config, force_preflight, no_cors, response, body_sent, redirect, referrer, .. }) => (
            Some(media_cors::State::new(config)?), None, Some(config.origin), response,
            (!no_cors).then_some(force_preflight), body_sent, redirect, referrer, None,
        ),
        None => (None, None, same_origin.or(classic_origin), None, None, None, ScriptRedirect::Follow, None, None),
    };
    let display_origin = public_image.and_then(|(origin, embedding)|
        matches!(embedding, image_request::Embedding::Display { .. }).then_some(origin));
    // Once a redirect of a classic script or an image leaves its document
    // origin, credentials remain omitted for the rest of the chain, even when
    // it returns.
    let mut resource_credentials = true;
    let script_origin = if document {
        pool.document_origin.as_ref()
    } else {
        None
    };

    let result = (|| {
        for redirects in 0..=MAX_REDIRECTS {
            check(cancel, Deadline { hard: overall_deadline, script: pool.script_timeout })?;
            if let Some(store) = &pool.hsts {
                current = store.transport_url(&current, SystemTime::now(), Instant::now())?;
            }
            // Renew only for the next admitted redirect hop. Pool checkout and
            // the existing stale-GET retry share this same clipped deadline.
            let hard = Instant::now()
                .checked_add(pool.hop_timeout)
                .ok_or("HTTP hop deadline is out of range.")?
                .min(overall_deadline);
            let deadline = Deadline { hard, script: pool.script_timeout };
            check(cancel, deadline)?;
            if bad_http_port(current.port) {
                let error = "HTTP(S) request to a blocked service port was refused.";
                pool.network.blocked(&current.display(), kind, error);
                return Err(error.into());
            }
            if same_origin.is_some() || classic_origin.is_some() || script_origin.is_some() || cors.is_some() || stylesheet.is_some() || display_origin.is_some() {
                // Check every automatic destination before DNS, connecting
                // or sending bytes, including a permitted URL's redirect.
                // User-initiated document navigation remains unrestricted.
                if let Err(error) = pool.check_resource(&current) {
                    pool.network.blocked(&current.display(), kind, &error);
                    return Err(error);
                }
            }
            if document {
                if let Some(guard) = pool.document_filter {
                    if let Err(error) = guard(&current) {
                        pool.network.blocked(&current.display(), kind, &error);
                        return Err(error);
                    }
                }
            }
            if let Some(script) = classic_script {
                resource_credentials = script.admit_hop(&current).inspect_err(|error| {
                    pool.network.blocked(&current.display(), kind, error);
                })?;
            }
            if let Some(origin) = display_origin { resource_credentials &= origin.owns(&current); }
            if let Some(stylesheet) = stylesheet.as_deref_mut() {
                if let Err(error) = stylesheet.prepare(&current) {
                    pool.network.blocked(&current.display(), kind, &error);
                    return Err(error);
                }
            }
            if let Some(guard) = resource_guard {
                if let Err(error) = guard(&current) {
                    pool.network.blocked(&current.display(), kind, &error);
                    return Err(error);
                }
            }
            if let Some(cors) = &mut cors {
                if let Err(error) = cors.prepare(&current) {
                    pool.network.blocked(&current.display(), kind, &error);
                    return Err(error);
                }
            }
            if same_origin.is_some_and(|origin| !origin.came_from(&current)) {
                pool.network.blocked(
                    &current.display(),
                    kind,
                    "Cross-origin resource redirect blocked.",
                );
                return Err("Cross-origin resource navigation or redirect was blocked.".into());
            }
            if script_origin.is_some_and(|origin| !origin.owns(&current)) {
                pool.network.blocked(
                    &current.display(),
                    kind,
                    "Cross-origin script navigation redirect blocked.",
                );
                return Err("Cross-origin script navigation or redirect was blocked.".into());
            }
            let mut request = request(&current, &outgoing, mode)?;
            if document {
                append_document_fetch_metadata(&mut request, &current,
                    &pool.navigation_initiator, &mut fetch_site)?;
            }
            if let (Some(mode), Request::Script { origin, .. }) = (script_fetch_mode, &outgoing) {
                append_script_fetch_metadata(&mut request, &current, origin, mode, &mut fetch_site)?;
            }
            if let Some((origin, destination, mode)) = resource_metadata {
                append_resource_fetch_metadata(&mut request, &current, origin, mode, destination, &mut fetch_site)?;
            }
            if let Some(classic) = classic_script {
                let mode = if cors.is_some() { "cors" } else { "no-cors" };
                append_resource_fetch_metadata(
                    &mut request, &current, classic.origin, mode, "script", &mut fetch_site)?;
            }
            if let Some(referrer) = &mut referrer {
                referrer.append(&current, &mut request)?;
            }
            let cors_origin = cors.as_ref().and_then(media_cors::State::request_origin);
            let opaque = script_no_cors && cors_origin.is_some();
            let corp_origin = resource_document.filter(|_| opaque);
            let resource_origin = cors_origin.filter(|_| !script_no_cors)
                .or_else(|| stylesheet.as_deref().and_then(stylesheet::State::request_origin));
            if let Some(origin) = resource_origin {
                append_request_field(&mut request, "Origin", origin)?;
            } else if let Request::Script { origin, request: script, origin_header } = &outgoing {
                if !matches!(script.method, ScriptMethod::Get | ScriptMethod::Head) {
                    match origin_header {
                        ScriptOriginHeader::Null => append_request_field(&mut request, "Origin", "null")?,
                        ScriptOriginHeader::Owner => append_request_field(&mut request, "Origin", &origin.to_string())?,
                    }
                }
            }
            let address = current.display();
            if !visited.insert((script_request::copy_text(outgoing.method())?, address.clone())) {
                return Err("HTTP redirect loop detected.".into());
            }
            if let (Some(force), Some(cors), Request::Script { request, origin, .. }) =
                (script_preflight, &cors, &outgoing)
            {
                pool.preflight_script_hop(&current, request, origin, cors, force, deadline, &mut events, &mut fetch_site)?;
                check(cancel, deadline)?;
            }
            events.push(format!("{} {}", outgoing.trace_method(), redacted_activity_url(&current)?));
            let cookie_same_site = if let Some(cors) = &cors {
                cors.same_site(&current)
            } else if let Some(stylesheet) = stylesheet.as_deref() {
                stylesheet.same_site(&current)
            } else if document {
                document_cookie_context.is_same_site(&current)
            } else {
                // Resource requests have their own already-checked document
                // origin. A top-level reload override must not affect them.
                resource_credentials
                    && same_origin.or(classic_origin).or(display_origin).is_some_and(|origin| origin.same_site(&current))
            };
            let resource_credentials_allowed = cors.as_ref().map_or_else(
                || stylesheet.as_deref().map_or(resource_credentials, stylesheet::State::credentials_allowed),
                media_cors::State::credentials_allowed,
            );
            // Navigation selects the destination's partition at each hop.
            // Subresources retain the owning top-level site across redirects.
            // Freeze the clear generation before constructing/sending this hop.
            let cookie_clear_generation = pool.cookies.as_deref()
                .map(crate::cookies::Session::clear_generation).transpose()?;
            let cookie_access = if document { crate::cookies::Access::own(&current) }
                else { crate::cookies::Access::new(resource_document, &current) };
            if let Some(cookies) = pool.cookies.as_ref().filter(|_| resource_credentials_allowed) {
                let value = cookies.request_header_with_access(
                    &current,
                    cookie_access,
                    cookie_same_site,
                    document && !outgoing.is_post(),
                );
                if !value.is_empty() {
                    append_request_field(&mut request, "Cookie", &value)?;
                    events.push(
                        "Session Cookie header sent; values omitted from this report.".into(),
                    );
                }
            }
            if matches!(outgoing,Request::FormPost {..}) {
                events.push(format!(
                    "FORM BODY: {} bytes; values omitted from this report.",
                    outgoing.body().len()
                ));
            }
            let response_limits = stylesheet.as_deref()
                .map_or(limits, |stylesheet| limits.capped(stylesheet.remaining_bytes()));
            let can_store_cookies = resource_credentials_allowed
                && (document || stylesheet.is_some() || cors.is_some()
                    || same_origin.or(classic_origin).or(display_origin).is_some_and(|origin| origin.owns(&current)));
            let cookie_store = pool.cookies.as_deref().filter(|_| can_store_cookies);
            let mut cookie_counts = None;
            let observe_script_response = script_response.is_some();
            let mut body_admitted = false;
            let mut on_response = |update: ResponseRead<'_>| {
                let Some(observe) = script_response.as_deref_mut() else { return; };
                let (status, status_text, headers) = match update {
                    ResponseRead::Headers { status, text, fields } => (status, text, fields),
                    ResponseRead::Body(bytes, capacity) => {
                        if body_admitted {
                            if let Some(terminal_bytes) = capacity.checked_add(fragment.as_ref().map_or(0, String::capacity)) {
                                observe(script_request::ResponseUpdate::Body(bytes, terminal_bytes));
                            }
                        }
                        return;
                    }
                };
                cookie_counts = Some(store_response_cookies(
                    cookie_store, &current, cookie_access, document || cookie_same_site,
                    cookie_clear_generation, headers,
                ));
                if cookie_counts.as_ref().is_some_and(Result::is_err) {
                    return;
                }
                // An ineligible response must never enter the script queue.
                // The completed exchange reports its network error normally.
                if (!script_no_cors && cors.as_ref().is_some_and(|cors| cors.check_response(headers).is_err()))
                    || corp_origin.is_some_and(|origin| check_resource_corp(origin, &current, headers).is_err())
                {
                    return;
                }
                let snapshot = || -> Result<Response, String> {
                    Ok(Response {
                        document_timing: None,
                        url: script_request::copy_url(&current)?,
                        redirected: !opaque && redirects != 0,
                        fragment: None,
                        status: if opaque { OPAQUE_STATUS } else { status },
                        status_text: if opaque { String::new() } else { script_request::copy_text(status_text)? },
                        encoded_body_bytes: 0,
                        protocol: None,
                        request_is_post: outgoing.is_post(),
                        cookie_same_site,
                        headers: if opaque { Vec::new() } else { script_request::copy_headers(headers)? },
                        body: Vec::new(),
                        events: Vec::new(),
                    })
                };
                // Preview allocation refusal leaves the terminal exchange available.
                if let Ok(response) = snapshot() {
                    body_admitted = !opaque;
                    observe(script_request::ResponseUpdate::Headers(response));
                }
            };
            let hsts_clear_generation = pool.hsts.as_ref().map(|store| store.clear_generation());
            let (message, protocol) = pool.exchange(
                &current,
                &outgoing,
                &request,
                response_limits,
                deadline,
                retain,
                &mut events,
                kind,
                document,
                classic_script,
                stylesheet.as_deref_mut(),
                observe_script_response.then_some(&mut on_response),
                public_image,
                false,
                redirect,
                body_sent.take(),
            )?;
            if let (Some(store), Some(generation)) = (&pool.hsts, hsts_clear_generation) {
                if store.observe_at_generation(&current, &message.headers,
                    SystemTime::now(), Instant::now(), generation).is_err() {
                    events.push("Transport-security state could not be saved; later insecure requests will be blocked until recovery.".into());
                }
            }
            events.push(
                if message.redirect_body_skipped {
                    format!(
                        "HTTP framing: {}; redirect body intentionally skipped.",
                        message.framing.description()
                    )
                } else {
                    format!(
                        "HTTP framing: {}; {} encoded body bytes received.",
                        message.framing.description(),
                        message.encoded_bytes
                    )
                },
            );
            if let Some(origin) = classic_origin.filter(|_| cors.is_none()) {
                check_resource_corp(origin, &current, &message.headers)?;
                if classic_script.is_some_and(|script| script.require_corp) {
                    check_embedder_corp(origin, &current, &message.headers)?;
                }
            }
            let (accepted, declined) = cookie_counts.unwrap_or_else(|| store_response_cookies(
                cookie_store, &current, cookie_access, document || cookie_same_site,
                cookie_clear_generation, &message.headers,
            ))?;
            if accepted + declined > 0 {
                events.push(format!("Set-Cookie headers: {accepted} processed by the bounded session store; {declined} declined. Cookie values are omitted from this report."));
            }
            // Eligible cookie effects are processed before the CORS verdict.
            // CORS may deny response use after eligible cookie effects.
            if let Some(origin) = corp_origin {
                check_resource_corp(origin, &current, &message.headers)?;
            }
            if let Some(cors) = cors.as_ref().filter(|_| !script_no_cors) {
                cors.check_response(&message.headers)?;
            }
            if let Some(stylesheet) = stylesheet.as_deref() {
                stylesheet.check_response(&current, &message.headers)?;
            }
            if is_redirect(message.status) && redirect == ScriptRedirect::Error {
                return Err("Fetch rejected a redirect response.".into());
            }
            if is_redirect(message.status) && redirect == ScriptRedirect::Follow {
                if let Some(location) = unique_header(&message.headers, "location")? {
                    if redirects == MAX_REDIRECTS {
                        return Err("HTTP redirect limit reached (5).".into());
                    }
                    let (mut next, next_fragment) = current.resolve(location)?;
                    if upgrade_insecure && !next.secure {
                        next.secure = true;
                        if next.port == 80 { next.port = 443; }
                    }
                    let next = match &pool.hsts {
                        Some(store) => store.transport_url(&next, SystemTime::now(), Instant::now())?,
                        None => next,
                    };
                    let was_post = outgoing.is_post();
                    outgoing.redirect(message.status, &current, &next)?;
                    if let Some(referrer) = &mut referrer {
                        referrer.redirect(&message.headers);
                    }
                    if next_fragment.is_some() {
                        fragment = next_fragment;
                    }
                    events.push(format!(
                        "HTTP {} redirect to {}",
                        message.status,
                        redacted_activity_url(&next)?
                    ));
                    if was_post && !outgoing.is_post() {
                        events.push(
                        "Redirect changes POST to GET; form body and content headers discarded."
                            .into(),
                    );
                    }
                    // Once a redirect leaves the schemeful site, returning
                    // cannot restore Strict cookies. Sibling subdomains inside
                    // one registrable domain are not a cross-site hop.
                    document_cookie_context.redirect(&current, &next);
                    if let Some(cors) = &mut cors { cors.redirect(&current, &next); }
                    if let Some(stylesheet) = stylesheet.as_deref_mut() { stylesheet.redirect(&current, &next); }
                    current = next;
                    continue;
                }
            }
            if !message.codings.is_empty() {
                let names = message
                    .codings
                    .iter()
                    .map(|coding| coding.name())
                    .collect::<Vec<_>>()
                    .join(", ");
                events.push(format!(
                    "HTTP Content-Encoding: {names}; {} encoded bytes -> {} decoded bytes",
                    message.encoded_bytes,
                    message.body.len()
                ));
            }
            events.push(format!(
                "HTTP {}: {} body bytes",
                message.status,
                message.body.len()
            ));
            return Ok(Response {
                document_timing:message.document_timing,
                redirected: redirects != 0,
                url: current,
                fragment,
                status: message.status,
                status_text: message.status_text,
                encoded_body_bytes: message.encoded_bytes,
                protocol,
                request_is_post: outgoing.is_post(),
                cookie_same_site,
                headers: message.headers,
                body: message.body,
                events: std::mem::take(&mut events),
            });
        }
        Err("HTTP redirect limit reached.".into())
    })();
    result.map_err(|error| failure_with_activity(error, &events))
}

pub(crate) fn store_response_cookies(
    store: Option<&crate::cookies::Session>,
    url: &HttpUrl,
    access: crate::cookies::Access<'_>,
    same_site: bool,
    clear_generation: Option<u64>,
    headers: &[(String, String)],
) -> Result<(usize, usize), String> {
    let mut accepted = 0;
    let mut declined = 0;
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("set-cookie") {
            continue;
        }
        if store.zip(clear_generation).is_some_and(|(cookies, generation)|
            cookies.set_http_with_access_at_generation(url, value, access, same_site, generation).is_ok()) {
            accepted += 1;
        } else {
            declined += 1;
        }
    }
    // Clear-Site-Data is a secure-response directive. Apply it after all
    // Set-Cookie fields, including on redirects and responses later denied by
    // CORS. The caller only supplies a store for credential-eligible fetches.
    if url.secure && headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("clear-site-data")
            && comma_separated_field_members(value).any(|member| {
                matches!(member.trim_matches([' ', '\t']), "\"cookies\"" | "\"*\"")
            })
    }) {
        if let Some(store) = store {
            store.clear_site_data_cookies(url)?;
        }
    }
    if url.secure && headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("clear-site-data")
            && comma_separated_field_members(value).any(|member| {
                matches!(member.trim_matches([' ', '\t']), "\"executionContexts\"" | "\"*\"")
            })
    }) {
        if let Some(store) = store { store.clear_site_data_contexts(url)?; }
    }
    if url.secure && headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("clear-site-data")
            && comma_separated_field_members(value).any(|member| {
                matches!(member.trim_matches([' ', '\t']), "\"cache\"" | "\"*\"")
            })
    }) {
        if let Some(store) = store { store.clear_site_data_cache(url)?; }
    }
    Ok((accepted, declined))
}

// Commas within HTTP quoted strings belong to their field member.
// Keep the quoted bytes in the member so each caller can apply its own grammar.
pub(crate) fn comma_separated_field_members(value: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    let mut escaped = false;
    value.split(move |character| {
        if escaped {
            escaped = false;
        } else if quoted && character == '\\' {
            escaped = true;
        } else if character == '"' {
            quoted = !quoted;
        } else if character == ',' && !quoted {
            return true;
        }
        false
    })
}

/// Select the last syntactically valid MIME member from the ordered response
/// fields. Fetch MIME extraction does not use the first Content-Type field.
/// Keep the original field member for document, script, and stylesheet charset decoding.
pub(crate) fn response_content_type(headers: &[(String, String)]) -> Option<&str> {
    let token = |value: &str| !value.is_empty() && value.bytes().all(|byte|
        byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte));
    headers.iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .flat_map(|(_, value)| comma_separated_field_members(value))
        .map(|member| member.trim_matches([' ', '\t']))
        .filter(|member| {
            let essence = member.split(';').next().unwrap_or("").trim_matches([' ', '\t']);
            essence.split_once('/').is_some_and(|(kind, subtype)| token(kind) && token(subtype))
        })
        .last()
}

fn append_request_field(request: &mut String, name: &str, value: &str) -> Result<(), String> {
    let field = name.len().checked_add(2).and_then(|size| size.checked_add(value.len()))
        .ok_or("HTTP request field length overflow.")?;
    let extra = field.checked_add(2).ok_or("HTTP request field length overflow.")?;
    if field > MAX_LINE_BYTES || request.len().checked_add(extra).is_none_or(|size| size > MAX_HEADER_BYTES)
        || value.bytes().any(|byte| byte < 32 || byte == 127) || !request.ends_with("\r\n\r\n") {
        return Err("HTTP request field exceeds its allowed framing or size.".into());
    }
    request.try_reserve(extra).map_err(|_| "Could not retain the HTTP request field.")?;
    request.truncate(request.len() - 2);
    request.push_str(name);request.push_str(": ");request.push_str(value);request.push_str("\r\n\r\n");
    Ok(())
}

/// Deliberately narrower than general no-CORS fetching: only secure pages
/// may include another secure origin. No scheme downgrade or local-file path
/// can enter this API, and callers still enforce CSP and JavaScript MIME.
pub(crate) fn check_classic_script_origin(
    origin: &Origin,
    target: &HttpUrl,
) -> Result<(), String> {
    if origin.owns(target) || origin.is_secure() && target.secure {
        Ok(())
    } else {
        Err("Cross-origin classic scripts require an HTTPS document and HTTPS destination; HTTP origin changes and mixed content are blocked.".into())
    }
}

/// Check no-CORS response restrictions on each guarded exchange,
/// including redirects, before following another URL or accepting cookies.
/// Site equality uses checked-in public and private suffix boundaries; IPs and
/// hosts without a registrable domain retain exact-host scope.
fn corp_same_site(origin: &Origin, target: &HttpUrl) -> bool {
    let Some(origin) = origin.parts() else { return false };
    // A secure response never grants a non-secure initiator same-site access.
    if !origin.secure && target.secure {
        return false;
    }
    if origin.host.eq_ignore_ascii_case(&target.host) {
        return true;
    }
    if origin.host.parse::<IpAddr>().is_ok() || target.host.parse::<IpAddr>().is_ok() {
        return false;
    }
    // URL validation permits one DNS root dot; remove it before PSL lookup.
    // Otherwise unrelated private-suffix tenants can collapse to the same
    // apparent trailing label.
    let origin_host = origin.host.strip_suffix('.').unwrap_or(origin.host).to_ascii_lowercase();
    let target_host = target.host.strip_suffix('.').unwrap_or(&target.host).to_ascii_lowercase();
    match (
        crate::public_suffix::registrable_domain(&origin_host),
        crate::public_suffix::registrable_domain(&target_host),
    ) {
        (Some(origin_site), Some(target_site)) => origin_site == target_site,
        _ => false,
    }
}

fn check_resource_corp(
    origin: &Origin,
    target: &HttpUrl,
    headers: &[(String, String)],
) -> Result<(), String> {
    if origin.owns(target) {
        return Ok(());
    }
    let mut fields = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("cross-origin-resource-policy"));
    let Some((_, value)) = fields.next() else {
        return Ok(());
    };
    if fields.next().is_some() {
        return Err(
            "Ambiguous Cross-Origin-Resource-Policy headers; cross-origin resource declined.".into(),
        );
    }
    match value.trim() {
        "same-origin" => Err("Cross-Origin-Resource-Policy same-origin blocked this resource response.".into()),
        "same-site" if !corp_same_site(origin, target) => {
            Err("Cross-Origin-Resource-Policy same-site blocked this resource response.".into())
        }
        // The defined header values are case-sensitive. Invalid single values
        // are ignored, while ambiguous repeated fields fail conservatively.
        _ => Ok(()),
    }
}

/// COEP require-corp needs an affirmative response grant for a foreign
/// no-CORS resource, including each redirected response.
fn check_embedder_corp(
    origin: &Origin,
    target: &HttpUrl,
    headers: &[(String, String)],
) -> Result<(), String> {
    if origin.owns(target) {
        return Ok(());
    }
    let value = unique_header(headers, "cross-origin-resource-policy")?
        .ok_or("Cross-Origin-Embedder-Policy require-corp needs an explicit response grant.")?;
    match value.trim() {
        "cross-origin" => Ok(()),
        "same-site" if corp_same_site(origin, target) => Ok(()),
        _ => Err("Cross-Origin-Embedder-Policy require-corp declined this resource response.".into()),
    }
}

/// A public HTTPS image can be embedded without making its bytes available
/// to scripts. Files that say they are something else are refused before their
/// body is read. For the others the native decoder looks at the content.
fn display_image_response(
    status: u16,
    headers: &[(String, String)],
) -> Result<bool, String> {
    if is_redirect(status) {
        // The caller skips this body and checks the next address.
        return Ok(unique_header(headers, "location")?.is_some());
    }
    let Some(value) = unique_header(headers, "content-type")? else { return Ok(true) };
    // An error with a picture as its body is shown like any other picture.
    if comma_separated_field_members(value).nth(1).is_some() { return Ok(false); }
    let mime = value.split(';').next().unwrap_or("").trim_matches([' ', '\t']);
    if mime.get(..6).is_some_and(|kind| kind.eq_ignore_ascii_case("image/")) || mime.is_empty() { return Ok(true); }
    // Servers that do not know a file call it bytes, and older ones text.
    if ["application/octet-stream", "binary/octet-stream"].iter().any(|kind| mime.eq_ignore_ascii_case(kind)) { return Ok(true); }
    let nosniff = headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case("x-content-type-options"))
        .flat_map(|(_, value)| value.split(',')).next().is_some_and(|value| value.trim_matches([' ', '\t']).eq_ignore_ascii_case("nosniff"));
    Ok(mime.eq_ignore_ascii_case("text/plain") && !nosniff)
}

pub(crate) fn redacted_activity_url(url: &HttpUrl) -> Result<String, String> {
    // Activity is returned on successful responses as well as failures. A
    // path or query can contain reset tokens, credentials, or form values.
    let host = checked_host(url)?;
    let scheme = if url.secure { "https" } else { "http" };
    let query = if url.query.is_some() { "?[query omitted]" } else { "" };
    Ok(format!("{scheme}://{host}/[path omitted]{query}"))
}
fn failure_with_activity(error: String, events: &[String]) -> String {
    // Keep the authenticated protocol/peer details even when a later response
    // fails. Raw headers, response bodies and form bodies never enter this
    // trace. URL paths and queries may carry credentials or reset tokens.
    const LIMIT: usize = 16 * 1024;
    const OMITTED: &str = "\n[additional activity omitted]";
    let mut output = error;
    output.push_str("\nConnection activity:");
    for event in events {
        output.push_str("\n  ");
        // Request events start with a method; redirect events have a fixed
        // marker. Recognize the URL itself so added script methods cannot
        // accidentally bypass diagnostic redaction.
        let request_url = event.split_once(' ').and_then(|(_, address)| {
            (address.starts_with("http://") || address.starts_with("https://"))
                .then_some(event.len() - address.len())
        });
        let redirect_url = event.starts_with("HTTP ").then(|| {
            event.find(" redirect to ").map(|at| at + " redirect to ".len())
        }).flatten();
        if let Some(start) = redirect_url.or(request_url) {
            let address = &event[start..];
            let scheme_len = if address.starts_with("https://") { 8 } else if address.starts_with("http://") { 7 } else { 0 };
            let authority = &address[scheme_len..];
            let end = authority.find(['/', '?', '#']).unwrap_or(authority.len());
            output.push_str(&event[..start]);
            if scheme_len != 0 && end != 0 {
                output.push_str(&address[..scheme_len + end]);
                output.push_str("/[path omitted]");
                if address.contains('?') { output.push_str("?[query omitted]"); }
            } else {
                output.push_str("[address omitted]");
            }
        } else {
            output.push_str(event);
        }
        if output.len() > LIMIT {
            break;
        }
    }
    if output.len() > LIMIT {
        let mut end = LIMIT - OMITTED.len();
        while !output.is_char_boundary(end) {
            end -= 1;
        }
        output.truncate(end);
        output.push_str(OMITTED);
    }
    output
}

fn checked_host(url: &HttpUrl) -> Result<String, String> {
    if url.host.is_empty() || url.host.len() > 253 || !url.host.is_ascii() {
        return Err("Invalid HTTP host.".into());
    }
    if url.host.contains(':') {
        if !matches!(url.host.parse::<IpAddr>(), Ok(IpAddr::V6(_))) {
            return Err("Invalid IPv6 HTTP host.".into());
        }
    } else if !url
        .host
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    {
        return Err("Invalid HTTP host characters.".into());
    }
    Ok(url.host_header())
}

fn request(url: &HttpUrl, outgoing: &Request, mode: FetchMode) -> Result<String, String> {
    let host = checked_host(url)?;
    if url.path.len() > MAX_LINE_BYTES
        || url
            .query
            .as_ref()
            .is_some_and(|query| query.len() > MAX_LINE_BYTES)
    {
        return Err("HTTP request target exceeds the line-size limit.".into());
    }
    let target = url.request_target();
    if target.len() > MAX_LINE_BYTES - 16
        || !target.starts_with('/')
        || !target
            .bytes()
            .all(|byte| (0x21..=0x7e).contains(&byte) && !matches!(byte, b'#' | b'\\'))
    {
        return Err("Invalid or oversized HTTP request target.".into());
    }
    let cache_headers = match mode {
        FetchMode::Normal => "",
        FetchMode::NoStore => "Cache-Control: no-store\r\n",
        FetchMode::FullReload => "Cache-Control: no-cache\r\nPragma: no-cache\r\n",
    };
    let form_headers = match outgoing {
        Request::Get => String::new(),
        Request::Script {request,..}=>request.wire_headers()?,
        Request::FormPost { body, origin, encoding } => {
            if body.len() > MAX_FORM_BYTES {
                return Err(FORM_TOO_LARGE.into());
            }
            let origin = match origin {
                Some(origin) => format!(
                    "{}://{}",
                    if origin.secure { "https" } else { "http" },
                    checked_host(origin)?
                ),
                None => "null".to_owned(),
            };
            format!(
                "Content-Type: {encoding}\r\nContent-Length: {}\r\nOrigin: {origin}\r\n",
                body.len()
            )
        }
    };
    let method = outgoing.method();
    if method.len().saturating_add(target.len()).saturating_add("  HTTP/1.1".len()) > MAX_LINE_BYTES {
        return Err("HTTP request line exceeds its allowed size.".into());
    }
    let accept=if matches!(outgoing,Request::Script {request,..} if request.headers.iter().any(|(name,_)|name.eq_ignore_ascii_case("accept"))) {""}else{"Accept: */*\r\n"};
    Ok(format!(
        "{method} {target} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: {USER_AGENT}\r\n{accept}Accept-Encoding: gzip, deflate\r\n{cache_headers}{form_headers}\r\n"
    ))
}

/// Memory-only permission owner for one tab. A document trace pins the source
/// origin and connected address space; the native window alone answers prompts.
pub(crate) struct LocalNetworkAccess {
    state: Mutex<LocalAccessState>,
    ready: Condvar,
    wake: Mutex<crate::loader::Wake>,
}

#[derive(Debug)]
struct LocalAccessState {
    decisions: Vec<(Origin, AddressSpace, bool)>,
    prompts: std::collections::VecDeque<LocalAccessPrompt>,
    next: u64,
    generation: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct LocalAccessPrompt {
    pub(crate) token: u64,
    pub(crate) origin: Origin,
    pub(crate) target: AddressSpace,
    shown: bool,
    waiters: usize,
}

impl std::fmt::Debug for LocalNetworkAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalNetworkAccess")
    }
}

impl Default for LocalNetworkAccess {
    fn default() -> Self {
        Self {
            state: Mutex::new(LocalAccessState { decisions: Vec::new(), prompts: std::collections::VecDeque::new(), next: 0, generation: 0 }),
            ready: Condvar::new(),
            wake: Mutex::new(Arc::new(|| {})),
        }
    }
}

impl LocalNetworkAccess {
    pub(crate) fn generation(&self) -> Result<u64, String> {
        self.state.lock().map(|state| state.generation)
            .map_err(|_| "Local-network permission is unavailable.".into())
    }

    pub(crate) fn retire_document(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.generation = state.generation.saturating_add(1);
            state.prompts.clear();
            self.ready.notify_all();
        }
    }

    #[cfg(test)]
    pub(crate) fn activate_document(&self) -> u64 {
        let Ok(mut state) = self.state.lock() else { return u64::MAX; };
        state.generation = state.generation.saturating_add(1);
        state.prompts.clear();
        self.ready.notify_all();
        state.generation
    }

    pub(crate) fn set_wake(&self, wake: crate::loader::Wake) {
        if let Ok(mut slot) = self.wake.lock() { *slot = wake; }
    }

    pub(crate) fn take_prompt(&self) -> Option<LocalAccessPrompt> {
        let mut state = self.state.lock().ok()?;
        let prompt = state.prompts.iter_mut().find(|prompt| !prompt.shown)?;
        prompt.shown = true;
        Some(prompt.clone())
    }

    pub(crate) fn prompt_pending(&self) -> bool {
        self.state.lock().is_ok_and(|state| state.prompts.iter().any(|prompt| !prompt.shown))
    }

    pub(crate) fn confirm(&self, token: u64, allow: bool) {
        let Ok(mut state) = self.state.lock() else { return; };
        if let Some(index) = state.prompts.iter().position(|prompt| prompt.token == token && prompt.shown) {
            let prompt = state.prompts.remove(index).unwrap();
            state.decisions.retain(|(origin, target, _)| *origin != prompt.origin || *target != prompt.target);
            state.decisions.push((prompt.origin, prompt.target, allow));
            self.ready.notify_all();
        }
    }

    pub(crate) fn revoke_all(&self) -> bool {
        let Ok(mut state) = self.state.lock() else { return false; };
        state.decisions.clear();
        state.prompts.clear();
        self.ready.notify_all();
        true
    }

    #[cfg(test)]
    pub(crate) fn poison_permission_state_for_test(&self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = self.state.lock().unwrap();
            panic!("poison local-network permission state for refusal fixture");
        }));
        assert!(self.state.is_poisoned());
    }

    fn check(&self, generation: u64, origin: &Origin, source: AddressSpace, target: AddressSpace,
        cancel: &AtomicBool, deadline: Deadline<'_>) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "Local-network permission is unavailable.")?;
        if state.generation != generation || generation == u64::MAX {
            return Err("The source document's local-network authority was retired.".into());
        }
        // The connected destination needs consent only when it is less public
        // than the committed document's connected address space.
        if target >= source { return Ok(()); }
        // A decision is kept for an origin. An opaque one never comes back,
        // and its text would not tell the user whom they answer.
        if origin.is_opaque() {
            return Err("A page without an origin of its own cannot access a more private network address.".into());
        }
        if !origin.is_secure() {
            return Err("An insecure page cannot access a more private network address.".into());
        }
        if let Some((_, _, allowed)) = state.decisions.iter().find(|(saved, space, _)|
            *saved == *origin && *space == target) {
            return if *allowed { Ok(()) } else { Err("Local-network permission was denied.".into()) };
        }
        let token = if let Some(existing) = state.prompts.iter_mut().find(|prompt|
            prompt.origin == *origin && prompt.target == target) {
            existing.waiters = existing.waiters.saturating_add(1);
            existing.token
        } else {
            if state.prompts.len() >= 8 || state.decisions.len() >= 32 {
                return Err("Local-network permission capacity was reached.".into());
            }
            state.next = state.next.checked_add(1).ok_or("Local-network permission identity exhausted.")?;
            let token = state.next;
            state.prompts.push_back(LocalAccessPrompt { token, origin: origin.clone(), target, shown: false, waiters: 1 });
            drop(state);
            if let Ok(wake) = self.wake.lock() { wake(); }
            state = self.state.lock().map_err(|_| "Local-network permission is unavailable.")?;
            token
        };
        loop {
            if state.generation != generation {
                return Err("The source document's local-network authority was retired.".into());
            }
            if let Err(error) = check(cancel, deadline) {
                if let Some(index) = state.prompts.iter().position(|prompt| prompt.token == token) {
                    if state.prompts[index].waiters > 1 {
                        state.prompts[index].waiters -= 1;
                    } else {
                        state.prompts.remove(index);
                        self.ready.notify_all();
                    }
                }
                return Err(error);
            }
            if let Some((_, _, allowed)) = state.decisions.iter().find(|(saved, space, _)|
                *saved == *origin && *space == target) {
                return if *allowed { Ok(()) } else { Err("Local-network permission was denied.".into()) };
            }
            if !state.prompts.iter().any(|prompt| prompt.token == token) {
                return Err("Local-network permission was revoked.".into());
            }
            let remaining = deadline.hard.saturating_duration_since(Instant::now());
            let (next, _) = self.ready.wait_timeout(state, POLL_TIMEOUT.min(remaining))
                .map_err(|_| "Local-network permission is unavailable.")?;
            state = next;
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct DocumentAccess {
    pub(crate) owner: Arc<LocalNetworkAccess>,
    pub(crate) origin: Origin,
    pub(crate) source: AddressSpace,
    pub(crate) generation: u64,
}

impl DocumentAccess {
    fn check(&self, peer: IpAddr, cancel: &AtomicBool, deadline: Deadline<'_>) -> Result<(), String> {
        self.owner.check(self.generation, &self.origin, self.source, lna_address_space(peer), cancel, deadline)
    }
}

/// Connections belong to one document load and one immutable trust store.
/// Cancellation applies to that entire load; request deadlines are renewed on
/// checkout. No connection or response survives navigation/reload.
pub struct Pool<'a> {
    cancel: &'a AtomicBool,
    trust: &'a trust::Store,
    state: Mutex<PoolState<'a>>,
    available: Condvar,
    resource_filter: Option<&'a ResourceFilter<'a>>,
    network: network_trace::Trace,
    hsts: Option<Arc<hsts::Store>>,
    cookies: Option<Arc<crate::cookies::Session>>,
    cookie_origin: Option<Origin>,
    cookie_context: Option<bool>,
    navigation_initiator: NavigationInitiator,
    document_origin: Option<Origin>,
    public_document: bool,
    document_peer_ip: Mutex<Option<IpAddr>>,
    document_filter: Option<&'a ResourceFilter<'a>>,
    hop_timeout: Duration,
    overall_timeout: Duration,
    script_timeout: Option<&'a ScriptTimeout>,
    script_preflight_cache: Option<&'a script_request::PreflightCache>,
}

type ResourceFilter<'a> = dyn Fn(&HttpUrl) -> Result<(), String> + Sync + 'a;

struct PoolState<'a> {
    idle: Vec<Connection<'a>>,
    // Includes idle, leased, and currently connecting streams.
    total: usize,
}

struct Connection<'a> {
    origin: HttpUrl,
    public_address_checked: bool,
    stream: NetworkStream<'a>,
    deadline: Arc<Mutex<Deadline<'a>>>,
    io: Arc<ExchangeIo>,
}

struct Lease<'p, 'a> {
    pool: &'p Pool<'a>,
    connection: Option<Connection<'a>>,
    reused: bool,
    counted: bool,
}

impl<'a> Pool<'a> {
    pub fn new(cancel: &'a AtomicBool, trust: &'a trust::Store) -> Self {
        Self {
            cancel,
            trust,
            state: Mutex::new(PoolState {
                idle: Vec::new(),
                total: 0,
            }),
            available: Condvar::new(),
            resource_filter: None,
            network: network_trace::Trace::default(),
            hsts: Some(trust.hsts_store()),
            cookies: None,
            cookie_origin: None,
            cookie_context: None,
            navigation_initiator: NavigationInitiator::Direct,
            document_origin: None,
            public_document: false,
            document_peer_ip: Mutex::new(None),
            document_filter: None,
            hop_timeout: REQUEST_TIMEOUT,
            overall_timeout: OVERALL_TIMEOUT,
            script_timeout: None,
            script_preflight_cache: None,
        }
    }

    pub(crate) fn new_overall_deadline(&self) -> Result<Instant, String> {
        Instant::now()
            .checked_add(self.overall_timeout)
            .ok_or_else(|| "HTTP overall deadline is out of range.".into())
    }

    pub(crate) fn with_script_preflight_cache(mut self, cache: &'a script_request::PreflightCache) -> Self {
        self.script_preflight_cache = Some(cache);
        self
    }

    /// A script timeout can shorten, never relax, the transport's deadlines.
    pub(crate) fn with_script_timeout(mut self, timeout: &'a ScriptTimeout) -> Self {
        self.script_timeout = Some(timeout);
        self
    }

    pub fn with_resource_filter(mut self, filter: &'a ResourceFilter<'a>) -> Self {
        self.resource_filter = Some(filter);
        self
    }

    pub fn with_cookie_session(
        mut self,
        cookies: Arc<crate::cookies::Session>,
        origin: Option<Origin>,
    ) -> Self {
        self.cookies = Some(cookies);
        self.cookie_origin = origin;
        self
    }

    pub(crate) fn with_hsts_store(mut self, store: Arc<hsts::Store>) -> Self {
        self.hsts = Some(store);
        self
    }

    /// Preserve a committed document's context for a user-initiated reload.
    /// A true override never grants same-site status without a matching
    /// initiator or after a schemeful-site-changing redirect.
    pub fn with_cookie_context(mut self, same_site: Option<bool>) -> Self {
        self.cookie_context = same_site;
        self
    }

    pub(crate) fn with_navigation_initiator(mut self, initiator: NavigationInitiator) -> Self {
        self.navigation_initiator = initiator;
        self
    }

    /// Pin all document hops to the selected origin. A cross-origin
    /// Location GET additionally requires a public socket destination.
    /// The previous top-level URL for cookie policy stays unchanged.
    pub fn with_document_origin(mut self, origin: Option<Origin>, public_only: bool) -> Self {
        self.document_origin = origin;
        self.public_document = public_only;
        self
    }

    /// A form-action snapshot guards only navigation exchanges, not the
    /// destination document's later subresources. It runs before every hop.
    pub fn with_document_filter(mut self, filter: &'a ResourceFilter<'a>) -> Self {
        self.document_filter = Some(filter);
        self
    }

    pub fn with_network_trace(mut self, trace: network_trace::Trace) -> Self {
        self.network = trace;
        self
    }

    pub fn network_trace(&self) -> &network_trace::Trace {
        &self.network
    }

    /// The final document response's actual socket, after redirects. A URL
    /// hostname alone cannot establish its Local Network Access address space.
    pub(crate) fn document_address_space(&self) -> Result<AddressSpace, String> {
        self.document_peer_ip.lock()
            .map_err(|_| "Document peer-address state is unavailable.".to_owned())?
            .map(lna_address_space)
            .ok_or_else(|| "No verified document socket address is available.".to_owned())
    }

    pub fn check_resource(&self, url: &HttpUrl) -> Result<(), String> {
        match self.resource_filter {
            Some(filter) => filter(url),
            None => Ok(()),
        }
    }

    #[allow(dead_code)] // Retained pooled GET convenience API for transport callers.
    pub fn fetch(
        &self,
        url: &HttpUrl,
        limit: usize,
        same_origin: Option<&Origin>,
        mode: FetchMode,
    ) -> Result<Response, String> {
        self.fetch_kind(url, limit, same_origin, mode, "resource")
    }

    #[allow(dead_code)] // Retained pooled form API; navigation uses fetch_document.
    pub fn fetch_request(
        &self,
        url: &HttpUrl,
        initial: &Request,
        limit: usize,
        same_origin: Option<&Origin>,
        mode: FetchMode,
    ) -> Result<Response, String> {
        fetch_in_pool(
            self,
            url,
            initial,
            BodyLimits::uniform(limit),
            same_origin,
            mode,
            true,
            "document",
            false,
            None,
            None,
            None,
        )
    }

    pub fn fetch_kind(
        &self,
        url: &HttpUrl,
        limit: usize,
        same_origin: Option<&Origin>,
        mode: FetchMode,
        kind: &'static str,
    ) -> Result<Response, String> {
        fetch_in_pool(
            self,
            url,
            &Request::Get,
            BodyLimits::uniform(limit),
            same_origin,
            mode,
            true,
            kind,
            false,
            None,
            None,
            None,
        )
    }

    /// Same-origin resource fetching with an additional per-element policy.
    /// Both filters run before every destination, including redirect hops.
    #[allow(clippy::too_many_arguments)]
    pub fn fetch_kind_checked(
        &self,
        url: &HttpUrl,
        limit: usize,
        origin: &Origin,
        mode: FetchMode,
        kind: &'static str,
        guard: &ResourceFilter<'_>,
    ) -> Result<Response, String> {
        self.fetch_kind_checked_upgraded(url, limit, origin, mode, kind, guard, false)
    }

    /// Apply an enforced CSP upgrade to redirect hops before resource guards
    /// and connection setup. The caller upgrades the initial URL first.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fetch_kind_checked_upgraded(
        &self,
        url: &HttpUrl,
        limit: usize,
        origin: &Origin,
        mode: FetchMode,
        kind: &'static str,
        guard: &ResourceFilter<'_>,
        upgrade_insecure: bool,
    ) -> Result<Response, String> {
        fetch_in_pool_upgraded(
            self,
            url,
            &Request::Get,
            BodyLimits::uniform(limit),
            Some(origin),
            mode,
            true,
            kind,
            false,
            None,
            Some(guard),
            None,
            upgrade_insecure,
        )
    }

    /// Stylesheet GET with original include/same-origin credentials and per-hop policy.
    /// The per-element guard and Pool filter run before DNS on every hop.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fetch_stylesheet(
        &self, url: &HttpUrl, limit: usize, origin: &Origin,
        mode: FetchMode, request_mode: StylesheetMode, guard: &ResourceFilter<'_>,
    ) -> Result<StylesheetResponse, StylesheetFailure> {
        self.fetch_stylesheet_upgraded(url, limit, origin, mode, request_mode, guard, false, false, false)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fetch_stylesheet_upgraded(
        &self, url: &HttpUrl, limit: usize, origin: &Origin,
        mode: FetchMode, request_mode: StylesheetMode, guard: &ResourceFilter<'_>,
        upgrade_insecure: bool, require_corp: bool, credentialless: bool,
    ) -> Result<StylesheetResponse, StylesheetFailure> {
        let mut stylesheet = stylesheet::State::new(origin, request_mode, limit)
            .map_err(|message| StylesheetFailure { message, received_bytes: 0 })?;
        if require_corp { stylesheet.require_corp(); }
        if credentialless && request_mode == StylesheetMode::NoCors { stylesheet.set_credentialless(); }
        let response = fetch_in_pool_upgraded(self, url, &Request::Get, BodyLimits::uniform(limit), None, mode,
            true, "CSS", false, None, Some(guard),
            Some(ResourceFetch::Stylesheet(&mut stylesheet, request_mode)), upgrade_insecure)
            .map_err(|message| stylesheet.failure(message))?;
        if self.cancel.load(Ordering::Acquire) {
            return Err(stylesheet.failure(failure_with_activity("HTTP request cancelled.".into(), &response.events)));
        }
        stylesheet.finish(response)
    }

    /// Explicit CORS-mode media GET only. Same-origin/basic requests retain
    /// ordinary credential semantics; foreign/redirected responses require the
    /// actual CORS response checks and immutable per-element guard at every hop.
    pub(crate) fn fetch_cors_media(
        &self, url: &HttpUrl, limit: usize, origin: &Origin,
        credentials: MediaCredentials, mode: FetchMode, guard: &ResourceFilter<'_>,
    ) -> Result<Response, String> {
        self.fetch_cors_media_upgraded(url, limit, origin, credentials, mode, guard, false)
    }

    /// Apply an enforced CSP upgrade before every redirected CORS media hop.
    /// The caller supplies the already-upgraded initial request URL.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fetch_cors_media_upgraded(
        &self, url: &HttpUrl, limit: usize, origin: &Origin,
        credentials: MediaCredentials, mode: FetchMode, guard: &ResourceFilter<'_>,
        upgrade_insecure: bool,
    ) -> Result<Response, String> {
        fetch_in_pool_upgraded(self, url, &Request::Get, BodyLimits::uniform(limit), None, mode, true, "media", false,
            None, Some(guard), Some(ResourceFetch::Cors(media_cors::Config { origin, credentials, omit:false })), upgrade_insecure)
    }

    /// A font of a page: a CORS request with credentials for the same origin
    /// only. The guard runs before every address, also after redirects.
    /// https://www.w3.org/TR/css-fonts-4/#font-fetching-requirements
    pub(crate) fn fetch_font(
        &self, url: &HttpUrl, limit: usize, origin: &Origin, mode: FetchMode,
        kind: &'static str, guard: &ResourceFilter<'_>, upgrade_insecure: bool,
    ) -> Result<Response, String> {
        fetch_in_pool_upgraded(self, url, &Request::Get, BodyLimits::uniform(limit), None, mode, true, kind, false,
            None, Some(guard), Some(ResourceFetch::Font(origin)), upgrade_insecure)
    }

    /// Classic script inclusion only: same-origin HTTP(S), or HTTPS from an
    /// HTTPS document. This does not grant fetch/XHR or other resource access.
    /// No-CORS credential use ends permanently after origin exit. Explicit
    /// modes use the CORS credential and response checks on each hop.
    /// TLS, request blocking and the supplied CSP check remain mandatory.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fetch_classic_script(
        &self,
        url: &HttpUrl,
        wire_limit: usize,
        decoded_limit: usize,
        origin: &Origin,
        mode: FetchMode,
        cors_mode: CorsSettingsMode,
        guard: &ResourceFilter<'_>,
    ) -> Result<ClassicScriptResponse, ClassicScriptFailure> {
        self.fetch_classic_script_upgraded(url, wire_limit, decoded_limit, origin, mode,
            cors_mode, guard, false, false, false)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fetch_classic_script_upgraded(
        &self,
        url: &HttpUrl,
        wire_limit: usize,
        decoded_limit: usize,
        origin: &Origin,
        mode: FetchMode,
        cors_mode: CorsSettingsMode,
        guard: &ResourceFilter<'_>,
        upgrade_insecure: bool, require_corp: bool, credentialless: bool,
    ) -> Result<ClassicScriptResponse, ClassicScriptFailure> {
        let classic = ClassicScriptFetch::new(origin, require_corp,
            credentialless && cors_mode == CorsSettingsMode::NoCors);
        let response = fetch_in_pool_upgraded(
            self,
            url,
            &Request::Get,
            BodyLimits {
                wire: wire_limit,
                decoded: decoded_limit,
            },
            None,
            mode,
            true,
            "SCRIPT",
            false,
            Some(&classic),
            Some(guard),
            cors_mode.cors_config(origin).map(ResourceFetch::Cors),
            upgrade_insecure,
        ).map_err(|message| ClassicScriptFailure {
            message,
            received_bytes: classic.received_bytes.get(),
        })?;
        Ok(ClassicScriptResponse {
            response,
            muted_errors: cors_mode == CorsSettingsMode::NoCors && classic.muted_errors.get(),
            received_bytes: classic.received_bytes.get(),
        })
    }

    /// Apply the document's small body limit after headers, while allowing an
    /// explicit attachment to use the download limit without replaying a POST.
    pub fn fetch_document(
        &self,
        url: &HttpUrl,
        request: &Request,
        mode: FetchMode,
    ) -> Result<Response, String> {
        self.fetch_document_limited(url, request, mode, crate::downloads::MAX_DOWNLOAD_BYTES)
    }

    /// Form policy rewrites redirect hops before form-action and transport
    /// checks. The native form target has already been upgraded at admission.
    pub(crate) fn fetch_document_upgraded(
        &self, url: &HttpUrl, request: &Request, mode: FetchMode,
        upgrade_insecure: bool,
    ) -> Result<Response, String> {
        fetch_in_pool_upgraded(self, url, request,
            BodyLimits::uniform(crate::downloads::MAX_DOWNLOAD_BYTES),
            None, mode, true, "document", true, None, None, None, upgrade_insecure)
    }

    /// Keep a caller's smaller body bound while retaining document-hop guards.
    pub fn fetch_document_limited(
        &self,
        url: &HttpUrl,
        request: &Request,
        mode: FetchMode,
        limit: usize,
    ) -> Result<Response, String> {
        fetch_in_pool(
            self,
            url,
            request,
            BodyLimits::uniform(limit),
            None,
            mode,
            true,
            "document",
            true,
            None,
            None,
            None,
        )
    }

    fn acquire(
        &self,
        url: &HttpUrl,
        deadline: Deadline<'a>,
        allow_reuse: bool,
        public_only: bool,
        document: bool,
        events: &mut Vec<String>,
        trace: &network_trace::Ticket,
    ) -> Result<Lease<'_, 'a>, String> {
        trace.phase(PhaseKind::Queue);
        loop {
            check(self.cancel, deadline)?;
            let mut state = self
                .state
                .lock()
                .map_err(|_| "HTTP connection pool failed.")?;
            // Public-only navigations still open a fresh connection. A batch
            // of images can share a socket screened by the same address filter.
            if allow_reuse && !(document && public_only) {
                if let Some(index) = state
                    .idle
                    .iter()
                    .position(|entry| (!public_only || entry.public_address_checked)
                        && entry.origin.same_origin(url))
                {
                    let connection = state.idle.swap_remove(index);
                    drop(state);
                    let lease = Lease {
                        pool: self,
                        connection: Some(connection),
                        reused: true,
                        counted: true,
                    };
                    let connection = lease.connection.as_ref().unwrap();
                    // Bytes already waiting cannot belong to a request that has
                    // not been sent. Also reject closed sockets before sending.
                    // TLS control records may conservatively cost a reconnect.
                    if !connection.stream.idle_usable() {
                        events.push("HTTP pool discarded an idle connection with pending data or a closed transport.".into());
                        drop(lease);
                        continue;
                    }
                    *connection
                        .deadline
                        .lock()
                        .map_err(|_| "HTTP deadline state failed.")? = deadline;
                    connection.io.reset();
                    events.push(format!(
                        "HTTP pool reused {} connection.",
                        connection.stream.protocol().unwrap_or("TCP")
                    ));
                    trace.end_phase();
                    return Ok(lease);
                }
            }
            if state.total < MAX_CONNECTIONS || !state.idle.is_empty() {
                // Evict a different origin (or an explicitly bypassed stale
                // entry) rather than exceeding the total connection bound.
                let evicted = if state.total == MAX_CONNECTIONS {
                    state.idle.pop()
                } else {
                    None
                };
                if evicted.is_none() {
                    state.total += 1;
                }
                drop(state);
                if let Some(mut evicted) = evicted {
                    retire_idle(&mut evicted, self.cancel);
                }
                let mut lease = Lease {
                    pool: self,
                    connection: None,
                    reused: false,
                    counted: true,
                };
                let clock = Arc::new(Mutex::new(deadline));
                let io = Arc::new(ExchangeIo::default());
                trace.end_phase();
                let stream = open(
                    url,
                    self.trust,
                    self.cancel,
                    deadline,
                    clock.clone(),
                    io.clone(),
                    events,
                    trace,
                    public_only,
                    self.network.document_access(document)?.as_ref(),
                )?;
                io.reset(); // Handshake bytes are not HTTP response bytes.
                lease.connection = Some(Connection {
                    origin: url.clone(),
                    public_address_checked: public_only,
                    stream,
                    deadline: clock,
                    io,
                });
                return Ok(lease);
            }
            let remaining = deadline.hard.saturating_duration_since(Instant::now());
            let (state, _) = self
                .available
                .wait_timeout(state, POLL_TIMEOUT.min(remaining))
                .map_err(|_| "HTTP connection pool failed.")?;
            drop(state);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn exchange(
        &self,
        url: &HttpUrl,
        outgoing: &Request,
        request: &str,
        limits: BodyLimits,
        deadline: Deadline<'a>,
        retain: bool,
        events: &mut Vec<String>,
        kind: &'static str,
        document: bool,
        classic_script: Option<&ClassicScriptFetch<'_>>,
        mut stylesheet: Option<&mut stylesheet::State<'_>>,
        mut on_response: Option<&mut ResponseObserver<'_>>,
        public_image_origin: Option<(&Origin, image_request::Embedding)>,
        discard_response_body: bool,
        redirect: ScriptRedirect,
        mut body_sent: Option<&mut dyn FnMut()>,
    ) -> Result<(Message, Option<&'static str>), String> {
        // Screen every resolved address, including retries and redirected
        // hops. A public-looking hostname alone cannot authorize a socket.
        let public_only = (document && self.public_document)
            || public_image_origin.is_some_and(|(origin, _)| url.secure && !origin.came_from(url));
        for attempt in 0..2 {
            let trace = self.network.begin(outgoing.trace_method(), &url.display(), kind);
            let mut lease =
                match self.acquire(url, deadline, attempt == 0 && retain, public_only, document, events, &trace) {
                    Ok(lease) => lease,
                    Err(error) => {
                        trace.fail(&error);
                        return Err(error);
                    }
                };
            let reused = lease.reused;
            let connection = lease.connection.as_mut().unwrap();
            let protocol = connection.stream.protocol();
            trace.connection(reused, protocol);
            let result = (|| {
                if let Some(access) = self.network.document_access(document)
                    .map_err(ResponseFailure::before_response)? {
                    access.check(connection.stream.peer_ip().map_err(ResponseFailure::before_response)?,
                        self.cancel, deadline).map_err(ResponseFailure::before_response)?;
                }
                trace.phase(PhaseKind::Send);
                send(
                    &mut connection.stream,
                    request.as_bytes(),
                    self.cancel,
                    deadline,
                )
                .map_err(ResponseFailure::before_response)?;
                if !outgoing.body().is_empty() {
                    send(
                        &mut connection.stream,
                        outgoing.body(),
                        self.cancel,
                        deadline,
                    )
                    .map_err(ResponseFailure::before_response)?;
                }
                if let Some(body_sent) = body_sent.take() {
                    body_sent();
                }
                events.push("HTTP request sent; awaiting response.".into());
                trace.phase(PhaseKind::Wait);
                // Redirect bodies are not downloaded; their connections are
                // never retained, including redirects with an empty body.
                let opaque_mime = if classic_script.is_some_and(|script|
                    script.credentialless && script.muted_errors.get()) {
                    Some(OpaqueMime::Script)
                } else if stylesheet.as_deref().is_some_and(stylesheet::State::needs_opaque_mime) {
                    Some(OpaqueMime::Style)
                } else { None };
                read_response_observed(
                    &mut connection.stream,
                    limits,
                    self.cancel,
                    deadline,
                    if redirect == ScriptRedirect::Follow {
                        RedirectBody::SkipWithLocation
                    } else {
                        RedirectBody::SkipAll
                    },
                    Some(&trace),
                    document,
                    outgoing.method() == "HEAD" || discard_response_body,
                    on_response.as_deref_mut(),
                    public_image_origin.and_then(|(origin, embedding)| match embedding {
                        image_request::Embedding::Display { require_corp } => Some((origin, url, require_corp)),
                        image_request::Embedding::Cors => None,
                    }),
                    opaque_mime,
                )
            })();
            match result {
                Ok(message) => {
                    let redirect = message.redirect_body_skipped;
                    let peer_ip = connection.stream.peer_ip()?;
                    trace.complete(
                        message.status,
                        (!redirect).then_some(message.encoded_bytes),
                        (!redirect).then_some(message.body.len()),
                        if redirect {
                            "Redirect response; body intentionally skipped."
                        } else {
                            ""
                        },
                    );
                    // The complete decoded body must remain charged even if
                    // cancellation/deadline or retention rejects the handoff.
                    if let Some(script) = classic_script { script.received(message.body.len())?; }
                    complete_response(stylesheet.as_deref_mut(), message.body.len(), || {
                        let connection = lease.connection.as_mut().unwrap();
                        if retain && !discard_response_body && message.reusable && connection.stream.reusable() {
                            check(self.cancel, deadline)?;
                            lease.retain()?;
                        } else {
                            // Completed framed data remains valid if the peer has
                            // already closed before our closing alert is delivered.
                            if let Err(error) = connection.stream.close() {
                                events.push(format!("TLS closing alert could not be sent: {error}"));
                            }
                        }
                        Ok(())
                    })?;
                    if document {
                        *self.document_peer_ip.lock()
                            .map_err(|_| "Document peer-address state is unavailable.")? = Some(peer_ip);
                    }
                    return Ok((message, protocol));
                }
                Err(error) => {
                    let stale = error.http_bytes == 0
                        && (connection.io.closed_without_bytes()
                            || connection.stream.peer_closed());
                    if attempt == 0 && reused && outgoing.method()=="GET" && outgoing.body().is_empty() && stale {
                        trace.fail(&format!(
                            "{}\nStale connection: retrying GET once on a fresh connection.",
                            error.text
                        ));
                        check(self.cancel, deadline)?;
                        events.push("HTTP pool stale GET: no HTTP response bytes; retrying once on a fresh connection.".into());
                        // Drop the failed lease before acquiring its replacement.
                        drop(lease);
                        continue;
                    }
                    trace.fail(&error.text);
                    return Err(error.text);
                }
            }
        }
        Err("HTTP connection retry limit reached.".into())
    }
}

// A completed pooled connection has no active HTTP exchange. Give its TLS
// sending direction one short, independent close budget before retirement.
fn retire_idle(connection: &mut Connection<'_>, cancel: &AtomicBool) {
    if cancel.load(Ordering::Acquire) { return; }
    if let Ok(mut deadline) = connection.deadline.lock() {
        // The request deadline (or script budget) may have expired after the
        // complete response. Keep the socket's existing write timeout.
        *deadline = Deadline {
            hard: Instant::now() + Duration::from_secs(1),
            script: None,
        };
        drop(deadline);
        if connection.stream.close().is_ok()
            && connection.stream.protocol().is_some()
            && !connection.stream.peer_closed()
        {
            // The peer may already have sent close_notify after the framed
            // response. Consume it before retiring the socket so Windows does
            // not reset a connection with unread authenticated alert bytes.
            // Give an unresponsive peer only one socket poll after our alert.
            // Failure here cannot invalidate a complete HTTP response or
            // retain the connection.
            if let Ok(mut deadline) = connection.deadline.lock() {
                deadline.hard = Instant::now() + POLL_TIMEOUT;
            }
            let mut unused = [0];
            let _ = connection.stream.read(&mut unused);
        }
    }
}

// A document load owns the pool and its completed, reusable connections.
// Dropping a TLS stream alone intentionally performs no network I/O.
impl Drop for Pool<'_> {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner);
        let idle = std::mem::take(&mut state.idle);
        // Never hold the pool lock during network I/O. A replaced load may
        // discard its sockets immediately without trying to send an alert.
        for mut connection in idle {
            retire_idle(&mut connection, self.cancel);
            if self.cancel.load(Ordering::Acquire) { break; }
        }
    }
}

/// Preserve known stylesheet body accounting before the existing post-read
/// handoff. Other resources run that same handoff without a stylesheet observer.
fn complete_response(
    stylesheet: Option<&mut stylesheet::State<'_>>,
    bytes: usize,
    handoff: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if let Some(stylesheet) = stylesheet { stylesheet.received(bytes)?; }
    handoff()
}

impl Lease<'_, '_> {
    fn retain(mut self) -> Result<(), String> {
        let mut state = self
            .pool
            .state
            .lock()
            .map_err(|_| "HTTP connection pool failed.")?;
        // Cancellation may race the successful response; do not publish it for
        // a subsequent request once the document load has been replaced.
        if !self.pool.cancel.load(Ordering::Acquire) {
            state.idle.push(self.connection.take().unwrap());
            self.counted = false;
        }
        drop(state);
        self.pool.available.notify_one();
        Ok(())
    }
}

impl Drop for Lease<'_, '_> {
    fn drop(&mut self) {
        if self.counted {
            // Drop performs no network I/O. Failed/cancelled leases are never
            // recovered by another request, even if the pool mutex was poisoned.
            self.connection.take();
            if let Ok(mut state) = self.pool.state.lock() {
                state.total -= 1;
            }
            self.pool.available.notify_one();
        }
    }
}

#[derive(Default)]
struct ExchangeIo {
    received: AtomicUsize,
    closed: AtomicBool,
}

impl ExchangeIo {
    fn reset(&self) {
        self.received.store(0, Ordering::Relaxed);
        self.closed.store(false, Ordering::Relaxed);
    }
    fn closed_without_bytes(&self) -> bool {
        self.closed.load(Ordering::Relaxed) && self.received.load(Ordering::Relaxed) == 0
    }
    fn error(&self, error: &io::Error) {
        if matches!(
            error.kind(),
            io::ErrorKind::BrokenPipe
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::NotConnected
                | io::ErrorKind::UnexpectedEof
        ) {
            self.closed.store(true, Ordering::Relaxed);
        }
    }
}

struct Socket {
    stream: TcpStream,
    io: Arc<ExchangeIo>,
}

impl Read for Socket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let result = self.stream.read(bytes);
        match &result {
            Ok(0) if !bytes.is_empty() => self.io.closed.store(true, Ordering::Relaxed),
            Ok(count) => {
                self.io.received.fetch_add(*count, Ordering::Relaxed);
            }
            Err(error) => self.io.error(error),
        }
        result
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let result = self.stream.write(bytes);
        if let Err(error) = &result {
            self.io.error(error);
        }
        result
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

type DeadlineCheck<'a> = Box<dyn Fn() -> Result<(), String> + Send + 'a>;

enum NetworkStream<'a> {
    Plain(Socket),
    Encrypted(tls::TlsStream<Socket, DeadlineCheck<'a>>),
}

impl Read for NetworkStream<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(bytes),
            Self::Encrypted(stream) => stream.read(bytes),
        }
    }
}

impl Write for NetworkStream<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(bytes),
            Self::Encrypted(stream) => stream.write(bytes),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Encrypted(stream) => stream.flush(),
        }
    }
}

impl NetworkStream<'_> {
    fn peer_ip(&self) -> Result<IpAddr, String> {
        let socket = match self {
            Self::Plain(socket) => socket,
            Self::Encrypted(stream) => stream.get_ref(),
        };
        socket.stream.peer_addr()
            .map(|address| address.ip())
            .map_err(|error| format!("Cannot inspect connected HTTP peer: {error}"))
    }

    fn reusable(&self) -> bool {
        match self {
            Self::Plain(_) => true,
            Self::Encrypted(stream) => stream.reusable(),
        }
    }

    fn peer_closed(&self) -> bool {
        match self {
            Self::Plain(_) => false,
            Self::Encrypted(stream) => stream.peer_closed(),
        }
    }

    fn idle_usable(&self) -> bool {
        if !self.reusable() {
            return false;
        }
        let socket = match self {
            Self::Plain(socket) => socket,
            Self::Encrypted(stream) => stream.get_ref(),
        };
        if socket.stream.set_nonblocking(true).is_err() {
            return false;
        }
        let mut byte = [0];
        let ready = socket.stream.peek(&mut byte);
        let restored = socket.stream.set_nonblocking(false).is_ok();
        restored && ready.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
    }

    fn protocol(&self) -> Option<&'static str> {
        match self {
            Self::Plain(_) => None,
            Self::Encrypted(stream) => Some(stream.protocol()),
        }
    }

    fn close(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(_) => Ok(()),
            Self::Encrypted(stream) => stream.close(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn open<'a>(
    url: &HttpUrl,
    trust: &trust::Store,
    cancel: &'a AtomicBool,
    deadline: Deadline<'a>,
    clock: Arc<Mutex<Deadline<'a>>>,
    io: Arc<ExchangeIo>,
    events: &mut Vec<String>,
    trace: &network_trace::Ticket,
    public_only: bool,
    access: Option<&DocumentAccess>,
) -> Result<NetworkStream<'a>, String> {
    if !url.secure {
        return Ok(NetworkStream::Plain(Socket {
            stream: connect(url, cancel, deadline, events, trace, public_only, access)?,
            io,
        }));
    }
    // Trust and fresh OS entropy must be available before connecting. The
    // HTTP request is sent only after TLS authenticates the peer completely.
    let roots = trust.roots()?;
    let mut entropy = [0u8; 64];
    random::fill(&mut entropy)?;
    let stream = Socket {
        stream: connect(url, cancel, deadline, events, trace, public_only, access)?,
        io,
    };
    let deadline_check: DeadlineCheck<'a> = Box::new(move || {
        let deadline = *clock.lock().map_err(|_| "HTTP deadline state failed.")?;
        check(cancel, deadline)
    });
    let started = Instant::now();
    trace.phase(PhaseKind::Tls);
    let secure = tls::TlsStream::connect(
        stream,
        &url.host,
        roots,
        SystemTime::now(),
        entropy,
        deadline_check,
    );
    events.push(format!(
        "Connection timing: TLS handshake={} ms; outcome={}",
        started.elapsed().as_millis(),
        if secure.is_ok() { "verified" } else { "failed" }
    ));
    trace.end_phase();
    let secure = secure?;
    events.push(format!("HTTPS trust: {}", trust.description()));
    events.push(secure.certificate_summary().to_owned());
    Ok(NetworkStream::Encrypted(secure))
}

pub(crate) struct ScriptTimeout {
    started: std::sync::OnceLock<Instant>,
    millis: std::sync::atomic::AtomicU64,
}

impl ScriptTimeout {
    const EXPIRED: u64 = u64::MAX;

    pub(crate) fn new(millis: u32) -> Self {
        Self {
            started: std::sync::OnceLock::new(),
            millis: std::sync::atomic::AtomicU64::new(u64::from(millis)),
        }
    }

    /// The timeout as a number, to set up the same one with `with_setting`.
    pub(crate) fn setting(&self) -> u64 {
        self.millis.load(Ordering::Acquire)
    }

    pub(crate) fn with_setting(setting: u64) -> Self {
        Self { started: std::sync::OnceLock::new(), millis: std::sync::atomic::AtomicU64::new(setting) }
    }

    pub(crate) fn start(&self) {
        self.started.get_or_init(Instant::now);
    }

    fn reached(&self, millis: u64, now: Instant) -> bool {
        millis == Self::EXPIRED
            || (millis != 0 && self.started.get().is_some_and(|started| {
                now.saturating_duration_since(*started) >= Duration::from_millis(millis)
            }))
    }

    pub(crate) fn set(&self, millis: u32) {
        self.set_at(millis, Instant::now());
    }

    fn set_at(&self, millis: u32, now: Instant) {
        let millis = u64::from(millis);
        let _ = self.millis.try_update(Ordering::AcqRel, Ordering::Acquire, |prior| {
            if prior == Self::EXPIRED {
                return None;
            }
            // An already elapsed deadline cannot be revived by a late setter.
            Some(if self.reached(prior, now) || self.reached(millis, now) {
                Self::EXPIRED
            } else {
                millis
            })
        });
    }

    fn deadline(&self) -> Option<Instant> {
        let started = *self.started.get()?;
        match self.millis.load(Ordering::Acquire) {
            0 => None,
            Self::EXPIRED => Some(started),
            millis => started.checked_add(Duration::from_millis(millis)),
        }
    }

    pub(crate) fn expired(&self) -> bool {
        self.expired_at(Instant::now())
    }

    fn expired_at(&self, now: Instant) -> bool {
        self.millis.try_update(Ordering::AcqRel, Ordering::Acquire, |millis| {
            self.reached(millis, now).then_some(Self::EXPIRED)
        }).is_ok()
    }
}

#[derive(Clone, Copy)]
struct Deadline<'a> {
    hard: Instant,
    script: Option<&'a ScriptTimeout>,
}

impl From<Instant> for Deadline<'_> {
    fn from(hard: Instant) -> Self {
        Self { hard, script: None }
    }
}

fn check<'a>(cancel: &AtomicBool, deadline: impl Into<Deadline<'a>>) -> Result<(), String> {
    check_at(cancel, deadline.into(), Instant::now())
}

fn check_at(cancel: &AtomicBool, deadline: Deadline<'_>, now: Instant) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("HTTP request cancelled.".into())
    } else if now >= deadline.hard || deadline.script.is_some_and(|script| script.expired_at(now)) {
        Err("HTTP request timed out.".into())
    } else {
        Ok(())
    }
}

fn retryable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

fn send<'a, W: Write>(
    stream: &mut W,
    mut bytes: &[u8],
    cancel: &AtomicBool,
    deadline: impl Into<Deadline<'a>>,
) -> Result<(), String> {
    let deadline = deadline.into();
    while !bytes.is_empty() {
        check(cancel, deadline)?;
        match stream.write(bytes) {
            Ok(0) => return Err("HTTP connection closed while sending the request.".into()),
            Ok(count) => bytes = &bytes[count..],
            Err(error) if retryable(&error) => {}
            Err(error) => return Err(format!("HTTP request write failed: {error}")),
        }
    }
    check(cancel, deadline)
}

#[derive(Clone, Copy)]
enum Budget {
    Headers,
    Chunks,
}

struct Input<'a, R> {
    source: R,
    buffer: [u8; 8192],
    position: usize,
    filled: usize,
    wire_bytes: usize,
    wire_limit: usize,
    header_bytes: usize,
    chunk_bytes: usize,
    stage: &'static str,
    response_status: Option<u16>,
    framing: Option<Framing>,
    body_bytes: usize,
    codings: Vec<ContentCoding>,
    cancel: &'a AtomicBool,
    deadline: Deadline<'a>,
}

impl<'a, R: Read> Input<'a, R> {
    fn new(source: R, limit: usize, cancel: &'a AtomicBool, deadline: Deadline<'a>) -> Self {
        Self {
            source,
            buffer: [0; 8192],
            position: 0,
            filled: 0,
            wire_bytes: 0,
            wire_limit: limit + MAX_HEADER_BYTES + MAX_CHUNK_METADATA + 1,
            header_bytes: 0,
            chunk_bytes: 0,
            stage: "status line",
            response_status: None,
            framing: None,
            body_bytes: 0,
            codings: Vec::new(),
            cancel,
            deadline,
        }
    }

    fn explain_failure(&self, error: String) -> String {
        let status = self
            .response_status
            .map_or_else(|| "not received".into(), |status| status.to_string());
        let framing = self
            .framing
            .map_or_else(|| "not determined".into(), Framing::description);
        let coding = if self.codings.is_empty() {
            "none".into()
        } else {
            self.codings
                .iter()
                .map(|coding| coding.name())
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!("{error}\nHTTP response progress: stage={}; status={status}; framing={framing}; encoded body received={} bytes; HTTP bytes received={}; content coding={coding}.", self.stage, self.body_bytes, self.wire_bytes)
    }

    fn available(&mut self) -> Result<bool, String> {
        check(self.cancel, self.deadline)?;
        if self.position < self.filled {
            return Ok(true);
        }
        if self.wire_bytes == self.wire_limit {
            return Err("HTTP encoded response exceeds its size limit.".into());
        }
        let capacity = self.buffer.len().min(self.wire_limit - self.wire_bytes);
        loop {
            check(self.cancel, self.deadline)?;
            match self.source.read(&mut self.buffer[..capacity]) {
                Ok(count) => {
                    check(self.cancel, self.deadline)?;
                    self.position = 0;
                    self.filled = count;
                    self.wire_bytes += count;
                    return Ok(count != 0);
                }
                Err(error) if retryable(&error) => {}
                Err(error) => return Err(format!("HTTP response read failed: {error}")),
            }
        }
    }

    fn byte(&mut self) -> Result<u8, String> {
        if !self.available()? {
            return Err("HTTP response ended before the message was complete.".into());
        }
        let value = self.buffer[self.position];
        self.position += 1;
        Ok(value)
    }

    fn account(&mut self, budget: Budget, count: usize) -> Result<(), String> {
        let (used, maximum, message) = match budget {
            Budget::Headers => (
                &mut self.header_bytes,
                MAX_HEADER_BYTES,
                "HTTP headers exceed 32 KiB.",
            ),
            Budget::Chunks => (
                &mut self.chunk_bytes,
                MAX_CHUNK_METADATA,
                "HTTP chunk metadata exceeds its size limit.",
            ),
        };
        if count > maximum - *used {
            return Err(message.into());
        }
        *used += count;
        Ok(())
    }

    fn line(&mut self, budget: Budget) -> Result<Vec<u8>, String> {
        let mut line = Vec::new();
        loop {
            if line.len() == MAX_LINE_BYTES {
                return Err("HTTP line exceeds 8 KiB.".into());
            }
            self.account(budget, 1)?;
            let byte = self.byte()?;
            line.try_reserve(1)
                .map_err(|_| "Could not reserve HTTP line storage.")?;
            line.push(byte);
            if byte == b'\n' {
                if line.len() < 2 || line[line.len() - 2] != b'\r' {
                    return Err("HTTP lines must end with CRLF.".into());
                }
                line.truncate(line.len() - 2);
                return Ok(line);
            }
        }
    }

    fn body_bytes(
        &mut self,
        output: &mut Vec<u8>,
        mut count: usize,
        limit: usize,
        on_body: &mut Option<&mut BodyObserver<'_>>,
    ) -> Result<(), String> {
        reserve_body(output, count, limit)?;
        while count > 0 {
            if !self.available()? {
                return Err("HTTP body is truncated.".into());
            }
            let take = count.min(self.filled - self.position);
            output.extend_from_slice(&self.buffer[self.position..self.position + take]);
            self.body_bytes += take;
            self.position += take;
            count -= take;
            if let Some(observe) = on_body.as_deref_mut() {
                observe(output);
            }
        }
        Ok(())
    }

    fn body_to_eof(
        &mut self,
        output: &mut Vec<u8>,
        limit: usize,
        on_body: &mut Option<&mut BodyObserver<'_>>,
    ) -> Result<(), String> {
        while self.available()? {
            let count = self.filled - self.position;
            reserve_body(output, count, limit)?;
            output.extend_from_slice(&self.buffer[self.position..self.filled]);
            self.body_bytes += count;
            self.position = self.filled;
            if let Some(observe) = on_body.as_deref_mut() {
                observe(output);
            }
        }
        Ok(())
    }
}

fn reserve_body(output: &mut Vec<u8>, count: usize, limit: usize) -> Result<(), String> {
    if count > limit.saturating_sub(output.len()) {
        return Err(format!("HTTP body exceeds the {limit}-byte limit."));
    }
    let needed = output.len() + count;
    if needed > output.capacity() {
        let capacity = needed
            .max(output.capacity().saturating_mul(2))
            .max(8192)
            .min(limit);
        output
            .try_reserve_exact(capacity - output.len())
            .map_err(|_| "Not enough memory for the HTTP body.")?;
    }
    Ok(())
}

#[derive(Debug)]
struct Message {
    document_timing:Option<network_trace::DocumentTiming>,
    status: u16,
    status_text:String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    encoded_bytes: usize,
    codings: Vec<ContentCoding>,
    framing: Framing,
    redirect_body_skipped: bool,
    reusable: bool,
}

#[derive(Debug)]
struct ResponseFailure {
    text: String,
    http_bytes: usize,
}

impl ResponseFailure {
    fn before_response(text: String) -> Self {
        Self {
            text,
            http_bytes: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Framing {
    Empty,
    Length(usize),
    Chunked,
    Close,
}

impl Framing {
    fn description(self) -> String {
        match self {
            Self::Empty => "no body".into(),
            Self::Length(length) => format!("Content-Length {length}"),
            Self::Chunked => "chunked".into(),
            Self::Close => "connection close (no Content-Length or chunked encoding)".into(),
        }
    }
}

#[cfg(test)]
fn read_response<R: Read>(
    source: R,
    limit: usize,
    cancel: &AtomicBool,
    deadline: Instant,
    skip_redirect_body: bool,
) -> Result<Message, String> {
    read_response_detailed(source, limit, cancel, deadline, skip_redirect_body)
        .map_err(|error| error.text)
}

#[cfg(test)]
fn read_response_detailed<R: Read>(
    source: R,
    limit: usize,
    cancel: &AtomicBool,
    deadline: Instant,
    skip_redirect_body: bool,
) -> Result<Message, ResponseFailure> {
    read_response_traced(
        source,
        BodyLimits::uniform(limit),
        cancel,
        deadline,
        skip_redirect_body,
        None,
        false,
        false,
    )
}

struct TracedRead<'a, R> {
    source: R,
    trace: Option<&'a network_trace::Ticket>,
}
impl<R: Read> Read for TracedRead<'_, R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.source.read(bytes)?;
        if let Some(trace) = self.trace.filter(|_| count != 0) {
            trace.received(count);
        }
        Ok(count)
    }
}

#[cfg(test)]
fn read_response_traced<R: Read>(
    source: R,
    limits: BodyLimits,
    cancel: &AtomicBool,
    deadline: Instant,
    skip_redirect_body: bool,
    trace: Option<&network_trace::Ticket>,
    document: bool,
    head_response: bool,
) -> Result<Message, ResponseFailure> {
    let redirect_body = if skip_redirect_body { RedirectBody::SkipWithLocation } else { RedirectBody::Read };
    read_response_observed(source, limits, cancel, deadline, redirect_body, trace, document, head_response, None, None, None)
}

#[derive(Clone, Copy)]
enum OpaqueMime { Script, Style }

fn read_response_observed<'a, R: Read>(
    source: R,
    limits: BodyLimits,
    cancel: &AtomicBool,
    deadline: impl Into<Deadline<'a>>,
    redirect_body: RedirectBody,
    trace: Option<&network_trace::Ticket>,
    document: bool,
    head_response: bool,
    mut on_response: Option<&mut ResponseObserver<'_>>,
    public_image: Option<(&Origin, &HttpUrl, bool)>,
    opaque_mime: Option<OpaqueMime>,
) -> Result<Message, ResponseFailure> {
    limits.validate().map_err(ResponseFailure::before_response)?;
    let deadline = deadline.into();
    let mut input = Input::new(TracedRead { source, trace }, limits.wire, cancel, deadline);
    let result = (|| {
        let mut connection_persistent = true;
        // Informational responses consume the same aggregate header-byte
        // budget as the final response. Every iteration reads a complete status
        // and field section under the existing cancellation/deadline checks.
        loop {
            input.stage = "status line";
            let status_bytes=input.line(Budget::Headers)?;
            let (status,version_10)=status_line(&status_bytes)?;
            let mut status_text=String::new();
            status_text.try_reserve_exact((status_bytes.len()-13).checked_mul(2).ok_or("HTTP reason phrase size overflow.")?).map_err(|_|"Could not reserve HTTP reason phrase.")?;
            status_text.extend(status_bytes[13..].iter().copied().map(char::from));
            input.response_status = Some(status);
            input.stage = "headers";
            let headers = fields(&mut input, false)?;
            connection_persistent &= !version_10 && persistent_headers(&headers);
            if (100..200).contains(&status) {
                if status == 101 {
                    return Err("HTTP protocol upgrades are not supported.".into());
                }
                if header(&headers, "content-length").is_some()
                    || header(&headers, "transfer-encoding").is_some()
                {
                    return Err("Informational HTTP responses cannot declare body framing.".into());
                }
                continue;
            }
            input.stage = "framing headers";
            if let Some(trace) = trace {
                trace.response(status);
            }
            // Refuse opaque image headers before reading/decompressing a
            // body or following a redirect. No ineligible body enters the
            // decoder or consumes the document's decoded-image allowance.
            if let Some((origin, target, require_corp)) = public_image.filter(|(origin, target, _)| !origin.owns(target)) {
                check_resource_corp(origin, target, &headers)?;
                let corp_grant = require_corp
                    .then(|| check_embedder_corp(origin, target, &headers));
                if !is_redirect(status) {
                    if let Some(grant) = &corp_grant {
                        grant.as_ref().map_err(Clone::clone)?;
                    }
                }
                if (require_corp || !origin.came_from(target))
                    && unique_header(&headers, "access-control-allow-origin")? != Some("*")
                    && !corp_grant.as_ref().is_some_and(Result::is_ok)
                {
                    if require_corp || !crate::csp::public_https_image(origin, target) {
                        return Err("Cross-origin image requires a public wildcard response.".into());
                    }
                    if !display_image_response(status, &headers)? {
                        return Err("Public HTTPS image needs an image response.".into());
                    }
                }
            }
            if (200..300).contains(&status) {
                if let Some(kind) = opaque_mime {
                    let mime = response_content_type(&headers).unwrap_or("")
                        .split(';').next().unwrap_or("").trim_matches([' ', '\t']);
                    match kind {
                        OpaqueMime::Script if !crate::loader::javascript_mime(mime) =>
                            return Err("Credentialless foreign scripts require a JavaScript Content-Type.".into()),
                        OpaqueMime::Style if !mime.eq_ignore_ascii_case("text/css") =>
                            return Err("Credentialless foreign stylesheets require a text/css Content-Type.".into()),
                        _ => {}
                    }
                }
            }
            let framing = framing(status, version_10, &headers, head_response)?;
            input.framing = Some(framing);
            let redirect_body_skipped = if !is_redirect(status) {
                false
            } else if matches!(redirect_body, RedirectBody::SkipAll) {
                // The Fetch mode has settled the redirect without inspecting
                // Location, forwarding fields, or asking the body observer.
                true
            } else {
                let has_location = unique_header(&headers, "location")?.is_some();
                matches!(redirect_body, RedirectBody::SkipWithLocation) && has_location
            };
            let mut body = Vec::new();
            let mut encoded_bytes = 0;
            let mut codings = Vec::new();
            if !matches!(framing, Framing::Empty) && !redirect_body_skipped {
                // 205 must have zero content even if representation metadata is
                // present. As with 204/304, there is no encoded body to decompress.
                if status != 205 {
                    input.stage = "content coding";
                    codings = content_codings(&headers)?;
                }
                input.codings = codings.clone();
                // Only one disposition field may lift the document body budget.
                // Navigation also ignores repeated ambiguous dispositions.
                let mut dispositions = headers.iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("content-disposition"));
                let attachment = dispositions.next()
                    .and_then(|(_, value)| value.split(';').next())
                    .is_some_and(|value| value.trim().eq_ignore_ascii_case("attachment"))
                    && dispositions.next().is_none();
                let response_limits = if status == 205 {
                    BodyLimits::uniform(0)
                } else if document && !attachment {
                    limits.capped(2 * 1024 * 1024)
                } else {
                    limits
                };
                // Decoders run in reverse header order. Without an effective
                // coding the framed body itself must fit the decoded allowance.
                let final_decoder = codings.iter().position(|coding| *coding != ContentCoding::Identity);
                let body_limit = if final_decoder.is_none() {
                    response_limits.wire.min(response_limits.decoded)
                } else {
                    response_limits.wire
                };
                input.stage = "body";
                if let Some(observe) = on_response.as_deref_mut() {
                    if let Framing::Length(count) = framing {
                        reserve_body(&mut body, count, body_limit)?;
                    }
                    check(cancel, deadline)?;
                    observe(ResponseRead::Headers { status, text: &status_text, fields: &headers });
                }
                let observe_body = final_decoder.is_none() && on_response.is_some();
                let terminal_capacity = match framing {
                    Framing::Length(_) => body.capacity(),
                    _ => body_limit,
                };
                let mut publish_body = |bytes: &[u8]| {
                    if let Some(observe) = on_response.as_deref_mut() {
                        observe(ResponseRead::Body(bytes, terminal_capacity));
                    }
                };
                let mut on_body = observe_body.then_some(&mut publish_body as &mut BodyObserver<'_>);
                match framing {
                    Framing::Length(count) => input.body_bytes(&mut body, count, body_limit, &mut on_body)?,
                    Framing::Chunked => chunked(&mut input, &mut body, body_limit, &mut on_body)?,
                    Framing::Close => input.body_to_eof(&mut body, body_limit, &mut on_body)?,
                    Framing::Empty => {}
                }
                encoded_bytes = body.len();
                input.stage = "content decoding";
                if let Some(trace) = trace.filter(|_| !codings.is_empty()) {
                    trace.phase(PhaseKind::Decode);
                }
                for (index, coding) in codings.iter().enumerate().rev() {
                    check(cancel, deadline)?;
                    let allowed = || check(cancel, deadline);
                    let output_limit = if Some(index) == final_decoder {
                        response_limits.decoded
                    } else {
                        response_limits.wire
                    };
                    body = match coding {
                        ContentCoding::Gzip => compression::gzip(&body, output_limit, &allowed),
                        ContentCoding::Deflate => compression::zlib(&body, output_limit, &allowed),
                        ContentCoding::Identity => Ok(body),
                    }
                    .map_err(|error| {
                        format!("HTTP {} content decoding failed: {error}", coding.name())
                    })?;
                }
            } else if !redirect_body_skipped {
                if let Some(observe) = on_response.as_deref_mut() {
                    check(cancel, deadline)?;
                    observe(ResponseRead::Headers { status, text: &status_text, fields: &headers });
                }
            }
            check(cancel, deadline)?;
            // Every byte of this response must have a known boundary. Buffered
            // trailing bytes cannot be silently thrown away before another
            // request. Redirect bodies are deliberately skipped and discarded.
            let empty_has_framing = matches!(framing, Framing::Empty)
                && (header(&headers, "content-length").is_some()
                    || header(&headers, "transfer-encoding").is_some());
            let reusable = connection_persistent
                && !matches!(framing, Framing::Close)
                && !redirect_body_skipped
                && input.position == input.filled
                && !empty_has_framing;
            return Ok(Message {
                document_timing:if document {trace.and_then(network_trace::Ticket::document_timing)}else{None},
                status,
                status_text,
                headers,
                body,
                encoded_bytes,
                codings,
                framing,
                redirect_body_skipped,
                reusable,
            });
        }
    })();
    result.map_err(|error| ResponseFailure {
        text: input.explain_failure(error),
        http_bytes: input.wire_bytes,
    })
}

fn persistent_headers(headers: &[(String, String)]) -> bool {
    headers
        .iter()
        .filter(|(name, _)| name == "connection")
        .all(|(_, value)| {
            value.split(',').all(|item| {
                let item = item.trim_matches([' ', '\t']);
                !item.is_empty()
                    && item.bytes().all(token)
                    && !item.eq_ignore_ascii_case("close")
                    && !item.eq_ignore_ascii_case("upgrade")
            })
        })
}

fn status_line(line: &[u8]) -> Result<(u16, bool), String> {
    if line.len() < 13
        || !matches!(&line[..8], b"HTTP/1.1" | b"HTTP/1.0")
        || line[8] != b' '
        || line[12] != b' '
        || !line[9..12].iter().all(u8::is_ascii_digit)
        || !line[13..]
            .iter()
            .all(|&byte| byte == b'\t' || byte >= 0x20 && byte != 0x7f)
    {
        return Err("Malformed or unsupported HTTP status line.".into());
    }
    let status = u16::from(line[9] - b'0') * 100
        + u16::from(line[10] - b'0') * 10
        + u16::from(line[11] - b'0');
    if !(100..600).contains(&status) {
        return Err("Invalid HTTP status code.".into());
    }
    Ok((status, &line[..8] == b"HTTP/1.0"))
}

fn token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn trim_ows(mut value: &[u8]) -> &[u8] {
    while value
        .first()
        .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
    {
        value = &value[1..];
    }
    while value
        .last()
        .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
    {
        value = &value[..value.len() - 1];
    }
    value
}

fn field(line: &[u8]) -> Result<(String, String), String> {
    let colon = line
        .iter()
        .position(|&byte| byte == b':')
        .ok_or("HTTP header is missing its colon.")?;
    if colon == 0 || !line[..colon].iter().copied().all(token) {
        return Err("Invalid HTTP field name or obsolete folded header.".into());
    }
    let value = trim_ows(&line[colon + 1..]);
    if !value
        .iter()
        .all(|&byte| byte == b'\t' || byte >= 0x20 && byte != 0x7f)
    {
        return Err("HTTP field contains a forbidden control character.".into());
    }
    let mut name = String::new();
    name.try_reserve_exact(colon)
        .map_err(|_| "Could not reserve HTTP field name.")?;
    name.extend(line[..colon].iter().map(|byte| char::from(byte.to_ascii_lowercase())));
    // Field bytes above ASCII remain opaque Latin-1 values, not lossy UTF-8.
    let mut decoded = String::new();
    let bytes = value.len().checked_add(value.iter().filter(|byte| !byte.is_ascii()).count())
        .ok_or("HTTP field value size overflow.")?;
    decoded.try_reserve_exact(bytes)
        .map_err(|_| "Could not reserve HTTP field value.")?;
    decoded.extend(value.iter().copied().map(char::from));
    Ok((name, decoded))
}

fn fields<R: Read>(
    input: &mut Input<'_, R>,
    trailers: bool,
) -> Result<Vec<(String, String)>, String> {
    let mut headers = Vec::new();
    loop {
        let line = input.line(Budget::Headers)?;
        if line.is_empty() {
            return Ok(headers);
        }
        let entry = field(&line)?;
        if trailers
            && matches!(
                entry.0.as_str(),
                "content-length"
                    | "transfer-encoding"
                    | "host"
                    | "connection"
                    | "trailer"
                    | "te"
                    | "upgrade"
                    | "content-encoding"
                    | "content-type"
                    | "content-range"
                    | "location"
                    | "authorization"
                    | "proxy-authorization"
                    | "cookie"
                    | "set-cookie"
            )
        {
            return Err("HTTP trailer attempts to supply a prohibited field.".into());
        }
        // Every field consumes at least a name byte, colon and CRLF from the
        // shared header-byte budget. Retained descriptors and UTF-8 values
        // therefore grow with admitted input, without a separate field count.
        headers.try_reserve(1)
            .map_err(|_| "Could not reserve HTTP field storage.")?;
        headers.push(entry);
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn unique_header<'a>(
    headers: &'a [(String, String)],
    name: &str,
) -> Result<Option<&'a str>, String> {
    let mut matches = headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name));
    let value = matches.next().map(|(_, value)| value.as_str());
    if matches.next().is_some() {
        return Err(format!("Duplicate HTTP {name} fields are ambiguous."));
    }
    Ok(value)
}

fn content_length_value<'a>(headers: &'a [(String, String)]) -> Result<Option<&'a str>, String> {
    let mut size = None;
    for (_, value) in headers.iter().filter(|(name, _)| name == "content-length") {
        for item in value.split(',') {
            let item = item.trim_matches([' ', '\t']);
            if item.is_empty() || !item.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err("Invalid HTTP Content-Length.".into());
            }
            let normalized = item.trim_start_matches('0');
            let normalized = if normalized.is_empty() { "0" } else { normalized };
            if size.is_some_and(|previous| previous != normalized) {
                return Err("Conflicting HTTP Content-Length values.".into());
            }
            size = Some(normalized);
        }
    }
    Ok(size)
}

fn framing(status: u16, version_10: bool, headers: &[(String, String)], head_response: bool) -> Result<Framing, String> {
    let transfer = header(headers, "transfer-encoding").is_some();
    let length = header(headers, "content-length").is_some();
    // A 204 ends at the header boundary and cannot carry body framing fields.
    // Refusing them also keeps an ambiguous connection out of the reuse pool.
    if status == 204 && (length || transfer) {
        return Err("HTTP 204 response cannot declare body framing.".into());
    }
    if transfer && length {
        return Err("HTTP response has both Transfer-Encoding and Content-Length.".into());
    }
    if transfer && version_10 {
        return Err("HTTP/1.0 cannot use Transfer-Encoding.".into());
    }
    if transfer {
        let mut codings = headers
            .iter()
            .filter(|(name, _)| name == "transfer-encoding")
            .flat_map(|(_, value)| value.split(','))
            .map(|value| value.trim_matches([' ', '\t']));
        if !codings.next().is_some_and(|coding| coding.eq_ignore_ascii_case("chunked"))
            || codings.next().is_some() {
            return Err("Only a single chunked HTTP transfer coding is supported.".into());
        }
        // HEAD and 304 can advertise coding without sending a coded body.
        return Ok(if head_response || status == 304 { Framing::Empty } else { Framing::Chunked });
    }
    // HEAD and 304 Content-Length describes the selected representation, not
    // bytes to read. Validate its decimal metadata without converting to usize.
    if head_response || status == 304 {
        content_length_value(headers)?;
        return Ok(Framing::Empty);
    }
    if status == 204 {
        return Ok(Framing::Empty);
    }
    let size = content_length_value(headers)?
        .map(|item| item.bytes().try_fold(0usize, |value, byte| {
            value.checked_mul(10)
                .and_then(|value| value.checked_add((byte - b'0') as usize))
        }).ok_or("HTTP Content-Length is too large."))
        .transpose()?;
    Ok(size.map_or(Framing::Close, Framing::Length))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContentCoding {
    Identity,
    Gzip,
    Deflate,
}

impl ContentCoding {
    fn name(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Gzip => "gzip",
            Self::Deflate => "deflate",
        }
    }
}

fn content_codings(headers: &[(String, String)]) -> Result<Vec<ContentCoding>, String> {
    let mut codings = Vec::new();
    let mut empty = 0;
    for (_, value) in headers
        .iter()
        .filter(|(name, _)| name == "content-encoding")
    {
        for coding in value
            .split(',')
            .map(|value| value.trim_matches([' ', '\t']))
        {
            if coding.is_empty() {
                empty += 1;
                if empty > MAX_EMPTY_CODINGS {
                    return Err("HTTP Content-Encoding has too many empty list elements.".into());
                }
                continue;
            }
            if !coding.bytes().all(token) {
                return Err("Malformed HTTP Content-Encoding token.".into());
            }
            if codings.len() == MAX_CONTENT_CODINGS {
                return Err("HTTP Content-Encoding exceeds the four-layer limit.".into());
            }
            codings.push(if coding.eq_ignore_ascii_case("identity") {
                ContentCoding::Identity
            } else if coding.eq_ignore_ascii_case("gzip") || coding.eq_ignore_ascii_case("x-gzip") {
                ContentCoding::Gzip
            } else if coding.eq_ignore_ascii_case("deflate") {
                ContentCoding::Deflate
            } else {
                return Err(format!("HTTP Content-Encoding '{coding}' is not implemented; supported encodings are gzip and deflate."));
            });
        }
    }
    Ok(codings)
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn chunked<R: Read>(
    input: &mut Input<'_, R>,
    output: &mut Vec<u8>,
    limit: usize,
    on_body: &mut Option<&mut BodyObserver<'_>>,
) -> Result<(), String> {
    // Each nonterminal chunk consumes a size line, body bytes and CRLF. The
    // existing aggregate metadata/body/wire budgets bound that progress; reads
    // remain cancelable and deadline checked even for buffered tiny chunks.
    loop {
        input.stage = "chunk size";
        let size = chunk_size(&input.line(Budget::Chunks)?)?;
        if size == 0 {
            // Trailer fields are validated and discarded, never merged into the
            // response headers used for MIME, routing, or framing decisions.
            input.stage = "chunk trailers";
            fields(input, true)?;
            return Ok(());
        }
        input.stage = "chunk data";
        input.body_bytes(output, size, limit, on_body)?;
        input.stage = "chunk terminator";
        input.account(Budget::Chunks, 2)?;
        if input.byte()? != b'\r' || input.byte()? != b'\n' {
            return Err("HTTP chunk data is missing its terminating CRLF.".into());
        }
    }
}

fn chunk_size(line: &[u8]) -> Result<usize, String> {
    let mut position = 0usize;
    let mut size = 0usize;
    while let Some(&byte) = line.get(position) {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => break,
        };
        size = size
            .checked_mul(16)
            .and_then(|value| value.checked_add(digit as usize))
            .ok_or("HTTP chunk size is too large.")?;
        position += 1;
    }
    if position == 0 {
        return Err("Invalid HTTP chunk size.".into());
    }
    extensions(&line[position..])?;
    Ok(size)
}

fn extensions(mut rest: &[u8]) -> Result<(), String> {
    while !rest.is_empty() {
        rest = trim_ows(rest);
        if rest.is_empty() {
            return Ok(());
        }
        if rest[0] != b';' {
            return Err("Invalid HTTP chunk extension.".into());
        }
        rest = trim_ows(&rest[1..]);
        let count = rest.iter().copied().take_while(|&byte| token(byte)).count();
        if count == 0 {
            return Err("HTTP chunk extension has no name.".into());
        }
        rest = trim_ows(&rest[count..]);
        if rest.first() == Some(&b'=') {
            rest = trim_ows(&rest[1..]);
            if rest.first() == Some(&b'"') {
                rest = &rest[1..];
                let mut closed = false;
                while let Some((&byte, tail)) = rest.split_first() {
                    rest = tail;
                    if byte == b'"' {
                        closed = true;
                        break;
                    }
                    if byte == b'\\' {
                        let (&escaped, tail) = rest
                            .split_first()
                            .ok_or("Truncated quoted HTTP chunk extension.")?;
                        if !(escaped == b'\t' || escaped >= 0x20 && escaped != 0x7f) {
                            return Err("Invalid escaped HTTP chunk-extension byte.".into());
                        }
                        rest = tail;
                    } else if !(byte == b'\t' || byte >= 0x20 && byte != 0x7f) {
                        return Err("Invalid HTTP chunk-extension byte.".into());
                    }
                }
                if !closed {
                    return Err("Unclosed quoted HTTP chunk extension.".into());
                }
            } else {
                let count = rest.iter().copied().take_while(|&byte| token(byte)).count();
                if count == 0 {
                    return Err("HTTP chunk extension has no value.".into());
                }
                rest = &rest[count..];
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn classic_error_visibility_stays_muted_after_a_secure_origin_exit_and_return() {
        let url = |text| crate::url::parse(text).unwrap().0;
        let origin = url("https://example.test/page");
        let own = origin.origin();
        let script = ClassicScriptFetch::new(&own, false, false);
        assert!(script.admit_hop(&url("https://example.test/initial.js")).unwrap());
        assert!(!script.muted_errors.get());
        assert!(!script.admit_hop(&url("https://example.test:8443/foreign.js")).unwrap());
        assert!(script.muted_errors.get());
        assert!(!script.admit_hop(&url("https://example.test/final.js")).unwrap());
        assert!(script.muted_errors.get());
        assert!(script.admit_hop(&url("http://example.test/blocked.js")).is_err());
    }

    #[test]
    fn user_agent_retains_the_complete_cargo_package_identity() {
        assert_eq!(USER_AGENT.strip_prefix("ChezCat/"), Some(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn classic_script_origin_policy_is_secure_and_does_not_change_general_resources() {
        let url = |text| crate::url::parse(text).unwrap().0;
        let secure = url("https://example.test/page");
        let plain = url("http://example.test/page");
        for target in [
            "https://example.test/a.js",
            "https://cdn.test/a.js",
            "https://cdn.test:8443/a.js",
        ] {
            assert!(check_classic_script_origin(&secure.origin(), &url(target)).is_ok());
        }
        assert!(check_classic_script_origin(&plain.origin(), &url("http://example.test/a.js")).is_ok());
        for (origin, target) in [
            (&secure, "http://example.test/a.js"),
            (&secure, "http://cdn.test/a.js"),
            (&plain, "http://cdn.test/a.js"),
            (&plain, "https://cdn.test/a.js"),
        ] {
            assert!(check_classic_script_origin(&origin.origin(), &url(target)).is_err());
        }
        let cancel = AtomicBool::new(false);
        let trust = trust::Store::unconfigured();
        let pool = Pool::new(&cancel, &trust);
        // This is rejected before DNS/TLS; generic resources keep exact origin.
        let error = pool
            .fetch_kind(
                &url("https://cdn.test/a.css"),
                1024,
                Some(&secure.origin()),
                FetchMode::Normal,
                "CSS",
            )
            .unwrap_err();
        assert!(error.contains("Cross-origin resource"), "{error}");
    }

    #[test]
    fn classic_script_corp_checks_exact_origin_and_conservative_site_scope() {
        let url = |text| crate::url::parse(text).unwrap().0;
        let origin = url("https://example.test/page");
        let same = url("https://example.test/app.js");
        let port = url("https://example.test:8443/app.js");
        let other = url("https://cdn.example.test/app.js");
        let headers = |value: &str| vec![("cross-origin-resource-policy".into(), value.into())];
        assert!(check_resource_corp(&origin.origin(), &same, &headers("same-origin")).is_ok());
        assert!(check_resource_corp(&origin.origin(), &port, &headers("same-origin")).is_err());
        assert!(check_resource_corp(&origin.origin(), &port, &headers("same-site")).is_ok());
        assert!(check_resource_corp(&origin.origin(), &other, &headers("same-site")).is_ok());
        assert!(check_resource_corp(&origin.origin(), &other, &headers("cross-origin")).is_ok());
        assert!(check_resource_corp(&origin.origin(), &other, &[]).is_ok());
        assert!(check_resource_corp(&origin.origin(), &other, &headers("SAME-ORIGIN")).is_ok());
        let mut duplicate = headers("cross-origin");
        duplicate.extend(headers("same-origin"));
        assert!(check_resource_corp(&origin.origin(), &other, &duplicate).is_err());
    }

    #[test]
    fn credentialless_opaque_mime_rejects_before_reading_the_body() {
        for (kind, invalid, valid, expected) in [
            (OpaqueMime::Script, "text/html", "text/javascript", "JavaScript Content-Type"),
            (OpaqueMime::Style, "application/json", "text/css", "text/css Content-Type"),
        ] {
            // The invalid response promises four bytes but supplies none. A MIME
            // failure proves the body reader and decoder were never reached.
            let bad = format!("HTTP/1.1 200 OK\r\nContent-Type: {invalid}\r\nContent-Length: 4\r\n\r\n");
            let failure = read_response_observed(
                bad.as_bytes(), BodyLimits::uniform(128), &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(1), RedirectBody::Read,
                None, false, false, None, None, Some(kind),
            ).unwrap_err();
            assert!(failure.text.contains(expected), "{}", failure.text);
            let good = format!("HTTP/1.1 200 OK\r\nContent-Type: {valid}\r\nContent-Length: 4\r\n\r\nbody");
            let response = read_response_observed(
                good.as_bytes(), BodyLimits::uniform(128), &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(1), RedirectBody::Read,
                None, false, false, None, None, Some(kind),
            ).unwrap();
            assert_eq!(response.body, b"body");
        }
    }

    #[test]
    fn public_image_https_response_allows_display_without_bypassing_embedding_policy() {
        let origin = crate::url::parse("https://page.test/").unwrap().0;
        let target = crate::url::parse("https://assets.other.test/images?q=tile").unwrap().0;
        let read = |status: u16, fields: &str, require_corp: bool| {
            let wire = format!("HTTP/1.1 {status} Test\r\n{fields}Content-Length: 3\r\n\r\nabc");
            read_response_observed(
                wire.as_bytes(), BodyLimits::uniform(8192), &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(2), RedirectBody::SkipWithLocation,
                None, false, false, None, Some((&origin.origin(), &target, require_corp)), None,
            )
        };
        for mime in ["image/jpeg", "Image/PNG; name=\"one,two\"", "image/webp", "image/gif"] {
            let header = format!("Content-Type: {mime}\r\n");
            assert_eq!(read(200, &header, false).unwrap().body, b"abc");
            // The body of an error can be a picture, under the same policy.
            assert_eq!(read(403, &header, false).unwrap().body, b"abc");
            assert!(read(403, &header, true).unwrap_err().text.contains("require-corp"));
            assert!(read(200, &header, true).unwrap_err().text.contains("require-corp"));
        }
        for fields in ["", "Content-Type:\r\n", "Content-Type: image/svg+xml\r\n", "Content-Type: image/jpg\r\n",
                       "Content-Type: image/x-icon\r\nX-Content-Type-Options: nosniff\r\n",
                       "Content-Type: application/octet-stream\r\n", "Content-Type: Binary/Octet-Stream\r\n",
                       "Content-Type: text/plain; charset=utf-8\r\n"] {
            assert_eq!(read(200, fields, false).unwrap().body, b"abc", "{fields:?}");
            assert!(read(200, fields, true).unwrap_err().text.contains("require-corp"), "{fields:?}");
        }
        for fields in ["Content-Type: text/html\r\n", "Content-Type: application/json\r\n", "Content-Type: text/xml\r\n",
                       "Content-Type: text/css\r\n", "Content-Type: video/mp4\r\n", "Content-Type: imag\r\n",
                       "Content-Type: text/plain\r\nX-Content-Type-Options: nosniff\r\n",
                       "Content-Type: image/jpeg, text/html\r\n",
                       "Content-Type: image/jpeg\r\nContent-Type: image/png\r\n",
                       "Content-Type: image/png\r\nCross-Origin-Resource-Policy: same-origin\r\n",
                       "Content-Type: image/png\r\nCross-Origin-Resource-Policy: same-site\r\n",
                       "Content-Type: image/png\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Origin: *\r\n"] {
            for status in [200, 403] { assert!(read(status, fields, false).is_err(), "{status} {fields:?}"); }
        }
        let granted = "Content-Type: image/jpeg\r\nCross-Origin-Resource-Policy: cross-origin\r\n";
        assert_eq!(read(200, granted, true).unwrap().body, b"abc");
        let redirect = read(302, "Location: /next\r\n", false).unwrap();
        assert!(redirect.redirect_body_skipped && redirect.body.is_empty());
        assert!(read(302, "", false).is_err());
        assert!(read(302, "Location: /next\r\nCross-Origin-Resource-Policy: same-origin\r\n", false).is_err());
    }

    #[test]
    fn coep_image_response_requires_one_compatible_corp_grant() {
        let url = |text| crate::url::parse(text).unwrap().0;
        let origin = url("https://example.test/page");
        let same = url("https://example.test/image.ppm");
        let port = url("https://example.test:8443/image.ppm");
        let other = url("https://other.test/image.ppm");
        let header = |value: &str| vec![("Cross-Origin-Resource-Policy".into(), value.into())];
        assert!(check_embedder_corp(&origin.origin(), &same, &[]).is_ok());
        assert!(check_embedder_corp(&origin.origin(), &port, &header("same-site")).is_ok());
        assert!(check_embedder_corp(&origin.origin(), &other, &header("cross-origin")).is_ok());
        for fields in [vec![], header("same-origin"), header("same-site"),
            header("Cross-Origin"), header("invalid"),
            vec![("Cross-Origin-Resource-Policy".into(), "cross-origin".into()),
                 ("Cross-Origin-Resource-Policy".into(), "cross-origin".into())]] {
            assert!(check_embedder_corp(&origin.origin(), &other, &fields).is_err(), "{fields:?}");
        }
    }

    #[test]
    fn corp_same_site_uses_registrable_site_and_secure_response_guard() {
        let url = |text| crate::url::parse(text).unwrap().0;
        let field = vec![("cross-origin-resource-policy".into(), "same-site".into())];
        for (initiator, resource, accepted) in [
            ("https://app.example.com/", "https://cdn.example.com/script.js", true),
            ("https://app.example.co.uk/", "https://cdn.example.co.uk/script.js", true),
            ("https://a.user.github.io/", "https://b.user.github.io/script.js", true),
            ("https://a.user.github.io/", "https://b.other.github.io/script.js", false),
            ("https://a.user.github.io./", "https://b.other.github.io./script.js", false),
            ("https://app.example.com./", "https://cdn.example.com./script.js", true),
            ("https://a.example.com/", "https://b.other.com/script.js", false),
            ("https://127.0.0.1/", "https://127.0.0.2/script.js", false),
            ("http://app.example.com/", "https://cdn.example.com/script.js", false),
            ("https://app.example.com/", "http://cdn.example.com/script.js", true),
        ] {
            assert_eq!(check_resource_corp(&url(initiator).origin(), &url(resource), &field).is_ok(), accepted,
                "{initiator} -> {resource}");
        }
    }

    // Exercise parser boundaries independently of the socket's read sizes.
    struct Pieces<'a> {
        input: Cursor<&'a [u8]>,
        size: usize,
    }

    impl Read for Pieces<'_> {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            let count = output.len().min(self.size);
            self.input.read(&mut output[..count])
        }
    }

    fn parse(input: &[u8], limit: usize) -> Result<Message, String> {
        parse_with_limits(input, limit, limit)
    }

    fn parse_with_limits(input: &[u8], wire: usize, decoded: usize) -> Result<Message, String> {
        read_response_traced(
            Pieces {
                input: Cursor::new(input),
                size: 3,
            },
            BodyLimits { wire, decoded },
            &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(2),
            false,
            None,
            false,
            false,
        )
        .map_err(|error| error.text)
    }

    #[test]
    fn ambiguous_attachment_does_not_lift_document_body_limit() {
        let body = vec![b'x'; 2 * 1024 * 1024 + 1];
        for (fields, accepted) in [
            ("Content-Disposition: attachment; filename=one.bin\r\n", true),
            ("Content-Disposition: attachment; filename=one.bin\r\nContent-Disposition: inline\r\n", false),
            ("Content-Disposition: inline\r\nContent-Disposition: attachment; filename=one.bin\r\n", false),
        ] {
            let mut wire = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{fields}\r\n", body.len()).into_bytes();
            wire.extend_from_slice(&body);
            let response = read_response_traced(
                wire.as_slice(), BodyLimits::uniform(MAX_BODY_BYTES), &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(3), false, None, true, false,
            );
            assert_eq!(response.is_ok(), accepted, "{fields:?}");
            if !accepted {
                assert!(response.err().unwrap().text.contains("2097152-byte limit"));
            }
        }
    }

    #[test]
    fn persistence_requires_complete_unambiguous_http11() {
        let parse = |wire: &[u8], skip_redirect| {
            read_response(
                Cursor::new(wire),
                1024,
                &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(2),
                skip_redirect,
            )
            .unwrap()
        };
        for wire in [
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nbody".as_slice(),
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nbody\r\n0\r\nX-Note: ok\r\n\r\n",
            b"HTTP/1.1 204 No Content\r\n\r\n",
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n",
        ] { assert!(parse(wire, true).reusable, "{wire:?}"); }
        for wire in [
            b"HTTP/1.0 200 OK\r\nContent-Length: 4\r\nConnection: keep-alive\r\n\r\nbody".as_slice(),
            b"HTTP/1.1 200 OK\r\n\r\nbody",
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: Keep-Alive, CLOSE\r\n\r\nbody",
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: keep-alive\r\nConnection: close\r\n\r\nbody",
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: bad value\r\n\r\nbody",
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nbodyEXTRA",
            b"HTTP/1.1 304 Not Modified\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 100 Continue\r\nConnection: close\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
        ] { assert!(!parse(wire, true).reusable, "{wire:?}"); }
    }

    #[test]
    fn retry_metadata_counts_all_received_http_bytes() {
        for wire in [
            b"".as_slice(),
            b"H",
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nbody",
        ] {
            let error = read_response_detailed(
                Cursor::new(wire),
                1024,
                &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(2),
                true,
            )
            .err()
            .unwrap();
            assert_eq!(error.http_bytes, wire.len());
        }
    }

    #[test]
    fn no_content_rejects_forbidden_framing_without_rejecting_304_metadata() {
        for field in ["Content-Length: 0", "Content-Length: 1", "Transfer-Encoding: chunked"] {
            let wire = format!("HTTP/1.1 204 No Content\r\n{field}\r\n\r\n");
            assert!(parse(wire.as_bytes(), 0).is_err(), "accepted forbidden 204 field: {field}");
        }
        assert_eq!(parse(b"HTTP/1.1 204 No Content\r\n\r\n", 0).unwrap().status, 204);
        assert_eq!(parse(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 42\r\n\r\n", 0).unwrap().status, 304);
    }

    #[test]
    fn not_modified_rejects_ambiguous_or_legacy_transfer_framing() {
        for (wire, reason) in [
            (b"HTTP/1.1 304 Not Modified\r\nTransfer-Encoding: chunked\r\nContent-Length: 42\r\n\r\n".as_slice(), "both Transfer-Encoding and Content-Length"),
            (b"HTTP/1.0 304 Not Modified\r\nTransfer-Encoding: chunked\r\n\r\n".as_slice(), "HTTP/1.0 cannot use Transfer-Encoding"),
        ] {
            let error = parse(wire, 0).expect_err("unsafe 304 framing was accepted");
            assert!(error.contains(reason), "{error}");
        }
        assert_eq!(parse(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 42\r\n\r\n", 0).unwrap().status, 304);
        assert_eq!(parse(b"HTTP/1.1 304 Not Modified\r\nTransfer-Encoding: chunked\r\n\r\n", 0).unwrap().status, 304);
    }

    #[test]
    fn bodyless_head_accepts_large_representation_length() {
        let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 999999999999999999999999999999999999999\r\n\r\n";
        let response = read_response_traced(
            Cursor::new(wire.as_slice()), BodyLimits::uniform(1024), &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(2), false, None, false, true,
        );
        assert_eq!(response.unwrap().status, 200);
    }

    #[test]
    fn bodyless_304_rejects_unsupported_transfer_metadata() {
        for field in ["Transfer-Encoding: gzip", "Transfer-Encoding: chunked, chunked", "Transfer-Encoding: "] {
            let wire = format!("HTTP/1.1 304 Not Modified\r\n{field}\r\n\r\n");
            assert!(parse(wire.as_bytes(), 0).is_err(), "accepted unsupported 304 transfer metadata: {field}");
        }
        assert_eq!(parse(b"HTTP/1.1 304 Not Modified\r\nTransfer-Encoding: chunked\r\n\r\n", 0).unwrap().status, 304);
    }

    #[test]
    fn bodyless_metadata_keeps_framing_safety_guards() {
        let head = |field: &str| {
            let wire = format!("HTTP/1.1 200 OK\r\n{field}\r\n\r\n");
            read_response_traced(
                Cursor::new(wire.into_bytes()), BodyLimits::uniform(1024), &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(2), false, None, false, true,
            )
        };
        assert!(head("Content-Length: twelve").is_err());
        assert!(head("Content-Length: 12, 13").is_err());
        assert!(head("Transfer-Encoding: chunked\r\nContent-Length: 12").is_err());
        assert!(head("Transfer-Encoding: gzip").is_err());
        assert!(parse(b"HTTP/1.1 200 OK\r\nContent-Length: 999999999999999999999999999999999999999\r\n\r\n", 0)
            .unwrap_err().contains("Content-Length is too large"));
    }

    #[test]
    fn not_modified_rejects_invalid_content_length_metadata() {
        for field in [
            "Content-Length: twelve",
            "Content-Length: 12, 13",
            "Content-Length: 12\r\nContent-Length: 13",
            "Content-Length: +12",
        ] {
            let wire = format!("HTTP/1.1 304 Not Modified\r\n{field}\r\n\r\n");
            assert!(parse(wire.as_bytes(), 0).is_err(), "accepted invalid 304 metadata: {field}");
        }
        for field in ["Content-Length: 12", "Content-Length: 12, 012", "Content-Length: 999999999999999999999999999999999999999"] {
            let wire = format!("HTTP/1.1 304 Not Modified\r\n{field}\r\n\r\n");
            assert_eq!(parse(wire.as_bytes(), 0).unwrap().status, 304, "{field}");
        }
        assert!(parse(b"HTTP/1.1 200 OK\r\nContent-Length: 999999999999999999999999999999999999999\r\n\r\n", 0)
            .unwrap_err().contains("Content-Length is too large"));
    }

    #[test]
    fn fixed_and_close_delimited_bodies() {
        let message = parse(b"HTTP/1.1 200 OK\r\nContent-Length: 7, 7\r\ncontent-length: 7\r\nX-Test: \tvalue \t\r\n\r\nabc\0defEXTRA", 7).unwrap();
        assert_eq!(message.status, 200);
        assert_eq!(message.body, b"abc\0def");
        assert_eq!(header(&message.headers, "X-Test"), Some("value"));
        let message = parse(b"HTTP/1.0 404 Not Found\r\n\r\nnot here", 8).unwrap();
        assert_eq!(message.status, 404);
        assert_eq!(message.body, b"not here");
        assert!(
            parse(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nfour", 20)
                .unwrap_err()
                .contains("truncated")
        );
        assert!(parse(b"HTTP/1.1 200 OK\r\n\r\nfive!", 4)
            .unwrap_err()
            .contains("limit"));
    }

    #[test]
    fn transport_failure_requires_a_complete_http_boundary() {
        // A TLS transport reports missing close_notify as an error. Content-
        // Length and chunked responses must finish without asking for another
        // byte; a close-delimited response cannot infer a complete body.
        struct Abrupt<'a>(Cursor<&'a [u8]>);
        impl Read for Abrupt<'_> {
            fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
                let count = output.len().min(7);
                match self.0.read(&mut output[..count])? {
                    0 => Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "TLS transport ended without close_notify (truncated connection).",
                    )),
                    count => Ok(count),
                }
            }
        }
        let parse = |wire: &[u8]| {
            read_response(
                Abrupt(Cursor::new(wire)),
                1024,
                &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(2),
                false,
            )
        };
        for wire in [
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nbody".as_slice(),
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nbody\r\n0\r\n\r\n",
        ] {
            assert_eq!(parse(wire).unwrap().body, b"body");
        }
        assert_eq!(
            parse(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap().status,
            204
        );
        for (wire, stage, framing, received) in [
            (b"".as_slice(), "status line", "not determined", 0),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n",
                "headers",
                "not determined",
                0,
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nbody",
                "body",
                "Content-Length 100",
                4,
            ),
            (
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nbody\r\n",
                "chunk size",
                "chunked",
                4,
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\nbody",
                "body",
                "connection close (no Content-Length or chunked encoding)",
                4,
            ),
        ] {
            let error = parse(wire).unwrap_err();
            assert!(error.contains("without close_notify"), "{error}");
            assert!(error.contains(&format!("stage={stage};")), "{error}");
            assert!(error.contains(&format!("framing={framing};")), "{error}");
            assert!(
                error.contains(&format!("encoded body received={received} bytes;")),
                "{error}"
            );
            if wire.is_empty() {
                assert!(error.contains("status=not received;"), "{error}");
            } else {
                assert!(error.contains("status=200;"), "{error}");
            }
            if wire.windows(4).any(|bytes| bytes == b"gzip") {
                assert!(error.contains("content coding=gzip."), "{error}");
            }
        }
    }

    #[test]
    fn failure_activity_hides_url_paths_and_queries_for_every_request_method() {
        let mut events: Vec<String> = [
            "GET", "POST", "HEAD", "PUT", "PATCH", "DELETE", "OPTIONS", "EXTENSION",
        ].iter().map(|method| format!(
            "{method} https://example.test/reset/path-token?query-token=private"
        )).collect();
        events.push("HTTP 302 redirect to https://example.test/redirect/path-token?query-token=private".into());
        events.push("TLS 1.2: certificate chain verified".into());
        let output = failure_with_activity("HTTP body is truncated.".into(), &events);
        assert!(!output.contains("query-token") && !output.contains("private"), "{output}");
        assert!(!output.contains("path-token"), "{output}");
        assert_eq!(output.matches("[path omitted]").count(), 9);
        assert_eq!(output.matches("?[query omitted]").count(), 9);
        assert!(output.contains("TLS 1.2: certificate chain verified"));
    }

    #[test]
    fn failure_activity_is_bounded_and_omits_query_values() {
        let events = [
            "POST https://example.test/start?secret=form".into(),
            "FORM BODY: 12 bytes; values omitted from this report.".into(),
            "TLS 1.2: certificate chain verified".into(),
            "HTTP 303 redirect to https://example.test/result?token=private".into(),
            "GET https://example.test/result?token=private".into(),
        ];
        let output = failure_with_activity("HTTP body is truncated.".into(), &events);
        assert!(output.starts_with("HTTP body is truncated."));
        assert!(output.contains("TLS 1.2: certificate chain verified"));
        assert_eq!(output.matches("?[query omitted]").count(), 3);
        assert!(!output.contains("secret") && !output.contains("private"));
        let output = failure_with_activity("failure".into(), &["€".repeat(20_000)]);
        assert!(output.len() <= 16 * 1024);
        assert!(output.ends_with("[additional activity omitted]"));
    }

    #[test]
    fn ambiguous_and_unsupported_framing_is_rejected() {
        for fields in [
            "Content-Length: 1\r\nContent-Length: 2\r\n",
            "Content-Length: 1, 2\r\n",
            "Content-Length: -1\r\n",
            "Content-Length: +1\r\n",
            "Content-Length: 0x1\r\n",
            "Content-Length: 1,\r\n",
            "Content-Length: 99999999999999999999999999999\r\n",
            "Content-Length: 1\r\nTransfer-Encoding: chunked\r\n",
            "Transfer-Encoding: gzip, chunked\r\n",
            "Transfer-Encoding: chunked, chunked\r\n",
            "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n",
            "Transfer-Encoding: chunked; extension=1\r\n",
            "Transfer-Encoding:\r\n",
        ] {
            let wire = format!("HTTP/1.1 200 OK\r\n{fields}\r\n1\r\nx\r\n0\r\n\r\n");
            assert!(parse(wire.as_bytes(), 20).is_err(), "accepted {fields:?}");
        }
        assert!(parse(
            b"HTTP/1.0 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            20
        )
        .is_err());
        assert!(parse(
            b"HTTP/1.1 200 OK\r\nContent-Encoding: br\r\nContent-Length: 0\r\n\r\n",
            20
        )
        .unwrap_err()
        .contains("not implemented"));
    }

    #[test]
    fn chunk_extensions_trailers_and_truncation() {
        let prefix = "HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\nTrailer: X-End\r\n\r\n";
        let wire = format!("{prefix}2;name=token;flag\r\nhe\r\n3 ; quoted = \"a\\\";b\"\r\nllo\r\n0\r\nX-End: ignored\r\n\r\n");
        let message = parse(wire.as_bytes(), 5).unwrap();
        assert_eq!(message.body, b"hello");
        assert!(header(&message.headers, "x-end").is_none());
        for body in [
            "2\r\nx",
            "1\r\nx\n0\r\n\r\n",
            "1\r\nx\r\n",
            "0\r\n",
            "0x1\r\nx\r\n0\r\n\r\n",
            "-1\r\nx\r\n0\r\n\r\n",
            "ffffffffffffffffffffffffffff\r\n",
            "1;=bad\r\nx\r\n0\r\n\r\n",
            "1;name=\r\nx\r\n0\r\n\r\n",
            "1;name=\"open\r\nx\r\n0\r\n\r\n",
            "0\r\nContent-Length: 1\r\n\r\n",
            "0\r\nLocation: /elsewhere\r\n\r\n",
        ] {
            assert!(
                parse(format!("{prefix}{body}").as_bytes(), 20).is_err(),
                "accepted {body:?}"
            );
        }
        assert!(
            parse(format!("{prefix}6\r\n123456\r\n0\r\n\r\n").as_bytes(), 5)
                .unwrap_err()
                .contains("limit")
        );
    }

    #[test]
    fn informational_empty_and_redirect_responses() {
        let message = parse(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: </x.css>\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx", 1).unwrap();
        assert_eq!(message.body, b"x");
        assert!(header(&message.headers, "link").is_none());
        for input in [
            b"HTTP/1.1 204 No Content\r\n\r\n".as_slice(),
            b"HTTP/1.1 304 Not Modified\r\nContent-Length: 9999\r\nContent-Encoding: gzip\r\n\r\n",
            b"HTTP/1.1 205 Reset Content\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 205 Reset Content\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        ] {
            assert!(parse(input, 0).unwrap().body.is_empty());
        }
        for input in [
            b"HTTP/1.1 101 Switching Protocols\r\n\r\n".as_slice(),
            b"HTTP/1.1 103 Early Hints\r\nContent-Length: 0\r\n\r\nHTTP/1.1 204 No Content\r\n\r\n",
            b"HTTP/1.1 205 Reset Content\r\nContent-Length: 1\r\n\r\nx",
        ] {
            assert!(parse(input, 10).is_err());
        }
        let repeated = "HTTP/1.1 103 Hints\r\n\r\n".repeat(9)
            + "HTTP/1.1 204 No Content\r\n\r\n";
        assert_eq!(parse(repeated.as_bytes(), 0).unwrap().status, 204);
        let redirect = read_response(
            Cursor::new(b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 99999999\r\nContent-Encoding: gzip\r\n\r\n"),
            1, &AtomicBool::new(false), Instant::now() + Duration::from_secs(2), true,
        ).unwrap();
        assert_eq!(redirect.status, 302);
        assert!(redirect.body.is_empty());
        assert!(parse(
            b"HTTP/1.1 302 Found\r\nLocation: /a\r\nLocation: /b\r\nContent-Length: 0\r\n\r\n",
            0
        )
        .is_err());
    }

    #[test]
    fn malformed_headers_and_resource_limits() {
        for wire in [
            "HTTP/1.1 200 OK\nContent-Length: 0\n\n",
            "HTTP/2.0 200 OK\r\n\r\n",
            "HTTP/1.1 099 Invalid\r\n\r\n",
            "HTTP/1.1 600 Invalid\r\n\r\n",
            "HTTP/1.1 200\r\n\r\n",
            "HTTP/1.1 200 OK\r\nFolded: first\r\n second\r\n\r\n",
            "HTTP/1.1 200 OK\r\nName : value\r\n\r\n",
            "HTTP/1.1 200 OK\r\n: value\r\n\r\n",
            "HTTP/1.1 200 OK\r\nName: val\0ue\r\n\r\n",
            "HTTP/1.1 200 OK\r\nName: val\rue\r\n\r\n",
        ] {
            assert!(parse(wire.as_bytes(), 20).is_err(), "accepted {wire:?}");
        }
        let line = format!(
            "HTTP/1.1 200 OK\r\nLarge: {}\r\n\r\n",
            "x".repeat(MAX_LINE_BYTES)
        );
        assert!(parse(line.as_bytes(), 0).unwrap_err().contains("line"));
        let many = format!(
            "HTTP/1.1 200 OK\r\n{}\r\n",
            "X: x\r\n".repeat(201)
        );
        assert_eq!(parse(many.as_bytes(), 0).unwrap().headers.len(), 201);
        let large = format!(
            "HTTP/1.1 200 OK\r\n{}\r\n",
            format!("X: {}\r\n", "x".repeat(7000)).repeat(5)
        );
        assert!(parse(large.as_bytes(), 0).unwrap_err().contains("32 KiB"));
        let tiny_chunks = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{}0\r\n\r\n",
            "1\r\nx\r\n".repeat(65_536)
        );
        assert_eq!(parse(tiny_chunks.as_bytes(), 65_536).unwrap().body, vec![b'x'; 65_536]);
        let extended = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{}0\r\n\r\n",
            format!("1;{}\r\nx\r\n", "a".repeat(8000)).repeat(66)
        );
        assert!(parse(extended.as_bytes(), 100)
            .unwrap_err()
            .contains("chunk metadata"));
    }

    #[test]
    fn classic_script_body_limits_identity_checks_each_framing_before_growth() {
        for encodings in ["", "Content-Encoding: identity, identity\r\n"] {
            for framed in [
                "Content-Length: 3\r\n\r\nabc",
                "Transfer-Encoding: chunked\r\n\r\n2\r\nab\r\n1\r\nc\r\n0\r\n\r\n",
                "Connection: close\r\n\r\nabc",
            ] {
                let wire = format!("HTTP/1.1 200 OK\r\n{encodings}{framed}");
                assert_eq!(parse_with_limits(wire.as_bytes(), 16, 3).unwrap().body, b"abc");
                for (encoded, decoded) in [(16, 2), (2, 16)] {
                    let error = parse_with_limits(wire.as_bytes(), encoded, decoded).unwrap_err();
                    assert!(error.contains("2-byte limit"), "{error}");
                }
            }
        }
    }

    #[test]
    fn classic_script_body_limits_separate_wire_intermediate_and_final_output() {
        // zlib wraps an 87-byte gzip member with a 64-byte filename and payload "hi".
        let wrapped = [
            120, 156, 147, 239, 230, 224, 96, 96, 96, 96, 96, 250, 159, 72, 33, 96, 56,
            125, 130, 133, 97, 141, 214, 228, 27, 76, 12, 12, 12, 0, 253, 66, 29, 214,
        ];
        let mut wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: identity, gzip, identity, deflate\r\nContent-Length: {}\r\n\r\n",
            wrapped.len()
        ).into_bytes();
        wire.extend_from_slice(&wrapped);
        let message = parse_with_limits(&wire, 87, 2).unwrap();
        assert_eq!(message.body, b"hi");
        assert_eq!(message.encoded_bytes, wrapped.len());
        let too_much_wire = parse_with_limits(&wire, wrapped.len() - 1, 128).unwrap_err();
        assert!(too_much_wire.contains("33-byte limit"), "{too_much_wire}");
        let intermediate = parse_with_limits(&wire, 86, 128).unwrap_err();
        assert!(intermediate.contains("deflate content decoding failed"), "{intermediate}");
        let decoded = parse_with_limits(&wire, 87, 1).unwrap_err();
        assert!(decoded.contains("gzip content decoding failed"), "{decoded}");
    }

    #[test]
    fn script_redirect_stop_skips_body_and_observer_without_interpreting_location() {
        let cancel = AtomicBool::new(false);
        for wire in [
            b"HTTP/1.1 302 Found\r\nContent-Length: 9000\r\n\r\n".as_slice(),
            b"HTTP/1.1 307 Redirect\r\nLocation: /once\r\nLocation: /again\r\nContent-Length: 9000\r\n\r\n".as_slice(),
        ] {
            let mut unexpected = |_: ResponseRead<'_>| panic!("stopped redirect reached the body observer");
            let message = read_response_observed(
                wire,
                BodyLimits::uniform(128),
                &cancel,
                Instant::now() + Duration::from_secs(1),
                RedirectBody::SkipAll,
                None, false, false, Some(&mut unexpected), None, None,
            ).unwrap();
            assert!(message.redirect_body_skipped);
            assert!(!message.reusable);
            assert!(message.body.is_empty());
            assert_eq!(message.encoded_bytes, 0);
        }
    }

    #[test]
    fn body_observer_publishes_identity_payload_without_chunk_metadata() {
        let cancel = AtomicBool::new(false);
        let mut observations = Vec::new();
        let mut observe = |update: ResponseRead<'_>| match update {
            ResponseRead::Headers { status, .. } => {
                assert_eq!(status, 200);
                observations.push(Vec::new());
            }
            ResponseRead::Body(prefix, _) => observations.push(prefix.to_vec()),
        };
        let message = read_response_observed(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n2\r\ncd\r\n0\r\n\r\n".as_slice(),
            BodyLimits::uniform(128),
            &cancel,
            Instant::now() + Duration::from_secs(1),
            RedirectBody::SkipWithLocation, None, false, false, Some(&mut observe), None, None,
        ).unwrap();
        assert_eq!(observations, [Vec::new(), b"ab".to_vec(), b"abcd".to_vec()]);
        assert_eq!(message.body, b"abcd");
    }

    #[test]
    fn content_codings_follow_encoded_framing_and_reverse_header_order() {
        // Independent Python gzip/zlib fixtures for the five bytes "hello".
        let gzip = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\x03\xcbH\xcd\xc9\xc9\x07\x00\x86\xa6\x10\x36\x05\x00\x00\x00";
        let deflate = b"\x78\x9c\xcbH\xcd\xc9\xc9\x07\x00\x06\x2c\x02\x15";
        let stacked = b"\x78\x9c\x93\xef\xe6\x60\x00\x01\x26\xe6\xd3\x1e\x67\x4f\x9e\x64\x67\x68\x5b\x26\x60\xc6\x0a\x14\x00\x00\x48\x01\x05\xa8";
        for (fields, encoded) in [
            ("Content-Encoding: gzip\r\n", gzip.as_slice()),
            ("Content-Encoding: X-GZip\r\n", gzip.as_slice()),
            ("Content-Encoding: deflate\r\n", deflate.as_slice()),
            ("Content-Encoding: gzip, deflate\r\n", stacked.as_slice()),
            (
                "Content-Encoding: , GZIP, identity,\r\nContent-Encoding: DEFLATE\r\n",
                stacked.as_slice(),
            ),
        ] {
            let mut wire = format!(
                "HTTP/1.1 200 OK\r\n{fields}Content-Length: {}\r\n\r\n",
                encoded.len()
            )
            .into_bytes();
            wire.extend_from_slice(encoded);
            let mut headers_seen = false;
            let mut observe = |update: ResponseRead<'_>| match update {
                ResponseRead::Headers { .. } => headers_seen = true,
                ResponseRead::Body(..) => panic!("encoded bytes escaped as progressive body"),
            };
            let message = read_response_observed(
                wire.as_slice(),
                BodyLimits::uniform(128),
                &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(1),
                RedirectBody::SkipWithLocation, None, false, false, Some(&mut observe), None, None,
            ).unwrap();
            assert!(headers_seen);
            assert_eq!(message.body, b"hello");
            assert_eq!(message.encoded_bytes, encoded.len());
            assert_eq!(
                header(&message.headers, "content-length").unwrap(),
                encoded.len().to_string()
            );
            // Chunk boundaries have no relationship to compression boundaries.
            let mut wire = format!("HTTP/1.1 200 OK\r\n{fields}Transfer-Encoding: chunked\r\n\r\n")
                .into_bytes();
            for part in encoded.chunks(3) {
                wire.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
                wire.extend_from_slice(part);
                wire.extend_from_slice(b"\r\n");
            }
            wire.extend_from_slice(b"0\r\n\r\n");
            assert_eq!(parse(&wire, 128).unwrap().body, b"hello");
        }
        for fields in [
            "Content-Encoding: deflate, gzip\r\n",
            "Content-Encoding: gzip\r\nContent-Encoding: br\r\n",
        ] {
            let mut wire = format!(
                "HTTP/1.1 200 OK\r\n{fields}Content-Length: {}\r\n\r\n",
                stacked.len()
            )
            .into_bytes();
            wire.extend_from_slice(stacked);
            assert!(parse(&wire, 128).is_err());
        }
        assert!(parse(
            b"HTTP/1.1 205 Reset Content\r\nContent-Encoding: gzip\r\nContent-Length: 0\r\n\r\n",
            0
        )
        .unwrap()
        .body
        .is_empty());
    }

    #[test]
    fn content_coding_metadata_and_expansion_have_independent_bounds() {
        for coding in [
            "br",
            "gzip;q=1",
            "\"gzip\"",
            "g zip",
            "identity,identity,identity,identity,gzip",
        ] {
            let headers = vec![("content-encoding".into(), coding.into())];
            assert!(content_codings(&headers).is_err(), "accepted {coding}");
        }
        let headers = vec![("content-encoding".into(), ",".repeat(MAX_EMPTY_CODINGS + 1))];
        assert!(content_codings(&headers).unwrap_err().contains("empty"));
        let headers = vec![("content-encoding".into(), " , identity, ,".into())];
        assert_eq!(
            content_codings(&headers).unwrap(),
            [ContentCoding::Identity]
        );
        // This 24-byte valid gzip expands to 256 bytes, exceeding a 64-byte
        // resource limit despite its small encoded Content-Length.
        let compressed = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\x03\xab\xa8\x18\xd9\x00\x00\x10\x1a\xee\x73\x00\x01\x00\x00";
        let mut wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
            compressed.len()
        )
        .into_bytes();
        wire.extend_from_slice(compressed);
        assert!(parse(&wire, 64).unwrap_err().contains("limit"));
        assert_eq!(parse(&wire, 256).unwrap().body, vec![b'x'; 256]);
        // The encoded limit remains independent of the decoded output limit.
        assert!(parse(&wire, compressed.len() - 1)
            .unwrap_err()
            .contains("body exceeds"));
    }

    #[test]
    fn cancellation_timeouts_and_request_injection() {
        let cancelled = AtomicBool::new(true);
        assert!(read_response(
            Cursor::new(b""),
            0,
            &cancelled,
            Instant::now() + Duration::from_secs(1),
            false
        )
        .unwrap_err()
        .contains("cancelled"));
        assert!(read_response(
            Cursor::new(b""),
            0,
            &AtomicBool::new(false),
            Instant::now(),
            false
        )
        .unwrap_err()
        .contains("timed out"));
        let (normal, _) = crate::url::parse("http://example.test:8080/a?q=1#fragment").unwrap();
        let wire = request(&normal, &Request::Get, FetchMode::Normal).unwrap();
        assert!(wire.starts_with("GET /a?q=1 HTTP/1.1\r\nHost: example.test:8080\r\n"));
        assert!(wire.contains("Accept-Encoding: gzip, deflate\r\n\r\n"));
        assert!(!wire.to_ascii_lowercase().contains("\r\nconnection:"));
        assert!(!wire.contains("fragment"));
        let mut invalid = normal.clone();
        invalid.host = "example.test\r\nInjected: yes".into();
        assert!(request(&invalid, &Request::Get, FetchMode::Normal).is_err());
        invalid = normal.clone();
        invalid.path = "/\r\nInjected: yes".into();
        assert!(request(&invalid, &Request::Get, FetchMode::Normal).is_err());
        invalid = normal.clone();
        invalid.query = Some("x\nInjected: yes".into());
        assert!(request(&invalid, &Request::Get, FetchMode::Normal).is_err());
        invalid = normal.clone();
        invalid.secure = true;
        let trust = trust::Store::unconfigured();
        assert!(fetch(
            &invalid,
            0,
            None,
            &AtomicBool::new(false),
            &trust,
            FetchMode::Normal
        )
        .unwrap_err()
        .contains("HTTPS"));
        invalid = normal.clone();
        invalid.port += 1;
        assert!(fetch(
            &normal,
            0,
            Some(&invalid.origin()),
            &AtomicBool::new(false),
            &trust,
            FetchMode::Normal
        )
        .unwrap_err()
        .contains("Cross-origin"));
        assert!(fetch(
            &normal,
            MAX_BODY_BYTES + 1,
            None,
            &AtomicBool::new(false),
            &trust,
            FetchMode::Normal
        )
        .unwrap_err()
        .contains("512 MiB"));
    }

    struct PostSite {
        url: HttpUrl,
        requests: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
        stop: std::sync::Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl PostSite {
        fn new() -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let recorded = requests.clone();
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let stopping = stop.clone();
            let thread = std::thread::spawn(move || {
                while !stopping.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            // Accepted Winsock sockets inherit the polling listener mode.
                            stream.set_nonblocking(false).unwrap();
                            stream
                                .set_read_timeout(Some(Duration::from_secs(2)))
                                .unwrap();
                            let mut wire = Vec::new();
                            let mut byte = [0u8; 1];
                            while !wire.ends_with(b"\r\n\r\n") && wire.len() < 32 * 1024 {
                                if stream.read(&mut byte).unwrap_or(0) == 0 {
                                    break;
                                }
                                wire.push(byte[0]);
                            }
                            if !wire.ends_with(b"\r\n\r\n") {
                                continue;
                            }
                            let headers = String::from_utf8(wire.clone()).unwrap();
                            let method = headers.split_whitespace().next().unwrap();
                            let path = headers.split_whitespace().nth(1).unwrap();
                            let length: usize = headers
                                .lines()
                                .find_map(|line| line.strip_prefix("Content-Length: "))
                                .map(|text| text.parse().unwrap())
                                .unwrap_or(0);
                            assert!(length <= MAX_FORM_BYTES);
                            let mut body = vec![0u8; length];
                            stream.read_exact(&mut body).unwrap();
                            wire.extend_from_slice(&body);
                            recorded.lock().unwrap().push(wire);
                            let (status, location) =
                                if let Some(status) = path.strip_prefix("/redirect/") {
                                    (
                                        status.parse::<u16>().unwrap(),
                                        Some("/done#result".to_owned()),
                                    )
                                } else if let Some(status) = path.strip_prefix("/cross/") {
                                    (
                                        status.parse::<u16>().unwrap(),
                                        Some(format!("http://localhost:{port}/done")),
                                    )
                                } else if path == "/cookie-away" {
                                    (302, Some(format!("http://localhost:{port}/cookie-return")))
                                } else if path == "/cookie-return" {
                                    (302, Some(format!("http://127.0.0.1:{port}/done")))
                                } else if path == "/same" && method == "POST" {
                                    (303, Some("/same".to_owned()))
                                } else if path == "/loop" {
                                    (307, Some("/loop".to_owned()))
                                } else if path == "/drop" {
                                    continue;
                                } else if path == "/invalid-redirect" {
                                    (307, Some("file:///local-file".to_owned()))
                                } else {
                                    (200, None)
                                };
                            let location = location
                                .map(|value| format!("Location: {value}\r\n"))
                                .unwrap_or_default();
                            let response = format!("HTTP/1.1 {status} Test\r\n{location}Content-Type: text/plain\r\nContent-Length: 8\r\nConnection: close\r\n\r\nreceived");
                            let _ = stream.write_all(response.as_bytes());
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(2))
                        }
                        Err(error) => panic!("Loopback accept: {error}"),
                    }
                }
            });
            Self {
                url: crate::url::parse(&format!("http://127.0.0.1:{port}/"))
                    .unwrap()
                    .0,
                requests,
                stop,
                thread: Some(thread),
            }
        }

        fn post(&self, path: &str, mode: FetchMode) -> Result<Response, String> {
            let (url, _) = self.url.resolve(path).unwrap();
            fetch_request(
                &url,
                &Request::FormPost {
                    encoding: crate::http::FormPostEncoding::UrlEncoded,
                    body: b"message=private%0D%0Avalue&choice=%E2%82%AC&choice=two".to_vec(),
                    origin: Some(self.url.clone()),
                },
                1024,
                None,
                &AtomicBool::new(false),
                &trust::Store::unconfigured(),
                mode,
            )
        }

        fn take(&self) -> Vec<Vec<u8>> {
            std::mem::take(&mut *self.requests.lock().unwrap())
        }
    }

    impl Drop for PostSite {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
            if let Err(failure) = thread.join() {
                if !std::thread::panicking() {
                    std::panic::resume_unwind(failure);
                }
            }
        }
        }
    }

    #[test]
    fn document_policy_guards_redirects_without_restricting_later_resources() {
        let site = PostSite::new();
        let cancel = AtomicBool::new(false);
        let trust = trust::Store::unconfigured();
        let filter = |target: &HttpUrl| {
            if target.path == "/done" {
                Err("form-action fixture refusal".into())
            } else {
                Ok(())
            }
        };
        let pool = Pool::new(&cancel, &trust).with_document_filter(&filter);
        let target = site.url.resolve("/redirect/303").unwrap().0;
        let error = pool
            .fetch_document(
                &target,
                &Request::FormPost {
                    encoding: crate::http::FormPostEncoding::UrlEncoded,
                    body: b"q=kept".to_vec(),
                    origin: Some(site.url.clone()),
                },
                FetchMode::Normal,
            )
            .unwrap_err();
        assert!(error.contains("form-action fixture"), "{error}");
        assert_eq!(site.requests.lock().unwrap().len(), 1);
        let done = site.url.resolve("/done").unwrap().0;
        assert_eq!(
            pool.fetch_kind(&done, 1024, Some(&site.url.origin()), FetchMode::Normal, "CSS")
                .unwrap()
                .status,
            200
        );
        assert_eq!(site.requests.lock().unwrap().len(), 2);
    }

    #[test]
    fn cookie_site_equivalence_does_not_grant_cross_origin_post_authority() {
        let source = crate::url::parse("https://www.example.com/form").unwrap().0;
        let sibling = crate::url::parse("https://consent.example.com/submit").unwrap().0;
        assert!(crate::cookies::same_site(&source, &sibling));
        assert!(!source.same_origin(&sibling));
        let mut post = Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: b"private=value".to_vec(),
            origin: Some(source.clone()),
        };
        assert!(post.redirect(307, &source, &sibling).is_err());
        assert!(post.is_post());
        assert_eq!(post.body(), b"private=value");
        // A 303 still discards the body; site equivalence does not retain it.
        post.redirect(303, &source, &sibling).unwrap();
        assert!(!post.is_post());
        assert!(post.body().is_empty());
    }

    #[test]
    fn document_cookie_context_survives_redirects_and_ui_reload() {
        let site = PostSite::new();
        let cancelled = AtomicBool::new(false);
        let trust = trust::Store::unconfigured();
        let cookies = Arc::new(crate::cookies::Session::default());
        cookies
            .set_http(&site.url, "strict=one; Path=/; SameSite=Strict")
            .unwrap();
        cookies
            .set_http(&site.url, "lax=two; Path=/; SameSite=Lax")
            .unwrap();
        let cookie_fields = || {
            site.take()
                .into_iter()
                .map(|wire| {
                    String::from_utf8(wire)
                        .unwrap()
                        .lines()
                        .find_map(|line| line.strip_prefix("Cookie: "))
                        .unwrap_or("")
                        .to_owned()
                })
                .collect::<Vec<_>>()
        };
        let pool = Pool::new(&cancelled, &trust)
            .with_cookie_session(cookies.clone(), Some(site.url.origin()));
        let response = pool
            .fetch_document(&site.url, &Request::Get, FetchMode::Normal)
            .unwrap();
        assert!(response.cookie_same_site);
        assert_eq!(cookie_fields(), ["strict=one; lax=two"]);

        // The redirect leaves the initiating host, then returns. Its final
        // request remains cross-site even though its destination matches.
        let (away, _) = site.url.resolve("/cookie-away").unwrap();
        let response = pool
            .fetch_document(&away, &Request::Get, FetchMode::Normal)
            .unwrap();
        assert_eq!(response.url.host, site.url.host);
        assert!(!response.cookie_same_site);
        assert_eq!(cookie_fields(), ["strict=one; lax=two", "", "lax=two"]);

        // A user reload preserves that context: safe navigation can send
        // Lax cookies, while a reissued unsafe POST cannot.
        let pool = Pool::new(&cancelled, &trust)
            .with_cookie_session(cookies.clone(), Some(site.url.origin()))
            .with_cookie_context(Some(response.cookie_same_site));
        assert!(
            !pool
                .fetch_document(&site.url, &Request::Get, FetchMode::FullReload)
                .unwrap()
                .cookie_same_site
        );
        assert_eq!(cookie_fields(), ["lax=two"]);
        assert!(
            !pool
                .fetch_document(
                    &site.url,
                    &Request::FormPost {
                        encoding: crate::http::FormPostEncoding::UrlEncoded,
                        body: b"x=one".to_vec(),
                        origin: Some(site.url.clone()),
                    },
                    FetchMode::Normal,
                )
                .unwrap()
                .cookie_same_site
        );
        assert_eq!(cookie_fields(), [""]);

        // Resources use the checked document origin independently of the
        // context of the document's original top-level request.
        assert!(
            pool.fetch_kind(
                &site.url,
                1024,
                Some(&site.url.origin()),
                FetchMode::Normal,
                "SCRIPT",
            )
            .unwrap()
            .cookie_same_site
        );
        assert_eq!(cookie_fields(), ["strict=one; lax=two"]);

        // A true override grants nothing to a mismatching initiator. Scheme
        // participates in this comparison; a differing port does not.
        let mut origin = site.url.clone();
        origin.secure = true;
        let pool = Pool::new(&cancelled, &trust)
            .with_cookie_session(cookies.clone(), Some(origin.origin()))
            .with_cookie_context(Some(true));
        assert!(
            !pool
                .fetch_document(&site.url, &Request::Get, FetchMode::Normal)
                .unwrap()
                .cookie_same_site
        );
        assert_eq!(cookie_fields(), ["lax=two"]);
        let mut origin = site.url.clone();
        origin.port = if origin.port == 80 { 81 } else { 80 };
        let pool = Pool::new(&cancelled, &trust).with_cookie_session(cookies, Some(origin.origin()));
        assert!(
            pool.fetch_document(&site.url, &Request::Get, FetchMode::Normal)
                .unwrap()
                .cookie_same_site
        );
        assert_eq!(cookie_fields(), ["strict=one; lax=two"]);

        // The returned context describes the request, independently of
        // whether the current jar has any cookie to serialize.
        let pool = Pool::new(&cancelled, &trust).with_cookie_session(
            Arc::new(crate::cookies::Session::default()),
            Some(site.url.origin()),
        );
        assert!(
            pool.fetch_document(&site.url, &Request::Get, FetchMode::Normal)
                .unwrap()
                .cookie_same_site
        );
        assert_eq!(cookie_fields(), [""]);
        assert!(
            !Pool::new(&cancelled, &trust)
                .with_cookie_context(Some(true))
                .fetch_document(&site.url, &Request::Get, FetchMode::Normal)
                .unwrap()
                .cookie_same_site
        );
        assert_eq!(cookie_fields(), [""]);
    }

    #[test]
    fn failed_tls_handshake_retains_phase_timings_and_redacts_query_values() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut header = [0; 5];
            stream.read_exact(&mut header).unwrap();
            let length = usize::from(u16::from_be_bytes([header[3], header[4]]));
            assert!(length <= 16384);
            let mut hello = vec![0; length];
            stream.read_exact(&mut hello).unwrap();
            // Independent TLS fatal handshake_failure alert after ClientHello.
            stream.write_all(&[21, 3, 3, 0, 2, 2, 40]).unwrap();
        });
        let (url, _) = crate::url::parse(&format!(
            "https://localhost:{port}/timing?secret=not-to-log"
        ))
        .unwrap();
        let trust = trust::Store::from_file(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tools/https-demo/demo-roots.pem"),
        )
        .unwrap();
        let error = fetch(
            &url,
            1024,
            None,
            &AtomicBool::new(false),
            &trust,
            FetchMode::Normal,
        )
        .unwrap_err();
        peer.join().unwrap();
        assert!(error.contains("Connection timing: DNS lookup="));
        assert!(error.contains("outcome=resolved"));
        assert!(error.contains("Connection timing: TCP connect="));
        assert!(error.contains("outcome=connected"));
        assert!(error.contains("Connection timing: TLS handshake="));
        assert!(error.contains("outcome=failed"));
        assert!(error.contains("[query omitted]"));
        assert!(!error.contains("not-to-log") && !error.contains("127.0.0.1"));
    }

    #[test]
    fn post_headers_are_bounded_and_origins_never_include_source_paths() {
        let url = crate::url::parse("https://destination.test/submit?keep=yes")
            .unwrap()
            .0;
        let origin = crate::url::parse("https://source.test:8443/private/path?secret=yes")
            .unwrap()
            .0;
        let mut post = Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: b"message=one+two".to_vec(),
            origin: Some(origin.clone()),
        };
        let wire = request(&url, &post, FetchMode::FullReload).unwrap();
        let no_store = request(&url, &Request::Get, FetchMode::NoStore).unwrap();
        assert!(no_store.contains("Cache-Control: no-store\r\n"));
        assert!(!no_store.contains("Pragma: no-cache\r\n"));
        assert!(wire.starts_with("POST /submit?keep=yes HTTP/1.1\r\n"));
        assert!(wire.contains("Content-Length: 15\r\n"));
        assert!(wire.contains("Content-Type: application/x-www-form-urlencoded\r\n"));
        assert!(wire.contains("Origin: https://source.test:8443\r\n"));
        assert!(wire.contains("Cache-Control: no-cache\r\nPragma: no-cache\r\n"));
        assert!(
            !wire.contains("private/path")
                && !wire.contains("secret=yes")
                && !wire.contains("message=")
        );
        if let Request::FormPost { origin: source, .. } = &mut post {
            *source = None;
        }
        assert!(request(&url, &post, FetchMode::Normal)
            .unwrap()
            .contains("Origin: null\r\n"));
        let mut invalid_origin = origin;
        invalid_origin.host = "valid.test\r\nInjected: value".into();
        if let Request::FormPost { origin: source, .. } = &mut post {
            *source = Some(invalid_origin);
        }
        assert!(request(&url, &post, FetchMode::Normal).is_err());
        let full = Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: vec![b'x'; MAX_FORM_BYTES],
            origin: None,
        };
        assert!(request(&url, &full, FetchMode::Normal)
            .unwrap()
            .contains("Content-Length: 67108864\r\n"));
        let too_large = Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: vec![b'x'; MAX_FORM_BYTES + 1],
            origin: None,
        };
        assert!(request(&url, &too_large, FetchMode::Normal)
            .unwrap_err()
            .contains("64 MiB"));
        assert!(fetch_request(
            &url,
            &too_large,
            1,
            None,
            &AtomicBool::new(false),
            &trust::Store::unconfigured(),
            FetchMode::Normal
        )
        .unwrap_err()
        .contains("64 MiB"));
        let insecure = crate::url::parse("http://destination.test/submit")
            .unwrap()
            .0;
        for status in [301, 302, 303, 307, 308] {
            let mut request = full.clone();
            assert!(request
                .redirect(status, &url, &insecure)
                .unwrap_err()
                .contains("unencrypted"));
            assert!(request.is_post());
        }
    }

    #[test]
    fn live_post_redirects_keep_or_discard_payload_and_content_headers() {
        let site = PostSite::new();
        for status in [301, 302, 303, 307, 308] {
            let response = site
                .post(&format!("/redirect/{status}"), FetchMode::FullReload)
                .unwrap();
            assert_eq!(response.body, b"received");
            assert_eq!(response.fragment.as_deref(), Some("result"));
            assert_eq!(response.request_is_post, matches!(status, 307 | 308));
            let wires = site.take();
            assert_eq!(wires.len(), 2);
            let first = String::from_utf8(wires[0].clone()).unwrap();
            let second = String::from_utf8(wires[1].clone()).unwrap();
            let body = first.split_once("\r\n\r\n").unwrap().1;
            assert_eq!(
                body,
                "message=private%0D%0Avalue&choice=%E2%82%AC&choice=two"
            );
            assert!(first.starts_with(&format!("POST /redirect/{status} HTTP/1.1\r\n")));
            assert!(first.contains(&format!("Content-Length: {}\r\n", body.len())));
            for wire in [&first, &second] {
                assert!(wire.contains("Cache-Control: no-cache\r\nPragma: no-cache\r\n"));
                assert!(!wire.contains("Transfer-Encoding:"));
            }
            if matches!(status, 307 | 308) {
                assert!(second.starts_with("POST /done HTTP/1.1\r\n"));
                assert_eq!(second.split_once("\r\n\r\n").unwrap().1, body);
                assert!(second.contains("Origin: http://127.0.0.1:"));
            } else {
                assert!(second.starts_with("GET /done HTTP/1.1\r\n"));
                assert!(second.ends_with("\r\n\r\n"));
                for omitted in ["Content-Length:", "Content-Type:", "Origin:", "message="] {
                    assert!(!second.contains(omitted));
                }
            }
            let events = response.events.join("\n");
            assert!(events.contains("FORM BODY:"));
            assert!(!events.contains("private") && !events.contains("choice="));
            let timings: Vec<_> = response
                .events
                .iter()
                .filter(|event| event.starts_with("Connection timing:"))
                .collect();
            // Both HTTP exchanges retain their own bounded phase summaries.
            assert_eq!(timings.len(), 4);
            assert!(timings
                .iter()
                .all(|event| { !event.contains("127.0.0.1") && !event.contains("message=") }));
        }
        let same = site.post("/same", FetchMode::Normal).unwrap();
        assert!(!same.request_is_post);
        let wires = site.take();
        assert_eq!(wires.len(), 2);
        assert!(wires[0].starts_with(b"POST /same ") && wires[1].starts_with(b"GET /same "));
        for wire in wires {
            assert!(!String::from_utf8(wire).unwrap().contains("Cache-Control:"));
        }
        let direct = site.post("/done?keep=yes", FetchMode::Normal).unwrap();
        assert!(direct.request_is_post);
        assert!(site.take()[0].starts_with(b"POST /done?keep=yes HTTP/1.1\r\n"));
    }

    #[test]
    fn live_post_blocks_cross_origin_forwarding_loops_retries_and_cancelled_requests() {
        let site = PostSite::new();
        for status in [307, 308] {
            let error = site
                .post(&format!("/cross/{status}"), FetchMode::Normal)
                .unwrap_err();
            assert!(error.contains("Cross-origin") && error.contains("not forwarded"));
            assert_eq!(site.take().len(), 1);
        }
        let response = site.post("/cross/303", FetchMode::Normal).unwrap();
        assert!(!response.request_is_post);
        let wires = site.take();
        assert_eq!(wires.len(), 2);
        assert!(wires[1].starts_with(b"GET /done "));
        assert!(!String::from_utf8(wires[1].clone())
            .unwrap()
            .contains("message="));
        assert!(site
            .post("/loop", FetchMode::Normal)
            .unwrap_err()
            .contains("loop"));
        assert_eq!(site.take().len(), 1);
        let failed_read = site.post("/drop", FetchMode::Normal).unwrap_err();
        assert!(failed_read.contains("Connection timing: DNS lookup="));
        assert!(failed_read.contains("Connection timing: TCP connect="));
        assert!(failed_read.contains("attempts=1; outcome=connected"));
        assert_eq!(site.take().len(), 1);
        assert!(site
            .post("/invalid-redirect", FetchMode::Normal)
            .unwrap_err()
            .contains("http://"));
        assert_eq!(site.take().len(), 1);
        let request = Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: b"x=secret".to_vec(),
            origin: None,
        };
        assert!(fetch_request(
            &site.url,
            &request,
            1,
            None,
            &AtomicBool::new(true),
            &trust::Store::unconfigured(),
            FetchMode::Normal
        )
        .unwrap_err()
        .contains("cancelled"));
        let mut secure = site.url.clone();
        secure.secure = true;
        assert!(fetch_request(
            &secure,
            &request,
            1,
            None,
            &AtomicBool::new(false),
            &trust::Store::unconfigured(),
            FetchMode::Normal
        )
        .unwrap_err()
        .contains("HTTPS"));
        assert!(site.take().is_empty());
    }

    #[test]
    fn classic_script_cors_modes_authorize_secure_hops_without_relaxing_transport() {
        let url = |address: &str| crate::url::parse(address).unwrap().0;
        let origin = url("https://www.example.test/");
        let foreign = url("https://www.example.test:444/a.js");
        let plaintext = url("http://www.example.test/a.js");
        assert!(check_classic_script_origin(&origin.origin(), &foreign).is_ok());
        assert!(check_classic_script_origin(&origin.origin(), &plaintext).is_err());
        assert!(CorsSettingsMode::NoCors.cors_config(&origin.origin()).is_none());
        let own = origin.origin();
        let mut anonymous = media_cors::State::new(
            CorsSettingsMode::Anonymous.cors_config(&own).unwrap(),
        ).unwrap();
        let own = origin.origin();
        let mut credentialed = media_cors::State::new(
            CorsSettingsMode::UseCredentials.cors_config(&own).unwrap(),
        ).unwrap();
        for state in [&mut anonymous, &mut credentialed] {
            state.prepare(&foreign).unwrap();
            assert_eq!(state.request_origin(), Some("https://www.example.test"));
            assert!(state.check_response(&[]).is_err());
        }
        let wildcard = [("Access-Control-Allow-Origin".into(), "*".into())];
        assert!(anonymous.check_response(&wildcard).is_ok());
        assert!(!anonymous.credentials_allowed());
        assert!(credentialed.check_response(&wildcard).is_err());
        assert!(credentialed.credentials_allowed());
    }

}
