//! Window, MessagePort and BroadcastChannel tasks in the document event loop.
//! https://html.spec.whatwg.org/multipage/web-messaging.html#channel-messaging
use super::*;
use super::session_broadcast::DocumentRoute;
use crate::javascript::MessageSnapshot;
use crate::javascript::message_channel_interface::*;
use crate::url::Origin;
use std::collections::VecDeque;

const CHANNEL_BASE: u32 = 0x8900_0000;
const PORT_BASE: u32 = 0x8a00_0000;
const ARENA: u32 = PORT_BASE - CHANNEL_BASE;

#[derive(Default)]
pub(super) struct State {
    channels: Vec<Channel>,
    broadcasts: Vec<Broadcast>,
    session: Option<DocumentRoute>,
    session_retirement_due: Option<Instant>,
    // Original wrappers occupy the low end of the arena. Replacement wrappers
    // grow down from the high end. Both share the original arena allowance.
    replacement_wrappers: Vec<ReplacementWrapper>,
    queue: VecDeque<Message>,
    // First started, attached destination in logical deque order. Every queue
    // or port-state mutation maintains this cache; deadline polling never scans.
    ready: Option<usize>,
    // DOM mutations can exhaust the current budget after disconnecting a frame.
    // Dormant ports have no delivery deadline, so schedule their cleanup explicitly.
    blank_retirement_due: Option<Instant>,
}

struct Channel {
    owner: u32,
    ports: [Port; 2],
}

struct Broadcast {
    owner: u32,
    name: DomString,
    closed: bool,
}

#[derive(Default)]
struct Port {
    started: bool,
    detached: bool,
    wrapper: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Endpoint {
    channel: usize,
    side: usize,
}

#[derive(Clone, Copy)]
struct ReplacementWrapper {
    endpoint: Endpoint,
    owner: u32,
}

impl Endpoint {
    fn peer(self) -> Self {
        Self { channel: self.channel, side: 1 - self.side }
    }

    fn original_wrapper(self) -> u32 {
        PORT_BASE + (self.channel * 2 + self.side) as u32
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MessageTarget {
    Window { window: u32, document: u32 },
    Port(Endpoint),
    Broadcast(usize),
}

struct Message {
    // A queued task belongs to a stable endpoint, independent of its wrapper.
    target: MessageTarget,
    queued: Instant,
    data: MessageData,
    ports: Vec<u32>,
    origin: Option<Box<[MessageOrigin; 1]>>,
    // Owned payload only; inline records are paid by deque capacity.
    bytes: usize,
}

enum MessageData {
    Primitive(Value),
    Port(usize),
    Graph(std::sync::Arc<crate::session_history::StateGraph>),
}

struct MessageOrigin {
    source: Option<u32>,
    source_origin: Origin,
    target_accepts_source: bool,
}

impl State {
    pub(super) fn session_deadline(&self) -> Option<Instant> {
        self.session.as_ref()?.deadline()
    }

    pub(super) fn port_count(&self) -> usize {
        self.channels.len() * 2 + self.replacement_wrappers.len()
    }

    #[cfg(test)]
    pub(super) fn registry_storage(&self)->(usize,usize,usize) {
        (self.channels.len(),self.channels.capacity(),size_of::<Channel>())
    }

    pub(super) fn broadcast_count(&self) -> usize {
        self.broadcasts.len()
    }

    fn broadcast_handle(index: usize) -> u32 {
        PORT_BASE - 1 - index as u32
    }

    fn broadcast_index(&self, handle: u32) -> Option<usize> {
        let index = (PORT_BASE - 1).checked_sub(handle)? as usize;
        (index < self.broadcasts.len()).then_some(index)
    }

    fn channel_index(&self, channel: u32) -> Option<usize> {
        channel.checked_sub(CHANNEL_BASE).filter(|&index| index < ARENA)
            .map(|index| index as usize).filter(|&index| index < self.channels.len())
    }

    fn wrapper_binding(&self, wrapper: u32) -> Option<ReplacementWrapper> {
        let index = wrapper.checked_sub(PORT_BASE).filter(|&index| index < ARENA)? as usize;
        if let Some(channel) = self.channels.get(index / 2) {
            let endpoint = Endpoint { channel: index / 2, side: index % 2 };
            return Some(ReplacementWrapper { endpoint, owner: channel.owner });
        }
        self.replacement_wrappers.get(ARENA as usize - 1 - index).copied()
    }

    fn wrapper_endpoint(&self, wrapper: u32) -> Option<Endpoint> {
        self.wrapper_binding(wrapper).map(|binding| binding.endpoint)
    }

    fn port(&self, endpoint: Endpoint) -> &Port {
        &self.channels[endpoint.channel].ports[endpoint.side]
    }

    fn port_mut(&mut self, endpoint: Endpoint) -> &mut Port {
        &mut self.channels[endpoint.channel].ports[endpoint.side]
    }

    // Endpoint tasks follow the current wrapper's document. Older wrappers
    // keep their original realm for access checks and prototype identity.
    fn endpoint_owner(&self, endpoint: Endpoint) -> u32 {
        match self.port(endpoint).wrapper {
            Some(wrapper) => self.replacement_wrappers[(PORT_BASE + ARENA - 1 - wrapper) as usize].owner,
            None => self.channels[endpoint.channel].owner,
        }
    }

    fn current_wrapper(&self, endpoint: Endpoint) -> u32 {
        self.port(endpoint).wrapper.unwrap_or_else(|| endpoint.original_wrapper())
    }

    fn current_endpoint(&self, wrapper: u32) -> Option<Endpoint> {
        self.wrapper_endpoint(wrapper).filter(|endpoint| self.current_wrapper(*endpoint) == wrapper)
    }

    fn message_ready(&self, target: MessageTarget) -> bool {
        match target {
            MessageTarget::Window { .. } => true,
            MessageTarget::Broadcast(index) => !self.broadcasts[index].closed,
            MessageTarget::Port(endpoint) => {
                let port = self.port(endpoint);
                port.started && !port.detached
            }
        }
    }

    fn delivery_wrapper(&self, target: MessageTarget) -> u32 {
        match target {
            MessageTarget::Window { window, .. } => window,
            MessageTarget::Port(endpoint) => self.current_wrapper(endpoint),
            MessageTarget::Broadcast(index) => Self::broadcast_handle(index),
        }
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        let delivery = self.ready.and_then(|index| self.queue.get(index)).map(|message| message.queued);
        delivery.into_iter().chain(self.blank_retirement_due).chain(self.session_retirement_due).min()
    }

    fn retire_wrappers(&mut self, wrappers: &[u32]) {
        for &wrapper in wrappers {
            if let Some(endpoint) = self.current_endpoint(wrapper) {
                self.port_mut(endpoint).detached = true;
            }
        }
    }

    pub(super) fn clear(&mut self) -> usize {
        let mut queue = std::mem::take(&mut self.queue);
        let mut released = queue.capacity() * size_of::<Message>();
        for message in queue.drain(..) {
            self.retire_wrappers(&message.ports);
            released += message.bytes;
        }
        self.ready = None;
        self.blank_retirement_due = None;
        released
    }

}

impl Page {
    pub(crate) fn attach_session_broadcast(&mut self, route: DocumentRoute) {
        self.state.message_channels.session = Some(route);
    }

    pub(super) fn poll_session_broadcast(
        &mut self, doc: &mut Document, forms: &mut Forms, now: Instant,
    ) -> Option<Outcome> {
        let cancelled = || self.state.execution_interrupt.as_ref().is_some_and(|signal| signal.is_cancelled());
        if cancelled() {
            return None;
        }
        let delivery = self.state.message_channels.session.as_ref()?.take_due(now, cancelled)?;
        self.begin_job();
        let before = self.state.errors;
        let mut bridge = Bridge { doc, forms, state: &mut self.state };
        let target = State::broadcast_handle(delivery.channel as usize);
        let channels = &bridge.state.message_channels;
        let owner = channels.broadcasts.get(delivery.channel as usize)
            .and_then(|channel| (!channel.closed).then_some(channel.owner))
            .filter(|&owner| bridge.window_message_endpoint(owner).is_some_and(|(_, current)| *current == delivery.origin));
        if let Some(owner) = owner {
            let value = match delivery.content.as_ref() {
                crate::session_history::Data::Graph(_) => Ok(Value::Undefined),
                content => content.value(),
            };
            let data = match (delivery.content.as_ref(), &value) {
                (crate::session_history::Data::Graph(graph), _) => Ok(crate::javascript::QueuedMessageData::Graph(graph)),
                (_, Ok(value)) => Ok(crate::javascript::QueuedMessageData::Primitive(value)),
                (_, Err(error)) => Err(error.clone()),
            };
            let origin = delivery.origin.to_string();
            let begin = |bridge: &mut Bridge<'_>, event, value: &Value, ports| {
                bridge.begin_message_delivery(target, owner, event, value,
                    Some((&origin, None)), ports)
            };
            let result = data.and_then(|data| if owner == WINDOW {
                self.runtime.invoke_queued_message_with_ports(data, &[], &mut bridge, &mut false, begin)
            } else {
                self.runtime.invoke_child_window_message(owner, data, &[], &mut bridge, &mut false, begin)
            });
            if let Err(error) = result {
                self.state.error("BroadcastChannel message", &error);
            }
            self.microtask_checkpoint(doc, forms);
        }
        Some(Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        })
    }

    pub(super) fn take_session_broadcast(&mut self) -> Option<DocumentRoute> {
        let route = self.state.message_channels.session.take()?;
        route.clear();
        Some(route)
    }

    pub(super) fn retire_session_broadcast(&mut self) {
        self.state.message_channels.session = None;
    }

    pub(super) fn clear_message_tasks(&mut self) {
        self.state.retained -= self.state.message_channels.clear();
    }

    pub(super) fn poll_message_task(&mut self, doc: &mut Document, forms: &mut Forms, now: Instant) -> Option<Outcome> {
        if self.state.message_channels.session_retirement_due.is_some_and(|due| due <= now) {
            let channels = &mut self.state.message_channels;
            channels.session_retirement_due = None;
            let bridge = Bridge { doc, forms, state: &mut self.state };
            let channels = &bridge.state.message_channels;
            if let Some(route) = &channels.session {
                // The channels of a removed frame hear and say nothing more.
                for (index, channel) in channels.broadcasts.iter().enumerate() {
                    if !bridge.message_owner_active(channel.owner) { route.close(index as u32); }
                }
            }
            return Some(Outcome::default());
        }
        if self.state.message_channels.blank_retirement_due.is_some_and(|due| due <= now) {
            self.begin_job();
            let mut bridge = Bridge { doc, forms, state: &mut self.state };
            let errors = if let Err(error) = bridge.retire_inactive_message_tasks(false) {
                bridge.state.error("MessagePort retirement", &error);
                1
            } else {
                0
            };
            return Some(Outcome { errors, ..Outcome::default() });
        }
        let index=self.state.message_channels.ready?;
        if self.state.message_channels.queue.get(index)?.queued>now{return None;}
        self.begin_job();
        let prepared=(||->Result<Option<usize>,String> {
            let len=self.state.message_channels.queue.len();
            let moved=index.min(len-index-1);
            self.state.work(moved.saturating_add(1))?;
            self.state.copies(moved.saturating_mul(size_of::<Message>()))?;
            // Earlier entries were ineligible before removal and no port state
            // has changed. Only the suffix can supply the next eligible task.
            let mut next=index+1;
            while next<len {
                self.state.work(1)?;
                if self.state.message_channels.message_ready(self.state.message_channels.queue[next].target){return Ok(Some(next-1));}
                next+=1;
            }
            Ok(None)
        })();
        let ready=match prepared {
            Ok(ready)=>ready,
            Err(error)=>{
                self.clear_message_tasks();self.runtime.cancel_microtasks();self.cancel_media_selection();
                self.state.error("MessagePort dispatch",&error);return Some(Outcome{errors:1,..Outcome::default()});
            }
        };
        let message=self.state.message_channels.queue.remove(index).unwrap();
        self.state.message_channels.ready=ready;
        let before = self.state.errors;
        let mut ports_observed = false;
        let origin = message.origin.as_deref().map(|[origin]| origin.source_origin.to_string());
        let result = (|| {
            let mut bridge = Bridge { doc, forms, state: &mut self.state };
            let sender = if let Some([sender]) = message.origin.as_deref() {
                if !bridge.message_origin_matches(message.target, sender)? { return Ok(()); }
                origin.as_deref().map(|origin| (origin, sender.source))
            } else { None };
            let data = match &message.data {
                MessageData::Primitive(value) => crate::javascript::QueuedMessageData::Primitive(value),
                MessageData::Port(index) => crate::javascript::QueuedMessageData::Port(*index),
                MessageData::Graph(graph) => crate::javascript::QueuedMessageData::Graph(graph),
            };
            let target = bridge.state.message_channels.delivery_wrapper(message.target);
            let owner = match message.target {
                MessageTarget::Window { window, .. } => window,
                MessageTarget::Port(endpoint) => bridge.state.message_channels.endpoint_owner(endpoint),
                MessageTarget::Broadcast(index) => bridge.state.message_channels.broadcasts[index].owner,
            };
            if !bridge.message_owner_active(owner) { return Ok(()); }
            let begin = |bridge: &mut Bridge<'_>, event, value: &Value, ports| {
                bridge.begin_message_delivery(target, owner, event, value, sender, ports)
            };
            if owner != WINDOW {
                self.runtime.invoke_child_window_message(
                    owner, data, &message.ports, &mut bridge, &mut ports_observed, begin,
                )
            } else {
                self.runtime.invoke_queued_message_with_ports(
                    data, &message.ports, &mut bridge, &mut ports_observed, begin,
                )
            }
        })();
        let label = match message.target {
            MessageTarget::Window { .. } => "Window message",
            MessageTarget::Port(_) => "MessagePort message",
            MessageTarget::Broadcast(_) => "BroadcastChannel message",
        };
        let payload=message.bytes;
        if !ports_observed && !message.ports.is_empty() {
            Bridge { doc, forms, state: &mut self.state }.discard_message_ports(&message.ports);
        }
        drop(message);
        self.state.retained-=payload;
        if let Err(error) = result { self.state.error(label, &error); }
        self.microtask_checkpoint(doc, forms);
        Some(Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        })
    }
}

impl Bridge<'_> {
    fn message_owner_active(&self, owner: u32) -> bool {
        !self.state.retiring && self.state.enabled && self.doc.scripting_enabled
            && (owner == WINDOW || self.child_frame_document_active(owner))
    }

    pub(super) fn message_port_owner(&self, object: u32) -> Option<u32> {
        let channels = &self.state.message_channels;
        channels.wrapper_binding(object).map(|binding| binding.owner)
    }

    pub(super) fn broadcast_owner(&self, object: u32) -> Option<u32> {
        let channels = &self.state.message_channels;
        channels.broadcast_index(object).map(|index| channels.broadcasts[index].owner)
    }

    pub(super) fn message_instance(&self, object: u32) -> Option<(u32, &'static str)> {
        if let Some(owner) = self.broadcast_owner(object) { return Some((owner, BROADCAST)); }
        if let Some(owner) = self.message_port_owner(object) { return Some((owner, PORT)); }
        let channels = &self.state.message_channels;
        channels.channel_index(object).map(|index| (channels.channels[index].owner, CHANNEL))
    }

    pub(super) fn message_handler_event(&self, object: u32, property: &str) -> Option<&'static str> {
        let event = match property {
            "onmessage" => "message",
            "onmessageerror" => "messageerror",
            _ => return None,
        };
        (object == WINDOW || self.frame_context(object).is_some() || self.message_port_owner(object).is_some()
            || self.broadcast_owner(object).is_some()).then_some(event)
    }

    pub(super) fn matches_message_receiver(&self, object: u32, method: &str) -> bool {
        match method {
            PORT1 | PORT2 => self.message_instance(object).is_some_and(|(_, interface)| interface == CHANNEL),
            POST | START | CLOSE | MESSAGE | SET_MESSAGE | MESSAGE_ERROR | SET_MESSAGE_ERROR => self.message_port_owner(object).is_some(),
            BROADCAST_NAME | BROADCAST_POST | BROADCAST_CLOSE | BROADCAST_MESSAGE
            | BROADCAST_SET_MESSAGE | BROADCAST_ERROR | BROADCAST_SET_ERROR => self.broadcast_owner(object).is_some(),
            DATA | ORIGIN | SOURCE | LAST_ID | PORTS | INIT => self.message_event_receiver(object),
            _ => false,
        }
    }

    pub(super) fn validate_message_call(&self, object: u32, method: &str, args: &[Value])
        -> Result<(), (&'static str, String)>
    {
        if method == BROADCAST && self.message_owner_active(object) {
            return if args.is_empty() { Err(("TypeError", "BroadcastChannel requires a name.".into())) } else { Ok(()) };
        }
        if matches!(method, CHANNEL | EVENT) && (object == WINDOW || self.frame_context(object).is_some()) {
            return Ok(());
        }
        if !self.matches_message_receiver(object, method) {
            return Err(("TypeError", "Message operation requires a genuine receiver.".into()));
        }
        if matches!(method, POST | START | SET_MESSAGE | SET_MESSAGE_ERROR)
            && self.message_port_owner(object).is_some_and(|owner| owner != WINDOW && !self.message_owner_active(owner))
        {
            return Err(("InvalidStateError", "MessagePort owner document has retired.".into()));
        }
        if matches!(method, POST | BROADCAST_POST) && args.is_empty() {
            return Err(("TypeError", "postMessage requires a message.".into()));
        }
        if method == BROADCAST_POST {
            let channels = &self.state.message_channels;
            let channel = &channels.broadcasts[channels.broadcast_index(object).unwrap()];
            if self.message_owner_active(channel.owner) && channel.closed {
                return Err(("InvalidStateError", "BroadcastChannel is closed.".into()));
            }
        }
        Ok(())
    }

    pub(super) fn message_call(&mut self, object: u32, method: &str, args: &[Value]) -> Result<Value, String> {
        self.validate_message_call(object, method, args).map_err(|(_, message)| message)?;
        if method == POST {
            // Direct host callers can post primitives without a language runtime.
            // Script calls use the converted, typed snapshot path.
            if args.get(1).is_some_and(|value| !matches!(value, Value::Null | Value::Undefined))
                || matches!(args[0], Value::Object(_) | Value::Host(_) | Value::Function(_) | Value::Symbol(_))
            {
                return Err("MessagePort posting requires runtime serialization.".into());
            }
            self.post_message(object, MessageSnapshot::Primitive(&args[0]))?;
            return Ok(Value::Undefined);
        }
        self.state.work(1)?;
        match method {
            CHANNEL => self.create_message_channel(object),
            BROADCAST => self.create_broadcast_channel(object, &args[0]),
            BROADCAST_NAME => {
                let index = self.state.message_channels.broadcast_index(object).unwrap();
                let name = &self.state.message_channels.broadcasts[index].name;
                self.state.copies(name.logical_bytes())?;
                Self::dom_string_copy(&self.state.message_channels.broadcasts[index].name)
            }
            BROADCAST_POST => Err("BroadcastChannel posting requires runtime serialization.".into()),
            BROADCAST_CLOSE => {
                let index = self.state.message_channels.broadcast_index(object).unwrap();
                if !self.state.message_channels.broadcasts[index].closed {
                    self.state.message_channels.broadcasts[index].closed = true;
                    if let Some(route) = &self.state.message_channels.session {
                        route.close(index as u32);
                    }
                    self.retire_blank_window_message_tasks();
                }
                Ok(Value::Undefined)
            }
            BROADCAST_MESSAGE | BROADCAST_ERROR => {
                let name = if method == BROADCAST_MESSAGE { "onmessage" } else { "onmessageerror" };
                Ok(self.handler(object, name)?.unwrap_or(Value::Null))
            }
            BROADCAST_SET_MESSAGE | BROADCAST_SET_ERROR => {
                let name = if method == BROADCAST_SET_MESSAGE { "onmessage" } else { "onmessageerror" };
                let value = args.first().filter(|value| matches!(value, Value::Function(_))).cloned().unwrap_or(Value::Null);
                self.set_handler(object, name, value)?;
                Ok(Value::Undefined)
            }
            EVENT | INIT => self.apply_message_event_init(object, method == INIT, args),
            PORT1 | PORT2 => {
                let index = self.state.message_channels.channel_index(object).unwrap();
                Ok(Value::Host(PORT_BASE + 2 * index as u32 + u32::from(method == PORT2)))
            }
            START => {
                let ready=self.prepare_message_start(object)?;
                self.commit_message_start(object,ready);
                Ok(Value::Undefined)
            }
            CLOSE => {
                if let Some(endpoint) = self.state.message_channels.current_endpoint(object) {
                    if !self.state.message_channels.port(endpoint).detached {
                        let len = self.state.message_channels.queue.len();
                        self.state.work(len.saturating_mul(2).saturating_add(1))?;
                        self.state.copies(len.saturating_mul(size_of::<Message>()))?;
                        self.state.message_channels.port_mut(endpoint).detached = true;
                        self.retire_inactive_message_tasks(true)?;
                    }
                }
                Ok(Value::Undefined)
            }
            MESSAGE => Ok(self.handler(object, "onmessage")?.unwrap_or(Value::Null)),
            MESSAGE_ERROR => Ok(self.handler(object, "onmessageerror")?.unwrap_or(Value::Null)),
            SET_MESSAGE => {
                let value = args.first().filter(|value| matches!(value, Value::Function(_))).cloned().unwrap_or(Value::Null);
                let ready=self.prepare_message_start(object)?;
                self.set_handler(object, "onmessage", value)?;
                self.commit_message_start(object,ready);
                Ok(Value::Undefined)
            }
            SET_MESSAGE_ERROR => {
                let value = args.first().filter(|value| matches!(value, Value::Function(_))).cloned().unwrap_or(Value::Null);
                self.set_handler(object, "onmessageerror", value)?;
                Ok(Value::Undefined)
            }
            DATA => self.message_event_data(object),
            ORIGIN | SOURCE | LAST_ID | PORTS => self.message_event_metadata(object, method),
            _ => Err("Unsupported message operation.".into()),
        }
    }

    fn create_broadcast_channel(&mut self, owner: u32, name: &Value) -> Result<Value, String> {
        let channels = &self.state.message_channels;
        if self.event_target_count_refused(1) || channels.channels.len() + channels.broadcasts.len() >= ARENA as usize {
            return Err("BroadcastChannel target limit reached.".into());
        }
        let name = self.dom_text(name)?;
        let session_admitted = self.state.message_channels.session.is_some() && self.window_message_endpoint(owner).is_some();
        let available = self.state.retained_limit.saturating_sub(self.state.retained)
            .checked_sub(name.capacity()).ok_or("BroadcastChannel name exceeds retained allowance.")?;
        let records = &self.state.message_channels.broadcasts;
        let (replacement, added) = retained_storage::grow(records, 1, available)?;
        if replacement.is_some() {
            self.state.copies(self.state.message_channels.broadcasts.len() * size_of::<Broadcast>())?;
        }
        let handle = State::broadcast_handle(self.state.message_channels.broadcasts.len());
        if session_admitted {
            let (_, origin) = self.window_message_endpoint(owner).expect("admitted broadcast owner");
            let origin = origin.clone();
            if let Some(route) = &self.state.message_channels.session {
                let signal = self.state.execution_interrupt.clone();
                let index = self.state.message_channels.broadcasts.len() as u32;
                route.register(index, &name, &origin, &mut self.state.host_work, &|| signal.as_ref().is_some_and(|signal| signal.is_cancelled()))?;
            }
        }
        if let Some(mut broadcasts) = replacement {
            broadcasts.append(&mut self.state.message_channels.broadcasts);
            self.state.message_channels.broadcasts = broadcasts;
        }
        self.state.retained += added + name.capacity();
        let records = &mut self.state.message_channels.broadcasts;
        records.push(Broadcast { owner, name, closed: false });
        Ok(Value::Host(handle))
    }

    pub(super) fn broadcast_message_allowance(&self, handle: u32) -> Option<usize> {
        let owner = self.broadcast_owner(handle)?;
        self.message_owner_active(owner).then(|| self.state.retained_limit.saturating_sub(self.state.retained))
    }

    pub(super) fn post_broadcast_message(&mut self, handle: u32, data: MessageSnapshot<'_>) -> Result<(), String> {
        let channels = &self.state.message_channels;
        let Some(source) = channels.broadcast_index(handle) else {
            return Err("BroadcastChannel posting requires a genuine receiver.".into());
        };
        let owner = channels.broadcasts[source].owner;
        if self.window_message_endpoint(owner).is_none() {
            return Ok(());
        }
        // The registry belongs to this top-level scripting state. Within it,
        // require the same committed origin and exact channel name.
        let first = channels.queue.len();
        let ready = channels.ready;
        let count = channels.broadcasts.len();
        let result = (|| {
            for destination in 0..count {
                self.state.work(1)?;
                if source == destination || !self.broadcast_destination_matches(source, destination)? {
                    continue;
                }
                let (_, origin) = self.window_message_endpoint(owner).unwrap();
                let budget = self.state.retained_limit.saturating_sub(self.state.retained);
                if size_of::<MessageOrigin>().saturating_add(origin.bytes()) > budget {
                    return Err("BroadcastChannel origin exceeds retained allowance.".into());
                }
                let origin = Self::message_origin_record(origin, None, true)?;
                let snapshot = match &data {
                    MessageSnapshot::Primitive(value) => MessageSnapshot::Primitive(value),
                    MessageSnapshot::Graph(graph) => MessageSnapshot::Graph(graph.clone()),
                    MessageSnapshot::Port(_) => return Err("BroadcastChannel does not transfer native handles.".into()),
                };
                self.enqueue_message(MessageTarget::Broadcast(destination), snapshot, Some(origin), &mut Vec::new())?;
            }
            if let Some(route) = &self.state.message_channels.session {
                let signal = self.state.execution_interrupt.clone();
                let cancelled = || signal.as_ref().is_some_and(|signal| signal.is_cancelled());
                route.post(source as u32, &data, &mut self.state.host_work, &cancelled)?;
            }
            Ok(())
        })();
        if result.is_err() {
            let channels = &mut self.state.message_channels;
            while channels.queue.len() > first {
                self.state.retained -= channels.queue.pop_back().unwrap().bytes;
            }
            channels.ready = ready;
        }
        result
    }

    fn broadcast_destination_matches(&mut self, source: usize, destination: usize) -> Result<bool, String> {
        let channels = &self.state.message_channels;
        let sender = &channels.broadcasts[source];
        let receiver = &channels.broadcasts[destination];
        if receiver.closed {
            return Ok(false);
        }
        let origins = [sender.owner, receiver.owner].into_iter()
            .filter_map(|owner| self.window_message_endpoint(owner).map(|(_, origin)| origin.bytes()))
            .sum::<usize>();
        let names = sender.name.logical_bytes().saturating_add(receiver.name.logical_bytes());
        self.state.work(names.saturating_add(origins))?;
        let channels = &self.state.message_channels;
        let sender = &channels.broadcasts[source];
        let receiver = &channels.broadcasts[destination];
        Ok(sender.name == receiver.name && self.window_message_endpoint(sender.owner).zip(self.window_message_endpoint(receiver.owner))
            .is_some_and(|((_, sender), (_, receiver))| sender == receiver))
    }

    fn create_message_channel(&mut self, owner: u32) -> Result<Value, String> {
        if !self.message_owner_active(owner) {
            return Err("MessageChannel requires an active scripting document.".into());
        }
        let channels = &self.state.message_channels;
        let count = channels.port_count();
        if self.event_target_count_refused(2) || count > ARENA as usize - 2
            || channels.channels.len() + channels.broadcasts.len() >= ARENA as usize
        {
            return Err("MessagePort target limit reached.".into());
        }
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        let (replacement,added)=retained_storage::grow(&self.state.message_channels.channels,1,available)?;
        if let Some(mut channels)=replacement {
            self.state.copies(self.state.message_channels.channels.len()*size_of::<Channel>())?;
            channels.append(&mut self.state.message_channels.channels);self.state.message_channels.channels=channels;
        }
        let index = self.state.message_channels.channels.len();
        self.state.message_channels.channels.push(Channel { owner, ports: [Port::default(), Port::default()] });
        self.state.retained+=added;
        Ok(Value::Host(CHANNEL_BASE + index as u32))
    }

    fn prepare_message_start(&mut self,handle:u32)->Result<Option<usize>,String> {
        let channels = &self.state.message_channels;
        let ready = channels.ready;
        let Some(endpoint) = channels.current_endpoint(handle) else { return Ok(ready); };
        let port = channels.port(endpoint);
        if port.started || port.detached { return Ok(ready); }
        let end=ready.unwrap_or(self.state.message_channels.queue.len());
        let target = MessageTarget::Port(endpoint);
        for index in 0..end {
            self.state.work(1)?;
            if self.state.message_channels.queue[index].target==target{return Ok(Some(index));}
        }
        Ok(ready)
    }

    fn commit_message_start(&mut self,handle:u32,ready:Option<usize>) {
        let channels = &mut self.state.message_channels;
        if let Some(endpoint) = channels.current_endpoint(handle) {
            channels.port_mut(endpoint).started = true;
            channels.ready = ready;
        }
    }

    pub(super) fn entangled_message_port(&self, wrapper: u32) -> Option<u32> {
        let channels = &self.state.message_channels;
        let source = channels.current_endpoint(wrapper)?;
        let target = source.peer();
        (self.message_owner_active(channels.endpoint_owner(target)) && !channels.port(source).detached && !channels.port(target).detached)
            .then(|| channels.current_wrapper(target))
    }

    pub(super) fn message_port_delivery_owner(&self, wrapper: u32) -> Option<u32> {
        let channels = &self.state.message_channels;
        let endpoint = channels.wrapper_endpoint(wrapper)?;
        let owner = channels.endpoint_owner(endpoint);
        (!channels.port(endpoint).detached && self.message_owner_active(owner)).then_some(owner)
    }

    pub(super) fn admit_window_port_move(&mut self, wrapper: u32, destination: u32) -> Result<bool, String> {
        Ok(self.message_port_owner(wrapper).is_some_and(|owner| self.message_owner_active(owner))
            && self.message_owner_active(destination))
    }

    fn prepare_queued_port_attachments(&mut self, root: Endpoint, owner: u32) -> Result<Vec<usize>, String> {
        let mut attachments = Vec::new();
        let mut endpoint = root;
        let mut scanned = 0;
        let queue_len = self.state.message_channels.queue.len();
        loop {
            self.state.work(queue_len)?;
            for message_index in 0..queue_len {
                let message = &self.state.message_channels.queue[message_index];
                if message.target != MessageTarget::Port(endpoint) {
                    continue;
                }
                for slot in 0..message.ports.len() {
                    let channels = &self.state.message_channels;
                    let wrapper = channels.queue[message_index].ports[slot];
                    let index = (PORT_BASE + ARENA - 1).checked_sub(wrapper)
                        .map(|index| index as usize)
                        .filter(|&index| index < channels.replacement_wrappers.len())
                        .ok_or("Queued MessagePort lacks an unpublished replacement wrapper.")?;
                    let binding = channels.replacement_wrappers[index];
                    if binding.owner != owner || binding.endpoint == root
                        || channels.current_endpoint(wrapper) != Some(binding.endpoint)
                        || channels.port(binding.endpoint).started
                    {
                        return Err("Queued MessagePort attachment ownership changed.".into());
                    }
                    self.state.work(1 + attachments.len())?;
                    if attachments.contains(&index) {
                        continue;
                    }
                    let current = attachments.capacity() * size_of::<usize>();
                    let available = self.state.retained_limit.saturating_sub(self.state.retained)
                        .saturating_sub(current.saturating_mul(2));
                    let (replacement, _) = retained_storage::grow(&attachments, 1, available)?;
                    if let Some(mut storage) = replacement {
                        self.state.copies(attachments.len() * size_of::<usize>())?;
                        storage.append(&mut attachments);
                        attachments = storage;
                    }
                    attachments.push(index);
                }
            }
            let Some(&next) = attachments.get(scanned) else { return Ok(attachments); };
            endpoint = self.state.message_channels.replacement_wrappers[next].endpoint;
            scanned += 1;
        }
    }

    pub(super) fn transfer_message_port(
        &mut self, wrapper: u32, window_destination: Option<u32>,
    ) -> Result<Option<u32>, String> {
        let channels = &self.state.message_channels;
        let Some(endpoint) = channels.current_endpoint(wrapper) else { return Ok(None); };
        if channels.port(endpoint).detached {
            return Ok(None);
        }
        let source = channels.endpoint_owner(endpoint);
        if !self.message_owner_active(source) {
            return Err("MessagePort transfer requires an active scripting document.".into());
        }
        let owner = window_destination.unwrap_or(WINDOW);
        if window_destination.is_none() && source != WINDOW
            || owner != WINDOW && self.frame_context(owner).is_none()
        {
            return Err("MessagePort transfer requires an admitted destination document.".into());
        }
        if self.event_target_count_refused(1) || channels.port_count() >= ARENA as usize {
            return Err("MessagePort target limit reached.".into());
        }

        let attachments = if source == owner { Vec::new() } else {
            self.prepare_queued_port_attachments(endpoint, source)?
        };
        let available = self.state.retained_limit.saturating_sub(self.state.retained)
            .saturating_sub(attachments.capacity() * size_of::<usize>());
        let channels = &self.state.message_channels;
        let (replacement, added) = retained_storage::grow(&channels.replacement_wrappers, 1, available)?;
        if replacement.is_some() {
            self.state.copies(channels.replacement_wrappers.len() * size_of::<ReplacementWrapper>())?;
        }
        let target = MessageTarget::Port(endpoint);
        let mut ready = self.state.message_channels.ready;
        if let Some(index) = ready.filter(|&index| self.state.message_channels.queue[index].target == target) {
            ready = None;
            for index in index + 1..self.state.message_channels.queue.len() {
                self.state.work(1)?;
                let channels = &self.state.message_channels;
                let candidate = channels.queue[index].target;
                if candidate != target && channels.message_ready(candidate) {
                    ready = Some(index);
                    break;
                }
            }
        }
        let channels = &mut self.state.message_channels;
        if let Some(mut wrappers) = replacement {
            wrappers.append(&mut channels.replacement_wrappers);
            channels.replacement_wrappers = wrappers;
        }
        let fresh = PORT_BASE + ARENA - 1 - channels.replacement_wrappers.len() as u32;
        // These identities only occur in queued transfer lists and their
        // serialized payloads. Preserve those references while moving their
        // ownership before any task or wrapper can reach author code.
        for index in attachments {
            channels.replacement_wrappers[index].owner = owner;
        }
        channels.replacement_wrappers.push(ReplacementWrapper { endpoint, owner });
        let port = channels.port_mut(endpoint);
        port.wrapper = Some(fresh);
        port.started = false;
        channels.ready = ready;
        self.state.retained += added;
        Ok(Some(fresh))
    }

    pub(super) fn message_port_allowance(&self, handle: u32) -> Result<usize, String> {
        let channels = &self.state.message_channels;
        let endpoint = channels.wrapper_endpoint(handle)
            .ok_or("Message posting requires a genuine MessagePort.")?;
        if channels.current_wrapper(endpoint) != handle
            || channels.port(endpoint).detached || channels.port(endpoint.peer()).detached
        {
            // A closed channel still serializes data without retaining it.
            return Ok(usize::MAX);
        }
        Ok(self.state.retained_limit.saturating_sub(self.state.retained))
    }

    pub(super) fn post_message(&mut self, handle: u32, data: MessageSnapshot<'_>) -> Result<(), String> {
        if self.state.message_channels.wrapper_endpoint(handle).is_none() {
            return Err("Message posting requires a genuine MessagePort.".into());
        }
        self.post_message_to_endpoint(self.entangled_message_port(handle), data, &mut Vec::new())
    }

    pub(super) fn post_message_to_endpoint(
        &mut self, target: Option<u32>, data: MessageSnapshot<'_>, ports: &mut Vec<u32>,
    ) -> Result<(), String> {
        self.state.work(1)?;
        let channels = &self.state.message_channels;
        let Some(target) = target.and_then(|wrapper| channels.wrapper_endpoint(wrapper)) else {
            return Ok(());
        };
        let owner = channels.endpoint_owner(target);
        if !self.message_owner_active(owner) || channels.port(target).detached {
            return Ok(());
        }
        if !ports.is_empty() {
            self.state.work(ports.len())?;
            if ports.iter().any(|&port| self.message_port_owner(port) != Some(owner)) {
                return Err("MessagePort delivery requires destination-owned native wrappers.".into());
            }
        }
        self.enqueue_message(MessageTarget::Port(target), data, None, ports)
    }

    pub(super) fn discard_message_ports(&mut self, wrappers: &[u32]) {
        if !wrappers.is_empty() {
            self.state.message_channels.retire_wrappers(wrappers);
            if let Err(error) = self.retire_inactive_message_tasks(false) {
                self.state.error("MessagePort retirement", &error);
            }
        }
    }

    fn charge_message_retirement_scan(&mut self) -> Result<(), String> {
        let len = self.state.message_channels.queue.len();
        self.state.work(len.saturating_mul(2))?;
        self.state.copies(len.saturating_mul(size_of::<Message>()))
    }

    pub(super) fn schedule_disconnected_session_broadcasts(&mut self) {
        let channels = &mut self.state.message_channels;
        if channels.session.is_none() || channels.broadcasts.is_empty() { return; }
        channels.session_retirement_due.get_or_insert_with(Instant::now);
    }

    pub(super) fn retire_blank_window_message_tasks(&mut self) {
        if self.charge_message_retirement_scan().is_ok() {
            let _ = self.retire_inactive_message_tasks(true);
        } else {
            self.state.message_channels.blank_retirement_due.get_or_insert_with(Instant::now);
        }
    }

    fn retire_inactive_message_tasks(&mut self, mut precharged: bool) -> Result<(), String> {
        self.state.message_channels.blank_retirement_due = None;
        loop {
            if !precharged {
                if let Err(error) = self.charge_message_retirement_scan() {
                    // Refusal still retires owned storage. Clearing every pending
                    // task is the existing fatal queue recovery path.
                    self.state.retained -= self.state.message_channels.clear();
                    return Err(error);
                }
            }
            precharged = false;
            let channels = &mut self.state.message_channels;
            let mut queue = std::mem::take(&mut channels.queue);
            let mut more_ports = false;
            queue.retain(|message| {
                let owner_retired = |owner| owner != WINDOW
                    && !super::script_blank_frames::blank_window_connected(&self.state.blank_frames, owner);
                let detached = match message.target {
                    MessageTarget::Port(endpoint) => {
                        channels.port(endpoint).detached || owner_retired(channels.endpoint_owner(endpoint))
                    }
                    MessageTarget::Window { window, .. } => owner_retired(window),
                    MessageTarget::Broadcast(index) => {
                        let channel = &channels.broadcasts[index];
                        channel.closed || owner_retired(channel.owner)
                    }
                };
                if detached {
                    self.state.retained -= message.bytes;
                    more_ports |= !message.ports.is_empty();
                    channels.retire_wrappers(&message.ports);
                }
                !detached
            });
            if queue.is_empty() {
                self.state.retained -= queue.capacity() * size_of::<Message>();
                channels.ready = None;
                return Ok(());
            }
            channels.queue = queue;
            if !more_ports {
                channels.ready = channels.queue.iter().position(|task| channels.message_ready(task.target));
                return Ok(());
            }
        }
    }

    /// The document that sends and receives the messages of a window now, and
    /// its origin. A window whose document has retired has none.
    fn window_message_endpoint(&self, window: u32) -> Option<(u32, &Origin)> {
        if self.state.retiring || !self.state.enabled || !self.doc.scripting_enabled {
            return None;
        }
        let document = if window == WINDOW { DOCUMENT } else {
            if !self.child_frame_document_active(window) { return None; }
            self.frame_context(window)?.document
        };
        Some((document, self.window_origin(window)?))
    }

    pub(super) fn window_message_allowance(&self, source: u32) -> Result<usize, String> {
        let (_, origin) = self.window_message_endpoint(source)
            .ok_or("Window postMessage requires an active committed sender.")?;
        Ok(self.state.retained_limit.saturating_sub(self.state.retained)
            .saturating_sub(size_of::<MessageOrigin>() + origin.bytes()))
    }

    pub(super) fn post_window_message(
        &mut self, source: u32, destination: u32, data: MessageSnapshot<'_>,
        explicit_origin: Option<&crate::url::HttpUrl>, ports: &mut Vec<u32>,
    ) -> Result<(), String> {
        if !ports.is_empty() {
            self.state.work(ports.len())?;
            if ports.iter().any(|&port| self.message_port_owner(port) != Some(destination)) {
                return Err("Window messaging requires destination-owned native wrappers.".into());
            }
        }
        let (_, origin) = self.window_message_endpoint(source)
            .ok_or("Window postMessage requires an active committed sender.")?;
        if self.window_message_endpoint(destination).is_none() {
            // Transfer has completed. The captured recipient retired during
            // author code, so no task or destination resources are published.
            return Ok(());
        }
        let origin_bytes = origin.bytes();
        let work = origin_bytes + explicit_origin.map_or(0, |url| url.host.len());
        self.state.work(work)?;
        let minimum = size_of::<MessageOrigin>() + origin_bytes;
        if minimum > self.state.retained_limit.saturating_sub(self.state.retained) {
            return Err("Window message metadata exceeds retained allowance.".into());
        }
        let (_, sender) = self.window_message_endpoint(source)
            .ok_or("Window message sender retired.")?;
        let (document, receiver) = self.window_message_endpoint(destination)
            .ok_or("Window message destination retired during native enqueue.")?;
        if sender != receiver {
            return Err("Window messaging requires an admitted same-origin destination.".into());
        }
        let origin = Self::message_origin_record(sender, Some(source),
            explicit_origin.is_none_or(|url| receiver.owns(url)))?;
        let target = MessageTarget::Window { window: destination, document };
        self.enqueue_message(target, data, Some(origin), ports)
    }

    fn message_origin_record(origin: &Origin, source: Option<u32>, target_accepts_source: bool)
        -> Result<Box<[MessageOrigin; 1]>, String>
    {
        let mut record = Vec::new();
        record.try_reserve_exact(1).map_err(|_| "Could not reserve message origin metadata.")?;
        record.push(MessageOrigin {
            source,
            source_origin: origin.clone(),
            target_accepts_source,
        });
        record.into_boxed_slice().try_into().map_err(|_| "Message origin metadata has an invalid length.".into())
    }

    fn enqueue_message(
        &mut self, target: MessageTarget, data: MessageSnapshot<'_>, origin: Option<Box<[MessageOrigin; 1]>>,
        ports: &mut Vec<u32>,
    ) -> Result<(), String> {
        #[cfg(test)]
        if self.state.limits.test_entry_arenas&&self.state.message_channels.queue.len()>=self.state.limits.host.timers{return Err("Queued message limit reached.".into());}
        let payload = match &data {
            MessageSnapshot::Primitive(value) => {
                let bytes = value.bytes();
                if bytes > self.state.limits.host.string_bytes { return Err("Message payload exceeds the host string bound.".into()); }
                bytes
            }
            MessageSnapshot::Port(_) => 0,
            MessageSnapshot::Graph(graph) => graph.payload_bytes(),
        };
        let metadata = origin.as_deref().map_or(0, |[record]| size_of::<MessageOrigin>() + record.source_origin.bytes());
        let port_bytes = ports.capacity().saturating_mul(size_of::<u32>());
        let budget = self.state.retained_limit.saturating_sub(self.state.retained);
        if payload.saturating_add(metadata).saturating_add(port_bytes) > budget { return Err("Message payload exceeds retained allowance.".into()); }
        self.state.copies(metadata)?;
        let (data, data_bytes) = match data {
            MessageSnapshot::Primitive(value) => {
                self.state.copies(payload)?;
                let value = retained_storage::copy_value(value)?;
                let bytes = retained_storage::value_bytes(&value);
                (MessageData::Primitive(value), bytes)
            }
            MessageSnapshot::Port(index) => (MessageData::Port(index), 0),
            MessageSnapshot::Graph(graph) => (MessageData::Graph(graph), payload),
        };
        let bytes=data_bytes.checked_add(metadata).and_then(|bytes| bytes.checked_add(port_bytes)).ok_or("Message payload size overflow.")?;
        let available=budget.checked_sub(bytes).ok_or("Message payload exceeds retained allowance.")?;
        let before=self.state.message_channels.queue.capacity();
        let mut replacement=None;
        let mut added=0;
        if self.state.message_channels.queue.len()==before {
            let slot=size_of::<Message>();
            let growth=before.max(4).min(available/slot);
            if growth==0{return Err("DOM retained message queue allowance exhausted.".into());}
            let capacity=before.checked_add(growth).ok_or("Message queue capacity overflow.")?;
            let mut next=VecDeque::new();next.try_reserve_exact(capacity).map_err(|_|"Could not reserve queued message storage.")?;
            added=next.capacity().checked_sub(before).and_then(|slots|slots.checked_mul(slot)).filter(|bytes|*bytes<=available).ok_or("DOM retained message queue allocation exceeds allowance.")?;
            self.state.copies(self.state.message_channels.queue.len()*slot)?;
            replacement=Some(next);
        }
        self.state.copies(data_bytes.saturating_sub(payload))?;
        if let Some(mut next)=replacement {next.append(&mut self.state.message_channels.queue);self.state.message_channels.queue=next;}
        let queued=self.state.message_channels.queue.len();
        if self.state.message_channels.ready.is_none()&&self.state.message_channels.message_ready(target){self.state.message_channels.ready=Some(queued);}
        self.state.message_channels.queue.push_back(Message{target,queued:Instant::now(),data,ports:std::mem::take(ports),origin,bytes});
        self.state.retained+=bytes+added;
        Ok(())
    }

    fn message_origin_matches(&mut self, target: MessageTarget, message: &MessageOrigin) -> Result<bool, String> {
        let (owner, document) = match target {
            MessageTarget::Window { window, document } => (window, Some(document)),
            MessageTarget::Broadcast(index) => {
                let channel = &self.state.message_channels.broadcasts[index];
                if channel.closed {
                    return Ok(false);
                }
                (channel.owner, None)
            }
            MessageTarget::Port(_) => return Err("Unexpected MessagePort origin metadata.".into()),
        };
        self.state.work(message.source_origin.bytes())?;
        let Some((current_document, current_origin)) = self.window_message_endpoint(owner) else {
            return Ok(false);
        };
        Ok(message.target_accepts_source && document.is_none_or(|document| document == current_document)
            && message.source_origin == *current_origin)
    }

    fn begin_message_delivery(
        &mut self, target: u32, owner: u32, event: &'static str, value: &Value,
        sender: Option<(&str, Option<u32>)>, ports: Option<usize>,
    ) -> Result<usize, String> {
        let event = self.construct_message_event(owner, event, value, sender, ports)?;
        let token = match self.begin_synthetic_dispatch(target, &[Value::Host(event)]) {
            Ok(token) => token,
            Err(error) => {
                self.rollback_base_event(event)?;
                return Err(error);
            }
        };
        let index = self.created_event_index(event).unwrap();
        self.state.created_events[index].trusted = true;
        Ok(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(source: &str) -> (Document, Forms, Page) {
        let mut doc = crate::html::parse("<html><body><p>Original channel fixture</p></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        let outcome = page.start(&mut doc, &mut forms, &[Script {
            node: 0, source: source.into(), label: "original message-channel fixture".into(),
        }]);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        (doc, forms, page)
    }

    fn evaluate(page: &mut Page, doc: &mut Document, forms: &mut Forms, source: &str) {
        let outcome = page.console_eval(doc, forms, source);
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }

    #[test]
    fn queued_attachment_move_refusal_preserves_state_and_retirement_refunds_only_owned_tasks() {
        let (mut doc, mut forms, mut page) = fixture("");
        let location = crate::navigation::address("https://sender.test/", &crate::navigation::Location::home()).unwrap();
        page.set_location(&location);
        evaluate(&mut page, &mut doc, &mut forms, r#"
var frame = document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);
var moving = new MessageChannel(), nested = new MessageChannel(), survivor = new MessageChannel();
nested.port1.postMessage('owned nested task');
moving.port1.postMessage(nested.port2, [nested.port2]);
survivor.port1.postMessage('unrelated task');
"#);
        let node = (0..doc.nodes.len()).find(|&node| tag(&doc, node) == "iframe").unwrap();
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        let Value::Host(child) = bridge.frame_content(node, "contentWindow").unwrap() else {
            panic!("missing admitted child");
        };
        let source = PORT_BASE + 1;
        let nested = PORT_BASE + ARENA - 1;
        let channels = &bridge.state.message_channels;
        let endpoint = channels.current_endpoint(source).unwrap();
        let retained = bridge.state.retained;
        let queue_len = channels.queue.len();
        let cached = channels.ready;
        let work = bridge.state.host_work;
        bridge.state.host_work = queue_len;
        assert!(bridge.transfer_message_port(source, Some(child)).unwrap_err().contains("work limit"));
        let channels = &bridge.state.message_channels;
        assert!(channels.current_endpoint(source) == Some(endpoint));
        assert_eq!(channels.replacement_wrappers.len(), 1);
        assert_eq!(channels.queue.len(), queue_len);
        assert_eq!(channels.ready, cached);
        assert_eq!(bridge.message_port_owner(nested), Some(WINDOW));
        assert_eq!(bridge.state.retained, retained);

        bridge.state.host_work = work;
        let moved = bridge.transfer_message_port(source, Some(child)).unwrap().unwrap();
        assert_eq!(bridge.message_port_owner(nested), Some(child));
        assert_eq!(bridge.message_port_delivery_owner(moved), Some(child));
        let after_move = bridge.state.retained;
        bridge.commit_blank_frames(&[node], Vec::new());
        assert_eq!(bridge.message_port_delivery_owner(moved), None);
        assert_eq!(bridge.message_port_delivery_owner(nested), None);
        assert!(bridge.state.retained < after_move);
        let queue = &bridge.state.message_channels.queue;
        assert_eq!(queue.len(), 1);
        assert!(matches!(&queue[0].data, MessageData::Primitive(Value::String(text)) if text == "unrelated task"));
    }

    #[test]
    fn broadcast_channel_refunds_partial_fanout_without_discarding_older_tasks() {
        let (mut doc, mut forms, mut page) = fixture(r#"
var source=new BroadcastChannel('budget'), first=new BroadcastChannel('budget');
var second=new BroadcastChannel('budget'), trace='';
window.onmessage=function(e){trace+=e.data+';';};
first.onmessage=function(e){trace+='first '+e.data+';';};
second.onmessage=function(e){trace+='second '+e.data+';';};
"#);
        let location = crate::navigation::address("https://sender.test/", &crate::navigation::Location::home()).unwrap();
        page.set_location(&location);
        evaluate(&mut page, &mut doc, &mut forms, "postMessage('older','*');");
        let before = page.state.retained;
        let deadline = page.next_timer_deadline();
        page.state.limits.test_entry_arenas = true;
        page.state.limits.host.timers = 2;
        let result = {
            let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
            let payload = Value::String("refused".into());
            bridge.post_broadcast_message(State::broadcast_handle(0), MessageSnapshot::Primitive(&payload))
        };
        assert_eq!(result.unwrap_err(), "Queued message limit reached.");
        assert_eq!(page.state.retained, before);
        assert_eq!(page.next_timer_deadline(), deadline);
        assert_eq!(page.state.message_channels.queue.len(), 1);
        page.state.limits.test_entry_arenas = false;
        evaluate(&mut page, &mut doc, &mut forms, "source.postMessage('recovered');");
        assert_eq!(page.state.message_channels.queue.len(), 3);
        for _ in 0..3 {
            let outcome = page.poll_message_task(&mut doc, &mut forms, Instant::now()).unwrap();
            assert_eq!(outcome.errors, 0, "{}", page.report());
        }
        evaluate(&mut page, &mut doc, &mut forms,
            "if(trace!=='older;first recovered;second recovered;')throw trace;");
    }

    #[test]
    fn queued_message_decode_exception_dispatches_trusted_messageerror() {
        let (mut doc, mut forms, mut page) = fixture(r#"
var pair=new MessageChannel(),receiver=pair.port2,trace='';
function errorEvent(event, origin, source){
    if(!(event instanceof MessageEvent)||event.type!=='messageerror'||!event.isTrusted||
        event.target!==this||event.currentTarget!==this||event.data!==null||
        event.origin!==origin||event.source!==source||event.lastEventId!==''||
        event.bubbles||event.cancelable||!Object.isFrozen(event.ports)||event.ports.length!==0)
        throw 'invalid messageerror';
}
receiver.onmessageerror=function(event){
    errorEvent.call(this,event,'',null);
    trace+='port;';
    queueMicrotask(function(){trace+='micro;';});
};
window.onmessageerror=function(event){errorEvent.call(this,event,location.origin,window);trace+='window;';};
window.addEventListener('message',function(){throw 'undecodable data delivered';});
"#);
        let location = crate::navigation::address(
            "https://sender.test/", &crate::navigation::Location::home(),
        ).unwrap();
        page.set_location(&location);
        evaluate(&mut page, &mut doc, &mut forms, r#"
pair.port1.postMessage(new DataView(new ArrayBuffer(4)));
if (trace!=='')throw 'dispatch started synchronously';
"#);
        assert!(page.next_timer_deadline().is_none(), "onmessageerror cannot start the port");
        evaluate(&mut page, &mut doc, &mut forms, r#"
receiver.addEventListener('message',function(event){
    if(event.data!=='recovered')throw 'undecodable port data delivered';
    trace+='recovered;';
});
receiver.start();
postMessage(new DataView(new ArrayBuffer(4)));
pair.port1.postMessage('recovered');
"#);
        // Exercise a receiving decoder exception through the existing queue.
        // Ordinary source-side serialization produces only valid snapshots.
        for message in page.state.message_channels.queue.iter_mut().take(2) {
            let MessageData::Graph(graph) = &mut message.data else { panic!("Expected graph data."); };
            let graph = std::sync::Arc::get_mut(graph).unwrap();
            let view = graph.nodes.iter_mut().find_map(|node| match &mut node.kind {
                crate::session_history::StateNodeKind::DataView { offset, .. } => Some(offset),
                _ => None,
            }).unwrap();
            *view = 5;
        }
        for _ in 0..3 {
            let outcome = page.poll_timer(&mut doc, &mut forms).unwrap();
            assert_eq!(outcome.errors, 0, "{}", page.report());
        }
        evaluate(&mut page, &mut doc, &mut forms,
            "if(trace!=='port;micro;window;recovered;')throw trace;");
        assert!(page.next_timer_deadline().is_none());
    }

    #[test]
    fn window_post_message_tasks_are_discarded_when_document_retires() {
        let (mut doc, mut forms, mut page) = fixture(
            "window.addEventListener('message',function(){document.title='stale message';});",
        );
        let location = crate::navigation::address(
            "https://sender.test/", &crate::navigation::Location::home(),
        ).unwrap();
        page.set_location(&location);
        evaluate(&mut page, &mut doc, &mut forms, "window.postMessage('queued','*');window.postMessage({queued:true},'*');");
        assert_eq!(page.state.message_channels.queue.len(), 2);
        assert!(page.next_timer_deadline().is_some());
        page.retire_closed_document(&mut doc, &mut forms);
        assert!(page.state.message_channels.queue.is_empty());
        let retained = page.state.retained;
        page.retire_closed_document(&mut doc, &mut forms);
        assert_eq!(page.state.retained, retained);
        assert!(page.next_timer_deadline().is_none());
        assert!(page.poll_timer(&mut doc, &mut forms).is_none());
        assert_ne!(doc.title, "stale message");
    }

    #[test]
    fn window_post_message_interrupt_retires_unobserved_dispatch() {
        let (mut doc, mut forms, mut page) = fixture(
            "window.addEventListener('message',function(){document.title='stale message';});",
        );
        let location = crate::navigation::address(
            "https://sender.test/", &crate::navigation::Location::home(),
        ).unwrap();
        page.set_location(&location);
        evaluate(&mut page, &mut doc, &mut forms, "postMessage({item: [42]}, '*');");
        let message = page.state.message_channels.queue.front().unwrap();
        let MessageData::Graph(graph) = &message.data else { panic!("Expected an owned graph"); };
        let graph = graph.clone();
        let interrupt = crate::javascript::ExecutionInterrupt::new();
        page.set_execution_interrupt(interrupt.clone());
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        let before = bridge.state.created_events.len();
        let result = page.runtime.invoke_queued_message(
            crate::javascript::QueuedMessageData::Graph(&graph), &mut bridge, |bridge, event, value| {
                let token = bridge.begin_message_delivery(WINDOW, WINDOW, event, value, None, None)?;
                interrupt.cancel();
                Ok(token)
            },
        );
        assert!(result.is_err());
        assert!(page.runtime.invocation_failed_fatally());
        assert_eq!(bridge.state.created_events.len(), before);
        assert!(bridge.state.synthetic_dispatches.is_empty());
        assert_ne!(doc.title, "stale message");
    }

    #[test]
    fn channel_ports_deliver_trusted_fifo_tasks_after_microtasks() {
        let (mut doc, mut forms, mut page) = fixture(r#"
var ch=new MessageChannel(), left=ch.port1, right=ch.port2, trace='sync', saved;
if(!(ch instanceof MessageChannel)||!(left instanceof MessagePort)||!(right instanceof EventTarget)||
   left===right||ch.port1!==left||ch.port2!==right||Object.getPrototypeOf(right)!==MessagePort.prototype||
   right.onmessage!==null)throw 'native channel identity';
right.addEventListener('message',function(ev){
   if(ev.target!==right||ev.currentTarget!==right||this!==right||!(ev instanceof MessageEvent)||
      !(ev instanceof Event)||ev instanceof CustomEvent||ev.origin!==''||ev.lastEventId!==''||
      ev.source!==null||ev.bubbles||ev.cancelable||!ev.isTrusted||
      !Object.isFrozen(ev.ports)||ev.ports.length!==0||ev.ports!==ev.ports)throw 'genuine trusted message';
   saved=ev;trace+=' '+ev.data;
   Promise.resolve().then(function(){trace+=' micro';});
});
left.postMessage('first');left.postMessage(2);
Promise.resolve().then(function(){trace+=' initial-micro';});
"#);
        assert!(page.next_timer_deadline().is_none());
        assert!(page.poll_timer(&mut doc, &mut forms).is_none());
        evaluate(&mut page, &mut doc, &mut forms, "if(trace!=='sync initial-micro')throw trace; right.start();right.start();");
        let first = page.poll_timer(&mut doc, &mut forms).unwrap();
        assert_eq!(first.errors, 0, "{}", page.report());
        evaluate(&mut page, &mut doc, &mut forms, "if(trace!=='sync initial-micro first micro'||saved.currentTarget!==null||!saved.isTrusted)throw trace;");
        let second = page.poll_timer(&mut doc, &mut forms).unwrap();
        assert_eq!(second.errors, 0, "{}", page.report());
        evaluate(&mut page, &mut doc, &mut forms, "if(trace!=='sync initial-micro first micro 2 micro'||saved.data!==2)throw trace;");
        assert!(page.next_timer_deadline().is_none());
    }

    #[test]
    fn channel_activation_close_and_invalid_data_leave_queues_consistent() {
        let (mut doc, mut forms, mut page) = fixture(r#"
var c=new MessageChannel(), sent=c.port1, recv=c.port2, received='', known='snap';
sent.postMessage(known);known='changed';
recv.onmessage=function(event){received+=event.data;};
if(received!=='')throw 'synchronous messages';
var failures=0;
for(var run of [function(){sent.postMessage();},function(){MessageChannel();},function(){new MessagePort();},
               function(){MessagePort.prototype.start.call({});},function(){sent.postMessage(Symbol('x'));},
               function(){sent.postMessage(function(){});},function(){sent.postMessage('x',[sent]);}]){
  try{run();}catch(e){if(e.name==='TypeError'||e.name==='DataCloneError'){failures++;continue;}throw e;}
}
if(failures!==7)throw 'invalid message or receiver';
"#);
        assert_eq!(page.state.message_channels.queue.len(), 1);
        let delivered = page.poll_timer(&mut doc, &mut forms).unwrap();
        assert_eq!(delivered.errors, 0, "{}", page.report());
        evaluate(&mut page, &mut doc, &mut forms, r#"
if(received!=='snap')throw 'copied payload';
sent.postMessage('lost');recv.close();recv.close();
sent.postMessage('also lost');recv.postMessage('third');
var open=new MessageChannel();
open.port2.onmessage=function(){received+='unexpected';};
open.port1.postMessage('cancelled');
"#);
        assert_eq!(page.state.message_channels.queue.len(), 1);
        page.clear_host_requests();
        assert!(page.state.message_channels.queue.is_empty());
        assert!(page.poll_timer(&mut doc, &mut forms).is_none());
        evaluate(&mut page, &mut doc, &mut forms, "if(received!=='snap')throw 'closed or cancelled message delivered';");
    }
}

#[cfg(test)]
#[path = "script_message_queue_tests.rs"]
mod queue_tests;
