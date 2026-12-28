//! A resize can retain the previous display list and its hit geometry while
//! formatting the same document for a new viewport. Script geometry stays live.
use super::{App, Drag, Selection, TextPoint, View};
use crate::{css, forms::Kind, html, javascript, layout, scripting};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

static SNAPSHOT_BYTES: AtomicUsize = AtomicUsize::new(0);
static FORMATTING: AtomicBool = AtomicBool::new(false);

struct FormatSlot;
impl FormatSlot {
    fn take() -> Option<Self> {
        FORMATTING.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).ok().map(|_| Self)
    }
}
impl Drop for FormatSlot {
    fn drop(&mut self) { FORMATTING.store(false, Ordering::Release); }
}

#[derive(Default)]
struct Storage(usize);

impl Storage {
    fn charge(&mut self, bytes: usize) -> Result<(), ()> {
        SNAPSHOT_BYTES.try_update(Ordering::AcqRel, Ordering::Relaxed, |used| {
            used.checked_add(bytes).filter(|n| *n <= javascript::limits::BROWSER.host.retained_bytes)
        }).map_err(|_| ())?;
        self.0 += bytes;
        Ok(())
    }
}
impl Drop for Storage {
    fn drop(&mut self) { SNAPSHOT_BYTES.fetch_sub(self.0, Ordering::AcqRel); }
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    epoch: u64,
    dom: Option<u64>,
    width: i32,
    height: i32,
    zoom: f32,
    focus: Option<usize>,
    hover: Option<usize>,
    pressed: Option<usize>,
    focus_shown: bool,
    fragment_target: Option<usize>,
}
impl Key {
    fn current(app: &App) -> Option<Self> {
        if app.location.url.is_none() || app.alternate.is_some() || app.view != View::Page { return None; }
        Some(Self {
            epoch: app.script_epoch,
            dom: match &app.scripting { Some(page) => Some(page.dom_commit_generation()?), None => None },
            width: app.width - 12, height: app.viewport_height(), zoom: app.zoom,
            focus: app.document.native_focus.get(), hover: app.document.native_hover.get(),
            pressed: app.document.user_action.pressed(), focus_shown: app.document.user_action.focus_shown(),
            fragment_target: app.document.fragment_target.get(),
        })
    }
}

struct Capture {
    key: Key,
    /// Everything but the nodes, which the worker adds.
    document: html::Document,
    nodes: Vec<html::Node>,
    storage: Storage,
    _slot: FormatSlot,
}

fn copy_set(source: &HashSet<usize>, storage: &mut Storage) -> Result<HashSet<usize>, ()> {
    let mut result = HashSet::new();
    storage.charge(source.len().saturating_mul(2 * (std::mem::size_of::<usize>() + 1)))?;
    result.try_reserve(source.len()).map_err(|_| ())?;
    result.extend(source.iter().copied());
    Ok(result)
}

fn copy_string(source: &str, storage: &mut Storage) -> Result<String, ()> {
    storage.charge(source.len())?;
    let mut result = String::new();
    result.try_reserve_exact(source.len()).map_err(|_| ())?;
    result.push_str(source);
    storage.charge(result.capacity().saturating_sub(source.len()))?;
    Ok(result)
}

impl Capture {
    fn new(app: &App, key: Key, slot: FormatSlot) -> Result<Self, ()> {
        let src = &app.document;
        let mut storage = Storage::default();
        let mut nodes = Vec::new();
        storage.charge(src.nodes.len().saturating_mul(std::mem::size_of::<html::Node>() + html::NodeStore::FACT_BYTES))?;
        nodes.try_reserve_exact(src.nodes.len()).map_err(|_| ())?;
        storage.charge((nodes.capacity() - src.nodes.len()).saturating_mul(std::mem::size_of::<html::Node>()))?;
        storage.charge(src.style_policy.clone_work_bytes())?;
        let document = html::Document {
            kind: src.kind, mode: src.mode, stylesheet_limits: src.stylesheet_limits,
            media_environment: src.media_environment, native_focus: Default::default(), native_hover: Default::default(),
            user_action: src.user_action.copy(),
            fragment_target: Default::default(),
            fragment_focus_start: Default::default(),
            title: copy_string(&src.title, &mut storage)?, content_type: copy_string(&src.content_type, &mut storage)?,
            encoding: src.encoding, nodes: html::NodeStore::default(), scripting_enabled: src.scripting_enabled,
            response_referrer_policy: None,
            meta_referrer_policy: None,
            nonce_unsafe_nodes: copy_set(&src.nonce_unsafe_nodes, &mut storage)?,
            withheld_inline_styles: copy_set(&src.withheld_inline_styles, &mut storage)?,
            response_language: copy_string(&src.response_language, &mut storage)?,
            sheet_choice: css::links::Choice {
                enabled: copy_set(&src.sheet_choice.enabled, &mut storage)?, preferred: copy_string(&src.sheet_choice.preferred, &mut storage)?,
            },
            ordinary_templates: copy_set(&src.ordinary_templates, &mut storage)?,
            style_policy: src.style_policy.clone(),
            cssom_style_authorized: copy_set(&src.cssom_style_authorized, &mut storage)?,
            mutated_style_attributes: copy_set(&src.mutated_style_attributes, &mut storage)?,
            pending_scroll_styles: css::pending_scroll::copy_store(&src.pending_scroll_styles, |work, copies| storage.charge(work.max(copies)).map_err(|_| "Pending scroll snapshot allowance exhausted.".to_owned())).map_err(|_| ())?,
            // A document with drawings is not copied.
            svg_times: Default::default(),
            parser_script_failures: Vec::new(),
            parser_async_scripts: None,
            initial_details_closed: Vec::new(),
            styles_missing_imports: Vec::new(),
        };
        document.native_focus.set(key.focus);
        document.native_hover.set(key.hover);
        document.fragment_target.set(key.fragment_target);
        Ok(Self { key, document, nodes, storage, _slot: slot })
    }

    fn copy_turn(&mut self, app: &App) -> Result<bool, ()> {
        let started = Instant::now();
        for node in app.document.nodes.iter().skip(self.nodes.len()).take(512) {
            if node.namespace == html::Namespace::Svg { return Err(()); }
            let bytes = scripting::layout_node_bytes(node);
            self.storage.charge(bytes)?;
            let copied = scripting::copy_layout_node(node).map_err(|_| ())?;
            self.storage.charge(scripting::layout_node_bytes(&copied).saturating_sub(bytes))?;
            self.nodes.push(copied);
            if started.elapsed() >= Duration::from_millis(2) { break; }
        }
        Ok(self.nodes.len() == app.document.nodes.len())
    }
}

type Output = (layout::ViewportLayout, Option<Box<css::PreparedStylesheetCache>>);

// A gesture can complete on the displayed layout while the new width is being
// formatted. Keep its two source-node offsets through ordinary line wrapping.
fn remap_point(point: TextPoint, old: &layout::ViewportLayout, new: &layout::ViewportLayout) -> Option<TextPoint> {
    let node = old.runs.get(point.run)?.node;
    let mut consumed = 0usize;
    let mut first = true;
    for (i, run) in old.runs.iter().enumerate().filter(|(_, run)| run.node == node) {
        if !first { consumed += run.separator_before.chars().count(); }
        if i == point.run {
            consumed += point.offset.min(run.text.chars().count());
            break;
        }
        consumed += run.text.chars().count();
        first = false;
    }
    first = true;
    for (index, run) in new.runs.iter().enumerate().filter(|(_, run)| run.node == node) {
        if !first { consumed = consumed.saturating_sub(run.separator_before.chars().count()); }
        let length = run.text.chars().count();
        if consumed <= length { return Some(TextPoint { run: index, offset: consumed }); }
        consumed -= length;
        first = false;
    }
    None
}

struct Running {
    key: Key,
    interrupt: javascript::ExecutionInterrupt,
    rx: Receiver<Option<Output>>,
}
impl Drop for Running {
    fn drop(&mut self) { self.interrupt.cancel(); }
}

#[derive(Default)]
pub(super) struct Scheduler {
    enabled: bool,
    wanted: Option<Key>,
    capture: Option<Capture>,
    running: Option<Running>,
}
impl Scheduler {
    pub(super) fn retire(&mut self) {
        if let Some(running) = &self.running { running.interrupt.cancel(); }
        self.wanted = None;
        self.capture = None;
    }
}

impl App {
    pub(crate) fn enable_worker_reflow(&mut self) { self.viewport_reflow.enabled = true; }
    pub(crate) fn viewport_reflow_pending(&self) -> bool {
        let scheduler = &self.viewport_reflow;
        if let Some(job) = &scheduler.running {
            return job.interrupt.is_cancelled() || matches!(self.drag, Drag::None);
        }
        scheduler.wanted.is_some()
    }

    /// Gives styles and scripts the size that the window has now.
    pub(super) fn show_window_size(&mut self) {
        let now = self.css_media_environment();
        let before = self.document.media_environment.replace(now);
        if let Some(page) = &mut self.scripting { page.follow_window(before, now); }
    }

    pub(super) fn schedule_viewport_reflow(&mut self) -> bool {
        if !self.viewport_reflow.enabled || !self.inline_svg_sources.is_empty()
            || self.select_popup.is_some() || self.page.control_states.is_some() || !matches!(self.drag, Drag::None) { return false; }
        self.sync_native_focus_css();
        let Some(key) = Key::current(self) else { return false };
        self.viewport_reflow.retire();
        self.show_window_size();
        self.update_script_geometry();
        self.anchor_geometry_scope = std::rc::Rc::new(());
        self.inspector.invalidate();
        self.selection = None;
        self.viewport_reflow.wanted = Some(key);
        (self.wake)();
        true
    }

    fn submit_viewport_capture(&self, mut capture: Capture) -> Result<Running, ()> {
        let mut styles = HashMap::new();
        capture.storage.charge(self.styles.len().saturating_mul(2 * (std::mem::size_of::<(usize, String)>() + 1)))?;
        styles.try_reserve(self.styles.len()).map_err(|_| ())?;
        for (&node, css) in &self.styles { styles.insert(node, copy_string(css, &mut capture.storage)?); }
        capture.storage.charge(self.forms.controls.len().saturating_mul(2 * (std::mem::size_of::<(usize, bool)>() + 1)))?;
        let mut checked = HashMap::new();
        checked.try_reserve(self.forms.controls.len()).map_err(|_| ())?;
        for (&node, control) in &self.forms.controls {
            if matches!(control.kind, Kind::Checkbox | Kind::Radio) { checked.insert(node, control.checked); }
        }
        capture.storage.charge(self.images.len().saturating_mul(2 * (std::mem::size_of::<(usize, (usize, usize))>() + 1)))?;
        let sizes = super::inline_svg::page_sizes(&self.images, &self.image_densities, &HashMap::new(), &self.animations);
        let fonts = self.fonts.clone();
        let key = capture.key;
        let interrupt = javascript::ExecutionInterrupt::new();
        let signal = interrupt.clone();
        let wake = self.wake.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("page-viewport".into()).spawn(move || {
            capture.document.nodes = std::mem::take(&mut capture.nodes).into();
            let checked = css::control_states::Copied::new(checked);
            let result = layout::build_worker_viewport(&capture.document, key.width, key.height, key.zoom,
                &styles, &sizes, &checked, &fonts, &signal);
            let result = result.ok().map(|page| {
                let (viewport, cache) = page.into_parts();
                (viewport, cache.and_then(css::StylesheetCache::into_prepared))
            });
            drop(capture);
            let _ = tx.send(result);
            wake();
        }).map_err(|_| ())?;
        Ok(Running { key, interrupt, rx })
    }

    pub(crate) fn poll_viewport_reflow(&mut self) -> bool {
        if let Some(running) = &self.viewport_reflow.running {
            // Complete an in-progress gesture against the display that received its press.
            if !running.interrupt.is_cancelled() && !matches!(self.drag, Drag::None) { return false; }
            let result = match running.rx.try_recv() {
                Ok(output) => output,
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => None,
            };
            let running = self.viewport_reflow.running.take().unwrap();
            if !running.interrupt.is_cancelled() && self.viewport_reflow.wanted == Some(running.key)
                && Key::current(self) == Some(running.key) {
                self.viewport_reflow.wanted = None;
                if let Some((viewport, cache)) = result {
                    let selection = self.selection.and_then(|s| Some(Selection {
                        start: remap_point(s.start, &self.page, &viewport)?, end: remap_point(s.end, &self.page, &viewport)?,
                    }));
                    let runs = viewport.runs.as_ptr();
                    self.page = layout::Layout::from_parts(viewport, cache.map(|c| c.into_cache()));
                    self.finish_viewport_reflow(Instant::now(), true, false);
                    if runs == self.page.runs.as_ptr() { self.selection = selection; }
                    self.sync_editors();
                    self.follow_control_states();
                } else { self.reflow(); }
                return true;
            }
        }
        let Some(key) = self.viewport_reflow.wanted else { return false; };
        if Key::current(self) != Some(key) {
            self.reflow();
            return true;
        }
        let mut capture = match self.viewport_reflow.capture.take() {
            Some(capture) => capture,
            None => {
                let Some(slot) = FormatSlot::take() else { return false };
                match Capture::new(self, key, slot) {
                    Ok(capture) => capture,
                    Err(()) => { self.reflow(); return true; }
                }
            }
        };
        match capture.copy_turn(self) {
            Ok(false) => {
                self.viewport_reflow.capture = Some(capture);
                (self.wake)();
            }
            Ok(true) => match self.submit_viewport_capture(capture) {
                Ok(running) => self.viewport_reflow.running = Some(running),
                Err(()) => { self.reflow(); return true; }
            },
            Err(()) => { self.reflow(); return true; }
        }
        false
    }
}

#[cfg(test)]
#[path = "app_window_size_tests.rs"]
mod window_size_tests;
