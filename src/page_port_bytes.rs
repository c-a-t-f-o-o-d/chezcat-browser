//! The byte forms of what the two sides of a page load tell each other.
use super::super::document_source::{DocumentKind, ReceivedDocument};
use super::super::page_load::PageOptions;
use super::super::{FirstView, ViewportRequest};
use super::*;
use crate::css::StylesheetLimits;
use crate::http::AddressSpace;
use crate::image_selection::Environment;
use crate::javascript::limits::Capacities;
use crate::loader::page_process::lines::{Link, LOADS};
use crate::wire::{wire, Broken, Input, Wire};
#[cfg(test)]
use crate::wire::check;
#[cfg(test)]
use crate::wire::{across_line, Pick};
use std::sync::{atomic::AtomicU64, Mutex};

wire!(enum ResourceKind { Script, Stylesheet, Font, Image });
wire!(struct WantedText { url, node, nonce, cors, limit, direct });
wire!(struct WantedImage { url, node, marks });
wire!(enum Ask {
    Policies(policies), Check(url), Script(wanted), Stylesheet(wanted), Font { url, limit }, Images { wanted, limit }, File { location, limit },
    Progress(message), Blocked { address, kind, reason }, Reused { address, kind, failed }, Budget(unspent), Unspent, Deliver(part),
});
wire!(enum Part { Document(loaded), Images(update) });
wire!(struct Fetched { url, status, headers, body, events, received_bytes, muted_errors, integrity_eligible, hops });
wire!(struct Refused { message, received_bytes });
wire!(enum Answer { Done(result), Fetched(result), Images(images), File(result), Unspent(bytes) });

wire!(struct Loaded<D> {
    assembled_local, document_timing, document_address_space, media, media_node, audio, location, request, cookie_same_site,
    document_redirected, base, base_is_document_url, document, raw, styles, style_bases, fonts, images, image_densities, image_sources,
    image_environment, animations, scripts, csp, scripting_blocked, events, skipped, notice,
} apart { network, allowance, stylesheet_cache, initial_viewport });
wire!(struct ImageUpdate { images, files, animations, outcomes, events, skipped });
wire!(struct LoadEnd { download, events, skipped, notice });
wire!(enum AddressSpace { Loopback, Local, Public });
wire!(struct Environment { viewport_width, viewport_height, density });

wire!(enum DocumentKind { Html, Xml, Text, Image, Video, Audio, AudioAndVideo });
wire!(struct ReceivedDocument {
    kind, body, text_limit, content_type, document_type, location, request, redirected, cookie_same_site, timing, address_space, policies,
    embedder_policies, referrer_policy, default_style, language, notice, events, waited,
});
wire!(struct PageOptions {
    complete, javascript, parser_async_scripts, images, media_limits, audio_limits, stylesheet_limits, script_capacity,
    media_environment, image_environment,
});
wire!(enum FirstView { Nothing, Styles, Layout(viewport) });
wire!(struct ViewportRequest { width, height, zoom, base_fonts, inline });
wire!(struct StylesheetLimits { sheet_bytes, document_bytes, rules });
wire!(struct Capacities {
    #[cfg(test)] test_expression_frames, #[cfg(test)] test_function_syntax_depth, #[cfg(test)] test_native_parser_depth, functions,
    #[cfg(test)] programs, #[cfg(test)] test_loader_program_count,
    environments, bindings, arguments, source_bytes, string_bytes, tokens, ast_nodes, compilation_bytes, retained_source,
    script_storage_bytes, retained_ast, retained_regexp, property_bytes, promises, promise_jobs,
});

/// What the network side gets of a question. A window that lays its pages out
/// itself has no page side of its own. The layout that was made for it stays
/// as it is.
#[cfg(test)]
pub(super) fn asked(side: Side, mut question: Ask) -> Ask {
    let kept = match &mut question {
        Ask::Deliver(Part::Document(loaded)) => (loaded.stylesheet_cache.take(), loaded.initial_viewport.take()),
        _ => (None, None),
    };
    let mut question = across_line(side, question);
    if let Ask::Deliver(Part::Document(loaded)) = &mut question { (loaded.stylesheet_cache, loaded.initial_viewport) = kept; }
    question
}

type Start = (ReceivedDocument, PageOptions, FirstView);
type End = Result<LoadEnd, String>;

impl Network<'_, '_> {
    /// The same as `serve`, with the page side in the page process of its tab.
    pub(in crate::loader) fn serve_there(mut self, link: &Link, deliver: &mut Deliver<'_>, start: &Start) -> End {
        let (asks, inbox) = mpsc::channel();
        let end = Arc::<Mutex<Option<End>>>::default();
        let (line, ended) = (link.number(1), end.clone());
        link.hear(line, move |input| {
            // Without a question this is the end.
            match Result::<Ask, End>::read(input)? {
                Ok(ask) => { let _ = asks.send(ask); }
                Err(end) => *ended.lock().unwrap() = Some(end),
            }
            Ok(())
        });
        let answers = link.speak(line);
        if let Some(folder) = &start.0.location.root { link.give_folder(folder); }
        link.post(LOADS, |out| { line.write(out); start.write(out); });
        let told = std::cell::Cell::new(false);
        // No answer means that the load is stopped.
        let stop = || if !told.replace(true) { answers.say(&None::<Answer>); };
        self.attend(&inbox, deliver, &stop, &|answer| { answers.say(&Some(answer)); });
        if self.another { link.refuse(); return Err(link.reason().into()); }
        let end = end.lock().unwrap().take();
        end.unwrap_or_else(|| Err(link.reason().into()))
    }
}

#[cfg(test)]
fn with_lies(mut ask: Ask, body: &[u8]) -> Ask {
    if let Ask::Policies(policies) = &mut ask {
        if body.ends_with(b"<p data-test-load=tells-less>") { **policies = policies.forgotten(); }
    }
    if let Ask::Deliver(Part::Document(loaded)) = &mut ask {
        if body.ends_with(b"<p data-test-load=brings-less>") { loaded.csp = loaded.csp.forgotten(); }
        if body.ends_with(b"<p data-test-load=elsewhere>") { loaded.location.url.as_mut().unwrap().host = "other.test".into(); }
        if body.ends_with(b"<p data-test-load=facts>") {
            loaded.cookie_same_site = !loaded.cookie_same_site;
            loaded.document_redirected = !loaded.document_redirected;
            loaded.document_address_space = None;
            loaded.request = http::Request::FormPost { body: b"a=1".to_vec().into(), origin: None, encoding: http::FormPostEncoding::UrlEncoded };
        }
    }
    ask
}

/// The loads in this page process. Tests look at them.
pub(in crate::loader) static RUNNING: AtomicU64 = AtomicU64::new(0);

/// Loads a document in this page process.
pub(in crate::loader) fn begin_there(link: &Link, input: &mut Input<'_>) -> Result<(), Broken> {
    let (line, start) = (u64::read(input)?, Start::read(input)?);
    #[cfg(test)]
    let body = start.0.body.clone();
    let asks = Arc::new(link.speak(line));
    let (outbox, answers) = mpsc::channel();
    let own = asks.clone();
    let port = Port { #[cfg(test)] here: false, ..Port::new(link.side(), move |ask| own.say(&Ok::<Ask, End>(
        #[cfg(test)]
        with_lies(ask, &body),
        #[cfg(not(test))]
        ask,
    )), answers) };
    let stopped = port.stopped();
    link.hear(line, move |input| {
        match Option::<Answer>::read(input)? { Some(answer) => { let _ = outbox.send(answer); } None => stopped.store(true, Ordering::Relaxed) }
        Ok(())
    });
    let begun = std::thread::Builder::new().name("page-open".into()).spawn(move || {
        RUNNING.fetch_add(1, Ordering::Relaxed);
        // A page side that only computes, for as long as nobody stops it.
        let waits = start.0.body.ends_with(b"<p data-test-load=waits>");
        while waits && !port.stopped().load(Ordering::Relaxed) { std::thread::sleep(STOP_CHECK); }
        #[cfg(test)]
        let hangs = start.0.body.ends_with(b"<p data-test-load=tells-less>");
        let end = super::super::page_load::load(start.0, &start.1, &start.2, &port);
        #[cfg(test)]
        while hangs && !port.stopped().load(Ordering::Relaxed) { std::thread::sleep(STOP_CHECK); }
        RUNNING.fetch_sub(1, Ordering::Relaxed);
        asks.say(&Err::<Ask, End>(end));
    });
    begun.map(drop).map_err(|_| Broken::Value)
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
            check(&Start::any(&mut pick), Start::write, Start::read);
        }
    }
}
