//! The page side of a document load. All decoding and parsing of a received
//! document happens here, from bytes that carry no trust.
use super::document_source::{DocumentKind, ReceivedDocument};
use super::*;

#[cfg(test)]
#[path = "page_load_tests.rs"]
mod tests;

struct Opened {
    raw: String,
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
        Self { raw, encoding: crate::text_codec::Encoding::UTF8, image: None, media: None, audio: None, blocked: None }
    }
}

fn read(received: &mut ReceivedDocument, options: &LoadOptions, cancel: &AtomicBool) -> Result<Opened, String> {
    let check = || check_cancel(cancel);
    let location = &received.location;
    let bytes = std::mem::take(&mut received.body);
    Ok(match received.kind {
        DocumentKind::Html | DocumentKind::Text => {
            let (raw, encoding) = document_encoding::decode(&bytes, &received.content_type,
                received.kind == DocumentKind::Html, received.text_limit, &check)?;
            Opened { encoding, ..Opened::viewer(raw) }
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
    options: &LoadOptions,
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
    let mut document = html::parse_loaded_document_with_scripting(markup, scripting_blocked.is_none(), &|| check_cancel(cancel))?;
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
    received.events.push(format!("HTML/text loaded: {}", received.location.display()));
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
        image_environment: crate::image_selection::Environment {
            viewport_width: f64::from(options.viewport_width),
            viewport_height: f64::from(options.viewport_height),
            density: f64::from(options.density_milli) / 1000.0,
        },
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
