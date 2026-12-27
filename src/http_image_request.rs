//! Requests for the files of images.
//! https://html.spec.whatwg.org/multipage/images.html#update-the-image-data
use super::*;
use script_referrer::{Policy, Spec};

/// Which of the waiting images is requested first. Other values of the
/// attribute, and none, leave the choice to the browser.
/// https://html.spec.whatwg.org/multipage/urls-and-fetching.html#fetch-priority-attributes
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Priority { Low, #[default] Auto, High }

impl Priority {
    pub(crate) fn from_attribute(value: Option<&str>) -> Self {
        match value {
            Some(value) if value.eq_ignore_ascii_case("high") => Self::High,
            Some(value) if value.eq_ignore_ascii_case("low") => Self::Low,
            _ => Self::Auto,
        }
    }

    /// An `input` that shows an image has no such attribute.
    pub(crate) fn of(doc: &crate::html::Document, node: usize) -> Self {
        let image = crate::html::html_name(&doc.nodes[node]) == "img";
        Self::from_attribute(doc.attr(node, "fetchpriority").filter(|_| image))
    }
}

/// What the attributes of an image and its document say about its request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ImageMarks {
    pub cors: CorsSettingsMode,
    pub referrer: Policy,
    pub priority: Priority,
}

impl ImageMarks {
    /// No `crossorigin` attribute, and nothing about the page.
    pub(crate) const PLAIN: Self = Self { cors: CorsSettingsMode::NoCors, referrer: Policy::NoReferrer, priority: Priority::Auto };

    /// `inherited` is the policy of the document, if it has one.
    pub(crate) fn new(crossorigin: Option<&str>, referrerpolicy: Option<&str>, inherited: Option<Policy>) -> Self {
        Self {
            cors: CorsSettingsMode::from_attribute(crossorigin),
            referrer: referrerpolicy.and_then(Policy::from_attribute).or(inherited).unwrap_or(Policy::StrictOriginWhenCrossOrigin),
            priority: Priority::Auto,
        }
    }

    /// The marks of an image in its document, as the document is now.
    pub(crate) fn of(doc: &crate::html::Document, node: usize) -> Self {
        Self { priority: Priority::of(doc, node), ..Self::new(doc.attr(node, "crossorigin"), doc.attr(node, "referrerpolicy"), doc.referrer_policy()) }
    }

    /// Files that came in different modes do not stand for each other.
    pub(crate) fn cache_kind(self) -> &'static str {
        match self.cors {
            CorsSettingsMode::NoCors => "IMAGE",
            CorsSettingsMode::Anonymous => "IMAGE CORS",
            CorsSettingsMode::UseCredentials => "IMAGE CREDENTIALS",
        }
    }
}

/// The name of a file among those that the images of a document have loaded.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ImageKey { pub address: String, pub cors: CorsSettingsMode }

impl ImageKey {
    pub(crate) fn new(target: &crate::navigation::Location, marks: ImageMarks) -> Self {
        Self { address: target.display(), cors: marks.cors }
    }
}

/// Why a page may show the file of another origin.
#[derive(Clone, Copy)]
pub(super) enum Embedding {
    /// Without CORS, by the rules for files that a page only displays.
    Display { require_corp: bool },
    /// The response has to pass the CORS check.
    Cors,
}

impl Pool<'_> {
    /// Fetch the file of an image. The policy of the page is asked for every
    /// address. Without `crossorigin` cookies are for the server of the page
    /// only, and not after a redirect has left it. With it the CORS checks
    /// decide at every address.
    /// `document` is the address that a referrer names.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fetch_image(
        &self, url: &HttpUrl, limit: usize, origin: &Origin, mode: FetchMode,
        kind: &'static str, policy: &crate::csp::PolicySet, node: usize, marks: ImageMarks, document: Option<&HttpUrl>,
    ) -> Result<Response, String> {
        let seen_first_hop = AtomicBool::new(false);
        let guard = |target: &HttpUrl| {
            let redirected = seen_first_hop.swap(true, Ordering::Relaxed);
            policy.check_network_image_redirected(node, origin, target, redirected)
        };
        let upgrade = policy.upgrades_insecure_requests(node)?;
        // A document with an opaque origin has no referrer.
        let referrer = Spec::from_secure_document(marks.referrer);
        let referrer = document.filter(|document| origin.owns(document)).map(|document| referrer.hops(document));
        let resource = match marks.cors.cors_config(origin) {
            Some(config) => ResourceFetch::CorsImage(config, referrer),
            None => ResourceFetch::DisplayImage(origin, policy.requires_corp_cross_origin_images(), referrer),
        };
        fetch_in_pool_upgraded(self, url, &Request::Get, BodyLimits::uniform(limit), None, mode,
            true, kind, false, None, Some(&guard), Some(resource), upgrade)
    }
}

#[cfg(test)]
#[path = "http_image_request_tests.rs"]
mod tests;
