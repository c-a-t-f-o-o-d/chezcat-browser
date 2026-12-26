//! Requests of `fetch()` and `XMLHttpRequest` between a page and its window.
//! The page keeps its request under a number. The window makes one of its own
//! from the facts, and both sides count only what they hold themselves. Data
//! comes back under the number. An abort or a new timeout takes the number the
//! other way at once, also while the script that asked for it still runs.

use super::*;
use std::collections::BTreeMap;
use std::sync::Weak;

/// What the window needs to send one request of a page.
pub(crate) struct TransferOrder {
    pub(crate) number: u64,
    pub(crate) target: HttpUrl,
    consumer: Consumer,
    origin: crate::url::Origin,
    /// The copy can fail for a large upload. The window then refuses it.
    outgoing: Result<http::ScriptRequest, String>,
    credentials: http::ScriptCredentials,
    redirect: http::ScriptRedirect,
    origin_header: http::ScriptOriginHeader,
    target_scope: TargetScope,
    cache_mode: http::FetchMode,
    policy: crate::csp::PolicySet,
    referrer: Option<(http::script_referrer::Spec, HttpUrl)>,
    integrity: String,
    /// As `ScriptTimeout::setting` gives it.
    timeout: u64,
    response_limit: usize,
    force_preflight: bool,
    observe_upload: bool,
    /// What the window may hold for the requests of this document.
    pub(crate) storage_limit: usize,
}

/// Status and headers of a response.
pub(crate) struct ReplyHead {
    url: HttpUrl,
    redirected: bool,
    kind: ScriptResponseKind,
    status: u16,
    status_text: String,
    headers: Vec<(String, String)>,
}

/// What the window tells about a request.
pub(crate) enum News {
    UploadSent,
    Headers(ReplyHead),
    /// The start of a body, and what the whole body is going to need.
    Body { bytes: Vec<u8>, whole: usize },
    Finished { head: ReplyHead, bytes: Vec<u8>, encoded_body_bytes: usize, fragment: Option<String> },
    Failed(Failure),
}

/// News for the request with this number.
pub(crate) struct TransferNews {
    pub(crate) number: u64,
    pub(crate) news: News,
}

/// What the page changes about a request that the window has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Abort,
    Timeout(u32),
}

/// The requests that the window has, by number.
#[derive(Default)]
pub(crate) struct Transfers {
    /// Used by the page only: the last number that it gave.
    last: AtomicU64,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    /// The worker owns the requests.
    sent: BTreeMap<u64, Weak<Request>>,
    /// The last number that came, and changes that came before their request.
    newest: u64,
    early: Vec<(u64, Change)>,
}

impl Change {
    fn apply(self, request: &Request) {
        match self {
            Self::Abort => request.abort(),
            Self::Timeout(millis) => request.timeout.set(millis),
        }
    }
}

/// For the page.
impl Transfers {
    fn number(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(super) fn change(&self, number: u64, change: Change) {
        let mut known = self.known();
        if let Some(request) = known.sent.get(&number).and_then(Weak::upgrade) {
            change.apply(&request);
        } else if number > known.newest {
            known.early.push((number, change));
        }
    }
}

/// For the window.
impl Transfers {
    fn known(&self) -> std::sync::MutexGuard<'_, Known> {
        // Every change is complete before its lock ends.
        self.known.lock().unwrap_or_else(|failed| failed.into_inner())
    }

    fn admit(&self, number: u64, request: &Arc<Request>) {
        let mut known = self.known();
        known.sent.retain(|_, request| request.strong_count() != 0);
        known.sent.insert(number, Arc::downgrade(request));
        known.newest = known.newest.max(number);
        for (_, change) in known.early.iter().filter(|(early, _)| *early == number) {
            change.apply(request);
        }
        known.early.retain(|(early, _)| *early > number);
    }
}

/// The page side of a request that the window has.
pub(super) struct Sent {
    transfers: Arc<Transfers>,
    number: u64,
}

/// What the page holds for the data that has come.
#[derive(Default)]
pub(super) struct Received {
    head: Option<Arc<ResponseHead>>,
    /// Room for the whole body, kept from its first part on. Showing a part
    /// must not leave too little room for the end.
    whole: Option<(usize, Lease)>,
}

impl Request {
    /// The facts for the window. From here on the page reaches the request of
    /// the window through `transfers`.
    pub(crate) fn order(&self, transfers: &Arc<Transfers>, storage_limit: usize) -> TransferOrder {
        let number = transfers.number();
        let _ = self.sent.set(Sent { transfers: transfers.clone(), number });
        TransferOrder {
            number,
            target: self.target.clone(),
            consumer: self.consumer,
            origin: self.origin.clone(),
            outgoing: self.outgoing.try_copy(),
            credentials: self.credentials,
            redirect: self.redirect,
            origin_header: self.origin_header,
            target_scope: self.target_scope,
            cache_mode: self.cache_mode,
            policy: self.policy.clone(),
            referrer: self.referrer.clone(),
            integrity: self.integrity.clone(),
            timeout: self.timeout.setting(),
            response_limit: self.response_limit,
            force_preflight: self.force_preflight,
            observe_upload: self.observe_upload,
            storage_limit,
        }
    }

    pub(super) fn tell(&self, change: Change) {
        if let Some(sent) = self.sent.get() {
            sent.transfers.change(sent.number, change);
        }
    }

    pub(crate) fn set_timeout(&self, millis: u32) {
        self.timeout.set(millis);
        self.tell(Change::Timeout(millis));
    }

    /// Take news over into what the page holds. A part that has no room is
    /// left out, because the end brings everything. The end must have room.
    pub(crate) fn receive(&self, news: News, used: &Arc<AtomicUsize>, limit: usize) -> Option<Delivery> {
        let mut received = self.received.lock().unwrap_or_else(|failed| failed.into_inner());
        let charge = |bytes| Lease::new(used.clone(), bytes, limit).map_err(|_| Failure::Storage);
        match news {
            News::UploadSent => Some(Delivery::UploadSent),
            News::Headers(head) => {
                let head = head.keep(used, limit).ok()?;
                received.head = Some(head.clone());
                Some(Delivery::Headers(
                    Reply { head, body: Vec::new(), encoded_body_bytes: 0, fragment: None, whole: 0 },
                    Lease::empty(used.clone()),
                ))
            }
            News::Body { bytes, whole } => {
                let head = received.head.clone()?;
                let room = if received.whole.is_none() { Some((whole, charge(whole).ok()?)) } else { None };
                let storage = charge(bytes.capacity()).ok()?;
                if room.is_some() { received.whole = room; }
                Some(Delivery::Body(
                    Reply { head, encoded_body_bytes: bytes.len(), body: bytes, fragment: None, whole },
                    storage,
                ))
            }
            News::Finished { head, bytes, encoded_body_bytes, fragment } => {
                let whole = received.whole.take();
                let result = (|| {
                    let head = match received.head.take() {
                        Some(head) => head,
                        None => head.keep(used, limit)?,
                    };
                    Reply::whole(head, bytes, encoded_body_bytes, fragment, whole, used.clone(), limit)
                })();
                Some(match result {
                    Ok((reply, storage)) => Delivery::Finished(Ok(reply), Some(storage)),
                    Err(error) => Delivery::Finished(Err(error), None),
                })
            }
            News::Failed(error) => {
                *received = Received::default();
                let bytes = if let Failure::Network(message) = &error { message.capacity() } else { 0 };
                Some(match charge(bytes) {
                    Ok(storage) => Delivery::Finished(Err(error), Some(storage)),
                    Err(error) => Delivery::Finished(Err(error), None),
                })
            }
        }
    }
}

impl TransferOrder {
    /// The request of the window, counted against its own allowance.
    fn request(self, used: Arc<AtomicUsize>, limit: usize) -> Result<Arc<Request>, String> {
        let outgoing = self.outgoing?;
        let extra = self.referrer.as_ref().map_or(0, referrer_bytes).saturating_add(self.integrity.capacity());
        let bytes = Request::snapshot_bytes(&self.target, &self.origin, &outgoing, &self.policy)
            .and_then(|bytes| bytes.checked_add(extra))
            .ok_or("Script request snapshot storage overflow.")?;
        let storage = Lease::new(used, bytes, limit)?;
        Ok(Arc::new(Request {
            // The receiver is known to the page only.
            id: Id { receiver: 0, generation: self.number },
            consumer: self.consumer,
            target: self.target,
            origin: self.origin,
            outgoing,
            credentials: self.credentials,
            redirect: self.redirect,
            origin_header: self.origin_header,
            target_scope: self.target_scope,
            cache_mode: self.cache_mode,
            policy: self.policy,
            referrer: self.referrer,
            integrity: self.integrity,
            cancel: Arc::new(AtomicBool::new(false)),
            timeout: http::ScriptTimeout::with_setting(self.timeout),
            response_limit: self.response_limit,
            force_preflight: self.force_preflight,
            observe_upload: self.observe_upload,
            sent: std::sync::OnceLock::new(),
            received: Mutex::default(),
            _storage: storage,
        }))
    }
}

impl Worker {
    /// Make the request of the window and let the page reach it by number.
    pub(crate) fn admit(&self, order: TransferOrder, transfers: &Transfers) -> Result<Arc<Request>, String> {
        let (used, limit) = {
            let state = self.state.0.lock().unwrap();
            (state.used.clone(), state.limit)
        };
        let number = order.number;
        let request = order.request(used, limit)?;
        transfers.admit(number, &request);
        Ok(request)
    }
}

impl ReplyHead {
    fn keep(self, used: &Arc<AtomicUsize>, limit: usize) -> Result<Arc<ResponseHead>, Failure> {
        ResponseHead::counted(self.url, self.redirected, self.kind, self.status, self.status_text, self.headers,
            used.clone(), limit)
    }
}

impl From<Arc<ResponseHead>> for ReplyHead {
    fn from(head: Arc<ResponseHead>) -> Self {
        match Arc::try_unwrap(head) {
            Ok(head) => Self {
                url: head.url, redirected: head.redirected, kind: head.kind, status: head.status,
                status_text: head.status_text, headers: head.headers,
            },
            Err(head) => Self {
                url: head.url.clone(), redirected: head.redirected, kind: head.kind, status: head.status,
                status_text: head.status_text.clone(), headers: head.headers.clone(),
            },
        }
    }
}

impl From<Delivery> for News {
    fn from(delivery: Delivery) -> Self {
        match delivery {
            Delivery::UploadSent => Self::UploadSent,
            Delivery::Headers(reply, _) => Self::Headers(reply.head.into()),
            Delivery::Body(reply, _) => Self::Body { bytes: reply.body, whole: reply.whole },
            Delivery::Finished(Ok(reply), _) => Self::Finished {
                head: reply.head.into(), bytes: reply.body,
                encoded_body_bytes: reply.encoded_body_bytes, fragment: reply.fragment,
            },
            Delivery::Finished(Err(error), _) => Self::Failed(error),
        }
    }
}

impl TransferNews {
    /// The window has no room for the request.
    pub(crate) fn refused(number: u64) -> Self {
        Self { number, news: News::Failed(Failure::Storage) }
    }

    #[cfg(test)]
    pub(crate) fn timed_out(number: u64) -> Self {
        Self { number, news: News::Failed(Failure::Timeout) }
    }
}

impl From<Completion> for TransferNews {
    fn from(completion: Completion) -> Self {
        Self { number: completion.request.id.generation, news: completion.delivery.into() }
    }
}

#[cfg(test)]
#[path = "page_transfers_tests.rs"]
mod tests;
