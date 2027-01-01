//! Actual, cancelable image work. The thread here fetches, the page side
//! decodes (page_decode.rs). Only the App thread commits
//! resources and emits events, after checking document and request identities.
use super::*;
use crate::loader::numbered::Side;
use crate::loader::page_decode::{decode, DataAddress, Picture, SvgFile, SvgPicture};
use crate::scripting::DynamicImage;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

#[path = "app_available_images.rs"]
mod available;
#[cfg(test)]
#[path = "app_image_tests.rs"]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Slot { Background, ScriptImage, ResponsiveImage, SvgFile, SvgPicture }

impl Job {
    /// Note that no request was needed, and describe it.
    fn reused(&self) -> String {
        if let Some(url) = navigation::resolve(&self.request.source, &self.request.base).ok().and_then(|target| target.url) {
            self.network.reused(&url.display(), "image", false);
        }
        format!("IMAGE node {}: shows a file that this document had already", self.request.node)
    }
}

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
    side: Side,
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
    /// What each thread works on.
    active: [Option<(usize, Slot, Arc<AtomicBool>)>; 2],
    stopping: bool,
    wake: loader::Wake,
    /// Files of images outside of the document, the oldest first.
    outside: VecDeque<Outside>,
    available: available::List,
}

/// A file that waits for its image to enter the document. It is not a picture
/// of the page and takes nothing from what these may have.
struct Outside { epoch: u64, node: usize, density: f64, asset: crate::image::DecodedImage, bytes: usize }

/// Images outside of the document, which a page may ask for and never show,
/// have a thread of their own, so that pictures do not wait for them.
pub(super) struct Worker { state: Arc<(Mutex<Shared>, Condvar)>, trust: Arc<crate::trust::Store>, cookies: Arc<crate::cookies::Session>, started: [AtomicBool; 2] }

fn lane(request: &DynamicImage) -> usize { usize::from(request.outside) }

/// The next job of a thread: the first of those with the highest priority.
fn next(queue: &VecDeque<Job>, own: usize) -> Option<usize> {
    queue.iter().enumerate().filter(|(_, job)| lane(&job.request) == own)
        .min_by_key(|(_, job)| std::cmp::Reverse(job.request.marks.priority)).map(|(place, _)| place)
}

impl Worker {
    fn new(wake: loader::Wake, trust: Arc<crate::trust::Store>, cookies: Arc<crate::cookies::Session>) -> Result<Self, String> {
        let state = Arc::new((Mutex::new(Shared { queue: VecDeque::new(), completed: VecDeque::new(), active: [None, None], stopping: false, wake, outside: VecDeque::new(), available: Default::default() }), Condvar::new()));
        Ok(Self { state, trust, cookies, started: Default::default() })
    }

    fn start(&self, own: usize) -> Result<(), String> {
        let (shared, trust, cookies) = (self.state.clone(), self.trust.clone(), self.cookies.clone());
        std::thread::Builder::new().name("image-loader".into()).spawn(move || loop {
            let mut job = {
                let mut guard = shared.0.lock().unwrap();
                let job = loop {
                    if guard.stopping { return; }
                    if let Some(next) = next(&guard.queue, own) { break guard.queue.remove(next).unwrap(); }
                    guard = shared.1.wait(guard).unwrap();
                };
                guard.active[own] = Some((job.request.node, job.slot, job.cancel.clone()));
                job
            };
            let mut events = Vec::new();
            // Another image may have loaded this file since the request.
            let key = available::key(&job);
            let ready = key.as_ref().filter(|(_, target)| available::permitted(&job, target))
                .and_then(|(key, _)| shared.0.lock().unwrap().available.get(job.epoch, key));
            job.request.available = ready.is_some();
            let mut result = match ready {
                Some(asset) => { events.push(job.reused()); Ok(Loaded::Image(asset)) }
                None => fetch(&job, &trust, cookies.clone(), &mut events),
            };
            let wake = {
                let mut guard = shared.0.lock().unwrap();
                // Files outside of the document wait for their turn here. The
                // others report that there are too many at once.
                while own == 1 && !guard.stopping && !job.cancel.load(Ordering::Relaxed) && !fits(&guard.completed, own, &result) {
                    guard = shared.1.wait(guard).unwrap();
                }
                guard.active[own] = None;
                if guard.stopping { return; }
                if !job.cancel.load(Ordering::Relaxed) {
                    if let (Some((key, _)), Ok(Loaded::Image(asset))) = (key, &result) { guard.available.insert(job.epoch, key, asset); }
                    // Completed assets are separately bounded while the App is
                    // busy. Each individual decode has the decoder's own bound.
                    let used = guard.completed.iter().filter(|completion| lane(&completion.request) == own).filter_map(|completion| completion.result.as_ref().ok()).try_fold(0usize, |used, asset| asset.bytes().and_then(|bytes| used.checked_add(bytes))).unwrap_or(usize::MAX);
                    result = result.and_then(|mut asset| {
                        if let Loaded::Image(asset) = &mut asset { loader::fit_image_budget(asset, used)?; }
                        Ok(asset)
                    });
                    guard.completed.push_back(Completion { epoch: job.epoch, slot: job.slot, request: job.request, result, events });
                }
                guard.wake.clone()
            };
            wake();
        }).map(drop).map_err(|error| format!("Cannot start image loader: {error}"))
    }

    fn submit(&self, job: Job) -> Result<(), String> {
        let own = lane(&job.request);
        if !self.started[own].load(Ordering::Relaxed) {
            self.start(own)?;
            self.started[own].store(true, Ordering::Relaxed);
        }
        let mut state = self.state.0.lock().unwrap();
        state.available.begin(job.epoch);
        if state.stopping || state.queue.len() + state.completed.len() >= crate::scripting::MAX_IMAGE_REQUESTS {
            return Err("Dynamic image worker queue limit reached.".into());
        }
        // Reserve the admitted job and its future completion before accepting
        // ownership. The worker never needs an infallible completion growth.
        let completions = state.queue.len().checked_add(2).ok_or("Image worker accounting overflow.")?;
        state.completed.try_reserve(completions).map_err(|_| "Cannot reserve image completions.")?;
        state.queue.try_reserve(1).map_err(|_| "Cannot reserve image worker queue.")?;
        state.queue.push_back(job);
        self.state.1.notify_all();
        Ok(())
    }

    /// Keep the file of an image outside of the document. The oldest go if
    /// all together are more than the pictures of a document may be.
    fn keep(&self, epoch: u64, node: usize, density: f64, asset: crate::image::DecodedImage) {
        let Ok(bytes) = asset.retained_bytes() else { return };
        let outside = &mut self.state.0.lock().unwrap().outside;
        outside.retain(|kept| kept.epoch == epoch && kept.node != node);
        outside.push_back(Outside { epoch, node, density, asset, bytes });
        while outside.iter().map(|kept| kept.bytes).sum::<usize>() > loader::MAX_DECODED_IMAGE_BYTES { outside.pop_front(); }
    }

    /// The images whose files are kept, the oldest first.
    #[cfg(test)]
    pub(super) fn kept(&self) -> Vec<usize> { self.state.0.lock().unwrap().outside.iter().map(|kept| kept.node).collect() }

    /// As if other files had taken the place.
    #[cfg(test)]
    pub(super) fn drop_kept(&self) {
        let mut state = self.state.0.lock().unwrap();
        state.outside.clear();
        state.available.clear();
    }

    /// The files of a page that is gone go with it.
    fn release_others(&self, epoch: u64) {
        let mut state = self.state.0.lock().unwrap();
        state.outside.retain(|kept| kept.epoch == epoch);
        state.available.begin(epoch);
    }

    /// The file of a job, if the document has loaded it already.
    fn available(&self, job: &Job) -> Option<crate::image::DecodedImage> {
        let (key, target) = available::key(job)?;
        if !available::permitted(job, &target) { return None; }
        let asset = self.state.0.lock().unwrap().available.get(job.epoch, &key)?;
        job.reused();
        Some(asset)
    }

    fn take_kept(&self, epoch: u64, node: usize) -> Option<Outside> {
        let outside = &mut self.state.0.lock().unwrap().outside;
        let place = outside.iter().position(|kept| kept.epoch == epoch && kept.node == node)?;
        outside.remove(place)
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
        if result.is_some() { self.state.1.notify_all(); }
        result
    }

    /// As above for several nodes.
    fn cancel_nodes(&self, nodes: &std::collections::HashSet<usize>, slot: Slot) {
        let mut state = self.state.0.lock().unwrap();
        for (active, active_slot, cancel) in state.active.iter().flatten() { if nodes.contains(active) && *active_slot == slot { cancel.store(true, Ordering::Relaxed); } }
        state.queue.retain(|job| !nodes.contains(&job.request.node) || job.slot != slot);
        state.completed.retain(|completion| !nodes.contains(&completion.request.node) || completion.slot != slot);
        self.state.1.notify_all();
    }

    pub(super) fn cancel_node(&self, node: usize, slot: Slot) {
        let mut state = self.state.0.lock().unwrap();
        for (active, active_slot, cancel) in state.active.iter().flatten() { if *active == node && *active_slot == slot { cancel.store(true, Ordering::Relaxed); } }
        state.queue.retain(|job| job.request.node != node || job.slot != slot);
        state.completed.retain(|completion| completion.request.node != node || completion.slot != slot);
        self.state.1.notify_all();
    }

    pub(super) fn has_completed_script_image(&self) -> bool {
        self.state.0.lock().unwrap().completed.iter().any(|result| result.slot == Slot::ScriptImage)
    }

    fn cancel_environment_images(&self) {
        let mut state = self.state.0.lock().unwrap();
        for (_, slot, cancel) in state.active.iter().flatten() {
            if *slot != Slot::ScriptImage { cancel.store(true, Ordering::Relaxed); }
        }
        state.queue.retain(|job| job.slot == Slot::ScriptImage);
        state.completed.retain(|result| result.slot == Slot::ScriptImage);
    }

    pub(super) fn cancel(&self) {
        let mut state = self.state.0.lock().unwrap();
        for (_, _, cancel) in state.active.iter().flatten() { cancel.store(true, Ordering::Relaxed); }
        state.queue.clear();
        state.completed.clear();
        self.state.1.notify_all();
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
        self.state.1.notify_all();
    }
}

/// The size of a picture in CSS pixels.
pub(super) fn size_at(asset: &crate::image::DecodedImage, density: f64) -> (usize, usize) {
    natural_image_sizes(&HashMap::from([(0, asset.bitmap.clone())]), &HashMap::from([(0, density)])).remove(&0).unwrap_or_default()
}

/// Whether a file has room beside those that the App has not taken yet.
fn fits(completed: &VecDeque<Completion>, own: usize, result: &Result<Loaded, String>) -> bool {
    let Some(bytes) = result.as_ref().ok().and_then(Loaded::bytes) else { return true };
    let used: usize = completed.iter().filter(|completion| lane(&completion.request) == own)
        .filter_map(|completion| completion.result.as_ref().ok()?.bytes()).sum();
    used == 0 || used.saturating_add(bytes) <= loader::MAX_DECODED_IMAGE_BYTES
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
    let mut refused = None;
    let bytes = if crate::image_data::is_data(&job.request.source) {
        if file { return Err("A use element cannot draw a data address.".into()); }
        job.request.policy.allows_embedded_image(usize::MAX)?;
        decode(job.side, DataAddress::Picture(job.request.source.as_str().into()), &check)?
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
            let pool = crate::http::Pool::new(&job.cancel, trust).for_page(job.side).with_cookie_session(cookies, Some(origin.clone())).with_network_trace(job.network.clone()).with_resource_filter(&filter);
            let kind = match job.slot { Slot::Background => "BACKGROUND IMAGE", Slot::SvgFile => "SVG FILE", Slot::SvgPicture => "SVG PICTURE", _ => "IMAGE" };
            let response = pool.fetch_image(url, 8 * 1024 * 1024, &origin, crate::http::FetchMode::Normal,
                kind, &job.request.policy, usize::MAX, job.request.marks, job.request.origin.url.as_ref())?;
            events.extend(response.events);
            // A picture with such a status is shown like any other.
            refused = (!(200..300).contains(&response.status)).then(|| format!("HTTP {} while fetching a {} image.", response.status, match job.slot { Slot::Background => "background", Slot::SvgFile => "use", _ => "dynamic" }));
            if let Some(error) = refused.take_if(|_| file) { return Err(error); }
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
        let sprite = decode(job.side, SvgFile(bytes.into()), &check)?;
        events.push(format!("SVG FILE {}: {} bytes", job.request.source, sprite.bytes()));
        return Ok(Loaded::Svg(svg_sprites::Resource::File(sprite)));
    }
    if job.slot == Slot::SvgPicture {
        let picture = decode(job.side, SvgPicture(bytes.into()), &check).map_err(|error| refused.take().unwrap_or(error))?;
        events.push(format!("SVG PICTURE {}: {picture:?}", job.request.source.chars().take(160).collect::<String>()));
        return Ok(Loaded::Svg(svg_sprites::Resource::Picture(picture)));
    }
    let mut asset = decode(job.side, Picture(bytes.into()), &check).map_err(|error| refused.take().unwrap_or(error))?;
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
        let job = self.image_job(slot, request);
        self.image_worker()?.submit(job)
    }

    fn image_job(&self, slot: Slot, request: DynamicImage) -> Job {
        Job { side: self.page_side, epoch: self.script_epoch, slot, request, blocking: Arc::new(crate::blocking::Policy::new(&self.profile.data().settings.blocking)), network: self.resource_network.clone(), cancel: Arc::new(AtomicBool::new(false)), enabled: self.images_enabled }
    }

    fn image_worker(&mut self) -> Result<&Worker, String> {
        if self.dynamic_images.is_none() {
            self.dynamic_images = Some(Worker::new(self.wake.clone(), self.trust.clone(), self.cookies.clone())?);
        }
        Ok(self.dynamic_images.as_ref().expect("the worker was made"))
    }

    /// The file that an image asks for, if the document has loaded it already.
    pub(super) fn available_image(&self, slot: Slot, request: &DynamicImage) -> Option<crate::image::DecodedImage> {
        self.dynamic_images.as_ref()?.available(&self.image_job(slot, request.clone()))
    }

    /// The images of the markup are available to those that scripts change.
    pub(super) fn keep_available(&mut self, update: &loader::ImageUpdate) {
        let epoch = self.script_epoch;
        if update.files.is_empty() { return; }
        // Without a worker they only load again.
        let Ok(worker) = self.image_worker() else { return };
        let available = &mut worker.state.0.lock().unwrap().available;
        available.begin(epoch);
        for (node, key) in &update.files {
            let Some(bitmap) = update.images.get(node) else { continue };
            let asset = crate::image::DecodedImage { bitmap: bitmap.clone(), animation: update.animations.get(node).cloned(), notice: None };
            available.insert(epoch, key.clone(), &asset);
        }
    }

    pub(super) fn submit_background_image(&mut self, request: DynamicImage) -> Result<(), String> {
        self.submit_image(Slot::Background, request)
    }

    pub(super) fn cancel_background_images(&self, nodes: &std::collections::HashSet<usize>) {
        if let Some(worker) = &self.dynamic_images { worker.cancel_nodes(nodes, Slot::Background); }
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
        let mut report = responsive_images::Report { environment: self.responsive_images.followed(), ..Default::default() };
        responsive_images::reach(&self.document, page, &mut report);
        let (changed, removed, requests) = page.take_image_changes();
        let mut any = self.admit_image_requests(changed, removed, requests);
        if !report.orders.is_empty() { any |= self.accept_picture_report(report); }
        if let Some(page) = &mut self.scripting {
            let outcome = page.finish_image_changes(&mut self.document, &mut self.forms);
            if outcome.layout_changed { self.reflow(); }
        }
        any
    }

    pub(super) fn admit_image_requests(
        &mut self, changed: std::collections::HashSet<usize>, removed: std::collections::HashSet<usize>,
        mut requests: VecDeque<DynamicImage>,
    ) -> bool {
        // The worker begins with the first one that it gets.
        requests.make_contiguous().sort_by_key(|request| std::cmp::Reverse(request.marks.priority));
        let any = !changed.is_empty();
        for node in changed {
            if let Some(worker) = &self.dynamic_images { worker.cancel_node(node, Slot::ScriptImage); }
            self.cancel_responsive_node(node);
            self.pending_images.remove(&node);
            if let Some(worker) = &self.dynamic_images { worker.take_kept(self.script_epoch, node); }
        }
        let restyle = !removed.is_empty();
        for node in removed { self.images.remove(&node); self.animations.remove(&node); self.image_densities.remove(&node); }
        if restyle { self.update_script_geometry(); self.reflow(); }
        for request in requests {
            // The file of an image that has entered the document may be here.
            let kept = self.dynamic_images.as_ref().filter(|_| !request.outside).and_then(|worker| worker.take_kept(self.script_epoch, request.node));
            if let Some(kept) = kept {
                self.finish_dynamic_image(&DynamicImage { density: kept.density, ..request }, Ok(kept.asset));
                continue;
            }
            let job = self.image_job(Slot::ScriptImage, request.clone());
            if let Some(asset) = self.dynamic_images.as_ref().and_then(|worker| worker.available(&job)) {
                self.finish_dynamic_image(&DynamicImage { available: true, ..request }, Ok(asset));
                continue;
            }
            match self.image_worker().and_then(|worker| worker.submit(job)) {
                Ok(()) => { self.pending_images.insert(request.node, request.generation); }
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
        if let Some(worker) = &self.dynamic_images { worker.release_others(self.script_epoch); }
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
        if !self.document.nodes.connected(request.node) { return self.finish_image_outside(request, result); }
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
        if page.settle_dynamic_image(request, success) {
            let outcome = page.finish_image_event(&mut self.document, &mut self.forms, request.node, success);
            if outcome.layout_changed { self.reflow(); }
        }
        // Finish this owned resource task before consuming its queued navigation.
        self.resume_background_loading();
        self.validate_control_focus();
        self.sync_editors();
        self.show_script_errors();
        if self.view == View::Resources { self.refresh_resource_view(); }
    }

    /// Scripts hear of a file whose image is not in the document. Nothing is
    /// drawn, and the file waits for the image to enter.
    fn finish_image_outside(&mut self, request: &DynamicImage, result: Result<crate::image::DecodedImage, String>) {
        let node = request.node;
        let size = result.as_ref().ok().map(|asset| size_at(asset, request.density));
        let page = self.scripting.as_mut().expect("the page has asked for the file");
        let announced = page.settle_dynamic_image(request, size.is_some());
        page.hold_image_outside(node, size);
        let outcome = if announced { page.finish_image_event(&mut self.document, &mut self.forms, node, size.is_some()) } else { Default::default() };
        let held = page.holds_image_outside(node);
        match result {
            Ok(asset) if held => self.keep_image_outside(node, request.density, asset),
            Ok(_) => {}
            Err(error) => {
                self.forget_picture(node);
                self.events.push(format!("DYNAMIC IMAGE node {node}: {error}"));
            }
        }
        if outcome.layout_changed { self.reflow(); }
        self.resume_background_loading();
        self.validate_control_focus();
        self.sync_editors();
        self.show_script_errors();
        if self.view == View::Resources { self.refresh_resource_view(); }
    }

    /// The node may have shown an earlier file while it was in the document.
    fn forget_picture(&mut self, node: usize) {
        self.images.remove(&node);
        self.animations.remove(&node);
        self.image_densities.remove(&node);
    }

    pub(super) fn keep_image_outside(&mut self, node: usize, density: f64, asset: crate::image::DecodedImage) {
        self.forget_picture(node);
        if let Some(worker) = &self.dynamic_images { worker.keep(self.script_epoch, node, density, asset); }
    }
}
