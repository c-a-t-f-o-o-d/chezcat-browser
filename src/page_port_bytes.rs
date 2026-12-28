//! The byte forms of what the two sides of a page load tell each other.
use super::super::document_source::{DocumentKind, ReceivedDocument};
use super::super::page_load::PageOptions;
use super::super::{FirstView, ViewportRequest};
use super::*;
use crate::audio::Limits as AudioLimits;
use crate::css::StylesheetLimits;
use crate::http::AddressSpace;
use crate::image_selection::Environment;
use crate::javascript::limits::Capacities;
use crate::media::{Asset, Limits as MediaLimits};
use crate::wire::{across_line, check, wire, Pick, Wire};

wire!(enum ResourceKind { Script, Stylesheet, Font, Image });
wire!(struct WantedText { url, node, nonce, cors, limit, direct });
wire!(struct WantedImage { url, node, marks });
wire!(enum Ask {
    Policies(policies), Check(url), Script(wanted), Stylesheet(wanted), Font { url, limit }, Images { wanted, limit }, File { location, limit },
    Progress(message), Blocked { address, kind, reason }, Reused { address, kind, failed }, Budget { scripts, unspent }, Unspent, Deliver(part),
});
wire!(enum Part { Document(loaded), Images(update) });
wire!(struct Fetched { url, status, headers, body, events, received_bytes, muted_errors, integrity_eligible, hops });
wire!(struct Refused { message, received_bytes });
wire!(enum Answer { Done(result), Fetched(result), Images(images), File(result), Unspent(bytes) });

wire!(struct Loaded<D> {
    assembled_local, document_timing, document_address_space, media, media_node, audio, location, request, cookie_same_site,
    document_redirected, base, base_is_document_url, document, raw, styles, style_bases, fonts, images, image_densities, image_sources,
    image_environment, animations, scripts, csp, scripting_blocked, events, skipped, notice,
} apart { network, stylesheet_cache, initial_viewport });
wire!(struct ImageUpdate { images, files, animations, outcomes, events, skipped });
wire!(struct LoadEnd { download, events, skipped, notice });
wire!(enum AddressSpace { Loopback, Local, Public });
wire!(struct Environment { viewport_width, viewport_height, density });
wire!(struct Asset { clip, first, initial_index });

wire!(enum DocumentKind { Html, Xml, Text, Image, Video, Audio, AudioAndVideo });
wire!(struct ReceivedDocument {
    kind, body, text_limit, content_type, document_type, location, request, redirected, cookie_same_site, timing, address_space, policies,
    embedder_policies, referrer_policy, default_style, language, notice, events, waited,
});
wire!(struct PageOptions {
    mode, complete, javascript, parser_async_scripts, images, media_limits, audio_limits, stylesheet_limits, script_capacity,
    media_environment, image_environment,
});
wire!(enum FirstView { Nothing, Styles, Layout(viewport) });
wire!(struct ViewportRequest { width, height, zoom, base_fonts, inline });
wire!(struct MediaLimits { input_bytes, frame_bytes, frames, decode_frames, decode_work, pixels, duration });
wire!(struct AudioLimits { input_bytes, channels, sample_rate, duration, block_frames });
wire!(struct StylesheetLimits { sheet_bytes, document_bytes, rules });
wire!(struct Capacities {
    test_expression_frames, test_function_syntax_depth, test_native_parser_depth, functions, programs, test_loader_program_count,
    environments, bindings, arguments, source_bytes, string_bytes, tokens, ast_nodes, compilation_bytes, retained_source,
    script_storage_bytes, retained_ast, retained_regexp, property_bytes, promises, promise_jobs,
});

/// What the network side gets of a question. A window that lays its pages out
/// itself has no page side of its own. The layout that was made for it stays
/// as it is.
pub(super) fn asked(side: Side, mut question: Ask) -> Ask {
    let kept = match &mut question {
        Ask::Deliver(Part::Document(loaded)) => (loaded.stylesheet_cache.take(), loaded.initial_viewport.take()),
        _ => (None, None),
    };
    let mut question = across_line(side, question);
    if let Ask::Deliver(Part::Document(loaded)) = &mut question { (loaded.stylesheet_cache, loaded.initial_viewport) = kept; }
    question
}

/// Every question, answer and beginning of a page load goes to bytes and back,
/// with every variant of every type in it.
#[test]
fn a_page_load_survives_as_bytes() {
    let mut pick = Pick::default();
    for round in 0.. {
        if round >= 200 && pick.unseen().is_empty() { break; }
        assert!(round < 5_000, "never chosen: {:?}", pick.unseen());
        check(&Ask::any(&mut pick), Ask::write, Ask::read);
        check(&Answer::any(&mut pick), Answer::write, Answer::read);
        check(&LoadEnd::any(&mut pick), LoadEnd::write, LoadEnd::read);
        if round % 8 == 0 {
            type Start = (ReceivedDocument, PageOptions, FirstView);
            check(&Start::any(&mut pick), Start::write, Start::read);
        }
    }
}
