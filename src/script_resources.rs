//! Dynamic classic-script preparation on the document thread. Inline execution
//! belongs to the current DOM operation. External requests go to the cancelable worker.

use super::*;
use crate::javascript::{DynamicScriptCandidates, PreparedInlineClassic};
use crate::loader;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize,Ordering};
use crate::script_storage::Lease;

#[path="page_script_orders.rs"]
mod page_script_orders;
pub(crate) use page_script_orders::ScriptOrder;
use page_script_orders::AskedScripts;

pub type DynamicScript=Arc<ScriptRequest>;

#[derive(Default)]
pub(crate) struct BrowserRequests {
    /// The page stopped everything that it asked for before.
    pub(crate) stopped: bool,
    pub(crate) stylesheets: Option<(std::collections::HashSet<usize>, std::collections::VecDeque<SheetOrder>)>,
    pub(crate) images: Option<(std::collections::HashSet<usize>, std::collections::HashSet<usize>, std::collections::VecDeque<DynamicImage>)>,
    pub(crate) native: Option<crate::script_request_core::TransferOrder>,
    pub(crate) more_native: bool,
    pub(crate) fetch_body_read: Option<u64>,
    pub(crate) validation: Option<Option<usize>>,
    pub(crate) navigation: Option<Navigation>,
    /// A script moved the page to a fragment.
    pub(crate) fragment: Option<FragmentMoved>,
    pub(crate) history_delta: Option<i32>,
    pub(crate) more_history: bool,
    pub(crate) scripts: Vec<ScriptOrder>,
    pub(crate) recollect_document_work: bool,
    /// The font faces of the page, if some of them are wanted.
    pub(crate) fonts: Option<crate::fonts::PageFonts>,
}

impl BrowserRequests {
    /// Whether the window has nothing to do for it.
    pub(crate) fn is_empty(&self) -> bool {
        !self.stopped && self.validation.is_none() && !self.moves_the_page() && self.scripts.is_empty()
            && self.native.is_none() && self.fetch_body_read.is_none() && self.fonts.is_none()
            && self.stylesheets.as_ref().is_none_or(|(removed, orders)| removed.is_empty() && orders.is_empty())
            && self.images.as_ref().is_none_or(|(changed, removed, orders)| changed.is_empty() && removed.is_empty() && orders.is_empty())
    }

    /// Whether something stays with the page until the window can take more.
    /// The window may refuse to read on now, so that request comes again.
    pub(crate) fn more(&self) -> bool {
        self.more_native || self.more_history || self.recollect_document_work || self.fetch_body_read.is_some()
    }

    /// Whether another document or another place can follow.
    pub(crate) fn moves_the_page(&self) -> bool {
        self.navigation.is_some() || self.fragment.is_some() || self.history_delta.is_some()
    }
}

#[cfg(test)]
crate::wire::wire!(struct BrowserRequests {
    stopped, stylesheets, images, native, more_native, fetch_body_read, validation, navigation, fragment, history_delta, more_history, scripts,
    recollect_document_work, fonts,
});

impl std::fmt::Debug for BrowserRequests {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserRequests")
            .field("has_validation_report", &self.validation.is_some())
            .field("has_navigation", &self.navigation.is_some())
            .field("has_history_traversal", &self.history_delta.is_some())
            .field("script_count", &self.scripts.len())
            .finish()
    }
}

#[derive(Debug)]
pub struct ScriptRequest {
    pub(crate) number: u64,
    pub node: usize,
    pub(crate) policy_node: usize,
    pub(crate) insertion: crate::csp::ScriptInsertion,
    pub target: crate::navigation::Location,
    pub origin: crate::navigation::Location,
    pub nonce: Option<String>,
    pub policy: Arc<crate::csp::PolicySet>,
    pub(crate) cors_mode: crate::http::CorsSettingsMode,
    pub(crate) integrity: Option<String>,
    /// Charset captured when the element is prepared; later mutations do not alter this request.
    pub(crate) fallback_encoding: crate::text_codec::Encoding,
    /// Maximum source the document can admit when the request is prepared.
    /// Completion rechecks the remaining allowance after other scripts run.
    pub source_limit: usize,
    pub error: Option<String>,
    pub storage_limit:usize,
    pub(crate) order: Option<usize>,
    pub(crate) parser_network: Option<loader::ParserNetwork>,
    pub(crate) _storage:Lease,
    pub(crate) _policy_storage:Arc<Lease>,
}

pub struct ScriptBatch {
    entries:VecDeque<DynamicScript>,
    used:Arc<AtomicUsize>,
    storage:Lease,
}
impl Default for ScriptBatch {fn default()->Self{Self::empty(Arc::new(AtomicUsize::new(0)))}}
impl ScriptBatch {
    fn empty(used:Arc<AtomicUsize>)->Self{Self{entries:VecDeque::new(),storage:Lease::empty(used.clone()),used}}
    #[cfg(test)]
    pub fn pop_front(&mut self)->Option<DynamicScript>{self.entries.pop_front()}
    fn clear(&mut self){self.entries=VecDeque::new();self.storage=Lease::empty(self.used.clone());}
    fn prepare(&self,limit:usize)->Result<(Option<VecDeque<DynamicScript>>,Lease),String> {
        let before=self.entries.capacity();
        if self.entries.len()<before{return Ok((None,Lease::empty(self.used.clone())));}
        let available=limit.saturating_sub(self.used.load(Ordering::Acquire));let slot=size_of::<DynamicScript>();
        let growth=before.max(4).min(available/slot);
        let capacity=before.checked_add(growth).filter(|_|growth>0).ok_or("Dynamic script pending queue storage exhausted.")?;
        let mut next=VecDeque::new();next.try_reserve_exact(capacity).map_err(|_|"Could not reserve dynamic script pending queue.")?;
        let bytes=next.capacity().saturating_sub(before).saturating_mul(slot);
        let storage=Lease::new(self.used.clone(),bytes,limit)?;Ok((Some(next),storage))
    }
}
impl std::ops::Deref for ScriptBatch {type Target=VecDeque<DynamicScript>;fn deref(&self)->&Self::Target{&self.entries}}

pub(super) struct PreparedScriptStart {
    bitmap: Option<Vec<u64>>,
    storage: Lease,
    node: usize,
}

struct OrderedScript {
    request: DynamicScript,
    ready: Option<OrderedResult>,
}

/// An answer that waits until its script may run.
pub(super) struct OrderedResult {
    result: Option<Result<Script, String>>,
    _storage: Option<Lease>,
}

impl OrderedResult {
    fn new(result: Result<Script, String>, bytes: usize, used: &Arc<AtomicUsize>, limits: &crate::javascript::limits::Limits) -> Self {
        let storage = Lease::new(used.clone(), bytes, limits.capacity.script_storage_bytes).ok();
        Self { result: storage.as_ref().map(|_| result), _storage: storage }
    }

    pub(super) fn take(self) -> Result<Script, String> {
        self.result.unwrap_or_else(|| Err("Ordered script completion storage exhausted.".into()))
    }
}

#[derive(Default)]
pub(super) struct DynamicState {
    pub policy: crate::csp::PolicySet,
    pub base: Option<crate::navigation::Location>,
    /// A script changed the base and the window does not know yet.
    pub base_changed: bool,
    pub pending: ScriptBatch,
    asked: AskedScripts,
    /// Storage of answers that wait for the scripts before them.
    answers: Arc<AtomicUsize>,
    ordered: VecDeque<OrderedScript>,
    ordered_storage: Option<Lease>,
    next_order: usize,
    pub(super) ordered_retry: Option<Instant>,
    /// Scripts with `async` that the parser has reached after they arrived.
    pub(super) reached: VecDeque<(DynamicScript, OrderedResult)>,
    started:Vec<u64>,
    started_storage:Option<Lease>,
    shared_policy:Option<(Arc<crate::csp::PolicySet>,Arc<Lease>)>,
    pub(super) mutation_candidates: Option<DynamicScriptCandidates>,
    pub script_count: usize,
    pub source_bytes: usize,
    pub in_flight: usize,
    pub load_ready: bool,
}

impl DynamicState {
    /// Forget the requests for the script of this element and tell how many
    /// there were. An answer that comes later finds none.
    pub(super) fn give_up(&mut self, node: usize) -> usize {
        let before = self.pending.entries.len();
        self.pending.entries.retain(|request| request.node != node);
        before - self.pending.entries.len() + self.asked.give_up(node)
    }

    /// Forget the scripts on their way.
    pub(super) fn stop(&mut self) {
        self.pending.clear();
        self.asked.forget();
        self.ordered = VecDeque::new();
        self.ordered_storage = None;
        self.reached.clear();
        self.in_flight = 0;
    }
}

impl Page {
    /// Move the requests from this turn together, retaining each script's original
    /// origin, policy and storage leases until the browser consumes the batch.
    pub(crate) fn take_browser_requests(&mut self) -> BrowserRequests {
        self.collect_browser_requests(false)
    }

    fn collect_browser_requests(&mut self, native_owner: bool) -> BrowserRequests {
        let navigation = self.take_navigation();
        let history_delta = if navigation.is_none() { self.take_history_traversal() } else { None };
        // Let the App handle navigation before collecting the native owner's
        // scripts. The Page URL can be ahead of the App after a failed projection.
        let recollect_scripts = navigation.is_some() && self.state.dynamic.pending.entries.front()
            .is_some_and(|request| native_owner || request.parser_network.is_some());
        let scripts = if recollect_scripts || history_delta.is_some() {
            Vec::new()
        } else {
            self.take_script_orders()
        };
        BrowserRequests {
            stopped: std::mem::take(&mut self.state.stopped),
            stylesheets: None, images: None,
            native: None,
            more_native: false,
            fetch_body_read: None,
            validation: self.take_validation_report(),
            navigation,
            fragment: self.state.fragments.take(),
            history_delta,
            more_history: self.has_history_traversals(),
            scripts,
            recollect_document_work: recollect_scripts,
            fonts: Some(self.page_fonts()).filter(crate::fonts::PageFonts::waiting).map(|fonts| fonts.apart()),
        }
    }

    pub(crate) fn take_worker_browser_requests(&mut self) -> BrowserRequests {
        // The next frame tells the window which element has the focus.
        self.take_focus_move();
        let mut requests = self.collect_browser_requests(true);
        if requests.navigation.is_some() {
            // Location may start a replacement before the App can admit
            // resources. Leave the exact leases with this document until the
            // App can collect again or the owner retires.
            requests.recollect_document_work |= !self.state.stylesheets.pending.is_empty()
                || !self.state.stylesheets.removed.is_empty()
                || self.state.images.has_changes()
                || self.next_fetch_body_read().is_some()
                || self.native_request_pending_count() != 0;
            return requests;
        }
        if requests.history_delta.is_some() {
            requests.scripts = self.take_script_orders();
        }
        requests.stylesheets = Some((self.take_stylesheet_removals(), self.take_sheet_orders()));
        requests.images = Some(self.take_image_changes());
        requests.fetch_body_read = self.next_fetch_body_read();
        if let Some(order) = self.take_transfer_order() {
            requests.native = Some(order);
            requests.more_native = self.native_request_pending_count() != 0;
        }
        requests
    }

    pub(super) fn run_script(
        &mut self, doc: &mut Document, forms: &mut Forms, script: &Script,
        dynamic_node: Option<usize>,
    ) -> bool {
        self.state.executed=self.state.executed.saturating_add(1);
        // The parser waits for the scripts that it runs while it is not done.
        let point = (dynamic_node.is_none() && self.state.ready == "loading").then_some(script.node);
        // A script from a file cannot replace the document it belongs to.
        let writing = self.state.writing.enter(point, point.is_none());
        let previous;
        let result = {
            let mut bridge = Bridge { doc, forms, state: &mut self.state };
            let node = script.node;
            let is_script_element = dynamic_node.is_none_or(|requested| requested == node)
                && bridge.dom_accessible(node)
                && matches!(bridge.doc.nodes[node].namespace, crate::html::Namespace::Html | crate::html::Namespace::Svg)
                && tag(bridge.doc, node) == "script";
            let module = script.label.module;
            previous = std::mem::replace(&mut bridge.state.current_script, (is_script_element && !module).then_some(node));
            if module {
                // Never fall back to classic evaluation, even if an earlier
                // script removed the element or rewrote its type attribute.
                self.runtime.execute_owned_module(&script.source, script.label.error_filename(), &mut bridge)
            } else if is_script_element {
                self.runtime.execute_owned_classic(
                    &script.source, script.label.error_visibility(), script.label.error_filename(), &mut bridge,
                )
            } else {
                self.runtime.execute(&script.source, &mut bridge)
            }
        };
        if let Err(error) = result {
            let kind = if dynamic_node.is_some() { "dynamic script" } else { "script" };
            self.state.error(&format!("{} ({kind} node {})", script.label.as_str(), script.node), &error);
        }
        let completed = !self.runtime.invocation_failed_fatally();
        // The microtask checkpoint is part of execution. Restore the
        // prior slot before later script jobs and resource/lifecycle events.
        self.microtask_checkpoint(doc, forms);
        self.state.writing.leave(writing);
        self.state.current_script = previous;
        completed
    }

    pub fn set_resource_base(&mut self, base: &crate::navigation::Location) {
        self.state.dynamic.base = Some(base.clone());
    }

    pub fn take_dynamic_scripts(&mut self)->ScriptBatch {
        let used=self.state.dynamic.pending.used.clone();
        std::mem::replace(&mut self.state.dynamic.pending,ScriptBatch::empty(used))
    }

    pub fn clear_host_requests(&mut self) {
        self.state.xhr.cancel();
        self.state.fetch.cancel_all(&mut self.runtime);
        self.runtime.discard_fetch_body_reads();
        self.runtime.clear_rejection_notifications();
        self.clear_message_tasks();
        self.clear_history_tasks();
        self.clear_history_traversals();
        self.clear_stylesheet_requests();
        self.clear_image_requests();
        self.discard_script_load_tasks();
        self.state.navigation = None;
        self.take_focus_move();
    }

    pub(super) fn discard_script_load_tasks(&mut self) {
        self.state.dynamic.stop();
        self.state.dynamic.ordered_retry = None;
        self.state.content_ready_due = None;
        self.state.parser_preparation_tasks = None;
        if self.state.startup.take().is_some() { self.state.writing.abandon(); }
        if self.state.pending_load_event.take().is_some() && !self.state.retiring {
            // Stop abandons the remaining notifications after readiness became
            // complete. Later Location requests use ordinary completed-load history.
            self.state.document_complete = true;
        }
        if !self.state.retiring && self.state.enabled && self.state.ready == "loading" {
            self.state.aborted = true;
            self.state.writing.abort();
            self.state.dynamic.ordered_retry = Some(Instant::now());
        }
        self.state.load_retry = None;
        self.state.dynamic.load_ready = false;
    }

    pub(crate) fn complete_dynamic_script(
        &mut self,
        doc: &mut Document,
        forms: &mut Forms,
        request: &DynamicScript,
        result: Result<Script, String>,
    ) -> Outcome {
        if !self.state.enabled || !doc.scripting_enabled || self.state.retiring {
            return Outcome::default();
        }
        let Some(order) = request.order else {
            if self.state.writing.owns(request.node) {
                return self.complete_written_script(doc, forms, request.node, result);
            }
            if let Some(files) = self.state.writing.rest.as_mut().and_then(|rest| rest.files.as_mut())
                .filter(|files| request.parser_network.is_some() && files.awaits(doc, request.node))
            {
                let bytes = result.as_ref().map_or_else(String::capacity, Script::payload_bytes);
                files.keep(request, OrderedResult::new(result, bytes, &self.state.dynamic.answers, &self.state.limits));
                return Outcome::default();
            }
            return self.run_dynamic_completion(doc, forms, request, result);
        };
        let ordered = &mut self.state.dynamic.ordered;
        let Some(first) = ordered.front().and_then(|entry| entry.request.order) else {
            return Outcome::default();
        };
        let next = order == first;
        let Some(entry) = order.checked_sub(first).and_then(|offset| ordered.get_mut(offset)) else {
            return Outcome::default();
        };
        if !Arc::ptr_eq(&entry.request, request) || entry.ready.is_some() {
            return Outcome::default();
        }
        let bytes = match &result {
            Ok(script) => script.payload_bytes(),
            Err(error) => error.capacity(),
        };
        // The next script waits for no other one. Refusing it for the sake of
        // those behind it would only keep their storage longer.
        let bytes = if next { 0 } else { bytes };
        entry.ready = Some(OrderedResult::new(result, bytes, &self.state.dynamic.answers, &self.state.limits));
        self.drain_ordered_scripts(doc, forms)
    }

    pub(super) fn drain_ordered_scripts(&mut self, doc: &mut Document, forms: &mut Forms) -> Outcome {
        self.state.dynamic.ordered_retry = None;
        if self.state.retiring {
            return Outcome::default();
        }
        if self.state.aborted && self.execution_interrupted() {
            self.state.dynamic.ordered_retry = Some(Instant::now());
            return Outcome::default();
        }
        let mut outcome = if self.state.aborted { self.finish_abort(doc, forms) } else { self.continue_startup(doc, forms) };
        while self.state.dynamic.ordered.front().is_some_and(|entry| entry.ready.is_some()) {
            if self.execution_interrupted() {
                self.state.dynamic.ordered_retry = Some(Instant::now());
                return outcome;
            }
            let entry = self.state.dynamic.ordered.pop_front().unwrap();
            let ready = entry.ready.unwrap();
            let result = ready.take();
            let next = self.run_dynamic_completion(doc, forms, &entry.request, result);
            outcome.layout_changed |= next.layout_changed;
            outcome.errors = outcome.errors.saturating_add(next.errors);
        }
        while let Some((request, answer)) = self.state.dynamic.reached.pop_front() {
            if self.execution_interrupted() {
                self.state.dynamic.reached.push_front((request, answer));
                self.state.dynamic.ordered_retry = Some(Instant::now());
                return outcome;
            }
            let next = self.run_dynamic_completion(doc, forms, &request, answer.take());
            outcome.layout_changed |= next.layout_changed;
            outcome.errors = outcome.errors.saturating_add(next.errors);
        }
        outcome
    }

    /// The parser waits for this script, or the script waits for the parser.
    fn complete_written_script(&mut self, doc: &mut Document, forms: &mut Forms, node: usize, result: Result<Script, String>) -> Outcome {
        let bytes = match &result {
            Ok(script) => script.payload_bytes(),
            Err(error) => error.capacity(),
        };
        let bytes = if self.state.writing.waits() == Some(node) { 0 } else { bytes };
        self.state.dynamic.in_flight = self.state.dynamic.in_flight.saturating_sub(1);
        // The document was stopped, or its scripts ended before their time.
        // The latter still loads.
        if self.state.startup.is_none() {
            return if self.state.dynamic.load_ready { self.finish_loading(doc, forms) } else { Outcome::default() };
        }
        let answer = OrderedResult::new(result, bytes, &self.state.dynamic.answers, &self.state.limits);
        self.state.writing.answers.insert(node, answer);
        self.continue_startup(doc, forms)
    }

    /// Ask for a script of the markup that has its turn when the parser
    /// reaches it.
    pub(super) fn expect_script(&mut self, doc: &mut Document, forms: &mut Forms, entry: loader::ParserAsyncScript, network: loader::ParserNetwork) {
        self.state.writing.expect(entry.node);
        Bridge { doc, forms, state: &mut self.state }.await_script(entry, network);
    }

    /// Refuse a source that the document has no room for.
    pub(super) fn admit_source(&mut self, script: &Script, limited_total: bool) -> bool {
        #[cfg(test)]
        let limited_total = limited_total || self.state.limits.test_entry_arenas;
        let capacity = self.state.limits.capacity;
        let error = if limited_total && script.source.len() > capacity.retained_source.saturating_sub(self.state.dynamic.source_bytes) {
            format!("Dynamic script document source budget is full ({} MiB).", capacity.retained_source / (1024 * 1024))
        } else if script.source.len() > capacity.source_bytes {
            format!("Dynamic script source exceeds the per-script allowance ({} KiB).", capacity.source_bytes / 1024)
        } else {
            self.state.dynamic.source_bytes = self.state.dynamic.source_bytes.saturating_add(script.source.len());
            return true;
        };
        self.state.error("Dynamic script", &error);
        false
    }

    fn run_dynamic_completion(
        &mut self,
        doc: &mut Document,
        forms: &mut Forms,
        request: &DynamicScript,
        result: Result<Script, String>,
    ) -> Outcome {
        self.begin_page_job(result.is_ok() && self.state.dynamic.in_flight != 0);
        let before = self.state.errors;
        self.state.dynamic.in_flight = self.state.dynamic.in_flight.saturating_sub(1);
        let event = match result {
            // Written text took the element out of the page before it was parsed.
            _ if self.state.writing.dropped(request.node) => "",
            Ok(script) => {
                if self.admit_source(&script, request.parser_network.is_some()) {
                    self.run_script(doc, forms, &script, Some(request.node));
                    "load"
                } else { "error" }
            }
            Err(error) => {
                self.state
                    .error(&format!("Dynamic script node {}", request.node), &error);
                "error"
            }
        };
        let event_layout_changed = if event.is_empty() {
            false
        } else if request.parser_network.is_some()
            || self.state.dom.retriable_parser_scripts.contains(&request.node)
        {
            // Parser-origin nodes are absent from the DOM-created resource
            // dispatcher. Use the exact node event route from parser startup.
            self.dispatch_to(doc, forms, node_handle(request.node), event, false, false);
            false
        } else {
            self.dispatch(doc, forms, request.node, event, false).layout_changed
        };
        self.defer_backgrounds_for_layout(event_layout_changed || self.state.changed);
        let loading = if self.state.dynamic.load_ready {
            self.finish_loading(doc, forms)
        } else {
            Outcome::default()
        };
        Outcome {
            prevented: false,
            layout_changed: event_layout_changed
                | loading.layout_changed
                | std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
        }
    }
}

impl Bridge<'_> {
    pub(super) fn dynamic_script_started(&self, node: usize) -> bool {
        self.state.dynamic.started.get(node / 64).is_some_and(|word| word & (1u64 << (node % 64)) != 0)
    }

    pub(super) fn queue_dynamic_script(&mut self, node: usize) -> Result<(), String> {
        if let Some(candidates) = &mut self.state.dynamic.mutation_candidates {
            // Attribute and character-data edits can only request one script.
            if candidates.first.is_some_and(|first| first != node) {
                return Err("A script mutation tried to publish more than one unstaged candidate.".into());
            }
            candidates.first = Some(node);
            return Ok(());
        }
        self.prepare_dynamic_script(node, false).map(|_| ())
    }

    pub(super) fn post_connection_script(&self, node: usize) -> bool {
        self.dom_script(node) && !self.state.dom.fragment_scripts.contains(&node)
    }

    /// A script element in the document that has not run yet. Every change of
    /// its children can let it run.
    pub(super) fn waits_for_text(&self, node: usize) -> bool {
        self.supports_script_preparation(node) && self.doc.nodes.connected(node)
            && !self.state.dom.fragment_scripts.contains(&node) && !self.dynamic_script_started(node)
    }

    pub(super) fn stage_inserted_dynamic_scripts(&mut self, descendants: &[usize], parents: &[usize]) -> Result<bool, String> {
        if self.state.dynamic.mutation_candidates.is_none() {
            return Ok(false);
        }
        // Reserve before the tree changes. The runtime keeps the charge
        // through the entire candidate list, including reentrant operations.
        self.state.work(descendants.len().saturating_add(parents.len()).saturating_mul(2))?;
        // The children-changed hooks of the parents, the old one first,
        // precede descendant post-connection hooks.
        let nodes = || parents.iter().copied().filter(|&parent| self.waits_for_text(parent))
            .chain(descendants.iter().copied().filter(|&node| self.post_connection_script(node)))
            .filter(|&node| !self.dynamic_script_started(node));
        let count = nodes().count().saturating_sub(1);
        let mut remaining = Vec::new();
        let mut storage = None;
        if count != 0 {
            let limit = self.state.limits.host.retained_bytes;
            let bytes = count.checked_mul(size_of::<usize>()).ok_or("Dynamic script candidate storage overflow.")?;
            let mut lease = Lease::new(self.state.dynamic.pending.used.clone(), bytes, limit)?;
            remaining.try_reserve_exact(count).map_err(|_| "Could not reserve dynamic script candidates.")?;
            lease.replace(bytes, remaining.capacity().saturating_mul(size_of::<usize>()), limit)?;
            storage = Some(lease);
        }
        let mut candidates = nodes();
        let first = candidates.next();
        remaining.extend(candidates);
        self.state.dynamic.mutation_candidates = Some(DynamicScriptCandidates { first, remaining, _storage: storage });
        Ok(true)
    }

    pub(super) fn queue_inserted_dynamic_scripts(&mut self, descendants: &[usize], parents: &[usize]) -> Result<(), String> {
        for &parent in parents {
            if self.waits_for_text(parent) { self.queue_dynamic_script(parent)?; }
        }
        for &node in descendants {
            if self.post_connection_script(node) {
                self.queue_dynamic_script(node)?;
            }
        }
        Ok(())
    }

    pub(super) fn prepare_connected_dynamic_script(&mut self, node: usize) -> Result<Option<PreparedInlineClassic>, String> {
        if !self.state.enabled || !self.doc.scripting_enabled || self.state.retiring {
            return Ok(None);
        }
        self.prepare_dynamic_script(node, true)
    }

    fn prepare_dynamic_script(&mut self, node: usize, can_execute_inline: bool) -> Result<Option<PreparedInlineClassic>, String> {
        use crate::loader::ScriptKind;
        self.state.rebuild(self.doc)?;
        if tag(self.doc, node) != "script"
            || !self.supports_script_preparation(node)
            || !self.doc.nodes.connected(node)
            || self.dynamic_script_started(node)
            || self.state.dom.fragment_scripts.contains(&node)
        {
            return Ok(None);
        }
        if self.doc.attr(node, "src").is_none() && !loader::has_script_text(self.doc, node) {
            return Ok(None); // An empty script can acquire src/text later.
        }
        let kind = loader::script_kind(self.doc, node);
        if kind == ScriptKind::Inert
            || kind != ScriptKind::Classic && self.state.dom.retriable_parser_scripts.contains(&node)
        {
            return Ok(None); // Non-JavaScript data blocks are inert.
        }
        if kind == ScriptKind::Classic && (self.doc.attr(node, "nomodule").is_some()
            || loader::check_classic_script_event(self.doc, node).is_err())
        {
            let start = self.prepare_dynamic_script_start(node, 0)?;
            self.commit_dynamic_script_start(start);
            return Ok(None);
        }
        if can_execute_inline && kind == ScriptKind::Classic && self.doc.attr(node, "src").is_none() {
            if self.state.writing.take_ended(node) && (self.state.interrupted() || self.state.sheet_holds_scripts(self.doc)) {
                self.keep_written_inline(node);
                return Ok(None);
            }
            return Ok(self.prepare_connected_inline_classic(node));
        }
        let ordered = kind == ScriptKind::Classic && self.doc.attr(node, "async").is_none()
            && !self.state.dom.force_async.contains(&node);
        // An empty address only reports an error. The parser goes on.
        let parsed = self.state.writing.take_ended(node) && ordered && self.doc.attr(node, "src").is_some_and(|source| !source.trim().is_empty());
        self.queue_external_script(node, kind, ordered && !parsed, None, false)?;
        if parsed {
            if self.doc.attr(node, "defer").is_some() { self.state.writing.defer(node); } else { self.state.writing.wait_for(node); }
        }
        Ok(None)
    }

    /// A written script without an address is ready, but a style sheet before
    /// it is not, or the turn has ended. The parser waits at its end tag.
    fn keep_written_inline(&mut self, node: usize) {
        match self.prepare_connected_inline_source(node) {
            Ok((source, _)) => {
                let script = Script { node, source, label: loader::ScriptLabel::parser_inline(format!("inline node {node}")) };
                let bytes = script.payload_bytes();
                let answer = OrderedResult::new(Ok(script), bytes, &self.state.dynamic.answers, &self.state.limits);
                self.state.writing.answers.insert(node, answer);
                self.state.writing.wait_with_inline(node);
            }
            Err(error) => self.state.error("Written script", &error),
        }
    }

    fn prepare_connected_inline_classic(&mut self, node: usize) -> Option<PreparedInlineClassic> {
        let (source, storage) = match self.prepare_connected_inline_source(node) {
            Ok(assembled) => assembled,
            Err(error) => {
                self.state.error("Dynamic inline script", &error);
                return None;
            }
        };
        self.state.dynamic.source_bytes = self.state.dynamic.source_bytes.saturating_add(source.len());
        self.state.executed = self.state.executed.saturating_add(1);
        let previous = self.state.current_script.replace(node);
        Some(PreparedInlineClassic { source, previous, _storage: storage })
    }

    fn prepare_connected_inline_source(&mut self, node: usize) -> Result<(String, Lease), String> {
        #[cfg(test)]
        if self.state.limits.test_entry_arenas && self.state.dynamic.script_count >= self.state.limits.capacity.programs {
            return Err("Document script attempt limit reached.".into());
        }
        let start = self.prepare_dynamic_script_start(node, 0)?;
        self.commit_dynamic_script_start(start);
        self.state.dynamic.script_count = self.state.dynamic.script_count.saturating_add(1);
        self.state.work(self.doc.nodes[node].children.len())?;
        let mut bytes = 0usize;
        for &child in &self.doc.nodes[node].children {
            if let NodeKind::Text(text) | NodeKind::Cdata(text) = &self.doc.nodes[child].kind {
                bytes = bytes.saturating_add(text.scalar()?.len());
            }
        }
        self.state.copies(bytes)?;
        let previous_bytes = 0;
        #[cfg(test)]
        let previous_bytes = if self.state.limits.test_entry_arenas { self.state.dynamic.source_bytes } else { previous_bytes };
        let capacity = self.state.limits.capacity;
        loader::check_script_size(bytes, previous_bytes, capacity)?;
        let limit = self.state.limits.host.retained_bytes;
        let mut storage = Lease::new(self.state.dynamic.pending.used.clone(), bytes, limit)?;
        let mut source = String::new();
        source.try_reserve_exact(bytes).map_err(|_| "Could not reserve inline script source.")?;
        storage.replace(bytes, source.capacity(), limit)?;
        let source = loader::script_text(self.doc, node, previous_bytes, capacity, source)?;
        // Preparation through a DOM mutation sees every installed meta policy.
        self.state.dynamic.policy.allows_inline(usize::MAX, crate::csp::nonce(self.doc, node), &source)?;
        Ok((source, storage))
    }

    /// Ask for a script that the parser waits for. Without a request no answer
    /// comes, and the parser must not wait.
    fn await_script(&mut self, entry: loader::ParserAsyncScript, network: loader::ParserNetwork) {
        let node = entry.node;
        let before = self.state.dynamic.in_flight;
        let asked = self.queue_parser_async_script(entry, network);
        if let Some(error) = asked.err().or_else(|| (self.state.dynamic.in_flight == before).then(|| "The script was not asked for.".to_owned())) {
            let answer = OrderedResult::new(Err(error), 0, &self.state.dynamic.answers, &self.state.limits);
            self.state.writing.answers.insert(node, answer);
        }
    }

    /// The parser has reached a script whose file has another address than the
    /// one that was asked for. Its old answer counts no more.
    pub(super) fn ask_for_moved_script(&mut self, node: usize, network: loader::ParserNetwork) {
        let dynamic = &mut self.state.dynamic;
        let given_up = dynamic.give_up(node);
        dynamic.in_flight = dynamic.in_flight.saturating_sub(given_up);
        self.state.writing.answers.remove(&node);
        let entry = loader::ParserAsyncScript { node, policy_refused: false, turn: None };
        if self.state.writing.owns(node) { return self.await_script(entry, network); }
        if let Err(error) = self.queue_parser_async_script(entry, network) { self.state.error("Parser async script", &error); }
    }

    pub(super) fn queue_parser_async_script(&mut self, entry: loader::ParserAsyncScript, network: loader::ParserNetwork) -> Result<(), String> {
        self.queue_external_script(entry.node, crate::loader::ScriptKind::Classic, false, Some(network), entry.policy_refused)
    }

    fn queue_external_script(&mut self, node: usize, kind: crate::loader::ScriptKind, ordered: bool, parser_network: Option<loader::ParserNetwork>, parser_policy_refused: bool) -> Result<(), String> {
        use crate::loader::ScriptKind;
        // Preparation after parsing sees every installed meta policy, even
        // when the script element originally preceded that policy in markup.
        let policy_node = if parser_network.is_none() && self.state.dom.retriable_parser_scripts.contains(&node) {
            usize::MAX
        } else {
            node
        };
        let source = self.doc.attr(node, "src").map(str::to_owned);
        #[cfg(test)]
        if self.state.limits.test_entry_arenas&&self.state.dynamic.script_count>=self.state.limits.capacity.programs {
            self.state.error(
                "Dynamic script",
                &format!("Document script attempt limit reached ({} including parser-loaded scripts).", self.state.limits.capacity.programs),
            );
            return Ok(());
        }
        let origin = self
            .state
            .location
            .as_ref()
            .map(|l| l.source.clone())
            .unwrap_or_else(crate::navigation::Location::home);
        // Async parser work shares this queue. Only an eligible script
        // created by the document can carry non-parser request metadata.
        let insertion = if parser_network.is_none() && self.post_connection_script(node)
            && !self.state.dom.retriable_parser_scripts.contains(&node) && !self.state.writing.wrote_script(node)
        {
            crate::csp::ScriptInsertion::Created
        } else {
            crate::csp::ScriptInsertion::Parser
        };
        let nonce = crate::csp::nonce(self.doc, node).map(str::to_owned);
        let cors_mode = crate::http::CorsSettingsMode::from_attribute(self.doc.attr(node, "crossorigin"));
        let fallback_encoding = crate::loader::script_fallback(self.doc, node);
        let integrity = crate::subresource_integrity::declaration(self.doc.attr(node, "integrity"));
        let prepare = (|| {
            if parser_policy_refused {
                // A refusal captured by the loader cannot be reopened by the async worker.
                return Err("Parser classic script request was refused by document network policy.".to_owned());
            }
            if kind == ScriptKind::Module {
                return Err("Dynamic JavaScript modules are not implemented.".to_owned());
            }
            let reference = source.as_deref().ok_or(
                "Inline classic execution is unavailable in this native operation.",
            )?;
            if reference.trim().is_empty() {
                return Err("Dynamic script src is empty.".into());
            }
            let base = self.state.dynamic.base.as_ref().unwrap_or(&origin);
            // Before the first script the whole markup is in its place.
            let ahead = parser_network.is_some() && self.state.writing.rest.is_none();
            let base = if ahead { crate::css::links::base(self.doc, node, &origin, base) } else { base };
            let target = self.state.dynamic.policy.upgrade_resource(policy_node,
                &crate::navigation::resolve(reference, base)?)?;
            let url = target
                .url
                .as_ref()
                .ok_or("Dynamic scripts currently require HTTP or HTTPS URLs.")?;
            let own = self.state.origin.as_ref().filter(|_| origin.url.is_some())
                .ok_or("Local pages do not automatically fetch network scripts.")?;
            crate::http::check_classic_script_origin(own, url)?;
            self.state
                .dynamic
                .policy
                .allows_script_request_redirected_with_mode(
                    policy_node, nonce.as_deref(), &target, insertion, false, cors_mode)?;
            Ok(target)
        })();
        let (target, error) = match prepare {
            Ok(target) => (target, None),
            Err(error) => (origin.clone(), Some(error)),
        };
        let limit=self.state.limits.host.retained_bytes;
        let used=self.state.dynamic.pending.used.clone();
        let (policy,policy_storage)=match &self.state.dynamic.shared_policy {
            Some((policy,storage)) if policy.as_ref()==&self.state.dynamic.policy=>(policy.clone(),storage.clone()),
            _=>{
                let policy=self.state.dynamic.policy.clone();let bytes=policy.owned_bytes()+size_of::<Lease>()+4*size_of::<usize>();self.state.copies(bytes)?;
                let storage=Arc::new(Lease::new(used.clone(),bytes,limit)?);
                (Arc::new(policy),storage)
            }
        };
        let integrity = integrity.filter(|_| error.is_none());
        let bytes=size_of::<ScriptRequest>()+2*size_of::<usize>()+AskedScripts::PLACE+target.payload_bytes()+origin.payload_bytes()+nonce.as_ref().map_or(0,String::capacity)+error.as_ref().map_or(0,String::capacity)+integrity.map_or(0,str::len);
        self.state.copies(bytes)?;
        let mut storage=Lease::new(used.clone(),bytes,limit)?;
        let integrity = if let Some(metadata) = integrity {
            let mut capture = String::new();
            capture.try_reserve_exact(metadata.len()).map_err(|_| "Could not reserve script integrity metadata.")?;
            storage.replace(metadata.len(), capture.capacity(), limit)?;
            capture.push_str(metadata);
            Some(capture)
        } else {
            None
        };
        let queue_minimum = if self.state.dynamic.pending.len() == self.state.dynamic.pending.capacity() {
            size_of::<DynamicScript>()
        } else {
            0
        };
        let start = self.prepare_dynamic_script_start(node, queue_minimum)?;
        let (queue,queue_storage)=self.state.dynamic.pending.prepare(limit)?;
        if queue.is_some(){self.state.copies(self.state.dynamic.pending.len()*size_of::<DynamicScript>())?;}
        let in_flight=self.state.dynamic.in_flight.checked_add(1).ok_or("Dynamic script in-flight counter overflow.")?;
        let order = ordered.then_some(self.state.dynamic.next_order);
        let ordered_reservation = if order.is_some() { Some(self.prepare_ordered_script(limit)?) } else { None };
        let limits = self.state.limits;
        let limited_total = parser_network.is_some();
        #[cfg(test)]
        let limited_total = limited_total || limits.test_entry_arenas;
        let source_limit = if limited_total {
            limits.capacity.source_bytes.min(limits.capacity.retained_source.saturating_sub(self.state.dynamic.source_bytes))
        } else {
            limits.capacity.source_bytes
        };
        let number=self.state.dynamic.asked.number();
        let request=Arc::new(ScriptRequest{number,node,policy_node,insertion,target,origin,nonce,policy:policy.clone(),cors_mode,integrity,fallback_encoding,source_limit,error,order,
            storage_limit:limits.capacity.script_storage_bytes,parser_network,_storage:storage,_policy_storage:policy_storage.clone()});
        self.commit_dynamic_script_start(start);
        if let Some(mut next)=queue{next.append(&mut self.state.dynamic.pending.entries);self.state.dynamic.pending.entries=next;}
        self.state.dynamic.pending.storage.merge(queue_storage);
        self.state.dynamic.shared_policy=Some((policy,policy_storage));
        if let Some(reservation) = ordered_reservation {
            let dynamic = &mut self.state.dynamic;
            dynamic.next_order += 1;
            if let Some((mut queue, lease)) = reservation {
                queue.append(&mut dynamic.ordered);
                dynamic.ordered = queue;
                if let Some(storage) = &mut dynamic.ordered_storage {
                    storage.merge(lease);
                } else {
                    dynamic.ordered_storage = Some(lease);
                }
            }
            dynamic.ordered.push_back(OrderedScript { request: request.clone(), ready: None });
        }
        self.state.dynamic.pending.entries.push_back(request);
        self.state.dynamic.script_count=self.state.dynamic.script_count.saturating_add(1);
        self.state.dynamic.in_flight=in_flight;
        Ok(())
    }

    fn prepare_ordered_script(&mut self, limit: usize) -> Result<Option<(VecDeque<OrderedScript>, Lease)>, String> {
        let dynamic = &self.state.dynamic;
        dynamic.next_order.checked_add(1).ok_or("Ordered script index overflow.")?;
        let capacity = dynamic.ordered.capacity();
        if dynamic.ordered.len() < capacity {
            return Ok(None);
        }
        let used = dynamic.pending.used.clone();
        let slot = size_of::<OrderedScript>();
        let available = limit.saturating_sub(used.load(Ordering::Acquire));
        let extra = capacity.max(1).min(available / slot);
        let needed = capacity.checked_add(extra).filter(|_| extra > 0)
            .ok_or("Ordered script queue storage exhausted.")?;
        let mut queue = VecDeque::new();
        self.state.copies(capacity.saturating_mul(slot))?;
        queue.try_reserve_exact(needed).map_err(|_| "Could not reserve ordered script queue.")?;
        let lease = Lease::new(used, queue.capacity().saturating_sub(capacity).saturating_mul(slot), limit)?;
        Ok(Some((queue, lease)))
    }

    pub(super) fn prepare_dynamic_script_start(&mut self, node: usize, queue_bytes: usize) -> Result<PreparedScriptStart, String> {
        let block = node / 64;
        let required = block.checked_add(1).ok_or("Dynamic script identity bitmap overflow.")?;
        let extra = required.saturating_sub(self.state.dynamic.started.len());
        let limit = self.state.limits.host.retained_bytes;
        let used = self.state.dynamic.pending.used.clone();
        let available = limit.saturating_sub(used.load(Ordering::Acquire))
            .checked_sub(queue_bytes).ok_or("Dynamic script queue backing exhausted.")?;
        let (bitmap, added) = retained_storage::grow(&self.state.dynamic.started, extra, available)?;
        let storage = Lease::new(used, added, limit)?;
        self.state.work(extra)?;
        if bitmap.is_some() {
            self.state.copies(self.state.dynamic.started.len() * size_of::<u64>())?;
        }
        Ok(PreparedScriptStart { bitmap, storage, node })
    }

    pub(super) fn commit_dynamic_script_start(&mut self, start: PreparedScriptStart) {
        let PreparedScriptStart { bitmap, storage, node } = start;
        let block = node / 64;
        let dynamic = &mut self.state.dynamic;
        if let Some(mut next) = bitmap {
            next.append(&mut dynamic.started);
            dynamic.started = next;
        }
        if block >= dynamic.started.len() {
            dynamic.started.resize(block + 1, 0);
        }
        if let Some(existing) = &mut dynamic.started_storage {
            existing.merge(storage);
        } else {
            dynamic.started_storage = Some(storage);
        }
        self.mark_reserved_dynamic_script_start(node);
    }

    pub(super) fn mark_reserved_dynamic_script_start(&mut self, node: usize) {
        self.state.dynamic.started[node / 64] |= 1u64 << (node % 64);
    }
}

#[cfg(test)]
#[path="script_resource_storage_tests.rs"]
mod storage_tests;
