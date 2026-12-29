//! The open connections of a browser session. Every request takes its
//! connection from here, whatever part of the browser it comes from, and
//! gives it back for the next one.
//! https://fetch.spec.whatwg.org/#concept-connection-pool

use super::{open, trust, Clock, Connection, Deadline, ExchangeIo, HttpUrl, Origin, Pool, POLL_TIMEOUT};
use crate::network_trace::{self, PhaseKind};
use std::io::Read;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Connections of one kind to one server that are open at the same time.
const PER_SERVER: usize = 6;
/// Connections that wait for a next request, for all servers together.
const MAX_IDLE: usize = 32;
/// How long a connection waits for a next request.
const IDLE_TIME: Duration = Duration::from_secs(60);
/// A request that must not be sent twice takes a connection only when it was
/// in use a moment ago. An older one may be closing at the other end.
const RECENT: Duration = Duration::from_secs(3);

/// The site that the user visits. Two sites never share a connection, so a
/// server cannot follow a visitor from one to the other by it.
/// https://fetch.spec.whatwg.org/#network-partition-keys
#[derive(Clone, PartialEq, Eq)]
enum Partition {
    Site { secure: bool, site: String },
    /// A document without an origin of the web shares with nobody.
    Alone(Origin),
    /// A request of the browser itself.
    Browser,
}

/// Requests with the same key can use the same connection.
#[derive(Clone)]
pub(super) struct Key {
    partition: Partition,
    server: Origin,
    /// A request without credentials must not be known by its connection.
    credentials: bool,
    /// Whose certificates have been accepted.
    trust: Arc<()>,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.credentials == other.credentials
            && self.server == other.server
            && self.partition == other.partition
            && Arc::ptr_eq(&self.trust, &other.trust)
    }
}

/// For whom a request is made.
#[derive(Clone, Copy)]
pub(super) enum Party<'a> {
    /// The user goes to this address.
    Visit,
    /// A document asks for something.
    Document { origin: Option<&'a Origin>, credentials: bool },
}

impl Key {
    pub(super) fn new(party: Party<'_>, url: &HttpUrl, trust: &trust::Store) -> Self {
        let server = url.origin();
        let (partition, credentials) = match party {
            Party::Visit => (Partition::of(&server), true),
            Party::Document { origin, credentials } =>
                (origin.map_or(Partition::Browser, Partition::of), credentials),
        };
        Self { partition, server, credentials, trust: trust.identity().clone() }
    }
}

impl Partition {
    fn of(origin: &Origin) -> Self {
        match origin.parts() {
            Some(parts) => Self::Site {
                secure: parts.secure,
                site: crate::cookies::partition_site(parts.host).to_ascii_lowercase(),
            },
            None => Self::Alone(origin.clone()),
        }
    }
}

/// What a request asks of its connection.
pub(super) struct Wanted {
    pub key: Key,
    /// Whether a connection that served another request will do.
    pub reuse: bool,
    /// Whether the request can be sent again when the connection turns out
    /// to be closed.
    pub repeatable: bool,
    /// Whether the address of the server has to be a public one.
    pub public_only: bool,
    /// A visit does not wait for the requests of the page that it leaves.
    pub visit: bool,
}

struct Idle { connection: Connection, since: Instant }

#[derive(Default)]
struct State {
    /// The one that was used last stands at the end.
    idle: Vec<Idle>,
    /// How many connections of each kind are at work.
    busy: Vec<(Key, usize)>,
    /// Requests that wait for a place.
    queued: usize,
    /// Connections that still say goodbye.
    leaving: Vec<Connection>,
    /// Counts how often the user has cleared the traces of the visits.
    cleared: u64,
    /// Whether a thread looks after the connections that wait.
    kept: bool,
    over: bool,
}

#[derive(Default)]
struct Shared { state: Mutex<State>, changed: Condvar }

/// Dropping the value closes the connections that wait.
#[derive(Default)]
pub struct Connections(Arc<Shared>);

impl Shared {
    /// The state holds together after each statement, so a panic of another
    /// request spoils nothing.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl State {
    fn busy(&self, key: &Key) -> usize {
        self.busy.iter().find(|(other, _)| other == key).map_or(0, |(_, count)| *count)
    }

    fn start(&mut self, key: &Key) {
        match self.busy.iter_mut().find(|(other, _)| other == key) {
            Some((_, count)) => *count += 1,
            None => self.busy.push((key.clone(), 1)),
        }
    }

    fn end(&mut self, key: &Key) {
        if let Some(at) = self.busy.iter().position(|(other, _)| other == key) {
            self.busy[at].1 -= 1;
            if self.busy[at].1 == 0 { self.busy.swap_remove(at); }
        }
    }

    fn dismiss(&mut self, mut unwanted: impl FnMut(&Idle) -> bool) {
        let mut at = 0;
        while at < self.idle.len() {
            if unwanted(&self.idle[at]) {
                let idle = self.idle.remove(at);
                self.leaving.push(idle.connection);
            } else {
                at += 1;
            }
        }
    }
}

impl Connections {
    /// Close what waits, and keep nothing that is at work now.
    pub(crate) fn clear(&self) {
        let mut state = self.0.lock();
        state.cleared += 1;
        state.dismiss(|_| true);
        self.look_after(state);
    }

    /// A thread closes connections, so that no request waits for the last
    /// words of another one. It ends when no connection is left.
    fn look_after(&self, mut state: MutexGuard<'_, State>) {
        if state.idle.is_empty() && state.leaving.is_empty() { return; }
        if state.kept {
            drop(state);
            self.0.changed.notify_all();
            return;
        }
        let shared = self.0.clone();
        state.kept = std::thread::Builder::new().name("idle-connections".into())
            .spawn(move || shared.keep()).is_ok();
        if !state.kept {
            // Without the thread nothing would close them in time.
            let left = (std::mem::take(&mut state.idle), std::mem::take(&mut state.leaving));
            drop(state);
            drop(left);
        }
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize { self.0.lock().idle.len() }

    #[cfg(test)]
    pub(super) fn queued(&self) -> usize { self.0.lock().queued }

    /// As if this time had passed since the last request.
    #[cfg(test)]
    pub(super) fn age(&self, time: Duration) {
        for idle in &mut self.0.lock().idle { idle.since = idle.since.checked_sub(time).unwrap(); }
        self.0.changed.notify_all();
    }
}

impl Drop for Connections {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.over = true;
        state.dismiss(|_| true);
        self.look_after(state);
    }
}

impl Shared {
    fn keep(&self) {
        let mut state = self.lock();
        loop {
            if let Some(connection) = state.leaving.pop() {
                drop(state);
                retire(connection);
                state = self.lock();
                continue;
            }
            state.dismiss(|idle| idle.since.elapsed() >= IDLE_TIME);
            if !state.leaving.is_empty() { continue; }
            // They stand in the order of their last use.
            let Some(first) = state.idle.first() else {
                state.kept = false;
                return;
            };
            let rest = IDLE_TIME.saturating_sub(first.since.elapsed());
            state = self.changed.wait_timeout(state, rest)
                .unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
    }
}

/// A connection without an exchange. Its TLS sending direction gets a short
/// time of its own to close.
fn retire(mut connection: Connection) {
    // The time of the last request may be over. Keep the socket's existing
    // write timeout.
    connection.clock.set(Deadline::from(Instant::now() + Duration::from_secs(1)), &Arc::default());
    if connection.stream.close().is_ok()
        && connection.stream.protocol().is_some()
        && !connection.stream.peer_closed()
    {
        // The peer may already have sent close_notify after the framed
        // response. Consume it before retiring the socket so Windows does
        // not reset a connection with unread authenticated alert bytes.
        // Give an unresponsive peer only one socket poll after our alert.
        connection.clock.set(Deadline::from(Instant::now() + POLL_TIMEOUT), &Arc::default());
        let _ = connection.stream.read(&mut [0]);
    }
}

/// A connection at work, or the place for one that is being opened.
pub(super) struct Lease<'p> {
    connections: &'p Connections,
    key: Key,
    cleared: u64,
    pub connection: Option<Connection>,
    pub reused: bool,
}

impl Lease<'_> {
    /// Leave the connection to the next request.
    pub(super) fn retain(mut self) {
        let Some(connection) = self.connection.take() else { return; };
        // The next request brings its own time and its own way to stop.
        connection.clock.rest();
        let mut state = self.connections.0.lock();
        if state.over || state.cleared != self.cleared {
            state.leaving.push(connection);
        } else {
            state.idle.push(Idle { connection, since: Instant::now() });
            if state.idle.len() > MAX_IDLE {
                let first = state.idle.remove(0);
                state.leaving.push(first.connection);
            }
        }
        self.connections.look_after(state);
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        // No network I/O here. A failed or cancelled exchange leaves nothing
        // that another request could use.
        self.connection.take();
        let mut state = self.connections.0.lock();
        state.end(&self.key);
        if state.queued > 0 { self.connections.0.changed.notify_all(); }
    }
}

impl Pool<'_> {
    /// Requests without the session of a browser share within their load.
    fn connections(&self) -> &Connections {
        self.cookies.as_ref().map_or(&self.own, |cookies| cookies.connections())
    }

    pub(super) fn acquire(
        &self,
        url: &HttpUrl,
        wanted: &Wanted,
        deadline: Deadline<'_>,
        events: &mut Vec<String>,
        trace: &network_trace::Ticket,
    ) -> Result<Lease<'_>, String> {
        trace.phase(PhaseKind::Queue);
        let connections = self.connections();
        let mut state = connections.0.lock();
        let mut told = false;
        loop {
            super::check(self.cancel, deadline).map_err(|error| if told && !self.cancel.load(std::sync::atomic::Ordering::Acquire) {
                format!("{error} All {PER_SERVER} connections to this server were in use.")
            } else { error })?;
            state.dismiss(|idle| idle.since.elapsed() >= IDLE_TIME);
            let busy = state.busy(&wanted.key);
            let room = busy < PER_SERVER || wanted.visit;
            let found = state.idle.iter().rposition(|idle| room && wanted.reuse
                && idle.connection.key == wanted.key
                && (!wanted.public_only || idle.connection.public_address_checked)
                && (wanted.repeatable || idle.since.elapsed() < RECENT));
            if let Some(at) = found {
                let idle = state.idle.remove(at);
                // Bytes already waiting cannot belong to a request that has
                // not been sent. Also reject closed sockets before sending.
                // TLS control records may conservatively cost a reconnect.
                if !idle.connection.stream.idle_usable() {
                    events.push("HTTP pool discarded an idle connection with pending data or a closed transport.".into());
                    continue;
                }
                state.start(&wanted.key);
                let cleared = state.cleared;
                drop(state);
                idle.connection.clock.set(deadline, self.cancel);
                idle.connection.io.reset();
                events.push(format!("HTTP pool reused {} connection.",
                    idle.connection.stream.protocol().unwrap_or("TCP")));
                trace.end_phase();
                return Ok(Lease { connections, key: wanted.key.clone(), cleared, connection: Some(idle.connection), reused: true });
            }
            if room {
                // Those that wait did not suit this request. They make room.
                let mut spare = PER_SERVER.saturating_sub(busy + 1);
                state.dismiss(|idle| idle.connection.key == wanted.key && match spare {
                    0 => true,
                    _ => { spare -= 1; false }
                });
                state.start(&wanted.key);
                let cleared = state.cleared;
                connections.look_after(state);
                let mut lease = Lease { connections, key: wanted.key.clone(), cleared, connection: None, reused: false };
                let clock = Arc::new(Clock::default());
                clock.set(deadline, self.cancel);
                let io = Arc::new(ExchangeIo::default());
                trace.end_phase();
                let stream = open(url, self.trust, self.cancel, deadline, clock.clone(), io.clone(),
                    events, trace, wanted.public_only, self.network.document_access(wanted.visit)?.as_ref())?;
                io.reset(); // Handshake bytes are not HTTP response bytes.
                lease.connection = Some(Connection {
                    key: wanted.key.clone(),
                    public_address_checked: wanted.public_only,
                    stream,
                    clock,
                    io,
                });
                return Ok(lease);
            }
            if !told {
                told = true;
                events.push(format!("All {PER_SERVER} connections to this server are in use; the request waits."));
            }
            let rest = deadline.hard.saturating_duration_since(Instant::now());
            state.queued += 1;
            state = connections.0.changed.wait_timeout(state, POLL_TIMEOUT.min(rest))
                .unwrap_or_else(std::sync::PoisonError::into_inner).0;
            state.queued -= 1;
        }
    }
}

#[cfg(test)]
#[path = "http_pool_tests.rs"]
mod tests;
