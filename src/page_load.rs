//! The page side of a document load. All decoding and parsing of a received
//! document happens here, from bytes that carry no trust.
use super::document_source::{DocumentKind, ReceivedDocument};
use super::page_port::{Port, ResourceKind};
use super::page_resources::{animation_description, image_plan, load_critical_resources, load_images, LoadStats};
use super::*;

#[cfg(test)]
#[path = "page_load_tests.rs"]
mod tests;

/// What the user and the window set for the page.
#[derive(Clone, Debug)]
pub(super) struct PageOptions {
    pub(super) mode: http::FetchMode,
    /// Whether the document waits for its pictures.
    pub(super) complete: bool,
    pub(super) javascript: bool,
    pub(super) parser_async_scripts: bool,
    pub(super) images: bool,
    pub(super) media_limits: crate::media::Limits,
    pub(super) audio_limits: crate::audio::Limits,
    pub(super) stylesheet_limits: css::StylesheetLimits,
    pub(super) script_capacity: crate::javascript::limits::Capacities,
    pub(super) media_environment: Option<css::MediaEnvironment>,
    pub(super) image_environment: crate::image_selection::Environment,
}

impl PageOptions {
    pub(super) fn new(options: &LoadOptions, mode: http::FetchMode) -> Self {
        Self {
            mode,
            complete: false,
            javascript: options.javascript,
            parser_async_scripts: options.parser_async_scripts,
            images: options.images,
            media_limits: options.media_limits,
            audio_limits: options.audio_limits,
            stylesheet_limits: options.stylesheet_limits,
            script_capacity: options.script_capacity,
            media_environment: options.media_environment,
            image_environment: crate::image_selection::Environment {
                viewport_width: f64::from(options.viewport_width),
                viewport_height: f64::from(options.viewport_height),
                density: f64::from(options.density_milli) / 1000.0,
            },
        }
    }
}

struct Opened {
    raw: String,
    /// Where the bytes of an XML document stop being text, and why.
    broken: Option<(usize, String)>,
    encoding: crate::text_codec::Encoding,
    /// Set for an image document. The inner value is absent when images are off.
    image: Option<Option<image::DecodedImage>>,
    media: Option<crate::media::Asset>,
    audio: Option<Arc<crate::audio::Clip>>,
    /// Why this viewer runs no scripts.
    blocked: Option<&'static str>,
}

impl Opened {
    fn viewer(raw: String) -> Self {
        Self { raw, broken: None, encoding: crate::text_codec::Encoding::UTF8, image: None, media: None, audio: None, blocked: None }
    }
}

fn read(received: &mut ReceivedDocument, options: &PageOptions, cancel: &AtomicBool) -> Result<Opened, String> {
    let check = || check_cancel(cancel);
    let location = &received.location;
    let bytes = std::mem::take(&mut received.body);
    Ok(match received.kind {
        DocumentKind::Html | DocumentKind::Text => {
            let (raw, encoding) = document_encoding::decode(&bytes, &received.content_type,
                received.kind == DocumentKind::Html, received.text_limit, &check)?;
            Opened { encoding, ..Opened::viewer(raw) }
        }
        DocumentKind::Xml => {
            let read = document_encoding::decode_xml(&bytes, &received.content_type, received.text_limit, &check)?;
            Opened { encoding: read.encoding, broken: read.broken, ..Opened::viewer(read.text) }
        }
        DocumentKind::Image => {
            let asset = if options.images { Some(image::decode_asset_checked(&bytes, &check)?) } else { None };
            let markup = image_document_markup(&location.display(), bytes.len(),
                asset.as_ref().map(|asset| asset.bitmap.as_ref()));
            Opened { image: Some(asset), ..Opened::viewer(markup) }
        }
        DocumentKind::AudioAndVideo => {
            let asset = crate::matroska::load(bytes, options.media_limits, options.audio_limits, &check)?;
            let markup=format!("<title>Local audio and video</title><body><h1>Local audio and video</h1><p>{}</p><img id='media-frame' width='{}' height='{}'><p>Matroska / VP8 intra and PCM16, {} frames, {} Hz, {:.3} seconds. Device samples drive video time. Use Play, Pause, Stop and the seek bar below.</p></body>",escape(&location.display()),asset.video.clip.width,asset.video.clip.height,asset.video.clip.frame_count(),asset.audio.sample_rate,asset.audio.duration.as_secs_f64());
            Opened { media: Some(asset.video), audio: Some(asset.audio),
                blocked: Some("Standalone local Matroska viewer; no HTMLMediaElement/WebM capability is advertised."),
                ..Opened::viewer(markup) }
        }
        DocumentKind::Video => {
            let asset = crate::media::Clip::load(bytes, options.media_limits, &check)?;
            let markup=format!("<title>Local video</title><body><h1>Local video</h1><p>{}</p><img id='media-frame' width='{}' height='{}'><p>IVF / VP8 keyframes, {} frames, {:.3} seconds. Video only. Use Play, Pause, Stop and the seek bar below.</p></body>",escape(&location.display()),asset.clip.width,asset.clip.height,asset.clip.frame_count(),asset.clip.duration.as_secs_f64());
            Opened { media: Some(asset),
                blocked: Some("Standalone local video viewer; HTMLMediaElement and page scripts are not implemented here."),
                ..Opened::viewer(markup) }
        }
        DocumentKind::Audio => {
            let clip = Arc::new(crate::audio::Clip::parse(bytes, options.audio_limits, &check)?);
            let markup=format!("<title>Local audio</title><body><h1>Local audio</h1><p>{}</p><p>PCM WAVE, {} channels, {} Hz, {} bits, {:.3} seconds. Use Play, Pause, Stop and the seek bar below.</p></body>",escape(&location.display()),clip.channels,clip.sample_rate,clip.bits,clip.duration.as_secs_f64());
            Opened { audio: Some(clip),
                blocked: Some("Standalone local PCM audio viewer; no HTMLMediaElement capability is advertised."),
                ..Opened::viewer(markup) }
        }
    })
}

/// Decode and parse a received document, then read its policies and base address.
pub(super) fn open(
    mut received: ReceivedDocument,
    options: &PageOptions,
    network: crate::network_trace::Trace,
    cancel: &AtomicBool,
) -> Result<Loaded, String> {
    let opened = read(&mut received, options, cancel)?;
    let scripting_blocked = opened.blocked.map(str::to_owned)
        .or_else(|| (!options.javascript).then(|| "JavaScript disabled by user.".to_owned()));
    check_cancel(cancel)?;
    let plain_markup;
    let markup = if received.kind == DocumentKind::Text {
        plain_markup = format!(
            "<title>Plain text</title><body><pre style='white-space:pre-wrap'>{}</pre></body>",
            escape(&opened.raw)
        );
        &plain_markup
    } else {
        &opened.raw
    };
    let mut document = if received.kind == DocumentKind::Xml {
        let (document, problem) = html::xml::parse_page(markup, opened.broken, scripting_blocked.is_none(), &|| check_cancel(cancel))?;
        received.events.extend(problem.map(|problem| problem.to_string()));
        document
    } else {
        html::parse_loaded_document_with_scripting(markup, scripting_blocked.is_none(), &|| check_cancel(cancel))?
    };
    document.media_environment = options.media_environment;
    let media_node = opened.media.as_ref().and_then(|_| document.nodes.iter().enumerate().find_map(|(node, item)|
        (item.namespace == html::Namespace::Html && matches!(&item.kind, NodeKind::Element { tag, .. } if tag == "img")
            && document.attr(node, "id") == Some("media-frame")).then_some(node)));
    document.content_type = received.document_type;
    document.encoding = opened.encoding;
    document.response_referrer_policy = received.referrer_policy;
    let image = opened.image;
    let mut csp = csp::PolicySet::new(&received.location);
    for value in received.policies {
        csp.add_header(&value);
    }
    for value in received.embedder_policies {
        csp.add_embedder_header(&value);
    }
    received.events.push(format!("{} loaded: {}", if received.kind == DocumentKind::Xml { "XML" } else { "HTML/text" }, received.location.display()));
    let mut loaded = Loaded {
        assembled_local: false,
        document_timing: received.timing,
        document_address_space: received.address_space,
        media: opened.media,
        media_node,
        audio: opened.audio,
        network,
        base: received.location.clone(),
        base_is_document_url: true,
        location: received.location,
        request: received.request,
        cookie_same_site: received.cookie_same_site,
        document_redirected: received.redirected,
        document,
        raw: opened.raw,
        styles: HashMap::new(),
        stylesheet_cache: None,
        initial_viewport: None,
        style_bases: HashMap::new(),
        fonts: fonts::Book::empty(),
        images: HashMap::new(),
        image_densities: HashMap::new(),
        image_sources: HashMap::new(),
        responsive_images: Vec::new(),
        image_environment: options.image_environment,
        animations: HashMap::new(),
        scripts: Vec::new(),
        csp,
        scripting_blocked,
        events: received.events,
        skipped: 0,
        notice: received.notice,
    };
    if let Some(image) = image {
        loaded.events.push("IMAGE DOCUMENT: generated viewer for a binary image; Sources shows this viewer's markup. No second image request is made. HTTP image documents currently share the 2 MiB document-transfer limit.".into());
        if let Some(asset) = image {
            let node = loaded
                .document
                .nodes
                .iter()
                .position(
                    |node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "img"),
                )
                .ok_or("Image viewer is missing its image element.")?;
            loaded.events.push(format!(
                "IMAGE DOCUMENT: decoded {} x {} pixels.",
                asset.bitmap.width, asset.bitmap.height
            ));
            if let Some(animation) = asset.animation {
                loaded.events.push(animation_description(&animation));
                loaded.animations.insert(node, animation);
            }
            if let Some(notice) = asset.notice {
                loaded.events.push(format!("IMAGE DOCUMENT: {notice}"));
            }
            loaded.images.insert(node, asset.bitmap);
        } else {
            loaded.events.push(
                "IMAGE DOCUMENT: decoding and display disabled by the image preference.".into(),
            );
        }
    }
    let inert = inert_nodes(&loaded.document, true);
    for (node, item) in loaded.document.nodes.iter().enumerate() {
        if !inert[node]
            && html::html_name(item) == "meta"
            && loaded
                .document
                .attr(node, "http-equiv")
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("content-security-policy"))
            && loaded.document.attr(node, "content").is_some()
        {
            loaded
                .csp
                .add_meta(loaded.document.attr(node, "content").unwrap(), node);
        }
    }
    loaded.document.style_policy = loaded.csp.clone();
    loaded
        .events
        .extend(loaded.csp.diagnostics().iter().cloned());
    if let Some(reason) = &loaded.scripting_blocked {
        loaded.events.push(reason.clone());
    }
    for (i, node) in loaded.document.nodes.iter().enumerate() {
        if inert[i] {
            continue;
        }
        if html::html_name(node) == "base" {
            if let Some(href) = loaded.document.attr(i, "href") {
                match navigation::resolve(href, &loaded.location) {
                    Ok(base) => match loaded.csp.allows_base(i, &base) {
                        Ok(()) => {
                            loaded.events.push(format!("BASE: {}", base.display()));
                            loaded.base = base;
                            loaded.base_is_document_url = false;
                        }
                        Err(error) => loaded.events.push(format!("BASE skipped: {error}")),
                    },
                    Err(error) => loaded.events.push(format!("BASE skipped: {error}")),
                }
                break;
            }
        }
    }
    Ok(loaded)
}

/// The page side of a load, from the received bytes to the last picture. The
/// document goes out once its style sheets, fonts and scripts are here.
pub(super) fn load(
    received: ReceivedDocument,
    options: &PageOptions,
    network: crate::network_trace::Trace,
    cancel: &AtomicBool,
    port: &Port,
    deliver: &mut Deliver<'_>,
) -> Result<LoadEnd, String> {
    let started = Instant::now().checked_sub(received.waited).unwrap_or_else(Instant::now);
    let mut loaded = open(received, options, network, cancel)?;
    port.policies(&loaded.csp);
    let mut stats = LoadStats::new(started);
    let (mut image_plan, responsive_images) = image_plan(
        &loaded.document,
        loaded.scripting_blocked.is_none(),
        options.image_environment,
        &mut loaded.events,
    );
    loaded.responsive_images = responsive_images;
    loaded.image_densities = image_plan
        .iter()
        .map(|image| (image.node, image.density))
        .collect();
    loaded.image_sources = image_plan.iter().map(|image| {
        let source = if crate::image_data::is_data(&image.target) { image.target.clone() }
            else { navigation::resolve(&image.target, &loaded.base).map(|target| target.display()).unwrap_or_else(|_| image.target.clone()) };
        (image.node, source)
    }).collect();
    if !options.images {
        for image in &image_plan {
            if let Ok(resolved) = navigation::resolve(&image.target, &loaded.base) {
                if let Some(url) = resolved.url {
                    port.blocked(&url.display(), ResourceKind::Image, "Images disabled by user.");
                }
            }
        }
        stats.skipped += image_plan.len();
        loaded.events.push(format!(
            "Images disabled by user: {} image reference(s) skipped before fetching or decoding.",
            image_plan.len()
        ));
        image_plan.clear();
    }
    load_critical_resources(&mut loaded, &mut stats, cancel, port, options.mode, options.script_capacity, options.stylesheet_limits, options.parser_async_scripts)?;
    check_cancel(cancel)?;
    loaded.events.push(format!(
        "DISPLAY READY: {} ms after document request; CSS, fonts and classic script sources ready; images load afterward.",
        started.elapsed().as_millis()
    ));
    let base = loaded.base.clone();
    let origin = loaded.location.url.clone();
    let image_policy = loaded.csp.clone();
    let notice = loaded.notice.clone();
    if let Some(scripts) = loaded.document.parser_async_scripts.as_ref().filter(|scripts| !scripts.entries.is_empty()) {
        scripts.network.allowance.state.lock().unwrap().unspent = stats.remaining_bytes();
        stats.shared_network_remaining = Some(scripts.network.allowance.clone());
    }
    loaded.skipped = stats.skipped;
    // Whoever gets a part of the load also finds its entries in the network view.
    let mut deliver = |delivery| { port.settle()?; deliver(delivery) };
    let mut waiting = Some(Box::new(loaded));
    if !options.complete {
        deliver(Delivery::Document(waiting.take().expect("the document of this load")))?;
    }
    load_images(
        &image_plan,
        &base,
        origin.as_ref(),
        &image_policy,
        &mut stats,
        cancel,
        port,
        &mut |delivery| match (&mut waiting, delivery) {
            (Some(loaded), Delivery::Images(update)) => {
                loaded.images.extend(update.images);
                loaded.animations.extend(update.animations);
                loaded.events.extend(update.events);
                Ok(())
            }
            (_, delivery) => deliver(delivery),
        },
    )?;
    check_cancel(cancel)?;
    let mut events = Vec::new();
    if stats.omitted_messages > 0 {
        events.push(format!(
            "{} repeated/additional resource messages omitted.",
            stats.omitted_messages
        ));
    }
    let total = started.elapsed();
    events.push(format!(
        "LOAD TIMING: document/parse {} ms; resources {} ms; total {} ms. {} resource attempts; {} reused references ({} earlier failures). Reuse ends with this document load.",
        stats.document_ready.as_millis(), total.saturating_sub(stats.document_ready).as_millis(), total.as_millis(), stats.attempts, stats.reused, stats.reused_failures
    ));
    events.push("Classic JavaScript uses a bounded subset after document parsing. Session cookies stay in memory with host-only/Domain scope and bundled public-suffix boundaries. No HTTP authentication, referrer header, frames, CSS imports, speculative requests or telemetry. Linked stylesheets use ordinary or explicit CORS checks according to the element. Top-level Location can navigate to another HTTPS site. Automatic redirects stay on the selected origin. Classic scripts may cross origins only over HTTPS from HTTPS pages, with CSP and request checks at each hop. Marked scripts require CORS authorization and use the selected credential mode. Unmarked scripts omit credentials after origin exit.".to_owned());
    if let Some(mut loaded) = waiting {
        loaded.events.append(&mut events);
        loaded.skipped = stats.skipped;
        deliver(Delivery::Document(loaded))?;
    }
    Ok(LoadEnd {
        download: false,
        events,
        skipped: stats.skipped,
        notice,
    })
}

fn image_document_markup(address: &str, bytes: usize, bitmap: Option<&Bitmap>) -> String {
    // This image node deliberately has no src: its already-decoded pixels are
    // attached directly. Opening an image must never refetch it as an asset.
    let name = address
        .split(['?', '#'])
        .next()
        .unwrap_or(address)
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or("Image");
    let name = escape(&name.chars().take(160).collect::<String>());
    let detail = bitmap.map_or_else(
        || "Image display is disabled in Settings.".to_owned(),
        |image| {
            format!(
                "{} × {} pixels · {} bytes · Ctrl+plus/minus zooms",
                image.width, image.height, bytes
            )
        },
    );
    format!("<!doctype html><html><head><title>{name} — Image</title><style>body{{margin:0;padding:24px;background:#eef2f3;color:#183444;font-family:system-ui,sans-serif}}h1{{font-size:20px;margin:0 0 8px}}p{{font-size:14px;margin:0 0 24px}}img{{display:block;margin:auto;max-width:100%;height:auto;background:#ffffff}}</style></head><body><h1>{name}</h1><p>{detail}</p><img alt='Image display disabled'></body></html>")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
