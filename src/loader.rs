//! One replaceable navigation mailbox, with small scoped image-fetch batches.
//! Network work stays off the window thread; navigation owns all resource reuse.
use crate::html::{self, Document, NodeKind};
use crate::http;
use crate::image::{self, Animation, Bitmap};
use crate::navigation::{self, Location};
use crate::trust;
use crate::{csp, css, font, fonts};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[path = "document_encoding.rs"]
mod document_encoding;
pub(crate) use document_encoding::xhr_html_encoding;
#[path = "script_encoding.rs"]
mod script_encoding;
pub(crate) use script_encoding::{decode_script, script_fallback};
#[path = "stylesheet_encoding.rs"]
mod stylesheet_encoding;
pub(crate) use stylesheet_encoding::{decode as decode_stylesheet, environment as stylesheet_environment};
#[cfg(test)]
#[path = "loader_document_encoding_app_tests.rs"]
mod document_encoding_app_tests;

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[path = "loader_initial_viewport.rs"]
mod initial_viewport;
pub(crate) use initial_viewport::{InitialViewport, PreparedViewport, ViewportRequest};

pub(crate) fn read_local_media(path: &std::path::Path, limit: usize, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    read_local_media_checked(path,limit,&||check_cancel(cancel))
}
pub(crate) fn read_local_media_checked(path: &std::path::Path, limit: usize, check: &dyn Fn()->Result<(),String>) -> Result<Vec<u8>, String> {
    check()?;
    read_local_media_open(navigation::open_local_file(path)?, limit, check)
}

fn read_local_media_location(location: &Location, limit: usize, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    let path = location.path.as_ref().ok_or("Media has no local file path.")?;
    let root = location.root.as_ref().ok_or("Media has no content root.")?;
    let check = || check_cancel(cancel);
    check()?;
    read_local_media_open(navigation::open_local_file_in_root(path, root)?, limit, &check)
}

fn read_local_media_open(mut file: std::fs::File, limit: usize, check: &dyn Fn()->Result<(),String>) -> Result<Vec<u8>, String> {
    use std::io::Read;
    if file.metadata().map_err(|error| error.to_string())?.len() > limit as u64 {
        return Err("Media input byte allowance exceeded.".into());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        check()?;
        let count = file.read(&mut chunk).map_err(|error| error.to_string())?;
        if count == 0 { return Ok(bytes); }
        if bytes.len().checked_add(count).is_none_or(|size| size > limit) {
            return Err("Media input byte allowance exceeded.".into());
        }
        bytes.try_reserve(count).map_err(|_| "Could not grow the encoded media buffer.")?;
        bytes.extend_from_slice(&chunk[..count]);
    }
}

/// User-controlled capabilities captured once for each document load.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadOptions {
    pub media_limits: crate::media::Limits,
    pub audio_limits: crate::audio::Limits,
    /// Host-selected script policy; page content cannot change it.
    pub stylesheet_limits: css::StylesheetLimits,
    pub script_capacity: crate::javascript::limits::Capacities,
    pub javascript: bool,
    /// The host can accept parser script requests after the document handoff.
    pub(crate) parser_async_scripts: bool,
    pub images: bool,
    pub blocking: Arc<crate::blocking::Policy>,
    /// Captured CSS viewport and device/page-zoom density for image selection.
    pub viewport_width: u32,
    pub viewport_height: u32,
    /// Unrounded CSS viewport including the App scrollbar; separate from image line width.
    pub media_environment: Option<css::MediaEnvironment>,
    pub density_milli: u32,
    /// Previous top-level document, for conservative SameSite cookie checks.
    pub cookie_origin: Option<crate::url::HttpUrl>,
    pub cookie_same_site: Option<bool>,
    /// Browser-owned Fetch Metadata provenance, independent of cookie eligibility.
    pub(crate) navigation_initiator: http::NavigationInitiator,
    /// Committed source of an automatic document navigation, independent of its destination.
    pub script_origin: Option<crate::url::HttpUrl>,
    /// Verified source for a page-initiated document request. Direct address-bar
    /// navigation has no source document and remains browser initiated.
    pub(crate) local_network_source: Option<(crate::url::HttpUrl, http::AddressSpace)>,
    /// The initiating document's CSP for a form submission.
    pub form_policy: Option<Arc<csp::PolicySet>>,
}

impl LoadOptions {
    /// Forms (including GET forms) always retain their initiating origin.
    /// Only a direct Location GET can select a different HTTPS origin. Bind
    /// the initial request and every redirect to that one destination.
    fn script_document_pin(
        &self, initial: &Location, request: &http::Request,
    ) -> Result<(Option<crate::url::HttpUrl>, bool), String> {
        let Some(source) = &self.script_origin else { return Ok((None, false)) };
        let target = initial.url.as_ref().ok_or("Script navigation requires a web destination.")?;
        if source.same_origin(target) {
            return Ok((Some(source.clone()), false));
        }
        if matches!(request, http::Request::Get)
            && self.form_policy.is_none()
            && self.cookie_origin.as_ref() == Some(source)
            && navigation::secure_location_target(source, target)
        {
            return Ok((Some(target.clone()), true));
        }
        Err("Cross-origin script navigation requires an eligible HTTPS Location GET.".into())
    }
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self {
            media_limits: crate::media::Limits::default(),
            audio_limits: crate::audio::Limits::default(),
            stylesheet_limits: css::StylesheetLimits::default(),
            script_capacity: crate::javascript::limits::BROWSER_CAPACITIES,
            javascript: true,
            parser_async_scripts: false,
            images: true,
            blocking: Arc::new(crate::blocking::Policy::default()),
            viewport_width: 1068,
            viewport_height: 660,
            media_environment: Some(css::MediaEnvironment::desktop_viewport(1080,660,1.0)),
            density_milli: 1000,
            cookie_origin: None,
            cookie_same_site: None,
            navigation_initiator: http::NavigationInitiator::Direct,
            script_origin: None,
            local_network_source: None,
            form_policy: None,
        }
    }
}

const MAX_LOCAL_HTML_BYTES: usize = 32 * 1024 * 1024;
pub(crate) const BACKGROUND_FETCH_PARALLELISM: usize = 3;
const MAX_LOCAL_PLAIN_TEXT_BYTES: usize = 1024 * 1024;
// HTTP applies this document-body cap after distinguishing attachments. Text
// decoding retains the same bound for its resulting UTF-8 source.
const MAX_NETWORK_TEXT_BYTES: usize = 2 * 1024 * 1024;
// Decoded backing and optional reuse metadata each have a byte allowance.
pub(crate) const MAX_DECODED_IMAGE_BYTES: usize = 64 * 1024 * 1024;

pub struct Script {
    pub node: usize,
    pub source: String,
    pub label: ScriptLabel,
}

// Script type and error visibility are captured during preparation. DOM
// mutations cannot turn a module into a global script or change its authority.
#[derive(Debug)]
pub struct ScriptLabel {
    text: String,
    error_visibility: crate::javascript::ClassicErrorVisibility,
    network: bool,
    pub(crate) module: bool,
    pub(crate) meta_referrer_policy: Option<html::MetaReferrerPolicy>,
}

impl ScriptLabel {
    fn parser_inline(text: String) -> Self {
        Self { text, error_visibility: crate::javascript::ClassicErrorVisibility::Report, network: false, module: false, meta_referrer_policy: None }
    }

    pub(crate) fn network(url: &crate::url::HttpUrl, muted_errors: bool) -> Self {
        use crate::javascript::ClassicErrorVisibility::{Muted, Report};
        let error_visibility = if muted_errors { Muted } else { Report };
        Self { text: url.display(), error_visibility, network: true, module: false, meta_referrer_policy: None }
    }

    pub(crate) fn error_filename(&self) -> Option<&str> {
        (self.network && self.error_visibility == crate::javascript::ClassicErrorVisibility::Report)
            .then_some(self.text.as_str())
    }

    pub(crate) fn error_visibility(&self) -> crate::javascript::ClassicErrorVisibility {
        self.error_visibility
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }
}

impl From<String> for ScriptLabel {
    fn from(text: String) -> Self {
        Self { text, error_visibility: crate::javascript::ClassicErrorVisibility::DiagnosticOnly, network: false, module: false, meta_referrer_policy: None }
    }
}

#[cfg(test)]
impl From<&str> for ScriptLabel {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl Script {
    pub(crate) fn payload_bytes(&self)->usize{self.source.capacity().saturating_add(self.label.text.capacity())}
}
fn retain_script(scripts:&mut Vec<Script>,payload:&mut usize,script:Script,limit:usize)->Result<(),String> {
    let owned=script.payload_bytes();
    let before=scripts.capacity();let slot=std::mem::size_of::<Script>();
    let used=payload.checked_add(before.saturating_mul(slot)).and_then(|bytes|bytes.checked_add(owned)).filter(|bytes|*bytes<=limit).ok_or("Retained script record/source storage exhausted.")?;
    if scripts.len()==before {
        let growth=before.max(4).min((limit-used)/slot);
        let capacity=before.checked_add(growth).filter(|_|growth>0).ok_or("Retained script list backing exhausted.")?;
        let mut next=Vec::new();next.try_reserve_exact(capacity).map_err(|_|"Could not reserve retained script list.")?;
        if next.capacity().saturating_sub(before).saturating_mul(slot)>limit-used{return Err("Allocated script list exceeds its storage allowance.".into());}
        next.append(scripts);*scripts=next;
    }
    *payload+=owned;scripts.push(script);Ok(())
}

const PARSER_SCRIPT_FAILURE_SLOT: usize = std::mem::size_of::<html::ParserScriptFailure>();

#[derive(Debug)]
pub(crate) struct ParserAsyncScripts {
    pub(crate) entries: Vec<ParserAsyncScript>,
    pub(crate) network: Arc<ParserAsyncNetwork>,
}

#[derive(Debug)]
pub(crate) struct ParserAsyncScript {
    pub(crate) node: usize,
    pub(crate) policy_refused: bool,
}

#[derive(Debug)]
pub(crate) struct ParserAsyncNetwork {
    pub(crate) mode: http::FetchMode,
    pub(crate) started: Instant,
    allowance: Arc<NetworkAllowance>,
}

impl ParserAsyncNetwork {
    pub(crate) fn reserve(&self, limit: usize, cancel: &AtomicBool) -> Result<NetworkReservation, String> {
        self.allowance.reserve(limit, self.started, cancel)
    }
}

#[derive(Debug, Default)]
struct NetworkAllowance {
    state: std::sync::Mutex<NetworkBalance>,
    released: std::sync::Condvar,
}

#[derive(Debug, Default)]
struct NetworkBalance {
    unspent: usize,
    reserved: usize,
}

impl NetworkAllowance {
    fn reserve(self: &Arc<Self>, requested: usize, started: Instant, cancel: &AtomicBool) -> Result<NetworkReservation, String> {
        let mut balance = self.state.lock().unwrap();
        loop {
            check_cancel(cancel)?;
            let time_left = Duration::from_secs(45).saturating_sub(started.elapsed());
            if time_left.is_zero() {
                return Err("Page resource time budget reached (45 seconds).".into());
            }
            let limit = requested.min(balance.unspent);
            if limit == 0 {
                return Err("Page resource download budget is full (256 MiB).".into());
            }
            if limit <= balance.unspent - balance.reserved {
                balance.reserved += limit;
                return Ok(NetworkReservation { allowance: Some(self.clone()), limit, charged: 0 });
            }
            // The other background worker may still refund its unused bytes.
            // Wake on release and still observe this request's independent stop.
            balance = self.released.wait_timeout(balance, time_left.min(Duration::from_millis(100))).unwrap().0;
        }
    }
}

/// Reserve before each transfer so the image and async script workers cannot
/// both spend the same remaining page allowance.
pub(crate) struct NetworkReservation {
    allowance: Option<Arc<NetworkAllowance>>,
    limit: usize,
    charged: usize,
}

impl NetworkReservation {
    pub(crate) fn limit(&self) -> usize { self.limit }

    pub(crate) fn charge(&mut self, bytes: usize) {
        self.charged = self.charged.saturating_add(bytes).min(self.limit);
    }
}

impl Drop for NetworkReservation {
    fn drop(&mut self) {
        if let Some(allowance) = &self.allowance {
            let mut balance = allowance.state.lock().unwrap();
            balance.unspent -= self.charged;
            balance.reserved -= self.limit;
            allowance.released.notify_all();
        }
    }
}

fn parser_async_slot_bytes(doc: &Document) -> usize {
    doc.parser_async_scripts.as_ref().map_or(0, |scripts| {
        scripts.entries.capacity().saturating_mul(std::mem::size_of::<ParserAsyncScript>())
    })
}

fn script_storage_after_parser_records(doc: &Document, limit: usize) -> usize {
    limit
        .saturating_sub(doc.parser_script_failures.capacity().saturating_mul(PARSER_SCRIPT_FAILURE_SLOT))
        .saturating_sub(parser_async_slot_bytes(doc))
}

fn retain_parser_async_script(loaded: &mut Loaded, entry: ParserAsyncScript, script_payload: usize, limit: usize, mode: http::FetchMode, started: Instant) -> Result<(), String> {
    let used = limit - script_storage_after_parser_records(&loaded.document, limit);
    let used = used.saturating_add(script_payload)
        .saturating_add(loaded.scripts.capacity().saturating_mul(std::mem::size_of::<Script>()));
    let scripts = loaded.document.parser_async_scripts.get_or_insert_with(|| ParserAsyncScripts {
        entries: Vec::new(),
        network: Arc::new(ParserAsyncNetwork { mode, started, allowance: Arc::new(NetworkAllowance::default()) }),
    });
    if scripts.entries.len() == scripts.entries.capacity() {
        let available = limit.saturating_sub(used);
        let before = scripts.entries.capacity();
        let slot = std::mem::size_of::<ParserAsyncScript>();
        let growth = before.max(1).min(available / slot);
        let next_capacity = before.checked_add(growth).filter(|_| growth > 0)
            .ok_or("Parser async script record storage exhausted.")?;
        let mut next = Vec::new();
        next.try_reserve_exact(next_capacity).map_err(|_| "Could not reserve parser async script records.")?;
        if next.capacity().saturating_sub(before).saturating_mul(slot) > available {
            return Err("Allocated parser async script records exceed their storage allowance.".into());
        }
        next.append(&mut scripts.entries);
        scripts.entries = next;
    }
    scripts.entries.push(entry);
    Ok(())
}

fn retain_parser_script_failure(loaded: &mut Loaded, failure: html::ParserScriptFailure, script_payload: usize, limit: usize) -> Result<(), String> {
    let limit = limit.saturating_sub(parser_async_slot_bytes(&loaded.document));
    let failures = &mut loaded.document.parser_script_failures;
    let before = failures.capacity();
    if failures.len() == before {
        let slot = PARSER_SCRIPT_FAILURE_SLOT;
        let used = script_payload.saturating_add(loaded.scripts.capacity().saturating_mul(std::mem::size_of::<Script>()))
            .saturating_add(before.saturating_mul(slot));
        let available = limit.saturating_sub(used);
        let growth = before.max(1).min(available / slot);
        let next_capacity = before.checked_add(growth).filter(|_| growth > 0)
            .ok_or("Parser script result storage exhausted.")?;
        let mut next = Vec::new();
        next.try_reserve_exact(next_capacity).map_err(|_| "Could not reserve parser script result storage.")?;
        if next.capacity().saturating_sub(before).saturating_mul(slot) > available {
            return Err("Allocated parser script results exceed their storage allowance.".into());
        }
        next.append(failures);
        *failures = next;
    }
    failures.push(failure);
    Ok(())
}

pub struct Loaded {
    /// A local desktop navigation retains parser images before document startup.
    pub(crate) assembled_local: bool,
    pub document_timing:Option<crate::network_trace::DocumentTiming>,
    pub document_address_space: Option<http::AddressSpace>,
    pub media: Option<crate::media::Asset>,
    pub media_node: Option<usize>,
    pub audio: Option<Arc<crate::audio::Clip>>,
    pub network: crate::network_trace::Trace,
    pub location: Location,
    /// The final document exchange, after any redirects. Assets never inherit it.
    pub request: http::Request,
    pub cookie_same_site: bool,
    pub document_redirected: bool,
    pub base: Location,
    pub base_is_document_url: bool,
    pub document: Document,
    pub raw: String,
    pub styles: HashMap<usize, String>,
    pub(crate) stylesheet_cache: Option<Box<css::PreparedStylesheetCache>>,
    pub(crate) initial_viewport: Option<InitialViewport>,
    /// Final CSS response/local locations, keyed by external stylesheet owner.
    pub style_bases: HashMap<usize, Location>,
    pub fonts: fonts::Book,
    pub images: HashMap<usize, Arc<Bitmap>>,
    pub image_densities: HashMap<usize, f64>,
    pub image_sources: HashMap<usize, String>,
    pub responsive_images: Vec<usize>,
    pub image_environment: crate::image_selection::Environment,
    pub animations: HashMap<usize, Arc<Animation>>,
    pub scripts: Vec<Script>,
    pub csp: csp::PolicySet,
    pub scripting_blocked: Option<String>,
    pub events: Vec<String>,
    pub skipped: usize,
    pub notice: String,
}
// Reuse belongs to one document load. It never survives reload or navigation.
// Images share their immutable pixels; CSS is still attached in document order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ResourceAddress {
    Web(crate::url::HttpUrl),
    File(std::path::PathBuf),
    Data([u8; 32]),
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ResourceKey {
    kind: &'static str,
    address: ResourceAddress,
}
impl ResourceKey {
    fn payload_bytes(&self) -> usize {
        match &self.address {
            ResourceAddress::Web(url) => url.host.capacity().saturating_add(url.path.capacity())
                .saturating_add(url.query.as_ref().map_or(0, String::capacity)),
            ResourceAddress::File(path) => path.capacity(),
            ResourceAddress::Data(_) => 0,
        }
    }
    fn new(kind: &'static str, location: &Location) -> Option<Self> {
        let address = if let Some(url) = &location.url {
            ResourceAddress::Web(url.clone())
        } else {
            ResourceAddress::File(location.path.clone()?)
        };
        Some(Self { kind, address })
    }
}
#[derive(Clone)]
enum ResourceOutcome {
    Css(String, Location, Vec<crate::url::HttpUrl>),
    Image(Arc<Bitmap>, Option<Arc<Animation>>),
    Failed(String),
}

pub struct Completion {
    pub id: u64,
    pub result: Result<LoadEnd, String>,
}
pub struct ImageUpdate {
    pub images: HashMap<usize, Arc<Bitmap>>,
    pub animations: HashMap<usize, Arc<Animation>>,
    pub outcomes: Vec<(usize, bool)>,
    pub events: Vec<String>,
    /// New skipped references since the preceding delivery.
    pub skipped: usize,
}
pub struct LoadEnd {
    /// An attachment was delivered without committing a document.
    pub download: bool,
    pub events: Vec<String>,
    /// Total skipped references in the complete document load.
    pub skipped: usize,
    pub notice: String,
}
pub struct Poll {
    pub download: Option<(u64, http::Response)>,
    pub progress: Option<(u64, String)>,
    pub document: Option<(u64, Loaded)>,
    pub images: Option<(u64, ImageUpdate)>,
    pub completed: Option<Completion>,
}
enum Delivery {
    Download(Box<http::Response>),
    Document(Box<Loaded>),
    Images(ImageUpdate),
}
struct Request {
    network: crate::network_trace::Trace,
    id: u64,
    location: Location,
    cancel: Arc<AtomicBool>,
    mode: http::FetchMode,
    options: LoadOptions,
    viewport: Option<ViewportRequest>,
    http_request: http::Request,
}
struct WorkerState {
    network: Option<(u64, crate::network_trace::Trace)>,
    local_network_owner: Option<Arc<http::LocalNetworkAccess>>,
    download: Option<(u64, http::Response)>,
    request: Option<Request>,
    active: Option<Arc<AtomicBool>>,
    standby_started: bool,
    document: Option<(u64, Loaded)>,
    images: Option<(u64, ImageUpdate)>,
    completed: Option<Completion>,
    #[cfg(test)]
    completion_held_for_test: bool,
    progress: Option<(u64, String)>,
    stopping: bool,
    wake: Wake,
}
pub struct Worker {
    shared: Arc<(Mutex<WorkerState>, Condvar)>,
    trust: Arc<trust::Store>,
    cookies: Arc<crate::cookies::Session>,
}

/// Test-only message-delivery gate. Transport and document publication continue;
/// dropping the guard exposes the completion on the next ordinary poll.
#[cfg(test)]
pub(crate) struct CompletionHold {
    shared: std::sync::Weak<(Mutex<WorkerState>, Condvar)>,
}

#[cfg(test)]
impl Drop for CompletionHold {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.upgrade() {
            let Ok(mut state) = shared.0.lock() else { return; };
            state.completion_held_for_test = false;
        }
    }
}
impl Worker {
    #[allow(dead_code)] // Retained isolated loader API for independent callers.
    pub fn new(wake: Wake, trust: Arc<trust::Store>) -> Result<Self, String> {
        Self::with_cookie_session(wake, trust, Arc::new(crate::cookies::Session::default()))
    }

    pub fn with_cookie_session(
        wake: Wake,
        trust: Arc<trust::Store>,
        cookies: Arc<crate::cookies::Session>,
    ) -> Result<Self, String> {
        let shared = Arc::new((
            Mutex::new(WorkerState {
                network: None,
                local_network_owner: None,
                download: None,
                request: None,
                active: None,
                standby_started: false,
                document: None,
                images: None,
                completed: None,
                #[cfg(test)]
                completion_held_for_test: false,
                progress: None,
                stopping: false,
                wake,
            }),
            Condvar::new(),
        ));
        let worker = Self { shared, trust, cookies };
        worker.start_loader()?;
        Ok(worker)
    }

    pub(crate) fn set_local_network_owner(&self, owner: Arc<http::LocalNetworkAccess>) {
        self.shared.0.lock().unwrap().local_network_owner = Some(owner);
    }

    fn start_loader(&self) -> Result<(), String> {
        let state = self.shared.clone();
        let trust = self.trust.clone();
        let cookies = self.cookies.clone();
        std::thread::Builder::new()
            .name("page-loader".to_owned())
            .spawn(move || loop {
                let request = {
                    let mut guard = state.0.lock().unwrap();
                    while guard.request.is_none() && !guard.stopping {
                        guard = state.1.wait(guard).unwrap();
                    }
                    if guard.stopping {
                        return;
                    }
                    let request = guard.request.take().unwrap();
                    guard.active = Some(request.cancel.clone());
                    request
                };
                let progress = |message: String| {
                    if request.cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let wake = {
                        let mut guard = state.0.lock().unwrap();
                        if guard.stopping || request.cancel.load(Ordering::Relaxed) {
                            return;
                        }
                        guard.progress = Some((request.id, message));
                        guard.wake.clone()
                    };
                    wake();
                };
                let mut deliver = |mut delivery| {
                    if let Delivery::Document(loaded) = &mut delivery {
                        check_cancel(&request.cancel)?;
                        // Keep parsing outside the mailbox lock so Stop and a
                        // replacement can retire this request during preparation.
                        if let Some(viewport) = &request.viewport {
                            viewport.prepare(loaded, &request.cancel)?;
                        }
                        if loaded.initial_viewport.is_none() {
                            loaded.stylesheet_cache = css::PreparedStylesheetCache::for_loaded_document(
                                &loaded.document, &loaded.styles,
                            );
                        }
                    }
                    let wake = {
                        let mut guard = state.0.lock().unwrap();
                        if guard.stopping || request.cancel.load(Ordering::Relaxed) {
                            return Err("Navigation canceled.".to_owned());
                        }
                        match delivery {
                            Delivery::Download(response) => {
                                guard.download = Some((request.id, *response));
                            }
                            Delivery::Document(loaded) => {
                                guard.document = Some((request.id, *loaded));
                            }
                            Delivery::Images(update) => {
                                if let Some((id, queued)) = &mut guard.images {
                                    debug_assert_eq!(*id, request.id);
                                    queued.images.extend(update.images);
                                    queued.animations.extend(update.animations);
                                    queued.outcomes.extend(update.outcomes);
                                    queued.events.extend(update.events);
                                    queued.skipped += update.skipped;
                                } else {
                                    guard.images = Some((request.id, update));
                                }
                            }
                        }
                        guard.wake.clone()
                    };
                    wake();
                    Ok(())
                };
                let result = if request.viewport.is_some() && request.location.url.is_none() && !crate::media::is_local_media(&request.location) {
                    // Preserve the direct local loader's trust, cookies, file root,
                    // complete image set and event order. Only its thread changes.
                    load_request_with_options(&request.location, &request.http_request, &request.cancel,
                        &progress, &trust::Store::unconfigured(), request.mode, request.options.clone())
                        .and_then(|mut loaded| {
                            loaded.assembled_local = true;
                            let end = LoadEnd { download: false, events: Vec::new(),
                                skipped: loaded.skipped, notice: loaded.notice.clone() };
                            deliver(Delivery::Document(Box::new(loaded)))?;
                            Ok(end)
                        })
                } else { load_request_progressively(
                    &request.location,
                    &request.http_request,
                    &request.cancel,
                    &progress,
                    &trust,
                    request.mode,
                    request.options.clone(),
                    request.network.clone(),
                    cookies.clone(),
                    &mut deliver,
                ) };
                let wake = {
                    let mut guard = state.0.lock().unwrap();
                    if guard.stopping {
                        return;
                    }
                    // A superseded load may drain after the new request has
                    // started or even finished. Never clear its owner's token
                    // or wake a different navigation's Network view.
                    if !guard.active.as_ref().is_some_and(|active| Arc::ptr_eq(active, &request.cancel)) {
                        continue;
                    }
                    guard.active = None;
                    if !request.cancel.load(Ordering::Relaxed) {
                        guard.completed = Some(Completion {
                            id: request.id,
                            result,
                        });
                    }
                    // Cancellation still finishes measured transport phases.
                    // Wake once so a visible Network view can show that final
                    // state after Stop has disabled its periodic activity tick.
                    // No canceled document/completion is published.
                    guard.wake.clone()
                };
                wake();
            })
            .map_err(|e| format!("Cannot start page loader: {e}"))?;
        Ok(())
    }
    pub fn set_wake(&self, wake: Wake) {
        self.shared.0.lock().unwrap().wake = wake;
    }
    #[allow(dead_code)] // Retained GET convenience entry point for callers without form state.
    pub fn submit(
        &self,
        id: u64,
        location: Location,
        mode: http::FetchMode,
        scripts_enabled: bool,
    ) {
        self.submit_request(id, location, mode, scripts_enabled, http::Request::Get);
    }
    #[allow(dead_code)] // Existing command-line development probes use this wrapper.
    pub fn submit_request(
        &self,
        id: u64,
        location: Location,
        mode: http::FetchMode,
        scripts_enabled: bool,
        http_request: http::Request,
    ) {
        self.submit_request_with_options(
            id,
            location,
            mode,
            LoadOptions {
                javascript: scripts_enabled,
                ..LoadOptions::default()
            },
            http_request,
        );
    }
    pub fn submit_request_with_options(
        &self,
        id: u64,
        location: Location,
        mode: http::FetchMode,
        options: LoadOptions,
        http_request: http::Request,
    ) {
        self.submit_viewport_request(id, location, mode, options, http_request, None);
    }

    pub(crate) fn submit_viewport_request(
        &self, id: u64, location: Location, mode: http::FetchMode, options: LoadOptions,
        http_request: http::Request, viewport: Option<ViewportRequest>,
    ) {
        let mut state = self.shared.0.lock().unwrap();
        if let Some(active) = state.active.take() {
            active.store(true, Ordering::Relaxed);
            // A cancelled OS lookup or connect can outlive Stop. Start at
            // most one standby on first overlap, reusing both threads for
            // subsequent replacements. Failure leaves the original loader
            // and the latest-only mailbox intact.
            if !state.standby_started {
                state.standby_started = self.start_loader().is_ok();
            }
        }
        if let Some(queued) = &state.request {
            queued.cancel.store(true, Ordering::Relaxed);
        }
        let network = crate::network_trace::Trace::default();
        if let Some(owner) = &state.local_network_owner {
            if let Err(error) = network.set_local_network_owner(owner.clone()) {
                state.network = Some((id, network));
                state.request = None;
                state.download = None;
                state.document = None;
                state.images = None;
                state.progress = None;
                state.completed = Some(Completion { id, result: Err(error) });
                let wake = state.wake.clone();
                drop(state);
                wake();
                return;
            }
        }
        state.network = Some((id, network.clone()));
        state.request = Some(Request {
            network,
            id,
            location,
            cancel: Arc::new(AtomicBool::new(false)),
            mode,
            options,
            http_request,
            viewport,
        });
        state.completed = None;
        state.download = None;
        state.document = None;
        state.images = None;
        state.progress = None;
        self.shared.1.notify_one();
    }
    pub fn cancel(&self) {
        let mut state = self.shared.0.lock().unwrap();
        if let Some(active) = &state.active {
            active.store(true, Ordering::Relaxed);
        }
        state.request = None;
        state.completed = None;
        state.download = None;
        state.document = None;
        state.images = None;
        state.progress = None;
    }
    pub fn poll(&self) -> Poll {
        let mut state = self.shared.0.lock().unwrap();
        #[cfg(test)]
        if state.completion_held_for_test {
            return Poll {
                download: state.download.take(),
                progress: state.progress.take(),
                document: state.document.take(),
                images: state.images.take(),
                completed: None,
            };
        }
        Poll {
            download: state.download.take(),
            progress: state.progress.take(),
            document: state.document.take(),
            images: state.images.take(),
            completed: state.completed.take(),
        }
    }

    /// At a navigation handoff, preserve only a physically completed matching
    /// document load. This never waits for transport or steals a document that
    /// the App has not committed. Associated image callbacks precede completion
    /// through the App's ordinary delivery path.
    pub(crate) fn take_completed_document(&self, id: u64) -> Option<Poll> {
        let mut state = self.shared.0.lock().unwrap();
        if state.stopping || state.active.is_some()
            || state.network.as_ref().is_none_or(|(current, _)| *current != id)
            || state.document.is_some() || state.download.is_some()
            || state.images.as_ref().is_some_and(|(current, _)| *current != id)
            || state.progress.as_ref().is_some_and(|(current, _)| *current != id)
            || !state.completed.as_ref().is_some_and(|completion|
                completion.id == id && completion.result.as_ref().is_ok_and(|end| !end.download)) {
            return None;
        }
        Some(Poll {
            download: None,
            progress: state.progress.take(),
            document: None,
            images: state.images.take(),
            completed: state.completed.take(),
        })
    }
    /// The latest requested navigation, including an in-flight or failed load.
    /// Clones share measurements; a later submit installs a fresh recorder.
    pub fn network_trace(&self) -> Option<(u64, crate::network_trace::Trace)> {
        self.shared.0.lock().unwrap().network.clone()
    }
}
#[cfg(test)]
impl Worker {
    pub(crate) fn completed_document_ready_for_test(&self, id: u64) -> bool {
        self.shared.0.lock().unwrap().completed.as_ref().is_some_and(|completion|
            completion.id == id && completion.result.as_ref().is_ok_and(|end| !end.download))
    }

    pub(crate) fn hold_completion_for_test(&self) -> CompletionHold {
        let mut state = self.shared.0.lock().unwrap();
        assert!(!state.completion_held_for_test, "Only one completion hold per test worker");
        state.completion_held_for_test = true;
        CompletionHold { shared: Arc::downgrade(&self.shared) }
    }

    pub(crate) fn retirement_probe(&self) -> impl Fn() -> bool + 'static {
        let state = Arc::downgrade(&self.shared);
        move || state.upgrade().is_none()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        let mut state = self.shared.0.lock().unwrap();
        state.stopping = true;
        self.shared.1.notify_all();
        // A blocking OS DNS call cannot be cancelled by std::net. Do not hold up
        // the UI or process shutdown waiting for it. Each loader exits when
        // its OS call returns (or the process ends).
    }
}

#[cfg(test)]
mod completed_document_handoff_tests {
    use super::*;

    fn ready_worker() -> Worker {
        Worker { trust: Arc::new(trust::Store::unconfigured()),
            cookies: Arc::new(crate::cookies::Session::default()),
            shared: Arc::new((Mutex::new(WorkerState {
            network: Some((7, crate::network_trace::Trace::default())),
            local_network_owner: None,
            download: None, request: None, active: None, standby_started: false, document: None,
            images: Some((7, ImageUpdate {
                images: HashMap::new(), animations: HashMap::new(),
                outcomes: vec![(3, true)], events: vec!["image before load".into()], skipped: 1,
            })),
            completed: Some(Completion { id: 7, result: Ok(LoadEnd {
                download: false, events: vec!["load complete".into()], skipped: 1, notice: String::new(),
            }) }),
            completion_held_for_test: false,
            progress: Some((7, "ready".into())), stopping: false, wake: Arc::new(|| {}),
        }), Condvar::new())) }
    }

    #[test]
    fn completed_document_handoff_delivers_matching_images_and_success_once() {
        let worker = ready_worker();
        let poll = worker.take_completed_document(7).expect("Stored matching success");
        assert!(poll.document.is_none() && poll.download.is_none());
        assert_eq!(poll.progress, Some((7, "ready".into())));
        let (id, images) = poll.images.unwrap();
        assert_eq!(id, 7);
        assert_eq!(images.outcomes, vec![(3, true)]);
        assert_eq!(images.events, vec!["image before load"]);
        assert_eq!(images.skipped, 1);
        let completed = poll.completed.unwrap();
        assert_eq!(completed.id, 7);
        assert_eq!(completed.result.unwrap().events, vec!["load complete"]);
        assert!(worker.take_completed_document(7).is_none());
        let next = worker.poll();
        assert!(next.progress.is_none() && next.images.is_none() && next.completed.is_none());
    }

    #[test]
    fn completed_document_handoff_refusals_preserve_queued_resources() {
        for case in ["not-ready", "error", "download", "wrong-id", "wrong-trace", "no-trace", "wrong-images", "wrong-progress", "active", "stopping"] {
            let worker = ready_worker();
            let requested = if case == "wrong-id" { 8 } else { 7 };
            let before = {
                let mut state = worker.shared.0.lock().unwrap();
                match case {
                    "not-ready" => state.completed = None,
                    "error" => state.completed.as_mut().unwrap().result = Err("real failure".into()),
                    "download" => state.completed.as_mut().unwrap().result.as_mut().unwrap().download = true,
                    "wrong-trace" => state.network.as_mut().unwrap().0 = 8,
                    "no-trace" => state.network = None,
                    "wrong-images" => state.images.as_mut().unwrap().0 = 8,
                    "wrong-progress" => state.progress.as_mut().unwrap().0 = 8,
                    "active" => state.active = Some(Arc::new(AtomicBool::new(false))),
                    "stopping" => state.stopping = true,
                    "wrong-id" => {},
                    _ => unreachable!(),
                }
                (state.completed.as_ref().map(|completion| (completion.id, completion.result.is_ok())),
                 state.images.as_ref().map(|(id, images)| (*id, images.outcomes.clone(), images.events.clone(), images.skipped)),
                 state.progress.clone())
            };
            assert!(worker.take_completed_document(requested).is_none(), "{case}");
            {
                let state = worker.shared.0.lock().unwrap();
                let after = (state.completed.as_ref().map(|completion| (completion.id, completion.result.is_ok())),
                    state.images.as_ref().map(|(id, images)| (*id, images.outcomes.clone(), images.events.clone(), images.skipped)),
                    state.progress.clone());
                assert_eq!(before, after, "Refusal must retain owned resources: {case}");
            }
        }
    }
}

#[cfg(test)]
pub fn local(location: &Location) -> Result<Loaded, String> {
    local_with_scripts(location, true)
}

#[allow(dead_code)] // Kept for existing engine callers with default image policy.
pub fn local_with_scripts(location: &Location, scripts_enabled: bool) -> Result<Loaded, String> {
    local_with_options(
        location,
        LoadOptions {
            javascript: scripts_enabled,
            ..LoadOptions::default()
        },
    )
}

pub fn local_with_options(location: &Location, options: LoadOptions) -> Result<Loaded, String> {
    load_with_options(
        location,
        &AtomicBool::new(false),
        &|_| {},
        &trust::Store::unconfigured(),
        http::FetchMode::Normal,
        options,
    )
}

#[allow(dead_code)] // Existing independent transport probes use the bool-only API.
pub fn load(
    initial: &Location,
    cancel: &AtomicBool,
    progress: &dyn Fn(String),
    trust: &trust::Store,
    mode: http::FetchMode,
    scripts_enabled: bool,
) -> Result<Loaded, String> {
    load_request(
        initial,
        &http::Request::Get,
        cancel,
        progress,
        trust,
        mode,
        scripts_enabled,
    )
}

pub fn load_with_options(
    initial: &Location,
    cancel: &AtomicBool,
    progress: &dyn Fn(String),
    trust: &trust::Store,
    mode: http::FetchMode,
    options: LoadOptions,
) -> Result<Loaded, String> {
    load_request_with_options(
        initial,
        &http::Request::Get,
        cancel,
        progress,
        trust,
        mode,
        options,
    )
}

#[allow(dead_code)] // Existing independent form/transport probes use this wrapper.
pub fn load_request(
    initial: &Location,
    request: &http::Request,
    cancel: &AtomicBool,
    progress: &dyn Fn(String),
    trust: &trust::Store,
    mode: http::FetchMode,
    scripts_enabled: bool,
) -> Result<Loaded, String> {
    load_request_with_options(
        initial,
        request,
        cancel,
        progress,
        trust,
        mode,
        LoadOptions {
            javascript: scripts_enabled,
            ..LoadOptions::default()
        },
    )
}

pub fn load_request_with_options(
    initial: &Location,
    request: &http::Request,
    cancel: &AtomicBool,
    progress: &dyn Fn(String),
    trust: &trust::Store,
    mode: http::FetchMode,
    options: LoadOptions,
) -> Result<Loaded, String> {
    let mut assembled: Option<Loaded> = None;
    let end =
        load_request_progressively(
            initial,
            request,
            cancel,
            progress,
            trust,
            mode,
            options,
            crate::network_trace::Trace::default(),
            Arc::new(crate::cookies::Session::default()),
            &mut |delivery| {
                match delivery {
                    Delivery::Download(_) => return Err(
                        "This response is an attachment; a browser download handler is required."
                            .into(),
                    ),
                    Delivery::Document(loaded) => assembled = Some(*loaded),
                    Delivery::Images(update) => {
                        let loaded = assembled.as_mut().expect("document precedes image results");
                        loaded.images.extend(update.images);
                        loaded.animations.extend(update.animations);
                        loaded.events.extend(update.events);
                        loaded.skipped += update.skipped;
                    }
                }
                Ok(())
            },
        )?;
    let mut loaded = assembled.expect("successful load supplies a document");
    loaded.events.extend(end.events);
    loaded.skipped = end.skipped;
    loaded.notice = end.notice;
    Ok(loaded)
}

fn document_attachment(disposition: Option<&str>, cross_origin_location: bool) -> Result<bool, String> {
    let download = disposition.is_some_and(crate::downloads::is_attachment);
    if download && cross_origin_location {
        return Err("Automatic cross-origin navigation cannot start a download.".into());
    }
    Ok(download)
}

#[allow(clippy::too_many_arguments)]
fn load_request_progressively(
    initial: &Location,
    request: &http::Request,
    cancel: &AtomicBool,
    progress: &dyn Fn(String),
    trust: &trust::Store,
    mode: http::FetchMode,
    options: LoadOptions,
    network: crate::network_trace::Trace,
    cookies: Arc<crate::cookies::Session>,
    deliver: &mut dyn FnMut(Delivery) -> Result<(), String>,
) -> Result<LoadEnd, String> {
    check_cancel(cancel)?;
    // Form callers already prepare the effective target before admission.
    // Reapply the immutable policy here so direct loader entry points cannot
    // start an insecure first hop under the same form-policy snapshot.
    let effective_initial = options.form_policy.as_ref()
        .map(|policy| policy.upgrade_resource(usize::MAX, initial))
        .transpose()?.unwrap_or_else(|| initial.clone());
    if request.is_post() && effective_initial.url.is_none() {
        return Err("POST forms require an HTTP or HTTPS destination; local-file submissions are not supported.".into());
    }
    let started = Instant::now();
    let resource_filter = |url: &crate::url::HttpUrl| options.blocking.check(url);
    let form_first_hop_seen = AtomicBool::new(false);
    let document_filter = |url: &crate::url::HttpUrl| {
        if let Some(policy) = &options.form_policy {
            let redirected = form_first_hop_seen.swap(true, Ordering::Relaxed);
            policy.allows_form_action_redirected(&Location {
                url: Some(url.clone()),
                path: None,
                root: None,
                fragment: None,
            }, redirected)
        } else {
            Ok(())
        }
    };
    let (document_pin, cross_origin_location) = options.script_document_pin(&effective_initial, request)?;
    let upgrade_form_redirects = options.form_policy.as_ref()
        .map(|policy| policy.upgrades_insecure_requests(usize::MAX))
        .transpose()?.unwrap_or(false);
    if let Some((origin, space)) = &options.local_network_source {
        network.bind_document_address(origin.clone(), *space)?;
    }
    let pool = http::Pool::new(cancel, trust)
        .with_resource_filter(&resource_filter)
        .with_network_trace(network.clone())
        .with_cookie_session(cookies, options.cookie_origin.clone())
        .with_cookie_context(options.cookie_same_site)
        .with_navigation_initiator(options.navigation_initiator.clone())
        .with_document_origin(document_pin, cross_origin_location)
        .with_document_filter(&document_filter);
    let mut location = effective_initial.clone();
    let mut final_request = http::Request::Get;
    let mut final_cookie_same_site = false;
    let mut document_redirected = false;
    let mut events = Vec::new();
    events.push(options.blocking.description());
    if mode == http::FetchMode::FullReload {
        events.push("FULL RELOAD: re-fetch the document and all supported resources; Cache-Control: no-cache; Pragma: no-cache. No browser cache is implemented yet.".to_owned());
    }
    let mut notice = String::new();
    let mut plain = false;
    let mut document_image = None;
    let mut document_media = None;
    let mut document_audio = None;
    let mut document_timing=None;
    let mut document_address_space=None;
    let mut image_document = false;
    let mut document_encoding = crate::text_codec::Encoding::UTF8;
    let mut document_type = "text/html".to_owned();
    let mut scripting_blocked =
        (!options.javascript).then(|| "JavaScript disabled by user.".to_owned());
    let mut csp_headers = Vec::new();
    let mut embedder_headers = Vec::new();
    let mut response_referrer_policy = None;
    let raw = if let Some(url) = &effective_initial.url {
        progress(format!("Loading {}", url.display()));
        let response = pool.fetch_document_upgraded(url, request, mode, upgrade_form_redirects)?;
        document_address_space=Some(pool.document_address_space()?);
        network.bind_document_address(response.url.clone(), document_address_space.unwrap())?;
        document_timing=response.document_timing;
        document_redirected = response.redirected;
        response_referrer_policy = http::script_referrer::Policy::from_headers(&response.headers);
        final_cookie_same_site = response.cookie_same_site;
        if document_attachment(crate::downloads::unambiguous_disposition(&response.headers), cross_origin_location)? {
            let events = response.events.clone();
            deliver(Delivery::Download(Box::new(response)))?;
            return Ok(LoadEnd {
                download: true,
                events,
                skipped: 0,
                notice: "Download received.".into(),
            });
        }
        if response.request_is_post {
            final_request = request.clone();
        }
        if matches!(response.status, 204 | 205) {
            return Err(format!(
                "HTTP {} supplied no new document; the current page is retained.",
                response.status
            ));
        }
        if response.status == 304 {
            return Err("HTTP 304 requires a cached response, and this build has no HTTP cache; the current page is retained.".to_owned());
        }
        let content_type = http::response_content_type(&response.headers).unwrap_or("");
        csp_headers.extend(
            response
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("content-security-policy"))
                .map(|(_, value)| value.clone()),
        );
        embedder_headers.extend(
            response
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("cross-origin-embedder-policy"))
                .map(|(_, value)| value.clone()),
        );
        if response
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-security-policy-report-only"))
        {
            events.push("Content-Security-Policy-Report-Only is present; it does not block scripts. Report-only violation evaluation and reporting are not implemented.".to_owned());
        }
        let mime = media_type(content_type);
        image_document = mime.starts_with("image/");
        if !mime.is_empty() && mime != "text/html" && mime != "text/plain" && !image_document {
            return Err(format!("This build cannot display document type {mime}. HTML, plain text and supported image formats can be opened."));
        }
        // A headerless navigation may use the legacy HTML fallback only if
        // its response has not opted out of scriptable MIME sniffing.
        let nosniff = response.headers.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-content-type-options"))
            .flat_map(|(_, value)| http::comma_separated_field_members(value))
            .next()
            .is_some_and(|value| value.trim_matches([' ', '\t']).eq_ignore_ascii_case("nosniff"));
        plain = mime == "text/plain" || (mime.is_empty() && nosniff);
        if plain {
            document_type = "text/plain".into();
        } else if !mime.is_empty() {
            document_type = mime;
        }
        let raw = if image_document {
            if options.images {
                document_image = Some(image::decode_asset_checked(&response.body, &|| {
                    check_cancel(cancel)
                })?);
            }
            image_document_markup(
                &response.url.display(),
                response.body.len(),
                document_image.as_ref().map(|asset| asset.bitmap.as_ref()),
            )
        } else {
            let (text, encoding) = document_encoding::decode(&response.body, content_type, !plain,
                MAX_NETWORK_TEXT_BYTES, &|| check_cancel(cancel))?;
            document_encoding = encoding;
            text
        };
        notice = if let Some(protocol) = response.protocol {
            format!(
                "HTTP {} | {protocol} | Certificate verified",
                response.status
            )
        } else {
            format!("HTTP {} | Unencrypted connection", response.status)
        };
        events.extend(response.events);
        location.url = Some(response.url);
        if response.fragment.is_some() {
            location.fragment = response.fragment;
        }
        events.push(format!(
            "DOCUMENT: HTTP {}, {} bytes, {}",
            response.status,
            response.body.len(),
            location.display()
        ));
        raw
    } else if let Some(path) = &location.path {
        let video = path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("ivf"));
        let audio = path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("wav"));
        let muxed = path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("mkv"));
        let local_type = image_file_type(path);
        image_document = local_type.is_some();
        if let Some(mime) = local_type {
            document_type = mime.to_owned();
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        {
            plain = true;
            document_type = "text/plain".into();
        }
        let bytes = if video||audio||muxed {read_local_media_location(&location,if muxed{options.media_limits.input_bytes.min(options.audio_limits.input_bytes)}else if audio{options.audio_limits.input_bytes}else{options.media_limits.input_bytes},cancel)?} else {navigation::read_limited_location(
            &location,
            if image_document {
                image::MAX_INPUT_BYTES
            } else if plain {
                MAX_LOCAL_PLAIN_TEXT_BYTES
            } else {
                MAX_LOCAL_HTML_BYTES
            },
        )?};
        if muxed {
            let asset=crate::matroska::load(bytes,options.media_limits,options.audio_limits,&||check_cancel(cancel))?;
            document_type="video/x-matroska".into();
            scripting_blocked=Some("Standalone local Matroska viewer; no HTMLMediaElement/WebM capability is advertised.".into());
            let markup=format!("<title>Local audio and video</title><body><h1>Local audio and video</h1><p>{}</p><img id='media-frame' width='{}' height='{}'><p>Matroska / VP8 intra and PCM16, {} frames, {} Hz, {:.3} seconds. Device samples drive video time. Use Play, Pause, Stop and the seek bar below.</p></body>",escape(&location.display()),asset.video.clip.width,asset.video.clip.height,asset.video.clip.frame_count(),asset.audio.sample_rate,asset.audio.duration.as_secs_f64());
            document_media=Some(asset.video);document_audio=Some(asset.audio);markup
        } else if video {
            let asset=crate::media::Clip::load(bytes,options.media_limits,&||check_cancel(cancel))?;
            document_type="video/x-ivf".into();
            scripting_blocked=Some("Standalone local video viewer; HTMLMediaElement and page scripts are not implemented here.".into());
            let markup=format!("<title>Local video</title><body><h1>Local video</h1><p>{}</p><img id='media-frame' width='{}' height='{}'><p>IVF / VP8 keyframes, {} frames, {:.3} seconds. Video only. Use Play, Pause, Stop and the seek bar below.</p></body>",escape(&location.display()),asset.clip.width,asset.clip.height,asset.clip.frame_count(),asset.clip.duration.as_secs_f64());
            document_media=Some(asset);markup
        } else if audio {
            let clip=Arc::new(crate::audio::Clip::parse(bytes,options.audio_limits,&||check_cancel(cancel))?);
            document_type="audio/wav".into();
            scripting_blocked=Some("Standalone local PCM audio viewer; no HTMLMediaElement capability is advertised.".into());
            let markup=format!("<title>Local audio</title><body><h1>Local audio</h1><p>{}</p><p>PCM WAVE, {} channels, {} Hz, {} bits, {:.3} seconds. Use Play, Pause, Stop and the seek bar below.</p></body>",escape(&location.display()),clip.channels,clip.sample_rate,clip.bits,clip.duration.as_secs_f64());
            document_audio=Some(clip);markup
        } else if image_document {
            if options.images {
                document_image = Some(image::decode_asset_checked(&bytes, &|| {
                    check_cancel(cancel)
                })?);
            }
            image_document_markup(
                &location.display(),
                bytes.len(),
                document_image.as_ref().map(|asset| asset.bitmap.as_ref()),
            )
        } else {
            let (text, encoding) = document_encoding::decode(&bytes, "", !plain,
                if plain { MAX_LOCAL_PLAIN_TEXT_BYTES } else { MAX_LOCAL_HTML_BYTES },
                &|| check_cancel(cancel))?;
            document_encoding = encoding;
            text
        }
    } else {
        include_str!("../pages/start.html").to_owned()
    };
    check_cancel(cancel)?;
    let plain_markup;
    let markup = if plain {
        plain_markup = format!(
            "<title>Plain text</title><body><pre style='white-space:pre-wrap'>{}</pre></body>",
            escape(&raw)
        );
        &plain_markup
    } else {
        &raw
    };
    let mut document = html::parse_loaded_document_with_scripting(markup, scripting_blocked.is_none(), &|| check_cancel(cancel))?;
    document.media_environment=options.media_environment;
    let media_node = document_media.as_ref().and_then(|_|document.nodes.iter().enumerate().find_map(|(node,item)|
        (item.namespace==html::Namespace::Html && matches!(&item.kind,NodeKind::Element {tag,..} if tag=="img") && document.attr(node,"id")==Some("media-frame")).then_some(node)));
    document.content_type = document_type;
    document.encoding = document_encoding;
    document.response_referrer_policy = response_referrer_policy;
    let mut csp = csp::PolicySet::new(&location);
    for value in csp_headers {
        csp.add_header(&value);
    }
    for value in embedder_headers {
        csp.add_embedder_header(&value);
    }
    events.push(format!("HTML/text loaded: {}", location.display()));
    let mut loaded = Loaded {
        assembled_local: false,
        document_timing,
        document_address_space,
        media: document_media,
        media_node,
        audio: document_audio,
        network,
        base: location.clone(),
        base_is_document_url: true,
        location,
        request: final_request,
        cookie_same_site: final_cookie_same_site,
        document_redirected,
        document,
        raw,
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
        events,
        skipped: 0,
        notice,
    };
    if image_document {
        loaded.events.push("IMAGE DOCUMENT: generated viewer for a binary image; Sources shows this viewer's markup. No second image request is made. HTTP image documents currently share the 2 MiB document-transfer limit.".into());
        if let Some(asset) = document_image {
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
    let mut stats = LoadStats::new(started);
    let environment = crate::image_selection::Environment {
        viewport_width: f64::from(options.viewport_width),
        viewport_height: f64::from(options.viewport_height),
        density: f64::from(options.density_milli) / 1000.0,
    };
    let (mut image_plan, responsive_images) = image_plan(
        &loaded.document,
        loaded.scripting_blocked.is_none(),
        environment,
        &mut loaded.events,
    );
    loaded.responsive_images = responsive_images;
    loaded.image_densities = image_plan
        .iter()
        .map(|image| (image.node, image.density))
        .collect();
    loaded.image_sources = image_plan.iter().map(|image| {
        let source = if crate::image_data::is_data(&image.target) { image.target.clone() }
            else { navigation::resolve(&image.target, &loaded.base).map(|target| target.display()).unwrap_or_else(|_| image.target.clone()) };
        (image.node, source)
    }).collect();
    if !options.images {
        for image in &image_plan {
            if let Ok(resolved) = navigation::resolve(&image.target, &loaded.base) {
                if let Some(url) = resolved.url {
                    pool.network_trace().blocked(
                        &url.display(),
                        "image",
                        "Images disabled by user.",
                    );
                }
            }
        }
        stats.skipped += image_plan.len();
        loaded.events.push(format!(
            "Images disabled by user: {} image reference(s) skipped before fetching or decoding.",
            image_plan.len()
        ));
        image_plan.clear();
    }
    load_critical_resources(&mut loaded, &mut stats, cancel, progress, &pool, mode, options.script_capacity, options.stylesheet_limits, options.parser_async_scripts)?;
    check_cancel(cancel)?;
    loaded.events.push(format!(
        "DISPLAY READY: {} ms after document request; CSS, fonts and classic script sources ready; images load afterward.",
        started.elapsed().as_millis()
    ));
    let base = loaded.base.clone();
    let origin = loaded.location.url.clone();
    let image_policy = loaded.csp.clone();
    let notice = loaded.notice.clone();
    if let Some(scripts) = loaded.document.parser_async_scripts.as_ref().filter(|scripts| !scripts.entries.is_empty()) {
        scripts.network.allowance.state.lock().unwrap().unspent = stats.remaining_bytes();
        stats.shared_network_remaining = Some(scripts.network.allowance.clone());
    }
    loaded.skipped = stats.skipped;
    deliver(Delivery::Document(Box::new(loaded)))?;
    load_images(
        &image_plan,
        &base,
        origin.as_ref(),
        &image_policy,
        &mut stats,
        cancel,
        progress,
        &pool,
        mode,
        deliver,
    )?;
    check_cancel(cancel)?;
    let mut events = Vec::new();
    if stats.omitted_messages > 0 {
        events.push(format!(
            "{} repeated/additional resource messages omitted.",
            stats.omitted_messages
        ));
    }
    let total = started.elapsed();
    events.push(format!(
        "LOAD TIMING: document/parse {} ms; resources {} ms; total {} ms. {} resource attempts; {} reused references ({} earlier failures). Reuse ends with this document load.",
        stats.document_ready.as_millis(), total.saturating_sub(stats.document_ready).as_millis(), total.as_millis(), stats.attempts, stats.reused, stats.reused_failures
    ));
    events.push("Classic JavaScript uses a bounded subset after document parsing. Session cookies stay in memory with host-only/Domain scope and bundled public-suffix boundaries. No HTTP authentication, referrer header, frames, CSS imports, speculative requests or telemetry. Linked stylesheets use ordinary or explicit CORS checks according to the element. Top-level Location can navigate to another HTTPS site. Automatic redirects stay on the selected origin. Classic scripts may cross origins only over HTTPS from HTTPS pages, with CSP and request checks at each hop. Marked scripts require CORS authorization and use the selected credential mode. Unmarked scripts omit credentials after origin exit.".to_owned());
    Ok(LoadEnd {
        download: false,
        events,
        skipped: stats.skipped,
        notice,
    })
}

struct LoadStats {
    started: Instant,
    document_ready: Duration,
    reused: usize,
    reused_failures: usize,
    resource_messages: usize,
    omitted_messages: usize,
    network_bytes: usize,
    shared_network_remaining: Option<Arc<NetworkAllowance>>,
    attempts: usize,
    skipped: usize,
}
impl LoadStats {
    fn new(started: Instant) -> Self {
        Self {
            started,
            document_ready: started.elapsed(),
            reused: 0,
            reused_failures: 0,
            resource_messages: 0,
            omitted_messages: 0,
            network_bytes: 0,
            shared_network_remaining: None,
            attempts: 0,
            skipped: 0,
        }
    }
    fn begin_attempt(&mut self, network: bool) -> Result<(), String> {
        if network && self.started.elapsed() > Duration::from_secs(45) {
            return Err("Page resource time budget reached (45 seconds).".to_owned());
        }
        self.attempts = self.attempts.checked_add(1).ok_or("Resource attempt counter overflow.")?;
        Ok(())
    }
    fn remaining_bytes(&self) -> usize {
        if let Some(remaining) = &self.shared_network_remaining {
            return remaining.state.lock().unwrap().unspent;
        }
        (256 * 1024 * 1024usize).saturating_sub(self.network_bytes)
    }
    fn record(
        &mut self,
        kind: &str,
        label: &str,
        reused: bool,
        result: Result<String, String>,
        events: &mut Vec<String>,
    ) {
        if result.is_err() {
            self.skipped += 1;
        }
        // Bounds are shared by critical resources and later image deliveries.
        if self.resource_messages < 128 && (!reused || self.reused <= 24) {
            self.resource_messages += 1;
            events.push(match result {
                Ok(message) => format!("{kind} {label}: {message}"),
                Err(error) => format!("{kind} {label}: SKIPPED - {error}"),
            });
        } else {
            self.omitted_messages += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn load_critical_resources(
    loaded: &mut Loaded,
    stats: &mut LoadStats,
    cancel: &AtomicBool,
    progress: &dyn Fn(String),
    pool: &http::Pool<'_>,
    mode: http::FetchMode,
    capacity: crate::javascript::limits::Capacities,
    stylesheet_limits: css::StylesheetLimits,
    allow_parser_async: bool,
) -> Result<(), String> {
    loaded.document.stylesheet_limits=stylesheet_limits;
    loaded.document.scripting_enabled=loaded.scripting_blocked.is_none();
    let inert = inert_nodes(&loaded.document, loaded.scripting_blocked.is_none());
    let script_inert = inert_nodes(&loaded.document, true);
    let mut cache = HashMap::<(ResourceKey, http::StylesheetMode, Option<String>, &'static str), ResourceOutcome>::new();
    let mut style_bases = HashMap::<usize, Location>::new();
    let mut css_usage=css::StylesheetUsage::default();
    let mut script_bytes=loaded.scripts.iter().map(|script|script.source.len()).sum::<usize>();
    let mut script_payload=loaded.scripts.iter().map(Script::payload_bytes).sum::<usize>();
    let mut module_urls = std::collections::HashSet::new();
    let order = css::document_order(&loaded.document);
    let referrer_policies = parser_referrer_policies(&loaded.document, &order, &inert, cancel)?;
    for node in order {
        let item=&loaded.document.nodes[node];
        check_cancel(cancel)?;
        if inert[node] {
            continue;
        }
        let tag = html::resource_name(item);
        if tag=="style" && css::media_supported(loaded.document.attr(node,"media").unwrap_or("")) {
            match css::inline_stylesheet(&loaded.document,node).and_then(|source|stylesheet_limits.accept(&source,css_usage)) {
                Ok(next)=>css_usage=next,Err(error)=>loaded.events.push(format!("CSS node {node}: {error}")),
            }
        }
        let kind = if tag == "link"
            && loaded.document.attr(node, "rel").is_some_and(|value| {
                value
                    .split_ascii_whitespace()
                    .any(|rel| rel.eq_ignore_ascii_case("stylesheet"))
            }) {
            "CSS"
        } else if tag == "script" && !script_inert[node] {
            "SCRIPT"
        } else {
            continue;
        };
        let foreign_script = item.namespace == html::Namespace::Svg;
        if foreign_script && ["href", "xlink:href"].iter().any(|name| svg_script_reference(item, name)) {
            stats.record("SCRIPT", &format!("SVG node {node}"), false,
                Err("External SVG scripts are not supported.".into()), &mut loaded.events);
            continue;
        }
        // SRC has no meaning on an SVG script element.
        let reference = if foreign_script { None } else { loaded
            .document
            .attr(node, if kind == "CSS" { "href" } else { "src" }) };
        if reference.is_none() && (kind == "CSS" || !has_script_text(&loaded.document, node)) {
            continue;
        }
        let target = reference.unwrap_or("");
        // An inline data block belongs to the DOM. It has no fetch or
        // execution attempt, even when scripting is disabled.
        if kind == "SCRIPT" && reference.is_none() && item.namespace == html::Namespace::Html
            && loaded.document.attr(node, "type").is_some_and(inline_data_type)
        {
            let label = format!("inline node {node}");
            stats.record("SCRIPT", &label, false, Ok("inert data block".into()), &mut loaded.events);
            continue;
        }
        let module = kind == "SCRIPT" && script_kind(&loaded.document, node) == ScriptKind::Module;
        let parser_async = kind == "SCRIPT" && !module && reference.is_some() && loaded.document.attr(node, "async").is_some();
        let allow_async = allow_parser_async && item.namespace == html::Namespace::Html && loaded.location.url.is_some();
        let label: String = if kind == "SCRIPT" && reference.is_none() {
            format!("inline node {node}")
        } else {
            target.chars().take(220).collect()
        };
        let mut attempted_key = None;
        let mut stylesheet_hops = Vec::new();
        let mut was_reused = false;
        let mut parser_script_failure = None;
        let mut policy_refused = false;
        let trace_address = reference
            .and_then(|target| navigation::resolve(target, &loaded.base).ok())
            .and_then(|location| location.url)
            .map(|url| url.display());
        let mut trace_attempted = false;
        let before_source = loaded.scripts.len();
        let mut result = (|| -> Result<String, String> {
            let script_limit = capacity.source_bytes.min(capacity.retained_source.saturating_sub(script_bytes));
            let integrity = if reference.is_some() {
                crate::subresource_integrity::declaration(loaded.document.attr(node, "integrity"))
            } else {
                None
            };
            if kind == "SCRIPT" {
                if let Some(reason) = &loaded.scripting_blocked {
                    return Err(reason.clone());
                }
                if module {
                    if reference.is_none() || loaded.location.url.is_none()
                        || item.namespace != html::Namespace::Html || loaded.document.attr(node, "async").is_some()
                    {
                        return Err("Only deferred external HTML modules on web pages are supported.".into());
                    }
                    parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition {
                        before_source: loaded.scripts.len(),
                    });
                } else {
                    check_script(&loaded.document, node)?;
                }
                if integrity.is_some() && loaded.location.url.is_none() {
                    return Err(crate::subresource_integrity::INELIGIBLE.to_owned());
                }
                if parser_async && !allow_async {
                    return Err("Async external scripts require a browser network document.".to_owned());
                }
                #[cfg(test)]
                if capacity.test_loader_program_count.is_some_and(|limit|loaded.scripts.len()>=limit){return Err(format!("Script count limit reached ({}).",capacity.test_loader_program_count.unwrap()));}
                if script_bytes >= capacity.retained_source {
                    return Err(format!("Script source budget is full ({} MiB).", capacity.retained_source / (1024 * 1024)));
                }
                if reference.is_none() {
                    stats.begin_attempt(loaded.location.url.is_some())?;
                    let source = script_text(&loaded.document, node, script_bytes, capacity, String::new())?;
                    loaded
                        .csp
                        .allows_inline(node, csp::nonce(&loaded.document, node), &source)?;
                    check_classic_script_event(&loaded.document, node)?;
                    let bytes=source.len();
                    let limit = script_storage_after_parser_records(&loaded.document, capacity.script_storage_bytes);
                    retain_script(&mut loaded.scripts,&mut script_payload,Script{node,source,label:ScriptLabel::parser_inline(label.clone())},limit)?;
                    script_bytes+=bytes;
                    return Ok("queued classic script after document parsing".to_owned());
                }
                if !module { check_classic_script_event(&loaded.document, node)?; }
            }
            if target.trim().is_empty() {
                if kind == "SCRIPT" && target.is_empty() {
                    parser_script_failure = Some(html::ParserScriptFailureDelivery::PreparationTask);
                }
                return Err("Empty resource reference.".to_owned());
            }
            if kind == "CSS" {
                if !css::media_supported(loaded.document.attr(node, "media").unwrap_or("")) {
                    return Err("Stylesheet media is inactive or unsupported.".to_owned());
                }
                if loaded.document.attr(node, "rel").is_some_and(|value| {
                    value
                        .split_ascii_whitespace()
                        .any(|rel| rel.eq_ignore_ascii_case("alternate"))
                }) {
                    return Err("Alternate stylesheets are not enabled.".to_owned());
                }
                if integrity.is_some() && loaded.location.url.is_none() {
                    return Err(crate::subresource_integrity::INELIGIBLE.to_owned());
                }
                if css_usage.bytes >= stylesheet_limits.document_bytes {
                    return Err("Stylesheet document byte allowance is full.".to_owned());
                }
            }
            let resolved = match navigation::resolve(target, &loaded.base) {
                Ok(resolved) => resolved,
                Err(error) => {
                    // A network base uses URL parsing only. The local resolver
                    // also checks filesystem authority and existence.
                    if kind == "SCRIPT" && loaded.base.url.is_some() {
                        parser_script_failure = Some(html::ParserScriptFailureDelivery::PreparationTask);
                    }
                    return Err(error);
                }
            };
            let resolved = loaded.csp.upgrade_resource(node, &resolved)?;
            let mut cors_mode = http::CorsSettingsMode::from_attribute(loaded.document.attr(node, "crossorigin"));
            if module {
                if cors_mode == http::CorsSettingsMode::NoCors {
                    cors_mode = http::CorsSettingsMode::Anonymous;
                }
                if resolved.fragment.is_some() {
                    return Err("Module URLs with fragments are not supported.".into());
                }
            }
            let network_classic = kind == "SCRIPT"
                && item.namespace == html::Namespace::Html
                && loaded.location.url.is_some()
                && resolved.url.is_some();
            let mut record_policy_refusal = |_: &String| {
                policy_refused = network_classic;
            };
            if kind == "SCRIPT" && cors_mode != http::CorsSettingsMode::NoCors {
                let origin = loaded.location.url.as_ref()
                    .ok_or("CORS-mode scripts require an HTTP(S) document origin.")?;
                let target = resolved.url.as_ref()
                    .ok_or("CORS-mode scripts require an HTTP(S) resource URL.")?;
                http::check_classic_script_origin(origin, target).inspect_err(&mut record_policy_refusal)?;
            }
            // Per-element CSP must precede reuse too: a previous nonce does
            // not authorize another LINK node referencing the same URL.
            if kind == "CSS" {
                loaded.csp.allows_external_style_redirected_with_mode(
                    node,
                    csp::nonce(&loaded.document, node),
                    &resolved,
                    false,
                    cors_mode,
                )?;
            }
            if let Some(url) = &resolved.url {
                pool.check_resource(url).inspect_err(&mut record_policy_refusal)?;
                if kind == "CSS" {
                    let origin = loaded.location.url.as_ref().ok_or("Local pages do not automatically fetch network resources. Follow a web link explicitly first.")?;
                    http::check_stylesheet_request(origin, url)?;
                }
            }
            let css_environment = stylesheet_encoding::environment(&loaded.document, node);
            // The parser cache contains decoded CSS rather than response bytes.
            // An integrity declaration requires verification for this element.
            let key = (kind == "CSS" && integrity.is_none())
                .then(|| ResourceKey::new(kind, &resolved))
                .flatten()
                .map(|key| (key, cors_mode, csp::nonce(&loaded.document, node).map(str::to_owned), css_environment.name()));
            if let Some(outcome) = key.as_ref().and_then(|key| cache.get(key)).cloned() {
                // A cached redirect chain belongs to this element's complete
                // authorization, not just its URL or a previous owner's nonce.
                if let ResourceOutcome::Css(_, _, hops) = &outcome {
                    for (hop_index, target) in hops.iter().enumerate() {
                        check_cancel(cancel)?;
                        let origin = loaded.location.url.as_ref().ok_or("Cached network stylesheet has no document origin.")?;
                        http::check_stylesheet_request(origin, target)?;
                        pool.check_resource(target)?;
                        loaded.csp.allows_external_style_redirected_with_mode(node, csp::nonce(&loaded.document, node), &Location {
                            url: Some(target.clone()), path: None, root: None, fragment: None,
                        }, hop_index > 0, cors_mode)?;
                    }
                }
                was_reused = true;
                if let Some(address) = &trace_address {
                    pool.network_trace().reused(
                        address,
                        kind,
                        matches!(outcome, ResourceOutcome::Failed(_)),
                    );
                }
                stats.reused += 1;
                return match outcome {
                    ResourceOutcome::Css(source, base, _) => {
                        css_usage=stylesheet_limits.accept(&source,css_usage)?;
                        loaded.styles.insert(node, source);
                        style_bases.insert(node, base);
                        Ok("reused stylesheet from this document load".to_owned())
                    }
                    ResourceOutcome::Failed(error) => {
                        stats.reused_failures += 1;
                        Err(format!(
                            "earlier attempt in this document load failed: {error}"
                        ))
                    }
                    ResourceOutcome::Image(..) => unreachable!("CSS cache only"),
                };
            }
            stats.begin_attempt(loaded.location.url.is_some())?;
            attempted_key = key;
            if kind == "SCRIPT" {
                loaded
                    .csp
                    .allows_script_request_redirected_with_mode(
                        node, csp::nonce(&loaded.document, node), &resolved,
                        csp::ScriptInsertion::Parser, false, cors_mode)
                    .inspect_err(&mut record_policy_refusal)?;
            }
            let (bytes, encoding, resolved_location, muted_errors) = if let Some(url) = &resolved.url {
                let origin = loaded.location.url.as_ref().ok_or("Local pages do not automatically fetch network resources. Follow a web link explicitly first.")?;
                if module {
                    // Only direct, same-origin requests are supported. Check
                    // each element's CSP and request rules before any reuse.
                    if !origin.same_origin(url) {
                        return Err("External modules must stay on the document origin.".into());
                    }
                    let key = url.display();
                    if module_urls.contains(&key) {
                        if integrity.is_some() {
                            return Err("Cannot revalidate module integrity without the original response bytes.".into());
                        }
                        let limit = script_storage_after_parser_records(&loaded.document, capacity.script_storage_bytes);
                        let mut label = ScriptLabel::network(url, false);
                        label.module = true;
                        retain_script(&mut loaded.scripts, &mut script_payload, Script {
                            node, label, source: String::new(),
                        }, limit)?;
                        was_reused = true;
                        stats.reused += 1;
                        pool.network_trace().reused(&key, kind, false);
                        return Ok("reused a deferred module from this document".into());
                    }
                    module_urls.try_reserve(1).map_err(|_| "Could not reserve module URL storage.")?;
                } else if kind == "SCRIPT" {
                    http::check_classic_script_origin(origin, url).inspect_err(&mut record_policy_refusal)?;
                } else {
                    http::check_stylesheet_request(origin, url)?;
                }
                let remaining = stats.remaining_bytes();
                if remaining == 0 {
                    return Err("Page resource download budget is full (256 MiB).".to_owned());
                }
                if parser_async {
                    return Ok("scheduled parser async classic script".to_owned());
                }
                progress(format!("Loading {kind} {label}"));
                let limit = if kind == "CSS" {
                    stylesheet_limits.sheet_bytes
                } else {
                    capacity.source_bytes
                };
                trace_attempted = true;
                let seen_first_hop = AtomicBool::new(false);
                let followed_redirect = AtomicBool::new(false);
                let guard = |target: &crate::url::HttpUrl| {
                    if module && target != url {
                        return Err("Redirected JavaScript modules are not supported.".into());
                    }
                    let redirected = seen_first_hop.swap(true, Ordering::Relaxed);
                    if redirected { followed_redirect.store(true, Ordering::Relaxed); }
                    let target = Location {
                        url: Some(target.clone()),
                        path: None,
                        root: None,
                        fragment: None,
                    };
                    let nonce = csp::nonce(&loaded.document, node);
                    if kind == "SCRIPT" {
                        loaded.csp.allows_script_request_redirected_with_mode(
                            node, nonce, &target, csp::ScriptInsertion::Parser, redirected, cors_mode)
                    } else {
                        loaded.csp.allows_external_style_redirected_with_mode(node, nonce, &target, redirected, cors_mode)
                    }
                };
                let (response, muted_errors, integrity_eligible) = if kind == "SCRIPT" {
                    parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition {
                        before_source: loaded.scripts.len(),
                    });
                    let wire_limit = limit.min(remaining);
                    let fetched = match pool.fetch_classic_script_upgraded(
                        url, wire_limit, wire_limit, origin, mode, cors_mode, &guard,
                        loaded.csp.upgrades_insecure_requests(node)?,
                        loaded.csp.requires_corp_cross_origin_resources(),
                        loaded.csp.uses_credentialless_resources(),
                    ) {
                        Ok(fetched) => {
                            stats.network_bytes = stats.network_bytes.saturating_add(fetched.received_bytes);
                            fetched
                        }
                        Err(failure) => {
                            stats.network_bytes = stats.network_bytes.saturating_add(failure.received_bytes);
                            return Err(failure.message);
                        }
                    };
                    (fetched.response, Some(fetched.muted_errors), !fetched.muted_errors)
                } else {
                    let fetched = match pool.fetch_stylesheet_upgraded(url, limit.min(remaining), origin, mode, cors_mode, &guard,
                        loaded.csp.upgrades_insecure_requests(node)?,
                        loaded.csp.requires_corp_cross_origin_resources(),
                        loaded.csp.uses_credentialless_resources()) {
                        Ok(fetched) => {
                            stats.network_bytes = stats.network_bytes.saturating_add(fetched.received_bytes);
                            fetched
                        }
                        Err(failure) => {
                            // Rejected complete bodies still consumed the page
                            // allowance, including CORP/MIME and redirect failures.
                            stats.network_bytes = stats.network_bytes.saturating_add(failure.received_bytes);
                            return Err(failure.message);
                        }
                    };
                    stylesheet_hops = fetched.hops;
                    (fetched.response, None, fetched.integrity_eligible)
                };
                let final_location = Location {
                    url: Some(response.url.clone()),
                    path: None,
                    root: None,
                    fragment: None,
                };
                if kind == "SCRIPT" {
                    loaded.csp.allows_script_request_redirected_with_mode(
                        node,
                        csp::nonce(&loaded.document, node),
                        &final_location,
                        csp::ScriptInsertion::Parser,
                        followed_redirect.load(Ordering::Relaxed),
                        cors_mode,
                    )?;
                }
                let encoding = http::response_content_type(&response.headers).unwrap_or("").to_owned();
                loaded.events.extend(response.events);
                if response.status < 200 || response.status >= 300 {
                    return Err(format!("HTTP {}", response.status));
                }
                if kind == "CSS"
                    && !media_type(&encoding).is_empty()
                    && media_type(&encoding) != "text/css"
                {
                    return Err(format!(
                        "Stylesheet has unsupported media type {}",
                        media_type(&encoding)
                    ));
                }
                if kind == "SCRIPT" && !javascript_mime(&media_type(&encoding)) {
                    let has_content_type = response.headers.iter().any(|(name, _)|
                        name.eq_ignore_ascii_case("content-type"));
                    let nosniff = response.headers.iter()
                        .filter(|(name, _)| name.eq_ignore_ascii_case("x-content-type-options"))
                        .flat_map(|(_, value)| http::comma_separated_field_members(value))
                        .next()
                        .is_some_and(|value| value.trim_matches([' ', '\t']).eq_ignore_ascii_case("nosniff"));
                    // Retain the legacy missing-type path only when the server
                    // has not opted into strict MIME checking. Declared wrong or
                    // malformed Content-Type remains refused.
                    if has_content_type || nosniff
                        || cors_mode == http::CorsSettingsMode::NoCors
                            && loaded.csp.uses_credentialless_resources() && muted_errors == Some(true) {
                        return Err(format!(
                            "External scripts require a JavaScript Content-Type, received {}.",
                            if encoding.is_empty() {
                                "no Content-Type"
                            } else {
                                &encoding
                            }
                        ));
                    }
                }
                if let Some(metadata) = integrity {
                    crate::subresource_integrity::verify(
                        metadata, integrity_eligible, &response.body, &|| check_cancel(cancel),
                    )?;
                }
                (response.body, encoding, final_location, muted_errors)
            } else {
                if loaded.location.url.is_some() {
                    return Err("A web document cannot load local files.".to_owned());
                }
                let limit = if kind == "CSS" {
                    stylesheet_limits.sheet_bytes
                } else {
                    capacity.source_bytes
                };
                if kind == "SCRIPT" {
                    parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition {
                        before_source: loaded.scripts.len(),
                    });
                }
                (
                    navigation::read_limited_location(&resolved, limit)?,
                    String::new(),
                    resolved.clone(),
                    None,
                )
            };
            check_cancel(cancel)?;
            let resolved_name = resolved_location.display();
            if kind == "CSS" {
                let output_limit = stylesheet_limits.sheet_bytes.min(stylesheet_limits.document_bytes.saturating_sub(css_usage.bytes));
                let source = stylesheet_encoding::decode(&bytes, &encoding, Some(css_environment), output_limit, &|| check_cancel(cancel))?;
                css_usage=stylesheet_limits.accept(&source,css_usage)?;
                loaded.styles.insert(node, source);
                style_bases.insert(node, resolved_location);
                Ok(format!("loaded {resolved_name}"))
            } else {
                let source = if module {
                    // A legacy document encoding or Content-Type charset must
                    // never change module source interpretation.
                    decode_module(&bytes, script_limit, &|| check_cancel(cancel))?
                } else {
                    decode_script(&bytes, &encoding, script_fallback(&loaded.document, node), script_limit, &|| check_cancel(cancel))?
                };
                let bytes=source.len();
                let limit = script_storage_after_parser_records(&loaded.document, capacity.script_storage_bytes);
                let mut label = match (muted_errors, resolved_location.url.as_ref()) {
                    (Some(muted), Some(url)) => ScriptLabel::network(url, muted),
                    _ => resolved_name.clone().into(),
                };
                label.module = module;
                retain_script(&mut loaded.scripts,&mut script_payload,Script{node,source,label},limit)?;
                script_bytes+=bytes;
                if module { module_urls.insert(resolved_name.clone()); }
                let kind = if module { "deferred module" } else { "classic script" };
                Ok(format!("queued {kind} after document parsing: {resolved_name}"))
            }
        })();
        let meta_referrer_policy = referrer_policies.get(node).copied().flatten();
        if let Some(source) = loaded.scripts.get_mut(before_source) {
            source.label.meta_referrer_policy = meta_referrer_policy;
        }
        if parser_async && (result.is_ok() || policy_refused) {
            check_cancel(cancel)?;
            let entry = ParserAsyncScript { node, policy_refused };
            if let Err(error) = retain_parser_async_script(loaded, entry, script_payload, capacity.script_storage_bytes, mode, stats.started) {
                match &mut result {
                    Ok(_) => result = Err(error),
                    Err(reason) => {
                        reason.push(' ');
                        reason.push_str(&error);
                    }
                }
            }
        } else if policy_refused {
            parser_script_failure = Some(html::ParserScriptFailureDelivery::Acquisition {
                before_source: loaded.scripts.len(),
            });
        }
        if loaded.document.nodes[node].namespace == html::Namespace::Html {
            if let (Some(delivery), Err(reason)) = (parser_script_failure, &mut result) {
                check_cancel(cancel)?;
                let failure = html::ParserScriptFailure { node, delivery, meta_referrer_policy };
                if let Err(error) = retain_parser_script_failure(loaded, failure, script_payload, capacity.script_storage_bytes) {
                    reason.push(' ');
                    reason.push_str(&error);
                }
            }
        }
        if !trace_attempted && !was_reused {
            if let (Some(address), Err(error)) = (&trace_address, &result) {
                pool.network_trace().blocked(address, kind, error);
            }
        }
        if let Some(key) = attempted_key {
            let outcome = match &result {
                Err(error) => ResourceOutcome::Failed(error.clone()),
                Ok(_) => {
                    ResourceOutcome::Css(loaded.styles[&node].clone(), style_bases[&node].clone(), stylesheet_hops)
                }
            };
            cache.insert(key, outcome);
        }
        stats.record(kind, &label, was_reused, result, &mut loaded.events);
    }
    loaded.document.meta_referrer_policy = referrer_policies.last().copied().flatten();
    load_fonts(loaded, &style_bases, stats, cancel, progress, pool, mode)?;
    loaded.style_bases = style_bases;
    Ok(())
}

fn parser_referrer_policies(
    doc: &Document, order: &[usize], inert: &[bool], cancel: &AtomicBool,
) -> Result<Vec<Option<html::MetaReferrerPolicy>>, String> {
    use http::script_referrer::Policy;

    let mut policies = Vec::new();
    for (index, &node) in order.iter().enumerate() {
        if index % 256 == 0 {
            check_cancel(cancel)?;
        }
        if inert[node] || doc.nodes[node].namespace != html::Namespace::Html
            || !matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "meta")
            || !doc.attr(node, "name").is_some_and(|name| name.eq_ignore_ascii_case("referrer"))
        {
            continue;
        }
        let Some(policy) = doc.attr(node, "content").and_then(Policy::from_meta_content) else {
            continue;
        };
        if policies.is_empty() {
            // The checked parser bounds the arena. Use one fixed-width slot per
            // existing node only when the document has a recognized declaration.
            policies.try_reserve_exact(doc.nodes.len())
                .map_err(|_| "Could not reserve parser referrer policy metadata.")?;
            policies.resize(doc.nodes.len(), None);
        }
        policies[node] = Some(html::MetaReferrerPolicy::Parsed { node, policy });
    }
    // Original node IDs represent creation order, even when foster parenting
    // moves a later declaration ahead of an earlier script in the final DOM.
    let mut active = None;
    for (index, slot) in policies.iter_mut().enumerate() {
        if index % 256 == 0 {
            check_cancel(cancel)?;
        }
        active = (*slot).or(active);
        *slot = active;
    }
    Ok(policies)
}

fn used_font_characters(loaded: &mut Loaded) -> HashMap<String, BTreeSet<u32>> {
    // CSS's noscript handling follows the actual load option, even before the
    // document is committed to the UI. Restore the flag expected at commit.
    let old_scripting = loaded.document.scripting_enabled;
    loaded.document.scripting_enabled = loaded.scripting_blocked.is_none();
    let styles = css::compute(&loaded.document, &loaded.styles);
    loaded.document.scripting_enabled = old_scripting;
    let mut hidden = vec![false; loaded.document.nodes.len()];
    let mut used = HashMap::<String, BTreeSet<u32>>::new();
    for (node, item) in loaded.document.nodes.iter().enumerate() {
        hidden[node] |= styles[node].display == css::Display::None;
        if hidden[node] {
            for &child in &item.children {
                hidden[child] = true;
            }
            continue;
        }
        let text = match &item.kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => text.render_projection(),
            NodeKind::Element { tag, .. }
                if matches!(tag.as_str(), "input" | "textarea" | "select") =>
            {
                // Empty editable controls need their Latin font before typing.
                for family in &styles[node].font_families {
                    used.entry(family.to_ascii_lowercase())
                        .or_default()
                        .extend(32..=126);
                }
                loaded
                    .document
                    .attr(node, "value")
                    .or_else(|| loaded.document.attr(node, "placeholder"))
                    .unwrap_or("")
            }
            _ => continue,
        };
        if text.is_empty() {
            continue;
        }
        for family in &styles[node].font_families {
            used.entry(family.to_ascii_lowercase())
                .or_default()
                .extend(text.chars().map(u32::from));
        }
    }
    used
}

#[allow(clippy::too_many_arguments)]
fn load_fonts(
    loaded: &mut Loaded,
    style_bases: &HashMap<usize, Location>,
    stats: &mut LoadStats,
    cancel: &AtomicBool,
    progress: &dyn Fn(String),
    pool: &http::Pool<'_>,
    mode: http::FetchMode,
) -> Result<(), String> {
    let mut plan = Vec::new();
    for (node,source) in css::accepted_stylesheets(&loaded.document,&loaded.styles).0 {
        let base=style_bases.get(&node).unwrap_or(&loaded.base);
        for face in css::font_faces_with_limits(&source,loaded.document.stylesheet_limits) {
            if plan.len()==128 {break;}
            plan.push((base.clone(),face));
        }
        if plan.len()==128 {break;}
    }
    if plan.is_empty() {
        return Ok(());
    }
    let used = used_font_characters(loaded);
    let mut cache = HashMap::<ResourceKey, Result<Arc<font::Font>, String>>::new();
    let mut font_bytes = 0usize;
    let mut unused = 0usize;
    for (base, face) in plan {
        check_cancel(cancel)?;
        let characters = used.get(&face.family.to_ascii_lowercase());
        if !face.family.is_empty()
            && (characters.is_none()
                || !face.ranges.is_empty()
                    && !characters.unwrap().iter().any(|code| {
                        face.ranges
                            .iter()
                            .any(|&(start, end)| (start..=end).contains(code))
                    }))
        {
            loaded.fonts.record_page_face(face, false);
            unused += 1;
            continue;
        }
        let label = format!(
            "{} {}{}",
            face.family,
            face.weight,
            if face.italic { " italic" } else { "" }
        );
        let mut reused = false;
        let result = (|| -> Result<String, String> {
            if let Some(error) = &face.error {
                return Err(error.clone());
            }
            if loaded.fonts.len() >= 24 {
                return Err("Page font-face limit reached (24).".into());
            }
            let mut failures = Vec::new();
            for source in &face.sources {
                check_cancel(cancel)?;
                let (font, description) = match source {
                    css::FontSource::Local(name) => {
                        let Some(local) =
                            fonts::Book::system().local(name, face.weight, face.italic)
                        else {
                            failures.push(format!(
                                "local({name}) is not in the available named font set"
                            ));
                            continue;
                        };
                        (local.font.clone(), format!("local({name})"))
                    }
                    css::FontSource::Url {
                        url,
                        format,
                        unsupported_technology,
                    } => {
                        if *unsupported_technology {
                            failures.push("src tech() requirements are not implemented".into());
                            continue;
                        }
                        if let Some(format) = format {
                            if !matches!(format.as_str(), "woff" | "truetype" | "opentype") {
                                failures.push(format!("src format({format}) is not implemented"));
                                continue;
                            }
                        }
                        let trace_address = navigation::resolve(url, &base)
                            .and_then(|location| loaded.csp.upgrade_resource(usize::MAX, &location))
                            .ok()
                            .and_then(|location| location.url)
                            .map(|url| url.display());
                        let mut trace_attempted = false;
                        let mut trace_reused = false;
                        let fetched = (|| -> Result<Arc<font::Font>, String> {
                            // Fonts are requested after parsing; all installed
                            // policies apply, including later meta policies.
                            let resolved = loaded.csp.upgrade_resource(usize::MAX,
                                &navigation::resolve(url, &base)?)?;
                            if let Some(url) = &resolved.url {
                                pool.check_resource(url)?;
                            }
                            loaded.csp.allows_font(usize::MAX, &resolved)?;
                            let key = ResourceKey::new("FONT", &resolved)
                                .ok_or("Font source has no fetchable address.")?;
                            if let Some(previous) = cache.get(&key) {
                                trace_reused = true;
                                if let Some(address) = &trace_address {
                                    pool.network_trace()
                                        .reused(address, "font", previous.is_err());
                                }
                                reused = true;
                                stats.reused += 1;
                                if previous.is_err() {
                                    stats.reused_failures += 1;
                                }
                                return previous.clone();
                            }
                            stats.begin_attempt(loaded.location.url.is_some())?;
                            let attempt = (|| -> Result<Arc<font::Font>, String> {
                                let remaining = (16 * 1024 * 1024usize).saturating_sub(font_bytes);
                                if remaining == 0 {
                                    return Err("Page font source budget is full (16 MiB).".into());
                                }
                                let limit = remaining.min(8 * 1024 * 1024);
                                let bytes = if let Some(url) = &resolved.url {
                                    let origin = loaded.location.url.as_ref().ok_or(
                                        "Local pages do not automatically fetch network fonts.",
                                    )?;
                                    if !origin.same_origin(url) {
                                        return Err("Automatic fonts must have the document's scheme, host and port in this build; cross-origin font loading/CORS is not implemented.".into());
                                    }
                                    let remaining = stats.remaining_bytes();
                                    if remaining == 0 {
                                        return Err(
                                            "Page resource download budget is full (256 MiB)."
                                                .into(),
                                        );
                                    }
                                    progress(format!("Loading font {label}"));
                                    trace_attempted = true;
                                    let seen_first_hop = AtomicBool::new(false);
                                    let followed_redirect = AtomicBool::new(false);
                                    let guard = |target: &crate::url::HttpUrl| {
                                        let redirected = seen_first_hop.swap(true, Ordering::Relaxed);
                                        if redirected { followed_redirect.store(true, Ordering::Relaxed); }
                                        let location = Location {
                                            url: Some(target.clone()),
                                            path: None,
                                            root: None,
                                            fragment: None,
                                        };
                                        loaded.csp.allows_font_redirected(usize::MAX, &location, redirected)
                                    };
                                    let response = pool.fetch_kind_checked_upgraded(
                                        url,
                                        limit.min(remaining),
                                        origin,
                                        mode,
                                        "font",
                                        &guard,
                                        loaded.csp.upgrades_insecure_requests(usize::MAX)?,
                                    )?;
                                    stats.network_bytes += response.body.len();
                                    let final_location = Location {
                                        url: Some(response.url.clone()),
                                        path: None,
                                        root: None,
                                        fragment: None,
                                    };
                                    loaded.csp.allows_font_redirected(usize::MAX, &final_location, followed_redirect.load(Ordering::Relaxed))?;
                                    if !(200..300).contains(&response.status) {
                                        return Err(format!("HTTP {}", response.status));
                                    }
                                    let has_content_type = response.headers.iter().any(|(name, _)|
                                        name.eq_ignore_ascii_case("content-type"));
                                    let mime = media_type(
                                        http::response_content_type(&response.headers).unwrap_or("")
                                    );
                                    let supported_mime = mime.starts_with("font/") || matches!(
                                        mime.as_str(),
                                        "application/octet-stream"
                                            | "application/font-woff"
                                            | "application/x-font-woff"
                                            | "application/x-font-ttf"
                                            | "application/x-font-opentype"
                                            | "application/vnd.ms-opentype"
                                    );
                                    if has_content_type && !supported_mime {
                                        return Err(format!(
                                            "Font source has unsupported media type {mime}."
                                        ));
                                    }
                                    loaded.events.extend(response.events);
                                    response.body
                                } else {
                                    if loaded.location.url.is_some() {
                                        return Err(
                                            "A web document cannot load local font files.".into()
                                        );
                                    }
                                    navigation::read_limited_location(&resolved, limit)?
                                };
                                font_bytes += bytes.len();
                                check_cancel(cancel)?;
                                let parsed = font::Font::parse(&bytes).map(Arc::new);
                                check_cancel(cancel)?;
                                parsed
                            })();
                            cache.insert(key, attempt.clone());
                            attempt
                        })();
                        if !trace_attempted && !trace_reused {
                            if let (Some(address), Err(error)) = (&trace_address, &fetched) {
                                pool.network_trace().blocked(address, "font", error);
                            }
                        }
                        match fetched {
                            Ok(font) => (font, url.chars().take(220).collect::<String>()),
                            Err(error) => {
                                failures.push(format!(
                                    "{}: {error}",
                                    url.chars().take(100).collect::<String>()
                                ));
                                continue;
                            }
                        }
                    }
                };
                loaded.fonts.add_with_ranges(
                    face.family.clone(),
                    face.weight,
                    face.italic,
                    font,
                    face.ranges.clone(),
                )?;
                return Ok(format!(
                    "loaded {description}{}",
                    if failures.is_empty() {
                        String::new()
                    } else {
                        format!("; earlier alternatives: {}", failures.join("; "))
                    }
                ));
            }
            Err(if failures.is_empty() {
                "No supported font source.".into()
            } else {
                failures.join("; ")
            })
        })();
        loaded.fonts.record_page_face(face, result.is_ok());
        stats.record("FONT", &label, reused, result, &mut loaded.events);
    }
    if unused > 0 {
        loaded.events.push(format!("FONTS: {unused} face(s) not requested: family or Unicode range is unused by initial visible text."));
    }
    loaded.events.push(format!("FONTS: {} page face(s), {font_bytes} source bytes. TrueType/WOFF1; font-family, weight/style and Unicode-range selection. WOFF2, CFF, variable fonts, shaping and cross-origin font fetches are not implemented; unavailable glyphs fall back.",loaded.fonts.len()));
    Ok(())
}

struct ImageReference {
    node: usize,
    unmarked: bool,
    target: String,
    group: usize,
    density: f64,
}
fn image_plan(
    doc: &Document,
    scripting: bool,
    environment: crate::image_selection::Environment,
    events: &mut Vec<String>,
) -> (Vec<ImageReference>, Vec<usize>) {
    let inert = inert_nodes(doc, scripting);
    let selector = crate::image_selection::Selector::new(doc, environment);
    let mut plan = Vec::new();
    let mut responsive = Vec::new();
    let mut group = 0;
    for (node, item) in doc.nodes.iter().enumerate() {
        if inert[node] {
            continue;
        }
        let tag = html::html_name(item);
        if tag == "script"
            || tag == "link"
                && doc.attr(node, "rel").is_some_and(|value| {
                    value
                        .split_ascii_whitespace()
                        .any(|rel| rel.eq_ignore_ascii_case("stylesheet"))
                })
        {
            group += 1;
        }
        if tag == "img"
            || tag == "input"
                && doc
                    .attr(node, "type")
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("image"))
        {
            if selector.environment_sensitive(node) {
                if responsive.len() < crate::scripting::MAX_IMAGE_REQUESTS {
                    responsive.push(node);
                } else if responsive.len() == crate::scripting::MAX_IMAGE_REQUESTS {
                    events.push("Responsive image tracking limit reached; further references retain their initial selection.".into());
                    // One diagnostic, without retaining an unbounded node list.
                    responsive.push(usize::MAX);
                }
            }
            let selection = selector.select(node);
            for diagnostic in selection.diagnostics {
                events.push(format!("IMAGE node {node}: {diagnostic}"));
            }
            if let Some(selected) = selection.image {
                if selected.responsive {
                    events.push(format!("IMAGE node {node}: responsive source node {}, density {:.3}x; selected for {:.0} x {:.0} CSS-pixel viewport at {:.3}x.", selected.source_node, selected.density, environment.viewport_width, environment.viewport_height, environment.density));
                }
                plan.push(ImageReference {
                    node,
                    unmarked: doc.attr(node, "crossorigin").is_none(),
                    target: selected.url,
                    group,
                    density: selected.density,
                });
            }
        }
    }
    responsive.retain(|&node| node != usize::MAX);
    (plan, responsive)
}

#[allow(clippy::too_many_arguments)]
fn load_images(
    plan: &[ImageReference],
    base: &Location,
    origin: Option<&crate::url::HttpUrl>,
    policy: &crate::csp::PolicySet,
    stats: &mut LoadStats,
    cancel: &AtomicBool,
    progress: &dyn Fn(String),
    pool: &http::Pool<'_>,
    mode: http::FetchMode,
    deliver: &mut dyn FnMut(Delivery) -> Result<(), String>,
) -> Result<(), String> {
    let mut cache = HashMap::<ResourceKey, ResourceOutcome>::new();
    let mut prefetched = HashMap::<ResourceKey, Result<http::Response, String>>::new();
    let mut cache_payload = 0usize;
    let mut image_bytes = 0usize;
    let mut update = ImageUpdate {
        images: HashMap::new(),
        animations: HashMap::new(),
        outcomes: Vec::new(),
        events: Vec::new(),
        skipped: 0,
    };
    for (index, image) in plan.iter().enumerate() {
        check_cancel(cancel)?;
        let mut attempted_key = None;
        let mut was_reused = false;
        let mut attempted = false;
        let trace_address = navigation::resolve(&image.target, base)
            .ok()
            .and_then(|location| location.url)
            .map(|url| url.display());
        let mut trace_attempted = false;
        let embedded = if crate::image_data::is_data(&image.target) {
            Some(crate::image_data::prepare(&image.target))
        } else {
            None
        };
        let label: String = match &embedded {
            Some(Ok(image)) => image.label(),
            Some(Err(_)) => "data: (embedded image; payload omitted)".into(),
            None => image.target.chars().take(220).collect(),
        };
        let before_skipped = stats.skipped;
        let result = (|| -> Result<String, String> {
            if image.target.trim().is_empty() {
                return Err("Empty resource reference.".to_owned());
            }
            let embedded = embedded
                .as_ref()
                .map(|r| r.as_ref().map_err(Clone::clone))
                .transpose()?;
            let resolved = if embedded.is_some() {
                policy.allows_embedded_image(image.node)?;
                None
            } else {
                let resolved = policy.upgrade_resource(image.node, &navigation::resolve(&image.target, base)?)?;
                // Check the element before any cache or prefetch hit.
                if let (Some(origin), Some(url)) = (origin, &resolved.url) {
                    policy.check_network_image(image.node, origin, url, image.unmarked)?;
                } else {
                    policy.allows_image(image.node, &resolved)?;
                }
                Some(resolved)
            };
            if let Some(url) = resolved.as_ref().and_then(|r| r.url.as_ref()) {
                pool.check_resource(url)?;
            }
            let key = if let Some(embedded) = embedded {
                Some(ResourceKey {
                    kind: "IMAGE",
                    address: ResourceAddress::Data(embedded.key()),
                })
            } else {
                resolved.as_ref().and_then(|r| ResourceKey::new("IMAGE", r))
            };
            if let Some(outcome) = key.as_ref().and_then(|key| cache.get(key)).cloned() {
                was_reused = true;
                if let Some(address) = &trace_address {
                    pool.network_trace().reused(
                        address,
                        "image",
                        matches!(outcome, ResourceOutcome::Failed(_)),
                    );
                }
                stats.reused += 1;
                return match outcome {
                    ResourceOutcome::Image(bitmap, animation) => {
                        update.images.insert(image.node, bitmap);
                        if let Some(animation) = animation {
                            update.animations.insert(image.node, animation);
                        }
                        Ok("reused decoded image from this document load".to_owned())
                    }
                    ResourceOutcome::Failed(error) => {
                        stats.reused_failures += 1;
                        Err(format!(
                            "earlier attempt in this document load failed: {error}"
                        ))
                    }
                    ResourceOutcome::Css(..) => unreachable!("image cache only"),
                };
            }
            if image_bytes >= MAX_DECODED_IMAGE_BYTES {
                return Err("Decoded image budget is full (64 MiB).".to_owned());
            }
            let has_prefetched = key.as_ref().is_some_and(|key| prefetched.contains_key(key));
            if !has_prefetched {
                stats.begin_attempt(origin.is_some())?;
            }
            attempted_key = key.clone();
            attempted = true;
            let (bytes, resolved_name) = if let Some(embedded) = embedded {
                (embedded.bytes(&|| check_cancel(cancel))?, embedded.label())
            } else if let Some(url) = resolved.as_ref().and_then(|r| r.url.as_ref()) {
                let origin = origin.ok_or("Local pages do not automatically fetch network resources. Follow a web link explicitly first.")?;
                let remaining = stats.remaining_bytes();
                if remaining == 0 && !has_prefetched {
                    return Err("Page resource download budget is full (256 MiB).".to_owned());
                }
                progress(format!("Loading IMAGE {label}"));
                trace_attempted = true;
                let response = if let Some(response) =
                    key.as_ref().and_then(|key| prefetched.remove(key))
                {
                    response?
                } else {
                    let slots = BACKGROUND_FETCH_PARALLELISM
                        .saturating_sub(prefetched.len())
                        .max(1)
                        .min((remaining / (8 * 1024 * 1024)).max(1));
                    let mut urls = image_batch_urls(
                        plan,
                        index,
                        base,
                        origin,
                        url,
                        slots,
                        &cache,
                        &prefetched,
                        pool,
                        policy,
                    );
                    let per_image = (8 * 1024 * 1024).min(remaining);
                    let requested = urls.len() * per_image;
                    let mut reservation = match &stats.shared_network_remaining {
                        Some(allowance) => allowance.reserve(requested, stats.started, cancel)?,
                        None => NetworkReservation { allowance: None, limit: requested, charged: 0 },
                    };
                    let admitted = (reservation.limit() / per_image).max(1);
                    urls.truncate(admitted);
                    let per_image = per_image.min(reservation.limit());
                    stats.attempts = stats.attempts.checked_add(urls.len() - 1)
                        .ok_or("Resource attempt counter overflow.")?;
                    let responses = fetch_image_batch(
                        &urls,
                        per_image,
                        origin,
                        pool,
                        mode,
                        policy,
                    );
                    let mut current = None;
                    for (index, ((address, _, _), response)) in urls.into_iter().zip(responses).enumerate()
                    {
                        if let Ok(response) = &response {
                            stats.network_bytes += response.body.len();
                            reservation.charge(response.body.len());
                        }
                        if index == 0 {
                            current = Some(response);
                        } else {
                            prefetched.insert(
                                ResourceKey {
                                    kind: "IMAGE",
                                    address: ResourceAddress::Web(address),
                                },
                                response,
                            );
                        }
                    }
                    current.expect("image batch includes its current URL")?
                };
                update.events.extend(response.events);
                if response.status < 200 || response.status >= 300 {
                    return Err(format!("HTTP {}", response.status));
                }
                (response.body, response.url.display())
            } else {
                if origin.is_some() {
                    return Err("A web document cannot load local files.".to_owned());
                }
                let path = resolved
                    .as_ref()
                    .ok_or("Missing image resource location.")?
                    .path
                    .as_ref()
                    .ok_or("This resource has no local file path.")?;
                (
                    navigation::read_limited_location(resolved.as_ref().ok_or("Missing image resource location.")?, 32 * 1024 * 1024)?,
                    path.display().to_string(),
                )
            };
            check_cancel(cancel)?;
            let check_image = || {
                check_cancel(cancel)?;
                if origin.is_some() && stats.started.elapsed() > Duration::from_secs(45) {
                    return Err("Page resource time budget reached (45 seconds).".to_owned());
                }
                Ok(())
            };
            let mut asset = image::decode_asset_checked(&bytes, &check_image)?;
            let decoded = fit_image_budget(&mut asset, image_bytes)?;
            image_bytes += decoded;
            let mut message = format!(
                "loaded {} x {} pixels, {}",
                asset.bitmap.width, asset.bitmap.height, resolved_name
            );
            if let Some(animation) = asset.animation {
                message.push_str(&format!("; {}", animation_description(&animation)));
                update.animations.insert(image.node, animation);
            }
            if let Some(notice) = asset.notice {
                message.push_str(&format!("; {notice}"));
            }
            update.images.insert(image.node, asset.bitmap);
            Ok(message)
        })();
        if let Some(key) = attempted_key {
            let outcome = match &result {
                Err(error) => ResourceOutcome::Failed(error.clone()),
                Ok(_) => ResourceOutcome::Image(
                    update.images[&image.node].clone(),
                    update.animations.get(&image.node).cloned(),
                ),
            };
            retain_image_outcome(&mut cache, &mut cache_payload, key, outcome, MAX_DECODED_IMAGE_BYTES);
        }
        if !trace_attempted && !was_reused {
            if let (Some(address), Err(error)) = (&trace_address, &result) {
                pool.network_trace().blocked(address, "image", error);
            }
        }
        update.outcomes.push((image.node, result.is_ok()));
        stats.record("IMAGE", &label, was_reused, result, &mut update.events);
        update.skipped += stats.skipped - before_skipped;
        // At most one delivery per physical batch, plus the final repeated refs.
        // Worker::poll coalesces outstanding deltas while the UI is busy.
        if attempted && prefetched.is_empty() {
            publish_images(&mut update, deliver)?;
        }
    }
    publish_images(&mut update, deliver)
}

/// Optional reuse metadata is an eviction budget, never a content count cap.
/// Decoded backing has separate admission; clearing this cache does not discard
/// already delivered images. Account entry capacity and owned address/error data.
fn retain_image_outcome(
    cache: &mut HashMap<ResourceKey, ResourceOutcome>, payload: &mut usize,
    key: ResourceKey, outcome: ResourceOutcome, limit: usize,
) {
    let bytes = key.payload_bytes().saturating_add(match &outcome {
        ResourceOutcome::Failed(error) => error.capacity(), _ => 0,
    });
    let slot = std::mem::size_of::<(ResourceKey, ResourceOutcome)>();
    let total = |capacity: usize, payload: usize| capacity.saturating_mul(slot).saturating_add(payload);
    if total(cache.len().saturating_add(1), payload.saturating_add(bytes)) > limit {
        *cache = HashMap::new();
        *payload = 0;
    }
    if cache.try_reserve(1).is_err()
        || total(cache.capacity(), payload.saturating_add(bytes)) > limit
    {
        *cache = HashMap::new();
        *payload = 0;
        return;
    }
    *payload += bytes;
    cache.insert(key, outcome);
}

fn publish_images(
    update: &mut ImageUpdate,
    deliver: &mut dyn FnMut(Delivery) -> Result<(), String>,
) -> Result<(), String> {
    if !update.images.is_empty() || !update.events.is_empty() || !update.outcomes.is_empty() || update.skipped != 0 {
        let ready = std::mem::replace(
            update,
            ImageUpdate {
                images: HashMap::new(),
                animations: HashMap::new(),
                outcomes: Vec::new(),
                events: Vec::new(),
                skipped: 0,
            },
        );
        deliver(Delivery::Images(ready))?;
    }
    Ok(())
}

fn animation_description(animation: &Animation) -> String {
    let plays = animation
        .plays
        .map_or_else(|| "repeating".to_owned(), |n| format!("{n} total play(s)"));
    format!(
        "ANIMATION: {} frame(s), {plays}; file delays with a 20 ms minimum",
        animation.frames.len()
    )
}

pub(crate) fn fit_image_budget(asset: &mut image::DecodedImage, used: usize) -> Result<usize, String> {
    let available = MAX_DECODED_IMAGE_BYTES.saturating_sub(used);
    let mut bytes = asset.retained_bytes()?;
    if bytes > available && asset.animation.is_some() {
        asset.animation = None;
        asset.notice = Some(
            "Animation kept static to stay within the document's 64 MiB decoded image budget."
                .into(),
        );
        bytes = asset.retained_bytes()?;
    }
    if bytes > available {
        return Err("Decoded image budget exceeded (64 MiB).".into());
    }
    Ok(bytes)
}

/// Look ahead through the original image run only, keeping CSS/script barriers.
#[allow(clippy::too_many_arguments)]
fn image_batch_urls(
    plan: &[ImageReference],
    current_index: usize,
    base: &Location,
    origin: &crate::url::HttpUrl,
    current: &crate::url::HttpUrl,
    slots: usize,
    cache: &HashMap<ResourceKey, ResourceOutcome>,
    pending: &HashMap<ResourceKey, Result<http::Response, String>>,
    pool: &http::Pool<'_>,
    policy: &crate::csp::PolicySet,
) -> Vec<(crate::url::HttpUrl, usize, bool)> {
    let mut urls = vec![(current.clone(), plan[current_index].node, plan[current_index].unmarked)];
    if slots < 2 {
        return urls;
    }
    for image in &plan[current_index + 1..] {
        if image.group != plan[current_index].group {
            break;
        }
        if image.target.trim().is_empty() {
            continue;
        }
        let Ok(location) = navigation::resolve(&image.target, base)
            .and_then(|target| policy.upgrade_resource(image.node, &target)) else {
            continue;
        };
        let Some(url) = location.url else {
            continue;
        };
        if policy.check_network_image(image.node, origin, &url, image.unmarked).is_err()
            || urls.iter().any(|(candidate, _, _)| candidate == &url) || pool.check_resource(&url).is_err() {
            continue;
        }
        let key = ResourceKey {
            kind: "IMAGE",
            address: ResourceAddress::Web(url.clone()),
        };
        if cache.contains_key(&key) || pending.contains_key(&key) {
            continue;
        }
        urls.push((url, image.node, image.unmarked));
        if urls.len() == slots {
            break;
        }
    }
    urls
}

fn fetch_image_batch(
    urls: &[(crate::url::HttpUrl, usize, bool)],
    limit: usize,
    origin: &crate::url::HttpUrl,
    pool: &http::Pool<'_>,
    mode: http::FetchMode,
    policy: &crate::csp::PolicySet,
) -> Vec<Result<http::Response, String>> {
    let fetch = |url: &crate::url::HttpUrl, node: usize, unmarked: bool| {
        pool.fetch_image(url, limit, origin, mode, "image", policy, node, unmarked)
    };
    if urls.len() == 1 {
        return vec![fetch(&urls[0].0, urls[0].1, urls[0].2)];
    }
    std::thread::scope(|scope| {
        let workers: Vec<_> = urls
            .iter()
            .map(|(url, node, unmarked)| {
                let fetch = &fetch;
                std::thread::Builder::new()
                    .name("image-fetch".to_owned())
                    .spawn_scoped(scope, move || {
                        fetch(url, *node, *unmarked)
                    })
            })
            .collect();
        // Completion is merged in document order regardless of wire arrival order.
        workers
            .into_iter()
            .map(|worker| match worker {
                Ok(worker) => worker
                    .join()
                    .unwrap_or_else(|_| Err("Image loading worker failed.".to_owned())),
                Err(error) => Err(format!("Cannot start image loading worker: {error}")),
            })
            .collect()
    })
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Loading stopped.".to_owned())
    } else {
        Ok(())
    }
}
fn svg_script_reference(node: &html::Node, name: &str) -> bool {
    matches!(&node.kind, NodeKind::Element { attrs, .. } if attrs.iter().any(|attr| attr.name.qualified == name))
}

pub(crate) fn inert_nodes(doc: &Document, noscript: bool) -> Vec<bool> {
    let mut inert = vec![false; doc.nodes.len()];
    for (i, node) in doc.nodes.iter().enumerate() {
        if inert[i]
            || match html::html_name(node) {
                "template" | "iframe" | "object" => !doc.ordinary_templates.contains(&i),
                "noscript" => noscript,
                _ => false,
            }
        {
            inert[i] = true;
            for child in &node.children {
                inert[*child] = true;
            }
        }
    }
    inert
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScriptKind {
    Classic,
    Module,
    Inert,
}

fn strip_script_space(value: &str) -> &str {
    value.trim_matches(['\t', '\n', '\x0c', '\r', ' '])
}

fn inline_data_type(value: &str) -> bool {
    // Keep diagnostics for unsupported script keywords and malformed
    // JavaScript declarations such as a MIME type with parameters.
    let essence = strip_script_space(value.split(';').next().unwrap_or_default());
    let Some((kind, subtype)) = essence.split_once('/') else { return false; };
    let token = |s: &str| !s.is_empty() && s.bytes().all(|b|
        b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
    token(kind) && token(subtype) && !javascript_mime(essence)
}

pub(crate) fn script_kind(doc: &Document, node: usize) -> ScriptKind {
    if let Some(kind) = doc.attr(node, "type") {
        if kind.is_empty() || javascript_mime(strip_script_space(kind)) {
            return ScriptKind::Classic;
        }
        return if kind.eq_ignore_ascii_case("module") { ScriptKind::Module } else { ScriptKind::Inert };
    }
    let language = doc.attr(node, "language").unwrap_or_default();
    if language.is_empty() || JAVASCRIPT_MIME_TYPES.iter().any(|mime| {
        mime.strip_prefix("text/").is_some_and(|subtype| subtype.eq_ignore_ascii_case(language))
    }) {
        ScriptKind::Classic
    } else {
        ScriptKind::Inert
    }
}

pub(crate) fn has_script_text(doc: &Document, node: usize) -> bool {
    doc.nodes[node].children.iter().any(|&child| {
        matches!(&doc.nodes[child].kind, NodeKind::Text(text) | NodeKind::Cdata(text) if !text.is_empty())
    })
}

pub(crate) fn check_classic_script_event(doc: &Document, node: usize) -> Result<(), &'static str> {
    if let (Some(target), Some(event)) = (doc.attr(node, "for"), doc.attr(node, "event")) {
        let event = strip_script_space(event);
        if !strip_script_space(target).eq_ignore_ascii_case("window")
            || !(event.eq_ignore_ascii_case("onload") || event.eq_ignore_ascii_case("onload()"))
        {
            return Err("Legacy script for/event attributes do not select window onload.");
        }
    }
    Ok(())
}

fn decode_module(bytes: &[u8], limit: usize, check: &dyn Fn() -> Result<(), String>) -> Result<String, String> {
    use crate::text_codec::{self, Encoding};
    if Encoding::bom(bytes).is_some_and(|bom| bom != Encoding::UTF8) {
        return Err("JavaScript module source must be UTF-8.".into());
    }
    text_codec::decode(bytes, Encoding::UTF8, limit, check)
}

fn check_script(doc: &Document, node: usize) -> Result<(), String> {
    match script_kind(doc, node) {
        ScriptKind::Classic => {}
        ScriptKind::Module => return Err("A module cannot execute as a classic script.".into()),
        ScriptKind::Inert => {
            let value = doc.attr(node, "type").or_else(|| doc.attr(node, "language")).unwrap_or_default();
            return Err(format!("Non-classic script type {} is inert.", value.chars().take(80).collect::<String>()));
        }
    }
    if doc.attr(node, "nomodule").is_some() {
        return Err("Classic script with nomodule is inert.".into());
    }
    Ok(())
}

pub(crate) fn script_text(doc: &Document, node: usize, previous: usize, capacity: crate::javascript::limits::Capacities, mut source: String) -> Result<String, String> {
    for &child in &doc.nodes[node].children {
        if let NodeKind::Text(text) | NodeKind::Cdata(text) = &doc.nodes[child].kind {
            check_script_size(source.len().saturating_add(text.len()), previous, capacity)?;
            source.push_str(text);
        }
    }
    Ok(source)
}

pub(crate) fn check_script_size(bytes: usize, total: usize, capacity: crate::javascript::limits::Capacities) -> Result<(), String> {
    if bytes > capacity.source_bytes {
        return Err(format!("A script source exceeds the {} KiB limit.", capacity.source_bytes / 1024));
    }
    if bytes > capacity.retained_source.saturating_sub(total) {
        return Err(format!("Script source budget exceeded ({} MiB).", capacity.retained_source / (1024 * 1024)));
    }
    Ok(())
}

/// The HTML type attribute uses an essence match, so parameters there reject.
/// HTTP Content-Type is parsed separately before calling this helper.
pub(crate) fn javascript_mime(mime: &str) -> bool {
    JAVASCRIPT_MIME_TYPES.iter().any(|essence| essence.eq_ignore_ascii_case(mime))
}

const JAVASCRIPT_MIME_TYPES: &[&str] = &[
    "application/ecmascript",
    "application/javascript",
    "application/x-ecmascript",
    "application/x-javascript",
    "text/ecmascript",
    "text/javascript",
    "text/javascript1.0",
    "text/javascript1.1",
    "text/javascript1.2",
    "text/javascript1.3",
    "text/javascript1.4",
    "text/javascript1.5",
    "text/jscript",
    "text/livescript",
    "text/x-ecmascript",
    "text/x-javascript",
];

pub(crate) fn media_type(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn image_file_type(path: &std::path::Path) -> Option<&'static str> {
    // Recognition routes unsupported formats to a decoder error, never HTML.
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "apng" => "image/apng",
            "jpg" | "jpeg" | "jpe" | "jfif" => "image/jpeg",
            "gif" => "image/gif",
            "bmp" | "dib" => "image/bmp",
            "ico" | "cur" => "image/vnd.microsoft.icon",
            "svg" => "image/svg+xml",
            "ppm" => "image/x-portable-pixmap",
            "pbm" => "image/x-portable-bitmap",
            "pgm" => "image/x-portable-graymap",
            "pnm" => "image/x-portable-anymap",
            "pam" => "image/x-portable-arbitrarymap",
            "qoi" => "image/qoi",
            "webp" => "image/webp",
            "avif" => "image/avif",
            "jxl" => "image/jxl",
            "tif" | "tiff" => "image/tiff",
            "tga" => "image/x-tga",
            "pcx" => "image/x-pcx",
            "heic" => "image/heic",
            "heif" => "image/heif",
            _ => return None,
        },
    )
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

fn charset(content_type: &str) -> Option<String> {
    content_type.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches(['\'', '"']).to_ascii_lowercase())
    })
}
pub(crate) fn decode_text(
    bytes: &[u8],
    content_type: &str,
    sniff_html: bool,
) -> Result<String, String> {
    if let Some(bytes) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return Ok(String::from_utf8_lossy(bytes).into_owned());
    }
    match text_encoding(bytes, content_type, sniff_html)? {
        TextEncoding::Utf8 => Ok(String::from_utf8_lossy(bytes).into_owned()),
        TextEncoding::Windows1252 => windows_1252(bytes, usize::MAX),
    }
}

enum TextEncoding {
    Utf8,
    Windows1252,
}

fn text_encoding(bytes: &[u8], content_type: &str, sniff_html: bool) -> Result<TextEncoding, String> {
    let mut encoding = charset(content_type);
    if encoding.is_none() && sniff_html {
        let prefix = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
        let preview = html::parse(&prefix);
        for (index, node) in preview.nodes.iter().enumerate() {
            if html::html_name(node) == "meta" {
                if let Some(value) = preview.attr(index, "charset") {
                    encoding = Some(value.trim().to_ascii_lowercase());
                    break;
                }
                if preview
                    .attr(index, "http-equiv")
                    .is_some_and(|v| v.eq_ignore_ascii_case("content-type"))
                {
                    encoding = preview.attr(index, "content").and_then(charset);
                    if encoding.is_some() {
                        break;
                    }
                }
            }
        }
    }
    let encoding = encoding.unwrap_or_else(|| {
        if std::str::from_utf8(bytes).is_ok() {
            "utf-8".to_owned()
        } else {
            "windows-1252".to_owned()
        }
    });
    match encoding.as_str() {
        "utf-8" | "utf8" => Ok(TextEncoding::Utf8),
        "windows-1252" | "cp1252" | "iso-8859-1" | "iso8859-1" | "latin1" | "latin-1"
        | "us-ascii" | "ascii" => Ok(TextEncoding::Windows1252),
        _ => Err(format!("Text encoding {encoding} is not supported yet.")),
    }
}

fn windows_1252(bytes: &[u8], limit: usize) -> Result<String, String> {
    const HIGH: [char; 32] = [
        '€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{fffd}',
        'Ž', '\u{fffd}', '\u{fffd}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›',
        'œ', '\u{fffd}', 'ž', 'Ÿ',
    ];
    let chars = bytes.iter().map(|&byte| match byte {
        0x80..=0x9f => HIGH[(byte - 0x80) as usize],
        _ => char::from(byte),
    });
    let length = chars.clone().map(char::len_utf8).sum::<usize>();
    check_decoded_length(length, limit)?;
    let mut text = String::with_capacity(length);
    text.extend(chars);
    Ok(text)
}

fn check_decoded_length(length: usize, limit: usize) -> Result<(), String> {
    if length > limit {
        return Err(format!("Decoded script source exceeds the remaining {limit} byte allowance."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_html_above_one_mib_retains_source_and_parses_the_tail() {
        let folder = Folder::new();
        let markup = format!(
            "<!doctype html><!--{}--><title>Full local source</title><p id=tail>Reached the tail</p>",
            "original local source ".repeat(50_000)
        );
        assert!(markup.len() > 1024 * 1024);
        let page = folder.page(&format!("\u{feff}\u{feff}{markup}"));
        let loaded = local(&page).unwrap();
        // Decoding consumes one signature; a second U+FEFF is document text.
        assert_eq!(loaded.raw, format!("\u{feff}{markup}"));
        assert_eq!(loaded.document.title, "Full local source");
        assert!((0..loaded.document.nodes.len()).any(|node| loaded.document.attr(node, "id") == Some("tail")));
    }

    #[test]
    fn shared_stylesheet_initial_inline_order_and_noscript_follow_renderer_admission() {
        let folder=Folder::new();folder.file("small.css","#target{width:77px}");
        let inline=format!("<style>/*{}*/#target{{width:199px}}</style>","x".repeat(70));
        for (markup,expected,external_count) in [
            (format!("<link rel=stylesheet href=small.css>{inline}<div id=target>T</div>"),77.0,1),
            (format!("{inline}<link rel=stylesheet href=small.css><div id=target>T</div>"),199.0,0),
            (format!("<noscript>{inline}</noscript><link rel=stylesheet href=small.css><div id=target>T</div>"),77.0,1),
        ] {
            let page=folder.page(&markup);
            let loaded=local_with_options(&page,LoadOptions{stylesheet_limits:css::StylesheetLimits{sheet_bytes:128,document_bytes:100,rules:8},..LoadOptions::default()}).unwrap();
            assert_eq!(loaded.styles.len(),external_count,"{:?}",loaded.events);
            let target=loaded.document.nodes.iter().enumerate().find_map(|(n,_)|(loaded.document.attr(n,"id")==Some("target")).then_some(n)).unwrap();
            assert_eq!(css::compute(&loaded.document,&loaded.styles)[target].width,css::Length::Px(expected));
        }
    }

    #[test]
    fn shared_stylesheet_local_file_retains_complete_tail_and_small_profile_refuses_whole_sheet() {
        let folder=Folder::new();
        let source=String::from_utf8(crate::compression::gzip(include_bytes!("../tools/fixtures/large-tail.css.gz"),8*1024*1024,&||Ok(())).unwrap()).unwrap();
        folder.file("large.css",&source);let page=folder.page("<link rel=stylesheet href=large.css><div id=target>Target</div>");
        let loaded=local(&page).unwrap();assert_eq!(loaded.styles.values().next().unwrap(),&source);
        assert_eq!(loaded.style_bases.len(),loaded.styles.len());
        assert!(loaded.style_bases.values().all(|base|base.url.is_none()
            &&base.path.as_ref().is_some_and(|path|path.ends_with("large.css"))&&base.root.is_some()));
        let target=loaded.document.nodes.iter().enumerate().find_map(|(n,_)|(loaded.document.attr(n,"id")==Some("target")).then_some(n)).unwrap();
        assert_eq!(crate::css::compute(&loaded.document,&loaded.styles)[target].width,crate::css::Length::Px(173.0));
        let small=local_with_options(&page,LoadOptions{stylesheet_limits:css::StylesheetLimits{sheet_bytes:64*1024,document_bytes:128*1024,rules:32},..LoadOptions::default()}).unwrap();
        assert!(small.styles.is_empty());assert_eq!(crate::css::compute(&small.document,&small.styles)[target].width,crate::css::Length::Auto);
        assert!(small.style_bases.is_empty());
    }

    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn responsive_sources_data_urls_density_and_image_preferences_share_the_loader() {
        let folder = Folder::new();
        folder.file("small.ppm", "P3 2 1 255 255 0 0 255 0 0");
        folder.file(
            "large.ppm",
            "P3 4 2 255 0 255 0 0 255 0 0 255 0 0 255 0 0 255 0 0 255 0 0 255 0 0 255 0",
        );
        let page=folder.page("<picture><source type='image/avif' srcset='unsupported.avif'><source type='image/x-portable-pixmap' media='(min-width:700px)' srcset='large.ppm 2x'><img id=p src='fallback-must-not-load.ppm' srcset='small.ppm 1x'></picture><img id=d src='data:image/x-portable-pixmap,P3%202%201%20255%20255%200%200%20255%200%200'><img id=r src='data:image/x-portable-pixmap,P3%202%201%20255%20255%200%200%20255%200%200#same'><img id=bad src='data:text/html,%3Cscript%3Epayload-must-be-omitted'><img id=x src='data:image/x-portable-pixmap,P3%202%201%20255%200%200%20255%200%200%20255' srcset='data:image/x-portable-pixmap,P3%202%201%20255%20255%200%200%20255%200%200 1x'>");
        let loaded = local_with_options(
            &page,
            LoadOptions {
                viewport_width: 800,
                ..Default::default()
            },
        )
        .unwrap();
        let node = |id| {
            loaded
                .document
                .nodes
                .iter()
                .enumerate()
                .find(|(n, _)| loaded.document.attr(*n, "id") == Some(id))
                .unwrap()
                .0
        };
        assert_eq!(loaded.images.len(), 4);
        assert_eq!(loaded.image_densities[&node("p")], 2.0);
        assert_eq!(
            (
                loaded.images[&node("p")].width,
                loaded.images[&node("p")].height
            ),
            (4, 2)
        );
        assert!(Arc::ptr_eq(
            &loaded.images[&node("d")],
            &loaded.images[&node("r")]
        ));
        assert!(Arc::ptr_eq(
            &loaded.images[&node("d")],
            &loaded.images[&node("x")]
        ));
        assert_eq!(loaded.skipped, 1);
        assert!(!loaded
            .events
            .iter()
            .any(|event| event.contains("payload-must-be-omitted")
                || event.contains("P3%20")
                || event.contains("fallback-must")
                || event.contains("unsupported.avif")));
        let narrow = local_with_options(
            &page,
            LoadOptions {
                viewport_width: 500,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(narrow.images[&node("p")].width, 2);
        assert_eq!(narrow.image_densities[&node("p")], 1.0);
        let disabled = local_with_options(
            &page,
            LoadOptions {
                images: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(disabled.images.is_empty());
        assert!(!disabled
            .events
            .iter()
            .any(|event| event.contains("decoded image") || event.contains("not enough")));
    }

    struct Folder(PathBuf);
    #[test]
    fn image_csp_local_and_embedded_sources_are_checked_before_decoding() {
        let folder = Folder::new();
        folder.file("pixel.ppm", "P3 1 1 255 255 0 0");
        for (policy, expected_file, expected_data) in [("", true, true), ("img-src 'none'", false, false), ("img-src 'self'", true, false), ("img-src data:", false, true), ("default-src 'none'; img-src 'self'", true, false), ("default-src data:", false, true)] {
            let meta = if policy.is_empty() { String::new() } else { format!("<meta http-equiv=Content-Security-Policy content=\"{policy}\">") };
            let page = folder.page(&format!("{meta}<img id=file src=pixel.ppm><img id=data src='data:image/x-portable-pixmap,P3%201%201%20255%20255%200%200'>"));
            let loaded = local(&page).unwrap();
            let node = |id| loaded.document.nodes.iter().enumerate().find(|(node, _)| loaded.document.attr(*node, "id") == Some(id)).unwrap().0;
            assert_eq!(loaded.images.contains_key(&node("file")), expected_file, "{policy}: {:?}", loaded.events);
            assert_eq!(loaded.images.contains_key(&node("data")), expected_data, "{policy}: {:?}", loaded.events);
            for image in loaded.images.values() { assert_eq!((image.width, image.height), (1, 1)); }
        }
    }
    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "chezcat-scripts-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn file(&self, name: &str, value: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, value).unwrap();
            path
        }
        fn page(&self, value: &str) -> Location {
            navigation::explicit(&self.file("page.html", value)).unwrap()
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn animation_budget_counts_shared_frames_once_and_keeps_a_valid_poster() {
        let poster = Arc::new(Bitmap {
            width: 2,
            height: 2,
            pixels: vec![0xff123456; 4],
        });
        let other = Arc::new(Bitmap {
            width: 2,
            height: 2,
            pixels: vec![0xffabcdef; 4],
        });
        let animation = Arc::new(Animation {
            frames: vec![
                image::ImageFrame {
                    bitmap: poster.clone(),
                    delay_ms: 50,
                },
                image::ImageFrame {
                    bitmap: other,
                    delay_ms: 50,
                },
                image::ImageFrame {
                    bitmap: poster.clone(),
                    delay_ms: 50,
                },
            ],
            plays: None,
        });
        let mut asset = image::DecodedImage {
            bitmap: poster,
            animation: Some(animation),
            notice: None,
        };
        assert_eq!(
            fit_image_budget(&mut asset, MAX_DECODED_IMAGE_BYTES - 32).unwrap(),
            32
        );
        assert!(asset.animation.is_some() && asset.notice.is_none());
        assert_eq!(
            fit_image_budget(&mut asset, MAX_DECODED_IMAGE_BYTES - 16).unwrap(),
            16
        );
        assert!(asset.animation.is_none());
        assert!(asset.notice.as_ref().unwrap().contains("kept static"));
        assert_eq!(asset.bitmap.pixels, [0xff123456; 4]);
        assert!(fit_image_budget(&mut asset, MAX_DECODED_IMAGE_BYTES - 15).is_err());
    }

    #[test]
    fn small_local_icons_no_longer_hit_the_old_attempt_limit() {
        let folder = Folder::new();
        let mut source = String::new();
        for index in 0..96 {
            let name = format!("icon-{index}.ppm");
            folder.file(&name, &format!("P3\n1 1\n255\n{index} 60 100\n"));
            source.push_str(&format!("<img src={name}>"));
        }
        let loaded = local(&folder.page(&source)).unwrap();
        assert_eq!(loaded.images.len(), 96);
        assert_eq!(loaded.skipped, 0);
        assert_eq!(
            loaded
                .images
                .values()
                .map(|bitmap| bitmap.pixels.len() * 4)
                .sum::<usize>(),
            384
        );
        assert!(!loaded
            .events
            .iter()
            .any(|event| event.contains("Resource attempt limit reached")));
        assert!(!loaded
            .events
            .iter()
            .any(|event| event.contains("Unique image count limit")));
    }

    #[test]
    fn image_inputs_share_image_resources_and_inert_rules() {
        let folder = Folder::new();
        folder.file("pixel.ppm", "P3\n1 1\n255\n20 60 100\n");
        let page = folder.page(
            "<input type=ImAgE src=pixel.ppm><img src='pixel.ppm#same'>\
             <input src=missing.ppm><input type='' src=missing.ppm>\
             <input type=text src=missing.ppm><input type='image ' src=missing.ppm>\
             <template><input type=image src=missing.ppm></template>\
             <noscript><input type=image src=pixel.ppm></noscript>",
        );
        for scripts in [true, false] {
            let loaded = local_with_scripts(&page, scripts).unwrap();
            assert_eq!(loaded.images.len(), if scripts { 2 } else { 3 });
            assert_eq!(loaded.skipped, 0);
            let first = loaded.images.values().next().unwrap();
            assert!(loaded
                .images
                .values()
                .all(|bitmap| Arc::ptr_eq(first, bitmap)));
        }
    }

    #[test]
    fn classic_script_sources_keep_order_raw_text_and_local_boundaries() {
        let folder = Folder::new();
        folder.file("app.js", "var external = 2;");
        let page = folder.page("<script>var first = '<b>&amp;</b>';</script><script defer src=app.js></script><script async>var inlineAsync = 3;</script><script nomodule>var fallback = 4;</script><script type=application/json>{\"data\":1}</script><script type='text/javascript;charset=utf-8'>bad()</script><script async src=missing.js></script><script integrity=sha256-missing src=missing.js></script><template><script src=missing.js></script><meta http-equiv=Content-Security-Policy content=none></template><noscript><script src=missing.js></script></noscript><script src=../private.js></script>");
        let loaded = local(&page).unwrap();
        assert!(loaded.scripting_blocked.is_none());
        let sources: Vec<_> = loaded.scripts.iter().map(|s| s.source.as_str()).collect();
        assert_eq!(
            sources,
            [
                "var first = '<b>&amp;</b>';",
                "var external = 2;",
                "var inlineAsync = 3;"
            ]
        );
        assert!(loaded.scripts.windows(2).all(|s| s[0].node < s[1].node));
        assert!(loaded.events.iter().any(|e| e.contains("Async external")));
        assert!(loaded.events.iter().any(|e| e.contains("nomodule")));
        assert!(loaded
            .events
            .iter()
            .any(|e| e.contains("Subresource Integrity")));
        assert!(loaded
            .events
            .iter()
            .any(|e| e.contains("text/javascript;charset=utf-8")));
        assert!(loaded.events.iter().any(|e| e.contains("inert data block")));
        assert_eq!(loaded.skipped, 5);
    }

    #[test]
    fn page_fonts_resolve_from_css_reuse_sources_skip_unused_ranges_and_obey_csp() {
        let folder = Folder::new();
        std::fs::create_dir(folder.0.join("css")).unwrap();
        std::fs::create_dir(folder.0.join("fonts")).unwrap();
        std::fs::write(
            folder.0.join("fonts/original.ttf"),
            crate::font::tests::fixture_font(),
        )
        .unwrap();
        folder.file("css/site.css", "@font-face{font-family:'Page Face';src:url(ignored.woff2) format(woff2),url('../fonts/original.ttf') format(truetype);unicode-range:U+0-FF}@font-face{font-family:'Page Face';font-weight:700;src:url('../fonts/original.ttf')}@font-face{font-family:'Page Face';src:url(unused.ttf);unicode-range:U+400-4FF}@font-face{font-family:Invisible;src:url(not-requested.ttf)}p{font-family:'Page Face'}");
        let source =
            "<link rel=stylesheet href=css/site.css><p>AV</p><p style='font-weight:700'>AV</p>";
        let loaded = local(&folder.page(source)).unwrap();
        assert_eq!(loaded.fonts.len(), 2);
        assert_eq!(loaded.skipped, 0);
        let plain = loaded
            .fonts
            .select(&["Page Face".into()], 400, false)
            .unwrap();
        let bold = loaded
            .fonts
            .select(&["Page Face".into()], 700, false)
            .unwrap();
        assert!(Arc::ptr_eq(&plain.font, &bold.font));
        let ready = |book: &fonts::Book, family: &str, text: &str| {
            book.page_fonts.check(&[family.into()], 400, false, text, |_| Ok(())).unwrap()
        };
        assert!(ready(&loaded.fonts, "Page Face", "A"));
        assert!(!ready(&loaded.fonts, "Page Face", "Ж"));
        assert!(!ready(&loaded.fonts, "Invisible", "A"));
        assert!(loaded
            .events
            .iter()
            .any(|event| event.contains("format(woff2) is not implemented")));
        assert!(loaded
            .events
            .iter()
            .any(|event| event.contains("2 face(s) not requested")));
        let blocked = local(&folder.page(&format!(
            "{source}<meta http-equiv=Content-Security-Policy content=\"font-src 'none'\">"
        )))
        .unwrap();
        assert_eq!(blocked.fonts.len(), 0);
        assert!(!ready(&blocked.fonts, "Page Face", "A"));
        assert!(blocked
            .events
            .iter()
            .any(|event| event.contains("font-src/default-src blocked")));
        folder.file(
            "css/escape.css",
            "@font-face{font-family:Escape;src:url(../../outside.ttf)}p{font-family:Escape}",
        );
        let escaped =
            local(&folder.page("<link rel=stylesheet href=css/escape.css><p>A</p>")).unwrap();
        assert_eq!(escaped.fonts.len(), 0);
        assert!(escaped
            .events
            .iter()
            .any(|event| event.starts_with("FONT Escape") && event.contains("SKIPPED")));
    }

    #[test]
    fn csp_filters_scripts_without_changing_the_user_scripting_flag() {
        let folder = Folder::new();
        folder.file("pixel.ppm", "P3\n1 1\n255\n255 0 0\n");
        folder.file("blocked.js", "throw 'CSP must block this source';");
        let source = "<script>var okay = 1;</script><noscript><img src=pixel.ppm><script>never()</script></noscript>";
        let page = folder.page(source);
        let enabled = local(&page).unwrap();
        assert_eq!(enabled.scripts.len(), 1);
        assert!(enabled.images.is_empty());
        let disabled = local_with_scripts(&page, false).unwrap();
        assert!(disabled.scripts.is_empty());
        assert!(disabled
            .scripting_blocked
            .as_deref()
            .unwrap()
            .contains("by user"));
        assert_eq!(disabled.images.len(), 1);
        let page = folder.page(&format!("{source}<meta HTTP-EQUIV=' Content-Security-Policy ' content=\"script-src 'none'\"><script src=blocked.js></script><script>blocked()</script>"));
        let csp = local(&page).unwrap();
        assert_eq!(csp.scripts.len(), 1);
        assert!(csp.scripting_blocked.is_none());
        assert!(csp.images.is_empty());
        assert!(csp
            .events
            .iter()
            .any(|event| event.contains("Content Security Policy blocked")));
        assert!(!csp.events.iter().any(|e| e.contains("Cannot resolve file")));
        let page = folder.page("<meta http-equiv=Content-Security-Policy-Report-Only content=none><noscript><meta http-equiv=Content-Security-Policy content=none></noscript><script>okay()</script>");
        let report_only = local(&page).unwrap();
        assert!(report_only.scripting_blocked.is_none());
        assert_eq!(report_only.scripts.len(), 1);
    }

    #[test]
    fn linked_style_csp_precedes_reuse_and_cors_scripts_are_not_fetched() {
        let folder = Folder::new();
        folder.file("one.css", "body { color: red; }");
        folder.file("cors.js", "throw 'unsupported CORS must not execute';");
        let page = folder.page("<meta http-equiv=Content-Security-Policy content=\"style-src 'nonce-One'\"><link rel=stylesheet nonce=One href=one.css><link rel=stylesheet href=one.css><link rel=stylesheet nonce=One nonce=Two href=one.css><script crossorigin src=cors.js></script>");
        let loaded = local(&page).unwrap();
        assert_eq!(loaded.styles.len(), 1);
        assert!(loaded.scripts.is_empty());
        assert!(loaded
            .events
            .iter()
            .any(|e| e.contains("blocked this stylesheet")));
        assert!(loaded.events.iter().any(|e| e.contains("CORS-mode")));
        assert!(!loaded
            .events
            .iter()
            .any(|e| e.contains("reused stylesheet")));
    }

    #[test]
    fn resource_startup_inline_data_is_available_without_a_failed_request() {
        let folder = Folder::new();
        let page = folder.page(&format!(
            "{}<script>var ready = true;</script><script src=missing.js></script>",
            "<script type='text/x-template'>throw 'inert';</script>".repeat(10)
        ));
        let loaded = local(&page).unwrap();
        assert_eq!(loaded.scripts.len(), 1);
        assert_eq!(loaded.scripts[0].source, "var ready = true;");
        assert_eq!(loaded.skipped, 1, "{:?}", loaded.events);
        assert_eq!(loaded.events.iter().filter(|e| e.contains("inert data block")).count(), 10);
        assert!(loaded.events.iter().any(|e| e.contains("missing.js") && e.contains("SKIPPED")));
        let doc = &loaded.document;
        assert_eq!((0..doc.nodes.len()).filter(|&n| doc.attr(n, "type") == Some("text/x-template")
            && has_script_text(doc, n)).count(), 10);
    }

    #[test]
    fn browser_script_loading_crosses_old_count_and_source_limits() {
        let folder = Folder::new();
        let source = format!("/*{}*/42;", "x".repeat(513 * 1024));
        folder.file("large.js", &source);
        let page = folder.page(&format!("<script src=large.js></script>{}", "<script>1;</script>".repeat(140)));
        let loaded = local(&page).unwrap();
        assert_eq!(loaded.scripts.len(), 141);
        assert_eq!(loaded.scripts[0].source, source);
        assert_eq!(loaded.skipped, 0, "{:?}", loaded.events);
    }

    #[test]
    fn classic_script_result_storage_refusal_keeps_the_resource_diagnostic_bound() {
        let folder = Folder::new();
        folder.file("external.js", "42;");
        let page = folder.page(&"<script src=external.js></script>".repeat(160));
        let mut capacity = crate::javascript::limits::BROWSER_CAPACITIES;
        capacity.source_bytes = 1;
        capacity.script_storage_bytes = 2 * PARSER_SCRIPT_FAILURE_SLOT;
        let loaded = local_with_options(&page, LoadOptions {
            script_capacity: capacity, ..LoadOptions::default()
        }).unwrap();
        assert_eq!(loaded.document.parser_script_failures.len(), 2);
        assert!(loaded.scripts.is_empty());
        assert_eq!(loaded.skipped, 160);
        assert_eq!(loaded.events.iter().filter(|event| event.starts_with("SCRIPT ")).count(), 128);
        assert!(loaded.events.iter().any(|event| event.contains("Parser script result storage exhausted.")));
    }

    #[test]
    fn classic_script_empty_local_reference_is_separate_from_local_resolution_refusal() {
        let folder = Folder::new();
        let page = folder.page(r#"<script id="empty" src=""></script><script src="missing.js"></script>"#);
        let loaded = local_with_options(&page, LoadOptions::default()).unwrap();
        let [failure] = loaded.document.parser_script_failures.as_slice() else {
            panic!("Only the empty reference can produce a local preparation task");
        };
        assert_eq!(loaded.document.attr(failure.node, "id"), Some("empty"));
        assert!(matches!(failure.delivery, html::ParserScriptFailureDelivery::PreparationTask));
        assert!(loaded.scripts.is_empty());
        assert_eq!(loaded.skipped, 2);
    }

    #[test]
    fn parser_async_and_image_transfers_share_a_bounded_resource_allowance() {
        let allowance = Arc::new(NetworkAllowance::default());
        allowance.state.lock().unwrap().unspent = 20;
        let network = ParserAsyncNetwork {
            mode: http::FetchMode::FullReload, started: Instant::now(), allowance: allowance.clone(),
        };
        let cancel = AtomicBool::new(false);
        let mut script = network.reserve(12, &cancel).unwrap();
        assert_eq!(script.limit(), 12);
        let (ready, observed) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut images = allowance.reserve(16, network.started, &cancel).unwrap();
                ready.send(images.limit()).unwrap();
                images.charge(5);
            });
            assert!(observed.recv_timeout(Duration::from_millis(50)).is_err());
            script.charge(2);
            drop(script);
            assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), 16);
        });
        assert_eq!(allowance.state.lock().unwrap().unspent, 13);
        let expired = ParserAsyncNetwork {
            mode: network.mode, started: Instant::now() - Duration::from_secs(46), allowance,
        };
        assert!(expired.reserve(1, &cancel).is_err());
        assert!(network.reserve(1, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn script_source_count_and_byte_budgets_are_independent() {
        let folder = Folder::new();
        let mut capacity = crate::javascript::limits::REGRESSION_CAPACITIES;
        // Preserve the logical source-policy witness independently of actual
        // decoder/source/label reservations. Separate exact-storage cases
        // exercise that admission rather than requiring minimal String capacity.
        capacity.script_storage_bytes=8*1024*1024;
        let local = |location: &Location| local_with_options(location, LoadOptions {
            script_capacity: capacity, ..LoadOptions::default()
        });
        let page = folder.page(&"<script>1;</script>".repeat(capacity.programs + 1));
        let loaded = local(&page).unwrap();
        assert_eq!(loaded.scripts.len(), capacity.programs);
        assert_eq!(loaded.skipped, 1);
        let large = "x".repeat(capacity.source_bytes);
        let page = folder.page(&format!("<script>{large}x</script><script>1;</script>"));
        let loaded = local(&page).unwrap();
        assert_eq!(loaded.scripts.len(), 1);
        assert!(loaded.events.iter().any(|e| e.contains("512 KiB")));
        folder.file("large.js", &large);
        let page = folder.page(&"<script src=large.js></script>".repeat(5));
        let loaded = local(&page).unwrap();
        assert_eq!(loaded.scripts.len(), 4);
        assert_eq!(
            loaded.scripts.iter().map(|s| s.source.len()).sum::<usize>(),
            capacity.retained_source
        );
        assert!(loaded.events.iter().any(|e| e.contains("2 MiB")));
    }

    #[test]
    fn classic_script_decoding_bounds_the_utf8_result_and_preserves_encoding_rules() {
        for (bytes, content_type, expected) in [
            (&b"plain"[..], "text/javascript;charset=utf-8", "plain"),
            (&b"a\x80"[..], "text/javascript", "a€"),
            (&b"\xef\xbb\xbfa\xff"[..], "text/javascript;charset=unsupported", "a�"),
            (&b"a\xe2\x82b\xff"[..], "text/javascript;charset=utf8", "a�b�"),
            (&b"a\xe9"[..], "text/javascript;charset=latin1", "aé"),
        ] {
            let decoded = decode_script(bytes, content_type, crate::text_codec::Encoding::WINDOWS1252, expected.len(), &|| Ok(())).unwrap();
            assert_eq!(decoded, expected);
            assert_eq!(decoded, decode_text(bytes, content_type, false).unwrap());
            assert!(decode_script(bytes, content_type, crate::text_codec::Encoding::WINDOWS1252, expected.len() - 1, &|| Ok(())).is_err());
        }
        assert_eq!(decode_script(b"plain", "charset=unsupported", crate::text_codec::Encoding::UTF8, 10, &|| Ok(())).unwrap(), "plain");
    }

    #[test]
    fn classic_script_rejected_files_and_inline_text_leave_room_for_later_scripts() {
        let folder = Folder::new();
        folder.file("first.js", "12345678");
        folder.file("too-large.js", "12345");
        folder.file("fits.js", "\u{feff}12");
        let page = folder.page(concat!(
            "<script src=first.js></script><script src=too-large.js></script>",
            "<script>12345</script><script src=fits.js></script><script>12</script>"
        ));
        let mut capacity = crate::javascript::limits::REGRESSION_CAPACITIES;
        capacity.source_bytes = 8;
        capacity.retained_source = 12;
        let loaded = local_with_options(&page, LoadOptions {
            script_capacity: capacity, ..LoadOptions::default()
        }).unwrap();
        assert_eq!(loaded.skipped, 2, "{:?}", loaded.events);
        let accepted: Vec<_> = loaded.scripts.iter().map(|script| script.source.as_str()).collect();
        assert_eq!(accepted, ["12345678", "12", "12"]);
    }

    struct Site {
        location: Location,
        requests: Arc<Mutex<Vec<String>>>,
        image_gate: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }
    impl Site {
        fn new() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let seen = requests.clone();
            let stop = Arc::new(AtomicBool::new(false));
            let ending = stop.clone();
            let image_gate = Arc::new(AtomicBool::new(false));
            let release_image = image_gate.clone();
            let thread = std::thread::spawn(move || {
                while !ending.load(Ordering::Relaxed) {
                    let (mut stream, _) = match listener.accept() {
                        Ok(pair) => pair,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(2));
                            continue;
                        }
                        Err(error) => panic!("{error}"),
                    };
                    // Accepted Winsock sockets inherit the polling listener mode.
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut request = Vec::new();
                    let mut byte = [0u8; 1];
                    while request.len() < 16 * 1024 && !request.ends_with(b"\r\n\r\n") {
                        if stream.read(&mut byte).unwrap_or(0) == 0 {
                            break;
                        }
                        request.push(byte[0]);
                    }
                    // A cancelled connection has no routable HTTP request.
                    if !request.ends_with(b"\r\n\r\n") {
                        continue;
                    }
                    let mut text = String::from_utf8(request).unwrap();
                    let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
                    let body_length = text
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    assert!(body_length <= http::MAX_FORM_BYTES);
                    let mut body = vec![0; body_length];
                    stream.read_exact(&mut body).unwrap();
                    text.push_str(std::str::from_utf8(&body).unwrap());
                    seen.lock().unwrap().push(text);
                    if path == "/two-byte-script.gz" {
                        // Python gzip.compress(b"0;", mtime=0).
                        let bytes = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\xff\x33\xb0\x06\x00\x28\xcd\x94\x2f\x02\x00\x00\x00";
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
                        let _ = stream.write_all(bytes);
                        continue;
                    }
                    if path == "/other/font-actual.ttf" || path == "/assets/page-font.ttf" || path == "/assets/first-html-last-font.ttf"
                        || path == "/assets/first-font-last-html.ttf" || path == "/assets/invalid-font-type.ttf" {
                        let bytes = crate::font::tests::fixture_font();
                        let types = match path.as_str() {
                            "/assets/first-html-last-font.ttf" => "Content-Type: text/html\r\nContent-Type: font/ttf\r\n",
                            "/assets/first-font-last-html.ttf" => "Content-Type: font/ttf\r\nContent-Type: text/html\r\n",
                            "/assets/invalid-font-type.ttf" => "Content-Type: bogus\r\n",
                            _ => "Content-Type: font/ttf\r\n",
                        };
                        let _ = write!(stream,"HTTP/1.1 200 Test\r\n{types}Content-Length: {}\r\nConnection: close\r\n\r\n",bytes.len());
                        let _ = stream.write_all(&bytes);
                        continue;
                    }
                    if path == "/held.ppm" {
                        while !release_image.load(Ordering::Relaxed)
                            && !ending.load(Ordering::Relaxed)
                        {
                            std::thread::sleep(Duration::from_millis(2));
                        }
                    }
                    let (mut status, mut mime, mut extra) =
                        (200, "text/html;charset=utf-8", String::new());
                    let body = match path.as_str() {
                        "/script-source-remainder" => "<script>12;</script><script src=/two-byte-script.gz></script><script>1</script>".into(),
                        "/csp-style-path-reuse" => { extra=format!("Content-Security-Policy: style-src-elem http://localhost:{port}/assets/style-entry.css\r\n"); "<link rel=stylesheet href=/assets/style-entry.css><link rel=stylesheet href=/assets/style-entry.css><p id=target>ok</p>".into() },
                        "/csp-style-path-redirect" => { extra=format!("Content-Security-Policy: style-src-elem http://localhost:{port}/assets/style-entry.css\r\n"); "<link rel=stylesheet href=/assets/style-entry.css><p id=target>ok</p>".into() },
                        "/assets/style-entry.css" => { status=302; extra="Location: /other/style-actual.css\r\n".into(); String::new() },
                        "/other/style-actual.css" => { mime="text/css"; "#target{width:163px}".into() },
                        "/stylesheet-budget-mime" => "x".repeat(60),
                        "/stylesheet-budget-corp" => { mime="text/css"; extra="Cross-Origin-Resource-Policy: same-origin\r\n".into(); "x".repeat(60) },
                        "/stylesheet-budget-good" => { mime="text/css"; "#budget{width:73px}".into() },
                        "/font-page" => "<link rel=stylesheet href=/font-redirect.css><link rel=stylesheet href=/font-redirect.css><p style='font-family:Page'>AV</p><p style='font-family:Other'>A</p>".into(),
                        "/font-csp-path-redirect" => { extra=format!("Content-Security-Policy: font-src http://localhost:{port}/assets/font-entry.ttf\r\n"); "<style>@font-face{font-family:Target;src:url(/assets/font-entry.ttf) format(truetype)}p{font-family:Target}</style><p>A</p>".into() },
                        "/assets/font-entry.ttf" => { status=302; extra="Location: /other/font-actual.ttf\r\n".into(); String::new() },
                        "/font-mime-valid" => "<style>@font-face{font-family:Valid;src:url(/assets/first-html-last-font.ttf) format(truetype)}p{font-family:Valid}</style><p>A</p>".into(),
                        "/font-mime-invalid" => "<style>@font-face{font-family:Invalid;src:url(/assets/first-font-last-html.ttf) format(truetype)}p{font-family:Invalid}</style><p>A</p>".into(),
                        "/font-mime-malformed" => "<style>@font-face{font-family:Malformed;src:url(/assets/invalid-font-type.ttf) format(truetype)}p{font-family:Malformed}</style><p>A</p>".into(),
                        "/image-csp-path-redirect" => { extra=format!("Content-Security-Policy: img-src http://localhost:{port}/assets/entry.ppm\r\n"); "<img id=target src=/assets/entry.ppm>".into() },
                        "/assets/entry.ppm" => { status=302; extra="Location: /other/actual.ppm\r\n".into(); String::new() },
                        "/other/actual.ppm" => { mime="image/x-portable-pixmap"; "P3\n1 1\n255\n255 0 0\n".into() },
                        "/image-csp-cdn" => {
                            extra=format!("Content-Security-Policy: img-src localhost:{port}\r\n");
                            let url=format!("http://localhost:{port}/public.ppm");
                            format!("<img id=first src='{url}'><img id=second src='{url}'><img crossorigin id=marked src='{url}'><img id=private src='http://localhost:{port}/post-image.ppm'>")
                        },
                        "/image-coep-public-credentialless" | "/image-coep-public-require-corp" => {
                            let coep = if path.ends_with("credentialless") { "credentialless" } else { "require-corp" };
                            extra=format!("Content-Security-Policy: img-src localhost:{port}\r\nCross-Origin-Embedder-Policy: {coep}\r\n");
                            format!("<img id=public src='http://localhost:{port}/public.ppm'><img id=private src='http://localhost:{port}/post-image.ppm'>")
                        },
                        "/public.ppm" => {
                            extra="Access-Control-Allow-Origin: *\r\n".into();
                            mime="image/x-portable-pixmap";
                            "P3\n1 1\n255\n255 0 0\n".into()
                        },
                        "/image-csp-none" => { extra="Content-Security-Policy: img-src 'none'\r\n".into(); "<img src=/image-csp-forbidden.ppm>".into() },
                        "/image-csp-default" => { extra="Content-Security-Policy: default-src 'none'\r\n".into(); "<img src=/image-csp-forbidden.ppm>".into() },
                        "/image-csp-allow" => { extra="Content-Security-Policy: default-src 'none'; img-src 'self'\r\n".into(); "<img src=/post-image.ppm><img src=/post-image-2.ppm><img src=/post-image-3.ppm><img src=/post-image.ppm#again>".into() },
                        "/image-csp-meta" => "<img id=early src=/post-image.ppm><meta http-equiv=Content-Security-Policy content=\"img-src 'none'\"><img id=late src=/post-image.ppm><img src=/image-csp-forbidden.ppm>".into(),
                        "/image-csp-redirect" => { extra="Content-Security-Policy: img-src 'self'\r\n".into(); "<img src=/image-csp-hop>".into() },
                        "/image-csp-hop" => { status=302; extra=format!("Location: http://localhost:{port}/image-csp-forbidden.ppm\r\n"); String::new() },
                        "/image-csp-report" => { extra="Content-Security-Policy-Report-Only: img-src 'none'\r\n".into(); "<img src=/post-image.ppm>".into() },
                        "/font-blocked" => { extra="Content-Security-Policy: default-src 'self'; font-src 'none'; style-src-attr 'unsafe-inline'\r\n".into(); "<link rel=stylesheet href=/font-redirect.css><p style='font-family:Page'>AV</p>".into() },
                        "/font-redirect.css" => { status=302; extra="Location: /assets/font.css\r\n".into(); String::new() },
                        "/assets/font.css" => { mime="text/css"; format!("@font-face{{font-family:Page;src:url(page-font.ttf) format(truetype)}}@font-face{{font-family:Other;src:url(http://localhost:{port}/must-not-fetch.ttf)}}") },
                        "/stylesheet-cors-modes" => format!("<link id=anonymous rel=stylesheet crossorigin href='http://localhost:{port}/shared-cors.css'><link id=include rel=stylesheet crossorigin=use-credentials href='http://localhost:{port}/shared-cors.css'>"),
                        "/shared-cors.css" => { mime="text/css"; extra="Access-Control-Allow-Origin: *\r\n".into(); "#target{display:block;width:153px}".into() },
                        "/stylesheet-integrity-page" => "<link id=plain rel=stylesheet href=/shared-integrity.css><link id=bad rel=stylesheet href=/shared-integrity.css integrity=sha256-wrong><link id=verified rel=stylesheet href=/shared-integrity.css integrity=sha256-nKaPGM82p6/kuikFzn96JE8H4kt1VAaQoNZP9qq0q/I=><link id=opaque rel=stylesheet href=/integrity-origin-exit.css integrity=sha256-nKaPGM82p6/kuikFzn96JE8H4kt1VAaQoNZP9qq0q/I=>".into(),
                        "/shared-integrity.css" => { mime="text/css"; "#target{width:137px}".into() },
                        "/integrity-origin-exit.css" => { status=302; extra=format!("Location: http://localhost:{port}/integrity-origin-return.css\r\n"); String::new() },
                        "/integrity-origin-return.css" => { status=302; extra=format!("Location: http://127.0.0.1:{port}/shared-integrity.css\r\n"); String::new() },
                        "/cors-page" => format!("<script crossorigin=anonymous src=/ok.js></script><script crossorigin=use-credentials src=/redirect.js></script><script crossorigin=invalid src=/ok.js></script><script crossorigin src=/bad.js></script><script crossorigin src='http://localhost:{port}/unfetched.js'></script><script crossorigin src=/foreign-redirect.js></script><script crossorigin integrity=sha256-wrong src=/integrity-mismatch.js></script><script type=text/rms src=/unfetched.js></script>"),
                        "/cors-blocked" => { extra="Content-Security-Policy: script-src 'none'\r\n".into(); "<script crossorigin src=/ok.js></script>".into() },
                        "/classic-exception-page" => r#"
<script>
var marker = new TypeError('same-origin detail'), trace = '';
var inlineMarker = new Error('inline detail');
var expected = location.origin + '/classic-exception.js';
function failInline() { throw inlineMarker; }
window.addEventListener('error', function(e) {
    if (!e.isTrusted || !e.cancelable) throw 'untrusted classic report';
    if (e.error === marker && e.message === 'TypeError: same-origin detail' && e.filename === expected && e.lineno > 0) trace += 'E';
    else if (e.error instanceof TypeError && e.error !== marker && e.filename === expected && e.lineno > 0) trace += 'X';
    else if (e.error === inlineMarker && e.filename === '' && e.lineno > 0) trace += 'I';
    else if (e.error === null && e.message === 'Script error.' && e.filename === '' && e.lineno === 0 && e.colno === 0) trace += 'M';
    else throw 'incorrect error event detail';
});
window.onerror = function(message, filename, line, column, error) {
    if (error === marker && message === 'TypeError: same-origin detail' && filename === expected && line > 0) trace += 'L';
    else if (error instanceof TypeError && error !== marker && filename === expected && line > 0) trace += 'Y';
    else if (error === inlineMarker && filename === '' && line > 0) trace += 'J';
    else if (error === null && message === 'Script error.' && filename === '' && line === 0 && column === 0) trace += 'N';
    else throw 'incorrect legacy detail';
    return true;
};
</script>
<script src=/classic-exception-redirect.js></script>
<script src=/classic-muted-fixture.js></script>
<script>
queueMicrotask(failExternal);
queueMicrotask(failNative);
queueMicrotask(callInline);
queueMicrotask(function() { document.title = trace; });
</script>
"#.into(),
                        "/classic-exception-redirect.js" => { status=302; extra="Location: /classic-exception.js\r\n".into(); String::new() },
                        "/classic-exception.js" => { mime="text/javascript"; "function failExternal(){ throw marker; } function failNative(){ var missing = null; return missing.property; } function callInline(){ failInline(); } trace += 'V'; failExternal();".into() },
                        "/classic-muted-fixture.js" => { mime="text/javascript"; r#"
trace += 'H';
var nested = document.createElement('script');
nested.textContent = 'failExternal();';
document.head.appendChild(nested);
throw new Error('hidden detail');
"#.into() },
                        "/document-disposition-conflict" => { extra="Content-Disposition: attachment; filename=forced.html\r\nContent-Disposition: inline\r\n".into(); "<title>Ordinary document</title>".into() },
                        "/document-disposition-duplicate-parameter" => { extra="Content-Disposition: attachment; filename=one.html; FILENAME=two.html\r\n".into(); "<title>Valid document despite invalid disposition</title>".into() },
                        "/document-html-then-text" => { mime="text/html"; extra="Content-Type: text/plain\r\n".into(); "<script>var html=1;</script>".into() },
                        "/document-text-then-html" => { mime="text/plain"; extra="Content-Type: text/html\r\n".into(); "<script>var html=2;</script>".into() },
                        "/headerless-legacy-page" => { mime=""; "<title>Legacy</title><script>var legacy=1;</script>".into() },
                        "/headerless-nosniff-page" => { mime=""; extra="X-Content-Type-Options: nosniff\r\n".into(); "<title>Blocked</title><script>var blocked=1;</script>".into() },
                        "/typed-nosniff-page" => { extra="X-Content-Type-Options: NoSnIfF\r\n".into(); "<title>Typed</title><script>var typed=1;</script>".into() },
                        "/plain-nosniff-page" => { mime="text/plain"; extra="X-Content-Type-Options: nosniff\r\n".into(); "<title>Plain</title><script>var plain=1;</script>".into() },
                        "/future-nosniff-page" => { mime=""; extra="X-Content-Type-Options: future, nosniff\r\n".into(); "<title>Future</title><script>var future=1;</script>".into() },
                        "/invalid-nosniff-page" => { mime=""; extra="Content-Type: bogus\r\nX-Content-Type-Options: nosniff\r\n".into(); "<title>Invalid</title><script>var invalid=1;</script>".into() },
                        "/mime-conflicts" => "<script src=/first-js-last-html.js></script><script src=/first-html-last-js.js></script>".into(),
                        "/page" => format!("<script>var a=1;</script><script src=/ok.js></script><script src=/redirect.js></script><script src=/bad.js></script><script src=/no-type.js></script><script src='http://localhost:{port}/foreign.js'></script><script src=/foreign-redirect.js></script><script integrity=sha256-wrong src=/integrity-mismatch.js></script><script async src=/async.js></script><script type=module src=/module.js></script>"),
                        "/integrity-page" => "<script src=/two-byte-script.gz integrity=sha256-8atrH6Pge+As3TgWrRwcD2pUDCYuTIBfIIqQGFDl3eA=></script><script src=/integrity-mismatch.js integrity=sha256-wrong></script><script defer src=/ok.js integrity=sha256-OajI3x92cNMDR3xMqBOOwsnZKvF19NuTr5jEW5lO4tc=></script><script>1;</script>".into(),
                        "/csp-script-path-redirect" => { extra=format!("Content-Security-Policy: script-src http://localhost:{port}/assets/entry.js\r\n"); "<script src=/assets/entry.js></script>".into() },
                        "/assets/entry.js" => { status=302; extra="Location: /other/actual.js\r\n".into(); String::new() },
                        "/other/actual.js" => { mime="text/javascript"; "var redirected=1;".into() },
                        "/ok.js" | "/last.js" | "/integrity-mismatch.js" => { mime = "text/javascript;charset=UTF-8"; "var external=2;".to_owned() },
                        "/first-js-last-html.js" => { mime="text/javascript"; extra="Content-Type: text/html\r\n".into(); "var first=1;".into() },
                        "/first-html-last-js.js" => { mime="text/html"; extra="Content-Type: text/javascript\r\n".into(); "var last=2;".into() },
                        "/legacy-script-page" => "<script src=/legacy-headerless.js></script><script src=/nosniff-headerless.js></script><script src=/typed-nosniff.js></script><script src=/declared-wrong.js></script><script src=/empty-declared.js></script><script src=/unknown-first-token.js></script>".into(),
                        "/legacy-headerless.js" => { mime=""; "var legacy=1;".into() },
                        "/nosniff-headerless.js" => { mime=""; extra="X-Content-Type-Options: nosniff\r\n".into(); "var blocked=1;".into() },
                        "/typed-nosniff.js" => { mime="text/javascript"; extra="X-Content-Type-Options: NoSnIfF\r\n".into(); "var typed=1;".into() },
                        "/declared-wrong.js" => { mime="text/plain"; "var wrong=1;".into() },
                        "/empty-declared.js" => { mime=""; extra="Content-Type: \r\n".into(); "var empty=1;".into() },
                        "/unknown-first-token.js" => { mime=""; extra="X-Content-Type-Options: future, nosniff\r\n".into(); "var future=1;".into() },
                        "/redirect.js" => { status=302; extra="Location: /last.js\r\n".into(); String::new() },
                        "/foreign-redirect.js" => { status=302; extra=format!("Location: http://localhost:{port}/unfetched.js\r\n"); String::new() },
                        "/module-order" => r#"
                            <script type=module src="/standalone.js" onload="order+='L'"></script>
                            <script>var order='A'; document.addEventListener('DOMContentLoaded',function(){order+='D';});</script>
                            <script defer src="/classic-deferred.js"></script>
                            <script type=MODULE src="/standalone.js" onload="order+='R'"></script>
                            <script type=module src="/other.js"></script>
                        "#.into(),
                        "/standalone.js" => {
                            mime = "text/javascript;charset=windows-1252";
                            r#"var localName='é';
                            if (this !== undefined || document.currentScript !== null ||
                                document.readyState !== 'interactive') throw 'module context';
                            window.readLocal=function(){return localName;};
                            order+='M';"#.into()
                        },
                        "/classic-deferred.js" => {
                            mime = "text/javascript";
                            "if (!document.currentScript || typeof localName !== 'undefined') throw 'leak'; order+='C';".into()
                        },
                        "/other.js" => {
                            mime = "text/javascript";
                            "let localName='second'; if(window.readLocal()===localName)throw 'scope'; order+='B';".into()
                        },
                        "/module-errors" => r#"
                            <script>var order='';</script>
                            <script type=module src="/graph.js" onerror="order+='E'" onload="order+='L'"></script>
                            <script type=module src="/graph.js" onerror="order+='E'" onload="order+='L'"></script>
                            <script type=module src="/next.js"></script>
                        "#.into(),
                        "/graph.js" => {
                            mime = "text/javascript";
                            "order+='bad'; import './dependency.js';".into()
                        },
                        "/next.js" => { mime="text/javascript"; "order+='N';".into() },
                        "/module-denials" => format!(r#"
                            <script type=module>throw 'inline';</script>
                            <script async type=module src="/never-async.js"></script>
                            <script type=module src="http://localhost:{port}/never-foreign.js"></script>
                            <script type=module src="/foreign-redirect.js"></script>
                            <script type=module src="/bad.js"></script>
                            <script type=module integrity="sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=" src="/integrity-mismatch.js"></script>
                        "#),
                        "/module-csp" => {
                            extra="Content-Security-Policy: script-src 'none'\r\n".into();
                            "<script type=module src=/never-csp.js></script>".into()
                        },
                        "/module.js" => { mime = "text/javascript"; "var moduleLocal=3;".to_owned() },
                        "/bad.js" => "<html>This is not JavaScript</html>".to_owned(),
                        "/no-type.js" => { mime=""; "var missingType=1;".to_owned() },
                        "/csp" => { extra="Content-Security-Policy: script-src 'self'\r\n".into(); "<script src=/ok.js></script><script>blocked()</script>".into() },
                        "/csp-nonce" => { extra="Content-Security-Policy: script-src 'nonce-One' 'strict-dynamic' 'self' 'unsafe-inline'\r\n".into(); "<script nonce=One src=/redirect.js></script><script nonce=Wrong src=/unfetched.js></script><script nonce=One>var nonceOkay=1;</script><script>blocked()</script>".into() },
                        "/csp-intersection" => { extra="Content-Security-Policy: script-src 'nonce-One'\r\nContent-Security-Policy: script-src 'none'\r\n".into(); "<script nonce=One src=/unfetched.js></script><script nonce=One>blocked()</script>".into() },
                        "/csp-base" => { extra="Content-Security-Policy: script-src 'nonce-One'\r\n".into(); "<head><meta http-equiv=Content-Security-Policy content=\"base-uri 'none'\"><base href=/unapproved/><script nonce=One src=ok.js></script></head>".into() },
                        "/csp-duplicate" => { extra="Content-Security-Policy: script-src 'nonce-One' 'strict-dynamic'\r\n".into(); "<script nonce=One nonce=Two src=/unfetched.js></script><script nonce=One src=/unfetched.js SRC=/ok.js></script><script nonce=One x='&lt;SCRIPT' src=/unfetched.js></script>".into() },
                        "/csp-sandbox" => { extra="Content-Security-Policy: sandbox allow-scripts; script-src * 'unsafe-inline'\r\n".into(); "<script src=/unfetched.js></script><script>blocked()</script><noscript><img src=/unfetched.ppm></noscript>".into() },
                        "/report" => { extra="Content-Security-Policy-Report-Only: script-src 'none'\r\n".into(); "<script src=/ok.js></script>".into() },
                        "/post?kept=1" | "/post-result" => "<title>Form result</title><link rel=stylesheet href=/post-style.css><img src=/post-image.ppm><script src=/ok.js></script><p>Result</p>".into(),
                        "/settings" => "<title>Load settings</title><link rel=stylesheet href=/post-style.css><img src=/post-image.ppm><input type=image src=/post-image.ppm><script src=/ok.js></script><noscript><img src=/post-image.ppm></noscript>".into(),
                        "/post-303" => { status=303; extra="Location: /post-result#%66inished\r\n".into(); String::new() },
                        "/post-307" => { status=307; extra="Location: /post?kept=1\r\n".into(); String::new() },
                        "/post-style.css" => { mime="text/css"; "p{color:#123456}".into() },
                        "/staged" => "<title>Staged page</title><img src=/held.ppm><link rel=stylesheet href=/post-style.css><script src=/ok.js></script><p>Visible before its image</p>".into(),
                        "/fresh" => "<title>Fresh page</title><p>Replacement</p>".into(),
                        "/empty-fragment-start" => { status=302; extra="Location: /empty-fragment-next#\r\n".into(); String::new() },
                        "/empty-fragment-next" => { status=302; extra="Location: /fresh\r\n".into(); String::new() },
                        "/script-nav-redirect" => { status=302; extra="Location: /fresh\r\n".into(); String::new() },
                        "/script-nav-cross" => { status=302; extra=format!("Location: http://localhost:{port}/fresh\r\n"); String::new() },
                        "/post-csp-cross" => { status=303; extra=format!("Location: http://127.0.0.1:{port}/post-result\r\n"); String::new() },
                        "/referrer-redirect" => { status=302; extra="Location: /referrer-final\r\nReferrer-Policy: unsafe-url\r\n".into(); String::new() },
                        "/referrer-discard" => { status=302; extra="Location: /fresh\r\nReferrer-Policy: no-referrer\r\n".into(); String::new() },
                        "/parser-live-referrer" => r#"
                            <meta id=earlier name=referrer content=always>
                            <script>
                                var denials = 0;
                                function reject(error) { if (error instanceof TypeError) denials++; }
                                fetch('/original').catch(reject);
                                document.getElementById('earlier').content = 'never';
                                fetch('/changed');
                                Promise.resolve().then(function() { fetch('/microtask'); });
                            </script>
                            <script>fetch('/same-token');</script>
                            <meta id=later name=referrer content=always>
                            <script>
                                fetch('/new-token').catch(reject);
                                document.getElementById('later').getAttributeNode('content').value = 'no-referrer';
                                document.addEventListener('readystatechange', function() {
                                    if (document.readyState === 'interactive') fetch('/interactive');
                                });
                            </script>
                        "#.into(),
                        "/parser-referrer" => {
                            extra = "Referrer-Policy: no-referrer\r\n".into();
                            r#"<script>
                                var denials = 0;
                                function reject(error) { if (error instanceof TypeError) denials++; }
                                fetch('/initial-header');
                                document.addEventListener('readystatechange', function() {
                                    if (document.readyState === 'interactive') fetch('/after-parse').catch(reject);
                                });
                            </script>
                            <meta name=referrer content=always>
                            <script>fetch('/relaxed').catch(reject);</script>
                            <template><meta name=referrer content=no-referrer></template>
                            <script>fetch('/template').catch(reject);</script>
                            <meta name=REFERRER content=NeVeR>
                            <script src="/missing-script" onerror="fetch('/under-error')"></script>
                            <meta name=referrer content=default>
                            <meta name=referrer content=" no-referrer">
                            <meta name=referrer content=''>
                            <script>fetch('/before-interactive').catch(reject);</script>
                            <table><script>fetch('/before-fostered-meta').catch(reject);</script>
                            <meta name=referrer content=never>
                            <tr><td>Cell</td></tr></table>
                            <script>fetch('/after-fostered-meta');</script>
                            <meta name=referrer content=default>"#.into()
                        },
                        "/missing-script" => { status=404; mime="application/javascript"; String::new() },
                        "/referrer-final" => { extra="Referrer-Policy: same-origin, strict-origin\r\nReferrer-Policy: no-referrer, future-token\r\n".into(); "<title>Final referrer policy</title>".into() },
                        "/repeat-resources" => format!("<link rel=stylesheet href=/post-style.css><style>p{{color:#abcdef}}</style><link rel=stylesheet href='./post-style.css#again'><p id=result>Repeat</p>{}{}<img src='/post-image.ppm#after-many-references'><script src=/ok.js></script><script src=/ok.js></script>", "<img src=/post-image.ppm>".repeat(40), "<img src=/unsupported.gif>".repeat(60)),
                        "/unsupported.gif" => { mime="image/gif"; "GIF89a-not-an-implemented-format".into() },
                        "/post-image.ppm" | "/post-image-2.ppm" | "/post-image-3.ppm" | "/image-csp-forbidden.ppm" | "/held.ppm" => { mime="image/x-portable-pixmap"; "P3\n1 1\n255\n255 0 0\n".into() },
                        "/many-images" => (0..96).map(|i| format!("<img src=/many-icon-{i}.ppm>")).collect::<String>(),
                        _ if path.starts_with("/many-icon-") => { mime="image/x-portable-pixmap"; "P3\n1 1\n255\n255 0 0\n".into() },
                        _ => panic!("Unexpected resource request {path}"),
                    };
                    let content_type = if mime.is_empty() {
                        String::new()
                    } else {
                        format!("Content-Type: {mime}\r\n")
                    };
                    let response = format!("HTTP/1.1 {status} Test\r\n{content_type}{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    let _ = stream.write_all(response.as_bytes());
                }
            });
            let location =
                navigation::address(&format!("http://127.0.0.1:{port}/page"), &Location::home())
                    .unwrap();
            Self {
                location,
                requests,
                image_gate,
                stop,
                thread: Some(thread),
            }
        }
        fn load(&self, path: &str, mode: http::FetchMode, enabled: bool) -> Loaded {
            let location = navigation::resolve(path, &self.location).unwrap();
            load(
                &location,
                &AtomicBool::new(false),
                &|_| {},
                &trust::Store::unconfigured(),
                mode,
                enabled,
            )
            .unwrap()
        }
    }
    impl Drop for Site {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
            if let Err(failure) = thread.join() {
                if !std::thread::panicking() {
                    std::panic::resume_unwind(failure);
                }
            }
        }
        }
    }

    #[test]
    fn document_referrer_policy_belongs_to_the_final_response() {
        use crate::http::script_referrer::Policy;

        let site = Site::new();
        let loaded = site.load("/referrer-redirect", http::FetchMode::Normal, true);
        assert!(loaded.document_redirected);
        assert_eq!(loaded.location.url.as_ref().unwrap().path, "/referrer-final");
        assert_eq!(loaded.document.response_referrer_policy, Some(Policy::NoReferrer));

        let fresh = site.load("/referrer-discard", http::FetchMode::Normal, true);
        assert!(fresh.document_redirected);
        assert_eq!(fresh.location.url.as_ref().unwrap().path, "/fresh");
        assert_eq!(fresh.document.response_referrer_policy, None);
        assert_eq!(html::parse("<title>Local parser</title>").response_referrer_policy, None);
    }

    #[test]
    fn document_referrer_policy_follows_parser_startup_callbacks() {
        use crate::http::script_referrer::Policy;

        let site = Site::new();
        let mut loaded = site.load("/parser-referrer", http::FetchMode::Normal, true);
        assert_eq!(loaded.document.response_referrer_policy, Some(Policy::NoReferrer));
        assert_eq!(loaded.document.meta_referrer_policy.map(html::MetaReferrerPolicy::policy),
            Some(Policy::StrictOriginWhenCrossOrigin));
        let mut page = crate::scripting::Page::new();
        page.set_location(&loaded.location);
        page.set_resource_base(&loaded.base);
        let mut forms = crate::forms::Forms::new(&loaded.document);
        let result = page.start(&mut loaded.document, &mut forms, &loaded.scripts);
        assert_eq!(result.errors, 0, "{}", page.report());

        let paths: Vec<_> = std::iter::from_fn(|| page.take_native_request())
            .map(|request| request.target.path.clone()).collect();
        assert_eq!(paths, ["/initial-header", "/under-error", "/after-fostered-meta"]);
        let result = page.console_eval(&mut loaded.document, &mut forms, "if(denials!==5) throw denials;");
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(loaded.document.meta_referrer_policy.map(html::MetaReferrerPolicy::policy),
            Some(Policy::StrictOriginWhenCrossOrigin));
    }

    #[test]
    fn document_referrer_policy_preserves_parser_active_writes_until_new_declarations() {
        use crate::http::script_referrer::Policy;
        let site = Site::new();
        let mut loaded = site.load("/parser-live-referrer", http::FetchMode::Normal, true);
        let mut page = crate::scripting::Page::new();
        page.set_location(&loaded.location);
        page.set_resource_base(&loaded.base);
        let mut forms = crate::forms::Forms::new(&loaded.document);
        let result = page.start(&mut loaded.document, &mut forms, &loaded.scripts);
        assert_eq!(result.errors, 0, "{}", page.report());
        let paths: Vec<_> = std::iter::from_fn(|| page.take_native_request())
            .map(|request| request.target.path.clone()).collect();
        assert_eq!(paths, ["/changed", "/microtask", "/same-token", "/interactive"]);
        assert_eq!(loaded.document.meta_referrer_policy,
            Some(html::MetaReferrerPolicy::Changed(Policy::NoReferrer)));
        let result = page.console_eval(&mut loaded.document, &mut forms, "if(denials!==2) throw denials;");
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn image_csp_path_applies_only_before_redirect() {
        let mut site = Site::new();
        let port = site.location.url.as_ref().unwrap().port;
        site.location = navigation::address(&format!("http://localhost:{port}/page"), &Location::home()).unwrap();
        let loaded = site.load("/image-csp-path-redirect", http::FetchMode::Normal, true);
        let paths = site.requests.lock().unwrap().iter()
            .map(|request| request.split_whitespace().nth(1).unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["/image-csp-path-redirect", "/assets/entry.ppm", "/other/actual.ppm"],
            "events={:?}", loaded.events);
        assert_eq!(loaded.images.len(), 1, "events={:?}", loaded.events);
    }

    #[test]
    fn image_csp_public_asset_decodes_once_and_rechecks_before_sharing_pixels() {
        let site = Site::new();
        let loaded = site.load("/image-csp-cdn", http::FetchMode::Normal, true);
        assert_eq!(loaded.images.len(), 2, "{:?}", loaded.events);
        for id in ["first", "second", "marked", "private"] {
            let node = (0..loaded.document.nodes.len())
                .find(|node| loaded.document.attr(*node, "id") == Some(id)).unwrap();
            assert_eq!(loaded.images.contains_key(&node), matches!(id, "first" | "second"), "{id}");
        }
        let requests = site.requests.lock().unwrap();
        for path in ["/public.ppm", "/post-image.ppm"] {
            assert_eq!(requests.iter().filter(|line| line.split_whitespace().nth(1) == Some(path)).count(), 1);
        }
    }

    #[test]
    fn coep_credentialless_public_image_profile_retains_response_and_require_corp_guards() {
        let site = Site::new();
        let loaded = site.load("/image-coep-public-credentialless", http::FetchMode::Normal, true);
        let public = (0..loaded.document.nodes.len())
            .find(|node| loaded.document.attr(*node, "id") == Some("public")).unwrap();
        let private = (0..loaded.document.nodes.len())
            .find(|node| loaded.document.attr(*node, "id") == Some("private")).unwrap();
        assert!(loaded.images.contains_key(&public), "events={:?}", loaded.events);
        assert!(!loaded.images.contains_key(&private), "private response must stay refused");
        let requests = site.requests.lock().unwrap();
        let paths: Vec<_> = requests.iter()
            .map(|request| request.split_whitespace().nth(1).unwrap()).collect();
        assert_eq!(paths.len(), 3, "{paths:?}");
        assert_eq!(paths[0], "/image-coep-public-credentialless");
        assert!(paths.contains(&"/public.ppm"), "{paths:?}");
        assert!(paths.contains(&"/post-image.ppm"), "{paths:?}");
        for request in requests.iter().filter(|request| request.starts_with("GET /public.ppm")) {
            assert!(!request.to_ascii_lowercase().contains("cookie:"));
        }
        drop(requests);

        let site = Site::new();
        let loaded = site.load("/image-coep-public-require-corp", http::FetchMode::Normal, true);
        assert!(loaded.images.is_empty(), "require-corp must keep foreign images without CORP blocked");
        let requests = site.requests.lock().unwrap();
        let paths: Vec<_> = requests.iter()
            .map(|request| request.split_whitespace().nth(1).unwrap()).collect();
        assert_eq!(paths.len(), 3, "{paths:?}");
        assert!(paths.contains(&"/public.ppm") && paths.contains(&"/post-image.ppm"), "{paths:?}");
        for request in requests.iter().skip(1) {
            assert!(!request.to_ascii_lowercase().contains("cookie:"));
        }
    }

    #[test]
    fn image_csp_blocks_before_prefetch_cache_reuse_and_redirect_hops() {
        for (path, count) in [("/image-csp-none", 0), ("/image-csp-default", 0), ("/image-csp-meta", 1), ("/image-csp-redirect", 0), ("/image-csp-allow", 4), ("/image-csp-report", 1)] {
            let site = Site::new();
            let loaded = site.load(path, http::FetchMode::Normal, true);
            assert_eq!(loaded.images.len(), count, "{path}: {:?}", loaded.events);
            let requests = site.requests.lock().unwrap();
            let paths: Vec<_> = requests.iter().map(|request| request.split_ascii_whitespace().nth(1).unwrap()).collect();
            assert!(!paths.iter().any(|path| path.ends_with("/image-csp-forbidden.ppm")), "{path}: {paths:?}");
            if path == "/image-csp-meta" {
                assert_eq!(paths, [path, "/post-image.ppm"]);
                let early = loaded.document.nodes.iter().enumerate().find(|(node, _)| loaded.document.attr(*node, "id") == Some("early")).unwrap().0;
                assert!(loaded.images.contains_key(&early));
            }
            if path == "/image-csp-allow" {
                assert_eq!(paths.len(), 4); // One actual fetch per URL, repeated ref reuses pixels.
                for expected in ["/post-image.ppm", "/post-image-2.ppm", "/post-image-3.ppm"] { assert_eq!(paths.iter().filter(|&&path| path == expected).count(), 1); }
            }
            if matches!(path, "/image-csp-none" | "/image-csp-default") { assert_eq!(paths, [path]); }
            if path == "/image-csp-redirect" {
                assert_eq!(paths, [path, "/image-csp-hop"]);
                assert!(loaded.events.iter().any(|line| line.contains("img-src/default-src blocked")), "{:?}", loaded.events);
            }
        }
    }

    #[test]
    fn classic_script_gzip_framing_does_not_consume_retained_source_bytes() {
        let site = Site::new();
        let location = navigation::resolve("/script-source-remainder", &site.location).unwrap();
        for (retained_source, expected) in [(5, ["12;", "0;"]), (4, ["12;", "1"])] {
            let mut capacity = crate::javascript::limits::REGRESSION_CAPACITIES;
            capacity.source_bytes = 32;
            capacity.retained_source = retained_source;
            let loaded = load_with_options(&location, &AtomicBool::new(false), &|_| {},
                &trust::Store::unconfigured(), http::FetchMode::Normal, LoadOptions {
                    script_capacity: capacity, ..LoadOptions::default()
                }).unwrap();
            assert_eq!(loaded.scripts.iter().map(|s| s.source.as_str()).collect::<Vec<_>>(),
                expected, "{:?}", loaded.events);
            assert_eq!(loaded.skipped, 1);
        }
    }

    #[test]
    fn loader_fixture_waits_for_fragmented_requests_and_ignores_cancelled_connections() {
        let site = Site::new();
        let url = site.location.url.as_ref().expect("loopback fixture URL");
        let address = format!("{}:{}", url.host, url.port);
        drop(std::net::TcpStream::connect(&address).unwrap());
        let mut client = std::net::TcpStream::connect(&address).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        client.write_all(b"GET /fre").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        client.write_all(b"sh HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 Test\r\n"), "{response}");
        assert!(response.contains("Fresh page"), "{response}");
        assert_eq!(site.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn stylesheet_rejected_complete_bodies_exhaust_the_real_page_budget_before_next_contact() {
        let own=Site::new();let foreign=Site::new();let folder=Folder::new();
        let mime=navigation::resolve("/stylesheet-budget-mime",&own.location).unwrap();
        let corp=navigation::resolve("/stylesheet-budget-corp",&foreign.location).unwrap();
        let good=navigation::resolve("/stylesheet-budget-good",&own.location).unwrap();
        let page=folder.page(&format!("<link rel=stylesheet href='{}'><link rel=stylesheet href='{}'><link rel=stylesheet href='{}'><div id=budget>Original budget target</div>",mime.display(),corp.display(),good.display()));
        let mut loaded=local(&page).unwrap();
        // Select the real HTTP subresource path over the parsed original page.
        // Precharge the normal page budget instead of allocating 256MiB in a test.
        loaded.location=own.location.clone();loaded.base=own.location.clone();loaded.events.clear();
        let cancel=AtomicBool::new(false);let trust=trust::Store::unconfigured();let pool=http::Pool::new(&cancel,&trust);
        let mut stats=LoadStats::new(Instant::now());let normal_budget=stats.remaining_bytes();stats.network_bytes=normal_budget-120;
        let options=LoadOptions::default();
        load_critical_resources(&mut loaded,&mut stats,&cancel,&|_|{},&pool,http::FetchMode::Normal,options.script_capacity,options.stylesheet_limits,options.parser_async_scripts).unwrap();
        assert_eq!(stats.network_bytes,normal_budget);assert_eq!(stats.remaining_bytes(),0);assert!(loaded.styles.is_empty());
        let paths=|site:&Site|site.requests.lock().unwrap().iter().map(|request|request.split_ascii_whitespace().nth(1).unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(paths(&own),["/stylesheet-budget-mime"]);assert_eq!(paths(&foreign),["/stylesheet-budget-corp"]);
        assert!(loaded.events.iter().any(|event|event.contains("Content-Type")),"{:?}",loaded.events);
        assert!(loaded.events.iter().any(|event|event.contains("Cross-Origin-Resource-Policy")),"{:?}",loaded.events);
        assert!(loaded.events.iter().any(|event|event.contains("Page resource download budget is full")),"{:?}",loaded.events);
    }

    #[test]
    fn stylesheet_cors_cache_keeps_anonymous_and_credentialed_authorizations_separate() {
        let site = Site::new();
        let loaded = site.load("/stylesheet-cors-modes", http::FetchMode::FullReload, true);
        let node = |id| (0..loaded.document.nodes.len())
            .find(|&node| loaded.document.attr(node, "id") == Some(id)).unwrap();
        assert_eq!(loaded.styles[&node("anonymous")], "#target{display:block;width:153px}");
        assert!(!loaded.styles.contains_key(&node("include")));
        assert!(loaded.events.iter().any(|event| event.contains("CORS wildcard")));
        let requests = site.requests.lock().unwrap();
        assert_eq!(requests.iter().filter(|request| request.starts_with("GET /shared-cors.css ")).count(), 2);
    }

    #[test]
    fn stylesheet_integrity_does_not_reuse_unverified_css_or_accept_a_tainted_redirect() {
        let site = Site::new();
        let loaded = site.load("/stylesheet-integrity-page", http::FetchMode::FullReload, true);
        let node = |id| (0..loaded.document.nodes.len())
            .find(|&node| loaded.document.attr(node, "id") == Some(id)).unwrap();
        assert_eq!(loaded.styles[&node("plain")], "#target{width:137px}");
        assert_eq!(loaded.styles[&node("verified")], "#target{width:137px}");
        for id in ["bad", "opaque"] {
            assert!(!loaded.styles.contains_key(&node(id)));
            assert!(!loaded.style_bases.contains_key(&node(id)));
        }
        assert!(loaded.events.iter().any(|event| event.contains("Subresource Integrity digest did not match")));
        assert!(loaded.events.iter().any(|event| event.contains("Subresource Integrity requires an eligible response.")));
        let requests = site.requests.lock().unwrap();
        assert!(requests.iter().any(|request| request.starts_with("GET /integrity-origin-return.css ")));
    }

    #[test]
    fn classic_script_integrity_uses_uncompressed_bytes_and_preserves_parser_order() {
        let site = Site::new();
        let loaded = site.load("/integrity-page", http::FetchMode::Normal, true);
        let sources: Vec<_> = loaded.scripts.iter().map(|script| script.source.as_str()).collect();
        assert_eq!(sources, ["0;", "var external=2;", "1;"], "{:?}", loaded.events);
        assert_eq!(loaded.skipped, 1);
        assert!(loaded.events.iter().any(|event| event.contains("Subresource Integrity digest did not match")));
    }

    #[test]
    fn standalone_modules_are_deferred_isolated_utf8_and_evaluated_once() {
        let site = Site::new();
        let mut loaded = site.load("/module-order", http::FetchMode::Normal, true);
        assert_eq!(loaded.scripts.len(), 5, "{:?}", loaded.events);
        assert_eq!(site.requests.lock().unwrap().iter()
            .filter(|request| request.starts_with("GET /standalone.js ")).count(), 1);
        let mut page = crate::scripting::Page::new();
        page.set_location(&loaded.location);
        page.set_resource_base(&loaded.base);
        let mut forms = crate::forms::Forms::new(&loaded.document);
        let outcome = page.start(&mut loaded.document, &mut forms, &loaded.scripts);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let result = page.console_eval(&mut loaded.document, &mut forms,
            "if(order!=='AMLCRBD' || window.readLocal()!=='é' || typeof localName!=='undefined')throw order;");
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn standalone_modules_reuse_failed_parse_without_classic_fallback() {
        let site = Site::new();
        let mut loaded = site.load("/module-errors", http::FetchMode::Normal, true);
        let mut page = crate::scripting::Page::new();
        page.set_location(&loaded.location);
        page.set_resource_base(&loaded.base);
        let mut forms = crate::forms::Forms::new(&loaded.document);
        let run = page.start(&mut loaded.document, &mut forms, &loaded.scripts);
        assert_eq!(run.errors, 1, "{}", page.report());
        let result = page.console_eval(&mut loaded.document, &mut forms, "if (order !== 'EEN') throw order;");
        assert_eq!(result.errors, 0, "{}", page.report());
        let requests = site.requests.lock().unwrap();
        let paths: Vec<_> = requests.iter().map(|r| r.split_whitespace().nth(1).unwrap()).collect();
        assert_eq!(paths, ["/module-errors", "/graph.js", "/next.js"]);
    }

    #[test]
    fn standalone_modules_apply_origin_mime_integrity_csp_and_source_limits() {
        let site = Site::new();
        for path in ["/module-denials", "/module-csp"] {
            let loaded = site.load(path, http::FetchMode::Normal, true);
            assert!(loaded.scripts.is_empty(), "{:?}", loaded.events);
        }
        let requests = site.requests.lock().unwrap();
        let paths: Vec<_> = requests.iter().map(|r| r.split_whitespace().nth(1).unwrap()).collect();
        assert_eq!(paths, ["/module-denials", "/foreign-redirect.js", "/bad.js", "/integrity-mismatch.js", "/module-csp"]);
        assert_eq!(decode_module(b"\xef\xbb\xbfabc", 3, &|| Ok(())).unwrap(), "abc");
        assert!(decode_module(b"\xff\xfea\0", 16, &|| Ok(())).is_err());
        assert!(decode_module(b"abcd", 3, &|| Ok(())).is_err());
        assert!(decode_module(b"x", 3, &|| Err("cancelled".into())).is_err());
    }

    #[test]
    fn repeated_disposition_does_not_force_a_document_download() {
        let site = Site::new();
        let loaded = site.load("/document-disposition-conflict", http::FetchMode::Normal, true);
        assert_eq!(loaded.document.title, "Ordinary document");
    }

    #[test]
    fn invalid_disposition_does_not_force_a_document_download() {
        let site = Site::new();
        let loaded = site.load("/document-disposition-duplicate-parameter", http::FetchMode::Normal, true);
        assert_eq!(loaded.document.title, "Valid document despite invalid disposition");
    }

    #[test]
    fn document_mime_uses_last_valid_content_type_field() {
        let site = Site::new();
        let plain = site.load("/document-html-then-text", http::FetchMode::Normal, true);
        assert_eq!(plain.document.content_type, "text/plain");
        assert!(plain.scripts.is_empty());
        let html = site.load("/document-text-then-html", http::FetchMode::Normal, true);
        assert_eq!(html.document.content_type, "text/html");
        assert_eq!(html.scripts.iter().map(|script| script.source.as_str()).collect::<Vec<_>>(), ["var html=2;"]);
    }

    #[test]
    fn navigation_nosniff_headerless_markup_is_inert() {
        let site = Site::new();
        let legacy = site.load("/headerless-legacy-page", http::FetchMode::Normal, true);
        assert_eq!(legacy.document.content_type, "text/html");
        assert_eq!(legacy.scripts.iter().map(|script| script.source.as_str()).collect::<Vec<_>>(), ["var legacy=1;"]);
        let guarded = site.load("/headerless-nosniff-page", http::FetchMode::Normal, true);
        assert_eq!(guarded.document.content_type, "text/plain");
        assert!(guarded.scripts.is_empty(), "events={:?}", guarded.events);
        assert!(guarded.raw.contains("<script>var blocked=1;</script>"));
        let typed = site.load("/typed-nosniff-page", http::FetchMode::Normal, true);
        assert_eq!(typed.document.content_type, "text/html");
        assert_eq!(typed.scripts.iter().map(|script| script.source.as_str()).collect::<Vec<_>>(), ["var typed=1;"]);
        let plain = site.load("/plain-nosniff-page", http::FetchMode::Normal, true);
        assert_eq!(plain.document.content_type, "text/plain");
        assert!(plain.scripts.is_empty());
        let future = site.load("/future-nosniff-page", http::FetchMode::Normal, true);
        assert_eq!(future.document.content_type, "text/html");
        assert_eq!(future.scripts.iter().map(|script| script.source.as_str()).collect::<Vec<_>>(), ["var future=1;"]);
        let invalid = site.load("/invalid-nosniff-page", http::FetchMode::Normal, true);
        assert_eq!(invalid.document.content_type, "text/plain");
        assert!(invalid.scripts.is_empty());
    }

    #[test]
    fn script_mime_uses_last_valid_content_type_field() {
        let site = Site::new();
        let loaded = site.load("/mime-conflicts", http::FetchMode::Normal, true);
        assert_eq!(loaded.scripts.iter().map(|s| s.source.as_str()).collect::<Vec<_>>(), ["var last=2;"]);
    }

    #[test]
    fn classic_script_headerless_legacy_requires_absent_nosniff() {
        let site = Site::new();
        let loaded = site.load("/legacy-script-page", http::FetchMode::Normal, true);
        assert_eq!(loaded.scripts.iter().map(|script| script.source.as_str()).collect::<Vec<_>>(),
            ["var legacy=1;", "var typed=1;", "var future=1;"], "events={:?}", loaded.events);
    }

    #[test]
    fn parser_classic_script_csp_path_applies_only_before_redirect() {
        let mut site = Site::new();
        let port = site.location.url.as_ref().unwrap().port;
        site.location = navigation::address(&format!("http://localhost:{port}/page"), &Location::home()).unwrap();
        let loaded = site.load("/csp-script-path-redirect", http::FetchMode::Normal, true);
        let paths = site.requests.lock().unwrap().iter()
            .map(|request| request.split_whitespace().nth(1).unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["/csp-script-path-redirect", "/assets/entry.js", "/other/actual.js"],
            "events={:?}", loaded.events);
        assert_eq!(loaded.scripts.iter().map(|script| script.source.as_str()).collect::<Vec<_>>(),
            ["var redirected=1;"], "events={:?}", loaded.events);
    }

    #[test]
    fn script_network_loading_enforces_mime_origin_integrity_csp_and_full_reload() {
        let site = Site::new();
        let loaded = site.load("/page", http::FetchMode::FullReload, true);
        assert_eq!(
            loaded
                .scripts
                .iter()
                .map(|s| s.source.as_str())
                .collect::<Vec<_>>(),
            ["var a=1;", "var external=2;", "var external=2;", "var missingType=1;", "var moduleLocal=3;"]
        );
        let requests = site.requests.lock().unwrap().clone();
        assert_eq!(
            requests
                .iter()
                .map(|r| r.split_whitespace().nth(1).unwrap())
                .collect::<Vec<_>>(),
            [
                "/page",
                "/ok.js",
                "/redirect.js",
                "/last.js",
                "/bad.js",
                "/no-type.js",
                "/foreign-redirect.js",
                "/integrity-mismatch.js",
                "/module.js"
            ]
        );
        assert!(requests
            .iter()
            .all(|r| r.contains("\r\nCache-Control: no-cache\r\n")
                && r.contains("\r\nPragma: no-cache\r\n")));
        assert!(loaded.events.iter().any(|e| e.contains("Content-Type")));
        let before = site.requests.lock().unwrap().len();
        let blocked = site.load("/csp", http::FetchMode::Normal, true);
        assert!(blocked.scripting_blocked.is_none());
        assert_eq!(blocked.scripts.len(), 1);
        assert!(blocked
            .events
            .iter()
            .any(|event| event.contains("Content Security Policy blocked")));
        assert_eq!(site.requests.lock().unwrap().len(), before + 2);
        let before = site.requests.lock().unwrap().len();
        let nonce = site.load("/csp-nonce", http::FetchMode::Normal, true);
        assert_eq!(nonce.scripts.len(), 2);
        assert_eq!(site.requests.lock().unwrap().len(), before + 3);
        let before = site.requests.lock().unwrap().len();
        let intersection = site.load("/csp-intersection", http::FetchMode::Normal, true);
        assert!(intersection.scripts.is_empty());
        assert!(intersection.scripting_blocked.is_none());
        assert_eq!(site.requests.lock().unwrap().len(), before + 1);
        let before = site.requests.lock().unwrap().len();
        let off = site.load("/page", http::FetchMode::Normal, false);
        assert!(off.scripting_blocked.is_some() && off.scripts.is_empty());
        assert_eq!(site.requests.lock().unwrap().len(), before + 1);
        let report = site.load("/report", http::FetchMode::Normal, true);
        assert!(report.scripting_blocked.is_none());
        assert_eq!(report.scripts.len(), 1);
    }

    #[test]
    fn cached_stylesheet_redirect_rechecks_each_hop_with_its_own_policy() {
        let mut site = Site::new();
        let port = site.location.url.as_ref().unwrap().port;
        site.location = navigation::address(&format!("http://localhost:{port}/page"), &Location::home()).unwrap();
        let loaded = site.load("/csp-style-path-reuse", http::FetchMode::Normal, true);
        let paths = site.requests.lock().unwrap().iter()
            .map(|request| request.split_whitespace().nth(1).unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["/csp-style-path-reuse", "/assets/style-entry.css", "/other/style-actual.css"],
            "events={:?}", loaded.events);
        assert_eq!(loaded.style_bases.len(), 2, "events={:?}", loaded.events);
    }

    #[test]
    fn stylesheet_csp_path_applies_only_before_redirect() {
        let mut site = Site::new();
        let port = site.location.url.as_ref().unwrap().port;
        site.location = navigation::address(&format!("http://localhost:{port}/page"), &Location::home()).unwrap();
        let loaded = site.load("/csp-style-path-redirect", http::FetchMode::Normal, true);
        let paths = site.requests.lock().unwrap().iter()
            .map(|request| request.split_whitespace().nth(1).unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["/csp-style-path-redirect", "/assets/style-entry.css", "/other/style-actual.css"],
            "events={:?}", loaded.events);
        assert_eq!(loaded.style_bases.len(), 1, "events={:?}", loaded.events);
    }

    #[test]
    fn font_csp_path_applies_only_before_redirect() {
        let mut site = Site::new();
        let port = site.location.url.as_ref().unwrap().port;
        site.location = navigation::address(&format!("http://localhost:{port}/page"), &Location::home()).unwrap();
        let loaded = site.load("/font-csp-path-redirect", http::FetchMode::Normal, true);
        let paths = site.requests.lock().unwrap().iter()
            .map(|request| request.split_whitespace().nth(1).unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["/font-csp-path-redirect", "/assets/font-entry.ttf", "/other/font-actual.ttf"],
            "events={:?}", loaded.events);
        assert_eq!(loaded.fonts.len(), 1, "events={:?}", loaded.events);
        assert!(loaded.fonts.resolve(&["Target".into()], 400, false, 'A').is_some());
    }

    #[test]
    fn font_network_loading_uses_redirected_stylesheet_base_and_origin_policy() {
        let site = Site::new();
        let loaded = site.load("/font-page", http::FetchMode::FullReload, true);
        assert_eq!(loaded.style_bases.len(), 2, "each reused external owner keeps its final base");
        for (&node, base) in &loaded.style_bases {
            assert!(loaded.styles.contains_key(&node));
            assert_eq!(base.url.as_ref().unwrap().path, "/assets/font.css");
            assert!(base.path.is_none() && base.root.is_none());
        }
        assert_eq!(loaded.fonts.len(), 2);
        assert!(loaded
            .fonts
            .resolve(&["Page".into()], 400, false, 'A')
            .is_some());
        assert!(loaded
            .events
            .iter()
            .any(|event| event.contains("cross-origin font loading/CORS is not implemented")));
        let requests = site.requests.lock().unwrap().clone();
        assert_eq!(
            requests
                .iter()
                .map(|request| request.split_whitespace().nth(1).unwrap())
                .collect::<Vec<_>>(),
            [
                "/font-page",
                "/font-redirect.css",
                "/assets/font.css",
                "/assets/page-font.ttf"
            ]
        );
        assert!(requests
            .iter()
            .all(|request| request.contains("\r\nCache-Control: no-cache\r\n")));
        let before = requests.len();
        let blocked = site.load("/font-blocked", http::FetchMode::Normal, true);
        assert_eq!(blocked.fonts.len(), 0);
        assert_eq!(site.requests.lock().unwrap().len(), before + 3);
        assert!(blocked
            .events
            .iter()
            .any(|event| event.contains("font-src/default-src blocked")));
    }

    #[test]
    fn font_mime_uses_last_valid_content_type_field() {
        let site = Site::new();
        let valid = site.load("/font-mime-valid", http::FetchMode::Normal, true);
        assert_eq!(valid.fonts.len(), 1, "final font/ttf should admit the real font bytes");
        let invalid = site.load("/font-mime-invalid", http::FetchMode::Normal, true);
        assert_eq!(invalid.fonts.len(), 0, "final text/html must not pass the font MIME guard");
        assert!(invalid.events.iter().any(|event| event.contains("unsupported media type text/html")));
        let malformed = site.load("/font-mime-malformed", http::FetchMode::Normal, true);
        assert_eq!(malformed.fonts.len(), 0, "malformed MIME must remain refused");
    }

    #[test]
    fn standalone_images_use_existing_pixels_without_a_second_request() {
        let site = Site::new();
        let loaded = site.load("/post-image.ppm", http::FetchMode::Normal, true);
        assert_eq!(loaded.images.len(), 1);
        assert_eq!(loaded.document.content_type, "image/x-portable-pixmap");
        assert_eq!(loaded.images.values().next().unwrap().pixels, [0xffff0000]);
        assert!(loaded.document.title.contains("post-image.ppm"));
        assert!(loaded
            .events
            .iter()
            .any(|event| event.contains("IMAGE DOCUMENT: decoded 1 x 1")));
        let paths: Vec<String> = site
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|request| request.split_whitespace().nth(1).unwrap().to_owned())
            .collect();
        assert_eq!(paths, ["/post-image.ppm"]);
        let (plan, responsive) = image_plan(&loaded.document, true, Default::default(), &mut Vec::new());
        assert!(plan.is_empty() && responsive.is_empty());
        let folder = Folder::new();
        let path = folder.file("pixel.ppm", "P3\n2 1\n255\n255 0 0 0 255 0\n");
        let local = local(&navigation::explicit(&path).unwrap()).unwrap();
        assert_eq!(local.images.values().next().unwrap().width, 2);
        assert_eq!(local.document.content_type, "image/x-portable-pixmap");
        assert!(local.scripts.is_empty());
        // An image document's text never enters the HTML/script execution path.
        let path = folder.file("invalid.svg", "<script>document.title='injected'</script>");
        let disabled = local_with_options(
            &navigation::explicit(&path).unwrap(),
            LoadOptions {
                images: false,
                ..LoadOptions::default()
            },
        )
        .unwrap();
        assert!(disabled.images.is_empty() && disabled.scripts.is_empty());
        assert!(disabled.raw.contains("display is disabled"));
        assert_ne!(disabled.document.title, "injected");
        assert_eq!(disabled.document.content_type, "image/svg+xml");
        let path = folder.file(
            "notes.txt",
            "<script>document.title='injected'</script>\nplain text",
        );
        let text = local_with_scripts(&navigation::explicit(&path).unwrap(), true).unwrap();
        assert_eq!(text.document.content_type, "text/plain");
        assert!(text.scripts.is_empty() && text.images.is_empty());
        assert!(text.raw.starts_with("<script>"));
    }

    #[test]
    fn script_document_redirects_check_origin_and_request_rules_before_fetch() {
        let site = Site::new();
        let options = |script: bool, rules: &[&str]| LoadOptions {
            javascript: false,
            images: false,
            script_origin: script.then(|| site.location.url.clone().unwrap()),
            blocking: Arc::new(crate::blocking::Policy::new(&crate::blocking::Config {
                enabled: true,
                builtins: false,
                rules: rules.iter().map(|rule| (*rule).to_owned()).collect(),
            })),
            ..LoadOptions::default()
        };
        let load_path = |reference: &str, options| {
            load_with_options(
                &navigation::resolve(reference, &site.location).unwrap(),
                &AtomicBool::new(false),
                &|_| {},
                &trust::Store::unconfigured(),
                http::FetchMode::Normal,
                options,
            )
        };
        let take_paths = || {
            std::mem::take(&mut *site.requests.lock().unwrap())
                .iter()
                .map(|r| r.split_whitespace().nth(1).unwrap().to_owned())
                .collect::<Vec<_>>()
        };

        let loaded = load_path("/script-nav-redirect", options(true, &[])).unwrap();
        assert_eq!(loaded.document.title, "Fresh page");
        assert_eq!(take_paths(), ["/script-nav-redirect", "/fresh"]);

        let error = load_path("/script-nav-cross", options(true, &[]))
            .err()
            .expect("the cross-origin redirected destination must be blocked");
        assert!(error.contains("Cross-origin script navigation"), "{error}");
        assert_eq!(take_paths(), ["/script-nav-cross"]);

        let origin = site.location.url.as_ref().unwrap();
        let cross = format!("http://localhost:{}/fresh", origin.port);
        let error = load_path(&cross, options(true, &[]))
            .err()
            .expect("the initial destination must also keep the origin");
        assert!(error.contains("Cross-origin script navigation"), "{error}");
        assert!(take_paths().is_empty());

        let error = load_path("/fresh", options(true, &["path:/fresh"]))
            .err()
            .expect("initial script navigation must honor request rules");
        assert!(error.contains("Blocked by request rule"), "{error}");
        assert!(take_paths().is_empty());
        let error = load_path("/script-nav-redirect", options(true, &["path:/fresh"]))
            .err()
            .expect("redirected script navigation must honor request rules");
        assert!(error.contains("Blocked by request rule"), "{error}");
        assert_eq!(take_paths(), ["/script-nav-redirect"]);

        // The same endpoint remains reachable through an ordinary user
        // document navigation, including its cross-origin redirect.
        let loaded = load_path("/script-nav-cross", options(false, &["path:/fresh"])).unwrap();
        assert_eq!(loaded.document.title, "Fresh page");
        assert_eq!(loaded.location.url.unwrap().host, "localhost");
        assert_eq!(take_paths(), ["/script-nav-cross", "/fresh"]);
    }

    #[test]
    fn request_rules_stop_initial_and_redirected_subresources_before_network_work() {
        let site = Site::new();
        let options = |rules: &[&str]| LoadOptions {
            blocking: Arc::new(crate::blocking::Policy::new(&crate::blocking::Config {
                enabled: true,
                builtins: false,
                rules: rules.iter().map(|rule| (*rule).to_owned()).collect(),
            })),
            ..LoadOptions::default()
        };
        let load_path = |path: &str, options| {
            load_with_options(
                &navigation::resolve(path, &site.location).unwrap(),
                &AtomicBool::new(false),
                &|_| {},
                &trust::Store::unconfigured(),
                http::FetchMode::Normal,
                options,
            )
            .unwrap()
        };
        let paths = || {
            site.requests
                .lock()
                .unwrap()
                .iter()
                .map(|r| r.split_whitespace().nth(1).unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        // The top-level document stays reachable, even when a host rule blocks
        // all of its automatic resources. No blocked resource uses an attempt.
        let loaded = load_path("/settings", options(&["127.0.0.1"]));
        assert_eq!(paths(), ["/settings"]);
        assert!(loaded.images.is_empty() && loaded.styles.is_empty() && loaded.scripts.is_empty());
        assert!(loaded
            .events
            .iter()
            .any(|event| event.contains("Blocked by request rule")));
        site.requests.lock().unwrap().clear();
        let loaded = load_path("/settings", options(&["path:/", "@@path:/ok.js"]));
        assert_eq!(paths(), ["/settings", "/ok.js"]);
        assert_eq!(loaded.scripts.len(), 1);
        assert!(loaded.images.is_empty());
        site.requests.lock().unwrap().clear();
        let loaded = load_path("/font-page", options(&["path:/assets/font.css"]));
        assert_eq!(paths(), ["/font-page", "/font-redirect.css"]);
        assert!(loaded.styles.is_empty() && loaded.fonts.len() == 0);
        assert!(loaded
            .events
            .iter()
            .any(|event| event.contains("path:/assets/font.css")));
        site.requests.lock().unwrap().clear();
        let loaded = load_path("/font-page", options(&["path:/assets/page-font.ttf"]));
        assert_eq!(
            paths(),
            ["/font-page", "/font-redirect.css", "/assets/font.css"]
        );
        assert_eq!(loaded.fonts.len(), 0);
        assert!(loaded
            .events
            .iter()
            .any(|event| event.contains("path:/assets/page-font.ttf")));
        // Disable the policy and the same image/script/CSS now load normally.
        site.requests.lock().unwrap().clear();
        let loaded = load_path("/settings", LoadOptions::default());
        assert_eq!(loaded.images.len(), 2);
        assert_eq!(loaded.scripts.len(), 1);
        assert!(paths().contains(&"/post-image.ppm".to_owned()));
    }

    #[test]
    fn image_and_script_preferences_skip_network_work_independently() {
        let site = Site::new();
        let location = navigation::resolve("/settings", &site.location).unwrap();
        for javascript in [false, true] {
            for images in [false, true] {
                site.requests.lock().unwrap().clear();
                let loaded = load_with_options(
                    &location,
                    &AtomicBool::new(false),
                    &|_| {},
                    &trust::Store::unconfigured(),
                    http::FetchMode::FullReload,
                    LoadOptions {
                        javascript,
                        images,
                        ..LoadOptions::default()
                    },
                )
                .unwrap();
                let requests = site.requests.lock().unwrap().clone();
                let paths: Vec<_> = requests
                    .iter()
                    .map(|request| request.split_whitespace().nth(1).unwrap())
                    .collect();
                assert_eq!(
                    paths.iter().filter(|path| **path == "/ok.js").count(),
                    usize::from(javascript)
                );
                assert_eq!(
                    paths
                        .iter()
                        .filter(|path| **path == "/post-image.ppm")
                        .count(),
                    usize::from(images)
                );
                assert_eq!(loaded.styles.len(), 1);
                assert_eq!(loaded.scripts.len(), usize::from(javascript));
                assert_eq!(
                    loaded.images.len(),
                    if images {
                        if javascript {
                            2
                        } else {
                            3
                        }
                    } else {
                        0
                    }
                );
                assert!(requests
                    .iter()
                    .all(|request| request.contains("\r\nCache-Control: no-cache\r\n")));
                assert_eq!(
                    loaded
                        .events
                        .iter()
                        .any(|event| event.starts_with("Images disabled by user:")),
                    !images
                );
            }
        }
    }

    #[test]
    fn disabled_images_do_not_read_or_decode_local_images() {
        let folder = Folder::new();
        folder.file("bad.ppm", "not an image");
        let location = folder.page(
            "<img src=bad.ppm><input type=image src=missing.ppm><script>var stillRuns=1;</script>",
        );
        let off = local_with_options(
            &location,
            LoadOptions {
                javascript: true,
                images: false,
                ..LoadOptions::default()
            },
        )
        .unwrap();
        assert!(off.images.is_empty());
        assert_eq!(off.scripts.len(), 1);
        assert_eq!(off.skipped, 2);
        assert!(!off.events.iter().any(|event| event.starts_with("IMAGE ")));
        assert!(off
            .events
            .iter()
            .any(|event| event.contains("1 resource attempts")));
        let on = local_with_options(&location, LoadOptions::default()).unwrap();
        assert!(on.images.is_empty());
        assert!(on
            .events
            .iter()
            .any(|event| event.starts_with("IMAGE bad.ppm:")));
    }

    #[test]
    fn repeated_assets_share_one_attempt_and_decode_but_reload_fetches_again() {
        let site = Site::new();
        for mode in [
            http::FetchMode::Normal,
            http::FetchMode::Normal,
            http::FetchMode::FullReload,
        ] {
            site.requests.lock().unwrap().clear();
            let loaded = site.load("/repeat-resources", mode, true);
            let requests = site.requests.lock().unwrap().clone();
            let paths: Vec<_> = requests
                .iter()
                .map(|request| request.split_whitespace().nth(1).unwrap())
                .collect();
            assert_eq!(paths.len(), 6);
            assert_eq!(&paths[..2], ["/repeat-resources", "/post-style.css"]);
            assert_eq!(&paths[2..4], ["/ok.js", "/ok.js"]);
            assert!(paths[4..].contains(&"/post-image.ppm"));
            assert!(paths[4..].contains(&"/unsupported.gif"));
            assert_eq!(loaded.styles.len(), 2);
            assert_eq!(loaded.images.len(), 41);
            assert_eq!(loaded.scripts.len(), 2);
            assert_eq!(loaded.skipped, 60);
            let first = loaded.images.values().next().unwrap();
            assert!(loaded
                .images
                .values()
                .all(|image| Arc::ptr_eq(first, image)));
            let styles = crate::css::compute(&loaded.document, &loaded.styles);
            let result = loaded.document.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { id, .. } if id.as_deref() == Some("result"))).unwrap();
            assert_eq!(styles[result].color, 0x123456);
            assert!(loaded
                .events
                .iter()
                .any(|event| event.contains("100 reused references (59 earlier failures)")));
            assert!(!loaded
                .events
                .iter()
                .any(|event| event.contains("Resource attempt limit reached")));
            assert!(loaded
                .events
                .iter()
                .any(|event| event.contains("resource messages omitted")));
            assert!(loaded.events.len() < 128);
            if mode == http::FetchMode::FullReload {
                assert!(requests.iter().all(|request| request
                    .contains("\r\nCache-Control: no-cache\r\n")
                    && request.contains("\r\nPragma: no-cache\r\n")));
            } else {
                assert!(requests
                    .iter()
                    .all(|request| !request.contains("Cache-Control:")));
            }
        }
    }

    #[test]
    fn csp_base_nonceability_and_sandbox_are_checked_before_script_fetch() {
        let site = Site::new();
        let base = site.load("/csp-base", http::FetchMode::Normal, true);
        assert_eq!(base.scripts.len(), 1);
        assert_eq!(base.base.display(), base.location.display());
        assert!(base
            .events
            .iter()
            .any(|event| event.contains("base-uri blocked")));
        assert_eq!(site.requests.lock().unwrap().len(), 2);

        let duplicate = site.load("/csp-duplicate", http::FetchMode::Normal, true);
        assert!(duplicate.scripts.is_empty());
        assert_eq!(site.requests.lock().unwrap().len(), 3);

        let sandbox = site.load("/csp-sandbox", http::FetchMode::Normal, true);
        assert!(sandbox.scripts.is_empty());
        assert!(sandbox.images.is_empty());
        assert!(sandbox.scripting_blocked.is_none());
        assert!(sandbox.events.iter().any(|event| event.contains("sandbox")));
        assert_eq!(site.requests.lock().unwrap().len(), 4);
    }

    #[test]
    fn an_empty_redirect_fragment_replaces_and_then_inherits_without_reaching_the_wire() {
        let site = Site::new();
        let initial = navigation::resolve("/empty-fragment-start#original", &site.location).unwrap();
        let loaded = load(
            &initial,
            &AtomicBool::new(false),
            &|_| {},
            &trust::Store::unconfigured(),
            http::FetchMode::FullReload,
            true,
        ).unwrap();
        assert_eq!(loaded.location, navigation::resolve("/fresh#", &site.location).unwrap());
        assert_eq!(loaded.location.fragment.as_deref(), Some(""));
        assert!(loaded.location.display().ends_with("/fresh#"));
        let requests = site.requests.lock().unwrap();
        let targets: Vec<_> = requests.iter().map(|request| request.lines().next().unwrap()).collect();
        assert_eq!(targets, ["GET /empty-fragment-start HTTP/1.1", "GET /empty-fragment-next HTTP/1.1", "GET /fresh HTTP/1.1"]);
    }

    #[test]
    fn form_action_path_admits_same_authority_redirected_result() {
        let mut site = Site::new();
        let port = site.location.url.as_ref().unwrap().port;
        site.location = navigation::address(&format!("http://localhost:{port}/page"), &Location::home()).unwrap();
        let mut policy = csp::PolicySet::new(&site.location);
        policy.add_header(&format!("form-action http://localhost:{port}/post-303 http://localhost:{port}/post-csp-cross"));
        let origin = site.location.url.clone();
        let request = http::Request::FormPost {
            encoding: http::FormPostEncoding::UrlEncoded,
            body: b"field=value".to_vec(),
            origin: origin.clone(),
        };
        let target = navigation::resolve("/post-303", &site.location).unwrap();
        policy.allows_form_action(&target).unwrap();
        let policy = Arc::new(policy);
        let options = || LoadOptions {
            form_policy: Some(policy.clone()),
            script_origin: origin.clone(), cookie_origin: origin.clone(),
            javascript: false, images: false,
            ..LoadOptions::default()
        };
        let loaded = load_request_with_options(
            &target, &request, &AtomicBool::new(false), &|_| {},
            &trust::Store::unconfigured(), http::FetchMode::Normal,
            options(),
        );
        let paths = site.requests.lock().unwrap().iter()
            .map(|request| request.split_whitespace().nth(1).unwrap().to_owned())
            .collect::<Vec<_>>();
        let loaded = loaded.unwrap_or_else(|error| panic!("{error}; paths={paths:?}"));
        assert_eq!(loaded.document.title, "Form result");
        assert!(paths.starts_with(&["/post-303".into(), "/post-result".into()]), "{paths:?}");

        site.requests.lock().unwrap().clear();
        let refused = navigation::resolve("/post-result", &site.location).unwrap();
        let error = load_request_with_options(
            &refused, &request, &AtomicBool::new(false), &|_| {},
            &trust::Store::unconfigured(), http::FetchMode::Normal, options(),
        ).err().expect("initial form path must be refused");
        assert!(error.contains("form-action"), "{error}");
        assert!(site.requests.lock().unwrap().is_empty(), "initial path must fail before contact");

        let cross = navigation::resolve("/post-csp-cross", &site.location).unwrap();
        let error = load_request_with_options(
            &cross, &request, &AtomicBool::new(false), &|_| {},
            &trust::Store::unconfigured(), http::FetchMode::Normal, options(),
        ).err().expect("redirected authority must be refused");
        assert!(error.contains("Cross-origin") || error.contains("form-action"), "{error}");
        let paths = site.requests.lock().unwrap().iter()
            .map(|request| request.split_whitespace().nth(1).unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["/post-csp-cross"], "redirected authority must fail before contact");
    }

    #[test]
    fn post_document_metadata_tracks_redirects_while_assets_always_use_get() {
        let site = Site::new();
        let request = http::Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: b"1=private-token&12=++++Proceed++++".to_vec(),
            origin: site.location.url.clone(),
        };
        for (path, final_post, expected_document_count) in [
            ("/post?kept=1", true, 1),
            ("/post-303", false, 2),
            ("/post-307", true, 2),
        ] {
            site.requests.lock().unwrap().clear();
            let loaded = load_request(
                &navigation::resolve(path, &site.location).unwrap(),
                &request,
                &AtomicBool::new(false),
                &|_| {},
                &trust::Store::unconfigured(),
                http::FetchMode::FullReload,
                true,
            )
            .unwrap();
            assert_eq!(loaded.request.is_post(), final_post);
            if let http::Request::FormPost { body, origin, .. } = &loaded.request {
                assert_eq!(body, b"1=private-token&12=++++Proceed++++");
                assert!(origin
                    .as_ref()
                    .unwrap()
                    .same_origin(site.location.url.as_ref().unwrap()));
            }
            assert_eq!(loaded.document.title, "Form result");
            assert_eq!(
                (
                    loaded.styles.len(),
                    loaded.images.len(),
                    loaded.scripts.len()
                ),
                (1, 1, 1)
            );
            assert!(!loaded
                .events
                .iter()
                .any(|line| line.contains("private-token")));
            let requests = site.requests.lock().unwrap();
            assert_eq!(requests.len(), expected_document_count + 3);
            assert!(requests[0].starts_with(&format!("POST {path} HTTP/1.1\r\n")));
            assert!(requests[0].ends_with("1=private-token&12=++++Proceed++++"));
            if expected_document_count == 2 {
                if final_post {
                    assert!(requests[1].starts_with("POST /post?kept=1 HTTP/1.1\r\n"));
                    assert!(requests[1].ends_with("1=private-token&12=++++Proceed++++"));
                } else {
                    assert!(requests[1].starts_with("GET /post-result HTTP/1.1\r\n"));
                    assert!(requests[1].ends_with("\r\n\r\n"));
                    assert_eq!(loaded.location.fragment.as_deref(), Some("%66inished"));
                    assert!(loaded.location.display().ends_with("/post-result#%66inished"));
                }
            }
            for asset in &requests[expected_document_count..] {
                assert!(asset.starts_with("GET ") && asset.ends_with("\r\n\r\n"));
                assert!(
                    !asset.contains("\r\nOrigin:")
                        && !asset.contains("\r\nContent-Type:")
                        && !asset.contains("\r\nContent-Length:")
                );
            }
            assert!(requests
                .iter()
                .all(|r| r.contains("\r\nCache-Control: no-cache\r\n")
                    && r.contains("\r\nPragma: no-cache\r\n")));
        }
    }

    #[test]
    fn local_post_rejects_and_get_wrapper_keeps_local_documents_available() {
        let folder = Folder::new();
        let page = folder.page("<title>Local</title><p>Read me</p>");
        let request = http::Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: b"field=value".to_vec(),
            origin: None,
        };
        for location in [&page, &Location::home()] {
            let error = load_request(
                location,
                &request,
                &AtomicBool::new(false),
                &|_| {},
                &trust::Store::unconfigured(),
                http::FetchMode::Normal,
                true,
            )
            .err()
            .unwrap();
            assert!(error.contains("POST") && error.contains("local-file"));
        }
        let loaded = local(&page).unwrap();
        assert!(!loaded.request.is_post());
        assert_eq!(loaded.document.title, "Local");
    }

    #[test]
    fn worker_delivers_the_explicit_post_payload_and_final_document_method() {
        let site = Site::new();
        let worker = Worker::new(Arc::new(|| {}), Arc::new(trust::Store::unconfigured())).unwrap();
        worker.submit_request(
            7,
            navigation::resolve("/post?kept=1", &site.location).unwrap(),
            http::FetchMode::Normal,
            false,
            http::Request::FormPost {
                encoding: crate::http::FormPostEncoding::UrlEncoded,
                body: b"name=worker".to_vec(),
                origin: None,
            },
        );
        let started = Instant::now();
        let mut loaded = None;
        loop {
            let poll = worker.poll();
            if let Some((id, document)) = poll.document {
                assert_eq!(id, 7);
                assert!(loaded.is_none());
                loaded = Some(document);
            }
            if let Some(completion) = poll.completed {
                assert_eq!(completion.id, 7);
                completion.result.unwrap();
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(2));
        }
        let loaded = loaded.unwrap();
        assert!(loaded.request.is_post());
        assert!(loaded.scripts.is_empty());
        let requests = site.requests.lock().unwrap();
        assert!(
            requests[0].starts_with("POST /post?kept=1 HTTP/1.1\r\n")
                && requests[0].ends_with("name=worker")
        );
        assert_eq!(requests.len(), 3); // document, CSS and image; scripting disabled.
    }

    #[test]
    fn worker_delivers_styled_document_before_a_blocked_image() {
        let site = Site::new();
        let worker = Worker::new(Arc::new(|| {}), Arc::new(trust::Store::unconfigured())).unwrap();
        worker.submit(
            1,
            navigation::resolve("/staged", &site.location).unwrap(),
            http::FetchMode::Normal,
            true,
        );
        let started = Instant::now();
        let mut document = loop {
            let poll = worker.poll();
            assert!(poll.images.is_none() && poll.completed.is_none());
            if let Some((id, document)) = poll.document {
                assert_eq!(id, 1);
                break document;
            }
            assert!(started.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(document.document.title, "Staged page");
        assert_eq!(document.styles.len(), 1);
        let prepared = document.stylesheet_cache.take().expect("worker prepared the staged stylesheet").into_cache();
        let cascade = css::compute_with_environment_and_properties_cached(
            &document.document, &document.styles, None, document.document.media_environment, Some(&prepared),
        );
        assert!(prepared.shares_rules(cascade.stylesheet_cache.as_ref().unwrap()));
        let paragraph = document.document.nodes.iter().position(|node| {
            matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "p")
        }).unwrap();
        assert_eq!(cascade.styles[paragraph].color, 0x123456);
        assert_eq!(document.scripts.len(), 1);
        assert!(document.images.is_empty());
        assert!(document
            .events
            .iter()
            .any(|line| line.starts_with("DISPLAY READY:")));
        while site.requests.lock().unwrap().len() < 4 {
            assert!(started.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(2));
        }
        let paths: Vec<String> = site
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.split_whitespace().nth(1).unwrap().to_owned())
            .collect();
        assert_eq!(paths, ["/staged", "/post-style.css", "/ok.js", "/held.ppm"]);
        let poll = worker.poll();
        assert!(poll.document.is_none() && poll.images.is_none() && poll.completed.is_none());
        site.image_gate.store(true, Ordering::Relaxed);
        let mut images = 0;
        loop {
            let poll = worker.poll();
            assert!(
                poll.document.is_none(),
                "document must only be delivered once"
            );
            if let Some((id, update)) = poll.images {
                assert_eq!(id, 1);
                images += update.images.len();
                assert_eq!(update.skipped, 0);
            }
            if let Some(completion) = poll.completed {
                assert_eq!(completion.id, 1);
                let end = completion.result.unwrap();
                assert_eq!(end.skipped, 0);
                assert!(end
                    .events
                    .iter()
                    .any(|line| line.starts_with("LOAD TIMING:")));
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(images, 1);
    }

    #[test]
    fn worker_replacement_loads_before_cancelled_work_returns() {
        use std::sync::mpsc;
        let site = Site::new();
        let worker = Worker::new(Arc::new(|| {}), Arc::new(trust::Store::unconfigured())).unwrap();
        // Hold the first progress notification outside the mailbox lock.
        // This models a blocked loader without depending on OS DNS timing.
        let hold = |id| {
            let (entered, ready) = mpsc::channel();
            let (release, gate) = mpsc::channel::<()>();
            let gate = Mutex::new(gate);
            worker.set_wake(Arc::new(move || {
                let _ = entered.send(());
                let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(10));
            }));
            worker.submit(id, site.location.clone(), http::FetchMode::Normal, false);
            ready.recv_timeout(Duration::from_secs(3)).expect("loader did not start");
            let state = worker.shared.0.lock().unwrap();
            (release, Arc::downgrade(state.active.as_ref().unwrap()))
        };
        let (first, old) = hold(1);
        worker.cancel();
        let (second, newer) = hold(2);
        assert!(old.upgrade().unwrap().load(Ordering::Relaxed));
        first.send(()).unwrap();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !ready() {
                assert!(Instant::now() < deadline, "replacement or retirement stalled");
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        until(&|| old.upgrade().is_none());
        // Draining the old work must not clear its successor's active token.
        assert!(!newer.upgrade().unwrap().load(Ordering::Relaxed));
        worker.set_wake(Arc::new(|| {}));
        worker.submit(3, navigation::resolve("/fresh", &site.location).unwrap(),
            http::FetchMode::Normal, false);
        assert!(newer.upgrade().unwrap().load(Ordering::Relaxed));
        until(&|| worker.completed_document_ready_for_test(3));
        let poll = worker.poll();
        let (id, loaded) = poll.document.unwrap();
        assert_eq!(id, 3);
        assert_eq!(loaded.document.title, "Fresh page");
        assert_eq!(poll.completed.unwrap().id, 3);
        second.send(()).unwrap();
        until(&|| newer.upgrade().is_none());
        assert_eq!(worker.network_trace().unwrap().0, 3);
        let late = worker.poll();
        assert!(late.progress.is_none() && late.document.is_none() && late.completed.is_none()
            && late.images.is_none() && late.download.is_none());
        assert_eq!(site.requests.lock().unwrap().len(), 1);
        let retired = worker.retirement_probe();
        drop(worker);
        until(&retired);
    }

    #[test]
    fn worker_coalesces_late_polls_and_discards_replaced_image_deliveries() {
        let site = Site::new();
        let worker = Worker::new(Arc::new(|| {}), Arc::new(trust::Store::unconfigured())).unwrap();
        worker.submit(
            1,
            navigation::resolve("/repeat-resources", &site.location).unwrap(),
            http::FetchMode::Normal,
            true,
        );
        let started = Instant::now();
        while worker.shared.0.lock().unwrap().completed.is_none() {
            assert!(started.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(2));
        }
        let poll = worker.poll();
        let (id, document) = poll.document.unwrap();
        assert_eq!(id, 1);
        assert!(document.images.is_empty());
        assert_eq!(document.scripts.len(), 2);
        let (id, update) = poll.images.unwrap();
        assert_eq!(id, 1);
        assert_eq!(update.images.len(), 41);
        assert_eq!(update.skipped, 60);
        assert!(update.events.len() < 128);
        let first = update.images.values().next().unwrap();
        assert!(update
            .images
            .values()
            .all(|image| Arc::ptr_eq(first, image)));
        assert_eq!(poll.completed.unwrap().result.unwrap().skipped, 60);
        let poll = worker.poll();
        assert!(poll.document.is_none() && poll.images.is_none() && poll.completed.is_none());

        worker.submit(
            2,
            navigation::resolve("/staged", &site.location).unwrap(),
            http::FetchMode::Normal,
            true,
        );
        let started = Instant::now();
        loop {
            if let Some((id, document)) = worker.poll().document {
                assert_eq!(id, 2);
                assert_eq!(document.document.title, "Staged page");
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(2));
        }
        worker.submit(
            3,
            navigation::resolve("/fresh", &site.location).unwrap(),
            http::FetchMode::Normal,
            false,
        );
        site.image_gate.store(true, Ordering::Relaxed);
        let mut replacement = false;
        loop {
            let poll = worker.poll();
            assert!(
                poll.images.is_none(),
                "old image results must not reach the new document"
            );
            if let Some((id, document)) = poll.document {
                assert_eq!(id, 3);
                assert_eq!(document.document.title, "Fresh page");
                assert!(document.stylesheet_cache.is_none(), "replacement inherited the previous stylesheet");
                replacement = true;
            }
            if let Some(completion) = poll.completed {
                assert_eq!(completion.id, 3);
                completion.result.unwrap();
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(replacement);
    }

    #[test]
    fn text_decoding_respects_bom_headers_and_meta() {
        assert_eq!(
            decode_text(b"\xef\xbb\xbfhello", "text/html;charset=nope", true).unwrap(),
            "hello"
        );
        assert_eq!(
            decode_text(&[b'A', 0x80, 0xe9], "text/html; charset=windows-1252", true).unwrap(),
            "A€é"
        );
        assert!(decode_text(b"abc", "text/html;charset=shift_jis", true).is_err());
        assert!(decode_text(b"<meta charset=shift_jis>abc", "text/html", true).is_err());
        assert_eq!(
            decode_text(b"a\xff", "text/html;charset=utf-8", true).unwrap(),
            "a\u{fffd}"
        );
    }

    #[test]
    fn stylesheet_fragments_exceed_former_count_limits_under_source_admission() {
        let folder = Folder::new();
        let mut markup = String::new();
        for i in 0..300 {
            let name = format!("fragment-{i}.css");
            folder.file(&name, &format!("p{{color:#{:06x}}}", i));
            markup.push_str(&format!("<link rel=stylesheet href={name}>"));
        }
        markup.push_str("<p>fragments</p>");
        let loaded = local(&folder.page(&markup)).unwrap();
        assert_eq!(loaded.styles.len(), 300);
        assert_eq!(loaded.skipped, 0);
        // The bounded event report may omit late repeated resource messages.
        assert!(loaded.styles.values().any(|s| s.contains("#0000ff")));
        assert!(loaded.styles.values().any(|s| s.contains("#00012b")));
    }

    #[test]
    fn many_network_images_cross_both_former_batch_and_unique_limits() {
        let site = Site::new();
        let loaded = site.load("/many-images", http::FetchMode::Normal, true);
        assert_eq!(loaded.images.len(), 96);
        assert_eq!(loaded.skipped, 0, "{:?}", loaded.events);
        assert_eq!(site.requests.lock().unwrap().len(), 97);
        assert!(loaded.images.values().all(|bitmap| bitmap.pixels == [0xffff0000]));
    }

    #[test]
    fn image_reuse_metadata_eviction_does_not_discard_delivered_pixels() {
        let mut cache = HashMap::new();
        let mut payload = 0;
        let bitmap = Arc::new(Bitmap { width: 1, height: 1, pixels: vec![0xff123456] });
        let key = ResourceKey { kind: "IMAGE", address: ResourceAddress::Data([1; 32]) };
        let limit = 8 * std::mem::size_of::<(ResourceKey, ResourceOutcome)>();
        retain_image_outcome(&mut cache, &mut payload, key.clone(), ResourceOutcome::Image(bitmap.clone(), None), limit);
        assert_eq!(cache.len(), 1);
        assert_eq!(Arc::strong_count(&bitmap), 2);
        retain_image_outcome(&mut cache, &mut payload,
            ResourceKey { kind: "IMAGE", address: ResourceAddress::Data([2; 32]) },
            ResourceOutcome::Failed("x".repeat(limit + 1)), limit);
        assert!(cache.is_empty());
        assert_eq!(payload, 0);
        assert_eq!(Arc::strong_count(&bitmap), 1);
        assert_eq!(bitmap.pixels, [0xff123456]);
    }

    #[test]
    fn resource_attempt_counter_does_not_cap_content_and_keeps_checked_arithmetic() {
        let mut stats = LoadStats::new(Instant::now());
        stats.attempts = 9000;
        stats.begin_attempt(false).unwrap();
        assert_eq!(stats.attempts, 9001);
        stats.attempts = usize::MAX;
        assert!(stats.begin_attempt(false).unwrap_err().contains("counter overflow"));
        // Time and bytes are independent; higher counts do not disable either.
        stats.attempts = 0;
        stats.started = Instant::now() - Duration::from_secs(46);
        assert!(stats.begin_attempt(true).unwrap_err().contains("45 seconds"));
        stats.network_bytes = 256 * 1024 * 1024;
        assert_eq!(stats.remaining_bytes(), 0);
    }

    #[test]
    fn same_origin_crossorigin_scripts_load_but_refuse_cleartext_origin_changes() {
        let site = Site::new();
        let loaded = site.load("/cors-page", http::FetchMode::Normal, true);
        assert_eq!(loaded.scripts.len(), 3);
        assert!(loaded.scripts.iter().all(|s| s.source == "var external=2;"));
        let paths: Vec<_> = site.requests.lock().unwrap().iter()
            .map(|r| r.split_whitespace().nth(1).unwrap().to_owned()).collect();
        assert_eq!(paths, ["/cors-page", "/ok.js", "/redirect.js", "/last.js",
            "/ok.js", "/bad.js", "/foreign-redirect.js", "/integrity-mismatch.js"]);
        assert!(loaded.events.iter().any(|e| e.contains("HTTP origin changes")));
        assert!(loaded.events.iter().any(|e| e.contains("Content-Type")));
        assert!(loaded.events.iter().any(|e| e.contains("Subresource Integrity")));
        assert!(!paths.iter().any(|p| p == "/unfetched.js"));
        site.requests.lock().unwrap().clear();
        let blocked = site.load("/cors-blocked", http::FetchMode::Normal, true);
        assert!(blocked.scripts.is_empty());
        assert_eq!(site.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn parser_scripts_exceed_old_count_with_real_page_execution_and_owned_list_storage() {
        let folder=Folder::new();
        let mut markup=String::from("<html><head></head><body><script>var hits=0;</script>");
        markup.push_str(&"<script>hits++;</script>".repeat(6000));markup.push_str("<script>document.title=String(hits);</script></body></html>");
        let loaded=local(&folder.page(&markup)).unwrap();
        assert_eq!(loaded.scripts.len(),6002);assert_eq!(loaded.skipped,0,"{:?}",loaded.events);
        assert!(loaded.scripts.windows(2).all(|scripts|scripts[0].node<scripts[1].node));
        let mut doc=loaded.document;let mut forms=crate::forms::Forms::new(&doc);let mut page=crate::scripting::Page::new();
        let result=page.start(&mut doc,&mut forms,&loaded.scripts);assert_eq!(result.errors,0,"{}",page.report());assert_eq!(doc.title,"6000");
    }

    #[test]
    fn parser_inline_script_exception_reports_before_its_microtasks_and_keeps_external_details_private() {
        let folder = Folder::new();
        folder.file("external.js", "trace += 'X'; throw new Error('external failure');");
        let location = folder.page(r#"
<script>
var marker = new TypeError('inline failure'), trace = '', reports = 0;
window.addEventListener('error', function(event) {
    reports++;
    if (!event.isTrusted || event.error !== marker || event.message !== 'TypeError: inline failure'
        || document.currentScript !== document.getElementById('failing')) throw 'wrong report';
    trace += 'E';
    event.preventDefault();
});
</script>
<script id=failing>
trace += 'S';
queueMicrotask(function() { trace += 'M'; });
throw marker;
</script>
<script src=external.js></script>
<script>document.title = trace + ' ' + reports;</script>
"#);
        let mut loaded = local(&location).unwrap();
        assert_eq!(loaded.scripts.len(), 4, "{:?}", loaded.events);
        let [setup, failing, external, tail] = loaded.scripts.as_mut_slice() else {
            panic!("expected all four classic sources");
        };
        use crate::javascript::ClassicErrorVisibility::{DiagnosticOnly, Report};
        assert_eq!(setup.label.error_visibility(), Report);
        assert_eq!(failing.label.error_visibility(), Report);
        assert_eq!(tail.label.error_visibility(), Report);
        assert_eq!(external.label.error_visibility(), DiagnosticOnly);
        // Reusing an inline diagnostic label must not confer its provenance.
        external.label = failing.label.as_str().to_owned().into();

        let mut doc = loaded.document;
        let mut forms = crate::forms::Forms::new(&doc);
        let mut page = crate::scripting::Page::new();
        page.set_location(&location);
        let outcome = page.start_with_policy(&mut doc, &mut forms, &loaded.scripts, &loaded.csp);
        assert_eq!(doc.title, "SEMX 1", "{}", page.report());
        assert_eq!(outcome.errors, 1, "{}", page.report());
        assert!(page.report().contains("Error: external failure"), "{}", page.report());
        assert!(!page.report().contains("TypeError: inline failure"), "{}", page.report());
        let outcome = page.console_eval(&mut doc, &mut forms, "if (document.currentScript !== null) throw 'stale script';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn document_classic_microtask_errors_keep_muting_across_callback_boundaries() {
        let folder = Folder::new();
        let location = folder.page(r#"
<script>
var trace = '', visible = new Error('visible'), secret = new Error('secret');
window.onerror = function(message, source, line, col, error) {
    if (source !== '') throw 'unexpected filename';
    // HTML restores the script element slot after running the classic,
    // including the checkpoint in its cleanup.
    var script = document.currentScript.id;
    if (message === 'Script error.' && line === 0 && col === 0 && error === null)
        trace += script === 'first-muted' ? 'M' : script === 'queued' ? 'M' : script === 'sync' ? 'm' : '?';
    else if (message === 'Error: visible' && line > 0 && col > 0 && error === visible
             && script === 'queued') trace += 'V';
    else throw 'wrong error visibility';
    return true;
};
</script>
<script id=first-muted>
function throwSecret() { throw secret; }
queueMicrotask(throwSecret);
</script>
<script id=queued>
queueMicrotask(function(){ trace += 'N'; throwSecret(); });
queueMicrotask(function(){ trace += 'S'; throw visible; });
queueMicrotask(function(){ document.title = trace + 'T'; });
</script>
<script id=sync>throwSecret();</script>
<script>document.title += ' ' + trace;</script>
"#);
        let mut loaded = local(&location).unwrap();
        assert_eq!(loaded.scripts.len(), 5, "{:?}", loaded.events);
        // The secure hop classifier is covered separately. Inject a trusted
        // loader outcome here to exercise the exact Page path.
        loaded.scripts[1].label.error_visibility = crate::javascript::ClassicErrorVisibility::Muted;
        let mut doc = loaded.document;
        let mut forms = crate::forms::Forms::new(&doc);
        let mut page = crate::scripting::Page::new();
        page.set_location(&location);
        let outcome = page.start_with_policy(&mut doc, &mut forms, &loaded.scripts, &loaded.csp);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "MNMSVT MNMSVm", "{}", page.report());
        let outcome = page.console_eval(&mut doc, &mut forms,
            "if (document.currentScript !== null) throw 'stale classic script';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn document_classic_microtask_error_keeps_uncanceled_diagnostics_and_continues_fifo() {
        let folder = Folder::new();
        let location = folder.page(r#"
<body>
<script>
var reports = 0;
var frame = document.createElement('iframe');
frame.hidden = true;
document.body.appendChild(frame);
var child = frame.contentWindow, childMethod = child.Range.prototype.deleteContents;
var childTypeError = false;
try { childMethod.call({}); } catch (error) { childTypeError = error instanceof child.TypeError; }
if (!childTypeError) throw 'wrong child exception realm';
window.addEventListener('error', function(event) {
    reports++;
    if (event.isTrusted && event.cancelable && event.error === 'original') document.title += 'report ';
});
queueMicrotask(function(){ throw 'original'; });
queueMicrotask(Function("throw 'unclassified';"));
queueMicrotask(function(){ childMethod.call({}); });
queueMicrotask(function(){ document.title += 'tail ' + reports; });
</script>
"#);
        let loaded = local(&location).unwrap();
        let mut doc = loaded.document;
        let mut forms = crate::forms::Forms::new(&doc);
        let mut page = crate::scripting::Page::new();
        // Hidden initial-blank frames require a committed web origin.
        let committed = crate::navigation::address("https://classic-errors.test/", &location).unwrap();
        page.set_location(&committed);
        let outcome = page.start_with_policy(&mut doc, &mut forms, &loaded.scripts, &loaded.csp);
        assert_eq!(outcome.errors, 3, "{}", page.report());
        assert_eq!(doc.title, "report tail 1", "{}", page.report());
        assert!(page.report().contains("Microtask callback error: Uncaught exception: original"), "{}", page.report());
        assert!(page.report().contains("Microtask callback error: Uncaught exception: unclassified"), "{}", page.report());
        assert!(page.report().contains("Microtask callback error: Native method called with an incompatible receiver."), "{}", page.report());
    }

    #[test]
    fn document_report_error_delivers_synchronous_native_error_and_checks_web_idl_inputs() {
        let folder = Folder::new();
        let location = folder.page(r#"
<script>
var thrown = new Error('original'), integer = BigInt('1'.repeat(600)), trace = '', refusals = 0;
var object = {toString: function() { throw 'must not convert'; }};
var descriptor = Object.getOwnPropertyDescriptor(window, 'reportError');
if (window.reportError !== reportError || reportError.length !== 1 || reportError.name !== 'reportError'
    || !descriptor.enumerable || !descriptor.writable || !descriptor.configurable) throw 'incorrect binding';
window.addEventListener('error', function(event) {
    if (!(event instanceof ErrorEvent) || event.target !== window || !event.isTrusted || !event.cancelable
        || event.filename !== '' || event.lineno !== 0 || event.colno !== 0) throw 'incorrect event';
    if (event.error === thrown && event.message === 'Error: original') trace += 'E';
    else if (event.error === object) trace += 'O';
    else if (event.error === integer && event.message === '1'.repeat(512)) trace += 'B';
    else if (event.error === undefined) trace += 'U';
    else throw 'incorrect error identity';
    event.preventDefault();
});
if (reportError(thrown) !== undefined || trace !== 'E') throw 'report is synchronous and returns undefined';
window.reportError(object);
reportError(integer);
reportError.call(null, undefined);
try { reportError(); } catch (error) { if (error instanceof TypeError) refusals++; }
try { reportError.call({}, thrown); } catch (error) { if (error instanceof TypeError) refusals++; }
try { new reportError(thrown); } catch (error) { if (error instanceof TypeError) refusals++; }
document.title = trace + refusals;
</script>
"#);
        let loaded = local(&location).unwrap();
        let mut doc = loaded.document;
        let mut forms = crate::forms::Forms::new(&doc);
        let mut page = crate::scripting::Page::new();
        page.set_location(&location);
        let outcome = page.start_with_policy(&mut doc, &mut forms, &loaded.scripts, &loaded.csp);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "EOBU3", "{}", page.report());
    }

    #[test]
    fn document_report_error_tracks_muted_resumptions_and_restores_outer_context() {
        let folder = Folder::new();
        let location = folder.page(r#"
<script>
var visible = new Error('visible'), secret = new Error('secret'), trace = '', carried;
function visibleHelper(value) { reportError(value); }
function* publicGenerator(value) { yield 0; visibleHelper(value); }
async function publicAsync(value) { await 0; visibleHelper(value); }
window.onerror = function(message, filename, line, column, error) {
    if (message === 'Script error.' && filename === '' && line === 0 && column === 0 && error === null)
        trace += 'M';
    else if (error === visible && message === 'Error: visible') trace += 'V';
    else throw 'exposed original fault';
    return true;
};
</script>
<script>
function concealed() {
    visibleHelper(secret);
    carried = publicGenerator(secret);
    publicAsync(secret);
}
function mutedAdvance(generator) { generator.next(); }
function* suspended() { yield 0; visibleHelper(secret); }
async function resumed() { await 0; visibleHelper(secret); }
</script>
<script>
reportError(visible);
concealed();
var generator = suspended();
generator.next();
generator.next();
carried.next();
carried.next();
var advanced = publicGenerator(secret);
mutedAdvance(advanced);
advanced.next();
try { eval("reportError(secret); throw 'opaque';"); } catch (error) {
    if (error !== 'opaque') throw error;
}
reportError(visible);
resumed();
queueMicrotask(function() { reportError(visible); });
</script>
<script>document.title = trace;</script>
"#);
        let mut loaded = local(&location).unwrap();
        assert_eq!(loaded.scripts.len(), 4, "{:?}", loaded.events);
        loaded.scripts[1].label.error_visibility = crate::javascript::ClassicErrorVisibility::Muted;
        let mut doc = loaded.document;
        let mut forms = crate::forms::Forms::new(&doc);
        let mut page = crate::scripting::Page::new();
        page.set_location(&location);
        let outcome = page.start_with_policy(&mut doc, &mut forms, &loaded.scripts, &loaded.csp);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "VMMMMMVMMV", "{}", page.report());
    }

    #[test]
    fn document_report_error_stays_conservative_across_a_child_realm_and_guards_recursion() {
        let folder = Folder::new();
        let location = folder.page(r#"
<body>
<script>
var trace = '', before = new Error('before'), nested = new Error('nested'), last = new Error('last');
var child = document.createElement('iframe');
child.hidden = true;
document.body.appendChild(child);
var invoke = child.contentWindow.Function('callback', 'value', 'callback(value);');
window.addEventListener('error', function(event) {
    if (event.error === before) {
        trace += 'first ';
        reportError(nested);
        event.preventDefault();
    } else if (event.error === null && event.message === 'Script error.') {
        trace += 'redacted ';
        event.preventDefault();
    } else if (event.error === last) trace += 'last ';
    else throw 'incorrect recursive or cross-realm delivery';
});
reportError(before);
invoke(reportError, nested);
reportError(last);
document.title = trace + 'done';
</script>
"#);
        let loaded = local(&location).unwrap();
        let mut doc = loaded.document;
        let mut forms = crate::forms::Forms::new(&doc);
        let mut page = crate::scripting::Page::new();
        let committed = crate::navigation::address("https://report-error.test/", &location).unwrap();
        page.set_location(&committed);
        let outcome = page.start_with_policy(&mut doc, &mut forms, &loaded.scripts, &loaded.csp);
        assert_eq!(outcome.errors, 2, "{}", page.report());
        assert_eq!(doc.title, "first redacted last done", "{}", page.report());
        assert!(page.report().contains("reportError: Error: nested"), "{}", page.report());
        assert!(page.report().contains("reportError: Error: last"), "{}", page.report());
    }

    #[test]
    fn parser_body_and_frameset_content_handlers_receive_legacy_window_error_arguments() {
        for tag in ["body", "frameset"] {
            let folder = Folder::new();
            let location = folder.page(&format!(r#"
<!doctype html>
<head>
<script>var marker = new Error('failure');</script>
<script id=failing>
queueMicrotask(function() {{ document.title += ' micro'; }});
throw marker;
</script>
</head>
<{tag} id=alias onerror="
    if (this !== window || event !== 'Error: failure' || source !== ''
        || lineno <= 0 || colno <= 0 || error !== marker
        || document.currentScript.id !== 'failing'
        || document.getElementById('alias').onerror !== window.onerror) throw 'wrong handler';
    document.title = 'reported';
    return true;
"></{tag}>
"#));
            let loaded = local(&location).unwrap();
            let mut doc = loaded.document;
            let mut forms = crate::forms::Forms::new(&doc);
            let mut page = crate::scripting::Page::new();
            page.set_location(&location);
            let outcome = page.start_with_policy(&mut doc, &mut forms, &loaded.scripts, &loaded.csp);
            assert_eq!(outcome.errors, 0, "{tag}: {}", page.report());
            assert_eq!(doc.title, "reported micro", "{tag}: {}", page.report());
        }
    }

    #[test]
    fn network_classic_exceptions_report_same_origin_details_or_the_muted_tuple() {
        use crate::javascript::ClassicErrorVisibility::{Muted, Report};
        let site = Site::new();
        let mut loaded = site.load("/classic-exception-page", http::FetchMode::Normal, true);
        let [_, visible, muted, _] = loaded.scripts.as_mut_slice() else {
            panic!("expected all four classics: {:?}", loaded.events);
        };
        assert_eq!(visible.label.error_visibility(), Report);
        assert!(visible.label.as_str().ends_with("/classic-exception.js"));
        assert_eq!(muted.label.error_visibility(), Report);
        // This local HTTP fixture exercises the exact renderer redaction path
        // with an injected admission outcome. HTTP rejects foreign origin hops.
        muted.label.error_visibility = Muted;
        assert_eq!(muted.label.error_visibility(), Muted);

        let mut doc = loaded.document;
        let mut forms = crate::forms::Forms::new(&doc);
        let mut page = crate::scripting::Page::new();
        page.set_location(&loaded.location);
        let outcome = page.start_with_policy(&mut doc, &mut forms, &loaded.scripts, &loaded.csp);
        assert_eq!(doc.title, "VELHMNMNELXYIJ", "{}", page.report());
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn retained_script_list_exact_capacity_and_payload_refusal_keep_prior_records() {
        let slot=std::mem::size_of::<Script>();let mut scripts=Vec::new();let mut payload=0;
        let script=||Script{node:1,source:"1;".into(),label:"original".into()};
        let owned=script().payload_bytes();
        assert!(retain_script(&mut scripts,&mut payload,script(),slot+owned-1).is_err());assert_eq!((scripts.len(),scripts.capacity(),payload),(0,0,0));
        retain_script(&mut scripts,&mut payload,script(),slot+owned).unwrap();assert_eq!((scripts.len(),scripts.capacity(),payload),(1,1,owned));
        assert!(retain_script(&mut scripts,&mut payload,script(),slot+owned).is_err());assert_eq!((scripts.len(),scripts.capacity(),payload),(1,1,owned));
        retain_script(&mut scripts,&mut payload,script(),2*(slot+owned)).unwrap();assert_eq!((scripts.len(),scripts.capacity(),payload),(2,2,2*owned));
    }
    #[test]
    fn noscript_loader_context_enabled_raw_fallback_and_disabled_actual_resources() {
        let folder=Folder::new();
        folder.file("fallback.js", "window.fallbackExecuted=1;");
        folder.file("pixel.ppm", "P3\n1 1\n255\n255 0 0\n");
        let page=folder.page("<head><noscript><script src=fallback.js></script></noscript><script>window.allowed=7;</script></head><body><noscript><img id=fallback src=pixel.ppm><input id=fallback-input value=fallback></noscript><p id=real>Real</p>");
        let enabled=local(&page).unwrap();
        assert!(enabled.document.scripting_enabled);assert!(enabled.scripting_blocked.is_none());
        assert_eq!(enabled.scripts.len(),1);assert_eq!(enabled.scripts[0].source,"window.allowed=7;");assert!(enabled.images.is_empty());
        assert!(!enabled.document.nodes.iter().enumerate().any(|(n,_)|enabled.document.attr(n,"id")==Some("fallback")||enabled.document.attr(n,"id")==Some("fallback-input")));
        let disabled=local_with_scripts(&page,false).unwrap();
        assert!(!disabled.document.scripting_enabled);assert!(disabled.scripts.is_empty());assert_eq!(disabled.images.len(),1);
        assert!(disabled.scripting_blocked.as_deref().unwrap().contains("by user"));
        assert!(disabled.document.nodes.iter().enumerate().any(|(n,_)|disabled.document.attr(n,"id")==Some("fallback-input")));
    }

    #[test]
    fn noscript_loader_context_raw_head_cannot_publish_csp_or_base() {
        let folder=Folder::new();folder.file("allowed.js","window.allowed=9;");
        let page=folder.page("<head><noscript><meta http-equiv=Content-Security-Policy content=\"default-src 'none'\"><base href=missing/><script src=missing.js></script></noscript><script src=allowed.js></script></head><body><p>Real</p>");
        let loaded=local(&page).unwrap();assert_eq!(loaded.scripts.len(),1);assert_eq!(loaded.scripts[0].source,"window.allowed=9;");
        assert_eq!(loaded.base.display(),loaded.location.display());assert!(loaded.images.is_empty());
        assert!(!loaded.events.iter().any(|event|event.contains("Content Security Policy blocked")||event.contains("Cannot resolve file")));
    }

}

#[cfg(test)]
#[path="loader_media_query_tests.rs"]
mod media_query_tests;

#[cfg(test)]
#[path = "loader_location_tests.rs"]
mod location_tests;
