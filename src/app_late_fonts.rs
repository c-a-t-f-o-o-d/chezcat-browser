//! Fonts that arrive after the page is shown: those that do not hold it up,
//! and those that its text needs only later.
//! https://www.w3.org/TR/css-fonts-4/#font-display-timeline
use super::*;
use crate::fonts::Order;
use crate::loader::numbered::Side;
use crate::loader::page_decode::{self, decode};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Instant;

/// All fonts of a page, with those before it was shown, and one of them.
const TOTAL_BYTES: usize = 16 * 1024 * 1024;
const FONT_BYTES: usize = 8 * 1024 * 1024;
/// So many fonts are requested at the same time.
const THREADS: usize = 4;

struct Job {
    order: Order,
    base: Location,
    origin: Location,
    policy: Arc<crate::csp::PolicySet>,
    blocking: Arc<crate::blocking::Policy>,
    network: crate::network_trace::Trace,
    side: Side,
}

struct Completion { order: Order, finished: Instant, result: Outcome, events: Vec<String> }

/// The threads end when their owner has gone.
struct Worker {
    jobs: mpsc::Sender<Job>,
    queue: Arc<Mutex<mpsc::Receiver<Job>>>,
    finished: mpsc::Sender<Completion>,
    done: mpsc::Receiver<Completion>,
    loader: Arc<Loader>,
    threads: usize,
    wake: Arc<Mutex<loader::Wake>>,
}

/// A face on its way.
struct Asked {
    at: Instant,
    /// When its text is shown without it, if it is not shown yet.
    reveal: Option<Instant>,
}

impl Drop for Worker {
    fn drop(&mut self) { self.loader.cancel.store(true, Ordering::Relaxed); }
}

#[derive(Default)]
pub(super) struct LateFonts {
    worker: Option<Worker>,
    asked: HashMap<u64, Asked>,
    /// New faces wait for the layout that finds out whether text needs them.
    pub(super) unsettled: bool,
}

impl LateFonts {
    pub(super) fn pending(&self) -> bool { self.unsettled || !self.asked.is_empty() }

    pub(super) fn set_wake(&self, wake: &loader::Wake) {
        if let Some(worker) = &self.worker {
            if let Ok(mut known) = worker.wake.lock() { *known = wake.clone(); }
        }
    }
}

impl Worker {
    fn new(wake: loader::Wake, trust: Arc<crate::trust::Store>, cookies: Arc<crate::cookies::Session>, used: usize, decoded: usize) -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        let (finished, done) = mpsc::channel();
        let loader = Loader { cancel: Arc::new(AtomicBool::new(false)), trust, cookies, known: Mutex::default(), used: AtomicUsize::new(used), decoded: AtomicUsize::new(decoded) };
        Self { jobs, queue: Arc::new(Mutex::new(queue)), finished, done, loader: Arc::new(loader), threads: 0, wake: Arc::new(Mutex::new(wake)) }
    }

    /// Load the font of a face, while `busy` others are on their way.
    fn submit(&mut self, job: Job, busy: usize) -> Result<(), String> {
        if self.threads <= busy && self.threads < THREADS {
            let (loader, queue, finished, notice) = (self.loader.clone(), self.queue.clone(), self.finished.clone(), self.wake.clone());
            let started = std::thread::Builder::new().name("font-loader".into()).spawn(move || loop {
                // One idle thread waits for the next job, the others for it.
                let job = match queue.lock() { Ok(queue) => queue.recv(), Err(_) => return };
                let Ok(job) = job else { return };
                let mut events = Vec::new();
                let result = loader.load(&job, &mut events);
                if loader.cancel.load(Ordering::Relaxed) || finished.send(Completion { order: job.order, finished: Instant::now(), result, events }).is_err() { return; }
                let wake = notice.lock().map(|wake| wake.clone());
                if let Ok(wake) = wake { wake(); }
            });
            match started {
                Ok(_) => self.threads += 1,
                Err(error) if self.threads == 0 => return Err(format!("Cannot start font loader: {error}")),
                Err(_) => {}
            }
        }
        self.jobs.send(job).map_err(|_| "The font loader has ended.".into())
    }
}

type Outcome = Result<Arc<crate::font::Sealed>, String>;

struct Loader {
    cancel: Arc<AtomicBool>,
    trust: Arc<crate::trust::Store>,
    cookies: Arc<crate::cookies::Session>,
    /// Faces can share a file, also at the same time. A failure is not tried
    /// again.
    known: Mutex<HashMap<(String, Option<String>), Arc<OnceLock<Outcome>>>>,
    used: AtomicUsize,
    /// What the fonts take that are unpacked.
    decoded: AtomicUsize,
}

impl Loader {
    /// The first source that gives a font.
    fn load(&self, job: &Job, events: &mut Vec<String>) -> Outcome {
        if let Some(bytes) = &job.order.bytes {
            self.count(bytes.len())?;
            return self.decode(job.side, bytes, None);
        }
        let mut failures = Vec::new();
        for source in &job.order.face.sources {
            let font = match source {
                crate::css::FontSource::Local(name) => crate::fonts::Book::system().local(name, &job.order.face.wanted())
                    .map(|face| face.font.sealed()).ok_or_else(|| format!("local({name}) is not in the available named font set")),
                crate::css::FontSource::Url { unsupported_technology: true, .. } => Err("src tech() requirements are not implemented".into()),
                crate::css::FontSource::Url { format: Some(format), .. } if !crate::font::known_format(format) =>
                    Err(format!("src format({format}) is not implemented")),
                crate::css::FontSource::Url { url, .. } => self.fetch(job, url, events)
                    .map_err(|error| format!("{}: {error}", url.chars().take(100).collect::<String>())),
            };
            match font {
                Ok(font) => return Ok(font),
                Err(error) => failures.push(error),
            }
        }
        Err(if failures.is_empty() { "No supported font source.".into() } else { failures.join("; ") })
    }

    /// Parsed on the page side, not by the thread that fetches.
    fn decode(&self, side: Side, bytes: &[u8], part: Option<&str>) -> Outcome {
        let font = decode(side, page_decode::Font { bytes: bytes.into(), part: part.map(Into::into) }, &|| self.check())?;
        self.decoded.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| used.checked_add(font.size()).filter(|used| *used <= crate::fonts::MAX_DECODED_BYTES))
            .map_err(|_| crate::fonts::DECODED_FULL)?;
        Ok(font)
    }

    fn check(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) { Err("Font request canceled.".into()) } else { Ok(()) }
    }

    fn fetch(&self, job: &Job, source: &str, events: &mut Vec<String>) -> Outcome {
        self.check()?;
        let part = crate::font::fragment(source)?;
        let data = crate::image_data::is_data(source);
        let target = if data {
            job.policy.allows_embedded_font(usize::MAX)?;
            None
        } else {
            let target = job.policy.upgrade_resource(usize::MAX, &navigation::resolve(source, &job.base)?)?;
            if let Some(url) = &target.url { job.blocking.check(url)?; }
            job.policy.allows_font(usize::MAX, &target)?;
            Some(target)
        };
        let address = target.as_ref().map_or_else(|| source.split('#').next().unwrap_or(source).to_owned(), |target| {
            let mut target = target.clone();
            target.fragment = None;
            target.display()
        });
        let key = (address, part.clone());
        let known = self.known.lock().map_err(|_| "The font loader has failed.")?.entry(key).or_default().clone();
        let result = known.get_or_init(|| self.bytes(job, source, target.as_ref(), events)
            .and_then(|bytes| self.decode(job.side, &bytes, part.as_deref())));
        self.check()?;
        result.clone()
    }

    fn bytes(&self, job: &Job, source: &str, target: Option<&Location>, events: &mut Vec<String>) -> Result<Vec<u8>, String> {
        let limit = TOTAL_BYTES.saturating_sub(self.used.load(Ordering::Relaxed)).min(FONT_BYTES);
        if limit == 0 { return Err("Page font source budget is full (16 MiB).".into()); }
        let bytes = match target {
            None => decode(job.side, page_decode::DataAddress::Font(source.into()), &|| self.check())?,
            Some(target) => match (&target.url, &job.policy.web_origin(&job.origin)) {
                (Some(url), Some(origin)) => {
                    let filter = |url: &crate::url::HttpUrl| { self.check()?; job.blocking.check(url) };
                    let pool = crate::http::Pool::new(&self.cancel, &self.trust).for_page(job.side).with_cookie_session(self.cookies.clone(), Some(origin.clone()))
                        .with_network_trace(job.network.clone()).with_resource_filter(&filter);
                    // The policy sees every address on the way.
                    let hops = std::sync::atomic::AtomicUsize::new(0);
                    let web = |url: &crate::url::HttpUrl| Location { url: Some(url.clone()), path: None, root: None, fragment: None };
                    let allowed = |url: &crate::url::HttpUrl| job.policy.allows_font_redirected(usize::MAX, &web(url), hops.fetch_add(1, Ordering::Relaxed) > 0);
                    let response = pool.fetch_font(url, limit, origin, crate::http::FetchMode::Normal, "font", &allowed,
                        job.policy.upgrades_insecure_requests(usize::MAX)?)?;
                    job.policy.allows_font_redirected(usize::MAX, &web(&response.url), hops.load(Ordering::Relaxed) > 1)?;
                    events.extend(response.events);
                    crate::fonts::check_response(response.status, &response.headers)?;
                    response.body
                }
                (Some(_), None) => return Err("Local pages do not automatically fetch network fonts.".into()),
                (None, Some(_)) => return Err("A web document cannot load local font files.".into()),
                (None, None) => navigation::read_limited_location(target, limit)?,
            },
        };
        self.count(bytes.len())?;
        Ok(bytes)
    }

    fn count(&self, bytes: usize) -> Result<(), String> {
        self.used.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| used.checked_add(bytes).filter(|used| *used <= TOTAL_BYTES))
            .map(|_| ()).map_err(|_| "Page font source budget is full (16 MiB).".into())
    }
}

impl App {
    /// Take over the faces that the style sheets of the page have now.
    pub(super) fn follow_font_faces(&mut self, faces: &crate::css::SheetFaces) -> bool {
        let rules = crate::fonts::rules(faces, &self.style_bases, &self.base_location);
        let Some(page) = &mut self.scripting else { return self.fonts.replan(rules) && self.follow_font_plan(None) };
        page.follow_font_rules(rules);
        let plan = page.page_fonts();
        self.follow_font_plan(Some(&plan))
    }

    /// Take over the faces that the page has now. True if text can use others.
    pub(super) fn follow_font_plan(&mut self, plan: Option<&crate::fonts::PageFonts>) -> bool {
        let changed = plan.is_none_or(|plan| {
            let mut plan = plan.clone();
            plan.link(&self.fonts.page_fonts);
            self.fonts.adopt(&plan)
        });
        self.late_fonts.asked.retain(|id, _| self.fonts.page_fonts.has(*id));
        if let Some(page) = self.scripting.as_mut().filter(|_| changed) { page.update_fonts(&self.fonts); }
        changed
    }

    /// Ask for the fonts that the last layout has missed.
    pub(super) fn request_late_fonts(&mut self) {
        // A stopped page can still be drawn anew, but asks for nothing.
        if self.native_page_stopped() {
            if self.fonts.page_fonts.give_up() { self.show_unseen_text(); }
            return;
        }
        for order in self.fonts.page_fonts.take_wanted() {
            let (id, label, since, block) = (order.id, label(&order), order.since, order.face.shown().block());
            let job = Job {
                base: order.base.clone().unwrap_or_else(|| self.base_location.clone()), order, origin: self.location.clone(),
                policy: Arc::new(self.document_policy.clone()),
                blocking: Arc::new(crate::blocking::Policy::new(&self.profile.data().settings.blocking)),
                network: self.resource_network.clone(),
                side: self.page_side,
            };
            let busy = self.late_fonts.asked.len();
            let worker = self.late_fonts.worker.get_or_insert_with(|| {
                Worker::new(self.wake.clone(), self.trust.clone(), self.cookies.clone(), self.fonts.page_fonts.source_bytes(), self.fonts.unpacked_bytes())
            });
            match worker.submit(job, busy) {
                Ok(()) => { self.late_fonts.asked.insert(id, Asked { at: Instant::now(), reveal: (!block.is_zero()).then(|| since + block) }); }
                Err(error) => {
                    self.fonts.page_fonts.failed(id);
                    self.events.push(format!("FONT {label}: {error}"));
                    self.report_font_answers();
                }
            }
        }
    }

    /// Scripts can wait for the answer where nothing is painted.
    fn report_font_answers(&mut self) {
        if let Some(page) = &mut self.scripting { page.update_fonts(&self.fonts); }
        if self.native_page_active() && self.document.scripting_enabled { self.enqueue_native_resource(super::page_resource_events::Delivery::Fonts); }
    }

    /// Paint again, because text need not wait for its font any longer.
    pub(super) fn show_unseen_text(&mut self) {
        if self.native_page_active() { self.request_visual_update(); return; }
        // Pages draw their text anew each time, but keep their pictures.
        if self.alternate.is_none() && self.sync_inline_svg_viewports(Instant::now()) { self.sync_svg_motions(); }
    }

    /// When text without its font has to be shown.
    pub(super) fn next_font_timer(&self) -> Option<Instant> { self.late_fonts.asked.values().filter_map(|asked| asked.reveal).min() }

    pub(super) fn poll_font_timer_at(&mut self, now: Instant) -> bool {
        let mut due = false;
        for asked in self.late_fonts.asked.values_mut() {
            if asked.reveal.is_some_and(|reveal| reveal <= now) { asked.reveal = None; due = true; }
        }
        if due { self.show_unseen_text(); }
        due
    }

    pub(super) fn cancel_late_fonts(&mut self) {
        self.late_fonts = LateFonts::default();
        if self.fonts.page_fonts.give_up() { self.report_font_answers(); }
        else if let Some(page) = &mut self.scripting { page.update_fonts(&self.fonts); }
    }

    pub(super) fn poll_late_fonts(&mut self) -> bool {
        let mut any = false;
        while let Some(Completion { order, finished, result, events }) = self.late_fonts.worker.as_ref().and_then(|worker| worker.done.try_recv().ok()) {
            let Some(asked) = self.late_fonts.asked.remove(&order.id) else { continue };
            any = true;
            self.events.extend(events);
            let in_time = self.fonts.page_fonts.asked(order.id) || order.face.shown().patience().is_none_or(|patience| finished.saturating_duration_since(asked.at) <= patience);
            let result = match result {
                Ok(_) if !in_time => { self.fonts.page_fonts.late(order.id); Ok("arrived too late for its font-display") }
                // The worker can have the font of a `local()` source itself.
                Ok(font) => font.opened().ok_or_else(|| "The font cannot be read.".to_owned()).and_then(|font| self.fonts.settle(&order, font)).map(|()| "loaded after the page was shown"),
                Err(error) => { self.fonts.page_fonts.failed(order.id); Err(error) }
            };
            self.events.push(format!("FONT {}: {}", label(&order), result.map_or_else(|error| error, str::to_owned)));
        }
        if !any { return false; }
        let pending = self.page_images_pending();
        if let Some(page) = &mut self.scripting { page.set_background_pending(pending); }
        self.report_font_answers();
        if self.native_page_active() {
            self.acknowledge_native_backgrounds();
            // A face that failed gives its text to the next one of its family.
            self.request_native_presentation();
        } else {
            self.reflow_preserving_drag();
        }
        if self.view == View::Resources { self.refresh_resource_view(); }
        true
    }
}

fn label(order: &Order) -> String { format!("{} {}", order.face.family, order.face.weight) }

#[cfg(test)]
#[path = "app_late_fonts_tests.rs"]
mod tests;
