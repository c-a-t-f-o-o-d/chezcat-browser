//! Actual, cancelable image work. The thread here fetches, the page side
//! decodes (page_decode.rs). Only the App thread commits
//! resources and emits events, after checking document and request identities.
use super::*;
use crate::loader::page_decode::{decode, DataAddress, Picture, SvgFile, SvgPicture};
use crate::scripting::DynamicImage;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

#[cfg(test)]
#[path = "app_image_tests.rs"]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Slot { Background, ScriptImage, ResponsiveImage, SvgFile, SvgPicture }

enum Loaded { Image(crate::image::DecodedImage), Svg(svg_sprites::Resource) }

impl Loaded {
    fn image(self) -> Result<crate::image::DecodedImage, String> {
        if let Self::Image(asset) = self { Ok(asset) } else { Err("The response is not an image.".into()) }
    }
    #[cfg(test)]
    fn as_image(&self) -> Option<&crate::image::DecodedImage> {
        if let Self::Image(asset) = self { Some(asset) } else { None }
    }
    fn bytes(&self) -> Option<usize> {
        match self { Self::Image(asset) => asset.retained_bytes().ok(), Self::Svg(_) => Some(0) }
    }
}

struct Job {
    epoch: u64,
    slot: Slot,
    request: DynamicImage,
    blocking: Arc<crate::blocking::Policy>,
    network: crate::network_trace::Trace,
    cancel: Arc<AtomicBool>,
    enabled: bool,
}

struct Completion {
    epoch: u64,
    slot: Slot,
    request: DynamicImage,
    result: Result<Loaded, String>,
    events: Vec<String>,
}

struct Shared {
    queue: VecDeque<Job>,
    completed: VecDeque<Completion>,
    active: Option<(usize, Slot, Arc<AtomicBool>)>,
    stopping: bool,
    wake: loader::Wake,
}

pub(super) struct Worker { state: Arc<(Mutex<Shared>, Condvar)> }

impl Worker {
    fn new(wake: loader::Wake, trust: Arc<crate::trust::Store>, cookies: Arc<crate::cookies::Session>) -> Result<Self, String> {
        let state = Arc::new((Mutex::new(Shared { queue: VecDeque::new(), completed: VecDeque::new(), active: None, stopping: false, wake }), Condvar::new()));
        let shared = state.clone();
        std::thread::Builder::new().name("image-loader".into()).spawn(move || loop {
            let job = {
                let mut guard = shared.0.lock().unwrap();
                while guard.queue.is_empty() && !guard.stopping { guard = shared.1.wait(guard).unwrap(); }
                if guard.stopping { return; }
                let job = guard.queue.pop_front().unwrap();
                guard.active = Some((job.request.node, job.slot, job.cancel.clone()));
                job
            };
            let mut events = Vec::new();
            let mut result = fetch(&job, &trust, cookies.clone(), &mut events);
            let wake = {
                let mut guard = shared.0.lock().unwrap();
                guard.active = None;
                if guard.stopping { return; }
                if !job.cancel.load(Ordering::Relaxed) {
                    // Completed assets are separately bounded while the App is
                    // busy. Each individual decode has the decoder's own bound.
                    let used = guard.completed.iter().filter_map(|completion| completion.result.as_ref().ok()).try_fold(0usize, |used, asset| asset.bytes().and_then(|bytes| used.checked_add(bytes))).unwrap_or(usize::MAX);
                    result = result.and_then(|mut asset| {
                        if let Loaded::Image(asset) = &mut asset { loader::fit_image_budget(asset, used)?; }
                        Ok(asset)
                    });
                    guard.completed.push_back(Completion { epoch: job.epoch, slot: job.slot, request: job.request, result, events });
                }
                guard.wake.clone()
            };
            wake();
        }).map_err(|error| format!("Cannot start image loader: {error}"))?;
        Ok(Self { state })
    }

    fn submit(&self, job: Job) -> Result<(), String> {
        let mut state = self.state.0.lock().unwrap();
        if state.stopping || state.queue.len() + state.completed.len() >= crate::scripting::MAX_IMAGE_REQUESTS {
            return Err("Dynamic image worker queue limit reached.".into());
        }
        // Reserve the admitted job and its future completion before accepting
        // ownership. The worker never needs an infallible completion growth.
        let completions = state.queue.len().checked_add(2).ok_or("Image worker accounting overflow.")?;
        state.completed.try_reserve(completions).map_err(|_| "Cannot reserve image completions.")?;
        state.queue.try_reserve(1).map_err(|_| "Cannot reserve image worker queue.")?;
        state.queue.push_back(job);
        self.state.1.notify_one();
        Ok(())
    }

    pub(super) fn set_wake(&self, wake: loader::Wake) { self.state.0.lock().unwrap().wake = wake; }
    fn poll(&self, scripts_paused: bool) -> Option<Completion> {
        let (result, wake) = {
            let mut state = self.state.0.lock().unwrap();
            // CSS and responsive images are independent of scripting. Leave script
            // completions queued while script jobs are paused, preserving their
            // original FIFO when ordinary polling resumes.
            let result = if scripts_paused {
                state.completed.iter().position(|completion| completion.slot != Slot::ScriptImage)
                    .and_then(|index| state.completed.remove(index))
            } else { state.completed.pop_front() };
            let more = if scripts_paused { state.completed.iter().any(|completion| completion.slot != Slot::ScriptImage) }
                else { !state.completed.is_empty() };
            (result, more.then(|| state.wake.clone()))
        };
        if let Some(wake) = wake { wake(); }
        result
    }

    pub(super) fn cancel_node(&self, node: usize, slot: Slot) {
        let mut state = self.state.0.lock().unwrap();
        if let Some((active, active_slot, cancel)) = &state.active { if *active == node && *active_slot == slot { cancel.store(true, Ordering::Relaxed); } }
        state.queue.retain(|job| job.request.node != node || job.slot != slot);
        state.completed.retain(|completion| completion.request.node != node || completion.slot != slot);
    }

    pub(super) fn has_completed_script_image(&self) -> bool {
        self.state.0.lock().unwrap().completed.iter().any(|result| result.slot == Slot::ScriptImage)
    }

    fn cancel_environment_images(&self) {
        let mut state = self.state.0.lock().unwrap();
        if let Some((_, slot, cancel)) = &state.active {
            if *slot != Slot::ScriptImage { cancel.store(true, Ordering::Relaxed); }
        }
        state.queue.retain(|job| job.slot == Slot::ScriptImage);
        state.completed.retain(|result| result.slot == Slot::ScriptImage);
    }

    pub(super) fn cancel(&self) {
        let mut state = self.state.0.lock().unwrap();
        if let Some((_, _, cancel)) = &state.active { cancel.store(true, Ordering::Relaxed); }
        state.queue.clear();
        state.completed.clear();
    }
}

#[cfg(test)]
impl Worker {
    pub(crate) fn retirement_probe(&self) -> impl Fn() -> bool + 'static {
        let state = Arc::downgrade(&self.state);
        move || state.upgrade().is_none()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        self.state.0.lock().unwrap().stopping = true;
        self.state.1.notify_one();
    }
}

fn fetch(job: &Job, trust: &crate::trust::Store, cookies: Arc<crate::cookies::Session>, events: &mut Vec<String>) -> Result<Loaded, String> {
    let started = std::time::Instant::now();
    let check = || {
        if job.cancel.load(Ordering::Relaxed) { Err("Image request canceled.".into()) }
        else if started.elapsed() > std::time::Duration::from_secs(45) { Err("Image request time budget reached (45 seconds).".into()) }
        else { Ok(()) }
    };
    check()?;
    if !job.enabled { return Err("Images disabled by user.".into()); }
    if job.request.source.trim().is_empty() { return Err("Empty image source.".into()); }
    let file = job.slot == Slot::SvgFile;
    let bytes = if crate::image_data::is_data(&job.request.source) {
        if file { return Err("A use element cannot draw a data address.".into()); }
        job.request.policy.allows_embedded_image(usize::MAX)?;
        decode(DataAddress::Picture(&job.request.source), &check)?
    } else {
        let target = job.request.policy.upgrade_resource(usize::MAX,
            &navigation::resolve(&job.request.source, &job.request.base)?)?;
        job.request.policy.allows_image(usize::MAX, &target)?;
        if let Some(url) = &target.url {
            let origin = job.request.policy.web_origin(&job.request.origin).ok_or("Local pages do not automatically fetch network images.")?;
            let filter = |url: &crate::url::HttpUrl| {
                check()?;
                job.blocking.check(url)
            };
            let pool = crate::http::Pool::new(&job.cancel, trust).with_cookie_session(cookies, Some(origin.clone())).with_network_trace(job.network.clone()).with_resource_filter(&filter);
            let kind = match job.slot { Slot::Background => "BACKGROUND IMAGE", Slot::SvgFile => "SVG FILE", Slot::SvgPicture => "SVG PICTURE", _ => "IMAGE" };
            let response = pool.fetch_image(url, 8 * 1024 * 1024, &origin, crate::http::FetchMode::Normal,
                kind, &job.request.policy, usize::MAX, job.request.unmarked)?;
            events.extend(response.events);
            if !(200..300).contains(&response.status) { return Err(format!("HTTP {} while fetching a {} image.", response.status, match job.slot { Slot::Background => "background", Slot::SvgFile => "use", _ => "dynamic" })); }
            // Text of another type is not a document whose elements a page may draw.
            if file && !crate::http::response_content_type(&response.headers).is_some_and(svg_type) {
                return Err("The file of a use element is not served as SVG or XML.".into());
            }
            response.body
        } else {
            if file { return Err("Only pages of a web site load SVG files for a use element.".into()); }
            if job.request.origin.url.is_some() { return Err("A web document cannot load local files.".into()); }
            navigation::read_limited_location(&target, 32 * 1024 * 1024)?
        }
    };
    check()?;
    if file {
        let sprite = decode(SvgFile(&bytes), &check)?;
        events.push(format!("SVG FILE {}: {} bytes", job.request.source, sprite.bytes()));
        return Ok(Loaded::Svg(svg_sprites::Resource::File(Arc::new(sprite))));
    }
    if job.slot == Slot::SvgPicture {
        let picture = decode(SvgPicture(&bytes), &check)?;
        events.push(format!("SVG PICTURE {}: {picture:?}", job.request.source.chars().take(160).collect::<String>()));
        return Ok(Loaded::Svg(svg_sprites::Resource::Picture(Arc::new(picture))));
    }
    let mut asset = decode(Picture(&bytes), &check)?;
    loader::fit_image_budget(&mut asset, 0)?;
    let label = match job.slot { Slot::Background => "BACKGROUND", Slot::ScriptImage => "DYNAMIC", _ => "RESPONSIVE" };
    events.push(format!("{label} IMAGE node {}: decoded {} x {} pixels", job.request.node, asset.bitmap.width, asset.bitmap.height));
    Ok(Loaded::Image(asset))
}

fn svg_type(content_type: &str) -> bool {
    let essence = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(essence.as_str(), "text/xml" | "application/xml") || essence.ends_with("+xml")
}

impl App {
    pub(super) fn submit_svg_resource(&mut self, slot: Slot, request: DynamicImage) -> Result<(), String> {
        self.submit_image(slot, request)
    }

    fn submit_image(&mut self, slot: Slot, request: DynamicImage) -> Result<(), String> {
        let job = Job { epoch: self.script_epoch, slot, request, blocking: Arc::new(crate::blocking::Policy::new(&self.profile.data().settings.blocking)), network: self.resource_network.clone(), cancel: Arc::new(AtomicBool::new(false)), enabled: self.images_enabled };
        if self.dynamic_images.is_none() {
            self.dynamic_images = Some(Worker::new(self.wake.clone(), self.trust.clone(), self.cookies.clone())?);
        }
        self.dynamic_images.as_ref().unwrap().submit(job)
    }

    pub(super) fn submit_background_image(&mut self, request: DynamicImage) -> Result<(), String> {
        self.submit_image(Slot::Background, request)
    }

    pub(super) fn cancel_background_image(&self, node: usize) {
        if let Some(worker) = &self.dynamic_images { worker.cancel_node(node, Slot::Background); }
    }

    pub(super) fn cancel_image_requests(&mut self) {
        if let Some(worker) = &self.dynamic_images { worker.cancel(); }
        self.pending_images.clear();
        self.cancel_responsive_images();
        let removed = self.scripting.as_mut().map(|page| page.take_image_changes().1).unwrap_or_default();
        let changed = !removed.is_empty();
        for node in removed { self.images.remove(&node); self.animations.remove(&node); self.image_densities.remove(&node); }
        if changed { self.update_script_geometry(); self.reflow(); }
    }

    pub(super) fn cancel_provisional_image_requests(&mut self) {
        if let Some(worker) = &self.dynamic_images { worker.cancel_environment_images(); }
        self.cancel_responsive_images();
    }

    pub(super) fn process_image_requests(&mut self) -> bool {
        if self.script_jobs_paused() { return false; }
        let Some(page) = &mut self.scripting else { return false; };
        let (changed, removed, requests) = page.take_image_changes();
        let any = self.admit_image_requests(changed, removed, requests);
        if let Some(page) = &mut self.scripting {
            let outcome = page.finish_image_changes(&mut self.document, &mut self.forms);
            if outcome.layout_changed { self.reflow(); }
        }
        any
    }

    pub(super) fn admit_image_requests(
        &mut self, changed: std::collections::HashSet<usize>, removed: std::collections::HashSet<usize>,
        requests: VecDeque<DynamicImage>,
    ) -> bool {
        let any = !changed.is_empty();
        for node in changed {
            if let Some(worker) = &self.dynamic_images { worker.cancel_node(node, Slot::ScriptImage); }
            self.cancel_responsive_node(node);
            self.invalidate_responsive_source(node);
            self.pending_images.remove(&node);
        }
        let restyle = !removed.is_empty();
        for node in removed { self.images.remove(&node); self.animations.remove(&node); self.image_densities.remove(&node); }
        if restyle { self.update_script_geometry(); self.reflow(); }
        for request in requests {
            if self.dynamic_images.is_none() {
                match Worker::new(self.wake.clone(), self.trust.clone(), self.cookies.clone()) {
                    Ok(worker) => self.dynamic_images = Some(worker),
                    Err(error) => { self.finish_dynamic_image(&request, Err(error)); continue; }
                }
            }
            let node = request.node;
            let generation = request.generation;
            let job = Job { epoch: self.script_epoch, slot: Slot::ScriptImage, request: request.clone(), blocking: Arc::new(crate::blocking::Policy::new(&self.profile.data().settings.blocking)), network: self.resource_network.clone(), cancel: Arc::new(AtomicBool::new(false)), enabled: self.images_enabled };
            match self.dynamic_images.as_ref().unwrap().submit(job) {
                Ok(()) => { self.pending_images.insert(node, generation); }
                Err(error) => self.finish_dynamic_image(&request, Err(error)),
            }
        }
        any
    }

    pub(super) fn native_image_result_ready(&self) -> bool {
        self.native_page_active() && !self.native_page_stopped() && !self.script_jobs_paused()
            && !self.native_resources_pending()
            && self.dynamic_images.as_ref().is_some_and(Worker::has_completed_script_image)
    }

    pub(super) fn poll_dynamic_images(&mut self) -> bool {
        if self.native_resources_pending() { return false; }
        let backgrounds_only = self.script_jobs_paused() || self.native_page_stopped();
        let Some(completion) = self.dynamic_images.as_ref().and_then(|worker| worker.poll(backgrounds_only)) else { return false; };
        if completion.epoch != self.script_epoch { return false; }
        if matches!(completion.slot, Slot::SvgFile | Slot::SvgPicture) {
            self.events.extend(completion.events);
            let result = completion.result.and_then(|loaded| match loaded {
                Loaded::Svg(resource) => Ok(resource),
                Loaded::Image(_) => Err("The response is not a resource of a drawing.".into()),
            });
            self.finish_svg_resource(&completion.request, result);
            return true;
        }
        let result = completion.result.and_then(Loaded::image);
        if completion.slot == Slot::Background {
            self.events.extend(completion.events);
            self.finish_background_image(&completion.request, result);
            return true;
        }
        if completion.slot == Slot::ResponsiveImage {
            if !self.responsive_image_current(&completion.request) { return false; }
            self.events.extend(completion.events);
            return self.finish_responsive_image(&completion.request, result);
        }
        if self.pending_images.get(&completion.request.node) != Some(&completion.request.generation) { return false; }
        self.pending_images.remove(&completion.request.node);
        if !self.native_page_active()
            && self.scripting.as_ref().is_none_or(|page| !page.current_image_request(&completion.request)) { return false; }
        self.events.extend(completion.events);
        self.finish_dynamic_image(&completion.request, result);
        true
    }

    pub(super) fn submit_responsive_image(&mut self, request: DynamicImage) -> Result<(), String> {
        self.submit_image(Slot::ResponsiveImage, request)
    }

    pub(super) fn cancel_responsive_worker(&self, node: usize) {
        if let Some(worker) = &self.dynamic_images { worker.cancel_node(node, Slot::ResponsiveImage); }
    }

    fn finish_dynamic_image(&mut self, request: &DynamicImage, result: Result<crate::image::DecodedImage, String>) {
        if self.native_page_active() {
            self.enqueue_native_resource(super::page_resource_events::Delivery::Image(request.clone(), result));
            return;
        }
        if self.scripting.as_ref().is_none_or(|page| !page.current_image_request(request)) { return; }
        let result = result.and_then(|mut asset| {
            self.fit_chosen_image(request.node, request.density, &mut asset)?;
            Ok(asset)
        });
        let success = result.is_ok();
        self.animations.remove(&request.node);
        match result {
            Ok(asset) => {
                self.images.insert(request.node, asset.bitmap);
                self.image_densities.insert(request.node, request.density);
                if let Some(animation) = asset.animation { self.install_animations(HashMap::from([(request.node, animation)])); }
                if let Some(notice) = asset.notice { self.events.push(format!("DYNAMIC IMAGE node {}: {notice}", request.node)); }
            }
            Err(error) => {
                self.images.remove(&request.node);
                self.image_densities.remove(&request.node);
                self.events.push(format!("DYNAMIC IMAGE node {}: {error}", request.node));
            }
        }
        self.update_script_geometry();
        self.reflow();
        let page = self.scripting.as_mut().unwrap();
        page.settle_dynamic_image(request, success);
        let outcome = page.finish_image_event(&mut self.document, &mut self.forms, request.node, success);
        if outcome.layout_changed { self.reflow(); }
        // Finish this owned resource task before consuming its queued navigation.
        self.resume_background_loading();
        self.validate_control_focus();
        self.sync_editors();
        self.show_script_errors();
        if self.view == View::Resources { self.refresh_resource_view(); }
    }
}
