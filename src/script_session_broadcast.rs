//! Session-local transport of serialized BroadcastChannel payloads.
//! Only the receiving page thread may reconstruct values or run listeners.
use crate::app::session::TabId;
use crate::dom_string::DomString;
use crate::javascript::{MessageSnapshot, Value};
use crate::loader::Wake;
use crate::session_history::StateGraph;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Instant;

// This storage lives outside individual scripting heaps. Its own bound applies
// even if deliveries are never polled, across both members and pending payloads.
const RETAINED_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct DocumentId {
    pub tab: TabId,
    pub epoch: u64,
}

impl Hash for DocumentId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // The map is owned by one Session. Equality still compares the full tab ID.
        self.tab.value().hash(state);
        self.epoch.hash(state);
    }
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
    bytes: usize,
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
    pub queued: Instant,
}

struct Pending {
    delivery: Delivery,
    bytes: usize,
}

struct Inbox {
    wake: Wake,
    pending: VecDeque<Pending>,
}

#[derive(Default)]
struct State {
    members: Vec<Member>,
    inboxes: HashMap<DocumentId, Inbox>,
    bytes: usize,
}

#[derive(Clone, Default)]
pub(crate) struct Router(Arc<Mutex<State>>);

pub(crate) struct DocumentRoute {
    router: Router,
    document: DocumentId,
    wake: Wake,
}

impl Router {
    pub(crate) fn document(&self, document: DocumentId, wake: Wake) -> DocumentRoute {
        DocumentRoute { router: self.clone(), document, wake }
    }

    pub(crate) fn deadline(&self, document: DocumentId) -> Option<Instant> {
        Some(self.0.lock().ok()?.inboxes.get(&document)?.pending.front()?.delivery.queued)
    }
}

impl DocumentRoute {
    fn target(&self, channel: u32) -> Target {
        Target { document: self.document, channel }
    }

    pub(super) fn register(&self, channel: u32, name: &DomString, origin: &str) -> Result<(), String> {
        let mut state = self.router.0.lock().map_err(|_| "BroadcastChannel routing is unavailable.")?;
        let bytes = size_of::<Member>().saturating_add(name.capacity()).saturating_add(origin.len());
        if bytes > RETAINED_LIMIT.saturating_sub(state.bytes) {
            return Err("BroadcastChannel session membership exceeds retained allowance.".into());
        }
        let name = name.try_clone()?;
        let bytes = size_of::<Member>() + name.capacity() + origin.len();
        if bytes > RETAINED_LIMIT.saturating_sub(state.bytes) {
            return Err("BroadcastChannel session membership exceeds retained allowance.".into());
        }
        state.members.try_reserve(1).map_err(|_| "Could not reserve BroadcastChannel session membership.")?;
        if !state.inboxes.contains_key(&self.document) {
            state.inboxes.try_reserve(1).map_err(|_| "Could not reserve a BroadcastChannel inbox.")?;
            state.inboxes.insert(self.document, Inbox { wake: self.wake.clone(), pending: VecDeque::new() });
        }
        state.members.push(Member { target: self.target(channel), name, origin: Arc::from(origin), bytes });
        state.bytes += bytes;
        Ok(())
    }

    pub(super) fn close(&self, channel: u32) {
        let Ok(mut state) = self.router.0.lock() else { return };
        let target = self.target(channel);
        let mut removed = 0;
        state.members.retain(|member| {
            let keep = member.target != target;
            if !keep { removed += member.bytes; }
            keep
        });
        if let Some(inbox) = state.inboxes.get_mut(&self.document) {
            inbox.pending.retain(|entry| {
                let keep = entry.delivery.channel != channel;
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
        let mut state = self.router.0.lock().map_err(|_| "BroadcastChannel routing is unavailable.")?;
        let target = self.target(channel);
        let Some(source) = state.members.iter().find(|member| member.target == target) else { return Ok(()) };
        // Charge both membership passes, including worst-case name/origin comparisons.
        let scan = state.members.len().saturating_mul(
            source.name.logical_bytes().saturating_add(source.origin.len()).saturating_add(1)
        ).saturating_mul(2);
        *work = work.checked_sub(scan).ok_or("BroadcastChannel session routing work limit reached.")?;
        let recipients = || state.members.iter().filter(|member| {
            member.target.document.tab != target.document.tab
                && member.origin == source.origin && member.name == source.name
        });
        let count = recipients().count();
        if count == 0 {
            return Ok(());
        }
        let (payload, payload_bytes) = Payload::copy(snapshot)?;
        let per_recipient = size_of::<Pending>() + payload_bytes + source.origin.len();
        if per_recipient.saturating_mul(count) > RETAINED_LIMIT.saturating_sub(state.bytes) {
            return Err("BroadcastChannel session delivery exceeds retained allowance.".into());
        }
        let due = Instant::now();
        let payload = Arc::new(payload);
        let mut deliveries = Vec::new();
        let mut counts = HashMap::<DocumentId, usize>::new();
        let mut wakes = Vec::new();
        deliveries.try_reserve_exact(count).map_err(|_| "Could not reserve BroadcastChannel fanout.")?;
        counts.try_reserve(state.inboxes.len()).map_err(|_| "Could not reserve BroadcastChannel inbox counts.")?;
        wakes.try_reserve_exact(state.inboxes.len()).map_err(|_| "Could not reserve BroadcastChannel wakes.")?;
        for member in recipients() {
            let delivery = Delivery { channel: member.target.channel, origin: source.origin.clone(), payload: payload.clone(), queued: due };
            deliveries.push((member.target.document, Pending { delivery, bytes: per_recipient }));
            *counts.entry(member.target.document).or_default() += 1;
        }
        for (document, count) in counts {
            let inbox = state.inboxes.get_mut(&document).expect("registered destination inbox");
            inbox.pending.try_reserve_exact(count).map_err(|_| "Could not reserve BroadcastChannel session delivery.")?;
            wakes.push(inbox.wake.clone());
        }
        state.bytes += count * per_recipient;
        for (document, pending) in deliveries {
            state.inboxes.get_mut(&document).expect("reserved destination inbox").pending.push_back(pending);
        }
        drop(state);
        // A mailbox can reenter the scheduler. No routing lock is held here.
        for wake in wakes {
            wake();
        }
        Ok(())
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.router.deadline(self.document)
    }

    pub(super) fn take_due(&self, now: Instant) -> Option<Delivery> {
        let mut state = self.router.0.lock().ok()?;
        let inbox = state.inboxes.get_mut(&self.document)?;
        if inbox.pending.front()?.delivery.queued > now {
            return None;
        }
        let entry = inbox.pending.pop_front()?;
        if inbox.pending.is_empty() {
            inbox.pending = VecDeque::new();
        }
        state.bytes -= entry.bytes;
        Some(entry.delivery)
    }
}

impl DocumentRoute {
    pub(super) fn clear(&self) {
        let Ok(mut state) = self.router.0.lock() else { return };
        let mut removed = state.inboxes.remove(&self.document)
            .map_or(0, |inbox| inbox.pending.into_iter().map(|entry| entry.bytes).sum());
        state.members.retain(|entry| {
            let keep = entry.target.document != self.document;
            if !keep { removed += entry.bytes; }
            keep
        });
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
            route.register(1, &name, "http://example.invalid").unwrap();
        }
        let value = Value::String("retained".to_owned());
        let snapshot = MessageSnapshot::Primitive(&value);
        let mut work = usize::MAX;
        sender.post(1, &snapshot, &mut work).unwrap();
        assert_eq!(awake.load(Ordering::Relaxed), 2);
        let used = router.0.lock().unwrap().bytes;
        router.0.lock().unwrap().bytes = RETAINED_LIMIT - 1;
        assert!(sender.post(1, &snapshot, &mut work).is_err());
        assert_eq!(awake.load(Ordering::Relaxed), 2);
        router.0.lock().unwrap().bytes = used;
        assert!(sender.post(1, &snapshot, &mut 0).is_err());
        assert_eq!(awake.load(Ordering::Relaxed), 2);

        receiver.close(1);
        assert!(receiver.take_due(Instant::now()).is_none());
        drop(another);
        let replacement = router.document(DocumentId { tab: other, epoch: 2 }, wake);
        replacement.register(1, &name, "http://example.invalid").unwrap();
        assert!(replacement.take_due(Instant::now()).is_none());
        sender.post(1, &snapshot, &mut work).unwrap();
        assert_eq!(awake.load(Ordering::Relaxed), 3);
        let received = replacement.take_due(Instant::now()).unwrap();
        assert!(matches!(received.payload.as_ref(), Payload::Primitive(Value::String(s)) if s == "retained"));
        assert!(replacement.take_due(Instant::now()).is_none());

        drop((sender, receiver, replacement));
        let state = router.0.lock().unwrap();
        assert_eq!(state.bytes, 0);
        assert!(state.members.is_empty() && state.inboxes.is_empty());
    }
}
