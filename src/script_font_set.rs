//! The page side of document.fonts: which faces the page has, when its scripts
//! hear about them, and the descriptions of the set and its events. The engine
//! runs the members.
//! https://drafts.csswg.org/css-font-loading/
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles};
use super::*;
use crate::fonts::{Book, FaceRule, FaceState, PageFonts};
use crate::interface_description::{Argument, DefaultValue, Exposure, Interface, LiveProperties, Member, Parent, Signature, Type};
use crate::javascript::{FaceChange, ScriptedOperation};
use crate::navigation::Location;
use std::sync::Arc;

/// The events of the set, with the properties of their handlers.
const EVENTS: [(&str, &str); 3] = [("onloading", "loading"), ("onloadingdone", "loadingdone"), ("onloadingerror", "loadingerror")];

const fn behavior(act: Act) -> Behavior { Behavior { child_documents: ChildDocuments::Refused, check: |_, _, _| Ok(()), act } }
const fn scripted(operation: ScriptedOperation) -> Behavior { behavior(Act::Scripted(operation)) }

const fn handler(index: usize) -> Member<Handles> {
    let (get, set): (Act, Act) = match index {
        0 => (Act::Native(|bridge, _, _| bridge.font_handler(0)), Act::Native(|bridge, _, args| bridge.set_font_handler(0, &args[0]))),
        1 => (Act::Native(|bridge, _, _| bridge.font_handler(1)), Act::Native(|bridge, _, args| bridge.set_font_handler(1, &args[0]))),
        _ => (Act::Native(|bridge, _, _| bridge.font_handler(2)), Act::Native(|bridge, _, args| bridge.set_font_handler(2, &args[0]))),
    };
    Member::attribute(EVENTS[index].0, Type::Nullable(&Type::CallbackFunction), behavior(get), behavior(set)).converts_itself()
}

const FACE: Argument = Argument::new("font", Type::Interface("FontFace")).converts_itself();
const FONT: Argument = Argument::new("font", Type::DomString).converts_itself();
const SAMPLE: Argument = Argument::or("text", Type::DomString, DefaultValue::Text(" ")).converts_itself();
const ITERATOR: Signature = Signature::new(&[], Type::Object);

pub(super) static INTERFACE: Interface<Handles> = Interface {
    name: "FontFaceSet",
    parent: Parent::Named("EventTarget"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |_, object| object == DOCUMENT_FONTS,
    constructor: None,
    mixins: &[],
    members: &[
        Member::operation("add", &[Signature::new(&[FACE], Type::Interface("FontFaceSet"))], scripted(ScriptedOperation::FONT_SET_ADD)),
        Member::operation("delete", &[Signature::new(&[FACE], Type::Boolean)], scripted(ScriptedOperation::FONT_SET_DELETE)),
        Member::operation("clear", &[Signature::new(&[], Type::Undefined)], scripted(ScriptedOperation::FONT_SET_CLEAR)),
        Member::operation("has", &[Signature::new(&[FACE], Type::Boolean)], scripted(ScriptedOperation::FONT_SET_HAS)),
        Member::read_only("size", Type::UNSIGNED_LONG, scripted(ScriptedOperation::FONT_SET_SIZE)),
        Member::operation("forEach", &[Signature::new(&[Argument::new("callback", Type::CallbackFunction).converts_itself(),
            Argument::optional("thisArg", Type::Any).converts_itself()], Type::Undefined)], scripted(ScriptedOperation::FONT_SET_EACH)),
        Member::operation("entries", &[ITERATOR], scripted(ScriptedOperation::FONT_SET_ENTRIES)),
        Member::operation("keys", &[ITERATOR], scripted(ScriptedOperation::FONT_SET_VALUES)),
        Member::operation("values", &[ITERATOR], scripted(ScriptedOperation::FONT_SET_VALUES)).symbol("iterator"),
        handler(0), handler(1), handler(2),
        Member::operation("load", &[Signature::new(&[FONT, SAMPLE], Type::Promise(&Type::Sequence(&Type::Interface("FontFace"))))], scripted(ScriptedOperation::FONT_SET_LOAD)),
        Member::operation("check", &[Signature::new(&[FONT, SAMPLE], Type::Boolean)], scripted(ScriptedOperation::FONT_SET_CHECK)),
        Member::read_only("ready", Type::Promise(&Type::Interface("FontFaceSet")), scripted(ScriptedOperation::FONT_SET_READY)),
        Member::read_only("status", Type::Enumeration(&["loading", "loaded"]), scripted(ScriptedOperation::FONT_SET_STATUS)),
    ],
    live: LiveProperties::NONE,
};

/// The engine has the constructor of these events.
pub(super) static EVENT: Interface<Handles> = Interface {
    name: "FontFaceSetLoadEvent",
    parent: Parent::Named("Event"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.font_event(object),
    constructor: None,
    mixins: &[],
    members: &[Member::read_only("fontfaces", Type::FrozenArray(&Type::Interface("FontFace")), scripted(ScriptedOperation::FONT_EVENT_FACES))],
    live: LiveProperties::NONE,
};

/// What the font rules of a document were read from: its changes and size, the
/// media features, and the sheets from elsewhere.
type Sources = (Option<u64>, usize, Option<crate::css::MediaEnvironment>, u64);

#[derive(Default)]
pub(super) struct FontWork {
    /// What the addresses in sheets from elsewhere are relative to.
    bases: HashMap<usize, Location>,
    read: Option<Sources>,
    /// When scripts have to hear about their fonts.
    due: Option<Instant>,
}

impl FontWork {
    pub(super) fn deadline(&self) -> Option<Instant> { self.due }
}

impl Page {
    pub(crate) fn set_page_fonts(&mut self, page_fonts: PageFonts) { self.state.page_fonts = page_fonts; }

    /// The font faces that the page has now.
    pub(crate) fn page_fonts(&self) -> PageFonts { self.state.page_fonts.clone() }

    /// Give the page the fonts of its window. The result has them for the faces
    /// that the page has now, and scripts measure text with it.
    pub(crate) fn update_fonts(&mut self, fonts: &Book) -> Book {
        let mut book = fonts.clone();
        book.adopt(&self.state.page_fonts);
        self.state.page_fonts = book.page_fonts.clone();
        if let Some(geometry) = &mut self.state.geometry { geometry.set_fonts(&book); }
        self.schedule_fonts();
        book
    }

    /// Follow the style sheets of the page to the faces that they have now.
    pub(crate) fn follow_font_rules(&mut self, rules: Vec<FaceRule>) -> bool {
        let changed = self.state.page_fonts.follow(rules);
        if changed { self.state.use_font_plan(); }
        self.schedule_fonts();
        changed
    }

    pub(crate) fn set_font_bases(&mut self, bases: &HashMap<usize, Location>) {
        if self.state.fonts.bases != *bases { self.state.fonts.bases = bases.clone(); self.state.fonts.read = None; }
    }

    /// A sheet from elsewhere has come with this address, or has gone.
    pub(crate) fn move_font_base(&mut self, node: usize, base: Option<&Location>) {
        match base { Some(base) => self.state.fonts.bases.insert(node, base.clone()), None => self.state.fonts.bases.remove(&node) };
        self.state.fonts.read = None;
    }

    /// Requests for fonts have ended.
    pub(crate) fn fonts_answered(&mut self) { self.schedule_fonts(); }

    /// The document is as the loader read it, which has made the plan of faces.
    pub(super) fn begin_fonts(&mut self, doc: &Document) { self.state.fonts.read = Some(self.state.font_sources(doc)); }

    /// Queue the task that tells scripts about their fonts, if there is news.
    pub(super) fn schedule_fonts(&mut self) {
        if self.state.fonts.due.is_none() && self.runtime.fonts_behind(self.state.page_fonts.states(), self.state.fonts_can_settle()) {
            self.state.fonts.due = Some(Instant::now());
        }
    }

    pub(super) fn poll_fonts(&mut self, doc: &mut Document, forms: &mut Forms) -> Outcome {
        self.begin_job();
        self.state.fonts.due = None;
        let before = self.state.errors;
        if let Err(error) = self.tell_fonts(doc, forms) {
            self.runtime.stop_font_set();
            self.state.error("Font loading", &error);
        }
        self.schedule_fonts();
        Outcome { layout_changed: std::mem::take(&mut self.state.changed), errors: self.state.errors.saturating_sub(before), ..Outcome::default() }
    }

    fn tell_fonts(&mut self, doc: &mut Document, forms: &mut Forms) -> Result<(), String> {
        self.runtime.follow_fonts(&mut Bridge { doc, forms, state: &mut self.state })?;
        // Those that wait for a promise go before those that hear an event.
        if !self.microtask_checkpoint(doc, forms) { return Ok(()); }
        while let Some((name, faces)) = self.runtime.next_font_event(&mut Bridge { doc, forms, state: &mut self.state })? {
            self.state.work(self.state.listeners.len())?;
            if !self.state.listeners.iter().any(|listener| listener.target == DOCUMENT_FONTS && listener.event == name) { continue; }
            let mut bridge = Bridge { doc, forms, state: &mut self.state };
            let event = bridge.new_font_event(Value::String(name.into()), [false; 3])?;
            self.runtime.name_font_event(event, faces);
            self.dispatch_retained_event(doc, forms, name, |bridge| bridge.begin_trusted_event(DOCUMENT_FONTS, event).map(Some));
        }
        Ok(())
    }
}

impl State {
    fn font_sources(&self, doc: &Document) -> Sources {
        (self.dom_commits, doc.nodes.len(), doc.media_environment, self.geometry.as_ref().map_or(0, |geometry| geometry.stylesheet_revision()))
    }

    /// https://drafts.csswg.org/css-font-loading/#fontfaceset-pending-on-the-environment
    pub(super) fn fonts_can_settle(&self) -> bool {
        self.ready != "loading" && self.stylesheets.in_flight == 0 && self.stylesheets.pending.is_empty()
    }

    /// The page has other faces than before, so its text can look different.
    fn use_font_plan(&mut self) {
        if let Some(geometry) = &mut self.geometry { geometry.follow_fonts(&self.page_fonts); }
        self.layout_changed();
    }
}

impl Bridge<'_> {
    /// The faces of the page as its style sheets and scripts have them now.
    pub(super) fn font_faces(&mut self) -> Result<Vec<FaceState>, String> {
        let sources = self.state.font_sources(self.doc);
        if self.state.fonts.read != Some(sources) {
            self.state.work(self.doc.nodes.len())?;
            let faces = match &self.state.geometry {
                Some(geometry) => geometry.sheet_faces(self.doc),
                None => crate::css::sheet_faces(self.doc, &HashMap::new(), None),
            };
            let page = self.state.dynamic.base.clone().unwrap_or(Location { path: None, url: None, fragment: None, root: None });
            let rules = crate::fonts::rules(&faces, &self.state.fonts.bases, &page);
            self.state.fonts.read = Some(sources);
            if self.state.page_fonts.follow(rules) { self.state.use_font_plan(); }
        }
        Ok(self.state.page_fonts.states().collect())
    }

    pub(super) fn make_font_face(&mut self, face: crate::css::FontFace, bytes: Option<Vec<u8>>, held: &Arc<()>) -> Result<u64, String> {
        self.state.page_fonts.make(face, self.state.dynamic.base.clone(), bytes, held)
    }

    pub(super) fn change_font_face(&mut self, id: u64, change: FaceChange) {
        let fonts = &mut self.state.page_fonts;
        match change {
            FaceChange::Hold(held) => return fonts.hold(id, &held),
            FaceChange::Ask => return fonts.ask(id),
            FaceChange::Admit(member) => fonts.admit(id, member),
            FaceChange::Describe(face) => fonts.describe(id, face),
        }
        self.state.use_font_plan();
    }

    /// https://drafts.csswg.org/css-font-loading/#find-the-matching-font-faces
    pub(super) fn matching_fonts(&mut self, font: &str, text: &str) -> Result<Option<Vec<FaceState>>, String> {
        self.state.work(font.len().saturating_mul(2))?;
        self.state.copies(font.len().saturating_mul(2))?;
        let Some((families, weight, italic)) = crate::css::font_check_query(font) else { return Ok(None) };
        self.font_faces()?;
        let fonts = self.state.page_fonts.clone();
        fonts.matching(&families, weight, italic, text, |n| self.state.work(n)).map(Some)
    }

    pub(super) fn lay_out_for_fonts(&mut self) -> Result<(), String> {
        self.font_faces()?;
        if let Some(geometry) = &mut self.state.geometry {
            // A document that cannot be laid out shows no text.
            let _ = geometry.lay_out(self.doc, self.forms, &mut self.state.host_work, &mut self.state.copy_work);
        }
        Ok(())
    }

    pub(super) fn queue_fonts(&mut self) { self.state.fonts.due.get_or_insert_with(Instant::now); }

    fn font_handler(&mut self, index: usize) -> Result<Value, String> {
        self.state.work(self.state.listeners.len())?;
        Ok(self.state.listeners.iter().find(|listener| listener.target == DOCUMENT_FONTS && listener.property && listener.event == EVENTS[index].1)
            .map_or(Value::Null, |listener| listener.callback.clone()))
    }

    fn set_font_handler(&mut self, index: usize, value: &Value) -> Result<Value, String> {
        let event = EVENTS[index].1;
        match value {
            Value::Function(_) => self.state.add_listener(DOCUMENT_FONTS, event, value.clone(), true, ListenerOptions::default())?,
            _ => self.state.retain_listeners(|listener| !(listener.target == DOCUMENT_FONTS && listener.property && listener.event == event))?,
        }
        Ok(Value::Undefined)
    }
}

#[cfg(test)]
#[test]
fn document_fonts_check_queries_page_faces_without_probing_installed_fonts() {
    let mut book = crate::fonts::Book::empty();
    let faces = crate::css::font_faces(r#"
        @font-face { font-family: Sample; src: url(regular.ttf); unicode-range: U+0020 }
        @font-face { font-family: Sample; src: url(bold.ttf); font-weight: 700 }
        @font-face { font-family: Sample; src: url(italic.ttf); font-style: italic }
    "#);
    assert_eq!(faces.len(), 3);
    for face in faces {
        let loaded = face.weight == 700;
        book.record_page_face(face, loaded);
    }
    let mut combined = crate::fonts::Book::empty();
    combined.extend(&book);
    let mut doc = crate::html::parse("<html><body></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_page_fonts(combined.page_fonts);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    page.runtime.execute(r#"
        var f = document.fonts;
        if (!('fonts' in document) || f !== document.fonts || !('check' in f) ||
            f.check.length !== 1 || typeof f.load !== 'function') throw 'font set';
        if (!f.check('bold 12px Sample') || !f.check('600 12px "sample"')) throw 'loaded';
        if (f.check('12px Sample') || f.check('12px Sample', undefined)) throw 'default space';
        if (!f.check('12px Sample', 'A') || !f.check('12px Sample', '')) throw 'range';
        if (f.check('italic 12px Sample', 'A')) throw 'style';
        if (!f.check('12px NoSuchFamily') || f.check('12px NoSuchFamily, Sample')) throw 'family';
        var caught = '';
        try { f.check('invalid'); } catch (e) { caught = e.name; }
        if (caught !== 'SyntaxError') throw 'invalid font';
        try { f.check(); } catch (e) { caught = e.name; }
        if (caught !== 'TypeError') throw 'missing font';
    "#, &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).unwrap();
}
