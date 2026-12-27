//! Document-owned CSS image bindings using the existing image worker.
//! Background pixels do not participate in replaced-element natural dimensions.
use super::*;
use crate::scripting::DynamicImage;

pub(super) struct Request {
    key: (String, String, bool),
    generation: u64,
}

#[derive(Default)]
pub(super) struct NativeBackground {
    basis: Option<page_worker::Ticket>,
    seen_pending: Option<bool>,
    submitted: Option<bool>,
    pub(super) inline_nodes: std::collections::HashSet<usize>,
}

pub(super) struct RasterBindings {
    keys: HashMap<usize, (String, String, bool)>,
    bases: HashMap<usize, String>,
    document_base: String,
}

#[cfg(test)]
crate::wire::wire!(struct RasterBindings { keys, bases, document_base });

impl RasterBindings {
    pub(super) fn capture(app: &App) -> Self {
        Self {
            keys: app.backgrounds.keys().filter_map(|&id| app.background_requests.get(&id).map(|r| (id, r.key.clone()))).collect(),
            bases: app.style_bases.iter().map(|(&id, base)| (id, base.display())).collect(),
            document_base: app.base_location.display(),
        }
    }

    pub(super) fn eligible(&self, viewport: &layout::ViewportLayout, images: &HashMap<usize, std::sync::Arc<Bitmap>>)
        -> HashMap<usize, std::sync::Arc<Bitmap>> {
        if images.is_empty() { return HashMap::new(); }
        viewport.background_sources().filter_map(|(node, selected)| {
            let (source, base, enabled) = self.keys.get(&node)?;
            let current_base = selected.stylesheet.and_then(|id| self.bases.get(&id)).unwrap_or(&self.document_base);
            (*enabled && source == &selected.url && base == current_base).then(|| images.get(&node).cloned()).flatten().map(|image| (node, image))
        }).collect()
    }
}

fn selected_backgrounds(viewport: &dyn ShownContent) -> Result<HashMap<usize, crate::css::BackgroundImage>, ()> {
    let mut selected = HashMap::new();
    for (node, image) in viewport.backgrounds() {
        selected.try_reserve(1).map_err(|_| ())?;
        selected.insert(node, image.clone());
    }
    Ok(selected)
}

impl App {
    fn discard_background_plan(&mut self, reason: &str) {
        self.cancel_background_requests();
        self.backgrounds.clear();
        self.background_requests.clear();
        // Clearing retained pixels first makes selection failure fail closed.
        if self.events.try_reserve(1).is_ok() {
            self.events.push(reason.into());
        }
    }

    pub(super) fn cancel_background_requests(&mut self) {
        for &node in self.pending_backgrounds.keys() {
            self.cancel_background_image(node);
        }
        self.pending_backgrounds.clear();
        self.cancel_svg_sprites();
        self.cancel_late_fonts();
        if let Some(page) = &mut self.scripting {
            page.set_background_pending(false);
        }
        // Retain selected bindings: Stop must not silently retry on reflow.
    }

    pub(super) fn sync_background_images(&mut self) {
        if self.alternate.is_some() {
            return;
        }
        let faces = crate::css::sheet_faces(&self.document, &self.styles, self.stylesheet_cache.as_ref());
        if self.follow_font_faces(&faces) {
            // The layout finds out which new faces the text needs.
            self.reflow_preserving_drag();
            return;
        }
        self.request_late_fonts();
        self.apply_selected_backgrounds(selected_backgrounds(&*self.page));
    }

    /// Called after the shell has accepted this exact ticket and frame revision.
    pub(super) fn accept_native_backgrounds(&mut self, basis: page_worker::Ticket) {
        let Some(frame) = self.native_page_frame() else { return; };
        let pictures = frame.pictures.clone();
        let pending = frame.background_pending;
        let selected = (self.view == View::Page).then(|| selected_backgrounds(&frame.shown));
        let files = (self.view == View::Page).then(|| frame.svg_files.clone());
        let fonts = frame.page_fonts.clone().filter(|_| self.view == View::Page);
        let inline = (self.view == View::Page).then(|| (frame.inline_images.clone(), frame.inline_notice.clone()));
        self.native_page.background.basis = Some(basis);
        self.native_page.background.seen_pending = pending;
        self.native_page.background.submitted = None;
        if let Some((images, notice)) = inline {
            for retired in self.native_page.background.inline_nodes.drain() { self.images.remove(&retired); }
            self.native_page.background.inline_nodes.extend(images.keys().copied());
            self.images.extend(images);
            // The outgoing frame still owns its pixels, but the loading
            // message belongs to the replacement until it commits or fails.
            if !notice.is_empty() && !self.native_load_cancelled() && self.beforeunload.is_none()
                && self.pending.as_ref().is_none_or(|p| p.committed) {
                self.status = notice;
            }
        }
        if let Some((plan, new)) = fonts {
            self.follow_font_plan(Some(&plan));
            self.late_fonts.unsettled = new && self.request_native_presentation();
        }
        if self.view == View::Page { self.request_late_fonts(); }
        if let Some(selected) = selected { self.apply_selected_backgrounds(selected); }
        let changed = files.is_some_and(|files| self.sync_svg_resources(files));
        self.accept_picture_report(pictures);
        self.acknowledge_native_backgrounds();
        if changed { self.request_native_presentation(); }
    }

    pub(super) fn pending_native_background_acknowledgement(&self) -> Option<(page_worker::Ticket, bool)> {
        // An acknowledgement can run the document load callback.
        if self.script_jobs_paused() || self.native_page_stopped() { return None; }
        self.native_page_frame()?;
        let state = &self.native_page.background;
        let basis = state.basis?;
        let seen = state.seen_pending?;
        let pending = self.page_images_pending();
        (seen != pending && state.submitted != Some(pending) && self.native_page_key() == Some(basis.page_key))
            .then_some((basis, pending))
    }

    pub(super) fn acknowledge_native_backgrounds(&mut self) {
        let Some((basis, pending)) = self.pending_native_background_acknowledgement() else { return; };
        if self.try_native_page_command(page_worker::Command::Background(basis, pending)).is_ok() {
            self.native_page.background.submitted = Some(pending);
        }
    }

    fn apply_selected_backgrounds(&mut self, selected: Result<HashMap<usize, crate::css::BackgroundImage>, ()>) {
        let Ok(selected) = selected else {
            self.discard_background_plan("BACKGROUND IMAGE: cannot reserve selection storage.");
            return;
        };
        let removals = self
            .background_requests
            .keys()
            .filter(|node| !selected.contains_key(node))
            .count();
        let mut removed = Vec::new();
        if removed.try_reserve_exact(removals).is_err() {
            self.discard_background_plan("BACKGROUND IMAGE: cannot reserve retirement storage.");
            return;
        }
        removed.extend(
            self.background_requests
                .keys()
                .filter(|node| !selected.contains_key(node))
                .copied(),
        );
        for node in removed {
            self.cancel_background_image(node);
            self.pending_backgrounds.remove(&node);
            self.background_requests.remove(&node);
            self.backgrounds.remove(&node);
        }
        for (node, image) in selected {
            let base = image
                .stylesheet
                .and_then(|owner| self.style_bases.get(&owner))
                .unwrap_or(&self.base_location)
                .clone();
            let key = (image.url.clone(), base.display(), self.images_enabled);
            if self
                .background_requests
                .get(&node)
                .is_some_and(|request| request.key == key)
            {
                continue;
            }
            self.cancel_background_image(node);
            self.pending_backgrounds.remove(&node);
            self.backgrounds.remove(&node);
            let admitted = (|| -> Result<DynamicImage, String> {
                let next_generation = self
                    .background_generation
                    .checked_add(1)
                    .filter(|&next| next <= self.background_request_limit);
                self.background_requests
                    .try_reserve(1)
                    .map_err(|_| "Cannot reserve CSS image binding.")?;
                // A denied source still has a binding identity. Reflow must
                // neither repeat its failed admission nor resurrect old pixels.
                let generation = next_generation.unwrap_or(self.background_generation);
                self.background_requests
                    .insert(node, Request { key, generation });
                let Some(generation) = next_generation else {
                    return Err(format!(
                        "CSS image request limit reached ({} per document).",
                        self.background_request_limit
                    ));
                };
                self.pending_backgrounds
                    .try_reserve(1)
                    .map_err(|_| "Cannot reserve pending CSS image binding.")?;
                self.background_generation = generation;
                if !self.images_enabled {
                    return Err("Images disabled by user.".into());
                }
                Ok(DynamicImage { outside: false, available: false,
                    marks: crate::http::image_request::ImageMarks::PLAIN,
                    node,
                    generation,
                    source: image.url,
                    density: 1.0,
                    base,
                    origin: self.location.clone(),
                    policy: self.document_policy.clone(),
                })
            })();
            match admitted.and_then(|request| {
                self.submit_background_image(request.clone())?;
                self.pending_backgrounds.insert(node, request.generation);
                Ok(())
            }) {
                Ok(()) => {}
                Err(error) => self
                    .events
                    .push(format!("BACKGROUND IMAGE node {node}: {error}")),
            }
        }
        let pending = self.page_images_pending();
        if let Some(page) = &mut self.scripting {
            page.set_background_pending(pending);
        }
    }

    pub(super) fn finish_background_image(
        &mut self,
        request: &DynamicImage,
        result: Result<crate::image::DecodedImage, String>,
    ) {
        if self.pending_backgrounds.get(&request.node) != Some(&request.generation)
            || self
                .background_requests
                .get(&request.node)
                .is_none_or(|current| current.generation != request.generation)
        {
            return;
        }
        self.pending_backgrounds.remove(&request.node);
        let result = result.and_then(|mut asset| {
            self.fit_document_background(request.node, &mut asset)?;
            if let Some(notice) = asset.notice.take() { self.events.push(format!("BACKGROUND IMAGE node {}: {notice}", request.node)); }
            self.backgrounds.try_reserve(1).map_err(|_| "Cannot retain decoded CSS image.")?;
            Ok(asset)
        });
        match result {
            Ok(asset) => {
                self.backgrounds.insert(request.node, asset.bitmap);
                self.background_animations.remove(&request.node);
                if let Some(animation) = asset.animation {
                    let started = self.animation_start(&animation, std::time::Instant::now());
                    self.background_animations.insert(request.node, (animation, started));
                }
                self.sync_svg_motions();
            }
            Err(error) => {
                self.backgrounds.remove(&request.node);
                self.events
                    .push(format!("BACKGROUND IMAGE node {}: {error}", request.node));
            }
        }
        let pending = self.page_images_pending();
        if let Some(page) = &mut self.scripting {
            page.set_background_pending(pending);
        }
        if self.view == View::Resources {
            self.refresh_resource_view();
        }
        if self.native_page_active() {
            self.acknowledge_native_backgrounds();
            self.request_native_presentation();
        } else if self.page.foreign.values().flatten().any(|content| content.page.background_sources().any(|(node, _)| node == request.node)) {
            // A drawing keeps the pixels of the HTML inside it.
            self.sync_inline_svg_viewports(std::time::Instant::now());
        }
    }

    pub(super) fn resume_background_loading(&mut self) -> bool {
        if self.script_jobs_paused() { return false; }
        if self.native_page_active() { self.acknowledge_native_backgrounds(); return false; }
        let outcome = self
            .scripting
            .as_mut()
            .map(|page| page.finish_background_loading(&mut self.document, &mut self.forms));
        if outcome.is_some_and(|outcome| outcome.layout_changed) {
            self.reflow();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
#[path = "app_background_tests.rs"]
mod tests;
