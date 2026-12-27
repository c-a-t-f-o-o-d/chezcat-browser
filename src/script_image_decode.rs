//! The described members of `HTMLImageElement`, and the promises of `decode()`.
//! https://html.spec.whatwg.org/multipage/embedded-content.html#dom-img-decode
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles, Refusal};
use super::*;
use crate::interface_description::{Exposure, Interface, LiveProperties, Member, Parent, Signature, Type};
use crate::javascript::{NativePromise, NativePromiseFailure};

type Method = fn(&mut Bridge<'_>, u32, &[Value]) -> Result<Value, String>;

const NAME: &str = "HTMLImageElement";

const fn method(act: Method) -> Behavior { Behavior { child_documents: ChildDocuments::Refused, check: readable, act: Act::Native(act) } }

fn readable(bridge: &Bridge<'_>, object: u32, _: &[Value]) -> Result<(), Refusal> { bridge.native_node_access(object) }

/// The other members of HTMLImageElement have no description yet.
pub(super) static INTERFACE: Interface<Handles> = Interface {
    name: NAME,
    parent: Parent::Described(&script_foreign_element::HTML),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.concrete_html_interface(object).or_else(|| bridge.inert_interface(object)) == Some(NAME),
    constructor: None,
    mixins: &[],
    members: &[
        Member::attribute("crossOrigin", Type::Nullable(&Type::DomString),
            method(|bridge, object, _| Ok(match bridge.image_keyword(object, "crossorigin")? {
                None => Value::Null,
                Some(value) if value.eq_ignore_ascii_case("use-credentials") => Value::String("use-credentials".into()),
                Some(_) => Value::String("anonymous".into()),
            })),
            method(|bridge, object, args| bridge.set_image_keyword(object, "crossorigin", &args[0]))),
        Member::attribute("referrerPolicy", Type::DomString,
            method(|bridge, object, _| {
                let value = bridge.image_keyword(object, "referrerpolicy")?.unwrap_or_default();
                let known = script_area_referrer_policy::POLICIES.iter().find(|known| value.eq_ignore_ascii_case(known));
                Ok(Value::String(known.map_or_else(String::new, |known| (*known).into())))
            }),
            method(|bridge, object, args| bridge.set_image_keyword(object, "referrerpolicy", &args[0]))),
        Member::operation("decode", &[Signature::new(&[], Type::Promise(&Type::Undefined))],
            Behavior { child_documents: ChildDocuments::Refused, check: readable, act: Act::Promised(|bridge, object, promise| bridge.decode_image(object, promise)) }),
    ],
    live: LiveProperties::NONE,
};

/// The promises that wait for the files of images.
#[derive(Default)]
pub(super) struct Decodes {
    /// Called since images have chosen their files the last time, each with
    /// the changes of images before the call.
    called: Vec<(usize, NativePromise, Changes)>,
    waiting: HashMap<usize, Vec<NativePromise>>,
    /// Each is settled by a task of its own.
    settled: VecDeque<(NativePromise, bool)>,
    due: Option<Instant>,
    /// The task that settles the first one runs.
    running: bool,
}

/// How many changes of images were noted.
#[derive(Clone, Copy)]
struct Changes { attributes: usize, sources: u64 }

impl Decodes {
    pub(super) fn deadline(&self) -> Option<Instant> { self.due }

    fn settle(&mut self, promise: NativePromise, success: bool) {
        self.settled.push_back((promise, success));
        self.due.get_or_insert_with(Instant::now);
    }

    /// The request that these promises wait for has an outcome.
    pub(super) fn end(&mut self, node: usize, success: bool) {
        for promise in self.waiting.remove(&node).unwrap_or_default() { self.settle(promise, success); }
    }

    /// Another request takes the place of the one that promises wait for.
    pub(super) fn replace(&mut self, node: usize) {
        self.end(node, false);
        let (ended, called): (Vec<_>, Vec<_>) = std::mem::take(&mut self.called).into_iter().partition(|(called, ..)| *called == node);
        self.called = called;
        for (_, promise, _) in ended { self.settle(promise, false); }
    }

    /// The page has given up its requests.
    pub(super) fn end_all(&mut self) {
        let mut nodes: Vec<_> = self.waiting.keys().copied().collect();
        nodes.sort_unstable();
        for node in nodes { self.end(node, false); }
        for (_, promise, _) in std::mem::take(&mut self.called) { self.settle(promise, false); }
    }

    pub(super) fn next_effect(&self) -> Option<(NativePromise, Option<(&'static str, &'static str)>)> {
        let (promise, success) = self.settled.front().filter(|_| self.running)?;
        Some((promise.clone(), (!success).then_some(("EncodingError", "The image cannot be decoded."))))
    }

    /// Whether the last effect was one of these.
    pub(super) fn finish_effect(&mut self) -> bool {
        let finished = self.running && self.settled.pop_front().is_some();
        self.running = false;
        finished
    }
}

impl Page {
    /// Take the calls of `decode()` since the last time, before images choose
    /// their files. A later change of the image ends an earlier call.
    pub(super) fn begin_image_decodes(&mut self, doc: &Document) -> Vec<(usize, NativePromise)> {
        let images = &mut self.state.images;
        let mut called = Vec::new();
        for (node, promise, changes) in std::mem::take(&mut images.decodes.called) {
            if doc.nodes.picture_changed_since(node, changes.attributes) || images.undecided.changed_since(node, changes.sources) {
                images.decodes.settle(promise, false);
            } else { called.push((node, promise)); }
        }
        called
    }

    /// The images have chosen their files.
    pub(super) fn follow_image_decodes(&mut self, doc: &Document, called: Vec<(usize, NativePromise)>) {
        for (node, promise) in called {
            let takes_part = script_images::takes_part(doc, &self.state.inert_documents, node);
            let sized = || self.state.geometry.as_ref().is_some_and(|geometry| geometry.image_dimensions(node).is_some());
            let (pending, available) = self.state.images.entries.get(&node).map_or_else(|| (false, sized()), |entry| (entry.pending, entry.available));
            if takes_part && pending { self.state.images.decodes.waiting.entry(node).or_default().push(promise); }
            else { self.state.images.decodes.settle(promise, takes_part && available); }
        }
    }

    /// The task that settles one promise.
    pub(super) fn poll_image_decodes(&mut self, doc: &mut Document, forms: &mut Forms) -> Outcome {
        self.begin_job();
        let before = self.state.errors;
        self.state.images.decodes.running = true;
        let result = self.runtime.process_native_promise_effects(&mut Bridge { doc, forms, state: &mut self.state });
        let decodes = &mut self.state.images.decodes;
        // A promise that cannot be settled is not tried again.
        if result.is_err() { decodes.finish_effect(); }
        decodes.running = false;
        decodes.due = (!decodes.settled.is_empty()).then(Instant::now);
        match result {
            Ok(_) => { self.microtask_checkpoint(doc, forms); }
            Err(error) => self.state.error("Image decoding", &error),
        }
        Outcome { layout_changed: std::mem::take(&mut self.state.changed), errors: self.state.errors.saturating_sub(before), ..Outcome::default() }
    }
}

impl Bridge<'_> {
    fn decode_image(&mut self, object: u32, promise: NativePromise) -> Result<(), NativePromiseFailure> {
        // An image of a document without a window never gets a file.
        let node = node_index(object).filter(|_| self.inert_node_type(object).is_none())
            .ok_or(NativePromiseFailure::Dom("EncodingError", "The document of the image has no window."))?;
        let changes = Changes { attributes: self.doc.nodes.picture_changes(), sources: self.state.images.undecided.changes() };
        let called = &mut self.state.images.decodes.called;
        called.try_reserve(1).map_err(|_| NativePromiseFailure::Fatal("Cannot reserve the decoding of an image.".into()))?;
        called.push((node, promise, changes));
        Ok(())
    }

    fn image_keyword(&mut self, object: u32, name: &str) -> Result<Option<String>, String> {
        let attributes = self.element_attribute_source(object).ok_or("The image has no attributes.")?;
        let value = attributes.iter().find(|attribute| attribute.name.html_is(name)).map(|attribute| attribute.value.to_string());
        let work = attributes.len() + value.as_ref().map_or(0, String::len);
        self.state.work(work)?;
        Ok(value)
    }

    fn set_image_keyword(&mut self, object: u32, name: &str, value: &Value) -> Result<Value, String> {
        let value = if matches!(value, Value::Null | Value::Undefined) { None } else { Some(self.dom_text(value)?) };
        let name = crate::html::AttributeName::unqualified(name.into());
        if self.inert_node_type(object).is_some() { self.write_inert_dom_attribute_ns(object, name, value)?; }
        else {
            let node = self.node(object)?;
            self.public_dom_attribute(node, name, value, script_attr::InputPreparation::Pending)?;
        }
        Ok(Value::Undefined)
    }
}

#[cfg(test)]
#[path = "script_image_decode_tests.rs"]
mod tests;
