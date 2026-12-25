//! FontFace, the set of the fonts of the document, and its events. The faces
//! themselves are in the font plan of the page, where each has a number. Here
//! are their objects, their promises and what scripts have been told.
//! https://drafts.csswg.org/css-font-loading/
use super::collections::Mode;
use super::engine_interface_tables::{Objects, Run};
use super::function_reachability::Edge;
use super::{Fault, Host, Ordinary, Runtime, ScriptedOperation, Value};
use crate::css::FontFace;
use crate::fonts::{FaceState, Progress, Standing};
use crate::interface_description::{Argument, DefaultValue, Dictionary, Exposure, Field, Interface, LiveProperties, Member, Parent, Signature, Type};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

#[path = "script_font_descriptors.rs"]
pub(crate) mod descriptors;
use descriptors::Descriptor;

pub(super) const NAME: &str = "FontFace";
pub(super) const EVENT: &str = "FontFaceSetLoadEvent";
/// Whether an operation of the set keeps none of its arguments for the page.
/// What it keeps, the set holds itself.
pub(super) fn keeps_no_argument(operation: &str) -> bool {
    matches!(operation, "\0FontFaceSet.add" | "\0FontFaceSet.delete" | "\0FontFaceSet.has" | "\0FontFaceSet.forEach")
}

/// What an object takes, with its descriptors.
pub(super) const BYTES: usize = 640;

/// What a script does to a face of the page.
pub(crate) enum FaceChange {
    /// It has the object of this face now.
    Hold(Arc<()>),
    /// It adds the face to the fonts of the page, or removes it.
    Admit(bool),
    Describe(FontFace),
    /// It needs the font whatever the text shows.
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status { Unloaded, Loading, Loaded, Error }

impl Status {
    fn of(progress: Progress) -> Self {
        match progress {
            Progress::Unused => Self::Unloaded,
            Progress::Wanted | Progress::Loading => Self::Loading,
            // The font is there, even if its text no longer changes to it.
            Progress::Loaded | Progress::Late => Self::Loaded,
            Progress::Failed => Self::Error,
        }
    }

    fn name(self) -> &'static str {
        match self { Self::Unloaded => "unloaded", Self::Loading => "loading", Self::Loaded => "loaded", Self::Error => "error" }
    }

    fn settled(self) -> bool { matches!(self, Self::Loaded | Self::Error) }
}

/// The native data of a FontFace.
pub(super) struct Data {
    /// The number of its face. A face that could not be read has none.
    id: Option<u64>,
    _held: Arc<()>,
    face: FontFace,
    text: [String; Descriptor::COUNT],
    status: Status,
    failure: &'static str,
    /// Its state as a promise, once a script asks for it.
    promise: Option<usize>,
    from_bytes: bool,
}

impl Data {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) { if let Some(promise) = self.promise { add(Edge::Object(promise)); } }
}

/// A call of `load()` on the set that waits for its faces.
struct Wait { promise: usize, faces: Vec<usize> }

struct Event { name: &'static str, faces: Vec<u64> }

/// The set of the fonts of the document. Everything here that names an object
/// keeps it.
#[derive(Default)]
pub(super) struct FontSet {
    /// A script has used the set.
    used: bool,
    /// The objects of the faces that are in the set or on their way.
    objects: BTreeMap<u64, usize>,
    /// The faces that scripts have added, in their order.
    added: Vec<usize>,
    /// What scripts know about each face of the page.
    told: BTreeMap<u64, Status>,
    /// The Set that iterators of the set go through, once there is one.
    listed: Option<usize>,
    loading: Vec<u64>,
    loaded: Vec<u64>,
    failed: Vec<u64>,
    /// The status attribute of the set.
    busy: bool,
    ready: Option<usize>,
    /// The promise `ready` is fulfilled, or would be if there was one.
    settled: bool,
    waits: Vec<Wait>,
    events: VecDeque<Event>,
    /// The faces that each event names.
    named: BTreeMap<u32, usize>,
}

impl FontSet {
    pub(super) fn reachability_cost(&self) -> usize {
        self.objects.len() + self.added.len() + self.named.len() + 2 + self.waits.iter().map(|wait| wait.faces.len() + 1).sum::<usize>()
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for &id in self.objects.values().chain(&self.added).chain(self.named.values()).chain(&self.listed).chain(&self.ready) { add(Edge::Object(id)); }
        for wait in &self.waits { for &id in wait.faces.iter().chain([&wait.promise]) { add(Edge::Object(id)); } }
    }
}

type Operation = fn(&mut Runtime, u32, &[Value], &mut dyn Host) -> Result<Value, Fault>;

/// The members of the set that the engine runs.
impl ScriptedOperation {
    pub(crate) const FONT_SET_ADD: Self = Self::new(set::ADD);
    pub(crate) const FONT_SET_DELETE: Self = Self::new(set::DELETE);
    pub(crate) const FONT_SET_CLEAR: Self = Self::new(set::CLEAR);
    pub(crate) const FONT_SET_HAS: Self = Self::new(set::HAS);
    pub(crate) const FONT_SET_SIZE: Self = Self::new(set::SIZE);
    pub(crate) const FONT_SET_EACH: Self = Self::new(set::EACH);
    pub(crate) const FONT_SET_VALUES: Self = Self::new(set::VALUES);
    pub(crate) const FONT_SET_ENTRIES: Self = Self::new(set::ENTRIES);
    pub(crate) const FONT_SET_LOAD: Self = Self::new(set::LOAD);
    pub(crate) const FONT_SET_CHECK: Self = Self::new(set::CHECK);
    pub(crate) const FONT_SET_READY: Self = Self::new(set::READY);
    pub(crate) const FONT_SET_STATUS: Self = Self::new(set::STATUS);
    pub(crate) const FONT_EVENT_FACES: Self = Self::new(set::FACES);
}

mod set {
    use super::{Mode, Operation};
    pub(super) const ADD: Operation = |runtime, _, args, host| runtime.font_set_add(args, host);
    pub(super) const DELETE: Operation = |runtime, _, args, host| runtime.font_set_delete(args, host);
    pub(super) const CLEAR: Operation = |runtime, _, _, host| runtime.font_set_clear(host);
    pub(super) const HAS: Operation = |runtime, _, args, host| runtime.font_set_has(args, host);
    pub(super) const SIZE: Operation = |runtime, _, _, host| runtime.font_set_size(host);
    pub(super) const EACH: Operation = |runtime, _, args, host| runtime.font_set_for_each(args, host);
    pub(super) const VALUES: Operation = |runtime, _, _, host| runtime.font_set_iterator(Mode::Values, host);
    pub(super) const ENTRIES: Operation = |runtime, _, _, host| runtime.font_set_iterator(Mode::Entries, host);
    pub(super) const LOAD: Operation = |runtime, _, args, host| runtime.font_set_load(args, host);
    pub(super) const CHECK: Operation = |runtime, _, args, host| runtime.font_set_check(args, host);
    pub(super) const READY: Operation = |runtime, _, _, host| runtime.font_set_ready(host);
    pub(super) const STATUS: Operation = |runtime, _, _, host| runtime.font_set_status(host);
    pub(super) const FACES: Operation = |runtime, event, _, _| runtime.font_event_faces(event);
}

const TEXT: Type = Type::DomString;
const STATUSES: Type = Type::Enumeration(&["unloaded", "loading", "loaded", "error"]);
const PROMISE: Type = Type::Promise(&Type::Interface(NAME));

const fn optional(name: &'static str, value: &'static str) -> Field { Field::or(name, TEXT, DefaultValue::Text(value)) }

/// The descriptors that fonts of a page can have here.
static DESCRIPTORS: Dictionary = Dictionary {
    name: "FontFaceDescriptors",
    parent: None,
    fields: &[optional("ascentOverride", "normal"), optional("descentOverride", "normal"), optional("display", "auto"), optional("featureSettings", "normal"),
        optional("lineGapOverride", "normal"), optional("sizeAdjust", "100%"), optional("stretch", "normal"), optional("style", "normal"),
        optional("unicodeRange", "U+0-10FFFF"), optional("variationSettings", "normal"), optional("weight", "normal"), Field::new("width", TEXT)],
};

const FIELDS: [(&str, Descriptor); 12] = [("ascentOverride", Descriptor::Ascent), ("descentOverride", Descriptor::Descent), ("display", Descriptor::Display),
    ("featureSettings", Descriptor::Features), ("lineGapOverride", Descriptor::LineGap), ("sizeAdjust", Descriptor::Size), ("stretch", Descriptor::Stretch), ("style", Descriptor::Style),
    ("unicodeRange", Descriptor::UnicodeRange), ("variationSettings", Descriptor::Variations), ("weight", Descriptor::Weight), ("width", Descriptor::Stretch)];

macro_rules! descriptor {
    ($name:literal, $descriptor:expr) => {
        Member::attribute($name, TEXT, Run::Member(|runtime, id, _, _| runtime.font_descriptor(id, $descriptor)),
            Run::Member(|runtime, id, args, host| runtime.set_font_descriptor(id, $descriptor, &args[0], host))).converts_itself()
    };
}

pub(super) static INTERFACE: Interface<Objects> = Interface {
    name: NAME,
    parent: Parent::None,
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |runtime, id| runtime.objects[id].font_face.is_some(),
    constructor: Some((&[Signature::new(&[
        Argument::new("family", TEXT).converts_itself(),
        Argument::new("source", Type::Union(&[TEXT, Type::BufferSource])).converts_itself(),
        Argument::or("descriptors", Type::Dictionary(&DESCRIPTORS), DefaultValue::EmptyDictionary).converts_itself(),
    ], Type::Undefined)], Run::Constructor(|runtime, args, new_target, host| runtime.construct_font_face(args, new_target, host)))),
    mixins: &[],
    members: &[
        descriptor!("family", Descriptor::Family),
        descriptor!("style", Descriptor::Style),
        descriptor!("weight", Descriptor::Weight),
        descriptor!("stretch", Descriptor::Stretch),
        descriptor!("width", Descriptor::Stretch),
        descriptor!("unicodeRange", Descriptor::UnicodeRange),
        descriptor!("featureSettings", Descriptor::Features),
        descriptor!("variationSettings", Descriptor::Variations),
        descriptor!("display", Descriptor::Display),
        descriptor!("ascentOverride", Descriptor::Ascent),
        descriptor!("descentOverride", Descriptor::Descent),
        descriptor!("lineGapOverride", Descriptor::LineGap),
        descriptor!("sizeAdjust", Descriptor::Size),
        Member::read_only("status", STATUSES, Run::Member(|runtime, id, _, _| Ok(Value::String(runtime.font_data(id).status.name().into())))),
        Member::read_only("loaded", PROMISE, Run::Member(|runtime, id, _, _| runtime.font_promise(id))),
        Member::operation("load", &[Signature::new(&[], PROMISE)], Run::Member(|runtime, id, _, host| {
            runtime.load_font_face(id, host)?;
            runtime.font_promise(id)
        })),
    ],
    live: LiveProperties::NONE,
};

static EVENT_INIT: Dictionary = Dictionary {
    name: "FontFaceSetLoadEventInit",
    parent: None,
    fields: &[Field::or("bubbles", Type::Boolean, DefaultValue::Boolean(false)), Field::or("cancelable", Type::Boolean, DefaultValue::Boolean(false)),
        Field::or("composed", Type::Boolean, DefaultValue::Boolean(false)), Field::or("fontfaces", Type::Sequence(&Type::Interface(NAME)), DefaultValue::EmptySequence)],
};

/// Only the constructor. The events are native objects, which have their
/// `fontfaces` from the description over handles.
pub(super) static EVENT_INTERFACE: Interface<Objects> = Interface {
    name: EVENT,
    parent: Parent::Named("Event"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |_, _| false,
    constructor: Some((&[Signature::new(&[
        Argument::new("type", TEXT).converts_itself(),
        Argument::or("eventInitDict", Type::Dictionary(&EVENT_INIT), DefaultValue::EmptyDictionary).converts_itself(),
    ], Type::Undefined)], Run::Constructor(|runtime, args, _, host| runtime.construct_font_event(args, host)))),
    mixins: &[],
    members: &[],
    live: LiveProperties::NONE,
};

fn dictionary(value: Option<&Value>, name: &str) -> Result<bool, Fault> {
    match value {
        None | Some(Value::Undefined | Value::Null) => Ok(false),
        Some(Value::Object(_) | Value::Function(_) | Value::Host(_)) => Ok(true),
        Some(_) => Err(Fault::exception("TypeError", format!("{name} requires an object dictionary."))),
    }
}

impl Runtime {
    pub(super) fn initialize_font_face_api(&mut self) -> Result<usize, Fault> {
        let prototype = self.new_object(None)?;
        self.install_described_interface(NAME, prototype)?;
        Ok(prototype)
    }

    /// The set and its events, whose objects are native ones.
    pub(crate) fn define_font_face_set_interfaces(&mut self, window: u32) -> Result<(), String> {
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            self.define_described_interface(window, "FontFaceSet", "EventTarget")?;
            let parent = *self.native_constructor_prototypes.get(&(window, "Event")).ok_or_else(|| Fault::new("The Event interface is missing."))?;
            let Value::Function(parent_constructor) = *self.objects[parent].properties["constructor"].value.as_value()? else {
                return Err(Fault::new("Invalid Event constructor."));
            };
            let prototype = self.new_object(None)?;
            self.objects[prototype].prototype = Some(Ordinary::Object(parent));
            let constructor = self.install_described_interface(EVENT, prototype)?;
            self.objects[self.function_properties[constructor]].prototype = Some(Ordinary::Function(parent_constructor));
            self.define_described_members(prototype, window, EVENT)?;
            self.native_constructor_prototypes.insert((window, EVENT), prototype);
            self.global_attributes.insert(EVENT.into(), (false, true, true));
            Ok(())
        })();
        self.restore_transient_marker(marker);
        result.map_err(Fault::display)
    }

    fn font_data(&self, id: usize) -> &Data { self.objects[id].font_face.as_deref().expect("checked receiver") }
    fn font_data_mut(&mut self, id: usize) -> &mut Data { self.objects[id].font_face.as_deref_mut().expect("checked receiver") }

    fn font_text(&mut self, value: &Value, host: &mut dyn Host) -> Result<String, Fault> {
        let value = self.copy_value(value)?;
        match self.primitive_with_hint(value, true, host)? {
            Value::StringUnits(units) => self.usv_string_units(&units),
            value => { let text = value.script_text()?; self.work(text.len())?; Ok(text) }
        }
    }

    fn new_font_object(&mut self, data: Data, prototype: Option<Ordinary>) -> Result<usize, Fault> {
        self.work(BYTES)?;
        if self.value_bytes.saturating_add(BYTES) > self.limits.heap.retained_values { return Err(Fault::new("FontFace retained-value limit reached.")); }
        let id = self.new_object(None)?;
        self.objects[id].prototype = prototype;
        self.objects[id].font_face = Some(Box::new(data));
        // The new object can have started a collection.
        self.value_bytes += BYTES;
        Ok(id)
    }

    /// Objects that nobody has any more still count towards the limits of the
    /// page. Free them if there is no room for another one.
    pub(super) fn make_room_for_font_face(&mut self, args: &[Value], host: &dyn Host) -> Result<(), Fault> {
        let bytes = args.get(1).and_then(|source| self.binary_source_range(source).ok()).map_or(0, |(_, _, length)| length);
        if host.font_face_room(bytes).is_err() { self.collect_plain_object_candidates_for_slots(usize::MAX)?; }
        Ok(())
    }

    fn construct_font_face(&mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host) -> Result<Value, Fault> {
        let [family, source, rest @ ..] = args else { return Err(Fault::exception("TypeError", "FontFace requires a family and a source.")) };
        if self.active_realm.is_some() {
            return Err(Fault::thrown(self.native_dom_exception("NotSupportedError", "Fonts of a frame are not implemented.")?));
        }
        let prototype = self.deferred_instance_prototype(new_target, NAME, |realm| realm.font_face_prototype.map(Ordinary::Object), host)?;
        let family = self.font_text(family, host)?;
        let is_binary = matches!(source, Value::Object(id) if self.object(*id)?.binary.is_some());
        let (mut face, bytes) = if is_binary {
            let range = self.binary_source_range(source)?;
            self.work(range.2)?;
            (Some(descriptors::from_bytes()), Some(self.binary_source_bytes(range)?.to_vec()))
        } else {
            let source = self.font_text(source, host)?;
            (descriptors::from_source(&source), None)
        };
        let mut given = Vec::new();
        if dictionary(rest.first(), "FontFaceDescriptors")? {
            for (field, descriptor) in FIELDS {
                let value = self.read_property(&rest[0], field, host)?;
                if !matches!(value, Value::Undefined) { given.push((descriptor, self.font_text(&value, host)?)); }
            }
        }
        // All of them are read before any of them can fail.
        let mut text = Descriptor::ALL.map(|descriptor| descriptor.initial().to_owned());
        let mut wrong = face.is_none();
        let mut parsed = face.take().unwrap_or_else(descriptors::from_bytes);
        for (descriptor, value) in std::iter::once((Descriptor::Family, family)).chain(given) {
            self.work(value.len())?;
            let valid = descriptors::set(&mut parsed, descriptor, &value);
            wrong |= !valid;
            text[descriptor as usize] = if valid { descriptors::kept(&parsed, descriptor, &value) } else { String::new() };
        }
        let (held, from_bytes) = (Arc::new(()), bytes.is_some());
        let id = if wrong { None } else {
            match host.make_font_face(parsed.clone(), bytes, &held) {
                Ok(id) => Some(id),
                Err(error) => return Err(Fault::thrown(self.native_dom_exception("QuotaExceededError", &error)?)),
            }
        };
        let (status, failure) = if wrong { (Status::Error, "The font face has an invalid descriptor or source.") } else { (Status::Unloaded, "") };
        let data = Data { id, _held: held, face: parsed, text, status, failure, promise: None, from_bytes };
        let object = self.new_font_object(data, prototype)?;
        if let Some(id) = id.filter(|_| from_bytes) {
            // The file is read without a call of load().
            self.font_set.objects.insert(id, object);
            self.font_set.told.insert(id, Status::Unloaded);
            self.change_font_face(id, FaceChange::Ask, host)?;
        }
        Ok(Value::Object(object))
    }

    fn change_font_face(&mut self, id: u64, change: FaceChange, host: &mut dyn Host) -> Result<(), Fault> { host.change_font_face(id, change).map_err(Fault::new) }

    fn font_descriptor(&mut self, id: usize, descriptor: Descriptor) -> Result<Value, Fault> {
        let text = self.font_data(id).text[descriptor as usize].clone();
        self.work(text.len())?;
        Ok(Value::String(text))
    }

    fn set_font_descriptor(&mut self, id: usize, descriptor: Descriptor, value: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let value = self.font_text(value, host)?;
        let mut face = self.font_data(id).face.clone();
        if !descriptors::set(&mut face, descriptor, &value) {
            return Err(Fault::thrown(self.native_dom_exception("SyntaxError", "The font descriptor is invalid.")?));
        }
        let number = self.font_data(id).id;
        if let Some(number) = number { self.change_font_face(number, FaceChange::Describe(face.clone()), host)?; }
        let data = self.font_data_mut(id);
        data.text[descriptor as usize] = descriptors::kept(&face, descriptor, &value);
        data.face = face;
        Ok(Value::Undefined)
    }

    /// The state of a face as a promise. All callers get the same one.
    fn font_promise(&mut self, id: usize) -> Result<Value, Fault> {
        if let Some(promise) = self.font_data(id).promise { return Ok(Value::Object(promise)); }
        let (_, value) = self.new_unpublished_native_promise()?;
        let Value::Object(promise) = value else { unreachable!("a promise is an object") };
        self.font_data_mut(id).promise = Some(promise);
        self.settle_font_promise(id)?;
        Ok(value)
    }

    fn font_failure(&mut self, id: usize) -> Result<Value, Fault> {
        let data = self.font_data(id);
        let name = if data.id.is_none() || data.from_bytes { "SyntaxError" } else { "NetworkError" };
        let message = data.failure;
        self.native_dom_exception(name, message)
    }

    fn settle_font_promise(&mut self, id: usize) -> Result<(), Fault> {
        let (Some(promise), status) = (self.font_data(id).promise, self.font_data(id).status) else { return Ok(()) };
        match status {
            Status::Loaded => self.promise_settle(promise, Value::Object(id), false),
            Status::Error => { let reason = self.font_failure(id)?; self.promise_settle(promise, reason, true) }
            _ => Ok(()),
        }
    }

    fn tell_font_status(&mut self, id: usize, status: Status) -> Result<(), Fault> {
        let data = self.font_data_mut(id);
        if data.status == status || data.status.settled() { return Ok(()); }
        data.status = status;
        if status == Status::Error { data.failure = if data.from_bytes { "The data is no font that can be used." } else { "The font could not be loaded." }; }
        self.settle_font_promise(id)
    }

    /// https://drafts.csswg.org/css-font-loading/#dom-fontface-load
    fn load_font_face(&mut self, object: usize, host: &mut dyn Host) -> Result<(), Fault> {
        let data = self.font_data(object);
        let Some(id) = data.id.filter(|_| data.status == Status::Unloaded) else { return Ok(()) };
        self.font_set.objects.insert(id, object);
        self.font_set.told.entry(id).or_insert(Status::Unloaded);
        self.change_font_face(id, FaceChange::Ask, host)?;
        self.compare_fonts(host)
    }

    /// The object of a face of the page.
    fn font_object(&mut self, state: &FaceState, host: &mut dyn Host) -> Result<usize, Fault> {
        if let Some(&object) = self.font_set.objects.get(&state.id) { return Ok(object); }
        self.ensure_global_intrinsics(NAME)?;
        let held = Arc::new(());
        let face = (*state.face).clone();
        let text = Descriptor::ALL.map(|descriptor| descriptors::text(&face, descriptor));
        let status = self.font_set.told.get(&state.id).copied().unwrap_or(Status::of(state.progress));
        let failure = if status == Status::Error { "The font could not be loaded." } else { "" };
        let data = Data { id: Some(state.id), _held: held.clone(), face, text, status, failure, promise: None, from_bytes: false };
        let object = self.new_font_object(data, self.font_face_prototype.map(Ordinary::Object))?;
        self.font_set.objects.insert(state.id, object);
        self.change_font_face(state.id, FaceChange::Hold(held), host)?;
        Ok(object)
    }

    /// Tell scripts what has happened to the faces since the last time.
    fn compare_fonts(&mut self, host: &mut dyn Host) -> Result<(), Fault> {
        let states = host.font_faces().map_err(Fault::new)?;
        self.work(states.len().saturating_mul(4))?;
        let known: std::collections::BTreeSet<u64> = states.iter().map(|state| state.id).collect();
        self.font_set.told.retain(|id, _| known.contains(id));
        let (mut loading, mut finished) = (Vec::new(), Vec::new());
        for state in &states {
            let status = Status::of(state.progress);
            // Without the set, only the faces with an object matter.
            if !self.font_set.used && !self.font_set.objects.contains_key(&state.id) { continue; }
            let before = self.font_set.told.insert(state.id, status).unwrap_or(Status::Unloaded);
            let member = state.standing != Standing::Loose;
            if let Some(&object) = self.font_set.objects.get(&state.id) {
                self.tell_font_status(object, status)?;
                if !member && status != Status::Loading { self.font_set.objects.remove(&state.id); }
            }
            if !member { continue; }
            if status == Status::Loading { loading.push(state.id); }
            if status.settled() && !before.settled() { finished.push((state.id, status)); }
        }
        self.font_set.objects.retain(|id, _| known.contains(id));
        let set = &mut self.font_set;
        if set.used && set.loading.is_empty() && !(loading.is_empty() && finished.is_empty()) && !set.busy {
            set.busy = true;
            if set.settled { (set.ready, set.settled) = (None, false); }
            set.events.push_back(Event { name: "loading", faces: Vec::new() });
        }
        set.loading = loading;
        for (id, status) in finished { if status == Status::Loaded { set.loaded.push(id) } else { set.failed.push(id) } }
        let members: std::collections::BTreeSet<u64> = states.iter().filter(|state| state.standing != Standing::Loose).map(|state| state.id).collect();
        set.loaded.retain(|id| members.contains(id));
        set.failed.retain(|id| members.contains(id));
        self.finish_font_waits()?;
        self.list_fonts(&states, false, host)
    }

    fn finish_font_waits(&mut self) -> Result<(), Fault> {
        let mut at = 0;
        // A wait stays in the set, which keeps its objects, until it has ended.
        while let Some(wait) = self.font_set.waits.get(at) {
            let (promise, faces) = (wait.promise, wait.faces.clone());
            if let Some(&failed) = faces.iter().find(|&&face| self.font_data(face).status == Status::Error) {
                let reason = self.font_failure(failed)?;
                self.promise_settle(promise, reason, true)?;
            } else if faces.iter().all(|&face| self.font_data(face).status == Status::Loaded) {
                let list = self.font_list(&faces, false)?;
                self.promise_settle(promise, Value::Object(list), false)?;
            } else {
                at += 1;
                continue;
            }
            self.font_set.waits.remove(at);
        }
        Ok(())
    }

    fn font_list(&mut self, faces: &[usize], frozen: bool) -> Result<usize, Fault> {
        self.hold_new_objects(|runtime| {
            let list = runtime.new_object(Some(faces.len()))?;
            for (index, &face) in faces.iter().enumerate() {
                runtime.step()?;
                runtime.store_property(list, index.to_string(), Value::Object(face), frozen.then_some((true, false, false)))?;
            }
            if frozen { runtime.objects[list].length_writable = false; runtime.objects[list].extensible = false; }
            Ok(list)
        })
    }

    /// Bring what scripts know up to date. The set is ready once nothing can
    /// make the page ask for another font.
    /// https://drafts.csswg.org/css-font-loading/#fontfaceset-pending-on-the-environment
    pub(crate) fn follow_fonts(&mut self, host: &mut dyn Host) -> Result<(), String> {
        self.follow_fonts_held(host).map_err(|error| self.display_fault(error))
    }

    fn follow_fonts_held(&mut self, host: &mut dyn Host) -> Result<(), Fault> {
        self.compare_fonts(host)?;
        let waits = |set: &FontSet| set.used && !set.settled && set.loading.is_empty();
        if !waits(&self.font_set) || !host.fonts_can_settle() { return Ok(()); }
        // A layout finds out which fonts the text needs.
        host.lay_out_for_fonts().map_err(Fault::new)?;
        self.compare_fonts(host)?;
        if !waits(&self.font_set) { return Ok(()); }
        let set = &mut self.font_set;
        set.settled = true;
        if std::mem::take(&mut set.busy) {
            let (loaded, failed) = (std::mem::take(&mut set.loaded), std::mem::take(&mut set.failed));
            set.events.push_back(Event { name: "loadingdone", faces: loaded });
            if !failed.is_empty() { set.events.push_back(Event { name: "loadingerror", faces: failed }); }
            host.fonts_changed();
        }
        if let Some(ready) = self.font_set.ready { self.promise_settle(ready, Value::Host(host.font_set()), false)?; }
        Ok(())
    }

    /// Whether scripts have to hear about the fonts of the page.
    pub(crate) fn fonts_behind(&self, mut faces: impl Iterator<Item = FaceState>, can_settle: bool) -> bool {
        let set = &self.font_set;
        if !set.used && set.objects.is_empty() { return false; }
        !set.events.is_empty() || set.used && !set.settled && set.loading.is_empty() && can_settle
            || faces.any(|face| (set.used || set.objects.contains_key(&face.id)) && set.told.get(&face.id).is_none_or(|told| *told != Status::of(face.progress)))
    }

    /// The next event of the set, with the list of its faces.
    pub(crate) fn next_font_event(&mut self, host: &mut dyn Host) -> Result<Option<(&'static str, usize)>, String> {
        let Some(event) = self.font_set.events.pop_front() else { return Ok(None) };
        let list = (|| {
            let states = host.font_faces().map_err(Fault::new)?;
            self.work(states.len().saturating_mul(event.faces.len() + 1))?;
            let mut faces = Vec::new();
            for id in &event.faces {
                // The event names only faces that are still in the set.
                let Some(state) = states.iter().find(|state| state.id == *id && state.standing != Standing::Loose) else { continue };
                faces.push(self.font_object(state, host)?);
            }
            self.font_list(&faces, true)
        })();
        list.map(|list| Some((event.name, list))).map_err(|error| self.display_fault(error))
    }

    pub(crate) fn name_font_event(&mut self, event: u32, list: usize) { self.font_set.named.insert(event, list); }

    /// Nothing more is told after an error that no script can handle.
    pub(crate) fn stop_font_set(&mut self) { self.font_set = FontSet::default(); }

    fn construct_font_event(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let Some(name) = args.first() else { return Err(Fault::exception("TypeError", "FontFaceSetLoadEvent requires a type.")) };
        let name = self.copy_value(name)?;
        let name = self.message_event_string(name, false, host)?;
        let (mut flags, mut faces) = ([false; 3], Vec::new());
        if dictionary(args.get(1), "FontFaceSetLoadEventInit")? {
            for (flag, field) in flags.iter_mut().zip(["bubbles", "cancelable", "composed"]) { *flag = self.read_property(&args[1], field, host)?.truthy(); }
            let given = self.read_property(&args[1], "fontfaces", host)?;
            if !matches!(given, Value::Undefined) { faces = self.font_sequence(given, host)?; }
        }
        let list = self.font_list(&faces, true)?;
        let event = host.make_font_event(name, flags).map_err(Fault::new)?;
        self.name_font_event(event, list);
        Ok(Value::Host(event))
    }

    fn font_sequence(&mut self, source: Value, host: &mut dyn Host) -> Result<Vec<usize>, Fault> {
        let refused = || Fault::exception("TypeError", "fontfaces requires a sequence of FontFace objects.");
        if !matches!(source, Value::Object(_) | Value::Function(_) | Value::Host(_)) { return Err(refused()); }
        let method = self.iterator_method(&source, host)?.ok_or_else(refused)?;
        let marker = self.root_marker();
        let result = self.font_sequence_from(source, method, host);
        self.restore_root_marker(marker);
        result
    }

    fn font_sequence_from(&mut self, source: Value, method: Value, host: &mut dyn Host) -> Result<Vec<usize>, Fault> {
        let mut iterator = self.iterator_from_method(source, method, host)?;
        let mut faces = Vec::new();
        while let Some(value) = self.iterator_next(&mut iterator, host)? {
            match value {
                Value::Object(id) if self.object(id)?.font_face.is_some() && faces.len() < self.limits.heap.object_properties => {
                    // The page can drop it while the others are read.
                    self.push_transient_value(&value)?;
                    faces.push(id);
                }
                _ => return self.iterator_close(&mut iterator, Err(Fault::exception("TypeError", "fontfaces requires a sequence of FontFace objects.")), host),
            }
        }
        Ok(faces)
    }

    // The members of the set.

    fn use_font_set(&mut self, host: &mut dyn Host) -> Result<Vec<FaceState>, Fault> {
        if !self.font_set.used {
            self.font_set.used = true;
            // Faces that are on their way already count, without an event for
            // their beginning. An object has been told its status itself.
            let states = host.font_faces().map_err(Fault::new)?;
            for state in &states { if !self.font_set.objects.contains_key(&state.id) { self.font_set.told.insert(state.id, Status::of(state.progress)); } }
            self.font_set.loading = states.iter().filter(|state| state.standing != Standing::Loose && Status::of(state.progress) == Status::Loading).map(|state| state.id).collect();
            self.font_set.busy = !self.font_set.loading.is_empty();
            host.fonts_changed();
        }
        host.font_faces().map_err(Fault::new)
    }

    /// The objects of all faces in the order of the set.
    fn font_members(&mut self, states: &[FaceState], host: &mut dyn Host) -> Result<Vec<usize>, Fault> {
        let mut members = Vec::new();
        for state in states.iter().filter(|state| state.standing == Standing::Sheet) { members.push(self.font_object(state, host)?); }
        members.extend(&self.font_set.added);
        Ok(members)
    }

    /// Bring the Set for iterators up to date. Iterators that are under way go
    /// on with it.
    fn list_fonts(&mut self, states: &[FaceState], begin: bool, host: &mut dyn Host) -> Result<(), Fault> {
        if self.font_set.listed.is_none() && !begin { return Ok(()); }
        let members = self.font_members(states, host)?;
        let list = match self.font_set.listed {
            Some(list) => list,
            None => { let list = self.new_set()?; self.font_set.listed = Some(list); list }
        };
        let now = self.set_objects(list)?;
        if now == members { return Ok(()); }
        for object in now.iter().filter(|object| !members.contains(object)) { self.remove_from_set(list, &Value::Object(*object))?; }
        let kept: Vec<usize> = now.into_iter().filter(|object| members.contains(object)).collect();
        if !members.starts_with(&kept) { self.clear_set(list)?; }
        for &member in &members { self.add_to_set(list, &Value::Object(member))?; }
        Ok(())
    }

    fn font_argument(&self, args: &[Value]) -> Result<usize, Fault> {
        match args.first() {
            Some(Value::Object(id)) if self.object(*id)?.font_face.is_some() => Ok(*id),
            _ => Err(Fault::exception("TypeError", "The font set requires a FontFace.")),
        }
    }

    pub(super) fn font_set_size(&mut self, host: &mut dyn Host) -> Result<Value, Fault> {
        let states = self.use_font_set(host)?;
        Ok(Value::Number((states.iter().filter(|state| state.standing == Standing::Sheet).count() + self.font_set.added.len()) as f64))
    }

    pub(super) fn font_set_has(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let object = self.font_argument(args)?;
        let states = self.use_font_set(host)?;
        let id = self.font_data(object).id;
        Ok(Value::Bool(self.font_set.added.contains(&object) || states.iter().any(|state| state.standing == Standing::Sheet && Some(state.id) == id)))
    }

    pub(super) fn font_set_add(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let object = self.font_argument(args)?;
        let states = self.use_font_set(host)?;
        let id = self.font_data(object).id;
        // A face of a rule is always in the set of its document.
        let known = self.font_set.added.contains(&object) || states.iter().any(|state| state.standing == Standing::Sheet && Some(state.id) == id);
        if !known {
            self.font_set.added.push(object);
            if let Some(id) = id {
                self.font_set.objects.insert(id, object);
                let status = self.font_data(object).status;
                self.font_set.told.insert(id, status);
                self.change_font_face(id, FaceChange::Admit(true), host)?;
            }
            self.compare_fonts(host)?;
        }
        Ok(Value::Host(host.font_set()))
    }

    pub(super) fn font_set_delete(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let object = self.font_argument(args)?;
        self.use_font_set(host)?;
        let Some(at) = self.font_set.added.iter().position(|added| *added == object) else { return Ok(Value::Bool(false)) };
        self.font_set.added.remove(at);
        if let Some(id) = self.font_data(object).id { self.change_font_face(id, FaceChange::Admit(false), host)?; }
        self.compare_fonts(host)?;
        host.fonts_changed();
        Ok(Value::Bool(true))
    }

    pub(super) fn font_set_clear(&mut self, host: &mut dyn Host) -> Result<Value, Fault> {
        self.use_font_set(host)?;
        for object in std::mem::take(&mut self.font_set.added) {
            if let Some(id) = self.font_data(object).id { self.change_font_face(id, FaceChange::Admit(false), host)?; }
        }
        self.compare_fonts(host)?;
        host.fonts_changed();
        Ok(Value::Undefined)
    }

    pub(super) fn font_set_iterator(&mut self, mode: Mode, host: &mut dyn Host) -> Result<Value, Fault> {
        let states = self.use_font_set(host)?;
        self.hold_new_objects(|runtime| {
            runtime.list_fonts(&states, true, host)?;
            runtime.set_iterator(runtime.font_set.listed.expect("just made"), mode).map(Value::Object)
        })
    }

    pub(super) fn font_set_for_each(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let Some(callback @ Value::Function(_)) = args.first() else { return Err(Fault::exception("TypeError", "FontFaceSet.forEach requires a function.")) };
        let states = self.use_font_set(host)?;
        self.hold_new_objects(|runtime| runtime.list_fonts(&states, true, host))?;
        let list = self.font_set.listed.expect("just made");
        let set = Value::Host(host.font_set());
        let mut next = 0;
        while let Some((order, face)) = self.next_in_set(list, next)? {
            next = order + 1;
            self.call_value(callback.clone(), &[face.clone(), face, set.clone()], args.get(1).cloned().unwrap_or(Value::Undefined), host)?;
        }
        Ok(Value::Undefined)
    }

    pub(super) fn font_set_status(&mut self, host: &mut dyn Host) -> Result<Value, Fault> {
        self.use_font_set(host)?;
        Ok(Value::String(if self.font_set.busy { "loading" } else { "loaded" }.into()))
    }

    pub(super) fn font_set_ready(&mut self, host: &mut dyn Host) -> Result<Value, Fault> {
        self.use_font_set(host)?;
        if self.font_set.settled {
            // The document can have changed so that its text needs a font.
            host.lay_out_for_fonts().map_err(Fault::new)?;
            self.compare_fonts(host)?;
        }
        if let Some(ready) = self.font_set.ready { return Ok(Value::Object(ready)); }
        let (_, value) = self.new_unpublished_native_promise()?;
        let Value::Object(ready) = value else { unreachable!("a promise is an object") };
        self.font_set.ready = Some(ready);
        if self.font_set.settled { self.promise_settle(ready, Value::Host(host.font_set()), false)?; }
        host.fonts_changed();
        Ok(value)
    }

    /// The faces that a font and a text can need. None is a syntax error.
    fn matching_fonts(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Option<Vec<FaceState>>, Fault> {
        let Some(font) = args.first() else { return Err(Fault::exception("TypeError", "The font set requires a font.")) };
        let font = self.font_text(font, host)?;
        let text = match args.get(1) { None | Some(Value::Undefined) => " ".to_owned(), Some(text) => self.font_text(text, host)? };
        self.use_font_set(host)?;
        host.matching_fonts(&font, &text).map_err(Fault::new)
    }

    pub(super) fn font_set_check(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let Some(faces) = self.matching_fonts(args, host)? else {
            return Err(Fault::thrown(self.native_dom_exception("SyntaxError", "The font is no valid CSS font.")?));
        };
        let told = &self.font_set.told;
        Ok(Value::Bool(faces.iter().all(|face| told.get(&face.id).copied().unwrap_or(Status::of(face.progress)) == Status::Loaded)))
    }

    /// https://drafts.csswg.org/css-font-loading/#font-face-set-load
    pub(super) fn font_set_load(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let matching = match self.matching_fonts(args, host) {
            Ok(matching) => matching,
            Err(error) if error.exception.is_some() => return self.promise_from_native_result(Err(error)),
            Err(error) => return Err(error),
        };
        self.hold_new_objects(|runtime| runtime.wait_for_fonts(matching, host))
    }

    fn wait_for_fonts(&mut self, matching: Option<Vec<FaceState>>, host: &mut dyn Host) -> Result<Value, Fault> {
        let (_, value) = self.new_unpublished_native_promise()?;
        let Value::Object(promise) = value else { unreachable!("a promise is an object") };
        let Some(matching) = matching else {
            let reason = self.native_dom_exception("SyntaxError", "The font is no valid CSS font.")?;
            self.promise_settle(promise, reason, true)?;
            return Ok(value);
        };
        let mut wait = Wait { promise, faces: Vec::new() };
        for state in &matching { wait.faces.push(self.font_object(state, host)?); }
        let faces = wait.faces.clone();
        self.font_set.waits.push(wait);
        for face in faces { self.load_font_face(face, host)?; }
        self.finish_font_waits()?;
        Ok(value)
    }

    pub(super) fn font_event_faces(&mut self, event: u32) -> Result<Value, Fault> {
        self.font_set.named.get(&event).map(|&list| Value::Object(list)).ok_or_else(|| Fault::new("The event names no fonts."))
    }
}

#[cfg(test)]
#[path = "font_face_api_tests.rs"]
mod tests;
