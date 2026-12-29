//! Original asynchronous document-owned script requests, shared by adapters.
//! Owned snapshots cross the worker boundary; JS callbacks stay on the App thread.
use crate::{http, script_storage::Lease, url::HttpUrl};
use crate::http::script_request::ScriptResponseKind;
use crate::loader::numbered::Side;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
#[path = "page_transfers.rs"]
mod page_transfers;
pub(crate) use page_transfers::{Changes, TransferNews, TransferOrder, Transfers};
use page_transfers::{Change, Received, Sent};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Id {
    pub receiver: u32,
    pub generation: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TargetScope {
    Cors,
    NoCors,
    SameOrigin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Consumer {
    XmlHttpRequest,
    Fetch,
}

pub(crate) enum FetchReferrer {
    Omit,
    Explicit(http::script_referrer::Spec),
    ExplicitWithOwner {
        policy: http::script_referrer::Policy,
        source: String,
        owner: ReferrerOwner,
    },
    InheritFromDocument(String),
}

#[derive(Clone)]
pub(crate) struct ReferrerOwner {
    pub document: u64,
    pub origin: crate::url::Origin,
}

impl FetchReferrer {
    pub(crate) fn owned_bytes(&self) -> usize {
        match self {
            Self::Omit => 0,
            Self::Explicit(spec) => spec.owned_bytes(),
            Self::ExplicitWithOwner { source, owner, .. } =>
                source.capacity().saturating_add(owner.origin.bytes()),
            Self::InheritFromDocument(source) => source.capacity(),
        }
    }
}

pub(crate) struct FetchStart {
    pub owner: u32,
    pub signal: Option<u32>,
    pub target: HttpUrl,
    pub outgoing: http::ScriptRequest,
    pub credentials: http::ScriptCredentials,
    pub redirect: http::ScriptRedirect,
    pub origin_header: http::ScriptOriginHeader,
    /// The request has no referrer policy of its own. That of the document
    /// then also decides what Origin says.
    pub document_policy: bool,
    pub target_scope: TargetScope,
    pub cache_mode: http::FetchMode,
    pub integrity: String,
    pub referrer: FetchReferrer,
}

pub(crate) struct Request {
    pub id: Id,
    pub consumer: Consumer,
    pub target: HttpUrl,
    pub origin: crate::url::Origin,
    pub outgoing: http::ScriptRequest,
    pub credentials: http::ScriptCredentials,
    pub redirect: http::ScriptRedirect,
    pub origin_header: http::ScriptOriginHeader,
    pub target_scope: TargetScope,
    pub cache_mode: http::FetchMode,
    pub policy: crate::csp::PolicySet,
    /// With the address of the document that the request comes from.
    referrer: Option<(http::script_referrer::Spec, HttpUrl)>,
    integrity: String,
    pub cancel: Arc<AtomicBool>,
    pub timeout: http::ScriptTimeout,
    pub response_limit: usize,
    pub force_preflight: bool,
    pub observe_upload: bool,
    /// Set on the page once the window has a request of its own.
    sent: std::sync::OnceLock<Sent>,
    received: Mutex<Received>,
    _storage: Lease,
}
impl Request {
    fn reserves_header_delivery(&self) -> bool {
        self.consumer == Consumer::Fetch
            && self.integrity.is_empty()
            && self.outgoing.method != http::ScriptMethod::Head
    }

    pub(crate) fn fetch_response_has_body(&self, status: u16) -> bool {
        self.outgoing.method != http::ScriptMethod::Head
            && !matches!(status, http::OPAQUE_STATUS | 101 | 103 | 204 | 205 | 304)
    }

    fn verify_fetch_integrity(
        &self,
        response: &http::Response,
        deadline: Instant,
        used: Arc<AtomicUsize>,
        limit: usize,
    ) -> Result<(usize, Lease), Failure> {
        let eligible = matches!(response.kind, ScriptResponseKind::Basic | ScriptResponseKind::Cors)
            && self.fetch_response_has_body(response.status);
        let bytes = Reply::terminal_bytes(response.body.capacity(), response.fragment.as_ref())?;
        let storage = Lease::new(used, bytes, limit).map_err(|_| Failure::Storage)?;
        let check = || {
            if self.cancel.load(Ordering::Acquire) || self.timeout.expired() || Instant::now() >= deadline {
                return Err("Fetch integrity verification was interrupted.".into());
            }
            Ok(())
        };
        crate::subresource_integrity::verify(&self.integrity, eligible, &response.body, &check)
            .map_err(Failure::Network)?;
        Ok((bytes, storage))
    }

    pub(crate) fn prepare(
        id: Id,
        target: HttpUrl,
        origin: crate::url::Origin,
        outgoing: http::ScriptRequest,
        credentials: http::ScriptCredentials,
        policy: crate::csp::PolicySet,
        timeout_ms: u32,
        response_limit: usize,
        used: Arc<AtomicUsize>,
        limit: usize,
    ) -> Result<Arc<Self>, String> {
        // XHR keeps the authored open() URL. The queued request snapshots the
        // effective target before origin, CORS and transport admission.
        let target = policy.upgrade_resource(usize::MAX, &crate::navigation::Location {
            url: Some(target), path: None, root: None, fragment: None,
        })?.url.ok_or("Script request lost HTTP(S) authority.")?;
        let bytes = Self::snapshot_bytes(&target, &origin, &outgoing, &policy)
            .ok_or("Script request snapshot storage overflow.")?;
        let storage = Lease::new(used, bytes, limit)?;
        Ok(Arc::new(Self {
            id,
            consumer: Consumer::XmlHttpRequest,
            target,
            origin,
            outgoing,
            credentials,
            redirect: http::ScriptRedirect::Follow,
            origin_header: http::ScriptOriginHeader::Owner,
            target_scope: TargetScope::Cors,
            cache_mode: http::FetchMode::Normal,
            policy,
            referrer: None,
            integrity: String::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            timeout: http::ScriptTimeout::new(timeout_ms),
            response_limit,
            force_preflight: false,
            observe_upload: false,
            sent: std::sync::OnceLock::new(),
            received: Mutex::default(),
            _storage: storage,
        }))
    }

    fn snapshot_bytes(
        target: &HttpUrl, origin: &crate::url::Origin, outgoing: &http::ScriptRequest, policy: &crate::csp::PolicySet,
    ) -> Option<usize> {
        std::mem::size_of::<Self>()
            .checked_add(5 * std::mem::size_of::<usize>())?
            .checked_add(url_bytes(target))?
            .checked_add(origin.bytes())?
            .checked_add(outgoing.payload_bytes())?
            .checked_add(policy.owned_bytes().saturating_sub(std::mem::size_of::<crate::csp::PolicySet>()))
    }

    pub(crate) fn set_referrer(
        &mut self,
        referrer: Option<(http::script_referrer::Spec, HttpUrl)>,
        limit: usize,
    ) -> Result<(), String> {
        let previous = self.referrer.as_ref().map_or(0, referrer_bytes);
        let next = referrer.as_ref().map_or(0, referrer_bytes);
        self._storage.replace(previous, next, limit)?;
        self.referrer = referrer;
        Ok(())
    }

    pub(crate) fn abort(&self) {
        self.cancel.store(true, Ordering::Release);
        self.tell(Change::Abort);
    }

    pub(crate) fn set_integrity(&mut self, integrity: String, limit: usize) -> Result<(), String> {
        self._storage.replace(self.integrity.capacity(), integrity.capacity(), limit)?;
        self.integrity = integrity;
        Ok(())
    }

    fn authorize_target(&self, target: &HttpUrl) -> Result<(), String> {
        if self.target_scope == TargetScope::SameOrigin && !self.origin.owns(target) {
            return Err("Same-origin script request refused a cross-origin target.".into());
        }
        Ok(())
    }
}
fn referrer_bytes((spec, document): &(http::script_referrer::Spec, HttpUrl)) -> usize {
    spec.owned_bytes() + url_bytes(document)
}
fn url_bytes(url: &HttpUrl) -> usize {
    url.host.capacity() + url.path.capacity() + url.query.as_ref().map_or(0, String::capacity)
}
#[derive(Debug)]
pub(crate) enum Failure {
    Network(String),
    Timeout,
    Storage,
}
pub(crate) struct Completion {
    pub epoch: u64,
    pub request: Arc<Request>,
    pub delivery: Delivery,
}
pub(crate) enum Delivery {
    UploadSent,
    Headers(Reply, Lease),
    Body(Reply, Lease),
    Finished(Result<Reply, Failure>, Option<Lease>),
}
struct Job {
    epoch: u64,
    request: Arc<Request>,
    blocking: Arc<crate::blocking::Policy>,
    network: crate::network_trace::Trace,
    side: Side,
    _storage: Lease,
}
struct Shared {
    queue: VecDeque<Job>,
    completed: VecDeque<Completion>,
    active: Vec<Active>,
    /// Threads that send requests, and how many of them have no request.
    threads: usize,
    resting: usize,
    reserved_deliveries: usize,
    stopping: bool,
    used: Arc<AtomicUsize>,
    limit: usize,
    wake: crate::loader::Wake,
    _storage: Lease,
}
struct Active {
    cancel: Arc<AtomicBool>,
    upload_pending: bool,
    headers_pending: bool,
}
impl Active {
    fn reserved_deliveries(&self) -> usize {
        1 + usize::from(self.upload_pending) + usize::from(self.headers_pending)
    }
}
impl Shared {
    fn active(&mut self, request: &Request) -> Option<&mut Active> {
        self.active.iter_mut().find(|active| Arc::ptr_eq(&active.cancel, &request.cancel))
    }
    fn release_active(&mut self, request: &Request) {
        let at = self.active.iter().position(|active| Arc::ptr_eq(&active.cancel, &request.cancel)).unwrap();
        self.reserved_deliveries -= self.active.swap_remove(at).reserved_deliveries();
        self.resting += 1;
    }
}
/// Requests of one document that are on their way at the same time. The set of
/// connections decides how many of them one server gets, so a server that
/// answers late does not hold up the requests to another one.
const PARALLEL: usize = 32;

/// What a thread needs to send requests.
struct Sender {
    state: Arc<(Mutex<Shared>, Condvar)>,
    trust: Arc<crate::trust::Store>,
    cookies: Arc<crate::cookies::Session>,
    /// This cache is retired with its document. A replacement worker never
    /// inherits the previous document's grants.
    preflights: http::script_request::PreflightCache,
}
pub(crate) struct Worker {
    state: Arc<(Mutex<Shared>, Condvar)>,
    sender: Arc<Sender>,
    side: Side,
}
/// Metadata shared by the header task and the terminal response. The
/// charge stays with the allocation, including while either task is queued.
pub(crate) struct ResponseHead {
    pub url: HttpUrl,
    pub redirected: bool,
    pub kind: ScriptResponseKind,
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    _storage: Lease,
}
impl ResponseHead {
    fn retain(
        response: http::Response,
        used: Arc<AtomicUsize>,
        limit: usize,
    ) -> Result<Arc<Self>, Failure> {
        Self::counted(response.url, response.redirected, response.kind, response.status, response.status_text, response.headers,
            used, limit)
    }

    fn counted(
        url: HttpUrl, redirected: bool, kind: ScriptResponseKind, status: u16, status_text: String,
        headers: Vec<(String, String)>, used: Arc<AtomicUsize>, limit: usize,
    ) -> Result<Arc<Self>, Failure> {
        let bytes = std::mem::size_of::<Self>()
            + 2 * std::mem::size_of::<usize>()
            + url_bytes(&url)
            + status_text.capacity()
            + headers.capacity() * std::mem::size_of::<(String, String)>()
            + headers.iter().map(|(name, value)| name.capacity() + value.capacity()).sum::<usize>();
        let _storage = Lease::new(used, bytes, limit).map_err(|_| Failure::Storage)?;
        Ok(Arc::new(Self { url, redirected, kind, status, status_text, headers, _storage }))
    }

    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub(crate) struct Reply {
    pub head: Arc<ResponseHead>,
    pub body: Vec<u8>,
    pub encoded_body_bytes: usize,
    pub fragment: Option<String>,
    /// For the start of a body, what the whole body is going to need.
    whole: usize,
}

/// A received prefix or terminal body, retaining its worker allocation
/// charge while document-owned readers can still consume it.
pub(crate) struct BodySnapshot {
    bytes: Vec<u8>,
    _storage: Lease,
}

impl BodySnapshot {
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl Reply {
    fn terminal_bytes(body_capacity: usize, fragment: Option<&String>) -> Result<usize, Failure> {
        body_capacity.checked_add(fragment.map_or(0, String::capacity)).ok_or(Failure::Storage)
    }

    pub(crate) fn into_body_snapshot(self, mut storage: Lease, limit: usize) -> Result<BodySnapshot, Failure> {
        // Replace the worker's fragment charge with the document's shared
        // snapshot record. The JS Response already owns its exposed URL.
        let fragment_bytes = self.fragment.as_ref().map_or(0, String::capacity);
        let record_bytes = std::mem::size_of::<BodySnapshot>() + 2 * std::mem::size_of::<usize>();
        storage.replace(fragment_bytes, record_bytes, limit).map_err(|_| Failure::Storage)?;
        Ok(BodySnapshot { bytes: self.body, _storage: storage })
    }

    pub(crate) fn finish(
        mut response: http::Response,
        preview: Option<Arc<ResponseHead>>,
        terminal: Option<(usize, Lease)>,
        used: Arc<AtomicUsize>,
        limit: usize,
    ) -> Result<(Self, Lease), Failure> {
        let body = std::mem::take(&mut response.body);
        let encoded_body_bytes = response.encoded_body_bytes;
        let fragment = response.fragment.take();
        let head = match preview {
            Some(head) => head,
            None => ResponseHead::retain(response, used.clone(), limit)?,
        };
        Self::whole(head, body, encoded_body_bytes, fragment, terminal, used, limit)
    }

    fn whole(
        head: Arc<ResponseHead>, body: Vec<u8>, encoded_body_bytes: usize, fragment: Option<String>,
        terminal: Option<(usize, Lease)>, used: Arc<AtomicUsize>, limit: usize,
    ) -> Result<(Self, Lease), Failure> {
        let bytes = Self::terminal_bytes(body.capacity(), fragment.as_ref())?;
        let storage = match terminal {
            Some((reserved, mut storage)) => {
                storage.replace(reserved, bytes, limit).map_err(|_| Failure::Storage)?;
                storage
            }
            None => Lease::new(used, bytes, limit).map_err(|_| Failure::Storage)?,
        };
        Ok((Self { head, body, encoded_body_bytes, fragment, whole: 0 }, storage))
    }
}
fn publish_headers(
    shared: &(Mutex<Shared>, Condvar),
    epoch: u64,
    request: &Arc<Request>,
    response: http::Response,
) -> Option<Arc<ResponseHead>> {
    let (head, wake) = {
        let mut state = shared.0.lock().unwrap();
        // Live Fetch owns a header slot from admission. Other consumers
        // publish optional previews only when they cannot displace a reservation.
        let spare = state.completed.capacity() - state.completed.len();
        let headers_reserved = state.active(request).is_some_and(|active| active.headers_pending);
        if state.stopping || request.cancel.load(Ordering::Acquire) || request.timeout.expired()
            || (!headers_reserved && spare <= state.reserved_deliveries) {
            return None;
        }
        let head = ResponseHead::retain(response, state.used.clone(), state.limit).ok()?;
        let storage = Lease::empty(state.used.clone());
        if headers_reserved {
            state.active(request).unwrap().headers_pending = false;
            state.reserved_deliveries -= 1;
        }
        state.completed.push_back(Completion {
            epoch,
            request: request.clone(),
            delivery: Delivery::Headers(
                Reply { head: head.clone(), body: Vec::new(), encoded_body_bytes: 0, fragment: None, whole: 0 },
                storage,
            ),
        });
        (head, state.wake.clone())
    };
    wake();
    Some(head)
}

fn publish_upload(shared: &(Mutex<Shared>, Condvar), epoch: u64, request: &Arc<Request>) {
    let wake = {
        let mut state = shared.0.lock().unwrap();
        if state.stopping || request.cancel.load(Ordering::Acquire) || request.timeout.expired() {
            return;
        }
        let active = state.active(request).unwrap();
        if !active.upload_pending {
            return;
        }
        active.upload_pending = false;
        state.reserved_deliveries -= 1;
        assert!(state.completed.len() < state.completed.capacity());
        state.completed.push_back(Completion {
            epoch,
            request: request.clone(),
            delivery: Delivery::UploadSent,
        });
        state.wake.clone()
    };
    wake();
}

fn body_slot(state: &Shared, request: &Arc<Request>) -> Option<bool> {
    if state.stopping || request.cancel.load(Ordering::Acquire) || request.timeout.expired() {
        return None;
    }
    let replace_last = state.completed.back().is_some_and(|queued| {
        Arc::ptr_eq(&queued.request, request) && matches!(queued.delivery, Delivery::Body(..))
    });
    let spare = state.completed.capacity() - state.completed.len();
    (replace_last || spare > state.reserved_deliveries).then_some(replace_last)
}

fn publish_body(
    shared: &(Mutex<Shared>, Condvar),
    epoch: u64,
    request: &Arc<Request>,
    head: &Arc<ResponseHead>,
    prefix: &[u8],
    terminal_bytes: usize,
    terminal: &mut Option<(usize, Lease)>,
) {
    let (used, limit) = {
        let state = shared.0.lock().unwrap();
        if body_slot(&state, request).is_none() {
            return;
        }
        (state.used.clone(), state.limit)
    };
    // An optional snapshot may outlive this worker pass. Hold terminal
    // capacity on the shared ledger before exposing progress to the Page.
    let reservation = if terminal.is_none() {
        let Ok(storage) = Lease::new(used.clone(), terminal_bytes, limit) else {
            return;
        };
        Some((terminal_bytes, storage))
    } else {
        None
    };
    let Ok(mut storage) = Lease::new(used, prefix.len(), limit) else {
        return;
    };
    let mut body = Vec::new();
    if body.try_reserve_exact(prefix.len()).is_err()
        || storage.replace(prefix.len(), body.capacity(), limit).is_err()
    {
        return;
    }
    body.extend_from_slice(prefix);
    let reply = Reply {
        head: head.clone(),
        body,
        encoded_body_bytes: prefix.len(),
        fragment: None,
        whole: terminal_bytes,
    };
    let wake = {
        let mut state = shared.0.lock().unwrap();
        let Some(replace_last) = body_slot(&state, request) else {
            return;
        };
        if replace_last {
            state.completed.pop_back();
        }
        state.completed.push_back(Completion {
            epoch,
            request: request.clone(),
            delivery: Delivery::Body(reply, storage),
        });
        if reservation.is_some() {
            *terminal = reservation;
        }
        state.wake.clone()
    };
    wake();
}

fn prepare_queue<T>(
    queue: &VecDeque<T>,
    needed: usize,
    used: Arc<AtomicUsize>,
    limit: usize,
) -> Result<Option<(VecDeque<T>, Lease)>, String> {
    let before = queue.capacity();
    if needed <= before {
        return Ok(None);
    }
    let available = limit.saturating_sub(used.load(Ordering::Acquire));
    let slot = std::mem::size_of::<T>();
    let growth = before.max(4).max(needed - before).min(available / slot);
    let capacity = before
        .checked_add(growth)
        .filter(|capacity| *capacity >= needed)
        .ok_or("Script request queue backing exhausted.")?;
    let mut next = VecDeque::new();
    next.try_reserve_exact(capacity)
        .map_err(|_| "Could not reserve script request queue.")?;
    let bytes = next
        .capacity()
        .checked_sub(before)
        .and_then(|slots| slots.checked_mul(slot))
        .ok_or("Script request queue storage overflow.")?;
    Ok(Some((next, Lease::new(used, bytes, limit)?)))
}
impl Worker {
    /// The same worker for the pages of one tab.
    pub(crate) fn of(mut self, side: Side) -> Self { self.side = side; self }

    pub(crate) fn new(
        wake: crate::loader::Wake,
        trust: Arc<crate::trust::Store>,
        cookies: Arc<crate::cookies::Session>,
        used: Arc<AtomicUsize>,
        limit: usize,
    ) -> Result<Self, String> {
        let storage = Lease::new(
            used.clone(),
            std::mem::size_of::<(Mutex<Shared>, Condvar)>() + 2 * std::mem::size_of::<usize>(),
            limit,
        )?;
        let state = Arc::new((
            Mutex::new(Shared {
                queue: VecDeque::new(),
                completed: VecDeque::new(),
                active: Vec::new(),
                threads: 0,
                resting: 0,
                reserved_deliveries: 0,
                stopping: false,
                used,
                limit,
                wake,
                _storage: storage,
            }),
            Condvar::new(),
        ));
        let sender = Arc::new(Sender { state: state.clone(), trust, cookies, preflights: Default::default() });
        let worker = Self { state, sender, side: Side::new() };
        worker.start(&mut worker.state.0.lock().unwrap())?;
        Ok(worker)
    }

    /// One more thread for the requests that wait.
    fn start(&self, state: &mut Shared) -> Result<(), String> {
        let sender = self.sender.clone();
        std::thread::Builder::new()
            .name("script-requests".into())
            .spawn(move || sender.run())
            .map_err(|error| format!("Cannot start native script request worker: {error}"))?;
        state.threads += 1;
        state.resting += 1;
        Ok(())
    }

    pub(crate) fn submit(
        &self,
        epoch: u64,
        request: Arc<Request>,
        blocking: Arc<crate::blocking::Policy>,
        network: crate::network_trace::Trace,
    ) -> Result<(), String> {
        let mut state = self.state.0.lock().unwrap();
        if state.stopping {
            return Err("Script request worker is stopping.".into());
        }
        let storage = Lease::new(
            state.used.clone(),
            blocking.owned_bytes() + 2 * std::mem::size_of::<usize>(),
            state.limit,
        )?;
        let reserved = state.reserved_deliveries
            .checked_add(1 + usize::from(request.observe_upload) + usize::from(request.reserves_header_delivery()))
            .ok_or("Script completion queue overflow.")?;
        let count = reserved.checked_add(state.completed.len())
            .ok_or("Script completion queue overflow.")?;
        let queued = state
            .queue
            .len()
            .checked_add(1)
            .ok_or("Script request queue overflow.")?;
        let next = prepare_queue(&state.queue, queued, state.used.clone(), state.limit)?;
        let complete = prepare_queue(&state.completed, count, state.used.clone(), state.limit)?;
        if let Some((mut next, storage)) = next {
            next.append(&mut state.queue);
            state.queue = next;
            state._storage.merge(storage);
        }
        if let Some((mut next, storage)) = complete {
            next.append(&mut state.completed);
            state.completed = next;
            state._storage.merge(storage);
        }
        request.timeout.start();
        state.queue.push_back(Job {
            epoch,
            request,
            blocking,
            network,
            side: self.side,
            _storage: storage,
        });
        state.reserved_deliveries = reserved;
        // The threads that run take the request when no other one can start.
        if state.resting < state.queue.len() && state.threads < PARALLEL { let _ = self.start(&mut state); }
        self.state.1.notify_one();
        Ok(())
    }
    pub(crate) fn poll(&self) -> Option<Completion> {
        let mut state = self.state.0.lock().unwrap();
        let completion = state.completed.pop_front();
        let wake = (!state.completed.is_empty()).then(|| state.wake.clone());
        drop(state);
        if let Some(wake) = wake {
            wake();
        }
        completion
    }

    pub(crate) fn has_completed(&self) -> bool {
        !self.state.0.lock().unwrap().completed.is_empty()
    }
    pub(crate) fn set_wake(&self, wake: crate::loader::Wake) {
        self.state.0.lock().unwrap().wake = wake;
    }
    pub(crate) fn cancel(&self) {
        let mut state = self.state.0.lock().unwrap();
        for active in &state.active {
            active.cancel.store(true, Ordering::Release);
        }
        for job in &state.queue {
            job.request.abort();
        }
        state.queue.clear();
        state.completed.clear();
        state.reserved_deliveries = state.active.iter().map(Active::reserved_deliveries).sum();
    }
}
impl Sender {
    fn run(&self) {
        let Self { state: shared, trust, cookies, preflights } = self;
        loop {
        let (job, available) = {
            let mut state = shared.0.lock().unwrap();
            while state.queue.is_empty() && !state.stopping {
                    state = shared.1.wait(state).unwrap();
            }
            if state.stopping {
                return;
            }
            let job = state.queue.pop_front().unwrap();
            state.resting -= 1;
            state.active.push(Active {
                cancel: job.request.cancel.clone(),
                upload_pending: job.request.observe_upload,
                headers_pending: job.request.reserves_header_delivery(),
            });
            let available = state
                .limit
                .saturating_sub(state.used.load(Ordering::Acquire));
            (job, available)
        };
        if job.request.cancel.load(Ordering::Acquire) {
            shared.0.lock().unwrap().release_active(&job.request);
            continue;
        }
        let request = &job.request;
        let mut preview = None;
        let mut terminal = None;
        let mut result = if request.timeout.expired() {
            Err(Failure::Timeout)
        } else {
            // Apply the origin boundary before every send, including redirects.
            let filter = |url: &HttpUrl| {
                request.authorize_target(url)?;
                job.blocking.check(url)
            };
            let pool = http::Pool::new(&request.cancel, trust)
                .for_page(job.side)
                .with_script_timeout(&request.timeout)
                .with_script_preflight_cache(preflights)
                .with_cookie_session(cookies.clone(), Some(request.origin.clone()))
                .with_network_trace(job.network)
                .with_resource_filter(&filter);
            let response_limit = request.response_limit.min(available);
            let mut last_progress: Option<Instant> = None;
            let mut observe = |update: http::script_request::ResponseUpdate<'_>| {
                match update {
                    http::script_request::ResponseUpdate::Headers(response) => {
                        preview = publish_headers(&shared, job.epoch, request, response);
                    }
                    http::script_request::ResponseUpdate::Body(prefix, terminal_bytes) => {
                        let Some(head) = preview.as_ref() else { return; };
                        if last_progress.is_some_and(|last| last.elapsed() < Duration::from_millis(50))
                            || head.header("content-length")
                                .and_then(|length| length.parse::<usize>().ok()) == Some(prefix.len())
                        {
                            return;
                        }
                        last_progress = Some(Instant::now());
                        publish_body(&shared, job.epoch, request, head, prefix, terminal_bytes, &mut terminal);
                    }
                }
            };
            let mut body_sent = || publish_upload(&shared, job.epoch, request);
            // Start the same overall HTTP budget before the transport
            // so digest work after download cannot extend that budget.
            let integrity_deadline = (!request.integrity.is_empty())
                .then(|| pool.new_overall_deadline());
            let mut send = |payload: &http::Request| pool.fetch_for_script(http::Fetch {
                origin: Some(&request.origin),
                mode: match request.target_scope {
                    TargetScope::Cors => http::Mode::Cors,
                    TargetScope::NoCors => http::Mode::NoCors,
                    TargetScope::SameOrigin => http::Mode::SameOrigin,
                },
                credentials: request.credentials,
                redirect: request.redirect,
                cache: request.cache_mode,
                limit: response_limit,
                guard: Some(&filter),
                referrer: request.referrer.as_ref().map(|(spec, document)| spec.hops(document)),
                force_preflight: request.force_preflight,
                on_response: request.integrity.is_empty().then_some(
                    &mut observe as &mut dyn FnMut(http::ResponseUpdate<'_>),
                ),
                body_sent: request.observe_upload.then_some(&mut body_sent as &mut dyn FnMut()),
                ..http::Fetch::document(&request.target, payload)
            }, &request.policy);
            request.outgoing.try_copy().map(|outgoing| http::Request::Script {
                request: outgoing,
                origin: request.origin.clone(),
                origin_header: request.origin_header,
            })
            .and_then(|payload| send(&payload))
            .map_err(Failure::Network)
            .and_then(|response| {
                // Integrity handover is terminal. No response header or
                // decoded prefix has been queued for script yet.
                if let Some(deadline) = integrity_deadline {
                    let deadline = deadline.map_err(Failure::Network)?;
                    let (used, limit) = {
                        let state = shared.0.lock().unwrap();
                        (state.used.clone(), state.limit)
                    };
                    terminal = Some(request.verify_fetch_integrity(&response, deadline, used, limit)?);
                }
                Ok(response)
            })
        };
        if request.timeout.expired() {
            result = Err(Failure::Timeout);
        }
        let wake = {
            let mut state = shared.0.lock().unwrap();
            state.release_active(&job.request);
            if state.stopping {
                return;
            }
            if request.cancel.load(Ordering::Acquire) {
                continue;
            }
            let (result, storage) = match result {
                Ok(response) => match Reply::finish(response, preview, terminal, state.used.clone(), state.limit) {
                    Ok((reply, storage)) => (Ok(reply), Some(storage)),
                    Err(error) => (Err(error), None),
                },
                Err(error) => {
                    // The queued or delivered preview retains its own head.
                    drop(preview);
                    drop(terminal);
                    let bytes = match &error {
                        Failure::Network(message) => message.capacity(),
                        _ => 0,
                    };
                    match Lease::new(state.used.clone(), bytes, state.limit) {
                        Ok(storage) => (Err(error), Some(storage)),
                        Err(_) => (Err(Failure::Storage), None),
                    }
                }
            };
            assert!(
                state.completed.len() < state.completed.capacity(),
                "Admitted request requires a reserved completion slot"
            );
            state.completed.push_back(Completion {
                epoch: job.epoch,
                request: job.request,
                delivery: Delivery::Finished(result, storage),
            });
            state.wake.clone()
        };
        wake();
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        self.state.0.lock().unwrap().stopping = true;
        self.state.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    fn spec(used: Arc<AtomicUsize>, url: &HttpUrl, id: u64, timeout: u32) -> Arc<Request> {
        let mut policy = crate::csp::PolicySet::new(&crate::navigation::Location {
            url: Some(url.clone()),
            path: None,
            fragment: None,
            root: None,
        });
        policy.add_header("connect-src 'self'");
        Request::prepare(
            Id {
                receiver: 0x8e000000,
                generation: id,
            },
            url.clone(),
            url.origin(),
            http::ScriptRequest {
                method: http::ScriptMethod::Get,
                headers: Vec::new(),
                body: Vec::new(),
            },
            http::ScriptCredentials::SameOrigin,
            policy,
            timeout,
            4096,
            used,
            1024 * 1024,
        )
        .unwrap()
    }
    fn worker(used: Arc<AtomicUsize>) -> Worker {
        Worker::new(
            Arc::new(|| {}),
            Arc::new(crate::trust::Store::unconfigured()),
            Arc::new(crate::cookies::Session::default()),
            used,
            1024 * 1024,
        )
        .unwrap()
    }
    fn completion(worker: &Worker) -> Completion {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(result) = worker.poll() {
                if matches!(result.delivery, Delivery::Finished(..)) {
                    return result;
                }
            }
            assert!(Instant::now() < deadline, "owned async completion deadline");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    fn leaving_a_page_ends_all_of_its_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = crate::url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap().0;
        let (used, trace) = (Arc::new(AtomicUsize::new(0)), crate::network_trace::Trace::default());
        let worker = worker(used.clone());
        for id in 0..4 {
            worker.submit(1, spec(used.clone(), &url, id, 0), Arc::default(), trace.clone()).unwrap();
        }
        let _open: Vec<_> = (0..4).map(|_| listener.accept().unwrap()).collect();
        let active = worker.state.0.lock().unwrap().active.len();
        assert_eq!(active, 4);
        worker.cancel();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !worker.state.0.lock().unwrap().active.is_empty() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        // The threads take the next requests, and none of the old ones ends.
        assert!(worker.poll().is_none());
        let count = |state: &Shared| (state.reserved_deliveries, state.threads, state.resting);
        let counted = count(&worker.state.0.lock().unwrap());
        assert_eq!(counted, (0, 4, 4));
        retire(worker, &used);
    }

    fn retire(worker: Worker, used: &Arc<AtomicUsize>) {
        let weak = Arc::downgrade(&worker.state);
        drop(worker);
        let deadline = Instant::now() + Duration::from_secs(2);
        // A Weak upgrade can fail before the final Arc destructor has
        // finished dropping the state and its storage lease.
        while weak.upgrade().is_some() || used.load(Ordering::Acquire) != 0 {
            assert!(Instant::now() < deadline, "native worker retirement and storage reclamation");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn script_request_fetch_integrity_refusal_preserves_snapshot_storage() {
        let used = Arc::new(AtomicUsize::new(0));
        let url = crate::url::parse("http://fetch.test/verified").unwrap().0;
        let mut request = spec(used.clone(), &url, 1, 0);
        let initial = used.load(Ordering::Acquire);
        let config = Arc::get_mut(&mut request).unwrap();
        config.consumer = Consumer::Fetch;
        assert!(config.reserves_header_delivery());

        let metadata = "sha256-snapshot".to_owned();
        let total = initial + metadata.capacity();
        assert!(config.set_integrity(metadata.clone(), initial).is_err());
        assert!(config.integrity.is_empty());
        assert!(config.reserves_header_delivery());
        assert_eq!(used.load(Ordering::Acquire), initial);

        config.set_integrity(metadata, total).unwrap();
        assert!(!config.reserves_header_delivery());
        assert_eq!(used.load(Ordering::Acquire), total);
        let once = config.integrity.clone();
        assert!(config.set_integrity("sha512-longer-snapshot".into(), total).is_err());
        assert_eq!(config.integrity, once);
        assert_eq!(used.load(Ordering::Acquire), total);
        drop(request);
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    #[test]
    fn script_request_fetch_integrity_holds_terminal_storage_through_handover() {
        let used = Arc::new(AtomicUsize::new(0));
        let url = crate::url::parse("http://fetch.test/verified").unwrap().0;
        let mut request = spec(used.clone(), &url, 1, 0);
        Arc::get_mut(&mut request).unwrap().set_integrity(
            "sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=".into(), usize::MAX,
        ).unwrap();
        let initial = used.load(Ordering::Acquire);
        let mut response = http::Response {
            document_timing: None, kind: crate::http::ResponseKind::Basic, hops: Vec::new(), url, redirected: false, fragment: Some("verified".into()),
            status: 200, status_text: "OK".into(), encoded_body_bytes: 3, protocol: None,
            request_is_post: false, cookie_same_site: true, headers: Vec::new(),
            body: b"abc".to_vec(), events: Vec::new(),
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        assert!(matches!(request.verify_fetch_integrity(&response, deadline, used.clone(), initial),
            Err(Failure::Storage)));
        assert!(matches!(request.verify_fetch_integrity(&response, Instant::now(), used.clone(), usize::MAX),
            Err(Failure::Network(_))));
        response.body[0] = b'z';
        assert!(matches!(request.verify_fetch_integrity(&response, deadline, used.clone(), usize::MAX),
            Err(Failure::Network(_))));
        assert_eq!(used.load(Ordering::Acquire), initial);
        response.body[0] = b'a';
        let terminal = request.verify_fetch_integrity(&response, deadline, used.clone(), usize::MAX).unwrap();
        assert_eq!(used.load(Ordering::Acquire), initial + terminal.0);
        let (reply, storage) = Reply::finish(response, None, Some(terminal), used.clone(), usize::MAX).unwrap();
        assert_eq!(reply.body, b"abc");
        drop(reply);
        drop(storage);
        assert_eq!(used.load(Ordering::Acquire), initial);
        drop(request);
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    #[test]
    fn script_request_same_origin_policy_rechecks_redirect_before_wire_contact() {
        let local = TcpListener::bind("127.0.0.1:0").unwrap();
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        other.set_nonblocking(true).unwrap();
        let from = crate::url::parse(&format!("http://{}/start", local.local_addr().unwrap()))
            .unwrap()
            .0;
        let target = format!("http://{}/private", other.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            local.set_nonblocking(true).unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match local.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline, "initial same-origin request");
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(error) => panic!("initial same-origin request: {error}"),
                }
            };
            // Windows gives an accepted socket the mode of its listener.
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
                assert!(head.len() < 4096);
            }
            assert!(head.starts_with(b"GET /start HTTP/1.1\r\n"));
            write!(stream, "HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let used = Arc::new(AtomicUsize::new(0));
        let worker = worker(used.clone());
        let mut request = spec(used.clone(), &from, 1, 3000);
        let settings = Arc::get_mut(&mut request).unwrap();
        // A permissive CSP leaves only the request mode to deny the hop.
        settings.policy = crate::csp::PolicySet::new(&crate::navigation::Location {
            url: Some(from),
            path: None,
            fragment: None,
            root: None,
        });
        settings.target_scope = TargetScope::SameOrigin;
        request.timeout.start();
        worker
            .submit(
                9,
                request.clone(),
                Arc::new(crate::blocking::Policy::default()),
                crate::network_trace::Trace::default(),
            )
            .unwrap();
        let outcome = completion(&worker);
        assert!(matches!(&outcome.delivery, Delivery::Finished(Err(Failure::Network(reason)), _) if reason.contains("Same-origin script request")));
        assert_eq!(other.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        server.join().unwrap();
        drop(outcome);
        drop(request);
        retire(worker, &used);
    }

    #[test]
    fn script_request_terminal_body_fits_with_both_consumers_of_the_same_head() {
        let url = crate::url::parse("http://127.0.0.1:9/response").unwrap().0;
        let response = |body: Vec<u8>| http::Response {
            document_timing: None, kind: crate::http::ResponseKind::Basic, hops: Vec::new(),
            url: url.clone(),
            redirected: false,
            fragment: None,
            status: 200,
            status_text: "Actual".into(),
            encoded_body_bytes: body.len(),
            protocol: Some("HTTP/1.1"),
            request_is_post: false,
            cookie_same_site: true,
            headers: vec![("Content-Type".into(), "text/plain".into())],
            body,
            events: Vec::new(),
        };
        let used = Arc::new(AtomicUsize::new(0));
        assert!(matches!(
            ResponseHead::retain(response(Vec::new()), used.clone(), 0),
            Err(Failure::Storage)
        ));
        assert_eq!(used.load(Ordering::Acquire), 0);
        let head = ResponseHead::retain(http::Response { kind: ScriptResponseKind::Cors, ..response(Vec::new()) }, used.clone(), usize::MAX).unwrap();
        let head_bytes = used.load(Ordering::Acquire);
        let body = b"actual body".to_vec();
        let limit = head_bytes + body.capacity();
        let (reply, storage) = Reply::finish(http::Response { kind: ScriptResponseKind::Cors, ..response(body) }, Some(head.clone()), None, used.clone(), limit).unwrap();
        assert!(Arc::ptr_eq(&head, &reply.head));
        assert_eq!(reply.body, b"actual body");
        assert_eq!(reply.head.header("content-type"), Some("text/plain"));
        assert_eq!(used.load(Ordering::Acquire), limit);

        drop(reply);
        drop(storage);
        assert_eq!(used.load(Ordering::Acquire), head_bytes);
        drop(head);
        assert_eq!(used.load(Ordering::Acquire), 0);

        let (reply, storage) = Reply::finish(http::Response { kind: ScriptResponseKind::Cors, ..response(b"actual body".to_vec()) }, None, None, used.clone(), limit).unwrap();
        assert_eq!(reply.head.kind, ScriptResponseKind::Cors);
        assert_eq!(reply.body, b"actual body");
        assert_eq!(used.load(Ordering::Acquire), limit);
        drop(reply);
        drop(storage);
        assert_eq!(used.load(Ordering::Acquire), 0);
    }
    #[test]
    fn script_request_live_fetch_headers_keep_their_slot_at_queue_capacity() {
        let used = Arc::new(AtomicUsize::new(0));
        let url = crate::url::parse("http://127.0.0.1:9/response").unwrap().0;
        let mut request = spec(used.clone(), &url, 1, 0);
        Arc::get_mut(&mut request).unwrap().consumer = Consumer::Fetch;
        assert!(request.reserves_header_delivery());
        let shared = (
            Mutex::new(Shared {
                queue: VecDeque::new(),
                completed: VecDeque::with_capacity(2),
                threads: 0,
                resting: 0,
                active: vec!(Active {
                    cancel: request.cancel.clone(),
                    upload_pending: false,
                    headers_pending: true,
                }),
                reserved_deliveries: 2,
                stopping: false,
                used: used.clone(),
                limit: 1024 * 1024,
                wake: Arc::new(|| {}),
                _storage: Lease::empty(used.clone()),
            }),
            Condvar::new(),
        );
        let response = || http::Response {
            document_timing: None, kind: crate::http::ResponseKind::Basic, hops: Vec::new(),
            url: url.clone(),
            redirected: false,
            fragment: None,
            status: 200,
            status_text: "OK".into(),
            encoded_body_bytes: 0,
            protocol: Some("HTTP/1.1"),
            request_is_post: false,
            cookie_same_site: true,
            headers: Vec::new(),
            body: Vec::new(),
            events: Vec::new(),
        };
        let other = spec(used.clone(), &url, 2, 0);
        assert!(publish_headers(&shared, 1, &other, response()).is_none());
        assert!(publish_headers(&shared, 1, &request, response()).is_some());
        assert!(publish_headers(&shared, 1, &request, response()).is_none());
        let mut state = shared.0.lock().unwrap();
        assert_eq!(state.reserved_deliveries, 1);
        let queued = state.completed.front().unwrap();
        assert!(matches!(queued.delivery, Delivery::Headers(..)));
        assert!(Arc::ptr_eq(&queued.request, &request));
        state.release_active(&request);
        assert_eq!(state.reserved_deliveries, 0);
        drop(state);
        drop(shared);
        drop(request);
        drop(other);
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    #[test]
    fn script_request_progress_preserves_terminal_storage_across_competing_admission() {
        let used = Arc::new(AtomicUsize::new(0));
        let url = crate::url::parse("http://127.0.0.1:9/response").unwrap().0;
        let request = spec(used.clone(), &url, 1, 0);
        let response = |body: Vec<u8>, fragment: Option<String>| http::Response {
            document_timing: None, kind: crate::http::ResponseKind::Basic, hops: Vec::new(),
            url: url.clone(),
            redirected: fragment.is_some(),
            fragment,
            status: 200,
            status_text: "OK".into(),
            encoded_body_bytes: body.len(),
            protocol: Some("HTTP/1.1"),
            request_is_post: false,
            cookie_same_site: true,
            headers: Vec::new(),
            body,
            events: Vec::new(),
        };
        let head = ResponseHead::retain(response(Vec::new(), None), used.clone(), usize::MAX).unwrap();
        let initial = used.load(Ordering::Acquire);
        let body = b"terminal body".to_vec();
        let fragment = "retained fragment".to_owned();
        let actual = body.capacity() + fragment.capacity();
        let allowance = actual + 7;
        let prefix = b"term";
        let competing_bytes = 31;
        let limit = initial + allowance + prefix.len() + competing_bytes;
        let shared = (
            Mutex::new(Shared {
                queue: VecDeque::new(),
                completed: VecDeque::with_capacity(2),
                active: Vec::new(),
                threads: 0,
                resting: 0,
                reserved_deliveries: 1,
                stopping: false,
                used: used.clone(),
                limit,
                wake: Arc::new(|| {}),
                _storage: Lease::empty(used.clone()),
            }),
            Condvar::new(),
        );

        let mut terminal = None;
        let occupied = Lease::new(used.clone(), competing_bytes + prefix.len(), limit).unwrap();
        publish_body(&shared, 3, &request, &head, prefix, allowance, &mut terminal);
        assert!(terminal.is_none());
        assert!(shared.0.lock().unwrap().completed.is_empty());
        assert_eq!(used.load(Ordering::Acquire), initial + competing_bytes + prefix.len());
        drop(occupied);

        publish_body(&shared, 3, &request, &head, prefix, allowance, &mut terminal);
        let progress = shared.0.lock().unwrap().completed.pop_front().unwrap();
        assert_eq!(progress.epoch, 3);
        assert!(matches!(&progress.delivery, Delivery::Body(reply, _) if reply.body == prefix));
        let competing = Lease::new(used.clone(), competing_bytes, limit).unwrap();
        assert!(Lease::new(used.clone(), 1, limit).is_err());
        let (reply, storage) = Reply::finish(
            response(body, Some(fragment)), Some(head.clone()), terminal.take(), used.clone(), limit,
        ).unwrap();
        assert_eq!(reply.body, b"terminal body");
        assert_eq!(reply.fragment.as_deref(), Some("retained fragment"));
        assert_eq!(used.load(Ordering::Acquire), limit - (allowance - actual));
        drop(storage);
        drop(reply);
        drop(progress);
        drop(competing);
        assert_eq!(used.load(Ordering::Acquire), initial);

        request.abort();
        publish_body(&shared, 3, &request, &head, prefix, allowance, &mut terminal);
        assert!(terminal.is_none());
        assert!(shared.0.lock().unwrap().completed.is_empty());
        drop(head);
        drop(request);
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    #[test]
    fn script_request_async_completion_is_real_and_canceled_generation_never_resurrects() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = crate::url::parse(&format!(
            "http://127.0.0.1:{}/owned",
            listener.local_addr().unwrap().port()
        ))
        .unwrap()
        .0;
        let (arrived, seen) = std::sync::mpsc::channel();
        let (release, gate) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                    assert!(head.len() < 65536);
                }
                assert!(head.starts_with(b"GET /owned HTTP/1.1"));
                if index == 0 {
                    arrived.send(()).unwrap();
                    gate.recv_timeout(Duration::from_secs(2)).unwrap();
                }
                let _=stream.write_all(b"HTTP/1.1 200 Actual\r\nContent-Type: text/plain\r\nContent-Length: 11\r\nConnection: close\r\n\r\nactual body");
            }
        });
        let used = Arc::new(AtomicUsize::new(0));
        let worker = worker(used.clone());
        let first = spec(used.clone(), &url, 1, 0);
        let second = spec(used.clone(), &url, 2, 0);
        let blocking = Arc::new(crate::blocking::Policy::default());
        worker
            .submit(
                7,
                first.clone(),
                blocking.clone(),
                crate::network_trace::Trace::default(),
            )
            .unwrap();
        seen.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            worker.poll().is_none(),
            "no completion before actual response"
        );
        first.abort();
        worker
            .submit(
                7,
                second.clone(),
                blocking,
                crate::network_trace::Trace::default(),
            )
            .unwrap();
        release.send(()).unwrap();
        let done = completion(&worker);
        assert_eq!(done.epoch, 7);
        assert_eq!(done.request.id, second.id);
        assert!(matches!(&done.delivery, Delivery::Finished(Ok(reply), _) if reply.body == b"actual body"));
        assert!(worker.poll().is_none());
        server.join().unwrap();
        drop(done);
        drop(first);
        drop(second);
        retire(worker, &used);
    }
    #[test]
    fn script_request_queued_timeout_has_no_contact_and_releases_owned_snapshot() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = crate::url::parse(&format!(
            "http://127.0.0.1:{}/never",
            listener.local_addr().unwrap().port()
        ))
        .unwrap()
        .0;
        let used = Arc::new(AtomicUsize::new(0));
        let worker = worker(used.clone());
        let request = spec(used.clone(), &url, 1, 1);
        request.timeout.start();
        std::thread::sleep(Duration::from_millis(4));
        worker
            .submit(
                9,
                request.clone(),
                Arc::new(crate::blocking::Policy::default()),
                crate::network_trace::Trace::default(),
            )
            .unwrap();
        let done = completion(&worker);
        assert!(matches!(done.delivery, Delivery::Finished(Err(Failure::Timeout), _)));
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        drop(done);
        drop(request);
        retire(worker, &used);
    }
    #[test]
    fn script_request_worker_backing_refusal_is_unpublished_and_next_submit_recovers() {
        let used = Arc::new(AtomicUsize::new(0));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = crate::url::parse(&format!("http://{}/refuse", listener.local_addr().unwrap())).unwrap().0;
        let worker = worker(used.clone());
        let request = spec(used.clone(), &url, 1, 0);
        let baseline = used.load(Ordering::Acquire);
        worker.state.0.lock().unwrap().limit = baseline;
        assert!(worker
            .submit(
                1,
                request.clone(),
                Arc::new(crate::blocking::Policy::default()),
                crate::network_trace::Trace::default()
            )
            .is_err());
        assert_eq!(used.load(Ordering::Acquire), baseline);
        assert!(worker.poll().is_none());
        assert!(worker.state.0.lock().unwrap().queue.is_empty());
        worker.state.0.lock().unwrap().limit = 1024 * 1024;
        let mut policy = crate::csp::PolicySet::new(&crate::navigation::Location {
            url: Some(url.clone()),
            path: None,
            fragment: None,
            root: None,
        });
        policy.add_header("connect-src 'none'");
        let denied = Request::prepare(
            Id {
                receiver: 0x8e000000,
                generation: 2,
            },
            url.clone(),
            url.origin(),
            http::ScriptRequest {
                method: http::ScriptMethod::Get,
                headers: Vec::new(),
                body: Vec::new(),
            },
            http::ScriptCredentials::SameOrigin,
            policy,
            0,
            4096,
            used.clone(),
            1024 * 1024,
        )
        .unwrap();
        worker
            .submit(
                1,
                denied.clone(),
                Arc::new(crate::blocking::Policy::default()),
                crate::network_trace::Trace::default(),
            )
            .unwrap();
        let done = completion(&worker);
        assert!(
            matches!(&done.delivery, Delivery::Finished(Err(Failure::Network(error)), _) if error.contains("connect-src"))
        );
        assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        drop(done);
        drop(request);
        drop(denied);
        retire(worker, &used);
    }
}
