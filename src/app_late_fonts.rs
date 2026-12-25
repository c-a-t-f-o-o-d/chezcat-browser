//! Fonts that arrive after the page is shown: those that do not hold it up,
//! and those that its text needs only later.
//! https://www.w3.org/TR/css-fonts-4/#font-display-timeline
use super::*;
use crate::fonts::Order;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

/// All fonts of a page, with those before it was shown, and one of them.
const TOTAL_BYTES: usize = 16 * 1024 * 1024;
const FONT_BYTES: usize = 8 * 1024 * 1024;

struct Job {
    order: Order,
    base: Location,
    origin: Location,
    policy: Arc<crate::csp::PolicySet>,
    blocking: Arc<crate::blocking::Policy>,
    network: crate::network_trace::Trace,
}

struct Completion { order: Order, finished: Instant, result: Result<Arc<crate::font::Font>, String>, events: Vec<String> }

/// The thread ends when its owner has gone.
struct Worker {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Completion>,
    cancel: Arc<AtomicBool>,
    wake: Arc<Mutex<loader::Wake>>,
}

impl Drop for Worker {
    fn drop(&mut self) { self.cancel.store(true, Ordering::Relaxed); }
}

#[derive(Default)]
pub(super) struct LateFonts {
    worker: Option<Worker>,
    /// The faces on their way, and when the page asked for them.
    asked: HashMap<u64, Instant>,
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
    fn new(wake: loader::Wake, trust: Arc<crate::trust::Store>, cookies: Arc<crate::cookies::Session>, used: usize) -> Result<Self, String> {
        let (jobs, queue) = mpsc::channel::<Job>();
        let (finished, done) = mpsc::channel();
        let (cancel, wake) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(wake)));
        let (canceled, notice) = (cancel.clone(), wake.clone());
        std::thread::Builder::new().name("font-loader".into()).spawn(move || {
            let mut loader = Loader { cancel: canceled, trust, cookies, known: HashMap::new(), used };
            while let Ok(job) = queue.recv() {
                let mut events = Vec::new();
                let result = loader.load(&job, &mut events);
                if loader.cancel.load(Ordering::Relaxed) || finished.send(Completion { order: job.order, finished: Instant::now(), result, events }).is_err() { return; }
                let wake = notice.lock().map(|wake| wake.clone());
                if let Ok(wake) = wake { wake(); }
            }
        }).map_err(|error| format!("Cannot start font loader: {error}"))?;
        Ok(Self { jobs, done, cancel, wake })
    }
}

type Known = HashMap<(String, Option<String>), Result<Arc<crate::font::Font>, String>>;

struct Loader {
    cancel: Arc<AtomicBool>,
    trust: Arc<crate::trust::Store>,
    cookies: Arc<crate::cookies::Session>,
    /// Faces can share a file. A failure is not tried again.
    known: Known,
    used: usize,
}

impl Loader {
    /// The first source that gives a font.
    fn load(&mut self, job: &Job, events: &mut Vec<String>) -> Result<Arc<crate::font::Font>, String> {
        let mut failures = Vec::new();
        for source in &job.order.face.sources {
            let font = match source {
                crate::css::FontSource::Local(name) => crate::fonts::Book::system().local(name, &job.order.face.wanted())
                    .map(|face| face.font.clone()).ok_or_else(|| format!("local({name}) is not in the available named font set")),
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

    fn check(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) { Err("Font request canceled.".into()) } else { Ok(()) }
    }

    fn fetch(&mut self, job: &Job, source: &str, events: &mut Vec<String>) -> Result<Arc<crate::font::Font>, String> {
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
        if let Some(known) = self.known.get(&key) { return known.clone(); }
        let result = self.bytes(job, source, target.as_ref(), events)
            .and_then(|bytes| crate::font::Font::parse_named(&bytes, part.as_deref()).map(Arc::new));
        self.check()?;
        self.known.insert(key, result.clone());
        result
    }

    fn bytes(&mut self, job: &Job, source: &str, target: Option<&Location>, events: &mut Vec<String>) -> Result<Vec<u8>, String> {
        let limit = TOTAL_BYTES.saturating_sub(self.used).min(FONT_BYTES);
        if limit == 0 { return Err("Page font source budget is full (16 MiB).".into()); }
        let bytes = match target {
            None => crate::image_data::open(source)?.bytes(&|| self.check())?,
            Some(target) => match (&target.url, &job.origin.url) {
                (Some(url), Some(origin)) => {
                    let filter = |url: &crate::url::HttpUrl| { self.check()?; job.blocking.check(url) };
                    let pool = crate::http::Pool::new(&self.cancel, &self.trust).with_cookie_session(self.cookies.clone(), Some(origin.clone()))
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
        self.used = self.used.checked_add(bytes.len()).filter(|used| *used <= TOTAL_BYTES).ok_or("Page font source budget is full (16 MiB).")?;
        Ok(bytes)
    }
}

impl App {
    /// Take over the faces that the style sheets of the page have now.
    pub(super) fn follow_font_faces(&mut self, faces: &crate::css::SheetFaces) -> bool {
        let rules = faces.iter().map(|(owner, face)| {
            let base = self.style_bases.get(owner);
            crate::fonts::FaceRule { owner: *owner, inline: base.is_none(), face: face.clone(), base: Some(base.unwrap_or(&self.base_location).clone()) }
        }).collect();
        if !self.fonts.replan(rules) { return false; }
        self.late_fonts.asked.retain(|id, _| self.fonts.page_fonts.has(*id));
        if let Some(page) = &mut self.scripting { page.update_fonts(&self.fonts); }
        true
    }

    /// Ask for the fonts that the last layout has missed.
    pub(super) fn request_late_fonts(&mut self) {
        // A stopped page can still be drawn anew, but asks for nothing.
        if self.native_page_stopped() { return; }
        for order in self.fonts.page_fonts.take_wanted() {
            let id = order.id;
            let label = label(&order);
            if self.late_fonts.worker.is_none() {
                match Worker::new(self.wake.clone(), self.trust.clone(), self.cookies.clone(), self.fonts.page_fonts.source_bytes()) {
                    Ok(worker) => self.late_fonts.worker = Some(worker),
                    Err(error) => { self.fonts.page_fonts.failed(id); self.events.push(format!("FONT {label}: {error}")); continue; }
                }
            }
            let job = Job {
                base: order.base.clone().unwrap_or_else(|| self.base_location.clone()), order, origin: self.location.clone(),
                policy: Arc::new(self.document_policy.clone()),
                blocking: Arc::new(crate::blocking::Policy::new(&self.profile.data().settings.blocking)),
                network: self.resource_network.clone(),
            };
            if self.late_fonts.worker.as_ref().is_some_and(|worker| worker.jobs.send(job).is_ok()) {
                self.late_fonts.asked.insert(id, Instant::now());
            } else {
                self.fonts.page_fonts.failed(id);
                self.events.push(format!("FONT {label}: the font loader has ended"));
            }
        }
    }

    pub(super) fn cancel_late_fonts(&mut self) {
        self.late_fonts = LateFonts::default();
        self.fonts.page_fonts.give_up();
    }

    pub(super) fn poll_late_fonts(&mut self) -> bool {
        let (mut any, mut arrived) = (false, false);
        while let Some(Completion { order, finished, result, events }) = self.late_fonts.worker.as_ref().and_then(|worker| worker.done.try_recv().ok()) {
            let Some(asked) = self.late_fonts.asked.remove(&order.id) else { continue };
            any = true;
            self.events.extend(events);
            let in_time = order.face.display.patience().is_none_or(|patience| finished.saturating_duration_since(asked) <= patience);
            let result = match result {
                Ok(_) if !in_time => { self.fonts.page_fonts.late(order.id); Ok("arrived too late for its font-display") }
                Ok(font) => self.fonts.settle(&order, font).map(|()| { arrived = true; "loaded after the page was shown" }),
                Err(error) => { self.fonts.page_fonts.failed(order.id); Err(error) }
            };
            self.events.push(format!("FONT {}: {}", label(&order), result.map_or_else(|error| error, str::to_owned)));
        }
        if !any { return false; }
        let pending = self.page_images_pending();
        if let Some(page) = &mut self.scripting {
            if arrived { page.update_fonts(&self.fonts); }
            page.set_background_pending(pending);
        }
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
