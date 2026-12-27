//! Pictures after a new size or zoom of the window. The owner of the document
//! chooses their files (`image_selection::choices`), and the window gets them.
//! The displayed pixels and their density stay until a replacement has decoded
//! and fits the page.
use super::*;
use crate::image::DecodedImage;
use crate::image_selection::{choices::{Choices, Order}, Environment};
use crate::scripting::DynamicImage;
use std::collections::VecDeque;

/// The environments of the loader and of the window, for the page.
#[derive(Clone, Copy)]
pub(super) struct Environments { pub(super) loaded: Environment, pub(super) now: Environment }

/// What the page says about its pictures with every frame.
#[derive(Clone, Default)]
pub(super) struct Report {
    /// The environment that the pictures follow with this frame.
    pub(super) environment: Option<Environment>,
    pub(super) orders: Vec<Order>,
    /// The policy of a page with scripts, which can add to it.
    pub(super) policy: Option<crate::csp::PolicySet>,
    /// Images ask for files now that this frame shows them, or nearly does.
    pub(super) requests: bool,
}

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct Environments { loaded, now });
    wire!(struct Report { environment, orders, policy, requests });
}

#[derive(Default)]
pub(super) struct State {
    /// The choices of a page in the window that has no scripts.
    choices: Choices,
    loaded: Environment,
    /// The environment that the pictures follow.
    followed: Option<Environment>,
    /// The environment that a frame was asked for.
    asked: Option<Environment>,
    requests: HashMap<usize, u64>,
    /// The last order of each picture that has ended here.
    ended: HashMap<usize, u64>,
    loads: VecDeque<(usize, u64)>,
}

impl State {
    pub(super) fn new(loaded: Environment) -> Self {
        let mut choices = Choices::default();
        choices.begin(loaded);
        Self { choices, loaded, followed: Some(loaded), ..Self::default() }
    }

    pub(super) fn loaded(&self) -> Environment { self.loaded }
    pub(super) fn followed(&self) -> Option<Environment> { self.followed }

    pub(super) fn pending(&self) -> bool { !self.requests.is_empty() || !self.loads.is_empty() }
}

/// Follow the window on the side of the document, and tell what to get.
pub(super) fn follow(doc: &Document, page: Option<&mut crate::scripting::Page>, choices: &mut Choices, base: &Location, environments: Option<Environments>) -> Report {
    let environment = environments.map(|environments| environments.now);
    let Some(page) = page else {
        if let Some(Environments { loaded, now }) = environments {
            choices.begin(loaded);
            if choices.environment() != Some(now) {
                let inert = loader::inert_nodes(doc, doc.scripting_enabled);
                // Without scripts a picture that cannot be asked for has no report.
                let _ = choices.follow(doc, now, |node| inert.get(node) == Some(&false), |_| true);
            }
        }
        return Report { environment, orders: choices.orders(doc, base), policy: None, requests: false };
    };
    if let Some(Environments { loaded, now }) = environments {
        page.begin_pictures(loaded);
        page.follow_environment(doc, now);
    }
    let orders = page.picture_orders(doc);
    let policy = (!orders.is_empty()).then(|| page.image_policy().clone());
    Report { environment, orders, policy, requests: false }
}

/// Images follow their places and widths in a page that has been laid out.
pub(super) fn reach(doc: &Document, page: &mut crate::scripting::Page, report: &mut Report) {
    report.requests = page.reach_lazy_images(doc);
    if !page.take_wider_images() { return; }
    report.orders = page.picture_orders(doc);
    report.policy = Some(page.image_policy().clone());
}

impl App {
    /// The window that conditions of style sheets see.
    pub(super) fn image_selection_environment(&self) -> Environment {
        Environment::of_window(self.width, self.viewport_height(), self.zoom)
    }

    /// Pictures follow the window once the first load of the page is done.
    pub(super) fn picture_environments(&self) -> Option<Environments> {
        let ready = self.pending.is_none() && self.resubmission.is_none() && self.images_enabled && !self.native_page_stopped();
        ready.then(|| Environments { loaded: self.responsive_images.loaded, now: self.image_selection_environment() })
    }

    pub(super) fn cancel_responsive_node(&mut self, node: usize) {
        self.cancel_responsive_worker(node);
        self.responsive_images.loads.retain(|&(target, _)| target != node);
        if let Some(number) = self.responsive_images.requests.remove(&node) { self.responsive_images.ended.insert(node, number); }
    }

    /// Stop leaves the shown files. The next change of the window chooses again.
    pub(super) fn cancel_responsive_images(&mut self) {
        let nodes: Vec<_> = self.responsive_images.requests.keys().copied().collect();
        for node in nodes { self.cancel_responsive_node(node); }
        self.responsive_images.loads.clear();
        self.responsive_images.choices.abandon();
    }

    pub(super) fn process_responsive_images(&mut self) -> bool {
        let Some(environments) = self.picture_environments() else { return false };
        if self.responsive_images.followed == Some(environments.now) { return false; }
        if self.native_page_active() {
            // The page chooses with its next frame.
            if self.responsive_images.asked == Some(environments.now) { return false; }
            self.responsive_images.asked = Some(environments.now);
            return self.request_native_presentation();
        }
        let report = follow(&self.document, self.scripting.as_mut(), &mut self.responsive_images.choices, &self.base_location, Some(environments));
        self.accept_picture_report(report)
    }

    /// The orders of a page are open until it has taken their answers, so a
    /// frame that is left out loses none.
    pub(super) fn accept_picture_report(&mut self, mut report: Report) -> bool {
        report.orders.sort_by_key(|order| std::cmp::Reverse(order.marks.priority));
        if report.requests { self.collect_native_page_effects(); }
        match report.environment {
            Some(environment) => self.responsive_images.followed = Some(environment),
            None => self.responsive_images.asked = None,
        }
        let gone: Vec<_> = self.responsive_images.requests.iter()
            .filter(|&(&node, &number)| !report.orders.iter().any(|order| (order.node, order.number) == (node, number)))
            .map(|(&node, _)| node).collect();
        let mut changed = !gone.is_empty();
        for node in gone { self.cancel_responsive_node(node); }
        for order in report.orders {
            let state = &mut self.responsive_images;
            if state.requests.get(&order.node) == Some(&order.number) || state.ended.get(&order.node).is_some_and(|&ended| ended >= order.number) { continue; }
            state.requests.insert(order.node, order.number);
            changed = true;
            let request = DynamicImage { outside: false, available: false,
                marks: order.marks, node: order.node, generation: order.number, source: order.source, density: order.density,
                base: self.base_location.clone(), origin: self.location.clone(),
                policy: report.policy.as_ref().unwrap_or(&self.document_policy).clone(),
            };
            let shown = self.images.get(&order.node).filter(|_| order.same_file).map(|bitmap| DecodedImage {
                bitmap: bitmap.clone(), animation: self.animations.get(&order.node).map(|player| player.animation().clone()), notice: None,
            });
            if let Some(shown) = shown.or_else(|| self.available_image(image_jobs::Slot::ResponsiveImage, &request)) {
                self.finish_responsive_image(&request, Ok(shown));
            } else if let Err(error) = self.submit_responsive_image(request.clone()) {
                self.finish_responsive_image(&request, Err(error));
            }
        }
        changed
    }

    pub(super) fn finish_responsive_image(&mut self, request: &DynamicImage, result: Result<DecodedImage, String>) -> bool {
        if self.responsive_images.requests.get(&request.node) != Some(&request.generation) { return false; }
        self.responsive_images.requests.remove(&request.node);
        self.responsive_images.ended.insert(request.node, request.generation);
        if self.native_page_active() {
            self.enqueue_native_resource(page_resource_events::Delivery::Picture(request.clone(), result));
            return true;
        }
        let awaited = match &self.scripting {
            Some(page) => page.awaits_picture(request.node, request.generation),
            None => self.responsive_images.choices.awaits(request.node, request.generation),
        };
        if !awaited { return true; }
        if self.scripting.is_some() && !self.document.nodes.connected(request.node) {
            let page = self.scripting.as_mut().unwrap();
            page.settle_picture(request, result.is_ok());
            match result {
                Ok(asset) => {
                    page.hold_image_outside(request.node, Some(image_jobs::size_at(&asset, request.density)));
                    self.keep_image_outside(request.node, request.density, asset);
                    self.responsive_images.loads.push_back((request.node, request.generation));
                }
                Err(error) => self.events.push(format!("RESPONSIVE IMAGE node {}: {error}", request.node)),
            }
            return true;
        }
        let result = result.and_then(|mut asset| {
            self.fit_chosen_image(request.node, request.density, &mut asset)?;
            Ok(asset)
        });
        let success = result.is_ok();
        match &mut self.scripting {
            Some(page) => page.settle_picture(request, success),
            None => { self.responsive_images.choices.settle(request.node, request.generation, success); }
        }
        match result {
            Ok(asset) => {
                self.animations.remove(&request.node);
                self.images.insert(request.node, asset.bitmap);
                self.image_densities.insert(request.node, request.density);
                if let Some(animation) = asset.animation { self.install_animations(HashMap::from([(request.node, animation)])); }
                if let Some(notice) = asset.notice { self.events.push(format!("RESPONSIVE IMAGE node {}: {notice}", request.node)); }
                self.update_script_geometry();
                self.reflow();
                if self.scripting.is_some() { self.responsive_images.loads.push_back((request.node, request.generation)); }
            }
            Err(error) => self.events.push(format!("RESPONSIVE IMAGE node {}: {error}", request.node)),
        }
        self.validate_control_focus();
        self.sync_editors();
        true
    }

    /// Send the load events of pictures in the window's own document.
    pub(super) fn poll_responsive_image_events(&mut self) -> bool {
        if self.script_jobs_paused() { return false; }
        let Some((node, number)) = self.responsive_images.loads.pop_front() else { return false };
        if self.scripting.as_ref().is_some_and(|page| page.shows_picture(node, number)) {
            let outcome = self.scripting.as_mut().unwrap().finish_image_event(&mut self.document, &mut self.forms, node, true);
            if outcome.layout_changed { self.reflow(); }
            self.resume_background_loading();
            self.show_script_errors();
            self.validate_control_focus();
            self.sync_editors();
        }
        true
    }
}
