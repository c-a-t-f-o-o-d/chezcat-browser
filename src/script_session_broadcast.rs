//! Session-local transport of serialized BroadcastChannel payloads.
//! Only the receiving page thread may reconstruct values or run listeners.
use crate::app::session::TabId;
use crate::dom_string::DomString;
use crate::javascript::{MessageSnapshot, Value};
use crate::loader::Wake;
use crate::session_history::StateGraph;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

// This storage lives outside individual scripting heaps. Its own bound applies
// even if deliveries are never polled, across both members and pending payloads.
const RETAINED_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct DocumentId {
    pub tab: TabId,
    pub epoch: u64,
}


#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    document: DocumentId,
    channel: u32,
}

struct Member {
    target: Target,
    name: DomString,
    origin: Arc<str>,
    connected: Option<Arc<AtomicBool>>,
    bytes: usize,
}

fn is_connected(connection: &Option<Arc<AtomicBool>>) -> bool {
    connection.as_ref().is_none_or(|connection| connection.load(Ordering::Acquire))
}

pub(super) enum Payload {
    Primitive(Value),
    Graph(Arc<StateGraph>),
}

impl Payload {
    fn copy(snapshot: &MessageSnapshot<'_>) -> Result<(Self, usize), String> {
        match snapshot {
            MessageSnapshot::Primitive(value @ (Value::Undefined | Value::Null | Value::Bool(_)
            | Value::Number(_) | Value::BigInt(_) | Value::String(_) | Value::StringUnits(_))) => {
                let owned = super::retained_storage::copy_value(value)?;
                let bytes = super::retained_storage::value_bytes(&owned);
                Ok((Self::Primitive(owned), bytes))
            }
            MessageSnapshot::Graph(graph) => Ok((Self::Graph(graph.clone()), graph.payload_bytes())),
            _ => Err("BroadcastChannel payload contains a realm-owned handle.".into()),
        }
    }
}

pub(super) struct Delivery {
    pub channel: u32,
    pub origin: Arc<str>,
    pub payload: Arc<Payload>,
    _in_flight: Flight,
}

// Queued ownership is charged under the router lock. This lease keeps the same
// payload charge live after dequeue and releases it even during cancellation.
struct Flight {
    bytes: usize,
    total: Arc<AtomicUsize>,
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.total.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

struct Pending {
    channel: u32,
    connected: Option<Arc<AtomicBool>>,
    origin: Arc<str>,
    payload: Arc<Payload>,
    queued: Instant,
    bytes: usize,
}

struct Inbox {
    document: DocumentId,
    wake: Wake,
    pending: VecDeque<Pending>,
}

#[derive(Default)]
struct State {
    members: Vec<Member>,
    inboxes: Vec<Inbox>,
    // Variable payloads are tracked separately from allocated collection slots.
    bytes: usize,
}

impl State {
    fn deadline(&self, document: DocumentId) -> Option<Instant> {
        Some(self.inboxes.iter().find(|inbox| inbox.document == document)?.pending.front()?.queued)
    }

    fn available(&self, in_flight: &AtomicUsize) -> usize {
        let inbox_slots = self.inboxes.iter()
            .map(|inbox| inbox.pending.capacity() * size_of::<Pending>()).sum::<usize>();
        RETAINED_LIMIT.saturating_sub(self.bytes + inbox_slots +
            self.members.capacity() * size_of::<Member>() +
            self.inboxes.capacity() * size_of::<Inbox>() +
            in_flight.load(Ordering::Acquire))
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    in_flight: Arc<AtomicUsize>,
}

impl Shared {
    fn lease(&self, bytes: usize) -> Flight {
        self.in_flight.fetch_add(bytes, Ordering::AcqRel);
        Flight { bytes, total: self.in_flight.clone() }
    }

    fn scratch<T>(&self, count: usize, available: usize) -> Result<(Flight, Vec<T>), String> {
        if count.saturating_mul(size_of::<T>()) > available {
            return Err("BroadcastChannel fanout storage exceeds allowance.".into());
        }
        let mut buffer = Vec::new();
        buffer.try_reserve_exact(count).map_err(|_| "Could not reserve BroadcastChannel fanout storage.")?;
        let bytes = buffer.capacity().saturating_mul(size_of::<T>());
        if bytes > available {
            return Err("BroadcastChannel fanout allocation exceeds allowance.".into());
        }
        Ok((self.lease(bytes), buffer))
    }
}

#[derive(Clone, Default)]
pub(crate) struct Router(Arc<Shared>);

pub(crate) struct DocumentRoute {
    router: Router,
    document: DocumentId,
    wake: Wake,
}

impl Router {
    pub(crate) fn document(&self, document: DocumentId, wake: Wake) -> DocumentRoute {
        DocumentRoute { router: self.clone(), document, wake }
    }

    pub(crate) fn native_deadline(&self, document: DocumentId) -> Option<Instant> {
        match self.0.state.try_lock() {
            Ok(state) => state.deadline(document),
            // The UI schedules another opportunity without waiting for workers.
            // Publication also wakes the owning tab after releasing this lock.
            Err(TryLockError::WouldBlock) => Some(Instant::now() + Duration::from_millis(2)),
            Err(TryLockError::Poisoned(_)) => None,
        }
    }
}

fn grow<T>(items: &mut Vec<T>, available: usize) -> Result<(), String> {
    let old = items.capacity() * size_of::<T>();
    // Charge both allocations while the old and replacement buffers coexist.
    let (next, _) = super::retained_storage::grow(items, 1, available.saturating_sub(old))?;
    if let Some(mut next) = next {
        next.append(items);
        *items = next;
    }
    Ok(())
}

fn reserve_pending(queue: &mut VecDeque<Pending>, additional: usize, available: usize) -> Result<(), String> {
    let needed = queue.len().checked_add(additional).ok_or("BroadcastChannel queue size overflow.")?;
    if needed <= queue.capacity() {
        return Ok(());
    }
    let max_slots = available / size_of::<Pending>();
    if needed > max_slots {
        return Err("BroadcastChannel inbox exceeds retained allowance.".into());
    }
    let capacity = queue.capacity().saturating_mul(2).max(needed).min(max_slots);
    let mut next = VecDeque::new();
    next.try_reserve_exact(capacity).map_err(|_| "Could not reserve BroadcastChannel inbox.")?;
    if next.capacity() > max_slots {
        return Err("BroadcastChannel inbox allocation exceeds retained allowance.".into());
    }
    next.append(queue);
    *queue = next;
    Ok(())
}

impl DocumentRoute {
    fn target(&self, channel: u32) -> Target {
        Target { document: self.document, channel }
    }

    pub(super) fn register(
        &self, channel: u32, name: &DomString, origin: &str, connected: Option<Arc<AtomicBool>>,
    ) -> Result<(), String> {
        let shared = &self.router.0;
        let mut state = shared.state.lock().map_err(|_| "BroadcastChannel routing is unavailable.")?;
        let available = state.available(&shared.in_flight);
        let bytes = name.capacity().saturating_add(origin.len()).saturating_add(size_of::<Arc<str>>());
        if bytes > available {
            return Err("BroadcastChannel session membership exceeds retained allowance.".into());
        }
        let name = name.try_clone()?;
        let bytes = name.capacity() + origin.len() + size_of::<Arc<str>>();
        let available = available.checked_sub(bytes).ok_or("BroadcastChannel membership allocation exceeds allowance.")?;
        grow(&mut state.members, available)?;
        if !state.inboxes.iter().any(|inbox| inbox.document == self.document) {
            let available = state.available(&shared.in_flight).saturating_sub(bytes);
            grow(&mut state.inboxes, available)?;
            state.inboxes.push(Inbox { document: self.document, wake: self.wake.clone(), pending: VecDeque::new() });
        }
        state.members.push(Member { target: self.target(channel), name, origin: Arc::from(origin), connected, bytes });
        state.bytes += bytes;
        Ok(())
    }

    pub(super) fn close(&self, channel: u32) {
        self.prune(|member| member.target.channel == channel, |entry| entry.channel == channel);
    }

    pub(super) fn retire_disconnected(&self) {
        self.prune(|member| !is_connected(&member.connected), |entry| !is_connected(&entry.connected));
    }

    fn prune(&self, retire_member: impl Fn(&Member) -> bool, retire_pending: impl Fn(&Pending) -> bool) {
        let Ok(mut state) = self.router.0.state.lock() else { return };
        let mut removed = 0;
        state.members.retain(|member| {
            let keep = member.target.document != self.document || !retire_member(member);
            if !keep { removed += member.bytes; }
            keep
        });
        if let Some(inbox) = state.inboxes.iter_mut().find(|inbox| inbox.document == self.document) {
            inbox.pending.retain(|entry| {
                let keep = !retire_pending(entry);
                if !keep { removed += entry.bytes; }
                keep
            });
            if inbox.pending.is_empty() {
                inbox.pending = VecDeque::new();
            }
        }
        state.bytes -= removed;
    }

    pub(super) fn post(
        &self, channel: u32, snapshot: &MessageSnapshot<'_>, work: &mut usize,
    ) -> Result<(), String> {
        let shared = &self.router.0;
        let mut state = shared.state.lock().map_err(|_| "BroadcastChannel routing is unavailable.")?;
        let target = self.target(channel);
        let Some(source) = state.members.iter().find(|member| member.target == target && is_connected(&member.connected))
            else { return Ok(()) };
        let scan = state.members.len().saturating_mul(
            source.name.logical_bytes().saturating_add(source.origin.len()).saturating_add(state.inboxes.len())
        ).saturating_mul(3);
        let Some(remaining) = work.checked_sub(scan) else {
            *work = 0;
            return Err("BroadcastChannel session routing work limit reached.".into());
        };
        *work = remaining;
        let matches = |member: &Member| {
            member.target.document.tab != target.document.tab
                && member.origin == source.origin && member.name == source.name && is_connected(&member.connected)
        };
        // There is one inbox per live native document. Routing scratch scales
        // with the browser's tab-owner count instead of the channel count.
        let (_count_charge, mut counts) = shared.scratch::<usize>(state.inboxes.len(), state.available(&shared.in_flight))?;
        counts.resize(state.inboxes.len(), 0);
        for member in state.members.iter().filter(|entry| matches(entry)) {
            let index = state.inboxes.iter().position(|inbox| inbox.document == member.target.document)
                .expect("registered BroadcastChannel inbox");
            counts[index] += 1;
        }
        let count: usize = counts.iter().sum();
        if count == 0 {
            return Ok(());
        }
        let payload_bound = match snapshot {
            MessageSnapshot::Primitive(value) => value.bytes(),
            MessageSnapshot::Graph(graph) => graph.payload_bytes(),
            MessageSnapshot::Port(_) => return Err("BroadcastChannel cannot transfer a MessagePort.".into()),
        };
        let shared_bytes = source.origin.len() + size_of::<Payload>() + 2 * size_of::<usize>();
        let (_wake_charge, mut wakes) = shared.scratch::<Wake>(state.inboxes.len(), state.available(&shared.in_flight))?;
        let payload_allowance = state.available(&shared.in_flight);
        if payload_bound.saturating_add(shared_bytes).saturating_mul(count) > payload_allowance {
            return Err("BroadcastChannel session delivery exceeds retained allowance.".into());
        }
        let (payload, payload_bytes) = Payload::copy(snapshot)?;
        let per_recipient = payload_bytes + shared_bytes;
        let new_bytes = per_recipient.checked_mul(count).filter(|bytes| *bytes <= payload_allowance)
            .ok_or("BroadcastChannel session payload allocation exceeds allowance.")?;
        let origin = source.origin.clone();
        // Stage each inbox's slots before publishing any task. An allocation
        // retained after a later refusal stays charged as allocated capacity.
        let mut available = payload_allowance - new_bytes;
        let State { inboxes, members, bytes } = &mut *state;
        let source = members.iter().find(|member| member.target == target).expect("sender membership");
        for (inbox, additional) in inboxes.iter_mut().zip(counts) {
            if additional != 0 {
                let before = inbox.pending.capacity();
                reserve_pending(&mut inbox.pending, additional, available)?;
                available -= (inbox.pending.capacity() - before) * size_of::<Pending>();
                wakes.push(inbox.wake.clone());
            }
        }
        let queued = Instant::now();
        let payload = Arc::new(payload);
        for member in members.iter().filter(|member| {
            member.target.document.tab != target.document.tab && member.origin == origin
                && member.name == source.name && is_connected(&member.connected)
        }) {
            let inbox = inboxes.iter_mut().find(|inbox| inbox.document == member.target.document)
                .expect("reserved BroadcastChannel inbox");
            inbox.pending.push_back(Pending {
                channel: member.target.channel, connected: member.connected.clone(), origin: origin.clone(),
                payload: payload.clone(), queued, bytes: per_recipient,
            });
            *bytes += per_recipient;
        }
        drop(state);
        for wake in wakes {
            wake();
        }
        Ok(())
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.router.0.state.lock().ok()?.deadline(self.document)
    }

    pub(super) fn take_due(&self, now: Instant, cancelled: impl FnOnce() -> bool) -> Option<Delivery> {
        let shared = &self.router.0;
        let mut state = shared.state.lock().ok()?;
        let inbox = state.inboxes.iter_mut().find(|inbox| inbox.document == self.document)?;
        // An interrupted provisional navigation must leave the admitted
        // document's unopened task available for a same-document resume.
        if inbox.pending.front()?.queued > now || cancelled() {
            return None;
        }
        let entry = inbox.pending.pop_front()?;
        if inbox.pending.is_empty() {
            inbox.pending = VecDeque::new();
        }
        let charge = shared.lease(entry.bytes);
        state.bytes -= entry.bytes;
        Some(Delivery { channel: entry.channel, origin: entry.origin, payload: entry.payload, _in_flight: charge })
    }

    pub(super) fn clear(&self) {
        let Ok(mut state) = self.router.0.state.lock() else { return };
        let mut removed = 0;
        if let Some(index) = state.inboxes.iter().position(|inbox| inbox.document == self.document) {
            removed += state.inboxes.swap_remove(index).pending.into_iter().map(|entry| entry.bytes).sum::<usize>();
        }
        state.members.retain(|entry| {
            let keep = entry.target.document != self.document;
            if !keep { removed += entry.bytes; }
            keep
        });
        if state.members.is_empty() { state.members = Vec::new(); }
        if state.inboxes.is_empty() { state.inboxes = Vec::new(); }
        state.bytes -= removed;
    }
}

impl Drop for DocumentRoute {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::app::session::{Limits, Session};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn session_broadcast_inbox_capacity_remains_charged_while_partially_drained() {
        let session = Session::adopt(Box::new(App::new()), Limits::default()).ok().unwrap();
        let tab = session.active(session.window_ids().next().unwrap()).unwrap().unwrap();
        let mut state = State { inboxes: vec![Inbox {
            document: DocumentId { tab, epoch: 1 },
            wake: Arc::new(|| {}),
            pending: VecDeque::new(),
        }], ..State::default() };
        let shared = Shared::default();
        let counter = &shared.in_flight;
        let before = state.available(counter);
        assert!(shared.scratch::<Wake>(2, size_of::<Wake>()).is_err());
        let (charge, wakes) = shared.scratch::<Wake>(2, before).unwrap();
        assert_eq!(state.available(counter), before - wakes.capacity() * size_of::<Wake>());
        drop(wakes);
        drop(charge);
        assert_eq!(state.available(counter), before);
        reserve_pending(&mut state.inboxes[0].pending, 256, before).unwrap();
        let held = state.inboxes[0].pending.capacity() * size_of::<Pending>();
        assert_eq!(state.available(&counter), before - held);
        let entry = Pending {
            channel: 0, connected: None, origin: Arc::from("http://example.invalid"),
            payload: Arc::new(Payload::Primitive(Value::Null)),
            queued: Instant::now(), bytes: 0,
        };
        state.inboxes[0].pending.push_back(entry);
        assert_eq!(state.available(&counter), before - held);
        assert!(reserve_pending(&mut state.inboxes[0].pending, 512, 0).is_err());
        assert_eq!(state.inboxes[0].pending.len(), 1);
        assert_eq!(state.available(&counter), before - held);
    }

    #[test]
    fn session_broadcast_refusal_close_and_retirement_preserve_other_inboxes() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).ok().unwrap();
        let window = session.window_ids().next().unwrap();
        let source = session.active(window).unwrap().unwrap();
        let target = session.new_tab(window).unwrap();
        let other = session.new_tab(window).unwrap();
        let router = Router::default();
        let awake = Arc::new(AtomicUsize::new(0));
        let wake: Wake = Arc::new({
            let awake = awake.clone();
            move || { awake.fetch_add(1, Ordering::Relaxed); }
        });
        let sender = router.document(DocumentId { tab: source, epoch: 1 }, wake.clone());
        let receiver = router.document(DocumentId { tab: target, epoch: 1 }, wake.clone());
        let another = router.document(DocumentId { tab: other, epoch: 1 }, wake.clone());
        let name = DomString::from("test".to_owned());
        for route in [&sender, &receiver, &another] {
            route.register(1, &name, "http://example.invalid", None).unwrap();
        }
        // A busy worker must not block the browser's native scheduler.
        {
            let busy = router.0.state.lock().unwrap();
            assert!(router.native_deadline(receiver.document).is_some());
            drop(busy);
        }
        let connection = Arc::new(AtomicBool::new(true));
        receiver.register(2, &name, "http://example.invalid", Some(connection.clone())).unwrap();
        let value = Value::String("retained".to_owned());
        let snapshot = MessageSnapshot::Primitive(&value);
        let mut work = usize::MAX;
        sender.post(1, &snapshot, &mut work).unwrap();
        assert_eq!(awake.load(Ordering::Relaxed), 2);
        let used = router.0.state.lock().unwrap().bytes;
        router.0.state.lock().unwrap().bytes = RETAINED_LIMIT - 1;
        assert!(sender.post(1, &snapshot, &mut work).is_err());
        assert_eq!(awake.load(Ordering::Relaxed), 2);
        router.0.state.lock().unwrap().bytes = used;
        assert!(sender.post(1, &snapshot, &mut 0).is_err());
        assert_eq!(awake.load(Ordering::Relaxed), 2);

        // Revocation happens before deferred physical removal. The child can
        // no longer publish, and another fanout skips that child's channel.
        connection.store(false, Ordering::Release);
        receiver.post(2, &snapshot, &mut work).unwrap();
        assert_eq!(awake.load(Ordering::Relaxed), 2);
        sender.post(1, &snapshot, &mut work).unwrap();
        assert_eq!(awake.load(Ordering::Relaxed), 4);
        {
            let state = router.0.state.lock().unwrap();
            let inbox = state.inboxes.iter().find(|inbox| inbox.document == receiver.document).unwrap();
            assert_eq!(inbox.pending.iter().filter(|entry| entry.channel == 2).count(), 1);
            assert_eq!(inbox.pending.iter().filter(|entry| entry.channel == 1).count(), 2);
        }
        let before_prune = router.0.state.lock().unwrap().bytes;
        receiver.retire_disconnected();
        {
            let state = router.0.state.lock().unwrap();
            assert!(state.bytes < before_prune);
            let inbox = state.inboxes.iter().find(|inbox| inbox.document == receiver.document).unwrap();
            assert_eq!(inbox.pending.len(), 2);
            assert!(inbox.pending.iter().all(|entry| entry.channel == 1));
        }
        receiver.close(1);
        assert!(receiver.take_due(Instant::now(), || false).is_none());
        drop(another);
        let replacement = router.document(DocumentId { tab: other, epoch: 2 }, wake);
        replacement.register(1, &name, "http://example.invalid", None).unwrap();
        assert!(replacement.take_due(Instant::now(), || false).is_none());
        sender.post(1, &snapshot, &mut work).unwrap();
        assert_eq!(awake.load(Ordering::Relaxed), 5);
        let cancelled = crate::javascript::ExecutionInterrupt::new();
        cancelled.cancel();
        assert!(replacement.take_due(Instant::now(), || cancelled.is_cancelled()).is_none());
        let received = replacement.take_due(Instant::now(), || false).unwrap();
        assert!(matches!(received.payload.as_ref(), Payload::Primitive(Value::String(s)) if s == "retained"));
        assert!(replacement.take_due(Instant::now(), || false).is_none());
        let charged = router.0.in_flight.load(Ordering::Acquire);
        assert!(charged > 0);
        drop(received);
        assert_eq!(router.0.in_flight.load(Ordering::Acquire), 0);

        drop((sender, receiver, replacement));
        let state = router.0.state.lock().unwrap();
        assert_eq!(state.bytes, 0);
        assert!(state.members.is_empty() && state.inboxes.is_empty());
    }
}
