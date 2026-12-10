//! Same-document MessagePort and Window tasks in the document event loop.
//! https://html.spec.whatwg.org/multipage/web-messaging.html#channel-messaging
use super::*;
use crate::javascript::MessageSnapshot;
use crate::javascript::message_channel_interface::*;
use std::collections::VecDeque;

const CHANNEL_BASE: u32 = 0x8900_0000;
const PORT_BASE: u32 = 0x8a00_0000;
const ARENA: u32 = PORT_BASE - CHANNEL_BASE;

#[derive(Default)]
pub(super) struct State {
    channels: Vec<[Port; 2]>,
    queue: VecDeque<Message>,
    // First started, attached destination in logical deque order. Every queue
    // or port-state mutation maintains this cache; deadline polling never scans.
    ready: Option<usize>,
}

#[derive(Default)]
struct Port {
    started: bool,
    detached: bool,
}

struct Message {
    target: u32,
    queued: Instant,
    data: MessageData,
    window: Option<Box<[WindowMessage; 1]>>,
    // Owned payload only; inline records are paid by deque capacity.
    bytes: usize,
}

enum MessageData {
    Primitive(Value),
    Graph(std::sync::Arc<crate::session_history::StateGraph>),
}

struct WindowMessage {
    source_origin: String,
    target_accepts_source: bool,
}

impl State {
    pub(super) fn port_count(&self) -> usize { self.channels.len() * 2 }

    #[cfg(test)]
    pub(super) fn registry_storage(&self)->(usize,usize,usize) {
        (self.channels.len(),self.channels.capacity(),size_of::<[Port;2]>())
    }

    fn channel_index(&self, channel: u32) -> Option<usize> {
        channel.checked_sub(CHANNEL_BASE).filter(|&index| index < ARENA)
            .map(|index| index as usize).filter(|&index| index < self.channels.len())
    }

    fn port_index(&self, port: u32) -> Option<(usize, usize)> {
        let index = port.checked_sub(PORT_BASE).filter(|&index| index < ARENA)? as usize;
        (index / 2 < self.channels.len()).then_some((index / 2, index % 2))
    }

    fn port_ready(&self, handle: u32) -> bool {
        self.port_index(handle).is_some_and(|(index, endpoint)| {
            let port = &self.channels[index][endpoint];
            port.started && !port.detached
        })
    }

    fn message_ready(&self, target: u32) -> bool {
        target == WINDOW || self.port_ready(target)
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.ready.and_then(|index|self.queue.get(index)).map(|message|message.queued)
    }

    pub(super) fn clear(&mut self) -> usize {
        let bytes=self.queue.iter().map(|message|message.bytes).sum::<usize>()+self.queue.capacity()*size_of::<Message>();
        self.queue=VecDeque::new();self.ready=None;bytes
    }

    fn close(&mut self, handle: u32, index: usize, endpoint: usize) -> usize {
        self.channels[index][endpoint].detached = true;
        let mut released = 0;
        self.queue.retain(|message| {
            if message.target != handle { return true; }
            released += message.bytes;
            false
        });
        self.ready=self.queue.iter().position(|message|self.message_ready(message.target));
        if self.queue.is_empty(){released+=self.queue.capacity()*size_of::<Message>();self.queue=VecDeque::new();}
        released
    }
}

impl Page {
    pub(super) fn clear_message_tasks(&mut self) {
        self.state.retained -= self.state.message_channels.clear();
    }

    pub(super) fn poll_message_task(&mut self, doc: &mut Document, forms: &mut Forms, now: Instant) -> Option<Outcome> {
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
        let result = (|| {
            let mut bridge = Bridge { doc, forms, state: &mut self.state };
            let sender = if let Some([window]) = message.window.as_deref() {
                if !bridge.window_message_matches(window)? { return Ok(()); }
                Some((window.source_origin.as_str(), WINDOW))
            } else { None };
            let data = match &message.data {
                MessageData::Primitive(value) => crate::javascript::QueuedMessageData::Primitive(value),
                MessageData::Graph(graph) => crate::javascript::QueuedMessageData::Graph(graph),
            };
            self.runtime.invoke_queued_message(data, &mut bridge, |bridge, event, value| {
                bridge.begin_message_delivery(message.target, event, value, sender)
            })
        })();
        let label = if message.window.is_some() { "Window message" } else { "MessagePort message" };
        let payload=message.bytes;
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
    pub(super) fn message_port_owner(&self, object: u32) -> Option<u32> {
        self.state.message_channels.port_index(object).map(|_| WINDOW)
    }

    pub(super) fn message_instance(&self, object: u32) -> Option<&'static str> {
        if self.message_port_owner(object).is_some() { return Some(PORT); }
        self.state.message_channels.channel_index(object).map(|_| CHANNEL)
    }

    pub(super) fn message_handler_event(&self, object: u32, property: &str) -> Option<&'static str> {
        let event = match property {
            "onmessage" => "message",
            "onmessageerror" => "messageerror",
            _ => return None,
        };
        (object == WINDOW || self.message_port_owner(object).is_some()).then_some(event)
    }

    pub(super) fn matches_message_receiver(&self, object: u32, method: &str) -> bool {
        match method {
            PORT1 | PORT2 => self.message_instance(object) == Some(CHANNEL),
            POST | START | CLOSE | MESSAGE | SET_MESSAGE | MESSAGE_ERROR | SET_MESSAGE_ERROR => self.message_port_owner(object).is_some(),
            DATA | ORIGIN | SOURCE | LAST_ID | PORTS | INIT => self.message_event_receiver(object),
            _ => false,
        }
    }

    pub(super) fn validate_message_call(&self, object: u32, method: &str, args: &[Value])
        -> Result<(), (&'static str, String)>
    {
        if matches!(method, CHANNEL | EVENT) && object == WINDOW { return Ok(()); }
        if !self.matches_message_receiver(object, method) {
            return Err(("TypeError", "Message operation requires a genuine receiver.".into()));
        }
        if method == POST && args.is_empty() {
            return Err(("TypeError", "postMessage requires a message.".into()));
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
            CHANNEL => self.create_message_channel(),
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
                let len=self.state.message_channels.queue.len();
                self.state.work(len.saturating_mul(2).saturating_add(1))?;
                self.state.copies(len.saturating_mul(size_of::<Message>()))?;
                let (index, endpoint) = self.state.message_channels.port_index(object).unwrap();
                let released = self.state.message_channels.close(object, index, endpoint);
                self.state.retained -= released;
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

    fn create_message_channel(&mut self) -> Result<Value, String> {
        if !self.state.enabled || !self.doc.scripting_enabled {
            return Err("MessageChannel requires an active scripting document.".into());
        }
        let channels = &self.state.message_channels;
        let count = channels.port_count();
        if self.event_target_count_refused(2) || count >= ARENA as usize {
            return Err("MessagePort target limit reached.".into());
        }
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        let (replacement,added)=retained_storage::grow(&self.state.message_channels.channels,1,available)?;
        if let Some(mut channels)=replacement {
            self.state.copies(self.state.message_channels.channels.len()*size_of::<[Port;2]>())?;
            channels.append(&mut self.state.message_channels.channels);self.state.message_channels.channels=channels;
        }
        self.state.message_channels.channels.push([Port::default(),Port::default()]);
        self.state.retained+=added;
        Ok(Value::Host(CHANNEL_BASE + (count / 2) as u32))
    }

    fn prepare_message_start(&mut self,handle:u32)->Result<Option<usize>,String> {
        let (index,endpoint)=self.state.message_channels.port_index(handle).unwrap();
        let port=&self.state.message_channels.channels[index][endpoint];
        let ready=self.state.message_channels.ready;
        if port.started||port.detached{return Ok(ready);}
        let end=ready.unwrap_or(self.state.message_channels.queue.len());
        for index in 0..end {
            self.state.work(1)?;
            if self.state.message_channels.queue[index].target==handle{return Ok(Some(index));}
        }
        Ok(ready)
    }

    fn commit_message_start(&mut self,handle:u32,ready:Option<usize>) {
        let (index,endpoint)=self.state.message_channels.port_index(handle).unwrap();
        self.state.message_channels.channels[index][endpoint].started=true;
        self.state.message_channels.ready=ready;
    }

    pub(super) fn message_port_allowance(&self, handle: u32) -> Result<usize, String> {
        let (index, _) = self.state.message_channels.port_index(handle)
            .ok_or("Message posting requires a genuine MessagePort.")?;
        if self.state.message_channels.channels[index].iter().any(|port| port.detached) {
            // A closed channel still serializes data without retaining it.
            return Ok(usize::MAX);
        }
        Ok(self.state.retained_limit.saturating_sub(self.state.retained))
    }

    pub(super) fn post_message(&mut self, handle: u32, data: MessageSnapshot<'_>) -> Result<(), String> {
        self.state.work(1)?;
        let (index, endpoint) = self.state.message_channels.port_index(handle)
            .ok_or("Message posting requires a genuine MessagePort.")?;
        let channels = &self.state.message_channels;
        if self.state.retiring || channels.channels[index].iter().any(|port| port.detached) {
            return Ok(());
        }
        let target = PORT_BASE + (index * 2 + (1 - endpoint)) as u32;
        self.enqueue_message(target, data, None)
    }

    fn window_message_location(&self) -> Result<&LocationView, String> {
        if self.state.retiring || !self.state.enabled || !self.doc.scripting_enabled {
            return Err("Window postMessage requires an active scripting document.".into());
        }
        self.state.location.as_ref().filter(|view| view.source.url.is_some())
            .ok_or_else(|| "Window postMessage requires a committed web origin.".into())
    }

    pub(super) fn window_message_allowance(&self) -> Result<usize, String> {
        let view = self.window_message_location()?;
        Ok(self.state.retained_limit.saturating_sub(self.state.retained)
            .saturating_sub(size_of::<WindowMessage>() + view.origin.len()))
    }

    pub(super) fn post_main_window_message(&mut self, data: MessageSnapshot<'_>, target: Option<&crate::url::HttpUrl>) -> Result<(), String> {
        let origin_bytes = self.window_message_location()?.origin.len();
        let work = origin_bytes + target.map_or(0, |url| url.host.len());
        self.state.work(work)?;
        let minimum = size_of::<WindowMessage>() + origin_bytes;
        if minimum > self.state.retained_limit.saturating_sub(self.state.retained) {
            return Err("Window message metadata exceeds retained allowance.".into());
        }
        let view = self.state.location.as_ref().unwrap();
        let source = view.source.url.as_ref().unwrap();
        let mut record = Vec::new();
        record.try_reserve_exact(1).map_err(|_| "Could not reserve Window message metadata.")?;
        record.push(WindowMessage {
            source_origin: script_clone_node::copy_text(&view.origin)?,
            // This task may only return to its source document and origin.
            target_accepts_source: target.is_none_or(|target| target.same_origin(source)),
        });
        let window = record.into_boxed_slice().try_into()
            .map_err(|_| "Window message metadata has an invalid length.")?;
        self.enqueue_message(WINDOW, data, Some(window))
    }

    fn enqueue_message(&mut self, target: u32, data: MessageSnapshot<'_>, window: Option<Box<[WindowMessage; 1]>>) -> Result<(), String> {
        #[cfg(test)]
        if self.state.limits.test_entry_arenas&&self.state.message_channels.queue.len()>=self.state.limits.host.timers{return Err("Queued message limit reached.".into());}
        let payload = match &data {
            MessageSnapshot::Primitive(value) => {
                let bytes = value.bytes();
                if bytes > self.state.limits.host.string_bytes { return Err("Message payload exceeds the host string bound.".into()); }
                bytes
            }
            MessageSnapshot::Graph(graph) => graph.payload_bytes(),
        };
        let metadata = window.as_deref().map_or(0, |[record]| size_of::<WindowMessage>() + record.source_origin.capacity());
        let budget = self.state.retained_limit.saturating_sub(self.state.retained);
        if payload.saturating_add(metadata) > budget { return Err("Message payload exceeds retained allowance.".into()); }
        self.state.copies(metadata)?;
        let (data, data_bytes) = match data {
            MessageSnapshot::Primitive(value) => {
                self.state.copies(payload)?;
                let value = retained_storage::copy_value(value)?;
                let bytes = retained_storage::value_bytes(&value);
                (MessageData::Primitive(value), bytes)
            }
            MessageSnapshot::Graph(graph) => (MessageData::Graph(graph), payload),
        };
        let bytes=data_bytes.checked_add(metadata).ok_or("Message payload size overflow.")?;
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
        self.state.message_channels.queue.push_back(Message{target,queued:Instant::now(),data,window,bytes});
        self.state.retained+=bytes+added;
        Ok(())
    }

    fn window_message_matches(&mut self, window: &WindowMessage) -> Result<bool, String> {
        if self.state.retiring || !self.state.enabled || !self.doc.scripting_enabled { return Ok(false); }
        self.state.work(window.source_origin.len())?;
        let Some(view) = self.state.location.as_ref().filter(|view| view.source.url.is_some()) else { return Ok(false); };
        Ok(window.target_accepts_source && window.source_origin == view.origin)
    }

    fn begin_message_delivery(&mut self, target: u32, event: &'static str, value: &Value, sender: Option<(&str, u32)>) -> Result<usize, String> {
        let event = self.construct_message_event(event, value, sender)?;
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
                let token = bridge.begin_message_delivery(WINDOW, event, value, None)?;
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
               function(){sent.postMessage(function(){});},function(){sent.postMessage('x',[recv]);}]){
  try{run();}catch(e){if(e.name==='TypeError'||e.name==='DataCloneError'||e.name==='NotSupportedError'){failures++;continue;}throw e;}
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
