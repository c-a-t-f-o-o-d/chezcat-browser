//! Original, bounded Content Security Policy checks for scripts, styles, fonts, images and media.
//!
//! CSP3 source-list, nonce/hash, fallback and multiple-policy semantics:
//! https://www.w3.org/TR/CSP3/
//! This is not full CSP: script, linked and inline style, font, image, media and base-uri sources are implemented;
//! supported subresource URLs can be upgraded to HTTPS; other resource/navigation directives are diagnosed but not implemented.
//! Classic script requests retain their insertion mode through redirects.
//! A strict-dynamic source list distinguishes script-created external
//! dependencies from parser requests. Inline checks are independent.

use crate::crypto_hash;
use crate::crypto_sha512;
use crate::html::{Document, NodeKind};
use crate::navigation::Location;
use crate::url::{self, HttpUrl, Origin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptInsertion {
    Parser,
    Created,
}

const MAX_POLICY_BYTES: usize = 64 * 1024;
const MAX_POLICIES: usize = 16;
const MAX_DIRECTIVES: usize = 64;
const MAX_SOURCES: usize = 128;
const MAX_TOKEN_BYTES: usize = 2048;
const MAX_DIAGNOSTICS: usize = 24;

/// URL eligibility for a credential-free, display-only image. The transport
/// must also check the resolved address before connecting on every hop.
pub(crate) fn public_https_image(origin: &Origin, target: &HttpUrl) -> bool {
    let host = target.host.trim_end_matches('.');
    origin.is_secure() && target.secure && target.port == 443
        && host.contains('.') && host.parse::<std::net::IpAddr>().is_err()
        && !host.ends_with(".localhost") && !host.ends_with(".local")
        && !origin.came_from(target)
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct PolicySet {
    origin: Option<Location>,
    policies: Vec<Policy>,
    bytes: usize,
    blocked_from: Option<usize>,
    diagnostics: Vec<String>,
    // Credentialless no-CORS resources omit credentials and require opaque MIME guards.
    restrict_cross_origin_resources: bool,
    // Require-corp defers foreign script, stylesheet and image admission to the
    // actual response on every hop. The image uses a separate public profile.
    require_corp_cross_origin_images: bool,
}

impl PolicySet {
    pub(crate) fn owned_bytes(&self)->usize {
        let mut bytes=std::mem::size_of::<Self>()+self.origin.as_ref().map_or(0,Location::payload_bytes)
            +self.policies.capacity()*std::mem::size_of::<Policy>()+self.diagnostics.capacity()*std::mem::size_of::<String>()
            +self.diagnostics.iter().map(String::capacity).sum::<usize>();
        for policy in &self.policies {
            for sources in [&policy.default,&policy.scripts,&policy.elements,&policy.attributes,&policy.styles,&policy.style_elements,&policy.style_attributes,&policy.fonts,&policy.images,&policy.media,&policy.connect,&policy.base,&policy.forms].into_iter().flatten() {
                bytes=bytes.saturating_add(sources.capacity()*std::mem::size_of::<Source>());
                for source in sources {
                    bytes=bytes.saturating_add(match source {Source::Origin{host,path,..}|Source::BareHost{host,path,..}|Source::WildcardHost{host,path,..}=>host.capacity()+path.as_ref().map_or(0,String::capacity),Source::Nonce(host)|Source::Hash(_,host)=>host.capacity(),_=>0});
                }
            }
        }
        bytes
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Policy {
    start: usize,
    default: Option<Vec<Source>>,
    scripts: Option<Vec<Source>>,
    elements: Option<Vec<Source>>,
    attributes: Option<Vec<Source>>,
    styles: Option<Vec<Source>>,
    style_elements: Option<Vec<Source>>,
    style_attributes: Option<Vec<Source>>,
    fonts: Option<Vec<Source>>,
    images: Option<Vec<Source>>,
    media: Option<Vec<Source>>,
    connect: Option<Vec<Source>>,
    base: Option<Vec<Source>>,
    forms: Option<Vec<Source>>,
    upgrade_insecure_requests: bool,
    sandbox: bool,
    sandbox_allows_forms: bool,
    sandbox_allows_same_origin: bool,
    sandbox_allows_downloads: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    SelfOrigin,
    AnyHttp,
    Scheme(bool),
    Data,
    Origin {
        secure: bool,
        host: String,
        port: HostPort,
        path: Option<String>,
    },
    // Supported resource destinations inherit the protected document scheme.
    BareHost {
        host: String,
        port: HostPort,
        path: Option<String>,
    },
    WildcardHost {
        // None inherits the protected document scheme.
        secure: Option<bool>,
        host: String,
        port: HostPort,
        path: Option<String>,
    },
    Nonce(String),
    Hash(Hash, String),
    UnsafeInline,
    UnsafeEval,
    UnsafeHashes,
    StrictDynamic,
    Deny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostPort {
    Default,
    Exact(u16),
    Any,
}

mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct PolicySet { origin, policies, bytes, blocked_from, diagnostics, restrict_cross_origin_resources, require_corp_cross_origin_images });
    wire!(struct Policy {
        start, default, scripts, elements, attributes, styles, style_elements, style_attributes, fonts, images, media, connect, base, forms,
        upgrade_insecure_requests, sandbox, sandbox_allows_forms, sandbox_allows_same_origin, sandbox_allows_downloads,
    });
    wire!(enum Source {
        SelfOrigin, AnyHttp, Scheme(secure), Data, Origin { secure, host, port, path }, BareHost { host, port, path },
        WildcardHost { secure, host, port, path }, Nonce(value), Hash(kind, value), UnsafeInline, UnsafeEval, UnsafeHashes, StrictDynamic, Deny,
    });
    wire!(enum HostPort { Default, Exact(port), Any });
    wire!(enum Hash { Sha256, Sha384, Sha512 });
}

fn split_any_port(authority: &str) -> (&str, bool) {
    authority.strip_suffix(":*").map_or((authority, false), |host| (host, true))
}

fn source_port(authority: &str, parsed: &HttpUrl, any: bool) -> HostPort {
    if any { HostPort::Any }
    else if authority.contains(':') { HostPort::Exact(parsed.port) }
    else { HostPort::Default }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hash {
    Sha256,
    Sha384,
    Sha512,
}

#[derive(Default)]
struct Digests {
    sha256: Option<String>,
    sha384: Option<String>,
    sha512: Option<String>,
}

impl Digests {
    fn matches(&mut self, algorithm: Hash, expected: &str, source: &str) -> bool {
        let actual = match algorithm {
            Hash::Sha256 => self
                .sha256
                .get_or_insert_with(|| base64(&crypto_hash::sha256(source.as_bytes()))),
            Hash::Sha384 => self
                .sha384
                .get_or_insert_with(|| base64(&crypto_sha512::sha384(source.as_bytes()))),
            Hash::Sha512 => self
                .sha512
                .get_or_insert_with(|| base64(&crypto_sha512::sha512(source.as_bytes()))),
        };
        actual == expected
    }
}

impl PolicySet {
    /// Work/storage represented by an independent policy snapshot. Child
    /// contexts charge this before cloning rather than sharing mutable policy.
    pub(crate) fn clone_work_bytes(&self) -> usize {
        let mut bytes = std::mem::size_of::<Self>() + self.origin.as_ref().map_or(0, |origin| origin.display().len());
        bytes += self.diagnostics.iter().map(|line| std::mem::size_of::<String>() + line.len()).sum::<usize>();
        for policy in &self.policies {
            bytes += std::mem::size_of::<Policy>();
            for sources in [&policy.default, &policy.scripts, &policy.elements, &policy.attributes,
                &policy.styles, &policy.style_elements, &policy.style_attributes, &policy.fonts, &policy.images, &policy.media, &policy.connect, &policy.base, &policy.forms].into_iter().flatten() {
                bytes += sources.iter().map(|source| std::mem::size_of::<Source>() + match source {
                    Source::Origin { host, path, .. } | Source::BareHost { host, path, .. } | Source::WildcardHost { host, path, .. } => host.len() + path.as_ref().map_or(0, String::len),
                    Source::Nonce(text) | Source::Hash(_, text) => text.len(),
                    _ => 0,
                }).sum::<usize>();
            }
        }
        bytes
    }
    pub fn new(origin: &Location) -> Self {
        Self {
            origin: Some(origin.clone()),
            ..Self::default()
        }
    }

    /// The policies that an answer gives to its document, before its markup
    /// adds more.
    pub(crate) fn of_answer(origin: &Location, policies: &[String], embedder_policies: &[String]) -> Self {
        let mut set = Self::new(origin);
        for value in policies { set.add_header(value); }
        for value in embedder_policies { set.add_embedder_header(value); }
        set
    }

    /// The same document without any policy.
    #[cfg(test)]
    pub(crate) fn forgotten(&self) -> Self { Self { origin: self.origin.clone(), ..Self::default() } }

    /// Whether these are the policies in `base` and nothing but policies of
    /// markup after them. Only an answer can name a sandbox.
    pub(crate) fn only_adds_to(&self, base: &Self) -> bool {
        self.origin == base.origin
            && self.restrict_cross_origin_resources == base.restrict_cross_origin_resources
            && self.require_corp_cross_origin_images == base.require_corp_cross_origin_images
            && self.policies.strip_prefix(base.policies.as_slice())
                .is_some_and(|added| added.iter().all(|policy| policy.start > 0 && !policy.sandbox))
            && base.blocked_from.is_none_or(|start| self.blocked_from.is_some_and(|own| own <= start))
    }

    pub fn add_header(&mut self, value: &str) {
        // The HTTP field is a comma-separated list of independently enforced
        // policies. Commas are not part of CSP directive values.
        self.add(value, 0, false);
    }

    /// Preserve restrictive document embedder policies without pretending
    /// to implement cross-origin isolation or a CORS mode. Report-only headers
    /// do not call this method. Multiple enforced headers only add restrictions.
    pub fn add_embedder_header(&mut self, value: &str) {
        let token = value.split(';').next().unwrap_or("").trim();
        if token == "require-corp" {
            self.require_corp_cross_origin_images = true;
            self.note("Cross-Origin-Embedder-Policy: require-corp checks cross-origin subresource response grants.".into());
        } else if token == "credentialless" {
            self.restrict_cross_origin_resources = true;
            self.note("Cross-Origin-Embedder-Policy: credentialless omits foreign no-CORS credentials; explicit CORS mode requires a response grant.".into());
        }
    }

    pub(crate) fn requires_corp_cross_origin_images(&self) -> bool {
        self.require_corp_cross_origin_images
    }

    pub(crate) fn requires_corp_cross_origin_resources(&self) -> bool {
        self.require_corp_cross_origin_images
    }

    pub(crate) fn uses_credentialless_resources(&self) -> bool {
        self.restrict_cross_origin_resources
    }

    pub fn add_meta(&mut self, value: &str, node: usize) {
        self.add(value, node.saturating_add(1), true);
    }

    /// Rewrite a document subresource before any CSP, origin, cache or network check.
    /// An HTTP port 80 becomes HTTPS 443; nonstandard ports stay unchanged.
    /// The original DOM attribute remains untouched.
    pub(crate) fn upgrade_resource(&self, node: usize, target: &Location) -> Result<Location, String> {
        let upgrade = self.upgrades_insecure_requests(node)?;
        let mut result = target.clone();
        if upgrade {
            if let Some(url) = &mut result.url {
                if !url.secure {
                    url.secure = true;
                    if url.port == 80 { url.port = 443; }
                }
            }
        }
        Ok(result)
    }

    pub(crate) fn upgrades_insecure_requests(&self, node: usize) -> Result<bool, String> {
        Ok(self.active(node)?.any(|policy| policy.upgrade_insecure_requests))
    }

    pub fn diagnostics(&self) -> &[String] {
        &self.diagnostics
    }

    fn note(&mut self, text: String) {
        if self.diagnostics.len() < MAX_DIAGNOSTICS {
            self.diagnostics.push(text);
        }
    }

    fn block_from(&mut self, start: usize, reason: &str) {
        self.blocked_from = Some(self.blocked_from.map_or(start, |old| old.min(start)));
        self.note(format!(
            "CSP: {reason}; subsequent scripts, linked stylesheets, fonts, images and inline handlers are blocked."
        ));
    }

    fn add(&mut self, value: &str, start: usize, meta: bool) {
        if value.len() > MAX_POLICY_BYTES.saturating_sub(self.bytes) {
            self.block_from(start, "policy byte limit reached (64 KiB)");
            return;
        }
        self.bytes += value.len();
        // HTTP fields contain a policy list; a meta content value is one
        // serialized policy. Treating a comma inside meta as a separator could
        // accidentally recognize a malformed unsafe-inline token as valid.
        for serialized in value.split(|character| !meta && character == ',') {
            if serialized.trim().is_empty() {
                continue;
            }
            if self.policies.len() == MAX_POLICIES {
                self.block_from(start, "policy count limit reached (16)");
                return;
            }
            match parse_policy(serialized, start, meta) {
                Ok((policy, unknown_sources, other_directives)) => {
                    self.policies.push(policy);
                    let delivery = if meta { "meta" } else { "header" };
                    self.note(format!("CSP {delivery}: script/linked-and-inline-style/font/image/media/base-uri/form-action policy checked; secure subresource upgrade recognized when present; {unknown_sources} unsupported source expression(s) grant no permission; {other_directives} other directive(s) are outside this subset. No violation reports are sent."));
                }
                Err(reason) => self.block_from(start, reason),
            }
        }
    }

    fn active(&self, node: usize) -> Result<impl Iterator<Item = &Policy>, String> {
        if self.blocked_from.is_some_and(|start| node >= start) {
            return Err("Content Security Policy blocked this resource because its policy exceeded an implementation limit.".into());
        }
        Ok(self
            .policies
            .iter()
            .filter(move |policy| node >= policy.start))
    }

    /// Whether the same policies count at two places of the markup.
    pub(crate) fn same_at(&self, one: usize, other: usize) -> bool {
        match (self.active(one), self.active(other)) {
            (Ok(one), Ok(other)) => one.map(|policy| policy.start).eq(other.map(|policy| policy.start)),
            _ => false,
        }
    }

    pub fn allows_inline(
        &self,
        node: usize,
        nonce: Option<&str>,
        source: &str,
    ) -> Result<(), String> {
        let mut digests = Digests::default();
        for policy in self.active(node)? {
            policy.allow_sandbox()?;
            if let Some(list) = policy.script_list(false) {
                if !inline_matches(list, nonce, source, InlineKind::Script, &mut digests) {
                    return Err("Content Security Policy blocked an inline script (nonce/hash/inline source did not match).".into());
                }
            }
        }
        Ok(())
    }

    pub fn allows_external(
        &self,
        node: usize,
        nonce: Option<&str>,
        target: &Location,
    ) -> Result<(), String> {
        self.allows_script_request(node, nonce, target, ScriptInsertion::Parser)
    }

    pub(crate) fn allows_script_request(
        &self,
        node: usize,
        nonce: Option<&str>,
        target: &Location,
        insertion: ScriptInsertion,
    ) -> Result<(), String> {
        self.allows_script_request_redirected(node, nonce, target, insertion, false)
    }

    pub(crate) fn allows_script_request_redirected(
        &self,
        node: usize,
        nonce: Option<&str>,
        target: &Location,
        insertion: ScriptInsertion,
        redirected: bool,
    ) -> Result<(), String> {
        self.allows_script_request_redirected_with_mode(
            node, nonce, target, insertion, redirected, crate::http::CorsSettingsMode::NoCors)
    }

    pub(crate) fn allows_script_request_redirected_with_mode(
        &self,
        node: usize,
        nonce: Option<&str>,
        target: &Location,
        insertion: ScriptInsertion,
        redirected: bool,
        _mode: crate::http::CorsSettingsMode,
    ) -> Result<(), String> {
        for policy in self.active(node)? {
            policy.allow_sandbox()?;
            if let Some(list) = policy.script_list(false) {
                // Nonces authorize parser scripts even with strict-dynamic.
                // Hash sources cannot authorize a fetch without enforced SRI.
                if nonce_matches(list, nonce) {
                    continue;
                }
                // CSP3 script-src pre-request check. A match applies to this
                // policy only. Never transfer a nonce to a different element.
                let allowed = if list.iter().any(|s| matches!(s, Source::StrictDynamic)) {
                    insertion == ScriptInsertion::Created
                } else {
                    list.iter().any(|s| self.resource_matches_redirected(s, target, redirected))
                };
                if !allowed {
                    return Err("Content Security Policy blocked an external script source.".into());
                }
            }
        }
        Ok(())
    }

    pub fn allows_attribute(&self, source: &str) -> Result<(), String> {
        // Handlers are compiled after parsing and can execute much later, so
        // every installed policy applies even to attributes before a meta tag.
        let mut digests = Digests::default();
        for policy in self.active(usize::MAX)? {
            policy.allow_sandbox()?;
            if let Some(list) = policy.script_list(true) {
                if !inline_matches(list, None, source, InlineKind::Handler, &mut digests) {
                    return Err("Content Security Policy blocked an inline event handler.".into());
                }
            }
        }
        Ok(())
    }

    /// String compilation is governed by script-src/default-src, never by
    /// script-src-elem or script-src-attr. Scripts run after parsing, so all
    /// installed header/meta policies apply to eval and later callbacks.
    pub fn allows_eval(&self) -> Result<(), String> {
        for policy in self.active(usize::MAX)? {
            policy.allow_sandbox()?;
            if let Some(list) = policy.scripts.as_ref().or(policy.default.as_ref()) {
                if !list
                    .iter()
                    .any(|source| matches!(source, Source::UnsafeEval))
                {
                    return Err("Content Security Policy blocked string compilation: script-src/default-src does not allow 'unsafe-eval'.".into());
                }
            }
        }
        Ok(())
    }

    pub(crate) fn check_script_sandbox(&self) -> Result<(), String> {
        for policy in self.active(usize::MAX)? { policy.allow_sandbox()?; }
        Ok(())
    }

    pub fn allows_base(&self, node: usize, target: &Location) -> Result<(), String> {
        for policy in self.active(node)? {
            if let Some(list) = &policy.base {
                if !list
                    .iter()
                    .any(|s| self.resource_matches(s, target))
                {
                    return Err("Content Security Policy base-uri blocked this base URL.".into());
                }
            }
        }
        Ok(())
    }

    /// Form navigation uses every installed policy and has no default-src
    /// fallback. Script form submissions carry this snapshot through redirects.
    pub fn allows_form_action(&self, target: &Location) -> Result<(), String> {
        self.allows_form_action_redirected(target, false)
    }

    /// The origin of a document with these policies from `location`.
    /// https://html.spec.whatwg.org/multipage/browsers.html#determining-the-origin
    pub(crate) fn document_origin(&self, location: &Location) -> Result<Origin, String> {
        Ok(if self.form_post_opaque_origin()? { Origin::sandboxed(location) } else { Origin::of(location) })
    }

    /// Whether a sandbox takes its origin from the document. One whose
    /// policies cannot be read has none either.
    pub(crate) fn takes_origin(&self) -> bool { self.form_post_opaque_origin().unwrap_or(true) }

    /// The same for a document from the web. A local one requests nothing
    /// from a server by itself.
    pub(crate) fn web_origin(&self, location: &Location) -> Option<Origin> {
        location.url.as_ref()?;
        self.document_origin(location).ok()
    }

    /// A permitted POST from a sandbox without allow-same-origin has an opaque
    /// document origin. Every enforced policy must grant the exception.
    pub fn form_post_opaque_origin(&self) -> Result<bool, String> {
        Ok(self.active(usize::MAX)?.any(|policy| {
            policy.sandbox && !policy.sandbox_allows_same_origin
        }))
    }

    /// Document-initiated downloads require every enforced sandbox to grant
    /// the exact allow-downloads token. Browser-owned Save Page is separate.
    pub fn allows_link_download(&self) -> Result<(), String> {
        for policy in self.active(usize::MAX)? {
            if policy.sandbox && !policy.sandbox_allows_downloads {
                return Err("Content Security Policy sandbox blocked this download.".into());
            }
        }
        Ok(())
    }

    /// Recheck every destination, but apply a host-source path only to the
    /// initial form URL. Redirects still require matching scheme, host and port.
    pub fn allows_form_action_redirected(&self, target: &Location, redirected: bool) -> Result<(), String> {
        for policy in self.active(usize::MAX)? {
            if policy.sandbox && !policy.sandbox_allows_forms {
                return Err("Content Security Policy sandbox blocked form submission.".into());
            }
            if let Some(list) = &policy.forms {
                if !list
                    .iter()
                    .any(|source| self.resource_matches_redirected(source, target, redirected))
                {
                    return Err(
                        "Content Security Policy form-action blocked this form destination.".into(),
                    );
                }
            }
        }
        Ok(())
    }

    /// Style attributes use style-src-attr, then style-src/default-src. A nonce
    /// on the element cannot authorize an attribute; hashes need unsafe-hashes.
    pub fn allows_style_attribute(&self, node: usize, source: &str) -> Result<(), String> {
        let mut digests = Digests::default();
        for policy in self.active(node)? {
            if let Some(list) = policy.style_attribute_list() {
                if !inline_matches(list, None, source, InlineKind::StyleAttribute, &mut digests) {
                    return Err("Content Security Policy blocked a style attribute.".into());
                }
            }
        }
        Ok(())
    }

    /// Connected style elements follow the style element directive chain. A
    /// dynamically inserted element is subject to all installed meta policies.
    pub fn allows_inline_style(&self, node: usize, nonce: Option<&str>, source: &str) -> Result<(), String> {
        let mut digests = Digests::default();
        for policy in self.active(node)? {
            if let Some(list) = policy.style_list() {
                if !inline_matches(list, nonce, source, InlineKind::Style, &mut digests) {
                    return Err("Content Security Policy blocked an inline style element.".into());
                }
            }
        }
        Ok(())
    }

    // CSP3 host-source matching inherits the protected document's scheme
    // for an explicit host without a scheme.
    fn resource_matches(&self, source: &Source, target: &Location) -> bool {
        self.resource_matches_redirected(source, target, false)
    }

    // CSP3 ignores only a host-source path after an admitted redirect. The
    // scheme, host, port, sandbox and all other policy checks still run.
    fn resource_matches_redirected(&self, source: &Source, target: &Location, redirected: bool) -> bool {
        match source {
            Source::BareHost { host, port, path } => self.origin.as_ref()
                .and_then(|location| location.url.as_ref())
                .is_some_and(|page| host_matches(page.secure, host, *port, target))
                && (redirected || path_matches(path.as_deref(), target)),
            Source::WildcardHost { secure, host, port, path } => secure.or_else(|| self.origin.as_ref()
                .and_then(|location| location.url.as_ref()).map(|page| page.secure))
                .is_some_and(|scheme| wildcard_host_matches(scheme, host, *port, target))
                && (redirected || path_matches(path.as_deref(), target)),
            _ => url_matches(source, self.origin.as_ref(), target, redirected),
        }
    }

    /// External LINK elements use style-src-elem, then style-src/default-src.
    /// Script nonces never authorize styles unless a style directive matches.
    /// Inline style elements/attributes remain outside this external-fetch API.
    pub fn allows_external_style(
        &self,
        node: usize,
        nonce: Option<&str>,
        target: &Location,
    ) -> Result<(), String> {
        self.allows_external_style_redirected(node, nonce, target, false)
    }

    pub(crate) fn allows_external_style_redirected(
        &self,
        node: usize,
        nonce: Option<&str>,
        target: &Location,
        redirected: bool,
    ) -> Result<(), String> {
        self.allows_external_style_redirected_with_mode(
            node, nonce, target, redirected, crate::http::CorsSettingsMode::NoCors)
    }

    pub(crate) fn allows_external_style_redirected_with_mode(
        &self,
        node: usize,
        nonce: Option<&str>,
        target: &Location,
        redirected: bool,
        _mode: crate::http::CorsSettingsMode,
    ) -> Result<(), String> {
        for policy in self.active(node)? {
            if let Some(list) = policy.style_list() {
                if !nonce_matches(list, nonce)
                    && !list
                        .iter()
                        .any(|source| self.resource_matches_redirected(source, target, redirected))
                {
                    return Err("Content Security Policy style-src-elem/style-src/default-src blocked this stylesheet source.".into());
                }
            }
        }
        Ok(())
    }

    pub fn allows_font(&self, node: usize, target: &Location) -> Result<(), String> {
        self.allows_font_redirected(node, target, false)
    }

    pub(crate) fn allows_font_redirected(
        &self, node: usize, target: &Location, redirected: bool,
    ) -> Result<(), String> {
        for policy in self.active(node)? {
            if let Some(list) = policy.fonts.as_ref().or(policy.default.as_ref()) {
                if !list
                    .iter()
                    .any(|source| self.resource_matches_redirected(source, target, redirected))
                {
                    return Err(
                        "Content Security Policy font-src/default-src blocked this font source."
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }

    /// The same for a font that a style sheet carries in its own text.
    pub(crate) fn allows_embedded_font(&self, node: usize) -> Result<(), String> {
        for policy in self.active(node)? {
            if let Some(list) = policy.fonts.as_ref().or(policy.default.as_ref()) {
                if !list.iter().any(|source| matches!(source, Source::Data)) {
                    return Err("Content Security Policy font-src/default-src blocked this embedded font.".into());
                }
            }
        }
        Ok(())
    }

    /// Images use img-src, then default-src; script/style nonces confer no image
    /// permission. Dynamic mutations pass usize::MAX to apply every meta policy.
    pub fn allows_image(&self, node: usize, target: &Location) -> Result<(), String> {
        self.allows_image_redirected(node, target, false)
    }

    fn allows_image_redirected(
        &self, node: usize, target: &Location, redirected: bool,
    ) -> Result<(), String> {
        for policy in self.active(node)? {
            if let Some(list) = policy.images.as_ref().or(policy.default.as_ref()) {
                if !list.iter().any(|source| self.resource_matches_redirected(source, target, redirected)) {
                    return Err("Content Security Policy img-src/default-src blocked this image source.".into());
                }
            }
        }
        Ok(())
    }

    /// Apply the document's image sources before allowing a network request.
    /// HTTPS images may use the public-address transport. Other foreign images
    /// still require an explicit asset host. The transport checks the grant of
    /// the response, by CORS for images with a `crossorigin` attribute.
    pub(crate) fn check_network_image(
        &self, node: usize, origin: &Origin, target: &HttpUrl,
    ) -> Result<(), String> {
        self.check_network_image_redirected(node, origin, target, false)
    }

    pub(crate) fn check_network_image_redirected(
        &self, node: usize, origin: &Origin, target: &HttpUrl, redirected: bool,
    ) -> Result<(), String> {
        let location = Location { url: Some(target.clone()), path: None, root: None, fragment: None };
        self.allows_image_redirected(node, &location, redirected)?;
        if origin.came_from(target) { return Ok(()); }
        if origin.is_secure() && !target.secure
            || !self.origin.as_ref().and_then(|p| p.url.as_ref()).is_some_and(|p| origin.came_from(p))
        {
            return Err("Cross-origin image request is outside the public image profile.".into());
        }
        if public_https_image(origin, target) {
            return Ok(());
        }
        if self.active(node)?.any(|policy| policy.images.as_ref().is_some_and(|sources|
            sources.iter().any(|s| matches!(s,
                Source::Origin { port: HostPort::Default | HostPort::Exact(_), .. }
                | Source::BareHost { port: HostPort::Default | HostPort::Exact(_), .. })
                && self.resource_matches_redirected(s, &location, redirected))))
        {
            return Ok(());
        }
        Err("Cross-origin image requires an exact host in img-src.".into())
    }

    pub fn allows_embedded_image(&self, node: usize) -> Result<(), String> {
        for policy in self.active(node)? {
            if let Some(list) = policy.images.as_ref().or(policy.default.as_ref()) {
                if !list.iter().any(|source| matches!(source, Source::Data)) {
                    return Err("Content Security Policy img-src/default-src blocked this embedded image source.".into());
                }
            }
        }
        Ok(())
    }

    /// Script networking applies all active document policies, including meta
    /// policies added after parsing; nonces do not confer network permission.
    pub(crate) fn allows_connect(&self,target:&Location)->Result<(),String> {
        self.allows_connect_redirected(target, false)
    }

    pub(crate) fn allows_connect_redirected(
        &self, target: &Location, redirected: bool,
    ) -> Result<(), String> {
        for policy in self.active(usize::MAX)? {
            if let Some(list)=policy.connect.as_ref().or(policy.default.as_ref()) {
                if !list.iter().any(|source| self.resource_matches_redirected(source, target, redirected)) {
                    return Err("Content Security Policy connect-src/default-src blocked this script request.".into());
                }
            }
        }
        Ok(())
    }

    pub(crate) fn allows_no_cors_connect(&self, target: &Location) -> Result<(), String> {
        self.allows_no_cors_connect_redirected(target, false)
    }

    pub(crate) fn allows_no_cors_connect_redirected(
        &self, target: &Location, redirected: bool,
    ) -> Result<(), String> {
        if (self.restrict_cross_origin_resources || self.require_corp_cross_origin_images)
            && self.origin.as_ref().is_none_or(|origin| match (&origin.url, &target.url) {
                (Some(origin), Some(target)) => !origin.same_origin(target),
                _ => origin != target,
            })
        {
            return Err("Cross-Origin-Embedder-Policy blocked this foreign no-cors request.".into());
        }
        self.allows_connect_redirected(target, redirected)
    }

    pub fn allows_media(&self, node: usize, target: &Location) -> Result<(), String> {
        self.allows_media_redirected(node, target, false)
    }

    pub(crate) fn allows_media_redirected(
        &self, node: usize, target: &Location, redirected: bool,
    ) -> Result<(), String> {
        for policy in self.active(node)? {
            if let Some(list) = policy.media.as_ref().or(policy.default.as_ref()) {
                if !list.iter().any(|source| self.resource_matches_redirected(source, target, redirected)) {
                    return Err("Content Security Policy media-src/default-src blocked this media source.".into());
                }
            }
        }
        Ok(())
    }
}

impl Policy {
    fn style_list(&self) -> Option<&[Source]> {
        self.style_elements.as_deref().or(self.styles.as_deref()).or(self.default.as_deref())
    }

    fn style_attribute_list(&self) -> Option<&[Source]> {
        self.style_attributes.as_deref().or(self.styles.as_deref()).or(self.default.as_deref())
    }

    fn script_list(&self, attribute: bool) -> Option<&[Source]> {
        (if attribute {
            &self.attributes
        } else {
            &self.elements
        })
        .as_ref()
        .or(self.scripts.as_ref())
        .or(self.default.as_ref())
        .map(Vec::as_slice)
    }

    fn allow_sandbox(&self) -> Result<(), String> {
        if self.sandbox {
            Err("Content Security Policy sandbox is not implemented; scripting is blocked for this policy.".into())
        } else {
            Ok(())
        }
    }
}

fn parse_policy(
    value: &str,
    start: usize,
    meta: bool,
) -> Result<(Policy, usize, usize), &'static str> {
    let mut policy = Policy {
        start,
        default: None,
        scripts: None,
        elements: None,
        attributes: None,
        styles: None,
        style_elements: None,
        style_attributes: None,
        fonts: None,
        images: None,
        media: None,
        connect: None,
        base: None,
        forms: None,
        upgrade_insecure_requests: false,
        sandbox: false,
        sandbox_allows_forms: false,
        sandbox_allows_same_origin: false,
        sandbox_allows_downloads: false,
    };
    let mut seen = std::collections::HashSet::new();
    let mut unknown_sources = 0;
    let mut other_directives = 0;
    for (count, directive) in value.split(';').enumerate() {
        if count >= MAX_DIRECTIVES {
            return Err("directive count limit reached (64)");
        }
        let mut words = directive.split_ascii_whitespace();
        let Some(name) = words.next() else {
            continue;
        };
        if name.len() > MAX_TOKEN_BYTES {
            return Err("directive name exceeds the parser limit");
        }
        let name = name.to_ascii_lowercase();
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            // An invalid directive does not become a recognized permissive one.
            other_directives += 1;
            continue;
        }
        if !seen.insert(name.clone()) {
            continue;
        } // First occurrence wins.
        let destination = match name.as_str() {
            "default-src" => &mut policy.default,
            "script-src" => &mut policy.scripts,
            "script-src-elem" => &mut policy.elements,
            "script-src-attr" => &mut policy.attributes,
            "style-src" => &mut policy.styles,
            "style-src-elem" => &mut policy.style_elements,
            "style-src-attr" => &mut policy.style_attributes,
            "font-src" => &mut policy.fonts,
            "img-src" => &mut policy.images,
            "media-src" => &mut policy.media,
            "connect-src" => &mut policy.connect,
            "base-uri" => &mut policy.base,
            "form-action" => &mut policy.forms,
            "upgrade-insecure-requests" => {
                if words.next().is_none() { policy.upgrade_insecure_requests = true; }
                else { other_directives += 1; }
                continue;
            }
            "sandbox" => {
                policy.sandbox = !meta;
                for word in words {
                    if word.eq_ignore_ascii_case("allow-forms") {
                        policy.sandbox_allows_forms = !meta;
                    } else if word.eq_ignore_ascii_case("allow-same-origin") {
                        policy.sandbox_allows_same_origin = !meta;
                    } else if word.eq_ignore_ascii_case("allow-downloads") {
                        policy.sandbox_allows_downloads = !meta;
                    }
                }
                continue;
            }
            _ => {
                other_directives += 1;
                continue;
            }
        };
        let bare_hosts = matches!(name.as_str(), "script-src" | "script-src-elem" | "style-src" | "style-src-elem" | "font-src" | "img-src" | "media-src" | "connect-src" | "base-uri" | "form-action" | "default-src");
        let mut sources = Vec::new();
        for word in words {
            if sources.len() == MAX_SOURCES {
                return Err("source-list limit reached (128)");
            }
            if word.len() > MAX_TOKEN_BYTES {
                return Err("source expression exceeds the parser limit (2048 bytes)");
            }
            if let Some(source) = parse_source(word, bare_hosts) {
                sources.push(source);
            } else {
                unknown_sources += 1;
                sources.push(Source::Deny);
            }
        }
        *destination = Some(sources);
    }
    Ok((policy, unknown_sources, other_directives))
}

// Decode within one already split path segment. An encoded separator must
// never create a new path boundary; dot traversal must stay with the URL
// parser's normalized path. The source expression itself remains bounded by
// MAX_TOKEN_BYTES and is stored without expanding percent escapes.
fn decoded_path_segment(segment: &str) -> Option<Vec<u8>> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let byte = if bytes[at] == b'%' {
            let digits = bytes.get(at + 1..at + 3)?;
            let hex = |digit: u8| match digit {
                b'0'..=b'9' => Some(digit - b'0'),
                b'a'..=b'f' => Some(digit - b'a' + 10),
                b'A'..=b'F' => Some(digit - b'A' + 10),
                _ => None,
            };
            let value = hex(digits[0])? * 16 + hex(digits[1])?;
            at += 3;
            value
        } else {
            let value = bytes[at];
            at += 1;
            value
        };
        if byte.is_ascii_control() || matches!(byte, b'/' | b'\\') {
            return None;
        }
        decoded.push(byte);
    }
    (!matches!(decoded.as_slice(), b"." | b"..")).then_some(decoded)
}

// A source path is never discarded to widen a host grant. Validate escapes
// before keeping the source, including dot segments after decoding.
fn host_source_parts(rest: &str) -> Option<(&str, Option<String>)> {
    let Some(at) = rest.find('/') else { return Some((rest, None)); };
    let authority = &rest[..at];
    let path = &rest[at..];
    if !path.bytes().all(|byte| byte.is_ascii_alphanumeric()
        || b"-._~!$&'()*+,;=:@/%".contains(&byte))
        || path.split('/').any(|segment| decoded_path_segment(segment).is_none())
    {
        return None;
    }
    Some((authority, Some(path.to_owned())))
}

fn parse_source(value: &str, bare_hosts: bool) -> Option<Source> {
    let lower = value.to_ascii_lowercase();
    match lower.as_str() {
        "'self'" => return Some(Source::SelfOrigin),
        "*" => return Some(Source::AnyHttp),
        "http:" => return Some(Source::Scheme(false)),
        "https:" => return Some(Source::Scheme(true)),
        "'unsafe-inline'" => return Some(Source::UnsafeInline),
        "'unsafe-eval'" => return Some(Source::UnsafeEval),
        "'unsafe-hashes'" => return Some(Source::UnsafeHashes),
        "'strict-dynamic'" => return Some(Source::StrictDynamic),
        "'none'" | "'wasm-unsafe-eval'" | "'report-sample'" => return Some(Source::Deny),
        "data:" => return Some(Source::Data),
        _ => {}
    }
    if lower.starts_with("'nonce-") && value.ends_with('\'') {
        let nonce = &value[7..value.len() - 1];
        return valid_base64(nonce).then(|| Source::Nonce(nonce.into()));
    }
    for (prefix, algorithm) in [
        ("'sha256-", Hash::Sha256),
        ("'sha384-", Hash::Sha384),
        ("'sha512-", Hash::Sha512),
    ] {
        if lower.starts_with(prefix) && value.ends_with('\'') {
            let digest = &value[prefix.len()..value.len() - 1];
            return valid_base64(digest)
                .then(|| Source::Hash(algorithm, digest.replace('-', "+").replace('_', "/")));
        }
    }
    // CSP host-part wildcard matches subdomains only. Validate the named DNS
    // suffix with the URL parser; never treat a path or a second wildcard as
    // authority for an entire host.
    let (wildcard_scheme, wildcard_rest) = if lower.starts_with("https://") {
        (Some(true), &value[8..])
    } else if lower.starts_with("http://") {
        (Some(false), &value[7..])
    } else {
        (None, value)
    };
    let (wildcard_authority, wildcard_path) = host_source_parts(wildcard_rest)?;
    if bare_hosts && wildcard_authority.starts_with("*.") {
        let (named, any_port) = split_any_port(&wildcard_authority[2..]);
        if named.is_empty() || named.contains(['/', '?', '#', '*', '@', '[', ']']) {
            return None;
        }
        let (parsed, _) = url::parse(&format!("https://{named}")).ok()?;
        let name = named.rsplit_once(':').map_or(named, |(name, _)| name);
        let port = source_port(named, &parsed, any_port);
        if name.ends_with('.') || !name.eq_ignore_ascii_case(&parsed.host)
            || parsed.host.parse::<std::net::IpAddr>().is_ok()
        {
            return None;
        }
        return Some(Source::WildcardHost { secure: wildcard_scheme, host: parsed.host, port, path: wildcard_path });
    }
    let secure = if lower.starts_with("https://") {
        true
    } else if lower.starts_with("http://") {
        false
    } else if bare_hosts {
        // Reuse the URL parser's DNS and port validation. The temporary
        // scheme is never stored. Reject anything requiring normalization
        // beyond ASCII case, and never drop a path to admit an entire host.
        let (authority, path) = host_source_parts(value)?;
        let (authority, any_port) = split_any_port(authority);
        if authority.is_empty() || authority.contains(['/', '?', '#', '*', '@', '[', ']']) {
            return None;
        }
        let (parsed, _) = url::parse(&format!("https://{authority}")).ok()?;
        let name = authority.rsplit_once(':').map_or(authority, |(name, _)| name);
        let port = source_port(authority, &parsed, any_port);
        if name.ends_with('.') || !name.eq_ignore_ascii_case(&parsed.host)
            || parsed.host.parse::<std::net::IpAddr>().is_ok()
        {
            return None;
        }
        return Some(Source::BareHost { host: parsed.host, port, path });
    } else {
        return None;
    };
    let rest = &value[if secure { 8 } else { 7 }..];
    let (authority, path) = host_source_parts(rest)?;
    let (authority, any_port) = split_any_port(authority);
    // Reject malformed authority; never turn a path-limited source into
    // permission for the entire host.
    if authority.is_empty() || authority.contains(['/', '?', '#', '*', '@', '[', ']']) {
        return None;
    }
    let (parsed, fragment) = url::parse(&format!("{}://{authority}", if secure { "https" } else { "http" })).ok()?;
    if parsed.path != "/"
        || parsed.query.is_some()
        || fragment.is_some()
        || parsed.host.parse::<std::net::IpAddr>().is_ok()
    {
        return None;
    }
    let port = source_port(authority, &parsed, any_port);
    Some(Source::Origin {
        secure,
        host: parsed.host,
        port,
        path,
    })
}

fn nonce_matches(list: &[Source], nonce: Option<&str>) -> bool {
    nonce.filter(|n| !n.is_empty()).is_some_and(|nonce| {
        list.iter()
            .any(|source| matches!(source, Source::Nonce(expected) if nonce == expected))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InlineKind { Script, Handler, Style, StyleAttribute }

fn inline_matches(
    list: &[Source],
    nonce: Option<&str>,
    source: &str,
    kind: InlineKind,
    digests: &mut Digests,
) -> bool {
    if matches!(kind, InlineKind::Script | InlineKind::Style) && nonce_matches(list, nonce) {
        return true;
    }
    let overrides_inline = list.iter().any(|s| {
        matches!(s, Source::Nonce(_) | Source::Hash(_, _))
            || matches!(kind, InlineKind::Script | InlineKind::Handler) && matches!(s, Source::StrictDynamic)
    });
    if !overrides_inline && list.iter().any(|s| matches!(s, Source::UnsafeInline)) {
        return true;
    }
    if matches!(kind, InlineKind::Script | InlineKind::Style) || list.iter().any(|s| matches!(s, Source::UnsafeHashes)) {
        return list.iter().any(|s| match s {
            Source::Hash(algorithm, expected) => digests.matches(*algorithm, expected, source),
            _ => false,
        });
    }
    false
}

fn port_matches(port: HostPort, url: &HttpUrl) -> bool {
    match port {
        HostPort::Any => true,
        HostPort::Exact(expected) => url.port == expected,
        HostPort::Default => url.port == if url.secure { 443 } else { 80 },
    }
}

fn path_matches(path: Option<&str>, target: &Location) -> bool {
    path.is_none_or(|path| target.url.as_ref().is_some_and(|url| {
        let directory = path.ends_with('/');
        let source = if directory { &path[..path.len() - 1] } else { path };
        let mut target_segments = url.path.split('/');
        for source_segment in source.split('/') {
            let Some(target_segment) = target_segments.next() else { return false; };
            match (decoded_path_segment(source_segment), decoded_path_segment(target_segment)) {
                (Some(source), Some(target)) if source == target => {}
                _ => return false,
            }
        }
        if directory { target_segments.next().is_some() }
        else { target_segments.next().is_none() }
    }))
}

fn host_matches(secure: bool, host: &str, port: HostPort, target: &Location) -> bool {
    target.url.as_ref().is_some_and(|url| {
        (!secure || url.secure)
            && host == url.host
            && port_matches(port, url)
    })
}

fn wildcard_host_matches(secure: bool, host: &str, port: HostPort, target: &Location) -> bool {
    target.url.as_ref().is_some_and(|url| {
        (!secure || url.secure)
            && url.host.strip_suffix(host).is_some_and(|prefix| prefix.len() > 1 && prefix.ends_with('.'))
            && port_matches(port, url)
    })
}

fn url_matches(source: &Source, origin: Option<&Location>, target: &Location, redirected: bool) -> bool {
    match source {
        Source::SelfOrigin => match (origin, &target.url) {
            (Some(origin), Some(target)) => origin
                .url
                .as_ref()
                .is_some_and(|own| self_matches(own, target)),
            (Some(origin), None) => {
                origin.url.is_none()
                    && origin.root.is_some()
                    && origin.root == target.root
                    && target.path.is_some()
            }
            _ => false,
        },
        Source::AnyHttp => target.url.is_some(),
        Source::Scheme(secure) => target.url.as_ref().is_some_and(|url| !secure || url.secure),
        Source::Origin { secure, host, port, path } => host_matches(*secure, host, *port, target)
            && (redirected || path_matches(path.as_deref(), target)),
        _ => false,
    }
}

fn self_matches(origin: &HttpUrl, target: &HttpUrl) -> bool {
    origin.same_origin(target)
        || origin.host == target.host
            && (origin.port == target.port
                || origin.port == if origin.secure { 443 } else { 80 }
                    && target.port == if target.secure { 443 } else { 80 })
            && (target.secure || !origin.secure && !target.secure)
}

pub fn nonce(doc: &Document, node: usize) -> Option<&str> {
    if doc.nonce_unsafe_nodes.contains(&node) {
        return None;
    }
    let NodeKind::Element { attrs, .. } = &doc.nodes.get(node)?.kind else {
        return None;
    };
    let forbidden = |value: &str| {
        [b"<link".as_slice(), b"<script", b"<style"]
            .iter()
            .any(|needle| {
                value
                    .as_bytes()
                    .windows(needle.len())
                    .any(|part| part.eq_ignore_ascii_case(needle))
            })
    };
    if attrs
        .iter()
        .any(|attr| forbidden(&attr.name.qualified) || forbidden(&attr.value))
    {
        return None;
    }
    doc.attr(node, "nonce")
}

pub(crate) fn base64_digit(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'-' | b'_')
}

fn valid_base64(value: &str) -> bool {
    let main = value.trim_end_matches('=');
    !main.is_empty()
        && value.len() - main.len() <= 2
        && main.bytes().all(base64_digit)
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let value = (u32::from(group[0]) << 16)
            | (u32::from(*group.get(1).unwrap_or(&0)) << 8)
            | u32::from(*group.get(2).unwrap_or(&0));
        for shift in [18, 12] {
            result.push(ALPHABET[((value >> shift) & 63) as usize] as char);
        }
        result.push(if group.len() > 1 {
            ALPHABET[((value >> 6) & 63) as usize] as char
        } else {
            '='
        });
        result.push(if group.len() > 2 {
            ALPHABET[(value & 63) as usize] as char
        } else {
            '='
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn location(value: &str) -> Location {
        Location {
            url: Some(url::parse(value).unwrap().0),
            path: None,
            root: None,
            fragment: None,
        }
    }
    fn policy(text: &str) -> PolicySet {
        let mut policy = PolicySet::new(&location("https://example.test/page"));
        policy.add_header(text);
        policy
    }

    #[test]
    fn path_limited_host_source_allows_only_its_named_resource_path() {
        let directory = policy("script-src https://cdn.example.test/assets/");
        assert!(directory.allows_external(1, None,
            &location("https://cdn.example.test/assets/app.js")).is_ok());
        for denied in ["https://cdn.example.test/private/app.js",
                       "https://cdn.example.test/assets-private/app.js",
                       "https://cdn.example.test.evil/assets/app.js"] {
            assert!(directory.allows_external(1, None, &location(denied)).is_err(), "{denied}");
        }
        let exact = policy("script-src https://cdn.example.test/assets/app.js");
        assert!(exact.allows_external(1, None,
            &location("https://cdn.example.test/assets/app.js")).is_ok());
        assert!(exact.allows_external(1, None,
            &location("https://cdn.example.test/assets/app.js.map")).is_err());
    }

    #[test]
    fn path_limited_host_sources_keep_authority_and_encoding_guards() {
        let child = location("https://cdn.example.test/assets/app.js");
        let explicit = policy("script-src https://cdn.example.test:443/assets/");
        assert!(explicit.allows_external(1, None, &child).is_ok());
        for denied in ["http://cdn.example.test/assets/app.js",
                       "https://cdn.example.test:8443/assets/app.js",
                       "https://cdn.example.test.evil/assets/app.js"] {
            assert!(explicit.allows_external(1, None, &location(denied)).is_err(), "{denied}");
        }
        let wildcard = policy("script-src https://*.example.test/assets/");
        assert!(wildcard.allows_external(1, None, &child).is_ok());
        assert!(wildcard.allows_external(1, None,
            &location("https://example.test/assets/app.js")).is_err());
        let bare = policy("script-src cdn.example.test/assets/");
        assert!(bare.allows_external(1, None, &child).is_ok());
        assert!(bare.allows_external(1, None,
            &location("http://cdn.example.test/assets/app.js")).is_err());
        let image = policy("img-src https://cdn.example.test/assets/");
        assert!(image.allows_image(1, &child).is_ok());
        assert!(image.allows_image(1,
            &location("https://cdn.example.test/private/app.js")).is_err());
        for source in ["https://cdn.example.test/assets/../private/",
                       "https://cdn.example.test/assets/?query",
                       "https://cdn.example.test/assets/#fragment"] {
            assert!(policy(&format!("script-src {source}"))
                .allows_external(1, None, &child).is_err(), "{source}");
        }
        let mut intersection = policy("script-src https://cdn.example.test/assets/");
        intersection.add_header("script-src 'none'");
        assert!(intersection.allows_external(1, None, &child).is_err());
    }

    #[test]
    fn path_limited_host_source_matches_safe_percent_encoded_segment() {
        let exact = policy("script-src https://cdn.example.test/assets/app.js");
        assert!(exact.allows_external(1, None,
            &location("https://cdn.example.test/assets/%61pp.js")).is_ok());
        let encoded_source = policy("script-src https://cdn.example.test/assets/%61pp.js");
        assert!(encoded_source.allows_external(1, None,
            &location("https://cdn.example.test/assets/app.js")).is_ok());
        let directory = policy("script-src https://cdn.example.test/%61ssets/");
        assert!(directory.allows_external(1, None,
            &location("https://cdn.example.test/assets/app.js")).is_ok());
        for denied in [
            "https://cdn.example.test/assets/%2Fapp.js",
            "https://cdn.example.test/assets/%2E%2E/private/app.js",
            "https://cdn.example.test/assets/%61pp.js.map",
            "https://cdn.example.test/assets-private/%61pp.js",
            "https://cdn.example.test.evil/assets/%61pp.js",
            "http://cdn.example.test/assets/%61pp.js",
            "https://cdn.example.test:8443/assets/%61pp.js",
        ] {
            assert!(exact.allows_external(1, None, &location(denied)).is_err(), "{denied}");
        }
        for source in [
            "https://cdn.example.test/assets/%2Fapp.js",
            "https://cdn.example.test/assets/%5Capp.js",
            "https://cdn.example.test/assets/%2E%2E/private/app.js",
            "https://cdn.example.test/assets/%2E/",
            "https://cdn.example.test/assets/%GGapp.js",
        ] {
            assert!(policy(&format!("script-src {source}"))
                .allows_external(1, None, &location("https://cdn.example.test/assets/app.js"))
                .is_err(), "{source}");
        }
    }

    #[test]
    fn stylesheet_redirect_skips_only_host_source_path() {
        let initial = location("https://cdn.example.test/assets/style-entry.css");
        let redirected = location("https://cdn.example.test/other/style-actual.css");
        for source in [
            "https://cdn.example.test/assets/style-entry.css",
            "cdn.example.test/assets/style-entry.css",
            "https://*.example.test/assets/style-entry.css",
        ] {
            let p = policy(&format!("style-src-elem {source}"));
            assert!(p.allows_external_style(1, None, &initial).is_ok());
            assert!(p.allows_external_style(1, None, &redirected).is_err());
            assert!(p.allows_external_style_redirected(1, None, &redirected, true).is_ok(), "{source}");
            for denied in [
                "http://cdn.example.test/other/style-actual.css",
                "https://cdn.example.test:8443/other/style-actual.css",
                "https://cdn.example.test.evil/other/style-actual.css",
            ] {
                assert!(p.allows_external_style_redirected(1, None, &location(denied), true).is_err(),
                    "{source}: {denied}");
            }
        }
    }

    #[test]
    fn classic_script_redirect_skips_only_host_source_path() {
        let initial = location("https://cdn.example.test/assets/entry.js");
        let redirected = location("https://cdn.example.test/other/actual.js");
        for source in [
            "https://cdn.example.test/assets/entry.js",
            "cdn.example.test/assets/entry.js",
            "https://*.example.test/assets/entry.js",
        ] {
            let p = policy(&format!("script-src {source}"));
            assert!(p.allows_script_request(1, None, &initial, ScriptInsertion::Parser).is_ok());
            assert!(p.allows_script_request(1, None, &redirected, ScriptInsertion::Parser).is_err());
            assert!(p.allows_script_request_redirected(1, None, &redirected,
                ScriptInsertion::Parser, true).is_ok(), "{source}");
            for denied in [
                "http://cdn.example.test/other/actual.js",
                "https://cdn.example.test:8443/other/actual.js",
                "https://cdn.example.test.evil/other/actual.js",
            ] {
                assert!(p.allows_script_request_redirected(1, None, &location(denied),
                    ScriptInsertion::Parser, true).is_err(), "{source}: {denied}");
            }
        }
    }

    #[test]
    fn eval_checks_intersect_script_default_policies_without_element_nonce_permission() {
        for source in [
            "",
            "script-src 'unsafe-eval'",
            "default-src 'unsafe-eval'; script-src-elem 'none'; script-src-attr 'none'",
            "default-src 'none'; script-src 'nonce-known' 'strict-dynamic' 'unsafe-eval'",
            "script-src-elem 'none'",
        ] {
            assert!(policy(source).allows_eval().is_ok(), "{source}");
        }
        for source in [
            "default-src *",
            "script-src 'self' 'unsafe-inline'",
            "script-src 'nonce-known'; script-src-elem 'unsafe-eval'",
            "default-src 'unsafe-eval'; script-src 'none'",
            "script-src 'unsafe-eval', script-src 'none'",
            "script-src 'none'; script-src 'unsafe-eval'",
            "script-src 'wasm-unsafe-eval'",
            "sandbox allow-scripts; script-src 'unsafe-eval'",
        ] {
            assert!(policy(source).allows_eval().is_err(), "{source}");
        }
        let mut policies = policy("script-src 'unsafe-eval'");
        policies.add_meta("script-src 'self'", 25);
        assert!(policies.allows_eval().is_err());
        let mut policies = policy("script-src 'unsafe-eval'");
        policies.add_meta(&"x".repeat(MAX_POLICY_BYTES + 1), 25);
        assert!(policies.allows_eval().is_err());
    }

    #[test]
    fn directive_fallback_and_first_occurrence_are_independent() {
        let same = location("https://example.test/app.js");
        let other = location("https://other.test/app.js");
        let p = policy("default-src 'none'; script-src 'self'; script-src-elem 'unsafe-inline'; script-src-attr 'none'");
        assert!(p.allows_inline(1, None, "1;").is_ok());
        assert!(p.allows_external(1, None, &same).is_err());
        assert!(p.allows_attribute("1;").is_err());
        let p = policy("default-src 'none'; SCRIPT-SRC 'self'; script-src * 'unsafe-inline'");
        assert!(p.allows_external(1, None, &same).is_ok());
        assert!(p.allows_external(1, None, &other).is_err());
        assert!(p.allows_inline(1, None, "1;").is_err());
        let p = policy("media-src 'none'; made-up anything");
        assert!(p.allows_inline(1, None, "1;").is_ok());
        assert!(p.diagnostics()[0].contains("1 other directive"));
        assert!(p.allows_media(1,&same).is_err());
    }

    #[test]
    fn form_action_has_no_default_fallback_and_uses_all_installed_policies() {
        let same = location("https://example.test/search?q=one");
        let other = location("https://other.test/search?q=one");
        assert!(policy("default-src 'none'")
            .allows_form_action(&other)
            .is_ok());
        assert!(policy("form-action 'self'")
            .allows_form_action(&same)
            .is_ok());
        assert!(policy("form-action 'self'")
            .allows_form_action(&other)
            .is_err());
        assert!(policy("form-action 'none'; form-action *")
            .allows_form_action(&same)
            .is_err());
        assert!(policy("form-action *, form-action 'none'")
            .allows_form_action(&same)
            .is_err());
        assert!(policy("form-action 'nonce-One' 'unsafe-inline'")
            .allows_form_action(&same)
            .is_err());
        let mut set = policy("form-action 'self'");
        set.add_meta("form-action 'none'", 10);
        assert!(set.allows_form_action(&same).is_err());
    }

    #[test]
    fn sandbox_link_download_requires_exact_allow_downloads_in_all_policies() {
        assert!(policy("sandbox").allows_link_download().is_err());
        assert!(policy("sandbox allow-downloads-extra").allows_link_download().is_err());
        assert!(policy("sandbox allow-forms").allows_link_download().is_err());
        assert!(policy("sandbox allow-downloads").allows_link_download().is_ok());
        assert!(policy("sandbox ALLOW-DOWNLOADS").allows_link_download().is_ok());
        assert!(policy("sandbox allow-downloads, sandbox").allows_link_download().is_err());
        let mut meta = policy("default-src 'self'");
        meta.add_meta("sandbox", 1);
        assert!(meta.allows_link_download().is_ok());
    }

    #[test]
    fn markup_adds_policies_to_those_of_the_answer_and_takes_none_away() {
        let page = location("https://example.test/page");
        let answer = |policies: &[&str], embedder: &[&str]| {
            let owned = |list: &[&str]| list.iter().map(|value| value.to_string()).collect::<Vec<_>>();
            PolicySet::of_answer(&page, &owned(policies), &owned(embedder))
        };
        let base = answer(&["connect-src 'self', img-src 'none'", "sandbox allow-forms"], &["require-corp"]);
        assert!(base.only_adds_to(&base) && base.takes_origin() && !answer(&[], &[]).takes_origin());
        let mut more = base.clone();
        more.add_meta("script-src 'none'", 4);
        assert!(more.only_adds_to(&base) && !base.only_adds_to(&more));
        let mut again = more.clone();
        again.add_meta("font-src 'none'", 2);
        assert!(again.only_adds_to(&more));

        // One policy less, another order, another value, and each of the rest.
        for other in [answer(&[], &["require-corp"]), answer(&["connect-src 'self', img-src 'none'"], &["require-corp"]),
            answer(&["img-src 'none', connect-src 'self'", "sandbox allow-forms"], &["require-corp"]),
            answer(&["connect-src 'self', img-src *", "sandbox allow-forms"], &["require-corp"]),
            answer(&["connect-src 'self', img-src 'none'", "sandbox allow-forms allow-same-origin"], &["require-corp"]),
            answer(&["connect-src 'self', img-src 'none'", "sandbox allow-forms"], &[]),
            answer(&["connect-src 'self', img-src 'none'", "sandbox allow-forms"], &["require-corp", "credentialless"])] {
            assert!(!other.only_adds_to(&base) && !base.only_adds_to(&other));
        }
        let plain = answer(&["connect-src 'self'"], &[]);
        let elsewhere = PolicySet { origin: Some(location("https://other.test/page")), ..plain.clone() };
        assert!(!elsewhere.only_adds_to(&plain));
        // Markup names no sandbox, and its policies begin after an element.
        let mut header = plain.clone();
        header.add_header("img-src 'none'");
        assert!(!header.only_adds_to(&plain));
        let mut sandbox = plain.clone();
        sandbox.add_meta("img-src 'none'", 1);
        sandbox.policies[1].sandbox = true;
        assert!(!sandbox.only_adds_to(&plain));

        // A policy that is too long blocks everything from its place on.
        let long = format!("img-src {}", "a".repeat(MAX_POLICY_BYTES));
        let blocked = answer(&[&long], &[]);
        assert!(blocked.only_adds_to(&blocked) && blocked.takes_origin() && !answer(&[], &[]).only_adds_to(&blocked));
        let mut late = answer(&[], &[]);
        late.add_meta(&long, 6);
        assert!(late.only_adds_to(&answer(&[], &[])) && !late.only_adds_to(&blocked));
        let mut early = late.clone();
        early.add_meta(&long, 3);
        assert!(early.only_adds_to(&late) && !late.only_adds_to(&early));
    }

    #[test]
    fn sandbox_form_origin_is_opaque_without_exact_allow_same_origin() {
        assert!(policy("sandbox allow-forms").form_post_opaque_origin().unwrap());
        assert!(!policy("sandbox allow-forms allow-same-origin")
            .form_post_opaque_origin().unwrap());
        assert!(!policy("sandbox allow-forms ALLOW-SAME-ORIGIN")
            .form_post_opaque_origin().unwrap());
        assert!(policy("sandbox allow-forms allow-same-origin-extra")
            .form_post_opaque_origin().unwrap());
        assert!(policy("sandbox allow-forms allow-same-origin, sandbox allow-forms")
            .form_post_opaque_origin().unwrap());
        let mut meta = policy("form-action 'self'");
        meta.add_meta("sandbox allow-forms", 1);
        assert!(!meta.form_post_opaque_origin().unwrap());
    }

    #[test]
    fn pictures_of_the_own_server_need_no_public_address_in_a_sandbox() {
        let document = location("http://example.test/page");
        let mut rules = PolicySet::new(&document);
        rules.add_header("sandbox");
        let origin = rules.document_origin(&document).unwrap();
        assert!(origin.is_opaque() && rules.web_origin(&document).is_some() && rules.web_origin(&Location::home()).is_none());
        let [own, other] = ["http://example.test/a.png", "http://other.test/a.png"].map(|address| location(address).url.unwrap());
        assert!(rules.check_network_image(1, &origin, &own).is_ok());
        assert!(rules.check_network_image(1, &origin, &other).is_err());
        rules.add_header("img-src 'none'");
        assert!(rules.check_network_image(1, &origin, &own).is_err());
    }

    #[test]
    fn sandbox_form_permission_intersects_form_action_across_policies() {
        let target = location("https://example.test/submit");
        let mut denied = policy("sandbox; form-action 'self'");
        assert!(denied.allows_form_action(&target).unwrap_err().contains("sandbox"));
        denied.add_meta("sandbox allow-forms", 1);
        assert!(denied.allows_form_action(&target).is_err());

        let allowed = policy("sandbox allow-forms; form-action 'self'");
        assert!(allowed.allows_form_action(&target).is_ok());
        assert!(policy("sandbox allow-forms; form-action 'none'")
            .allows_form_action(&target).is_err());
        assert!(policy("sandbox allow-forms, sandbox")
            .allows_form_action(&target).is_err());
        let mut meta_only = policy("form-action 'self'");
        meta_only.add_meta("sandbox", 1);
        assert!(meta_only.allows_form_action(&target).is_ok());
    }

    #[test]
    fn form_action_redirect_skips_only_host_source_path() {
        let mut set = policy("form-action https://example.test/start");
        let start = location("https://example.test/start");
        let final_path = location("https://example.test/result");
        let foreign = location("https://other.test/result");
        let downgraded = location("http://example.test/result");
        assert!(set.allows_form_action(&start).is_ok());
        assert!(set.allows_form_action(&final_path).is_err());
        assert!(set.allows_form_action_redirected(&final_path, true).is_ok());
        assert!(set.allows_form_action_redirected(&foreign, true).is_err());
        assert!(set.allows_form_action_redirected(&downgraded, true).is_err());
        set.add_meta("form-action 'none'", 1);
        assert!(set.allows_form_action_redirected(&final_path, true).is_err());
    }

    #[test]
    fn require_corp_defers_classic_script_grants_and_credentialless_omits_credentials() {
        let same = location("https://example.test/a.js");
        let other = location("https://cdn.test/a.js");
        for value in [
            "require-corp",
            "require-corp; report-to=endpoint",
            "credentialless",
        ] {
            let mut p = policy("script-src https:");
            p.add_embedder_header(value);
            assert!(p.allows_external(1, None, &same).is_ok());
            if value.starts_with("require-corp") {
                assert!(p.allows_external(1, None, &other).is_ok());
                assert!(p.requires_corp_cross_origin_resources());
            } else {
                assert!(p.allows_external(1, None, &other).is_ok());
                assert!(p.uses_credentialless_resources());
            }
        }
        let mut p = policy("script-src https:");
        p.add_embedder_header("unsafe-none");
        assert!(p.allows_external(1, None, &other).is_ok());
        p.add_embedder_header("require-corp");
        p.add_embedder_header("unsafe-none");
        assert!(p.allows_external(1, None, &other).is_ok());
        p.add_embedder_header("credentialless");
        assert!(p.allows_external(1, None, &other).is_ok());
    }

    #[test]
    fn credentialless_modes_preserve_csp_authority() {
        use crate::http::CorsSettingsMode::{Anonymous, UseCredentials};
        let foreign_script = location("https://cdn.test/a.js");
        let foreign_style = location("https://cdn.test/a.css");
        let mut granted = policy("script-src https:; style-src https:");
        granted.add_embedder_header("credentialless");
        assert!(granted.allows_external(1, None, &foreign_script).is_ok());
        assert!(granted.allows_external_style(1, None, &foreign_style).is_ok());
        for mode in [Anonymous, UseCredentials] {
            assert!(granted.allows_script_request_redirected_with_mode(
                1, None, &foreign_script, ScriptInsertion::Parser, false, mode).is_ok());
            assert!(granted.allows_external_style_redirected_with_mode(
                1, None, &foreign_style, false, mode).is_ok());
        }
        let mut denied = policy("script-src 'self'; style-src 'self'");
        denied.add_embedder_header("credentialless");
        assert!(denied.allows_script_request_redirected_with_mode(
            1, None, &foreign_script, ScriptInsertion::Parser, false, Anonymous).is_err());
        assert!(denied.allows_external_style_redirected_with_mode(
            1, None, &foreign_style, false, Anonymous).is_err());
    }

    #[test]
    fn require_corp_defers_stylesheet_grants_and_credentialless_omits_credentials() {
        let same = location("https://example.test/screen.css");
        let foreign = location("https://cdn.test/screen.css");
        for header in ["require-corp", "credentialless", "require-corp; report-to=endpoint"] {
            let mut p = policy("style-src 'nonce-Allowed'");
            assert!(p.allows_external_style(1, Some("Allowed"), &foreign).is_ok());
            p.add_embedder_header(header);
            assert!(p.allows_external_style(1, Some("Allowed"), &same).is_ok());
            if header.starts_with("require-corp") {
                assert!(p.allows_external_style(1, Some("Allowed"), &foreign).is_ok());
                assert!(p.requires_corp_cross_origin_resources());
            } else {
                assert!(p.allows_external_style(1, Some("Allowed"), &foreign).is_ok());
                assert!(p.uses_credentialless_resources());
            }
            p.add_embedder_header("unsafe-none");
            assert!(p.allows_external_style(1, Some("Allowed"), &foreign).is_ok());
        }
        let mut p = policy("style-src https:");
        p.add_embedder_header("unsafe-none");
        assert!(p.allows_external_style(1, None, &foreign).is_ok());
    }

    #[test]
    fn style_attribute_directive_fallback_and_hash_require_unsafe_hashes() {
        let source = "color: red";
        let hash = base64(&crypto_hash::sha256(source.as_bytes()));
        assert!(policy("style-src-elem 'none'; style-src-attr 'unsafe-inline'")
            .allows_style_attribute(1, source).is_ok());
        assert!(policy("style-src 'none'; style-src-elem 'unsafe-inline'")
            .allows_style_attribute(1, source).is_err());
        assert!(policy("default-src 'none'; style-src-elem 'unsafe-inline'")
            .allows_style_attribute(1, source).is_err());
        assert!(policy("default-src 'none'; style-src-attr 'unsafe-inline'")
            .allows_style_attribute(1, source).is_ok());
        assert!(policy(&format!("style-src-attr 'sha256-{hash}'"))
            .allows_style_attribute(1, source).is_err());
        assert!(policy(&format!("style-src-attr 'unsafe-hashes' 'sha256-{hash}'"))
            .allows_style_attribute(1, source).is_ok());
        assert!(policy(&format!("style-src-attr 'unsafe-hashes' 'sha256-{hash}'"))
            .allows_style_attribute(1, "color:red").is_err());
        assert!(policy("style-src-attr 'nonce-Allowed'")
            .allows_style_attribute(1, source).is_err());
        let mut intersected = policy("style-src-attr 'unsafe-inline'");
        intersected.add_header("style-src-attr 'none'");
        assert!(intersected.allows_style_attribute(1, source).is_err());
        let mut meta = policy("style-src-attr 'unsafe-inline'");
        meta.add_meta("style-src-attr 'none'", 4);
        assert!(meta.allows_style_attribute(4, source).is_ok());
        assert!(meta.allows_style_attribute(5, source).is_err());
    }

    #[test]
    fn inline_style_connection_intersects_style_directives_nonces_and_exact_hashes() {
        let source = "#tile { opacity: .5 }";
        let hash = base64(&crypto_hash::sha256(source.as_bytes()));
        let hashed = format!("style-src-elem 'sha256-{hash}'");
        let mut set = policy("default-src 'none'; script-src 'nonce-Script'; style-src 'none'; style-src-elem 'nonce-Sheet'");
        set.add_meta(&hashed, 10);
        assert!(set.allows_inline_style(9, Some("Sheet"), "different").is_ok());
        assert!(set.allows_inline_style(usize::MAX, Some("Sheet"), source).is_ok());
        assert!(set.allows_inline_style(usize::MAX, Some("Sheet"), source.trim_end_matches('}')).is_err());
        assert!(set.allows_inline_style(usize::MAX, Some("Script"), source).is_err());
        assert!(policy("style-src 'unsafe-inline' 'strict-dynamic'").allows_inline_style(1, None, source).is_ok());
        assert!(policy("style-src 'unsafe-inline' 'nonce-Sheet'").allows_inline_style(1, None, source).is_err());
        assert!(policy("default-src 'self'").allows_inline_style(1, None, source).is_err());
        assert!(policy("default-src 'unsafe-inline'").allows_inline_style(1, None, source).is_ok());
    }

    #[test]
    fn script_csp_bare_host_inherits_document_scheme_exactly() {
        let script = location("https://cdn.example.test/app.js");
        for directive in ["script-src", "script-src-elem", "default-src"] {
            let p = policy(&format!("{directive} CDN.Example.Test"));
            assert!(p.allows_external(1, None, &script).is_ok(), "{directive}");
            for denied in [
                "http://cdn.example.test/app.js",
                "https://cdn.example.test:8443/app.js",
                "https://sub.cdn.example.test/app.js",
                "https://cdn.example.test.invalid/app.js",
            ] {
                assert!(p.allows_external(1, None, &location(denied)).is_err(), "{directive}: {denied}");
            }
            assert!(p.allows_inline(1, None, "1;").is_err());
        }
        let mut p = policy("script-src cdn.example.test");
        p.add_header("script-src 'self'");
        assert!(p.allows_external(1, None, &script).is_err());
        let mut p = policy("script-src cdn.example.test");
        p.add_embedder_header("require-corp");
        assert!(p.allows_external(1, None, &script).is_ok());
        let strict = policy("script-src cdn.example.test 'strict-dynamic'");
        assert!(strict.allows_external(1, None, &script).is_err());
        assert!(strict.allows_script_request(1, None, &script, ScriptInsertion::Created).is_ok());
        let mut http = PolicySet::new(&location("http://example.test/page"));
        http.add_header("script-src cdn.example.test:443");
        assert!(http.allows_external(1, None, &script).is_ok());
        assert!(http.allows_external(1, None, &location("http://cdn.example.test/app.js")).is_err());
        let mut local = PolicySet::new(&Location::home());
        local.add_header("script-src cdn.example.test");
        assert!(local.allows_external(1, None, &script).is_err());
        for source in ["*.other.test", "cdn.example.test/private/", "cdn.example.test:**", "cdn.example.test.", "//cdn.example.test"] {
            assert!(policy(&format!("script-src {source}")).allows_external(1, None, &script).is_err(), "{source}");
        }
    }

    #[test]
    fn stylesheet_csp_bare_host_uses_document_scheme_and_destination_port() {
        let other = location("https://assets.example.test/site.css");
        for field in ["style-src", "style-src-elem", "default-src"] {
            let p = policy(&format!("{field} AsSeTs.ExAmPlE.TeSt"));
            assert!(p.allows_external_style(1, None, &other).is_ok(), "{field}");
            for denied in [
                "http://assets.example.test/site.css",
                "https://assets.example.test:8443/site.css",
                "https://other.assets.example.test/site.css",
                "https://assets.example.test.other/site.css",
            ] {
                assert!(p.allows_external_style(1, None, &location(denied)).is_err(), "{denied}");
            }
        }
        let mut http = PolicySet::new(&location("http://example.test:8080/index"));
        http.add_header("style-src assets.example.test/");
        assert!(http.allows_external_style(1, None, &other).is_ok());
        assert!(http.allows_external_style(1, None, &location("http://assets.example.test/site.css")).is_ok());
        assert!(http.allows_external_style(1, None, &location("http://assets.example.test:8080/site.css")).is_err());
        let mut local = PolicySet::new(&Location::home());
        local.add_header("style-src assets.example.test");
        assert!(local.allows_external_style(1, None, &other).is_err());
    }

    #[test]
    fn stylesheet_csp_bare_host_preserves_other_destinations_and_refusals() {
        let target = location("https://assets.example.test/site.css");
        let mut p = policy("default-src assets.example.test:443");
        assert!(p.allows_external_style(1, None, &target).is_ok());
        assert!(p.allows_external(1, None, &target).is_ok());
        assert!(p.allows_image(1, &target).is_ok());
        assert!(p.allows_font(1, &target).is_ok());
        assert!(p.allows_media(1, &target).is_ok());
        assert!(p.allows_connect(&target).is_ok());
        assert!(p.allows_inline_style(1, None, "body{}").is_err());
        p.add_embedder_header("require-corp");
        assert!(p.allows_external_style(1, None, &target).is_ok());
        for source in [
            "assets.example.test:80", "assets.example.test:**", "assets.example.test:0",
            "assets.example.test:65536", "assets.example.test.", "assets.example.test://",
            "*.other.test", "assets.example.test/scoped/", "assets.example.test?x",
            "assets.example.test#fragment", "a@assets.example.test", "//assets.example.test",
        ] {
            assert!(policy(&format!("style-src {source}")).allows_external_style(1, None, &target).is_err(), "{source}");
        }
        let dotted = location("https://assets.example.test./sheet.css");
        for host in ["assets.example.test.", "assets.example.test.:443"] {
            assert!(policy(&format!("style-src {host}")).allows_external_style(1, None, &dotted).is_err());
        }
        assert!(policy("style-src 127.0.0.1").allows_external_style(1, None, &location("https://127.0.0.1/")).is_err());
    }

    #[test]
    fn linked_styles_use_style_fallback_nonces_and_intersecting_policies() {
        let same = location("https://example.test/screen.css");
        let other = location("https://other.test/screen.css");
        assert!(policy("default-src 'none'; style-src 'self'")
            .allows_external_style(1, None, &same)
            .is_ok());
        assert!(policy("default-src 'none'; script-src *")
            .allows_external_style(1, None, &same)
            .is_err());
        assert!(policy("style-src 'none'; style-src-elem 'self'")
            .allows_external_style(1, None, &same)
            .is_ok());
        assert!(policy("style-src *; style-src-elem 'none'")
            .allows_external_style(1, None, &same)
            .is_err());
        assert!(policy("style-src 'self'")
            .allows_external_style(1, None, &other)
            .is_err());
        assert!(policy("style-src 'nonce-One'; script-src 'nonce-Two'")
            .allows_external_style(1, Some("One"), &other)
            .is_ok());
        assert!(policy("style-src 'nonce-One'; script-src 'nonce-Two'")
            .allows_external_style(1, Some("Two"), &other)
            .is_err());
        assert!(policy("style-src 'self', style-src 'none'")
            .allows_external_style(1, None, &same)
            .is_err());
        assert!(policy("style-src 'none'; style-src *")
            .allows_external_style(1, None, &same)
            .is_err());
        let mut set = policy("style-src 'self'");
        set.add_meta("style-src 'none'", 10);
        assert!(set.allows_external_style(9, None, &same).is_ok());
        assert!(set.allows_external_style(usize::MAX, None, &same).is_err());
    }

    #[test]
    fn connect_redirect_ignores_only_host_path_and_intersects_policies() {
        let p = policy("connect-src https://example.test/assets/entry");
        let entry = location("https://example.test/assets/entry");
        let final_target = location("https://example.test/other/actual");
        assert!(p.allows_connect(&entry).is_ok());
        assert!(p.allows_connect(&final_target).is_err());
        assert!(p.allows_connect_redirected(&final_target, true).is_ok());
        assert!(p.allows_no_cors_connect_redirected(&final_target, true).is_ok());
        for denied in [
            "http://example.test/other/actual",
            "https://example.test:8443/other/actual",
            "https://other.test/other/actual",
        ] {
            assert!(p.allows_connect_redirected(&location(denied), true).is_err(), "{denied}");
        }
        let mut intersected = p.clone();
        intersected.add_header("connect-src 'none'");
        assert!(intersected.allows_connect_redirected(&final_target, true).is_err());
        let mut embedded = p.clone();
        embedded.add_embedder_header("require-corp");
        assert!(embedded.allows_no_cors_connect_redirected(
            &location("https://other.test/other/actual"), true,
        ).is_err());
    }

    #[test]
    fn media_redirect_ignores_only_host_path_and_intersects_policies() {
        let p = policy("media-src https://example.test/assets/entry.ivf");
        let entry = location("https://example.test/assets/entry.ivf");
        let final_target = location("https://example.test/other/actual.ivf");
        assert!(p.allows_media(1, &entry).is_ok());
        assert!(p.allows_media(1, &final_target).is_err());
        assert!(p.allows_media_redirected(1, &final_target, true).is_ok());
        for denied in [
            "http://example.test/other/actual.ivf",
            "https://example.test:8443/other/actual.ivf",
            "https://other.test/other/actual.ivf",
        ] {
            assert!(p.allows_media_redirected(1, &location(denied), true).is_err(), "{denied}");
        }
        let mut intersected = p.clone();
        intersected.add_header("media-src 'none'");
        assert!(intersected.allows_media_redirected(1, &final_target, true).is_err());
    }

    #[test]
    fn font_redirect_ignores_only_host_path_and_intersects_policies() {
        let p = policy("font-src https://example.test/assets/entry.ttf");
        let entry = location("https://example.test/assets/entry.ttf");
        let final_target = location("https://example.test/other/actual.ttf");
        assert!(p.allows_font(1, &entry).is_ok());
        assert!(p.allows_font(1, &final_target).is_err());
        assert!(p.allows_font_redirected(1, &final_target, true).is_ok());
        for denied in [
            "http://example.test/other/actual.ttf",
            "https://example.test:8443/other/actual.ttf",
            "https://other.test/other/actual.ttf",
        ] {
            assert!(p.allows_font_redirected(1, &location(denied), true).is_err(), "{denied}");
        }
        let mut intersected = p.clone();
        intersected.add_header("font-src 'none'");
        assert!(intersected.allows_font_redirected(1, &final_target, true).is_err());
    }

    #[test]
    fn public_image_https_admission_obeys_document_and_element_policy() {
        let page = location("https://example.test/");
        let origin = page.url.as_ref().unwrap();
        let asset = location("https://assets.other.test/images?q=tile").url.unwrap();
        let open = PolicySet::new(&page);
        assert!(open.check_network_image(1, &origin.origin(), &asset).is_ok());
        for field in ["script-src 'none'", "img-src *", "img-src https:", "default-src https:",
                      "default-src 'none'; img-src https://*.other.test"] {
            assert!(policy(field).check_network_image(1, &origin.origin(), &asset).is_ok(), "{field}");
        }
        for field in ["img-src 'self'", "default-src 'none'", "img-src https://elsewhere.test",
                      "img-src https://assets.other.test/icons/"] {
            assert!(policy(field).check_network_image(1, &origin.origin(), &asset).is_err(), "{field}");
        }
        let mut later = open.clone();
        later.add_meta("img-src 'self'", 2);
        assert!(later.check_network_image(1, &origin.origin(), &asset).is_ok());
        assert!(later.check_network_image(usize::MAX, &origin.origin(), &asset).is_err());
        assert!(open.check_network_image(1, &asset.origin(), origin).is_err());
        assert!(PolicySet::new(&Location::home()).check_network_image(1, &origin.origin(), &asset).is_err());
        let insecure = location("http://example.test/");
        assert!(PolicySet::new(&insecure).check_network_image(
            1, &insecure.url.as_ref().unwrap().origin(), &asset).is_err());
        for url in ["http://assets.other.test/", "https://assets.other.test:8443/",
                    "https://localhost/", "https://sub.localhost./", "https://printer.local/",
                    "https://intranet/", "https://127.0.0.1/", "https://[::1]/"] {
            assert!(open.check_network_image(1, &origin.origin(), &location(url).url.unwrap()).is_err(), "{url}");
        }
    }

    #[test]
    fn public_image_preflight_respects_explicit_host_and_defers_require_corp_to_response() {
        let origin = location("https://example.test/");
        let origin = origin.url.as_ref().unwrap();
        let exact = location("https://cdn.example.test/public.ppm");
        let other = location("https://other.test/public.ppm");
        let mut set = policy("img-src https://cdn.example.test");
        set.add_embedder_header("credentialless");
        assert!(set.check_network_image(1, &origin.origin(), exact.url.as_ref().unwrap()).is_ok());
        assert!(set.check_network_image(1, &origin.origin(), other.url.as_ref().unwrap()).is_err());
        set.add_embedder_header("require-corp");
        assert!(set.requires_corp_cross_origin_images());
        assert!(set.check_network_image(1, &origin.origin(), exact.url.as_ref().unwrap()).is_ok());
        set.add_embedder_header("unsafe-none");
        assert!(set.check_network_image(1, &origin.origin(), exact.url.as_ref().unwrap()).is_ok());
    }

    #[test]
    fn image_redirect_ignores_only_host_path_and_preserves_public_origin_checks() {
        let origin = location("https://example.test/");
        let origin = origin.url.as_ref().unwrap();
        let first = location("https://cdn.example.test/assets/entry.ppm");
        let final_target = location("https://cdn.example.test/other/actual.ppm");
        let exact = policy("img-src https://cdn.example.test/assets/entry.ppm");
        assert!(exact.check_network_image(1, &origin.origin(), first.url.as_ref().unwrap()).is_ok());
        assert!(exact.check_network_image(1, &origin.origin(), final_target.url.as_ref().unwrap()).is_err());
        assert!(exact.check_network_image_redirected(
            1, &origin.origin(), final_target.url.as_ref().unwrap(), true).is_ok());
        for denied in [
            "http://cdn.example.test/other/actual.ppm",
            "https://cdn.example.test:8443/other/actual.ppm",
            "https://other.example.test/other/actual.ppm",
        ] {
            assert!(exact.check_network_image_redirected(
                1, &origin.origin(), location(denied).url.as_ref().unwrap(), true).is_err(), "{denied}");
        }
        let wildcard = policy("img-src https://*.example.test/assets/entry.ppm");
        assert!(wildcard.check_network_image(
            1, &origin.origin(), final_target.url.as_ref().unwrap()).is_err());
        assert!(wildcard.check_network_image_redirected(
            1, &origin.origin(), final_target.url.as_ref().unwrap(), true).is_ok());
        let mut intersected = exact.clone();
        intersected.add_header("img-src 'self'");
        assert!(intersected.check_network_image_redirected(
            1, &origin.origin(), final_target.url.as_ref().unwrap(), true).is_err());
    }

    #[test]
    fn image_csp_bare_host_authorizes_only_exact_image_destinations() {
        let target = location("https://cdn.example.test/icons/a.webp");
        for field in ["img-src", "default-src"] {
            let p = policy(&format!("{field} CDN.example.test"));
            assert!(p.allows_image(1, &target).is_ok());
            assert!(p.allows_embedded_image(1).is_err());
            for other in [
                "http://cdn.example.test/a", "https://cdn.example.test:8080/a",
                "https://sub.cdn.example.test/a", "https://cdn.example.test.invalid/a",
            ] {
                assert!(p.allows_image(1, &location(other)).is_err(), "{other}");
            }
        }
        let mut p = policy("default-src 'none'; img-src cdn.example.test:443");
        assert!(p.allows_image(1, &target).is_ok());
        assert!(p.allows_external(1, None, &target).is_err());
        assert!(p.allows_external_style(1, None, &target).is_err());
        p.add_header("img-src 'self'");
        assert!(p.allows_image(1, &target).is_err());
        assert!(policy("default-src cdn.example.test; img-src 'none'").allows_image(1, &target).is_err());
        let mut local = PolicySet::new(&Location::home());
        local.add_header("img-src cdn.example.test");
        assert!(local.allows_image(1, &target).is_err());
        for source in ["*.other.test", "cdn.example.test/private/", "cdn.example.test:**",
            "cdn.example.test:", "cdn.example.test.", "a@cdn.example.test", "//cdn.example.test"] {
            assert!(policy(&format!("img-src {source}")).allows_image(1, &target).is_err(), "{source}");
        }
    }

    #[test]
    fn image_csp_sources_use_their_own_fallback_without_nonce_or_script_permission() {
        let same = location("https://example.test/pixel.png");
        let other = location("https://other.test/pixel.png");
        for text in ["", "img-src 'self'", "default-src 'none'; img-src 'self'", "script-src 'none'; img-src https:"] {
            assert!(policy(text).allows_image(1, &same).is_ok(), "{text}");
        }
        for text in ["default-src 'none'", "img-src 'none'; img-src *", "img-src 'self', img-src 'none'", "img-src 'nonce-One' 'unsafe-inline'", "default-src 'self'; img-src data:"] {
            assert!(policy(text).allows_image(1, &same).is_err(), "{text}");
        }
        assert!(policy("img-src 'self'").allows_image(1, &other).is_err());
        assert!(policy("img-src https:").allows_image(1, &other).is_ok());
        assert!(policy("img-src data:").allows_embedded_image(1).is_ok());
        assert!(policy("default-src data:").allows_embedded_image(1).is_ok());
        for text in ["img-src 'none'", "img-src 'self'", "img-src *", "img-src 'nonce-One'", "default-src 'none'", "img-src data:, img-src 'none'"] {
            assert!(policy(text).allows_embedded_image(1).is_err(), "{text}");
        }
        let p = policy("script-src data:; img-src data:");
        assert!(p.allows_inline(1, None, "1;").is_err());
        assert!(p.allows_external(1, None, &same).is_err());
        let mut p = policy("img-src 'self'");
        p.add_meta("img-src 'none'", 10);
        assert!(p.allows_image(9, &same).is_ok());
        assert!(p.allows_image(11, &same).is_err());
        assert!(p.allows_image(usize::MAX, &same).is_err());
        p.add_meta(&" ".repeat(MAX_POLICY_BYTES + 1), 12);
        assert!(p.allows_embedded_image(usize::MAX).is_err());
    }

    #[test]
    fn wildcard_host_source_allows_only_named_subdomains() {
        let child = location("https://cdn.example.test/app.js");
        let p = policy("script-src *.example.test");
        assert!(p.allows_external(1, None, &child).is_ok());
        for denied in ["https://example.test/app.js", "https://badexample.test/app.js",
                       "https://cdn.example.test.evil/app.js", "http://cdn.example.test/app.js",
                       "https://cdn.example.test:8443/app.js"] {
            assert!(p.allows_external(1, None, &location(denied)).is_err(), "{denied}");
        }
    }

    #[test]
    fn wildcard_host_source_respects_directives_and_other_guards() {
        let target = location("https://a.b.example.test/resource");
        for field in ["script-src", "script-src-elem", "style-src", "style-src-elem",
                      "font-src", "img-src", "media-src", "connect-src", "base-uri",
                      "form-action", "default-src"] {
            let p = policy(&format!("{field} *.example.test"));
            let allowed = match field {
                "script-src" | "script-src-elem" | "default-src" => p.allows_external(1, None, &target),
                "style-src" | "style-src-elem" => p.allows_external_style(1, None, &target),
                "font-src" => p.allows_font(1, &target),
                "img-src" => p.allows_image(1, &target),
                "media-src" => p.allows_media(1, &target),
                "connect-src" => p.allows_connect(&target),
                "base-uri" => p.allows_base(1, &target),
                "form-action" => p.allows_form_action(&target),
                _ => unreachable!(),
            };
            assert!(allowed.is_ok(), "{field}");
        }
        for source in ["*.example.test/private/", "*.*.example.test", "*.example.test:**",
                       "*.example.test:0", "*.example.test:65536", "*.127.0.0.1",
                       "*.example.test.", "*.example.test?x", "*.example.test#x",
                       "*.example.test@evil.test"] {
            assert!(policy(&format!("script-src {source}"))
                .allows_external(1, None, &target).is_err(), "{source}");
        }
        assert!(policy("script-src https://*.example.test:443/")
            .allows_external(1, None, &target).is_ok());
        assert!(policy("script-src https://*.example.test:8443")
            .allows_external(1, None, &target).is_err());
        assert!(policy("script-src http://*.example.test")
            .allows_external(1, None, &target).is_ok());
        let mut http = PolicySet::new(&location("http://example.test/page"));
        http.add_header("script-src *.example.test");
        assert!(http.allows_external(1, None, &location("http://cdn.example.test/app.js")).is_ok());
        assert!(http.allows_external(1, None, &target).is_ok());
        let mut local = PolicySet::new(&Location::home());
        local.add_header("script-src *.example.test");
        assert!(local.allows_external(1, None, &target).is_err());
        let mut intersection = policy("script-src *.example.test");
        intersection.add_header("script-src 'self'");
        assert!(intersection.allows_external(1, None, &target).is_err());
        let mut embedder = policy("script-src *.example.test");
        embedder.add_embedder_header("require-corp");
        assert!(embedder.allows_external(1, None, &target).is_ok());
        let p = policy("img-src *.example.test");
        assert!(p.allows_image(1, &target).is_ok());
        let origin = location("https://example.test/").url.unwrap();
        let image = target.url.unwrap();
        assert!(p.check_network_image(1, &origin.origin(), &image).is_ok());
    }

    #[test]
    fn any_port_source_keeps_scheme_host_and_image_network_boundaries() {
        let target = location("https://cdn.example.test:8443/resource");
        for source in ["cdn.example.test:*", "https://cdn.example.test:*",
                       "*.example.test:*", "https://*.example.test:*"] {
            let p = policy(&format!("script-src {source}"));
            assert!(p.allows_external(1, None, &target).is_ok(), "{source}");
            for denied in ["http://cdn.example.test:8443/resource",
                           "https://cdn.example.test.evil:8443/resource"] {
                assert!(p.allows_external(1, None, &location(denied)).is_err(), "{source}: {denied}");
            }
        }
        for field in ["style-src", "style-src-elem", "font-src", "img-src", "media-src",
                      "connect-src", "base-uri", "form-action", "default-src"] {
            let p = policy(&format!("{field} cdn.example.test:*"));
            let allowed = match field {
                "style-src" | "style-src-elem" => p.allows_external_style(1, None, &target),
                "font-src" => p.allows_font(1, &target),
                "img-src" => p.allows_image(1, &target),
                "media-src" => p.allows_media(1, &target),
                "connect-src" => p.allows_connect(&target),
                "base-uri" => p.allows_base(1, &target),
                "form-action" => p.allows_form_action(&target),
                "default-src" => p.allows_external(1, None, &target),
                _ => unreachable!(),
            };
            assert!(allowed.is_ok(), "{field}");
        }
        let mut http = PolicySet::new(&location("http://example.test/page"));
        http.add_header("script-src cdn.example.test:*");
        assert!(http.allows_external(1, None, &location("http://cdn.example.test:8080/resource")).is_ok());
        assert!(http.allows_external(1, None, &target).is_ok());
        assert!(policy("script-src *.example.test:*")
            .allows_external(1, None, &location("https://example.test:8443/resource")).is_err());
        let mut intersected = policy("script-src cdn.example.test:*");
        intersected.add_header("script-src 'self'");
        assert!(intersected.allows_external(1, None, &target).is_err());
        let mut local = PolicySet::new(&Location::home());
        local.add_header("script-src cdn.example.test:*");
        assert!(local.allows_external(1, None, &target).is_err());
        let image = policy("img-src cdn.example.test:*");
        assert!(image.allows_image(1, &target).is_ok());
        assert!(image.check_network_image(1, &location("https://example.test/").url.unwrap().origin(),
            target.url.as_ref().unwrap()).is_err());
        for malformed in ["cdn.example.test:**", "*.example.test:**",
                          "cdn.example.test:*/path", "https://cdn.example.test:*?q"] {
            assert!(policy(&format!("script-src {malformed}"))
                .allows_external(1, None, &target).is_err(), "{malformed}");
        }
    }

    #[test]
    fn remaining_csp_url_directives_match_explicit_bare_host() {
        let target = location("https://cdn.example.test/resource");
        let allows = |field: &str, host: &str, target: &Location| {
            let p = policy(&format!("{field} {host}"));
            match field {
                "font-src" => p.allows_font(1, target),
                "media-src" => p.allows_media(1, target),
                "connect-src" => p.allows_connect(target),
                "base-uri" => p.allows_base(1, target),
                "form-action" => p.allows_form_action(target),
                _ => unreachable!(),
            }
        };
        for field in ["font-src", "media-src", "connect-src", "base-uri", "form-action"] {
            assert!(allows(field, "CDN.Example.Test", &target).is_ok(), "{field}");
            assert!(allows(field, "cdn.example.test:443", &target).is_ok(), "{field} port");
            for denied in [
                "http://cdn.example.test/resource",
                "https://cdn.example.test:8443/resource",
                "https://sub.cdn.example.test/resource",
                "https://cdn.example.test.invalid/resource",
            ] {
                assert!(allows(field, "cdn.example.test", &location(denied)).is_err(), "{field}: {denied}");
            }
            for malformed in ["*.other.test", "cdn.example.test/private/", "cdn.example.test:**", "cdn.example.test.", "//cdn.example.test"] {
                assert!(allows(field, malformed, &target).is_err(), "{field}: {malformed}");
            }
            let mut intersected = policy(&format!("{field} cdn.example.test"));
            intersected.add_header(&format!("{field} 'none'"));
            let denied = match field {
                "font-src" => intersected.allows_font(1, &target),
                "media-src" => intersected.allows_media(1, &target),
                "connect-src" => intersected.allows_connect(&target),
                "base-uri" => intersected.allows_base(1, &target),
                "form-action" => intersected.allows_form_action(&target),
                _ => unreachable!(),
            };
            assert!(denied.is_err(), "{field} policy intersection");
        }
        let fallback = policy("default-src cdn.example.test");
        assert!(fallback.allows_font(1, &target).is_ok());
        assert!(fallback.allows_media(1, &target).is_ok());
        assert!(fallback.allows_connect(&target).is_ok());
        assert!(fallback.allows_base(1, &target).is_ok()); // No base-uri restriction.
        assert!(fallback.allows_form_action(&target).is_ok()); // No form-action fallback.
        let mut local = PolicySet::new(&Location::home());
        local.add_header("connect-src cdn.example.test");
        assert!(local.allows_connect(&target).is_err());
        let mut http = PolicySet::new(&location("http://example.test/page"));
        http.add_header("connect-src cdn.example.test:443");
        assert!(http.allows_connect(&target).is_ok());
        assert!(http.allows_connect(&location("http://cdn.example.test/resource")).is_err());
        let mut embedded = policy("connect-src cdn.example.test");
        embedded.add_embedder_header("require-corp");
        assert!(embedded.allows_no_cors_connect(&target).is_err());
    }

    #[test]
    fn fonts_use_font_src_then_default_and_all_active_policies() {
        let same = location("https://example.test/font.woff");
        let other = location("https://other.test/font.woff");
        assert!(policy("default-src 'none'; font-src 'self'")
            .allows_font(1, &same)
            .is_ok());
        assert!(policy("default-src 'none'; script-src *")
            .allows_font(1, &same)
            .is_err());
        assert!(policy("font-src 'self'").allows_font(1, &other).is_err());
        assert!(policy("font-src 'none'; font-src *")
            .allows_font(1, &same)
            .is_err());
        assert!(policy("font-src *, font-src 'none'")
            .allows_font(1, &same)
            .is_err());
        assert!(policy("font-src 'nonce-known' 'unsafe-inline'")
            .allows_font(1, &same)
            .is_err());
        let mut set = policy("font-src 'self'");
        set.add_meta("font-src 'none'", 10);
        assert!(set.allows_font(9, &same).is_ok());
        assert!(set.allows_font(usize::MAX, &same).is_err());
    }

    #[test]
    fn strict_dynamic_applies_only_to_created_external_scripts_and_intersects_policies() {
        let same = location("https://example.test/app.js");
        let other = location("https://static.test/app.js");
        let directive = "script-src 'nonce-One' 'strict-dynamic' https:";
        let mut p = policy(directive);
        let created = |p: &PolicySet, url: &Location|
            p.allows_script_request(usize::MAX, None, url, ScriptInsertion::Created);
        assert!(created(&p, &other).is_ok());
        assert!(p.allows_external(usize::MAX, None, &other).is_err());
        assert!(p.allows_inline(usize::MAX, None, "1;").is_err());
        assert!(p.allows_attribute("1;").is_err());
        p.add_header("script-src 'self'");
        assert!(created(&p, &same).is_ok());
        assert!(created(&p, &other).is_err());
        p.add_header("sandbox");
        assert!(created(&p, &same).is_err());
        let mut isolated = policy(directive);
        isolated.add_embedder_header("require-corp");
        assert!(created(&isolated, &other).is_ok());
        assert!(created(&policy("script-src 'nonce-One'"), &same).is_err());
        assert!(created(&policy("script-src 'strict-dynamic'; script-src-elem 'none'"), &same).is_err());
    }

    #[test]
    fn nonce_strict_dynamic_and_inline_override_do_not_widen_permission() {
        let same = location("https://example.test/app.js");
        let p =
            policy("script-src 'unsafe-inline' 'self' https: 'nonce-Abc123==' 'strict-dynamic'");
        assert!(p.allows_inline(1, Some("Abc123=="), "1;").is_ok());
        assert!(p.allows_external(1, Some("Abc123=="), &same).is_ok());
        for nonce in [None, Some("abc123=="), Some(""), Some("Abc123")] {
            assert!(p.allows_inline(1, nonce, "1;").is_err());
            assert!(p.allows_external(1, nonce, &same).is_err());
        }
        assert!(p.allows_attribute("1;").is_err());
        let p = policy("script-src 'unsafe-inline' 'nonce-known'");
        assert!(p.allows_inline(1, None, "1;").is_err());
        assert!(p.allows_attribute("1;").is_err());
        let p = policy("script-src 'unsafe-inline'");
        assert!(p.allows_inline(1, None, "1;").is_ok());
        assert!(p.allows_attribute("1;").is_ok());
    }

    #[test]
    fn hashes_use_exact_utf8_and_attribute_hashes_require_explicit_opt_in() {
        // Generated independently with Python hashlib/base64.
        for token in [
            "sha256-9j7udBAIvztHvUOahWCwcmpWR+AEUK32hbWe3nEzLM0=",
            "sha384-73usZ3PI2NYBpqPFgXNKzwU6+X/fdEn+QklxZilttwtDlSffo3mHBjABBvo9w00/",
            "sha512-FcTSBIJidk5b2OOfuZtOliPnEQCJQwC9UNs7q7d0vZxYytLeCnIVDebFqvuxUBDB4ISpnkrBaq4mtCg7hAYq5Q==",
        ] {
            let p = policy(&format!("script-src '{token}' 'unsafe-inline'"));
            assert!(p.allows_inline(1, None, "var approved = 1;").is_ok());
            assert!(p.allows_inline(1, None, " var approved = 1;").is_err());
            assert!(p.allows_attribute("var approved = 1;").is_err());
            assert!(p.allows_external(1, None, &location("https://example.test/app.js")).is_err());
        }
        let p = policy("script-src 'sha256--s12hfqmKX2zUdJXooBaYfNEejxBtIw3UEUlxcya87A='");
        assert!(p.allows_inline(1, None, "var café = 1;").is_ok());
        let p = policy(
            "script-src-attr 'unsafe-hashes' 'sha256-2rvfFrggTCtyF5WOiTri1gDS8Boibj4Njn0e+VCBmDI='",
        );
        assert!(p.allows_attribute("return false;").is_ok());
        assert!(p.allows_attribute("return true;").is_err());
        let p = policy("script-src 'unsafe-inline' 'sha256-abc'");
        assert!(p.allows_inline(1, None, "1;").is_err());
    }

    #[test]
    fn multiple_headers_and_comma_policies_intersect() {
        let p = policy("script-src 'nonce-One', script-src 'nonce-Two'");
        assert!(p.allows_inline(1, Some("One"), "1;").is_err());
        assert!(p.allows_inline(1, Some("Two"), "1;").is_err());
        let mut p = policy("script-src 'nonce-One' 'unsafe-hashes' 'sha256-2rvfFrggTCtyF5WOiTri1gDS8Boibj4Njn0e+VCBmDI='");
        p.add_header("script-src 'none'");
        assert!(p.allows_inline(1, Some("One"), "1;").is_err());
        assert!(p.allows_attribute("return false;").is_err());
        let p = policy("script-src 'none' 'self'");
        assert!(p
            .allows_external(1, None, &location("https://example.test/app.js"))
            .is_ok());
    }

    #[test]
    fn meta_is_forward_only_but_later_handlers_use_all_installed_policies() {
        let mut p = policy("script-src 'unsafe-inline'");
        p.add_meta("script-src 'none'", 12);
        assert!(p.allows_inline(11, None, "1;").is_ok());
        assert!(p.allows_inline(13, None, "1;").is_err());
        assert!(p.allows_attribute("1;").is_err());
        let mut p = policy("script-src 'unsafe-inline'");
        p.add_meta("sandbox; script-src 'unsafe-inline'", 2);
        assert!(p.allows_inline(3, None, "1;").is_ok());
        let mut p = PolicySet::default();
        p.add_meta("script-src 'unsafe-inline', unknown-directive", 2);
        assert!(p.allows_inline(1, None, "1;").is_ok());
        assert!(p.allows_inline(3, None, "1;").is_err());
        let p = policy("sandbox allow-scripts; script-src 'unsafe-inline'");
        assert!(p
            .allows_inline(1, None, "1;")
            .unwrap_err()
            .contains("sandbox"));
        assert!(p.allows_attribute("1;").is_err());
    }

    #[test]
    fn url_sources_keep_scheme_host_and_port_boundaries() {
        let p = policy("script-src https://other.test:8443/");
        for value in [
            "https://other.test:8443/a.js",
            "https://OTHER.test:8443/a.js",
        ] {
            assert!(p.allows_external(1, None, &location(value)).is_ok());
        }
        for value in [
            "http://other.test:8443/a.js",
            "https://other.test/a.js",
            "https://other.test.evil:8443/a.js",
        ] {
            assert!(p.allows_external(1, None, &location(value)).is_err());
        }
        let p = policy("script-src http://other.test");
        assert!(p
            .allows_external(1, None, &location("https://other.test/a.js"))
            .is_ok());
        assert!(p
            .allows_external(1, None, &location("https://other.test:444/a.js"))
            .is_err());
        let p = policy("script-src https:");
        assert!(p
            .allows_external(1, None, &location("https://other.test/a.js"))
            .is_ok());
        assert!(p
            .allows_external(1, None, &location("http://other.test/a.js"))
            .is_err());
        let p = policy("script-src 'self'");
        assert!(p
            .allows_external(1, None, &location("https://example.test:444/a.js"))
            .is_err());
    }

    #[test]
    fn base_uri_uses_its_own_directive_without_default_fallback() {
        let p = policy("default-src 'none'");
        assert!(p.allows_base(1, &location("https://other.test/")).is_ok());
        let p = policy("script-src 'nonce-One'; base-uri 'none'");
        assert!(p
            .allows_base(1, &location("https://example.test/"))
            .is_err());
        let p = policy("base-uri 'self'");
        assert!(p
            .allows_base(1, &location("https://example.test/sub/"))
            .is_ok());
        assert!(p.allows_base(1, &location("https://other.test/")).is_err());
    }

    #[test]
    fn malformed_and_unsupported_sources_never_become_broader_permissions() {
        for source in [
            "",
            "'none'",
            "'nonce-'",
            "'nonce-invalid==='",
            "'nonce-invalid value'",
            "'sha256-'",
            "'sha256-a=b'",
            "'unknown'",
            "https://example.test/private/",
            "https://example.test/path",
            "https://example.test?query",
            "https://*.example.test",
            "data:",
            "https://user@example.test",
            "https://example.test/#fragment",
        ] {
            let p = policy(&format!("script-src {source}"));
            assert!(
                p.allows_inline(1, Some("anything"), "1;").is_err(),
                "{source}"
            );
            assert!(
                p.allows_external(1, None, &location("https://example.test/app.js"))
                    .is_err(),
                "{source}"
            );
        }
    }

    #[test]
    fn parsing_limits_fail_closed_and_diagnostics_are_bounded() {
        for value in [
            format!("script-src {}", "'self' ".repeat(MAX_SOURCES + 1)),
            format!(
                "script-src 'nonce-{}' 'unsafe-inline'",
                "A".repeat(MAX_TOKEN_BYTES)
            ),
            "img-src 'self';".repeat(MAX_DIRECTIVES + 1),
            "script-src 'unsafe-inline',".repeat(MAX_POLICIES + 1),
            " ".repeat(MAX_POLICY_BYTES + 1),
        ] {
            let p = policy(&value);
            assert!(p.allows_inline(1, None, "1;").is_err());
            assert!(p.allows_attribute("1;").is_err());
            assert!(p.diagnostics.len() <= MAX_DIAGNOSTICS);
        }
        let mut p = policy("script-src 'unsafe-inline'");
        p.add_meta(&" ".repeat(MAX_POLICY_BYTES + 1), 10);
        assert!(p.allows_inline(9, None, "1;").is_ok());
        assert!(p.allows_inline(11, None, "1;").is_err());
        for _ in 0..100 {
            p.add_header(&" ".repeat(MAX_POLICY_BYTES + 1));
        }
        assert_eq!(p.diagnostics.len(), MAX_DIAGNOSTICS);
    }

    #[test]
    fn nonceability_retains_duplicate_attributes_and_rejects_dangling_markup() {
        let doc = crate::html::parse("<script nonce=One>1;</script><script nonce=One nonce=Two>2;</script><script nonce=One src=good.js SRC=bad.js>3;</script><script nonce=One x='&lt;SCRIPT evil'>4;</script><script nonce=One x='&lt;style'>5;</script><script nonce=One x='&lt;link'>6;</script>");
        let nodes: Vec<_> = doc
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                matches!(&n.kind, NodeKind::Element{tag,..} if tag=="script").then_some(i)
            })
            .collect();
        assert_eq!(nonce(&doc, nodes[0]), Some("One"));
        for &node in &nodes[1..] {
            assert_eq!(nonce(&doc, node), None);
        }
        assert_eq!(doc.attr(nodes[1], "nonce"), Some("One"));
        assert_eq!(doc.attr(nodes[2], "src"), Some("good.js"));
        assert_eq!(doc.nonce_unsafe_nodes.len(), 2);
    }
    #[test]
    fn upgrade_insecure_subresources_respects_meta_timing_and_ports() {
        let plain = location("http://example.test/asset.js");
        let mut headers = policy("upgrade-insecure-requests; script-src 'self'");
        let upgraded = headers.upgrade_resource(1, &plain).unwrap();
        assert_eq!(upgraded.url.as_ref().unwrap().display(), "https://example.test/asset.js");
        assert_eq!(plain.url.as_ref().unwrap().display(), "http://example.test/asset.js");
        let nonstandard = location("http://example.test:8443/asset.js");
        assert_eq!(headers.upgrade_resource(1, &nonstandard).unwrap().url.unwrap().display(),
            "https://example.test:8443/asset.js");
        assert_eq!(headers.upgrade_resource(1, &location("https://example.test/asset.js"))
            .unwrap().url.unwrap().display(), "https://example.test/asset.js");
        let mut meta = policy("script-src 'self'");
        meta.add_meta("upgrade-insecure-requests", 9);
        assert_eq!(meta.upgrade_resource(9, &plain).unwrap(), plain);
        assert_eq!(meta.upgrade_resource(10, &plain).unwrap(), upgraded);
        let no_directive = policy("script-src 'self'");
        assert_eq!(no_directive.upgrade_resource(1, &plain).unwrap(), plain);
        headers.add_header("upgrade-insecure-requests ignored-value");
        assert_eq!(headers.upgrade_resource(1, &plain).unwrap(), upgraded);
        let malformed = policy("upgrade-insecure-requests ignored-value");
        assert_eq!(malformed.upgrade_resource(1, &plain).unwrap(), plain);
    }

}
