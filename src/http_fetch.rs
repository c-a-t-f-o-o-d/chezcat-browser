//! The one way from a request to its response. Documents, scripts, style
//! sheets, images, fonts, media and the requests of scripts differ in what
//! they ask for, and not in who sends them, follows them and checks them.
//! https://fetch.spec.whatwg.org/#concept-request
use super::*;

/// What a file is for.
/// https://fetch.spec.whatwg.org/#concept-request-destination
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    /// The user goes there.
    Document,
    /// A file for the user, which no page has asked for.
    Download,
    Script,
    Style,
    Image,
    Font,
    Media,
    /// A script asked and gets the answer itself.
    Request,
}

impl Destination {
    /// As the server reads it. Media does not say yet which kind it is.
    fn name(self) -> Option<&'static str> {
        match self {
            Self::Document => Some("document"),
            Self::Script => Some("script"),
            Self::Style => Some("style"),
            Self::Image => Some("image"),
            Self::Font => Some("font"),
            Self::Request => Some("empty"),
            Self::Download | Self::Media => None,
        }
    }
}

/// https://fetch.spec.whatwg.org/#concept-request-mode
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode { Navigate, SameOrigin, Cors, NoCors }

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Navigate => "navigate",
            Self::SameOrigin => "same-origin",
            Self::Cors => "cors",
            Self::NoCors => "no-cors",
        }
    }
}

/// What the embedder policy of a page asks of files without CORS.
/// https://html.spec.whatwg.org/multipage/browsers.html#coep
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Embedder { pub require_corp: bool, pub credentialless: bool }

impl Embedder {
    pub(crate) fn of(policy: &crate::csp::PolicySet) -> Self {
        Self { require_corp: policy.requires_corp_cross_origin_resources(), credentialless: policy.uses_credentialless_resources() }
    }
}

pub(crate) struct Fetch<'a> {
    pub url: &'a HttpUrl,
    /// The method, the fields of a script and the body.
    pub payload: &'a Request,
    pub destination: Destination,
    /// How the list of requests calls it.
    pub kind: &'static str,
    /// Of the page that asks. A visit has none.
    pub origin: Option<&'a Origin>,
    pub mode: Mode,
    pub credentials: ScriptCredentials,
    pub redirect: ScriptRedirect,
    pub cache: FetchMode,
    /// The most bytes of the body, before and after decoding.
    pub limit: usize,
    /// Redirects to insecure addresses take the secure one instead.
    pub upgrade_insecure: bool,
    pub embedder: Embedder,
    /// Decides about every address before anything is sent there.
    pub guard: Option<&'a ResourceFilter<'a>>,
    pub referrer: Option<script_referrer::Hops<'a>>,
    /// Asks the server also when the request alone would not need it.
    pub force_preflight: bool,
    /// Whether other requests may use the connection afterwards.
    pub keep_connection: bool,
    pub on_response: Option<&'a mut dyn FnMut(ResponseUpdate<'_>)>,
    pub body_sent: Option<&'a mut dyn FnMut()>,
}

impl<'a> Fetch<'a> {
    pub(crate) fn document(url: &'a HttpUrl, payload: &'a Request) -> Self {
        Self {
            url, payload, destination: Destination::Document, kind: "document", origin: None,
            mode: Mode::Navigate, credentials: ScriptCredentials::Include, redirect: ScriptRedirect::Follow,
            cache: FetchMode::Normal, limit: crate::downloads::MAX_DOWNLOAD_BYTES, upgrade_insecure: false,
            embedder: Embedder::default(), guard: None, referrer: None, force_preflight: false,
            keep_connection: true, on_response: None, body_sent: None,
        }
    }

    /// A file that a page uses. Without CORS only files of its own origin
    /// get and set cookies.
    pub(crate) fn file(
        url: &'a HttpUrl, origin: &'a Origin, destination: Destination, kind: &'static str,
        cors: CorsSettingsMode, limit: usize, guard: &'a ResourceFilter<'a>,
    ) -> Self {
        let (mode, credentials) = cors.request();
        Self { destination, kind, origin: Some(origin), mode, credentials, limit, guard: Some(guard),
            ..Self::document(url, &Request::Get) }
    }

    /// A style sheet. Without CORS it goes with the cookies of its server,
    /// unless the page has given them up.
    pub(crate) fn style(
        url: &'a HttpUrl, origin: &'a Origin, cors: CorsSettingsMode, limit: usize,
        embedder: Embedder, guard: &'a ResourceFilter<'a>,
    ) -> Self {
        let mut fetch = Self::file(url, origin, Destination::Style, "CSS", cors, limit, guard);
        fetch.embedder = embedder;
        if fetch.mode == Mode::NoCors && !embedder.credentialless {
            fetch.credentials = ScriptCredentials::Include;
        }
        fetch
    }

    /// Whether the server has to allow another origin the use of its answer.
    fn asks_for_cors(&self) -> bool {
        self.mode == Mode::Cors || self.destination == Destination::Request && self.mode != Mode::NoCors
    }

    /// Before the rules of the page have their say.
    fn admits(&self, target: &HttpUrl) -> Result<(), String> {
        match (self.destination, self.origin) {
            (Destination::Script, Some(origin)) => check_classic_script_origin(origin, target),
            (Destination::Style, Some(origin)) => check_stylesheet_request(origin, target),
            _ => Ok(()),
        }
    }

    fn check_scheme(&self, target: &HttpUrl) -> Result<(), String> {
        // The policy of the page decides about pictures that it only shows.
        let shown = self.destination == Destination::Image && self.mode == Mode::NoCors;
        if !shown && !target.secure && self.origin.is_some_and(Origin::is_secure) {
            return Err("An HTTPS page cannot load this from an unencrypted HTTP address.".into());
        }
        Ok(())
    }

    /// What a server says about files that other origins use without CORS.
    /// Pictures have been checked before their body was read.
    fn check_embedding(&self, target: &HttpUrl, headers: &[(String, String)]) -> Result<(), String> {
        let Some(origin) = self.origin.filter(|_| self.mode == Mode::NoCors && self.destination != Destination::Image)
            else { return Ok(()); };
        // Repeated fields are one value that means nothing. Style sheets
        // follow this, scripts and requests of scripts refuse it.
        let repeated = self.destination == Destination::Style && headers.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("cross-origin-resource-policy")).nth(1).is_some();
        if !repeated { check_resource_corp(origin, target, headers)?; }
        if self.embedder.require_corp { check_embedder_corp(origin, target, headers)?; }
        Ok(())
    }
}

impl Fetch<'_> {
    /// A sandboxed page gets no cookies from the server it came from through
    /// files that are limited to it.
    fn may_set_cookies(&self, target: &HttpUrl) -> bool {
        self.mode != Mode::SameOrigin || self.destination == Destination::Request
            || self.origin.is_some_and(|origin| origin.owns(target))
    }

    /// The type that a foreign file must have before its body is read, when
    /// the page gives up its credentials instead of asking for a grant.
    fn opaque_type(&self, crossed: bool) -> Option<OpaqueMime> {
        if !self.embedder.credentialless || self.mode != Mode::NoCors || !crossed { return None; }
        match self.destination {
            Destination::Script => Some(OpaqueMime::Script),
            Destination::Style => Some(OpaqueMime::Style),
            _ => None,
        }
    }
}

/// How far a request has come, and what that has cost it.
pub(super) struct Route<'a> {
    origin: Option<&'a Origin>,
    serialized: String,
    credentials: ScriptCredentials,
    /// Has been at another origin. Coming back does not change it.
    crossed: bool,
    /// One other origin has sent it to the next.
    tainted: bool,
    cookies: crate::cookies::NavigationContext<'a>,
    hops: Vec<HttpUrl>,
    limit: usize,
    received: std::cell::Cell<usize>,
}

impl<'a> Route<'a> {
    pub(super) fn new(
        origin: Option<&'a Origin>, credentials: ScriptCredentials,
        cookies: crate::cookies::NavigationContext<'a>, limit: usize,
    ) -> Result<Self, String> {
        let serialized = origin.map(Origin::to_string).unwrap_or_default();
        if serialized.len() > MAX_LINE_BYTES { return Err("CORS Origin exceeds the HTTP field limit.".into()); }
        Ok(Self { origin, serialized, credentials, crossed: false, tainted: false, cookies, hops: Vec::new(),
            limit, received: std::cell::Cell::new(0) })
    }

    /// The route of a file of a page.
    #[cfg(test)]
    pub(super) fn of_page(origin: &'a Origin, credentials: ScriptCredentials, limit: usize) -> Result<Self, String> {
        Self::new(Some(origin), credentials, crate::cookies::NavigationContext::new(Some(origin), None), limit)
    }

    pub(super) fn enter(&mut self, target: &HttpUrl) -> Result<(), String> {
        self.crossed |= self.origin.is_some_and(|origin| !origin.owns(target));
        self.hops.try_reserve(1).map_err(|_| "Cannot retain the addresses of a request.")?;
        self.hops.push(script_request::copy_url(target)?);
        Ok(())
    }

    pub(super) fn redirect(&mut self, from: &HttpUrl, to: &HttpUrl) {
        // From a page of A over B, the origin is still A. When B sends the
        // request on to a third one, or back, it is null.
        self.tainted |= self.origin.is_some_and(|origin| !origin.owns(from)) && !from.same_origin(to);
        self.cookies.redirect(from, to);
    }

    pub(super) fn crossed(&self) -> bool { self.crossed }

    /// The origin that a request to another one names.
    pub(super) fn request_origin(&self) -> Option<&str> {
        self.crossed.then_some(if self.tainted { "null" } else { self.serialized.as_str() })
    }

    pub(super) fn credentials_allowed(&self) -> bool {
        match self.credentials {
            ScriptCredentials::Omit => false,
            ScriptCredentials::SameOrigin => !self.crossed,
            ScriptCredentials::Include => true,
        }
    }

    pub(super) fn permits_wildcard(&self) -> bool { self.credentials != ScriptCredentials::Include }

    pub(super) fn same_site(&self, target: &HttpUrl) -> bool {
        self.credentials_allowed() && self.cookies.is_same_site(target)
    }

    /// https://fetch.spec.whatwg.org/#concept-cors-check
    pub(super) fn check_cors(&self, headers: &[(String, String)]) -> Result<(), String> {
        let Some(origin) = self.request_origin() else { return Ok(()); };
        let include = self.credentials == ScriptCredentials::Include;
        let allowed = one_header(headers, "access-control-allow-origin")?
            .ok_or("CORS response is missing Access-Control-Allow-Origin.")?;
        if allowed == "*" {
            if include { return Err("CORS wildcard origin is invalid with include credentials.".into()); }
            return Ok(());
        }
        if allowed != origin {
            return Err("CORS Access-Control-Allow-Origin does not match the serialized request origin.".into());
        }
        if include && one_header(headers, "access-control-allow-credentials")? != Some("true") {
            return Err("CORS include credentials require Access-Control-Allow-Credentials: true.".into());
        }
        Ok(())
    }

    pub(super) fn remaining_bytes(&self) -> usize { self.limit.saturating_sub(self.received.get()) }

    /// Called as soon as a body is there, before anything can refuse it.
    pub(super) fn received(&self, bytes: usize) -> Result<(), String> {
        let bytes = self.received.get().checked_add(bytes).ok_or("HTTP received-byte accounting overflow.")?;
        self.received.set(bytes);
        if bytes > self.limit { return Err("HTTP responses exceed their aggregate body allowance.".into()); }
        Ok(())
    }

    pub(super) fn failure(&self, message: String) -> Failure {
        Failure { message, received_bytes: self.received.get() }
    }
}

fn one_header<'a>(headers: &'a [(String, String)], name: &str) -> Result<Option<&'a str>, String> {
    let mut matching = headers.iter().filter(|(key, _)| key.eq_ignore_ascii_case(name));
    let value = matching.next().map(|(_, value)| value.as_str());
    if matching.next().is_some() { return Err("CORS response has duplicate access-control fields.".into()); }
    Ok(value)
}

/// What a page may see of a response.
/// https://fetch.spec.whatwg.org/#concept-response-type
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ResponseKind { #[default] Basic, Cors, Opaque, OpaqueRedirect }

pub(crate) enum ResponseUpdate<'a> {
    Headers(Response),
    Body(&'a [u8], usize),
}

/// Why there is no response, and what has been read all the same.
#[derive(Debug)]
pub(crate) struct Failure {
    pub message: String,
    /// Of complete decoded bodies.
    pub received_bytes: usize,
}

impl From<String> for Failure {
    fn from(message: String) -> Self { Self { message, received_bytes: 0 } }
}

impl From<Failure> for String {
    fn from(failure: Failure) -> Self { failure.message }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { formatter.write_str(&self.message) }
}

impl Pool<'_> {
    /// The response to a request, after at most five redirects.
    pub(crate) fn fetch(&self, mut fetch: Fetch<'_>) -> Result<Response, Failure> {
        let limits = BodyLimits::uniform(fetch.limit);
        limits.validate()?;
        let scripted = matches!(fetch.payload, Request::Script { .. });
        if fetch.payload.body().len() > if scripted { MAX_BODY_BYTES } else { MAX_FORM_BYTES } {
            return Err(Failure::from(if scripted { "Script request body exceeds the HTTP body policy." } else { FORM_TOO_LARGE }.to_owned()));
        }
        let cookies = if fetch.destination == Destination::Document {
            crate::cookies::NavigationContext::new(self.cookie_origin.as_ref(), self.cookie_context)
        } else {
            crate::cookies::NavigationContext::new(fetch.origin, None)
        };
        let mut route = Route::new(fetch.origin, fetch.credentials, cookies, fetch.limit)?;
        let mut events = Vec::new();
        let mut response = self.follow(&mut fetch, limits, &mut route, &mut events)
            .map_err(|error| route.failure(failure_with_activity(error, &events)))?;
        response.events = events;
        response.kind = match fetch.mode {
            _ if fetch.redirect == ScriptRedirect::Manual && is_redirect(response.status) => ResponseKind::OpaqueRedirect,
            Mode::NoCors if route.crossed() => ResponseKind::Opaque,
            Mode::Cors if route.crossed() => ResponseKind::Cors,
            _ => ResponseKind::Basic,
        };
        if fetch.destination == Destination::Style {
            let checked = if self.cancel.load(Ordering::Acquire) { Err("HTTP request cancelled.".into()) }
                else { stylesheet::check_response(&response, route.crossed()) };
            checked.map_err(|error| route.failure(failure_with_activity(error, &response.events)))?;
        }
        response.hops = route.hops;
        Ok(response)
    }

    fn follow(
        &self, fetch: &mut Fetch<'_>, limits: BodyLimits, route: &mut Route<'_>, events: &mut Vec<String>,
    ) -> Result<Response, String> {
        let (cancel, kind, origin) = (self.cancel, fetch.kind, fetch.origin);
        let document = fetch.destination == Destination::Document;
        let asks_for_cors = fetch.asks_for_cors();
        // An answer without CORS that a script may know nothing about.
        let hides_foreign = fetch.destination == Destination::Request && fetch.mode == Mode::NoCors;
        let document_origin = self.document_origin.as_ref().filter(|_| document);
        let blocked = |url: &HttpUrl, error: String| {
            self.network.blocked(&url.display(), kind, &error);
            error
        };
        let overall_deadline = self.new_overall_deadline()?;
        let mut current = match &self.hsts {
            Some(store) => store.transport_url(fetch.url, SystemTime::now(), Instant::now())?,
            None => fetch.url.clone(),
        };
        let mut outgoing = match fetch.payload {
            Request::Script { request, origin, origin_header } => Request::Script {
                request: request.try_copy()?,
                origin: origin.clone(),
                origin_header: *origin_header,
            },
            other => other.clone(),
        };
        let mut fragment = None;
        let mut visited = HashSet::new();
        let mut fetch_site = FetchSite::SameOrigin;
        for redirects in 0..=MAX_REDIRECTS {
            check(cancel, Deadline { hard: overall_deadline, script: self.script_timeout })?;
            if let Some(store) = &self.hsts {
                current = store.transport_url(&current, SystemTime::now(), Instant::now())?;
            }
            // Renew only for the next admitted redirect hop. Pool checkout and
            // the existing stale-GET retry share this same clipped deadline.
            let hard = Instant::now()
                .checked_add(self.hop_timeout)
                .ok_or("HTTP hop deadline is out of range.")?
                .min(overall_deadline);
            let deadline = Deadline { hard, script: self.script_timeout };
            check(cancel, deadline)?;
            if bad_http_port(current.port) {
                return Err(blocked(&current, "HTTP(S) request to a blocked service port was refused.".into()));
            }
            // Every address is checked before DNS, connecting or sending
            // bytes. Where the user goes is not limited by a page.
            if origin.is_some() || document_origin.is_some() {
                self.check_resource(&current).map_err(|error| blocked(&current, error))?;
            }
            if let Some(guard) = self.document_filter.filter(|_| document) {
                guard(&current).map_err(|error| blocked(&current, error))?;
            }
            fetch.admits(&current).map_err(|error| blocked(&current, error))?;
            if let Some(guard) = fetch.guard {
                guard(&current).map_err(|error| blocked(&current, error))?;
            }
            if fetch.mode == Mode::SameOrigin && origin.is_some_and(|origin| !origin.came_from(&current)) {
                self.network.blocked(&current.display(), kind, "Cross-origin resource redirect blocked.");
                return Err("Cross-origin resource navigation or redirect was blocked.".into());
            }
            fetch.check_scheme(&current).map_err(|error| blocked(&current, error))?;
            if document_origin.is_some_and(|origin| !origin.owns(&current)) {
                self.network.blocked(&current.display(), kind, "Cross-origin script navigation redirect blocked.");
                return Err("Cross-origin script navigation or redirect was blocked.".into());
            }
            route.enter(&current)?;

            let mut request = request(&current, &outgoing, fetch.cache)?;
            if document {
                append_document_fetch_metadata(&mut request, &current, &self.navigation_initiator, &mut fetch_site)?;
            } else if let Some((destination, origin)) = fetch.destination.name().zip(origin) {
                append_resource_fetch_metadata(&mut request, &current, origin, fetch.mode.name(), destination, &mut fetch_site)?;
            }
            if let Some(referrer) = &mut fetch.referrer {
                referrer.append(&current, &mut request)?;
            }
            if let Some(origin) = route.request_origin().filter(|_| asks_for_cors) {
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
            if !visited.insert((script_request::copy_text(outgoing.method())?, address)) {
                return Err("HTTP redirect loop detected.".into());
            }
            if let (true, Request::Script { request, origin, .. }) = (asks_for_cors, &outgoing) {
                self.preflight_script_hop(&current, request, origin, route, fetch.force_preflight, deadline, events, &mut fetch_site)?;
                check(cancel, deadline)?;
            }
            events.push(format!("{} {}", outgoing.trace_method(), redacted_activity_url(&current)?));

            // A visit has the partition of each address that it reaches.
            // Files keep that of the page across redirects.
            // Freeze the clear generation before constructing/sending this hop.
            let credentials = route.credentials_allowed();
            let cookie_same_site = route.same_site(&current);
            let cookie_clear_generation = self.cookies.as_deref()
                .map(crate::cookies::Session::clear_generation).transpose()?;
            let cookie_access = if document { crate::cookies::Access::own(&current) }
                else { crate::cookies::Access::new(origin, &current) };
            if let Some(cookies) = self.cookies.as_ref().filter(|_| credentials) {
                let value = cookies.request_header_with_access(&current, cookie_access, cookie_same_site, document && !outgoing.is_post());
                if !value.is_empty() {
                    append_request_field(&mut request, "Cookie", &value)?;
                    events.push("Session Cookie header sent; values omitted from this report.".into());
                }
            }
            if matches!(outgoing, Request::FormPost { .. }) {
                events.push(format!("FORM BODY: {} bytes; values omitted from this report.", outgoing.body().len()));
            }
            let can_store = credentials && fetch.may_set_cookies(&current);
            let cookie_store = self.cookies.as_deref().filter(|_| can_store);
            let mut cookie_counts = None;
            let opaque = hides_foreign && route.crossed();
            let mut observer = fetch.on_response.take();
            let (observed, body_sent) = (observer.is_some(), fetch.body_sent.take());
            let mut body_admitted = false;
            let mut on_response = |update: ResponseRead<'_>| {
                let Some(observe) = observer.as_deref_mut() else { return; };
                let (status, status_text, headers) = match update {
                    ResponseRead::Headers { status, text, fields } => (status, text, fields),
                    ResponseRead::Body(bytes, capacity) => {
                        if body_admitted {
                            if let Some(terminal_bytes) = capacity.checked_add(fragment.as_ref().map_or(0, String::capacity)) {
                                observe(ResponseUpdate::Body(bytes, terminal_bytes));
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
                if asks_for_cors && route.check_cors(headers).is_err() || fetch.check_embedding(&current, headers).is_err() {
                    return;
                }
                let snapshot = || -> Result<Response, String> {
                    Ok(Response {
                        document_timing: None,
                        url: script_request::copy_url(&current)?,
                        redirected: !opaque && redirects != 0,
                        kind: if opaque { ResponseKind::Opaque } else if route.crossed() { ResponseKind::Cors } else { ResponseKind::Basic },
                        hops: Vec::new(),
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
                    observe(ResponseUpdate::Headers(response));
                }
            };
            let hsts_clear_generation = self.hsts.as_ref().map(|store| store.clear_generation());
            let (message, protocol) = self.exchange(Exchange {
                url: &current,
                party: if document { Party::Visit } else { Party::Document { origin, credentials } },
                outgoing: &outgoing,
                head: &request,
                limits: limits.capped(route.remaining_bytes()),
                deadline,
                keep_connection: fetch.keep_connection,
                kind,
                document,
                image: origin.filter(|_| fetch.destination == Destination::Image)
                    .map(|origin| (origin, (fetch.mode == Mode::NoCors).then_some(fetch.embedder.require_corp))),
                opaque_mime: fetch.opaque_type(route.crossed()),
                head_only: false,
                redirect: fetch.redirect,
                route: Some(route),
            }, events, observed.then_some(&mut on_response), body_sent)?;
            fetch.on_response = observer;
            if let (Some(store), Some(generation)) = (&self.hsts, hsts_clear_generation) {
                if store.observe_at_generation(&current, &message.headers,
                    SystemTime::now(), Instant::now(), generation).is_err() {
                    events.push("Transport-security state could not be saved; later insecure requests will be blocked until recovery.".into());
                }
            }
            events.push(if message.redirect_body_skipped {
                format!("HTTP framing: {}; redirect body intentionally skipped.", message.framing.description())
            } else {
                format!("HTTP framing: {}; {} encoded body bytes received.", message.framing.description(), message.encoded_bytes)
            });
            let (accepted, declined) = cookie_counts.unwrap_or_else(|| store_response_cookies(
                cookie_store, &current, cookie_access, document || cookie_same_site,
                cookie_clear_generation, &message.headers,
            ))?;
            if accepted + declined > 0 {
                events.push(format!("Set-Cookie headers: {accepted} processed by the bounded session store; {declined} declined. Cookie values are omitted from this report."));
            }
            // A server sets its cookies also when the page may not use the
            // answer.
            fetch.check_embedding(&current, &message.headers)?;
            if asks_for_cors { route.check_cors(&message.headers)?; }
            if is_redirect(message.status) && fetch.redirect == ScriptRedirect::Error {
                return Err("Fetch rejected a redirect response.".into());
            }
            if is_redirect(message.status) && fetch.redirect == ScriptRedirect::Follow {
                if let Some(location) = unique_header(&message.headers, "location")? {
                    if redirects == MAX_REDIRECTS {
                        return Err("HTTP redirect limit reached (5).".into());
                    }
                    let (mut next, next_fragment) = current.resolve(location)?;
                    if fetch.upgrade_insecure && !next.secure {
                        next.secure = true;
                        if next.port == 80 { next.port = 443; }
                    }
                    let next = match &self.hsts {
                        Some(store) => store.transport_url(&next, SystemTime::now(), Instant::now())?,
                        None => next,
                    };
                    let was_post = outgoing.is_post();
                    outgoing.redirect(message.status, &current, &next)?;
                    if let Some(referrer) = &mut fetch.referrer {
                        referrer.redirect(&message.headers);
                    }
                    if next_fragment.is_some() {
                        fragment = next_fragment;
                    }
                    events.push(format!("HTTP {} redirect to {}", message.status, redacted_activity_url(&next)?));
                    if was_post && !outgoing.is_post() {
                        events.push("Redirect changes POST to GET; form body and content headers discarded.".into());
                    }
                    route.redirect(&current, &next);
                    current = next;
                    continue;
                }
            }
            if !message.codings.is_empty() {
                let names = message.codings.iter().map(|coding| coding.name()).collect::<Vec<_>>().join(", ");
                events.push(format!("HTTP Content-Encoding: {names}; {} encoded bytes -> {} decoded bytes",
                    message.encoded_bytes, message.body.len()));
            }
            events.push(format!("HTTP {}: {} body bytes", message.status, message.body.len()));
            return Ok(Response {
                document_timing: message.document_timing,
                redirected: redirects != 0,
                kind: ResponseKind::Basic,
                hops: Vec::new(),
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
                events: Vec::new(),
            });
        }
        Err("HTTP redirect limit reached.".into())
    }
}

#[cfg(test)]
#[path = "http_fetch_tests.rs"]
mod tests;
