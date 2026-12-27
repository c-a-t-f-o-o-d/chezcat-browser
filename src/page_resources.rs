//! The resources of an opened document. The page side finds them in the tree,
//! asks for their bytes in document order and decodes them.
use super::page_port::{Fetched, Port, ResourceKind, WantedImage, WantedText};
use super::*;

// Reuse belongs to one document load. It never survives reload or navigation.
// Images share their immutable pixels; CSS is still attached in document order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum ResourceAddress {
    Web(crate::url::HttpUrl),
    File(std::path::PathBuf),
    Data([u8; 32]),
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct ResourceKey {
    pub(super) kind: &'static str,
    pub(super) address: ResourceAddress,
}
impl ResourceKey {
    fn payload_bytes(&self) -> usize {
        match &self.address {
            ResourceAddress::Web(url) => url.host.capacity().saturating_add(url.path.capacity())
                .saturating_add(url.query.as_ref().map_or(0, String::capacity)),
            ResourceAddress::File(path) => path.capacity(),
            ResourceAddress::Data(_) => 0,
        }
    }
    fn new(kind: &'static str, location: &Location) -> Option<Self> {
        let address = if let Some(url) = &location.url {
            ResourceAddress::Web(url.clone())
        } else {
            ResourceAddress::File(location.path.clone()?)
        };
        Some(Self { kind, address })
    }
}
#[derive(Clone)]
pub(super) enum ResourceOutcome {
    Css(String, Location, Vec<crate::url::HttpUrl>),
    Image(Arc<Bitmap>, Option<Arc<Animation>>),
    Failed(String),
}

/// What the resources of a page have used so far.
pub(super) struct LoadStats {
    pub(super) started: Instant,
    pub(super) document_ready: Duration,
    pub(super) reused: usize,
    pub(super) reused_failures: usize,
    resource_messages: usize,
    pub(super) omitted_messages: usize,
    pub(super) network_bytes: usize,
    /// Async scripts load at the same time, so the network side counts.
    pub(super) shared_budget: bool,
    pub(super) attempts: usize,
    pub(super) skipped: usize,
}
impl LoadStats {
    pub(super) fn new(started: Instant) -> Self {
        Self {
            started,
            document_ready: started.elapsed(),
            reused: 0,
            reused_failures: 0,
            resource_messages: 0,
            omitted_messages: 0,
            network_bytes: 0,
            shared_budget: false,
            attempts: 0,
            skipped: 0,
        }
    }
    pub(super) fn begin_attempt(&mut self, network: bool) -> Result<(), String> {
        if network && self.started.elapsed() > Duration::from_secs(45) {
            return Err("Page resource time budget reached (45 seconds).".to_owned());
        }
        self.attempts = self.attempts.checked_add(1).ok_or("Resource attempt counter overflow.")?;
        Ok(())
    }
    pub(super) fn remaining_bytes(&self) -> usize {
        (256 * 1024 * 1024usize).saturating_sub(self.network_bytes)
    }
    fn record(
        &mut self,
        kind: &str,
        label: &str,
        reused: bool,
        result: Result<String, String>,
        events: &mut Vec<String>,
    ) {
        if result.is_err() {
            self.skipped += 1;
        }
        // Bounds are shared by critical resources and later image deliveries.
        if self.resource_messages < 128 && (!reused || self.reused <= 24) {
            self.resource_messages += 1;
            events.push(match result {
                Ok(message) => format!("{kind} {label}: {message}"),
                Err(error) => format!("{kind} {label}: SKIPPED - {error}"),
            });
        } else {
            self.omitted_messages += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn load_critical_resources(
    loaded: &mut Loaded,
    stats: &mut LoadStats,
    cancel: &AtomicBool,
    port: &Port,
    mode: http::FetchMode,
    capacity: crate::javascript::limits::Capacities,
    stylesheet_limits: css::StylesheetLimits,
    allow_parser_async: bool,
) -> Result<(), String> {
    loaded.document.stylesheet_limits=stylesheet_limits;
    loaded.document.scripting_enabled=loaded.scripting_blocked.is_none();
    let inert = inert_nodes(&loaded.document, loaded.scripting_blocked.is_none());
    let script_inert = inert_nodes(&loaded.document, true);
    let mut cache = HashMap::<(ResourceKey, http::StylesheetMode, Option<String>, &'static str), ResourceOutcome>::new();
    let mut style_bases = HashMap::<usize, Location>::new();
    let mut css_usage=css::StylesheetUsage::default();
    let mut script_bytes=loaded.scripts.iter().map(|script|script.source.len()).sum::<usize>();
    let mut script_payload=loaded.scripts.iter().map(Script::payload_bytes).sum::<usize>();
    let mut module_urls = std::collections::HashSet::new();
    let order = css::document_order(&loaded.document);
    let referrer_policies = parser_referrer_policies(&loaded.document, &order, &inert, cancel)?;
    for node in order {
        let item=&loaded.document.nodes[node];
        check_cancel(cancel)?;
        if inert[node] {
            continue;
        }
        let tag = html::resource_name(item);
        if tag == "style" {
            let later = allow_parser_async && loaded.location.url.is_some() && loaded.scripting_blocked.is_none();
            load_style_block(loaded, node, stylesheet_limits, &mut css_usage, later.then_some(mode), stats, cancel, port)?;
            continue;
        }
        let kind = if tag == "link"
            && loaded.document.attr(node, "rel").is_some_and(|value| {
                value
                    .split_ascii_whitespace()
                    .any(|rel| rel.eq_ignore_ascii_case("stylesheet"))
            }) {
            "CSS"
        } else if tag == "script" && !script_inert[node] && loaded.document.nodes.cut_script() != Some(node) {
            "SCRIPT"
        } else {
            continue;
        };
        let resource = if kind == "CSS" { ResourceKind::Stylesheet } else { ResourceKind::Script };
        let foreign_script = item.namespace == html::Namespace::Svg;
        let reference = if kind == "CSS" { loaded.document.attr(node, "href") } else { script_address(&loaded.document, node) };
        if reference.is_none() && (kind == "CSS" || !has_script_text(&loaded.document, node)) {
            continue;
        }
        let target = reference.unwrap_or("");
        // An inline data block belongs to the DOM. It has no fetch or
        // execution attempt, even when scripting is disabled.
        if kind == "SCRIPT" && reference.is_none() && item.namespace == html::Namespace::Html
            && loaded.document.attr(node, "type").is_some_and(inline_data_type)
        {
            let label = format!("inline node {node}");
            stats.record("SCRIPT", &label, false, Ok("inert data block".into()), &mut loaded.events);
            continue;
        }
        let module = kind == "SCRIPT" && script_kind(&loaded.document, node) == ScriptKind::Module;
        // The scripts of a drawing run in order, whatever this attribute says.
        let parser_async = kind == "SCRIPT" && !module && !foreign_script && reference.is_some() && loaded.document.attr(node, "async").is_some();
        let allow_async = allow_parser_async && item.namespace == html::Namespace::Html && loaded.location.url.is_some();
        // The page asks for these itself and waits for each at its place, so
        // it can show the markup before them.
        let handed_over = kind == "SCRIPT" && !module && reference.is_some() && !parser_async && allow_async;
        // Style sheets too. Each holds back the scripts after it, and those of
        // the head hold back the picture of the page.
        let later_sheet = kind == "CSS" && allow_async && loaded.scripting_blocked.is_none();
        let label: String = if kind == "SCRIPT" && reference.is_none() {
            format!("inline node {node}")
        } else {
            target.chars().take(220).collect()
        };
        let mut attempted_key = None;
        let mut stylesheet_hops = Vec::new();
        let mut was_reused = false;
        let mut parser_script_failure = None;
        let mut policy_refused = false;
        let mut sheet_scheduled = false;
        let trace_address = reference
            .and_then(|target| navigation::resolve(target, &loaded.base).ok())
            .and_then(|location| location.url)
            .map(|url| url.display());
        let mut trace_attempted = false;
        let before_source = loaded.scripts.len();
        let mut result = (|| -> Result<String, String> {
            let script_limit = capacity.source_bytes.min(capacity.retained_source.saturating_sub(script_bytes));
            let integrity = if reference.is_some() {
                crate::subresource_integrity::declaration(loaded.document.attr(node, "integrity"))
            } else {
                None
            };
            if kind == "SCRIPT" {
                if let Some(reason) = &loaded.scripting_blocked {
                    return Err(reason.clone());
                }
                if module {
                    if reference.is_none() || loaded.location.url.is_none()
                        || item.namespace != html::Namespace::Html || loaded.document.attr(node, "async").is_some()
                    {
                        return Err("Only deferred external HTML modules on web pages are supported.".into());
                    }
                    parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition {
                        before_source: loaded.scripts.len(),
                    });
                } else {
                    check_script(&loaded.document, node)?;
                }
                if integrity.is_some() && loaded.location.url.is_none() {
                    return Err(crate::subresource_integrity::INELIGIBLE.to_owned());
                }
                if parser_async && !allow_async {
                    return Err("Async external scripts require a browser network document.".to_owned());
                }
                #[cfg(test)]
                if capacity.test_loader_program_count.is_some_and(|limit|loaded.scripts.len()>=limit){return Err(format!("Script count limit reached ({}).",capacity.test_loader_program_count.unwrap()));}
                if script_bytes >= capacity.retained_source {
                    return Err(format!("Script source budget is full ({} MiB).", capacity.retained_source / (1024 * 1024)));
                }
                if reference.is_none() {
                    stats.begin_attempt(loaded.location.url.is_some())?;
                    let source = script_text(&loaded.document, node, script_bytes, capacity, String::new())?;
                    loaded
                        .csp
                        .allows_inline(node, csp::nonce(&loaded.document, node), &source)?;
                    check_classic_script_event(&loaded.document, node)?;
                    let bytes=source.len();
                    let limit = script_storage_after_parser_records(&loaded.document, capacity.script_storage_bytes);
                    retain_script(&mut loaded.scripts,&mut script_payload,Script{node,source,label:ScriptLabel::parser_inline(label.clone())},limit)?;
                    script_bytes+=bytes;
                    return Ok("queued classic script after document parsing".to_owned());
                }
                if !module { check_classic_script_event(&loaded.document, node)?; }
            }
            if target.trim().is_empty() {
                if kind == "SCRIPT" && target.is_empty() {
                    parser_script_failure = Some(html::ParserScriptFailureDelivery::PreparationTask);
                }
                return Err("Empty resource reference.".to_owned());
            }
            if kind == "CSS" {
                // The page also loads the sheets for other media. A script can
                // make them apply. One for another size of the window is loaded
                // here too, because the size can change.
                if !later_sheet && !css::media_can_match(loaded.document.attr(node, "media").unwrap_or("")) {
                    return Err("Stylesheet media is inactive or unsupported.".to_owned());
                }
                if loaded.document.attr(node, "rel").is_some_and(|value| {
                    value
                        .split_ascii_whitespace()
                        .any(|rel| rel.eq_ignore_ascii_case("alternate"))
                }) {
                    return Err("Alternate stylesheets are not enabled.".to_owned());
                }
                if integrity.is_some() && loaded.location.url.is_none() {
                    return Err(crate::subresource_integrity::INELIGIBLE.to_owned());
                }
                // The page checks the policy too, and its element hears of a
                // refusal.
                if later_sheet {
                    sheet_scheduled = true;
                    return Ok("scheduled stylesheet".to_owned());
                }
                if css_usage.bytes >= stylesheet_limits.document_bytes {
                    return Err("Stylesheet document byte allowance is full.".to_owned());
                }
            }
            let resolved = match navigation::resolve(target, &loaded.base) {
                Ok(resolved) => resolved,
                Err(error) => {
                    // A network base uses URL parsing only. The local resolver
                    // also checks filesystem authority and existence.
                    if kind == "SCRIPT" && loaded.base.url.is_some() {
                        parser_script_failure = Some(html::ParserScriptFailureDelivery::PreparationTask);
                    }
                    return Err(error);
                }
            };
            let resolved = loaded.csp.upgrade_resource(node, &resolved)?;
            let mut cors_mode = http::CorsSettingsMode::from_attribute(loaded.document.attr(node, "crossorigin"));
            if module {
                if cors_mode == http::CorsSettingsMode::NoCors {
                    cors_mode = http::CorsSettingsMode::Anonymous;
                }
                if resolved.fragment.is_some() {
                    return Err("Module URLs with fragments are not supported.".into());
                }
            }
            let network_classic = kind == "SCRIPT"
                && loaded.location.url.is_some()
                && resolved.url.is_some();
            let mut record_policy_refusal = |_: &String| {
                policy_refused = network_classic;
            };
            if kind == "SCRIPT" && cors_mode != http::CorsSettingsMode::NoCors {
                let origin = loaded.csp.web_origin(&loaded.location)
                    .ok_or("CORS-mode scripts require an HTTP(S) document origin.")?;
                let target = resolved.url.as_ref()
                    .ok_or("CORS-mode scripts require an HTTP(S) resource URL.")?;
                http::check_classic_script_origin(&origin, target).inspect_err(&mut record_policy_refusal)?;
            }
            // Per-element CSP must precede reuse too: a previous nonce does
            // not authorize another LINK node referencing the same URL.
            if kind == "CSS" {
                loaded.csp.allows_external_style_redirected_with_mode(
                    node,
                    csp::nonce(&loaded.document, node),
                    &resolved,
                    false,
                    cors_mode,
                )?;
            }
            if let Some(url) = &resolved.url {
                port.check(url).inspect_err(&mut record_policy_refusal)?;
                if kind == "CSS" {
                    let origin = loaded.csp.web_origin(&loaded.location).ok_or("Local pages do not automatically fetch network resources. Follow a web link explicitly first.")?;
                    http::check_stylesheet_request(&origin, url)?;
                }
            }
            let css_environment = stylesheet_encoding::environment(&loaded.document, node);
            // The parser cache contains decoded CSS rather than response bytes.
            // An integrity declaration requires verification for this element.
            let key = (kind == "CSS" && integrity.is_none())
                .then(|| ResourceKey::new(kind, &resolved))
                .flatten()
                .map(|key| (key, cors_mode, csp::nonce(&loaded.document, node).map(str::to_owned), css_environment.name()));
            if let Some(outcome) = key.as_ref().and_then(|key| cache.get(key)).cloned() {
                // A cached redirect chain belongs to this element's complete
                // authorization, not just its URL or a previous owner's nonce.
                if let ResourceOutcome::Css(_, _, hops) = &outcome {
                    for (hop_index, target) in hops.iter().enumerate() {
                        check_cancel(cancel)?;
                        let origin = loaded.csp.web_origin(&loaded.location).ok_or("Cached network stylesheet has no document origin.")?;
                        http::check_stylesheet_request(&origin, target)?;
                        port.check(target)?;
                        loaded.csp.allows_external_style_redirected_with_mode(node, csp::nonce(&loaded.document, node), &Location {
                            url: Some(target.clone()), path: None, root: None, fragment: None,
                        }, hop_index > 0, cors_mode)?;
                    }
                }
                was_reused = true;
                if let Some(address) = &trace_address {
                    port.reused(address, resource, matches!(outcome, ResourceOutcome::Failed(_)));
                }
                stats.reused += 1;
                return match outcome {
                    ResourceOutcome::Css(source, base, _) => {
                        css_usage=stylesheet_limits.accept(&source,css_usage)?;
                        loaded.styles.insert(node, source);
                        style_bases.insert(node, base);
                        Ok("reused stylesheet from this document load".to_owned())
                    }
                    ResourceOutcome::Failed(error) => {
                        stats.reused_failures += 1;
                        Err(format!(
                            "earlier attempt in this document load failed: {error}"
                        ))
                    }
                    ResourceOutcome::Image(..) => unreachable!("CSS cache only"),
                };
            }
            stats.begin_attempt(loaded.location.url.is_some())?;
            attempted_key = key;
            if kind == "SCRIPT" {
                loaded
                    .csp
                    .allows_script_request_redirected_with_mode(
                        node, csp::nonce(&loaded.document, node), &resolved,
                        csp::ScriptInsertion::Parser, false, cors_mode)
                    .inspect_err(&mut record_policy_refusal)?;
            }
            let (bytes, encoding, resolved_location, muted_errors) = if let Some(url) = &resolved.url {
                let origin = loaded.csp.web_origin(&loaded.location).ok_or("Local pages do not automatically fetch network resources. Follow a web link explicitly first.")?;
                if module {
                    // Only direct, same-origin requests are supported. Check
                    // each element's CSP and request rules before any reuse.
                    if !origin.owns(url) {
                        return Err("External modules must stay on the document origin.".into());
                    }
                    let key = url.display();
                    if module_urls.contains(&key) {
                        if integrity.is_some() {
                            return Err("Cannot revalidate module integrity without the original response bytes.".into());
                        }
                        let limit = script_storage_after_parser_records(&loaded.document, capacity.script_storage_bytes);
                        let mut label = ScriptLabel::network(url, false);
                        label.module = true;
                        retain_script(&mut loaded.scripts, &mut script_payload, Script {
                            node, label, source: String::new(),
                        }, limit)?;
                        was_reused = true;
                        stats.reused += 1;
                        port.reused(&key, resource, false);
                        return Ok("reused a deferred module from this document".into());
                    }
                    module_urls.try_reserve(1).map_err(|_| "Could not reserve module URL storage.")?;
                } else if kind == "SCRIPT" {
                    http::check_classic_script_origin(&origin, url).inspect_err(&mut record_policy_refusal)?;
                } else {
                    http::check_stylesheet_request(&origin, url)?;
                }
                let remaining = stats.remaining_bytes();
                if remaining == 0 {
                    return Err("Page resource download budget is full (256 MiB).".to_owned());
                }
                if parser_async {
                    return Ok("scheduled parser async classic script".to_owned());
                }
                if handed_over {
                    return Ok("scheduled classic script".to_owned());
                }
                port.progress(format!("Loading {kind} {label}"));
                let limit = if kind == "CSS" {
                    stylesheet_limits.sheet_bytes
                } else {
                    capacity.source_bytes
                };
                trace_attempted = true;
                let wanted = WantedText {
                    url: url.clone(),
                    node,
                    nonce: csp::nonce(&loaded.document, node).map(str::to_owned),
                    cors: cors_mode,
                    limit: limit.min(remaining),
                    direct: module,
                };
                let fetched = if kind == "SCRIPT" {
                    parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition {
                        before_source: loaded.scripts.len(),
                    });
                    port.script(wanted)
                } else {
                    port.stylesheet(wanted)
                };
                // A refused response still used the page allowance.
                stats.network_bytes = stats.network_bytes.saturating_add(match &fetched {
                    Ok(fetched) => fetched.received_bytes,
                    Err(refused) => refused.received_bytes,
                });
                let response = fetched.map_err(|refused| refused.message)?;
                let muted_errors = (kind == "SCRIPT").then_some(response.muted_errors);
                let integrity_eligible = response.integrity_eligible;
                stylesheet_hops = response.hops;
                let final_location = Location {
                    url: Some(response.url),
                    path: None,
                    root: None,
                    fragment: None,
                };
                let encoding = http::response_content_type(&response.headers).unwrap_or("").to_owned();
                loaded.events.extend(response.events);
                if response.status < 200 || response.status >= 300 {
                    return Err(format!("HTTP {}", response.status));
                }
                if kind == "CSS"
                    && !media_type(&encoding).is_empty()
                    && media_type(&encoding) != "text/css"
                {
                    return Err(format!(
                        "Stylesheet has unsupported media type {}",
                        media_type(&encoding)
                    ));
                }
                if kind == "SCRIPT" {
                    check_script_type(&response.headers, cors_mode == http::CorsSettingsMode::NoCors
                        && loaded.csp.uses_credentialless_resources() && muted_errors == Some(true))?;
                }
                if let Some(metadata) = integrity {
                    crate::subresource_integrity::verify(
                        metadata, integrity_eligible, &response.body, &|| check_cancel(cancel),
                    )?;
                }
                (response.body, encoding, final_location, muted_errors)
            } else {
                if loaded.location.url.is_some() {
                    return Err("A web document cannot load local files.".to_owned());
                }
                let limit = if kind == "CSS" {
                    stylesheet_limits.sheet_bytes
                } else {
                    capacity.source_bytes
                };
                if kind == "SCRIPT" {
                    parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition {
                        before_source: loaded.scripts.len(),
                    });
                }
                (
                    port.file(&resolved, limit)?,
                    String::new(),
                    resolved.clone(),
                    None,
                )
            };
            check_cancel(cancel)?;
            let resolved_name = resolved_location.display();
            if kind == "CSS" {
                let output_limit = stylesheet_limits.sheet_bytes.min(stylesheet_limits.document_bytes.saturating_sub(css_usage.bytes));
                let mut source = stylesheet_encoding::decode(&bytes, &encoding, Some(css_environment), output_limit, &|| check_cancel(cancel))?;
                let main = css::imports::Sheet {
                    source: source.clone(), base: resolved_location.clone(),
                    encoding: crate::text_codec::Encoding::of_stylesheet(&bytes, &encoding, Some(css_environment))?,
                };
                let mut events = Vec::new();
                let mut told = Vec::new();
                let whole = css::imports::whole(main, output_limit, &mut |wanted, limit| {
                    let mut sheets = Vec::new();
                    for wanted in wanted {
                        check_cancel(cancel)?;
                        sheets.push(import_stylesheet((&loaded.csp, &loaded.location), node, wanted, limit, stats, &mut events, cancel, port));
                    }
                    Ok(sheets)
                }, &mut told)?;
                loaded.events.extend(events);
                loaded.events.extend(told);
                if let Some(whole) = whole {
                    source = whole;
                    // Another link asks the policy for each import itself.
                    attempted_key = None;
                }
                css_usage=stylesheet_limits.accept(&source,css_usage)?;
                loaded.styles.insert(node, source);
                style_bases.insert(node, resolved_location);
                Ok(format!("loaded {resolved_name}"))
            } else {
                let source = if module {
                    // A legacy document encoding or Content-Type charset must
                    // never change module source interpretation.
                    decode_module(&bytes, script_limit, &|| check_cancel(cancel))?
                } else {
                    decode_script(&bytes, &encoding, script_fallback(&loaded.document, node), script_limit, &|| check_cancel(cancel))?
                };
                let bytes=source.len();
                let limit = script_storage_after_parser_records(&loaded.document, capacity.script_storage_bytes);
                let mut label = match (muted_errors, resolved_location.url.as_ref()) {
                    (Some(muted), Some(url)) => ScriptLabel::network(url, muted),
                    _ => resolved_name.clone().into(),
                };
                label.module = module;
                retain_script(&mut loaded.scripts,&mut script_payload,Script{node,source,label},limit)?;
                script_bytes+=bytes;
                if module { module_urls.insert(resolved_name.clone()); }
                let kind = if module { "deferred module" } else { "classic script" };
                Ok(format!("queued {kind} after document parsing: {resolved_name}"))
            }
        })();
        if sheet_scheduled {
            if let Err(error) = retain_parser_sheet(&mut loaded.document, node, mode, stats.started) { result = Err(error); }
        }
        let meta_referrer_policy = referrer_policies.get(node).copied().flatten();
        if let Some(source) = loaded.scripts.get_mut(before_source) {
            source.label.meta_referrer_policy = meta_referrer_policy;
        }
        if parser_async && (result.is_ok() || policy_refused) || handed_over && result.is_ok() {
            check_cancel(cancel)?;
            let turn = handed_over.then(|| ParserTurn {
                before_source: loaded.scripts.len(), before_failure: loaded.document.parser_script_failures.len(), meta_referrer_policy,
            });
            let entry = ParserAsyncScript { node, policy_refused, turn };
            if let Err(error) = retain_parser_async_script(loaded, entry, script_payload, capacity.script_storage_bytes, mode, stats.started) {
                match &mut result {
                    Ok(_) => {
                        if handed_over {
                            parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition { before_source: loaded.scripts.len() });
                        }
                        result = Err(error);
                    }
                    Err(reason) => {
                        reason.push(' ');
                        reason.push_str(&error);
                    }
                }
            }
        } else if policy_refused {
            parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition {
                before_source: loaded.scripts.len(),
            });
        }
        if let (Some(delivery), Err(reason)) = (parser_script_failure, &mut result) {
            check_cancel(cancel)?;
            let failure = html::ParserScriptFailure { node, delivery, meta_referrer_policy };
            if let Err(error) = retain_parser_script_failure(loaded, failure, script_payload, capacity.script_storage_bytes) {
                reason.push(' ');
                reason.push_str(&error);
            }
        }
        if !trace_attempted && !was_reused {
            if let (Some(address), Err(error)) = (&trace_address, &result) {
                port.blocked(address, resource, error);
            }
        }
        if let Some(key) = attempted_key {
            let outcome = match &result {
                Err(error) => ResourceOutcome::Failed(error.clone()),
                Ok(_) => {
                    ResourceOutcome::Css(loaded.styles[&node].clone(), style_bases[&node].clone(), stylesheet_hops)
                }
            };
            cache.insert(key, outcome);
        }
        stats.record(kind, &label, was_reused, result, &mut loaded.events);
    }
    loaded.document.meta_referrer_policy = referrer_policies.last().copied().flatten();
    load_fonts(loaded, &style_bases, stats, cancel, port, allow_parser_async)?;
    loaded.style_bases = style_bases;
    Ok(())
}

/// The policy that a `meta` element declares.
/// The rules of a style element, and the sheets that it imports. A page that
/// runs scripts asks for them itself, in the way of its links.
/// https://html.spec.whatwg.org/multipage/semantics.html#update-a-style-block
#[allow(clippy::too_many_arguments)]
fn load_style_block(
    loaded: &mut Loaded, node: usize, limits: css::StylesheetLimits, usage: &mut css::StylesheetUsage,
    later: Option<http::FetchMode>, stats: &mut LoadStats, cancel: &AtomicBool, port: &Port,
) -> Result<(), String> {
    let source = match css::inline_stylesheet(&loaded.document, node) {
        Ok(source) => source,
        Err(error) => { loaded.events.push(format!("CSS node {node}: {error}")); return Ok(()); }
    };
    let refused = if css::is_style_block(&loaded.document, node) {
        loaded.csp.allows_inline_style(node, csp::nonce(&loaded.document, node), &source).err()
    } else {
        Some(String::new())
    };
    if let Some(reason) = refused {
        if !reason.is_empty() { loaded.events.push(format!("CSS node {node}: {reason}")); }
        loaded.document.withheld_inline_styles.insert(node);
        return Ok(());
    }
    let applies = css::media_query_list_matches(loaded.document.attr(node, "media").unwrap_or(""), loaded.document.media_environment);
    let before = *usage;
    if applies {
        match limits.accept(&source, before) {
            Ok(next) => *usage = next,
            Err(error) => { loaded.events.push(format!("CSS node {node}: {error}")); return Ok(()); }
        }
    }
    if !css::imports::any(&source) { return Ok(()); }
    if let Some(mode) = later {
        if let Err(error) = retain_parser_sheet(&mut loaded.document, node, mode, stats.started) { loaded.events.push(format!("CSS node {node}: {error}")); }
        return Ok(());
    }
    let limit = limits.sheet_bytes.min(limits.document_bytes.saturating_sub(before.bytes));
    let main = css::imports::Sheet { source, base: loaded.base.clone(), encoding: loaded.document.encoding };
    let (mut events, mut told) = (Vec::new(), Vec::new());
    let whole = css::imports::whole(main, limit, &mut |wanted, limit| {
        let mut sheets = Vec::new();
        for wanted in wanted {
            check_cancel(cancel)?;
            sheets.push(import_stylesheet((&loaded.csp, &loaded.location), node, wanted, limit, stats, &mut events, cancel, port));
        }
        Ok(sheets)
    }, &mut told);
    loaded.events.extend(events);
    loaded.events.extend(told);
    check_cancel(cancel)?;
    // Without them the element keeps its own rules.
    let admitted = whole.and_then(|whole| {
        let whole = whole.unwrap_or_default();
        let next = if applies { limits.accept(&whole, before)? } else { *usage };
        Ok((whole, next))
    });
    match admitted {
        Ok((whole, next)) => { *usage = next; loaded.styles.insert(node, whole); }
        Err(error) => loaded.events.push(format!("CSS node {node}: {error}")),
    }
    Ok(())
}

/// A sheet that the sheet of an element imports. An import has no element, so
/// neither a nonce nor a hash speaks for it.
/// https://www.w3.org/TR/css-cascade-5/#fetch-an-import
#[allow(clippy::too_many_arguments)]
fn import_stylesheet(
    (policies, document): (&csp::PolicySet, &Location), node: usize, wanted: &css::imports::Wanted, limit: usize,
    stats: &mut LoadStats, events: &mut Vec<String>, cancel: &AtomicBool, port: &Port,
) -> Result<css::imports::Sheet, String> {
    let mode = http::CorsSettingsMode::NoCors;
    let target = policies.upgrade_resource(node, &wanted.target)?;
    policies.allows_external_style_redirected_with_mode(node, None, &target, false, mode)?;
    let (bytes, content_type, base) = if let Some(url) = &target.url {
        port.check(url)?;
        let origin = policies.web_origin(document).ok_or("Local pages do not automatically fetch network resources. Follow a web link explicitly first.")?;
        http::check_stylesheet_request(&origin, url)?;
        stats.begin_attempt(true)?;
        let remaining = stats.remaining_bytes();
        if remaining == 0 { return Err("Page resource download budget is full (256 MiB).".into()); }
        let fetched = port.stylesheet(WantedText { url: url.clone(), node, nonce: None, cors: mode, limit: limit.min(remaining), direct: false });
        // A refused response still used the page allowance.
        stats.network_bytes = stats.network_bytes.saturating_add(match &fetched {
            Ok(fetched) => fetched.received_bytes,
            Err(refused) => refused.received_bytes,
        });
        let response = fetched.map_err(|refused| refused.message)?;
        let content_type = http::response_content_type(&response.headers).unwrap_or("").to_owned();
        events.extend(response.events);
        if !(200..300).contains(&response.status) { return Err(format!("HTTP {}", response.status)); }
        if !matches!(media_type(&content_type).as_str(), "" | "text/css") {
            return Err(format!("Stylesheet has unsupported media type {}", media_type(&content_type)));
        }
        (response.body, content_type, Location { url: Some(response.url), path: None, root: None, fragment: None })
    } else {
        if document.url.is_some() { return Err("A web document cannot load local files.".into()); }
        stats.begin_attempt(false)?;
        (port.file(&target, limit)?, String::new(), target)
    };
    Ok(css::imports::Sheet {
        source: stylesheet_encoding::decode(&bytes, &content_type, Some(wanted.environment), limit, &|| check_cancel(cancel))?,
        base,
        encoding: crate::text_codec::Encoding::of_stylesheet(&bytes, &content_type, Some(wanted.environment))?,
    })
}

fn declared_referrer_policy(doc: &Document, node: usize) -> Option<http::script_referrer::Policy> {
    let item = &doc.nodes[node];
    let meta = item.namespace == html::Namespace::Html && matches!(&item.kind, NodeKind::Element { tag, .. } if tag == "meta");
    let named = meta && doc.attr(node, "name").is_some_and(|name| name.eq_ignore_ascii_case("referrer"));
    doc.attr(node, "content").filter(|_| named).and_then(http::script_referrer::Policy::from_meta_content)
}

fn parser_referrer_policies(
    doc: &Document, order: &[usize], inert: &[bool], cancel: &AtomicBool,
) -> Result<Vec<Option<html::MetaReferrerPolicy>>, String> {
    let mut policies = Vec::new();
    for (index, &node) in order.iter().enumerate() {
        if index % 256 == 0 {
            check_cancel(cancel)?;
        }
        if inert[node] { continue; }
        let Some(policy) = declared_referrer_policy(doc, node) else { continue };
        if policies.is_empty() {
            // The checked parser bounds the arena. Use one fixed-width slot per
            // existing node only when the document has a recognized declaration.
            policies.try_reserve_exact(doc.nodes.len())
                .map_err(|_| "Could not reserve parser referrer policy metadata.")?;
            policies.resize(doc.nodes.len(), None);
        }
        policies[node] = Some(html::MetaReferrerPolicy::Parsed { node, policy });
    }
    // Original node IDs represent creation order, even when foster parenting
    // moves a later declaration ahead of an earlier script in the final DOM.
    let mut active = None;
    for (index, slot) in policies.iter_mut().enumerate() {
        if index % 256 == 0 {
            check_cancel(cancel)?;
        }
        active = (*slot).or(active);
        *slot = active;
    }
    Ok(policies)
}

fn used_font_characters(loaded: &mut Loaded) -> HashMap<String, BTreeSet<u32>> {
    // CSS's noscript handling follows the actual load option, even before the
    // document is committed to the UI. Restore the flag expected at commit.
    let old_scripting = loaded.document.scripting_enabled;
    loaded.document.scripting_enabled = loaded.scripting_blocked.is_none();
    let styles = css::compute(&loaded.document, &loaded.styles);
    loaded.document.scripting_enabled = old_scripting;
    let mut hidden = vec![false; loaded.document.nodes.len()];
    let mut used = HashMap::<String, BTreeSet<u32>>::new();
    for (node, item) in loaded.document.nodes.iter().enumerate() {
        hidden[node] |= styles[node].display == css::Display::None;
        if hidden[node] {
            for &child in &item.children {
                hidden[child] = true;
            }
            continue;
        }
        let text = match &item.kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => text.render_projection(),
            NodeKind::Element { tag, .. }
                if matches!(tag.as_str(), "input" | "textarea" | "select") =>
            {
                // Empty editable controls need their Latin font before typing.
                for family in &styles[node].font_families {
                    used.entry(family.to_ascii_lowercase())
                        .or_default()
                        .extend(32..=126);
                }
                loaded
                    .document
                    .attr(node, "value")
                    .or_else(|| loaded.document.attr(node, "placeholder"))
                    .unwrap_or("")
            }
            _ => continue,
        };
        if text.is_empty() {
            continue;
        }
        for family in &styles[node].font_families {
            used.entry(family.to_ascii_lowercase())
                .or_default()
                .extend(text.chars().map(u32::from));
        }
    }
    used
}

/// The parsed fonts of a page, by their address and their name in a file.
type FontCache = HashMap<(ResourceKey, Option<String>), Result<Arc<font::Font>, String>>;

/// The font in a `data:` address, and whether an earlier face had the same.
/// Nothing is requested, so that only the policy and the budget apply.
fn embedded_font(address: &str, loaded: &Loaded, cache: &mut FontCache, used: &mut usize, decoded: &mut usize, cancel: &AtomicBool) -> Result<(Arc<font::Font>, bool), String> {
    let part = font::fragment(address)?;
    loaded.csp.allows_embedded_font(usize::MAX)?;
    let data = crate::image_data::open(address)?;
    let key = (ResourceKey { kind: "FONT", address: ResourceAddress::Data(data.key()) }, part.clone());
    if let Some(previous) = cache.get(&key) { return previous.clone().map(|font| (font, true)); }
    let bytes = data.bytes(&|| check_cancel(cancel))?;
    *used = used.checked_add(bytes.len()).filter(|total| *total <= 16 * 1024 * 1024)
        .ok_or("Page font source budget is full (16 MiB).")?;
    let font = parse_font(&bytes, part.as_deref(), decoded);
    check_cancel(cancel)?;
    cache.insert(key, font.clone());
    font.map(|font| (font, false))
}

/// The fonts of a page have one limit for what they take when they are unpacked.
fn parse_font(bytes: &[u8], part: Option<&str>, decoded: &mut usize) -> Result<Arc<font::Font>, String> {
    let font = font::Font::parse_named(bytes, part)?;
    *decoded = decoded.checked_add(font.size()).filter(|total| *total <= fonts::MAX_DECODED_BYTES).ok_or(fonts::DECODED_FULL)?;
    Ok(Arc::new(font))
}

/// Whether the first source of a face that can be used is on the network.
fn remote(face: &css::FontFace) -> bool {
    for source in &face.sources {
        match source {
            css::FontSource::Local(name) => if fonts::Book::system().local(name, &face.wanted()).is_some() { return false; },
            css::FontSource::Url { unsupported_technology: true, .. } => {}
            css::FontSource::Url { url, format, .. } => if format.as_deref().is_none_or(font::known_format) { return !crate::image_data::is_data(url); },
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn load_fonts(
    loaded: &mut Loaded,
    style_bases: &HashMap<usize, Location>,
    stats: &mut LoadStats,
    cancel: &AtomicBool,
    port: &Port,
    window: bool,
) -> Result<(), String> {
    let plan = fonts::rules(&css::sheet_faces(&loaded.document, &loaded.styles, None), style_bases, &loaded.base);
    if plan.is_empty() {
        return Ok(());
    }
    let used = used_font_characters(loaded);
    let mut cache = FontCache::new();
    // Further faces can name other fonts of the same file.
    let mut collections = HashMap::<ResourceKey, Vec<u8>>::new();
    let (mut font_bytes, mut decoded) = (0usize, 0usize);
    let mut faces = Vec::with_capacity(plan.len());
    let (mut unused, mut later) = (0usize, 0usize);
    for rule in plan {
        let (face, base) = (rule.face.clone(), rule.base.clone().unwrap_or_else(|| loaded.base.clone()));
        check_cancel(cancel)?;
        let characters = used.get(&face.family.to_ascii_lowercase());
        if !face.family.is_empty()
            && (characters.is_none()
                || !face.ranges.is_empty()
                    && !characters.is_some_and(|used| face.ranges.iter()
                        .any(|&(start, end)| start <= end && used.range(start..=end).next().is_some())))
        {
            faces.extend(loaded.fonts.planned(rule, fonts::Progress::Unused));
            unused += 1;
            continue;
        }
        // A window that takes over the page shows it at once, and the text waits
        // for its fonts by itself. The layout finds out which ones it needs.
        if (window || !face.shown().waits()) && loaded.location.url.is_some() && remote(&face) {
            faces.extend(loaded.fonts.planned(rule, fonts::Progress::Unused));
            later += 1;
            continue;
        }
        let label = format!(
            "{} {}{}",
            face.family,
            face.weight,
            if face.slants != fonts::Slants::Oblique(0, 0) { " italic" } else { "" }
        );
        let mut reused = false;
        let result = (|| -> Result<String, String> {
            if let Some(error) = &face.error {
                return Err(error.clone());
            }
            let mut failures = Vec::new();
            for source in &face.sources {
                check_cancel(cancel)?;
                let (font, description) = match source {
                    css::FontSource::Local(name) => {
                        let Some(local) =
                            fonts::Book::system().local(name, &face.wanted())
                        else {
                            failures.push(format!(
                                "local({name}) is not in the available named font set"
                            ));
                            continue;
                        };
                        (local.font.clone(), format!("local({name})"))
                    }
                    css::FontSource::Url {
                        url,
                        format,
                        unsupported_technology,
                    } => {
                        if *unsupported_technology {
                            failures.push("src tech() requirements are not implemented".into());
                            continue;
                        }
                        if let Some(format) = format {
                            if !font::known_format(format) {
                                failures.push(format!("src format({format}) is not implemented"));
                                continue;
                            }
                        }
                        if crate::image_data::is_data(url) {
                            match embedded_font(url, loaded, &mut cache, &mut font_bytes, &mut decoded, cancel) {
                                Ok((font, repeated)) => {
                                    reused = repeated;
                                    stats.reused += usize::from(repeated);
                                    loaded.fonts.add_page_font(&face, &font)?;
                                    return Ok("loaded an embedded font".into());
                                }
                                Err(error) => failures.push(format!("embedded font: {error}")),
                            }
                            check_cancel(cancel)?;
                            continue;
                        }
                        let trace_address = navigation::resolve(url, &base)
                            .and_then(|location| loaded.csp.upgrade_resource(usize::MAX, &location))
                            .ok()
                            .and_then(|location| location.url)
                            .map(|url| url.display());
                        let mut trace_attempted = false;
                        let mut trace_reused = false;
                        let fetched = (|| -> Result<Arc<font::Font>, String> {
                            let part = font::fragment(url)?;
                            // Fonts are requested after parsing; all installed
                            // policies apply, including later meta policies.
                            let resolved = loaded.csp.upgrade_resource(usize::MAX,
                                &navigation::resolve(url, &base)?)?;
                            if let Some(url) = &resolved.url {
                                port.check(url)?;
                            }
                            loaded.csp.allows_font(usize::MAX, &resolved)?;
                            let key = ResourceKey::new("FONT", &resolved)
                                .ok_or("Font source has no fetchable address.")?;
                            let mut stored = cache.get(&(key.clone(), part.clone())).cloned();
                            if stored.is_none() {
                                if let Some(bytes) = collections.get(&key) {
                                    let font = parse_font(bytes, part.as_deref(), &mut decoded);
                                    cache.insert((key.clone(), part.clone()), font.clone());
                                    stored = Some(font);
                                }
                            }
                            if let Some(previous) = stored {
                                trace_reused = true;
                                if let Some(address) = &trace_address {
                                    port.reused(address, ResourceKind::Font, previous.is_err());
                                }
                                reused = true;
                                stats.reused += 1;
                                if previous.is_err() {
                                    stats.reused_failures += 1;
                                }
                                return previous;
                            }
                            stats.begin_attempt(loaded.location.url.is_some())?;
                            let attempt = (|| -> Result<Arc<font::Font>, String> {
                                let remaining = (16 * 1024 * 1024usize).saturating_sub(font_bytes);
                                if remaining == 0 {
                                    return Err("Page font source budget is full (16 MiB).".into());
                                }
                                let limit = remaining.min(8 * 1024 * 1024);
                                let bytes = if let Some(url) = &resolved.url {
                                    if loaded.location.url.is_none() {
                                        return Err("Local pages do not automatically fetch network fonts.".into());
                                    }
                                    let remaining = stats.remaining_bytes();
                                    if remaining == 0 {
                                        return Err(
                                            "Page resource download budget is full (256 MiB)."
                                                .into(),
                                        );
                                    }
                                    port.progress(format!("Loading font {label}"));
                                    trace_attempted = true;
                                    let response = port.font(url, limit.min(remaining)).map_err(|refused| {
                                        stats.network_bytes += refused.received_bytes;
                                        refused.message
                                    })?;
                                    stats.network_bytes += response.received_bytes;
                                    fonts::check_response(response.status, &response.headers)?;
                                    loaded.events.extend(response.events);
                                    response.body
                                } else {
                                    if loaded.location.url.is_some() {
                                        return Err(
                                            "A web document cannot load local font files.".into()
                                        );
                                    }
                                    port.file(&resolved, limit)?
                                };
                                font_bytes += bytes.len();
                                check_cancel(cancel)?;
                                let parsed = parse_font(&bytes, part.as_deref(), &mut decoded);
                                if font::is_collection(&bytes) { collections.insert(key.clone(), bytes); }
                                check_cancel(cancel)?;
                                parsed
                            })();
                            cache.insert((key, part), attempt.clone());
                            attempt
                        })();
                        if !trace_attempted && !trace_reused {
                            if let (Some(address), Err(error)) = (&trace_address, &fetched) {
                                port.blocked(address, ResourceKind::Font, error);
                            }
                        }
                        match fetched {
                            Ok(font) => (font, url.chars().take(220).collect::<String>()),
                            Err(error) => {
                                failures.push(format!(
                                    "{}: {error}",
                                    url.chars().take(100).collect::<String>()
                                ));
                                continue;
                            }
                        }
                    }
                };
                loaded.fonts.add_page_font(&face, &font)?;
                return Ok(format!(
                    "loaded {description}{}",
                    if failures.is_empty() {
                        String::new()
                    } else {
                        format!("; earlier alternatives: {}", failures.join("; "))
                    }
                ));
            }
            Err(if failures.is_empty() {
                "No supported font source.".into()
            } else {
                failures.join("; ")
            })
        })();
        faces.extend(loaded.fonts.planned(rule, if result.is_ok() { fonts::Progress::Loaded } else { fonts::Progress::Failed }));
        stats.record("FONT", &label, reused, result, &mut loaded.events);
    }
    loaded.fonts.plan_faces(faces);
    if unused > 0 {
        loaded.events.push(format!("FONTS: {unused} face(s) not requested: family or Unicode range is unused by initial visible text."));
    }
    loaded.fonts.record_source_bytes(font_bytes);
    if later > 0 {
        loaded.events.push(format!("FONTS: {later} face(s) do not hold up the page."));
    }
    loaded.events.push(format!("FONTS: {} page face(s), {font_bytes} source bytes. Unavailable glyphs fall back.", loaded.fonts.len()));
    Ok(())
}

/// An image element of the page and the source that its attributes select.
pub(super) struct ImageReference {
    pub(super) node: usize,
    marks: http::image_request::ImageMarks,
    pub(super) target: String,
    group: usize,
    pub(super) density: f64,
}
pub(super) fn image_plan(
    doc: &Document,
    scripting: bool,
    lazy: bool,
    environment: crate::image_selection::Environment,
    events: &mut Vec<String>,
) -> Vec<ImageReference> {
    let inert = inert_nodes(doc, scripting);
    let selector = crate::image_selection::Selector::new(doc, environment);
    let mut plan = Vec::new();
    let mut group = 0;
    // Each image has the policy that was declared before it.
    let mut referrer_policy = doc.response_referrer_policy;
    for (node, item) in doc.nodes.iter().enumerate() {
        if inert[node] {
            continue;
        }
        referrer_policy = declared_referrer_policy(doc, node).or(referrer_policy);
        let tag = html::html_name(item);
        if tag == "script"
            || tag == "link"
                && doc.attr(node, "rel").is_some_and(|value| {
                    value
                        .split_ascii_whitespace()
                        .any(|rel| rel.eq_ignore_ascii_case("stylesheet"))
                })
        {
            group += 1;
        }
        if tag == "img"
            || tag == "input"
                && doc
                    .attr(node, "type")
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("image"))
        {
            if lazy && crate::scripting::script_lazy_images::is_lazy(doc, node) { continue; }
            let selection = selector.select(node);
            for diagnostic in selection.diagnostics {
                events.push(format!("IMAGE node {node}: {diagnostic}"));
            }
            if let Some(selected) = selection.image {
                if selected.responsive {
                    events.push(format!("IMAGE node {node}: responsive source node {}, density {:.3}x; selected for {:.0} x {:.0} CSS-pixel viewport at {:.3}x.", selected.source_node, selected.density, environment.viewport_width, environment.viewport_height, environment.density));
                }
                plan.push(ImageReference {
                    node,
                    marks: http::image_request::ImageMarks {
                        priority: http::image_request::Priority::of(doc, node),
                        ..http::image_request::ImageMarks::new(doc.attr(node, "crossorigin"), doc.attr(node, "referrerpolicy"), referrer_policy)
                    },
                    target: selected.url,
                    group,
                    density: selected.density,
                });
            }
        }
    }
    // Images of the same priority keep the order of the page.
    plan.sort_by_key(|image| std::cmp::Reverse(image.marks.priority));
    plan
}

#[allow(clippy::too_many_arguments)]
pub(super) fn load_images(
    plan: &[ImageReference],
    base: &Location,
    origin: Option<&crate::url::Origin>,
    policy: &crate::csp::PolicySet,
    stats: &mut LoadStats,
    cancel: &AtomicBool,
    port: &Port,
    deliver: &mut dyn FnMut(ImageUpdate) -> Result<(), String>,
) -> Result<(), String> {
    let mut cache = HashMap::<ResourceKey, ResourceOutcome>::new();
    let mut prefetched = HashMap::<ResourceKey, Result<Fetched, String>>::new();
    let mut cache_payload = 0usize;
    let mut image_bytes = 0usize;
    let mut update = ImageUpdate {
        images: HashMap::new(),
        files: HashMap::new(),
        animations: HashMap::new(),
        outcomes: Vec::new(),
        events: Vec::new(),
        skipped: 0,
    };
    for (index, image) in plan.iter().enumerate() {
        check_cancel(cancel)?;
        let mut attempted_key = None;
        let mut was_reused = false;
        let mut attempted = false;
        let trace_address = navigation::resolve(&image.target, base)
            .ok()
            .and_then(|location| location.url)
            .map(|url| url.display());
        let mut trace_attempted = false;
        let embedded = if crate::image_data::is_data(&image.target) {
            Some(crate::image_data::prepare(&image.target))
        } else {
            None
        };
        let label: String = match &embedded {
            Some(Ok(image)) => image.label(),
            Some(Err(_)) => "data: (embedded image; payload omitted)".into(),
            None => image.target.chars().take(220).collect(),
        };
        let before_skipped = stats.skipped;
        let mut file = None;
        let mut refused = None;
        let result = (|| -> Result<String, String> {
            if image.target.trim().is_empty() {
                return Err("Empty resource reference.".to_owned());
            }
            let embedded = embedded
                .as_ref()
                .map(|r| r.as_ref().map_err(Clone::clone))
                .transpose()?;
            let resolved = if embedded.is_some() {
                policy.allows_embedded_image(image.node)?;
                None
            } else {
                let resolved = policy.upgrade_resource(image.node, &navigation::resolve(&image.target, base)?)?;
                // Check the element before any cache or prefetch hit.
                if let (Some(origin), Some(url)) = (origin, &resolved.url) {
                    policy.check_network_image(image.node, origin, url)?;
                } else {
                    policy.allows_image(image.node, &resolved)?;
                }
                file = Some(http::image_request::ImageKey::new(&resolved, image.marks));
                Some(resolved)
            };
            if let Some(url) = resolved.as_ref().and_then(|r| r.url.as_ref()) {
                port.check(url)?;
            }
            let key = if let Some(embedded) = embedded {
                Some(ResourceKey {
                    kind: "IMAGE",
                    address: ResourceAddress::Data(embedded.key()),
                })
            } else {
                resolved.as_ref().and_then(|r| ResourceKey::new(image.marks.cache_kind(), r))
            };
            if let Some(outcome) = key.as_ref().and_then(|key| cache.get(key)).cloned() {
                was_reused = true;
                if let Some(address) = &trace_address {
                    port.reused(address, ResourceKind::Image, matches!(outcome, ResourceOutcome::Failed(_)));
                }
                stats.reused += 1;
                return match outcome {
                    ResourceOutcome::Image(bitmap, animation) => {
                        update.images.insert(image.node, bitmap);
                        if let Some(animation) = animation {
                            update.animations.insert(image.node, animation);
                        }
                        Ok("reused decoded image from this document load".to_owned())
                    }
                    ResourceOutcome::Failed(error) => {
                        stats.reused_failures += 1;
                        Err(format!(
                            "earlier attempt in this document load failed: {error}"
                        ))
                    }
                    ResourceOutcome::Css(..) => unreachable!("image cache only"),
                };
            }
            if image_bytes >= MAX_DECODED_IMAGE_BYTES {
                return Err("Decoded image budget is full (64 MiB).".to_owned());
            }
            let has_prefetched = key.as_ref().is_some_and(|key| prefetched.contains_key(key));
            if !has_prefetched {
                stats.begin_attempt(origin.is_some())?;
            }
            attempted_key = key.clone();
            attempted = true;
            let (bytes, resolved_name) = if let Some(embedded) = embedded {
                (embedded.bytes(&|| check_cancel(cancel))?, embedded.label())
            } else if let Some(url) = resolved.as_ref().and_then(|r| r.url.as_ref()) {
                let origin = origin.ok_or("Local pages do not automatically fetch network resources. Follow a web link explicitly first.")?;
                let remaining = if has_prefetched || !stats.shared_budget { stats.remaining_bytes() } else { port.unspent()? };
                if remaining == 0 && !has_prefetched {
                    return Err("Page resource download budget is full (256 MiB).".to_owned());
                }
                port.progress(format!("Loading IMAGE {label}"));
                trace_attempted = true;
                let response = if let Some(response) =
                    key.as_ref().and_then(|key| prefetched.remove(key))
                {
                    response?
                } else {
                    let slots = BACKGROUND_FETCH_PARALLELISM
                        .saturating_sub(prefetched.len())
                        .max(1)
                        .min((remaining / (8 * 1024 * 1024)).max(1));
                    let wanted = image_batch(
                        plan,
                        index,
                        base,
                        origin,
                        url,
                        slots,
                        &cache,
                        &prefetched,
                        port,
                        policy,
                    );
                    let per_image = (8 * 1024 * 1024).min(remaining);
                    let responses = port.images(wanted.clone(), per_image);
                    stats.attempts = stats.attempts.checked_add(responses.len() - 1)
                        .ok_or("Resource attempt counter overflow.")?;
                    let mut current = None;
                    for (index, (image, response)) in wanted.into_iter().zip(responses).enumerate()
                    {
                        if let Ok(response) = &response {
                            stats.network_bytes += response.body.len();
                        }
                        if index == 0 {
                            current = Some(response);
                        } else {
                            prefetched.insert(
                                ResourceKey {
                                    kind: image.marks.cache_kind(),
                                    address: ResourceAddress::Web(image.url),
                                },
                                response,
                            );
                        }
                    }
                    current.expect("image batch includes its current URL")?
                };
                update.events.extend(response.events);
                // An image with such a status is shown like any other.
                refused = (!(200..300).contains(&response.status)).then(|| format!("HTTP {}", response.status));
                (response.body, response.url.display())
            } else {
                if origin.is_some() {
                    return Err("A web document cannot load local files.".to_owned());
                }
                let path = resolved
                    .as_ref()
                    .ok_or("Missing image resource location.")?
                    .path
                    .as_ref()
                    .ok_or("This resource has no local file path.")?;
                (
                    port.file(resolved.as_ref().ok_or("Missing image resource location.")?, 32 * 1024 * 1024)?,
                    path.display().to_string(),
                )
            };
            check_cancel(cancel)?;
            let check_image = || {
                check_cancel(cancel)?;
                if origin.is_some() && stats.started.elapsed() > Duration::from_secs(45) {
                    return Err("Page resource time budget reached (45 seconds).".to_owned());
                }
                Ok(())
            };
            let mut asset = image::decode_asset_checked(&bytes, &check_image).map_err(|error| refused.take().unwrap_or(error))?;
            let decoded = fit_image_budget(&mut asset, image_bytes)?;
            image_bytes += decoded;
            let mut message = format!(
                "loaded {} x {} pixels, {}",
                asset.bitmap.width, asset.bitmap.height, resolved_name
            );
            if let Some(animation) = asset.animation {
                message.push_str(&format!("; {}", animation_description(&animation)));
                update.animations.insert(image.node, animation);
            }
            if let Some(notice) = asset.notice {
                message.push_str(&format!("; {notice}"));
            }
            update.images.insert(image.node, asset.bitmap);
            Ok(message)
        })();
        if let Some(key) = attempted_key {
            let outcome = match &result {
                Err(error) => ResourceOutcome::Failed(error.clone()),
                Ok(_) => ResourceOutcome::Image(
                    update.images[&image.node].clone(),
                    update.animations.get(&image.node).cloned(),
                ),
            };
            retain_image_outcome(&mut cache, &mut cache_payload, key, outcome, MAX_DECODED_IMAGE_BYTES);
        }
        if !trace_attempted && !was_reused {
            if let (Some(address), Err(error)) = (&trace_address, &result) {
                port.blocked(address, ResourceKind::Image, error);
            }
        }
        if let Some(file) = file.filter(|_| result.is_ok()) { update.files.insert(image.node, file); }
        update.outcomes.push((image.node, result.is_ok()));
        stats.record("IMAGE", &label, was_reused, result, &mut update.events);
        update.skipped += stats.skipped - before_skipped;
        // At most one delivery per physical batch, plus the final repeated refs.
        // Worker::poll coalesces outstanding deltas while the UI is busy.
        if attempted && prefetched.is_empty() {
            publish_images(&mut update, deliver)?;
        }
    }
    publish_images(&mut update, deliver)
}

/// Optional reuse metadata is an eviction budget, never a content count cap.
/// Decoded backing has separate admission; clearing this cache does not discard
/// already delivered images. Account entry capacity and owned address/error data.
pub(super) fn retain_image_outcome(
    cache: &mut HashMap<ResourceKey, ResourceOutcome>, payload: &mut usize,
    key: ResourceKey, outcome: ResourceOutcome, limit: usize,
) {
    let bytes = key.payload_bytes().saturating_add(match &outcome {
        ResourceOutcome::Failed(error) => error.capacity(), _ => 0,
    });
    let slot = std::mem::size_of::<(ResourceKey, ResourceOutcome)>();
    let total = |capacity: usize, payload: usize| capacity.saturating_mul(slot).saturating_add(payload);
    if total(cache.len().saturating_add(1), payload.saturating_add(bytes)) > limit {
        *cache = HashMap::new();
        *payload = 0;
    }
    if cache.try_reserve(1).is_err()
        || total(cache.capacity(), payload.saturating_add(bytes)) > limit
    {
        *cache = HashMap::new();
        *payload = 0;
        return;
    }
    *payload += bytes;
    cache.insert(key, outcome);
}

fn publish_images(
    update: &mut ImageUpdate,
    deliver: &mut dyn FnMut(ImageUpdate) -> Result<(), String>,
) -> Result<(), String> {
    if !update.images.is_empty() || !update.events.is_empty() || !update.outcomes.is_empty() || update.skipped != 0 {
        let ready = std::mem::replace(
            update,
            ImageUpdate {
                images: HashMap::new(),
                files: HashMap::new(),
                animations: HashMap::new(),
                outcomes: Vec::new(),
                events: Vec::new(),
                skipped: 0,
            },
        );
        deliver(ready)?;
    }
    Ok(())
}

pub(super) fn animation_description(animation: &Animation) -> String {
    let plays = animation
        .plays
        .map_or_else(|| "repeating".to_owned(), |n| format!("{n} total play(s)"));
    format!(
        "ANIMATION: {} frame(s), {plays}; file delays with a 20 ms minimum",
        animation.frames.len()
    )
}

/// Look ahead through the original image run only, keeping CSS/script barriers.
#[allow(clippy::too_many_arguments)]
fn image_batch(
    plan: &[ImageReference],
    current_index: usize,
    base: &Location,
    origin: &crate::url::Origin,
    current: &crate::url::HttpUrl,
    slots: usize,
    cache: &HashMap<ResourceKey, ResourceOutcome>,
    pending: &HashMap<ResourceKey, Result<Fetched, String>>,
    port: &Port,
    policy: &crate::csp::PolicySet,
) -> Vec<WantedImage> {
    let wanted = |url: crate::url::HttpUrl, image: &ImageReference| WantedImage { url, node: image.node, marks: image.marks };
    let mut batch = vec![wanted(current.clone(), &plan[current_index])];
    if slots < 2 {
        return batch;
    }
    for image in &plan[current_index + 1..] {
        if image.group != plan[current_index].group {
            break;
        }
        if image.target.trim().is_empty() {
            continue;
        }
        let Ok(location) = navigation::resolve(&image.target, base)
            .and_then(|target| policy.upgrade_resource(image.node, &target)) else {
            continue;
        };
        let Some(url) = location.url else {
            continue;
        };
        if policy.check_network_image(image.node, origin, &url).is_err()
            || batch.iter().any(|other| other.url == url) || port.check(&url).is_err() {
            continue;
        }
        let key = ResourceKey {
            kind: image.marks.cache_kind(),
            address: ResourceAddress::Web(url.clone()),
        };
        if cache.contains_key(&key) || pending.contains_key(&key) {
            continue;
        }
        batch.push(wanted(url, image));
        if batch.len() == slots {
            break;
        }
    }
    batch
}

#[cfg(test)]
#[path = "page_resources_font_tests.rs"]
mod font_tests;

#[cfg(test)]
#[path = "font_cors_tests.rs"]
mod font_cors_tests;
#[cfg(test)]
#[path = "sandbox_request_tests.rs"]
mod sandbox_request_tests;
