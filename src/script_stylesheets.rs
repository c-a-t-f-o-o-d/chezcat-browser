//! Live LINK stylesheets use the existing CSS renderer and real, bounded
//! HTTP responses. Attribute changes invalidate old completions; no stylesheet
//! or load event is invented when a request is blocked or canceled.
use super::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

#[cfg(test)]
#[path = "script_link_charset_tests.rs"]
mod charset_tests;

pub type DynamicStylesheet = Arc<StylesheetRequest>;

#[derive(Debug)]
struct PendingStorage { used: Arc<AtomicUsize>, bytes: usize }
impl Drop for PendingStorage {
    fn drop(&mut self) { self.used.fetch_sub(self.bytes, Ordering::AcqRel); }
}

#[derive(Debug)]
pub struct StylesheetRequest {
    pub limits: crate::css::StylesheetLimits,
    pub node: usize,
    /// The place that decides which policies of the markup count.
    pub(crate) policy_node: usize,
    pub generation: u64,
    /// Never changes once the request is made.
    pub(crate) mode: crate::http::StylesheetMode,
    pub cancel: Arc<AtomicBool>,
    pub target: crate::navigation::Location,
    pub origin: crate::navigation::Location,
    pub nonce: Option<String>,
    pub(crate) integrity: Option<String>,
    pub policy: Arc<crate::csp::PolicySet>,
    pub error: Option<String>,
    pub storage_limit: usize,
    pub(crate) parser_network: Option<crate::loader::ParserNetwork>,
    /// The text of a style element, for the sheets that it imports. The target
    /// is its base address.
    pub(crate) inline: Option<Arc<str>>,
    /// The encoding of a sheet that names none.
    pub(crate) environment: crate::text_codec::Encoding,
    _storage: PendingStorage,
}

#[derive(Clone, PartialEq, Eq)]
struct SheetKey {
    href: String,
    nonce: Option<String>,
    integrity: Option<String>,
    crossorigin: Option<String>,
    /// The text of a style element that imports sheets.
    inline: Option<Arc<str>>,
}

#[derive(Default)]
struct SheetEntry {
    key: Option<SheetKey>,
    generation: u64,
    /// The current request has no answer yet.
    asked: bool,
    /// A sheet that this one imports could not be had.
    incomplete: bool,
    cancel: Arc<AtomicBool>,
}

pub(super) struct FragmentLinks(Vec<(SheetEntry, DynamicStylesheet)>);

#[derive(Default)]
pub(super) struct StylesheetState {
    pub pending: VecDeque<DynamicStylesheet>,
    asked: AskedSheets,
    pub removed: HashSet<usize>,
    entries: HashMap<usize, SheetEntry>,
    pending_storage: Arc<AtomicUsize>,
    policy: Option<Arc<crate::csp::PolicySet>>,
    pub source_bytes: usize,
    pub source_rules: usize,
    pub sources: HashMap<usize, crate::css::StylesheetUsage>,
    pub source_capacity: usize,
    pub withheld_capacity: usize,
    pub sources_prepared: bool,
    pub source_setup_error: Option<String>,
    pub in_flight: usize,
    /// Links that the parser made. Scripts after one wait for its sheet.
    parsed: HashSet<usize>,
    /// Links whose current request holds back drawing.
    drawing: HashSet<usize>,
    /// Outcomes of sheets that the parser has not reached yet.
    unreached: Vec<(usize, &'static str)>,
}

#[path="script_style_batches.rs"]
mod batches;
#[path="page_sheet_orders.rs"]
mod page_sheet_orders;
pub(crate) use page_sheet_orders::SheetOrder;
use page_sheet_orders::AskedSheets;

pub(super) enum InlineSheetPlan {
    Disconnected,
    Withheld(Option<String>),
    Admitted { source: crate::css::StylesheetUsage, total: crate::css::StylesheetUsage },
}

/// The fragment slice admits no LINK attributes, including seemingly inert
/// metadata. Later author mutations use the normal checked stylesheet path.
pub(super) fn bare_fragment_link(doc: &Document, node: usize) -> bool {
    doc.nodes.get(node).is_some_and(|item|
        item.namespace == crate::html::Namespace::Html && item.children.is_empty()
            && matches!(&item.kind, NodeKind::Element {tag, attrs, ..} if tag == "link" && attrs.is_empty()))
}

impl StylesheetState {
    pub(super) fn source_metadata_bytes(&self) -> usize {
        self.source_capacity * std::mem::size_of::<(usize, crate::css::StylesheetUsage)>() + self.withheld_capacity*std::mem::size_of::<usize>()
    }

    pub(super) fn retire_source(&mut self, node: usize) {
        if let Some(source) = self.sources.remove(&node) {
            self.source_bytes = self.source_bytes.checked_sub(source.bytes).expect("owned stylesheet bytes");
            self.source_rules = self.source_rules.checked_sub(source.rules).expect("owned stylesheet rules");
        }
    }

    /// A keyless retired entry still owns generation/cancellation history and
    /// possibly a worker completion outside `pending`. Never erase that state
    /// through fragment replacement. A pristine empty entry has never issued
    /// a request, including when an inert attribute change created the entry.
    fn permits_bare_fragment_removal(&self, node: usize) -> bool {
        !self.removed.contains(&node) && !self.pending.iter().any(|request| request.node == node)
            && self.entries.get(&node).is_none_or(|entry|
                entry.key.is_none() && entry.generation == 0 && !entry.cancel.load(Ordering::Acquire))
    }
}

pub(super) fn link_attribute(property: &str) -> Option<&'static str> {
    Some(match property {
        "href" => "href",
        "rel" => "rel",
        "type" => "type",
        "charset" => "charset",
        "media" => "media",
        "as" => "as",
        "nonce" => "nonce",
        "integrity" => "integrity",
        "crossOrigin" => "crossorigin",
        "referrerPolicy" => "referrerpolicy",
        "fetchPriority" => "fetchpriority",
        "disabled" => "disabled",
        _ => return None,
    })
}

impl State {
    fn prepare_stylesheet_source(
        &mut self, node: usize, source: &str, limits: crate::css::StylesheetLimits,
    ) -> Result<(crate::css::StylesheetUsage, crate::css::StylesheetUsage), String> {
        let old = self.stylesheets.sources.get(&node).copied().unwrap_or_default();
        let used = crate::css::StylesheetUsage {
            bytes: self.stylesheets.source_bytes.checked_sub(old.bytes).ok_or("Stylesheet byte ownership mismatch.")?,
            rules: self.stylesheets.source_rules.checked_sub(old.rules).ok_or("Stylesheet rule ownership mismatch.")?,
        };
        let total = limits.accept(source, used)?;
        let record = crate::css::StylesheetUsage { bytes: total.bytes - used.bytes, rules: total.rules - used.rules };
        self.reserve_stylesheet_source_slots(usize::from(!self.stylesheets.sources.contains_key(&node)))?;
        Ok((record, total))
    }

    pub(super) fn sheet_holds_scripts(&self, doc: &Document) -> bool {
        let sheets = &self.stylesheets;
        sheets.parsed.iter().any(|&node| sheets.entries.get(&node).is_some_and(|entry| entry.asked) && crate::css::links::awaited(doc, node) && doc.nodes.connected(node))
    }

    /// Whether a style sheet of the head is on its way. The page shows nothing
    /// until then.
    /// https://html.spec.whatwg.org/multipage/dom.html#render-blocked
    pub(super) fn sheet_holds_drawing(&self, doc: &Document) -> bool {
        let sheets = &self.stylesheets;
        sheets.drawing.iter().any(|&node| sheets.entries.get(&node).is_some_and(|entry| entry.asked) && crate::css::links::awaited(doc, node)
            && (self.startup.is_some() || doc.nodes.connected(node)))
    }

    pub(super) fn clear_stylesheet_requests(&mut self) {
        let sheets = &mut self.stylesheets;
        sheets.pending.clear();
        sheets.in_flight = 0;
        for entry in sheets.entries.values_mut() {
            sheets.asked.stop(&entry.cancel, &self.xhr.transfers);
            entry.generation = entry.generation.saturating_add(1);
            entry.asked = false;
        }
        sheets.unreached.clear();
        // No answer is waited for any more.
        sheets.asked.forget();
    }

    /// A script can have waited for a sheet that is there, gone or changed.
    fn sheet_settled(&mut self) {
        if self.startup.is_some() { self.dynamic.ordered_retry = Some(std::time::Instant::now()); }
    }

    /// The parser made this link.
    pub(super) fn parsed_link(&mut self, doc: &Document, node: usize) {
        self.stylesheets.parsed.insert(node);
        if !crate::loader::in_body(doc, node) { self.stylesheets.drawing.insert(node); }
    }

    pub(super) fn reserve_stylesheet_source_slots(&mut self,added:usize)->Result<(),String>{
        let required=self.stylesheets.sources.len().checked_add(added).ok_or("Stylesheet source count overflow.")?;
        if required<=self.stylesheets.sources.capacity(){return Ok(());}
        let slot=std::mem::size_of::<(usize,crate::css::StylesheetUsage)>();let before=self.stylesheets.source_capacity;let available=self.retained_limit.saturating_sub(self.retained);
        self.work(before.saturating_mul(2))?;
        let target=if required<=before{before}else{before.checked_add(before.max(4).max(required-before).min(available/slot)).filter(|target|*target>=required).ok_or("Stylesheet source ownership storage exhausted.")?};
        let mut replacement=HashMap::new();replacement.try_reserve(target).map_err(|_|"Cannot allocate stylesheet source ownership.")?;
        let bytes=replacement.capacity().checked_sub(before).and_then(|slots|slots.checked_mul(slot)).ok_or("Stylesheet ownership capacity overflow.")?;
        let copied=self.stylesheets.sources.len().checked_mul(slot).ok_or("Stylesheet ownership movement overflow.")?;
        self.replace_storage(0,bytes,copied)?;replacement.extend(self.stylesheets.sources.drain());self.stylesheets.source_capacity=replacement.capacity();self.stylesheets.sources=replacement;Ok(())
    }

    fn commit_stylesheet_source(&mut self, node: usize, source: crate::css::StylesheetUsage, total: crate::css::StylesheetUsage) {
        self.stylesheets.sources.insert(node, source);
        self.stylesheets.source_bytes = total.bytes;
        self.stylesheets.source_rules = total.rules;
    }
}

impl Page {
    /// Prepare initial ownership before start_document resets execution state.
    pub fn set_stylesheet_sources(&mut self, doc: &Document, external: &HashMap<usize, String>) {
        let result = (|| -> Result<_, String> {
            let (accepted, _, total) = crate::css::accepted_stylesheets(doc, external);
            let mut records = HashMap::new();
            records.try_reserve(accepted.len()).map_err(|_| "Cannot reserve stylesheet source ownership.")?;
            let bytes = records.capacity().checked_mul(std::mem::size_of::<(usize, crate::css::StylesheetUsage)>()).and_then(|bytes|doc.withheld_inline_styles.capacity().checked_mul(std::mem::size_of::<usize>()).and_then(|flags|bytes.checked_add(flags)))
                .ok_or("Stylesheet source ownership size overflow.")?;
            if bytes > self.state.limits.host.retained_bytes {
                return Err("Stylesheet source ownership exceeds host retained storage.".into());
            }
            for (node, source) in accepted {
                let usage = doc.stylesheet_limits.accept(&source, crate::css::StylesheetUsage::default())?;
                records.insert(node, usage);
            }
            Ok((records, total))
        })();
        self.state.stylesheets.sources_prepared = true;
        self.state.stylesheets.withheld_capacity=doc.withheld_inline_styles.capacity();
        match result {
            Ok((records, total)) => {
                self.state.stylesheets.source_capacity = records.capacity();
                self.state.stylesheets.sources = records;
                self.state.stylesheets.source_bytes = total.bytes;
                self.state.stylesheets.source_rules = total.rules;
                self.state.stylesheets.source_setup_error = None;
            }
            Err(error) => self.state.stylesheets.source_setup_error = Some(error),
        }
    }

    #[cfg(test)]
    pub fn take_dynamic_stylesheets(&mut self) -> VecDeque<DynamicStylesheet> {
        std::mem::take(&mut self.state.stylesheets.pending)
    }

    pub fn take_stylesheet_removals(&mut self) -> HashSet<usize> {
        std::mem::take(&mut self.state.stylesheets.removed)
    }

    pub(super) fn clear_stylesheet_requests(&mut self) { self.state.clear_stylesheet_requests(); }

    /// Ask for a style sheet of the markup, also before the parser gets to it.
    pub(super) fn expect_sheet(&mut self, doc: &mut Document, forms: &mut Forms, node: usize, holds_drawing: bool, network: &crate::loader::ParserNetwork) {
        // A later change of the media does not hold back what goes on already.
        let applies = crate::css::links::awaited(doc, node);
        if applies { self.state.stylesheets.parsed.insert(node); }
        if applies && holds_drawing { self.state.stylesheets.drawing.insert(node); }
        let mut bridge = Bridge { doc, forms, state: &mut self.state };
        match bridge.prepare_links(&[node], Some(network)) {
            Ok(links) => bridge.commit_fragment_links(links),
            Err(error) => {
                bridge.state.log(&format!("Stylesheet node {node} did not load: {error}"));
                bridge.state.stylesheets.unreached.push((node, "error"));
            }
        }
    }

    /// Whether a style sheet that the parser has reached is on its way.
    /// https://html.spec.whatwg.org/multipage/semantics.html#has-a-style-sheet-that-is-blocking-scripts
    pub(super) fn sheet_holds_scripts(&self, doc: &Document) -> bool { self.state.sheet_holds_scripts(doc) }

    /// Whether nothing of the page can be shown yet.
    pub(crate) fn holds_drawing(&self, doc: &Document) -> bool { self.state.sheet_holds_drawing(doc) }

    /// Whether the event of a sheet comes before the next script.
    pub(super) fn sheet_event_due(&self, doc: &Document) -> bool {
        self.state.stylesheets.unreached.iter().any(|&(node, _)| doc.nodes.connected(node))
    }

    /// Send the events of sheets that the parser has reached, or of all.
    pub(super) fn report_reached_sheets(&mut self, doc: &mut Document, forms: &mut Forms, all: bool) {
        if self.state.stylesheets.unreached.is_empty() { return; }
        let (mut reached, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.state.stylesheets.unreached).into_iter()
            .partition(|&(node, _)| all || doc.nodes.connected(node));
        self.state.stylesheets.unreached = later;
        // The files arrive in any order, but the parser reaches one element
        // after the other. It has numbered those of the source in this order.
        // Those that scripts have written have later numbers.
        reached.sort_by_key(|&(node, _)| node);
        if reached.len() > 1 && self.state.writing.took_over() {
            let mut places: HashMap<usize, usize> = reached.iter().map(|&(node, _)| (node, usize::MAX)).collect();
            for (place, node) in crate::css::document_order(doc).into_iter().enumerate() {
                if let Some(slot) = places.get_mut(&node) { *slot = place; }
            }
            reached.sort_by_key(|(node, _)| places[node]);
        }
        if !reached.is_empty() { self.state.sheet_settled(); }
        for (node, event) in reached {
            if self.state.writing.dropped(node) { continue; }
            self.begin_job();
            self.dispatch(doc, forms, node, event, false);
        }
    }

    /// The answer to this request lacks a sheet that it imports.
    pub(crate) fn sheet_misses_imports(&mut self, request: &DynamicStylesheet) {
        if !self.owns_dynamic_stylesheet(request) { return; }
        if let Some(entry) = self.state.stylesheets.entries.get_mut(&request.node) { entry.incomplete = true; }
    }

    /// Generation ownership remains meaningful after an author load callback.
    pub fn owns_dynamic_stylesheet(&self, request: &DynamicStylesheet) -> bool {
        self.state.stylesheets.entries.get(&request.node)
            .is_some_and(|entry| entry.key.is_some()
                && entry.generation == request.generation
                && Arc::ptr_eq(&entry.cancel, &request.cancel)
                && !request.cancel.load(Ordering::Acquire))
    }

    pub fn accepts_dynamic_stylesheet(&self, doc: &Document, request: &DynamicStylesheet) -> bool {
        self.state.enabled && doc.scripting_enabled && self.owns_dynamic_stylesheet(request)
    }

    pub fn dynamic_stylesheet_output_limit(&self, doc: &Document, request: &DynamicStylesheet) -> usize {
        let old = self.state.stylesheets.sources.get(&request.node).copied().unwrap_or_default();
        let used = self.state.stylesheets.source_bytes.saturating_sub(old.bytes);
        request.limits.sheet_bytes.min(request.limits.document_bytes)
            .min(doc.stylesheet_limits.sheet_bytes)
            .min(doc.stylesheet_limits.document_bytes.saturating_sub(used))
    }

    pub fn complete_dynamic_stylesheet(
        &mut self,
        doc: &mut Document,
        forms: &mut Forms,
        styles: &mut HashMap<usize, String>,
        request: &DynamicStylesheet,
        result: Result<String, String>,
    ) -> Outcome {
        if !self.state.enabled || !doc.scripting_enabled {
            return Outcome::default();
        }
        self.begin_job();
        let before = self.state.errors;
        self.state.stylesheets.in_flight = self.state.stylesheets.in_flight.saturating_sub(1);
        // Fonts can wait for the last sheet.
        self.schedule_fonts();
        let current = self.owns_dynamic_stylesheet(request);
        let mut changed = false;
        let drawing_held = self.holds_drawing(doc);
        // The rules of a sheet that the parser has not reached apply when it
        // gets there.
        let unreached = self.state.startup.is_some() && request.parser_network.is_some() && !doc.nodes.connected(request.node);
        if current {
            if let Some(entry) = self.state.stylesheets.entries.get_mut(&request.node) { entry.asked = false; }
            self.state.sheet_settled();
            let result = result.and_then(|source| {
                // The immutable fetch profile still applies to this complete
                // source; document retention uses the current connected set.
                request.limits.accept(&source,crate::css::StylesheetUsage::default())?;
                if !unreached && crate::css::links::awaited(doc, request.node) { crate::css::check_stylesheet_candidate(doc,styles,request.node,&source)?; }
                let (record, total) = self.state.prepare_stylesheet_source(request.node, &source, doc.stylesheet_limits)?;
                Ok((source,record,total))
            });
            let event = match result {
                Ok((source,record,total)) => {
                    // Replaced/retired sources do not consume a lifetime byte
                    // or rule allowance. Network and work accounting is separate.
                    self.state.commit_stylesheet_source(request.node, record, total);
                    if let Some(geometry) = &mut self.state.geometry {
                        geometry.set_stylesheet(request.node, Some(&source));
                    }
                    styles.insert(request.node, source);
                    // App must recompute selected backgrounds before this
                    // callback or the load-ready check can finish window load.
                    self.defer_backgrounds_for_layout(true);
                    changed = true;
                    // The rules apply without a missing import. For a style
                    // element that is an error, and for a link it is none.
                    let entry = self.state.stylesheets.entries.get(&request.node);
                    if request.inline.is_some() && entry.is_some_and(|entry| entry.incomplete) { "error" } else { "load" }
                }
                // A sheet of the markup that is missing or refused is not a
                // fault of the scripts of the page.
                Err(error) if request.parser_network.is_some() || request.inline.is_some() => {
                    self.state.log(&format!("Stylesheet node {} did not load: {error}", request.node));
                    "error"
                }
                Err(error) => {
                    self.state
                        .error(&format!("Dynamic stylesheet node {}", request.node), &error);
                    "error"
                }
            };
            if unreached {
                self.state.stylesheets.unreached.push((request.node, event));
            } else {
                let outcome = self.dispatch(doc, forms, request.node, event, false);
                self.defer_backgrounds_for_layout(outcome.layout_changed);
                changed |= outcome.layout_changed;
            }
        }
        if self.state.dynamic.load_ready {
            changed |= self.finish_loading(doc, forms).layout_changed;
        }
        // The page appears now, also without the rules of a missing sheet.
        changed |= drawing_held && !self.holds_drawing(doc);
        Outcome {
            prevented: false,
            layout_changed: changed | std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
        }
    }
}

/// Attributes of a link that decide which file it needs and how it applies.
pub(super) fn link_resource_attribute(name: &str) -> bool {
    matches!(name, "href" | "rel" | "type" | "media" | "as" | "nonce" | "integrity" | "crossorigin" | "referrerpolicy" | "fetchpriority" | "disabled")
}

impl Bridge<'_> {
    // https://html.spec.whatwg.org/multipage/semantics.html#update-a-style-block
    // The node stays real on CSP/MIME refusal. Source-limit failures precede
    // mutation and never publish a partial sheet or displace a preceding one.
    pub(super) fn prepare_inline_sheet(&mut self, node: usize, connected: bool) -> Result<InlineSheetPlan, String> {
        if !connected { return Ok(InlineSheetPlan::Disconnected); }
        let entry = &self.doc.nodes[node];
        let NodeKind::Element { attrs, .. } = &entry.kind else { return Err("Expected a style element.".into()); };
        self.state.work(attrs.len() + entry.children.len())?;
        for attr in attrs {
            self.state.work(attr.name.bytes().saturating_add(attr.value.len()).div_ceil(64))?;
        }
        let mut bytes = 0usize;
        for &child in &entry.children {
            let (NodeKind::Text(value) | NodeKind::Cdata(value)) = &self.doc.nodes[child].kind else { continue };
            bytes = bytes.checked_add(value.len()).ok_or("Stylesheet source size overflow.")?;
        }
        if !crate::css::is_style_block(self.doc, node) {
            self.reserve_inline_withheld(1)?;
            return Ok(InlineSheetPlan::Withheld(None));
        }
        if bytes > self.doc.stylesheet_limits.sheet_bytes {
            return Err("Complete inline stylesheet exceeds its byte allowance.".into());
        }
        let mut meter = crate::css::CssBudget::new(&mut self.state.host_work, &mut self.state.copy_work);
        meter.source(bytes)?;
        let source = crate::css::inline_stylesheet(self.doc, node)?;
        if let Err(reason) = self.state.dynamic.policy.allows_inline_style(
            usize::MAX, crate::csp::nonce(self.doc, node), &source,
        ) {
            self.reserve_inline_withheld(1)?;
            return Ok(InlineSheetPlan::Withheld(Some(reason)));
        }
        let (source, total) = self.state.prepare_stylesheet_source(node, &source, self.doc.stylesheet_limits)?;
        Ok(InlineSheetPlan::Admitted { source, total })
    }

    pub(super) fn stylesheet_get(
        &mut self,
        node: usize,
        property: &str,
    ) -> Result<Option<Value>, String> {
        if !self.dom_stylesheet(node) {
            return Ok(None);
        }
        let Some(attribute) = link_attribute(property) else {
            return Ok(None);
        };
        if attribute == "charset" {
            return self.resource_charset_get(node).map(Some);
        }
        if attribute == "disabled" {
            return Ok(Some(Value::Bool(self.doc.attr(node, attribute).is_some())));
        }
        let raw = self.doc.attr(node, attribute).unwrap_or("").to_owned();
        let value = if attribute == "href" && !raw.is_empty() {
            self.state
                .dynamic
                .base
                .as_ref()
                .and_then(|base| crate::navigation::resolve(&raw, base).ok())
                .map_or(raw, |target| target.display())
        } else {
            raw
        };
        self.string(&value).map(Some)
    }

    pub(super) fn stylesheet_set(
        &mut self,
        node: usize,
        property: &str,
        value: &Value,
    ) -> Result<bool, String> {
        if !self.dom_stylesheet(node) {
            return Ok(false);
        }
        let Some(attribute) = link_attribute(property) else {
            return Ok(false);
        };
        if attribute == "charset" {
            self.resource_charset_set(node, value)?;
            return Ok(true);
        }
        let value = if attribute == "disabled" {
            value.truthy().then(String::new)
        } else {
            Some(self.text(value)?)
        };
        self.attribute(node, attribute, value)?;
        if attribute != "charset" { self.queue_dynamic_stylesheet(node)?; }
        Ok(true)
    }

    fn stylesheet_key(&mut self, node: usize, active: bool) -> Result<Option<SheetKey>, String> {
        let sheet = crate::css::links::link(self.doc, node).filter(|sheet| active && !sheet.href.trim().is_empty());
        let href = sheet.as_ref().map_or("", |sheet| &sheet.href);
        if sheet.is_some() {
            // A key is retained beside the DOM attributes and cloned into a
            // prepared request. Account those copies to the same host job.
            let bytes = href.len()
                + crate::csp::nonce(self.doc, node).map_or(0, str::len)
                + self.doc.attr(node, "integrity").map_or(0, str::len)
                + self.doc.attr(node, "crossorigin").map_or(0, str::len);
            self.state.copies(bytes.saturating_mul(2))?;
        }
        Ok(sheet.is_some().then(|| SheetKey {
            href: href.to_owned(),
            nonce: crate::csp::nonce(self.doc, node).map(str::to_owned),
            integrity: self.doc.attr(node, "integrity").map(str::to_owned),
            crossorigin: self.doc.attr(node, "crossorigin").map(str::to_owned),
            inline: None,
        }))
    }

    /// What a style element needs besides its text. Most need nothing.
    fn style_block_key(&mut self, node: usize) -> Result<Option<SheetKey>, String> {
        if self.doc.withheld_inline_styles.contains(&node) { return Ok(None); }
        let mut meter = crate::css::CssBudget::new(&mut self.state.host_work, &mut self.state.copy_work);
        let bytes = self.doc.nodes[node].children.iter().map(|&child| match &self.doc.nodes[child].kind {
            NodeKind::Text(value) | NodeKind::Cdata(value) => value.len(),
            _ => 0,
        }).fold(0, usize::saturating_add);
        if bytes > self.doc.stylesheet_limits.sheet_bytes { return Ok(None); }
        meter.source(bytes)?;
        let source = crate::css::inline_stylesheet(self.doc, node)?;
        if !crate::css::imports::any(&source) { return Ok(None); }
        self.state.copies(bytes)?;
        Ok(Some(SheetKey { href: String::new(), nonce: None, integrity: None, crossorigin: None, inline: Some(source.into()) }))
    }

    /// Ask for the sheets that a style element imports now, and drop those of
    /// its text before. Its own rules stay.
    pub(super) fn follow_style_imports(&mut self, node: usize) {
        let key = if self.doc.nodes.connected(node) && self.doc.active(node) { self.style_block_key(node) } else { Ok(None) };
        // Those of a file came with the page, without a request.
        let known = self.state.stylesheets.entries.get(&node).is_some_and(|entry| entry.key.is_some())
            || self.state.geometry.as_ref().is_some_and(|geometry| geometry.stylesheet_sources().contains_key(&node));
        let result = key.and_then(|key| if key.is_some() || known { self.ask_for_sheet(node, key, true, None) } else { Ok(()) });
        if let Err(error) = result {
            self.state.log(&format!("The imports of style element {node} did not load: {error}"));
        }
    }

    fn stylesheet_policy(&self) -> Arc<crate::csp::PolicySet> {
        match &self.state.stylesheets.policy {
            Some(policy) if policy.as_ref() == &self.state.dynamic.policy => policy.clone(),
            _ => Arc::new(self.state.dynamic.policy.clone()),
        }
    }

    fn prepare_sheet_request(&self, node: usize, key: SheetKey, generation: u64,
        cancel: Arc<AtomicBool>, policy: Arc<crate::csp::PolicySet>, parser_network: Option<crate::loader::ParserNetwork>,
    ) -> Result<DynamicStylesheet, String> {
        let origin = self
            .state
            .location
            .as_ref()
            .map(|location| location.source.clone())
            .unwrap_or_else(crate::navigation::Location::home);
        let mode = crate::http::StylesheetMode::from_attribute(key.crossorigin.as_deref());
        let base = self.state.dynamic.base.as_ref().unwrap_or(&origin);
        // Before the first script the whole markup is in its place.
        let ahead = parser_network.is_some() && self.state.writing.rest.is_none();
        let base = if ahead { crate::css::links::base(self.doc, node, &origin, base) } else { base };
        // Only the policies before a link of the markup count for it.
        let policy_node = if parser_network.is_some() { node } else { usize::MAX };
        let prepare = (|| {
            // The policy has admitted the text. Each import is asked about on
            // its own.
            if key.inline.is_some() {
                self.state.origin.as_ref().filter(|_| origin.url.is_some())
                    .ok_or("Local pages do not automatically fetch network stylesheets.")?;
                return Ok(base.clone());
            }
            let target = self.state.dynamic.policy.upgrade_resource(policy_node,
                &crate::navigation::resolve(
                    &key.href,
                    base,
                )?)?;
            let url = target
                .url
                .as_ref()
                .ok_or("Dynamic stylesheets currently require HTTP or HTTPS URLs.")?;
            let own = self.state.origin.as_ref().filter(|_| origin.url.is_some())
                .ok_or("Local pages do not automatically fetch network stylesheets.")?;
            crate::http::check_stylesheet_request(own, url)?;
            self.state
                .dynamic
                .policy
                .allows_external_style_redirected_with_mode(
                    policy_node, key.nonce.as_deref(), &target, false, mode)?;
            Ok(target)
        })();
        let (target, error) = match prepare {
            Ok(target) => (target, None),
            Err(error) => (origin.clone(), Some(error)),
        };
        let integrity = key.integrity.filter(|value| {
            error.is_none() && crate::subresource_integrity::declaration(Some(value)).is_some()
        });
        let bytes = std::mem::size_of::<StylesheetRequest>()
            .saturating_add(target.payload_bytes()).saturating_add(origin.payload_bytes())
            .saturating_add(key.nonce.as_ref().map_or(0, String::capacity))
            .saturating_add(integrity.as_ref().map_or(0, String::capacity))
            .saturating_add(error.as_ref().map_or(0, String::capacity))
            .saturating_add(key.inline.as_ref().map_or(0, |text| text.len()));
        let storage_limit = self.state.limits.host.retained_bytes;
        let used = self.state.stylesheets.pending_storage.clone();
        used.try_update(Ordering::AcqRel, Ordering::Acquire,
            |used| used.checked_add(bytes).filter(|used| *used <= storage_limit))
            .map_err(|_| "Dynamic stylesheet pending-record storage exhausted.")?;
        let storage = PendingStorage { used, bytes };
        Ok(Arc::new(StylesheetRequest {
            limits: self.doc.stylesheet_limits,
            node,
            policy_node,
            generation,
            mode,
            cancel,
            target,
            origin,
            nonce: key.nonce,
            integrity,
            policy,
            error,
            storage_limit,
            parser_network,
            inline: key.inline,
            environment: crate::loader::stylesheet_environment(self.doc, node),
            _storage: storage,
        }))
    }

    // Stage only fresh LINK elements. No source, pending generation or
    // cancellation token from an earlier connection may be replaced here.
    pub(super) fn prepare_fragment_links(&mut self, nodes: &[usize]) -> Result<FragmentLinks, String> { self.prepare_links(nodes, None) }

    fn prepare_links(&mut self, nodes: &[usize], network: Option<&crate::loader::ParserNetwork>) -> Result<FragmentLinks, String> {
        let mut plans = Vec::new();
        if nodes.is_empty() { return Ok(FragmentLinks(plans)); }
        plans.try_reserve_exact(nodes.len()).map_err(|_| "Cannot stage fragment stylesheets.")?;
        self.state.stylesheets.entries.try_reserve(nodes.len())
            .map_err(|_| "Cannot reserve fragment stylesheet entries.")?;
        self.state.stylesheets.pending.try_reserve(nodes.len())
            .map_err(|_| "Cannot reserve fragment stylesheet requests.")?;
        self.state.stylesheets.in_flight.checked_add(nodes.len())
            .ok_or("Dynamic stylesheet in-flight counter overflow.")?;
        let policy = self.stylesheet_policy();
        for &node in nodes {
            self.state.work(self.state.stylesheets.pending.len().saturating_add(1))?;
            if self.state.stylesheets.sources.contains_key(&node) && !self.style_block(node)
                || !self.state.stylesheets.permits_bare_fragment_removal(node) {
                return Err("Fragment stylesheet has an existing request or source.".into());
            }
            let key = if self.style_block(node) { self.style_block_key(node)? } else { self.stylesheet_key(node, true)? };
            let Some(key) = key else { continue; };
            let cancel = Arc::new(AtomicBool::new(false));
            let request = self.prepare_sheet_request(node, key.clone(), 1, cancel.clone(), policy.clone(), network.cloned())?;
            plans.push((SheetEntry { key: Some(key), generation: 1, asked: true, incomplete: false, cancel }, request));
        }
        Ok(FragmentLinks(plans))
    }

    pub(super) fn commit_fragment_links(&mut self, links: FragmentLinks) {
        let sheets = &mut self.state.stylesheets;
        for (entry, request) in links.0 {
            sheets.entries.insert(request.node, entry);
            sheets.policy = Some(request.policy.clone());
            sheets.pending.push_back(request);
            sheets.in_flight += 1;
        }
    }

    /// Drop the rules and the request of a link that left the document.
    pub(super) fn retire_stylesheet(&mut self, node: usize) {
        let sheets = &mut self.state.stylesheets;
        let held = sheets.sources.contains_key(&node);
        match sheets.entries.get_mut(&node) {
            Some(entry) if entry.key.is_some() || held => {
                sheets.asked.stop(&entry.cancel, &self.state.xhr.transfers);
                *entry = SheetEntry { key: None, generation: entry.generation.saturating_add(1), asked: false, incomplete: false, cancel: Arc::new(AtomicBool::new(false)) };
            }
            None if held => {}
            _ => return,
        }
        sheets.retire_source(node);
        sheets.removed.insert(node);
        let before = sheets.pending.len();
        sheets.pending.retain(|request| request.node != node);
        sheets.in_flight = sheets.in_flight.saturating_sub(before - sheets.pending.len());
        if let Some(geometry) = &mut self.state.geometry { geometry.set_stylesheet(node, None); }
        self.state.sheet_settled();
    }

    pub(super) fn queue_dynamic_stylesheet(&mut self, node: usize) -> Result<(), String> {
        if !self.dom_stylesheet(node) && !matches!(self.doc.nodes[node].kind, NodeKind::ProcessingInstruction { .. }) {
            return Ok(());
        }
        self.state.rebuild(self.doc)?;
        let active = self.doc.nodes.connected(node)
            && self.doc.active(node);
        let key = self.stylesheet_key(node, active)?;
        let retained_source = self.state.stylesheets.sources.contains_key(&node);
        let entry = self.state.stylesheets.entries.entry(node).or_default();
        if entry.key == key && !(key.is_none() && retained_source) {
            // A sheet for other media holds nothing back.
            self.state.sheet_settled();
            return Ok(());
        }
        self.ask_for_sheet(node, key, false, None)
    }

    /// The parser has reached an element whose sheet has another address than
    /// the one that was asked for.
    pub(super) fn ask_for_moved_sheet(&mut self, node: usize, network: &crate::loader::ParserNetwork) -> Result<(), String> {
        let sheets = &mut self.state.stylesheets;
        let Some(key) = sheets.entries.get(&node).and_then(|entry| entry.key.clone()) else { return Ok(()) };
        sheets.unreached.retain(|&(ended, _)| ended != node);
        let holds_drawing = sheets.drawing.contains(&node);
        let own_text = self.style_block(node);
        let asked = self.ask_for_sheet(node, Some(key), own_text, Some(network));
        let sheets = &mut self.state.stylesheets;
        if asked.is_err() { sheets.unreached.push((node, "error")); } else if holds_drawing { sheets.drawing.insert(node); }
        asked
    }

    /// Stop the request of an element, drop the sheet that came, and ask for
    /// another one. A style element keeps the record of its own text.
    fn ask_for_sheet(&mut self, node: usize, key: Option<SheetKey>, own_text: bool, network: Option<&crate::loader::ParserNetwork>) -> Result<(), String> {
        let entry = self.state.stylesheets.entries.entry(node).or_default();
        // Retire the exact old source before a worker can follow another hop.
        // Token identity also keeps ownership exact if the counter saturates.
        self.state.stylesheets.asked.stop(&entry.cancel, &self.state.xhr.transfers);
        entry.cancel = Arc::new(AtomicBool::new(false));
        entry.generation = entry.generation.saturating_add(1);
        entry.key = key.clone();
        entry.asked = false;
        entry.incomplete = false;
        self.state.stylesheets.drawing.remove(&node);
        let generation = entry.generation;
        let cancel = entry.cancel.clone();
        self.state.sheet_settled();
        if !own_text { self.state.stylesheets.retire_source(node); }
        self.state.stylesheets.removed.insert(node);
        if let Some(geometry) = &mut self.state.geometry {
            geometry.set_stylesheet(node, None);
        }
        let before = self.state.stylesheets.pending.len();
        self.state
            .stylesheets
            .pending
            .retain(|request| request.node != node);
        self.state.stylesheets.in_flight = self
            .state
            .stylesheets
            .in_flight
            .saturating_sub(before - self.state.stylesheets.pending.len());
        let Some(key) = key else { return Ok(()) };
        self.doc.name_sheet_set(node);
        let in_flight = self.state.stylesheets.in_flight.checked_add(1)
            .ok_or("Dynamic stylesheet in-flight counter overflow.")?;
        self.state.stylesheets.pending.try_reserve(1)
            .map_err(|_| "Cannot reserve dynamic stylesheet requests.")?;
        let policy = self.stylesheet_policy();
        let request = self.prepare_sheet_request(node, key, generation, cancel, policy.clone(), network.cloned())?;
        self.state.stylesheets.policy = Some(policy);
        self.state.stylesheets.pending.push_back(request);
        self.state.stylesheets.in_flight = in_flight;
        if let Some(entry) = self.state.stylesheets.entries.get_mut(&node) { entry.asked = true; }
        Ok(())
    }
}

impl Document {
    /// This node has come into the document, or its sheet has. It may name the
    /// preferred set of sheets.
    pub(super) fn name_sheet_set(&mut self, node: usize) {
        if !self.nodes.connected(node) || !self.active(node) { return; }
        let name = crate::css::links::named(self, node)
            .filter(|(_, late)| *late || self.sheet_choice.preferred.is_empty()).map(|(name, _)| name.into_owned());
        if let Some(name) = name { self.sheet_choice.preferred = name; }
    }
}

#[cfg(test)]
#[path = "script_inert_link_fragment_tests.rs"]
mod inert_fragment_tests;

#[cfg(test)]
mod inline_connection_tests {
    use super::*;

    #[test]
    fn created_style_inner_text_sets_live_css() {
        let mut doc = crate::html::parse("<html><head></head><body><div id=target>Text</div></body></html>");
        doc.scripting_enabled = true;
        let mut page = Page::for_test();
        let mut forms = Forms::new(&doc);
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let result = page.console_eval(&mut doc, &mut forms,
            "var s=document.createElement('style');s.innerText='#target{color:red}';if(s.textContent!=='#target{color:red}'||s.innerText!=='#target{color:red}')throw 'style text';document.head.appendChild(s);");
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(page.state.stylesheets.source_rules, 1);
    }

    #[test]
    fn stylesheet_initial_ownership_metadata_refuses_before_scripts_and_recovers() {
        let mut doc = crate::html::parse("<html><head><style>body{color:red}</style></head><body></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        let limit = page.state.limits.host.retained_bytes;
        page.state.limits.host.retained_bytes = 0;
        let source = Script { node: 0, source: "var reached=1;".into(), label: "Original stylesheet ownership".into() };
        assert_eq!(page.start(&mut doc, &mut forms, std::slice::from_ref(&source)).errors, 1);
        assert_eq!(page.state.executed, 0);
        assert!(page.report().contains("source ownership exceeds host retained storage"));
        page.state.limits.host.retained_bytes = limit;
        page.set_stylesheet_sources(&doc, &HashMap::new());
        assert_eq!(page.start(&mut doc, &mut forms, &[source]).errors, 0, "{}", page.report());
        assert_eq!(page.state.executed, 1);
        assert_eq!(page.state.retained, document_bytes(&doc) + page.state.tree_storage_bytes() + page.state.stylesheets.source_metadata_bytes());
    }

    #[test]
    fn stylesheet_source_ownership_is_rebuilt_for_a_new_document_start() {
        let mut page = Page::for_test();
        for text in ["body{color:red}", "p{color:blue}"] {
            let mut doc = crate::html::parse(&format!("<head><style>{text}</style></head><body></body>"));
            doc.scripting_enabled = true;
            let mut forms = Forms::new(&doc);
            assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
            assert_eq!(page.state.stylesheets.source_bytes, text.len());
            assert_eq!(page.state.stylesheets.source_rules, 1);
            assert!(!page.state.stylesheets.sources_prepared);
        }
    }

    #[test]
    fn stylesheet_source_ownership_growth_refusal_preserves_old_records_and_recovers() {
        let mut doc = crate::html::parse("<head><style>a{color:red}</style><style>b{color:red}</style><style>c{color:red}</style></head><body></body>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        assert_eq!(page.state.stylesheets.sources.len(), page.state.stylesheets.sources.capacity());
        let before = (page.state.retained, page.state.stylesheets.source_bytes, page.state.stylesheets.source_rules);
        let limit = page.state.retained_limit;
        page.state.retained_limit = page.state.retained;
        let refused = page.state.prepare_stylesheet_source(usize::MAX, "d{color:red}", doc.stylesheet_limits);
        assert!(refused.unwrap_err().contains("ownership storage exhausted"));
        assert_eq!(before, (page.state.retained, page.state.stylesheets.source_bytes, page.state.stylesheets.source_rules));
        assert_eq!(page.state.stylesheets.sources.len(), 3);
        page.state.retained_limit = limit;
        let (source, total) = page.state.prepare_stylesheet_source(usize::MAX, "d{color:red}", doc.stylesheet_limits).unwrap();
        page.state.commit_stylesheet_source(usize::MAX, source, total);
        assert_eq!(page.state.stylesheets.source_rules, 4);
        assert!(page.state.retained > before.0);
        page.state.stylesheets.retire_source(usize::MAX);
        assert_eq!(page.state.stylesheets.source_bytes, before.1);
        assert_eq!(page.state.stylesheets.source_rules, before.2);
    }

    #[test]
    fn stylesheet_source_churn_reuses_the_owned_map_reservation_without_spare_bytes() {
        let mut doc = crate::html::parse("<head></head><body></body>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        for node in 0..256 {
            let (record, total) = page.state.prepare_stylesheet_source(node, "a{color:red}", doc.stylesheet_limits).unwrap();
            page.state.commit_stylesheet_source(node, record, total);
        }
        let retained = page.state.retained;
        let metadata = page.state.stylesheets.source_metadata_bytes();
        page.state.retained_limit = retained;
        for node in 0..2048 {
            if node % 128 == 0 { page.begin_job(); }
            page.state.stylesheets.retire_source(node);
            let (record, total) = page.state.prepare_stylesheet_source(node + 256, "a{color:red}", doc.stylesheet_limits).unwrap();
            page.state.commit_stylesheet_source(node + 256, record, total);
        }
        assert_eq!(page.state.stylesheets.source_rules, 256);
        assert_eq!(page.state.stylesheets.source_bytes, 256 * "a{color:red}".len());
        assert_eq!(page.state.retained, retained);
        assert_eq!(page.state.stylesheets.source_metadata_bytes(), metadata);
    }

    #[test]
    fn stylesheet_fragment_refunds_staged_requests_if_the_second_exceeds_storage() {
        let mut doc = crate::html::parse("<html><head></head><body></body></html>");
        doc.scripting_enabled = true;
        let mut page = Page::for_test();
        let mut forms = Forms::new(&doc);
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let setup = page.console_eval(&mut doc, &mut forms, r#"
function addSheet(parent) {
    var sheet = document.createElement('link');
    sheet.rel = 'stylesheet';
    sheet.href = 'https://styles.test/sheet.css';
    parent.appendChild(sheet);
}
addSheet(document.head);
var batch = document.createDocumentFragment();
addSheet(batch);
addSheet(batch);
"#);
        assert_eq!(setup.errors, 0, "{}", page.report());
        let used = page.state.stylesheets.pending_storage.clone();
        let one = used.load(Ordering::Acquire);
        assert!(one > 0);
        let before = page.state.dom_commits;
        let limit = page.state.limits.host.retained_bytes;
        page.state.limits.host.retained_bytes = 2 * one;
        let insert = "document.head.appendChild(batch);";
        assert_eq!(page.console_eval(&mut doc, &mut forms, insert).errors, 1);
        assert!(page.report().contains("pending-record storage exhausted"));
        assert_eq!(page.state.dom_commits, before);
        assert_eq!(used.load(Ordering::Acquire), one);
        assert_eq!(page.state.stylesheets.pending.len(), 1);
        assert_eq!(page.state.stylesheets.in_flight, 1);
        page.state.limits.host.retained_bytes = limit;
        assert_eq!(page.console_eval(&mut doc, &mut forms, insert).errors, 0, "{}", page.report());
        assert_eq!(page.take_dynamic_stylesheets().len(), 3);
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    #[test]
    fn stylesheet_request_storage_transfers_through_clones_and_refunds_on_drop() {
        let mut doc = crate::html::parse("<html><head></head><body></body></html>");
        doc.scripting_enabled = true;
        let mut page = Page::for_test();
        let mut forms = Forms::new(&doc);
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let outcome = page.console_eval(&mut doc, &mut forms, "var link=document.createElement('link');link.rel='stylesheet';link.href='https://styles.test/sheet.css';document.head.appendChild(link);");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let used = page.state.stylesheets.pending_storage.clone();
        let before = used.load(Ordering::Acquire);
        assert!(before >= std::mem::size_of::<StylesheetRequest>());
        let requests = page.take_dynamic_stylesheets();
        let saved = requests.front().unwrap().clone();
        page.clear_stylesheet_requests();
        drop(requests);
        assert_eq!(used.load(Ordering::Acquire), before);
        drop(saved);
        assert_eq!(used.load(Ordering::Acquire), 0);
        let limit = page.state.limits.host.retained_bytes;
        page.state.limits.host.retained_bytes = 0;
        let outcome = page.console_eval(&mut doc, &mut forms,
            "var refused=document.createElement('link');refused.rel='stylesheet';refused.href='https://styles.test/first.css';document.head.appendChild(refused);");
        assert_eq!(outcome.errors, 1);
        assert!(page.report().contains("pending-record storage exhausted"));
        assert!(page.state.stylesheets.pending.is_empty());
        assert_eq!(used.load(Ordering::Acquire), 0);
        page.state.limits.host.retained_bytes = limit;
        let outcome = page.console_eval(&mut doc, &mut forms,
            "refused.href='https://styles.test/recovery.css';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert!(used.load(Ordering::Acquire) > 0);
        page.clear_stylesheet_requests();
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    #[test]
    fn inline_style_connection_refuses_complete_sheet_before_changing_tree_or_budget() {
        let mut doc = crate::html::parse("<html><head><link id=base rel=stylesheet href='base.css'></head><body><input id=field value=seed></body></html>");
        doc.scripting_enabled = true;
        let original = "#field{color:red}";
        let extra = "#field{opacity:.5}";
        let link = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("base")).unwrap();
        let external = HashMap::from([(link, original.to_owned())]);
        doc.stylesheet_limits = crate::css::StylesheetLimits {
            sheet_bytes: 512, document_bytes: original.len() + extra.len(), rules: 2,
        };
        let mut page = Page::for_test();
        let mut forms = Forms::new(&doc);
        page.set_stylesheet_sources(&doc, &external);
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let setup = format!("var f=document.getElementById('field'); f.value='edited'; var s=document.createElement('style'); s.textContent='{extra}'; var t=s.firstChild,list=s.childNodes; document.head.appendChild(s);");
        let result = page.console_eval(&mut doc, &mut forms, &setup);
        assert_eq!(result.errors, 0, "{}", page.report());
        let connected = page.console_eval(&mut doc, &mut forms,
            "s.media='all';var mediaAttr=s.getAttributeNode('media');var other=document.createAttribute('media');other.value='(width: 300px)';");
        assert_eq!(connected.errors, 0, "{}", page.report());
        // Every media text is stored.
        let media = page.console_eval(&mut doc, &mut forms,
            "s.media='screen and (width: 2px)';if(mediaAttr.value!=='screen and (width: 2px)')throw 'property';mediaAttr.value='(width: 300px)';if(s.media!=='(width: 300px)')throw 'node';s.setAttributeNS(null,'media','screen, print');if(s.media!=='screen, print')throw 'namespace';s.setAttributeNode(other);if(s.media!=='(width: 300px)'||mediaAttr.ownerElement!==null)throw 'another node';s.setAttributeNode(mediaAttr);s.media='all';");
        assert_eq!(media.errors, 0, "{}", page.report());
        for (source, count) in [("t.data='body{display:none}';", 2), ("t.nodeValue='';", 1), ("t.data='#field{opacity:.5}';", 2)] {
            let result = page.console_eval(&mut doc, &mut forms, source);
            assert_eq!(result.errors, 0, "{source}: {}", page.report());
            assert_eq!(page.state.stylesheets.source_rules, count, "{source}");
        }
        let connected_commits = page.state.dom_commits;
        let result = page.console_eval(&mut doc, &mut forms, "s.appendChild(document.body);");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert_eq!(page.state.dom_commits, connected_commits);
        let checked = page.console_eval(&mut doc, &mut forms,
            "if(s.media!=='all'||s.getAttributeNode('media')!==mediaAttr||other.ownerElement!==null||s.firstChild!==t||t.data!==s.textContent||!t.isConnected||!s.isConnected) throw 'partial connected mutation';");
        assert_eq!(checked.errors, 0, "{}", page.report());
        let result = page.console_eval(&mut doc, &mut forms, "document.head.insertBefore(s,document.getElementById('base'));document.head.removeChild(s);");
        assert_eq!(result.errors, 0, "{}", page.report());
        let usage = (page.state.stylesheets.source_bytes, page.state.stylesheets.source_rules);
        assert_eq!(usage, (original.len(), 1));
        let result = page.console_eval(&mut doc, &mut forms, "document.head.insertBefore(s,document.getElementById('base'));");
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!((page.state.stylesheets.source_bytes, page.state.stylesheets.source_rules), (original.len() + extra.len(), 2));
        let check = page.console_eval(&mut doc, &mut forms,
            "if(s.parentNode!==document.head||!s.isConnected||t.parentNode!==s||list[0]!==t||s.textContent!==t.data||f.value!=='edited'||f.defaultValue!=='seed') throw 'sheet reinsertion';var excess=document.createElement('style');excess.textContent='p{color:blue}';");
        assert_eq!(check.errors, 0, "{}", page.report());
        let commits = page.state.dom_commits;
        let result = page.console_eval(&mut doc, &mut forms, "document.head.appendChild(excess);");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert!(page.report().contains("per document"), "{}", page.report());
        assert_eq!(page.state.dom_commits, commits);
        assert_eq!(page.console_eval(&mut doc, &mut forms, "if(excess.parentNode!==null||excess.isConnected)throw 'over-budget insertion committed';").errors, 0);
        let (accepted, errors, _) = crate::css::accepted_stylesheets(&doc, &external);
        assert!(errors.is_empty());
        assert_eq!(accepted.len(), 2);
        assert_eq!(accepted[1].0, link);
        assert_eq!(accepted[1].1, original);
        assert!(!page.has_host_tasks());
    }
}

#[cfg(test)]
mod source_lifetime_tests {
    use super::*;
    fn start()->(Document,Forms,Page) {
        let mut doc=crate::html::parse("<html><head></head><body><div id=target>Original target</div></body></html>");doc.scripting_enabled=true;
        let mut forms=Forms::new(&doc);let mut page=Page::for_test();
        let origin=crate::navigation::address("https://original.test/page",&crate::navigation::Location::home()).unwrap();
        page.set_location(&origin);page.set_resource_base(&origin);
        let result=page.start(&mut doc,&mut forms,&[Script{node:0,label:"Original stylesheet lifetime".into(),source:"var loads=0,errors=0,sheet=document.createElement('link');sheet.rel='stylesheet';sheet.href='/one.css';sheet.onload=function(){loads++;};sheet.onerror=function(){errors++;};document.head.appendChild(sheet);".into()}]);
        assert_eq!(result.errors,0,"{}",page.report());(doc,forms,page)
    }
    fn eval(doc:&mut Document,forms:&mut Forms,page:&mut Page,source:&str) {
        let out=page.console_eval(doc,forms,source);assert_eq!(out.errors,0,"{}",page.report());
    }
    #[test]
    fn stylesheet_source_mutations_retire_exact_request_and_snapshot_crossorigin_mode() {
        use crate::http::StylesheetMode::{Anonymous, NoCors, UseCredentials};
        for (mutation, mode) in [
            ("sheet.href='/two.css';", NoCors),
            ("sheet.nonce='fresh';", NoCors),
            ("sheet.crossOrigin='anonymous';", Anonymous),
            ("sheet.crossOrigin='use-credentials';", UseCredentials),
        ] {
            let (mut doc,mut forms,mut page)=start();
            let old=page.take_dynamic_stylesheets().pop_front().unwrap();assert_eq!(old.mode, NoCors);
            eval(&mut doc,&mut forms,&mut page,mutation);
            let next=page.take_dynamic_stylesheets().pop_front().unwrap();
            assert!(old.cancel.load(Ordering::Acquire));assert!(!next.cancel.load(Ordering::Acquire));
            assert!(!page.owns_dynamic_stylesheet(&old));assert!(page.owns_dynamic_stylesheet(&next));
            assert_eq!(next.mode, mode);assert_eq!(old.mode, NoCors, "prepared request mode changed");
            assert_eq!(page.state.stylesheets.in_flight,2);
            let mut styles=HashMap::new();
            let stale=page.complete_dynamic_stylesheet(&mut doc,&mut forms,&mut styles,&old,Ok("#target{width:999px}".into()));
            assert_eq!(stale.errors,0);assert!(styles.is_empty());assert_eq!(page.state.stylesheets.in_flight,1);
            let current=page.complete_dynamic_stylesheet(&mut doc,&mut forms,&mut styles,&next,Ok("#target{width:73px}".into()));
            assert_eq!(current.errors,0);assert_eq!(styles.get(&next.node).map(String::as_str),Some("#target{width:73px}"));
            assert_eq!(page.state.stylesheets.in_flight,0);
            eval(&mut doc,&mut forms,&mut page,"if(loads!==1||errors!==0)throw 'stale stylesheet events';");
        }
    }
    #[test]
    fn stylesheet_media_keeps_requests_and_updates_connected_palettes() {
        let (mut doc, mut forms, mut page) = start();
        let old = page.take_dynamic_stylesheets().pop_front().unwrap();
        eval(&mut doc,&mut forms,&mut page,r#"
            sheet.media='(prefers-color-scheme: dark)';
            var inline=document.createElement('style');
            inline.media='(prefers-color-scheme: dark)';
            inline.textContent='#target{width:47px}';
            document.head.appendChild(inline);
        "#);
        // The file is loaded for any media, and only once.
        assert!(page.owns_dynamic_stylesheet(&old));
        assert!(!old.cancel.load(Ordering::Acquire));
        assert!(page.take_dynamic_stylesheets().is_empty());
        let mut styles = HashMap::new();
        page.complete_dynamic_stylesheet(&mut doc,&mut forms,&mut styles,&old,Ok("#target{height:31px}".into()));
        eval(&mut doc,&mut forms,&mut page,"if(loads!==1||errors!==0)throw 'sheet for other media';");
        let computed = |doc: &Document, styles: &HashMap<usize,String>| crate::css::compute(doc, styles);
        let target = (0..doc.nodes.len()).find(|&n| doc.attr(n,"id") == Some("target")).unwrap();
        let width = |doc: &Document| crate::css::compute(doc, &HashMap::new())[target].width.clone();
        assert_eq!(width(&doc), crate::css::Length::Auto);
        assert_eq!(computed(&doc, &styles)[target].height, crate::css::Length::Auto);
        eval(&mut doc,&mut forms,&mut page,r#"
            sheet.media='(prefers-color-scheme: light)';
            inline.media='(prefers-color-scheme: light)';
        "#);
        assert!(page.take_dynamic_stylesheets().is_empty());
        assert_eq!(width(&doc), crate::css::Length::Px(47.0));
        assert_eq!(computed(&doc, &styles)[target].height, crate::css::Length::Px(31.0));
        eval(&mut doc,&mut forms,&mut page,"if(loads!==1||errors!==0)throw 'sheet loaded again';");
    }
    #[test]
    fn stylesheet_disable_detach_and_stop_retire_active_source_without_phantom_tasks() {
        for action in ["sheet.disabled=true;","document.head.removeChild(sheet);","stop"] {
            let(mut doc,mut forms,mut page)=start();let old=page.take_dynamic_stylesheets().pop_front().unwrap();
            if action=="stop" {page.clear_host_requests();} else {eval(&mut doc,&mut forms,&mut page,action);}
            assert!(old.cancel.load(Ordering::Acquire));assert!(!page.owns_dynamic_stylesheet(&old));assert!(page.take_dynamic_stylesheets().is_empty());
            // App consumes the actual cascade-removal notification separately
            // from the worker completion; a standalone Page must do so too.
            let removed=page.take_stylesheet_removals();assert_eq!(removed.len(),1);assert!(removed.contains(&old.node));
            let mut styles=HashMap::new();let out=page.complete_dynamic_stylesheet(&mut doc,&mut forms,&mut styles,&old,Ok("#target{width:999px}".into()));
            assert_eq!(out.errors,0);assert!(styles.is_empty());assert_eq!(page.state.stylesheets.in_flight,0);assert!(!page.has_host_tasks());
            eval(&mut doc,&mut forms,&mut page,"if(loads!==0||errors!==0)throw 'retired stylesheet event';");
        }
    }
    #[test]
    fn stylesheet_source_token_preserves_ownership_when_generation_counter_saturates() {
        let(mut doc,mut forms,mut page)=start();let old=page.take_dynamic_stylesheets().pop_front().unwrap();
        page.state.stylesheets.entries.get_mut(&old.node).unwrap().generation=u64::MAX;
        eval(&mut doc,&mut forms,&mut page,"sheet.href='/two.css';");
        let first=page.take_dynamic_stylesheets().pop_front().unwrap();assert_eq!(first.generation,u64::MAX);
        eval(&mut doc,&mut forms,&mut page,"sheet.href='/three.css';");
        let second=page.take_dynamic_stylesheets().pop_front().unwrap();assert_eq!(second.generation,u64::MAX);
        assert!(first.cancel.load(Ordering::Acquire));assert!(!page.owns_dynamic_stylesheet(&first));assert!(page.owns_dynamic_stylesheet(&second));
    }
}

#[cfg(test)]
#[path="script_style_import_tests.rs"]
mod import_tests;
