//! Per-document resource delivery. Network workers retain their existing CSP,
//! TLS, redirect and storage checks. The page owner validates the current DOM
//! generation and runs all resource callbacks before publishing accepted assets.
use super::*;
use super::animation::{Admitted, ImageBudget, Measure};
use super::page_document::PageDocument;
use super::page_worker::{Command, PageKey, Refusal, Ticket};
use super::style_jobs::FetchedStylesheet;
use crate::image::DecodedImage;
use crate::scripting::DynamicImage;
use std::collections::{HashSet, VecDeque};

#[cfg(test)]
#[path = "app_page_resource_events_tests.rs"]
mod tests;

pub(crate) enum Delivery {
    /// The answer to the stylesheet request with this number.
    Stylesheet(u64, Result<FetchedStylesheet, String>),
    Image(DynamicImage, Result<DecodedImage, String>),
    /// The answer to an order of a picture that follows the window.
    Picture(DynamicImage, Result<DecodedImage, String>),
    Initial(loader::ImageUpdate),
    /// Requests for fonts have ended. The fonts are those of the delivery.
    Fonts,
}

pub(crate) enum ResourceCommand {
    Stylesheet(u64, Result<FetchedStylesheet, String>, HashMap<usize, String>),
    Image(DynamicImage, Result<Measure, String>, ImageBudget),
    Picture(DynamicImage, Result<Measure, String>, ImageBudget),
    /// The pictures of the parser by node, and in source order whether each has loaded.
    Initial { pictures: HashMap<usize, Measure>, outcomes: Vec<(usize, bool)>, budget: ImageBudget, dispatch_events: bool },
    Fonts(crate::fonts::SentBook),
}

pub(crate) enum ResourceResult {
    Stylesheet { node: usize, source: Option<(String, Location)>, removed: HashSet<usize> },
    /// How the pictures of these nodes enter the document, if they do.
    Images { current: Vec<(usize, Option<Admitted>)>, events: Vec<String>, parser: bool },
    /// The picture of an image outside of the document. The window keeps it in
    /// case that the image enters.
    Outside(usize),
    Fonts,
    Retired,
}

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(enum ResourceCommand {
        Stylesheet(number, response, styles), Image(request, response, budget), Picture(request, response, budget),
        Initial { pictures, outcomes, budget, dispatch_events }, Fonts(fonts),
    });
    wire!(enum ResourceResult { Stylesheet { node, source, removed }, Images { current, events, parser }, Outside(node), Fonts, Retired });
}

impl std::fmt::Debug for ResourceResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self { Self::Stylesheet { .. } => "Stylesheet", Self::Images { .. } => "Images", Self::Outside(_) => "Outside", Self::Fonts => "Fonts", Self::Retired => "Retired" })
    }
}

impl ResourceCommand {
    #[cfg(test)]
    pub(super) fn deliver(self, doc: &mut PageDocument) -> ResourceResult {
        self.deliver_checked(doc, &crate::javascript::ExecutionInterrupt::new())
    }

    pub(super) fn deliver_checked(self, doc: &mut PageDocument, signal: &crate::javascript::ExecutionInterrupt) -> ResourceResult {
        if signal.is_cancelled() { return ResourceResult::Retired; }
        let mut page = doc.scripting.as_mut();
        match self {
            Self::Stylesheet(number, response, mut styles) => {
                let Some(page) = page else { return ResourceResult::Retired };
                let Some(request) = page.answered_sheet(number) else { return ResourceResult::Retired };
                // The stylesheet source map is a UI projection. The realm may
                // already have detached a node since that projection was taken.
                let mut removed = page.take_stylesheet_removals();
                for node in &removed { styles.remove(node); }
                styles.remove(&request.node);
                let (source, final_base) = style_jobs::decode_for_current_document(page, &doc.document, &request, response, || signal.is_cancelled());
                if signal.is_cancelled() { return ResourceResult::Retired; }
                page.complete_dynamic_stylesheet(&mut doc.document, &mut doc.forms, &mut styles, &request, source);
                let after_callback = page.take_stylesheet_removals();
                let accepted = !after_callback.contains(&request.node) && page.owns_dynamic_stylesheet(&request);
                removed.extend(after_callback);
                let source = if accepted { final_base.and_then(|base| styles.remove(&request.node).map(|css| (css, base))) } else { None };
                page.move_font_base(request.node, source.as_ref().map(|(_, base)| base));
                ResourceResult::Stylesheet { node: request.node, source, removed }
            }
            Self::Fonts(fonts) => {
                let Some(page) = page else { return ResourceResult::Retired };
                let fonts = fonts.open(Some(&page.page_fonts()));
                page.update_fonts(&fonts);
                ResourceResult::Fonts
            }
            Self::Image(request, response, mut budget) => {
                let Some(page) = page else { return ResourceResult::Retired };
                if !page.current_image_request(&request) { return ResourceResult::Retired; }
                if !doc.document.nodes.connected(request.node) {
                    let size = response.and_then(Measure::apart);
                    let announced = page.settle_dynamic_image(&request, size.is_ok());
                    let events = size.as_ref().err().map(|error| format!("DYNAMIC IMAGE node {}: {error}", request.node)).into_iter().collect();
                    page.hold_image_outside(request.node, size.as_ref().ok().map(|size| size.unwrap_or_default()));
                    if announced { page.finish_image_event(&mut doc.document, &mut doc.forms, request.node, size.is_ok()); }
                    return if page.holds_image_outside(request.node) { ResourceResult::Outside(request.node) }
                        else {
                            let current = if page.matches_image_generation(request.node, request.generation) { vec![(request.node, None)] } else { Vec::new() };
                            ResourceResult::Images { current, events, parser: false }
                        };
                }
                let mut events = Vec::new();
                let asset = match response.and_then(|measure| budget.admit(request.node, false, measure)) {
                    Ok(admitted) => Some(admitted),
                    Err(error) => { events.push(format!("DYNAMIC IMAGE node {}: {error}", request.node)); budget.remove(request.node); None }
                };
                page.set_native_image_dimensions(request.node, budget.natural_size(request.node));
                if page.settle_dynamic_image(&request, asset.is_some()) {
                    page.finish_image_event(&mut doc.document, &mut doc.forms, request.node, asset.is_some());
                }
                let current = if page.matches_image_generation(request.node, request.generation) { vec![(request.node, asset)] } else { Vec::new() };
                ResourceResult::Images { current, events, parser: false }
            }
            Self::Picture(request, response, mut budget) => {
                let (node, number) = (request.node, request.generation);
                let awaited = match &page { Some(page) => page.awaits_picture(node, number), None => doc.pictures.awaits(node, number) };
                if !awaited { return ResourceResult::Retired; }
                if let Some(page) = page.as_mut().filter(|_| !doc.document.nodes.connected(node)) {
                    let size = response.and_then(Measure::apart);
                    page.settle_picture(&request, size.is_ok());
                    let size = match size {
                        Ok(size) => size,
                        // The image keeps its file.
                        Err(error) => return ResourceResult::Images { current: Vec::new(), events: vec![format!("RESPONSIVE IMAGE node {node}: {error}")], parser: false },
                    };
                    page.hold_image_outside(node, Some(size.unwrap_or_default()));
                    page.finish_image_event(&mut doc.document, &mut doc.forms, node, true);
                    return if page.holds_image_outside(node) { ResourceResult::Outside(node) }
                        else { ResourceResult::Images { current: Vec::new(), events: Vec::new(), parser: false } };
                }
                let admitted = response.and_then(|measure| budget.admit(node, false, measure));
                let success = admitted.is_ok();
                match page {
                    Some(page) => {
                        page.settle_picture(&request, success);
                        if success {
                            page.set_native_image_dimensions(node, budget.natural_size(node));
                            page.finish_image_event(&mut doc.document, &mut doc.forms, node, true);
                            // The listener may have asked for another file.
                            if !page.shows_picture(node, number) { return ResourceResult::Images { current: Vec::new(), events: Vec::new(), parser: false }; }
                        }
                    }
                    None => { doc.pictures.settle(node, number, success); }
                }
                match admitted {
                    Ok(asset) => ResourceResult::Images { current: vec![(node, Some(asset))], events: Vec::new(), parser: false },
                    // The picture keeps its file.
                    Err(error) => ResourceResult::Images { current: Vec::new(), events: vec![format!("RESPONSIVE IMAGE node {node}: {error}")], parser: false },
                }
            }
            Self::Initial { mut pictures, outcomes: arrived, mut budget, dispatch_events } => {
                let mut current = Vec::new();
                let mut events = Vec::new();
                let mut outcomes = Vec::new();
                let mut page = page;
                // The existing loader settles all current images before the
                // first handler. An earlier handler may change a later source.
                for (node, loaded) in arrived {
                    if signal.is_cancelled() { return ResourceResult::Retired; }
                    if page.as_ref().is_some_and(|p| !p.initial_image_current(node)) { continue; }
                    let mut success = loaded;
                    let asset = loaded.then(|| pictures.remove(&node)).flatten().and_then(|measure| {
                        match budget.admit(node, false, measure) {
                            Ok(admitted) => Some(admitted),
                            Err(error) => { success = false; events.push(format!("IMAGE node {node}: {error}")); None }
                        }
                    });
                    if let Some(page) = page.as_mut() { page.settle_initial_image(node, success); }
                    current.push((node, asset));
                    if dispatch_events { outcomes.push((node, success)); }
                }
                if let Some(page) = page {
                    for (node, asset) in &current {
                        if asset.is_some() { page.set_native_image_dimensions(*node, budget.natural_size(*node)); }
                    }
                    for (node, success) in outcomes {
                        if signal.is_cancelled() { return ResourceResult::Retired; }
                        if page.initial_image_current(node) {
                            page.finish_initial_image_event(&mut doc.document, &mut doc.forms, node, success);
                        }
                    }
                    current.retain(|(node, _)| page.initial_image_current(*node));
                }
                ResourceResult::Images { current, events, parser: true }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Broker {
    queued: VecDeque<(PageKey, Delivery)>,
    prepared: Option<(PageKey, Box<ResourceCommand>)>,
    active: Option<Ticket>,
    /// The pictures that the prepared or active command tells the page about.
    pictures: Pictures,
}

/// Decoded pictures stay in the window. The page says which of them it takes.
#[derive(Default)]
pub(super) struct Pictures { assets: HashMap<usize, DecodedImage>, densities: HashMap<usize, f64>, events: Vec<String> }

impl App {
    pub(super) fn native_resources_pending(&self) -> bool {
        self.native_resources.active.is_some() || self.native_resources.prepared.is_some() || !self.native_resources.queued.is_empty()
    }

    fn native_resource_delivery_paused(&self) -> bool {
        self.beforeunload.is_some() || self.resubmission.is_some()
            || self.pending.as_ref().is_some_and(|pending| !pending.committed)
    }

    pub(super) fn native_resources_block_loader(&self) -> bool {
        // An issued command can finish, but parking unsent source work must
        // not prevent the provisional loader from reporting its outcome.
        self.native_resources.active.is_some()
            || self.native_page.resources_may_dispatch() && !self.native_resource_delivery_paused()
                && self.native_resources_pending()
    }

    pub(super) fn native_resource_delivery_ready(&self) -> bool {
        self.native_page.resources_may_dispatch() && !self.native_navigation_pending()
            && !self.native_resource_delivery_paused() && self.native_resources.active.is_none()
            && self.native_resources_pending()
    }

    pub(super) fn retire_unsent_author_resources(&mut self) {
        // Initial parser resources are still needed in script-disabled pages.
        match self.native_resources.prepared.as_mut().map(|(_, command)| command.as_mut()) {
            Some(ResourceCommand::Initial { dispatch_events, .. }) => *dispatch_events = false,
            Some(_) => {
                self.native_resources.prepared = None;
                self.native_resources.pictures = Pictures::default();
            }
            None => {}
        }
        self.native_resources.queued.retain(|(_, delivery)| matches!(delivery, Delivery::Initial(..)));
    }

    pub(super) fn retire_native_resources(&mut self) { self.native_resources = Broker::default(); }

    pub(super) fn resume_native_resources(&mut self, source: PageKey, restored: PageKey) {
        // Admission drained every submitted source ticket. Only unsent payloads
        // of this exact restored owner can survive a rejected replacement.
        if let Some((owner, _)) = self.native_resources.prepared.as_mut() {
            if *owner == source { *owner = restored; }
        }
        for (owner, _) in &mut self.native_resources.queued {
            if *owner == source { *owner = restored; }
        }
    }

    pub(super) fn enqueue_native_resource(&mut self, delivery: Delivery) {
        let Some(page_key) = self.native_page_key().filter(|o| o.document == self.script_epoch) else { return; };
        if self.native_resources.queued.try_reserve(1).is_err() {
            self.stop_loading();
            self.error("Could not reserve the document resource delivery.".into());
            return;
        }
        if let Delivery::Initial(update) = &delivery { self.keep_available(update); }
        self.native_resources.queued.push_back((page_key, delivery));
        (self.wake)();
    }

    fn resource_command(&self, delivery: Delivery) -> (ResourceCommand, Pictures) {
        let mut pictures = Pictures::default();
        let command = match delivery {
            Delivery::Stylesheet(number, result) => ResourceCommand::Stylesheet(number, result, self.styles.clone()),
            Delivery::Image(..) | Delivery::Picture(..) => {
                let (request, result, make): (_, _, fn(_, _, _) -> _) = match delivery {
                    Delivery::Picture(request, result) => (request, result, ResourceCommand::Picture),
                    Delivery::Image(request, result) => (request, result, ResourceCommand::Image),
                    _ => unreachable!(),
                };
                let result = result.map(|asset| { pictures.assets.insert(request.node, asset); });
                pictures.densities.insert(request.node, request.density);
                let (budget, mut sizes) = self.image_sizes(pictures.assets.iter().map(|(&node, asset)| (node, asset)), &pictures.densities);
                let result = result.map(|()| sizes.remove(&request.node).expect("the picture was measured"));
                make(request, result, budget)
            }
            Delivery::Fonts => ResourceCommand::Fonts(self.fonts.sent()),
            Delivery::Initial(mut update) => {
                pictures.assets = update.images.into_iter().map(|(node, bitmap)|
                    (node, DecodedImage { bitmap, animation: update.animations.remove(&node), notice: None })).collect();
                pictures.events = update.events;
                let (budget, sizes) = self.image_sizes(pictures.assets.iter().map(|(&node, asset)| (node, asset)), &self.image_densities);
                ResourceCommand::Initial {
                    pictures: sizes, outcomes: update.outcomes, budget,
                    dispatch_events: self.scripts_enabled && self.document.scripting_enabled,
                }
            }
        };
        (command, pictures)
    }

    pub(super) fn poll_native_resources(&mut self) -> bool {
        // A successful committed resume rebinds unsent deliveries only when its
        // exact acknowledgement arrives. Do not discard the old owner's queue
        // merely because the reserved successor generation already exists.
        if !self.native_page.resources_may_dispatch() || self.native_resource_delivery_paused() {
            return false;
        }
        if self.native_resources.active.is_some() { return false; }
        let (page_key, command) = if let Some(ready) = self.native_resources.prepared.take() { ready } else {
            let Some((page_key, delivery)) = self.native_resources.queued.pop_front() else { return false };
            if self.native_page_key() != Some(page_key) || page_key.document != self.script_epoch { return true; }
            let (command, pictures) = self.resource_command(delivery);
            self.native_resources.pictures = pictures;
            (page_key, Box::new(command))
        };
        if self.native_page_key() != Some(page_key) || page_key.document != self.script_epoch { return true; }
        match self.try_native_page_command(Command::Resource(page_key, command)) {
            Ok(ticket) => self.native_resources.active = Some(ticket),
            Err((Refusal::Busy, Command::Resource(_, command))) => {
                self.native_resources.prepared = Some((page_key, command));
                return false;
            }
            Err((Refusal::Stopped | Refusal::Stale, _)) => {},
            Err((reason, _)) => self.error(format!("Cannot deliver the document resource: {reason:?}")),
        }
        true
    }

    pub(super) fn accept_native_resource(&mut self, ticket: Ticket, result: ResourceResult) {
        if self.native_resources.active != Some(ticket) { return; }
        self.native_resources.active = None;
        let mut pictures = std::mem::take(&mut self.native_resources.pictures);
        if self.native_page_key() != Some(ticket.page_key) || self.script_epoch != ticket.page_key.document { return; }
        match result {
            ResourceResult::Stylesheet { node, source, removed } => {
                for node in removed { self.styles.remove(&node); self.style_bases.remove(&node); }
                // The page has applied the sheet. If it took the sheet back
                // since, a later message says so.
                if let Some((source, base)) = source { self.styles.insert(node, source); self.style_bases.insert(node, base); }
            }
            ResourceResult::Images { current, events, parser } => {
                self.events.append(&mut pictures.events);
                self.events.extend(events);
                for (node, admitted) in current {
                    let asset = admitted.and_then(|admitted| {
                        let mut asset = pictures.assets.remove(&node)?;
                        admitted.apply(&mut asset);
                        Some(asset)
                    });
                    if let Some(asset) = asset {
                        self.animations.remove(&node);
                        self.images.insert(node, asset.bitmap);
                        if !parser { self.image_densities.insert(node, pictures.densities.get(&node).copied().unwrap_or(1.0)); }
                        if let Some(animation) = asset.animation { self.install_animations(HashMap::from([(node, animation)])); }
                        if let Some(notice) = asset.notice { self.events.push(format!("IMAGE node {node}: {notice}")); }
                    } else if !parser {
                        self.images.remove(&node);
                        self.animations.remove(&node);
                        self.image_densities.remove(&node);
                    }
                }
            }
            ResourceResult::Outside(node) => {
                self.events.append(&mut pictures.events);
                if let Some(asset) = pictures.assets.remove(&node) {
                    self.keep_image_outside(node, pictures.densities.get(&node).copied().unwrap_or(1.0), asset);
                }
            }
            // The arrival has asked for a new picture already.
            ResourceResult::Fonts => { self.collect_native_page_effects(); return; }
            ResourceResult::Retired => {},
        }
        self.request_native_presentation();
        self.collect_native_page_effects();
    }
}
