//! What a page hears of a new size of its window: `resize`, and `change` of its
//! media query lists. Both come before the callbacks of the next frame.
//! https://drafts.csswg.org/cssom-view/#document-run-the-resize-steps
//! https://drafts.csswg.org/cssom-view/#evaluate-media-queries-and-report-changes
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles};
use super::*;
use crate::css::MediaEnvironment;
use crate::interface_description::{Exposure, Interface, LiveProperties, Member, Parent, Type};

/// The window that scripts have heard of, and since when there is another one.
#[derive(Default)]
pub(super) struct WindowSize {
    told: Option<MediaEnvironment>,
    due: Option<Instant>,
}

impl WindowSize {
    pub(super) fn deadline(&self) -> Option<Instant> { self.due }
}

const fn read(act: fn(&mut Bridge<'_>, u32, &[Value]) -> Result<Value, String>) -> Behavior {
    Behavior { child_documents: ChildDocuments::Refused, check: |_, _, _| Ok(()), act: Act::Native(act) }
}

/// The engine has the constructor of these events.
pub(super) static EVENT: Interface<Handles> = Interface {
    name: "MediaQueryListEvent",
    parent: Parent::Named("Event"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.media_query_event(object).is_some(),
    constructor: None,
    mixins: &[],
    members: &[
        Member::read_only("media", Type::DomString, read(|bridge, object, _| {
            let bytes = bridge.media_query_event(object).map_or(0, |(media, _)| retained_storage::value_bytes(media));
            bridge.state.copies(bytes)?;
            bridge.media_query_event(object).map(|(media, _)| retained_storage::copy_value(media)).ok_or("Missing MediaQueryListEvent record.")?
        })),
        Member::read_only("matches", Type::Boolean, read(|bridge, object, _|
            Ok(Value::Bool(bridge.media_query_event(object).is_some_and(|(_, matches)| matches))))),
    ],
    live: LiveProperties::NONE,
};

impl Page {
    /// The window shows the page in this size from now on. The size at the
    /// start of the page is no change.
    pub(crate) fn follow_window(&mut self, before: Option<MediaEnvironment>, now: MediaEnvironment) {
        let size = &mut self.state.window_size;
        if *size.told.get_or_insert(before.unwrap_or(now)) == now { size.due = None; } else { size.due.get_or_insert_with(Instant::now); }
    }

    pub(super) fn poll_window_size(&mut self, doc: &mut Document, forms: &mut Forms) -> Outcome {
        self.begin_job();
        let before = self.state.errors;
        self.report_window_size(doc, forms);
        Outcome { layout_changed: std::mem::take(&mut self.state.changed), errors: self.state.errors.saturating_sub(before), ..Outcome::default() }
    }

    /// The steps of a rendering update that come before the frame callbacks.
    pub(super) fn report_window_size(&mut self, doc: &mut Document, forms: &mut Forms) {
        if self.state.window_size.due.take().is_none() { return; }
        let Some(now) = doc.media_environment else { return };
        let told = self.state.window_size.told.replace(now);
        if told.is_none_or(|told| (told.width, told.height) != (now.width, now.height)) {
            self.dispatch_retained_event(doc, forms, "resize", |bridge| {
                if !bridge.has_window_event_listeners("resize")? { return Ok(None); }
                bridge.begin_trusted_base_event(WINDOW, "resize").map(Some)
            });
        }
        // Lists that the listeners make have the new answer already.
        for index in 0..self.state.media_queries.len() {
            if self.execution_interrupted() { return; }
            self.dispatch_retained_event(doc, forms, "change", |bridge| bridge.begin_media_query_change(index));
        }
    }
}

impl Bridge<'_> {
    fn begin_media_query_change(&mut self, index: usize) -> Result<Option<usize>, String> {
        let query = &self.state.media_queries[index];
        let length = query.text.len();
        self.state.work(length.saturating_add(1))?;
        let query = &mut self.state.media_queries[index];
        let matches = crate::css::media_query_list_matches(&query.text, self.doc.media_environment);
        if std::mem::replace(&mut query.matched, matches) == matches { return Ok(None); }
        let target = script_media_query_list::handle(index).ok_or("MediaQueryList identity overflow.")?;
        self.state.work(self.state.listeners.len())?;
        if !self.state.listeners.iter().any(|listener| listener.target == target && listener.event == "change") { return Ok(None); }
        self.state.copies(length)?;
        let media = Value::String(self.state.media_queries[index].text.clone());
        let event = self.new_media_query_event(Value::String("change".into()), [false, false, false, matches], media)?;
        self.begin_trusted_event(target, event).map(Some)
    }

    /// The width and the height of the window with its scroll bars, in whole
    /// pixels of the page.
    /// https://drafts.csswg.org/cssom-view/#dom-window-innerwidth
    pub(super) fn window_size(&self, property: &str) -> Option<f64> {
        let now = self.doc.media_environment?;
        Some(if property == "innerWidth" { now.width } else { now.height }.trunc())
    }
}
