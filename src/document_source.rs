//! The network side of a document load. It ends with one record of bytes and
//! response facts. Nothing here decodes or parses the document.
use super::*;

/// How the page side reads the bytes of a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DocumentKind {
    Html,
    /// XHTML, SVG and every other type in the XML syntax.
    Xml,
    Text,
    Image,
    /// Local files with a built-in viewer.
    Video,
    Audio,
    AudioAndVideo,
}

/// Everything the page side needs to open a document. Only plain data belongs
/// here: no tree, no decoded text or pixels, no lock and no connection.
#[derive(Clone, Debug)]
pub(super) struct ReceivedDocument {
    pub kind: DocumentKind,
    pub body: Vec<u8>,
    /// The most text that `body` may decode to.
    pub text_limit: usize,
    /// The Content-Type field as received. Empty for a local file.
    pub content_type: String,
    /// The type that the document reports.
    pub document_type: String,
    pub location: Location,
    pub request: http::Request,
    pub redirected: bool,
    pub cookie_same_site: bool,
    pub timing: Option<crate::network_trace::DocumentTiming>,
    pub address_space: Option<http::AddressSpace>,
    pub policies: Vec<String>,
    pub embedder_policies: Vec<String>,
    pub referrer_policy: Option<http::script_referrer::Policy>,
    /// The set of style sheets that the response prefers, or nothing.
    pub default_style: String,
    /// The one language that the response is meant for, or nothing.
    pub language: String,
    pub notice: String,
    pub events: Vec<String>,
    /// The time since the document was requested.
    pub waited: Duration,
}

pub(super) enum Received {
    Document(Box<ReceivedDocument>),
    Download(LoadEnd),
}

#[allow(clippy::too_many_arguments)]
pub(super) fn receive(
    initial: Location,
    request: &http::Request,
    cancel: &Arc<AtomicBool>,
    progress: &dyn Fn(String),
    pool: &http::Pool<'_>,
    mode: http::FetchMode,
    options: &LoadOptions,
    upgrade_form_redirects: bool,
    cross_origin: bool,
    network: &crate::network_trace::Trace,
    deliver: &mut Deliver<'_>,
) -> Result<Received, String> {
    let mut events = Vec::new();
    events.push(options.blocking.description());
    if mode == http::FetchMode::FullReload {
        events.push("FULL RELOAD: re-fetch the document and all supported resources; Cache-Control: no-cache; Pragma: no-cache. No browser cache is implemented yet.".to_owned());
    }
    let received = if initial.url.is_some() {
        receive_response(initial, request, progress, pool, mode, upgrade_form_redirects, cross_origin, network, deliver, events)?
    } else {
        Received::Document(Box::new(read_file(initial, options, cancel, events)?))
    };
    Ok(received)
}

#[allow(clippy::too_many_arguments)]
fn receive_response(
    mut location: Location,
    request: &http::Request,
    progress: &dyn Fn(String),
    pool: &http::Pool<'_>,
    mode: http::FetchMode,
    upgrade_form_redirects: bool,
    cross_origin: bool,
    network: &crate::network_trace::Trace,
    deliver: &mut Deliver<'_>,
    mut events: Vec<String>,
) -> Result<Received, String> {
    let url = location.url.clone().ok_or("The document has no web address.")?;
    progress(format!("Loading {}", url.display()));
    let response = pool.fetch(http::Fetch { cache: mode, upgrade_insecure: upgrade_form_redirects, ..http::Fetch::document(&url, request) })?;
    let address_space = pool.document_address_space()?;
    network.bind_document_address(response.url.origin(), address_space)?;
    if document_attachment(crate::downloads::unambiguous_disposition(&response.headers), cross_origin)? {
        let events = response.events.clone();
        deliver(Delivery::Download(Box::new(response)))?;
        return Ok(Received::Download(LoadEnd {
            download: true,
            events,
            skipped: 0,
            notice: String::new(),
        }));
    }
    if matches!(response.status, 204 | 205) {
        // The server did what was asked and has nothing to show for it.
        // https://www.rfc-editor.org/rfc/rfc9110#section-15.3.5
        return Ok(Received::Download(LoadEnd {
            download: true,
            events: response.events,
            skipped: 0,
            notice: format!("HTTP {} supplied no new document; the current page is retained.", response.status),
        }));
    }
    if response.status == 304 {
        return Err("HTTP 304 requires a cached response, and this build has no HTTP cache; the current page is retained.".to_owned());
    }
    let content_type = http::response_content_type(&response.headers).unwrap_or("").to_owned();
    let fields = |wanted: &str| response.headers.iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case(wanted))
        .map(|(_, value)| value.clone())
        .collect::<Vec<_>>();
    let policies = fields("content-security-policy");
    let embedder_policies = fields("cross-origin-embedder-policy");
    // Each field changes the name, so the last one counts.
    // https://www.w3.org/TR/cssom-1/#the-default-style-header
    let default_style = fields("default-style").pop().unwrap_or_default();
    let language = crate::language_tag::of_response(fields("content-language").iter().map(String::as_str)).unwrap_or_default().to_owned();
    if response
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-security-policy-report-only"))
    {
        events.push("Content-Security-Policy-Report-Only is present; it does not block scripts. Report-only violation evaluation and reporting are not implemented.".to_owned());
    }
    let mime = media_type(&content_type);
    let xml = xml_type(&mime);
    let image = !xml && mime.starts_with("image/");
    if !mime.is_empty() && mime != "text/html" && mime != "text/plain" && !image && !xml {
        return Err(format!("This build cannot display document type {mime}. HTML, XML, plain text and supported image formats can be opened."));
    }
    // A headerless navigation may use the legacy HTML fallback only if
    // its response has not opted out of scriptable MIME sniffing.
    let nosniff = response.headers.iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("x-content-type-options"))
        .flat_map(|(_, value)| http::comma_separated_field_members(value))
        .next()
        .is_some_and(|value| value.trim_matches([' ', '\t']).eq_ignore_ascii_case("nosniff"));
    let kind = if xml {
        DocumentKind::Xml
    } else if image {
        DocumentKind::Image
    } else if mime == "text/plain" || (mime.is_empty() && nosniff) {
        DocumentKind::Text
    } else {
        DocumentKind::Html
    };
    let document_type = match kind {
        DocumentKind::Text => "text/plain".into(),
        _ if mime.is_empty() => "text/html".into(),
        _ => mime,
    };
    let notice = if let Some(protocol) = response.protocol {
        format!(
            "HTTP {} | {protocol} | Certificate verified",
            response.status
        )
    } else {
        format!("HTTP {} | Unencrypted connection", response.status)
    };
    let referrer_policy = http::script_referrer::Policy::from_headers(&response.headers);
    events.extend(response.events);
    location.url = Some(response.url);
    if response.fragment.is_some() {
        location.fragment = response.fragment;
    }
    events.push(format!(
        "DOCUMENT: HTTP {}, {} bytes, {}",
        response.status,
        response.body.len(),
        location.display()
    ));
    Ok(Received::Document(Box::new(ReceivedDocument {
        kind,
        body: response.body,
        text_limit: MAX_NETWORK_TEXT_BYTES,
        content_type,
        document_type,
        location,
        request: if response.request_is_post { request.clone() } else { http::Request::Get },
        redirected: response.redirected,
        cookie_same_site: response.cookie_same_site,
        timing: response.document_timing,
        address_space: Some(address_space),
        policies,
        embedder_policies,
        referrer_policy,
        default_style,
        language,
        notice,
        events,
        waited: Duration::ZERO,
    })))
}

/// https://mimesniff.spec.whatwg.org/#xml-mime-type
fn xml_type(mime: &str) -> bool {
    matches!(mime, "text/xml" | "application/xml") || mime.split_once('/').is_some_and(|(_, subtype)| subtype.ends_with("+xml"))
}

/// A local file, or the start page when the location names no file.
fn read_file(location: Location, options: &LoadOptions, cancel: &AtomicBool, events: Vec<String>) -> Result<ReceivedDocument, String> {
    let (kind, document_type) = location.path.as_deref().map_or((DocumentKind::Html, "text/html"), file_kind);
    let (media, audio) = (options.media_limits.input_bytes, options.audio_limits.input_bytes);
    let text_limit = if kind == DocumentKind::Text { MAX_LOCAL_PLAIN_TEXT_BYTES } else { MAX_LOCAL_HTML_BYTES };
    let body = if location.path.is_none() {
        include_bytes!("../pages/start.html").to_vec()
    } else {
        match kind {
            DocumentKind::Video => read_local_media_location(&location, media, cancel)?,
            DocumentKind::Audio => read_local_media_location(&location, audio, cancel)?,
            DocumentKind::AudioAndVideo => read_local_media_location(&location, media.min(audio), cancel)?,
            DocumentKind::Image => navigation::read_limited_location(&location, image::MAX_INPUT_BYTES)?,
            DocumentKind::Html | DocumentKind::Xml | DocumentKind::Text => navigation::read_limited_location(&location, text_limit)?,
        }
    };
    Ok(ReceivedDocument {
        kind,
        body,
        text_limit,
        content_type: String::new(),
        document_type: document_type.to_owned(),
        location,
        request: http::Request::Get,
        redirected: false,
        cookie_same_site: false,
        timing: None,
        address_space: None,
        policies: Vec::new(),
        embedder_policies: Vec::new(),
        referrer_policy: None,
        default_style: String::new(),
        language: String::new(),
        notice: String::new(),
        events,
        waited: Duration::ZERO,
    })
}

fn file_kind(path: &std::path::Path) -> (DocumentKind, &'static str) {
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or("").to_ascii_lowercase();
    match extension.as_str() {
        "ivf" => (DocumentKind::Video, "video/x-ivf"),
        "wav" => (DocumentKind::Audio, "audio/wav"),
        "mkv" => (DocumentKind::AudioAndVideo, "video/x-matroska"),
        "txt" => (DocumentKind::Text, "text/plain"),
        "xhtml" | "xht" => (DocumentKind::Xml, "application/xhtml+xml"),
        "svg" | "svgz" => (DocumentKind::Xml, "image/svg+xml"),
        "xml" => (DocumentKind::Xml, "text/xml"),
        _ => image_file_type(path).map_or((DocumentKind::Html, "text/html"), |mime| (DocumentKind::Image, mime)),
    }
}

fn image_file_type(path: &std::path::Path) -> Option<&'static str> {
    // Recognition routes unsupported formats to a decoder error, never HTML.
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "apng" => "image/apng",
            "jpg" | "jpeg" | "jpe" | "jfif" => "image/jpeg",
            "gif" => "image/gif",
            "bmp" | "dib" => "image/bmp",
            "ico" | "cur" => "image/vnd.microsoft.icon",
            "ppm" => "image/x-portable-pixmap",
            "pbm" => "image/x-portable-bitmap",
            "pgm" => "image/x-portable-graymap",
            "pnm" => "image/x-portable-anymap",
            "pam" => "image/x-portable-arbitrarymap",
            "qoi" => "image/qoi",
            "webp" => "image/webp",
            "avif" => "image/avif",
            "jxl" => "image/jxl",
            "tif" | "tiff" => "image/tiff",
            "tga" => "image/x-tga",
            "pcx" => "image/x-pcx",
            "heic" => "image/heic",
            "heif" => "image/heif",
            _ => return None,
        },
    )
}
