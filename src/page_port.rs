//! What crosses between the two sides while a document opens. The page side
//! asks for bytes. The network side checks each address and each redirect
//! itself and answers. Only plain data belongs in these messages.
use super::*;
use super::numbered::Side;
use crate::url::{HttpUrl, Origin};
use std::sync::mpsc;

#[cfg(test)]
#[path = "page_port_tests.rs"]
mod tests;
#[path = "page_port_bytes.rs"]
mod bytes;
pub(super) use bytes::begin_there;
#[cfg(test)]
pub(super) use bytes::RUNNING;

/// The kinds of resources that a page loads before and right after it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ResourceKind { Script, Stylesheet, Font, Image }

impl ResourceKind {
    /// The name in the network view.
    fn name(self) -> &'static str {
        match self { Self::Script => "SCRIPT", Self::Stylesheet => "CSS", Self::Font => "font", Self::Image => "image" }
    }
}

/// A script or style sheet of an element. The policies apply to that element.
#[derive(Clone, Debug)]
pub(super) struct WantedText {
    pub(super) url: HttpUrl,
    pub(super) node: usize,
    pub(super) nonce: Option<String>,
    pub(super) cors: http::CorsSettingsMode,
    pub(super) limit: usize,
    /// Whether a redirect fails the request.
    pub(super) direct: bool,
}

#[derive(Clone, Debug)]
pub(super) struct WantedImage {
    pub(super) url: HttpUrl,
    pub(super) node: usize,
    pub(super) marks: http::image_request::ImageMarks,
}

pub(super) enum Ask {
    /// The content policies of the document. Every later request obeys them.
    Policies(Box<csp::PolicySet>),
    /// Whether the user blocks an address.
    Check(HttpUrl),
    Script(WantedText),
    Stylesheet(WantedText),
    Font { url: HttpUrl, limit: usize },
    /// Pictures to fetch at the same time.
    Images { wanted: Vec<WantedImage>, limit: usize },
    /// A file next to a local document.
    File { location: Location, limit: usize },
    Progress(String),
    /// Entries for the network view that have no request.
    Blocked { address: String, kind: ResourceKind, reason: String },
    Reused { address: String, kind: ResourceKind, failed: bool },
    /// The most bytes that this document may still load. Async scripts of its
    /// parser load at the same time and take from them too.
    Budget(usize),
    /// How much of that is left.
    Unspent,
    /// A part of the load for the window. The network view has every entry
    /// from before it.
    Deliver(Part),
}

/// The parts of a response that the page side reads.
#[derive(Debug)]
pub(super) struct Fetched {
    pub(super) url: HttpUrl,
    pub(super) status: u16,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
    pub(super) events: Vec<String>,
    /// Bytes to charge to the page, which can be more than the body.
    pub(super) received_bytes: usize,
    /// Whether the page may not see details of errors in this script.
    pub(super) muted_errors: bool,
    pub(super) integrity_eligible: bool,
    /// The addresses that led to a style sheet, in order.
    pub(super) hops: Vec<HttpUrl>,
}

impl Fetched {
    fn new(response: http::Response) -> Self {
        Self {
            received_bytes: response.body.len(),
            muted_errors: response.kind == http::ResponseKind::Opaque,
            integrity_eligible: response.kind != http::ResponseKind::Opaque,
            hops: response.hops,
            url: response.url,
            status: response.status,
            headers: response.headers,
            body: response.body,
            events: response.events,
        }
    }
}

/// A request without a usable response. Received bytes still count.
#[derive(Debug)]
pub(super) struct Refused {
    pub(super) message: String,
    pub(super) received_bytes: usize,
}

impl From<String> for Refused {
    fn from(message: String) -> Self { Self { message, received_bytes: 0 } }
}

impl From<http::Failure> for Refused {
    fn from(failure: http::Failure) -> Self { Self { message: failure.message, received_bytes: failure.received_bytes } }
}

#[derive(Debug)]
pub(super) enum Answer {
    Done(Result<(), String>),
    Fetched(Result<Fetched, Refused>),
    Images(Vec<Result<Fetched, String>>),
    File(Result<Vec<u8>, String>),
    Unspent(usize),
}

/// How often the network side looks for a stop while the page side works.
const STOP_CHECK: Duration = Duration::from_millis(10);

/// The page side's only way to the network, to files and to the window.
pub(super) struct Port {
    /// Whether the network side is still there.
    asks: Box<dyn Fn(Ask) -> bool + Send>,
    answers: mpsc::Receiver<Answer>,
    side: Side,
    /// Only whoever runs the page side sets it, when a stop comes.
    stopped: Arc<AtomicBool>,
    /// Whether the network side is in this process.
    #[cfg(test)]
    here: bool,
}

const ENDED: &str = "The network side of this page load has ended.";

impl Port {
    fn new(side: Side, asks: impl Fn(Ask) -> bool + Send + 'static, answers: mpsc::Receiver<Answer>) -> Self {
        Self { asks: Box::new(asks), answers, side, stopped: Arc::default(), #[cfg(test)] here: true }
    }

    /// The page side that opens the document.
    pub(super) fn side(&self) -> Side { self.side }

    /// Set once this load was stopped.
    pub(super) fn stopped(&self) -> Arc<AtomicBool> { self.stopped.clone() }

    fn tell(&self, note: Ask) {
        #[cfg(test)]
        let note = if self.here { bytes::asked(self.side(), note) } else { note };
        // Without a network side, the next question reports it.
        let _ = (self.asks)(note);
    }

    fn ask(&self, question: Ask) -> Result<Answer, String> {
        #[cfg(test)]
        let question = if self.here { bytes::asked(self.side(), question) } else { question };
        if !(self.asks)(question) { return Err(ENDED.into()); }
        self.answers.recv().map_err(|_| ENDED.into())
    }

    fn done(&self, question: Ask) -> Result<(), String> {
        match self.ask(question)? { Answer::Done(result) => result, _ => Err(ENDED.into()) }
    }

    fn fetched(&self, question: Ask) -> Result<Fetched, Refused> {
        match self.ask(question)? { Answer::Fetched(result) => result, _ => Err(ENDED.to_owned().into()) }
    }

    pub(super) fn policies(&self, policies: &csp::PolicySet) { self.tell(Ask::Policies(Box::new(policies.clone()))); }
    pub(super) fn progress(&self, message: String) { self.tell(Ask::Progress(message)); }
    pub(super) fn blocked(&self, address: &str, kind: ResourceKind, reason: &str) {
        self.tell(Ask::Blocked { address: address.into(), kind, reason: reason.into() });
    }
    pub(super) fn reused(&self, address: &str, kind: ResourceKind, failed: bool) {
        self.tell(Ask::Reused { address: address.into(), kind, failed });
    }
    pub(super) fn budget(&self, unspent: usize) { self.tell(Ask::Budget(unspent)); }
    pub(super) fn unspent(&self) -> Result<usize, String> {
        match self.ask(Ask::Unspent)? { Answer::Unspent(bytes) => Ok(bytes), _ => Err(ENDED.into()) }
    }
    pub(super) fn deliver(&self, part: Part) -> Result<(), String> { self.done(Ask::Deliver(part)) }
    pub(super) fn check(&self, url: &HttpUrl) -> Result<(), String> { self.done(Ask::Check(url.clone())) }
    pub(super) fn script(&self, wanted: WantedText) -> Result<Fetched, Refused> { self.fetched(Ask::Script(wanted)) }
    pub(super) fn stylesheet(&self, wanted: WantedText) -> Result<Fetched, Refused> { self.fetched(Ask::Stylesheet(wanted)) }
    pub(super) fn font(&self, url: &HttpUrl, limit: usize) -> Result<Fetched, Refused> { self.fetched(Ask::Font { url: url.clone(), limit }) }

    /// The answers for the first of these pictures, at least for one.
    pub(super) fn images(&self, wanted: Vec<WantedImage>, limit: usize) -> Vec<Result<Fetched, String>> {
        let count = wanted.len();
        match self.ask(Ask::Images { wanted, limit }) {
            Ok(Answer::Images(images)) if (1..=count).contains(&images.len()) => images,
            other => {
                let error = other.err().unwrap_or_else(|| ENDED.into());
                (0..count).map(|_| Err(error.clone())).collect()
            }
        }
    }

    pub(super) fn file(&self, location: &Location, limit: usize) -> Result<Vec<u8>, String> {
        match self.ask(Ask::File { location: location.clone(), limit })? { Answer::File(result) => result, _ => Err(ENDED.into()) }
    }
}

/// The facts of an answer that decide what its document may do later.
struct Known { request: http::Request, redirected: bool, cookie_same_site: bool, address_space: Option<http::AddressSpace>, policies: csp::PolicySet }

/// The network side of one page load. It knows from its own request which
/// document it serves, and takes no address of the document from the page.
pub(super) struct Network<'a, 'p> {
    side: Side,
    /// What the window knows of the answer that is the document.
    known: Option<Known>,
    /// The page side gave back a document that is not the one of the answer.
    another: bool,
    pool: &'a http::Pool<'p>,
    mode: http::FetchMode,
    document: Location,
    policies: Option<Box<csp::PolicySet>>,
    origin: Result<Origin, String>,
    progress: &'a dyn Fn(String),
    /// Set by whoever stops the load.
    cancel: &'a AtomicBool,
    allowance: LoadNetwork,
    /// Whether files that the page asks for itself take from the allowance.
    shared: bool,
}

/// Reports whether each address after the first came from a redirect.
#[derive(Default)]
struct Hops(AtomicBool, AtomicBool);
impl Hops {
    fn next(&self) -> bool {
        let redirected = self.0.swap(true, Ordering::Relaxed);
        if redirected { self.1.store(true, Ordering::Relaxed); }
        redirected
    }
    fn redirected(&self) -> bool { self.1.load(Ordering::Relaxed) }
}

fn web(url: &HttpUrl) -> Location { Location { url: Some(url.clone()), path: None, root: None, fragment: None } }

impl<'a, 'p> Network<'a, 'p> {
    pub(super) fn new(side: Side, pool: &'a http::Pool<'p>, mode: http::FetchMode, document: Location, progress: &'a dyn Fn(String), cancel: &'a AtomicBool, started: Instant) -> Self {
        Self { side, known: None, another: false, pool, mode, document, policies: None, progress, cancel, allowance: LoadNetwork::new(mode, started), shared: false,
            origin: Err("The page has not given its content policies.".into()) }
    }

    /// The result of the load gets these facts from here and not from the page.
    pub(super) fn of(mut self, document: &super::document_source::ReceivedDocument) -> Self {
        self.known = Some(Known { request: document.request.clone(), redirected: document.redirected, cookie_same_site: document.cookie_same_site, address_space: document.address_space,
            policies: csp::PolicySet::of_answer(&document.location, &document.policies, &document.embedder_policies) });
        self
    }

    /// Run the page side on a thread of its own and answer it until it ends.
    pub(super) fn serve<T: Send>(mut self, deliver: &mut Deliver<'_>, page: impl FnOnce(&Port) -> T + Send) -> Result<T, String> {
        let (asks, inbox) = mpsc::channel();
        let (outbox, answers) = mpsc::channel();
        let port = Port::new(self.side, move |ask| asks.send(ask).is_ok(), answers);
        let stopped = port.stopped();
        #[cfg(test)]
        let port_side = self.side;
        std::thread::scope(|scope| {
            let page = std::thread::Builder::new().name("page-open".into())
                .spawn_scoped(scope, move || page(&port))
                .map_err(|error| format!("Cannot start page opening: {error}"))?;
            self.attend(&inbox, deliver, &|| stopped.store(true, Ordering::Relaxed), &|answer| {
                #[cfg(test)]
                let answer = crate::wire::across_line(port_side, answer);
                let _ = outbox.send(answer);
            });
            Ok(page.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
        })
    }

    /// Answers the page side until nobody asks any more, or until it gives
    /// another document back.
    fn attend(&mut self, inbox: &mpsc::Receiver<Ask>, deliver: &mut Deliver<'_>, stop: &dyn Fn(), send: &dyn Fn(Answer)) {
        loop {
            let answer = match inbox.recv_timeout(STOP_CHECK) {
                Ok(ask) => self.answer(ask, deliver),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            if self.cancel.load(Ordering::Relaxed) { stop(); }
            if self.another { return; }
            if let Some(answer) = answer { send(answer); }
        }
    }

    fn origin(&self) -> Result<&Origin, String> {
        if self.document.url.is_none() {
            return Err("Local pages do not automatically fetch network resources. Follow a web link explicitly first.".into());
        }
        self.origin.as_ref().map_err(Clone::clone)
    }

    /// Whether the document of the answer can have these policies. Its markup,
    /// which only the page side reads, can add some.
    fn belong(&self, policies: &csp::PolicySet) -> bool { self.known.as_ref().is_none_or(|known| policies.only_adds_to(&known.policies)) }

    /// The policies of a document decide about its origin as well.
    fn take_policies(&mut self, policies: Box<csp::PolicySet>) {
        if !self.belong(&policies) { self.another = true; return; }
        self.origin = policies.document_origin(&self.document).and_then(|origin| {
            if self.document.url.is_some() { self.pool.network_trace().set_document_origin(origin.clone())?; }
            Ok(origin)
        });
        self.policies = Some(policies);
    }

    fn rules(&self) -> Result<&csp::PolicySet, String> {
        self.policies.as_deref().ok_or_else(|| "The page has not given its content policies.".into())
    }

    /// The measurements of the requests stay on this side.
    fn traced(&mut self, part: Part) -> Result<Delivery, String> {
        Ok(match part {
            Part::Document(mut loaded) => {
                if loaded.location != self.document || !self.belong(&loaded.csp) {
                    self.another = true;
                    return Err("The page came back from another address or without its content policies.".into());
                }
                if let Some(known) = &self.known {
                    (loaded.request, loaded.document_redirected) = (known.request.clone(), known.redirected);
                    (loaded.cookie_same_site, loaded.document_address_space) = (known.cookie_same_site, known.address_space);
                }
                loaded.network = Some(self.pool.network_trace().clone());
                loaded.allowance = Some(self.allowance.clone());
                // The page side has read fonts of Windows for `local()` too.
                loaded.fonts = loaded.fonts.sent().open(None);
                Delivery::Document(loaded)
            }
            Part::Images(update) => Delivery::Images(update),
        })
    }

    fn answer(&mut self, ask: Ask, deliver: &mut Deliver<'_>) -> Option<Answer> {
        Some(match ask {
            Ask::Policies(policies) => { self.take_policies(policies); return None }
            Ask::Progress(message) => { (self.progress)(message); return None }
            Ask::Blocked { address, kind, reason } => { self.pool.network_trace().blocked(&address, kind.name(), &reason); return None }
            Ask::Reused { address, kind, failed } => { self.pool.network_trace().reused(&address, kind.name(), failed); return None }
            Ask::Budget(unspent) => { self.allowance.set_unspent(unspent); self.shared = true; return None }
            Ask::Unspent => Answer::Unspent(self.allowance.unspent()),
            Ask::Deliver(part) => Answer::Done(self.traced(part).and_then(&mut *deliver)),
            Ask::Check(url) => Answer::Done(self.pool.check_resource(&url)),
            Ask::Script(wanted) => Answer::Fetched(self.script(&wanted)),
            Ask::Stylesheet(wanted) => Answer::Fetched(self.stylesheet(&wanted)),
            Ask::Font { url, limit } => Answer::Fetched(self.font(&url, limit)),
            Ask::Images { wanted, limit } => Answer::Images(self.images(&wanted, limit)),
            Ask::File { location, limit } => Answer::File(self.file(&location, limit)),
        })
    }

    fn script(&self, wanted: &WantedText) -> Result<Fetched, Refused> {
        let (origin, rules, hops) = (self.origin()?, self.rules()?, Hops::default());
        let allowed = |target: &HttpUrl, redirected: bool| rules.allows_script_request_redirected_with_mode(
            wanted.node, wanted.nonce.as_deref(), &web(target), csp::ScriptInsertion::Parser, redirected, wanted.cors);
        let guard = |target: &HttpUrl| {
            if wanted.direct && *target != wanted.url {
                return Err("Redirected JavaScript modules are not supported.".into());
            }
            allowed(target, hops.next())
        };
        let fetched = self.pool.fetch(http::Fetch { cache: self.mode, embedder: http::Embedder::of(rules),
            upgrade_insecure: rules.upgrades_insecure_requests(wanted.node)?,
            ..http::Fetch::file(&wanted.url, origin, http::Destination::Script, "SCRIPT", wanted.cors, wanted.limit, &guard) })?;
        allowed(&fetched.url, hops.redirected())
            .map_err(|message| Refused { message, received_bytes: fetched.body.len() })?;
        Ok(Fetched::new(fetched))
    }

    fn stylesheet(&self, wanted: &WantedText) -> Result<Fetched, Refused> {
        let (origin, rules, hops) = (self.origin()?, self.rules()?, Hops::default());
        let guard = |target: &HttpUrl| rules.allows_external_style_redirected_with_mode(
            wanted.node, wanted.nonce.as_deref(), &web(target), hops.next(), wanted.cors);
        Ok(Fetched::new(self.pool.fetch(http::Fetch { cache: self.mode,
            upgrade_insecure: rules.upgrades_insecure_requests(wanted.node)?,
            ..http::Fetch::style(&wanted.url, origin, wanted.cors, wanted.limit, http::Embedder::of(rules), &guard) })?))
    }

    fn font(&self, url: &HttpUrl, limit: usize) -> Result<Fetched, Refused> {
        let (origin, rules, hops) = (self.origin()?, self.rules()?, Hops::default());
        let allowed = |target: &HttpUrl, redirected: bool| rules.allows_font_redirected(usize::MAX, &web(target), redirected);
        let response = self.pool.fetch_font(url, limit, origin, self.mode, ResourceKind::Font.name(),
            &|target| allowed(target, hops.next()), rules.upgrades_insecure_requests(usize::MAX)?)?;
        allowed(&response.url, hops.redirected())
            .map_err(|message| Refused { message, received_bytes: response.body.len() })?;
        Ok(Fetched::new(response))
    }

    fn images(&self, wanted: &[WantedImage], limit: usize) -> Vec<Result<Fetched, String>> {
        if !self.shared || wanted.is_empty() { return self.fetch_images(wanted, limit); }
        let mut reservation = match self.allowance.reserve(wanted.len().saturating_mul(limit), self.cancel) {
            Ok(reservation) => reservation,
            Err(error) => return vec![Err(error)],
        };
        let admitted = (reservation.limit() / limit.max(1)).clamp(1, wanted.len());
        let images = self.fetch_images(&wanted[..admitted], limit.min(reservation.limit()));
        for image in images.iter().flatten() { reservation.charge(image.body.len()); }
        images
    }

    fn fetch_images(&self, wanted: &[WantedImage], limit: usize) -> Vec<Result<Fetched, String>> {
        let (origin, rules) = match (self.origin(), self.rules()) {
            (Ok(origin), Ok(rules)) => (origin, rules),
            (Err(error), _) | (_, Err(error)) => return wanted.iter().map(|_| Err(error.clone())).collect(),
        };
        let (pool, mode, document) = (self.pool, self.mode, self.document.url.as_ref());
        let fetch = |image: &WantedImage| {
            pool.fetch_image(&image.url, limit, origin, mode, ResourceKind::Image.name(), rules, image.node, image.marks, document)
                .map(Fetched::new)
        };
        if let [image] = wanted { return vec![fetch(image)]; }
        std::thread::scope(|scope| {
            let workers: Vec<_> = wanted.iter().map(|image| {
                let fetch = &fetch;
                std::thread::Builder::new().name("image-fetch".into()).spawn_scoped(scope, move || fetch(image))
            }).collect();
            // The order of the request, whatever arrives first.
            workers.into_iter().map(|worker| match worker {
                Ok(worker) => worker.join().unwrap_or_else(|_| Err("Image loading worker failed.".into())),
                Err(error) => Err(format!("Cannot start image loading worker: {error}")),
            }).collect()
        })
    }

    fn file(&self, location: &Location, limit: usize) -> Result<Vec<u8>, String> {
        if self.document.url.is_some() {
            return Err("A web document cannot load local files.".into());
        }
        if location.root != self.document.root {
            return Err("This file is outside the folder of the page.".into());
        }
        navigation::read_limited_location(location, limit)
    }
}
