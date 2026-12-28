//! History uses the native session-entry authority; no interpreter identities enter App.
use super::*;
use crate::{
    navigation::Location,
    session_history::{self, Entry, ScrollRestoration},
};
pub use session_history::Data as HistoryData;
use std::{collections::VecDeque, mem::size_of};

struct HashChangeTask {
    queued: Instant,
    old_url: String,
    new_url: String,
}

impl HashChangeTask {
    fn retained_bytes(&self) -> usize {
        self.old_url.capacity() + self.new_url.capacity()
    }
}

#[derive(Default)]
pub(super) struct HistoryEvents(VecDeque<HashChangeTask>);

impl HistoryEvents {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.0.front().map(|task| task.queued)
    }
}

impl HistoryData {
    pub(super) fn value(&self) -> Result<Value, String> {
        Ok(match self {
            Self::Null => Value::Null,
            Self::Undefined => Value::Undefined,
            Self::Bool(value) => Value::Bool(*value),
            Self::Number(value) => Value::Number(*value),
            Self::String(value) => Value::String(script_clone_node::copy_text(value)?),
            Self::StringUnits(units) => {
                let mut next = Vec::new();
                next.try_reserve_exact(units.len())
                    .map_err(|_| "Could not reserve History state code units.")?;
                next.extend_from_slice(units);
                Value::StringUnits(next)
            }
            Self::BigInt(text) => Value::BigInt(text.clone()),
            Self::Graph(_) => return Err("History graph requires its owning JavaScript realm.".into()),
        })
    }
    fn bytes(&self) -> usize {
        match self {
            Self::String(value) => value.len(),
            Self::StringUnits(units) => units.len().saturating_mul(2),
            Self::BigInt(text) => text.len(),
            _ => 0,
        }
    }
}
#[derive(Default)]
pub(super) struct HistoryState {
    pub active: Option<session_history::Shared>,
    pub document: u64,
    pub document_base: bool,
    pub pending: bool,
    traversals: VecDeque<i32>,
}

impl HistoryState {
    pub(super) fn has_traversals(&self) -> bool {
        !self.traversals.is_empty()
    }
}
pub(super) fn scroll_restoration_mode(value: &Value) -> Option<ScrollRestoration> {
    match value {
        Value::String(mode) if mode == "auto" => Some(ScrollRestoration::Auto),
        Value::String(mode) if mode == "manual" => Some(ScrollRestoration::Manual),
        _ => None,
    }
}

pub(super) fn is_history_traversal(method: &str) -> bool {
    matches!(method, "go" | "back" | "forward")
}

pub(super) fn history_method_length(method: &str) -> Option<usize> {
    match method {
        "go" | "back" | "forward" => Some(0),
        "replaceState" | "pushState" => Some(2),
        _ => None,
    }
}

impl Page {
    pub(super) fn has_history_traversals(&self) -> bool {
        self.state.history.has_traversals()
    }

    pub(super) fn take_history_traversal(&mut self) -> Option<i32> {
        self.state.history.traversals.pop_front()
    }

    pub(super) fn clear_history_traversals(&mut self) {
        self.state.history.traversals.clear();
    }

    pub(crate) fn bound_session_history(&self) -> Option<&session_history::Shared> {
        self.state.history.active.as_ref()
    }

    /// Credentials are bound to the live realm's URL, document base and scroll.
    pub(crate) fn password_fill_context_matches(&self, current: &Location, base: &Location, scroll: i32) -> bool {
        self.state.location.as_ref().is_some_and(|location| &location.source == current)
            && self.state.dynamic.base.as_ref() == Some(base)
            && self.state.geometry.as_ref().is_some_and(|geometry| geometry.device_scroll_y() == scroll)
            && !self.has_navigation_request()
    }
    pub(crate) fn attach_session_history(
        &mut self,
        history: session_history::Shared,
        document: u64,
        document_base: bool,
    ) {
        self.state.history.active = Some(history);
        self.state.history.document = document;
        self.state.history.document_base = document_base;
    }
    pub fn take_history_change(&mut self) -> bool {
        std::mem::take(&mut self.state.history.pending)
    }

    pub(crate) fn same_committed_location(&self, location: &Location) -> bool {
        self.state.location.as_ref().is_some_and(|view| view.source == *location)
    }

    pub(crate) fn commit_same_document_location(
        &mut self, doc: &mut Document, forms: &mut Forms, location: &Location,
        entry_changed: bool,
    ) -> Outcome {
        let next = LocationView::new(location);
        let previous = self.state.location.replace(next);
        if self.state.history.document_base { self.set_resource_base(location); }
        // The owner has committed this location. Any reentrant change during
        // the event below will publish a new pending update.
        self.state.history.pending = false;

        let before = self.state.errors;
        if entry_changed && self.state.enabled && doc.scripting_enabled {
            self.begin_job();
            self.runtime.clear_history_graph_cache();
            let next = self.state.location.as_ref().unwrap();
            let hash_changed = previous.filter(|old| old.source.fragment != next.source.fragment);
            if let Some(old) = hash_changed {
                let new = next.href.clone();
                if let Err(error) = self.state.queue_hash_change(old.href, new) {
                    self.state.error("hashchange", &error);
                }
            }
            if let Err(error) = self.dispatch_history_pop_state(doc, forms) {
                self.state.error("popstate", &error);
            }
        }
        Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        }
    }

    fn dispatch_history_pop_state(&mut self, doc: &mut Document, forms: &mut Forms) -> Result<(), String> {
        let mut bridge = Bridge { doc, forms, state: &mut self.state };
        if !bridge.has_window_event_listeners("popstate")? {
            return Ok(());
        }
        let graph_state = match bridge.active_history_graph()? {
            Some(graph) => Some(self.runtime.history_graph_event_state(&graph, &mut bridge)?),
            None => None,
        };
        let token = bridge.begin_native_pop_state(graph_state.as_ref())?;
        self.run_retained_event_with_payload(doc, forms, "popstate", token, graph_state)?;
        Ok(())
    }

    pub(super) fn clear_history_tasks(&mut self) {
        let queue = std::mem::take(&mut self.state.history_events.0);
        self.state.retained -= queue.capacity() * size_of::<HashChangeTask>()
            + queue.iter().map(HashChangeTask::retained_bytes).sum::<usize>();
    }

    pub(super) fn poll_history_task(&mut self, doc: &mut Document, forms: &mut Forms) -> Option<Outcome> {
        if self.state.execution_interrupt.as_ref().is_some_and(|signal| signal.is_cancelled()) {
            return None;
        }
        let task = self.state.history_events.0.pop_front()?;
        if self.state.history_events.0.is_empty() {
            self.clear_history_tasks();
        }
        self.begin_job();
        let before = self.state.errors;
        self.dispatch_retained_event(doc, forms, "hashchange", |bridge| {
            bridge.begin_native_hash_change(&task.old_url, &task.new_url)
        });
        self.state.retained -= task.retained_bytes();
        Some(Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        })
    }

    pub(crate) fn history_presentation(
        &self,
        document: u64,
    ) -> Result<Option<session_history::HistoryPresentation>, String> {
        let history = &self.state.history;
        if history.document != document { return Ok(None); }
        let Some(active) = &history.active else { return Ok(None); };
        let stack = active.try_borrow().map_err(|_| "Session history is busy.")?;
        Ok(stack.presentation(document))
    }
    #[cfg(test)]
    pub fn set_history_context(&mut self, data: HistoryData, document_base: bool, length: usize) {
        let mut history = session_history::Stack::new(session_history::BYTE_ALLOWANCE);
        let location = self
            .state
            .location
            .as_ref()
            .map_or_else(Location::home, |location| location.source.clone());
        for _ in 0..length {
            history
                .update(
                    Entry {
                        scroll_restoration: Default::default(),
                        location: location.clone(),
                        scroll: 0,
                        request: crate::http::Request::Get,
                        document: 0,
                        data: data.clone(),
                    },
                    false,
                )
                .unwrap();
        }
        self.attach_session_history(
            session_history::Shared::from_stack(history),
            0,
            document_base,
        );
    }
}
impl State {
    pub(super) fn queue_hash_change(&mut self, old_url: String, new_url: String) -> Result<(), String> {
        let bound = self.limits.host.string_bytes;
        let available = self.retained_limit.saturating_sub(self.retained);
        if old_url.len() > bound || new_url.len() > bound
            || old_url.capacity().saturating_add(new_url.capacity()) > available
        {
            return Err("Queued hashchange URL allowance exceeded.".into());
        }
        self.copies(new_url.len())?;
        let task = HashChangeTask { queued: Instant::now(), old_url, new_url };
        let bytes = task.retained_bytes();
        let queue = &self.history_events.0;
        let remaining = available.checked_sub(bytes).ok_or("Queued hashchange URL allowance exceeded.")?;
        let mut added = 0;
        if queue.len() == queue.capacity() {
            let slot = size_of::<HashChangeTask>();
            let growth = queue.capacity().max(4).min(remaining / slot);
            if growth == 0 { return Err("Retained hashchange queue allowance exhausted.".into()); }
            let mut next = VecDeque::new();
            next.try_reserve_exact(queue.capacity() + growth)
                .map_err(|_| "Could not reserve hashchange queue storage.")?;
            added = (next.capacity() - queue.capacity()) * slot;
            if added > remaining { return Err("Retained hashchange queue allowance exhausted.".into()); }
            self.copies(queue.len() * slot)?;
            next.append(&mut self.history_events.0);
            self.history_events.0 = next;
        }
        self.history_events.0.push_back(task);
        self.retained += bytes + added;
        Ok(())
    }
}

impl Bridge<'_> {
    fn active_history(&self) -> Result<session_history::Shared, (&'static str, String)> {
        let shared = self.state.history.active.as_ref().ok_or((
            "SecurityError",
            "History requires a fully active document session entry.".into(),
        ))?;
        let history = shared.try_borrow().map_err(|_| {
            (
                "InvalidStateError",
                "History entry authority is busy.".into(),
            )
        })?;
        if history
            .current()
            .is_none_or(|entry| entry.document != self.state.history.document)
        {
            return Err((
                "SecurityError",
                "History requires a fully active document session entry.".into(),
            ));
        }
        Ok(shared.clone())
    }
    pub(super) fn validate_history_active(&self) -> Result<(), (&'static str, String)> {
        self.active_history().map(|_| ())
    }
    pub(super) fn history_target(
        &self,
        args: &[Value],
    ) -> Result<Location, (&'static str, String)> {
        self.active_history()?;
        let current = &self
            .state
            .location
            .as_ref()
            .ok_or((
                "SecurityError",
                "History has no active document URL.".into(),
            ))?
            .source;
        let source = match args.get(2) {
            None | Some(Value::Null | Value::Undefined) => return Ok(current.clone()),
            Some(Value::String(source)) if source.is_empty() => return Ok(current.clone()),
            Some(Value::String(source)) => source,
            _ => {
                return Err((
                    "TypeError",
                    "History URL requires nullable string conversion.".into(),
                ))
            }
        };
        let target =
            crate::navigation::resolve(source, self.state.dynamic.base.as_ref().unwrap_or(current))
                .map_err(|error| ("SecurityError", error))?;
        let allowed = match (&current.url, &target.url) {
            (Some(origin), Some(url)) => origin.same_origin(url),
            (None, None) => current.path == target.path && current.root == target.root,
            _ => false,
        };
        if !allowed {
            return Err((
                "SecurityError",
                "History URL must preserve the document origin and local-file scope.".into(),
            ));
        }
        Ok(target)
    }
    pub(super) fn validate_history_traversal(&self) -> Result<(), (&'static str, String)> {
        if !self.state.enabled || !self.doc.scripting_enabled {
            return Err(("SecurityError", "History traversal is unavailable while scripting is disabled.".into()));
        }
        self.validate_history_active()
    }

    pub(super) fn history_traverse(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        self.validate_history_traversal().map_err(|(_, error)| error)?;
        let delta = match (method, args.first()) {
            ("back", _) => -1,
            ("forward", _) => 1,
            ("go", None) => 0,
            ("go", Some(Value::Number(value))) => webidl_long(*value),
            _ => return Err("History.go requires a converted delta.".into()),
        };
        if self.state.retiring || self.state.beforeunload_dispatching
            || self.state.navigation_requests >= page_navigation::NAVIGATION_REQUEST_ALLOWANCE
        {
            return Ok(Value::Undefined);
        }
        self.state.work(1)?;
        self.state.history.traversals.try_reserve(1)
            .map_err(|_| "Could not reserve a pending history traversal.")?;
        self.state.history.traversals.push_back(delta);
        self.state.navigation_requests += 1;
        Ok(Value::Undefined)
    }

    pub(super) fn history_set_scroll_restoration(&mut self, value: &Value) -> Result<(), String> {
        let Some(mode) = scroll_restoration_mode(value) else { return Ok(()); };
        let shared = self.active_history().map_err(|(_, error)| error)?;
        if let Some(terminal_mode) = &mut self.state.retirement_scroll_mode {
            *terminal_mode = mode;
            return Ok(());
        }
        let mut history = shared.try_borrow_mut().map_err(|_| "History entry authority is busy.")?;
        let previous = history.current().unwrap().scroll_restoration;
        history.set_scroll_restoration(mode)?;
        self.state.history.pending |= previous != mode;
        Ok(())
    }

    pub(super) fn history_get(&mut self, property: &str) -> Result<Value, String> {
        if matches!(property, "length" | "state" | "scrollRestoration") {
            let shared = self.active_history().map_err(|(_, error)| error)?;
            let history = shared
                .try_borrow()
                .map_err(|_| "History entry authority is busy.")?;
            return if property == "length" {
                Ok(Value::Number(history.len() as f64))
            } else if property == "scrollRestoration" {
                let active_mode = history.current().unwrap().scroll_restoration;
                let mode = match self.state.retirement_scroll_mode.unwrap_or(active_mode) {
                    ScrollRestoration::Auto => "auto",
                    ScrollRestoration::Manual => "manual",
                };
                Ok(Value::String(mode.into()))
            } else {
                let data = &history.current().unwrap().data;
                self.state.copies(data.bytes())?;
                data.value()
            };
        }
        match property {
            "constructor" | "__proto__" => {
                Err(format!("History property {property:?} is not implemented."))
            }
            _ => Ok(Value::Undefined),
        }
    }

    pub(super) fn active_history_graph(&self) -> Result<Option<std::sync::Arc<session_history::StateGraph>>, String> {
        let shared = self.active_history().map_err(|(_, error)| error)?;
        let history = shared.try_borrow().map_err(|_| "History entry authority is busy.")?;
        Ok(match &history.current().ok_or("History has no active session entry.")?.data {
            HistoryData::Graph(graph) => Some(graph.clone()),
            _ => None,
        })
    }
    pub(super) fn history_replace(&mut self, args: &[Value]) -> Result<Value, String> {
        self.history_change(args, false)
    }
    pub(super) fn history_push(&mut self, args: &[Value]) -> Result<Value, String> {
        self.history_change(args, true)
    }
    /// Enter an address of this document without a state.
    pub(super) fn enter_history_location(&mut self, target: Location, replace: bool) -> Result<(), String> {
        let shared = self.active_history().map_err(|(_, error)| error)?;
        self.commit_history_data(shared, target, HistoryData::Null, !replace).map(|_| ())
    }
    fn history_change(&mut self, args: &[Value], push: bool) -> Result<Value, String> {
        let shared = self.active_history().map_err(|(_, error)| error)?;
        let data=match args.first(){Some(Value::Null)=>HistoryData::Null,Some(Value::Undefined)=>HistoryData::Undefined,Some(Value::Bool(value))=>HistoryData::Bool(*value),Some(Value::Number(value))=>HistoryData::Number(*value),Some(Value::String(value))=>{self.state.copies(value.len())?;HistoryData::String(script_clone_node::copy_text(value)?)},Some(Value::StringUnits(units))=>{self.state.copies(units.len().saturating_mul(2))?;let mut next=Vec::new();next.try_reserve_exact(units.len()).map_err(|_|"Could not reserve History state code units.")?;next.extend_from_slice(units);HistoryData::StringUnits(next)},Some(Value::BigInt(text))=>{self.state.copies(text.len())?;HistoryData::BigInt(text.clone())},_=>return Err("History object/native state serialization is not implemented; no session entry was changed.".into())};
        let target = self.history_target(args).map_err(|(_, error)| error)?;
        self.commit_history_data(shared, target, data, push)
    }

    pub(super) fn history_change_graph(
        &mut self, args: &[Value], push: bool, graph: std::sync::Arc<session_history::StateGraph>,
    ) -> Result<bool, (Option<&'static str>, String)> {
        let shared = self.active_history().map_err(|(kind, message)| (Some(kind), message))?;
        let target = self.history_target(args).map_err(|(kind, message)| (Some(kind), message))?;
        let active = !self.state.retiring;
        self.commit_history_data(shared, target, HistoryData::Graph(graph), push)
            .map(|_| active).map_err(|message| (None, message))
    }

    fn commit_history_data(
        &mut self, shared: session_history::Shared, target: Location, data: HistoryData, push: bool,
    ) -> Result<Value, String> {
        if self.state.retiring {
            return Ok(Value::Undefined);
        }
        self.state.work(1)?;
        self.state
            .copies(target.display().len().saturating_mul(8))?;
        let location = LocationView::new(&target);
        let mut history = shared
            .try_borrow_mut()
            .map_err(|_| "History entry authority is busy.")?;
        let old = history
            .current()
            .ok_or("History has no active session entry.")?;
        let scroll = self
            .state
            .geometry
            .as_ref()
            .map_or(old.scroll, |geometry| geometry.device_scroll_y());
        self.state
            .copies(session_history::request_copy_work(&old.request)?)?;
        let entry = Entry {
            scroll_restoration: old.scroll_restoration,
            location: target.clone(),
            scroll,
            request: session_history::copy_request(&old.request)?,
            document: self.state.history.document,
            data,
        };
        let index = history.index();
        let change = history
            .prepare(entry, !push)?
            .preserve_scroll(index, scroll);
        self.state.copies(change.movement_bytes())?;
        history.commit(change)?;
        self.state.history.pending = true;
        self.state.location = Some(location);
        if self.state.history.document_base {
            self.state.dynamic.base = Some(target);
        }
        Ok(Value::Undefined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_event_task_retires_by_generation_and_recovers_after_admission_refusal() {
        let old = crate::navigation::address("https://history.test/page#old", &Location::home()).unwrap();
        let new = crate::navigation::address("https://history.test/page#new", &Location::home()).unwrap();
        let mut doc = crate::html::parse("<html><body></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_location(&old);
        page.set_history_context(HistoryData::Null, true, 1);
        let source = Script { node: 0, label: "history task".into(), source:
            "var events=0;window.onhashchange=function(e){events++;document.title=e.oldURL+' '+e.newURL;};".into() };
        assert_eq!(page.start(&mut doc, &mut forms, &[source]).errors, 0, "{}", page.report());
        let generation = crate::javascript::ExecutionInterrupt::new();
        let through = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        page.set_execution_interrupt(generation.for_turn(&through, 1));
        let before = page.state.retained;
        let limit = std::mem::replace(&mut page.state.retained_limit, before);
        let outcome = page.commit_same_document_location(&mut doc, &mut forms, &new, true);
        assert_eq!(outcome.errors, 1);
        assert!(page.state.history_events.deadline().is_none());
        assert_eq!(page.state.retained, before);
        page.state.retained_limit = limit;

        page.commit_same_document_location(&mut doc, &mut forms, &old, true);
        let due = page.state.history_events.deadline().unwrap();
        let retained = page.state.retained;
        assert!(retained > before);
        page.set_execution_interrupt(generation.for_turn(&through, 2));
        assert_eq!(page.state.history_events.deadline(), Some(due));
        assert_eq!(page.state.retained, retained);
        generation.cancel();
        assert!(page.poll_timer_at(&mut doc, &mut forms, due).is_none());
        page.set_execution_interrupt(crate::javascript::ExecutionInterrupt::new());
        assert!(page.state.history_events.deadline().is_none());
        assert_eq!(page.state.retained, before);

        page.commit_same_document_location(&mut doc, &mut forms, &new, true);
        let due = page.state.history_events.deadline().unwrap();
        assert_eq!(page.poll_timer_at(&mut doc, &mut forms, due).unwrap().errors, 0, "{}", page.report());
        assert_eq!(doc.title, format!("{} {}", old.display(), new.display()));
        assert!(page.state.history_events.deadline().is_none());
        assert_eq!(page.console_eval(&mut doc, &mut forms, "if(events!==1)throw 'stale history event';").errors, 0);
    }

    #[test]
    fn history_scroll_restoration_enum_tracks_the_active_entry() {
        let location = crate::navigation::address("https://history.test/start", &Location::home()).unwrap();
        let mut stack = session_history::Stack::new(session_history::BYTE_ALLOWANCE);
        stack.update(Entry {
            scroll_restoration: Default::default(), location: location.clone(), scroll: 0,
            request: crate::http::Request::Get, document: 7, data: HistoryData::Null,
        }, false).unwrap();
        let shared = session_history::Shared::from_stack(stack);
        let mut doc = crate::html::parse("<title>History</title>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_location(&location);
        page.attach_session_history(shared.clone(), 7, true);
        assert_eq!(page.start(&mut doc, &mut forms, &[Script {
            node: 0, label: "history mode".into(), source: r#"
                if(!('scrollRestoration' in history)||history.scrollRestoration!=='auto')throw 'initial mode';
                var calls=0;
                history.scrollRestoration={toString:function(){calls++;return 'manual';},valueOf:function(){throw 'wrong hint';}};
                if(calls!==1||history.scrollRestoration!=='manual')throw 'conversion';
                history.scrollRestoration='MANUAL';
                history.scrollRestoration='\uD800';
                history.scrollRestoration={toString:function(){return '\uDFFF';}};
                history.scrollRestoration=null;
                if(history.scrollRestoration!=='manual')throw 'unknown enum changed mode';
                try{history.scrollRestoration=Symbol();throw 'missing TypeError';}catch(e){if(e.name!=='TypeError')throw e;}
                history.pushState(4,'','#copy');
                if(history.scrollRestoration!=='manual')throw 'push lost mode';
                history.scrollRestoration='auto';
                history.replaceState(6,'','#new');
                if(history.scrollRestoration!=='auto'||history.state!==6||location.hash!=='#new')throw 'replace lost mode';
            "#.into(),
        }]).errors, 0, "{}", page.report());
        assert_eq!(shared.borrow().entry(0).unwrap().scroll_restoration, ScrollRestoration::Manual);
        assert_eq!(shared.borrow().entry(1).unwrap().scroll_restoration, ScrollRestoration::Auto);
        shared.borrow_mut().update(Entry {
            scroll_restoration: Default::default(), location, scroll: 0, request: crate::http::Request::Get,
            document: 8, data: HistoryData::Null,
        }, false).unwrap();
        let outcome = page.console_eval(&mut doc, &mut forms, r#"
            history.scrollRestoration='unknown';
            try{history.scrollRestoration;throw 'missing read guard';}catch(e){if(!(e instanceof DOMException)||e.name!=='SecurityError')throw e;}
            try{history.scrollRestoration='manual';throw 'missing write guard';}catch(e){if(!(e instanceof DOMException)||e.name!=='SecurityError')throw e;}
        "#);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(shared.borrow().current().unwrap().scroll_restoration, ScrollRestoration::Auto);
    }

    #[test]
    fn history_go_converts_signed_delta_and_retires_queued_work() {
        let location = crate::navigation::address("https://history.test/page", &Location::home()).unwrap();
        let mut stack = session_history::Stack::new(session_history::BYTE_ALLOWANCE);
        stack.update(Entry {
            scroll_restoration: Default::default(),
            location: location.clone(), scroll: 0, request: crate::http::Request::Get,
            document: 7, data: HistoryData::Null,
        }, false).unwrap();
        let shared = session_history::Shared::from_stack(stack);
        let mut doc = crate::html::parse("<title>History</title>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_location(&location);
        page.attach_session_history(shared.clone(), 7, true);
        let source = Script { node: 0, label: "history traversal".into(), source: r#"
            var touches=0, delta={valueOf:function(){touches++;return '-4294967297.9';}};
            if(history.go.length!==0||history.back.length!==0||history.forward.length!==0)throw 'IDL arity';
            try{history.go.call({},delta);throw 'missing receiver error';}catch(e){if(e.name!=='TypeError')throw e;}
            if(touches!==0)throw 'wrong receiver coerced delta';
            try{history.go(Symbol());throw 'missing Symbol error';}catch(e){if(e.name!=='TypeError')throw e;}
            try{history.go(1n);throw 'missing BigInt error';}catch(e){if(e.name!=='TypeError')throw e;}
            if(history.go(delta)!==undefined||touches!==1)throw 'delta conversion';
            history.go(4294967298);history.back();history.forward();
            history.go();history.go(Infinity);history.go(undefined);
            if(location.href!=='https://history.test/page')throw 'traversal was synchronous';
        "#.into() };
        assert_eq!(page.start(&mut doc, &mut forms, &[source]).errors, 0, "{}", page.report());
        assert_eq!((0..7).map(|_| page.take_browser_requests().history_delta).collect::<Vec<_>>(),
            [Some(-1), Some(2), Some(-1), Some(1), Some(0), Some(0), Some(0)]);
        assert_eq!(page.take_browser_requests().history_delta, None);

        let generation = crate::javascript::ExecutionInterrupt::new();
        let through = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        page.set_execution_interrupt(generation.for_turn(&through, 1));
        let eval = |page: &mut Page, doc: &mut Document, forms: &mut Forms, code| {
            assert_eq!(page.console_eval(doc, forms, code).errors, 0, "{}", page.report());
        };
        eval(&mut page, &mut doc, &mut forms, "history.back();history.forward();");
        page.set_execution_interrupt(generation.for_turn(&through, 2));
        assert_eq!(page.take_browser_requests().history_delta, Some(-1));
        generation.cancel();
        page.set_execution_interrupt(crate::javascript::ExecutionInterrupt::new());
        assert!(!page.has_navigation_request());
        eval(&mut page, &mut doc, &mut forms, "history.forward();");
        assert_eq!(page.take_browser_requests().history_delta, Some(1));
        eval(&mut page, &mut doc, &mut forms, "history.back();");
        page.clear_host_requests();
        assert!(!page.has_navigation_request());
        shared.borrow_mut().update(Entry {
            scroll_restoration: Default::default(),
            location, scroll: 0, request: crate::http::Request::Get, document: 8, data: HistoryData::Null,
        }, false).unwrap();
        eval(&mut page, &mut doc, &mut forms, r#"
            try{history.back();throw 'inactive request accepted';}catch(e){if(e.name!=='SecurityError')throw e;}
        "#);
        assert!(!page.has_navigation_request());
    }

    #[test]
    fn transferred_stack_retains_synchronous_script_history_and_returns_after_the_last_realm() {
        use std::sync::mpsc::{sync_channel, TryRecvError};
        use std::time::Duration;

        let location = crate::navigation::address("https://history.test/initial", &Location::home()).unwrap();
        let mut stack = session_history::Stack::new(session_history::BYTE_ALLOWANCE);
        stack.update(Entry {
            scroll_restoration: Default::default(),
            location: location.clone(), scroll: 14, request: crate::http::Request::Get,
            document: 7, data: HistoryData::Null,
        }, false).unwrap();
        let shared = session_history::Shared::from_stack(stack);
        let alias = shared.clone();
        let shared = shared.try_into_stack().err().expect("a live alias retains its stack");
        drop(alias);
        let stack = shared.try_into_stack().ok().unwrap();

        let (show, shown) = sync_channel(1);
        let (queue, requests) = sync_channel(1);
        let (resume, paused) = sync_channel(1);
        let (return_stack, returned) = sync_channel(1);
        let watchdog = Duration::from_secs(10);
        let worker = std::thread::spawn(move || {
            let history = session_history::Shared::from_stack_with_return(stack, move |stack| {
                let _ = return_stack.try_send(stack);
            });
            let mut doc = crate::html::parse("<title>Initial</title>");
            doc.scripting_enabled = true;
            let mut forms = Forms::new(&doc);
            let mut page = Page::for_test();
            page.set_location(&location);
            page.set_resource_base(&location);
            page.attach_session_history(history.clone(), 7, true);
            let script = Script { node: 0, label: "worker history".into(), source: r#"
                history.pushState(41, '', '#first');
                if (history.length !== 2 || history.state !== 41) throw 'push was not synchronous';
                history.replaceState(42, '', '#final');
                if (history.length !== 2 || history.state !== 42) throw 'replace was not synchronous';
                document.title = 'updated';
            "#.into() };
            assert_eq!(page.start(&mut doc, &mut forms, &[script]).errors, 0);
            assert_eq!(doc.title, "updated");
            assert!(page.history_presentation(8).unwrap().is_none());
            let presentation = page.history_presentation(7).unwrap().unwrap();
            let controls = presentation.controls;
            show.send(presentation).unwrap();

            // The browser can enqueue its selection while this owner is occupied.
            paused.recv_timeout(watchdog).unwrap();
            let selection = requests.recv_timeout(watchdog).unwrap();
            let target = history.borrow().traversal_target(selection, controls).unwrap().unwrap();
            assert!(target.is_same_document(7, &location));
            assert_eq!((target.index, target.location), (0, location));
            let history = history.try_into_stack().err().expect("a return destination is already registered");
            drop(history);
            // The realm is now the sole history owner.
            assert!(page.history_presentation(7).unwrap().is_some());
        });
        let presentation = shown.recv_timeout(watchdog).unwrap();
        assert_eq!(presentation.address, "https://history.test/initial#final");
        queue.try_send(presentation.controls.select(-1).unwrap()).unwrap();
        assert!(matches!(returned.try_recv(), Err(TryRecvError::Empty)));
        resume.try_send(()).unwrap();
        worker.join().unwrap();
        let stack = returned.recv_timeout(watchdog).unwrap();
        assert_eq!((stack.len(), stack.index()), (2, 1));
        assert!(matches!(stack.current().unwrap().data, HistoryData::Number(42.0)));
        assert!(matches!(returned.try_recv(), Err(TryRecvError::Disconnected)));
    }

    #[test]
    fn history_owned_storage_and_unsupported_data_preserve_current_and_recover() {
        let mut doc = crate::html::parse("<html><body><p>History data fixture</p></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let location =
            crate::navigation::address("https://example.test/page", &Location::home()).unwrap();
        let mut page = Page::new();
        page.set_location(&location);
        page.set_resource_base(&location);
        page.set_history_context(HistoryData::Null, true, 1);
        page.start(&mut doc, &mut forms, &[]);
        let shared = page.state.history.active.as_ref().unwrap().clone();
        let mut bridge = Bridge {
            doc: &mut doc,
            forms: &mut forms,
            state: &mut page.state,
        };
        bridge
            .history_replace(&[Value::Number(-0.0), Value::String(String::new())])
            .unwrap();
        let snapshot = shared.borrow().current().unwrap().location.clone();
        for value in [Value::Object(0), Value::Host(DOCUMENT)] {
            assert!(bridge
                .history_replace(&[
                    value,
                    Value::String(String::new()),
                    Value::String("/must-not-commit".into())
                ])
                .is_err());
            assert_eq!(shared.borrow().current().unwrap().location, snapshot);
            assert!(bridge.state.history.pending);
            assert_eq!(bridge.state.location.as_ref().unwrap().source, location);
            assert!(
                matches!(bridge.history_get("state").unwrap(),Value::Number(value)if value==0.0&&value.is_sign_negative())
            );
        }
        let large = "x".repeat(1024 * 1024 + 1);
        bridge
            .history_replace(&[Value::String(large.clone()), Value::String(String::new())])
            .unwrap();
        assert!(
            matches!(&shared.borrow().current().unwrap().data,HistoryData::String(value)if value==&large)
        );
        for _ in 0..5000 {
            bridge
                .history_replace(&[Value::Null, Value::String(String::new())])
                .unwrap();
        }
        assert_eq!(shared.borrow().len(), 1);
        let before = shared.borrow().storage_bytes();
        shared.borrow_mut().set_limit_for_test(before);
        assert!(bridge
            .history_replace(&[
                Value::String(large),
                Value::String(String::new()),
                Value::String("/quota".into())
            ])
            .is_err());
        assert_eq!(shared.borrow().storage_bytes(), before);
        assert_eq!(bridge.state.location.as_ref().unwrap().source, location);
        shared
            .borrow_mut()
            .set_limit_for_test(session_history::BYTE_ALLOWANCE);
        bridge
            .history_replace(&[Value::Number(-0.0), Value::String(String::new())])
            .unwrap();
        bridge.state.history.active = None;
        assert!(bridge.history_get("length").is_err());
        assert_eq!(
            bridge
                .validate_call(
                    HISTORY,
                    "replaceState",
                    &[Value::Function(0), Value::String(String::new())]
                )
                .unwrap_err()
                .0,
            "SecurityError"
        );
    }
    #[test]
    fn history_push_post_snapshot_copy_refusal_is_prepublication_and_recovers() {
        let mut doc = crate::html::parse("<html><body>POST snapshot</body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let location =
            crate::navigation::address("https://history-post.test/form", &Location::home())
                .unwrap();
        let mut page = Page::new();
        page.set_location(&location);
        page.set_resource_base(&location);
        page.set_history_context(HistoryData::Null, true, 1);
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let shared = page.state.history.active.as_ref().unwrap().clone();
        let mut entry = shared.borrow().current().unwrap().clone();
        entry.request = crate::http::Request::FormPost {
            encoding: crate::http::FormPostEncoding::UrlEncoded,
            body: vec![b'x'; 4096],
            origin: location.url.clone(),
        };
        shared.borrow_mut().update(entry, true).unwrap();
        let before = shared.borrow().storage_bytes();
        page.state.copy_work = 4095;
        assert!(Bridge {
            doc: &mut doc,
            forms: &mut forms,
            state: &mut page.state
        }
        .history_push(&[
            Value::Number(1.0),
            Value::String(String::new()),
            Value::String("/next".into())
        ])
        .is_err());
        assert_eq!(shared.len(), 1);
        assert_eq!(shared.borrow().storage_bytes(), before);
        assert_eq!(page.state.location.as_ref().unwrap().source, location);
        assert!(!page.state.history.pending);
        page.begin_job();
        Bridge {
            doc: &mut doc,
            forms: &mut forms,
            state: &mut page.state,
        }
        .history_push(&[
            Value::Number(1.0),
            Value::String(String::new()),
            Value::String("/next".into()),
        ])
        .unwrap();
        assert_eq!(shared.len(), 2);
        assert!(
            matches!(&shared.borrow().current().unwrap().request,crate::http::Request::FormPost{body,..}if body==&vec![b'x';4096])
        );
    }
}
