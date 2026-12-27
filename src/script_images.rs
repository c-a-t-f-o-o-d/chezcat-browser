//! Document-owned image request identities. Pixels come only from the loader;
//! the reflected src and the current decoded request are deliberately separate.
use super::*;
use crate::http::image_request::ImageMarks;
use std::collections::VecDeque;

pub(crate) const MAX_IMAGE_REQUESTS: usize = 4096;

#[derive(Clone, Debug)]
pub struct DynamicImage {
    pub marks: ImageMarks,
    pub node: usize,
    pub generation: u64,
    pub source: String,
    /// How many pixels of the file belong to one CSS pixel.
    pub density: f64,
    pub base: crate::navigation::Location,
    pub origin: crate::navigation::Location,
    pub policy: crate::csp::PolicySet,
    /// The image is not in the document. Its file does not hold up others.
    pub outside: bool,
    /// The document had the file already, so nothing was requested.
    pub available: bool,
}

#[derive(Default)]
pub(super) struct ImageEntry {
    generation: u64,
    selected: String,
    density: f64,
    marks: Option<ImageMarks>,
    pub current: String,
    pub pending: bool,
    pub available: bool,
    /// The natural size of a file that came while the image was outside of the
    /// document. The window keeps it apart from the pictures of the page.
    outside: Option<(usize, usize)>,
    /// Such an image is in the document now and gets its file from there.
    entering: bool,
    /// The image was lazy when it chose this file. The load event of the
    /// document does not wait for it.
    lazy: bool,
}

impl ImageEntry {
    pub(super) fn size_outside(&self) -> Option<(usize, usize)> { self.outside.filter(|_| self.available) }
    pub(super) fn delays_load(&self) -> bool { self.pending && !self.lazy }
}

/// Images whose file is still to be chosen, in the order of their changes.
#[derive(Default)]
pub(super) struct Undecided { order: Vec<usize>, waiting: HashMap<usize, u64>, changes: u64 }

impl Undecided {
    pub(super) fn contains(&self, node: usize) -> bool { self.waiting.contains_key(&node) }
    pub(super) fn push(&mut self, node: usize) {
        self.changes += 1;
        if self.waiting.insert(node, self.changes).is_none() { self.order.push(node); }
    }
    /// How many changes there were.
    pub(super) fn changes(&self) -> u64 { self.changes }
    /// Whether an image has changed after so many changes.
    pub(super) fn changed_since(&self, node: usize, changes: u64) -> bool { self.waiting.get(&node).is_some_and(|&last| last > changes) }
    pub(super) fn reserve(&mut self, count: usize) -> Result<(), String> {
        self.order.try_reserve(count).and_then(|()| self.waiting.try_reserve(count)).map_err(|_| "Image choice reservation failed.".into())
    }
    /// The file is chosen already.
    fn remove(&mut self, node: usize) { self.waiting.remove(&node); }
    /// All that still wait.
    pub(super) fn take(&mut self) -> Vec<usize> {
        let mut order = std::mem::take(&mut self.order);
        order.retain(|node| self.waiting.remove(node).is_some());
        order
    }
}

#[derive(Default)]
pub(super) struct ImagesState {
    pub entries: HashMap<usize, ImageEntry>,
    pending: VecDeque<DynamicImage>,
    /// Images whose file `srcset` or a `picture` will choose.
    pub undecided: Undecided,
    changed: HashSet<usize>,
    removed: HashSet<usize>,
    attempts: usize,
    /// What a new size of the window has changed.
    pub choices: crate::image_selection::choices::Choices,
    pub decodes: script_image_decode::Decodes,
    pub lazy: super::script_lazy_images::Lazy,
    pub auto: super::script_lazy_images::auto_sizes::Images,
}

pub(super) struct ImageChange { generation: u64, selected: String, request: Option<DynamicImage> }

/// What images do that enter the document: these request their file, and for
/// the others it is still to be chosen.
#[derive(Default)]
pub(super) struct ImageConnections { pub plans: Vec<(usize, ImageChange)>, pub undecided: Vec<usize>, pub entering: Vec<(usize, DynamicImage)> }

impl ImagesState {
    pub(super) fn clear_requests(&mut self) {
        self.pending.clear();
        self.undecided = Undecided::default();
        self.changed.clear();
        self.choices.abandon();
        self.decodes.end_all();
        for (&node, entry) in &mut self.entries {
            // An image that has asked for nothing goes on waiting.
            if self.lazy.waits(node) { continue; }
            // Stop leaves the displayed resource intact and invalidates any
            // abandoned completion without manufacturing an error/load event.
            entry.pending = false;
            entry.entering = false;
            entry.generation = entry.generation.saturating_add(1);
        }
    }

    #[cfg(test)]
    pub(super) fn spend_attempts(&mut self) { self.attempts = MAX_IMAGE_REQUESTS; }

    pub(super) fn has_undecided(&self) -> bool { !self.undecided.waiting.is_empty() }

    /// How many lazy images have asked for a file that is not here.
    pub(super) fn lazy_requests(&self) -> usize {
        self.entries.iter().filter(|(&node, entry)| entry.pending && entry.lazy && !self.lazy.waits(node)).count()
    }

    pub(super) fn has_requests(&self) -> bool { !self.pending.is_empty() }

    /// Images that became lazy in the script that chose their file wait too.
    pub(super) fn hold_lazy_requests(&mut self, doc: &Document) {
        let Self { pending, entries, lazy, attempts, .. } = self;
        pending.retain(|request| {
            let Some(entry) = entries.get_mut(&request.node).filter(|entry| entry.pending && !entry.lazy) else { return true };
            if !lazy.holds(doc, request.node) || !has_address(request) { return true; }
            entry.lazy = true;
            *attempts = attempts.saturating_sub(1);
            lazy.wait(request.node);
            false
        });
    }

    /// A waiting image has another choice in the window as it is now.
    pub(super) fn choose_waiting(&mut self, node: usize, address: String, density: f64) {
        let Some(entry) = self.entries.get_mut(&node) else { return };
        entry.density = density;
        entry.selected = address;
        if !entry.available { entry.current.clone_from(&entry.selected); }
    }

    /// A waiting image is about to ask for its file.
    pub(super) fn count_lazy_request(&mut self, node: usize, counted: bool) -> Result<(), String> {
        if !counted { return Ok(()); }
        if self.attempts >= MAX_IMAGE_REQUESTS {
            if let Some(entry) = self.entries.get_mut(&node) { entry.pending = false; }
            self.decodes.end(node, false);
            return Err(format!("Dynamic image attempt limit reached ({MAX_IMAGE_REQUESTS} per document)."));
        }
        self.attempts += 1;
        Ok(())
    }

    pub(super) fn ask(&mut self, request: DynamicImage) { self.pending.push_back(request); }

    /// The requests of a script are made after it, with the priority that the
    /// image has then. A lazy image has made its request when it began to wait.
    pub(super) fn prioritize(&mut self, doc: &Document) {
        for request in &mut self.pending {
            if self.entries.get(&request.node).is_some_and(|entry| entry.lazy) { continue; }
            request.marks.priority = crate::http::image_request::Priority::of(doc, request.node);
        }
    }

    pub(super) fn has_changes(&self) -> bool { !self.changed.is_empty() || !self.removed.is_empty() || !self.pending.is_empty() }
}

/// Without an address the image fails at once, also when it is lazy.
fn has_address(request: &DynamicImage) -> bool {
    crate::image_data::is_data(&request.source) || !request.source.trim().is_empty() && crate::navigation::resolve(&request.source, &request.base).is_ok()
}

impl State {
    fn new_image_request(&self, node: usize, generation: u64, source: &str, density: f64, marks: ImageMarks) -> DynamicImage {
        let origin = self.location.as_ref().map(|location| location.source.clone()).unwrap_or_else(crate::navigation::Location::home);
        let base = self.dynamic.base.as_ref().unwrap_or(&origin).clone();
        DynamicImage { marks, node, generation, source: source.to_owned(), density, base, origin, policy: self.dynamic.policy.clone(), outside: false, available: false }
    }

    /// The request of an image that has waited for its place in the view.
    pub(super) fn waiting_image_request(&self, node: usize) -> Option<DynamicImage> {
        let entry = self.images.entries.get(&node).filter(|entry| entry.pending)?;
        Some(self.new_image_request(node, entry.generation, &entry.selected, entry.density, entry.marks?))
    }
}

/// Whether an image chooses its file. All do whose document has a window, also
/// outside of its tree. The content of a template has another document.
pub(super) fn takes_part(doc: &Document, inert: &script_inert_documents::Arena, node: usize) -> bool {
    let Some(item) = doc.nodes.get(node) else { return false };
    item.namespace == crate::html::Namespace::Html && tag(doc, node) == "img"
        && if doc.nodes.connected(node) { doc.active(node) } else {
            !inert.owns(node) && !doc.nodes.ancestors(node).any(|ancestor| ancestor != node && doc.inert_children(ancestor))
        }
}

impl Page {
    pub(crate) fn matches_image_generation(&self, node: usize, generation: u64) -> bool {
        self.state.images.entries.get(&node).is_some_and(|entry| entry.generation == generation)
    }
    pub(crate) fn set_native_image_dimensions(&mut self, node: usize, size: Option<(usize, usize)>) {
        if let Some(geometry) = &mut self.state.geometry { geometry.set_image(node, size); }
    }
    /// The environment in which the loader has chosen the pictures.
    pub(crate) fn begin_pictures(&mut self, environment: crate::image_selection::Environment) { self.state.images.choices.begin(environment); }

    /// Choose the files of pictures again, if this environment is new.
    pub(crate) fn follow_environment(&mut self, doc: &Document, environment: crate::image_selection::Environment) {
        let ImagesState { entries, choices, lazy, .. } = &mut self.state.images;
        let (entries, lazy, inert) = (&*entries, &*lazy, &self.state.inert_documents);
        // A waiting image chooses when it comes near the view.
        let followed = choices.follow(doc, environment, |node| (doc.nodes.connected(node) || entries.contains_key(&node)) && takes_part(doc, inert, node) && !lazy.waits(node),
            |node| entries.get(&node).is_none_or(|entry| entry.available && !entry.pending));
        if let Err(error) = followed { self.state.error("Responsive picture", &error); }
    }

    /// The files that pictures wait for after a change of the environment.
    pub(crate) fn picture_orders(&self, doc: &Document) -> Vec<crate::image_selection::choices::Order> {
        let home = crate::navigation::Location::home();
        let base = self.state.dynamic.base.as_ref().or(self.state.location.as_ref().map(|location| &location.source)).unwrap_or(&home);
        self.state.images.choices.orders(doc, base)
    }

    pub(crate) fn image_policy(&self) -> &crate::csp::PolicySet { &self.state.dynamic.policy }

    pub(crate) fn awaits_picture(&self, node: usize, number: u64) -> bool { self.state.images.choices.awaits(node, number) }

    pub(crate) fn shows_picture(&self, node: usize, number: u64) -> bool { self.state.images.choices.shows(node, number) }

    /// The file of an order is here. A failed one changes nothing for scripts.
    pub(crate) fn settle_picture(&mut self, request: &DynamicImage, success: bool) {
        if !self.state.images.choices.settle(request.node, request.generation, success) || !success { return; }
        let entry = self.state.images.entries.entry(request.node).or_default();
        // A request for the earlier choice may still be on its way.
        if entry.pending { entry.generation = entry.generation.saturating_add(1); }
        (entry.pending, entry.available) = (false, true);
        (entry.density, entry.marks, entry.outside, entry.entering) = (request.density, Some(request.marks), None, false);
        entry.selected.clone_from(&request.source);
        entry.current.clone_from(&request.source);
        self.state.images.decodes.end(request.node, true);
    }

    pub fn set_initial_images(&mut self, sources: HashMap<usize, String>, present: &HashMap<usize, std::sync::Arc<crate::image::Bitmap>>, pending: bool, enabled: bool) {
        self.state.images.lazy.refused = !enabled;
        for (node, source) in sources {
            let available = present.contains_key(&node);
            self.state.images.entries.insert(node, ImageEntry {
                selected: source.clone(),
                current: if enabled { source } else { String::new() },
                pending: pending && !available,
                available,
                ..ImageEntry::default()
            });
        }
    }

    pub fn initial_image_current(&self, node: usize) -> bool {
        self.state.images.entries.get(&node).is_none_or(|entry| entry.generation == 0)
    }

    pub fn settle_initial_image(&mut self, node: usize, success: bool) -> bool {
        if !self.initial_image_current(node) { return false; }
        if let Some(entry) = self.state.images.entries.get_mut(&node) {
            entry.pending = false;
            entry.available = success;
            entry.current = entry.selected.clone();
        }
        self.state.images.decodes.end(node, success);
        true
    }

    pub fn take_image_changes(&mut self) -> (HashSet<usize>, HashSet<usize>, VecDeque<DynamicImage>) {
        (std::mem::take(&mut self.state.images.changed), std::mem::take(&mut self.state.images.removed), std::mem::take(&mut self.state.images.pending))
    }

    pub fn current_image_request(&self, request: &DynamicImage) -> bool {
        self.state.images.entries.get(&request.node).is_some_and(|entry| (entry.pending || entry.entering) && entry.generation == request.generation)
    }

    /// Returns whether scripts hear of it. They have done so already for an
    /// image that enters the document with its file.
    pub fn settle_dynamic_image(&mut self, request: &DynamicImage, success: bool) -> bool {
        if !self.current_image_request(request) { return false; }
        let entry = self.state.images.entries.get_mut(&request.node).unwrap();
        let entered = std::mem::take(&mut entry.entering);
        entry.pending = false;
        entry.available = success;
        entry.outside = None;
        entry.current = entry.selected.clone();
        if request.available { self.state.images.attempts = self.state.images.attempts.saturating_sub(1); }
        self.state.images.decodes.end(request.node, success);
        // The next picture of the page has room for another lazy image.
        self.state.changed |= self.state.images.lazy.is_crowded();
        !entered
    }

    /// The file of this image does not go into the document, where the image
    /// is not. Scripts see its natural size.
    pub(crate) fn hold_image_outside(&mut self, node: usize, size: Option<(usize, usize)>) {
        if let Some(entry) = self.state.images.entries.get_mut(&node) { entry.outside = size; }
        self.set_native_image_dimensions(node, None);
    }

    pub(crate) fn holds_image_outside(&self, node: usize) -> bool {
        self.state.images.entries.get(&node).is_some_and(|entry| entry.outside.is_some())
    }

    pub fn finish_image_event(&mut self, doc: &mut Document, forms: &mut Forms, node: usize, success: bool) -> Outcome {
        self.begin_job();
        let mut outcome = self.dispatch(doc, forms, node, if success { "load" } else { "error" }, false);
        self.defer_backgrounds_for_layout(outcome.layout_changed);
        if self.state.dynamic.load_ready {
            let loading = self.finish_loading(doc, forms);
            outcome.layout_changed |= loading.layout_changed;
            outcome.errors += loading.errors;
        }
        outcome
    }

    /// Report a picture of the markup. If the parser has not reached the
    /// element yet, the event waits until it has.
    pub fn finish_initial_image_event(&mut self, doc: &mut Document, forms: &mut Forms, node: usize, success: bool) -> Outcome {
        if self.state.startup.is_some() && !doc.nodes.connected(node) {
            self.state.unreached_images.push((node, success));
            return Outcome::default();
        }
        self.finish_image_event(doc, forms, node, success)
    }

    /// Send the events of pictures that the parser has reached, or of all.
    pub(super) fn report_reached_images(&mut self, doc: &mut Document, forms: &mut Forms, all: bool) {
        // Images whose picture a script has changed choose first. Their first
        // file is not reported.
        if doc.nodes.pictures_changed() { self.choose_parsed_images(doc, forms); }
        if self.state.unreached_images.is_empty() { return; }
        let (reached, later) = std::mem::take(&mut self.state.unreached_images).into_iter()
            .partition(|&(node, _)| all || doc.nodes.connected(node));
        self.state.unreached_images = later;
        let reached: Vec<(usize, bool)> = reached;
        for (node, success) in reached {
            if self.state.writing.dropped(node) || !self.initial_image_current(node) { continue; }
            self.begin_job();
            self.dispatch(doc, forms, node, if success { "load" } else { "error" }, false);
        }
    }

    pub fn finish_image_changes(&mut self, doc: &mut Document, forms: &mut Forms) -> Outcome {
        if self.state.dynamic.load_ready { self.finish_loading(doc, forms) }
        else { Outcome::default() }
    }

    pub(super) fn clear_image_requests(&mut self) { self.state.images.clear_requests(); }
}

impl Bridge<'_> {
    pub(super) fn validate_plain_image(&mut self, node: usize) -> Result<(), String> {
        self.state.rebuild(self.doc)?;
        if self.doc.nodes[node].namespace != crate::html::Namespace::Html || self.doc.nodes.connected(node) && !self.doc.active(node) {
            return Err("Dynamic image source updates for foreign or inactive elements are not implemented.".into());
        }
        Ok(())
    }

    pub(super) fn image_source_change(&mut self, node: usize, value: Option<DomString>) -> Result<(), String> {
        self.validate_plain_image(node)?;
        if !self.doc.nodes.connected(node) || self.chooses_image(node)? {
            self.reserve_undecided(1)?;
            self.attribute_dom_named(node, crate::html::AttributeName::unqualified("src".into()), value)?;
            self.state.images.undecided.push(node);
            return Ok(());
        }
        let change = self.prepare_image_change(node, value.as_deref(), 1.0, ImageMarks::of(self.doc, node))?;
        self.attribute_dom_named(node, crate::html::AttributeName::unqualified("src".into()), value)?;
        self.commit_image_change(node, change);
        Ok(())
    }

    pub(super) fn prepare_image_connections(&mut self, nodes: &[usize], connected: bool) -> Result<ImageConnections, String> {
        if !connected { return Ok(ImageConnections::default()); }
        let (known, candidates): (Vec<_>, Vec<_>) = nodes.iter().copied().filter(|node| tag(self.doc, *node) == "img")
            .partition(|node| self.state.images.entries.contains_key(node));
        let mut entering = Vec::new();
        for node in known {
            let entry = &self.state.images.entries[&node];
            // A changed image asks for its next file anyway.
            if entry.size_outside().is_none() || entry.pending || entry.entering || self.state.images.undecided.contains(node) { continue; }
            let (source, density) = (entry.selected.clone(), entry.density);
            let marks = entry.marks.unwrap_or_else(|| ImageMarks::of(self.doc, node));
            let generation = entry.generation.checked_add(1).ok_or("Image request generation exhausted.")?;
            entering.try_reserve(1).map_err(|_| "Image connection reservation failed.")?;
            entering.push((node, self.image_request(node, generation, &source, density, marks)?));
        }
        self.state.images.pending.try_reserve(entering.len()).map_err(|_| "Image request reservation failed.")?;
        let (mut plain, mut undecided) = (Vec::new(), Vec::new());
        for node in candidates {
            self.validate_plain_image(node)?;
            if self.chooses_image(node)? { undecided.push(node); } else { plain.push(node); }
        }
        self.reserve_undecided(undecided.len())?;
        let candidates = plain;
        let attempts = candidates.iter().filter(|&&node| self.doc.attr(node, "src").is_some() && !self.state.images.lazy.holds(self.doc, node)).count();
        self.reserve_image_changes(candidates.len(), attempts)?;
        let mut plans = Vec::new();
        plans.try_reserve(candidates.len()).map_err(|_| "Image connection reservation failed.")?;
        for node in candidates {
            let source = self.doc.attr(node, "src").map(str::to_owned);
            plans.push((node, self.prepare_image_change(node, source.as_deref(), 1.0, ImageMarks::of(self.doc, node))?));
        }
        Ok(ImageConnections { plans, undecided, entering })
    }

    pub(super) fn reserve_undecided(&mut self, count: usize) -> Result<(), String> {
        self.state.images.undecided.reserve(count)
    }

    /// Choose the file of an image that a copy or written markup has made. The
    /// caller has reserved its place.
    pub(super) fn image_made(&mut self, node: usize) {
        if tag(self.doc, node) == "img" && (self.doc.attr(node, "src").is_some() || self.doc.attr(node, "srcset").is_some()) {
            self.state.images.undecided.push(node);
        }
    }

    pub(super) fn reserve_image_changes(&mut self, count: usize, attempts: usize) -> Result<(), String> {
        // Each committed candidate also scans the requests queued before it.
        // Candidates without one, such as lazy images, do not join the queue.
        let queued = attempts.checked_mul(attempts.saturating_sub(1)).ok_or("Image connection work overflow.")? / 2;
        let others = count.saturating_sub(attempts).checked_mul(attempts).ok_or("Image connection work overflow.")?;
        let batch_work = queued.checked_add(others).ok_or("Image connection work overflow.")?;
        self.state.work(batch_work)?;
        if self.state.images.attempts.saturating_add(attempts) > MAX_IMAGE_REQUESTS { return Err("Dynamic image attempt limit reached.".into()); }
        self.state.images.entries.try_reserve(count).map_err(|_| "Image entry reservation failed.")?;
        self.state.images.changed.try_reserve(count).map_err(|_| "Image change reservation failed.")?;
        self.state.images.removed.try_reserve(count).map_err(|_| "Image removal reservation failed.")?;
        self.state.images.pending.try_reserve(count).map_err(|_| "Image request reservation failed.")?;
        Ok(())
    }

    pub(super) fn commit_image_connections(&mut self, connections: ImageConnections) {
        for (node, plan) in connections.plans { self.commit_image_choice(node, plan); }
        for node in connections.undecided { self.state.images.undecided.push(node); }
        for (node, request) in connections.entering {
            let entry = self.state.images.entries.get_mut(&node).expect("the image is known");
            (entry.entering, entry.generation) = (true, request.generation);
            self.state.images.pending.push_back(request);
        }
    }

    fn image_request(&mut self, node: usize, generation: u64, source: &str, density: f64, marks: ImageMarks) -> Result<DynamicImage, String> {
        self.state.copies(source.len().saturating_mul(4).saturating_add(self.state.dynamic.policy.clone_work_bytes()))?;
        Ok(self.state.new_image_request(node, generation, source, density, marks))
    }

    pub(super) fn prepare_image_change(&mut self, node: usize, source: Option<&str>, density: f64, marks: ImageMarks) -> Result<ImageChange, String> {
        self.state.work(self.state.images.pending.len())?;
        let generation = self.state.images.entries.get(&node).map_or(Some(1), |entry| entry.generation.checked_add(1)).ok_or("Image request generation exhausted.")?;
        if source.is_some() && self.state.images.attempts >= MAX_IMAGE_REQUESTS && !self.state.images.lazy.holds(self.doc, node) {
            return Err(format!("Dynamic image attempt limit reached ({MAX_IMAGE_REQUESTS} per document)."));
        }
        self.state.images.entries.try_reserve(1).map_err(|_| "Image entry reservation failed.")?;
        self.state.images.changed.try_reserve(1).map_err(|_| "Image change reservation failed.")?;
        self.state.images.removed.try_reserve(1).map_err(|_| "Image removal reservation failed.")?;
        self.state.images.pending.try_reserve(1).map_err(|_| "Image request reservation failed.")?;
        let request = source.map(|source| self.image_request(node, generation, source, density, marks)).transpose()?;
        let selected = request.as_ref().map(|request| crate::image_selection::choices::address(&request.source, &request.base)).unwrap_or_default();
        Ok(ImageChange { generation, selected, request })
    }

    pub(super) fn commit_image_change(&mut self, node: usize, change: ImageChange) {
        self.state.images.decodes.replace(node);
        self.commit_image_choice(node, change);
    }

    /// The first choice of an image that enters the document is for calls of
    /// `decode()` before that too.
    fn commit_image_choice(&mut self, node: usize, change: ImageChange) {
        self.state.images.choices.forget(node);
        self.state.images.undecided.remove(node);
        self.state.images.lazy.leave(node);
        let lazy = change.request.as_ref().is_some_and(|request| self.state.images.lazy.holds(self.doc, node) && has_address(request));
        let entry = self.state.images.entries.entry(node).or_default();
        entry.generation = change.generation;
        entry.selected = change.selected;
        (entry.entering, entry.lazy) = (false, lazy);
        if let Some(request) = &change.request { (entry.density, entry.marks) = (request.density, Some(request.marks)); }
        entry.pending = change.request.is_some();
        if !entry.available || change.request.is_none() { entry.current = entry.selected.clone(); }
        if change.request.is_none() {
            entry.available = false;
            entry.outside = None;
            self.state.images.removed.insert(node);
            if let Some(geometry) = &mut self.state.geometry { geometry.set_image(node, None); }
        }
        self.state.images.changed.insert(node);
        self.state.images.pending.retain(|request| request.node != node);
        if lazy {
            // The next picture of the page tells how far away the image is.
            self.state.images.lazy.wait(node);
            self.state.changed = true;
            return;
        }
        if let Some(mut request) = change.request {
            request.outside = !self.doc.nodes.connected(node);
            self.state.images.attempts += 1;
            self.state.images.pending.push_back(request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_nodes_image_attempt_failure_preserves_identity_payload_and_next_job_recovers() {
        let (mut doc,mut forms,mut page,node)=fixture();
        let outcome=page.console_eval(&mut doc,&mut forms,"var candidate=document.createAttribute('src');candidate.value='/two.ppm';");assert_eq!(outcome.errors,0,"{}",page.report());
        page.state.images.attempts=MAX_IMAGE_REQUESTS;let retained=page.state.retained;let commits=page.state.dom_commits;let count=page.state.attributes.len();
        let error=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.call(node_handle(node),"setAttributeNode",&[Value::Host(script_attr::ATTR_BASE)]).unwrap_err();
        assert!(error.contains("image attempt"),"{error}");assert_eq!(doc.attr(node,"src"),Some("/one.ppm"));assert_eq!(page.state.retained,retained);assert_eq!(page.state.dom_commits,commits);assert_eq!(page.state.attributes.len(),count);assert_eq!(page.state.attributes[0].owner,None);assert_eq!(page.state.attributes[0].value,"/two.ppm");assert!(!page.state.images.has_changes());
        page.state.images.attempts=0;page.begin_job();
        let outcome=page.console_eval(&mut doc,&mut forms,"var old=document.getElementById('i').setAttributeNode(candidate);if(old.value!=='/one.ppm'||old.ownerElement!==null||candidate.ownerElement!==document.getElementById('i'))throw 'recovery';");assert_eq!(outcome.errors,0,"{}",page.report());
        assert_eq!(page.take_image_changes().2.len(),1);
    }

    fn fixture() -> (Document, Forms, Page, usize) {
        let mut doc = crate::html::parse("<html><head></head><body><img id=i src='/one.ppm'><picture id=p></picture></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        page.set_location(&crate::navigation::address("https://example.test/index", &crate::navigation::Location::home()).unwrap());
        page.start(&mut doc, &mut forms, &[]);
        let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("i")).unwrap();
        (doc, forms, page, node)
    }

    #[test]
    fn image_attribute_failure_publishes_no_request_or_generation() {
        let (mut doc, mut forms, mut page, node) = fixture();
        page.state.retained_limit = page.state.retained;
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        let error = bridge.image_source_change(node, Some("/a-much-longer-image-source.ppm".into())).unwrap_err();
        assert!(error.contains("DOM retained"), "{error}");
        assert_eq!(bridge.doc.attr(node, "src"), Some("/one.ppm"));
        assert!(bridge.state.images.entries.is_empty());
        assert!(!bridge.state.images.has_changes());
        assert_eq!(bridge.state.images.attempts, 0);
    }

    #[test]
    fn image_connection_preflight_preserves_tree_on_attempt_failure() {
        let (mut doc, mut forms, mut page, _) = fixture();
        let body = doc.body().unwrap();
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        let Value::Host(handle) = bridge.create_image(&[]).unwrap() else { unreachable!() };
        let node = node_index(handle).unwrap();
        bridge.image_source_change(node, Some("/two.ppm".into())).unwrap();
        bridge.state.images.attempts = MAX_IMAGE_REQUESTS;
        let children = bridge.doc.nodes[body].children.clone();
        let error = bridge.dom_call(node_handle(body), "appendChild", &[Value::Host(handle)]).unwrap_err();
        assert!(error.contains("image attempt"), "{error}");
        assert_eq!(bridge.doc.nodes[body].children, children);
        assert_eq!(bridge.doc.nodes.parent(node), None);
        assert!(!bridge.doc.nodes.connected(node));
        assert!(!bridge.state.images.has_changes());
        assert!(bridge.state.images.entries.is_empty());
    }

    #[test]
    fn image_enters_a_picture_and_inert_boundaries_reject_before_effects() {
        let (mut doc, mut forms, mut page, node) = fixture();
        let picture = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("p")).unwrap();
        let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
        bridge.dom_call(node_handle(picture), "appendChild", &[Value::Host(node_handle(node))]).unwrap();
        assert_eq!(bridge.doc.nodes.parent(node), Some(picture));
        assert_eq!(bridge.doc.nodes.take_changed_pictures(), [node]);
        // The move asks for the file once. The refusals below add nothing.
        let images = &mut bridge.state.images;
        assert_eq!(images.pending.drain(..).map(|request| request.source).collect::<Vec<_>>(), ["/one.ppm"]);
        images.changed.clear();
        images.removed.clear();
        assert!(!images.has_changes());
        bridge.doc.nodes[node].namespace = crate::html::Namespace::UnknownForeign;
        assert!(bridge.image_source_change(node, Some("/forbidden.ppm".into())).is_err());
        bridge.doc.nodes[node].namespace = crate::html::Namespace::Html;
        let parent = bridge.doc.nodes.parent(node).unwrap();
        let NodeKind::Element { tag, .. } = &mut bridge.doc.nodes[parent].kind else { unreachable!() };
        *tag = "template".into();
        assert!(bridge.image_source_change(node, Some("/forbidden.ppm".into())).is_err());
        assert_eq!(bridge.doc.attr(node, "src"), Some("/one.ppm"));
        assert!(!bridge.state.images.has_changes());
    }

#[test]
fn replace_child_image_preparation_failure_preserves_both_parents_and_recovers() {
    let mut doc=crate::html::parse("<div id=p><span id=old>old</span></div><div id=q><img id=incoming src='/original-image.ppm'></div>");
    doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);
    let mut page=Page::for_test();
    let outcome=page.start(&mut doc,&mut forms,&[]);
    assert_eq!(outcome.errors,0);
    let node=|id:&str|doc.nodes.iter().enumerate().find_map(|(node,_)|(doc.attr(node,"id")==Some(id)).then_some(node)).unwrap();
    let (parent,source,old,incoming)=(node("p"),node("q"),node("old"),node("incoming"));
    let before=(doc.nodes[parent].children.clone(),doc.nodes[source].children.clone(),page.state.dom_commits);
    let attempts=page.state.images.attempts;
    page.state.images.attempts=usize::MAX; // Exhaustion/overflow fixture, no large allocation.
    let error=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.call(node_handle(parent),"replaceChild",&[Value::Host(node_handle(incoming)),Value::Host(node_handle(old))]).unwrap_err();
    assert!(error.contains("image attempt"),"{error}");
    assert_eq!((doc.nodes[parent].children.clone(),doc.nodes[source].children.clone(),page.state.dom_commits),before);
    assert_eq!(doc.nodes.parent(old),Some(parent));
    assert_eq!(doc.nodes.parent(incoming),Some(source));
    assert!(doc.nodes.connected(old)&&doc.nodes.connected(incoming));
    assert!(!page.state.images.has_changes()&&page.state.images.entries.is_empty());
    assert_eq!(page.state.images.attempts,usize::MAX);
    page.state.images.attempts=attempts;
    page.begin_job();
    let result=page.console_eval(&mut doc,&mut forms,"if(document.getElementById('p').replaceChild(document.getElementById('incoming'),document.getElementById('old')).id!=='old')throw 'recovery';");
    assert_eq!(result.errors,0,"{}",page.report());
    assert_eq!(doc.nodes[parent].children,[incoming]);
    assert_eq!(page.take_image_changes().2.len(),1);
}

}

#[cfg(test)]
#[path="script_image_import_tests.rs"]
mod import_tests;
